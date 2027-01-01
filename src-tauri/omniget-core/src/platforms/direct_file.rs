use crate::models::progress::ProgressUpdate;
use crate::platforms::traits::PlatformDownloader;
use anyhow::anyhow;
use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::core::direct_downloader;
use crate::core::http_client;
use crate::models::media::{DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality};

pub struct DirectFileDownloader;

impl Default for DirectFileDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl DirectFileDownloader {
    pub fn new() -> Self {
        Self
    }
}

#[cfg(test)]
fn free_output_path(wanted: std::path::PathBuf) -> std::path::PathBuf {
    let mut candidate = wanted.clone();
    let mut n = 2;
    while candidate.exists() {
        candidate = crate::core::global_dl::jobs::numbered(&wanted, n);
        n += 1;
    }
    candidate
}

fn filename_from_url(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            let last = u.path().rsplit('/').next()?.to_string();
            if last.is_empty() || !last.contains('.') {
                return None;
            }
            Some(
                urlencoding::decode(&last)
                    .map(|d| d.to_string())
                    .unwrap_or(last),
            )
        })
        .and_then(|name| safe_name(&name))
        .unwrap_or_else(|| "download".to_string())
}

fn safe_name(raw: &str) -> Option<String> {
    let visible: String = raw
        .rsplit(['/', '\\'])
        .next()?
        .chars()
        .filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .collect();
    // Windows drops trailing dots and spaces, so every system uses the same name.
    let trimmed = visible.trim().trim_end_matches(['.', ' ']);
    let name = crate::core::conflict::sanitize_windows_reserved(trimmed);
    (!name.is_empty()).then_some(name)
}

fn name_needs_server(url: &str) -> bool {
    !crate::platforms::is_direct_file_url(url)
        && crate::platforms::generic_ytdlp::is_direct_media_url(url).is_none()
}

pub fn info_named_by_browser(
    url: &str,
    filename: Option<&str>,
    size: Option<u64>,
) -> Option<MediaInfo> {
    let title = safe_name(filename?)?;
    if name_needs_server(url) && title == filename_from_url(url) {
        return None;
    }
    Some(file_info(url, title, size))
}

fn file_info(url: &str, title: String, file_size_bytes: Option<u64>) -> MediaInfo {
    MediaInfo {
        title,
        author: String::new(),
        platform: "direct_file".to_string(),
        duration_seconds: None,
        thumbnail_url: None,
        available_qualities: vec![VideoQuality {
            label: "original".to_string(),
            width: 0,
            height: 0,
            url: url.to_string(),
            format: "direct_file".to_string(),
        }],
        media_type: MediaType::File,
        file_size_bytes,
    }
}

fn can_probe(url: &url::Url) -> bool {
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    match url.host() {
        Some(url::Host::Domain(host)) => {
            let host = host.trim_end_matches('.');
            host.contains('.') && !host.ends_with(".localhost") && !host.ends_with(".local")
        }
        Some(url::Host::Ipv4(ip)) => crate::core::egress::is_public(ip.into()),
        Some(url::Host::Ipv6(ip)) => crate::core::egress::is_public(ip.into()),
        None => false,
    }
}

fn shared_probe_client() -> Option<reqwest::Client> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(u64, reqwest::Client)>>> =
        std::sync::OnceLock::new();
    let epoch = http_client::client_epoch();
    let mut slot = CACHE
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some((cached_epoch, ref client)) = *slot {
        if cached_epoch == epoch {
            return Some(client.clone());
        }
    }
    let client = http_client::apply_global_proxy(reqwest::Client::builder())
        .dns_resolver(std::sync::Arc::new(http_client::PublicResolver))
        .pool_max_idle_per_host(16)
        .pool_idle_timeout(std::time::Duration::from_secs(60))
        .tcp_keepalive(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.previous().len() >= 10 || !can_probe(attempt.url()) {
                attempt.error("disallowed probe redirect")
            } else {
                attempt.follow()
            }
        }))
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .ok()?;
    *slot = Some((epoch, client.clone()));
    Some(client)
}

