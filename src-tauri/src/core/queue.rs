use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

static EMIT_COUNT: AtomicU64 = AtomicU64::new(0);
static QUEUE_BROADCAST: OnceLock<tokio::sync::broadcast::Sender<String>> = OnceLock::new();
static SCHEDULER_NOTIFY: OnceLock<tokio::sync::Notify> = OnceLock::new();
static SCHEDULER_WAKEUPS: AtomicU64 = AtomicU64::new(0);

fn scheduler_notify() -> &'static tokio::sync::Notify {
    SCHEDULER_NOTIFY.get_or_init(tokio::sync::Notify::new)
}

pub fn notify_scheduler() {
    scheduler_notify().notify_one();
}

pub fn scheduler_wakeups() -> u64 {
    SCHEDULER_WAKEUPS.load(Ordering::Relaxed)
}

pub fn compute_next_scheduler_deadline(items: &[QueueItem], now: u64) -> Option<u64> {
    scheduler_deadline(items, now, true)
}

fn scheduler_deadline(items: &[QueueItem], now: u64, has_slot: bool) -> Option<u64> {
    items
        .iter()
        .filter_map(|item| match item.status {
            QueueStatus::Active if !item.cancel_token.is_cancelled() => item.stop_at_ms,
            QueueStatus::Queued => item
                .scheduled_at_ms
                .filter(|start| has_slot || *start > now)
                .into_iter()
                .chain(item.stop_at_ms)
                .min(),
            _ => None,
        })
        .min()
        .map(|deadline| deadline.saturating_sub(now))
}

fn scheduler_tick(queue: &mut DownloadQueue, now: u64) -> (bool, Option<u64>) {
    let mut expired = Vec::new();
    for item in &queue.items {
        if item.stop_at_ms.is_some_and(|stop| stop <= now) {
            match item.status {
                QueueStatus::Queued => expired.push(item.id),
                QueueStatus::Active if !item.cancel_token.is_cancelled() => {
                    item.cancel_token.cancel()
                }
                _ => {}
            }
        }
    }
    for id in &expired {
        queue.cancel(*id);
    }
    let wait = if queue.active_count() < queue.max_concurrent {
        compute_next_scheduler_deadline(&queue.items, now)
    } else {
        // WHY: A blocked start will be reconsidered when a worker releases its slot.
        scheduler_deadline(&queue.items, now, false)
    };
    (!expired.is_empty(), wait)
}

fn queue_broadcast() -> &'static tokio::sync::broadcast::Sender<String> {
    QUEUE_BROADCAST.get_or_init(|| tokio::sync::broadcast::channel(16).0)
}

pub fn subscribe_queue_snapshots() -> tokio::sync::broadcast::Receiver<String> {
    queue_broadcast().subscribe()
}

fn is_native_http_pausable(platform: &str) -> bool {
    matches!(platform, "direct_file" | "arxiv" | "huggingface" | "github")
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn append_download_log(app: &tauri::AppHandle, id: u64, line: impl AsRef<str>) {
    crate::core::download_log::push_line(id, line.as_ref());
    let _ = app.emit(
        "download-log-update",
        serde_json::json!({
            "id": id,
        }),
    );
}

use serde::Serialize;
use tauri::{Emitter, Manager};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
            .build()
            .unwrap_or_default()
    })
}

use crate::core::ffmpeg::{self, MetadataEmbed};
use crate::models::media::MediaInfo;
use crate::platforms::traits::PlatformDownloader;
use crate::storage::config;
use omniget_core::core::ytdlp::CommandRecord;
use omniget_core::models::progress::{SegmentProgress, StreamInfo};

struct CachedInfo {
    info: MediaInfo,
    cached_at: std::time::Instant,
}

static INFO_CACHE: OnceLock<tokio::sync::Mutex<HashMap<String, CachedInfo>>> = OnceLock::new();

fn info_cache() -> &'static tokio::sync::Mutex<HashMap<String, CachedInfo>> {
    INFO_CACHE.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()))
}

const INFO_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(600);

static IN_FLIGHT_FETCHES: OnceLock<
    tokio::sync::Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>>,
> = OnceLock::new();

fn in_flight_map(
) -> &'static tokio::sync::Mutex<HashMap<String, std::sync::Weak<tokio::sync::Mutex<()>>>> {
    IN_FLIGHT_FETCHES.get_or_init(|| tokio::sync::Mutex::new(HashMap::new()))
}

enum PersistOp {
    PersistRecovery(crate::core::recovery::RecoveryItem),
    RemoveRecovery(u64),
    RemoveRecoveryAndHistory(u64),
    RemoveManyRecoveryAndHistory(Vec<u64>),
    RecordHistory(crate::core::queue_history::HistoryEntry),
    IngestLibrary(omniget_core::core::media_library::UpsertItemInput),
    Flush(std::sync::mpsc::Sender<()>),
}

static PERSIST_TX: OnceLock<std::sync::mpsc::Sender<PersistOp>> = OnceLock::new();

fn persist_tx() -> &'static std::sync::mpsc::Sender<PersistOp> {
    PERSIST_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<PersistOp>();
        let _ = std::thread::Builder::new()
            .name("queue-persist".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    let mut batch = vec![first];
                    while let Ok(next) = rx.try_recv() {
                        batch.push(next);
                    }
                    let mut remove_rec = Vec::new();
                    let mut remove_both = Vec::new();
                    let flush_removes = |rr: &mut Vec<u64>, rb: &mut Vec<u64>| {
                        if !rr.is_empty() {
                            crate::core::recovery::remove_many(rr);
                            rr.clear();
                        }
                        if !rb.is_empty() {
                            crate::core::recovery::remove_many(rb);
                            crate::core::queue_history::remove_many(rb);
                            rb.clear();
                        }
                    };
                    for op in batch {
                        match op {
                            PersistOp::RemoveRecovery(id) => remove_rec.push(id),
                            PersistOp::RemoveRecoveryAndHistory(id) => remove_both.push(id),
                            PersistOp::RemoveManyRecoveryAndHistory(ids) => remove_both.extend(ids),
                            PersistOp::PersistRecovery(item) => {
                                flush_removes(&mut remove_rec, &mut remove_both);
                                crate::core::recovery::persist(item);
                            }
                            PersistOp::RecordHistory(entry) => {
                                flush_removes(&mut remove_rec, &mut remove_both);
                                crate::core::queue_history::record(entry);
                            }
                            PersistOp::IngestLibrary(input) => {
                                flush_removes(&mut remove_rec, &mut remove_both);
                                if let Err(e) =
                                    omniget_core::core::media_library::with_default(|conn| {
                                        omniget_core::core::media_library::upsert_item(conn, &input)
                                    })
                                {
                                    tracing::warn!("[library] auto-ingest failed: {e}");
                                }
                            }
                            PersistOp::Flush(reply) => {
                                flush_removes(&mut remove_rec, &mut remove_both);
                                let _ = reply.send(());
                            }
                        }
                    }
                    flush_removes(&mut remove_rec, &mut remove_both);
                }
            });
        tx
    })
}

fn enqueue_persist(op: PersistOp) {
    #[cfg(test)]
    if std::env::var_os("OMNIGET_DATA_DIR").is_none() {
        return;
    }
    let _ = persist_tx().send(op);
}

pub(crate) fn retire_recovered_item(id: u64) {
    // WHY: The replacement must reach the persistence worker before the old record is removed.
    enqueue_persist(PersistOp::RemoveRecovery(id));
}

