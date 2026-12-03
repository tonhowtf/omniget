use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;

const PROXY_CAP: usize = 256;
const PROXY_TTL: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone)]
struct ProxyEntry {
    url: String,
    mime: Option<String>,
    created: Instant,
}

pub struct MediaProxyStore {
    entries: Mutex<HashMap<String, ProxyEntry>>,
    order: Mutex<VecDeque<String>>,
    http: reqwest::Client,
}

impl Default for MediaProxyStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaProxyStore {
    pub fn new() -> Self {
        let http = omniget_core::core::http_client::apply_global_proxy(
            reqwest::Client::builder()
                .no_gzip()
                .no_brotli()
                .no_deflate()
                .connect_timeout(Duration::from_secs(10))
                .pool_idle_timeout(Duration::from_secs(60)),
        )
        .build()
        .unwrap_or_default();
        Self {
            entries: Mutex::new(HashMap::new()),
            order: Mutex::new(VecDeque::new()),
            http,
        }
    }

    pub fn register(&self, url: String, mime: Option<String>) -> Result<String, String> {
        if !is_allowed_media_url(&url) {
            return Err("upstream host is not allowed for media proxy".to_string());
        }
        let mut buf = [0u8; 24];
        rand::Rng::fill_bytes(&mut rand::rng(), &mut buf);
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf);

        let mut map = self.entries.lock().map_err(|_| "proxy store poisoned")?;
        let mut order = self.order.lock().map_err(|_| "proxy order poisoned")?;
        while map.len() >= PROXY_CAP {
            if let Some(old) = order.pop_front() {
                map.remove(&old);
            } else {
                break;
            }
        }
        map.insert(
            token.clone(),
            ProxyEntry {
                url,
                mime,
                created: Instant::now(),
            },
        );
        order.push_back(token.clone());
        Ok(token)
    }

    fn lookup(&self, token: &str) -> Option<ProxyEntry> {
        let mut map = self.entries.lock().ok()?;
        let entry = map.get(token)?.clone();
        if entry.created.elapsed() > PROXY_TTL {
            map.remove(token);
            return None;
        }
        Some(entry)
    }

    pub async fn stream(&self, token: &str, req_headers: &HeaderMap) -> Response {
        let Some(entry) = self.lookup(token) else {
            return (
                StatusCode::NOT_FOUND,
                "media stream token expired or unknown",
            )
                .into_response();
        };

        let mut upstream_req = self.http.get(&entry.url);
        if let Some(range) = req_headers.get(header::RANGE) {
            upstream_req = upstream_req.header(header::RANGE, range);
        }

        let upstream = match upstream_req.send().await {
            Ok(r) => r,
            Err(e) => {
                return (
                    StatusCode::BAD_GATEWAY,
                    format!("upstream stream failed: {e}"),
                )
                    .into_response();
            }
        };

        let status =
            StatusCode::from_u16(upstream.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        let mut resp_headers = HeaderMap::new();
        for name in [
            header::CONTENT_TYPE,
            header::CONTENT_LENGTH,
            header::CONTENT_RANGE,
            header::ACCEPT_RANGES,
        ] {
            if let Some(v) = upstream.headers().get(&name) {
                resp_headers.insert(name, v.clone());
            }
        }
        if !resp_headers.contains_key(header::CONTENT_TYPE) {
            if let Some(ref mime) = entry.mime {
                if let Ok(hv) = HeaderValue::from_str(mime) {
                    resp_headers.insert(header::CONTENT_TYPE, hv);
                }
            }
        }
        if !resp_headers.contains_key(header::ACCEPT_RANGES) {
            resp_headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        }

        let body = Body::from_stream(upstream.bytes_stream());
        let mut resp = Response::new(body);
        *resp.status_mut() = status;
        *resp.headers_mut() = resp_headers;
        resp
    }
}

pub fn is_allowed_media_url(raw: &str) -> bool {
    let Ok(parsed) = url::Url::parse(raw) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let h = host.to_ascii_lowercase();
    h == "googlevideo.com"
        || h.ends_with(".googlevideo.com")
        || h == "youtube.com"
        || h.ends_with(".youtube.com")
        || h == "ytimg.com"
        || h.ends_with(".ytimg.com")
        || h == "ggpht.com"
        || h.ends_with(".ggpht.com")
        || h == "googleusercontent.com"
        || h.ends_with(".googleusercontent.com")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_youtube_media_hosts_and_blocks_ssrf() {
        assert!(is_allowed_media_url(
            "https://rr1---sn-abc.googlevideo.com/videoplayback?id=1"
        ));
        assert!(is_allowed_media_url(
            "https://i.ytimg.com/vi/abc/hqdefault.jpg"
        ));
        assert!(!is_allowed_media_url(
            "http://127.0.0.1:47740/api/v1/health"
        ));
        assert!(!is_allowed_media_url(
            "https://169.254.169.254/latest/meta-data"
        ));
        assert!(!is_allowed_media_url("https://evilgooglevideo.com/x"));
        assert!(!is_allowed_media_url("file:///etc/passwd"));
    }

    #[test]
    fn registers_and_looks_up_allowed_url() {
        let store = MediaProxyStore::new();
        let token = store
            .register(
                "https://rr1---sn-test.googlevideo.com/videoplayback".into(),
                Some("audio/webm".into()),
            )
            .expect("register allowed url");
        let entry = store.lookup(&token).expect("lookup token");
        assert_eq!(entry.mime.as_deref(), Some("audio/webm"));
        assert!(store
            .register("http://127.0.0.1/secret".into(), None)
            .is_err());
    }
}
