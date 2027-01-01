use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime};

use anyhow::anyhow;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::core::adaptive_concurrency::{
    self, own_connection_ends, own_open, server_of, HostConnectionLimits, OwnConnection,
};
use crate::core::bandwidth_limiter::{self, Limiter};
use crate::core::segment_planner::{Claim, SavedSegment, SegmentPlanner, WorkerId};
use crate::models::progress::{ProgressUpdate, SegmentProgress};

#[derive(Debug, Clone, Copy)]
pub struct DownloadPaused;

impl std::fmt::Display for DownloadPaused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Download paused")
    }
}

impl std::error::Error for DownloadPaused {}

pub fn is_paused_error(err: &anyhow::Error) -> bool {
    err.downcast_ref::<DownloadPaused>().is_some()
}

#[derive(Debug, Clone, Copy)]
pub struct FileChanged;

impl std::fmt::Display for FileChanged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Remote file changed since previous attempt")
    }
}

impl std::error::Error for FileChanged {}

const DEFAULT_MIN_SIZE_FOR_CHUNKED: u64 = 256 * 1024;
const DEFAULT_SEGMENT_SIZE_HINT: u64 = 4 * 1024 * 1024;
const DEFAULT_CONCURRENT_SEGMENTS: usize = 8;
const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 10;
const DEFAULT_READ_TIMEOUT_SECS: u64 = 30;
const DEFAULT_MAX_RETRIES_PER_SEGMENT: u32 = 5;
const DEFAULT_STEAL_THRESHOLD_SECS: u64 = 2;
const DEFAULT_STEAL_MIN_CHUNK_SIZE: u64 = 512 * 1024;
const DEFAULT_MIN_SPLIT: u64 = 12 * 1024;
const DEFAULT_VERIFY_OVERLAP: u64 = 64;
const DEFAULT_RESUME_SAVE_INTERVAL_SECS: u64 = 2;
const WRITE_BUFFER_BYTES: usize = 256 * 1024;
const WRITE_MAX_BYTES: usize = 4 * 1024 * 1024;
const HOLD_STEADY_BYTES: u64 = 32 * 1024 * 1024;
const HOLD_MIN_BYTES: u64 = 4 * 1024 * 1024;
const INITIAL_PIECE_BYTES: u64 = 64 * 1024;
const FLUSH_EVERY: Duration = Duration::from_secs(1);
const STALL_AFTER: Duration = Duration::from_secs(2);
const LOOK_UP_EVERY: Duration = Duration::from_millis(250);
const IDLE_LOOK: Duration = Duration::from_millis(200);
const PREEMPT_MIN: Duration = Duration::from_millis(20);
const SHED_GRACE: Duration = Duration::from_secs(2);
const SHED_RATIO: f64 = 4.0;
const SHED_LEFT_SECS: f64 = 2.0;
const BEST_AFTER: Duration = Duration::from_millis(100);
const BEST_MIN_BYTES: u64 = 256 * 1024;
const DISK_HELD_THRESHOLD: Duration = Duration::from_millis(50);
const MAX_SHEDS_PER_WORKER: u32 = 4;
const RETRY_AFTER_MAX: Duration = Duration::from_secs(60);
const BUSY_GIVE_UP: Duration = Duration::from_secs(5 * 60);
const MAX_EXPECTED_HTML_SIZE: u64 = 256 * 1024;

static GLOBAL_MAX_CONCURRENT_SEGMENTS: AtomicUsize = AtomicUsize::new(0);

pub fn set_global_max_concurrent_segments(n: usize) {
    GLOBAL_MAX_CONCURRENT_SEGMENTS.store(n, Ordering::Relaxed);
}

pub fn get_global_max_concurrent_segments() -> Option<usize> {
    let v = GLOBAL_MAX_CONCURRENT_SEGMENTS.load(Ordering::Relaxed);
    if v == 0 {
        None
    } else {
        Some(v)
    }
}

#[derive(Debug)]
pub struct DirectDownloadControl {
    pub limiter: Arc<Limiter>,
    pub sequential: Arc<AtomicBool>,
    pub keep_stream: Arc<AtomicBool>,
    pub max_connections: AtomicU32,
    pub request_cap_bytes: AtomicU64,
    pub ignore_mtime: AtomicBool,
    pub browser_final: StdMutex<Option<String>>,
    pub expected_type: StdMutex<Option<String>>,
    pub expected_size: AtomicU64,
    pub post_body: StdMutex<Option<Vec<u8>>>,
    pub post_type: StdMutex<Option<String>>,
}

impl Default for DirectDownloadControl {
    fn default() -> Self {
        Self {
            limiter: Arc::new(Limiter::new(None)),
            sequential: Arc::new(AtomicBool::new(false)),
            keep_stream: Arc::new(AtomicBool::new(false)),
            max_connections: AtomicU32::new(0),
            request_cap_bytes: AtomicU64::new(0),
            ignore_mtime: AtomicBool::new(false),
            browser_final: StdMutex::new(None),
            expected_type: StdMutex::new(None),
            expected_size: AtomicU64::new(0),
            post_body: StdMutex::new(None),
            post_type: StdMutex::new(None),
        }
    }
}

static DIRECT_CONTROLS: LazyLock<StdMutex<HashMap<u64, Arc<DirectDownloadControl>>>> =
    LazyLock::new(Default::default);

pub fn control_for(download_id: u64) -> Arc<DirectDownloadControl> {
    DIRECT_CONTROLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(download_id)
        .or_default()
        .clone()
}

pub fn get_control(download_id: u64) -> Option<Arc<DirectDownloadControl>> {
    DIRECT_CONTROLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&download_id)
        .cloned()
}

pub fn clear_control(download_id: u64) {
    DIRECT_CONTROLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&download_id);
}

pub fn set_download_speed_limit(download_id: u64, bytes_per_sec: Option<u64>) {
    control_for(download_id)
        .limiter
        .set(bytes_per_sec.filter(|v| *v > 0));
}

pub fn set_download_sequential(download_id: u64, sequential: bool) {
    control_for(download_id)
        .sequential
        .store(sequential, Ordering::Relaxed);
}

pub fn request_keep_stream(download_id: u64) {
    control_for(download_id)
        .keep_stream
        .store(true, Ordering::Relaxed);
}

fn hold_budget_bytes() -> u64 {
    static BUDGET: LazyLock<u64> = LazyLock::new(|| {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        let avail = sys.available_memory();
        if avail == 0 {
            return HOLD_STEADY_BYTES;
        }
        (avail / 8).clamp(HOLD_MIN_BYTES, HOLD_STEADY_BYTES)
    });
    *BUDGET
}

#[derive(Clone)]
pub struct HttpFetcherConfig {
    pub concurrent_segments: usize,
    pub segment_size_hint: u64,
    pub min_size_for_chunked: u64,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub max_retries_per_segment: u32,
    pub retry_backoff: Duration,
    pub steal_threshold: Duration,
    pub steal_min_chunk_size: u64,
    pub use_sidecar_resume: bool,
    pub resume_save_interval: Duration,
    pub write_buffer_bytes: usize,
    pub min_split: u64,
    pub shed_slow: bool,
    pub verify_overlap: u64,
    pub request_cap: Option<u64>,
    pub ignore_mtime: bool,
    pub zero_rtt_probe: bool,
    pub host_limits: Option<Arc<HostConnectionLimits>>,
    pub per_download_limiter: Option<Arc<Limiter>>,
    pub sequential_flag: Option<Arc<AtomicBool>>,
    pub keep_stream_flag: Option<Arc<AtomicBool>>,
    pub post_body: Option<Vec<u8>>,
    pub post_type: Option<String>,
    pub browser_final: Option<String>,
    pub expected_type: Option<String>,
    pub expected_size: Option<u64>,
}