pub fn flush_on_exit(timeout: std::time::Duration) {
    let Some(tx) = PERSIST_TX.get() else { return };
    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    if tx.send(PersistOp::Flush(reply_tx)).is_ok() {
        let _ = reply_rx.recv_timeout(timeout);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MediaPreviewEvent {
    pub url: String,
    pub title: String,
    pub author: String,
    pub thumbnail_url: Option<String>,
    pub duration_seconds: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueKind {
    Video,
    Audio,
    Image,
    Pdf,
    Webpage,
    Generic,
}

pub fn kind_from_platform(platform: &str) -> QueueKind {
    let p = platform.to_ascii_lowercase();
    match p.as_str() {
        "youtube" | "vimeo" | "twitch" | "bilibili" | "tiktok" | "twitter" | "x" | "instagram"
        | "reddit" | "bluesky" | "facebook" | "generic_ytdlp" => QueueKind::Video,
        "soundcloud" | "spotify" => QueueKind::Audio,
        "pinterest" => QueueKind::Image,
        "magnet" | "p2p" | "torrent" => QueueKind::Generic,
        "pdf" => QueueKind::Pdf,
        "webpage" | "embed" => QueueKind::Webpage,
        _ => QueueKind::Generic,
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "type", content = "data")]
pub enum QueueStatus {
    Queued,
    Active,
    Paused,
    Seeding,
    Complete { success: bool },
    Error { message: String, retryable: bool },
}

fn settle_terminal_run_state(item: &mut QueueItem, phase: &str) {
    item.phase = Some(phase.to_string());
    item.eta_seconds = None;
    item.speed_bytes_per_sec = 0.0;
}

pub fn is_retryable_error_message(message: &str) -> bool {
    let lower = message.to_lowercase();
    if lower.contains("cancel") {
        return false;
    }
    if let Some(d) = crate::core::root_cause::diagnose_code(message) {
        return d.is_retryable();
    }
    let (category, _) = omniget_core::core::errors::classify_download_error(message);
    matches!(
        category,
        "unknown" | "rate_limited" | "server_error" | "blocked_by_platform"
    )
}

fn needs_login(raw: &str) -> bool {
    let lower = raw.to_lowercase();
    [
        "requires login",
        "login required",
        "log in to",
        "login page",
    ]
    .iter()
    .any(|m| lower.contains(m))
}

fn inspect_failure_message(platform: &str, raw: &str) -> String {
    let raw = super::flight_recorder::redact(raw);
    if platform == "mcp_worker" {
        return raw;
    }
    let (category, hint) = omniget_core::core::errors::classify_download_error(&raw);
    if category == "unknown" {
        raw.clone()
    } else {
        format!("{} ({})", hint, raw)
    }
}

fn resolve_percent(
    update: &omniget_core::models::progress::ProgressUpdate,
    resolved_total: Option<u64>,
) -> Option<f64> {
    update.percent_value().or_else(|| {
        let downloaded = update.downloaded_bytes?;
        let total = resolved_total.filter(|t| *t > 0)?;
        Some((downloaded as f64 / total as f64 * 100.0).clamp(0.0, 99.9))
    })
}

pub const LINK_EXPIRED_MESSAGE: &str =
    "LINK_EXPIRED: This link has expired or had its access key removed for privacy. Paste the original link again.";

pub fn external_retryable(message: &str) -> bool {
    !message.to_ascii_lowercase().contains("cancel")
        && crate::core::root_cause::machine_diagnose(message).is_retryable()
}

fn history_retryable(message: &str, url: &str) -> bool {
    is_retryable_error_message(message) && !crate::core::flight_recorder::is_redacted_url(url)
}

fn expire_redacted_link(item: &mut QueueItem) -> bool {
    if !crate::core::flight_recorder::is_redacted_url(&item.url) {
        return false;
    }
    item.status = QueueStatus::Error {
        message: LINK_EXPIRED_MESSAGE.to_string(),
        retryable: false,
    };
    item.phase = Some("error".into());
    true
}

#[derive(Clone, Serialize)]
pub struct QueueItemInfo {
    pub id: u64,
    pub url: String,
    pub platform: String,
    pub title: String,
    pub status: QueueStatus,
    pub percent: Option<f64>,
    pub speed_bytes_per_sec: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub file_path: Option<String>,
    pub file_size_bytes: Option<u64>,
    pub file_count: Option<u32>,
    pub thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<QueueKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quality: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_seconds: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamInfo>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub streams_done: Vec<StreamInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned_formats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fragment_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fragment_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<CommandRecord>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segments: Option<Vec<SegmentProgress>>,
}

pub struct QueueItem {
    pub id: u64,
    pub url: String,
    pub platform: String,
    pub title: String,
    pub status: QueueStatus,
    pub cancel_token: CancellationToken,
    pub pause_flag: Arc<AtomicBool>,
    pub output_dir: String,
    pub download_mode: Option<String>,
    pub quality: Option<String>,
    pub format_id: Option<String>,
    pub referer: Option<String>,
    pub extra_headers: Option<std::collections::HashMap<String, String>>,
    pub audio_url: Option<String>,
    pub audio_headers: Option<std::collections::HashMap<String, String>>,
    pub page_url: Option<String>,
    pub user_agent: Option<String>,
    pub percent: Option<f64>,
    pub speed_bytes_per_sec: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub file_path: Option<String>,
    pub file_size_bytes: Option<u64>,
    pub file_count: Option<u32>,
    pub media_info: Option<MediaInfo>,
    pub downloader: Arc<dyn PlatformDownloader>,
    pub ytdlp_path: Option<PathBuf>,
    pub from_hotkey: bool,
    pub torrent_id: Option<usize>,
    pub kind: Option<QueueKind>,
    pub thumbnail_url_override: Option<String>,
    pub fixed_title: Option<String>,
    pub retry_count: u32,
    pub max_retries: u32,
    pub resume_state: Option<serde_json::Value>,
    pub concurrent_segments: Option<usize>,
    pub segment_size_bytes: Option<u64>,
    pub eta_seconds: Option<u64>,
    pub cookie_slug: Option<String>,
    pub instagram_account: Option<crate::core::recovery::SavedInstagramAccount>,
    pub custom_ytdlp_args: Option<Vec<String>>,
    pub torrent_files: Option<Vec<usize>>,
    pub scheduled_at_ms: Option<u64>,
    pub stop_at_ms: Option<u64>,
    pub phase: Option<String>,
    pub current_stream: Option<StreamInfo>,
    pub streams_done: Vec<StreamInfo>,
    pub planned_formats: Option<Vec<String>>,
    pub fragment_index: Option<u32>,
    pub fragment_count: Option<u32>,
    pub started_at_ms: Option<u64>,
    pub finished_at_ms: Option<u64>,
    pub ytdlp_argv_override: Option<Vec<String>>,
    pub segments: Option<Vec<SegmentProgress>>,
}

impl QueueItem {
    pub(crate) fn persist_recovery(&self) {
        use crate::core::recovery::{RecoveryItem, SavedPlaylist};
        enqueue_persist(PersistOp::PersistRecovery(RecoveryItem {
            id: self.id,
            url: self.url.clone(),
            title: self.title.clone(),
            platform: self.platform.clone(),
            output_dir: self.output_dir.clone(),
            download_mode: self.download_mode.clone(),
            quality: self.quality.clone(),
            format_id: self.format_id.clone(),
            referer: self.referer.clone(),
            instagram_account: self.instagram_account.clone(),
            playlist: self.media_info.as_ref().and_then(SavedPlaylist::from_info),
            scheduled_at_ms: self.scheduled_at_ms,
            stop_at_ms: self.stop_at_ms,
            torrent_files: self.torrent_files.clone(),
            time_range: self
                .custom_ytdlp_args
                .as_deref()
                .and_then(crate::core::recovery::clip_range),
            fixed_title: self.fixed_title.clone(),
        }));
    }

    pub fn to_info(&self) -> QueueItemInfo {
        QueueItemInfo {
            id: self.id,
            url: self.url.clone(),
            platform: self.platform.clone(),
            title: self.title.clone(),
            status: self.status.clone(),
            percent: self.percent,
            speed_bytes_per_sec: self.speed_bytes_per_sec,
            downloaded_bytes: self.downloaded_bytes,
            total_bytes: self.total_bytes,
            file_path: self.file_path.clone(),
            file_size_bytes: self.file_size_bytes,
            file_count: self.file_count,
            thumbnail_url: self.thumbnail_url_override.clone().or_else(|| {
                self.media_info
                    .as_ref()
                    .and_then(|m| m.thumbnail_url.clone())
            }),
            kind: self.kind,
            eta_seconds: self.eta_seconds,
            quality: self.quality.clone(),
            download_mode: self.download_mode.clone(),
            author: self
                .media_info
                .as_ref()
                .map(|m| m.author.clone())
                .filter(|a| !a.is_empty() && a != "unknown"),
            duration_seconds: self.media_info.as_ref().and_then(|m| m.duration_seconds),
            phase: self.phase.clone(),
            stream: self.current_stream.clone(),
            streams_done: self.streams_done.clone(),
            planned_formats: self.planned_formats.clone(),
            fragment_index: self.fragment_index,
            fragment_count: self.fragment_count,
            started_at_ms: self.started_at_ms,
            finished_at_ms: self.finished_at_ms,
            command: omniget_core::core::ytdlp::get_command(self.id),
            segments: self.segments.clone(),
        }
    }

    fn reset_run_state(&mut self) {
        self.phase = None;
        self.current_stream = None;
        self.streams_done.clear();
        self.planned_formats = None;
        self.fragment_index = None;
        self.fragment_count = None;
        self.started_at_ms = None;
        self.finished_at_ms = None;
    }
}

pub struct DownloadQueue {
    pub items: Vec<QueueItem>,
    pub max_concurrent: u32,
    pub stagger_delay_ms: u64,
    pub default_max_retries: u32,
    last_issued_id: u64,
}

fn status_after_resume(item: &QueueItem) -> QueueStatus {
    if item.platform == "magnet" && item.finished_at_ms.is_some() {
        QueueStatus::Seeding
    } else {
        QueueStatus::Active
    }
}

fn can_finish_active_item(status: &QueueStatus) -> bool {
    *status == QueueStatus::Active
}

fn run_was_cancelled(status: &QueueStatus, cancel_token: &CancellationToken) -> bool {
    can_finish_active_item(status) && cancel_token.is_cancelled()
}

impl DownloadQueue {
    pub fn new(max_concurrent: u32) -> Self {
        Self {
            items: Vec::new(),
            max_concurrent,
            stagger_delay_ms: 150,
            default_max_retries: 3,
            last_issued_id: 0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn enqueue(
        &mut self,
        id: u64,
        url: String,
        platform: String,
        title: String,
        output_dir: String,
        download_mode: Option<String>,
        quality: Option<String>,
        format_id: Option<String>,
        referer: Option<String>,
        extra_headers: Option<std::collections::HashMap<String, String>>,
        page_url: Option<String>,
        user_agent: Option<String>,
        media_info: Option<MediaInfo>,
        total_bytes: Option<u64>,
        file_count: Option<u32>,
        downloader: Arc<dyn PlatformDownloader>,
        ytdlp_path: Option<PathBuf>,
        from_hotkey: bool,
        cookie_slug: Option<String>,
        custom_ytdlp_args: Option<Vec<String>>,
        torrent_files: Option<Vec<usize>>,
        scheduled_at_ms: Option<u64>,
        stop_at_ms: Option<u64>,
    ) {
        let computed_kind = Some(kind_from_platform(&platform));
        let instagram_account = cookie_slug
            .as_deref()
            .filter(|_| downloader.name() == "instagram")
            .map(|slug| crate::core::recovery::SavedInstagramAccount::new(slug, now_ms()));
        let item = QueueItem {
            id,
            url,
            platform,
            title: crate::core::flight_recorder::redact_urls(&title),
            status: QueueStatus::Queued,
            cancel_token: CancellationToken::new(),
            pause_flag: Arc::new(AtomicBool::new(false)),
            output_dir,
            download_mode,
            quality,
            format_id,
            referer,
            extra_headers,
            audio_url: None,
            audio_headers: None,
            page_url,
            user_agent,
            percent: Some(0.0),
            speed_bytes_per_sec: 0.0,
            downloaded_bytes: 0,
            total_bytes,
            file_path: None,
            file_size_bytes: None,
            file_count,
            media_info,
            downloader,
            ytdlp_path,
            from_hotkey,
            torrent_id: None,
            kind: computed_kind,
            thumbnail_url_override: None,
            fixed_title: None,
            retry_count: 0,
            max_retries: self.default_max_retries,
            resume_state: None,
            concurrent_segments: None,
            segment_size_bytes: None,
            eta_seconds: None,
            cookie_slug,
            instagram_account,
            custom_ytdlp_args,
            torrent_files,
            scheduled_at_ms,
            stop_at_ms,
            phase: None,
            current_stream: None,
            streams_done: Vec::new(),
            planned_formats: None,
            fragment_index: None,
            fragment_count: None,
            started_at_ms: None,
            finished_at_ms: None,
            ytdlp_argv_override: None,
            segments: None,
        };
        item.persist_recovery();
        let has_schedule = item.scheduled_at_ms.is_some() || item.stop_at_ms.is_some();
        self.items.push(item);
        if has_schedule {
            notify_scheduler();
        }
    }

    pub fn fix_title(&mut self, id: u64, title: String) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            item.fixed_title = Some(title);
            item.persist_recovery();
        }
    }

    pub fn push_expired_link(&mut self, r: &crate::core::recovery::RecoveryItem) {
        if !self.items.iter().any(|i| i.id == r.id) {
            self.enqueue(
                r.id,
                r.url.clone(),
                r.platform.clone(),
                r.title.clone(),
                r.output_dir.clone(),
                r.download_mode.clone(),
                r.quality.clone(),
                r.format_id.clone(),
                None,
                None,
                None,
                None,
                None,
                None,
                None,
                Arc::new(crate::platforms::noop::NoopDownloader::new()),
                None,
                false,
                None,
                None,
                None,
                None,
                None,
            );
            if let Some(item) = self.items.iter_mut().find(|i| i.id == r.id) {
                expire_redacted_link(item);
            }
        }
        enqueue_persist(PersistOp::RemoveRecovery(r.id));
    }

    pub fn hydrate_from_history(&mut self) {
        self.hydrate_entries(&crate::core::queue_history::list());
    }

    fn hydrate_entries(&mut self, entries: &[crate::core::queue_history::HistoryEntry]) {
        if entries.is_empty() {
            return;
        }
        let placeholder: Arc<dyn PlatformDownloader> =
            Arc::new(crate::platforms::noop::NoopDownloader::new());
        let mut seen = std::collections::HashSet::with_capacity(self.items.len() + entries.len());
        seen.extend(self.items.iter().map(|item| item.id));
        for entry in entries.iter().rev() {
            if seen.insert(entry.id) {
                self.push_history_item(entry, None, &placeholder);
            }
        }
    }

    pub fn hydrate_entry(
        &mut self,
        entry: &crate::core::queue_history::HistoryEntry,
        retryable: bool,
    ) -> bool {
        if self.items.iter().any(|i| i.id == entry.id) {
            return false;
        }
        let placeholder: Arc<dyn PlatformDownloader> =
            Arc::new(crate::platforms::noop::NoopDownloader::new());
        self.push_history_item(entry, Some(retryable), &placeholder);
        true
    }

    fn push_history_item(
        &mut self,
        entry: &crate::core::queue_history::HistoryEntry,
        retryable: Option<bool>,
        placeholder: &Arc<dyn PlatformDownloader>,
    ) {
        let status = if entry.success {
            QueueStatus::Complete { success: true }
        } else {
            let msg = entry.error.clone().unwrap_or_default();
            let retryable = retryable.unwrap_or_else(|| history_retryable(&msg, &entry.url));
            QueueStatus::Error {
                message: msg,
                retryable,
            }
        };
        let percent = Some(if entry.success { 100.0 } else { 0.0 });
        let item = QueueItem {
            id: entry.id,
            url: entry.url.clone(),
            platform: entry.platform.clone(),
            title: entry.title.clone(),
            status,
            cancel_token: CancellationToken::new(),
            pause_flag: Arc::new(AtomicBool::new(false)),
            output_dir: entry
                .file_path
                .as_ref()
                .and_then(|p| {
                    std::path::Path::new(p)
                        .parent()
                        .map(|x| x.to_string_lossy().to_string())
                })
                .unwrap_or_default(),
            download_mode: entry.download_mode.clone(),
            quality: None,
            format_id: None,
            referer: None,
            extra_headers: None,
            audio_url: None,
            audio_headers: None,
            page_url: None,
            user_agent: None,
            percent,
            speed_bytes_per_sec: 0.0,
            downloaded_bytes: entry.file_size_bytes.unwrap_or(0),
            total_bytes: entry.total_bytes,
            file_path: entry.file_path.clone(),
            file_size_bytes: entry.file_size_bytes,
            file_count: None,
            media_info: None,
            downloader: placeholder.clone(),
            ytdlp_path: None,
            from_hotkey: false,
            torrent_id: None,
            kind: entry.kind,
            thumbnail_url_override: entry.thumbnail_url.clone(),
            fixed_title: None,
            retry_count: 0,
            max_retries: 0,
            resume_state: None,
            concurrent_segments: None,
            segment_size_bytes: None,
            eta_seconds: None,
            cookie_slug: None,
            instagram_account: entry.instagram_account.clone(),
            custom_ytdlp_args: None,
            torrent_files: None,
            scheduled_at_ms: None,
            stop_at_ms: None,
            phase: Some(if entry.success { "completed" } else { "error" }.into()),
            current_stream: None,
            streams_done: Vec::new(),
            planned_formats: None,
            fragment_index: None,
            fragment_count: None,
            started_at_ms: None,
            finished_at_ms: None,
            ytdlp_argv_override: None,
            segments: None,
        };
        self.items.push(item);
    }

    pub fn active_count(&self) -> u32 {
        self.items
            .iter()
            .filter(|i| i.status == QueueStatus::Active && i.platform != "telegram")
            .count() as u32
    }

    pub fn next_queued_ids(&self) -> Vec<u64> {
        self.next_queued_ids_at(now_ms())
    }

    fn next_queued_ids_at(&self, now: u64) -> Vec<u64> {
        let slots = self.max_concurrent.saturating_sub(self.active_count()) as usize;
        self.items
            .iter()
            .filter(|i| i.status == QueueStatus::Queued)
            .filter(|i| i.scheduled_at_ms.is_none_or(|t| now >= t))
            .filter(|i| i.stop_at_ms.is_none_or(|t| now < t))
            .take(slots)
            .map(|i| i.id)
            .collect()
    }

    fn reserve_downloads(&mut self) -> (Vec<u64>, u64) {
        let ids = self.next_queued_ids();
        for id in &ids {
            self.mark_active(*id);
        }
        (ids, self.stagger_delay_ms)
    }

    pub fn next_available_id(&mut self, preferred: u64) -> u64 {
        let mut id = preferred.max(self.last_issued_id.saturating_add(1));
        while self.items.iter().any(|i| i.id == id) {
            id = id.saturating_add(1);
        }
        self.last_issued_id = id;
        id
    }

    pub fn mark_active(&mut self, id: u64) {
        if let Some(item) = self
            .items
            .iter_mut()
            .find(|i| i.id == id && i.status == QueueStatus::Queued)
        {
            item.status = QueueStatus::Active;
            item.cancel_token = CancellationToken::new();
            item.pause_flag.store(false, Ordering::SeqCst);
            item.reset_run_state();
            item.started_at_ms = Some(now_ms());
            super::download_journal::begin_attempt(id);
        }
    }

    pub fn update_segments(&mut self, id: u64, segments: Option<Vec<SegmentProgress>>) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.status == QueueStatus::Active && segments.is_some() {
                item.segments = segments;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_run_state(
        &mut self,
        id: u64,
        phase: Option<&str>,
        stream: Option<&StreamInfo>,
        fragment: Option<(u32, u32)>,
        planned: Option<&Vec<String>>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.status != QueueStatus::Active {
                return;
            }
            if let Some(p) = phase {
                item.phase = Some(p.to_string());
            }
            if let Some(s) = stream {
                let changed = item
                    .current_stream
                    .as_ref()
                    .map(|c| c.format_id != s.format_id)
                    .unwrap_or(true);
                if changed {
                    if let Some(prev) = item.current_stream.take() {
                        if !item
                            .streams_done
                            .iter()
                            .any(|d| d.format_id == prev.format_id)
                        {
                            item.streams_done.push(prev);
                        }
                    }
                    item.current_stream = Some(s.clone());
                }
            }
            if let Some((i, c)) = fragment {
                item.fragment_index = Some(i);
                item.fragment_count = Some(c);
            }
            if let Some(p) = planned {
                item.planned_formats = Some(p.clone());
            }
        }
    }

    pub fn mark_complete(
        &mut self,
        id: u64,
        success: bool,
        error: Option<String>,
        file_path: Option<String>,
        file_size_bytes: Option<u64>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if !can_finish_active_item(&item.status) {
                return;
            }
            let error = error.map(|e| super::flight_recorder::redact(&e));
            let (success, error) = if item.platform == "mcp_worker" {
                let retryable = error.as_deref().is_some_and(external_retryable);
                match crate::mcp::download_intents::terminal_receipt(
                    id,
                    success,
                    error.clone(),
                    file_path.clone(),
                    file_size_bytes,
                    retryable,
                ) {
                    Ok(()) => (success, error),
                    Err(e) => {
                        tracing::warn!("[mcp] terminal receipt unavailable for {}: {}", id, e);
                        let _ = crate::mcp::download_intents::unknown(id);
                        (false,Some("OUTCOME_UNKNOWN: terminal receipt unavailable; output evidence retained".into()))
                    }
                }
            } else {
                (success, error)
            };
            super::download_journal::record(
                id,
                &format!(
                    "[finalization] {}: {}",
                    if success { "completed" } else { "error" },
                    error.as_deref().unwrap_or("")
                ),
            );
            let error_for_history = error.clone();
            if success {
                item.status = QueueStatus::Complete { success: true };
                item.percent = Some(100.0);
                item.phase = Some("completed".into());
            } else {
                let msg = error.unwrap_or_default();
                let retryable = if item.platform == "mcp_worker" {
                    external_retryable(&msg)
                        && crate::mcp::download_intents::receipt(id)
                            .ok()
                            .flatten()
                            .is_some_and(|r| r.retryable)
                } else {
                    is_retryable_error_message(&msg)
                };
                item.status = QueueStatus::Error {
                    message: msg,
                    retryable,
                };
                item.phase = Some("error".into());
            }
            item.file_path = file_path;
            item.file_size_bytes = file_size_bytes;
            item.speed_bytes_per_sec = 0.0;
            item.eta_seconds = None;
            item.finished_at_ms = Some(now_ms());
            omniget_core::core::http_fetcher::clear_control(id);
            enqueue_persist(PersistOp::RemoveRecovery(id));

            let entry = crate::core::queue_history::HistoryEntry {
                id: item.id,
                url: item.url.clone(),
                platform: item.platform.clone(),
                title: item.title.clone(),
                file_path: item.file_path.clone(),
                file_size_bytes: item.file_size_bytes,
                total_bytes: item.total_bytes,
                success,
                error: if success { None } else { error_for_history },
                completed_at: crate::core::queue_history::now_unix_seconds(),
                thumbnail_url: item.thumbnail_url_override.clone().or_else(|| {
                    item.media_info
                        .as_ref()
                        .and_then(|m| m.thumbnail_url.clone())
                }),
                kind: item.kind,
                download_mode: item.download_mode.clone(),
                instagram_account: item.instagram_account.clone(),
            };
            let auto_ingest = if success {
                item.file_path.clone().map(|fp| {
                    let is_clip = item
                        .custom_ytdlp_args
                        .as_ref()
                        .is_some_and(|args| args.iter().any(|a| a == "--download-sections"));
                    omniget_core::core::media_library::UpsertItemInput {
                        kind: None,
                        title: item.title.clone(),
                        description: item
                            .media_info
                            .as_ref()
                            .map(|m| m.author.clone())
                            .unwrap_or_default(),
                        source_site: item.platform.clone(),
                        source_url: item.url.clone(),
                        file_path: fp,
                        thumb_path: entry.thumbnail_url.clone().unwrap_or_default(),
                        duration_secs: item.media_info.as_ref().and_then(|m| m.duration_seconds),
                        size_bytes: item.file_size_bytes.unwrap_or(0) as i64,
                        is_clip,
                        is_live: false,
                        ..Default::default()
                    }
                })
            } else {
                None
            };
            enqueue_persist(PersistOp::RecordHistory(entry));
            if let Some(input) = auto_ingest {
                enqueue_persist(PersistOp::IngestLibrary(input));
            }
        }
    }

    pub fn mark_cancelled(&mut self, id: u64) {
        let cancelled = self
            .items
            .iter()
            .any(|i| i.id == id && run_was_cancelled(&i.status, &i.cancel_token));
        if cancelled {
            self.mark_complete(id, false, Some("Download cancelled".into()), None, None);
        }
    }

    pub fn mark_seeding(
        &mut self,
        id: u64,
        file_path: Option<String>,
        file_size_bytes: Option<u64>,
        torrent_id: Option<usize>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if !can_finish_active_item(&item.status) {
                return;
            }
            item.status = QueueStatus::Seeding;
            item.percent = Some(100.0);
            item.file_path = file_path;
            item.file_size_bytes = file_size_bytes;
            item.speed_bytes_per_sec = 0.0;
            item.torrent_id = torrent_id;
            item.finished_at_ms = Some(now_ms());
            omniget_core::core::http_fetcher::clear_control(id);
            enqueue_persist(PersistOp::RemoveRecovery(id));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_progress(
        &mut self,
        id: u64,
        percent: Option<f64>,
        speed: f64,
        downloaded: u64,
        total: Option<u64>,
        torrent_id: Option<usize>,
        eta_seconds: Option<u64>,
    ) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.status != QueueStatus::Active {
                if torrent_id.is_some() && item.torrent_id.is_none() {
                    item.torrent_id = torrent_id;
                }
                return;
            }
            item.percent = percent;
            item.speed_bytes_per_sec = speed;
            item.downloaded_bytes = downloaded;
            if let Some(t) = total {
                item.total_bytes = Some(t);
            }
            if torrent_id.is_some() && item.torrent_id.is_none() {
                item.torrent_id = torrent_id;
            }
            item.eta_seconds = eta_seconds;
        }
    }

    pub fn paused_torrent(&self, id: u64) -> Option<usize> {
        self.items
            .iter()
            .find(|i| i.id == id && i.platform == "magnet" && i.status == QueueStatus::Paused)
            .and_then(|i| i.torrent_id)
    }

    pub fn pause(&mut self, id: u64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.status == QueueStatus::Seeding {
                item.status = QueueStatus::Paused;
                item.speed_bytes_per_sec = 0.0;
                item.eta_seconds = None;
                return true;
            }
            if item.status == QueueStatus::Active {
                if item.platform == "mcp_worker" {
                    item.cancel_token.cancel();
                    item.status = QueueStatus::Paused;
                    item.phase = Some("paused".into());
                    item.speed_bytes_per_sec = 0.0;
                    item.eta_seconds = None;
                    return true;
                }
                if item.platform != "magnet"
                    && !omniget_core::core::ytdlp::pause_download_process(id)
                {
                    if is_native_http_pausable(&item.platform) {
                        item.pause_flag.store(true, Ordering::SeqCst);
                        item.cancel_token.cancel();
                        item.status = QueueStatus::Paused;
                        item.phase = Some("paused".into());
                        item.speed_bytes_per_sec = 0.0;
                        item.eta_seconds = None;
                        return true;
                    }
                    return false;
                }
                item.status = QueueStatus::Paused;
                item.speed_bytes_per_sec = 0.0;
                item.eta_seconds = None;
                return true;
            }
        }
        false
    }

    pub fn resume(&mut self, id: u64) -> bool {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.status == QueueStatus::Paused {
                if item.platform == "mcp_worker" {
                    return false;
                }
                if item.pause_flag.swap(false, Ordering::SeqCst) {
                    item.cancel_token = CancellationToken::new();
                    item.status = QueueStatus::Queued;
                    item.phase = None;
                    return true;
                }
                if item.platform != "magnet"
                    && !omniget_core::core::ytdlp::resume_download_process(id)
                {
                    return false;
                }
                item.status = status_after_resume(item);
                return true;
            }
        }
        false
    }

    pub fn pause_all(&mut self) -> Vec<(u64, Option<usize>)> {
        let mut paused = Vec::new();
        for item in self.items.iter_mut() {
            if item.status == QueueStatus::Seeding {
                item.status = QueueStatus::Paused;
                item.speed_bytes_per_sec = 0.0;
                item.eta_seconds = None;
                paused.push((item.id, item.torrent_id));
            } else if item.status == QueueStatus::Active {
                if item.platform != "magnet"
                    && !omniget_core::core::ytdlp::pause_download_process(item.id)
                {
                    if is_native_http_pausable(&item.platform) {
                        item.pause_flag.store(true, Ordering::SeqCst);
                        item.cancel_token.cancel();
                        item.status = QueueStatus::Paused;
                        item.phase = Some("paused".into());
                        item.speed_bytes_per_sec = 0.0;
                        item.eta_seconds = None;
                        paused.push((item.id, item.torrent_id));
                    }
                    continue;
                }
                item.status = QueueStatus::Paused;
                item.speed_bytes_per_sec = 0.0;
                item.eta_seconds = None;
                paused.push((item.id, item.torrent_id));
            }
        }
        paused
    }

    pub fn resume_all(&mut self) -> Vec<(u64, Option<usize>)> {
        let mut resumed = Vec::new();
        for item in self.items.iter_mut() {
            if item.status == QueueStatus::Paused {
                let tid = item.torrent_id;
                if item.pause_flag.swap(false, Ordering::SeqCst) {
                    item.cancel_token = CancellationToken::new();
                    item.status = QueueStatus::Queued;
                    item.phase = None;
                    resumed.push((item.id, tid));
                    continue;
                }
                if item.platform != "magnet"
                    && !omniget_core::core::ytdlp::resume_download_process(item.id)
                {
                    continue;
                }
                item.status = status_after_resume(item);
                resumed.push((item.id, tid));
            }
        }
        resumed
    }

    pub fn reorder(&mut self, ids_in_order: Vec<u64>) -> bool {
        let mut slots: Vec<Option<QueueItem>> = self.items.drain(..).map(Some).collect();

        let queued_slot_indices: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter_map(|(idx, slot)| {
                slot.as_ref()
                    .filter(|i| i.status == QueueStatus::Queued)
                    .map(|_| idx)
            })
            .collect();

        if queued_slot_indices.is_empty() {
            self.items = slots.into_iter().flatten().collect();
            return false;
        }

        let queued_id_to_slot: std::collections::HashMap<u64, usize> = queued_slot_indices
            .iter()
            .map(|idx| (slots[*idx].as_ref().unwrap().id, *idx))
            .collect();

        let mut new_queued_order: Vec<QueueItem> = Vec::with_capacity(queued_slot_indices.len());
        let mut seen: std::collections::HashSet<u64> = std::collections::HashSet::new();

        for id in &ids_in_order {
            if seen.contains(id) {
                continue;
            }
            if let Some(slot_idx) = queued_id_to_slot.get(id) {
                if let Some(item) = slots[*slot_idx].take() {
                    new_queued_order.push(item);
                    seen.insert(*id);
                }
            }
        }
        for idx in &queued_slot_indices {
            if let Some(item) = slots[*idx].take() {
                new_queued_order.push(item);
            }
        }

        let mut iter = new_queued_order.into_iter();
        let mut rebuilt: Vec<QueueItem> = Vec::with_capacity(slots.len());
        for (idx, slot) in slots.into_iter().enumerate() {
            if queued_slot_indices.contains(&idx) {
                if let Some(item) = iter.next() {
                    rebuilt.push(item);
                }
            } else if let Some(item) = slot {
                rebuilt.push(item);
            }
        }
        rebuilt.extend(iter);
        self.items = rebuilt;
        true
    }

    pub fn cancel(&mut self, id: u64) -> (bool, Option<usize>) {
        let result = self.cancel_inner(id);
        if result.0 {
            enqueue_persist(PersistOp::RemoveRecovery(id));
            if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                settle_terminal_run_state(item, "cancelled");
            }
        }
        result
    }

    fn cancel_inner(&mut self, id: u64) -> (bool, Option<usize>) {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            match &item.status {
                QueueStatus::Active => {
                    item.cancel_token.cancel();
                    item.status = QueueStatus::Error {
                        message: "Cancelled".to_string(),
                        retryable: false,
                    };
                    item.speed_bytes_per_sec = 0.0;
                    item.finished_at_ms = Some(now_ms());
                    omniget_core::core::http_fetcher::clear_control(id);
                    return (true, None);
                }
                QueueStatus::Seeding => {
                    let tid = item.torrent_id;
                    item.status = QueueStatus::Error {
                        message: "Cancelled".to_string(),
                        retryable: false,
                    };
                    item.speed_bytes_per_sec = 0.0;
                    item.finished_at_ms = Some(now_ms());
                    omniget_core::core::http_fetcher::clear_control(id);
                    return (true, tid);
                }
                QueueStatus::Paused => {
                    item.cancel_token.cancel();
                    let tid = if item.platform == "magnet" {
                        item.torrent_id
                    } else {
                        None
                    };
                    item.status = QueueStatus::Error {
                        message: "Cancelled".to_string(),
                        retryable: false,
                    };
                    item.speed_bytes_per_sec = 0.0;
                    item.finished_at_ms = Some(now_ms());
                    omniget_core::core::http_fetcher::clear_control(id);
                    return (true, tid);
                }
                QueueStatus::Queued => {
                    if item.platform == "mcp_worker" {
                        if let Ok(Some(intent)) = crate::mcp::download_intents::load(id) {
                            if let Err(e) = crate::mcp::download_intents::settled(
                                id,
                                intent.attempt,
                                Some("cancelled"),
                            ) {
                                tracing::warn!(
                                    "[mcp] queued cancellation receipt unavailable: {}",
                                    e
                                );
                            }
                        }
                    }
                    item.status = QueueStatus::Error {
                        message: "Cancelled".to_string(),
                        retryable: false,
                    };
                    item.finished_at_ms = Some(now_ms());
                    omniget_core::core::http_fetcher::clear_control(id);
                    return (true, None);
                }
                _ => {}
            }
        }
        (false, None)
    }

    pub fn retry(&mut self, id: u64) -> Result<(), String> {
        if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
            if item.platform == "mcp_worker" {
                return Err("Download cannot be retried".into());
            }
            if matches!(item.status, QueueStatus::Error { .. }) {
                if expire_redacted_link(item) {
                    return Err(LINK_EXPIRED_MESSAGE.into());
                }
                item.status = QueueStatus::Queued;
                item.cancel_token = CancellationToken::new();
                item.percent = Some(0.0);
                item.speed_bytes_per_sec = 0.0;
                item.downloaded_bytes = 0;
                item.file_path = None;
                item.file_size_bytes = None;
                item.retry_count = 0;
                item.ytdlp_argv_override = None;
                item.reset_run_state();
                return Ok(());
            }
        }
        Err("Download cannot be retried".into())
    }

    pub fn retry_with_command(&mut self, id: u64, argv: Vec<String>) -> Result<(), String> {
        let item = self
            .items
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or_else(|| "Download not found".to_string())?;
        if item.platform == "mcp_worker" {
            return Err("EXPLICIT_EXTERNAL_ATTEMPT_REQUIRED".into());
        }
        if !matches!(
            item.status,
            QueueStatus::Error { .. } | QueueStatus::Complete { .. }
        ) {
            return Err("Download is still running".to_string());
        }
        if crate::core::flight_recorder::is_redacted_url(&item.url) {
            if matches!(item.status, QueueStatus::Error { .. }) {
                expire_redacted_link(item);
            }
            return Err(LINK_EXPIRED_MESSAGE.into());
        }
        if argv.iter().any(|a| a.contains("[REDACTED]")) {
            return Err(LINK_EXPIRED_MESSAGE.into());
        }
        if omniget_core::core::ytdlp::get_command(id).is_none() {
            return Err(
                "This download did not run yt-dlp; there is no command to edit".to_string(),
            );
        }
        item.status = QueueStatus::Queued;
        item.cancel_token = CancellationToken::new();
        item.percent = Some(0.0);
        item.speed_bytes_per_sec = 0.0;
        item.downloaded_bytes = 0;
        item.file_path = None;
        item.file_size_bytes = None;
        item.retry_count = 0;
        item.max_retries = 0;
        item.ytdlp_argv_override = Some(argv);
        item.reset_run_state();
        Ok(())
    }

    pub fn remove(&mut self, id: u64) -> Option<Option<usize>> {
        let result = self.remove_inner(id);
        if result.is_some() {
            enqueue_persist(PersistOp::RemoveRecoveryAndHistory(id));
            omniget_core::core::ytdlp::clear_command(id);
            omniget_core::core::ytdlp::leftovers::forget_task_destinations(id);
            omniget_core::core::http_fetcher::clear_control(id);
        }
        result
    }

    fn remove_inner(&mut self, id: u64) -> Option<Option<usize>> {
        if let Some(pos) = self.items.iter().position(|i| i.id == id) {
            let item = &self.items[pos];
            if item.status == QueueStatus::Active || item.status == QueueStatus::Paused {
                item.cancel_token.cancel();
            }
            let torrent_id = if item.status == QueueStatus::Seeding
                || (item.status == QueueStatus::Paused && item.platform == "magnet")
            {
                item.torrent_id
            } else {
                None
            };
            self.items.remove(pos);
            return Some(torrent_id);
        }
        None
    }

    pub fn clear_finished(&mut self) -> Vec<u64> {
        let to_remove: Vec<u64> = self
            .items
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    QueueStatus::Complete { .. } | QueueStatus::Error { .. }
                )
            })
            .map(|i| i.id)
            .collect();
        if !to_remove.is_empty() {
            for &id in &to_remove {
                omniget_core::core::ytdlp::clear_command(id);
                omniget_core::core::ytdlp::leftovers::forget_task_destinations(id);
            }
            enqueue_persist(PersistOp::RemoveManyRecoveryAndHistory(to_remove.clone()));
        }
        self.items.retain(|i| {
            !matches!(
                i.status,
                QueueStatus::Complete { .. } | QueueStatus::Error { .. }
            )
        });
        to_remove
    }

    pub fn clear_all(&mut self) -> (Vec<u64>, Vec<usize>) {
        let mut removed_ids = Vec::with_capacity(self.items.len());
        let mut torrent_ids = Vec::new();
        for item in &self.items {
            if matches!(
                item.status,
                QueueStatus::Active | QueueStatus::Paused | QueueStatus::Queued
            ) {
                item.cancel_token.cancel();
            }
            if let Some(tid) = item.torrent_id {
                if item.status == QueueStatus::Seeding
                    || (item.platform == "magnet"
                        && matches!(item.status, QueueStatus::Active | QueueStatus::Paused))
                {
                    torrent_ids.push(tid);
                }
            }
            omniget_core::core::ytdlp::clear_command(item.id);
            omniget_core::core::ytdlp::leftovers::forget_task_destinations(item.id);
            removed_ids.push(item.id);
        }
        if !removed_ids.is_empty() {
            enqueue_persist(PersistOp::RemoveManyRecoveryAndHistory(removed_ids.clone()));
        }
        self.items.clear();
        (removed_ids, torrent_ids)
    }

    pub fn get_state(&self) -> Vec<QueueItemInfo> {
        self.items.iter().map(|i| i.to_info()).collect()
    }

    pub fn has_url(&self, url: &str) -> bool {
        self.active_id_for_url(url).is_some()
    }

    pub(crate) fn active_id_for_url(&self, url: &str) -> Option<u64> {
        let needle = canonicalize_url_for_dedup(url);
        self.items
            .iter()
            .find(|i| {
                canonicalize_url_for_dedup(&i.url) == needle
                    && matches!(
                        i.status,
                        QueueStatus::Queued
                            | QueueStatus::Active
                            | QueueStatus::Paused
                            | QueueStatus::Seeding
                    )
            })
            .map(|item| item.id)
    }
}

