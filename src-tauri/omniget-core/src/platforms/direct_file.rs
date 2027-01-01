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
        .map(|name| sanitize_filename::sanitize(&name))
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "download".to_string())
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

const PROBE_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(600);

type CachedRemoteProbe = (
    std::time::Instant,
    Option<crate::core::http_fetcher::RemoteProbe>,
);

fn direct_probe_cache(
) -> &'static std::sync::Mutex<std::collections::HashMap<String, CachedRemoteProbe>> {
    static CACHE: std::sync::OnceLock<
        std::sync::Mutex<std::collections::HashMap<String, CachedRemoteProbe>>,
    > = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn cached_probe(url: &str) -> Option<Option<crate::core::http_fetcher::RemoteProbe>> {
    let cache = direct_probe_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache
        .get(url)
        .filter(|(at, _)| at.elapsed() < PROBE_CACHE_TTL)
        .map(|(_, probe)| probe.clone())
}

fn store_probe(
    url: &str,
    started: std::time::Instant,
    probe: Option<crate::core::http_fetcher::RemoteProbe>,
) {
    let mut cache = direct_probe_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    cache.retain(|_, (at, _)| at.elapsed() < PROBE_CACHE_TTL);
    // A concurrent probe that started earlier must not overwrite a fresher cached result.
    if cache.get(url).is_some_and(|(at, _)| *at >= started) {
        return;
    }
    cache.insert(url.to_string(), (started, probe));
}

pub async fn probe_file(url: &str) -> Option<crate::core::http_fetcher::RemoteProbe> {
    let target = url::Url::parse(url).ok().filter(can_probe)?;
    // Reuse the routing probe in get_media_info instead of issuing a second HEAD (#591).
    if let Some(probe) = cached_probe(url) {
        return probe;
    }
    let started = std::time::Instant::now();
    let client = shared_probe_client()?;
    let probe = crate::core::http_fetcher::probe_remote_with_options(
        &client,
        target.as_str(),
        None,
        std::time::Duration::from_secs(8),
        true,
    )
    .await
    .ok();
    store_probe(url, started, probe.clone());
    probe
}

const PAGE_EXTENSIONS: &[&str] = &[
    "html", "htm", "php", "asp", "aspx", "jsp", "jspx", "xhtml", "shtml", "cgi", "do", "action",
    "xml", "json", "js", "css", "rss", "atom",
];

// WHY: dynamic endpoints (download.aspx?...) serve the real file via Content-Disposition,
// so their URL extension looks like a page even though the response is a binary attachment (#591).
const DYNAMIC_ENDPOINT_EXTENSIONS: &[&str] = &[
    "asp", "aspx", "ashx", "axd", "jsp", "jspx", "cgi", "do", "action", "php",
];

fn is_dynamic_endpoint_name(name: &str) -> bool {
    name.rsplit('.')
        .next()
        .is_some_and(|ext| DYNAMIC_ENDPOINT_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

// WHY: is_direct_media_url searches the whole path for substrings like ".mp4", so
// /files/video.mp4/download.aspx would be misclassified as direct media (#591).
// Scope the exclusion to the final path segment only.
fn is_direct_media_basename(last_segment: &str) -> bool {
    crate::platforms::generic_ytdlp::is_direct_media_url(&format!(
        "https://example.invalid/{last_segment}"
    ))
    .is_some()
}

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
    if DYNAMIC_ENDPOINT_EXTENSIONS.contains(&ext) {
        // Worth probing: the real filename comes from the Content-Disposition header,
        // not from the URL. The probe itself rejects real pages by content type.
        return !is_direct_media_basename(last);
    }
    if PAGE_EXTENSIONS.contains(&ext) {
        return false;
    }
    if crate::platforms::is_direct_file_url(url_str) {
        return false;
    }
    !is_direct_media_basename(last)
}

fn is_page_content_type(ct: &str) -> bool {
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
    // #591: an explicit Content-Disposition attachment filename is authoritative even
    // when the dynamic endpoint is mislabeled text/html (e.g. /export.php).
    if filename.is_some_and(|n| !n.trim().is_empty()) {
        return true;
    }
    if content_type.map(is_page_content_type).unwrap_or(false) {
        return false;
    }
    content_length.unwrap_or(0) >= DIRECT_FILE_MIN_BYTES
}

fn select_direct_file_title(inferred: &str, probe_filename: Option<&str>) -> String {
    probe_filename
        .map(sanitize_filename::sanitize)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| inferred.to_string())
}