type DirectClientEntry = (u64, Option<String>, reqwest::Client);

fn direct_client_builder(user_agent: Option<&str>) -> reqwest::ClientBuilder {
    let builder = http_client::apply_global_proxy(reqwest::Client::builder())
        .connect_timeout(std::time::Duration::from_secs(30))
        .pool_max_idle_per_host(32)
        .pool_idle_timeout(std::time::Duration::from_secs(90))
        .tcp_keepalive(std::time::Duration::from_secs(30));
    match user_agent {
        Some(ua) => builder.user_agent(ua),
        None => builder,
    }
}

fn shared_direct_client(user_agent: Option<&str>) -> anyhow::Result<reqwest::Client> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<DirectClientEntry>>> =
        std::sync::OnceLock::new();
    let epoch = http_client::client_epoch();
    let ua_key = user_agent.map(str::to_string);
    let mut slot = CACHE
        .get_or_init(|| std::sync::Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some((cached_epoch, ref cached_ua, ref client)) = *slot {
        if cached_epoch == epoch && cached_ua == &ua_key {
            return Ok(client.clone());
        }
    }
    let client = direct_client_builder(user_agent)
        .build()
        .map_err(|e| anyhow!("Failed to build HTTP client: {}", e))?;
    *slot = Some((epoch, ua_key, client.clone()));
    Ok(client)
}

pub async fn probe_file(url: &str) -> Option<crate::core::http_fetcher::RemoteProbe> {
    let target = url::Url::parse(url).ok().filter(can_probe)?;
    let client = shared_probe_client()?;
    crate::core::http_fetcher::probe_remote(
        &client,
        target.as_str(),
        None,
        std::time::Duration::from_secs(8),
    )
    .await
    .ok()
}

const PAGE_EXTENSIONS: &[&str] = &[
    "html", "htm", "php", "asp", "aspx", "jsp", "jspx", "xhtml", "shtml", "cgi", "do", "action",
    "xml", "json", "js", "css", "rss", "atom",
];

const ENDPOINT_EXTENSIONS: &[&str] = &["php", "asp", "aspx", "jsp", "jspx", "cgi", "do", "action"];

const DIRECT_FILE_MIN_BYTES: u64 = 1024 * 1024;

pub fn has_unknown_extension(url_str: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url_str) else {
        return false;
    };
    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return false;
    }
    let path = parsed.path().to_lowercase();
    let Some(last) = path.rsplit('/').next() else {
        return false;
    };
    let Some((name, ext)) = last.rsplit_once('.') else {
        return false;
    };
    if name.is_empty() || ext.is_empty() || ext.len() > 6 {
        return false;
    }
    if !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    if PAGE_EXTENSIONS.contains(&ext) && !ENDPOINT_EXTENSIONS.contains(&ext) {
        return false;
    }
    if crate::platforms::is_direct_file_url(url_str) {
        return false;
    }
    crate::platforms::generic_ytdlp::is_direct_media_url(url_str).is_none()
}

pub fn is_page_content_type(ct: &str) -> bool {
    let ct = ct.to_ascii_lowercase();
    ct.starts_with("text/html")
        || ct.starts_with("application/xhtml")
        || ct.starts_with("application/json")
        || ct.starts_with("text/xml")
        || ct.starts_with("application/xml")
}

pub fn probe_says_direct_file(
    content_type: Option<&str>,
    content_length: Option<u64>,
    filename: Option<&str>,
) -> bool {
    if content_type.map(is_page_content_type).unwrap_or(false) {
        return false;
    }
    if filename.is_some() {
        return true;
    }
    content_length.unwrap_or(0) >= DIRECT_FILE_MIN_BYTES
}

fn direct_probe_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, bool)>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, (std::time::Instant, bool)>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

