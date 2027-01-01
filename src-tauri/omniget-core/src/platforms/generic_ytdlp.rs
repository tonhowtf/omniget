use crate::models::progress::ProgressUpdate;
use std::collections::HashSet;

use anyhow::anyhow;
use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::core::direct_downloader;
use crate::core::hls_downloader::HlsDownloader;
use crate::core::ytdlp;
use crate::models::media::{
    DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality as MediaVideoQuality,
};
use crate::platforms::traits::PlatformDownloader;

pub struct GenericYtdlpDownloader;

impl Default for GenericYtdlpDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl GenericYtdlpDownloader {
    pub fn new() -> Self {
        Self
    }

    fn extract_quality_height(quality_str: &str) -> Option<u32> {
        let s = quality_str.trim().to_lowercase();
        if s == "best" || s == "highest" {
            return None;
        }
        s.trim_end_matches('p').parse::<u32>().ok()
    }

    fn detect_platform(json: &serde_json::Value) -> String {
        json.get("extractor_key")
            .or_else(|| json.get("extractor"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "generic".to_string())
    }

    fn detect_media_type(json: &serde_json::Value) -> MediaType {
        let has_video = json
            .get("formats")
            .and_then(|v| v.as_array())
            .map(|formats| {
                formats.iter().any(|f| {
                    f.get("vcodec")
                        .and_then(|v| v.as_str())
                        .map(|v| v != "none")
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);

        if has_video {
            MediaType::Video
        } else {
            MediaType::Audio
        }
    }

    pub fn parse_video_info(json: &serde_json::Value) -> anyhow::Result<MediaInfo> {
        let title = json
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let author = json
            .get("uploader")
            .or_else(|| json.get("channel"))
            .or_else(|| json.get("uploader_id"))
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let duration = json.get("duration").and_then(|v| v.as_f64());

        let thumbnail = json
            .get("thumbnail")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        let webpage_url = json
            .get("webpage_url")
            .or_else(|| json.get("url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();

        let platform = Self::detect_platform(json);
        let media_type = Self::detect_media_type(json);

        let mut qualities: Vec<MediaVideoQuality> = Vec::new();
        let mut seen_heights: HashSet<u32> = HashSet::new();

        if media_type == MediaType::Video {
            if let Some(formats) = json.get("formats").and_then(|v| v.as_array()) {
                for f in formats {
                    let height = f.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let width = f.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                    let vcodec = f.get("vcodec").and_then(|v| v.as_str()).unwrap_or("none");

                    if vcodec == "none" || height == 0 {
                        continue;
                    }

                    if seen_heights.insert(height) {
                        qualities.push(MediaVideoQuality {
                            label: format!("{}p", height),
                            width,
                            height,
                            url: webpage_url.clone(),
                            format: "ytdlp".to_string(),
                        });
                    }
                }
            }

            qualities.sort_by_key(|q| std::cmp::Reverse(q.height));
        }

        if qualities.is_empty() {
            qualities.push(MediaVideoQuality {
                label: "best".to_string(),
                width: 0,
                height: 0,
                url: webpage_url,
                format: "ytdlp".to_string(),
            });
        }

        Ok(MediaInfo {
            title,
            author,
            platform,
            duration_seconds: duration,
            thumbnail_url: thumbnail,
            available_qualities: qualities,
            media_type,
            file_size_bytes: None,
        })
    }
}

pub fn is_direct_media_url(url: &str) -> Option<&'static str> {
    let path = url::Url::parse(url).ok().map(|u| u.path().to_lowercase())?;

    if path.contains(".m3u8") {
        return Some("hls");
    }

    for ext in &[".mp4", ".webm", ".m4v", ".mkv", ".avi", ".mov", ".flv"] {
        if path.contains(ext) {
            return Some("direct");
        }
    }

    for ext in &[".mp3", ".m4a", ".ogg", ".wav", ".flac", ".aac"] {
        if path.contains(ext) {
            return Some("direct");
        }
    }

    None
}

fn filename_from_url(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            let path = u.path();
            let last = path.rsplit('/').next()?;
            if last.is_empty() || !last.contains('.') {
                return None;
            }
            Some(
                urlencoding::decode(last)
                    .unwrap_or_else(|_| last.into())
                    .to_string(),
            )
        })
        .map(|name| sanitize_filename::sanitize(&name))
        .unwrap_or_else(|| "download".to_string())
}

pub fn canonical_tencent_url(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host == "v.qq.com" || !(host.ends_with(".v.qq.com") || host == "film.qq.com") {
        return None;
    }
    let query = |name: &str| {
        parsed
            .query_pairs()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.into_owned())
            .filter(|v| v.chars().all(|c| c.is_ascii_alphanumeric()) && !v.is_empty())
    };
    if let Some(vid) = query("vid") {
        return Some(match query("cid") {
            Some(cid) => format!("https://v.qq.com/x/cover/{cid}/{vid}.html"),
            None => format!("https://v.qq.com/x/page/{vid}.html"),
        });
    }
    let path = parsed.path();
    let tail = path
        .find("/cover/")
        .or_else(|| path.find("/page/"))
        .map(|at| &path[at..])?;
    Some(format!("https://v.qq.com/x{tail}"))
}

fn build_direct_media_info(url: &str, media_type_hint: &str) -> MediaInfo {
    let title = filename_from_url(url);
    let (format, media_type) = match media_type_hint {
        "hls" => ("hls".to_string(), MediaType::Video),
        _ => {
            let lower = url.to_lowercase();
            if lower.contains(".mp3")
                || lower.contains(".m4a")
                || lower.contains(".ogg")
                || lower.contains(".wav")
                || lower.contains(".flac")
                || lower.contains(".aac")
            {
                ("direct_audio".to_string(), MediaType::Audio)
            } else {
                ("direct_video".to_string(), MediaType::Video)
            }
        }
    };

    MediaInfo {
        title,
        author: String::new(),
        platform: "generic".to_string(),
        duration_seconds: None,
        thumbnail_url: None,
        available_qualities: vec![MediaVideoQuality {
            label: "original".to_string(),
            width: 0,
            height: 0,
            url: url.to_string(),
            format,
        }],
        media_type,
        file_size_bytes: None,
    }
}

#[async_trait]
impl PlatformDownloader for GenericYtdlpDownloader {
    fn name(&self) -> &str {
        "generic"
    }

    fn can_handle(&self, url: &str) -> bool {
        if let Ok(parsed) = url::Url::parse(url) {
            let scheme = parsed.scheme();
            return scheme == "http" || scheme == "https";
        }
        false
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        if let Some(media_type) = is_direct_media_url(url) {
            return Ok(build_direct_media_info(url, media_type));
        }

        let ytdlp_path = ytdlp::ensure_ytdlp()
            .await
            .map_err(|e| anyhow!("yt-dlp unavailable: {}", e))?;

        let tencent = canonical_tencent_url(url);
        let url = tencent.as_deref().unwrap_or(url);
        let extra = platform_extra_flags(url);
        let json = ytdlp::get_video_info(&ytdlp_path, url, &extra).await?;
        Self::parse_video_info(&json)
    }

    async fn download(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<DownloadResult> {
        let _ = progress.send(ProgressUpdate::percent(0.0)).await;

        let first = info
            .available_qualities
            .first()
            .ok_or_else(|| anyhow!("No quality available"))?;

        let thumbnails_only = opts
            .custom_ytdlp_args
            .as_deref()
            .is_some_and(|args| args.iter().any(|a| a == "--skip-download"));
        if thumbnails_only && (first.format.starts_with("direct") || first.format == "hls") {
            return Err(anyhow!(
                "This link is a direct file and has no thumbnail to save."
            ));
        }

        let requested_height = opts
            .quality
            .as_deref()
            .and_then(Self::extract_quality_height);

        let selected = if let Some(h) = requested_height {
            info.available_qualities
                .iter()
                .filter(|q| q.height > 0 && q.height <= h)
                .max_by_key(|q| q.height)
                .or_else(|| {
                    opts.quality
                        .as_deref()
                        .and_then(|w| info.available_qualities.iter().find(|q| q.label == *w))
                })
                .unwrap_or(first)
        } else if let Some(ref wanted) = opts.quality {
            info.available_qualities
                .iter()
                .find(|q| q.label == *wanted)
                .unwrap_or(first)
        } else {
            first
        };

        if selected.format == "hls" {
            let title = sanitize_filename::sanitize(&info.title);
            let filename = if title.ends_with(".mp4") {
                title
            } else {
                format!("{}.mp4", title)
            };
            let output_path = opts.output_dir.join(&filename);
            let output_str = output_path.to_string_lossy().to_string();

            let referer = build_hls_referer(
                opts.referer.as_deref(),
                opts.page_url.as_deref(),
                &selected.url,
            );

            let mut builder =
                crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
                    .timeout(std::time::Duration::from_secs(600));

            if let Some(ua) = opts.user_agent.as_deref() {
                builder = builder.user_agent(ua);
            }

            if let Some(ref hdrs) = opts.extra_headers {
                let mut default_headers = reqwest::header::HeaderMap::new();
                for (name, value) in hdrs {
                    if let (Ok(hname), Ok(hval)) = (
                        reqwest::header::HeaderName::from_bytes(name.as_bytes()),
                        reqwest::header::HeaderValue::from_str(value),
                    ) {
                        default_headers.insert(hname, hval);
                    }
                }
                if !default_headers.is_empty() {
                    builder = builder.default_headers(default_headers);
                }
            }

            let jar = crate::core::cookie_parser::load_extension_cookies_for_url(&selected.url)
                .or_else(|| {
                    opts.referer
                        .as_deref()
                        .and_then(crate::core::cookie_parser::load_extension_cookies_for_url)
                });
            if let Some(jar) = jar {
                builder = builder.cookie_provider(jar);
            }

            let client = builder.build().unwrap_or_default();
            let mut downloader = HlsDownloader::with_client(client)
                .with_user_agent_override(opts.user_agent.clone())
                .with_progress(progress.clone());

            if let Some(text) =
                crate::core::extension_manifest::load_manifest_for_url(&selected.url)
            {
                tracing::info!(
                    "[hls] playlist for {} came from the browser extension ({} bytes)",
                    selected.url,
                    text.len()
                );
                downloader = downloader.with_prefetched_playlist(selected.url.clone(), text);
            }

            let _ = progress.send(ProgressUpdate::percent(0.0)).await;

            let result = downloader
                .download(
                    &selected.url,
                    &output_str,
                    &referer,
                    None,
                    opts.cancel_token.clone(),
                    20,
                    3,
                )
                .await?;

            let (file_path, file_size_bytes) =
                ytdlp::finish_direct_video(result.path, result.file_size, Some(&progress)).await;
            let _ = progress.send(ProgressUpdate::percent(100.0)).await;

            return Ok(DownloadResult {
                file_path,
                file_size_bytes,
                duration_seconds: 0.0,
                torrent_id: None,
            });
        }

        if selected.format == "direct_video" || selected.format == "direct_audio" {
            let title = sanitize_filename::sanitize(&info.title);
            let output_path = opts.output_dir.join(&title);

            let mut builder =
                crate::core::http_client::apply_global_proxy(reqwest::Client::builder())
                    .timeout(std::time::Duration::from_secs(600));

            if let Some(ua) = opts.user_agent.as_deref() {
                builder = builder.user_agent(ua);
            }

            let jar = crate::core::cookie_parser::load_extension_cookies_for_url(&selected.url)
                .or_else(|| {
                    opts.referer
                        .as_deref()
                        .and_then(crate::core::cookie_parser::load_extension_cookies_for_url)
                });
            if let Some(jar) = jar {
                builder = builder.cookie_provider(jar);
            }

            let mut headers = reqwest::header::HeaderMap::new();
            if let Some(ref r) = opts.referer {
                if let Ok(val) = reqwest::header::HeaderValue::from_str(r) {
                    headers.insert(reqwest::header::REFERER, val);
                }
            }
            if let Some(ref hdrs) = opts.extra_headers {
                for (name, value) in hdrs {
                    if let (Ok(hname), Ok(hval)) = (
                        reqwest::header::HeaderName::from_bytes(name.as_bytes()),
                        reqwest::header::HeaderValue::from_str(value),
                    ) {
                        headers.insert(hname, hval);
                    }
                }
            }
            crate::core::http_client::inject_ua_header(&mut headers, opts.user_agent.as_deref());

            let bytes = direct_downloader::download_direct_from_builder(
                builder,
                &selected.url,
                &output_path,
                progress.clone(),
                headers,
                Some(&opts.cancel_token),
                None,
                false,
            )
            .await?;
            let (output_path, bytes) = if selected.format == "direct_video" {
                ytdlp::finish_direct_video(output_path, bytes, Some(&progress)).await
            } else {
                (output_path, bytes)
            };

            return Ok(DownloadResult {
                file_path: output_path,
                file_size_bytes: bytes,
                duration_seconds: 0.0,
                torrent_id: None,
            });
        }

        let ytdlp_path = if let Some(ref p) = opts.ytdlp_path {
            p.clone()
        } else {
            ytdlp::ensure_ytdlp().await?
        };

        let quality_height =
            requested_height.or_else(|| Self::extract_quality_height(&selected.label));
        let tencent = canonical_tencent_url(&selected.url);
        let video_url = tencent.as_ref().unwrap_or(&selected.url);

        let referer = opts
            .referer
            .as_deref()
            .or_else(|| platform_referer(video_url));

        let format_fallbacks: &[Option<&str>] = if opts.format_id.is_some() {
            &[None]
        } else {
            &[None, Some("b"), Some("worst")]
        };

        let mut last_err: Option<anyhow::Error> = None;
        let extra_flags_owned: Vec<String> = opts
            .custom_ytdlp_args
            .as_deref()
            .map(|v| v.to_vec())
            .unwrap_or_default();
        for (idx, override_format) in format_fallbacks.iter().enumerate() {
            let effective_format = override_format.or(opts.format_id.as_deref());
            let attempt_progress = progress.clone();
            let result = ytdlp::download_video(
                &ytdlp_path,
                video_url,
                &opts.output_dir,
                quality_height,
                attempt_progress,
                opts.download_mode.as_deref(),
                effective_format,
                opts.filename_template.as_deref(),
                referer,
                opts.cancel_token.clone(),
                None,
                opts.concurrent_fragments,
                opts.download_subtitles,
                &extra_flags_owned,
                opts.audio_format.as_deref(),
            )
            .await;

            match result {
                Ok(r) => return Ok(r),
                Err(e) => {
                    let msg = e.to_string().to_lowercase();
                    let is_format_error = msg.contains("requested format")
                        || msg.contains("format is not available")
                        || msg.contains("no video formats")
                        || msg.contains("no suitable format");
                    let has_more = idx + 1 < format_fallbacks.len();
                    if is_format_error && has_more && !opts.cancel_token.is_cancelled() {
                        tracing::warn!(
                            "[generic_ytdlp] format fallback {}/{} after error: {}",
                            idx + 1,
                            format_fallbacks.len() - 1,
                            e
                        );
                        last_err = Some(e);
                        continue;
                    }
                    return Err(e);
                }
            }
        }

        Err(last_err.unwrap_or_else(|| anyhow!("download failed without specific error")))
    }
}

fn build_hls_referer(
    explicit_referer: Option<&str>,
    page_url: Option<&str>,
    m3u8_url: &str,
) -> String {
    if let Some(r) = explicit_referer.map(str::trim).filter(|r| !r.is_empty()) {
        return r.to_string();
    }
    if let Some(p) = page_url.map(str::trim).filter(|p| !p.is_empty()) {
        return p.to_string();
    }
    if let Some(r) = platform_referer(m3u8_url) {
        return r.to_string();
    }
    url::Url::parse(m3u8_url)
        .ok()
        .and_then(|u| {
            let host = u.host_str()?.to_string();
            Some(match u.port() {
                Some(port) => format!("{}://{}:{}/", u.scheme(), host, port),
                None => format!("{}://{}/", u.scheme(), host),
            })
        })
        .unwrap_or_default()
}

fn platform_extra_flags(url: &str) -> Vec<String> {
    match platform_referer(url) {
        Some(r) => vec!["--referer".into(), r.to_string()],
        None => Vec::new(),
    }
}

fn platform_referer(url: &str) -> Option<&'static str> {
    let lower = url.to_lowercase();

    if lower.contains("douyin.com") || lower.contains("iesdouyin.com") {
        return Some("https://www.douyin.com/");
    }
    if lower.contains("v.qq.com") || lower.contains("qq.com/x/") {
        return Some("https://v.qq.com/");
    }
    if lower.contains("youku.com") {
        return Some("https://www.youku.com/");
    }
    if lower.contains("iqiyi.com") {
        return Some("https://www.iqiyi.com/");
    }
    if lower.contains("mgtv.com") {
        return Some("https://www.mgtv.com/");
    }
    if lower.contains("kuaishou.com") {
        return Some("https://www.kuaishou.com/");
    }
    if lower.contains("xiaohongshu.com") || lower.contains("xhslink.com") {
        return Some("https://www.xiaohongshu.com/");
    }
    if lower.contains("bilibili.com") || lower.contains("bilibili.tv") {
        return Some("https://www.bilibili.com/");
    }

    None
}

pub(crate) async fn native_then_ytdlp<F, Fut>(
    tag: &str,
    native: anyhow::Result<MediaInfo>,
    fallback: F,
) -> anyhow::Result<MediaInfo>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<MediaInfo>>,
{
    let native_err = match native {
        Ok(info) => return Ok(info),
        Err(e) => e,
    };
    tracing::warn!("[{tag}] native failed: {native_err:#}, trying yt-dlp fallback");
    fallback().await.map_err(|ytdlp_err| {
        ytdlp_err.context(format!("native: {native_err:#}; yt-dlp fallback failed"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "runs FFmpeg and turns the compatible setting on for the whole process"]
    async fn a_stream_sent_by_the_extension_is_made_compatible() {
        use crate::core::http_fetcher::test_server;
        let dir = tempfile::tempdir().unwrap();
        let made = crate::core::process::std_command("ffmpeg")
            .args("-y -loglevel error -f lavfi -i testsrc=size=160x120:rate=10 -t 2 -c:v mpeg2video -f hls -hls_time 1 -hls_list_size 0 -hls_segment_filename v%d.ts video.m3u8".split(' '))
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(made.success());
        let root = dir.path().to_path_buf();
        let (base, _) = test_server::spawn(move |_, r| {
            match std::fs::read(root.join(r.path.trim_start_matches('/'))) {
                Ok(body) => test_server::Reply::new(200, body),
                Err(_) => test_server::Reply::new(404, Vec::new()),
            }
        })
        .await;
        std::fs::create_dir(dir.path().join("out")).unwrap();
        ytdlp::set_compatible_video_fn(|| true);
        let info = MediaInfo {
            title: "Stream".into(),
            author: String::new(),
            platform: "generic".into(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![crate::models::media::VideoQuality {
                label: "Best".into(),
                width: 0,
                height: 0,
                url: format!("{base}/video.m3u8"),
                format: "hls".into(),
            }],
            media_type: MediaType::Video,
            file_size_bytes: None,
        };
        let opts = DownloadOptions {
            quality: None,
            output_dir: dir.path().join("out"),
            filename_template: Some("%(title).200s [%(id)s].%(ext)s".to_string()),
            download_subtitles: false,
            include_auto_subtitles: false,
            download_mode: None,
            audio_format: None,
            format_id: None,
            referer: None,
            extra_headers: None,
            page_url: None,
            user_agent: None,
            cancel_token: tokio_util::sync::CancellationToken::new(),
            concurrent_fragments: 1,
            ytdlp_path: None,
            torrent_listen_port: None,
            torrent_id_slot: None,
            custom_ytdlp_args: None,
            torrent_files: None,
            torrent_auto_trackers: false,
            torrent_upnp: false,
            torrent_stop_seeding: false,
            playlist_number_files: true,
            pause_flag: None,
            conflict_policy: None,
            preserve_last_modified: false,
            torrent_seed_ratio_limit: 0.0,
            torrent_seed_time_limit_minutes: 0,
        };
        let (tx, mut rx) = mpsc::channel(64);
        tokio::spawn(async move { while rx.recv().await.is_some() {} });
        let saved = GenericYtdlpDownloader::new()
            .download(&info, &opts, tx)
            .await
            .unwrap();
        let probe = crate::core::process::std_command("ffprobe")
            .args("-v error -show_entries stream=codec_name -of csv=p=0".split(' '))
            .arg(&saved.file_path)
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "h264");
    }

    #[tokio::test]
    async fn native_then_ytdlp_keeps_both_errors() {
        let e = native_then_ytdlp("t", Err(anyhow!("bad certificate format")), || async {
            Err::<MediaInfo, _>(anyhow!("yt-dlp: [Reddit] 1cxwzso: No video formats found"))
        })
        .await
        .unwrap_err();
        let s = format!("{e:#}");
        assert!(s.contains("bad certificate format"), "{s}");
        assert!(s.contains("No video formats found"), "{s}");
    }

    #[tokio::test]
    async fn native_then_ytdlp_skips_fallback_on_success() {
        let info = MediaInfo {
            title: "t".into(),
            author: String::new(),
            platform: "x".into(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![],
            media_type: MediaType::Video,
            file_size_bytes: None,
        };
        let got = native_then_ytdlp("t", Ok(info), || async { panic!("fallback must not run") })
            .await
            .unwrap();
        assert_eq!(got.title, "t");
    }

    #[test]
    fn hls_referer_prefers_explicit() {
        assert_eq!(
            build_hls_referer(
                Some("https://page.example.com/watch"),
                Some("https://other.example.com/"),
                "https://cdn.douyin.com/v/master.m3u8"
            ),
            "https://page.example.com/watch"
        );
    }

    #[test]
    fn hls_referer_falls_back_to_page_url() {
        assert_eq!(
            build_hls_referer(
                None,
                Some("https://page.example.com/watch"),
                "https://cdn.example.com/v/master.m3u8"
            ),
            "https://page.example.com/watch"
        );
    }

    #[test]
    fn hls_referer_ignores_empty_and_whitespace() {
        assert_eq!(
            build_hls_referer(
                Some("  "),
                Some(""),
                "https://cdn.example.com/v/master.m3u8"
            ),
            "https://cdn.example.com/"
        );
    }

    #[test]
    fn hls_referer_uses_platform_referer() {
        assert_eq!(
            build_hls_referer(None, None, "https://cdn.douyin.com/v/master.m3u8"),
            "https://www.douyin.com/"
        );
    }

    #[test]
    fn tencent_links_from_the_phone_app_become_the_page_ytdlp_reads() {
        assert_eq!(
            canonical_tencent_url("https://m.v.qq.com/x/page/q326831cny0.html?ptag=share")
                .as_deref(),
            Some("https://v.qq.com/x/page/q326831cny0.html")
        );
        assert_eq!(
            canonical_tencent_url(
                "https://m.v.qq.com/x/m/play?cid=mzc00200abc&vid=v0012&url_from=share"
            )
            .as_deref(),
            Some("https://v.qq.com/x/cover/mzc00200abc/v0012.html")
        );
        assert_eq!(
            canonical_tencent_url("https://m.v.qq.com/cover/m/mzc00200abc/v0012.html").as_deref(),
            Some("https://v.qq.com/x/cover/m/mzc00200abc/v0012.html")
        );
        assert_eq!(
            canonical_tencent_url("https://film.qq.com/x/cover/abc/v1.html").as_deref(),
            Some("https://v.qq.com/x/cover/abc/v1.html")
        );
    }

    #[test]
    fn links_that_ytdlp_already_reads_are_left_alone() {
        assert_eq!(
            canonical_tencent_url("https://v.qq.com/x/page/q326831cny0.html"),
            None
        );
        assert_eq!(
            canonical_tencent_url("https://example.com/x/page/a.html"),
            None
        );
        assert_eq!(canonical_tencent_url("https://m.v.qq.com/"), None);
    }

    #[test]
    fn hls_referer_defaults_to_m3u8_origin() {
        assert_eq!(
            build_hls_referer(None, None, "https://cdn.example.com/v/master.m3u8?tok=1"),
            "https://cdn.example.com/"
        );
    }

    #[test]
    fn hls_referer_keeps_port_in_origin() {
        assert_eq!(
            build_hls_referer(None, None, "http://cdn.example.com:8080/v/master.m3u8"),
            "http://cdn.example.com:8080/"
        );
    }

    #[test]
    fn hls_referer_empty_for_unparseable_url() {
        assert_eq!(build_hls_referer(None, None, "not a url"), "");
    }
}