pub fn canonicalize_url_for_dedup(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(mut parsed) = url::Url::parse(trimmed) else {
        return trimmed.to_string();
    };
    parsed.set_fragment(None);
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if host == "youtu.be" {
        if let Some(id) = parsed.path().trim_matches('/').split('/').next() {
            if !id.is_empty() {
                return format!("https://www.youtube.com/watch?v={id}");
            }
        }
    }
    if matches!(
        host.as_str(),
        "youtube.com" | "www.youtube.com" | "m.youtube.com" | "music.youtube.com"
    ) {
        let path = parsed.path().trim_end_matches('/');
        if let Some(id) = path
            .strip_prefix("/shorts/")
            .filter(|s| !s.is_empty() && !s.contains('/'))
        {
            return format!("https://www.youtube.com/watch?v={id}");
        }
        if path == "/watch" {
            let v = parsed
                .query_pairs()
                .find(|(k, _)| k == "v")
                .map(|(_, v)| v.into_owned());
            let list = parsed
                .query_pairs()
                .find(|(k, _)| k == "list")
                .map(|(_, v)| v.into_owned());
            if let Some(vid) = v {
                return match list {
                    Some(l) if !l.is_empty() => {
                        format!("https://www.youtube.com/watch?v={vid}&list={l}")
                    }
                    _ => format!("https://www.youtube.com/watch?v={vid}"),
                };
            }
        }
    }
    let kept_pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| {
            let kl = k.to_ascii_lowercase();
            !(kl.starts_with("utm_")
                || matches!(
                    kl.as_str(),
                    "si" | "fbclid" | "igshid" | "ref" | "feature" | "pp" | "gclid"
                ))
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if kept_pairs.is_empty() {
        parsed.set_query(None);
    } else {
        let mut qp = parsed.query_pairs_mut();
        qp.clear();
        for (k, v) in kept_pairs {
            qp.append_pair(&k, &v);
        }
    }
    let mut out = parsed.to_string();
    if out.ends_with('/') && parsed.path().len() > 1 {
        out.pop();
    }
    out
}

#[cfg(test)]
mod dedup_tests {
    use super::canonicalize_url_for_dedup;

    #[test]
    fn normalizes_youtube_variants_and_strips_tracking_params() {
        assert_eq!(
            canonicalize_url_for_dedup("https://youtu.be/dQw4w9WgXcQ?si=abc123"),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            canonicalize_url_for_dedup("https://m.youtube.com/watch?v=dQw4w9WgXcQ&feature=share"),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            canonicalize_url_for_dedup("https://www.youtube.com/shorts/dQw4w9WgXcQ?si=xyz"),
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        );
        assert_eq!(
            canonicalize_url_for_dedup("https://example.org/book.epub?utm_source=x&fbclid=1#top"),
            "https://example.org/book.epub"
        );
    }
}

pub struct ProgressThrottle {
    last_emit: std::time::Instant,
    min_interval: std::time::Duration,
}

impl ProgressThrottle {
    pub fn new(min_interval_ms: u64) -> Self {
        Self {
            last_emit: std::time::Instant::now() - std::time::Duration::from_secs(10),
            min_interval: std::time::Duration::from_millis(min_interval_ms),
        }
    }

    pub fn should_emit(&mut self) -> bool {
        let now = std::time::Instant::now();
        if now.duration_since(self.last_emit) >= self.min_interval {
            self.last_emit = now;
            true
        } else {
            false
        }
    }
}

fn serialize_display_title<S: serde::Serializer>(title: &str, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&crate::core::flight_recorder::redact_urls(title))
}

