use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::core::queue::{self, emit_queue_state_from_state};
use crate::storage::config;
use crate::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalUrlEvent {
    pub url: String,
    pub source: String,
    pub action: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueUrlOutcome {
    Queued,
    AlreadyQueued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExternalUrlAction {
    Queued,
    Prefill,
    AlreadyQueued,
    Helper,
    Wake,
    Course,
}

impl ExternalUrlAction {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Prefill => "prefill",
            Self::AlreadyQueued => "already-queued",
            Self::Helper => "helper",
            Self::Wake => "wake",
            Self::Course => "course",
        }
    }
}

pub(crate) fn is_direct_media_or_stream_url(url: &str) -> bool {
    omniget_core::platforms::generic_ytdlp::is_direct_media_url(url).is_some()
        || omniget_core::platforms::is_direct_file_url(url)
}

// WHY: Chrome's DownloadItem.filename is an absolute local path (e.g.
// `C:\Users\Alice\Downloads\Quarterly Report.pdf`), while the browser extension
// only needs the file name (#591). Split on both separators so Windows and POSIX
// paths collapse to their last segment before sanitization.
fn bridge_filename_basename(raw: &str) -> String {
    let last = raw
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(raw);
    sanitize_filename::sanitize(last)
}

// WHY: only the takeover flow (no independent page title) should pin the
// browser-resolved filename as `fixed_title`; a sniffer `title` keeps priority
// so its caption semantics are unchanged, and a missing filename must not pin
// a fixed title at all.
fn should_fix_title_with_bridge_filename(
    ext_title: Option<&str>,
    bridge_filename: Option<&str>,
) -> bool {
    ext_title.is_none() && bridge_filename.is_some_and(|s| !s.is_empty())
}

// WHY: the browser download takeover sends `skipPageMeta: true`, so `title` is
// absent while `filename` carries the browser-resolved name, which already
// honors Content-Disposition on dynamic endpoints like /download.aspx (#591).
// `title` still wins when present so sniffer-flow captions are unchanged, and
// the URL-derived name stays the last resort.
fn bridge_display_title(meta: &crate::extension_storage::ExtensionMetadata, url: &str) -> String {
    let from_title = || {
        meta.title
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(sanitize_filename::sanitize)
    };
    let from_filename = || {
        meta.filename
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(bridge_filename_basename)
            .filter(|s| !s.is_empty())
    };
    let from_url = || {
        url::Url::parse(url).ok().and_then(|u| {
            let path = u.path();
            let last = path.rsplit('/').next()?;
            if last.is_empty() {
                return None;
            }
            Some(sanitize_filename::sanitize(
                urlencoding::decode(last).unwrap_or_else(|_| last.into()),
            ))
        })
    };
    from_title()
        .or_else(from_filename)
        .or_else(from_url)
        .unwrap_or_else(|| "download".to_string())
}

pub fn is_wake_link(raw_url: &str) -> bool {
    let t = raw_url.trim().trim_end_matches('/');
    t.eq_ignore_ascii_case("omniget://wake") || t.eq_ignore_ascii_case("omniget:wake")
}

pub fn is_external_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return false;
    }

    let normalized = normalize_external_url(trimmed);
    let base = normalized.as_deref().unwrap_or(trimmed);
    let unwrapped =
        omniget_core::core::wrapped_links::unwrap_link(base).unwrap_or_else(|| base.to_string());
    let target = unwrapped.trim();

    if target.starts_with("magnet:")
        || target.starts_with("p2p:")
        || omniget_core::platforms::is_bare_info_hash(target)
    {
        return true;
    }

    url::Url::parse(target)
        .map(|url| matches!(url.scheme(), "http" | "https"))
        .unwrap_or(false)
}

pub fn helper_link_id(raw_url: &str) -> Option<&str> {
    let rest = raw_url.trim().strip_prefix("omniget://helper/")?;
    let id = rest.split(['?', '#', '/']).next()?;
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    valid.then_some(id)
}

pub fn arrived_via_scheme(raw_url: &str, source: &str) -> bool {
    raw_url.trim_start().starts_with("omniget:") || source == "deep-link"
}

pub fn normalize_external_url(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let rest = trimmed
        .strip_prefix("omniget://")
        .or_else(|| trimmed.strip_prefix("omniget:"))?;
    let rest = rest.trim_start_matches('/');
    if rest.is_empty() {
        return None;
    }
    if rest.starts_with("magnet:") || rest.starts_with("p2p:") {
        return Some(rest.to_string());
    }
    if rest.starts_with("http://") || rest.starts_with("https://") {
        return Some(rest.to_string());
    }
    Some(format!("https://{}", rest))
}

