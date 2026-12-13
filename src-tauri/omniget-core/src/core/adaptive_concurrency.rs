use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::Notify;

pub const MIN_N: u32 = 1;
pub const MAX_N: u32 = 16;

pub const GLOBAL_CONNECTION_BUDGET: u32 = 24;

static ACTIVE_DOWNLOADS: AtomicU32 = AtomicU32::new(0);

pub fn active_downloads() -> u32 {
    ACTIVE_DOWNLOADS.load(Ordering::Relaxed)
}

pub struct ActiveDownloadGuard(());

impl ActiveDownloadGuard {
    pub fn new() -> Self {
        ACTIVE_DOWNLOADS.fetch_add(1, Ordering::Relaxed);
        Self(())
    }
}

impl Default for ActiveDownloadGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for ActiveDownloadGuard {
    fn drop(&mut self) {
        ACTIVE_DOWNLOADS.fetch_sub(1, Ordering::Relaxed);
    }
}

pub fn per_download_ceiling(budget: u32, active: u32) -> u32 {
    (budget / active.max(1)).clamp(MIN_N, MAX_N)
}

pub const MEANINGFUL_GAIN: f64 = 1.10;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Sample {
    pub concurrency: u32,
    pub throughput_bps: f64,
}

const MAX_SAMPLES: usize = 32;
const CLEAN_SUCCESSES_TO_DECAY: u32 = 3;

#[derive(Debug, Clone, Default, Serialize)]
pub struct HostStats {
    samples: Vec<Sample>,
    rate_limit_hits: u32,
    clean_successes: u32,
}

impl HostStats {
    pub fn record(&mut self, concurrency: u32, throughput_bps: f64) -> bool {
        if throughput_bps.is_finite() && throughput_bps > 0.0 {
            if self.samples.len() >= MAX_SAMPLES {
                self.samples.remove(0);
            }
            self.samples.push(Sample {
                concurrency,
                throughput_bps,
            });
            if self.rate_limit_hits > 0 {
                self.clean_successes = self.clean_successes.saturating_add(1);
                if self.clean_successes >= CLEAN_SUCCESSES_TO_DECAY {
                    self.rate_limit_hits = self.rate_limit_hits.saturating_sub(1);
                    self.clean_successes = 0;
                    return true;
                }
            }
        }
        false
    }

    pub fn record_rate_limit(&mut self) {
        self.rate_limit_hits = self.rate_limit_hits.saturating_add(1);
        self.clean_successes = 0;
    }

    fn best_at(&self, concurrency: u32) -> Option<f64> {
        self.samples
            .iter()
            .filter(|s| s.concurrency == concurrency)
            .map(|s| s.throughput_bps)
            .fold(None, |acc: Option<f64>, v| {
                Some(acc.map_or(v, |a| a.max(v)))
            })
    }
}

pub fn next_concurrency(stats: &HostStats, current: u32) -> u32 {
    let current = current.clamp(MIN_N, MAX_N);

    if stats.rate_limit_hits > 0 {
        let penalizado = current / 2u32.pow(stats.rate_limit_hits.min(3));
        return penalizado.clamp(MIN_N, MAX_N);
    }

    let Some(atual) = stats.best_at(current) else {
        return current;
    };

    match stats.best_at(current.saturating_sub(1)) {
        Some(anterior) if anterior > atual * MEANINGFUL_GAIN => (current - 1).clamp(MIN_N, MAX_N),
        _ => {
            let vale_subir = match stats.best_at(current.saturating_sub(1)) {
                Some(anterior) => atual > anterior * MEANINGFUL_GAIN,
                None => true,
            };
            if vale_subir {
                (current + 1).clamp(MIN_N, MAX_N)
            } else {
                current
            }
        }
    }
}

pub const RATE_LIMIT_MEMORY_SECS: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct RememberedLimit {
    pub rate_limit_hits: u32,
    pub last_at: u64,
}

pub fn load_remembered(path: &Path, now: u64) -> HashMap<String, RememberedLimit> {
    let Ok(bytes) = std::fs::read(path) else {
        return HashMap::new();
    };
    let map: HashMap<String, RememberedLimit> = serde_json::from_slice(&bytes).unwrap_or_default();
    map.into_iter()
        .filter(|(_, r)| now.saturating_sub(r.last_at) < RATE_LIMIT_MEMORY_SECS)
        .collect()
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Default)]
pub struct ConcurrencyTuner {
    hosts: HashMap<String, HostStats>,
    store: Option<PathBuf>,
}