#[derive(Clone, Serialize, Default)]
pub struct QueueItemProgress {
    pub id: u64,
    #[serde(serialize_with = "serialize_display_title")]
    pub title: String,
    pub platform: String,
    pub percent: Option<f64>,
    pub speed_bytes_per_sec: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub phase: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eta_seconds: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<StreamInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fragment_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fragment_count: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub planned_formats: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub peers: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segments: Option<Vec<SegmentProgress>>,
}

pub fn openable_source_url(url: &str) -> Result<String, String> {
    if crate::core::flight_recorder::is_redacted_url(url) {
        return Err(LINK_EXPIRED_MESSAGE.to_string());
    }
    Ok(url.to_string())
}

pub fn redacted_for_display(mut state: Vec<QueueItemInfo>) -> Vec<QueueItemInfo> {
    use crate::core::flight_recorder::{redact_url, redact_urls};
    for item in &mut state {
        item.url = redact_url(&item.url);
        item.title = redact_urls(&item.title);
        if let Some(t) = item.thumbnail_url.as_mut() {
            *t = redact_url(t);
        }
        if let QueueStatus::Error { message, .. } = &mut item.status {
            *message = redact_urls(message);
        }
        if let Some(cmd) = item.command.as_mut() {
            for a in &mut cmd.args {
                *a = redact_urls(a);
            }
            cmd.display = redact_urls(&cmd.display);
        }
    }
    state
}

struct EmitThrottleState {
    last_emit: Option<std::time::Instant>,
    last_sig: (usize, usize, usize, usize),
    pending: Option<(tauri::AppHandle, Vec<QueueItemInfo>)>,
    timer_armed: bool,
    last_title: String,
}

static EMIT_THROTTLE: OnceLock<std::sync::Mutex<EmitThrottleState>> = OnceLock::new();

fn emit_throttle() -> &'static std::sync::Mutex<EmitThrottleState> {
    EMIT_THROTTLE.get_or_init(|| {
        std::sync::Mutex::new(EmitThrottleState {
            last_emit: None,
            last_sig: (0, 0, 0, 0),
            pending: None,
            timer_armed: false,
            last_title: String::new(),
        })
    })
}

fn queue_emit_signature(state: &[QueueItemInfo]) -> (usize, usize, usize, usize) {
    let mut active = 0usize;
    let mut paused = 0usize;
    let mut terminal = 0usize;
    for item in state {
        match item.status {
            QueueStatus::Active => active += 1,
            QueueStatus::Paused => paused += 1,
            QueueStatus::Complete { .. } | QueueStatus::Error { .. } | QueueStatus::Seeding => {
                terminal += 1;
            }
            QueueStatus::Queued => {}
        }
    }
    (state.len(), active, paused, terminal)
}

fn flush_queue_state_now(app: &tauri::AppHandle, state: Vec<QueueItemInfo>) {
    let state = redacted_for_display(state);
    let n = EMIT_COUNT.fetch_add(1, Ordering::Relaxed);
    if n.is_multiple_of(10) {
        tracing::debug!("[perf] emit_queue_state called {} times", n);
    }
    let _ = app.emit("queue-state-update", &state);
    if let Ok(json) = serde_json::to_string(&state) {
        let _ = queue_broadcast().send(json);
    }
    let total = crate::tray::compute_total_active(app);
    crate::tray::update_active_count(app, total);
    crate::core::awake::sync(total > 0);

    let active_items: Vec<_> = state
        .iter()
        .filter(|i| i.status == QueueStatus::Active)
        .collect();
    let paused_count = state
        .iter()
        .filter(|i| i.status == QueueStatus::Paused)
        .count() as u32;
    let error_count = state
        .iter()
        .filter(|i| matches!(i.status, QueueStatus::Error { .. }))
        .count() as u32;
    let known: Vec<f64> = active_items.iter().filter_map(|i| i.percent).collect();
    let avg_percent = if !known.is_empty() {
        let sum: f64 = known.iter().sum();
        sum / known.len() as f64 / 100.0
    } else {
        0.0
    };
    let total_speed: f64 = active_items.iter().map(|i| i.speed_bytes_per_sec).sum();
    crate::tray::update_speed_tooltip(app, total, total_speed);
    crate::tray::update_taskbar_progress(
        app,
        total,
        paused_count,
        error_count,
        avg_percent,
        !known.is_empty(),
    );

    let title = if total > 0 {
        format!("({}) omniget", total)
    } else {
        "omniget".into()
    };
    let title_changed = {
        let mut guard = emit_throttle().lock().unwrap_or_else(|e| e.into_inner());
        if guard.last_title != title {
            guard.last_title = title.clone();
            true
        } else {
            false
        }
    };
    if title_changed {
        if let Some(window) = app.get_webview_window("main") {
            let _ = window.set_title(&title);
        }
    }
}

pub fn emit_queue_state_from_state(app: &tauri::AppHandle, state: Vec<QueueItemInfo>) {
    const BURST_WINDOW: std::time::Duration = std::time::Duration::from_millis(100);
    let sig = queue_emit_signature(&state);
    let (emit_now, wait_delay) = {
        let mut guard = emit_throttle().lock().unwrap_or_else(|e| e.into_inner());
        let elapsed = guard.last_emit.map(|t| t.elapsed()).unwrap_or(BURST_WINDOW);
        let state_transition = sig != guard.last_sig;
        if state_transition || elapsed >= BURST_WINDOW {
            guard.last_emit = Some(std::time::Instant::now());
            guard.last_sig = sig;
            guard.pending = None;
            (true, None)
        } else {
            guard.pending = Some((app.clone(), state.clone()));
            if !guard.timer_armed {
                guard.timer_armed = true;
                (false, Some(BURST_WINDOW.saturating_sub(elapsed)))
            } else {
                (false, None)
            }
        }
    };

    if emit_now {
        flush_queue_state_now(app, state);
    } else if let Some(delay) = wait_delay {
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(delay).await;
            let flushed = {
                let mut guard = emit_throttle().lock().unwrap_or_else(|e| e.into_inner());
                guard.timer_armed = false;
                if let Some((a, s)) = guard.pending.take() {
                    guard.last_emit = Some(std::time::Instant::now());
                    guard.last_sig = queue_emit_signature(&s);
                    Some((a, s))
                } else {
                    None
                }
            };
            if let Some((a, s)) = flushed {
                flush_queue_state_now(&a, s);
            }
        });
    }
}

pub fn emit_queue_state(app: &tauri::AppHandle, queue: &DownloadQueue) {
    let state = queue.get_state();
    emit_queue_state_from_state(app, state);
}

struct ActiveJobSlot {
    app: tauri::AppHandle,
    queue: Arc<tokio::sync::Mutex<DownloadQueue>>,
    item_id: u64,
    armed: bool,
}

impl ActiveJobSlot {
    fn new(
        app: tauri::AppHandle,
        queue: Arc<tokio::sync::Mutex<DownloadQueue>>,
        item_id: u64,
    ) -> Self {
        Self {
            app,
            queue,
            item_id,
            armed: true,
        }
    }

    fn disarm(mut self) {
        self.armed = false;
    }
}

impl Drop for ActiveJobSlot {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        let app = self.app.clone();
        let queue = self.queue.clone();
        let item_id = self.item_id;
        tokio::spawn(async move {
            let state = {
                let mut q = queue.lock().await;
                let still_active = q
                    .items
                    .iter()
                    .find(|i| i.id == item_id)
                    .map(|i| i.status == QueueStatus::Active)
                    .unwrap_or(false);
                if !still_active {
                    return;
                }
                tracing::warn!(
                    "[queue] ActiveJobSlot guard firing for {} — download ended without clean release",
                    item_id
                );
                q.mark_complete(
                    item_id,
                    false,
                    Some("Download interrupted".to_string()),
                    None,
                    None,
                );
                q.get_state()
            };
            emit_queue_state_from_state(&app, state);
            try_start_next(app, queue).await;
        });
    }
}