pub async fn queue_url_with_defaults(
    app: &AppHandle,
    url: String,
    from_hotkey: bool,
    download_mode: Option<String>,
) -> Result<QueueUrlOutcome, String> {
    queue_url_with_quality(app, url, from_hotkey, download_mode, None).await
}

pub async fn queue_url_with_quality(
    app: &AppHandle,
    url: String,
    from_hotkey: bool,
    download_mode: Option<String>,
    quality: Option<String>,
) -> Result<QueueUrlOutcome, String> {
    queue_url_with_executor(app, url, from_hotkey, download_mode, quality, None).await
}

pub async fn queue_url_with_executor(
    app: &AppHandle,
    url: String,
    from_hotkey: bool,
    download_mode: Option<String>,
    quality: Option<String>,
    external: Option<(
        crate::mcp::policy::Principal,
        std::sync::Arc<dyn crate::platforms::traits::PlatformDownloader>,
        crate::mcp::download_intents::Intent,
    )>,
) -> Result<QueueUrlOutcome, String> {
    admit_url(app, url, from_hotkey, download_mode, quality, external)
        .await
        .map(|(outcome, _)| outcome)
}

// Capture the ID under the queue lock. A later lookup can miss fast downloads.
async fn admit_url(
    app: &AppHandle,
    url: String,
    from_hotkey: bool,
    download_mode: Option<String>,
    quality: Option<String>,
    external: Option<(
        crate::mcp::policy::Principal,
        std::sync::Arc<dyn crate::platforms::traits::PlatformDownloader>,
        crate::mcp::download_intents::Intent,
    )>,
) -> Result<(QueueUrlOutcome, u64), String> {
    omniget_core::core::platform_optout::ensure_allowed(&url)?;
    if external.is_none() && !is_direct_media_or_stream_url(&url) {
        if let Some(course) = omniget_core::core::global_dl::course_domains::detect_course_url(&url)
        {
            return Err(format!("COURSE_USE_COURSES_PAGE|{}", course.id));
        }
    }
    let state = app.state::<AppState>();
    let settings = config::load_settings(app);
    let download_queue = state.download_queue.clone();
    let download_mode = external
        .as_ref()
        .map(|(_, _, i)| i.options.mode.clone())
        .unwrap_or(download_mode);
    let quality = external
        .as_ref()
        .map(|(_, _, i)| i.options.quality.clone())
        .unwrap_or(quality);

    {
        let mut q = download_queue.lock().await;
        q.max_concurrent = settings.advanced.max_concurrent_downloads.max(1);
        q.stagger_delay_ms = settings.advanced.stagger_delay_ms;
        if let Some((principal, _, intent)) = &external {
            if let Some(item) = q.items.iter().find(|item| item.id == intent.job_id) {
                crate::mcp::policy::own(principal, item.id)?;
                if item.url != url {
                    return Err("DOWNLOAD_ID_CONFLICT".into());
                }
                return Ok((QueueUrlOutcome::AlreadyQueued, item.id));
            }
            if q.has_url(&url) {
                return Err("URL_ALREADY_MANAGED".into());
            }
        } else if let Some(id) = q.active_id_for_url(&url) {
            return Ok((QueueUrlOutcome::AlreadyQueued, id));
        }
    }

    let ext_meta = if external.is_some() {
        None
    } else {
        crate::extension_storage::read_extension_metadata(&url)
    };

    let (downloader, platform_name) = if let Some((_, worker, _)) = &external {
        (worker.clone(), "mcp_worker".to_string())
    } else {
        let hint_mime = ext_meta
            .as_ref()
            .and_then(|m| m.expected_mime.as_deref().or(m.content_type.as_deref()));
        let hint_size = ext_meta.as_ref().and_then(|m| m.expected_size.or(m.size));
        let hint_filename = ext_meta.as_ref().and_then(|m| m.filename.as_deref());
        let resolved = crate::core::url_resolver::resolve_downloader_with_hint(
            &state.registry,
            &url,
            hint_mime,
            hint_size,
            hint_filename,
        )
        .await
        .ok_or("No downloader available for this URL")?;
        (resolved.downloader, resolved.platform_name)
    };

    let mut download_id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let ytdlp_path = if external.is_some() {
        None
    } else {
        crate::core::ytdlp::find_ytdlp_cached().await
    };

    let has_ext_media = ext_meta
        .as_ref()
        .and_then(|m| m.media_type.as_deref())
        .is_some();

    if !has_ext_media && (platform_name == "youtube" || platform_name == "generic") {
        let url_clone = url.clone();
        let downloader_clone = downloader.clone();
        let platform_clone = platform_name.clone();
        let ytdlp_clone = ytdlp_path.clone();
        tokio::spawn(async move {
            queue::prefetch_info(
                &url_clone,
                &*downloader_clone,
                &platform_clone,
                ytdlp_clone.as_deref(),
            )
            .await;
        });
    }

    let mut output_dir = settings
        .download
        .default_output_dir
        .to_string_lossy()
        .to_string();
    let mut download_mode = download_mode;
    let mut quality = quality;
    let mut rule_header_preset: Option<String> = None;
    let mut rule_max_connections: Option<u32> = None;
    let mut rule_request_cap_bytes: Option<u64> = None;
    let mut rule_user_agent: Option<String> = None;
    if external.is_none() {
        let rules = crate::commands::rules::load_rules();
        if let Some(matched) = crate::core::rules::first_match(&rules, &url, Some(&platform_name)) {
            if let Some(ref dir) = matched.then.output_dir {
                if !dir.trim().is_empty() {
                    output_dir = dir.clone();
                }
            }
            if quality.is_none() {
                if let Some(ref q) = matched.then.quality {
                    if !q.trim().is_empty() {
                        quality = Some(q.clone());
                    }
                }
            }
            if download_mode.is_none() && matched.then.audio_only == Some(true) {
                download_mode = Some("audio".to_string());
            }
            rule_header_preset = matched.then.header_preset.clone();
            rule_max_connections = matched.then.max_connections;
            rule_request_cap_bytes = matched.then.request_cap_bytes;
            rule_user_agent = matched
                .then
                .user_agent
                .clone()
                .filter(|s| !s.trim().is_empty());
        }
    }
    let ext_referer = ext_meta.as_ref().and_then(|m| m.referer.clone());
    let ext_headers = if external.is_none() {
        crate::core::rules::resolve_header_presets(
            &settings.download.header_presets,
            &url,
            rule_header_preset.as_deref(),
            ext_meta.as_ref().and_then(|m| m.headers.clone()),
        )
    } else {
        ext_meta.as_ref().and_then(|m| m.headers.clone())
    };
    let ext_audio_url = ext_meta.as_ref().and_then(|m| m.audio_url.clone());
    let ext_audio_headers = ext_meta.as_ref().and_then(|m| m.audio_headers.clone());
    let ext_page_url = ext_meta.as_ref().and_then(|m| m.page_url.clone());
    let ext_user_agent = ext_meta
        .as_ref()
        .and_then(|m| m.user_agent.clone())
        .or(rule_user_agent);
    let ext_format_id = ext_meta.as_ref().and_then(|m| m.format_id.clone());
    let ext_custom_args: Option<Vec<String>> = ext_meta.as_ref().and_then(|m| {
        let langs = m.subtitles.as_ref()?;
        let joined: String = langs
            .iter()
            .map(|s| s.trim())
            .filter(|s| {
                !s.is_empty()
                    && !s.starts_with('-')
                    && s.chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            })
            .collect::<Vec<_>>()
            .join(",");
        if joined.is_empty() || joined.len() > 64 {
            return None;
        }
        Some(vec![
            "--write-sub".to_string(),
            "--write-auto-sub".to_string(),
            "--sub-lang".to_string(),
            joined,
            "--convert-subs".to_string(),
            "srt".to_string(),
        ])
    });

    let ext_media_info = ext_meta.as_ref().and_then(|m| {
        let mt = m.media_type.as_deref()?;
        let ct = m.content_type.as_deref().unwrap_or("");
        let format = if mt == "hls" || ct.contains("mpegurl") {
            "hls"
        } else if mt == "video" || ct.contains("video/") {
            "direct_video"
        } else if mt == "audio" || ct.contains("audio/") {
            "direct_audio"
        } else {
            return None;
        };
        let title = bridge_display_title(m, &url);

        Some(crate::models::media::MediaInfo {
            title,
            author: String::new(),
            platform: "generic".to_string(),
            duration_seconds: None,
            thumbnail_url: m.thumbnail.clone(),
            available_qualities: vec![crate::models::media::VideoQuality {
                label: "original".to_string(),
                width: 0,
                height: 0,
                url: url.clone(),
                format: format.to_string(),
            }],
            media_type: if format == "direct_audio" {
                crate::models::media::MediaType::Audio
            } else {
                crate::models::media::MediaType::Video
            },
            file_size_bytes: None,
        })
    });

    let ext_title = ext_meta
        .as_ref()
        .and_then(|m| m.title.as_deref())
        .filter(|s| !s.is_empty())
        .map(String::from);
    let ext_thumbnail = ext_meta.as_ref().and_then(|m| m.thumbnail.clone());

    let preview_media_info = ext_media_info.or_else(|| {
        if ext_title.is_none() && ext_thumbnail.is_none() {
            return None;
        }
        Some(crate::models::media::MediaInfo {
            title: ext_title
                .clone()
                .unwrap_or_else(|| crate::core::flight_recorder::redact_url(&url)),
            author: String::new(),
            platform: "generic".to_string(),
            duration_seconds: None,
            thumbnail_url: ext_thumbnail.clone(),
            available_qualities: Vec::new(),
            media_type: crate::models::media::MediaType::Video,
            file_size_bytes: None,
        })
    });

    let bridge_filename = ext_meta
        .as_ref()
        .and_then(|m| m.filename.as_deref())
        .filter(|s| !s.is_empty())
        .map(bridge_filename_basename)
        .filter(|s| !s.is_empty());
    let fix_with_bridge_filename =
        should_fix_title_with_bridge_filename(ext_title.as_deref(), bridge_filename.as_deref());
    let queue_title = ext_title
        .clone()
        .or_else(|| bridge_filename.clone())
        .unwrap_or_else(|| crate::core::flight_recorder::redact_url(&url));
    let format_id = ext_format_id.or_else(|| {
        quality
            .as_ref()
            .filter(|_| download_mode.as_deref() != Some("audio"))
            .and_then(|h| h.trim_end_matches('p').parse::<u32>().ok())
            .map(|h| {
                format!(
                    "bv*[height<={h}]+ba/b[height<={h}]/bv*[height<=?{h}]+ba/b[height<=?{h}]/ba"
                )
            })
    });

    {
        let mut q = download_queue.lock().await;
        if let Some((principal, _, intent)) = &external {
            crate::mcp::policy::active(principal)?;
            if intent.principal != principal.id || intent.options.url != url {
                return Err("DOWNLOAD_INTENT_MISMATCH".into());
            }
            download_id = intent.job_id;
            if q.items.iter().any(|i| i.id == download_id) {
                return Err("DOWNLOAD_ID_CONFLICT".into());
            }
            if q.has_url(&url) {
                return Err("URL_ALREADY_MANAGED".into());
            }
            output_dir = intent.destination.clone();
            crate::mcp::policy::own(principal, download_id)?;
            crate::mcp::download_intents::admitting(download_id)?;
        } else {
            if let Some(id) = q.active_id_for_url(&url) {
                return Ok((QueueUrlOutcome::AlreadyQueued, id));
            }
            download_id = q.next_available_id(download_id);
        }
        q.enqueue(
            download_id,
            url.clone(),
            platform_name,
            queue_title,
            output_dir,
            download_mode,
            quality,
            format_id,
            ext_referer,
            ext_headers,
            ext_page_url,
            ext_user_agent,
            preview_media_info,
            None,
            None,
            downloader,
            ytdlp_path,
            from_hotkey,
            None,
            ext_custom_args,
            None,
            None,
            None,
        );
        // WHY: `queue_title` is only the initial title; the worker later fetches
        // media_info (direct_file probe, ytdlp, ...) and would overwrite it.
        // Pinning `fixed_title` carries the browser filename through to the
        // final on-disk name (#591).
        if fix_with_bridge_filename {
            if let Some(name) = bridge_filename {
                q.fix_title(download_id, name);
            }
        }
        let has_direct_ctrl = rule_max_connections.is_some()
            || rule_request_cap_bytes.is_some()
            || ext_meta.as_ref().is_some_and(|m| {
                m.final_url.is_some()
                    || m.expected_mime.is_some()
                    || m.expected_size.is_some()
                    || m.post_body.is_some()
            });
        if has_direct_ctrl {
            let ctrl = omniget_core::core::http_fetcher::control_for(download_id);
            if let Some(mc) = rule_max_connections {
                ctrl.max_connections
                    .store(mc.clamp(1, 32), std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(rcap) = rule_request_cap_bytes {
                ctrl.request_cap_bytes
                    .store(rcap, std::sync::atomic::Ordering::Relaxed);
            }
            if let Some(ref m) = ext_meta {
                if let Some(ref fu) = m.final_url {
                    *ctrl.browser_final.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(fu.clone());
                }
                if let Some(ref em) = m.expected_mime {
                    *ctrl.expected_type.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(em.clone());
                }
                if let Some(es) = m.expected_size.or(m.size) {
                    ctrl.expected_size
                        .store(es, std::sync::atomic::Ordering::Relaxed);
                }
                if let Some(ref pb) = m.post_body {
                    *ctrl.post_body.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some(pb.as_bytes().to_vec());
                }
                if let Some(ref pt) = m.post_type {
                    *ctrl.post_type.lock().unwrap_or_else(|e| e.into_inner()) = Some(pt.clone());
                }
            }
        }
        if ext_audio_url.is_some() || ext_audio_headers.is_some() {
            if let Some(item) = q.items.iter_mut().find(|i| i.id == download_id) {
                item.audio_url = ext_audio_url;
                item.audio_headers = ext_audio_headers;
            }
        }
        if external.is_some() {
            if let Some(item) = q.items.iter_mut().find(|i| i.id == download_id) {
                item.max_retries = 0;
            }
            crate::mcp::download_intents::enqueued(download_id)?;
        }

        let state = q.get_state();
        drop(q);
        emit_queue_state_from_state(app, state);
    }

    tokio::spawn(queue::try_start_next(app.clone(), download_queue.clone()));

    Ok((QueueUrlOutcome::Queued, download_id))
}

fn lesson_media_info(
    lesson: &omniget_core::core::global_dl::jobs::HandoffRequest,
    platform: &str,
) -> Option<crate::models::media::MediaInfo> {
    // WHY: Asking for the video's data first would go out without the course page and be refused.
    if !matches!(platform, "youtube" | "vimeo" | "generic") || lesson.url.contains("/playlist") {
        return None;
    }
    Some(crate::models::media::MediaInfo {
        title: lesson.title.clone(),
        author: String::new(),
        platform: platform.to_string(),
        duration_seconds: None,
        thumbnail_url: None,
        available_qualities: vec![crate::models::media::VideoQuality {
            label: "best".to_string(),
            width: 0,
            height: 0,
            url: lesson.url.clone(),
            format: "ytdlp".to_string(),
        }],
        media_type: crate::models::media::MediaType::Video,
        file_size_bytes: None,
    })
}

fn lesson_header_args(headers: &std::collections::BTreeMap<String, String>) -> Option<Vec<String>> {
    let args: Vec<String> = headers
        .iter()
        .filter(|(name, value)| !name.contains(':') && !value.contains(['\r', '\n']))
        .flat_map(|(name, value)| ["--add-headers".to_string(), format!("{name}:{value}")])
        .collect();
    (!args.is_empty()).then_some(args)
}

pub(crate) async fn queue_lesson(
    app: &AppHandle,
    lesson: omniget_core::core::global_dl::jobs::HandoffRequest,
) -> Result<(), String> {
    omniget_core::core::platform_optout::ensure_allowed(&lesson.url)?;
    let state = app.state::<AppState>();
    let resolved = crate::core::url_resolver::resolve_downloader(&state.registry, &lesson.url)
        .await
        .ok_or("No downloader available for this URL")?;
    let ytdlp_path = crate::core::ytdlp::find_ytdlp_cached().await;
    let media_info = lesson_media_info(&lesson, &resolved.platform_name);
    let keeps_name = !lesson.url.contains("/playlist");
    let header_args = lesson_header_args(&lesson.headers);
    let snapshot = {
        let mut q = state.download_queue.lock().await;
        let same = q.items.iter().any(|i| {
            i.url == lesson.url
                && i.title == lesson.title
                && matches!(
                    i.status,
                    queue::QueueStatus::Queued | queue::QueueStatus::Active
                )
        });
        if same {
            return Ok(());
        }
        let id = q.next_available_id(crate::core::queue::now_ms());
        q.enqueue(
            id,
            lesson.url.clone(),
            resolved.platform_name,
            lesson.title.clone(),
            lesson.out_dir.to_string_lossy().into_owned(),
            None,
            lesson.max_height.map(|h| format!("{h}p")),
            None,
            lesson.referer.clone(),
            None,
            lesson.referer.clone(),
            None,
            media_info,
            None,
            None,
            resolved.downloader,
            ytdlp_path,
            false,
            None,
            header_args,
            None,
            None,
            None,
        );
        if keeps_name {
            q.fix_title(id, lesson.title.clone());
        }
        q.get_state()
    };
    emit_queue_state_from_state(app, snapshot);
    tokio::spawn(queue::try_start_next(
        app.clone(),
        state.download_queue.clone(),
    ));
    Ok(())
}

fn queues_without_confirmation(scheme_arrival: bool, can_queue_directly: bool) -> bool {
    can_queue_directly && !scheme_arrival
}

pub async fn handle_external_url(
    app: &AppHandle,
    url: String,
    source: &str,
) -> Result<ExternalUrlAction, String> {
    handle_external_url_with_receipt(app, url, source, None)
        .await
        .map(|(action, _)| action)
}

pub(crate) async fn handle_external_url_with_receipt(
    app: &AppHandle,
    url: String,
    source: &str,
    draft: Option<bool>,
) -> Result<(ExternalUrlAction, Option<u64>), String> {
    if is_wake_link(&url) {
        return Ok((ExternalUrlAction::Wake, None));
    }
    if let Some(id) = helper_link_id(&url) {
        crate::tray::show_window(app);
        push_or_emit_event(
            app,
            ExternalUrlEvent {
                url: id.to_string(),
                source: source.to_string(),
                action: ExternalUrlAction::Helper.as_str().to_string(),
            },
        )
        .await;
        return Ok((ExternalUrlAction::Helper, None));
    }
    let scheme_arrival = arrived_via_scheme(&url, source);
    let url = normalize_external_url(&url).unwrap_or(url);
    let url = crate::core::url_resolver::normalize_input_url(&url);
    if !is_external_url(&url) {
        return Err("Invalid external URL".to_string());
    }
    omniget_core::core::platform_optout::ensure_allowed(&url)?;

    let explicit_course =
        crate::extension_storage::peek_extension_action(&url).as_deref() == Some("course");
    let detected_course = !is_direct_media_or_stream_url(&url)
        && omniget_core::core::global_dl::course_domains::detect_course_url(&url).is_some();
    if explicit_course || detected_course {
        crate::extension_storage::remove_extension_metadata(&url);
        crate::tray::show_window(app);
        push_or_emit_event(
            app,
            ExternalUrlEvent {
                url,
                source: source.to_string(),
                action: ExternalUrlAction::Course.as_str().to_string(),
            },
        )
        .await;
        return Ok((ExternalUrlAction::Course, None));
    }

    let settings = config::load_settings(app);
    let can_queue_directly = (!settings.download.always_ask_path
        || settings.download.auto_download_on_paste)
        && has_valid_output_dir(&settings.download.default_output_dir);

    let open_app_flag = crate::extension_storage::peek_extension_open_app(&url);
    let draft_flag =
        draft.or_else(|| crate::extension_storage::peek_extension_draft(&url)) == Some(true);

    let (action, id) =
        if !draft_flag && queues_without_confirmation(scheme_arrival, can_queue_directly) {
            let (outcome, id) = admit_url(app, url.clone(), false, None, None, None).await?;
            if open_app_flag == Some(true) {
                crate::tray::show_window(app);
            }
            let action = match outcome {
                QueueUrlOutcome::Queued => ExternalUrlAction::Queued,
                QueueUrlOutcome::AlreadyQueued => ExternalUrlAction::AlreadyQueued,
            };
            (action, Some(id))
        } else {
            crate::tray::show_window(app);
            (ExternalUrlAction::Prefill, None)
        };

    if action != ExternalUrlAction::AlreadyQueued {
        push_or_emit_event(
            app,
            ExternalUrlEvent {
                url,
                source: source.to_string(),
                action: action.as_str().to_string(),
            },
        )
        .await;
    }

    Ok((action, id))
}

pub async fn register_frontend(app: &AppHandle) -> Vec<ExternalUrlEvent> {
    let state = app.state::<AppState>();

    {
        let mut ready = state.frontend_ready.lock().await;
        *ready = true;
    }
    crate::startup_log::finished_opening();

    let mut pending = state.pending_external_events.lock().await;
    std::mem::take(&mut *pending)
}

pub fn find_external_url_arg<I, S>(args: I) -> Option<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter()
        .map(|arg| arg.as_ref().trim().to_string())
        .find(|arg| is_external_url(arg))
}

async fn push_or_emit_event(app: &AppHandle, event: ExternalUrlEvent) {
    let state = app.state::<AppState>();
    let ready = {
        let ready_guard = state.frontend_ready.lock().await;
        *ready_guard
    };

    if ready {
        let _ = app.emit("external-url", &event);
    } else {
        let mut pending = state.pending_external_events.lock().await;
        pending.push(event);
    }
}

fn has_valid_output_dir(path: &std::path::Path) -> bool {
    !path.as_os_str().is_empty() && path.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lesson(url: &str) -> omniget_core::core::global_dl::jobs::HandoffRequest {
        omniget_core::core::global_dl::jobs::HandoffRequest {
            url: url.into(),
            title: "01 - Welcome".into(),
            out_dir: "/course".into(),
            referer: Some("https://school.test/course".into()),
            headers: Default::default(),
            max_height: None,
        }
    }

    #[test]
    fn an_embed_only_lesson_is_not_looked_up_without_its_page() {
        let l = lesson("https://player.vimeo.com/video/1");
        let info = lesson_media_info(&l, "vimeo").unwrap();
        assert_eq!(info.title, "01 - Welcome");
        assert_eq!(info.available_qualities[0].url, l.url);
        assert_eq!(info.available_qualities[0].format, "ytdlp");
        assert!(lesson_media_info(&l, "twitter").is_none());
        let list = lesson("https://www.youtube.com/playlist?list=PL1");
        assert!(lesson_media_info(&list, "youtube").is_none());
    }

    #[test]
    fn lesson_headers_reach_the_engine_and_cannot_smuggle_lines() {
        let headers = [
            ("User-Agent".to_string(), "x".to_string()),
            ("Bad".to_string(), "a\r\nCookie: b".to_string()),
        ]
        .into();
        assert_eq!(
            lesson_header_args(&headers),
            Some(vec!["--add-headers".into(), "User-Agent:x".into()])
        );
        assert_eq!(lesson_header_args(&Default::default()), None);
    }

    #[test]
    fn helper_link_yields_the_connector_id() {
        assert_eq!(helper_link_id("omniget://helper/hotmart"), Some("hotmart"));
        assert_eq!(
            helper_link_id(" omniget://helper/tle-eliminators?from=site"),
            Some("tle-eliminators")
        );
        assert_eq!(helper_link_id("omniget://helper/udemy/"), Some("udemy"));
    }

    #[test]
    fn helper_link_refuses_ids_that_are_not_plain_slugs() {
        assert_eq!(helper_link_id("omniget://helper/"), None);
        assert_eq!(helper_link_id("omniget://helper/..%2Fetc"), None);
        assert_eq!(helper_link_id("omniget://helper/Hot mart"), None);
        assert_eq!(helper_link_id("omniget://helper/a&install=1"), None);
        assert_eq!(
            helper_link_id("omniget://www.youtube.com/watch?v=abc"),
            None
        );
        assert_eq!(
            helper_link_id(&format!("omniget://helper/{}", "a".repeat(65))),
            None
        );
    }

    #[test]
    fn normalize_strips_omniget_prefix_and_adds_https() {
        assert_eq!(
            normalize_external_url("omniget://www.youtube.com/watch?v=abc"),
            Some("https://www.youtube.com/watch?v=abc".to_string())
        );
    }

    #[test]
    fn normalize_preserves_explicit_http_inside_scheme_payload() {
        assert_eq!(
            normalize_external_url("omniget://https://example.com/v"),
            Some("https://example.com/v".to_string())
        );
    }

    #[test]
    fn normalize_preserves_magnet_payload() {
        assert_eq!(
            normalize_external_url("omniget:magnet:?xt=urn:btih:abc"),
            Some("magnet:?xt=urn:btih:abc".to_string())
        );
    }

    #[test]
    fn normalize_returns_none_for_non_scheme_input() {
        assert_eq!(normalize_external_url("https://example.com/v"), None);
        assert_eq!(normalize_external_url(""), None);
    }

    #[test]
    fn arrived_via_scheme_detects_prefix() {
        assert!(arrived_via_scheme(
            "omniget://www.youtube.com/watch?v=abc",
            "command-line"
        ));
        assert!(arrived_via_scheme(
            "  omniget://example.com/v",
            "command-line"
        ));
        assert!(arrived_via_scheme("omniget:magnet:?xt=foo", "command-line"));
    }

    #[test]
    fn arrived_via_scheme_detects_deep_link_source() {
        assert!(arrived_via_scheme(
            "https://www.youtube.com/watch?v=abc",
            "deep-link"
        ));
    }

    #[test]
    fn arrived_via_scheme_returns_false_for_plain_cli() {
        assert!(!arrived_via_scheme(
            "https://www.youtube.com/watch?v=abc",
            "command-line"
        ));
    }

    #[test]
    fn a_scheme_link_never_queues_without_confirmation() {
        assert!(!queues_without_confirmation(true, true));
        assert!(!queues_without_confirmation(true, false));
    }

    #[test]
    fn a_trusted_source_queues_directly_only_when_settings_allow() {
        assert!(queues_without_confirmation(false, true));
        assert!(!queues_without_confirmation(false, false));
    }

    #[test]
    fn find_external_url_arg_preserves_omniget_prefix() {
        let args = ["--flag", "omniget://www.youtube.com/watch?v=abc"];
        assert_eq!(
            find_external_url_arg(args.iter().copied()),
            Some("omniget://www.youtube.com/watch?v=abc".to_string())
        );
    }

    #[test]
    fn find_external_url_arg_returns_https_url_unchanged() {
        let args = ["https://example.com/video"];
        assert_eq!(
            find_external_url_arg(args.iter().copied()),
            Some("https://example.com/video".to_string())
        );
    }

    #[test]
    fn find_external_url_arg_skips_irrelevant_args() {
        let args = ["--start-hidden", "--config=/etc/foo"];
        assert_eq!(find_external_url_arg(args.iter().copied()), None);
    }

    fn extension_meta(
        title: Option<&str>,
        filename: Option<&str>,
    ) -> crate::extension_storage::ExtensionMetadata {
        crate::extension_storage::ExtensionMetadata {
            referer: None,
            headers: None,
            media_type: None,
            content_type: None,
            title: title.map(String::from),
            thumbnail: None,
            open_app: None,
            page_url: None,
            user_agent: None,
            audio_url: None,
            audio_headers: None,
            draft: None,
            filename: filename.map(String::from),
            size: None,
            decryption_keys: None,
            final_url: None,
            expected_mime: None,
            expected_size: None,
            post_body: None,
            post_type: None,
            subtitles: None,
            start_seconds: None,
            format_id: None,
            action: None,
        }
    }

    #[test]
    fn a_takeover_download_without_a_page_title_uses_the_browsers_filename() {
        // The takeover bridge sends skipPageMeta: true, so title is absent and
        // filename carries the browser-resolved name (#591 Case 1).
        let m = extension_meta(None, Some("Quarterly Report.pdf"));
        assert_eq!(
            bridge_display_title(&m, "https://files.test/download.aspx?id=9"),
            "Quarterly Report.pdf"
        );
    }

    #[test]
    fn a_sniffer_title_still_wins_over_the_captured_filename() {
        let m = extension_meta(Some("My Trip Video"), Some("videoplayback.mp4"));
        assert_eq!(
            bridge_display_title(&m, "https://cb.test/videoplayback?id=1"),
            "My Trip Video"
        );
    }

    #[test]
    fn without_title_or_filename_the_url_still_supplies_the_name() {
        let m = extension_meta(None, None);
        assert_eq!(
            bridge_display_title(&m, "https://cb.test/media/clip.mp4"),
            "clip.mp4"
        );
        assert_eq!(bridge_display_title(&m, "https://cb.test/"), "download");
    }

    #[test]
    fn bridge_filename_basename_strips_windows_and_posix_paths() {
        assert_eq!(
            bridge_filename_basename(r"C:\Users\Alice\Downloads\Quarterly Report.pdf"),
            "Quarterly Report.pdf"
        );
        assert_eq!(
            bridge_filename_basename("/home/alice/Downloads/Report.pdf"),
            "Report.pdf"
        );
        assert_eq!(
            bridge_filename_basename(r"Downloads\Sub/MyFile.pdf"),
            "MyFile.pdf"
        );
        // sanitize_filename replaces illegal chars with '_' on Windows and drops them
        // on Unix — assert the platform-neutral invariant instead of an exact string.
        let sanitized = bridge_filename_basename(r"Downloads\Sub/My:File?.pdf");
        assert!(!sanitized.contains(['/', '\\', ':', '?']));
        assert!(sanitized.ends_with(".pdf"));
        assert_eq!(
            bridge_filename_basename("Quarterly Report.pdf"),
            "Quarterly Report.pdf"
        );
    }

    #[test]
    fn takeover_title_uses_only_the_basename_of_an_absolute_filename() {
        let m = extension_meta(None, Some(r"C:\Users\Alice\Downloads\Quarterly Report.pdf"));
        assert_eq!(
            bridge_display_title(&m, "https://files.test/download.aspx?id=9"),
            "Quarterly Report.pdf"
        );
        let m = extension_meta(None, Some("/home/alice/Downloads/Report.pdf"));
        assert_eq!(
            bridge_display_title(&m, "https://files.test/download.aspx?id=9"),
            "Report.pdf"
        );
    }

    #[test]
    fn fix_title_only_pins_a_browser_filename_without_an_independent_title() {
        assert!(should_fix_title_with_bridge_filename(
            None,
            Some("Quarterly Report.pdf")
        ));
        assert!(should_fix_title_with_bridge_filename(
            None,
            Some(r"C:\Users\Alice\Downloads\Quarterly Report.pdf")
        ));
        assert!(!should_fix_title_with_bridge_filename(
            Some("My Trip Video"),
            Some("videoplayback.mp4")
        ));
        assert!(!should_fix_title_with_bridge_filename(None, None));
        assert!(!should_fix_title_with_bridge_filename(None, Some("")));
        assert!(!should_fix_title_with_bridge_filename(
            Some(""),
            Some("a.pdf")
        ));
    }
}