impl Default for HttpFetcherConfig {
    fn default() -> Self {
        Self {
            concurrent_segments: DEFAULT_CONCURRENT_SEGMENTS,
            segment_size_hint: DEFAULT_SEGMENT_SIZE_HINT,
            min_size_for_chunked: DEFAULT_MIN_SIZE_FOR_CHUNKED,
            connect_timeout: Duration::from_secs(DEFAULT_CONNECT_TIMEOUT_SECS),
            read_timeout: Duration::from_secs(DEFAULT_READ_TIMEOUT_SECS),
            max_retries_per_segment: DEFAULT_MAX_RETRIES_PER_SEGMENT,
            retry_backoff: Duration::from_secs(1),
            steal_threshold: Duration::from_secs(DEFAULT_STEAL_THRESHOLD_SECS),
            steal_min_chunk_size: DEFAULT_STEAL_MIN_CHUNK_SIZE,
            use_sidecar_resume: true,
            resume_save_interval: Duration::from_secs(DEFAULT_RESUME_SAVE_INTERVAL_SECS),
            write_buffer_bytes: WRITE_BUFFER_BYTES,
            min_split: DEFAULT_MIN_SPLIT,
            shed_slow: true,
            verify_overlap: DEFAULT_VERIFY_OVERLAP,
            request_cap: None,
            ignore_mtime: false,
            zero_rtt_probe: true,
            host_limits: Some(adaptive_concurrency::host_limits()),
            per_download_limiter: None,
            sequential_flag: None,
            keep_stream_flag: None,
            post_body: None,
            post_type: None,
            browser_final: None,
            expected_type: None,
            expected_size: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeSegment {
    pub begin: u64,
    pub end: u64,
    pub downloaded: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeState {
    pub r#type: String,
    pub url_hash: String,
    pub total_bytes: u64,
    pub segments: Vec<ResumeSegment>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct HttpFetcherResult {
    pub bytes_written: u64,
}

#[cfg(test)]
fn now_unix_nanos() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default)]
struct Validators {
    etag: Option<String>,
    last_modified: Option<String>,
}

impl Validators {
    fn if_range(&self, ignore_mtime: bool) -> Option<&str> {
        if let Some(ref etag) = self.etag {
            let t = etag.trim();
            if !t.is_empty() && !t.starts_with("W/") && !t.starts_with("w/") {
                return Some(t);
            }
        }
        if !ignore_mtime {
            if let Some(ref lm) = self.last_modified {
                let t = lm.trim();
                if !t.is_empty() {
                    return Some(t);
                }
            }
        }
        None
    }
}

struct SpeedTracker {
    best_conn_bps: AtomicU64,
    disk_held_until_ms: AtomicU64,
    window_bytes: AtomicU64,
    window_started: StdMutex<Instant>,
    link_bps: AtomicU64,
}

impl SpeedTracker {
    fn new() -> Self {
        Self {
            best_conn_bps: AtomicU64::new(0),
            disk_held_until_ms: AtomicU64::new(0),
            window_bytes: AtomicU64::new(0),
            window_started: StdMutex::new(Instant::now()),
            link_bps: AtomicU64::new(0),
        }
    }

    fn note_bytes(&self, n: u64) {
        let total = self.window_bytes.fetch_add(n, Ordering::Relaxed) + n;
        let mut started = self
            .window_started
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let elapsed = started.elapsed();
        if elapsed >= Duration::from_secs(1) {
            let bps = (total as f64 / elapsed.as_secs_f64()) as u64;
            self.link_bps.fetch_max(bps, Ordering::Relaxed);
            self.window_bytes.store(0, Ordering::Relaxed);
            *started = Instant::now();
        }
    }

    fn note_conn_speed(&self, bps: u64) {
        self.best_conn_bps.fetch_max(bps, Ordering::Relaxed);
    }

    fn mark_disk_held(&self) {
        let now_ms = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.disk_held_until_ms
            .store(now_ms.saturating_add(1500), Ordering::Relaxed);
    }

    fn is_disk_held(&self) -> bool {
        let now_ms = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        now_ms < self.disk_held_until_ms.load(Ordering::Relaxed)
    }

    fn shed_bar(&self, receiving: usize) -> Option<f64> {
        if self.is_disk_held() {
            return None;
        }
        let best = self.best_conn_bps.load(Ordering::Relaxed) as f64;
        if best <= 0.0 {
            return None;
        }
        let link = self.link_bps.load(Ordering::Relaxed) as f64;
        let expected_per_conn = if link > 0.0 && receiving > 0 {
            best.min(link / receiving as f64)
        } else {
            best
        };
        let bar = expected_per_conn / SHED_RATIO;
        (bar > 1024.0).then_some(bar)
    }
}

type InFlightWrite = (
    u64,
    usize,
    crate::core::blocking::BlockingHandle<io::Result<(Vec<u8>, u64)>>,
);

struct WorkerWriter {
    file: Arc<std::fs::File>,
    in_flight_global: Arc<AtomicU64>,
    hold_budget: u64,
    batch_size: usize,
    pending_offset: u64,
    pending_upto: u64,
    pending: Vec<u8>,
    spare: Vec<u8>,
    in_flight: Option<InFlightWrite>,
}

impl WorkerWriter {
    fn new(
        file: Arc<std::fs::File>,
        in_flight_global: Arc<AtomicU64>,
        hold_budget: u64,
        batch_size: usize,
    ) -> Self {
        let batch = batch_size.clamp(64 * 1024, WRITE_MAX_BYTES);
        Self {
            file,
            in_flight_global,
            hold_budget,
            batch_size: batch,
            pending_offset: 0,
            pending_upto: 0,
            pending: Vec::with_capacity(batch),
            spare: Vec::with_capacity(batch),
            in_flight: None,
        }
    }

    fn poll_finished(
        &mut self,
        planner: &StdMutex<SegmentPlanner>,
        worker_id: WorkerId,
    ) -> anyhow::Result<Option<u64>> {
        use std::future::Future;
        use std::pin::Pin;
        use std::task::{Context, Poll, Waker};

        let Some((_, len, ref mut handle)) = self.in_flight else {
            return Ok(None);
        };
        let mut cx = Context::from_waker(Waker::noop());
        match Pin::new(handle).poll(&mut cx) {
            Poll::Pending => Ok(None),
            Poll::Ready(joined) => {
                let written_len = len as u64;
                self.in_flight = None;
                self.in_flight_global
                    .fetch_sub(written_len, Ordering::Relaxed);
                match joined {
                    Ok(Ok((mut buf, upto))) => {
                        buf.clear();
                        self.spare = buf;
                        let done_end = planner
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .commit(worker_id, upto);
                        Ok(done_end)
                    }
                    Ok(Err(e)) => Err(anyhow!("disk write failed: {}", e)),
                    Err(e) => Err(anyhow!("write task failed: {}", e)),
                }
            }
        }
    }

    async fn await_in_flight(
        &mut self,
        planner: &StdMutex<SegmentPlanner>,
        worker_id: WorkerId,
        speed: &SpeedTracker,
    ) -> anyhow::Result<Option<u64>> {
        let Some((_, len, handle)) = self.in_flight.take() else {
            return Ok(None);
        };
        planner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .disk_wait(worker_id, true);
        let started = Instant::now();
        let joined = handle.await;
        let waited = started.elapsed();
        planner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .disk_wait(worker_id, false);
        self.in_flight_global
            .fetch_sub(len as u64, Ordering::Relaxed);
        if waited >= DISK_HELD_THRESHOLD {
            speed.mark_disk_held();
        }
        let (mut buf, upto) = joined.map_err(|e| anyhow!("write task failed: {}", e))??;
        buf.clear();
        self.spare = buf;
        let done_end = planner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .commit(worker_id, upto);
        Ok(done_end)
    }

    fn dispatch_pending(&mut self) {
        if self.pending.is_empty() || self.in_flight.is_some() {
            return;
        }
        let mut buf = std::mem::take(&mut self.spare);
        buf.clear();
        std::mem::swap(&mut buf, &mut self.pending);
        let offset = self.pending_offset;
        let upto = self.pending_upto;
        let len = buf.len();
        self.in_flight_global
            .fetch_add(len as u64, Ordering::Relaxed);
        let file = Arc::clone(&self.file);
        let handle =
            crate::core::blocking::spawn_blocking(move || -> io::Result<(Vec<u8>, u64)> {
                pwrite_all(&file, offset, &buf)?;
                Ok((buf, upto))
            });
        self.in_flight = Some((upto, len, handle));
    }

    async fn push(
        &mut self,
        offset: u64,
        data: &[u8],
        planner: &StdMutex<SegmentPlanner>,
        worker_id: WorkerId,
        speed: &SpeedTracker,
    ) -> anyhow::Result<Option<u64>> {
        if data.is_empty() {
            return Ok(None);
        }
        let mut done_end = self.poll_finished(planner, worker_id)?;
        if !self.pending.is_empty() && self.pending_upto != offset {
            if let Some(d) = self.flush(planner, worker_id, speed).await? {
                done_end = Some(d);
            }
        }
        if self.pending.is_empty() {
            self.pending_offset = offset;
            self.pending_upto = offset;
        }
        self.pending.extend_from_slice(data);
        self.pending_upto += data.len() as u64;

        let over_budget = self.pending.len() >= WRITE_MAX_BYTES
            || self.in_flight_global.load(Ordering::Relaxed) >= self.hold_budget;
        if over_budget && self.in_flight.is_some() {
            if let Some(d) = self.await_in_flight(planner, worker_id, speed).await? {
                done_end = Some(d);
            }
        }
        if self.pending.len() >= self.batch_size && self.in_flight.is_none() {
            self.dispatch_pending();
        }
        Ok(done_end)
    }

    async fn flush(
        &mut self,
        planner: &StdMutex<SegmentPlanner>,
        worker_id: WorkerId,
        speed: &SpeedTracker,
    ) -> anyhow::Result<Option<u64>> {
        let mut done_end = self.await_in_flight(planner, worker_id, speed).await?;
        if !self.pending.is_empty() {
            self.dispatch_pending();
            if let Some(d) = self.await_in_flight(planner, worker_id, speed).await? {
                done_end = Some(d);
            }
        }
        Ok(done_end)
    }

    fn has_buffered(&self) -> bool {
        !self.pending.is_empty() || self.in_flight.is_some()
    }
}

pub(crate) type RedirectGuard = Arc<dyn Fn(&url::Url) -> Result<(), String> + Send + Sync>;

async fn send_request(
    req: reqwest::RequestBuilder,
    guard: Option<&RedirectGuard>,
) -> anyhow::Result<reqwest::Response> {
    let Some(guard) = guard else {
        return Ok(req.send().await?);
    };
    let (client, request) = req.build_split();
    let request = request?;
    anyhow::ensure!(
        request.method() == reqwest::Method::GET,
        "expected a confined GET"
    );
    Ok(super::redirect::send_confined(
        &client,
        reqwest::Method::GET,
        request.url().as_str(),
        request.headers().clone(),
        None,
        10,
        |hop| guard(hop),
    )
    .await?)
}

pub struct HttpFetcher {
    redirect_guard: Option<RedirectGuard>,
    client: reqwest::Client,
    url: String,
    output_path: PathBuf,
    headers: Option<reqwest::header::HeaderMap>,
    cancel: Option<CancellationToken>,
    pause_flag: Option<Arc<AtomicBool>>,
    pre_probe: Option<RemoteProbe>,
    preserve_last_modified: bool,
    download_id: Option<u64>,
    config: HttpFetcherConfig,
}

impl HttpFetcher {
    pub fn new(client: reqwest::Client, url: String, output_path: PathBuf) -> Self {
        Self {
            redirect_guard: None,
            client,
            url,
            output_path,
            headers: None,
            cancel: None,
            pause_flag: None,
            pre_probe: None,
            preserve_last_modified: false,
            download_id: None,
            config: HttpFetcherConfig::default(),
        }
    }

    pub(crate) fn with_redirect_guard(mut self, guard: RedirectGuard) -> Self {
        self.redirect_guard = Some(guard);
        self
    }

    fn headers_for(&self, target: &str) -> Option<reqwest::header::HeaderMap> {
        let headers = self.headers.as_ref()?;
        // WHY: Resumed and segmented requests can start directly at a saved CDN URL.
        if self.redirect_guard.is_some() && target != self.url {
            let same_origin = url::Url::parse(&self.url)
                .ok()
                .zip(url::Url::parse(target).ok())
                .is_some_and(|(start, next)| super::redirect::same_origin(&start, &next));
            if !same_origin {
                return Some(super::redirect::filter_cross_origin_headers(headers));
            }
        }
        Some(headers.clone())
    }

    pub fn with_headers(mut self, headers: reqwest::header::HeaderMap) -> Self {
        self.headers = Some(headers);
        self
    }

    pub fn with_cancel(mut self, cancel: CancellationToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    pub fn with_pause_flag(mut self, pause_flag: Arc<AtomicBool>) -> Self {
        self.pause_flag = Some(pause_flag);
        self
    }

    pub fn with_probe(mut self, probe: RemoteProbe) -> Self {
        self.pre_probe = Some(probe);
        self
    }

    pub fn with_preserve_last_modified(mut self, preserve: bool) -> Self {
        self.preserve_last_modified = preserve;
        self
    }

    pub fn with_download_id(mut self, id: u64) -> Self {
        self.download_id = Some(id);
        self
    }

    pub fn with_host_limits(mut self, limits: Arc<HostConnectionLimits>) -> Self {
        self.config.host_limits = Some(limits);
        self
    }

    pub fn with_config(mut self, config: HttpFetcherConfig) -> Self {
        self.config = config;
        self
    }

    fn is_paused(&self) -> bool {
        self.pause_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
    }

    fn effective_config(&self) -> HttpFetcherConfig {
        let mut cfg = self.config.clone();
        let active_id = self.download_id.or_else(|| {
            crate::core::log_hook::CURRENT_DOWNLOAD_ID
                .try_with(|id| *id)
                .ok()
        });
        if let Some(id) = active_id {
            if let Some(ctrl) = get_control(id) {
                if cfg.per_download_limiter.is_none() {
                    cfg.per_download_limiter = Some(Arc::clone(&ctrl.limiter));
                }
                if cfg.sequential_flag.is_none() {
                    cfg.sequential_flag = Some(Arc::clone(&ctrl.sequential));
                }
                if cfg.keep_stream_flag.is_none() {
                    cfg.keep_stream_flag = Some(Arc::clone(&ctrl.keep_stream));
                }
                let mc = ctrl.max_connections.load(Ordering::Relaxed);
                if mc > 0 {
                    cfg.concurrent_segments = mc.clamp(1, 32) as usize;
                }
                let rcap = ctrl.request_cap_bytes.load(Ordering::Relaxed);
                if rcap > 0 && cfg.request_cap.is_none() {
                    cfg.request_cap = Some(rcap);
                }
                if ctrl.ignore_mtime.load(Ordering::Relaxed) {
                    cfg.ignore_mtime = true;
                }
                if cfg.browser_final.is_none() {
                    cfg.browser_final = ctrl
                        .browser_final
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                }
                if cfg.expected_type.is_none() {
                    cfg.expected_type = ctrl
                        .expected_type
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                }
                let esize = ctrl.expected_size.load(Ordering::Relaxed);
                if esize > 0 && cfg.expected_size.is_none() {
                    cfg.expected_size = Some(esize);
                }
                if cfg.post_body.is_none() {
                    cfg.post_body = ctrl
                        .post_body
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                }
                if cfg.post_type.is_none() {
                    cfg.post_type = ctrl
                        .post_type
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .clone();
                }
            }
        }
        cfg
    }

    pub async fn download(
        &self,
        progress_tx: mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let cfg = self.effective_config();
        let part_path = part_path_for(&self.output_path);
        if let Some(parent) = self.output_path.parent() {
            tokio::fs::create_dir_all(parent).await.ok();
        }
        let resume_path = sidecar_path_for(&part_path);
        let url_hash_val = url_hash(&self.url);

        if cfg.use_sidecar_resume {
            if let Some(saved) = load_resume_state(&resume_path) {
                if saved.url_hash == url_hash_val {
                    if saved.r#type == "http_segmented" && saved.total_bytes > 0 {
                        let part_matches = tokio::fs::metadata(&part_path)
                            .await
                            .is_ok_and(|m| m.len() == saved.total_bytes);
                        let saved_segs = resume_segments_to_saved(&saved.segments);
                        if part_matches {
                            if let Ok(planner) = SegmentPlanner::resume(
                                saved.total_bytes,
                                cfg.min_split,
                                &saved_segs,
                            ) {
                                let eff_url =
                                    saved.final_url.as_deref().unwrap_or(&self.url).to_string();
                                let validators = Validators {
                                    etag: saved.etag.clone(),
                                    last_modified: saved.last_modified.clone(),
                                };
                                match self
                                    .run_chunked_planner(
                                        &eff_url,
                                        &part_path,
                                        saved.total_bytes,
                                        planner,
                                        None,
                                        validators.clone(),
                                        &resume_path,
                                        &url_hash_val,
                                        &cfg,
                                        &progress_tx,
                                    )
                                    .await
                                {
                                    Ok(()) => {
                                        return self
                                            .finalize_chunked(
                                                &part_path,
                                                &resume_path,
                                                saved.total_bytes,
                                                validators.last_modified.as_deref(),
                                                &cfg,
                                                &progress_tx,
                                            )
                                            .await;
                                    }
                                    Err(e) if e.downcast_ref::<FileChanged>().is_some() => {
                                        tracing::warn!(
                                            "[http_fetcher] remote file changed on resume; restarting fresh"
                                        );
                                        let _ = tokio::fs::remove_file(&part_path).await;
                                        let _ = tokio::fs::remove_file(&resume_path).await;
                                    }
                                    Err(e) => return Err(e),
                                }
                            }
                        }
                    } else if saved.r#type == "http_streaming" {
                        let existing_len = tokio::fs::metadata(&part_path)
                            .await
                            .map(|m| m.len())
                            .unwrap_or(0);
                        if existing_len > 0 {
                            let eff_url = saved.final_url.as_deref().unwrap_or(&self.url);
                            let validators = Validators {
                                etag: saved.etag.clone(),
                                last_modified: saved.last_modified.clone(),
                            };
                            return self
                                .download_streaming_resumable(
                                    eff_url,
                                    &part_path,
                                    &resume_path,
                                    &url_hash_val,
                                    existing_len,
                                    &validators,
                                    &cfg,
                                    &progress_tx,
                                )
                                .await;
                        }
                    }
                }
            }
        }

        if let Some(remote) = &self.pre_probe {
            return self
                .download_with_probe(
                    remote,
                    &part_path,
                    &resume_path,
                    &url_hash_val,
                    &cfg,
                    &progress_tx,
                )
                .await;
        }

        if cfg.zero_rtt_probe {
            return self
                .download_zero_rtt(&part_path, &resume_path, &url_hash_val, &cfg, &progress_tx)
                .await;
        }

        let remote = self.probe().await?;
        self.download_with_probe(
            &remote,
            &part_path,
            &resume_path,
            &url_hash_val,
            &cfg,
            &progress_tx,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_with_probe(
        &self,
        remote: &RemoteProbe,
        part_path: &Path,
        resume_path: &Path,
        url_hash_val: &str,
        cfg: &HttpFetcherConfig,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let effective_url = remote.final_url.as_deref().unwrap_or(&self.url);
        let validators = Validators {
            etag: remote.etag.clone(),
            last_modified: remote.last_modified.clone(),
        };

        let total = match remote.content_length {
            Some(t) if t > 0 => t,
            _ => {
                return self
                    .download_streaming_resumable(
                        effective_url,
                        part_path,
                        resume_path,
                        url_hash_val,
                        0,
                        &validators,
                        cfg,
                        progress_tx,
                    )
                    .await;
            }
        };

        if !remote.accept_ranges || total < cfg.min_size_for_chunked || cfg.concurrent_segments <= 1
        {
            return self
                .download_streaming_resumable(
                    effective_url,
                    part_path,
                    resume_path,
                    url_hash_val,
                    0,
                    &validators,
                    cfg,
                    progress_tx,
                )
                .await;
        }

        ensure_part_file(part_path, total).await?;
        let mut planner = SegmentPlanner::new(total, cfg.min_split);
        planner.set_preempt_after(PREEMPT_MIN);
        planner.set_stall_after(STALL_AFTER);
        let initial_conns = compute_initial_workers(total, cfg, effective_url);
        planner.spread(initial_conns);

        self.run_chunked_planner(
            effective_url,
            part_path,
            total,
            planner,
            None,
            validators.clone(),
            resume_path,
            url_hash_val,
            cfg,
            progress_tx,
        )
        .await?;

        self.finalize_chunked(
            part_path,
            resume_path,
            total,
            validators.last_modified.as_deref(),
            cfg,
            progress_tx,
        )
        .await
    }

    async fn download_zero_rtt(
        &self,
        part_path: &Path,
        resume_path: &Path,
        url_hash_val: &str,
        cfg: &HttpFetcherConfig,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let mut target_url = self.url.clone();
        let mut use_post = cfg.post_body.is_some();
        let mut tried_browser_final = false;
        let cap = cfg.request_cap.filter(|c| *c > 0 && !use_post);

        let (resp, ttfb) = loop {
            if self.is_paused() {
                return Err(DownloadPaused.into());
            }
            if self
                .cancel
                .as_ref()
                .is_some_and(CancellationToken::is_cancelled)
            {
                return Err(anyhow!("Download cancelled"));
            }

            let req = self.build_request(
                &target_url,
                if use_post {
                    cfg.post_body.clone()
                } else {
                    None
                },
                if use_post {
                    cfg.post_type.as_deref()
                } else {
                    None
                },
                cap.map(|c| (0, c.saturating_sub(1))),
                None,
                tried_browser_final,
            );
            let started = Instant::now();
            let resp = match tokio::time::timeout(
                cfg.connect_timeout,
                send_request(req, self.redirect_guard.as_ref()),
            )
            .await
            {
                Ok(Ok(r)) => r,
                Ok(Err(e)) => {
                    if !tried_browser_final {
                        if let Some(ref bf) = cfg.browser_final {
                            if bf != &target_url {
                                tried_browser_final = true;
                                target_url = bf.clone();
                                use_post = false;
                                continue;
                            }
                        }
                    }
                    return Err(anyhow!("connect failed: {}", e));
                }
                Err(_) => {
                    return Err(anyhow!(
                        "unreachable: connect timed out after {:?}",
                        cfg.connect_timeout
                    ));
                }
            };
            let ttfb = started.elapsed();

            if resp.headers().contains_key("cf-mitigated") {
                return Err(anyhow!("HTTP 403 blocked by challenge (cf-mitigated)"));
            }

            let status = resp.status();
            let looks_like_wrong_page = expects_other_file(
                resp.headers(),
                cfg.expected_type.as_deref(),
                cfg.expected_size,
            );

            if (!status.is_success() || looks_like_wrong_page)
                && !tried_browser_final
                && (matches!(status.as_u16(), 401 | 403 | 404 | 410) || looks_like_wrong_page)
            {
                if let Some(ref bf) = cfg.browser_final {
                    if bf != &target_url {
                        tried_browser_final = true;
                        target_url = bf.clone();
                        use_post = false;
                        continue;
                    }
                }
            }

            if looks_like_wrong_page {
                return Err(anyhow!("Server returned HTML instead of media"));
            }

            if is_busy_status(status) {
                return Err(ServerBusy {
                    status: status.as_u16(),
                    retry_after: resp
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .map(|v| v.chars().take(64).collect()),
                }
                .into());
            }

            if !status.is_success() {
                return Err(anyhow!("HTTP {} downloading {}", status, self.url));
            }

            break (resp, ttfb);
        };

        let final_url = resp.url().to_string();
        let headers = resp.headers().clone();
        let total = if resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
            content_range_total(&headers).or_else(|| header_content_length(&headers))
        } else {
            header_content_length(&headers).or_else(|| resp.content_length().filter(|n| *n > 0))
        };
        let accept_ranges_hdr = headers
            .get(reqwest::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.to_ascii_lowercase());
        let explicit_no_ranges = accept_ranges_hdr
            .as_deref()
            .is_some_and(|v| v.contains("none"));
        let confirmed_ranges = resp.status() == reqwest::StatusCode::PARTIAL_CONTENT
            || accept_ranges_hdr
                .as_deref()
                .is_some_and(|v| v.contains("bytes"));
        let validators = Validators {
            etag: strong_etag(&headers),
            last_modified: headers
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string),
        };

        let can_parallel = total.is_some_and(|t| t >= cfg.min_size_for_chunked)
            && cfg.concurrent_segments > 1
            && !explicit_no_ranges
            && (!use_post || confirmed_ranges);

        if !can_parallel {
            return self
                .stream_from_response(
                    resp,
                    &final_url,
                    part_path,
                    resume_path,
                    url_hash_val,
                    0,
                    total,
                    &validators,
                    cfg,
                    progress_tx,
                )
                .await;
        }

        let total = total.unwrap();
        ensure_part_file(part_path, total).await?;

        let mut planner = SegmentPlanner::new(total, cfg.min_split);
        let preempt = (ttfb.saturating_mul(2)).max(PREEMPT_MIN);
        planner.set_preempt_after(preempt);
        planner.set_stall_after(STALL_AFTER);
        if cfg
            .sequential_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
        {
            planner.set_sequential(true);
        }
        let _ = planner.assign(0, None);
        let initial_conns = compute_initial_workers(total, cfg, &final_url);
        planner.spread(initial_conns);

        let initial_conn0 = InitialConnection0 {
            resp,
            is_open_ended_get: cap.is_none(),
        };

        self.run_chunked_planner(
            &final_url,
            part_path,
            total,
            planner,
            Some(initial_conn0),
            validators.clone(),
            resume_path,
            url_hash_val,
            cfg,
            progress_tx,
        )
        .await?;

        self.finalize_chunked(
            part_path,
            resume_path,
            total,
            validators.last_modified.as_deref(),
            cfg,
            progress_tx,
        )
        .await
    }

    async fn finalize_chunked(
        &self,
        part_path: &Path,
        resume_path: &Path,
        total: u64,
        last_modified: Option<&str>,
        cfg: &HttpFetcherConfig,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        tokio::fs::rename(part_path, &self.output_path)
            .await
            .map_err(|e| anyhow!("rename .part to final failed: {}", e))?;
        if cfg.use_sidecar_resume {
            let _ = tokio::fs::remove_file(resume_path).await;
        }
        if self.preserve_last_modified {
            if let Some(lm) = last_modified {
                apply_last_modified(&self.output_path, lm);
            }
        }
        let _ = progress_tx.send(ProgressUpdate::percent(100.0)).await;
        let bytes = tokio::fs::metadata(&self.output_path)
            .await
            .map(|m| m.len())
            .unwrap_or(total);
        Ok(HttpFetcherResult {
            bytes_written: bytes,
        })
    }

    fn build_request(
        &self,
        target_url: &str,
        post_body: Option<Vec<u8>>,
        post_type: Option<&str>,
        range: Option<(u64, u64)>,
        if_range: Option<&str>,
        cross_site_scoped: bool,
    ) -> reqwest::RequestBuilder {
        let mut req = if let Some(body) = post_body {
            let mut r = self.client.post(target_url).body(body);
            if let Some(ct) = post_type {
                r = r.header(reqwest::header::CONTENT_TYPE, ct);
            }
            r
        } else {
            self.client.get(target_url)
        };
        if let Some(mut cleaned) = self.headers_for(target_url) {
            cleaned.remove(reqwest::header::RANGE);
            if cross_site_scoped {
                let orig_host = url::Url::parse(&self.url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_ascii_lowercase));
                let dest_host = url::Url::parse(target_url)
                    .ok()
                    .and_then(|u| u.host_str().map(str::to_ascii_lowercase));
                if orig_host != dest_host {
                    cleaned.remove(reqwest::header::AUTHORIZATION);
                    cleaned.remove(reqwest::header::COOKIE);
                }
            }
            req = req.headers(cleaned);
        }
        if let Some((start, end)) = range {
            req = req.header(reqwest::header::RANGE, format!("bytes={}-{}", start, end));
        }
        if let Some(ir) = if_range {
            req = req.header(reqwest::header::IF_RANGE, ir);
        }
        req.header(reqwest::header::ACCEPT_ENCODING, "identity")
    }

    async fn probe(&self) -> anyhow::Result<RemoteProbe> {
        let remote = probe_remote(
            &self.client,
            &self.url,
            self.headers.as_ref(),
            self.config.connect_timeout * 2,
        )
        .await?;
        tracing::debug!(
            "[http_fetcher] probe: length={:?} ranges={} via={}",
            remote.content_length,
            remote.accept_ranges,
            remote.method
        );
        Ok(remote)
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_streaming_resumable(
        &self,
        effective_url: &str,
        part_path: &Path,
        resume_path: &Path,
        url_hash_val: &str,
        resume_offset: u64,
        validators: &Validators,
        cfg: &HttpFetcherConfig,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let mut req = self.client.get(effective_url);
        if let Some(mut headers) = self.headers_for(effective_url) {
            headers.remove(reqwest::header::RANGE);
            req = req.headers(headers);
        }
        if resume_offset > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={}-", resume_offset));
            if let Some(ir) = validators.if_range(cfg.ignore_mtime) {
                req = req.header(reqwest::header::IF_RANGE, ir);
            }
        }
        req = req.header(reqwest::header::ACCEPT_ENCODING, "identity");

        let resp = tokio::time::timeout(
            cfg.connect_timeout,
            send_request(req, self.redirect_guard.as_ref()),
        )
        .await
        .map_err(|_| anyhow!("connect timeout"))??;

        if resp.headers().contains_key("cf-mitigated") {
            return Err(anyhow!("HTTP 403 blocked by challenge (cf-mitigated)"));
        }
        if is_busy_status(resp.status()) {
            return Err(ServerBusy {
                status: resp.status().as_u16(),
                retry_after: resp
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .map(|v| v.chars().take(64).collect()),
            }
            .into());
        }
        if !resp.status().is_success() {
            return Err(anyhow!("HTTP {} downloading {}", resp.status(), self.url));
        }

        let (start_offset, total) =
            if resume_offset > 0 && resp.status() == reqwest::StatusCode::PARTIAL_CONTENT {
                let total = content_range_total(resp.headers())
                    .or_else(|| header_content_length(resp.headers()).map(|l| l + resume_offset));
                (resume_offset, total)
            } else {
                let total = header_content_length(resp.headers())
                    .or_else(|| resp.content_length().filter(|n| *n > 0));
                (0, total)
            };

        let merged_validators = Validators {
            etag: strong_etag(resp.headers()).or_else(|| validators.etag.clone()),
            last_modified: resp
                .headers()
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(str::to_string)
                .or_else(|| validators.last_modified.clone()),
        };
        let final_url = resp.url().to_string();

        self.stream_from_response(
            resp,
            &final_url,
            part_path,
            resume_path,
            url_hash_val,
            start_offset,
            total,
            &merged_validators,
            cfg,
            progress_tx,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn stream_from_response(
        &self,
        resp: reqwest::Response,
        final_url: &str,
        part_path: &Path,
        resume_path: &Path,
        url_hash_val: &str,
        start_offset: u64,
        total: Option<u64>,
        validators: &Validators,
        cfg: &HttpFetcherConfig,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let write_buf_bytes = if cfg!(test) {
            cfg.write_buffer_bytes
        } else {
            crate::core::hardware_profile::write_buffer_bytes_for_path(part_path)
        };
        let raw_file = if start_offset > 0 {
            let mut f = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(part_path)
                .await?;
            tokio::io::AsyncSeekExt::seek(&mut f, std::io::SeekFrom::Start(start_offset)).await?;
            f.set_len(start_offset).await?;
            f
        } else {
            tokio::fs::File::create(part_path).await?
        };
        let mut file = tokio::io::BufWriter::with_capacity(write_buf_bytes, raw_file);
        let mut downloaded: u64 = start_offset;
        let mut stream = resp.bytes_stream();

        let mut last_emit = Instant::now();
        let mut anchor_bytes = downloaded;
        let mut anchor_time = Instant::now();
        let mut speed_ema: f64 = 0.0;
        let mut kept_early = false;

        loop {
            if cfg
                .keep_stream_flag
                .as_ref()
                .is_some_and(|f| f.load(Ordering::Relaxed))
            {
                kept_early = true;
                break;
            }
            if self.is_paused() {
                file.flush().await?;
                drop(file);
                if cfg.use_sidecar_resume && downloaded > 0 {
                    let state = ResumeState {
                        r#type: "http_streaming".to_string(),
                        url_hash: url_hash_val.to_string(),
                        total_bytes: total.unwrap_or(0),
                        segments: vec![ResumeSegment {
                            begin: 0,
                            end: total.unwrap_or(downloaded).saturating_sub(1),
                            downloaded,
                        }],
                        etag: validators.etag.clone(),
                        last_modified: validators.last_modified.clone(),
                        final_url: Some(final_url.to_string()),
                    };
                    let _ = save_resume_state(resume_path, &state).await;
                }
                return Err(DownloadPaused.into());
            }
            if self
                .cancel
                .as_ref()
                .is_some_and(CancellationToken::is_cancelled)
            {
                return Err(anyhow!("Download cancelled"));
            }

            let step_timeout = cfg.read_timeout.min(LOOK_UP_EVERY);
            let mut silent_for = Duration::ZERO;
            let next_item = loop {
                if cfg
                    .keep_stream_flag
                    .as_ref()
                    .is_some_and(|f| f.load(Ordering::Relaxed))
                {
                    kept_early = true;
                    break Ok(None);
                }
                if self.is_paused() {
                    file.flush().await?;
                    drop(file);
                    if cfg.use_sidecar_resume && downloaded > 0 {
                        let state = ResumeState {
                            r#type: "http_streaming".to_string(),
                            url_hash: url_hash_val.to_string(),
                            total_bytes: total.unwrap_or(0),
                            segments: vec![ResumeSegment {
                                begin: 0,
                                end: total.unwrap_or(downloaded).saturating_sub(1),
                                downloaded,
                            }],
                            etag: validators.etag.clone(),
                            last_modified: validators.last_modified.clone(),
                            final_url: Some(final_url.to_string()),
                        };
                        let _ = save_resume_state(resume_path, &state).await;
                    }
                    return Err(DownloadPaused.into());
                }
                if self
                    .cancel
                    .as_ref()
                    .is_some_and(CancellationToken::is_cancelled)
                {
                    return Err(anyhow!("Download cancelled"));
                }
                match tokio::time::timeout(step_timeout, stream.next()).await {
                    Ok(item) => break Ok(item),
                    Err(_) => {
                        silent_for += step_timeout;
                        if silent_for >= cfg.read_timeout {
                            break Err(anyhow!("read timed out after {:?}", cfg.read_timeout));
                        }
                    }
                }
            };

            match next_item {
                Ok(Some(Ok(chunk))) => {
                    if let Some(ref lim) = cfg.per_download_limiter {
                        lim.acquire_cancellable(chunk.len() as u64, self.cancel.as_ref())
                            .await;
                    }
                    bandwidth_limiter::throttle(chunk.len(), self.cancel.as_ref()).await;
                    file.write_all(&chunk).await?;
                    downloaded += chunk.len() as u64;
                    if last_emit.elapsed() >= Duration::from_millis(250) {
                        let elapsed = anchor_time.elapsed().as_secs_f64();
                        if elapsed >= 0.3 {
                            let instant =
                                (downloaded.saturating_sub(anchor_bytes)) as f64 / elapsed;
                            speed_ema = if speed_ema > 0.0 {
                                speed_ema * 0.6 + instant * 0.4
                            } else {
                                instant
                            };
                            anchor_bytes = downloaded;
                            anchor_time = Instant::now();
                        }
                        let speed = (speed_ema > 0.0).then_some(speed_ema);
                        let (pct, eta) = match total.filter(|t| *t > 0) {
                            Some(t) => {
                                let p = ((downloaded as f64 / t as f64) * 100.0).min(99.9);
                                let e = speed.and_then(|s| {
                                    (s > 0.0 && t > downloaded)
                                        .then(|| ((t - downloaded) as f64 / s) as u64)
                                });
                                (p, e)
                            }
                            None => (
                                ((downloaded as f64 / (downloaded as f64 + 500_000.0)) * 100.0)
                                    .min(95.0),
                                None,
                            ),
                        };
                        let _ = progress_tx
                            .send(ProgressUpdate::rich(
                                pct,
                                Some(downloaded),
                                total.filter(|t| *t > 0),
                                speed,
                                eta,
                            ))
                            .await;
                        last_emit = Instant::now();
                    }
                }
                Ok(Some(Err(e))) => {
                    let _ = file.flush().await;
                    return Err(anyhow!("stream error: {}", e));
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = file.flush().await;
                    return Err(e);
                }
            }
        }

        file.flush().await?;
        drop(file);

        if !kept_early {
            if let Some(expected) = total {
                if expected > 0 && downloaded < expected {
                    return Err(anyhow!(
                        "incomplete stream: {} of {} bytes",
                        downloaded,
                        expected
                    ));
                }
            }
        }

        tokio::fs::rename(part_path, &self.output_path).await?;
        if cfg.use_sidecar_resume {
            let _ = tokio::fs::remove_file(resume_path).await;
        }
        if self.preserve_last_modified {
            if let Some(lm) = validators.last_modified.as_deref() {
                apply_last_modified(&self.output_path, lm);
            }
        }
        let _ = progress_tx.send(ProgressUpdate::percent(100.0)).await;
        Ok(HttpFetcherResult {
            bytes_written: downloaded,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_chunked_planner(
        &self,
        effective_url: &str,
        part_path: &Path,
        total: u64,
        planner: SegmentPlanner,
        initial_conn0: Option<InitialConnection0>,
        validators: Validators,
        resume_path: &Path,
        url_hash_val: &str,
        cfg: &HttpFetcherConfig,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<()> {
        let planner = Arc::new(StdMutex::new(planner));
        let shared_file = Arc::new(
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(part_path)?,
        );

        let cancel = self.cancel.clone().unwrap_or_default().child_token();
        let speed_tracker = Arc::new(SpeedTracker::new());
        let in_flight_global = Arc::new(AtomicU64::new(0));
        let hold_budget = hold_budget_bytes();

        let progress_pump = {
            let planner = Arc::clone(&planner);
            let progress_tx = progress_tx.clone();
            let cancel = cancel.clone();
            tokio::spawn(async move {
                let mut last_emit = Instant::now() - Duration::from_secs(1);
                let mut anchor_bytes = 0u64;
                let mut anchor_time = Instant::now();
                let mut speed_ema: f64 = 0.0;
                let mut anchor_init = false;
                loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    let (dl, seg_progress): (u64, Vec<SegmentProgress>) = {
                        let p = planner.lock().unwrap_or_else(|e| e.into_inner());
                        let mut spans = Vec::with_capacity(p.segments().len());
                        for s in p.segments() {
                            spans.push(SegmentProgress {
                                begin: s.start,
                                downloaded: s.cursor.saturating_sub(s.start),
                                end: s.end.saturating_sub(1),
                            });
                        }
                        (p.downloaded(), spans)
                    };
                    if !anchor_init {
                        anchor_bytes = dl;
                        anchor_time = Instant::now();
                        anchor_init = true;
                    }
                    if last_emit.elapsed() >= Duration::from_millis(200) {
                        let elapsed = anchor_time.elapsed().as_secs_f64();
                        if elapsed >= 0.35 {
                            let instant = (dl.saturating_sub(anchor_bytes)) as f64 / elapsed;
                            speed_ema = if speed_ema > 0.0 {
                                speed_ema * 0.6 + instant * 0.4
                            } else {
                                instant
                            };
                            anchor_bytes = dl;
                            anchor_time = Instant::now();
                        }
                        let speed = (speed_ema > 0.0).then_some(speed_ema);
                        let pct = ((dl as f64 / total as f64) * 100.0).min(99.9);
                        let eta = speed.and_then(|s| {
                            (s > 0.0 && total > dl).then(|| ((total - dl) as f64 / s) as u64)
                        });
                        let mut update =
                            ProgressUpdate::rich(pct, Some(dl), Some(total), speed, eta);
                        update.segments = Some(seg_progress);
                        let _ = progress_tx.send(update).await;
                        last_emit = Instant::now();
                    }
                }
            })
        };

        let resume_pump = if cfg.use_sidecar_resume {
            let planner = Arc::clone(&planner);
            let resume_path = resume_path.to_path_buf();
            let url_hash_s = url_hash_val.to_string();
            let final_url_s = effective_url.to_string();
            let validators = validators.clone();
            let cancel = cancel.clone();
            let interval = cfg.resume_save_interval;
            Some(tokio::spawn(async move {
                loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    tokio::time::sleep(interval).await;
                    let saved = {
                        let p = planner.lock().unwrap_or_else(|e| e.into_inner());
                        saved_to_resume_segments(&p.save())
                    };
                    let state = ResumeState {
                        r#type: "http_segmented".to_string(),
                        url_hash: url_hash_s.clone(),
                        total_bytes: total,
                        segments: saved,
                        etag: validators.etag.clone(),
                        last_modified: validators.last_modified.clone(),
                        final_url: Some(final_url_s.clone()),
                    };
                    if let Err(e) = save_resume_state(&resume_path, &state).await {
                        tracing::trace!("[http_fetcher] resume save failed: {}", e);
                    }
                }
            }))
        } else {
            None
        };

        let worker_count = compute_initial_workers(total, cfg, effective_url) as usize;
        let url_arc = Arc::new(effective_url.to_string());
        let parsed_url = url::Url::parse(effective_url).ok();
        let host_key = parsed_url
            .as_ref()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
            .unwrap_or_default();
        let server_key = parsed_url
            .as_ref()
            .map(server_of)
            .unwrap_or_else(|| host_key.clone());

        let mut effective_cfg = cfg.clone();
        if !cfg!(test) {
            effective_cfg.write_buffer_bytes =
                crate::core::hardware_profile::write_buffer_bytes_for_path(part_path);
        }

        let mut conn0_slot = initial_conn0;
        let mut tasks = Vec::with_capacity(worker_count);
        for idx in 0..worker_count {
            let worker_id = idx as WorkerId;
            let ctx = WorkerCtx {
                worker_id,
                client: self.client.clone(),
                url: Arc::clone(&url_arc),
                host_key: host_key.clone(),
                server_key: server_key.clone(),
                headers: self.headers_for(effective_url),
                redirect_guard: self.redirect_guard.clone(),
                shared_file: Arc::clone(&shared_file),
                planner: Arc::clone(&planner),
                validators: validators.clone(),
                cancel: cancel.clone(),
                pause_flag: self.pause_flag.clone(),
                cfg: effective_cfg.clone(),
                speed: Arc::clone(&speed_tracker),
                in_flight_global: Arc::clone(&in_flight_global),
                hold_budget,
                initial_conn0: if idx == 0 { conn0_slot.take() } else { None },
            };
            tasks.push(tokio::spawn(async move { chunked_worker_loop(ctx).await }));
        }

        let mut first_err: Option<anyhow::Error> = None;
        for t in tasks {
            match t.await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                    cancel.cancel();
                }
                Err(e) => {
                    if first_err.is_none() {
                        first_err = Some(anyhow!("worker task panicked: {:?}", e));
                    }
                    cancel.cancel();
                }
            }
        }

        progress_pump.abort();
        if let Some(p) = resume_pump {
            p.abort();
        }
        let _ = progress_pump.await;

        let sync_file = Arc::clone(&shared_file);
        let _ = crate::core::blocking::spawn_blocking(move || sync_file.sync_data()).await;

        if self.is_paused() || first_err.as_ref().is_some_and(is_paused_error) {
            if cfg.use_sidecar_resume {
                let saved = {
                    let p = planner.lock().unwrap_or_else(|e| e.into_inner());
                    saved_to_resume_segments(&p.save())
                };
                let state = ResumeState {
                    r#type: "http_segmented".to_string(),
                    url_hash: url_hash_val.to_string(),
                    total_bytes: total,
                    segments: saved,
                    etag: validators.etag.clone(),
                    last_modified: validators.last_modified.clone(),
                    final_url: Some(effective_url.to_string()),
                };
                let _ = save_resume_state(resume_path, &state).await;
            }
            return Err(DownloadPaused.into());
        }

        if let Some(e) = first_err {
            return Err(e);
        }

        let complete = planner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_complete();
        if !complete {
            return Err(anyhow!("not all segments completed"));
        }
        let actual = tokio::fs::metadata(part_path).await?.len();
        if actual != total {
            return Err(anyhow!(
                "size mismatch: expected {} bytes, got {}",
                total,
                actual
            ));
        }

        Ok(())
    }
}

struct InitialConnection0 {
    resp: reqwest::Response,
    is_open_ended_get: bool,
}

struct WorkerCtx {
    redirect_guard: Option<RedirectGuard>,
    worker_id: WorkerId,
    client: reqwest::Client,
    url: Arc<String>,
    host_key: String,
    server_key: String,
    headers: Option<reqwest::header::HeaderMap>,
    shared_file: Arc<std::fs::File>,
    planner: Arc<StdMutex<SegmentPlanner>>,
    validators: Validators,
    cancel: CancellationToken,
    pause_flag: Option<Arc<AtomicBool>>,
    cfg: HttpFetcherConfig,
    speed: Arc<SpeedTracker>,
    in_flight_global: Arc<AtomicU64>,
    hold_budget: u64,
    initial_conn0: Option<InitialConnection0>,
}

fn compute_initial_workers(total: u64, cfg: &HttpFetcherConfig, url: &str) -> u32 {
    let mut cap = cfg.concurrent_segments.clamp(1, 32) as u32;
    if let Some(ref limits) = cfg.host_limits {
        if let Ok(u) = url::Url::parse(url) {
            if let Some(h) = u.host_str() {
                if let Some(learned) = limits.cap(&h.to_ascii_lowercase()) {
                    cap = cap.min(learned.max(1));
                }
            }
        }
    }
    let by_size = (total / INITIAL_PIECE_BYTES).max(1).min(u32::MAX as u64) as u32;
    cap.min(by_size).max(1)
}

enum SegmentOutcome {
    Finished(u64),
    Lost,
    Reconnect,
    Retire,
    FileChanged,
    NoRangesSingle,
    Busy(u16, Option<Duration>),
    Retryable(anyhow::Error),
    Fatal(anyhow::Error),
}

async fn chunked_worker_loop(mut ctx: WorkerCtx) -> anyhow::Result<()> {
    let mut writer = WorkerWriter::new(
        Arc::clone(&ctx.shared_file),
        Arc::clone(&ctx.in_flight_global),
        ctx.hold_budget,
        ctx.cfg.write_buffer_bytes,
    );
    let mut after: Option<u64> = None;
    let mut consecutive_failures: u32 = 0;
    let mut sheds: u32 = 0;
    let mut busy_tries: u32 = 0;
    let mut busy_alone_since: Option<Instant> = None;

    if let Some(init0) = ctx.initial_conn0.take() {
        let end = {
            ctx.planner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .end_of(ctx.worker_id)
                .unwrap_or(0)
        };
        let outcome = stream_into_planner(
            &ctx,
            &mut writer,
            init0.resp,
            0,
            end,
            0,
            init0.is_open_ended_get,
            &mut sheds,
        )
        .await;
        match outcome {
            SegmentOutcome::Finished(done_end) => {
                after = Some(done_end);
                consecutive_failures = 0;
            }
            SegmentOutcome::Lost | SegmentOutcome::Reconnect => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
            }
            SegmentOutcome::Retire => return Ok(()),
            SegmentOutcome::FileChanged => return Err(FileChanged.into()),
            SegmentOutcome::Fatal(e) => return Err(e),
            SegmentOutcome::Retryable(_)
            | SegmentOutcome::Busy(..)
            | SegmentOutcome::NoRangesSingle => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                consecutive_failures += 1;
            }
        }
    }

    loop {
        if ctx
            .pause_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
        {
            let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
            ctx.planner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .release(ctx.worker_id);
            return Err(DownloadPaused.into());
        }
        if ctx.cancel.is_cancelled() {
            ctx.planner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .release(ctx.worker_id);
            return Ok(());
        }

        if let Some(ref limits) = ctx.cfg.host_limits {
            if let Some(cap) = limits.cap(&ctx.host_key) {
                if ctx.worker_id >= cap {
                    ctx.planner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .release(ctx.worker_id);
                    return Ok(());
                }
            }
        }

        let assignment = {
            let mut p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(ref seq) = ctx.cfg.sequential_flag {
                let want_seq = seq.load(Ordering::Relaxed);
                if want_seq != p.is_sequential() {
                    p.set_sequential(want_seq);
                }
            }
            if p.is_complete() {
                return Ok(());
            }
            p.assign(ctx.worker_id, after)
                .or_else(|| p.take_stalled(ctx.worker_id))
        };

        let Some(assignment) = assignment else {
            let active = {
                let p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
                if p.is_complete() {
                    return Ok(());
                }
                p.active_workers()
            };
            if active == 0 {
                return Ok(());
            }
            tokio::select! {
                () = ctx.cancel.cancelled() => return Ok(()),
                () = tokio::time::sleep(IDLE_LOOK) => continue,
            }
        };

        let cap = ctx
            .cfg
            .request_cap
            .filter(|c| *c > 0 && ctx.cfg.post_body.is_none());
        let overlap = if assignment.written > 0 && ctx.cfg.verify_overlap > 0 {
            assignment.written.min(ctx.cfg.verify_overlap)
        } else {
            0
        };
        let req_start = assignment.from - overlap;
        let req_end_excl = match cap {
            Some(c) => (assignment.from.saturating_add(c)).min(assignment.to),
            None => assignment.to,
        };
        if req_end_excl <= assignment.from {
            after = Some(assignment.to);
            continue;
        }
        let req_end_incl = req_end_excl - 1;

        let outcome = fetch_and_stream_range(
            &ctx,
            &mut writer,
            assignment.from,
            req_start,
            req_end_incl,
            req_end_excl,
            assignment.to,
            overlap,
            &mut sheds,
        )
        .await;

        match outcome {
            SegmentOutcome::Finished(done_end) => {
                after = Some(done_end);
                consecutive_failures = 0;
                busy_tries = 0;
                busy_alone_since = None;
            }
            SegmentOutcome::Lost => {
                after = None;
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
            }
            SegmentOutcome::Reconnect => {
                after = None;
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
            }
            SegmentOutcome::NoRangesSingle => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                return Ok(());
            }
            SegmentOutcome::Retire => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                return Ok(());
            }
            SegmentOutcome::FileChanged => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                return Err(FileChanged.into());
            }
            SegmentOutcome::Fatal(e) => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                return Err(e);
            }
            SegmentOutcome::Busy(status, retry_after) => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                let working = ctx
                    .planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .receiving_workers() as u32;
                if working > 0 {
                    if let Some(ref limits) = ctx.cfg.host_limits {
                        if let Some(cap) = limits.refused(&ctx.host_key, working) {
                            if ctx.worker_id >= cap {
                                tracing::debug!(
                                    "[http_fetcher] host {} learned cap={}; retiring worker {}",
                                    ctx.host_key,
                                    cap,
                                    ctx.worker_id
                                );
                                return Ok(());
                            }
                        }
                    }
                }
                let ours = own_open(&ctx.server_key);
                if ours > 0 {
                    busy_alone_since = None;
                    busy_tries += 1;
                    let wait = retry_after
                        .map(|d| d.min(RETRY_AFTER_MAX).max(ctx.cfg.retry_backoff))
                        .unwrap_or_else(|| busy_backoff(ctx.cfg.retry_backoff, busy_tries));
                    tokio::select! {
                        () = ctx.cancel.cancelled() => return Ok(()),
                        ended = own_connection_ends(&ctx.server_key, wait) => {
                            if ended {
                                tokio::time::sleep(ctx.cfg.retry_backoff / 4).await;
                            }
                        }
                    }
                    continue;
                }
                if busy_alone_since.get_or_insert_with(Instant::now).elapsed() >= BUSY_GIVE_UP
                    || busy_tries >= ctx.cfg.max_retries_per_segment
                {
                    let active = ctx
                        .planner
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .active_workers();
                    if active > 0 {
                        return Ok(());
                    }
                    return Err(anyhow!("HTTP {} server busy", status));
                }
                busy_tries += 1;
                let wait = retry_after
                    .map(|d| d.min(RETRY_AFTER_MAX).max(ctx.cfg.retry_backoff))
                    .unwrap_or_else(|| busy_backoff(ctx.cfg.retry_backoff, busy_tries));
                tokio::select! {
                    () = ctx.cancel.cancelled() => return Ok(()),
                    () = tokio::time::sleep(wait) => {}
                }
            }
            SegmentOutcome::Retryable(err) => {
                ctx.planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .release(ctx.worker_id);
                if ctx
                    .pause_flag
                    .as_ref()
                    .is_some_and(|f| f.load(Ordering::Relaxed))
                {
                    return Err(DownloadPaused.into());
                }
                if ctx.cancel.is_cancelled() {
                    return Ok(());
                }
                consecutive_failures += 1;
                let working = ctx
                    .planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .receiving_workers() as u32;
                if consecutive_failures > ctx.cfg.max_retries_per_segment {
                    if working > 0 {
                        if let Some(ref limits) = ctx.cfg.host_limits {
                            limits.refused(&ctx.host_key, working);
                        }
                        tracing::debug!(
                            "[http_fetcher] worker {} retiring after retries while {} workers active",
                            ctx.worker_id,
                            working
                        );
                        return Ok(());
                    }
                    return Err(err);
                }
                if consecutive_failures > 1 {
                    let mult = 1u32 << (consecutive_failures - 2).min(5);
                    let delay = ctx
                        .cfg
                        .retry_backoff
                        .saturating_mul(mult)
                        .min(Duration::from_secs(30));
                    tokio::select! {
                        () = ctx.cancel.cancelled() => return Ok(()),
                        () = tokio::time::sleep(delay) => {}
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn fetch_and_stream_range(
    ctx: &WorkerCtx,
    writer: &mut WorkerWriter,
    from: u64,
    req_start: u64,
    req_end_incl: u64,
    req_end_excl: u64,
    seg_end: u64,
    overlap: u64,
    sheds: &mut u32,
) -> SegmentOutcome {
    let mut req = if let Some(ref body) = ctx.cfg.post_body {
        let mut r = ctx.client.post(ctx.url.as_str()).body(body.clone());
        if let Some(ref ct) = ctx.cfg.post_type {
            r = r.header(reqwest::header::CONTENT_TYPE, ct);
        }
        r
    } else {
        ctx.client.get(ctx.url.as_str())
    };
    if let Some(ref h) = ctx.headers {
        req = req.headers(headers_without_range(h));
    }
    req = req
        .header(
            reqwest::header::RANGE,
            format!("bytes={}-{}", req_start, req_end_incl),
        )
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    if let Some(ir) = ctx.validators.if_range(ctx.cfg.ignore_mtime) {
        req = req.header(reqwest::header::IF_RANGE, ir);
    }

    let resp = match tokio::select! {
        () = ctx.cancel.cancelled() => return SegmentOutcome::Retire,
        r = tokio::time::timeout(ctx.cfg.connect_timeout, send_request(req, ctx.redirect_guard.as_ref())) => r,
    } {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            if e.downcast_ref::<reqwest::Error>()
                .is_some_and(reqwest::Error::is_connect)
            {
                let working = ctx
                    .planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .receiving_workers() as u32;
                if working > 0 {
                    if let Some(ref limits) = ctx.cfg.host_limits {
                        if let Some(cap) = limits.refused(&ctx.host_key, working) {
                            if ctx.worker_id >= cap {
                                return SegmentOutcome::Retire;
                            }
                        }
                    }
                }
            }
            return SegmentOutcome::Retryable(anyhow!("request error: {}", e));
        }
        Err(_) => return SegmentOutcome::Retryable(anyhow!("connect timeout")),
    };

    if resp.headers().contains_key("cf-mitigated") {
        return SegmentOutcome::Fatal(anyhow!("HTTP 403 blocked by challenge (cf-mitigated)"));
    }

    let status = resp.status();
    if is_busy_status(status) {
        let ra = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_retry_after_duration);
        return SegmentOutcome::Busy(status.as_u16(), ra);
    }

    if status != reqwest::StatusCode::PARTIAL_CONTENT {
        if status.is_success() {
            if overlap > 0 || ctx.validators.if_range(ctx.cfg.ignore_mtime).is_some() {
                let single_ok = ctx
                    .planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .make_single(0);
                if single_ok && ctx.worker_id != 0 {
                    return SegmentOutcome::NoRangesSingle;
                }
                return SegmentOutcome::FileChanged;
            }
            let single_ok = ctx
                .planner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .make_single(0);
            if single_ok && ctx.worker_id != 0 {
                return SegmentOutcome::NoRangesSingle;
            }
            return SegmentOutcome::Fatal(anyhow!("server did not honor Range (HTTP 200)"));
        }
        if status.as_u16() == 403 {
            let working = ctx
                .planner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .receiving_workers() as u32;
            if working > 0 {
                if let Some(ref limits) = ctx.cfg.host_limits {
                    if let Some(cap) = limits.refused(&ctx.host_key, working) {
                        if ctx.worker_id >= cap {
                            return SegmentOutcome::Retire;
                        }
                    }
                }
                return SegmentOutcome::Busy(403, None);
            }
        }
        let err = anyhow!("HTTP {}", status);
        if is_fatal(&err) {
            return SegmentOutcome::Fatal(err);
        }
        return SegmentOutcome::Retryable(err);
    }

    if let Some(start) = content_range_start(resp.headers()) {
        if start != req_start {
            return SegmentOutcome::Fatal(anyhow!(
                "server answered range at byte {} but {} was requested",
                start,
                req_start
            ));
        }
    }

    if let Some(ct) = resp.headers().get(reqwest::header::CONTENT_TYPE) {
        if let Ok(s) = ct.to_str() {
            if s.contains("text/html") {
                return SegmentOutcome::Fatal(anyhow!("server returned HTML instead of media"));
            }
        }
    }

    let _ = seg_end;
    stream_into_planner(ctx, writer, resp, from, req_end_excl, overlap, false, sheds).await
}

#[allow(clippy::too_many_arguments)]
async fn stream_into_planner(
    ctx: &WorkerCtx,
    writer: &mut WorkerWriter,
    resp: reqwest::Response,
    mut pos: u64,
    mut req_limit: u64,
    overlap: u64,
    is_open_ended_get: bool,
    sheds: &mut u32,
) -> SegmentOutcome {
    let _own_guard = OwnConnection::open(&ctx.server_key);
    let mut stream = resp.bytes_stream();
    let mut overlap_rem = overlap as usize;
    let mut overlap_buf = if overlap_rem > 0 {
        Vec::with_capacity(overlap_rem)
    } else {
        Vec::new()
    };
    let overlap_disk_offset = pos.saturating_sub(overlap);

    let resp_started = Instant::now();
    let mut resp_bytes: u64 = 0;
    let mut last_flush = Instant::now();
    let mut silent_for = Duration::ZERO;
    let mut last_working_note: u32 = 0;
    // WHY: a chunk can cross into a segment this connection takes over; dropping its tail shifts every byte after it.
    let mut carried = None;

    loop {
        if ctx
            .pause_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
        {
            let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
            return SegmentOutcome::Fatal(DownloadPaused.into());
        }
        if ctx.cancel.is_cancelled() {
            return SegmentOutcome::Retire;
        }

        let current_end = {
            ctx.planner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .end_of(ctx.worker_id)
        };
        let Some(mut seg_end) = current_end else {
            let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
            return SegmentOutcome::Lost;
        };

        if pos >= seg_end {
            if is_open_ended_get {
                let absorbed = {
                    let mut p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
                    let can_absorb = p
                        .segments()
                        .iter()
                        .position(|s| s.worker == Some(ctx.worker_id))
                        .is_some_and(|i| {
                            p.segments().get(i + 1).is_some_and(|next| {
                                next.reserved == next.start
                                    && (next.worker.is_none()
                                        || (!next.receiving
                                            && next
                                                .given_at
                                                .is_some_and(|t| t.elapsed() >= PREEMPT_MIN)))
                            })
                        });
                    if can_absorb && p.absorb_next(ctx.worker_id) {
                        seg_end = p.end_of(ctx.worker_id).unwrap_or(seg_end);
                        true
                    } else {
                        false
                    }
                };
                if absorbed {
                    req_limit = seg_end;
                }
            }
            if pos >= seg_end {
                match writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await {
                    Ok(Some(done_end)) => return SegmentOutcome::Finished(done_end),
                    Ok(None) => return SegmentOutcome::Finished(seg_end),
                    Err(e) => return SegmentOutcome::Fatal(e),
                }
            }
        }

        if pos >= req_limit {
            match writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await {
                Ok(Some(done_end)) => return SegmentOutcome::Finished(done_end),
                Ok(None) => return SegmentOutcome::Reconnect,
                Err(e) => return SegmentOutcome::Fatal(e),
            }
        }

        let step = ctx.cfg.read_timeout.min(LOOK_UP_EVERY);
        let item = match carried.take() {
            Some(rest) => Ok(Some(Ok(rest))),
            None => tokio::select! {
                () = ctx.cancel.cancelled() => return SegmentOutcome::Retire,
                r = tokio::time::timeout(step, stream.next()) => r,
            },
        };

        match item {
            Ok(Some(Ok(chunk))) => {
                silent_for = Duration::ZERO;
                if chunk.is_empty() {
                    continue;
                }
                let mut slice: &[u8] = &chunk;
                if overlap_rem > 0 {
                    let take = slice.len().min(overlap_rem);
                    overlap_buf.extend_from_slice(&slice[..take]);
                    overlap_rem -= take;
                    slice = &slice[take..];
                    if overlap_rem == 0 {
                        let file_c = Arc::clone(&ctx.shared_file);
                        let expected_len = overlap_buf.len();
                        let disk_bytes = crate::core::blocking::spawn_blocking(move || {
                            pread_exact(&file_c, overlap_disk_offset, expected_len)
                        })
                        .await;
                        match disk_bytes {
                            Ok(Ok(on_disk)) if on_disk == overlap_buf => {}
                            Ok(Ok(_)) => return SegmentOutcome::FileChanged,
                            Ok(Err(e)) => {
                                return SegmentOutcome::Fatal(anyhow!("overlap read failed: {}", e))
                            }
                            Err(e) => {
                                return SegmentOutcome::Fatal(anyhow!("overlap task failed: {}", e))
                            }
                        }
                    }
                    if slice.is_empty() {
                        continue;
                    }
                }

                let cap_left = if is_open_ended_get {
                    u64::MAX
                } else {
                    req_limit.saturating_sub(pos)
                };
                let want = (slice.len() as u64).min(cap_left);
                if want == 0 {
                    continue;
                }

                let (granted, receiving_now) = {
                    let mut p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
                    let g = p.claim(ctx.worker_id, pos, want);
                    (g, p.receiving_workers() as u32)
                };
                let take = match granted {
                    Claim::Lost => {
                        let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
                        return SegmentOutcome::Lost;
                    }
                    Claim::Granted(0) => {
                        if is_open_ended_get {
                            let absorbed = {
                                let mut p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
                                let can_absorb = p
                                    .segments()
                                    .iter()
                                    .position(|s| s.worker == Some(ctx.worker_id))
                                    .is_some_and(|i| {
                                        p.segments().get(i + 1).is_some_and(|next| {
                                            next.reserved == next.start
                                                && (next.worker.is_none()
                                                    || (!next.receiving
                                                        && next.given_at.is_some_and(|t| {
                                                            t.elapsed() >= PREEMPT_MIN
                                                        })))
                                        })
                                    });
                                can_absorb && p.absorb_next(ctx.worker_id)
                            };
                            if absorbed {
                                carried = Some(chunk.slice(chunk.len() - slice.len()..));
                                continue;
                            }
                        }
                        match writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await {
                            Ok(Some(done_end)) => return SegmentOutcome::Finished(done_end),
                            Ok(None) => return SegmentOutcome::Finished(pos),
                            Err(e) => return SegmentOutcome::Fatal(e),
                        }
                    }
                    Claim::Granted(n) => n as usize,
                };

                if receiving_now > last_working_note {
                    last_working_note = receiving_now;
                    if let Some(ref limits) = ctx.cfg.host_limits {
                        limits.working(&ctx.host_key, receiving_now);
                    }
                }

                if let Some(ref lim) = ctx.cfg.per_download_limiter {
                    lim.acquire_cancellable(take as u64, Some(&ctx.cancel))
                        .await;
                }
                bandwidth_limiter::throttle(take, Some(&ctx.cancel)).await;

                let write_res = writer
                    .push(pos, &slice[..take], &ctx.planner, ctx.worker_id, &ctx.speed)
                    .await;
                let done_end = match write_res {
                    Ok(d) => d,
                    Err(e) => return SegmentOutcome::Fatal(e),
                };
                pos += take as u64;
                if take < slice.len() {
                    carried = Some(chunk.slice(chunk.len() - slice.len() + take..));
                }
                resp_bytes += take as u64;
                ctx.speed.note_bytes(take as u64);

                let elapsed = resp_started.elapsed();
                if elapsed >= BEST_AFTER && resp_bytes >= BEST_MIN_BYTES {
                    let conn_bps = (resp_bytes as f64 / elapsed.as_secs_f64()) as u64;
                    ctx.speed.note_conn_speed(conn_bps);
                }

                if let Some(d) = done_end {
                    return SegmentOutcome::Finished(d);
                }

                if last_flush.elapsed() >= FLUSH_EVERY && writer.has_buffered() {
                    if let Ok(Some(d)) = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await
                    {
                        return SegmentOutcome::Finished(d);
                    }
                    last_flush = Instant::now();
                }

                if ctx.cfg.shed_slow
                    && *sheds < MAX_SHEDS_PER_WORKER
                    && elapsed >= SHED_GRACE
                    && resp_bytes > 0
                {
                    let (receiving, room) = {
                        let p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
                        (
                            p.receiving_workers(),
                            p.room(ctx.worker_id, pos).unwrap_or(0),
                        )
                    };
                    if receiving >= 2 {
                        if let Some(bar) = ctx.speed.shed_bar(receiving) {
                            let my_bps = resp_bytes as f64 / elapsed.as_secs_f64();
                            if my_bps < bar
                                && my_bps > 0.0
                                && (room as f64 / my_bps) > SHED_LEFT_SECS
                            {
                                *sheds += 1;
                                tracing::debug!(
                                    "[http_fetcher] shedding slow worker {} ({:.0} B/s < {:.0} B/s)",
                                    ctx.worker_id,
                                    my_bps,
                                    bar
                                );
                                let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
                                return SegmentOutcome::Reconnect;
                            }
                        }
                    }
                }
            }
            Ok(Some(Err(e))) => {
                let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
                return SegmentOutcome::Retryable(anyhow!("stream error: {}", e));
            }
            Ok(None) => match writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await {
                Ok(Some(done_end)) => return SegmentOutcome::Finished(done_end),
                Ok(None) => {
                    let done = {
                        let p = ctx.planner.lock().unwrap_or_else(|e| e.into_inner());
                        p.end_of(ctx.worker_id).is_none_or(|e| pos >= e)
                    };
                    if done {
                        return SegmentOutcome::Finished(pos);
                    }
                    if !is_open_ended_get && pos >= req_limit {
                        return SegmentOutcome::Reconnect;
                    }
                    return SegmentOutcome::Retryable(anyhow!(
                        "incomplete segment: stream ended at {}",
                        pos
                    ));
                }
                Err(e) => return SegmentOutcome::Fatal(e),
            },
            Err(_) => {
                silent_for += step;
                if last_flush.elapsed() >= FLUSH_EVERY && writer.has_buffered() {
                    if let Ok(Some(d)) = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await
                    {
                        return SegmentOutcome::Finished(d);
                    }
                    last_flush = Instant::now();
                }
                let is_stalled = ctx
                    .planner
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .stalled(ctx.worker_id);
                if is_stalled {
                    tracing::debug!(
                        "[http_fetcher] worker {} stalled after {:?}; reconnecting",
                        ctx.worker_id,
                        silent_for
                    );
                    let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
                    return SegmentOutcome::Reconnect;
                }
                if silent_for >= ctx.cfg.read_timeout {
                    let _ = writer.flush(&ctx.planner, ctx.worker_id, &ctx.speed).await;
                    return SegmentOutcome::Retryable(anyhow!(
                        "read timed out after {:?}",
                        ctx.cfg.read_timeout
                    ));
                }
            }
        }
    }
}

fn busy_backoff(base: Duration, tries: u32) -> Duration {
    match tries {
        0 | 1 => base,
        2 => base.saturating_mul(2),
        3 => base.saturating_mul(4),
        4 => base.saturating_mul(8),
        5 => base.saturating_mul(15),
        _ => base.saturating_mul(15).min(Duration::from_secs(30)),
    }
}

fn parse_retry_after_duration(raw: &str) -> Option<Duration> {
    let trimmed = raw.trim();
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(Duration::from_secs(secs));
    }
    let dt = chrono::DateTime::parse_from_rfc2822(trimmed).ok()?;
    let delta = dt.signed_duration_since(chrono::Utc::now()).num_seconds();
    Some(Duration::from_secs(delta.max(0) as u64))
}