pub fn spawn_download(
    app: tauri::AppHandle,
    queue: Arc<tokio::sync::Mutex<DownloadQueue>>,
    item_id: u64,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> {
    Box::pin(async move {
        let _timer_start = std::time::Instant::now();
        let slot = ActiveJobSlot::new(app.clone(), queue.clone(), item_id);
        let _power_hold = omniget_washmybelly::power::auto_hold_begin("download");
        let external_attempt = {
            let q = queue.lock().await;
            q.items
                .iter()
                .find(|i| i.id == item_id && i.platform == "mcp_worker")
                .and_then(|_| crate::mcp::download_intents::load(item_id).ok().flatten())
                .map(|i| i.attempt)
        };
        spawn_download_inner(app.clone(), queue.clone(), item_id).await;
        if let Some(attempt) = external_attempt {
            let q = queue.lock().await;
            let cancelled = q.items.iter().find(|i| i.id == item_id).and_then(|item| {
                if item.status == QueueStatus::Paused {
                    Some("paused")
                } else if item.cancel_token.is_cancelled() {
                    Some("cancelled")
                } else {
                    None
                }
            });
            let settled = crate::mcp::download_intents::settled(item_id, attempt, cancelled);
            if let Err(e) = &settled {
                tracing::warn!("[mcp] worker settlement not durable: {}", e);
            }
            let failed = q.items.iter().any(|i| {
                i.id == item_id
                    && matches!(
                        i.status,
                        QueueStatus::Error { .. } | QueueStatus::Complete { success: false }
                    )
            });
            drop(q);
            if settled.is_ok() && failed {
                match tokio::task::spawn_blocking(move || {
                    crate::mcp::download_intents::cleanup_failed_attempt(item_id)
                })
                .await
                {
                    Ok(Ok(removed)) if !removed.is_empty() => append_download_log(
                        &app,
                        item_id,
                        format!(
                            "[cleanup] removed {} leftover file(s) from the job folder: {}",
                            removed.len(),
                            removed.join(", ")
                        ),
                    ),
                    Ok(Ok(_)) => {}
                    Ok(Err(e)) => append_download_log(
                        &app,
                        item_id,
                        format!("[cleanup] job folder not cleaned: {e}"),
                    ),
                    Err(_) => append_download_log(
                        &app,
                        item_id,
                        "[cleanup] job folder not cleaned: CLEANUP_UNAVAILABLE",
                    ),
                }
            }
        }
        slot.disarm();
        tracing::debug!(
            "[perf] spawn_download {} took {:?}",
            item_id,
            _timer_start.elapsed()
        );
    })
}

async fn host_slot_unless_cancelled(
    host_key: &str,
    cancel_token: &CancellationToken,
) -> Option<crate::core::host_limiter::HostLease> {
    tokio::select! {
        biased;
        _ = cancel_token.cancelled() => None,
        lease = crate::core::host_limiter::acquire(host_key) => Some(lease),
    }
}

fn needs_history_downloader(downloader: &dyn PlatformDownloader, platform: &str) -> bool {
    downloader.name() == "external" && platform != "mcp_worker"
}

async fn spawn_download_inner(
    app: tauri::AppHandle,
    queue: Arc<tokio::sync::Mutex<DownloadQueue>>,
    item_id: u64,
) {
    tracing::info!("[queue] download {} started", item_id);

    let _ = app.emit(
        "queue-item-progress",
        &QueueItemProgress {
            id: item_id,
            title: "".to_string(),
            platform: "".to_string(),
            percent: Some(0.0),
            speed_bytes_per_sec: 0.0,
            downloaded_bytes: 0,
            total_bytes: None,
            phase: "preparing".to_string(),
            eta_seconds: None,
            ..Default::default()
        },
    );

    let (
        url,
        mut output_dir,
        download_mode,
        quality,
        format_id,
        referer,
        extra_headers,
        audio_url,
        audio_headers,
        page_url,
        user_agent,
        cancel_token,
        pause_flag,
        media_info,
        mut platform_name,
        mut downloader,
        mut ytdlp_path,
        from_hotkey,
        mut cookie_slug,
        instagram_account,
        custom_ytdlp_args,
        torrent_files,
        argv_override,
        fixed_title,
    ) = {
        let q = queue.lock().await;
        let item = match q.items.iter().find(|i| i.id == item_id) {
            Some(i) => i,
            None => return,
        };
        (
            item.url.clone(),
            item.output_dir.clone(),
            item.download_mode.clone(),
            item.quality.clone(),
            item.format_id.clone(),
            item.referer.clone(),
            item.extra_headers.clone(),
            item.audio_url.clone(),
            item.audio_headers.clone(),
            item.page_url.clone(),
            item.user_agent.clone(),
            item.cancel_token.clone(),
            item.pause_flag.clone(),
            item.media_info.clone(),
            item.platform.clone(),
            item.downloader.clone(),
            item.ytdlp_path.clone(),
            item.from_hotkey,
            item.cookie_slug.clone(),
            item.instagram_account.clone(),
            item.custom_ytdlp_args.clone(),
            item.torrent_files.clone(),
            item.ytdlp_argv_override.clone(),
            item.fixed_title.clone(),
        )
    };

    if needs_history_downloader(&*downloader, &platform_name) {
        let app_state = app.state::<crate::AppState>();
        match crate::core::url_resolver::resolve_downloader(&app_state.registry, &url).await {
            Some(resolved) => {
                downloader = resolved.downloader;
                platform_name = resolved.platform_name;
                if output_dir.trim().is_empty() {
                    let settings = crate::storage::config::load_settings(&app);
                    output_dir = settings
                        .download
                        .default_output_dir
                        .to_string_lossy()
                        .to_string();
                }
                if ytdlp_path.is_none() {
                    ytdlp_path = omniget_core::core::ytdlp::find_ytdlp_cached().await;
                }
                let mut q = queue.lock().await;
                if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                    item.downloader = downloader.clone();
                    item.platform = platform_name.clone();
                    item.output_dir = output_dir.clone();
                    item.ytdlp_path = ytdlp_path.clone();
                }
            }
            None => {
                let snapshot = {
                    let mut q = queue.lock().await;
                    q.mark_complete(
                        item_id,
                        false,
                        Some("No supported downloader found for this URL".to_string()),
                        None,
                        None,
                    );
                    q.get_state()
                };
                emit_queue_state_from_state(&app, snapshot);
                try_start_next(app, queue).await;
                return;
            }
        }
    }

    if let Some(saved) = instagram_account {
        let slug = tokio::task::spawn_blocking(move || {
            saved.resolve(&crate::core::recovery::SavedInstagramAccount::accounts())
        })
        .await
        .ok()
        .flatten();
        if slug.is_none() || downloader.name() != "instagram" {
            let snapshot = {
                let mut q = queue.lock().await;
                q.mark_complete(item_id, false, Some("Instagram requires login. Add the link again on Home and select your account.".into()), None, None);
                q.get_state()
            };
            emit_queue_state_from_state(&app, snapshot);
            try_start_next(app, queue).await;
            return;
        }
        cookie_slug = slug;
    }

    let host_key = crate::core::host_limiter::host_key_for_url(&url);
    let Some(_host_lease) = host_slot_unless_cancelled(&host_key, &cancel_token).await else {
        if platform_name != "mcp_worker" {
            let state = {
                let mut q = queue.lock().await;
                q.mark_cancelled(item_id);
                q.get_state()
            };
            emit_queue_state_from_state(&app, state);
            try_start_next(app, queue).await;
        }
        return;
    };

    let external_intent = if platform_name == "mcp_worker" {
        loop {
            match crate::mcp::download_intents::before_execute(item_id) {
                Ok(intent) if intent.options.url == url => break Some(intent),
                Err(error) if error.starts_with("RETRY_COOLDOWN_UNTIL:") => {
                    let until = error
                        .split(':')
                        .nth(1)
                        .and_then(|v| v.parse::<u64>().ok())
                        .unwrap_or(u64::MAX);
                    let wait = until.saturating_sub(now_ms()).clamp(1, 60_000);
                    tokio::select! {
                        _=cancel_token.cancelled()=>return,
                        _=tokio::time::sleep(std::time::Duration::from_millis(wait))=>{},
                    }
                }
                result => {
                    let error = result
                        .err()
                        .unwrap_or_else(|| "DOWNLOAD_INTENT_MISMATCH".into());
                    let snapshot = {
                        let mut q = queue.lock().await;
                        q.mark_complete(item_id, false, Some(error), None, None);
                        q.get_state()
                    };
                    emit_queue_state_from_state(&app, snapshot);
                    try_start_next(app, queue).await;
                    return;
                }
            }
        }
    } else {
        None
    };

    if platform_name != "mcp_worker" {
        let settings = crate::storage::config::load_settings(&app);
        let proxy = settings.proxy.clone();
        crate::core::http_client::init_proxy(proxy.clone());
        let proxy_status = if !proxy.enabled {
            "disabled; system/env proxy honored if set".to_string()
        } else if proxy.host.trim().is_empty() {
            "enabled but host is empty; falling back to system/env proxy".to_string()
        } else {
            format!(
                "enabled; {}://{}:{}",
                proxy.proxy_type, proxy.host, proxy.port
            )
        };
        append_download_log(
            &app,
            item_id,
            format!("[network] proxy setting: {}", proxy_status),
        );
    } else {
        append_download_log(
            &app,
            item_id,
            "[network] isolated worker; mediated egress policy applies",
        );
    }

    let info_start = std::time::Instant::now();
    let info = match media_info {
        Some(i) if !i.available_qualities.is_empty() => {
            tracing::info!(
                "[queue] info for {} from cache/pre-fetched in {:?}",
                item_id,
                info_start.elapsed()
            );
            append_download_log(
                &app,
                item_id,
                format!(
                    "[omniget] using cached video info: platform={} title=\"{}\"",
                    platform_name, i.title
                ),
            );
            i
        }
        _ => {
            tracing::debug!(
                "[perf] spawn_download_inner {}: media_info is None, fetching info",
                item_id
            );
            append_download_log(
                &app,
                item_id,
                format!(
                    "[omniget] fetching video info: platform={} url={}",
                    platform_name, url
                ),
            );
            if cookie_slug.is_some() {
                append_download_log(&app, item_id, "[cookies] selected a managed account");
            }
            let _ = app.emit(
                "queue-item-progress",
                &QueueItemProgress {
                    id: item_id,
                    title: crate::core::flight_recorder::redact_url(&url),
                    platform: platform_name.clone(),
                    percent: Some(0.0),
                    speed_bytes_per_sec: 0.0,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    phase: "fetching_info".to_string(),
                    eta_seconds: None,
                    ..Default::default()
                },
            );

            let info_future =
                fetch_and_cache_info(&url, &*downloader, &platform_name, ytdlp_path.as_deref());
            let scoped_info_future = omniget_core::core::log_hook::CURRENT_COOKIE_SLUG.scope(
                cookie_slug.clone(),
                omniget_core::core::log_hook::CURRENT_DOWNLOAD_ID.scope(item_id, info_future),
            );
            let info_timeout_secs = if platform_name == "youtube"
                || url.to_ascii_lowercase().contains("youtube.com")
                || url.to_ascii_lowercase().contains("youtu.be")
            {
                omniget_core::core::ytdlp::YOUTUBE_VIDEO_INFO_TOTAL_TIMEOUT_SECS
            } else if platform_name == "douyin" {
                30
            } else {
                omniget_core::core::ytdlp::DEFAULT_VIDEO_INFO_TOTAL_TIMEOUT_SECS
            };
            let mut info_result = if platform_name == "mcp_worker" {
                let worker_future = crate::mcp::worker::INSPECT_CANCEL
                    .scope(cancel_token.clone(), scoped_info_future);
                tokio::pin!(worker_future);
                tokio::select! {
                    result=&mut worker_future=>Ok(result),
                    _=tokio::time::sleep(std::time::Duration::from_secs(info_timeout_secs))=>{
                        cancel_token.cancel();
                        let cleanup=worker_future.await;
                        if cleanup.as_ref().err().is_some_and(|e|e.to_string().contains("WORKER_TERMINATION_UNCONFIRMED")) {let _=crate::mcp::download_intents::unknown(item_id);}
                        Err(())
                    }
                }
            } else {
                tokio::select! {
                    biased;
                    _ = cancel_token.cancelled() => {
                        let state = {
                            let mut q = queue.lock().await;
                            q.mark_cancelled(item_id);
                            q.get_state()
                        };
                        emit_queue_state_from_state(&app, state);
                        try_start_next(app, queue).await;
                        return;
                    }
                    result = tokio::time::timeout(
                        std::time::Duration::from_secs(info_timeout_secs),
                        scoped_info_future,
                    ) => result.map_err(|_|()),
                }
            };

            if platform_name == "mcp_worker"
                && matches!(&info_result,Ok(Err(e)) if e.to_string().contains("WORKER_TERMINATION_UNCONFIRMED"))
            {
                let _ = crate::mcp::download_intents::unknown(item_id);
            }
            if platform_name == "instagram" && cookie_slug.is_none() {
                let locked = matches!(&info_result, Ok(Err(e)) if needs_login(&e.to_string()));
                let account = if locked {
                    crate::cookies::default_account_slug("instagram.com")
                } else {
                    None
                };
                if let Some(slug) = account {
                    append_download_log(
                        &app,
                        item_id,
                        "[cookies] this post needs a login, trying again with the default account",
                    );
                    cookie_slug = Some(slug.clone());
                    {
                        let mut q = queue.lock().await;
                        if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                            item.instagram_account = Some(
                                crate::core::recovery::SavedInstagramAccount::new(&slug, now_ms()),
                            );
                            item.cookie_slug = Some(slug);
                        }
                    }
                    let again = omniget_core::core::log_hook::CURRENT_COOKIE_SLUG.scope(
                        cookie_slug.clone(),
                        omniget_core::core::log_hook::CURRENT_DOWNLOAD_ID.scope(
                            item_id,
                            fetch_and_cache_info(
                                &url,
                                &*downloader,
                                &platform_name,
                                ytdlp_path.as_deref(),
                            ),
                        ),
                    );
                    info_result = tokio::select! {
                        biased;
                        _ = cancel_token.cancelled() => Err(()),
                        result = tokio::time::timeout(
                            std::time::Duration::from_secs(info_timeout_secs),
                            again,
                        ) => result.map_err(|_| ()),
                    };
                    if cancel_token.is_cancelled() {
                        let state = {
                            let mut q = queue.lock().await;
                            q.mark_cancelled(item_id);
                            q.get_state()
                        };
                        emit_queue_state_from_state(&app, state);
                        try_start_next(app, queue).await;
                        return;
                    }
                }
            }
            match info_result {
                Ok(Ok(i)) => {
                    append_download_log(
                        &app,
                        item_id,
                        format!(
                            "[omniget] video info fetched in {:.1}s: title=\"{}\"",
                            info_start.elapsed().as_secs_f64(),
                            i.title
                        ),
                    );
                    i
                }
                Ok(Err(e)) => {
                    append_download_log(
                        &app,
                        item_id,
                        format!(
                            "[omniget] failed fetching video info after {:.1}s: {}",
                            info_start.elapsed().as_secs_f64(),
                            e
                        ),
                    );
                    let message = inspect_failure_message(&platform_name, &e.to_string());
                    let state = {
                        let mut q = queue.lock().await;
                        q.mark_complete(item_id, false, Some(message), None, None);
                        q.get_state()
                    };
                    emit_queue_state_from_state(&app, state);
                    try_start_next(app, queue).await;
                    return;
                }
                Err(_) => {
                    tracing::warn!(
                        "[queue] info fetch timed out for {} after {}s",
                        item_id,
                        info_timeout_secs
                    );
                    append_download_log(
                        &app,
                        item_id,
                        format!(
                            "[omniget] video info timed out after {}s",
                            info_timeout_secs
                        ),
                    );
                    let state = {
                        let mut q = queue.lock().await;
                        q.mark_complete(
                            item_id,
                            false,
                            Some("Timed out fetching video info".to_string()),
                            None,
                            None,
                        );
                        q.get_state()
                    };
                    emit_queue_state_from_state(&app, state);
                    try_start_next(app, queue).await;
                    return;
                }
            }
        }
    };
    if platform_name == "mcp_worker" && cancel_token.is_cancelled() {
        return;
    }
    tracing::info!(
        "[queue] info fetch for {} took {:?}",
        item_id,
        info_start.elapsed()
    );

    let mut info = info;
    if let Some(title) = &fixed_title {
        info.title = title.clone();
    }
    if is_generic_title(&info.title) {
        let pokemon = omniget_core::core::pokemon_names::random_pokemon_name();
        info.title = format!("video_{}", pokemon);
    }

    let state = {
        let mut q = queue.lock().await;
        if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
            item.title = crate::core::flight_recorder::redact_urls(&info.title);
            item.total_bytes = info.file_size_bytes;
            let fc = if info.media_type == crate::models::media::MediaType::Carousel
                || info.media_type == crate::models::media::MediaType::Playlist
            {
                info.available_qualities.len() as u32
            } else {
                1
            };
            item.file_count = Some(fc);
            item.media_info = Some(info.clone());
        }
        q.get_state()
    };
    emit_queue_state_from_state(&app, state);

    let _ = app.emit(
        "queue-item-progress",
        &QueueItemProgress {
            id: item_id,
            title: info.title.clone(),
            platform: platform_name.clone(),
            percent: Some(0.5),
            speed_bytes_per_sec: 0.0,
            downloaded_bytes: 0,
            total_bytes: info.file_size_bytes,
            phase: "starting".to_string(),
            eta_seconds: None,
            ..Default::default()
        },
    );

    let settings = config::load_settings(&app);
    let tmpl = fixed_title
        .as_deref()
        .map(fixed_name_template)
        .unwrap_or_else(|| settings.download.filename_template.clone());
    let mut final_output_dir = std::path::PathBuf::from(&output_dir);
    if settings.download.organize_by_platform && fixed_title.is_none() {
        final_output_dir = final_output_dir.join(&platform_name);
    }
    let torrent_id_slot = Arc::new(tokio::sync::Mutex::new(None));
    let audio_format = if matches!(download_mode.as_deref(), Some("audio" | "audio_only")) {
        Some(settings.download.music_audio_format.clone())
    } else {
        None
    };
    let custom_ytdlp_args = {
        let mut args = custom_ytdlp_args.clone();
        if settings.download.skip_existing {
            let flags = args.get_or_insert_with(Vec::new);
            if !flags.iter().any(|f| f == "--no-overwrites") {
                flags.push("--no-overwrites".to_string());
            }
        }
        if settings.download.write_info_json && platform_name != "mcp_worker" {
            add_info_json_flags(args.get_or_insert_with(Vec::new));
        }
        args
    };
    let mut opts = crate::models::media::DownloadOptions {
        quality: quality.or_else(|| Some(settings.download.video_quality.clone())),
        output_dir: final_output_dir,
        filename_template: if platform_name == "mcp_worker" {
            None
        } else {
            Some(tmpl)
        },
        download_subtitles: settings.download.download_subtitles,
        include_auto_subtitles: settings.download.include_auto_subtitles,
        download_mode,
        audio_format,
        format_id,
        referer,
        extra_headers,
        page_url,
        user_agent,
        cancel_token: cancel_token.clone(),
        concurrent_fragments: settings.advanced.concurrent_fragments,
        ytdlp_path,
        torrent_listen_port: Some(settings.advanced.torrent_listen_port),
        torrent_id_slot: Some(torrent_id_slot.clone()),
        custom_ytdlp_args: if platform_name == "mcp_worker" {
            None
        } else {
            custom_ytdlp_args.clone()
        },
        torrent_files: torrent_files.clone(),
        torrent_auto_trackers: settings.advanced.torrent_auto_trackers,
        torrent_upnp: settings.advanced.torrent_upnp,
        torrent_stop_seeding: settings.advanced.torrent_stop_seeding,
        playlist_number_files: settings.download.playlist_number_files,
        pause_flag: Some(pause_flag.clone()),
        conflict_policy: Some(
            omniget_core::core::conflict::ConflictPolicy::from_str_lossy(
                &settings.download.conflict_policy,
            ),
        ),
        preserve_last_modified: settings.download.preserve_last_modified,
        torrent_seed_ratio_limit: settings.advanced.torrent_seed_ratio_limit,
        torrent_seed_time_limit_minutes: settings.advanced.torrent_seed_time_limit_minutes,
    };

    if platform_name != "mcp_worker" {
        if let Some(required) = info.file_size_bytes.filter(|b| *b > 0) {
            let check_dir = if opts.output_dir.exists() {
                opts.output_dir.clone()
            } else {
                opts.output_dir
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_else(|| opts.output_dir.clone())
            };
            if let Some(free) = crate::core::preflight::available_space(&check_dir) {
                if required > free {
                    let msg = format!(
                        "INSUFFICIENT_DISK_SPACE: need {} bytes, only {} bytes available",
                        required, free
                    );
                    append_download_log(&app, item_id, format!("[omniget] {msg}"));
                    let state = {
                        let mut q = queue.lock().await;
                        q.mark_complete(item_id, false, Some(msg), None, None);
                        q.get_state()
                    };
                    emit_queue_state_from_state(&app, state);
                    try_start_next(app, queue).await;
                    return;
                }
            }
        }
    }

    if let Some(intent) = external_intent.as_ref() {
        opts.output_dir = intent.destination.clone().into();
        opts.quality = intent.options.quality.clone();
        opts.download_mode = intent.options.mode.clone();
        let compatible_video = settings.download.video_compatibility == "compatible";
        opts.format_id = crate::mcp::download_intents::execution_format_id(
            intent.options.format_id.as_deref(),
            intent.options.format_generated,
            compatible_video,
        );
        if let Some(code) = intent.options.audio_language.as_deref() {
            opts.format_id = omniget_core::core::ytdlp::audio_language_format(
                opts.format_id.as_deref(),
                intent
                    .options
                    .quality
                    .as_deref()
                    .and_then(|q| q.trim_end_matches('p').parse::<u32>().ok()),
                intent.options.mode.as_deref().unwrap_or("video"),
                compatible_video,
                omniget_core::core::ffmpeg::is_ffmpeg_available().await,
                code,
            );
        }
        opts.audio_format = intent.options.audio_format.clone();
        opts.download_subtitles = intent.options.subtitles;
        opts.include_auto_subtitles = intent.options.auto_subtitles;
        opts.concurrent_fragments = intent
            .options
            .fragments
            .clamp(1, crate::mcp::download_intents::WORKER_MAX_FRAGMENTS);
    }

    let total_bytes = info.file_size_bytes;
    let item_title = info.title.clone();
    let log_title = item_title.clone();
    let item_platform = platform_name.clone();
    let (tx, mut rx) = mpsc::channel::<omniget_core::models::progress::ProgressUpdate>(32);

    let app_progress = app.clone();
    let queue_progress = queue.clone();
    let torrent_id_slot_progress = torrent_id_slot.clone();
    let progress_forwarder = tokio::spawn(async move {
        const STALL_AFTER: std::time::Duration = std::time::Duration::from_secs(6);

        let mut last_bytes: u64 = 0;
        let mut last_time = std::time::Instant::now();
        let mut throttle = ProgressThrottle::new(250);
        let mut current_speed: f64 = 0.0;
        let mut last_percent: f64 = 0.0;
        let mut last_known = true;
        let mut last_advance = std::time::Instant::now();
        let mut stalled = false;
        let mut current_stream: Option<StreamInfo> = None;
        let mut current_fragment: Option<(u32, u32)> = None;

        loop {
            let update = tokio::select! {
                msg = rx.recv() => match msg {
                    Some(u) => u,
                    None => break,
                },
                _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {
                    if !stalled && last_advance.elapsed() >= STALL_AFTER {
                        stalled = true;
                        current_speed = 0.0;
                        {
                            let mut q = queue_progress.lock().await;
                            let tid = { *torrent_id_slot_progress.lock().await };
                            q.update_progress(
                                item_id, last_known.then_some(last_percent), 0.0, last_bytes, total_bytes, tid, None,
                            );
                        }
                        let _ = app_progress.emit(
                            "queue-item-progress",
                            &QueueItemProgress {
                                id: item_id,
                                title: item_title.clone(),
                                platform: item_platform.clone(),
                                percent: last_known.then_some(last_percent),
                                speed_bytes_per_sec: 0.0,
                                downloaded_bytes: last_bytes,
                                total_bytes,
                                phase: "stalled".to_string(),
                                eta_seconds: None,
                                ..Default::default()
                            },
                        );
                    }
                    continue;
                }
            };

            let now = std::time::Instant::now();
            let resolved_total = update.total_bytes.or(total_bytes);
            let reported = resolve_percent(&update, resolved_total);
            let known = reported.is_some();
            let percent = reported.unwrap_or(0.0);
            if !throttle.should_emit()
                && percent < 100.0
                && !update.has_real_metrics()
                && !update.is_structural()
            {
                continue;
            }
            if let Some(s) = update.stream.as_ref() {
                let changed = current_stream
                    .as_ref()
                    .map(|c: &StreamInfo| c.format_id != s.format_id)
                    .unwrap_or(true);
                if changed {
                    current_stream = Some(s.clone());
                }
            }
            if let (Some(i), Some(c)) = (update.fragment_index, update.fragment_count) {
                current_fragment = Some((i, c));
            }

            let mut clamped = percent.clamp(0.0, 100.0);
            if (0.0..100.0).contains(&percent) {
                if clamped < last_percent {
                    clamped = last_percent;
                }

                let metric_percent = update.downloaded_bytes.and_then(|downloaded| {
                    resolved_total
                        .filter(|total| *total > 0)
                        .map(|total| (downloaded as f64 / total as f64 * 100.0).clamp(0.0, 100.0))
                });

                if let Some(metric) = metric_percent {
                    let metric_ceiling = (metric + 15.0).max(last_percent);
                    if clamped > metric_ceiling {
                        clamped = metric_ceiling;
                    }
                } else {
                    let max_step = if update.has_real_metrics() { 12.0 } else { 6.0 };
                    let ceiling = (last_percent + max_step).min(99.0);
                    if clamped > ceiling {
                        clamped = ceiling;
                    }
                }
            }

            let mut downloaded_bytes = update.downloaded_bytes.unwrap_or_else(|| {
                resolved_total
                    .filter(|_| known)
                    .map(|total| (clamped / 100.0 * total as f64) as u64)
                    .unwrap_or(last_bytes)
            });
            if downloaded_bytes < last_bytes && percent < 100.0 {
                downloaded_bytes = last_bytes;
            }

            if let Some(real) = update.speed_bps {
                current_speed = real;
            } else if downloaded_bytes > last_bytes {
                let dt = now.duration_since(last_time).as_secs_f64();
                if dt > 0.1 {
                    let instant_speed = (downloaded_bytes - last_bytes) as f64 / dt;
                    current_speed = if current_speed > 0.0 {
                        current_speed * 0.7 + instant_speed * 0.3
                    } else {
                        instant_speed
                    };
                }
            }

            if downloaded_bytes > last_bytes || clamped > last_percent || update.speed_bps.is_some()
            {
                last_advance = now;
                stalled = false;
            }
            last_bytes = downloaded_bytes;
            last_time = now;
            last_percent = clamped;
            last_known = known;

            let phase_value = if percent < 0.0 {
                percent
            } else if !known && downloaded_bytes > 0 {
                50.0
            } else {
                clamped
            };
            let stream_phase = match current_stream.as_ref() {
                Some(s) if s.has_video() => "downloading_video",
                Some(s) if s.has_audio() => "downloading_audio",
                _ => "downloading",
            };
            let phase = if let Some(ref custom_phase) = update.phase {
                custom_phase.as_str()
            } else {
                match phase_value {
                    p if p < -1.5 => "connecting",
                    p if p < -0.5 => "starting",
                    p if p > 99.5 => "finalizing",
                    p if p > 0.0 => stream_phase,
                    _ => "starting",
                }
            };

            let eta_seconds = update
                .eta_seconds
                .or_else(|| omniget_core::core::ytdlp::get_eta(item_id))
                .or_else(|| {
                    if current_speed > 0.0 {
                        resolved_total.and_then(|total| {
                            (total > downloaded_bytes)
                                .then(|| ((total - downloaded_bytes) as f64 / current_speed) as u64)
                        })
                    } else {
                        None
                    }
                });

            let paused_torrent = {
                let mut q = queue_progress.lock().await;
                let tid = { *torrent_id_slot_progress.lock().await };
                q.update_progress(
                    item_id,
                    known.then_some(clamped),
                    current_speed,
                    downloaded_bytes,
                    resolved_total,
                    tid,
                    eta_seconds,
                );
                q.update_run_state(
                    item_id,
                    Some(phase),
                    update.stream.as_ref(),
                    current_fragment,
                    update.planned_formats.as_ref(),
                );
                if update.segments.is_some() {
                    q.update_segments(item_id, update.segments.clone());
                }
                q.paused_torrent(item_id)
            };
            if paused_torrent.is_some() {
                let session = app_progress
                    .state::<crate::AppState>()
                    .torrent_session
                    .lock()
                    .await
                    .clone();
                if let Some(session) = session {
                    hold_paused_torrent(&queue_progress, &session, item_id).await;
                }
                continue;
            }

            let _ = app_progress.emit(
                "queue-item-progress",
                &QueueItemProgress {
                    id: item_id,
                    title: item_title.clone(),
                    platform: item_platform.clone(),
                    percent: known.then_some(clamped),
                    speed_bytes_per_sec: current_speed,
                    downloaded_bytes,
                    total_bytes: resolved_total,
                    phase: phase.to_string(),
                    eta_seconds,
                    stream: current_stream.clone(),
                    fragment_index: current_fragment.map(|f| f.0),
                    fragment_count: current_fragment.map(|f| f.1),
                    planned_formats: update.planned_formats.clone(),
                    peers: update.peers,
                    segments: update.segments.clone(),
                },
            );
        }
        omniget_core::core::ytdlp::clear_eta(item_id);
    });

    if let Some(ua) = opts.user_agent.clone() {
        omniget_core::core::ytdlp::register_ext_user_agent(url.clone(), ua);
    }
    if let Some(hdrs) = opts.extra_headers.clone() {
        omniget_core::core::ytdlp::register_ext_headers(url.clone(), hdrs);
    }

    let dl_start = std::time::Instant::now();
    append_download_log(
        &app,
        item_id,
        format!(
            "[omniget] starting download: platform={} title=\"{}\" url={}",
            platform_name, log_title, url
        ),
    );
    let dl_future = async {
        // WHY: These backends must finish cleanup before the queue drops their future.
        if platform_name == "mcp_worker" || downloader.name() == "magnet" {
            downloader.download(&info, &opts, tx).await
        } else {
            tokio::select! {
                r = downloader.download(&info, &opts, tx) => r,
                _ = cancel_token.cancelled() => {
                    Err(anyhow::anyhow!("Download cancelled"))
                }
            }
        }
    };
    if let Some(argv) = argv_override.as_ref() {
        append_download_log(
            &app,
            item_id,
            format!(
                "[omniget] running user-edited command ({} args), single attempt",
                argv.len()
            ),
        );
    }
    let result = omniget_core::core::log_hook::CURRENT_ARGV_OVERRIDE
        .scope(
            argv_override.clone(),
            omniget_core::core::log_hook::CURRENT_COOKIE_SLUG.scope(
                cookie_slug.clone(),
                omniget_core::core::log_hook::CURRENT_DOWNLOAD_ID.scope(item_id, dl_future),
            ),
        )
        .await;
    omniget_core::core::ytdlp::clear_ext_user_agent(&url);
    omniget_core::core::ytdlp::clear_ext_headers(&url);
    tracing::info!(
        "[queue] download {} completed in {:?}",
        item_id,
        dl_start.elapsed()
    );

    let _ = progress_forwarder.await;

    let was_paused = {
        let q = queue.lock().await;
        q.items
            .iter()
            .find(|i| i.id == item_id)
            .map(|i| i.status == QueueStatus::Paused)
            .unwrap_or(false)
    } || pause_flag.load(Ordering::SeqCst)
        || result
            .as_ref()
            .err()
            .is_some_and(omniget_core::core::http_fetcher::is_paused_error);

    if was_paused {
        let state = {
            let mut q = queue.lock().await;
            if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                if item.status == QueueStatus::Active {
                    item.status = QueueStatus::Paused;
                    item.phase = Some("paused".into());
                    item.speed_bytes_per_sec = 0.0;
                    item.eta_seconds = None;
                }
            }
            q.get_state()
        };
        emit_queue_state_from_state(&app, state);
        try_start_next(app, queue).await;
        return;
    }

    if platform_name == "mcp_worker"
        && result
            .as_ref()
            .err()
            .is_some_and(|e| e.to_string().contains("WORKER_TERMINATION_UNCONFIRMED"))
    {
        let _ = crate::mcp::download_intents::unknown(item_id);
    }
    match result {
        Ok(mut dl) => {
            if let Some(ref a_url) = audio_url {
                if dl.file_path.is_file() && platform_name != "mcp_worker" {
                    append_download_log(
                        &app,
                        item_id,
                        format!("[omniget] downloading paired audio track for merge: {a_url}"),
                    );
                    if let Ok(merged) = merge_paired_audio_track(
                        &dl.file_path,
                        a_url,
                        audio_headers.as_ref().or(opts.extra_headers.as_ref()),
                        opts.referer.as_deref(),
                        opts.user_agent.as_deref(),
                        &cancel_token,
                    )
                    .await
                    {
                        dl.file_path = merged;
                        if let Ok(m) = tokio::fs::metadata(&dl.file_path).await {
                            dl.file_size_bytes = m.len();
                        }
                    } else {
                        append_download_log(
                            &app,
                            item_id,
                            "[omniget] paired audio merge failed; keeping primary track",
                        );
                    }
                }
            }
            append_download_log(
                &app,
                item_id,
                format!(
                    "[omniget] download finished: path={} size={} bytes",
                    dl.file_path.to_string_lossy(),
                    dl.file_size_bytes
                ),
            );
            let is_seeding = platform_name == "magnet" && dl.torrent_id.is_some();
            if !is_seeding {
                if let Err(msg) = validate_download_output(&dl.file_path).await {
                    tracing::error!(
                        "[queue] download {} reported success but output is missing or empty: {:?}",
                        item_id,
                        dl.file_path
                    );
                    append_download_log(
                        &app,
                        item_id,
                        format!(
                            "[omniget] download reported success but output missing or empty: {}",
                            dl.file_path.to_string_lossy()
                        ),
                    );
                    let state = {
                        let mut q = queue.lock().await;
                        q.mark_complete(item_id, false, Some(msg), None, None);
                        q.get_state()
                    };
                    emit_queue_state_from_state(&app, state);
                    try_start_next(app, queue).await;
                    return;
                }
            }

            let thumbnails_only = opts
                .custom_ytdlp_args
                .as_deref()
                .is_some_and(|args| args.iter().any(|a| a == "--skip-download"));
            let ytdlp_already_embedded = omniget_core::core::ytdlp::get_command(item_id)
                .is_some_and(|rec| rec.args.iter().any(|a| a == "--embed-metadata"));
            if settings.download.embed_metadata
                && !thumbnails_only
                && !ytdlp_already_embedded
                && dl.file_path.is_file()
                && platform_name != "mcp_worker"
                && platform_name != "magnet"
                && ffmpeg::is_ffmpeg_available().await
            {
                let state = {
                    let mut q = queue.lock().await;
                    if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                        item.phase = Some("postprocessing".into());
                    }
                    q.get_state()
                };
                emit_queue_state_from_state(&app, state);
                let metadata = MetadataEmbed {
                    title: Some(info.title.clone()),
                    artist: Some(info.author.clone()),
                    thumbnail_url: info.thumbnail_url.clone(),
                    ..Default::default()
                };
                if let Err(e) = ffmpeg::embed_metadata(
                    &dl.file_path,
                    &metadata,
                    settings.download.embed_thumbnail,
                    shared_http_client(),
                )
                .await
                {
                    tracing::warn!("Metadata embed failed for '{}': {}", info.title, e);
                }
            }

            if !is_seeding && dl.file_path.is_file() {
                if let Some(ext) = dl.file_path.extension().and_then(|e| e.to_str()) {
                    if matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "epub"
                            | "kepub"
                            | "pdf"
                            | "cbz"
                            | "cbr"
                            | "cb7"
                            | "cbt"
                            | "mobi"
                            | "azw3"
                            | "fb2"
                            | "fbz"
                            | "djvu"
                    ) {
                        let book_path = dl.file_path.clone();
                        let book_url = url.clone();
                        let app_read = app.clone();
                        tokio::spawn(async move {
                            let res = tokio::task::spawn_blocking(move || {
                                let opts = crate::commands::read::scan::IndexOpts {
                                    source: "download".into(),
                                    source_url: book_url,
                                    ..Default::default()
                                };
                                crate::commands::read::scan::index_file(&book_path, &opts)
                            })
                            .await;
                            if let Ok(Ok(_)) = res {
                                let _ = app_read.emit("read-library-changed", ());
                            }
                        });
                    }
                }
            }

            let wants_sound = matches!(opts.download_mode.as_deref(), Some("audio" | "audio_only"))
                && platform_name != "mcp_worker"
                && external_intent.is_none();
            let instagram_carousel = platform_name == "instagram"
                && info.media_type == crate::models::media::MediaType::Carousel
                && info.available_qualities.len() > 1;
            if wants_sound && (dl.file_path.is_file() || instagram_carousel) {
                use omniget_core::core::media_processor::{keep_only_audio, keep_only_audio_in};
                let format = &settings.download.music_audio_format;
                let kept = if dl.file_path.is_file() {
                    keep_only_audio(&dl.file_path, format).await
                } else {
                    keep_only_audio_in(&dl.file_path, format)
                        .await
                        .map(|_| Some(dl.file_path.clone()))
                };
                match kept {
                    Ok(Some(audio)) => {
                        append_download_log(&app, item_id, "[omniget] kept only the audio");
                        dl.file_path = audio;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        append_download_log(&app, item_id, &error);
                        let state = {
                            let mut q = queue.lock().await;
                            q.mark_complete(item_id, false, Some(error), None, None);
                            q.get_state()
                        };
                        emit_queue_state_from_state(&app, state);
                        try_start_next(app, queue).await;
                        return;
                    }
                }
            }

            let ceiling = external_intent
                .as_ref()
                .and_then(|intent| intent.options.format_id.as_deref())
                .or(opts.format_id.as_deref())
                .and_then(|f| f.strip_prefix("bv*[height<="))
                .and_then(|f| f.split(']').next())
                .and_then(|h| h.parse::<u64>().ok());
            let audio_only = matches!(opts.download_mode.as_deref(), Some("audio" | "audio_only"))
                && dl.file_path.is_file();
            if (ceiling.is_some() && !instagram_carousel) || audio_only || external_intent.is_some()
            {
                let probe = if let Some(intent) = external_intent.as_ref() {
                    match intent.destination_identity.as_ref() {
                        Some(identity) => {
                            super::artifact_validation::probe_authorized(
                                std::path::Path::new(&intent.destination),
                                identity,
                                &dl.file_path,
                            )
                            .await
                        }
                        None => Err("ARTIFACT_ROOT_IDENTITY_MISSING".into()),
                    }
                } else {
                    super::artifact_validation::probe(&dl.file_path).await
                };
                let validation = match probe {
                    Ok(probe) => {
                        if audio_only {
                            super::artifact_validation::check_audio(&probe)
                        } else if ceiling.is_some() {
                            super::artifact_validation::check_height(&probe, ceiling.unwrap())
                        } else {
                            Ok(())
                        }
                    }
                    Err(error)
                        if super::artifact_validation::check_can_be_skipped(
                            external_intent.is_some(),
                            &error,
                        ) =>
                    {
                        append_download_log(
                            &app,
                            item_id,
                            "[omniget] ffprobe was not found, so the saved file was not checked",
                        );
                        Ok(())
                    }
                    Err(error) => Err(error),
                };
                if let Err(error) = validation {
                    append_download_log(&app, item_id, &error);
                    let state = {
                        let mut q = queue.lock().await;
                        q.mark_complete(item_id, false, Some(error), None, None);
                        q.get_state()
                    };
                    emit_queue_state_from_state(&app, state);
                    try_start_next(app, queue).await;
                    return;
                }
            }

            if settings.download.write_nfo_sidecar
                && platform_name != "mcp_worker"
                && !is_seeding
                && crate::core::nfo_sidecar::applies(&info)
            {
                match crate::core::nfo_sidecar::write(&dl.file_path, &info, &url).await {
                    Ok(path) => append_download_log(
                        &app,
                        item_id,
                        format!("[omniget] wrote NFO sidecar: {}", path.to_string_lossy()),
                    ),
                    Err(e) => tracing::warn!("NFO sidecar failed for '{}': {}", info.title, e),
                }
            }

            if from_hotkey && settings.download.copy_to_clipboard_on_hotkey {
                #[cfg(not(target_os = "android"))]
                {
                    match crate::core::clipboard::copy_file_to_clipboard(&dl.file_path).await {
                        Ok(()) => {
                            let _ = app.emit(
                                "file-copied-to-clipboard",
                                serde_json::json!({
                                    "path": dl.file_path.to_string_lossy(),
                                }),
                            );
                        }
                        Err(e) => {
                            tracing::warn!("[clipboard] failed to copy file: {}", e);
                        }
                    }
                }
            }

            let final_size = if instagram_carousel {
                dl.file_size_bytes
            } else {
                tokio::fs::metadata(&dl.file_path)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(dl.file_size_bytes)
            };
            let state = {
                let mut q = queue.lock().await;
                if instagram_carousel {
                    if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                        item.kind = Some(QueueKind::Generic);
                        item.downloaded_bytes = final_size;
                        item.total_bytes = Some(final_size);
                    }
                }
                if platform_name == "magnet" && dl.torrent_id.is_some() {
                    q.mark_seeding(
                        item_id,
                        Some(dl.file_path.to_string_lossy().to_string()),
                        Some(dl.file_size_bytes),
                        dl.torrent_id,
                    );
                } else {
                    q.mark_complete(
                        item_id,
                        true,
                        None,
                        Some(dl.file_path.to_string_lossy().to_string()),
                        Some(final_size),
                    );
                }
                q.get_state()
            };
            emit_queue_state_from_state(&app, state);
        }
        Err(e) => {
            let mut raw_err = e.to_string();
            if raw_err.contains("error sending request") {
                raw_err = format!("{e:#}");
            }
            let raw_err = super::flight_recorder::redact(&raw_err);
            append_download_log(
                &app,
                item_id,
                format!("[omniget] download failed: {}", raw_err),
            );
            let (category, hint) = omniget_core::core::errors::classify_download_error(&raw_err);
            let user_msg = if platform_name == "mcp_worker" {
                raw_err.clone()
            } else if category != "unknown"
                && !raw_err.starts_with("Post-processing failed at the ")
            {
                format!("{} ({})", hint, raw_err)
            } else {
                raw_err.clone()
            };
            tracing::error!(
                "Download error '{}' [{}]: {}",
                platform_name,
                category,
                raw_err
            );

            let retry_decision = {
                let mut q = queue.lock().await;
                if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                    if !can_auto_retry_item(&item.status, &item.cancel_token, category) {
                        None
                    } else {
                        let attempt = item.retry_count;
                        let max = item.max_retries;
                        if attempt < max {
                            item.retry_count = attempt + 1;
                            Some((attempt + 1, max))
                        } else {
                            None
                        }
                    }
                } else {
                    None
                }
            };

            if let Some((next_attempt, max)) = retry_decision {
                let delay_secs = (1u64 << (next_attempt - 1).min(5)).min(30);
                tracing::warn!(
                    "[queue] retry {}/{} for {} in {}s (category={})",
                    next_attempt,
                    max,
                    item_id,
                    delay_secs,
                    category
                );
                let state = {
                    let mut q = queue.lock().await;
                    if let Some(item) = q.items.iter_mut().find(|i| i.id == item_id) {
                        item.status = QueueStatus::Queued;
                        item.scheduled_at_ms = Some(now_ms().saturating_add(delay_secs * 1000));
                        notify_scheduler();
                        item.cancel_token = CancellationToken::new();
                        item.percent = Some(0.0);
                        item.speed_bytes_per_sec = 0.0;
                        item.downloaded_bytes = 0;
                    }
                    q.get_state()
                };
                emit_queue_state_from_state(&app, state);
                let app_for_retry = app.clone();
                let queue_for_retry = queue.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(delay_secs)).await;
                    try_start_next(app_for_retry, queue_for_retry).await;
                });
                return;
            }

            let state = {
                let mut q = queue.lock().await;
                q.mark_complete(item_id, false, Some(user_msg), None, None);
                q.get_state()
            };
            emit_queue_state_from_state(&app, state);
        }
    }

    try_start_next(app, queue).await;
}

