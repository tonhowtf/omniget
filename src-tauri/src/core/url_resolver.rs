use std::sync::Arc;

use omniget_core::core::registry::PlatformRegistry;
use omniget_core::platforms::{direct_file, Platform, PlatformDownloader};

pub struct Resolved {
    pub downloader: Arc<dyn PlatformDownloader>,
    pub platform_name: String,
}

pub fn normalize_input_url(raw: &str) -> String {
    let trimmed = raw.trim();
    let unwrapped = omniget_core::core::wrapped_links::unwrap_link(trimmed)
        .unwrap_or_else(|| trimmed.to_string());
    let candidate = unwrapped.trim();
    if omniget_core::platforms::is_bare_info_hash(candidate) {
        return format!("magnet:?xt=urn:btih:{candidate}");
    }
    if let Some(arxiv_url) = omniget_core::platforms::arxiv::normalize_arxiv_input(candidate) {
        return arxiv_url;
    }
    candidate.to_string()
}

pub fn classify_mime_platform(content_type: Option<&str>) -> Option<&'static str> {
    let ct = content_type?.to_ascii_lowercase();
    if ct.contains("application/x-bittorrent") {
        return Some("magnet");
    }
    if ct.contains("mpegurl") || ct.contains("dash+xml") {
        return Some("generic");
    }
    None
}

pub async fn resolve_downloader(registry: &PlatformRegistry, url: &str) -> Option<Resolved> {
    let normalized = normalize_input_url(url);
    let url = normalized.as_str();
    if omniget_core::core::platform_optout::is_opted_out(url) {
        return None;
    }
    if omniget_core::core::vimeo_playlist::is_vimeo_playlist_json_url(url) {
        if let Some(downloader) = registry.find_by_name("generic") {
            return Some(Resolved {
                downloader,
                platform_name: "generic".to_string(),
            });
        }
    }
    let platform = Platform::from_url(url);
    if platform.is_none() {
        let is_http = url::Url::parse(url)
            .map(|u| matches!(u.scheme(), "http" | "https"))
            .unwrap_or(false);
        if is_http {
            if let Ok(Some(probe)) = tokio::time::timeout(
                std::time::Duration::from_secs(5),
                direct_file::probe_file(url),
            )
            .await
            {
                if let Some(mime_platform) = classify_mime_platform(probe.content_type.as_deref()) {
                    if let Some(downloader) = registry.find_by_name(mime_platform) {
                        return Some(Resolved {
                            downloader,
                            platform_name: mime_platform.to_string(),
                        });
                    }
                }
                if direct_file::probe_says_direct_file(
                    probe.content_type.as_deref(),
                    probe.content_length,
                    probe.filename.as_deref(),
                ) {
                    if let Some(downloader) = registry.find_by_name("direct_file") {
                        return Some(Resolved {
                            downloader,
                            platform_name: "direct_file".to_string(),
                        });
                    }
                }
            } else if direct_file::looks_like_direct_file(url).await {
                if let Some(downloader) = registry.find_by_name("direct_file") {
                    return Some(Resolved {
                        downloader,
                        platform_name: "direct_file".to_string(),
                    });
                }
            }
        }
    }
    let downloader = registry.find_platform(url)?;
    let platform_name = platform_label(platform.map(|p| p.to_string()), downloader.name());
    Some(Resolved {
        downloader,
        platform_name,
    })
}

fn platform_label(platform: Option<String>, downloader: &str) -> String {
    platform.unwrap_or_else(|| match downloader {
        "gallery" => "gallery".to_string(),
        "arxiv" => "arxiv".to_string(),
        "huggingface" => "huggingface".to_string(),
        "github" => "github".to_string(),
        _ => "generic".to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallery_hosts_keep_the_gallery_label() {
        assert_eq!(platform_label(None, "gallery"), "gallery");
        assert_eq!(platform_label(None, "generic"), "generic");
        assert_eq!(platform_label(Some("youtube".into()), "youtube"), "youtube");
    }

    #[test]
    fn normalizes_bare_info_hash_and_arxiv_id_and_mime() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        assert_eq!(
            normalize_input_url(hash),
            format!("magnet:?xt=urn:btih:{hash}")
        );
        assert_eq!(
            normalize_input_url("1706.03762"),
            "https://arxiv.org/abs/1706.03762"
        );
        assert_eq!(
            classify_mime_platform(Some("application/x-bittorrent")),
            Some("magnet")
        );
        assert_eq!(
            classify_mime_platform(Some("application/vnd.apple.mpegurl")),
            Some("generic")
        );
        assert_eq!(
            classify_mime_platform(Some("application/dash+xml")),
            Some("generic")
        );
        assert_eq!(classify_mime_platform(Some("text/html")), None);
    }
}