impl ConcurrencyTuner {
    pub fn with_store(path: PathBuf) -> Self {
        let mut hosts: HashMap<String, HostStats> = HashMap::new();
        for (host, r) in load_remembered(&path, unix_now()) {
            hosts.entry(host).or_default().rate_limit_hits = r.rate_limit_hits;
        }
        Self {
            hosts,
            store: Some(path),
        }
    }

    fn persist(&self, host: &str) {
        let Some(path) = &self.store else { return };
        let now = unix_now();
        let mut map = load_remembered(path, now);
        let hits = self.hosts.get(host).map_or(0, |s| s.rate_limit_hits);
        if hits == 0 {
            map.remove(host);
        } else {
            let entry = map.entry(host.to_string()).or_default();
            entry.rate_limit_hits = hits;
            entry.last_at = now;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension(format!("json.{}", std::process::id()));
        if let Ok(bytes) = serde_json::to_vec_pretty(&map) {
            if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    pub fn record(&mut self, host: &str, concurrency: u32, throughput_bps: f64) {
        let decayed = self
            .hosts
            .entry(host.to_string())
            .or_default()
            .record(concurrency, throughput_bps);
        if decayed {
            self.persist(host);
        }
    }

    pub fn record_rate_limit(&mut self, host: &str) {
        self.hosts
            .entry(host.to_string())
            .or_default()
            .record_rate_limit();
        self.persist(host);
    }

    pub fn suggest(&self, host: &str, current: u32, ceiling: u32) -> u32 {
        let budget = crate::core::hardware_profile::global_connection_budget();
        let shared = per_download_ceiling(budget, active_downloads());
        self.suggest_with_ceiling(host, current, ceiling.min(shared))
    }

    pub fn suggest_with_ceiling(&self, host: &str, current: u32, ceiling: u32) -> u32 {
        let teto = ceiling.clamp(MIN_N, MAX_N);
        match self.hosts.get(host) {
            Some(stats) => next_concurrency(stats, current).min(teto),
            None => current.min(teto),
        }
    }
}

#[cfg(test)]
impl ConcurrencyTuner {
    pub fn forget(&mut self, host: &str) {
        self.hosts.remove(host);
    }
}

pub fn global() -> &'static tokio::sync::Mutex<ConcurrencyTuner> {
    static TUNER: std::sync::OnceLock<tokio::sync::Mutex<ConcurrencyTuner>> =
        std::sync::OnceLock::new();
    TUNER.get_or_init(|| {
        let store = if cfg!(test) {
            None
        } else {
            crate::core::paths::app_data_dir().map(|d| d.join("tools").join("host-limits.json"))
        };
        tokio::sync::Mutex::new(
            store.map_or_else(ConcurrencyTuner::default, ConcurrencyTuner::with_store),
        )
    })
}

pub const HOST_LIMIT_DECAY: Duration = Duration::from_secs(10 * 60);
const HOST_LIMIT_REFUSALS_NEEDED: u32 = 2;

#[derive(Debug, Default)]
pub struct HostConnectionLimits {
    hosts: Mutex<HashMap<String, LearnedHostCap>>,
}

#[derive(Debug, Clone, Copy)]
struct LearnedHostCap {
    cap: u32,
    seen: u32,
    at: Instant,
    most: u32,
}

impl LearnedHostCap {
    fn fresh() -> Self {
        Self {
            cap: 0,
            seen: 0,
            at: Instant::now(),
            most: 0,
        }
    }
}

impl HostConnectionLimits {
    pub fn cap(&self, host: &str) -> Option<u32> {
        let mut hosts = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        match hosts.get(host) {
            Some(l) if l.at.elapsed() >= HOST_LIMIT_DECAY => {
                hosts.remove(host);
                None
            }
            Some(l) if l.seen >= HOST_LIMIT_REFUSALS_NEEDED => Some(l.cap),
            _ => None,
        }
    }

    pub fn refused(&self, host: &str, working: u32) -> Option<u32> {
        let mut hosts = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        let l = hosts
            .entry(host.to_owned())
            .or_insert_with(LearnedHostCap::fresh);
        if l.at.elapsed() >= HOST_LIMIT_DECAY {
            *l = LearnedHostCap::fresh();
        }
        l.cap = l.cap.max(working.max(1)).max(l.most);
        l.seen = l.seen.saturating_add(1);
        l.at = Instant::now();
        (l.seen >= HOST_LIMIT_REFUSALS_NEEDED).then_some(l.cap)
    }

    pub fn working(&self, host: &str, working: u32) {
        let mut hosts = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        let l = hosts
            .entry(host.to_owned())
            .or_insert_with(LearnedHostCap::fresh);
        if l.at.elapsed() >= HOST_LIMIT_DECAY {
            *l = LearnedHostCap::fresh();
        }
        if working > l.most {
            l.most = working;
            l.at = Instant::now();
        }
        l.cap = l.cap.max(working);
    }

    pub fn learned(&self) -> Vec<(String, u32)> {
        let hosts = self.hosts.lock().unwrap_or_else(|e| e.into_inner());
        let mut v: Vec<(String, u32)> = hosts
            .iter()
            .filter(|(_, l)| {
                l.seen >= HOST_LIMIT_REFUSALS_NEEDED && l.at.elapsed() < HOST_LIMIT_DECAY
            })
            .map(|(h, l)| (h.clone(), l.cap))
            .collect();
        v.sort();
        v
    }

    pub fn forget(&self, host: &str) {
        self.hosts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(host);
    }
}

static HOST_CONNECTION_LIMITS: LazyLock<Arc<HostConnectionLimits>> =
    LazyLock::new(|| Arc::new(HostConnectionLimits::default()));

pub fn host_limits() -> Arc<HostConnectionLimits> {
    Arc::clone(&HOST_CONNECTION_LIMITS)
}

static OWN_CONNECTIONS: LazyLock<Mutex<HashMap<String, Arc<OwnServerState>>>> =
    LazyLock::new(Default::default);

#[derive(Debug, Default)]
struct OwnServerState {
    open: AtomicU32,
    ended: Notify,
}

fn own_server_state(server: &str) -> Arc<OwnServerState> {
    OWN_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(server.to_owned())
        .or_default()
        .clone()
}

pub fn server_of(url: &url::Url) -> String {
    format!(
        "{}:{}",
        url.host_str().unwrap_or(""),
        url.port_or_known_default().unwrap_or(0)
    )
}

#[derive(Debug)]
pub struct OwnConnection(Arc<OwnServerState>);

impl OwnConnection {
    pub fn open(server: &str) -> Self {
        let o = own_server_state(server);
        o.open.fetch_add(1, Ordering::SeqCst);
        Self(o)
    }
}

impl Drop for OwnConnection {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
        self.0.ended.notify_one();
    }
}

pub fn own_open(server: &str) -> u32 {
    OWN_CONNECTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(server)
        .map_or(0, |o| o.open.load(Ordering::SeqCst))
}

pub async fn own_connection_ends(server: &str, most: Duration) -> bool {
    let o = own_server_state(server);
    tokio::time::timeout(most, o.ended.notified()).await.is_ok()
}

#[cfg(test)]
mod host_limit_tests {
    use super::*;