fn is_retryable_category(category: &str) -> bool {
    matches!(category, "unknown" | "rate_limited" | "server_error")
}

fn can_auto_retry_item(
    status: &QueueStatus,
    cancel_token: &CancellationToken,
    category: &str,
) -> bool {
    can_finish_active_item(status)
        && !cancel_token.is_cancelled()
        && is_retryable_category(category)
}

const OUTPUT_MISSING_ERROR: &str =
    "The downloaded file is missing or empty. Check free disk space and your antivirus history. Keep protection on and leave blocked files in quarantine.";

async fn merge_paired_audio_track(
    video_path: &std::path::Path,
    audio_url: &str,
    headers: Option<&HashMap<String, String>>,
    referer: Option<&str>,
    user_agent: Option<&str>,
    cancel_token: &CancellationToken,
) -> anyhow::Result<PathBuf> {
    let ffmpeg_bin = crate::core::dependencies::find_tool("ffmpeg")
        .await
        .ok_or_else(|| anyhow::anyhow!("ffmpeg unavailable"))?;
    let mut builder = crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
        .connect_timeout(std::time::Duration::from_secs(20));
    if let Some(ua) = user_agent {
        builder = builder.user_agent(ua);
    }
    let mut header_map = reqwest::header::HeaderMap::new();
    if let Some(r) = referer {
        if let Ok(val) = reqwest::header::HeaderValue::from_str(r) {
            header_map.insert(reqwest::header::REFERER, val);
        }
    }
    if let Some(hdrs) = headers {
        for (k, v) in hdrs {
            if let (Ok(name), Ok(val)) = (
                reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                reqwest::header::HeaderValue::from_str(v),
            ) {
                header_map.insert(name, val);
            }
        }
    }

    let parent = video_path
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));
    let stem = video_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("video");
    let ext = video_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4");
    let pid = std::process::id();
    let audio_tmp = parent.join(format!(".{stem}.omniget_audio_{pid}.tmp"));
    let merged_tmp = parent.join(format!(".{stem}.omniget_merged_{pid}.{ext}"));

    let (dummy_tx, _dummy_rx) = mpsc::channel(4);
    let dl_res = omniget_core::core::direct_downloader::download_direct_from_builder(
        builder,
        audio_url,
        &audio_tmp,
        dummy_tx,
        header_map,
        Some(cancel_token),
        None,
        false,
    )
    .await;
    if let Err(e) = dl_res {
        let _ = tokio::fs::remove_file(&audio_tmp).await;
        return Err(e);
    }

    let mut cmd = tokio::process::Command::new(&ffmpeg_bin);
    cmd.args(["-y", "-i"])
        .arg(video_path)
        .arg("-i")
        .arg(&audio_tmp)
        .args(["-c", "copy", "-map", "0:v:0", "-map", "1:a:0"])
        .arg(&merged_tmp)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        cmd.creation_flags(0x0800_0000);
    }
    let status = cmd.status().await;
    let _ = tokio::fs::remove_file(&audio_tmp).await;
    match status {
        Ok(s) if s.success() => {
            tokio::fs::rename(&merged_tmp, video_path).await?;
            Ok(video_path.to_path_buf())
        }
        _ => {
            let _ = tokio::fs::remove_file(&merged_tmp).await;
            anyhow::bail!("ffmpeg mux failed")
        }
    }
}