fn strong_etag(headers: &reqwest::header::HeaderMap) -> Option<String> {
    let raw = headers.get(reqwest::header::ETAG)?.to_str().ok()?.trim();
    if raw.is_empty() || raw.starts_with("W/") || raw.starts_with("w/") {
        return None;
    }
    Some(raw.to_string())
}

fn expects_other_file(
    headers: &reqwest::header::HeaderMap,
    expected_type: Option<&str>,
    expected_size: Option<u64>,
) -> bool {
    let got_ct = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_ascii_lowercase());
    let is_html = got_ct
        .as_deref()
        .is_some_and(|ct| ct.starts_with("text/html") || ct.starts_with("application/xhtml"));
    if !is_html {
        return false;
    }
    if let Some(exp) = expected_type {
        let lower = exp.to_ascii_lowercase();
        if !lower.is_empty()
            && !lower.starts_with("text/html")
            && !lower.starts_with("application/xhtml")
        {
            return true;
        }
    }
    if let Some(exp_size) = expected_size {
        let got_len = header_content_length(headers).unwrap_or(0);
        if exp_size > MAX_EXPECTED_HTML_SIZE && got_len < MAX_EXPECTED_HTML_SIZE {
            return true;
        }
    }
    false
}

fn resume_segments_to_saved(segs: &[ResumeSegment]) -> Vec<SavedSegment> {
    segs.iter()
        .map(|s| SavedSegment {
            start: s.begin,
            cursor: s
                .begin
                .saturating_add(s.downloaded)
                .min(s.end.saturating_add(1)),
            end: s.end.saturating_add(1),
        })
        .collect()
}