pub async fn looks_like_direct_file(url: &str) -> bool {
    if !has_unknown_extension(url) {
        return false;
    }
    let hit = match cached_probe(url) {
        Some(probe) => probe
            .map(|p| {
                probe_says_direct_file(
                    p.content_type.as_deref(),
                    p.content_length,
                    p.filename.as_deref(),
                )
            })
            .unwrap_or(false),
        None => {
            match tokio::time::timeout(std::time::Duration::from_secs(5), probe_file(url)).await {
                Ok(Some(p)) => probe_says_direct_file(
                    p.content_type.as_deref(),
                    p.content_length,
                    p.filename.as_deref(),
                ),
                _ => false,
            }
        }
    };
    tracing::debug!("[direct_file] probe direct_file={}", hit);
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
        let (title, file_size_bytes) =
            if inferred != "download" && !is_dynamic_endpoint_name(&inferred) {
                // Skip redundant HEAD RTT when the URL already yields a concrete filename; Connection 0 probes live.
                (inferred, None)
            } else {
                let probe = probe_file(url).await;
                let title = select_direct_file_title(
                    &inferred,
                    probe.as_ref().and_then(|p| p.filename.as_deref()),
                );
                (title, probe.as_ref().and_then(|p| p.content_length))
            };

        Ok(MediaInfo {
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
        })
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

    // #591: dynamic endpoints serve a real file via Content-Disposition even though the
    // URL extension looks like a page, so they must reach the probe like unknown extensions.
    #[test]
    fn dynamic_download_endpoints_are_worth_probing() {
        assert!(has_unknown_extension(
            "https://c2rsetup.officeapps.live.com/c2r/download.aspx?ProductreleaseID=O365ProPlusRetail&platform=x64&language=en-us&version=O16GA"
        ));
        assert!(has_unknown_extension("https://example.com/get.php?id=1"));
        assert!(has_unknown_extension("https://example.com/download.jsp"));
        assert!(has_unknown_extension(
            "https://example.com/handler.ashx?id=1"
        ));
        assert!(has_unknown_extension("https://example.com/script.axd?id=1"));
        // #591: a media extension in a parent segment must not mask the dynamic endpoint.
        assert!(has_unknown_extension(
            "https://example.com/files/video.mp4/download.aspx?id=1"
        ));
        assert!(has_unknown_extension(
            "https://example.com/files/video.mp4/download.xyz"
        ));
        assert!(!has_unknown_extension("https://example.com/index.html"));
        assert!(!has_unknown_extension("https://example.com/data.json"));
        assert!(!has_unknown_extension(
            "https://example.com/files/video.mp4/download.mp4"
        ));
    }

    #[test]
    fn dynamic_endpoint_names_still_probe_instead_of_trusting_the_url() {
        assert!(is_dynamic_endpoint_name("download.aspx"));
        assert!(is_dynamic_endpoint_name("file.JSP"));
        assert!(is_dynamic_endpoint_name("get.ashx"));
        assert!(is_dynamic_endpoint_name("resource.axd"));
        assert!(!is_dynamic_endpoint_name("OfficeSetup.exe"));
        assert!(!is_dynamic_endpoint_name("archive.zip"));
        assert!(!is_dynamic_endpoint_name("download"));
        assert!(!is_dynamic_endpoint_name("no_ext"));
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
        // #591: an explicit attachment filename outranks text/html on dynamic endpoints.
        assert!(probe_says_direct_file(
            Some("text/html; charset=utf-8"),
            None,
            Some("report.xlsx")
        ));
        assert!(!probe_says_direct_file(
            Some("text/html; charset=utf-8"),
            Some(50_000_000),
            None
        ));
        assert!(!probe_says_direct_file(
            Some("text/html"),
            None,
            Some("   ")
        ));
        assert!(!probe_says_direct_file(
            Some("application/octet-stream"),
            Some(1000),
            None
        ));
        assert!(!probe_says_direct_file(None, None, None));
    }

    #[test]
    fn direct_file_title_prefers_sanitized_probe_filename_and_falls_back_to_url() {
        assert_eq!(
            select_direct_file_title("download.aspx", Some("OfficeSetup.exe")),
            "OfficeSetup.exe"
        );
        let safe = select_direct_file_title("download.php", Some("../evil/report.pdf"));
        assert!(!safe.contains('/') && !safe.contains('\\') && safe.ends_with("report.pdf"));
        assert_eq!(select_direct_file_title("download", None), "download");
        assert_eq!(select_direct_file_title("blob.xyz", Some("")), "blob.xyz");
    }

    #[tokio::test]
    async fn concrete_url_title_and_plain_html_rejection_work_offline() {
        let info = DirectFileDownloader::new()
            .get_media_info("https://example.com/files/archive.zip")
            .await
            .unwrap();
        assert_eq!(info.title, "archive.zip");
        assert_eq!(info.file_size_bytes, None);

        assert!(!has_unknown_extension("https://example.com/index.html"));
        assert!(!looks_like_direct_file("https://example.com/index.html").await);
        assert!(!probe_says_direct_file(
            Some("text/html; charset=utf-8"),
            Some(2 * 1024 * 1024),
            None
        ));
    }

    #[test]
    fn concurrent_probe_cache_never_overwrites_a_fresher_result() {
        let older = std::time::Instant::now();
        let newer = older + std::time::Duration::from_millis(1);
        store_probe(
            "https://example.com/get.php?id=cache-race",
            newer,
            Some(crate::core::http_fetcher::RemoteProbe {
                content_length: Some(42),
                accept_ranges: false,
                content_type: None,
                filename: Some("fresh.bin".into()),
                last_modified: None,
                etag: None,
                final_url: None,
                method: "HEAD",
            }),
        );
        store_probe("https://example.com/get.php?id=cache-race", older, None);
        let cached = cached_probe("https://example.com/get.php?id=cache-race")
            .flatten()
            .unwrap();
        assert_eq!(cached.filename.as_deref(), Some("fresh.bin"));
    }
}