// WHY: librqbit refuses to pause while it checks files, so every update tries again.
async fn hold_paused_torrent(
    queue: &tokio::sync::Mutex<DownloadQueue>,
    session: &Arc<librqbit::Session>,
    id: u64,
) {
    let Some(torrent_id) = queue.lock().await.paused_torrent(id) else {
        return;
    };
    let Some(handle) = session.get(librqbit::api::TorrentIdOrHash::Id(torrent_id)) else {
        return;
    };
    if handle.is_paused() || session.pause(&handle).await.is_err() {
        return;
    }
    if queue.lock().await.paused_torrent(id).is_none() {
        let _ = session.unpause(&handle).await;
    }
}

async fn validate_download_output(path: &std::path::Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err(OUTPUT_MISSING_ERROR.to_string());
    }
    let meta = match tokio::fs::metadata(path).await {
        Ok(m) => m,
        Err(_) => return Err(OUTPUT_MISSING_ERROR.to_string()),
    };
    if meta.is_dir() {
        let mut entries = match tokio::fs::read_dir(path).await {
            Ok(e) => e,
            Err(_) => return Err(OUTPUT_MISSING_ERROR.to_string()),
        };
        match entries.next_entry().await {
            Ok(Some(_)) => Ok(()),
            _ => Err(OUTPUT_MISSING_ERROR.to_string()),
        }
    } else if meta.len() > 0 {
        Ok(())
    } else {
        Err(OUTPUT_MISSING_ERROR.to_string())
    }
}

async fn fetch_and_cache_info(
    url: &str,
    downloader: &dyn PlatformDownloader,
    platform: &str,
    ytdlp_path: Option<&std::path::Path>,
) -> anyhow::Result<MediaInfo> {
    if downloader.name() == "mcp_worker"
        || (downloader.name() == "instagram"
            && omniget_core::core::log_hook::current_cookie_slug().is_some())
    {
        return downloader.get_media_info(url).await;
    }
    {
        let cache = info_cache().lock().await;
        if let Some(entry) = cache.get(url) {
            if entry.cached_at.elapsed() < INFO_CACHE_TTL {
                tracing::debug!("[perf] fetch_and_cache_info: cache hit for {}", platform);
                return Ok(entry.info.clone());
            }
        }
    }

    let url_lock = {
        let mut map = in_flight_map().lock().await;
        map.retain(|_, w| w.strong_count() > 0);
        if let Some(existing) = map.get(url).and_then(|w| w.upgrade()) {
            existing
        } else {
            let created = Arc::new(tokio::sync::Mutex::new(()));
            map.insert(url.to_string(), Arc::downgrade(&created));
            created
        }
    };
    let _guard = url_lock.lock().await;

    {
        let cache = info_cache().lock().await;
        if let Some(entry) = cache.get(url) {
            if entry.cached_at.elapsed() < INFO_CACHE_TTL {
                tracing::debug!(
                    "[perf] fetch_and_cache_info: dedup cache hit for {}",
                    platform
                );
                return Ok(entry.info.clone());
            }
        }
    }

    tracing::debug!("[perf] fetch_and_cache_info: fetching for {}", platform);
    let info = if let Some(ytdlp) = ytdlp_path {
        match platform {
            "youtube" => {
                omniget_core::platforms::YouTubeDownloader::fetch_with_ytdlp(url, ytdlp).await?
            }
            "generic" => {
                if omniget_core::platforms::generic_ytdlp::is_direct_media_url(url).is_some() {
                    downloader.get_media_info(url).await?
                } else {
                    let json = crate::core::ytdlp::get_video_info(ytdlp, url, &[]).await?;
                    omniget_core::platforms::generic_ytdlp::GenericYtdlpDownloader::parse_video_info(
                        &json,
                    )?
                }
            }
            _ => downloader.get_media_info(url).await?,
        }
    } else {
        downloader.get_media_info(url).await?
    };

    let mut cache = info_cache().lock().await;
    cache.insert(
        url.to_string(),
        CachedInfo {
            info: info.clone(),
            cached_at: std::time::Instant::now(),
        },
    );
    if cache.len() > 50 {
        cache.retain(|_, v| v.cached_at.elapsed() < INFO_CACHE_TTL);
    }
    Ok(info)
}

pub async fn try_get_cached_info(url: &str) -> Option<MediaInfo> {
    let cache = info_cache().lock().await;
    cache
        .get(url)
        .filter(|entry| entry.cached_at.elapsed() < INFO_CACHE_TTL)
        .map(|entry| entry.info.clone())
}

pub async fn prefetch_info(
    url: &str,
    downloader: &dyn PlatformDownloader,
    platform: &str,
    ytdlp_path: Option<&std::path::Path>,
) {
    prefetch_info_with_emit(url, downloader, platform, ytdlp_path, None).await;
}

fn prefetch_slots() -> &'static tokio::sync::Semaphore {
    static SLOTS: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
    SLOTS.get_or_init(|| tokio::sync::Semaphore::new(2))
}

pub async fn prefetch_info_with_emit(
    url: &str,
    downloader: &dyn PlatformDownloader,
    platform: &str,
    ytdlp_path: Option<&std::path::Path>,
    app: Option<tauri::AppHandle>,
) {
    let _timer_start = std::time::Instant::now();
    tracing::debug!("[perf] prefetch_info: started");
    let _slot = match tokio::time::timeout(
        std::time::Duration::from_secs(20),
        prefetch_slots().acquire(),
    )
    .await
    {
        Ok(Ok(permit)) => permit,
        _ => {
            tracing::debug!("[perf] prefetch_info: skipped, too many prefetches in flight");
            return;
        }
    };
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        fetch_and_cache_info(url, downloader, platform, ytdlp_path),
    )
    .await;
    match result {
        Ok(Ok(info)) => {
            tracing::debug!(
                "[perf] prefetch_info: completed in {:?} — {}",
                _timer_start.elapsed(),
                info.title
            );
            if let Some(app) = app {
                let preview = MediaPreviewEvent {
                    url: url.to_string(),
                    title: info.title.clone(),
                    author: info.author.clone(),
                    thumbnail_url: info.thumbnail_url.clone(),
                    duration_seconds: info.duration_seconds,
                };
                let _ = app.emit("media-info-preview", preview);
            }
            if let Some(thumb_url) = info.thumbnail_url.clone() {
                tokio::spawn(async move {
                    let _ = omniget_core::core::thumbnail_cache::get_or_fetch(
                        shared_http_client(),
                        &thumb_url,
                    )
                    .await;
                });
            }
        }
        Ok(Err(e)) => tracing::warn!(
            "[perf] prefetch_info: failed in {:?} — {}",
            _timer_start.elapsed(),
            e
        ),
        Err(_) => tracing::warn!(
            "[perf] prefetch_info: timed out after {:?}",
            _timer_start.elapsed()
        ),
    }
}

pub async fn try_start_next(app: tauri::AppHandle, queue: Arc<tokio::sync::Mutex<DownloadQueue>>) {
    let _timer_start = std::time::Instant::now();
    let (next_ids, stagger, state_to_emit) = {
        let mut q = queue.lock().await;
        let (ids, stagger) = q.reserve_downloads();
        // WHY: A resumed download may be active again without claiming a new slot.
        if q.items.iter().any(|item| {
            matches!(item.status, QueueStatus::Active | QueueStatus::Queued)
                && (item.scheduled_at_ms.is_some() || item.stop_at_ms.is_some())
        }) {
            notify_scheduler();
        }
        let state = (!ids.is_empty()).then(|| q.get_state());
        (ids, stagger, state)
    };

    if let Some(state) = state_to_emit {
        emit_queue_state_from_state(&app, state);
    }
    launch_downloads(app, queue, next_ids, stagger).await;
    tracing::debug!("[perf] try_start_next took {:?}", _timer_start.elapsed());
}

async fn launch_downloads(
    app: tauri::AppHandle,
    queue: Arc<tokio::sync::Mutex<DownloadQueue>>,
    next_ids: Vec<u64>,
    stagger: u64,
) {
    let batch_size = next_ids.len();
    for (i, nid) in next_ids.into_iter().enumerate() {
        let _ = app.emit(
            "queue-item-progress",
            &QueueItemProgress {
                id: nid,
                title: String::new(),
                platform: String::new(),
                percent: Some(0.0),
                speed_bytes_per_sec: 0.0,
                downloaded_bytes: 0,
                total_bytes: None,
                phase: "queued_starting".to_string(),
                eta_seconds: None,
                ..Default::default()
            },
        );

        if i > 0 {
            let item_platform = {
                let q = queue.lock().await;
                q.items
                    .iter()
                    .find(|item| item.id == nid)
                    .map(|item| item.platform.clone())
            };
            let delay_ms = if item_platform.as_deref() == Some("youtube") {
                2000
            } else if item_platform.as_deref() == Some("direct_file") {
                0
            } else if batch_size > 3 {
                stagger.max(1000)
            } else {
                stagger
            };
            if delay_ms > 0 {
                tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
            }
        }
        let app_c = app.clone();
        let queue_c = queue.clone();
        tokio::spawn(async move {
            spawn_download(app_c, queue_c, nid).await;
        });
    }
}