fn saved_to_resume_segments(segs: &[SavedSegment]) -> Vec<ResumeSegment> {
    segs.iter()
        .filter(|s| s.end > s.start)
        .map(|s| ResumeSegment {
            begin: s.start,
            end: s.end - 1,
            downloaded: s.cursor.saturating_sub(s.start),
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct ServerBusy {
    pub status: u16,
    pub retry_after: Option<String>,
}

impl std::fmt::Display for ServerBusy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "probe returned HTTP {}", self.status)
    }
}

impl std::error::Error for ServerBusy {}

fn is_busy_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 503)
}

#[derive(Debug, Clone)]
pub struct RemoteProbe {
    pub content_length: Option<u64>,
    pub accept_ranges: bool,
    pub content_type: Option<String>,
    pub filename: Option<String>,
    pub last_modified: Option<String>,
    pub etag: Option<String>,
    pub final_url: Option<String>,
    pub method: &'static str,
}

pub fn header_content_length(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    headers
        .get(reqwest::header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|n| *n > 0)
}

fn content_range_total(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let v = headers.get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let (_, total) = v.trim().rsplit_once('/')?;
    total.trim().parse::<u64>().ok().filter(|n| *n > 0)
}

fn parse_disposition_filename(v: &str) -> Option<String> {
    for part in v.split(';') {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename*=") {
            let rest = part[10..].trim().trim_matches('"');
            let name = rest.rsplit("''").next().unwrap_or(rest);
            if let Ok(decoded) = urlencoding::decode(name) {
                let d = decoded.trim();
                if !d.is_empty() {
                    return Some(d.to_string());
                }
            }
        }
    }
    for part in v.split(';') {
        let part = part.trim();
        let lower = part.to_ascii_lowercase();
        if lower.starts_with("filename=") {
            let name = part[9..].trim().trim_matches('"').trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

fn header_filename(headers: &reqwest::header::HeaderMap) -> Option<String> {
    if let Some(cd) = headers
        .get(reqwest::header::CONTENT_DISPOSITION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(name) = parse_disposition_filename(cd) {
            return Some(name);
        }
    }
    if let Some(loc) = headers
        .get(reqwest::header::CONTENT_LOCATION)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(tail) = loc.rsplit('/').next().map(str::trim) {
            let clean = tail.split(['?', '#', ';']).next().unwrap_or(tail);
            if !clean.is_empty() && clean.contains('.') {
                if let Ok(decoded) = urlencoding::decode(clean) {
                    let d = decoded.trim();
                    if !d.is_empty() {
                        return Some(d.to_string());
                    }
                }
            }
        }
    }
    None
}

fn query_disposition_filename(url_str: &str) -> Option<String> {
    let parsed = url::Url::parse(url_str).ok()?;
    for (k, v) in parsed.query_pairs() {
        if k.eq_ignore_ascii_case("response-content-disposition") {
            if let Some(name) = parse_disposition_filename(&v) {
                return Some(name);
            }
        }
    }
    None
}

pub fn apply_last_modified(path: &Path, raw: &str) {
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(raw.trim()) {
        let ft = filetime::FileTime::from_unix_time(dt.timestamp(), 0);
        let _ = filetime::set_file_mtime(path, ft);
    }
}

pub async fn probe_remote(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    timeout: Duration,
) -> anyhow::Result<RemoteProbe> {
    probe_remote_with_options(client, url, headers, timeout, false).await
}

/// Like `probe_remote`, but with `require_filename` a HEAD response that has a
/// `Content-Length` but no filename does not short-circuit the range GET probe.
/// Some attachment endpoints only expose `Content-Disposition` on GET (#591).
pub async fn probe_remote_with_options(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    timeout: Duration,
    require_filename: bool,
) -> anyhow::Result<RemoteProbe> {
    let mut req = client.head(url);
    if let Some(h) = headers {
        req = req.headers(h.clone());
    }
    let head = match tokio::time::timeout(timeout, req.send()).await {
        Ok(Ok(r)) if r.status().is_success() => Some(r),
        Ok(Ok(r)) if is_busy_status(r.status()) => {
            return Err(ServerBusy {
                status: r.status().as_u16(),
                retry_after: r
                    .headers()
                    .get(reqwest::header::RETRY_AFTER)
                    .and_then(|v| v.to_str().ok())
                    .map(|v| v.chars().take(64).collect()),
            }
            .into());
        }
        Ok(Ok(r)) => {
            tracing::debug!("[http_fetcher] HEAD returned HTTP {}", r.status());
            None
        }
        Ok(Err(e)) if e.is_connect() => {
            return Err(anyhow!("unreachable: {}", e));
        }
        Ok(Err(e)) => {
            tracing::debug!("[http_fetcher] HEAD failed: {}", e);
            None
        }
        Err(_) => {
            return Err(anyhow!(
                "unreachable: connect timed out after {:?}",
                timeout
            ));
        }
    };

    let mut head_probe = None;
    if let Some(resp) = head {
        let final_url = resp.url().to_string();
        let h = resp.headers();
        let content_length = header_content_length(h);
        let accept_ranges = h
            .get(reqwest::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("bytes"))
            .unwrap_or(false);
        let filename = header_filename(h).or_else(|| query_disposition_filename(&final_url));
        let probe = RemoteProbe {
            content_length,
            accept_ranges,
            content_type: h
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string()),
            filename: filename.clone(),
            last_modified: h
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string()),
            etag: strong_etag(h),
            final_url: Some(final_url),
            method: "HEAD",
        };
        if content_length.is_some() && (!require_filename || filename.is_some()) {
            return Ok(probe);
        }
        head_probe = Some(probe);
    }

    let range_probe = send_range_probe(client, url, headers, "bytes=1-1", timeout).await;
    if let Ok(ref p) = range_probe {
        let usable = if require_filename {
            p.filename.is_some()
        } else {
            p.accept_ranges || p.content_length.is_some_and(|n| n > 1)
        };
        if usable {
            return Ok(p.clone());
        }
    }
    if require_filename {
        if let Ok(p) = send_range_probe(client, url, headers, "bytes=0-0", timeout).await {
            if p.filename.is_some() {
                return Ok(p);
            }
        }
        if let Some(probe) = head_probe {
            return Ok(probe);
        }
        return range_probe;
    }
    let range_probe = range_probe?;
    if range_probe.accept_ranges || range_probe.content_length.is_some_and(|n| n > 1) {
        return Ok(range_probe);
    }
    send_range_probe(client, url, headers, "bytes=0-0", timeout).await
}

