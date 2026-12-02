use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::anyhow;
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;
use tokio::sync::{mpsc, Mutex};
use tokio_util::sync::CancellationToken;

use crate::core::bandwidth_limiter;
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

const SEG_PENDING: u8 = 0;
const SEG_RUNNING: u8 = 1;
const SEG_DONE: u8 = 2;
const SEG_FAILED: u8 = 3;

const DEFAULT_MIN_SIZE_FOR_CHUNKED: u64 = 4 * 1024 * 1024;
const DEFAULT_SEGMENT_SIZE_HINT: u64 = 4 * 1024 * 1024;
const DEFAULT_CONCURRENT_SEGMENTS: usize = 8;
const DEFAULT_CONNECT_TIMEOUT_SECS: u64 = 10;
const DEFAULT_READ_TIMEOUT_SECS: u64 = 30;
const DEFAULT_MAX_RETRIES_PER_SEGMENT: u32 = 3;
const DEFAULT_STEAL_THRESHOLD_SECS: u64 = 2;
const DEFAULT_STEAL_MIN_CHUNK_SIZE: u64 = 512 * 1024;
const DEFAULT_RESUME_SAVE_INTERVAL_SECS: u64 = 2;
const WRITE_BUFFER_BYTES: usize = 256 * 1024;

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
}

#[derive(Debug, Clone)]
pub struct HttpFetcherResult {
    pub bytes_written: u64,
}

#[derive(Debug)]
struct Segment {
    id: usize,
    begin: u64,
    end_ceiling: AtomicU64,
    downloaded: AtomicU64,
    state: AtomicU8,
    last_progress_unix_nanos: AtomicU64,
    speed_baseline_unix_nanos: AtomicU64,
    speed_baseline_downloaded: AtomicU64,
}

impl Segment {
    fn new(id: usize, begin: u64, end: u64, downloaded: u64) -> Self {
        Self {
            id,
            begin,
            end_ceiling: AtomicU64::new(end),
            downloaded: AtomicU64::new(downloaded),
            state: AtomicU8::new(SEG_PENDING),
            last_progress_unix_nanos: AtomicU64::new(now_unix_nanos()),
            speed_baseline_unix_nanos: AtomicU64::new(now_unix_nanos()),
            speed_baseline_downloaded: AtomicU64::new(downloaded),
        }
    }

    fn remaining(&self) -> u64 {
        let end = self.end_ceiling.load(Ordering::Relaxed);
        let dl = self.downloaded.load(Ordering::Relaxed);
        let total = end.saturating_sub(self.begin) + 1;
        total.saturating_sub(dl)
    }

    fn estimated_seconds_remaining(&self, fallback_large: bool) -> u64 {
        let now = now_unix_nanos();
        let baseline_t = self.speed_baseline_unix_nanos.load(Ordering::Relaxed);
        let baseline_d = self.speed_baseline_downloaded.load(Ordering::Relaxed);
        let cur_d = self.downloaded.load(Ordering::Relaxed);
        let elapsed_ns = now.saturating_sub(baseline_t);
        if elapsed_ns < 1_000_000_000 || cur_d <= baseline_d {
            if fallback_large {
                u64::MAX / 2
            } else {
                0
            }
        } else {
            let bytes_per_sec =
                (cur_d - baseline_d) as u128 * 1_000_000_000u128 / elapsed_ns as u128;
            (self.remaining() as u128)
                .checked_div(bytes_per_sec)
                .map_or(u64::MAX / 2, |v| v as u64)
        }
    }
}

fn now_unix_nanos() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

pub struct HttpFetcher {
    client: reqwest::Client,
    url: String,
    output_path: PathBuf,
    headers: Option<reqwest::header::HeaderMap>,
    cancel: Option<CancellationToken>,
    pause_flag: Option<Arc<AtomicBool>>,
    pre_probe: Option<RemoteProbe>,
    preserve_last_modified: bool,
    config: HttpFetcherConfig,
}