pub fn start_scheduler(app: tauri::AppHandle) {
    tauri::async_runtime::spawn(async move {
        let notify = scheduler_notify();
        loop {
            let state = app.state::<crate::AppState>();
            let queue = state.download_queue.clone();
            let (next_wait_ms, batch, snapshot) = {
                let mut q = queue.lock().await;
                let (expired, wait) = scheduler_tick(&mut q, now_ms());
                let batch = (wait == Some(0)).then(|| q.reserve_downloads());
                let snapshot = (expired || batch.is_some()).then(|| q.get_state());
                (wait, batch, snapshot)
            };
            if let Some(snapshot) = snapshot {
                emit_queue_state_from_state(&app, snapshot);
            }
            if let Some((ids, stagger)) = batch {
                SCHEDULER_WAKEUPS.fetch_add(1, Ordering::Relaxed);
                // WHY: Staggering a batch must not delay stop deadlines.
                tokio::spawn(launch_downloads(app.clone(), queue, ids, stagger));
                continue;
            }
            match next_wait_ms {
                None => {
                    // Park with zero timers until an item with scheduled_at_ms or stop_at_ms is added.
                    notify.notified().await;
                }
                Some(wait_ms) => {
                    tokio::select! {
                        () = notify.notified() => {}
                        () = tokio::time::sleep(std::time::Duration::from_millis(wait_ms)) => {
                            SCHEDULER_WAKEUPS.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            }
        }
    });
}

fn add_info_json_flags(flags: &mut Vec<String>) {
    for flag in ["--write-info-json", "--no-write-playlist-metafiles"] {
        if !flags.iter().any(|f| f == flag) {
            flags.push(flag.to_string());
        }
    }
}

fn fixed_name_template(title: &str) -> String {
    format!("{}.%(ext)s", title.replace('%', "%%"))
}

fn is_generic_title(title: &str) -> bool {
    let t = title.to_lowercase();
    let t = t.trim();
    t.is_empty()
        || t == "video"
        || t == "media"
        || t == "untitled"
        || t == "unknown"
        || t.starts_with("video [video]")
        || t.starts_with("media [media]")
}

#[cfg(test)]
mod source_url_tests {
    use super::*;
    use crate::core::flight_recorder::{redact, redact_url};

    const PRIVATE: &str =
        "https://site.test/watch/a1b2c3d4e5f6a7b8c9d0e1f2a3b4?video=998877&token=abc123";

    #[test]
    fn a_fixed_name_is_not_read_as_a_template() {
        assert_eq!(
            fixed_name_template("01 - 100% (id)s"),
            "01 - 100%% (id)s.%(ext)s"
        );
    }

    #[test]
    fn the_browser_opens_the_exact_link_while_logs_hide_its_private_parts() {
        assert_eq!(openable_source_url(PRIVATE).unwrap(), PRIVATE);
        for shown in [redact_url(PRIVATE), redact(PRIVATE)] {
            assert!(shown.contains("[REDACTED]"), "{shown}");
            assert!(!shown.contains("998877"), "{shown}");
            assert!(!shown.contains("abc123"), "{shown}");
        }
    }

    #[test]
    fn a_link_saved_redacted_is_reported_as_expired_not_opened() {
        let err = openable_source_url(&redact_url(PRIVATE)).unwrap_err();
        assert!(err.starts_with("LINK_EXPIRED"), "{err}");
    }
}

#[cfg(test)]
mod history_retry_tests {
    use super::*;
    use crate::core::queue_history::HistoryEntry;
    use omniget_core::core::registry::PlatformRegistry;

    fn history_entry(id: u64) -> HistoryEntry {
        HistoryEntry {
            id,
            url: "https://media.example.org/v2/playlist/example/playlist.json".into(),
            title: "Example".into(),
            platform: "generic".into(),
            file_path: None,
            file_size_bytes: None,
            total_bytes: None,
            success: false,
            error: Some("NoopDownloader cannot fetch media info".into()),
            completed_at: 1,
            thumbnail_url: None,
            kind: Some(QueueKind::Video),
            download_mode: Some("audio".into()),
            instagram_account: None,
        }
    }

    #[test]
    fn history_preserves_existing_items_and_restores_each_id_once_oldest_first() {
        let mut queue = DownloadQueue::new(1);
        assert!(queue.hydrate_entry(&history_entry(3), true));
        queue.items[0].status = QueueStatus::Active;
        let mut first = history_entry(2);
        first.title = "First restored".into();
        let entries = [
            history_entry(4),
            history_entry(3),
            history_entry(2),
            first,
            history_entry(1),
        ];

        queue.hydrate_entries(&entries);
        let ids: Vec<_> = queue.items.iter().map(|item| item.id).collect();
        assert_eq!(ids, [3, 1, 2, 4]);
        assert_eq!(queue.items[0].status, QueueStatus::Active);
        assert_eq!(queue.items[2].title, "First restored");
        assert!(!queue.hydrate_entry(&history_entry(1), false));
        assert_eq!(queue.items.len(), ids.len());
    }

    #[tokio::test]
    async fn restored_retry_selects_the_registered_downloader() -> Result<(), String> {
        let mut queue = DownloadQueue::new(1);
        let entry = history_entry(71);
        assert!(queue.hydrate_entry(&entry, true));
        queue.retry(entry.id)?;
        let item = &queue.items[0];
        assert_eq!(item.status, QueueStatus::Queued);
        assert_eq!(item.download_mode.as_deref(), Some("audio"));
        let mut registry = PlatformRegistry::new();
        let generic: Arc<dyn PlatformDownloader> =
            Arc::new(omniget_core::platforms::GenericYtdlpDownloader::new());
        registry.register(generic.clone());
        assert!(needs_history_downloader(&*item.downloader, &item.platform));
        assert!(!needs_history_downloader(&*item.downloader, "mcp_worker"));
        let selected = crate::core::url_resolver::resolve_downloader(&registry, &item.url)
            .await
            .ok_or("missing downloader for retry")?;
        assert_eq!(selected.platform_name, "generic");
        assert!(Arc::ptr_eq(&selected.downloader, &generic));
        assert!(!needs_history_downloader(
            &*selected.downloader,
            &selected.platform_name
        ));
        Ok(())
    }
}

#[cfg(test)]
mod seeding_tests {
    use super::*;

    fn queue_with_torrent() -> DownloadQueue {
        let mut queue = DownloadQueue::new(2);
        let downloader = Arc::new(crate::platforms::magnet::MagnetDownloader::new(Arc::new(
            tokio::sync::Mutex::new(None),
        )));
        queue.enqueue(
            1,
            "magnet:?xt=urn:btih:abc".to_string(),
            "magnet".to_string(),
            "t".to_string(),
            "/tmp".to_string(),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            downloader,
            None,
            false,
            None,
            None,
            None,
            None,
            None,
        );
        queue.mark_active(1);
        queue
    }

    #[test]
    fn pausing_a_seeding_torrent_stops_it_and_resuming_goes_back_to_seeding() {
        let mut queue = queue_with_torrent();
        queue.mark_seeding(1, Some("/tmp/t".to_string()), Some(10), Some(7));
        assert!(queue.pause(1));
        assert_eq!(queue.items[0].status, QueueStatus::Paused);
        assert_eq!(queue.items[0].torrent_id, Some(7));
        assert!(queue.resume(1));
        assert_eq!(queue.items[0].status, QueueStatus::Seeding);
    }

    #[tokio::test]
    async fn pausing_before_the_torrent_has_an_id_still_stops_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sample.bin");
        std::fs::write(&file, b"data").unwrap();
        let torrent = librqbit::create_torrent(&file, Default::default())
            .await
            .unwrap();
        std::fs::write(&file, b"keep").unwrap();
        let session = librqbit::Session::new_with_opts(
            dir.path().to_path_buf(),
            librqbit::SessionOptions {
                disable_dht: true,
                disable_dht_persistence: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let mut queue = queue_with_torrent();
        assert!(queue.pause(1));
        assert_eq!(queue.paused_torrent(1), None);
        let queue = tokio::sync::Mutex::new(queue);

        let added = session
            .add_torrent(
                librqbit::AddTorrent::from_bytes(torrent.as_bytes().unwrap()),
                Some(librqbit::AddTorrentOptions {
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await
            .unwrap();
        let handle = added.into_handle().unwrap();
        queue
            .lock()
            .await
            .update_progress(1, None, 0.0, 0, None, Some(handle.id()), None);
        assert_eq!(queue.lock().await.paused_torrent(1), Some(handle.id()));

        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while !handle.is_paused() {
                hold_paused_torrent(&queue, &session, 1).await;
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(queue.lock().await.items[0].status, QueueStatus::Paused);

        assert!(queue.lock().await.resume(1));
        hold_paused_torrent(&queue, &session, 1).await;
        assert_eq!(queue.lock().await.paused_torrent(1), None);
    }

    #[test]
    fn pause_all_includes_seeding_torrents() {
        let mut queue = queue_with_torrent();
        queue.mark_seeding(1, None, None, Some(7));
        assert_eq!(queue.pause_all(), vec![(1, Some(7))]);
        assert_eq!(queue.resume_all(), vec![(1, Some(7))]);
        assert_eq!(queue.items[0].status, QueueStatus::Seeding);
    }

    #[test]
    fn a_torrent_paused_while_downloading_resumes_downloading() {
        let mut queue = queue_with_torrent();
        assert!(queue.pause(1));
        assert!(queue.resume(1));
        assert_eq!(queue.items[0].status, QueueStatus::Active);
    }
}

#[cfg(test)]
mod cancelled_run_tests {
    use super::*;

    #[test]
    fn a_run_stopped_while_still_active_is_finished_as_cancelled() {
        let token = CancellationToken::new();
        token.cancel();
        assert!(run_was_cancelled(&QueueStatus::Active, &token));
    }

    #[test]
    fn a_retried_item_is_not_finished_by_the_run_that_was_cancelled() {
        let fresh = CancellationToken::new();
        assert!(!run_was_cancelled(&QueueStatus::Active, &fresh));
    }

    #[test]
    fn an_item_the_user_already_cancelled_or_paused_is_left_alone() {
        let token = CancellationToken::new();
        token.cancel();
        assert!(!run_was_cancelled(&QueueStatus::Paused, &token));
        assert!(!run_was_cancelled(
            &QueueStatus::Error {
                message: "Cancelled".to_string(),
                retryable: false,
            },
            &token
        ));
    }

    #[tokio::test]
    async fn a_cancelled_run_stops_waiting_for_a_busy_host() {
        let host = "cancelled-run-tests.invalid";
        let mut held = Vec::new();
        for _ in 0..4 {
            held.push(crate::core::host_limiter::acquire(host).await);
        }
        let token = CancellationToken::new();
        let waiter = tokio::spawn({
            let token = token.clone();
            async move { host_slot_unless_cancelled(host, &token).await.is_none() }
        });
        token.cancel();
        let gave_up = tokio::time::timeout(std::time::Duration::from_secs(5), waiter)
            .await
            .expect("the cancelled run kept waiting for the host slot")
            .expect("waiter task");
        assert!(gave_up);
        drop(held);
    }

    #[tokio::test]
    async fn a_live_run_gets_the_host_slot() {
        let token = CancellationToken::new();
        assert!(
            host_slot_unless_cancelled("cancelled-run-free.invalid", &token)
                .await
                .is_some()
        );
    }
}

#[cfg(test)]
mod clear_queue_tests {
    use super::*;

    fn enqueue_sample(queue: &mut DownloadQueue, id: u64, platform: &str) {
        let downloader = Arc::new(crate::platforms::magnet::MagnetDownloader::new(Arc::new(
            tokio::sync::Mutex::new(None),
        )));
        queue.enqueue(
            id,
            format!("https://example.com/video/{id}"),
            platform.to_string(),
            format!("Video {id}"),
            "/tmp".to_string(),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            None,
            downloader,
            None,
            false,
            None,
            None,
            None,
            None,
            None,
        );
    }

    #[test]
    fn full_queue_parks_until_a_slot_opens_or_another_deadline_arrives() {
        let mut queue = DownloadQueue::new(1);
        enqueue_sample(&mut queue, 41, "youtube");
        enqueue_sample(&mut queue, 42, "youtube");
        queue.items[0].status = QueueStatus::Active;
        queue.items[1].scheduled_at_ms = Some(100);
        assert_eq!(scheduler_tick(&mut queue, 95), (false, Some(5)));
        assert_eq!(scheduler_tick(&mut queue, 100), (false, None));
        queue.items[0].stop_at_ms = Some(120);
        assert_eq!(scheduler_tick(&mut queue, 100), (false, Some(20)));
        assert_eq!(scheduler_tick(&mut queue, 120), (false, None));
        assert!(queue.items[0].cancel_token.is_cancelled());
        assert_eq!(scheduler_tick(&mut queue, 121), (false, None));
        queue.items[0].status = QueueStatus::Complete { success: true };
        assert_eq!(scheduler_tick(&mut queue, 121), (false, Some(0)));
        assert_eq!(queue.next_queued_ids_at(121), vec![42]);
    }

    #[test]
    fn queued_stop_is_enforced_even_without_a_start_time_or_a_free_slot() {
        let mut queue = DownloadQueue::new(1);
        enqueue_sample(&mut queue, 51, "youtube");
        enqueue_sample(&mut queue, 52, "youtube");
        queue.items[0].status = QueueStatus::Active;
        queue.items[1].stop_at_ms = Some(150);
        assert_eq!(scheduler_tick(&mut queue, 120), (false, Some(30)));
        assert_eq!(scheduler_tick(&mut queue, 150), (true, None));
        assert!(matches!(queue.items[1].status, QueueStatus::Error { .. }));
        assert_eq!(queue.items[1].phase.as_deref(), Some("cancelled"));
        assert_eq!(scheduler_tick(&mut queue, 150), (false, None));
    }

    #[test]
    fn a_reserved_batch_keeps_its_stop_deadlines_while_waiting_to_launch() {
        let mut queue = DownloadQueue::new(2);
        enqueue_sample(&mut queue, 71, "youtube");
        enqueue_sample(&mut queue, 72, "youtube");
        let stop = now_ms() + 60_000;
        queue.items[1].scheduled_at_ms = Some(0);
        queue.items[1].stop_at_ms = Some(stop);
        assert_eq!(queue.reserve_downloads().0, vec![71, 72]);
        assert!(queue.reserve_downloads().0.is_empty());
        assert_eq!(scheduler_tick(&mut queue, stop - 1), (false, Some(1)));
        assert_eq!(scheduler_tick(&mut queue, stop), (false, None));
        assert!(!queue.items[0].cancel_token.is_cancelled());
        assert!(queue.items[1].cancel_token.is_cancelled());
    }

    #[test]
    fn only_the_open_download_window_can_claim_a_slot() {
        let mut queue = DownloadQueue::new(1);
        enqueue_sample(&mut queue, 61, "youtube");
        enqueue_sample(&mut queue, 62, "youtube");
        queue.items[0].scheduled_at_ms = Some(100);
        queue.items[0].stop_at_ms = Some(120);
        assert_eq!(queue.next_queued_ids_at(99), vec![62]);
        assert_eq!(queue.next_queued_ids_at(100), vec![61]);
        assert_eq!(queue.next_queued_ids_at(120), vec![62]);
        assert_eq!(scheduler_tick(&mut queue, 121), (true, None));
        assert!(queue.items[0].started_at_ms.is_none());
    }

    #[test]
    fn queue_receipts_only_reuse_the_current_download_id() {
        let mut queue = DownloadQueue::new(2);
        enqueue_sample(&mut queue, 14, "generic");
        let url = "https://example.com/video/14#fragment";
        assert_eq!(queue.active_id_for_url(url), Some(14));
        queue.items[0].status = QueueStatus::Complete { success: true };
        assert_eq!(queue.active_id_for_url(url), None);
        enqueue_sample(&mut queue, 15, "generic");
        queue.items[1].url = "https://example.com/video/14".to_string();
        assert_eq!(queue.active_id_for_url(url), Some(15));
    }

    #[test]
    fn clear_finished_removes_both_complete_and_errored_items() {
        let mut queue = DownloadQueue::new(3);
        enqueue_sample(&mut queue, 1, "youtube");
        enqueue_sample(&mut queue, 2, "youtube");
        enqueue_sample(&mut queue, 3, "youtube");
        enqueue_sample(&mut queue, 4, "youtube");
        enqueue_sample(&mut queue, 5, "youtube");

        queue.items[0].status = QueueStatus::Complete { success: true };
        queue.items[1].status = QueueStatus::Error {
            message: "HTTP 403".into(),
            retryable: true,
        };
        queue.items[2].status = QueueStatus::Active;
        queue.items[3].status = QueueStatus::Paused;
        queue.items[4].status = QueueStatus::Queued;

        let removed = queue.clear_finished();
        assert_eq!(removed, vec![1, 2]);
        let remaining_ids: Vec<u64> = queue.items.iter().map(|i| i.id).collect();
        assert_eq!(remaining_ids, vec![3, 4, 5]);
    }

    #[test]
    fn clear_all_removes_every_status_and_cancels_active_tokens() {
        let mut queue = DownloadQueue::new(3);
        enqueue_sample(&mut queue, 10, "youtube");
        enqueue_sample(&mut queue, 11, "youtube");
        enqueue_sample(&mut queue, 12, "youtube");
        enqueue_sample(&mut queue, 13, "youtube");
        enqueue_sample(&mut queue, 14, "youtube");
        enqueue_sample(&mut queue, 15, "magnet");

        queue.items[0].status = QueueStatus::Complete { success: true };
        queue.items[1].status = QueueStatus::Error {
            message: "Network failed".into(),
            retryable: false,
        };
        queue.items[2].status = QueueStatus::Active;
        queue.items[3].status = QueueStatus::Paused;
        queue.items[4].status = QueueStatus::Queued;
        queue.items[5].status = QueueStatus::Seeding;
        queue.items[5].torrent_id = Some(99);

        let active_token = queue.items[2].cancel_token.clone();
        let paused_token = queue.items[3].cancel_token.clone();
        let queued_token = queue.items[4].cancel_token.clone();

        let (removed, torrents) = queue.clear_all();
        assert_eq!(removed, vec![10, 11, 12, 13, 14, 15]);
        assert_eq!(torrents, vec![99]);
        assert!(queue.items.is_empty());
        assert!(active_token.is_cancelled());
        assert!(paused_token.is_cancelled());
        assert!(queued_token.is_cancelled());
    }
}

#[cfg(test)]
mod login_retry_tests {
    use super::{add_info_json_flags, needs_login};

    #[test]
    fn the_info_file_is_asked_for_only_once() {
        let mut flags = vec!["--write-info-json".to_string()];
        add_info_json_flags(&mut flags);
        add_info_json_flags(&mut flags);
        assert_eq!(
            flags,
            ["--write-info-json", "--no-write-playlist-metafiles"]
        );
    }

    #[test]
    fn only_a_missing_login_asks_for_the_saved_account() {
        assert!(needs_login("ERROR: This content requires login"));
        assert!(needs_login("Redirected to the Login page"));
        assert!(!needs_login("HTTP Error 404: Not Found"));
        assert!(!needs_login("error sending request"));
    }
}