async fn send_range_probe(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    range_spec: &str,
    timeout: Duration,
) -> anyhow::Result<RemoteProbe> {
    let mut req = client
        .get(url)
        .header(reqwest::header::RANGE, range_spec)
        .header(reqwest::header::ACCEPT_ENCODING, "identity");
    if let Some(h) = headers {
        req = req.headers(headers_without_range(h));
    }
    let resp = match tokio::time::timeout(timeout, req.send()).await {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => return Err(anyhow!("probe failed: {}", e)),
        Err(_) => return Err(anyhow!("probe timed out")),
    };
    let status = resp.status();
    if is_busy_status(status) {
        return Err(ServerBusy {
            status: status.as_u16(),
            retry_after: resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.chars().take(64).collect()),
        }
        .into());
    }
    let final_url = resp.url().to_string();
    let h = resp.headers().clone();
    if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
        let total = content_range_total(&h);
        drop(resp);
        return Ok(RemoteProbe {
            content_length: total,
            accept_ranges: false,
            content_type: h
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string()),
            filename: header_filename(&h).or_else(|| query_disposition_filename(&final_url)),
            last_modified: h
                .get(reqwest::header::LAST_MODIFIED)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.to_string()),
            etag: strong_etag(&h),
            final_url: Some(final_url),
            method: "GET range",
        });
    }
    if !status.is_success() {
        return Err(anyhow!("probe returned HTTP {}", status));
    }
    let content_type = h
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let filename = header_filename(&h).or_else(|| query_disposition_filename(&final_url));
    let last_modified = h
        .get(reqwest::header::LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let etag = strong_etag(&h);
    let probe = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        RemoteProbe {
            content_length: content_range_total(&h),
            accept_ranges: content_range_total(&h).is_some(),
            content_type,
            filename,
            last_modified,
            etag,
            final_url: Some(final_url),
            method: "GET range",
        }
    } else {
        RemoteProbe {
            content_length: header_content_length(&h),
            accept_ranges: false,
            content_type,
            filename,
            last_modified,
            etag,
            final_url: Some(final_url),
            method: "GET range",
        }
    };
    drop(resp);
    Ok(probe)
}

