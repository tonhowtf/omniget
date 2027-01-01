use std::sync::Arc;

use serde::Serialize;

use crate::core::queue::{self, emit_queue_state_from_state};
use crate::core::url_parser;
use crate::models::settings::AppSettings;
use crate::platforms::Platform;
use crate::storage::config;
use crate::AppState;

#[cfg(not(target_os = "android"))]
use crate::core::recovery::SavedPlaylist;
#[cfg(not(target_os = "android"))]
use crate::core::ytdlp;
#[cfg(not(target_os = "android"))]
use crate::models::media::{FormatInfo, MediaInfo, MediaType};

#[derive(Clone, Serialize)]
pub struct PlatformInfo {
    pub platform: String,
    pub supported: bool,
    pub content_id: Option<String>,
    pub content_type: Option<String>,
}

#[tauri::command(root = "omniget_ipc")]
pub fn check_cookie_error() -> bool {
    let has_error = crate::core::ytdlp::has_cookie_error();
    if has_error {
        crate::core::ytdlp::clear_cookie_error();
    }
    has_error
}

#[derive(Clone, Serialize)]
pub struct PathLimitInfo {
    pub limit: usize,
    pub current: usize,
    pub reserve: usize,
    pub ok: bool,
}

#[tauri::command(root = "omniget_ipc")]
pub fn validate_output_path(output_dir: String) -> PathLimitInfo {
    match crate::core::path_limits::validate_output_dir(&output_dir) {
        Ok(()) => PathLimitInfo {
            limit: crate::core::path_limits::MAX_PATH_LEN,
            current: output_dir.chars().count() + crate::core::path_limits::SEPARATOR_RESERVE,
            reserve: crate::core::path_limits::MIN_FILENAME_RESERVE,
            ok: true,
        },
        Err(err) => PathLimitInfo {
            limit: err.limit,
            current: err.current,
            reserve: err.reserve,
            ok: false,
        },
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn detect_platform(url: String) -> Result<PlatformInfo, String> {
    let url = crate::core::url_resolver::normalize_input_url(&url);
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let _timer_start = std::time::Instant::now();
    if !crate::external_url::is_direct_media_or_stream_url(&url) {
        if let Some(course) = omniget_core::core::global_dl::course_domains::detect_course_url(&url)
        {
            tracing::debug!("[perf] detect_platform took {:?}", _timer_start.elapsed());
            return Ok(PlatformInfo {
                platform: format!("course:{}", course.id),
                supported: true,
                content_id: Some(course.id),
                content_type: Some("course".to_string()),
            });
        }
    }
    match Platform::from_url(&url) {
        Some(platform) => {
            let parsed = url_parser::parse_url(&url);
            let platform_name = platform.to_string();
            let content_type = if platform_name == "direct_file" {
                Some("file".to_string())
            } else {
                parsed
                    .as_ref()
                    .map(|p| format!("{:?}", p.content_type).to_lowercase())
            };
            let result = Ok(PlatformInfo {
                platform: platform_name,
                supported: parsed
                    .as_ref()
                    .is_none_or(|p| p.content_type.is_supported()),
                content_id: parsed.as_ref().and_then(|p| p.content_id.clone()),
                content_type,
            });
            tracing::debug!("[perf] detect_platform took {:?}", _timer_start.elapsed());
            result
        }
        None => {
            let is_valid_url = url::Url::parse(&url)
                .map(|u| u.scheme() == "http" || u.scheme() == "https")
                .unwrap_or(false);
            if is_valid_url
                && omniget_core::platforms::direct_file::looks_like_direct_file(&url).await
            {
                tracing::debug!("[perf] detect_platform took {:?}", _timer_start.elapsed());
                return Ok(PlatformInfo {
                    platform: "direct_file".to_string(),
                    supported: true,
                    content_id: None,
                    content_type: Some("file".to_string()),
                });
            }
            let result = Ok(PlatformInfo {
                platform: if is_valid_url {
                    "generic".to_string()
                } else {
                    "unknown".to_string()
                },
                supported: is_valid_url,
                content_id: None,
                content_type: None,
            });
            tracing::debug!("[perf] detect_platform took {:?}", _timer_start.elapsed());
            result
        }
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn get_media_formats(url: String) -> Result<Vec<FormatInfo>, String> {
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let _timer_start = std::time::Instant::now();
    let ytdlp_path = ytdlp::ensure_ytdlp()
        .await
        .map_err(|e| format!("yt-dlp unavailable: {}", e))?;

    let json = ytdlp::get_video_info(&ytdlp_path, &url, &[])
        .await
        .map_err(|e| format!("Failed to get formats: {}", e))?;

    tracing::debug!("[perf] get_media_formats took {:?}", _timer_start.elapsed());
    Ok(ytdlp::parse_formats(&json))
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn prefetch_media_info(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
) -> Result<(), String> {
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let settings = config::load_settings(&app);
    crate::core::http_client::init_proxy(settings.proxy);

    let resolved = match crate::core::url_resolver::resolve_downloader(&state.registry, &url).await
    {
        Some(r) => r,
        None => return Err("No downloader available".to_string()),
    };
    let downloader = resolved.downloader;
    let platform_name = resolved.platform_name;

    let ytdlp_path = ytdlp::find_ytdlp_cached().await;

    tokio::spawn(async move {
        queue::prefetch_info_with_emit(
            &url,
            &*downloader,
            &platform_name,
            ytdlp_path.as_deref(),
            Some(app),
        )
        .await;
    });

    Ok(())
}

#[derive(Clone, Serialize)]
pub struct DownloadStarted {
    pub id: u64,
    pub title: String,
}

fn subtitle_lang_args(langs: &str) -> Option<Vec<String>> {
    let langs = langs.trim();
    let valid = !langs.is_empty()
        && langs.len() <= 64
        && !langs.starts_with('-')
        && langs
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | '-' | '_' | '.'));
    valid.then(|| {
        vec![
            "--write-sub".to_string(),
            "--write-auto-sub".to_string(),
            "--sub-lang".to_string(),
            langs.to_string(),
            "--convert-subs".to_string(),
            "srt".to_string(),
        ]
    })
}

#[derive(Clone, Serialize)]
pub struct PlaylistEntryInfo {
    pub index: u32,
    pub title: String,
    pub url: String,
    pub archived: bool,
}

#[derive(Clone, Serialize)]
pub struct TorrentFileEntry {
    pub index: usize,
    pub path: String,
    pub size_bytes: u64,
}

#[cfg(not(target_os = "android"))]
fn is_torrent_source(url: &str) -> bool {
    url.starts_with("magnet:")
        || omniget_core::platforms::is_bare_info_hash(url)
        || url.ends_with(".torrent")
        || (std::path::Path::new(url).exists()
            && std::path::Path::new(url)
                .extension()
                .map(|e| e == "torrent")
                .unwrap_or(false))
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn torrent_contents(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
) -> Result<Vec<TorrentFileEntry>, String> {
    let url = crate::core::url_resolver::normalize_input_url(&url);
    if !is_torrent_source(&url) {
        return Err("Not a torrent source".to_string());
    }

    let add_torrent = if url.starts_with("magnet:")
        || url.starts_with("http://")
        || url.starts_with("https://")
    {
        librqbit::AddTorrent::from_url(&url)
    } else {
        let path = std::path::Path::new(&url);
        if path.exists() && path.extension().map(|e| e == "torrent").unwrap_or(false) {
            let bytes = tokio::fs::read(path)
                .await
                .map_err(|e| format!("Failed to read .torrent file: {}", e))?;
            librqbit::AddTorrent::from_bytes(bytes)
        } else {
            librqbit::AddTorrent::from_url(&url)
        }
    };

    let session = {
        let mut guard = state.torrent_session.lock().await;
        if let Some(existing) = guard.as_ref() {
            existing.clone()
        } else {
            let settings = config::load_settings(&app);
            let output_dir = if settings.download.default_output_dir.as_os_str().is_empty() {
                std::env::temp_dir().join("omniget-torrent-list")
            } else {
                settings.download.default_output_dir.clone()
            };
            let listen_port = settings.advanced.torrent_listen_port.min(65525);
            let upnp = settings.advanced.torrent_upnp;
            let open = crate::platforms::magnet::open_session;
            let created = match open(output_dir, listen_port, upnp).await {
                Ok(s) => s,
                Err(_) => open(
                    std::env::temp_dir().join("omniget-torrent-list"),
                    listen_port,
                    upnp,
                )
                .await
                .map_err(|e| format!("Failed to init torrent session: {}", e))?,
            };
            *guard = Some(created.clone());
            created
        }
    };

    let settings = config::load_settings(&app);
    let trackers = if settings.advanced.torrent_auto_trackers {
        Some(crate::core::trackers::extra_trackers())
    } else {
        None
    };

    let opts = librqbit::AddTorrentOptions {
        list_only: true,
        trackers,
        ..Default::default()
    };

    let resp = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        session.add_torrent(add_torrent, Some(opts)),
    )
    .await
    .map_err(|_| "Timed out resolving torrent metadata".to_string())?
    .map_err(|e| format!("Failed to resolve torrent: {}", e))?;

    let list = match resp {
        librqbit::AddTorrentResponse::ListOnly(l) => l,
        _ => return Err("Torrent did not return a file listing".to_string()),
    };

    let entries: Vec<TorrentFileEntry> = match list.info.iter_file_details() {
        Ok(iter) => iter
            .enumerate()
            .map(|(index, d)| TorrentFileEntry {
                index,
                path: d
                    .filename
                    .to_string()
                    .unwrap_or_else(|_| format!("file {}", index + 1)),
                size_bytes: d.len,
            })
            .collect(),
        Err(e) => return Err(format!("Failed to read torrent files: {}", e)),
    };

    Ok(entries)
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn torrent_update_files(
    state: tauri::State<'_, AppState>,
    download_id: u64,
    file_indices: Vec<usize>,
) -> Result<String, String> {
    if file_indices.is_empty() {
        return Err("Select at least one file".to_string());
    }
    let torrent_id = {
        let mut q = state.download_queue.lock().await;
        let item = q
            .items
            .iter_mut()
            .find(|i| i.id == download_id)
            .ok_or_else(|| "Download not found".to_string())?;
        item.torrent_files = Some(file_indices.clone());
        if matches!(
            item.status,
            queue::QueueStatus::Queued | queue::QueueStatus::Active | queue::QueueStatus::Paused
        ) {
            item.persist_recovery();
        }
        item.torrent_id
    };
    if let Some(tid) = torrent_id {
        let session = { state.torrent_session.lock().await.as_ref().cloned() };
        if let Some(session) = session {
            if let Some(handle) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                let set: std::collections::HashSet<usize> = file_indices.into_iter().collect();
                let kept = handle.only_files();
                if handle.stats().finished
                    && kept.is_some_and(|kept| set.iter().any(|index| !kept.contains(index)))
                {
                    return Err(
                        "This torrent has already finished. Add it again to get other files."
                            .into(),
                    );
                }
                session
                    .update_only_files(&handle, &set)
                    .await
                    .map_err(|e| format!("Failed to update torrent files: {e}"))?;
            }
        }
    }
    Ok("Torrent file selection updated".to_string())
}

#[cfg(not(target_os = "android"))]
fn listed_playlists() -> &'static std::sync::Mutex<std::collections::HashMap<String, MediaInfo>> {
    static LISTED: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, MediaInfo>>,
    > = std::sync::OnceLock::new();
    LISTED.get_or_init(Default::default)
}

const RESELECT_PLAYLIST: &str = "Playlist selection unavailable. Reload the playlist.";
const RESCHEDULE_DOWNLOAD: &str = "Download window unavailable. Check the scheduled times.";

#[cfg(not(target_os = "android"))]
pub(crate) enum PlaylistSelection {
    Current(Vec<u32>),
    Restored(SavedPlaylist),
}

#[cfg(not(target_os = "android"))]
impl PlaylistSelection {
    async fn resolve(
        self,
        cached: Option<MediaInfo>,
        fetch: impl std::future::Future<Output = Result<MediaInfo, String>>,
    ) -> Result<MediaInfo, String> {
        let playlist = match (&self, cached) {
            (Self::Current(_), Some(info)) if info.media_type == MediaType::Playlist => info,
            _ => fetch.await?,
        };
        if playlist.media_type != MediaType::Playlist {
            return Err(RESELECT_PLAYLIST.into());
        }
        self.apply(playlist)
    }

    fn apply(&self, info: MediaInfo) -> Result<MediaInfo, String> {
        match self {
            Self::Current(positions) => only_selected_items(info, positions),
            Self::Restored(saved) => {
                let selected = only_selected_items(info, &saved.positions)?;
                if SavedPlaylist::from_info(&selected).as_ref() != Some(saved) {
                    return Err(RESELECT_PLAYLIST.into());
                }
                Ok(selected)
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
fn only_selected_items(mut info: MediaInfo, selected: &[u32]) -> Result<MediaInfo, String> {
    let set: std::collections::HashSet<u32> = selected.iter().copied().collect();
    let count = info.available_qualities.len();
    if set.is_empty() || set.iter().any(|&i| i == 0 || i as usize > count) {
        return Err(RESELECT_PLAYLIST.into());
    }
    let mut index = 0;
    info.available_qualities.retain(|_| {
        index += 1;
        set.contains(&index)
    });
    Ok(info)
}

#[cfg(not(target_os = "android"))]
fn mark_archived(
    entries: &mut [PlaylistEntryInfo],
    imported: &std::collections::HashSet<ytdlp::archive::ArchiveEntry>,
) {
    if imported.is_empty() {
        return;
    }
    for entry in entries {
        entry.archived = ytdlp::archive::archive_entry_for_url(&entry.url)
            .is_some_and(|e| imported.contains(&e));
    }
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn playlist_entries(url: String) -> Result<Vec<PlaylistEntryInfo>, String> {
    let mut entries = list_playlist(url).await?;
    mark_archived(
        &mut entries,
        &crate::core::queue_history::imported_entries(),
    );
    Ok(entries)
}

#[cfg(not(target_os = "android"))]
async fn list_playlist(url: String) -> Result<Vec<PlaylistEntryInfo>, String> {
    let url = crate::core::url_resolver::normalize_input_url(&url);
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let ytdlp_path = ytdlp::find_ytdlp_cached()
        .await
        .ok_or_else(|| "yt-dlp unavailable".to_string())?;
    if Platform::from_url(&url) == Some(Platform::YouTube) {
        let info =
            omniget_core::platforms::youtube::YouTubeDownloader::fetch_playlist(&url, &ytdlp_path)
                .await
                .map_err(|e| e.to_string())?;
        let entries = info
            .available_qualities
            .iter()
            .enumerate()
            .map(|(i, q)| PlaylistEntryInfo {
                index: (i + 1) as u32,
                title: q
                    .label
                    .split_once(". ")
                    .map(|(_, title)| title.to_string())
                    .unwrap_or_else(|| q.label.clone()),
                url: q.url.clone(),
                archived: false,
            })
            .collect();
        if let Ok(mut listed) = listed_playlists().lock() {
            listed.clear();
            listed.insert(url, info);
        }
        return Ok(entries);
    }
    let (_title, entries) = ytdlp::get_playlist_info(&ytdlp_path, &url, &[])
        .await
        .map_err(|e| e.to_string())?;
    Ok(entries
        .into_iter()
        .enumerate()
        .map(|(i, e)| PlaylistEntryInfo {
            index: (i + 1) as u32,
            title: e.title,
            url: e.url,
            archived: false,
        })
        .collect())
}

#[cfg(not(target_os = "android"))]
#[allow(clippy::too_many_arguments)]
#[tauri::command(root = "omniget_ipc")]
pub async fn download_from_url(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
    output_dir: String,
    download_mode: Option<String>,
    quality: Option<String>,
    format_id: Option<String>,
    referer: Option<String>,
    cookie_slug: Option<String>,
    time_range: Option<String>,
    playlist_items: Option<Vec<u32>>,
    torrent_files: Option<Vec<usize>>,
    scheduled_at: Option<u64>,
    stop_at: Option<u64>,
    subtitle_lang: Option<String>,
    engine: Option<String>,
    audio_language: Option<String>,
    merge_audio: Option<bool>,
) -> Result<DownloadStarted, String> {
    let language = audio_language.as_deref().filter(|code| !code.is_empty());
    if language.is_some_and(|code| !omniget_core::core::ytdlp::valid_audio_language(code)) {
        return Err("Invalid audio language".to_string());
    }
    let mut format_id = format_id;
    if merge_audio == Some(true) || language.is_some() {
        let mode = download_mode.as_deref().unwrap_or("auto");
        let height = quality
            .as_deref()
            .and_then(|q| q.trim_end_matches('p').parse::<u32>().ok());
        let ffmpeg = omniget_core::core::ffmpeg::is_ffmpeg_available().await;
        if merge_audio == Some(true) {
            format_id = format_id.map(|id| {
                omniget_core::core::ytdlp::video_with_audio_format(&id, height, mode, ffmpeg)
            });
        }
        if let Some(code) = language {
            format_id = omniget_core::core::ytdlp::audio_language_format(
                format_id.as_deref(),
                height,
                mode,
                config::load_settings(&app).download.video_compatibility == "compatible",
                ffmpeg,
                code,
            );
        }
    }
    download_from_url_with_args(
        app,
        state,
        url,
        output_dir,
        download_mode,
        quality,
        format_id,
        referer,
        cookie_slug,
        time_range,
        playlist_items.map(PlaylistSelection::Current),
        torrent_files,
        scheduled_at,
        stop_at,
        subtitle_lang,
        engine,
        None,
        None,
    )
    .await
}

#[cfg(not(target_os = "android"))]
#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_from_url_with_args(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
    output_dir: String,
    download_mode: Option<String>,
    quality: Option<String>,
    format_id: Option<String>,
    referer: Option<String>,
    cookie_slug: Option<String>,
    time_range: Option<String>,
    playlist_items: Option<PlaylistSelection>,
    torrent_files: Option<Vec<usize>>,
    scheduled_at: Option<u64>,
    stop_at: Option<u64>,
    subtitle_lang: Option<String>,
    engine: Option<String>,
    extra_ytdlp_args: Option<Vec<String>>,
    fixed_title: Option<String>,
) -> Result<DownloadStarted, String> {
    let url = crate::core::url_resolver::normalize_input_url(&url);
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    if engine.is_none() && !crate::external_url::is_direct_media_or_stream_url(&url) {
        if let Some(course) = omniget_core::core::global_dl::course_domains::detect_course_url(&url)
        {
            return Err(format!("COURSE_USE_COURSES_PAGE|{}", course.id));
        }
    }
    let _timer_start = std::time::Instant::now();
    let custom_ytdlp_args = match time_range.as_deref().map(str::trim) {
        Some(r) if crate::core::recovery::is_valid_time_range(r) => {
            Some(vec!["--download-sections".to_string(), format!("*{}", r)])
        }
        _ => None,
    };
    let mut custom_ytdlp_args = match (custom_ytdlp_args, extra_ytdlp_args) {
        (Some(mut a), Some(b)) => {
            a.extend(b);
            Some(a)
        }
        (a, b) => a.or(b),
    };
    if let Some(flags) = subtitle_lang.as_deref().and_then(subtitle_lang_args) {
        custom_ytdlp_args.get_or_insert_with(Vec::new).extend(flags);
    }

    if let Err(err) = crate::core::path_limits::validate_output_dir(&output_dir) {
        return Err(format!(
            "PathTooLong|{}|{}|{}",
            err.limit, err.current, err.reserve
        ));
    }

    let mut download_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let download_queue = state.download_queue.clone();

    {
        let settings = config::load_settings(&app);
        crate::core::http_client::init_proxy(settings.proxy.clone());
        omniget_core::core::bandwidth_limiter::set_global_limit_str(&settings.download.speed_limit);
        crate::core::http_fetcher::set_global_max_concurrent_segments(
            settings.advanced.max_concurrent_segments as usize,
        );
        let mut q = download_queue.lock().await;
        queue_policy_into(&mut q, &settings);
        if q.has_url(&url) {
            tracing::debug!("[perf] download_from_url took {:?}", _timer_start.elapsed());
            return Err("Download already in progress for this URL".to_string());
        }
        download_id = q.next_available_id(download_id);
    }

    let resolved = match crate::core::url_resolver::resolve_downloader(&state.registry, &url).await
    {
        Some(r) => r,
        None => {
            tracing::debug!("[perf] download_from_url took {:?}", _timer_start.elapsed());
            return Err("No downloader available for this URL".to_string());
        }
    };
    let (downloader, platform_name) =
        match crate::commands::link_router::forced_engine(&state.registry, engine.as_deref())? {
            Some(forced) => forced,
            None => (resolved.downloader, resolved.platform_name),
        };
    let settings_for_rules = config::load_settings(&app);
    let rules = crate::commands::rules::load_rules();
    let matched_rule = crate::core::rules::first_match(&rules, &url, Some(&platform_name));
    let output_dir = if output_dir.trim().is_empty() {
        matched_rule
            .and_then(|r| r.then.output_dir.clone())
            .filter(|d| !d.trim().is_empty())
            .unwrap_or(output_dir)
    } else {
        output_dir
    };
    let quality = quality.or_else(|| {
        matched_rule
            .and_then(|r| r.then.quality.clone())
            .filter(|q| !q.trim().is_empty())
    });
    let download_mode = download_mode.or_else(|| {
        matched_rule
            .filter(|r| r.then.audio_only == Some(true))
            .map(|_| "audio".to_string())
    });
    let preset_headers = crate::core::rules::resolve_header_presets(
        &settings_for_rules.download.header_presets,
        &url,
        matched_rule.and_then(|r| r.then.header_preset.as_deref()),
        None,
    );
    let rule_user_agent = matched_rule
        .and_then(|r| r.then.user_agent.clone())
        .filter(|s| !s.trim().is_empty());
    let rule_max_connections = matched_rule.and_then(|r| r.then.max_connections);
    let rule_request_cap_bytes = matched_rule.and_then(|r| r.then.request_cap_bytes);
    let title = crate::core::flight_recorder::redact_url(&url);
    let ytdlp_path = ytdlp::find_ytdlp_cached().await;

    // WHY: A URL-only preview may have been fetched before the account was selected.
    let info = if downloader.name() == "instagram" && cookie_slug.is_some() {
        None
    } else {
        queue::try_get_cached_info(&url).await
    };
    let cached_info = if let Some(selection) = playlist_items {
        let listed =
            if platform_name == "youtube" && matches!(selection, PlaylistSelection::Current(_)) {
                listed_playlists()
                    .lock()
                    .ok()
                    .and_then(|mut listed| listed.remove(&url))
            } else {
                None
            };
        let fetch = async {
            if platform_name == "youtube" {
                let path = ytdlp_path
                    .as_deref()
                    .ok_or_else(|| "yt-dlp unavailable".to_string())?;
                omniget_core::platforms::youtube::YouTubeDownloader::fetch_playlist(&url, path)
                    .await
            } else {
                downloader.get_media_info(&url).await
            }
            .map_err(|e| e.to_string())
        };
        Some(selection.resolve(listed.or(info), fetch).await?)
    } else {
        info
    };

    let state_to_emit = {
        let mut q = download_queue.lock().await;
        if stop_at.is_some_and(|end| {
            end <= queue::now_ms() || scheduled_at.is_some_and(|start| start >= end)
        }) {
            return Err(RESCHEDULE_DOWNLOAD.into());
        }
        if q.has_url(&url) {
            tracing::debug!("[perf] download_from_url took {:?}", _timer_start.elapsed());
            return Err("Download already in progress for this URL".to_string());
        }
        q.enqueue(
            download_id,
            url,
            platform_name,
            title.clone(),
            output_dir,
            download_mode,
            quality,
            format_id,
            referer,
            preset_headers,
            None,
            rule_user_agent,
            cached_info,
            None,
            None,
            downloader,
            ytdlp_path,
            false,
            cookie_slug,
            custom_ytdlp_args,
            torrent_files,
            scheduled_at,
            stop_at,
        );
        if let Some(name) = fixed_title {
            q.fix_title(download_id, name);
        }
        if rule_max_connections.is_some() || rule_request_cap_bytes.is_some() {
            let ctrl = omniget_core::core::http_fetcher::control_for(download_id);
            if let Some(mc) = rule_max_connections {
                ctrl.max_connections
                    .store(mc.clamp(1, 32), std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(rcap) = rule_request_cap_bytes {
                ctrl.request_cap_bytes
                    .store(rcap, std::sync::atomic::Ordering::Relaxed);
            }
        }
        q.get_state()
    };
    emit_queue_state_from_state(&app, state_to_emit);

    tokio::spawn(queue::try_start_next(app.clone(), download_queue.clone()));

    tracing::debug!("[perf] download_from_url took {:?}", _timer_start.elapsed());
    Ok(DownloadStarted {
        id: download_id,
        title,
    })
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn download_with_custom_args(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    url: String,
    output_dir: String,
    custom_args: Vec<String>,
    cookie_slug: Option<String>,
) -> Result<DownloadStarted, String> {
    if url.trim().is_empty() {
        return Err("URL is required".to_string());
    }
    omniget_core::core::ytdlp::validate_custom_flags(&custom_args)?;
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    if let Err(err) = crate::core::path_limits::validate_output_dir(&output_dir) {
        return Err(format!(
            "PathTooLong|{}|{}|{}",
            err.limit, err.current, err.reserve
        ));
    }

    let mut download_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let download_queue = state.download_queue.clone();
    {
        let settings = config::load_settings(&app);
        let mut q = download_queue.lock().await;
        queue_policy_into(&mut q, &settings);
        if q.has_url(&url) {
            return Err("Download already in progress for this URL".to_string());
        }
        download_id = q.next_available_id(download_id);
    }

    let downloader: Arc<dyn crate::platforms::traits::PlatformDownloader> =
        Arc::new(omniget_core::platforms::generic_ytdlp::GenericYtdlpDownloader::new());

    let title = crate::core::flight_recorder::redact_url(&url);
    let ytdlp_path = ytdlp::find_ytdlp_cached().await;

    let state_to_emit = {
        let mut q = download_queue.lock().await;
        if q.has_url(&url) {
            return Err("Download already in progress for this URL".to_string());
        }
        q.enqueue(
            download_id,
            url,
            "generic".to_string(),
            title.clone(),
            output_dir,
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
            ytdlp_path,
            false,
            cookie_slug,
            Some(custom_args),
            None,
            None,
            None,
        );
        q.get_state()
    };
    emit_queue_state_from_state(&app, state_to_emit);

    tokio::spawn(queue::try_start_next(app.clone(), download_queue.clone()));

    Ok(DownloadStarted {
        id: download_id,
        title,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn cancel_generic_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
) -> Result<String, String> {
    let (state_to_emit, seeding_torrent_id) = {
        let mut q = state.download_queue.lock().await;
        let (cancelled, torrent_id) = q.cancel(download_id);
        if cancelled {
            (Some(q.get_state()), torrent_id)
        } else {
            (None, None)
        }
    };
    let external = state
        .download_queue
        .lock()
        .await
        .items
        .iter()
        .any(|i| i.id == download_id && i.platform == "mcp_worker");
    if let Some(tid) = seeding_torrent_id {
        let session = state.torrent_session.lock().await.clone();
        if let Some(session) = session {
            let _ = session
                .delete(librqbit::api::TorrentIdOrHash::Id(tid), false)
                .await;
        }
    }
    if let Some(s) = state_to_emit {
        if external {
            let _ = omniget_core::core::blocking::spawn_blocking(move || {
                crate::mcp::download_intents::cancel_paused(download_id)
            })
            .await;
        }
        emit_queue_state_from_state(&app, s);
        queue::try_start_next(app, state.download_queue.clone()).await;
        Ok("Download cancelled".to_string())
    } else {
        Err("No active download for this ID".to_string())
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn pause_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
) -> Result<String, String> {
    let (state_to_emit, torrent_id) = {
        let mut q = state.download_queue.lock().await;
        if q.pause(download_id) {
            let tid = q
                .items
                .iter()
                .find(|i| i.id == download_id)
                .and_then(|i| i.torrent_id);
            (Some(q.get_state()), tid)
        } else {
            (None, None)
        }
    };
    if let Some(tid) = torrent_id {
        let session = state.torrent_session.lock().await.clone();
        if let Some(session) = session {
            if let Some(handle) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                let _ = session.pause(&handle).await;
            }
        }
    }
    if let Some(s) = state_to_emit {
        emit_queue_state_from_state(&app, s);
        queue::try_start_next(app, state.download_queue.clone()).await;
        Ok("Download paused".to_string())
    } else {
        Err("Download cannot be paused".to_string())
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn resume_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
) -> Result<String, String> {
    let (state_to_emit, torrent_id) = {
        let mut q = state.download_queue.lock().await;
        if q.resume(download_id) {
            let tid = q
                .items
                .iter()
                .find(|i| i.id == download_id)
                .and_then(|i| i.torrent_id);
            (Some(q.get_state()), tid)
        } else {
            (None, None)
        }
    };
    if let Some(tid) = torrent_id {
        let session = state.torrent_session.lock().await.clone();
        if let Some(session) = session {
            if let Some(handle) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                let _ = session.unpause(&handle).await;
            }
        }
    }
    if let Some(s) = state_to_emit {
        emit_queue_state_from_state(&app, s);
        queue::try_start_next(app, state.download_queue.clone()).await;
        Ok("Download resumed".to_string())
    } else {
        Err("Download cannot be resumed".to_string())
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn retry_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
) -> Result<String, String> {
    let state_to_emit = {
        let mut q = state.download_queue.lock().await;
        let result = q.retry(download_id);
        (result, q.get_state())
    };
    match state_to_emit {
        (Ok(()), s) => {
            emit_queue_state_from_state(&app, s);
            queue::try_start_next(app, state.download_queue.clone()).await;
            Ok("Download re-queued".to_string())
        }
        (Err(e), s) => {
            if e == queue::LINK_EXPIRED_MESSAGE {
                emit_queue_state_from_state(&app, s);
            }
            Err(e)
        }
    }
}

fn is_protected_dir(path: &std::path::Path, protected: &[std::path::PathBuf]) -> bool {
    let norm = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let target = norm(path);
    protected
        .iter()
        .filter(|d| !d.as_os_str().is_empty())
        .any(|d| norm(d).starts_with(&target))
}

fn delete_downloaded_path(path: &str, protected: &[std::path::PathBuf]) {
    let p = std::path::Path::new(path);
    if !p.is_absolute() {
        return;
    }
    match p.metadata() {
        Ok(meta) if meta.is_dir() => {
            if is_protected_dir(p, protected) {
                tracing::warn!(
                    "[remove] refusing to delete output directory: {}",
                    p.display()
                );
                return;
            }
            if let Err(e) = std::fs::remove_dir_all(p) {
                tracing::warn!("[remove] failed to delete directory: {}", e);
            }
        }
        Ok(_) => {
            if let Err(e) = std::fs::remove_file(p) {
                tracing::warn!("[remove] failed to delete file: {}", e);
            }
        }
        Err(_) => {}
    }
    for suffix in [".part", ".resume.json"] {
        let sidecar = format!("{}{}", path, suffix);
        let sp = std::path::Path::new(&sidecar);
        if sp.is_file() {
            let _ = std::fs::remove_file(sp);
        }
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn remove_download(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
    delete_file: Option<bool>,
    delete_partials: Option<bool>,
) -> Result<String, String> {
    let (state_to_emit, seeding_torrent_id, file_path) = {
        let mut q = state.download_queue.lock().await;
        if delete_partials.unwrap_or(false) {
            if let Some(item) = q.items.iter().find(|i| {
                i.id == download_id && matches!(i.status, queue::QueueStatus::Error { .. })
            }) {
                let finished = item.file_path.as_deref().map(std::path::Path::new);
                ytdlp::leftovers::delete_task_leftovers(download_id, finished);
            }
        }
        let path = if delete_file.unwrap_or(false) {
            q.items.iter().find(|i| i.id == download_id).and_then(|i| {
                let base = std::path::PathBuf::from(&i.output_dir);
                let protected = vec![base.join(&i.platform), base];
                i.file_path.clone().map(|p| (p, protected))
            })
        } else {
            None
        };
        match q.remove(download_id) {
            Some(torrent_id) => (Some(q.get_state()), torrent_id, path),
            None => (None, None, None),
        }
    };
    if let Some(tid) = seeding_torrent_id {
        let session = state.torrent_session.lock().await.clone();
        if let Some(session) = session {
            let _ = session
                .delete(librqbit::api::TorrentIdOrHash::Id(tid), false)
                .await;
        }
    }
    if let Some((path, mut protected)) = file_path {
        let settings = config::load_settings(&app);
        protected.push(settings.download.default_output_dir.clone());
        delete_downloaded_path(&path, &protected);
    }
    if let Some(s) = state_to_emit {
        crate::core::download_log::clear(download_id);
        emit_queue_state_from_state(&app, s);
        queue::try_start_next(app, state.download_queue.clone()).await;
        Ok("Download removed".to_string())
    } else {
        Err("Download not found".to_string())
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn failed_download_leftovers(
    state: tauri::State<'_, AppState>,
    download_id: u64,
) -> Result<Vec<ytdlp::leftovers::LeftoverFile>, String> {
    let q = state.download_queue.lock().await;
    let Some(item) = q
        .items
        .iter()
        .find(|i| i.id == download_id && matches!(i.status, queue::QueueStatus::Error { .. }))
    else {
        return Ok(Vec::new());
    };
    let finished = item.file_path.as_deref().map(std::path::Path::new);
    Ok(ytdlp::leftovers::task_leftovers(download_id, finished))
}

#[derive(Clone, Serialize)]
pub struct ArchiveImportReport {
    pub read: usize,
    pub added: usize,
}

#[derive(Clone, Serialize)]
pub struct ArchiveExportReport {
    pub written: usize,
    pub skipped: usize,
}

const MAX_ARCHIVE_FILE_BYTES: u64 = 64 * 1024 * 1024;

#[tauri::command(root = "omniget_ipc")]
pub async fn import_ytdlp_archive(path: String) -> Result<ArchiveImportReport, String> {
    let bytes = std::fs::metadata(&path)
        .map_err(|e| format!("Read error: {}", e))?
        .len();
    if bytes > MAX_ARCHIVE_FILE_BYTES {
        return Err("ArchiveTooLarge".to_string());
    }
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Read error: {}", e))?;
    let entries = ytdlp::archive::parse_archive(&text).map_err(|e| e.to_string())?;
    let added = crate::core::queue_history::import_archive(&entries);
    Ok(ArchiveImportReport {
        read: entries.len(),
        added,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn export_ytdlp_archive(path: String) -> Result<ArchiveExportReport, String> {
    let (entries, skipped) = crate::core::queue_history::archive_export_entries();
    std::fs::write(&path, ytdlp::archive::format_archive(&entries))
        .map_err(|e| format!("Write error: {}", e))?;
    Ok(ArchiveExportReport {
        written: entries.len(),
        skipped,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub fn imported_archive_count() -> usize {
    crate::core::queue_history::imported_archive_count()
}

#[tauri::command(root = "omniget_ipc")]
pub async fn retry_download_with_command(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
    command: String,
) -> Result<String, String> {
    let argv = omniget_core::core::shell_words::split(&command)
        .map_err(|e| format!("Invalid command: {}", e))?;
    if argv.is_empty() {
        return Err("Command is empty".to_string());
    }
    let argv = omniget_core::core::ytdlp::retry_args(argv)?;
    let state_to_emit = {
        let mut q = state.download_queue.lock().await;
        if let Err(e) = q.retry_with_command(download_id, argv) {
            if e == queue::LINK_EXPIRED_MESSAGE {
                let s = q.get_state();
                drop(q);
                emit_queue_state_from_state(&app, s);
            }
            return Err(e);
        }
        q.get_state()
    };
    emit_queue_state_from_state(&app, state_to_emit);
    queue::try_start_next(app, state.download_queue.clone()).await;
    Ok("Download re-queued with custom command".to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub fn get_download_log(download_id: u64) -> Vec<String> {
    crate::core::download_log::get(download_id)
}

#[tauri::command(root = "omniget_ipc")]
pub fn get_recovery_items() -> Vec<crate::core::recovery::RecoveryItem> {
    crate::core::recovery::list()
}

#[tauri::command(root = "omniget_ipc")]
pub fn get_download_history() -> Vec<crate::core::queue_history::HistoryEntry> {
    crate::core::queue_history::list()
}

#[tauri::command(root = "omniget_ipc")]
pub fn clear_download_history() {
    crate::core::queue_history::clear_all();
}

#[tauri::command(root = "omniget_ipc")]
pub fn discard_recovery() {
    crate::core::recovery::discard_pending();
}

#[derive(Debug, Default, Clone, serde::Serialize, PartialEq, Eq)]
pub struct RecoveryOutcome {
    pub restored: u32,
    pub reconciled: u32,
    pub attention: u32,
    pub reselect: Vec<u64>,
}

impl RecoveryOutcome {
    fn require_reselection(&mut self, id: u64) {
        crate::core::recovery::remove(id);
        self.reselect.push(id);
    }

    fn count_reconciled(&mut self, outcome: Result<&str, ()>) {
        match outcome {
            Ok("completed") => self.reconciled += 1,
            Ok("already_terminal") => {}
            Ok(_) => {
                self.reconciled += 1;
                self.attention += 1;
            }
            Err(()) => self.attention += 1,
        }
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn restore_recovery(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<RecoveryOutcome, String> {
    let items = crate::core::recovery::list();
    let instagram_accounts = if items.iter().any(|item| item.instagram_account.is_some()) {
        tokio::task::spawn_blocking(crate::core::recovery::SavedInstagramAccount::accounts)
            .await
            .map_err(|_| "Could not load saved accounts".to_string())?
    } else {
        Vec::new()
    };
    let mut outcome = RecoveryOutcome::default();
    for item in items {
        if item.platform == "mcp_worker" {
            continue;
        }
        if crate::core::recovery::is_expired(&item)
            && (item.playlist.is_some()
                || item.torrent_files.is_some()
                || item.instagram_account.is_some())
        {
            outcome.require_reselection(item.id);
            continue;
        }
        if crate::core::recovery::is_expired(&item) {
            let snapshot = {
                let mut q = state.download_queue.lock().await;
                q.push_expired_link(&item);
                q.get_state()
            };
            emit_queue_state_from_state(&app, snapshot);
            outcome.attention += 1;
            continue;
        }
        if item.stop_at_ms.is_some_and(|stop| stop <= queue::now_ms())
            || (item.playlist.is_none()
                && item.platform == "youtube"
                && omniget_core::platforms::youtube::YouTubeDownloader::is_playlist_url(&item.url))
        {
            outcome.require_reselection(item.id);
            continue;
        }
        let cookie_slug = if let Some(saved) = item.instagram_account {
            let Some(slug) = saved.resolve(&instagram_accounts) else {
                outcome.require_reselection(item.id);
                continue;
            };
            Some(slug)
        } else {
            None
        };
        let recovered_id = item.id;
        match download_from_url_with_args(
            app.clone(),
            state.clone(),
            item.url,
            item.output_dir,
            item.download_mode,
            item.quality,
            item.format_id,
            item.referer,
            cookie_slug,
            item.time_range,
            item.playlist.map(PlaylistSelection::Restored),
            item.torrent_files,
            item.scheduled_at_ms,
            item.stop_at_ms,
            None,
            None,
            None,
            item.fixed_title,
        )
        .await
        {
            Ok(started) => {
                if started.id != recovered_id {
                    queue::retire_recovered_item(recovered_id);
                }
                outcome.restored += 1;
            }
            Err(e) if matches!(e.as_str(), RESELECT_PLAYLIST | RESCHEDULE_DOWNLOAD) => {
                outcome.require_reselection(recovered_id);
            }
            Err(e) => {
                tracing::warn!("[recovery] restore failed: {}", e);
                outcome.attention += 1;
            }
        }
    }
    for intent in crate::mcp::download_intents::all()? {
        match intent.stage.as_str() {
            "prepared" | "admitting" | "enqueued" => {
                match crate::mcp::downloads::restore_intent(&app, intent).await {
                    Ok(value) if value["outcome"] == "queued" => outcome.restored += 1,
                    Ok(_) => {}
                    Err(e) => tracing::warn!("[recovery] external intent retained: {}", e),
                }
            }
            "executing" | "unknown" => {
                let id = intent.job_id;
                if state
                    .download_queue
                    .lock()
                    .await
                    .items
                    .iter()
                    .any(|i| i.id == id)
                {
                    continue;
                }
                match omniget_core::core::blocking::spawn_blocking(move || {
                    crate::mcp::download_intents::reconcile(None, id)
                })
                .await
                {
                    Ok(Ok((verdict, _))) => {
                        crate::core::recovery::remove(id);
                        tracing::info!(
                            "[recovery] external download {} reconciled: {}",
                            id,
                            verdict
                        );
                        crate::mcp::downloads::settle_reconciled(&app, id).await;
                        outcome.count_reconciled(Ok(&verdict));
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("[recovery] external download {} not reconciled: {}", id, e);
                        outcome.count_reconciled(Err(()));
                    }
                    Err(_) => {
                        tracing::warn!("[recovery] external download {} not reconciled", id);
                        outcome.count_reconciled(Err(()));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(outcome)
}

#[tauri::command(root = "omniget_ipc")]
pub fn parse_batch_file(path: String) -> Result<Vec<String>, String> {
    let content = std::fs::read_to_string(&path).map_err(|e| format!("Read error: {}", e))?;
    let mut urls = Vec::new();
    for raw in content.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let candidate = line.split('|').next().unwrap_or(line).trim();
        if candidate.starts_with("http://")
            || candidate.starts_with("https://")
            || candidate.starts_with("magnet:")
            || candidate.starts_with("p2p:")
        {
            urls.push(candidate.to_string());
        }
    }
    Ok(urls)
}

fn queue_policy_into(q: &mut queue::DownloadQueue, settings: &AppSettings) {
    q.max_concurrent = settings.advanced.max_concurrent_downloads.max(1);
    q.stagger_delay_ms = settings.advanced.stagger_delay_ms;
    q.default_max_retries = settings.advanced.max_retries;
}

pub fn apply_queue_policy(app: &tauri::AppHandle, settings: &AppSettings) {
    use tauri::Manager;
    let queue = app.state::<AppState>().download_queue.clone();
    let active = tauri::async_runtime::block_on(async {
        let mut q = queue.lock().await;
        queue_policy_into(&mut q, settings);
        q.active_count()
    });
    if !settings.advanced.prevent_sleep {
        crate::core::awake::sync(false);
    } else if active > 0 {
        crate::core::awake::sync(true);
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn update_max_concurrent(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    max: u32,
) -> Result<String, String> {
    if !(1..=10).contains(&max) {
        return Err("Value must be between 1 and 10".to_string());
    }
    let state_to_emit = {
        let mut q = state.download_queue.lock().await;
        q.max_concurrent = max;
        q.get_state()
    };
    emit_queue_state_from_state(&app, state_to_emit);
    queue::try_start_next(app, state.download_queue.clone()).await;
    Ok(format!("Max concurrent set to {}", max))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn pause_all_downloads(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<u32, String> {
    let (state_to_emit, count, paused_torrents) = {
        let mut q = state.download_queue.lock().await;
        let paused = q.pause_all();
        let n = paused.len() as u32;
        let torrents: Vec<usize> = paused.iter().filter_map(|(_, tid)| *tid).collect();
        (q.get_state(), n, torrents)
    };
    let session = state.torrent_session.lock().await.clone();
    if let Some(session) = session {
        for tid in paused_torrents {
            if let Some(handle) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                let _ = session.pause(&handle).await;
            }
        }
    }
    emit_queue_state_from_state(&app, state_to_emit);
    Ok(count)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn resume_all_downloads(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<u32, String> {
    let (state_to_emit, count, resumed_torrents) = {
        let mut q = state.download_queue.lock().await;
        let resumed = q.resume_all();
        let n = resumed.len() as u32;
        let torrents: Vec<usize> = resumed.iter().filter_map(|(_, tid)| *tid).collect();
        (q.get_state(), n, torrents)
    };
    let session = state.torrent_session.lock().await.clone();
    if let Some(session) = session {
        for tid in resumed_torrents {
            if let Some(handle) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                let _ = session.unpause(&handle).await;
            }
        }
    }
    emit_queue_state_from_state(&app, state_to_emit);
    queue::try_start_next(app, state.download_queue.clone()).await;
    Ok(count)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn reorder_queue(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    ids: Vec<u64>,
) -> Result<bool, String> {
    let (changed, state_to_emit) = {
        let mut q = state.download_queue.lock().await;
        let ok = q.reorder(ids);
        (ok, q.get_state())
    };
    if changed {
        emit_queue_state_from_state(&app, state_to_emit);
    }
    Ok(changed)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn clear_finished_downloads(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let (removed_ids, state_to_emit) = {
        let mut q = state.download_queue.lock().await;
        let removed = q.clear_finished();
        (removed, q.get_state())
    };
    for id in removed_ids {
        crate::core::download_log::clear(id);
    }
    emit_queue_state_from_state(&app, state_to_emit);
    Ok("Finished downloads cleared".to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn clear_all_downloads(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<u32, String> {
    let (removed_ids, torrent_ids, state_to_emit) = {
        let mut q = state.download_queue.lock().await;
        let (removed, torrents) = q.clear_all();
        (removed, torrents, q.get_state())
    };
    if !torrent_ids.is_empty() {
        if let Some(session) = state.torrent_session.lock().await.as_ref() {
            for tid in torrent_ids {
                let _ = session
                    .delete(librqbit::api::TorrentIdOrHash::Id(tid), false)
                    .await;
            }
        }
    }
    let count = removed_ids.len() as u32;
    for id in removed_ids {
        crate::core::download_log::clear(id);
    }
    emit_queue_state_from_state(&app, state_to_emit);
    Ok(count)
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn reveal_file(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .raw_arg(format!("/select,\"{}\"", path))
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "linux")]
    {
        use std::path::{Path, PathBuf};
        use std::process::Stdio;

        let file_path = Path::new(&path);
        let abs_path: PathBuf = if file_path.is_absolute() {
            file_path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(file_path))
                .unwrap_or_else(|_| file_path.to_path_buf())
        };

        let dir_path = abs_path.parent().unwrap_or(&abs_path);
        let item_uri = url::Url::from_file_path(&abs_path)
            .or_else(|_| url::Url::from_file_path(file_path))
            .map(|u| u.to_string())
            .unwrap_or_else(|_| format!("file://{}", abs_path.display()));
        let dir_uri = url::Url::from_directory_path(dir_path)
            .map(|u| u.to_string())
            .unwrap_or_else(|_| format!("file://{}", dir_path.display()));

        let gdbus_show_items_arg = format!(
            "[\"{}\"]",
            item_uri.replace('\\', "\\\\").replace('"', "\\\"")
        );
        let show_items_with_gdbus = tokio::process::Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowItems",
                &gdbus_show_items_arg,
                "",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);

        let show_items_ok = if show_items_with_gdbus {
            true
        } else {
            let dbus_send_array_arg = format!("array:string:{}", item_uri);
            tokio::process::Command::new("dbus-send")
                .args([
                    "--session",
                    "--dest=org.freedesktop.FileManager1",
                    "--type=method_call",
                    "/org/freedesktop/FileManager1",
                    "org.freedesktop.FileManager1.ShowItems",
                    &dbus_send_array_arg,
                    "string:",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await
                .map(|s| s.success())
                .unwrap_or(false)
        };

        if !show_items_ok {
            let portal_ok = tokio::process::Command::new("gdbus")
                .args([
                    "call",
                    "--session",
                    "--dest",
                    "org.freedesktop.portal.Desktop",
                    "--object-path",
                    "/org/freedesktop/portal/desktop",
                    "--method",
                    "org.freedesktop.portal.OpenURI.OpenDirectory",
                    "",
                    &dir_uri,
                    "{}",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await
                .map(|s| s.success())
                .unwrap_or(false);

            if !portal_ok {
                std::process::Command::new("xdg-open")
                    .arg(dir_path)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
        }
    }

    Ok(())
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn open_path_default(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        tokio::task::spawn_blocking(move || {
            omniget_core::core::process::open_with_default_app(std::path::Path::new(&path))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn get_download_source_url(app: tauri::AppHandle, id: u64) -> Result<String, String> {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let queue = state.download_queue.lock().await;
    let item = queue.get_state().into_iter().find(|i| i.id == id);
    let item = item.ok_or_else(|| crate::core::queue::LINK_EXPIRED_MESSAGE.to_string())?;
    crate::core::queue::openable_source_url(&item.url)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn get_download_queue(app: tauri::AppHandle) -> Vec<crate::core::queue::QueueItemInfo> {
    use tauri::Manager;
    let state = app.state::<crate::AppState>();
    let queue = state.download_queue.lock().await;
    crate::core::queue::redacted_for_display(queue.get_state())
}

#[tauri::command(root = "omniget_ipc")]
pub fn expand_url_pattern(
    pattern: String,
    max_urls: Option<usize>,
) -> Result<omniget_core::core::url_template::TemplateExpansion, String> {
    let limit = max_urls
        .unwrap_or(omniget_core::core::url_template::DEFAULT_MAX_EXPANDED_URLS)
        .clamp(1, 2000);
    omniget_core::core::url_template::expand_url_template(&pattern, limit)
        .map_err(|e| e.to_string())
}

fn build_optional_headers(
    headers: Option<std::collections::HashMap<String, String>>,
) -> Option<reqwest::header::HeaderMap> {
    let map = headers?;
    let mut out = reqwest::header::HeaderMap::new();
    for (k, v) in map {
        if let (Ok(name), Ok(val)) = (
            reqwest::header::HeaderName::from_bytes(k.as_bytes()),
            reqwest::header::HeaderValue::from_str(&v),
        ) {
            out.insert(name, val);
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn remote_zip_inspect(
    app: tauri::AppHandle,
    url: String,
    headers: Option<std::collections::HashMap<String, String>>,
) -> Result<omniget_core::core::remote_zip::RemoteZipManifest, String> {
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let settings = config::load_settings(&app);
    crate::core::http_client::init_proxy(settings.proxy.clone());
    let client = crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
        .build()
        .map_err(|e| e.to_string())?;
    let hdrs = build_optional_headers(headers);
    omniget_core::core::remote_zip::inspect_remote_zip(&client, &url, hdrs.as_ref())
        .await
        .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn remote_zip_extract(
    app: tauri::AppHandle,
    url: String,
    indices: Vec<usize>,
    output_dir: String,
    headers: Option<std::collections::HashMap<String, String>>,
) -> Result<omniget_core::core::remote_zip::RemoteZipExtractResult, String> {
    use tauri::Emitter;
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    if let Err(err) = crate::core::path_limits::validate_output_dir(&output_dir) {
        return Err(format!(
            "PathTooLong|{}|{}|{}",
            err.limit, err.current, err.reserve
        ));
    }
    let settings = config::load_settings(&app);
    crate::core::http_client::init_proxy(settings.proxy.clone());
    let client = crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
        .build()
        .map_err(|e| e.to_string())?;
    let hdrs = build_optional_headers(headers);
    let manifest = omniget_core::core::remote_zip::inspect_remote_zip(&client, &url, hdrs.as_ref())
        .await
        .map_err(|e| e.to_string())?;
    let emit_app = app.clone();
    omniget_core::core::remote_zip::extract_remote_zip_entries(
        &client,
        &manifest,
        &indices,
        std::path::Path::new(&output_dir),
        hdrs.as_ref(),
        None,
        move |fetched, total| {
            let _ = emit_app.emit(
                "remote-zip-progress",
                serde_json::json!({ "fetched": fetched, "total": total }),
            );
        },
    )
    .await
    .map_err(|e| e.to_string())
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn remote_clip_probe(
    app: tauri::AppHandle,
    url: String,
) -> Result<omniget_core::core::remote_clip::RemoteClipProbe, String> {
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    let settings = config::load_settings(&app);
    crate::core::http_client::init_proxy(settings.proxy.clone());
    let client = crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
        .build()
        .map_err(|e| e.to_string())?;
    omniget_core::core::remote_clip::probe_remote_container(&client, &url, None)
        .await
        .map_err(|e| e.to_string())
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteClipDownloadResult {
    pub file_path: String,
    pub bytes_written: u64,
    pub total_bytes: u64,
    pub seg_start_time: f64,
    pub seg_duration: f64,
}

#[cfg(not(target_os = "android"))]
#[tauri::command(root = "omniget_ipc")]
pub async fn remote_clip_download(
    app: tauri::AppHandle,
    url: String,
    start_sec: f64,
    end_sec: f64,
    output_dir: String,
) -> Result<RemoteClipDownloadResult, String> {
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    if let Err(err) = crate::core::path_limits::validate_output_dir(&output_dir) {
        return Err(format!(
            "PathTooLong|{}|{}|{}",
            err.limit, err.current, err.reserve
        ));
    }
    let settings = config::load_settings(&app);
    crate::core::http_client::init_proxy(settings.proxy.clone());
    let client = crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
        .build()
        .map_err(|e| e.to_string())?;
    let probe = omniget_core::core::remote_clip::probe_remote_container(&client, &url, None)
        .await
        .map_err(|e| e.to_string())?;
    let (plan, seg) = omniget_core::core::remote_clip::plan_remote_clip(&probe, start_sec, end_sec)
        .map_err(|e| e.to_string())?;
    let ext = match plan.format {
        omniget_core::core::remote_clip::ContainerFormat::Webm => "webm",
        _ => "mp4",
    };
    let stem = url::Url::parse(&url)
        .ok()
        .and_then(|u| u.path().rsplit('/').next().map(str::to_string))
        .and_then(|s| s.rsplit_once('.').map(|(a, _)| a.to_string()))
        .map(|s| sanitize_filename::sanitize(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "clip".to_string());
    let wanted = std::path::PathBuf::from(&output_dir).join(format!(
        "{}_{:.0}s-{:.0}s.{}",
        stem, start_sec, end_sec, ext
    ));
    let dest = match omniget_core::core::conflict::resolve_output_path(
        wanted,
        omniget_core::core::conflict::ConflictPolicy::KeepBoth,
    ) {
        omniget_core::core::conflict::ConflictResolution::UsePath(p)
        | omniget_core::core::conflict::ConflictResolution::SkipExisting(p) => p,
    };
    let bytes = omniget_core::core::remote_clip::download_remote_clip_bytes(
        &client, &url, None, &seg, &dest, None,
    )
    .await
    .map_err(|e| e.to_string())?;
    Ok(RemoteClipDownloadResult {
        file_path: dest.to_string_lossy().into_owned(),
        bytes_written: bytes,
        total_bytes: plan.total_bytes,
        seg_start_time: plan.seg_start_time,
        seg_duration: plan.seg_duration,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn compute_download_checksum(
    app: tauri::AppHandle,
    path: String,
    algorithm: Option<String>,
    expected: Option<String>,
) -> Result<omniget_core::core::checksum::ChecksumResult, String> {
    use std::str::FromStr;
    use tauri::Emitter;

    let pb = std::path::PathBuf::from(&path);
    if !pb.is_file() {
        return Err("File not found".to_string());
    }
    let alg_hint = match algorithm
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(a) => Some(
            omniget_core::core::checksum::ChecksumAlgorithm::from_str(a)
                .map_err(|e| e.to_string())?,
        ),
        None => None,
    };
    let emit_app = app.clone();
    let emit_path = path.clone();
    let last_pct = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(u64::MAX));
    let on_progress = move |done: u64, total: u64| {
        let pct = if total > 0 {
            ((done as f64 / total as f64) * 100.0) as u64
        } else {
            100
        };
        if last_pct.swap(pct, std::sync::atomic::Ordering::Relaxed) != pct {
            let _ = emit_app.emit(
                "checksum-progress",
                serde_json::json!({
                    "path": emit_path,
                    "processed": done,
                    "total": total,
                    "percent": pct,
                }),
            );
        }
    };
    match expected.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(exp) => {
            omniget_core::core::checksum::verify_file_checksum(pb, exp, alg_hint, None, on_progress)
                .await
                .map_err(|e| e.to_string())
        }
        None => {
            let alg = alg_hint.unwrap_or(omniget_core::core::checksum::ChecksumAlgorithm::Sha256);
            omniget_core::core::checksum::compute_file_checksum(pb, alg, None, on_progress)
                .await
                .map_err(|e| e.to_string())
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditDownloadResult {
    pub relinked_partial: bool,
    pub requeued: bool,
}

fn parse_proxy_url(raw: &str) -> Result<omniget_core::models::settings::ProxySettings, String> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("direct") {
        return Ok(omniget_core::models::settings::ProxySettings {
            enabled: false,
            bypass_system_proxy: true,
            ..Default::default()
        });
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| "Invalid proxy URL".to_string())?;
    let proxy_type = match parsed.scheme() {
        "http" | "https" | "socks5" | "socks5h" => parsed.scheme().to_string(),
        other => return Err(format!("Unsupported proxy scheme: {other}")),
    };
    let host = parsed
        .host_str()
        .filter(|h| !h.is_empty())
        .ok_or_else(|| "Proxy URL has no host".to_string())?
        .to_string();
    let default_port = match proxy_type.as_str() {
        "socks5" | "socks5h" => 1080,
        "https" => 443,
        _ => 8080,
    };
    let port = parsed.port().unwrap_or(default_port);
    let username = urlencoding::decode(parsed.username())
        .map(|c| c.into_owned())
        .unwrap_or_else(|_| parsed.username().to_string());
    let password = parsed
        .password()
        .map(|p| {
            urlencoding::decode(p)
                .map(|c| c.into_owned())
                .unwrap_or_else(|_| p.to_string())
        })
        .unwrap_or_default();
    Ok(omniget_core::models::settings::ProxySettings {
        enabled: true,
        proxy_type,
        host,
        port,
        username,
        password,
        bypass_system_proxy: false,
    })
}

const PARTIAL_SUFFIXES: [&str; 3] = [".part", ".part.resume.json", ".part.etag"];

fn with_suffix(base: &std::path::Path, suffix: &str) -> std::path::PathBuf {
    std::path::PathBuf::from(format!("{}{}", base.display(), suffix))
}

fn copy_then_remove(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    if let Err(e) = std::fs::copy(src, dst) {
        let _ = std::fs::remove_file(dst);
        return Err(e);
    }
    let _ = std::fs::remove_file(src);
    Ok(())
}

fn move_file(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()> {
    if std::fs::rename(src, dst).is_ok() {
        return Ok(());
    }
    copy_then_remove(src, dst)
}

fn move_partial_files(
    src_base: &std::path::Path,
    dst_base: &std::path::Path,
) -> Result<(), String> {
    if let Some(dir) = dst_base.parent() {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not create the destination folder: {e}"))?;
    }
    let mut moved: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    for suffix in PARTIAL_SUFFIXES {
        let src = with_suffix(src_base, suffix);
        if !src.exists() {
            continue;
        }
        let dst = with_suffix(dst_base, suffix);
        if let Err(e) = move_file(&src, &dst) {
            for (from, to) in moved.iter().rev() {
                let _ = move_file(to, from);
            }
            return Err(format!("Could not move the partial download: {e}"));
        }
        moved.push((src, dst));
    }
    Ok(())
}

#[cfg(not(target_os = "android"))]
#[allow(clippy::too_many_arguments)]
#[tauri::command(root = "omniget_ipc")]
pub async fn edit_download_task(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    download_id: u64,
    url: Option<String>,
    output_dir: Option<String>,
    filename: Option<String>,
    headers: Option<std::collections::HashMap<String, String>>,
    user_agent: Option<String>,
    referer: Option<String>,
    proxy: Option<String>,
    requeue: Option<bool>,
) -> Result<EditDownloadResult, String> {
    let was_active = {
        let q = state.download_queue.lock().await;
        let item = q
            .items
            .iter()
            .find(|i| i.id == download_id)
            .ok_or_else(|| "Download not found".to_string())?;
        if item.platform == "mcp_worker" {
            return Err("External MCP downloads cannot be edited in place".to_string());
        }
        item.status == queue::QueueStatus::Active
    };
    if was_active {
        let _ = pause_download(app.clone(), state.clone(), download_id).await;
    }

    let (old_url, old_dir, old_title, old_file_path) = {
        let q = state.download_queue.lock().await;
        let item = q
            .items
            .iter()
            .find(|i| i.id == download_id)
            .ok_or_else(|| "Download not found".to_string())?;
        (
            item.url.clone(),
            item.output_dir.clone(),
            item.title.clone(),
            item.file_path.clone(),
        )
    };

    let new_url = match url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(raw) => {
            let norm = crate::core::url_resolver::normalize_input_url(raw);
            omniget_core::core::platform_optout::ensure_allowed(&norm)?;
            Some(norm)
        }
        None => None,
    };

    if let Some(ref dir) = output_dir {
        if !dir.trim().is_empty() {
            if let Err(err) = crate::core::path_limits::validate_output_dir(dir) {
                return Err(format!(
                    "PathTooLong|{}|{}|{}",
                    err.limit, err.current, err.reserve
                ));
            }
        }
    }

    let mut relinked_partial = false;
    let candidate_base = old_file_path
        .as_deref()
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(&old_dir).join(&old_title));
    let part_path = std::path::PathBuf::from(format!("{}.part", candidate_base.display()));

    if let Some(ref next_url) = new_url {
        if *next_url != old_url && part_path.exists() {
            let client = crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
                .build()
                .map_err(|e| e.to_string())?;
            let hdrs = build_optional_headers(headers.clone());
            if let Ok(probe) = omniget_core::core::http_fetcher::probe_remote(
                &client,
                next_url,
                hdrs.as_ref(),
                std::time::Duration::from_secs(12),
            )
            .await
            {
                if probe.accept_ranges {
                    if let Some(total) = probe.content_length {
                        if omniget_core::core::http_fetcher::relink_resume_sidecar(
                            &part_path, next_url, total,
                        )
                        .is_ok()
                        {
                            relinked_partial = true;
                        }
                    }
                }
            }
        }
    }

    let next_dir = output_dir
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let next_name = filename
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sanitize_filename::sanitize)
        .filter(|s| !s.is_empty());

    let mut moved_base = None;
    if (next_dir.is_some() || next_name.is_some()) && part_path.exists() {
        let dst_dir = next_dir.as_deref().unwrap_or(&old_dir);
        let dst_name = next_name
            .as_deref()
            .or_else(|| candidate_base.file_name().and_then(|n| n.to_str()))
            .unwrap_or(&old_title);
        let dst_base = std::path::PathBuf::from(dst_dir).join(dst_name);
        if dst_base != candidate_base {
            move_partial_files(&candidate_base, &dst_base)?;
            moved_base = Some(dst_base);
        }
    }

    let new_resolved = match new_url.as_deref() {
        Some(u) if u != old_url => {
            crate::core::url_resolver::resolve_downloader(&state.registry, u).await
        }
        _ => None,
    };

    if let Some(raw_proxy) = proxy.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let parsed_proxy = parse_proxy_url(raw_proxy)?;
        let next = parsed_proxy.clone();
        let _ = config::update_settings(&app, move |s| {
            s.proxy = next;
        });
        crate::core::http_client::init_proxy(parsed_proxy);
    }

    let want_requeue = requeue.unwrap_or(was_active);
    let snapshot = {
        let mut q = state.download_queue.lock().await;
        let item = q
            .items
            .iter_mut()
            .find(|i| i.id == download_id)
            .ok_or_else(|| "Download not found".to_string())?;
        if let Some(u) = new_url {
            if u != item.url
                && item.instagram_account.is_some()
                && new_resolved
                    .as_ref()
                    .is_none_or(|r| r.downloader.name() != "instagram")
            {
                item.cookie_slug = None;
                item.instagram_account = None;
            }
            item.url = u;
            item.media_info = None;
        }
        if let Some(resolved) = new_resolved {
            item.downloader = resolved.downloader;
            item.platform = resolved.platform_name;
        }
        if let Some(dir) = next_dir {
            item.output_dir = dir;
        }
        if let Some(name) = next_name {
            if let Some(info) = item.media_info.as_mut() {
                info.title = name.clone();
            }
            item.title = name;
        }
        if let (Some(base), true) = (moved_base, item.file_path.is_some()) {
            item.file_path = Some(base.to_string_lossy().into_owned());
        }
        if let Some(hdrs) = headers {
            item.extra_headers = if hdrs.is_empty() { None } else { Some(hdrs) };
        }
        if let Some(ua) = user_agent {
            item.user_agent = (!ua.trim().is_empty()).then_some(ua);
        }
        if let Some(r) = referer {
            item.referer = (!r.trim().is_empty()).then_some(r);
        }
        if want_requeue
            && matches!(
                item.status,
                queue::QueueStatus::Paused | queue::QueueStatus::Error { .. }
            )
        {
            item.status = queue::QueueStatus::Queued;
            item.cancel_token = tokio_util::sync::CancellationToken::new();
            item.pause_flag
                .store(false, std::sync::atomic::Ordering::SeqCst);
            item.phase = None;
            item.retry_count = 0;
        }
        q.get_state()
    };
    emit_queue_state_from_state(&app, snapshot);
    if want_requeue {
        queue::try_start_next(app, state.download_queue.clone()).await;
    }

    Ok(EditDownloadResult {
        relinked_partial,
        requeued: want_requeue,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn download_set_speed_limit(id: u64, bytes_per_sec: Option<u64>) -> Result<(), String> {
    omniget_core::core::http_fetcher::set_download_speed_limit(id, bytes_per_sec);
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn download_set_sequential(id: u64, sequential: bool) -> Result<(), String> {
    omniget_core::core::http_fetcher::set_download_sequential(id, sequential);
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn download_keep_stream(id: u64) -> Result<(), String> {
    omniget_core::core::http_fetcher::request_keep_stream(id);
    Ok(())
}

#[cfg(test)]
mod course_guard_tests {
    use super::*;

    #[tokio::test]
    async fn detect_platform_identifies_course_urls_and_exempts_direct_media() {
        let info = detect_platform("https://www.udemy.com/course/rust-programming/".into())
            .await
            .unwrap();
        assert_eq!(info.platform, "course:udemy");
        assert!(info.supported);
        assert_eq!(info.content_id.as_deref(), Some("udemy"));
        assert_eq!(info.content_type.as_deref(), Some("course"));

        let direct = detect_platform("https://cdn.hotmart.com/files/slides.pdf".into())
            .await
            .unwrap();
        assert_eq!(direct.platform, "direct_file");
    }
}

#[cfg(test)]
mod move_partial_tests {
    use super::*;

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("omniget-move-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn partial_files_follow_the_new_name() {
        let root = scratch("rename");
        let old = root.join("old.zip");
        std::fs::write(with_suffix(&old, ".part"), b"bytes").unwrap();
        std::fs::write(with_suffix(&old, ".part.resume.json"), b"{}").unwrap();

        let new = root.join("sub").join("new.zip");
        move_partial_files(&old, &new).unwrap();

        assert_eq!(std::fs::read(with_suffix(&new, ".part")).unwrap(), b"bytes");
        assert!(with_suffix(&new, ".part.resume.json").exists());
        assert!(!with_suffix(&old, ".part").exists());
        assert!(!with_suffix(&old, ".part.resume.json").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn failed_move_reports_the_error_and_keeps_the_partial() {
        let root = scratch("blocked");
        let old = root.join("old.zip");
        std::fs::write(with_suffix(&old, ".part"), b"bytes").unwrap();
        std::fs::write(root.join("not-a-folder"), b"x").unwrap();

        let err = move_partial_files(&old, &root.join("not-a-folder").join("new.zip"));

        assert!(err.is_err());
        assert_eq!(std::fs::read(with_suffix(&old, ".part")).unwrap(), b"bytes");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_later_failure_moves_the_earlier_files_back() {
        let root = scratch("rollback");
        let old = root.join("old.zip");
        std::fs::write(with_suffix(&old, ".part"), b"bytes").unwrap();
        std::fs::write(with_suffix(&old, ".part.resume.json"), b"{}").unwrap();
        let new = root.join("new.zip");
        std::fs::create_dir_all(with_suffix(&new, ".part.resume.json").join("in-the-way")).unwrap();

        assert!(move_partial_files(&old, &new).is_err());

        assert!(with_suffix(&old, ".part").exists());
        assert!(with_suffix(&old, ".part.resume.json").exists());
        assert!(!with_suffix(&new, ".part").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn copy_fallback_moves_a_file_and_removes_the_source() {
        let root = scratch("copy");
        let src = root.join("a.part");
        let dst = root.join("b.part");
        std::fs::write(&src, b"bytes").unwrap();

        copy_then_remove(&src, &dst).unwrap();

        assert_eq!(std::fs::read(&dst).unwrap(), b"bytes");
        assert!(!src.exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(test)]
mod delete_guard_tests {
    use super::*;

    #[test]
    fn delete_refuses_output_dir_and_ancestors() {
        let root = std::env::temp_dir().join(format!("omniget-del-{}", std::process::id()));
        let platform = root.join("instagram");
        std::fs::create_dir_all(&platform).unwrap();
        std::fs::write(platform.join("a.jpg"), b"x").unwrap();
        let protected = vec![platform.clone(), root.clone()];

        delete_downloaded_path(root.to_str().unwrap(), &protected);
        delete_downloaded_path(platform.to_str().unwrap(), &protected);
        assert!(platform.join("a.jpg").exists());

        let own = root.join("my-torrent");
        std::fs::create_dir_all(&own).unwrap();
        delete_downloaded_path(own.to_str().unwrap(), &protected);
        assert!(!own.exists());

        std::fs::remove_dir_all(&root).unwrap();
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod playlist_selection_tests {
    use super::*;
    use crate::models::media::{MediaInfo, VideoQuality};

    fn list(count: u32) -> MediaInfo {
        MediaInfo {
            title: "List".into(),
            author: "List".into(),
            platform: "youtube".into(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: (1..=count)
                .map(|n| VideoQuality {
                    label: format!("{n}. item"),
                    width: 0,
                    height: 0,
                    url: format!("u{n}"),
                    format: "ytdlp_playlist".into(),
                })
                .collect(),
            media_type: MediaType::Playlist,
            file_size_bytes: None,
        }
    }

    #[test]
    fn selected_items_stay_in_list_order_whatever_order_they_were_ticked() {
        let picked = only_selected_items(list(5), &[4, 2, 4]).unwrap();
        let urls: Vec<&str> = picked
            .available_qualities
            .iter()
            .map(|q| q.url.as_str())
            .collect();
        assert_eq!(urls, vec!["u2", "u4"]);
    }

    #[test]
    fn restored_selection_checks_the_original_entries_without_saving_urls() {
        let picked = only_selected_items(list(5), &[4, 2, 4]).unwrap();
        let saved = SavedPlaylist::from_info(&picked).unwrap();
        assert_eq!(saved.positions, vec![2, 4]);
        let encoded = serde_json::to_string(&saved).unwrap();
        assert!(!encoded.contains("u2") && !encoded.contains("u4"));
        let restored = PlaylistSelection::Restored(serde_json::from_str(&encoded).unwrap());
        let mut extended = list(6);
        extended.available_qualities[1].label = "2. renamed".into();
        let selected = restored.apply(extended).unwrap();
        assert_eq!(selected.available_qualities.len(), 2);
        assert_eq!(selected.available_qualities[0].url, "u2");
        assert_eq!(selected.available_qualities[1].url, "u4");
        let mut changed = list(5);
        changed.available_qualities[3].url = "replacement".into();
        assert!(restored.apply(changed).is_err());
        let mut reordered = list(5);
        reordered.available_qualities.swap(1, 3);
        assert!(restored.apply(reordered).is_err());
        assert!(restored.apply(list(3)).is_err());
    }

    #[tokio::test]
    async fn restored_bilibili_selection_refreshes_an_empty_or_stale_cache() {
        let mut playlist = list(5);
        playlist.platform = "bilibili".into();
        for entry in &mut playlist.available_qualities {
            entry.format = "mp4".into();
        }
        let picked = only_selected_items(playlist.clone(), &[2, 4]).unwrap();
        let restore = || PlaylistSelection::Restored(SavedPlaylist::from_info(&picked).unwrap());
        let resumed = restore()
            .resolve(None, async { Ok(playlist.clone()) })
            .await
            .unwrap();
        assert_eq!(resumed.available_qualities.len(), 2);
        assert_eq!(resumed.available_qualities[0].url, "u2");
        assert_eq!(resumed.available_qualities[1].url, "u4");
        let mut changed = playlist.clone();
        changed.available_qualities[1].url = "replacement".into();
        assert!(restore()
            .resolve(Some(playlist.clone()), async { Ok(changed) })
            .await
            .is_err());
        assert_eq!(
            restore()
                .resolve(Some(playlist.clone()), async { Err("offline".into()) })
                .await
                .unwrap_err(),
            "offline"
        );
        playlist.media_type = MediaType::Video;
        assert!(restore()
            .resolve(None, async { Ok(playlist) })
            .await
            .is_err());
    }

    #[test]
    fn invalid_or_stale_selection_never_downloads_unselected_items() {
        for selected in [&[][..], &[0], &[9], &[1, 9]] {
            assert!(only_selected_items(list(3), selected).is_err());
        }
    }

    #[test]
    fn a_playlist_marks_what_the_imported_archive_already_has() {
        let entry = |index: u32, url: &str| PlaylistEntryInfo {
            index,
            title: index.to_string(),
            url: url.to_string(),
            archived: false,
        };
        let mut entries = vec![
            entry(1, "https://www.youtube.com/watch?v=aaaaaaaaaaa"),
            entry(2, "https://youtu.be/bbbbbbbbbbb"),
            entry(3, "https://www.youtube.com/watch?v=ccccccccccc"),
        ];
        let imported = ytdlp::archive::parse_archive("youtube aaaaaaaaaaa\nyoutube bbbbbbbbbbb\n")
            .unwrap()
            .into_iter()
            .collect();
        mark_archived(&mut entries, &imported);
        let marked: Vec<bool> = entries.iter().map(|e| e.archived).collect();
        assert_eq!(marked, [true, true, false]);
    }

    #[test]
    fn large_playlist_keeps_all_requested_items() {
        let selected: Vec<_> = (1..=60).filter(|&n| n != 15).collect();
        let picked = only_selected_items(list(60), &selected).unwrap();
        assert_eq!(picked.available_qualities.len(), 59);
        assert_eq!(picked.available_qualities[14].url, "u16");
        assert_eq!(picked.available_qualities[58].url, "u60");
    }

    #[test]
    fn parse_proxy_url_handles_http_socks_and_direct() {
        let http = parse_proxy_url("http://user:p%40ss@127.0.0.1:7890").unwrap();
        assert!(http.enabled);
        assert_eq!(http.proxy_type, "http");
        assert_eq!(http.host, "127.0.0.1");
        assert_eq!(http.port, 7890);
        assert_eq!(http.username, "user");
        assert_eq!(http.password, "p@ss");

        let socks = parse_proxy_url("socks5://proxy.local").unwrap();
        assert!(socks.enabled);
        assert_eq!(socks.proxy_type, "socks5");
        assert_eq!(socks.port, 1080);

        let direct = parse_proxy_url("direct").unwrap();
        assert!(!direct.enabled);
        assert!(direct.bypass_system_proxy);

        assert!(parse_proxy_url("ftp://bad.local:21").is_err());
    }
}