pub async fn looks_like_direct_file(url: &str) -> bool {
    if !has_unknown_extension(url) {
        return false;
    }
    if let Ok(cache) = direct_probe_cache().lock() {
        if let Some((at, hit)) = cache.get(url) {
            if at.elapsed() < std::time::Duration::from_secs(600) {
                return *hit;
            }
        }
    }
    let hit = match tokio::time::timeout(std::time::Duration::from_secs(5), probe_file(url)).await {
        Ok(Some(p)) => probe_says_direct_file(
            p.content_type.as_deref(),
            p.content_length,
            p.filename.as_deref(),
        ),
        _ => false,
    };
    tracing::debug!("[direct_file] probe direct_file={}", hit);
    if let Ok(mut cache) = direct_probe_cache().lock() {
        cache.retain(|_, (at, _)| at.elapsed() < std::time::Duration::from_secs(600));
        cache.insert(url.to_string(), (std::time::Instant::now(), hit));
    }
    hit
}

#[async_trait]
impl PlatformDownloader for DirectFileDownloader {
    fn name(&self) -> &str {
        "direct_file"
    }

    fn can_handle(&self, url: &str) -> bool {
        crate::platforms::is_direct_file_url(url)
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        let inferred = filename_from_url(url);
        if !name_needs_server(url) {
            return Ok(file_info(url, inferred, None));
        }
        let probe = probe_file(url).await;
        let title = probe
            .as_ref()
            .and_then(|p| safe_name(p.filename.as_deref()?))
            .unwrap_or(inferred);
        Ok(file_info(url, title, probe.and_then(|p| p.content_length)))
    }

    async fn download(
        &self,
        info: &MediaInfo,
        opts: &DownloadOptions,
        progress: mpsc::Sender<ProgressUpdate>,
    ) -> anyhow::Result<DownloadResult> {
        let _ = progress.send(ProgressUpdate::percent(0.0)).await;

        let file_url = info
            .available_qualities
            .first()
            .map(|q| q.url.as_str())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| anyhow!("No URL available"))?;

        let filename = crate::core::conflict::sanitize_windows_reserved(&info.title);
        let filename = if filename.is_empty() {
            filename_from_url(file_url)
        } else {
            filename
        };
        let policy = opts.conflict_policy.unwrap_or_default();
        let output_path = match crate::core::conflict::resolve_output_path(
            opts.output_dir.join(&filename),
            policy,
        ) {
            crate::core::conflict::ConflictResolution::SkipExisting(existing) => {
                let bytes = tokio::fs::metadata(&existing)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                let _ = progress.send(ProgressUpdate::percent(100.0)).await;
                return Ok(DownloadResult {
                    file_path: existing,
                    file_size_bytes: bytes,
                    duration_seconds: 0.0,
                    torrent_id: None,
                });
            }
            crate::core::conflict::ConflictResolution::UsePath(p) => p,
        };

        let jar =
            crate::core::cookie_parser::load_extension_cookies_for_url(file_url).or_else(|| {
                opts.referer
                    .as_deref()
                    .and_then(crate::core::cookie_parser::load_extension_cookies_for_url)
            });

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
        http_client::inject_ua_header(&mut headers, opts.user_agent.as_deref());

        let bytes = if jar.is_some() || crate::core::redirect::has_sensitive_headers(&headers) {
            let mut builder = direct_client_builder(opts.user_agent.as_deref());
            if let Some(jar) = jar {
                builder = builder.cookie_provider(jar);
            }
            direct_downloader::download_direct_from_builder(
                builder,
                file_url,
                &output_path,
                progress.clone(),
                headers,
                Some(&opts.cancel_token),
                opts.pause_flag.clone(),
                opts.preserve_last_modified,
            )
            .await?
        } else {
            direct_downloader::download_direct_with_options(
                &shared_direct_client(opts.user_agent.as_deref())?,
                file_url,
                &output_path,
                progress.clone(),
                Some(headers),
                Some(&opts.cancel_token),
                opts.pause_flag.clone(),
                opts.preserve_last_modified,
            )
            .await?
        };
        let (output_path, bytes) =
            crate::core::ytdlp::finish_direct_video(output_path, bytes, Some(&progress)).await;