#[cfg(test)]
fn plan_segments(total: u64, hint: u64, max_segments: usize) -> Vec<ResumeSegment> {
    if total == 0 {
        return Vec::new();
    }
    let max = max_segments.max(1) as u64;
    let segment_size = hint.max(1);
    let count_by_size = total.div_ceil(segment_size).max(1);
    let count = count_by_size.min(max).max(1);
    let base = total / count;
    let mut remainder = total % count;
    let mut segments = Vec::with_capacity(count as usize);
    let mut cursor: u64 = 0;
    for _ in 0..count {
        let mut size = base;
        if remainder > 0 {
            size += 1;
            remainder -= 1;
        }
        let begin = cursor;
        let end = begin + size - 1;
        segments.push(ResumeSegment {
            begin,
            end,
            downloaded: 0,
        });
        cursor = end + 1;
    }
    segments
}

#[cfg(unix)]
fn pwrite_all(file: &std::fs::File, offset: u64, data: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(data, offset)
}

#[cfg(windows)]
fn pwrite_all(file: &std::fs::File, offset: u64, mut data: &[u8]) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut cur = offset;
    while !data.is_empty() {
        let n = file.seek_write(data, cur)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "failed to write whole buffer",
            ));
        }
        cur += n as u64;
        data = &data[n..];
    }
    Ok(())
}

#[cfg(unix)]
fn pread_exact(file: &std::fs::File, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    use std::os::unix::fs::FileExt;
    let mut buf = vec![0u8; len];
    file.read_exact_at(&mut buf, offset)?;
    Ok(buf)
}

#[cfg(windows)]
fn pread_exact(file: &std::fs::File, offset: u64, len: usize) -> io::Result<Vec<u8>> {
    use std::os::windows::fs::FileExt;
    let mut buf = vec![0u8; len];
    let mut read = 0usize;
    while read < len {
        let n = file.seek_read(&mut buf[read..], offset + read as u64)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "unexpected eof during overlap read",
            ));
        }
        read += n;
    }
    Ok(buf)
}

#[cfg(windows)]
fn mark_file_sparse(file: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;
    use windows_sys::Win32::System::IO::DeviceIoControl;
    let mut returned: u32 = 0;
    // SAFETY: valid OS file handle from std::fs::File, FSCTL_SET_SPARSE takes no input/output buffers.
    unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        );
    }
}

#[cfg(not(windows))]
fn mark_file_sparse(_file: &std::fs::File) {}

pub fn relink_resume_sidecar(
    part_path: &Path,
    new_url: &str,
    expected_total: u64,
) -> anyhow::Result<bool> {
    let sidecar = sidecar_path_for(part_path);
    let Some(mut state) = load_resume_state(&sidecar) else {
        return Ok(false);
    };
    if state.total_bytes != expected_total {
        return Err(anyhow!(
            "cannot relink: replacement file size ({}) differs from partial ({})",
            expected_total,
            state.total_bytes
        ));
    }
    state.url_hash = url_hash(new_url);
    state.final_url = Some(new_url.to_string());
    let mut tmp = sidecar.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    let json = serde_json::to_vec(&state)?;
    std::fs::write(&tmp_path, json)?;
    std::fs::rename(&tmp_path, &sidecar)?;
    Ok(true)
}

fn is_fatal(err: &anyhow::Error) -> bool {
    let m = err.to_string();
    for code in &[
        "HTTP 400", "HTTP 401", "HTTP 403", "HTTP 404", "HTTP 405", "HTTP 410", "HTTP 451",
    ] {
        if m.contains(code) {
            return true;
        }
    }
    if m.contains("HTML instead of media") {
        return true;
    }
    if m.contains("cancelled") {
        return true;
    }
    false
}

async fn ensure_part_file(part_path: &Path, total: u64) -> anyhow::Result<()> {
    let needs_create = match tokio::fs::metadata(part_path).await {
        Ok(m) => m.len() != total,
        Err(_) => true,
    };
    if needs_create {
        let _ = tokio::fs::remove_file(part_path).await;
        let path = part_path.to_path_buf();
        crate::core::blocking::spawn_blocking(move || -> io::Result<()> {
            let f = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&path)?;
            mark_file_sparse(&f);
            f.set_len(total)?;
            Ok(())
        })
        .await
        .map_err(|e| anyhow!("sparse prealloc failed: {}", e))??;
    }
    Ok(())
}

