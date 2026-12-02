use std::time::Duration;

use anyhow::anyhow;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::core::conflict::{resolve_output_path, sanitize_windows_reserved, ConflictResolution};
use crate::core::{direct_downloader, http_client};
use crate::models::media::{DownloadOptions, DownloadResult, MediaInfo, MediaType, VideoQuality};
use crate::models::progress::ProgressUpdate;
use crate::platforms::traits::PlatformDownloader;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HuggingFaceRef {
    pub host: String,
    pub kind: String,
    pub repo_id: String,
    pub revision: String,
    pub file_path: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct HfApiResponse {
    #[serde(default)]
    sha: Option<String>,
    #[serde(default)]
    gated: serde_json::Value,
    #[serde(default)]
    siblings: Vec<HfSibling>,
}

#[derive(Debug, Clone, Deserialize)]
struct HfSibling {
    rfilename: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    lfs: Option<HfLfs>,
}

#[derive(Debug, Clone, Deserialize)]
struct HfLfs {
    #[serde(default)]
    size: Option<u64>,
}

pub struct HuggingFaceDownloader;

impl Default for HuggingFaceDownloader {
    fn default() -> Self {
        Self::new()
    }
}

impl HuggingFaceDownloader {
    pub fn new() -> Self {
        Self
    }
}

pub fn parse_huggingface_url(raw: &str) -> Option<HuggingFaceRef> {
    let parsed = url::Url::parse(raw.trim()).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    if host != "huggingface.co" && host != "www.huggingface.co" && host != "hf-mirror.com" {
        return None;
    }
    let segments: Vec<&str> = parsed.path().split('/').filter(|s| !s.is_empty()).collect();
    if segments.len() < 2 {
        return None;
    }

    if segments[0] == "papers" {
        return None;
    }

    let (kind, idx) = match segments[0] {
        "datasets" => ("datasets", 1usize),
        "spaces" => ("spaces", 1usize),
        "models" => ("models", 1usize),
        _ => ("models", 0usize),
    };

    if segments.len() < idx + 2 {
        return None;
    }
    let repo_id = format!("{}/{}", segments[idx], segments[idx + 1]);
    let rest = &segments[idx + 2..];

    let (revision, file_path) =
        if rest.len() >= 2 && matches!(rest[0], "resolve" | "blob" | "raw" | "tree") {
            let rev = rest[1].to_string();
            let fp = if rest.len() > 2 && rest[0] != "tree" {
                Some(rest[2..].join("/"))
            } else {
                None
            };
            (rev, fp)
        } else {
            ("main".to_string(), None)
        };

    Some(HuggingFaceRef {
        host: if host == "www.huggingface.co" {
            "huggingface.co".to_string()
        } else {
            host
        },
        kind: kind.to_string(),
        repo_id,
        revision,
        file_path,
    })
}

pub fn build_resolve_url(
    host: &str,
    kind: &str,
    repo_id: &str,
    sha: &str,
    file_path: &str,
) -> String {
    match kind {
        "datasets" => format!(
            "https://{}/datasets/{}/resolve/{}/{}",
            host, repo_id, sha, file_path
        ),
        "spaces" => format!(
            "https://{}/spaces/{}/resolve/{}/{}",
            host, repo_id, sha, file_path
        ),
        _ => format!("https://{}/{}/resolve/{}/{}", host, repo_id, sha, file_path),
    }
}

fn is_gated(val: &serde_json::Value) -> bool {
    match val {
        serde_json::Value::Bool(b) => *b,
        serde_json::Value::String(s) => !s.is_empty() && s != "false",
        _ => false,
    }
}

fn build_client(token: Option<&str>, no_redirect: bool) -> anyhow::Result<reqwest::Client> {
    let mut builder = http_client::apply_global_proxy(reqwest::Client::builder())
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(60));
    if no_redirect {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if let Some(t) = token.filter(|s| !s.trim().is_empty()) {
        let mut headers = reqwest::header::HeaderMap::new();
        if let Ok(v) = reqwest::header::HeaderValue::from_str(&format!("Bearer {}", t.trim())) {
            headers.insert(reqwest::header::AUTHORIZATION, v);
        }
        builder = builder.default_headers(headers);
    }
    Ok(builder.build()?)
}

fn hf_token_from_env() -> Option<String> {
    std::env::var("HF_TOKEN")
        .or_else(|_| std::env::var("HUGGING_FACE_HUB_TOKEN"))
        .ok()
        .filter(|s| !s.trim().is_empty())
}

async fn resolve_effective_host(
    hf: &HuggingFaceRef,
    sha: &str,
    sample_file: &str,
    token: Option<&str>,
) -> String {
    if hf.host == "huggingface.co" || token.is_none() {
        return hf.host.clone();
    }
    let Ok(client) = build_client(token, true) else {
        return hf.host.clone();
    };
    let probe_url = build_resolve_url(&hf.host, &hf.kind, &hf.repo_id, sha, sample_file);
    if let Ok(resp) = client.head(&probe_url).send().await {
        if let Some(loc) = resp
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
        {
            if loc.contains("huggingface.co") {
                return "huggingface.co".to_string();
            }
        }
    }
    hf.host.clone()
}

#[async_trait]
impl PlatformDownloader for HuggingFaceDownloader {
    fn name(&self) -> &str {
        "huggingface"
    }

    fn can_handle(&self, url: &str) -> bool {
        parse_huggingface_url(url).is_some_and(|r| r.file_path.is_some())
    }

    async fn get_media_info(&self, url: &str) -> anyhow::Result<MediaInfo> {
        let hf = parse_huggingface_url(url).ok_or_else(|| anyhow!("Not a HuggingFace URL"))?;
        let token = hf_token_from_env();
        let client = build_client(token.as_deref(), false)?;

        let api_url = format!(
            "https://{}/api/{}/{}/revision/{}?blobs=true",
            hf.host, hf.kind, hf.repo_id, hf.revision
        );
        let resp = client.get(&api_url).send().await?;
        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(anyhow!(
                "HuggingFace repository {} requires authentication (set HF_TOKEN or accept repository terms)",
                hf.repo_id
            ));
        }
        if !status.is_success() {
            return Err(anyhow!("HuggingFace API returned HTTP {}", status));
        }
        let meta: HfApiResponse = resp.json().await?;
        let sha = meta.sha.unwrap_or_else(|| hf.revision.clone());

        let target_path = hf
            .file_path
            .clone()
            .or_else(|| meta.siblings.first().map(|s| s.rfilename.clone()))
            .ok_or_else(|| anyhow!("No downloadable file in HuggingFace repository"))?;

        let matched_sibling = meta.siblings.iter().find(|s| s.rfilename == target_path);
        let size = matched_sibling.and_then(|s| s.lfs.as_ref().and_then(|l| l.size).or(s.size));

        if is_gated(&meta.gated) && token.is_none() {
            return Err(anyhow!(
                "HuggingFace repository {} is gated; configure HF_TOKEN after accepting access terms",
                hf.repo_id
            ));
        }

        let effective_host =
            resolve_effective_host(&hf, &sha, &target_path, token.as_deref()).await;
        let resolve_url =
            build_resolve_url(&effective_host, &hf.kind, &hf.repo_id, &sha, &target_path);

        let filename = target_path
            .rsplit('/')
            .next()
            .map(sanitize_windows_reserved)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "model.bin".to_string());

        Ok(MediaInfo {
            title: filename,
            author: hf.repo_id,
            platform: "huggingface".to_string(),
            duration_seconds: None,
            thumbnail_url: None,
            available_qualities: vec![VideoQuality {
                label: sha.chars().take(8).collect(),
                width: 0,
                height: 0,
                url: resolve_url,
                format: "huggingface".to_string(),
            }],
            media_type: MediaType::File,
            file_size_bytes: size,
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
            .ok_or_else(|| anyhow!("Missing HuggingFace resolve URL"))?;

        let token = hf_token_from_env();
        let client = build_client(token.as_deref(), false)?;
        let filename = sanitize_windows_reserved(&info.title);
        let wanted = opts.output_dir.join(if filename.is_empty() {
            "download.bin".to_string()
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

        let bytes = direct_downloader::download_direct_with_options(
            &client,
            file_url,
            &output_path,
            progress.clone(),
            None,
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
    fn parses_models_datasets_spaces_and_skips_papers() {
        let model = parse_huggingface_url(
            "https://huggingface.co/Qwen/Qwen2.5-7B-GGUF/blob/main/qwen2.5-7b-q4_k_m.gguf",
        )
        .unwrap();
        assert_eq!(model.kind, "models");
        assert_eq!(model.repo_id, "Qwen/Qwen2.5-7B-GGUF");
        assert_eq!(model.revision, "main");
        assert_eq!(model.file_path.as_deref(), Some("qwen2.5-7b-q4_k_m.gguf"));

        let dataset = parse_huggingface_url(
            "https://hf-mirror.com/datasets/openai/gsm8k/resolve/abc123/main/test.parquet",
        )
        .unwrap();
        assert_eq!(dataset.host, "hf-mirror.com");
        assert_eq!(dataset.kind, "datasets");
        assert_eq!(dataset.repo_id, "openai/gsm8k");
        assert_eq!(dataset.revision, "abc123");
        assert_eq!(dataset.file_path.as_deref(), Some("main/test.parquet"));

        assert!(parse_huggingface_url("https://huggingface.co/papers/1706.03762").is_none());
    }

    #[test]
    fn builds_commit_pinned_resolve_urls() {
        assert_eq!(
            build_resolve_url(
                "huggingface.co",
                "models",
                "org/model",
                "deadbeef",
                "weights.gguf"
            ),
            "https://huggingface.co/org/model/resolve/deadbeef/weights.gguf"
        );
        assert_eq!(
            build_resolve_url(
                "huggingface.co",
                "datasets",
                "org/ds",
                "deadbeef",
                "a/b.parquet"
            ),
            "https://huggingface.co/datasets/org/ds/resolve/deadbeef/a/b.parquet"
        );
    }
}
