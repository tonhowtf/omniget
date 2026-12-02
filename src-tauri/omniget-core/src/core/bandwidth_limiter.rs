use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

static GLOBAL_LIMIT_BPS: AtomicU64 = AtomicU64::new(0);

struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

static GLOBAL_BUCKET: LazyLock<Mutex<BucketState>> = LazyLock::new(|| {
    Mutex::new(BucketState {
        tokens: 0.0,
        last_refill: Instant::now(),
    })
});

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
    GLOBAL_LIMIT_BPS.store(bytes_per_sec, Ordering::Relaxed);
}

pub fn set_global_limit_str(raw: &str) -> u64 {
    let bps = parse_speed_limit_bps(raw);
    set_global_limit_bps(bps);
    bps
}

pub fn global_limit_bps() -> u64 {
    GLOBAL_LIMIT_BPS.load(Ordering::Relaxed)
}

pub async fn throttle(bytes: usize, cancel: Option<&CancellationToken>) {
    if bytes == 0 {
        return;
    }
    let limit = GLOBAL_LIMIT_BPS.load(Ordering::Relaxed);
    if limit == 0 {
        return;
    }

    let mut remaining = bytes as f64;
    while remaining > 0.0 {
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return;
        }
        let current_limit = GLOBAL_LIMIT_BPS.load(Ordering::Relaxed);
        if current_limit == 0 {
            return;
        }
        let rate = current_limit as f64;
        let max_burst = rate.max(65_536.0);

        let wait_duration = {
            let mut state = GLOBAL_BUCKET.lock().await;
            let now = Instant::now();
            let elapsed = now
                .saturating_duration_since(state.last_refill)
                .as_secs_f64();
            state.last_refill = now;
            state.tokens = (state.tokens + elapsed * rate).min(max_burst);

            if state.tokens >= remaining {
                state.tokens -= remaining;
                remaining = 0.0;
                None
            } else if state.tokens > 0.0 {
                remaining -= state.tokens;
                state.tokens = 0.0;
                let deficit = remaining.min(max_burst);
                Some(Duration::from_secs_f64((deficit / rate).clamp(0.005, 0.25)))
            } else {
                let deficit = remaining.min(max_burst);
                Some(Duration::from_secs_f64((deficit / rate).clamp(0.005, 0.25)))
            }
        };

        if let Some(delay) = wait_duration {
            if let Some(token) = cancel {
                tokio::select! {
                    _ = token.cancelled() => return,
                    _ = tokio::time::sleep(delay) => {}
                }
            } else {
                tokio::time::sleep(delay).await;
            }
        }
    }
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
}