pub fn part_path_for(output: &Path) -> PathBuf {
    let mut s = output.as_os_str().to_owned();
    s.push(".part");
    PathBuf::from(s)
}

pub(crate) fn sidecar_path_for(part_path: &Path) -> PathBuf {
    let mut s = part_path.as_os_str().to_owned();
    s.push(".resume.json");
    PathBuf::from(s)
}

fn url_hash(url: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(url.as_bytes());
    let out = h.finalize();
    let mut s = String::with_capacity(16);
    for b in &out[..8] {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn load_resume_state(path: &Path) -> Option<ResumeState> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

async fn save_resume_state(path: &Path, state: &ResumeState) -> anyhow::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    let json = serde_json::to_vec(state)?;
    tokio::fs::write(&tmp_path, json).await?;
    tokio::fs::rename(&tmp_path, path).await?;
    Ok(())
}

fn headers_without_range(headers: &reqwest::header::HeaderMap) -> reqwest::header::HeaderMap {
    let mut out = headers.clone();
    out.remove(reqwest::header::RANGE);
    out
}

fn content_range_start(headers: &reqwest::header::HeaderMap) -> Option<u64> {
    let value = headers.get(reqwest::header::CONTENT_RANGE)?.to_str().ok()?;
    let spec = value.trim().strip_prefix("bytes")?.trim_start();
    let start = spec.split('-').next()?.trim();
    start.parse::<u64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_length_comes_from_the_header_not_the_body() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_LENGTH,
            "104857600".parse().unwrap(),
        );
        assert_eq!(header_content_length(&h), Some(104857600));
        h.insert(reqwest::header::CONTENT_LENGTH, "0".parse().unwrap());
        assert_eq!(header_content_length(&h), None);
        h.remove(reqwest::header::CONTENT_LENGTH);
        assert_eq!(header_content_length(&h), None);
    }

    #[test]
    fn content_range_total_parses_the_denominator() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_RANGE,
            "bytes 0-0/1234".parse().unwrap(),
        );
        assert_eq!(content_range_total(&h), Some(1234));
        h.insert(
            reqwest::header::CONTENT_RANGE,
            "bytes 0-0/*".parse().unwrap(),
        );
        assert_eq!(content_range_total(&h), None);
    }

    #[test]
    fn filename_from_content_disposition() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_DISPOSITION,
            "attachment; filename=\"100MB.bin\"".parse().unwrap(),
        );
        assert_eq!(header_filename(&h).as_deref(), Some("100MB.bin"));
        h.insert(
            reqwest::header::CONTENT_DISPOSITION,
            "attachment; filename=\"a.bin\"; filename*=UTF-8''v%C3%ADdeo.mp4"
                .parse()
                .unwrap(),
        );
        assert_eq!(header_filename(&h).as_deref(), Some("vídeo.mp4"));
        h.insert(
            reqwest::header::CONTENT_DISPOSITION,
            "inline".parse().unwrap(),
        );
        assert_eq!(header_filename(&h), None);
    }

    #[test]
    fn plan_segments_uniform_division() {
        let segs = plan_segments(100, 10, 10);
        assert_eq!(segs.len(), 10);
        assert_eq!(segs.first().unwrap().begin, 0);
        assert_eq!(segs.last().unwrap().end, 99);
        for w in segs.windows(2) {
            assert_eq!(w[0].end + 1, w[1].begin);
        }
    }

    #[test]
    fn plan_segments_remainder_distributed() {
        let segs = plan_segments(101, 10, 10);
        assert_eq!(segs.len(), 10);
        assert_eq!(segs.last().unwrap().end, 100);
        let total: u64 = segs.iter().map(|s| s.end - s.begin + 1).sum();
        assert_eq!(total, 101);
    }

    #[test]
    fn plan_segments_capped_by_max() {
        let segs = plan_segments(1_000_000, 1024, 4);
        assert_eq!(segs.len(), 4);
        let total: u64 = segs.iter().map(|s| s.end - s.begin + 1).sum();
        assert_eq!(total, 1_000_000);
    }

    #[test]
    fn plan_segments_capped_by_size_hint() {
        let segs = plan_segments(100, 50, 16);
        assert_eq!(segs.len(), 2);
    }

    #[test]
    fn plan_segments_zero_total() {
        assert!(plan_segments(0, 1024, 4).is_empty());
    }

    #[test]
    fn plan_segments_smaller_than_hint() {
        let segs = plan_segments(500, 1024, 4);
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].begin, 0);
        assert_eq!(segs[0].end, 499);
    }

    #[test]
    fn part_path_basic() {
        assert_eq!(
            part_path_for(Path::new("video.mp4")),
            PathBuf::from("video.mp4.part")
        );
    }

    #[test]
    fn sidecar_appends_resume_json() {
        let part = Path::new("video.mp4.part");
        assert_eq!(
            sidecar_path_for(part),
            PathBuf::from("video.mp4.part.resume.json")
        );
    }

    #[test]
    fn url_hash_stable_and_short() {
        let h1 = url_hash("https://example.com/foo");
        let h2 = url_hash("https://example.com/foo");
        let h3 = url_hash("https://example.com/bar");
        assert_eq!(h1, h2);
        assert_ne!(h1, h3);
        assert_eq!(h1.len(), 16);
    }

    #[test]
    fn fatal_classification_403() {
        assert!(is_fatal(&anyhow!("HTTP 403 Forbidden")));
    }

    #[test]
    fn fatal_classification_500_not_fatal() {
        assert!(!is_fatal(&anyhow!("HTTP 500 Internal Server Error")));
    }

    #[test]
    fn fatal_classification_html() {
        assert!(is_fatal(&anyhow!("HTML instead of media")));
    }

    #[test]
    fn fatal_classification_cancelled() {
        assert!(is_fatal(&anyhow!("Download cancelled")));
    }

    #[test]
    fn fatal_classification_network() {
        assert!(!is_fatal(&anyhow!("connection reset")));
    }

    #[test]
    fn global_concurrent_segments_setter() {
        set_global_max_concurrent_segments(0);
        assert_eq!(get_global_max_concurrent_segments(), None);
        set_global_max_concurrent_segments(7);
        assert_eq!(get_global_max_concurrent_segments(), Some(7));
        set_global_max_concurrent_segments(0);
    }

    #[tokio::test]
    async fn fetcher_downloads_small_file_streaming() {
        use std::io::Write;
        let temp_dir =
            std::env::temp_dir().join(format!("omniget_http_fetcher_test_{}", now_unix_nanos()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let payload: Vec<u8> = (0u8..=255).cycle().take(200_000).collect();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_for_server = payload.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let body = payload_for_server.clone();
                tokio::spawn(async move {
                    use tokio::io::AsyncReadExt;
                    let mut buf = vec![0u8; 4096];
                    let _ = stream.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: none\r\nContent-Type: application/octet-stream\r\n\r\n",
                        body.len()
                    );
                    use tokio::io::AsyncWriteExt;
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&body).await;
                });
            }
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let output = temp_dir.join("file.bin");
        let url = format!("http://{}/file.bin", addr);
        let fetcher = HttpFetcher::new(client, url, output.clone());

        let (tx, mut rx) = tokio::sync::mpsc::channel::<ProgressUpdate>(32);
        let progress_collector = tokio::spawn(async move {
            let mut last = 0.0;
            while let Some(p) = rx.recv().await {
                last = p.percent;
            }
            last
        });

        let res = fetcher.download(tx).await;
        let last_pct = progress_collector.await.unwrap();

        assert!(res.is_ok(), "{:?}", res.err());
        let written = std::fs::read(&output).unwrap();
        assert_eq!(written.len(), payload.len());
        assert_eq!(written, payload);
        assert!((last_pct - 100.0).abs() < f64::EPSILON);

        let _ = std::fs::remove_dir_all(&temp_dir);
        let _ = writeln!(std::io::stderr(), "ok");
    }

    async fn serve_range_request(mut stream: tokio::net::TcpStream, body: Arc<Vec<u8>>) {
        use tokio::io::AsyncReadExt;
        use tokio::io::AsyncWriteExt;
        let mut buf = vec![0u8; 8192];
        let n = match stream.read(&mut buf).await {
            Ok(n) if n > 0 => n,
            _ => return,
        };
        let req = String::from_utf8_lossy(&buf[..n]).to_string();
        let mut lines = req.split("\r\n");
        let request_line = lines.next().unwrap_or("");
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or("").to_string();
        let mut range_header: Option<String> = None;
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some(v) = line.strip_prefix("Range: ") {
                range_header = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("range: ") {
                range_header = Some(v.trim().to_string());
            }
        }

        if method == "HEAD" {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nContent-Type: application/octet-stream\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes()).await;
            return;
        }

        if let Some(range) = range_header {
            if let Some(rest) = range.strip_prefix("bytes=") {
                let mut iter = rest.split('-');
                let start: u64 = iter.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                let end: u64 = iter
                    .next()
                    .and_then(|s| s.parse().ok())
                    .unwrap_or((body.len() as u64) - 1);
                let s = start as usize;
                let e = (end as usize).min(body.len() - 1);
                let slice = &body[s..=e];
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nContent-Type: application/octet-stream\r\n\r\n",
                    slice.len(),
                    s,
                    e,
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(slice).await;
                return;
            }
        }

        let head = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nContent-Type: application/octet-stream\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes()).await;
        let _ = stream.write_all(&body).await;
    }

    #[tokio::test]
    async fn a_chunk_that_crosses_into_an_absorbed_segment_is_written_whole() {
        use tokio::io::AsyncReadExt;
        let payload: Arc<Vec<u8>> = Arc::new((0u8..=250).cycle().take(2 * 1024 * 1024).collect());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let served = payload.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let body = served.clone();
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0u8; 4096];
                    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut buf).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => raw.extend_from_slice(&buf[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&raw).to_ascii_lowercase();
                    let spec = text
                        .lines()
                        .find_map(|l| l.strip_prefix("range: bytes="))
                        .unwrap_or("0-")
                        .trim()
                        .to_string();
                    let (from, to) = spec.split_once('-').unwrap();
                    let from: usize = from.parse().unwrap();
                    let open_ended = to.is_empty();
                    let to: usize = to.parse().unwrap_or(body.len() - 1);
                    if !open_ended {
                        tokio::time::sleep(Duration::from_millis(1500)).await;
                    }
                    let head = format!(
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {from}-{to}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                        to + 1 - from,
                        body.len()
                    );
                    let _ = stream.write_all(head.as_bytes()).await;
                    let slice = &body[from..=to];
                    let first = slice.len().min(60_001);
                    let _ = stream.write_all(&slice[..first]).await;
                    let _ = stream.flush().await;
                    if open_ended {
                        tokio::time::sleep(Duration::from_millis(400)).await;
                    }
                    let _ = stream.write_all(&slice[first..]).await;
                });
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("file.bin");
        let cfg = HttpFetcherConfig {
            min_size_for_chunked: 256 * 1024,
            segment_size_hint: 256 * 1024,
            concurrent_segments: 4,
            use_sidecar_resume: false,
            host_limits: None,
            ..Default::default()
        };
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::channel::<ProgressUpdate>(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        HttpFetcher::new(client, format!("http://{addr}/file.bin"), output.clone())
            .with_config(cfg)
            .download(tx)
            .await
            .unwrap();
        let saved = std::fs::read(&output).unwrap();
        assert_eq!(saved.len(), payload.len());
        let wrong = saved.iter().zip(payload.iter()).position(|(a, b)| a != b);
        assert_eq!(wrong, None, "first wrong byte");
    }

    #[tokio::test]
    async fn fetcher_downloads_multi_segment_with_range() {
        let temp_dir =
            std::env::temp_dir().join(format!("omniget_http_fetcher_chunked_{}", now_unix_nanos()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let payload: Vec<u8> = (0u8..=255).cycle().take(2 * 1024 * 1024).collect();

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let payload_for_server = Arc::new(payload.clone());
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    break;
                };
                let body = payload_for_server.clone();
                tokio::spawn(async move {
                    serve_range_request(stream, body).await;
                });
            }
        });

        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let output = temp_dir.join("file.bin");
        let url = format!("http://{}/file.bin", addr);
        let cfg = HttpFetcherConfig {
            min_size_for_chunked: 256 * 1024,
            segment_size_hint: 256 * 1024,
            concurrent_segments: 4,
            connect_timeout: Duration::from_secs(5),
            read_timeout: Duration::from_secs(15),
            use_sidecar_resume: false,
            host_limits: None,
            ..Default::default()
        };
        let fetcher = HttpFetcher::new(client, url, output.clone()).with_config(cfg);

        let (tx, mut rx) = tokio::sync::mpsc::channel::<ProgressUpdate>(64);
        let progress_collector = tokio::spawn(async move {
            let mut last = 0.0;
            while let Some(p) = rx.recv().await {
                last = p.percent;
            }
            last
        });

        let res = fetcher.download(tx).await;
        let last_pct = progress_collector.await.unwrap();

        assert!(res.is_ok(), "{:?}", res.err());
        let written = std::fs::read(&output).unwrap();
        assert_eq!(written.len(), payload.len());
        assert_eq!(written, payload);
        assert!((last_pct - 100.0).abs() < f64::EPSILON);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn fetcher_resumes_from_sidecar_state() {
        let temp_dir = std::env::temp_dir().join(format!(
            "omniget_http_fetcher_resume_load_{}",
            now_unix_nanos()
        ));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let total: usize = 1024 * 1024;
        let payload: Vec<u8> = (0u8..=255).cycle().take(total).collect();

        let part = part_path_for(&temp_dir.join("file.bin"));
        let f = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&part)
            .await
            .unwrap();
        f.set_len(total as u64).await.unwrap();
        drop(f);

        let half = total / 2;
        let mut f = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&part)
            .await
            .unwrap();
        f.write_all(&payload[..half]).await.unwrap();
        f.flush().await.unwrap();
        drop(f);

        let resume_path = sidecar_path_for(&part);
        let url_hash_v = url_hash("test://payload");
        let state = ResumeState {
            r#type: "http_segmented".to_string(),
            url_hash: url_hash_v.clone(),
            total_bytes: total as u64,
            segments: vec![
                ResumeSegment {
                    begin: 0,
                    end: (half - 1) as u64,
                    downloaded: half as u64,
                },
                ResumeSegment {
                    begin: half as u64,
                    end: (total - 1) as u64,
                    downloaded: 0,
                },
            ],
            etag: Some("\"v1\"".to_string()),
            last_modified: None,
            final_url: None,
        };
        save_resume_state(&resume_path, &state).await.unwrap();

        let loaded = load_resume_state(&resume_path).unwrap();
        assert_eq!(loaded.url_hash, url_hash_v);
        assert_eq!(loaded.segments[0].downloaded, half as u64);
        assert_eq!(loaded.segments[1].downloaded, 0);
        assert_eq!(loaded.total_bytes, total as u64);
        assert_eq!(loaded.etag.as_deref(), Some("\"v1\""));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn fetcher_resume_sidecar_round_trip() {
        let temp_dir =
            std::env::temp_dir().join(format!("omniget_http_fetcher_resume_{}", now_unix_nanos()));
        std::fs::create_dir_all(&temp_dir).unwrap();
        let path = temp_dir.join("video.mp4.part.resume.json");
        let state = ResumeState {
            r#type: "http_segmented".to_string(),
            url_hash: "deadbeef".to_string(),
            total_bytes: 1024,
            segments: vec![
                ResumeSegment {
                    begin: 0,
                    end: 511,
                    downloaded: 100,
                },
                ResumeSegment {
                    begin: 512,
                    end: 1023,
                    downloaded: 0,
                },
            ],
            etag: None,
            last_modified: None,
            final_url: None,
        };
        save_resume_state(&path, &state).await.unwrap();
        let loaded = load_resume_state(&path).unwrap();
        assert_eq!(loaded.url_hash, "deadbeef");
        assert_eq!(loaded.segments.len(), 2);
        assert_eq!(loaded.segments[0].downloaded, 100);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[tokio::test]
    async fn zero_rtt_retires_excess_workers_under_host_cap_without_restarting() {
        let body: Vec<u8> = (0u8..=250).cycle().take(1024 * 1024).collect();
        let srv_body = body.clone();
        let active = Arc::new(AtomicU32::new(0));
        let active_c = Arc::clone(&active);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let b = srv_body.clone();
                let act = Arc::clone(&active_c);
                tokio::spawn(async move {
                    let cur = act.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut buf = vec![0u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    if cur > 2 {
                        let _ = stream
                            .write_all(b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy")
                            .await;
                        act.fetch_sub(1, Ordering::SeqCst);
                        return;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]).to_string();
                    let range = req
                        .lines()
                        .find_map(|l| {
                            l.strip_prefix("range: ")
                                .or_else(|| l.strip_prefix("Range: "))
                        })
                        .and_then(|v| v.trim().strip_prefix("bytes="))
                        .and_then(|r| {
                            let (s, e) = r.split_once('-')?;
                            Some((s.parse::<usize>().ok()?, e.parse::<usize>().ok()?))
                        });
                    if let Some((s, e)) = range {
                        let e = e.min(b.len() - 1);
                        let slice = &b[s..=e];
                        let head = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            slice.len(), s, e, b.len()
                        );
                        let _ = stream.write_all(head.as_bytes()).await;
                        for chunk in slice.chunks(32 * 1024) {
                            let _ = stream.write_all(chunk).await;
                            tokio::time::sleep(Duration::from_millis(2)).await;
                        }
                    } else {
                        let head = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",
                            b.len()
                        );
                        let _ = stream.write_all(head.as_bytes()).await;
                        for chunk in b.chunks(32 * 1024) {
                            if stream.write_all(chunk).await.is_err() {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(2)).await;
                        }
                    }
                    act.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });

        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("capped.bin");
        let limits = Arc::new(HostConnectionLimits::default());
        let cfg = HttpFetcherConfig {
            concurrent_segments: 6,
            min_size_for_chunked: 128 * 1024,
            retry_backoff: Duration::from_millis(20),
            use_sidecar_resume: false,
            host_limits: Some(limits),
            ..Default::default()
        };
        let fetcher = HttpFetcher::new(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            format!("http://{}/capped.bin", addr),
            out.clone(),
        )
        .with_config(cfg);
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        fetcher.download(tx).await.unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), body);
    }

    #[tokio::test]
    async fn confined_resume_keeps_ranges_without_replaying_origin_headers_at_the_cdn() {
        let (origin, origin_log) =
            test_server::spawn(|_, _| test_server::Reply::new(410, Vec::new())).await;
        let (edge, edge_log) =
            test_server::spawn(|_, req| test_server::serve_bytes(b"fixture", req)).await;
        let (cdn, log) = test_server::spawn(move |_, _| {
            test_server::Reply::new(307, Vec::new()).header("Location", &edge)
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("resume.bin");
        let part = part_path_for(&out);
        let url = format!("{origin}/asset");
        std::fs::write(&part, b"fix").unwrap();
        let state = ResumeState {
            r#type: "http_streaming".into(),
            url_hash: url_hash(&url),
            total_bytes: 7,
            segments: Vec::new(),
            etag: Some("\"v1\"".into()),
            last_modified: None,
            final_url: Some(cdn),
        };
        save_resume_state(&sidecar_path_for(&part), &state)
            .await
            .unwrap();

        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert("x-udemy-authorization", "secret".parse().unwrap());
        let fetcher = HttpFetcher::new(client, url, out.clone())
            .with_headers(headers)
            .with_redirect_guard(Arc::new(|hop| {
                if hop.host_str() == Some("127.0.0.1") {
                    Ok(())
                } else {
                    Err("unexpected destination".into())
                }
            }));
        let (tx, _rx) = tokio::sync::mpsc::channel(64);
        fetcher.download(tx).await.unwrap();
        assert_eq!(std::fs::read(out).unwrap(), b"fixture");
        assert!(origin_log.lock().unwrap().is_empty());
        let requests = log.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].range(), Some((3, None)));
        assert_eq!(requests[0].header("if-range"), Some("\"v1\""));
        assert_eq!(requests[0].header("x-udemy-authorization"), None);
        let requests = edge_log.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].range(), Some((3, None)));
        assert_eq!(requests[0].header("if-range"), None);
        assert_eq!(requests[0].header("x-udemy-authorization"), None);
    }

    #[tokio::test]
    async fn overlap_mismatch_restarts_cleanly_instead_of_corrupting() {
        let new_body: Vec<u8> = (10u8..=240).cycle().take(512 * 1024).collect();
        let srv_body = new_body.clone();
        let (base, _log) =
            test_server::spawn(move |_, req| test_server::serve_bytes(&srv_body, req)).await;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("changed.bin");
        let part = part_path_for(&out);
        let sidecar = sidecar_path_for(&part);
        let url = format!("{}/changed.bin", base);

        let mut stale_part = vec![0xAAu8; new_body.len()];
        stale_part[..256 * 1024].fill(0x55);
        std::fs::write(&part, &stale_part).unwrap();
        let state = ResumeState {
            r#type: "http_segmented".into(),
            url_hash: url_hash(&url),
            total_bytes: new_body.len() as u64,
            segments: vec![ResumeSegment {
                begin: 0,
                end: (new_body.len() - 1) as u64,
                downloaded: 128 * 1024,
            }],
            etag: None,
            last_modified: None,
            final_url: None,
        };
        save_resume_state(&sidecar, &state).await.unwrap();

        let cfg = HttpFetcherConfig {
            concurrent_segments: 4,
            min_size_for_chunked: 128 * 1024,
            host_limits: None,
            ..Default::default()
        };
        let fetcher = HttpFetcher::new(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            url,
            out.clone(),
        )
        .with_config(cfg);
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        fetcher.download(tx).await.unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), new_body);
    }
}