impl HttpFetcher {
    pub fn new(client: reqwest::Client, url: String, output_path: PathBuf) -> Self {
        Self {
            client,
            url,
            output_path,
            headers: None,
            cancel: None,
            pause_flag: None,
            pre_probe: None,
            preserve_last_modified: false,
            config: HttpFetcherConfig::default(),
        }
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

    pub fn with_config(mut self, config: HttpFetcherConfig) -> Self {
        self.config = config;
        self
    }

    fn is_paused(&self) -> bool {
        self.pause_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
    }

    pub async fn download(
        &self,
        progress_tx: mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let remote = match &self.pre_probe {
            Some(p) => p.clone(),
            None => self.probe().await?,
        };
        let effective_url = remote.final_url.as_deref().unwrap_or(&self.url);

        let part_path = part_path_for(&self.output_path);
        if let Some(parent) = self.output_path.parent() {
            tokio::fs::create_dir_all(parent).await.ok();
        }

        let total = match remote.content_length {
            Some(t) if t > 0 => t,
            _ => {
                return self
                    .download_streaming(
                        effective_url,
                        &part_path,
                        remote.last_modified.as_deref(),
                        &progress_tx,
                    )
                    .await;
            }
        };

        if !remote.accept_ranges || total < self.config.min_size_for_chunked {
            return self
                .download_streaming(
                    effective_url,
                    &part_path,
                    remote.last_modified.as_deref(),
                    &progress_tx,
                )
                .await;
        }

        let resume_path = sidecar_path_for(&part_path);
        let url_hash = url_hash(&self.url);

        let initial_segments = if self.config.use_sidecar_resume {
            load_resume_state(&resume_path)
                .filter(|st| {
                    st.r#type == "http_segmented"
                        && st.total_bytes == total
                        && st.url_hash == url_hash
                })
                .map(|st| st.segments)
        } else {
            None
        };

        let segments = match initial_segments {
            Some(segs) if !segs.is_empty() => segs,
            _ => plan_segments(
                total,
                self.config.segment_size_hint,
                self.config.concurrent_segments,
            ),
        };

        ensure_part_file(&part_path, total).await?;

        let result = self
            .download_chunked(
                effective_url,
                &part_path,
                total,
                segments,
                &resume_path,
                &url_hash,
                &progress_tx,
            )
            .await;

        match result {
            Ok(()) => {
                tokio::fs::rename(&part_path, &self.output_path)
                    .await
                    .map_err(|e| anyhow!("rename .part to final failed: {}", e))?;
                if self.config.use_sidecar_resume {
                    let _ = tokio::fs::remove_file(&resume_path).await;
                }
                if self.preserve_last_modified {
                    if let Some(ref lm) = remote.last_modified {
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
            Err(e) => Err(e),
        }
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

    async fn download_streaming(
        &self,
        effective_url: &str,
        part_path: &Path,
        last_modified: Option<&str>,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<HttpFetcherResult> {
        let _ = tokio::fs::remove_file(part_path).await;

        let mut req = self.client.get(effective_url);
        if let Some(h) = &self.headers {
            req = req.headers(h.clone());
        }
        let mut identity = reqwest::header::HeaderMap::new();
        identity.insert(
            reqwest::header::ACCEPT_ENCODING,
            reqwest::header::HeaderValue::from_static("identity"),
        );
        let resp = req.headers(identity).send().await?;
        if resp.headers().contains_key("cf-mitigated") {
            return Err(anyhow!("HTTP 403 blocked by challenge (cf-mitigated)"));
        }
        if !resp.status().is_success() {
            return Err(anyhow!("HTTP {} downloading {}", resp.status(), self.url));
        }
        let resp_lm = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let total = header_content_length(resp.headers()).or_else(|| resp.content_length());

        let write_buf_bytes = if cfg!(test) {
            self.config.write_buffer_bytes
        } else {
            crate::core::hardware_profile::write_buffer_bytes_for_path(part_path)
        };
        let raw_file = tokio::fs::File::create(part_path).await?;
        let mut file = tokio::io::BufWriter::with_capacity(write_buf_bytes, raw_file);
        let mut downloaded: u64 = 0;
        let mut stream = resp.bytes_stream();

        let mut last_emit = std::time::Instant::now();
        let mut anchor_bytes = 0u64;
        let mut anchor_time = std::time::Instant::now();
        let mut speed_ema: f64 = 0.0;

        loop {
            if self.is_paused() {
                file.flush().await?;
                return Err(DownloadPaused.into());
            }
            if let Some(token) = &self.cancel {
                if token.is_cancelled() {
                    return Err(anyhow!("Download cancelled"));
                }
            }
            match tokio::time::timeout(self.config.read_timeout, stream.next()).await {
                Ok(Some(Ok(chunk))) => {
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
                            anchor_time = std::time::Instant::now();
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
                        last_emit = std::time::Instant::now();
                    }
                }
                Ok(Some(Err(e))) => return Err(anyhow!("stream error: {}", e)),
                Ok(None) => break,
                Err(_) => {
                    return Err(anyhow!(
                        "read timed out after {:?}",
                        self.config.read_timeout
                    ))
                }
            }
        }

        file.flush().await?;
        drop(file);
        tokio::fs::rename(part_path, &self.output_path).await?;
        if self.preserve_last_modified {
            if let Some(lm) = resp_lm.as_deref().or(last_modified) {
                apply_last_modified(&self.output_path, lm);
            }
        }
        let _ = progress_tx.send(ProgressUpdate::percent(100.0)).await;
        Ok(HttpFetcherResult {
            bytes_written: downloaded,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn download_chunked(
        &self,
        effective_url: &str,
        part_path: &Path,
        total: u64,
        seg_specs: Vec<ResumeSegment>,
        resume_path: &Path,
        url_hash: &str,
        progress_tx: &mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<()> {
        let segments: Arc<Mutex<Vec<Arc<Segment>>>> = Arc::new(Mutex::new(
            seg_specs
                .into_iter()
                .enumerate()
                .map(|(i, s)| Arc::new(Segment::new(i, s.begin, s.end, s.downloaded)))
                .collect(),
        ));

        let shared_file = Arc::new(
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(part_path)?,
        );

        let cancel = self.cancel.clone().unwrap_or_default().child_token();
        let progress_done = Arc::new(AtomicU64::new(0));
        for seg in segments.lock().await.iter() {
            progress_done.fetch_add(seg.downloaded.load(Ordering::Relaxed), Ordering::Relaxed);
        }

        let progress_pump = {
            let segments = segments.clone();
            let progress_tx = progress_tx.clone();
            let cancel = cancel.clone();
            tokio::spawn(async move {
                let mut last_emit = std::time::Instant::now() - Duration::from_secs(1);
                let mut anchor_bytes = 0u64;
                let mut anchor_time = std::time::Instant::now();
                let mut speed_ema: f64 = 0.0;
                let mut anchor_init = false;
                loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    let (dl, seg_progress): (u64, Vec<SegmentProgress>) = {
                        let segs = segments.lock().await;
                        let mut sum = 0u64;
                        let mut spans = Vec::with_capacity(segs.len());
                        for s in segs.iter() {
                            let d = s.downloaded.load(Ordering::Relaxed);
                            let end = s.end_ceiling.load(Ordering::Relaxed);
                            sum += d;
                            spans.push(SegmentProgress {
                                begin: s.begin,
                                downloaded: d,
                                end,
                            });
                        }
                        (sum, spans)
                    };
                    if !anchor_init {
                        anchor_bytes = dl;
                        anchor_time = std::time::Instant::now();
                        anchor_init = true;
                    }
                    if last_emit.elapsed() >= Duration::from_millis(200) {
                        let elapsed = anchor_time.elapsed().as_secs_f64();
                        if elapsed >= 0.4 {
                            let instant = (dl.saturating_sub(anchor_bytes)) as f64 / elapsed;
                            speed_ema = if speed_ema > 0.0 {
                                speed_ema * 0.6 + instant * 0.4
                            } else {
                                instant
                            };
                            anchor_bytes = dl;
                            anchor_time = std::time::Instant::now();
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
                        last_emit = std::time::Instant::now();
                    }
                }
            })
        };

        let resume_pump = if self.config.use_sidecar_resume {
            let segments = segments.clone();
            let resume_path = resume_path.to_path_buf();
            let url_hash = url_hash.to_string();
            let cancel = cancel.clone();
            let interval = self.config.resume_save_interval;
            Some(tokio::spawn(async move {
                loop {
                    if cancel.is_cancelled() {
                        break;
                    }
                    tokio::time::sleep(interval).await;
                    let snapshot = snapshot_segments(&segments).await;
                    let state = ResumeState {
                        r#type: "http_segmented".to_string(),
                        url_hash: url_hash.clone(),
                        total_bytes: total,
                        segments: snapshot,
                    };
                    if let Err(e) = save_resume_state(&resume_path, &state).await {
                        tracing::trace!("[http_fetcher] resume save failed: {}", e);
                    }
                }
            }))
        } else {
            None
        };

        let worker_count = self.config.concurrent_segments.max(1);
        let mut tasks = Vec::with_capacity(worker_count);
        let url = Arc::new(effective_url.to_string());
        let headers = self.headers.clone();
        let mut effective_cfg = self.config.clone();
        if !cfg!(test) {
            effective_cfg.write_buffer_bytes =
                crate::core::hardware_profile::write_buffer_bytes_for_path(part_path);
        }
        for _ in 0..worker_count {
            let segments = segments.clone();
            let cancel = cancel.clone();
            let pause_flag = self.pause_flag.clone();
            let client = self.client.clone();
            let url = url.clone();
            let headers = headers.clone();
            let file = shared_file.clone();
            let cfg = effective_cfg.clone();
            tasks.push(tokio::spawn(async move {
                worker_loop(
                    client, url, headers, file, segments, cancel, pause_flag, cfg,
                )
                .await
            }));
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

        let _ = shared_file.sync_data();

        if self.is_paused() || first_err.as_ref().is_some_and(is_paused_error) {
            if self.config.use_sidecar_resume {
                let snapshot = snapshot_segments(&segments).await;
                let state = ResumeState {
                    r#type: "http_segmented".to_string(),
                    url_hash: url_hash.to_string(),
                    total_bytes: total,
                    segments: snapshot,
                };
                let _ = save_resume_state(resume_path, &state).await;
            }
            return Err(DownloadPaused.into());
        }

        if let Some(e) = first_err {
            return Err(e);
        }

        let segs = segments.lock().await;
        let all_done = segs
            .iter()
            .all(|s| s.state.load(Ordering::Relaxed) == SEG_DONE);
        if !all_done {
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

async fn snapshot_segments(segments: &Arc<Mutex<Vec<Arc<Segment>>>>) -> Vec<ResumeSegment> {
    let segs = segments.lock().await;
    segs.iter()
        .map(|s| ResumeSegment {
            begin: s.begin,
            end: s.end_ceiling.load(Ordering::Relaxed),
            downloaded: s.downloaded.load(Ordering::Relaxed),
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

    if let Some(resp) = head {
        let final_url = resp.url().to_string();
        let h = resp.headers();
        let content_length = header_content_length(h);
        let accept_ranges = h
            .get(reqwest::header::ACCEPT_RANGES)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("bytes"))
            .unwrap_or(false);
        if content_length.is_some() {
            return Ok(RemoteProbe {
                content_length,
                accept_ranges,
                content_type: h
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string()),
                filename: header_filename(h).or_else(|| query_disposition_filename(&final_url)),
                last_modified: h
                    .get(reqwest::header::LAST_MODIFIED)
                    .and_then(|v| v.to_str().ok())
                    .map(|s| s.to_string()),
                final_url: Some(final_url),
                method: "HEAD",
            });
        }
    }

    let range_probe = send_range_probe(client, url, headers, "bytes=1-1", timeout).await?;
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
    let probe = if status == reqwest::StatusCode::PARTIAL_CONTENT {
        RemoteProbe {
            content_length: content_range_total(&h),
            accept_ranges: content_range_total(&h).is_some(),
            content_type,
            filename,
            last_modified,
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
            final_url: Some(final_url),
            method: "GET range",
        }
    };
    drop(resp);
    Ok(probe)
}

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

#[allow(clippy::too_many_arguments)]
async fn worker_loop(
    client: reqwest::Client,
    url: Arc<String>,
    headers: Option<reqwest::header::HeaderMap>,
    shared_file: Arc<std::fs::File>,
    segments: Arc<Mutex<Vec<Arc<Segment>>>>,
    cancel: CancellationToken,
    pause_flag: Option<Arc<AtomicBool>>,
    cfg: HttpFetcherConfig,
) -> anyhow::Result<()> {
    loop {
        if pause_flag
            .as_ref()
            .is_some_and(|f| f.load(Ordering::Relaxed))
        {
            return Err(DownloadPaused.into());
        }
        if cancel.is_cancelled() {
            return Ok(());
        }

        let claimed = claim_pending_or_steal(&segments, &cfg).await;
        let seg = match claimed {
            Some(s) => s,
            None => return Ok(()),
        };

        let mut attempt: u32 = 0;
        loop {
            if pause_flag
                .as_ref()
                .is_some_and(|f| f.load(Ordering::Relaxed))
            {
                seg.state.store(SEG_PENDING, Ordering::Relaxed);
                return Err(DownloadPaused.into());
            }
            if cancel.is_cancelled() {
                return Ok(());
            }
            match download_segment(
                &client,
                &url,
                headers.as_ref(),
                &shared_file,
                &seg,
                &cancel,
                pause_flag.as_deref(),
                &cfg,
            )
            .await
            {
                Ok(()) => {
                    seg.state.store(SEG_DONE, Ordering::Relaxed);
                    break;
                }
                Err(e) => {
                    if is_paused_error(&e)
                        || pause_flag
                            .as_ref()
                            .is_some_and(|f| f.load(Ordering::Relaxed))
                    {
                        seg.state.store(SEG_PENDING, Ordering::Relaxed);
                        return Err(DownloadPaused.into());
                    }
                    if cancel.is_cancelled() {
                        return Ok(());
                    }
                    if is_fatal(&e) {
                        seg.state.store(SEG_FAILED, Ordering::Relaxed);
                        return Err(e);
                    }
                    attempt += 1;
                    if attempt >= cfg.max_retries_per_segment {
                        seg.state.store(SEG_FAILED, Ordering::Relaxed);
                        return Err(e);
                    }
                    let delay = cfg.retry_backoff * attempt.min(5);
                    tracing::warn!(
                        "[http_fetcher] segment {}: attempt {}/{} failed: {}",
                        seg.id,
                        attempt,
                        cfg.max_retries_per_segment,
                        e
                    );
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }
}

async fn claim_pending_or_steal(
    segments: &Arc<Mutex<Vec<Arc<Segment>>>>,
    cfg: &HttpFetcherConfig,
) -> Option<Arc<Segment>> {
    {
        let mut segs = segments.lock().await;
        for s in segs.iter() {
            if s.state.load(Ordering::Relaxed) == SEG_PENDING {
                s.state.store(SEG_RUNNING, Ordering::Relaxed);
                s.last_progress_unix_nanos
                    .store(now_unix_nanos(), Ordering::Relaxed);
                s.speed_baseline_unix_nanos
                    .store(now_unix_nanos(), Ordering::Relaxed);
                s.speed_baseline_downloaded
                    .store(s.downloaded.load(Ordering::Relaxed), Ordering::Relaxed);
                return Some(s.clone());
            }
        }
        if let Some(stolen) = try_steal(&mut segs, cfg) {
            return Some(stolen);
        }
    }
    None
}

fn try_steal(segs: &mut Vec<Arc<Segment>>, cfg: &HttpFetcherConfig) -> Option<Arc<Segment>> {
    let mut victim: Option<Arc<Segment>> = None;
    let mut victim_score: u64 = 0;
    for s in segs.iter() {
        if s.state.load(Ordering::Relaxed) != SEG_RUNNING {
            continue;
        }
        let remain = s.remaining();
        if remain < cfg.steal_min_chunk_size {
            continue;
        }
        let est = s.estimated_seconds_remaining(true);
        if est <= cfg.steal_threshold.as_secs() {
            continue;
        }
        if est > victim_score {
            victim_score = est;
            victim = Some(s.clone());
        }
    }
    let victim = victim?;
    let remain = victim.remaining();
    if remain < cfg.steal_min_chunk_size {
        return None;
    }
    let half = remain / 2;
    if half < cfg.steal_min_chunk_size {
        return None;
    }
    let old_end = victim.end_ceiling.load(Ordering::Relaxed);
    let new_begin_for_helper = old_end - half + 1;
    let new_end_for_victim = new_begin_for_helper - 1;
    if new_begin_for_helper <= victim.begin + victim.downloaded.load(Ordering::Relaxed) {
        return None;
    }
    victim
        .end_ceiling
        .store(new_end_for_victim, Ordering::Relaxed);

    let next_id = segs.iter().map(|s| s.id).max().unwrap_or(0) + 1;
    let helper = Arc::new(Segment::new(next_id, new_begin_for_helper, old_end, 0));
    helper.state.store(SEG_RUNNING, Ordering::Relaxed);
    helper
        .last_progress_unix_nanos
        .store(now_unix_nanos(), Ordering::Relaxed);
    helper
        .speed_baseline_unix_nanos
        .store(now_unix_nanos(), Ordering::Relaxed);
    segs.push(helper.clone());
    tracing::debug!(
        "[http_fetcher] stole {} bytes from segment {} → helper segment {}",
        half,
        victim.id,
        helper.id
    );
    Some(helper)
}

#[allow(clippy::too_many_arguments)]
async fn download_segment(
    client: &reqwest::Client,
    url: &str,
    headers: Option<&reqwest::header::HeaderMap>,
    shared_file: &Arc<std::fs::File>,
    seg: &Arc<Segment>,
    cancel: &CancellationToken,
    pause_flag: Option<&AtomicBool>,
    cfg: &HttpFetcherConfig,
) -> anyhow::Result<()> {
    let begin = seg.begin;
    let end = seg.end_ceiling.load(Ordering::Relaxed);
    let already = seg.downloaded.load(Ordering::Relaxed);
    if begin + already > end {
        return Ok(());
    }
    let range_start = begin + already;

    let mut req = client.get(url);
    if let Some(h) = headers {
        req = req.headers(headers_without_range(h));
    }
    req = req.header(
        reqwest::header::RANGE,
        format!("bytes={}-{}", range_start, end),
    );
    let mut identity = reqwest::header::HeaderMap::new();
    identity.insert(
        reqwest::header::ACCEPT_ENCODING,
        reqwest::header::HeaderValue::from_static("identity"),
    );
    req = req.headers(identity);

    let resp = tokio::time::timeout(cfg.connect_timeout, req.send())
        .await
        .map_err(|_| anyhow!("connect timeout"))??;

    if resp.headers().contains_key("cf-mitigated") {
        return Err(anyhow!("HTTP 403 blocked by challenge (cf-mitigated)"));
    }

    let status = resp.status();
    if status != reqwest::StatusCode::PARTIAL_CONTENT {
        if status.is_success() {
            return Err(anyhow!("server did not honor Range (HTTP 200)"));
        }
        return Err(anyhow!("HTTP {}", status));
    }

    if let Some(start) = content_range_start(resp.headers()) {
        if start != range_start {
            return Err(anyhow!(
                "server answered range at byte {} but {} was requested",
                start,
                range_start
            ));
        }
    }

    if let Some(ct) = resp.headers().get(reqwest::header::CONTENT_TYPE) {
        if let Ok(s) = ct.to_str() {
            if s.contains("text/html") {
                return Err(anyhow!("server returned HTML instead of media"));
            }
        }
    }

    let buf_cap = cfg.write_buffer_bytes.max(64 * 1024);
    let mut stream = resp.bytes_stream();
    let mut written: u64 = 0;
    let mut write_buf: Vec<u8> = Vec::with_capacity(buf_cap);
    let started = std::time::Instant::now();
    tracing::debug!(
        "[http_fetcher] segment {}: GET bytes={}-{} ({} bytes)",
        seg.id,
        range_start,
        end,
        (end - range_start) + 1
    );
    let mut stop_reason = "eof";
    loop {
        if pause_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
            if !write_buf.is_empty() {
                let flush_offset = range_start + written;
                let flush_len = write_buf.len() as u64;
                let file_clone = shared_file.clone();
                let payload = std::mem::take(&mut write_buf);
                crate::core::blocking::spawn_blocking(move || {
                    pwrite_all(&file_clone, flush_offset, &payload)
                })
                .await
                .map_err(|e| anyhow!("write task failed: {}", e))??;
                seg.downloaded.fetch_add(flush_len, Ordering::Relaxed);
            }
            return Err(DownloadPaused.into());
        }
        if cancel.is_cancelled() {
            return Err(anyhow!("Download cancelled"));
        }
        let cur_end = seg.end_ceiling.load(Ordering::Relaxed);
        let target = (cur_end + 1).saturating_sub(range_start);
        if written + write_buf.len() as u64 >= target {
            let needed = target.saturating_sub(written) as usize;
            if needed > 0 && !write_buf.is_empty() {
                write_buf.truncate(needed);
                let flush_offset = range_start + written;
                let flush_len = write_buf.len() as u64;
                let file_clone = shared_file.clone();
                let payload = std::mem::take(&mut write_buf);
                crate::core::blocking::spawn_blocking(move || {
                    pwrite_all(&file_clone, flush_offset, &payload)
                })
                .await
                .map_err(|e| anyhow!("write task failed: {}", e))??;
                written += flush_len;
                seg.downloaded.fetch_add(flush_len, Ordering::Relaxed);
                seg.last_progress_unix_nanos
                    .store(now_unix_nanos(), Ordering::Relaxed);
            }
            stop_reason = if cur_end < end {
                "ceiling shrank"
            } else {
                "done"
            };
            break;
        }
        let res = tokio::time::timeout(cfg.read_timeout, stream.next()).await;
        match res {
            Ok(Some(Ok(chunk))) => {
                if chunk.is_empty() {
                    continue;
                }
                let buffered_total = written + write_buf.len() as u64;
                let mut take = chunk.len() as u64;
                let max_allowed = target.saturating_sub(buffered_total);
                if take > max_allowed {
                    take = max_allowed;
                }
                if take == 0 {
                    continue;
                }
                bandwidth_limiter::throttle(take as usize, Some(cancel)).await;
                write_buf.extend_from_slice(&chunk[..take as usize]);
                let hit_target = written + write_buf.len() as u64 >= target;
                if write_buf.len() >= buf_cap
                    || hit_target
                    || pause_flag.is_some_and(|f| f.load(Ordering::Relaxed))
                {
                    let flush_offset = range_start + written;
                    let flush_len = write_buf.len() as u64;
                    let file_clone = shared_file.clone();
                    let payload = std::mem::replace(
                        &mut write_buf,
                        if hit_target {
                            Vec::new()
                        } else {
                            Vec::with_capacity(buf_cap)
                        },
                    );
                    crate::core::blocking::spawn_blocking(move || {
                        pwrite_all(&file_clone, flush_offset, &payload)
                    })
                    .await
                    .map_err(|e| anyhow!("write task failed: {}", e))??;
                    written += flush_len;
                    seg.downloaded.fetch_add(flush_len, Ordering::Relaxed);
                    seg.last_progress_unix_nanos
                        .store(now_unix_nanos(), Ordering::Relaxed);
                    if pause_flag.is_some_and(|f| f.load(Ordering::Relaxed)) {
                        return Err(DownloadPaused.into());
                    }
                }
            }
            Ok(Some(Err(e))) => {
                if !write_buf.is_empty() {
                    let flush_offset = range_start + written;
                    let flush_len = write_buf.len() as u64;
                    let file_clone = shared_file.clone();
                    let payload = std::mem::take(&mut write_buf);
                    if let Ok(Ok(())) = crate::core::blocking::spawn_blocking(move || {
                        pwrite_all(&file_clone, flush_offset, &payload)
                    })
                    .await
                    {
                        written += flush_len;
                        seg.downloaded.fetch_add(flush_len, Ordering::Relaxed);
                    }
                }
                tracing::debug!(
                    "[http_fetcher] segment {}: stream error after {} bytes: {}",
                    seg.id,
                    written,
                    e
                );
                return Err(anyhow!("stream error: {}", e));
            }
            Ok(None) => break,
            Err(_) => {
                if !write_buf.is_empty() {
                    let flush_offset = range_start + written;
                    let flush_len = write_buf.len() as u64;
                    let file_clone = shared_file.clone();
                    let payload = std::mem::take(&mut write_buf);
                    if let Ok(Ok(())) = crate::core::blocking::spawn_blocking(move || {
                        pwrite_all(&file_clone, flush_offset, &payload)
                    })
                    .await
                    {
                        written += flush_len;
                        seg.downloaded.fetch_add(flush_len, Ordering::Relaxed);
                    }
                }
                tracing::debug!(
                    "[http_fetcher] segment {}: read timeout after {} bytes",
                    seg.id,
                    written
                );
                return Err(anyhow!("read timed out after {:?}", cfg.read_timeout));
            }
        }
    }
    if !write_buf.is_empty() {
        let cur_end = seg.end_ceiling.load(Ordering::Relaxed);
        let target = (cur_end + 1).saturating_sub(range_start);
        let needed = target.saturating_sub(written) as usize;
        write_buf.truncate(needed);
        if !write_buf.is_empty() {
            let flush_offset = range_start + written;
            let flush_len = write_buf.len() as u64;
            let file_clone = shared_file.clone();
            let payload = std::mem::take(&mut write_buf);
            crate::core::blocking::spawn_blocking(move || {
                pwrite_all(&file_clone, flush_offset, &payload)
            })
            .await
            .map_err(|e| anyhow!("write task failed: {}", e))??;
            written += flush_len;
            seg.downloaded.fetch_add(flush_len, Ordering::Relaxed);
            seg.last_progress_unix_nanos
                .store(now_unix_nanos(), Ordering::Relaxed);
        }
    }
    let cur_end = seg.end_ceiling.load(Ordering::Relaxed);
    let cur_target = (cur_end - begin) + 1;
    let cur_dl = seg.downloaded.load(Ordering::Relaxed);
    tracing::debug!(
        "[http_fetcher] segment {}: {} bytes in {:.2}s ({})",
        seg.id,
        written,
        started.elapsed().as_secs_f64(),
        stop_reason
    );
    if cur_dl < cur_target {
        return Err(anyhow!(
            "incomplete segment: {} of {} bytes",
            cur_dl,
            cur_target
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn pwrite_all(file: &std::fs::File, offset: u64, data: &[u8]) -> std::io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(data, offset)
}

#[cfg(windows)]
fn pwrite_all(file: &std::fs::File, offset: u64, mut data: &[u8]) -> std::io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut cur = offset;
    while !data.is_empty() {
        let n = file.seek_write(data, cur)?;
        if n == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::WriteZero,
                "failed to write whole buffer",
            ));
        }
        cur += n as u64;
        data = &data[n..];
    }
    Ok(())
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
        crate::core::blocking::spawn_blocking(move || -> std::io::Result<()> {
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
    fn segment_remaining_zero_when_done() {
        let seg = Segment::new(0, 0, 99, 100);
        assert_eq!(seg.remaining(), 0);
    }

    #[test]
    fn segment_remaining_partial() {
        let seg = Segment::new(0, 0, 99, 40);
        assert_eq!(seg.remaining(), 60);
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

        let client = reqwest::Client::builder().build().unwrap();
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

        let client = reqwest::Client::builder().build().unwrap();
        let output = temp_dir.join("file.bin");
        let url = format!("http://{}/file.bin", addr);
        let cfg = HttpFetcherConfig {
            min_size_for_chunked: 256 * 1024,
            segment_size_hint: 256 * 1024,
            concurrent_segments: 4,
            connect_timeout: Duration::from_secs(5),
            read_timeout: Duration::from_secs(15),
            use_sidecar_resume: false,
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
        };
        save_resume_state(&resume_path, &state).await.unwrap();

        let loaded = load_resume_state(&resume_path).unwrap();
        assert_eq!(loaded.url_hash, url_hash_v);
        assert_eq!(loaded.segments[0].downloaded, half as u64);
        assert_eq!(loaded.segments[1].downloaded, 0);
        assert_eq!(loaded.total_bytes, total as u64);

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
        };
        save_resume_state(&path, &state).await.unwrap();
        let loaded = load_resume_state(&path).unwrap();
        assert_eq!(loaded.url_hash, "deadbeef");
        assert_eq!(loaded.segments.len(), 2);
        assert_eq!(loaded.segments[0].downloaded, 100);
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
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
            ..Default::default()
        };
        let fetcher = HttpFetcher::new(
            reqwest::Client::new(),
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
