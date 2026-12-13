use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

const BURST_SECS: f64 = 1.0;

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last: Instant,
    earned: f64,
    era: u64,
}

impl Bucket {
    fn refill(&mut self, rate: u64, now: Instant) {
        let earned = now.saturating_duration_since(self.last).as_secs_f64() * rate as f64;
        self.last = now;
        if rate > 0 {
            self.earned += earned;
            self.tokens = (self.tokens + earned).min(rate as f64 * BURST_SECS);
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Mark {
    at: f64,
    era: u64,
}

#[derive(Debug)]
pub struct Limiter {
    rate: AtomicU64,
    bucket: Mutex<Bucket>,
    taken: AtomicU64,
    changed: Notify,
}

impl Limiter {
    pub fn new(rate: Option<u64>) -> Self {
        Self {
            rate: AtomicU64::new(rate.unwrap_or(0)),
            bucket: Mutex::new(Bucket {
                tokens: 0.0,
                last: Instant::now(),
                earned: 0.0,
                era: 0,
            }),
            taken: AtomicU64::new(0),
            changed: Notify::new(),
        }
    }

    pub fn taken(&self) -> u64 {
        self.taken.load(Ordering::Relaxed)
    }

    pub fn set(&self, rate: Option<u64>) {
        let rate = rate.unwrap_or(0);
        {
            let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
            let old = self.rate.load(Ordering::Relaxed);
            if old == rate {
                return;
            }
            b.refill(old, Instant::now());
            if rate == 0 {
                b.tokens = 0.0;
                b.era = b.era.wrapping_add(1);
            }
            self.rate.store(rate, Ordering::Relaxed);
        }
        self.changed.notify_waiters();
    }

    pub fn get(&self) -> Option<u64> {
        Some(self.rate.load(Ordering::Relaxed)).filter(|r| *r > 0)
    }

    fn take(&self, n: u64) -> Option<Mark> {
        self.taken.fetch_add(n, Ordering::Relaxed);
        if self.rate.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 {
            return None;
        }
        b.refill(rate, Instant::now());
        b.tokens -= n as f64;
        (b.tokens < 0.0).then(|| Mark {
            at: b.earned - b.tokens,
            era: b.era,
        })
    }

    fn left(&self, mark: &Mark) -> Option<Duration> {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        let rate = self.rate.load(Ordering::Relaxed);
        if rate == 0 || b.era != mark.era {
            return None;
        }
        b.refill(rate, Instant::now());
        let owed = mark.at - b.earned;
        (owed >= 1.0).then(|| Duration::from_secs_f64(owed / rate as f64))
    }

    pub fn refund(&self, n: u64) {
        let mut t = self.taken.load(Ordering::Relaxed);
        while let Err(now) = self.taken.compare_exchange_weak(
            t,
            t.saturating_sub(n),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            t = now;
        }
        if self.rate.load(Ordering::Relaxed) > 0 {
            self.bucket.lock().unwrap_or_else(|e| e.into_inner()).tokens += n as f64;
        }
    }

    pub async fn acquire(&self, n: u64) {
        self.acquire_cancellable(n, None).await;
    }

    pub async fn acquire_cancellable(&self, n: u64, cancel: Option<&CancellationToken>) {
        if n == 0 || cancel.is_some_and(CancellationToken::is_cancelled) {
            return;
        }
        let Some(mark) = self.take(n) else { return };
        loop {
            if cancel.is_some_and(CancellationToken::is_cancelled) {
                return;
            }
            let mut changed = std::pin::pin!(self.changed.notified());
            // Register waiter before computing remaining debt so concurrent set() cannot miss us.
            changed.as_mut().enable();
            let Some(wait) = self.left(&mark) else { return };
            if let Some(token) = cancel {
                tokio::select! {
                    () = token.cancelled() => return,
                    () = tokio::time::sleep(wait) => {}
                    () = changed => {}
                }
            } else {
                tokio::select! {
                    () = tokio::time::sleep(wait) => {}
                    () = changed => {}
                }
            }
        }
    }
}

static GLOBAL_LIMITER: LazyLock<Arc<Limiter>> = LazyLock::new(|| Arc::new(Limiter::new(None)));

pub fn global_limiter() -> Arc<Limiter> {
    Arc::clone(&GLOBAL_LIMITER)
}

pub fn parse_speed_limit_bps(raw: &str) -> u64 {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return 0;
    }
    let cleaned = trimmed
        .strip_suffix("/s")
        .or_else(|| trimmed.strip_suffix("/S"))
        .unwrap_or(trimmed)
        .trim();
    let lower = cleaned.to_ascii_lowercase();
    if lower == "0" || lower == "unlimited" || lower == "off" || lower == "none" {
        return 0;
    }

    let (num_str, mult): (&str, f64) = if let Some(s) = lower.strip_suffix("gb") {
        (s, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(s) = lower.strip_suffix("gib") {
        (s, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(s) = lower.strip_suffix('g') {
        (s, 1024.0 * 1024.0 * 1024.0)
    } else if let Some(s) = lower.strip_suffix("mb") {
        (s, 1024.0 * 1024.0)
    } else if let Some(s) = lower.strip_suffix("mib") {
        (s, 1024.0 * 1024.0)
    } else if let Some(s) = lower.strip_suffix('m') {
        (s, 1024.0 * 1024.0)
    } else if let Some(s) = lower.strip_suffix("kb") {
        (s, 1024.0)
    } else if let Some(s) = lower.strip_suffix("kib") {
        (s, 1024.0)
    } else if let Some(s) = lower.strip_suffix('k') {
        (s, 1024.0)
    } else if let Some(s) = lower.strip_suffix('b') {
        (s, 1.0)
    } else {
        (lower.as_str(), 1.0)
    };

    let Ok(val) = num_str.trim().parse::<f64>() else {
        return 0;
    };
    if !val.is_finite() || val <= 0.0 {
        return 0;
    }
    let bps = (val * mult).round();
    if bps >= u64::MAX as f64 {
        u64::MAX
    } else {
        bps as u64
    }
}

pub fn set_global_limit_bps(bytes_per_sec: u64) {
    GLOBAL_LIMITER.set(Some(bytes_per_sec).filter(|r| *r > 0));
}

pub fn set_global_limit_str(raw: &str) -> u64 {
    let bps = parse_speed_limit_bps(raw);
    set_global_limit_bps(bps);
    bps
}

pub fn global_limit_bps() -> u64 {
    GLOBAL_LIMITER.get().unwrap_or(0)
}

pub async fn throttle(bytes: usize, cancel: Option<&CancellationToken>) {
    GLOBAL_LIMITER
        .acquire_cancellable(bytes as u64, cancel)
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    static GLOBAL_LIMIT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[test]
    fn parses_common_speed_limit_formats() {
        assert_eq!(parse_speed_limit_bps(""), 0);
        assert_eq!(parse_speed_limit_bps("0"), 0);
        assert_eq!(parse_speed_limit_bps("unlimited"), 0);
        assert_eq!(parse_speed_limit_bps("500K"), 500 * 1024);
        assert_eq!(parse_speed_limit_bps("500KB/s"), 500 * 1024);
        assert_eq!(parse_speed_limit_bps("2M"), 2 * 1024 * 1024);
        assert_eq!(parse_speed_limit_bps("1.5 MB/s"), 1_572_864);
        assert_eq!(parse_speed_limit_bps("1G"), 1024 * 1024 * 1024);
        assert_eq!(parse_speed_limit_bps("1048576"), 1_048_576);
        assert_eq!(parse_speed_limit_bps("-5M"), 0);
        assert_eq!(parse_speed_limit_bps("invalid"), 0);
    }

    #[tokio::test]
    async fn unlimited_throttle_returns_immediately() {
        let _guard = GLOBAL_LIMIT.lock().await;
        set_global_limit_bps(0);
        let start = Instant::now();
        throttle(10 * 1024 * 1024, None).await;
        assert!(start.elapsed() < Duration::from_millis(20));
    }

    #[tokio::test]
    async fn throttle_respects_cancellation_immediately() {
        let _guard = GLOBAL_LIMIT.lock().await;
        let token = CancellationToken::new();
        token.cancel();
        let start = Instant::now();
        set_global_limit_bps(1024);
        throttle(1024 * 1024, Some(&token)).await;
        set_global_limit_bps(0);
        assert!(start.elapsed() < Duration::from_millis(50));
    }

    #[tokio::test]
    async fn limiter_enforces_average_rate_and_wakes_on_live_raise_or_clear() {
        let l = Limiter::new(Some(2 * 1024 * 1024));
        let t = Instant::now();
        for _ in 0..20 {
            l.acquire(16 * 1024).await;
        }
        let secs = t.elapsed().as_secs_f64();
        assert!((0.08..0.8).contains(&secs), "{secs:.3}s");

        for new_rate in [None, Some(2 * 1024 * 1024)] {
            let lim = Arc::new(Limiter::new(Some(1024)));
            let lim_c = Arc::clone(&lim);
            let h = tokio::spawn(async move {
                lim_c.acquire(64 * 1024).await;
            });
            tokio::time::sleep(Duration::from_millis(20)).await;
            lim.set(new_rate);
            tokio::time::timeout(Duration::from_millis(400), h)
                .await
                .expect("waiter should wake immediately when limit increases or clears")
                .unwrap();
        }
    }

    #[tokio::test]
    async fn limiter_tracks_taken_and_refunds() {
        let l = Limiter::new(None);
        l.acquire(1000).await;
        l.set(Some(1 << 30));
        l.acquire(500).await;
        l.refund(200);
        assert_eq!(l.taken(), 1300);
    }
}