#[cfg(test)]
mod range_header_tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue, CONTENT_RANGE, RANGE, REFERER};

    #[test]
    fn range_is_stripped_but_everything_else_survives() {
        let mut headers = HeaderMap::new();
        headers.insert(RANGE, HeaderValue::from_static("bytes=0-"));
        headers.insert(
            REFERER,
            HeaderValue::from_static("https://example.com/watch"),
        );

        let cleaned = headers_without_range(&headers);

        assert!(cleaned.get(RANGE).is_none());
        assert_eq!(
            cleaned.get(REFERER).unwrap(),
            "https://example.com/watch",
            "stripping Range must not disturb the auth headers the download needs"
        );
        assert!(headers.get(RANGE).is_some());
    }

    #[test]
    fn headers_without_range_is_a_no_op_when_there_is_none() {
        let mut headers = HeaderMap::new();
        headers.insert(REFERER, HeaderValue::from_static("https://example.com/"));
        assert_eq!(headers_without_range(&headers).len(), 1);
        assert_eq!(headers_without_range(&HeaderMap::new()).len(), 0);
    }

    #[test]
    fn content_range_start_reads_the_first_byte_offset() {
        let mut headers = HeaderMap::new();
        headers.insert(
            CONTENT_RANGE,
            HeaderValue::from_static("bytes 1048576-2097151/8388608"),
        );
        assert_eq!(content_range_start(&headers), Some(1_048_576));

        headers.insert(CONTENT_RANGE, HeaderValue::from_static("bytes 0-0/8388608"));
        assert_eq!(content_range_start(&headers), Some(0));
    }

    #[test]
    fn content_range_start_gives_up_quietly_on_anything_odd() {
        let mut headers = HeaderMap::new();
        assert_eq!(content_range_start(&headers), None);

        headers.insert(CONTENT_RANGE, HeaderValue::from_static("bytes */8388608"));
        assert_eq!(content_range_start(&headers), None);

        headers.insert(CONTENT_RANGE, HeaderValue::from_static("items 0-1/2"));
        assert_eq!(content_range_start(&headers), None);
    }
}

#[cfg(test)]
pub(crate) mod test_server {
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Debug, Clone)]
    #[allow(dead_code)]
    pub struct Req {
        pub method: String,
        pub path: String,
        pub headers: Vec<(String, String)>,
    }

    impl Req {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v.as_str())
        }

        pub fn range(&self) -> Option<(u64, Option<u64>)> {
            let spec = self.header("range")?.strip_prefix("bytes=")?;
            let (a, b) = spec.split_once('-')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()))
        }
    }

    pub struct Reply {
        pub status: u16,
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
        pub cut_after: Option<usize>,
        pub stall: bool,
    }

    impl Reply {
        pub fn new(status: u16, body: Vec<u8>) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body,
                cut_after: None,
                stall: false,
            }
        }
        pub fn header(mut self, k: &str, v: &str) -> Self {
            self.headers.push((k.to_string(), v.to_string()));
            self
        }
    }

    pub fn serve_bytes(body: &[u8], req: &Req) -> Reply {
        let total = body.len() as u64;
        if let Some((start, end)) = req.range() {
            let end = end.unwrap_or(total - 1).min(total - 1);
            let slice = body[start as usize..=end as usize].to_vec();
            return Reply::new(206, slice)
                .header(
                    "Content-Range",
                    &format!("bytes {}-{}/{}", start, end, total),
                )
                .header("Accept-Ranges", "bytes");
        }
        Reply::new(200, body.to_vec()).header("Accept-Ranges", "bytes")
    }

    pub type Log = Arc<Mutex<Vec<Req>>>;

    pub async fn spawn<F>(handler: F) -> (String, Log)
    where
        F: Fn(usize, &Req) -> Reply + Send + Sync + 'static,
    {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let handler = Arc::new(handler);
        let log_srv = log.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let handler = handler.clone();
                let log = log_srv.clone();
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0u8; 4096];
                    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                        match stream.read(&mut buf).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => raw.extend_from_slice(&buf[..n]),
                        }
                    }
                    let text = String::from_utf8_lossy(&raw).to_string();
                    let mut lines = text.split("\r\n");
                    let mut first = lines.next().unwrap_or("").split_whitespace();
                    let method = first.next().unwrap_or("").to_string();
                    let path = first.next().unwrap_or("").to_string();
                    let headers = lines
                        .take_while(|l| !l.is_empty())
                        .filter_map(|l| l.split_once(':'))
                        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
                        .collect();
                    let req = Req {
                        method,
                        path,
                        headers,
                    };
                    let idx = {
                        let mut l = log.lock().unwrap();
                        l.push(req.clone());
                        l.len() - 1
                    };
                    let reply = handler(idx, &req);
                    let mut head = format!("HTTP/1.1 {} X\r\nConnection: close\r\n", reply.status);
                    head.push_str(&format!("Content-Length: {}\r\n", reply.body.len()));
                    for (k, v) in &reply.headers {
                        head.push_str(&format!("{}: {}\r\n", k, v));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes()).await;
                    if req.method == "HEAD" {
                        return;
                    }
                    let n = reply
                        .cut_after
                        .unwrap_or(reply.body.len())
                        .min(reply.body.len());
                    let _ = stream.write_all(&reply.body[..n]).await;
                    let _ = stream.flush().await;
                    if reply.stall {
                        tokio::time::sleep(std::time::Duration::from_secs(60)).await;
                    }
                });
            }
        });
        (base, log)
    }
}

#[cfg(test)]
mod identity_tests {
    use super::*;

    #[tokio::test]
    async fn segmented_and_streaming_requests_ask_for_identity_encoding() {
        let payload: Vec<u8> = (0u8..=255).cycle().take(600 * 1024).collect();
        let body = payload.clone();
        let (base, log) =
            test_server::spawn(move |_, req| test_server::serve_bytes(&body, req)).await;
        let dir =
            std::env::temp_dir().join(format!("omniget_fetcher_identity_{}", now_unix_nanos()));
        std::fs::create_dir_all(&dir).unwrap();
        let output = dir.join("f.bin");
        let cfg = HttpFetcherConfig {
            min_size_for_chunked: 128 * 1024,
            segment_size_hint: 128 * 1024,
            concurrent_segments: 3,
            use_sidecar_resume: false,
            host_limits: None,
            ..Default::default()
        };
        let fetcher = HttpFetcher::new(
            reqwest::Client::builder().no_proxy().build().unwrap(),
            format!("{}/f.bin", base),
            output.clone(),
        )
        .with_config(cfg);
        let (tx, mut rx) = tokio::sync::mpsc::channel(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        fetcher.download(tx).await.unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), payload);
        let reqs = log.lock().unwrap().clone();
        let gets: Vec<_> = reqs
            .iter()
            .filter(|r| r.method == "GET" && r.range().is_some_and(|(s, _)| s > 0))
            .collect();
        assert!(!gets.is_empty(), "expected ranged segment GETs: {reqs:?}");
        for r in gets {
            assert_eq!(r.header("accept-encoding"), Some("identity"), "{r:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn pause_preserves_part_and_sidecar_and_relink_updates_url_hash() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("movie.mp4");
        let part = part_path_for(&out);
        let sidecar = sidecar_path_for(&part);

        let state = ResumeState {
            r#type: "http_segmented".into(),
            url_hash: url_hash("https://cdn1.example.com/expired.mp4"),
            total_bytes: 10_000,
            segments: vec![ResumeSegment {
                begin: 0,
                end: 9999,
                downloaded: 4000,
            }],
            etag: None,
            last_modified: None,
            final_url: None,
        };
        save_resume_state(&sidecar, &state).await.unwrap();

        let relinked =
            relink_resume_sidecar(&part, "https://cdn2.example.com/fresh.mp4", 10_000).unwrap();
        assert!(relinked);
        let loaded = load_resume_state(&sidecar).unwrap();
        assert_eq!(
            loaded.url_hash,
            url_hash("https://cdn2.example.com/fresh.mp4")
        );
        assert_eq!(loaded.segments[0].downloaded, 4000);

        let mismatch = relink_resume_sidecar(&part, "https://cdn2.example.com/other.mp4", 20_000);
        assert!(mismatch.is_err());
    }

    #[test]
    fn probe_parses_case_insensitive_disposition_content_location_and_s3_query() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::CONTENT_DISPOSITION,
            "attachment; FILENAME=\"UpperCase.zip\"".parse().unwrap(),
        );
        assert_eq!(header_filename(&h).as_deref(), Some("UpperCase.zip"));

        let mut h2 = reqwest::header::HeaderMap::new();
        h2.insert(
            reqwest::header::CONTENT_LOCATION,
            "/files/report%20v2.pdf?sig=1".parse().unwrap(),
        );
        assert_eq!(header_filename(&h2).as_deref(), Some("report v2.pdf"));

        let s3 = "https://bucket.s3.amazonaws.com/blob?response-content-disposition=attachment%3B%20filename%3D%22dataset.tar.gz%22";
        assert_eq!(
            query_disposition_filename(s3).as_deref(),
            Some("dataset.tar.gz")
        );
    }
}