        Ok(DownloadResult {
            file_path: output_path,
            file_size_bytes: bytes,
            duration_seconds: 0.0,
            torrent_id: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_probes_and_redirects_require_public_http_targets() {
        assert!(can_probe(
            &"https://example.org/file?part=3".parse().unwrap()
        ));
        for url in [
            "file:///report.pdf",
            "http://localhost/",
            "http://server.local/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "https://user@example.org/",
        ] {
            assert!(!can_probe(&url.parse().unwrap()), "{url}");
        }
    }

    #[test]
    fn a_finished_file_with_the_same_name_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let wanted = dir.path().join("report.pdf");
        assert_eq!(free_output_path(wanted.clone()), wanted);

        std::fs::write(&wanted, b"first").unwrap();
        let second = dir.path().join("report (2).pdf");
        assert_eq!(free_output_path(wanted.clone()), second);

        std::fs::write(&second, b"second").unwrap();
        assert_eq!(free_output_path(wanted), dir.path().join("report (3).pdf"));
    }

    #[test]
    fn unknown_extension_is_the_only_case_worth_probing() {
        assert!(has_unknown_extension(
            "https://nbg1-speed.hetzner.com/100MB.xyz"
        ));
        assert!(has_unknown_extension(
            "https://example.com/files/blob.abc123"
        ));
        assert!(!has_unknown_extension("https://example.com/index.html"));
        assert!(!has_unknown_extension("https://example.com/video.mp4"));
        assert!(!has_unknown_extension("https://example.com/archive.zip"));
        assert!(!has_unknown_extension("https://example.com/watch?v=abc"));
        assert!(!has_unknown_extension("https://example.com/"));
        assert!(!has_unknown_extension("ftp://example.com/a.xyz"));
    }

    #[test]
    fn an_endpoint_that_can_serve_a_file_is_probed() {
        for ext in ["aspx", "php", "jsp", "do", "action"] {
            let url = format!("https://example.com/get/download.{ext}?id=1");
            assert!(has_unknown_extension(&url), "{url}");
            assert!(name_needs_server(&url), "{url}");
        }
        assert!(!name_needs_server("https://example.com/setup.exe"));
        assert!(!has_unknown_extension("https://example.com/feed.json"));
    }

    #[test]
    fn a_name_from_outside_is_only_a_name() {
        for (raw, safe) in [
            ("OfficeSetup.exe", "OfficeSetup.exe"),
            ("..\\..\\Startup\\run.exe", "run.exe"),
            ("../../etc/passwd", "passwd"),
            ("C:\\Users\\me\\report.pdf", "report.pdf"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("a<b>:\"c|?*.zip", "abc.zip"),
            ("photo\u{202e}gpj.exe", "photogpj.exe"),
            ("ends with a dot.", "ends with a dot"),
        ] {
            assert_eq!(safe_name(raw).as_deref(), Some(safe), "{raw}");
        }
        for raw in ["", "..", "/", "  "] {
            assert_eq!(safe_name(raw), None, "{raw}");
        }
    }

    #[test]
    fn the_name_the_browser_gives_wins_over_the_address() {
        let url = "https://example.com/c2r/download.aspx?platform=x64";
        let info = info_named_by_browser(url, Some("OfficeSetup.exe"), Some(7)).unwrap();
        assert_eq!(info.title, "OfficeSetup.exe");
        assert_eq!(info.file_size_bytes, Some(7));
        assert_eq!(info.available_qualities[0].url, url);
        assert!(info_named_by_browser(url, Some("download.aspx"), None).is_none());
        assert!(info_named_by_browser(url, None, None).is_none());
    }

    #[test]
    fn probe_decides_by_content_type_and_size() {
        assert!(probe_says_direct_file(
            Some("application/octet-stream"),
            Some(104_857_600),
            None
        ));
        assert!(probe_says_direct_file(None, Some(5 * 1024 * 1024), None));
        assert!(probe_says_direct_file(
            Some("application/octet-stream"),
            Some(10),
            Some("x.bin")
        ));
        assert!(!probe_says_direct_file(
            Some("text/html; charset=utf-8"),
            Some(50_000_000),
            None
        ));
        assert!(!probe_says_direct_file(
            Some("application/octet-stream"),
            Some(1000),
            None
        ));
        assert!(!probe_says_direct_file(None, None, None));
    }
}
