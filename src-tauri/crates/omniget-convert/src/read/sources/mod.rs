pub mod archive_org;
pub mod declarative;
pub mod directory;
pub mod googlebooks;
pub mod gutendex;
pub mod mangadex;
pub mod mangaplus;
pub mod openlibrary;
pub mod standardebooks;
pub mod suwayomi;

use serde::{Deserialize, Serialize};

pub const USER_AGENT: &str = concat!(
    "OmniGet/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/tonhowtf/omniget)"
);

pub fn client() -> reqwest::Client {
    omniget_core::core::http_client::apply_global_proxy(
        reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(std::time::Duration::from_secs(30)),
    )
    .build()
    .unwrap_or_default()
}

pub const BOT_CHECK: &str = "BOT_CHECK: this site blocks apps and asks for a check in the browser";

pub(crate) fn unreachable(e: reqwest::Error) -> String {
    omniget_core::core::errors::full_chain(&e.without_url())
}

pub fn is_bot_check(html: &str) -> bool {
    let head: String = html.chars().take(20_000).collect::<String>().to_lowercase();
    let title = head
        .split_once("<title")
        .and_then(|(_, rest)| rest.split_once('>'))
        .and_then(|(_, rest)| rest.split_once("</title"))
        .map(|(title, _)| title.trim())
        .unwrap_or_default();
    omniget_core::core::global_dl::page::is_cloudflare_title(title)
        || title == "ddos-guard"
        || head.contains("window._cf_chl_opt")
        || head.contains("captcha-delivery.com")
}

pub(crate) async fn read_page(resp: reqwest::Response, from: &str) -> Result<String, String> {
    let status = resp.status();
    if resp.headers().contains_key("cf-mitigated") {
        return Err(BOT_CHECK.into());
    }
    let text = resp.text().await.map_err(unreachable)?;
    if is_bot_check(&text) {
        return Err(BOT_CHECK.into());
    }
    if !status.is_success() {
        return Err(format!("{status} from {from}"));
    }
    Ok(text)
}

pub async fn get_json<T: serde::de::DeserializeOwned>(
    client: &reqwest::Client,
    url: &str,
) -> Result<T, String> {
    let mut last_err = String::new();
    let mut retry_after_ms: Option<u64> = None;
    for attempt in 0..3 {
        if attempt > 0 {
            let wait = retry_after_ms
                .take()
                .unwrap_or(500 * (1u64 << (attempt - 1)))
                .min(30_000);
            tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        }
        match client.get(url).send().await {
            Ok(r) if r.status().is_success() => {
                return r.json().await.map_err(|e| e.to_string());
            }
            Ok(r) => {
                let status = r.status();
                if status.as_u16() == 429 || status.as_u16() == 503 {
                    retry_after_ms = r
                        .headers()
                        .get(reqwest::header::RETRY_AFTER)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.trim().parse::<u64>().ok())
                        .map(|secs| secs.saturating_mul(1000));
                }
                last_err = format!("{status} from {url}");
                if matches!(status.as_u16(), 400 | 401 | 403 | 404 | 410) {
                    return Err(last_err);
                }
            }
            Err(e) => {
                last_err = unreachable(e);
            }
        }
    }
    Err(last_err)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Hit {
    pub source: String,
    pub key: String,
    pub title: String,
    pub authors: Vec<String>,
    pub cover: Option<String>,
    pub summary: String,
    pub language: String,
    pub year: Option<i32>,
    pub subjects: Vec<String>,
    pub kind: String,
    pub downloads: Vec<Download>,
    pub url: String,
    pub extra: serde_json::Value,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Download {
    pub url: String,
    pub format: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Page {
    pub hits: Vec<Hit>,
    pub total: Option<u64>,
    pub next: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RemoteChapter {
    pub key: String,
    pub title: String,
    pub number: Option<f64>,
    pub volume: Option<f64>,
    pub language: String,
    pub scanlator: String,
    pub published: Option<i64>,
    pub pages: Option<u32>,
    pub external_url: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct RemotePage {
    pub url: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xor_key: Option<String>,
}

#[cfg(test)]
mod bot_check_tests {
    use super::*;

    fn answer(status: u16, body: &str) -> reqwest::Response {
        http::Response::builder()
            .status(status)
            .body(body.to_string())
            .unwrap()
            .into()
    }

    #[tokio::test]
    async fn a_page_that_asks_for_a_check_is_not_an_empty_result() {
        let check = "<html><head><title>Just a moment...</title></head><body></body></html>";
        for status in [200, 403, 503] {
            let error = read_page(answer(status, check), "x").await.unwrap_err();
            assert!(error.starts_with("BOT_CHECK"), "{error}");
        }
        assert!(is_bot_check("<script>window._cf_chl_opt={}</script>"));
        assert!(is_bot_check("<title>DDoS-Guard</title>"));
    }

    #[tokio::test]
    async fn an_ordinary_page_is_read() {
        let page = "<title>Comics</title><p>Just a moment in time</p><script src=/cdn-cgi/challenge-platform/scripts/jsd/main.js></script>";
        assert_eq!(read_page(answer(200, page), "x").await.unwrap(), page);
        let error = read_page(answer(404, "gone"), "the site")
            .await
            .unwrap_err();
        assert_eq!(error, "404 Not Found from the site");
    }

    #[tokio::test]
    async fn a_site_out_of_reach_says_why() {
        let error = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get("http://127.0.0.1:1/private?key=1")
            .send()
            .await
            .map(|_| ())
            .map_err(unreachable)
            .unwrap_err();
        assert!(error.contains("error sending request"), "{error}");
        assert!(error.to_lowercase().contains("refused"), "{error}");
        assert!(!error.contains("key=1"));
    }
}
