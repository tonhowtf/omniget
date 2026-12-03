use std::time::Duration;

use anyhow::anyhow;
use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::core::conflict::{resolve_output_path, sanitize_windows_reserved, ConflictResolution};
use crate::core::{direct_downloader, http_client, http_fetcher};
use crate::models::media::{DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality};
use crate::models::progress::ProgressUpdate;
use crate::platforms::traits::PlatformDownloader;

const GITHUB_CDN_HOSTS: &[&str] = &[
    "codeload.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "raw.githubusercontent.com",
    "gist.githubusercontent.com",
];

pub struct GitHubReleaseDownloader;

impl Default for GitHubReleaseDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl GitHubReleaseDownloader {
    pub fn new() -> Self {
        Self
    }
}

pub fn is_github_download_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" && parsed.scheme() != "http" {
        return false;
    }
    let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
        return false;
    };
    if GITHUB_CDN_HOSTS.contains(&host.as_str()) {
        return true;
    }
    if host != "github.com" && host != "www.github.com" {
        return false;
    }
    let path = parsed.path();
    path.contains("/releases/download/")
        || path.contains("/releases/latest/download/")
        || path.contains("/archive/")
        || path.contains("/raw/")
}

pub fn build_mirror_url(mirror_prefix: &str, github_url: &str) -> Option<String> {
    let prefix = mirror_prefix.trim().trim_end_matches('/');
    if prefix.is_empty() || (!prefix.starts_with("https://") && !prefix.starts_with("http://")) {
        return None;
    }
    Some(format!("{}/{}", prefix, github_url))
}

pub fn sanitize_proxy_headers(
    headers: Option<&reqwest::header::HeaderMap>,
) -> Option<reqwest::header::HeaderMap> {
    let mut map = headers?.clone();
    map.remove(reqwest::header::AUTHORIZATION);
    map.remove(reqwest::header::COOKIE);
    map.remove(reqwest::header::PROXY_AUTHORIZATION);
    Some(map)
}

fn filename_from_github_url(url: &str) -> String {
    url::Url::parse(url)
        .ok()
        .and_then(|u| {
            let last = u.path().rsplit('/').next()?.to_string();
            if last.is_empty() {
                return None;
            }
            Some(
                urlencoding::decode(&last)
                    .map(|d| d.to_string())
                    .unwrap_or(last),
            )
        })
        .map(|s| sanitize_windows_reserved(&s))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "github-download".to_string())
}

fn build_client(opts: Option<&DownloadOptions>) -> anyhow::Result<reqwest::Client> {
    let mut builder = http_client::apply_global_proxy(reqwest::Client::builder())
        .connect_timeout(Duration::from_secs(20));
    if let Some(ua) = opts.and_then(|o| o.user_agent.as_deref()) {
        builder = builder.user_agent(ua);
    }
    Ok(builder.build()?)
}

#[async_trait]
impl PlatformDownloader for GitHubReleaseDownloader {
    fn name(&self) -> &str {
        "github"
    }

    fn can_handle(&self, url: &str) -> bool {
        is_github_download_url(url)
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        let client = build_client(None)?;
        let probe = http_fetcher::probe_remote(&client, url, None, Duration::from_secs(10))
            .await
            .ok();
        let filename = probe
            .as_ref()
            .and_then(|p| p.filename.clone())
            .map(|n| sanitize_windows_reserved(&n))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| filename_from_github_url(url));
        let file_size_bytes = probe.as_ref().and_then(|p| p.content_length);

        Ok(MediaInfo {
            title: filename,
            author: "GitHub".to_string(),
            platform: "github".to_string(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![VideoQuality {
                label: "original".to_string(),
                width: 0,
                height: 0,
                url: url.to_string(),
                format: "github".to_string(),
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
        let url = info
            .available_qualities
            .first()
            .map(|q| q.url.as_str())
            .filter(|u| !u.is_empty())
            .ok_or_else(|| anyhow!("Missing GitHub URL"))?;

        let client = build_client(Some(opts))?;
        let filename = sanitize_windows_reserved(&info.title);
        let wanted = opts.output_dir.join(if filename.is_empty() {
            filename_from_github_url(url)
        } else {
            filename
        });
        let policy = opts.conflict_policy.unwrap_or_default();
        let output_path = match resolve_output_path(wanted, policy) {
            ConflictResolution::SkipExisting(existing) => {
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
            ConflictResolution::UsePath(p) => p,
        };

        let mut headers = reqwest::header::HeaderMap::new();
        if let Some(ref hdrs) = opts.extra_headers {
            for (k, v) in hdrs {
                if let (Ok(hn), Ok(hv)) = (
                    reqwest::header::HeaderName::from_bytes(k.as_bytes()),
                    reqwest::header::HeaderValue::from_str(v),
                ) {
                    headers.insert(hn, hv);
                }
            }
        }
        http_client::inject_ua_header(&mut headers, opts.user_agent.as_deref());

        let bytes = direct_downloader::download_direct_with_options(
            &client,
            url,
            &output_path,
            progress.clone(),
            (!headers.is_empty()).then_some(headers),
            Some(&opts.cancel_token),
            opts.pause_flag.clone(),
            opts.preserve_last_modified,
        )
        .await?;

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
    fn identifies_github_release_raw_archive_and_cdn_urls() {
        assert!(is_github_download_url(
            "https://github.com/owner/repo/releases/download/v1.0.0/app.dmg"
        ));
        assert!(is_github_download_url(
            "https://github.com/owner/repo/releases/latest/download/app.AppImage"
        ));
        assert!(is_github_download_url(
            "https://github.com/owner/repo/archive/refs/heads/main.zip"
        ));
        assert!(is_github_download_url(
            "https://raw.githubusercontent.com/owner/repo/main/README.md"
        ));
        assert!(!is_github_download_url("https://github.com/owner/repo"));
        assert!(!is_github_download_url(
            "https://github.com/owner/repo/issues/1"
        ));
    }

    #[test]
    fn strips_credentials_before_using_third_party_mirrors() {
        let mut h = reqwest::header::HeaderMap::new();
        h.insert(
            reqwest::header::AUTHORIZATION,
            reqwest::header::HeaderValue::from_static("Bearer secret"),
        );
        h.insert(
            reqwest::header::COOKIE,
            reqwest::header::HeaderValue::from_static("session=xyz"),
        );
        h.insert(
            reqwest::header::USER_AGENT,
            reqwest::header::HeaderValue::from_static("OmniGet"),
        );
        let cleaned = sanitize_proxy_headers(Some(&h)).unwrap();
        assert!(cleaned.get(reqwest::header::AUTHORIZATION).is_none());
        assert!(cleaned.get(reqwest::header::COOKIE).is_none());
        assert_eq!(cleaned.get(reqwest::header::USER_AGENT).unwrap(), "OmniGet");
    }
}
