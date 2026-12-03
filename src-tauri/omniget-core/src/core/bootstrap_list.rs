use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

const DEFAULT_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapSourceStatus {
    pub url: String,
    pub count: usize,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct BootstrapList {
    cache_path: PathBuf,
    sources: Vec<String>,
    bundled: Vec<String>,
    max_age: Duration,
}

impl BootstrapList {
    pub fn new(cache_dir: &Path, name: &str, sources: Vec<String>, bundled: Vec<String>) -> Self {
        Self {
            cache_path: cache_dir.join(format!("{}.txt", sanitize_filename::sanitize(name))),
            sources,
            bundled,
            max_age: DEFAULT_MAX_AGE,
        }
    }

    pub fn with_max_age(mut self, max_age: Duration) -> Self {
        self.max_age = max_age;
        self
    }

    pub fn load_cached_or_bundled(&self) -> Vec<String> {
        if let Ok(text) = std::fs::read_to_string(&self.cache_path) {
            let items = parse_lines(&text);
            if !items.is_empty() {
                return items;
            }
        }
        dedup_items(self.bundled.iter().map(|s| s.as_str()))
    }

    pub fn is_stale(&self) -> bool {
        let Ok(meta) = std::fs::metadata(&self.cache_path) else {
            return true;
        };
        let Ok(modified) = meta.modified() else {
            return true;
        };
        SystemTime::now()
            .duration_since(modified)
            .map(|age| age >= self.max_age)
            .unwrap_or(true)
    }

    pub async fn get_items(&self, client: &reqwest::Client) -> Vec<String> {
        if !self.is_stale() {
            let cached = self.load_cached_or_bundled();
            if !cached.is_empty() {
                return cached;
            }
        }
        let (items, _) = self.refresh(client).await;
        if items.is_empty() {
            self.load_cached_or_bundled()
        } else {
            items
        }
    }

    pub async fn refresh(
        &self,
        client: &reqwest::Client,
    ) -> (Vec<String>, Vec<BootstrapSourceStatus>) {
        let mut combined = Vec::new();
        let mut seen = HashSet::new();
        let mut statuses = Vec::with_capacity(self.sources.len());

        for src in &self.sources {
            match fetch_source_lines(client, src).await {
                Ok(lines) => {
                    let mut added = 0usize;
                    for line in lines {
                        if seen.insert(line.clone()) {
                            combined.push(line);
                            added += 1;
                        }
                    }
                    statuses.push(BootstrapSourceStatus {
                        url: src.clone(),
                        count: added,
                        ok: true,
                        error: None,
                    });
                }
                Err(err) => {
                    statuses.push(BootstrapSourceStatus {
                        url: src.clone(),
                        count: 0,
                        ok: false,
                        error: Some(err),
                    });
                }
            }
        }

        if combined.is_empty() {
            return (self.load_cached_or_bundled(), statuses);
        }

        for fallback in &self.bundled {
            let trimmed = fallback.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
                combined.push(trimmed.to_string());
            }
        }

        if let Some(parent) = self.cache_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }
        let mut tmp = self.cache_path.as_os_str().to_owned();
        tmp.push(".tmp");
        let tmp_path = PathBuf::from(tmp);
        let body = combined.join("\n");
        if tokio::fs::write(&tmp_path, body.as_bytes()).await.is_ok() {
            let _ = tokio::fs::rename(&tmp_path, &self.cache_path).await;
        }

        (combined, statuses)
    }
}

async fn fetch_source_lines(client: &reqwest::Client, url: &str) -> Result<Vec<String>, String> {
    let resp = tokio::time::timeout(FETCH_TIMEOUT, client.get(url).send())
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    if resp
        .content_length()
        .is_some_and(|n| n as usize > MAX_BODY_BYTES)
    {
        return Err("response too large".to_string());
    }
    let bytes = tokio::time::timeout(FETCH_TIMEOUT, resp.bytes())
        .await
        .map_err(|_| "body timeout".to_string())?
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BODY_BYTES {
        return Err("response too large".to_string());
    }
    let text = String::from_utf8_lossy(&bytes);
    Ok(parse_lines(&text))
}

pub fn parse_lines(text: &str) -> Vec<String> {
    dedup_items(
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#')),
    )
}

fn dedup_items<'a, I: Iterator<Item = &'a str>>(iter: I) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in iter {
        let trimmed = item.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_deduplicates_lines_ignoring_comments() {
        let text = "\n# comment\nudp://a:80/announce\n\nudp://b:80/announce\nudp://a:80/announce\n";
        assert_eq!(
            parse_lines(text),
            vec!["udp://a:80/announce", "udp://b:80/announce"]
        );
    }

    #[test]
    fn falls_back_to_bundled_when_no_cache_exists() {
        let dir = tempfile::tempdir().unwrap();
        let list = BootstrapList::new(
            dir.path(),
            "trackers",
            vec![],
            vec![
                "udp://one:80".into(),
                "udp://one:80".into(),
                "udp://two:80".into(),
            ],
        );
        assert!(list.is_stale());
        assert_eq!(
            list.load_cached_or_bundled(),
            vec!["udp://one:80", "udp://two:80"]
        );
    }

    #[tokio::test]
    async fn refreshes_from_http_source_and_caches_atomically() {
        let body = b"udp://fresh1:80/announce\n# skip\nudp://fresh2:80/announce\n".to_vec();
        let (base, _log) = crate::core::http_fetcher::test_server::spawn(move |_, _| {
            crate::core::http_fetcher::test_server::Reply::new(200, body.clone())
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let list = BootstrapList::new(
            dir.path(),
            "trackers_test",
            vec![format!("{base}/trackers.txt")],
            vec!["udp://bundled:80/announce".into()],
        );
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let (items, statuses) = list.refresh(&client).await;
        assert_eq!(statuses.len(), 1);
        assert!(statuses[0].ok);
        assert_eq!(
            items,
            vec![
                "udp://fresh1:80/announce",
                "udp://fresh2:80/announce",
                "udp://bundled:80/announce"
            ]
        );
        assert!(!list.is_stale());
        assert_eq!(list.load_cached_or_bundled(), items);
    }
}