    #[test]
    fn refusals_learn_floor_and_never_underestimate_working() {
        let h = HostConnectionLimits::default();
        assert_eq!(h.refused("example.org", 1), None);
        assert_eq!(h.cap("example.org"), None);
        assert_eq!(h.refused("example.org", 2), Some(2));
        assert_eq!(h.refused("example.org", 1), Some(2));
        assert_eq!(h.cap("example.org"), Some(2));

        h.working("example.org", 3);
        h.working("example.org", 1);
        assert_eq!(h.cap("example.org"), Some(3));
        assert_eq!(h.learned(), vec![("example.org".to_owned(), 3)]);
    }

    #[test]
    fn working_before_first_refusal_holds_floor() {
        let h = HostConnectionLimits::default();
        h.working("a.test", 1);
        h.working("a.test", 2);
        assert_eq!(h.cap("a.test"), None);
        assert_eq!(h.refused("a.test", 1), None);
        assert_eq!(h.refused("a.test", 1), Some(2));
        assert_eq!(h.cap("a.test"), Some(2));
    }

    #[tokio::test]
    async fn own_connection_notifies_waiters_on_drop() {
        let server = "own-notify.test:443";
        let guard = OwnConnection::open(server);
        assert_eq!(own_open(server), 1);
        let waiter =
            tokio::spawn(async move { own_connection_ends(server, Duration::from_secs(2)).await });
        tokio::task::yield_now().await;
        drop(guard);
        assert_eq!(own_open(server), 0);
        assert!(waiter.await.unwrap());
    }
}
