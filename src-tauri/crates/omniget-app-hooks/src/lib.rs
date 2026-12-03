use std::future::Future;
use std::io::SeekFrom;
use std::pin::Pin;
use std::sync::OnceLock;

use axum::{
    body::Body,
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
};
use base64::Engine as _;
use omniget_core::models::settings::AppSettings;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

pub trait AppHooks: Send + Sync + 'static {
    fn mcp_ask_first(&self) -> bool;
    fn browser_show(
        &self,
        url: Option<String>,
        force: Option<bool>,
    ) -> BoxFuture<Result<Value, String>>;
    fn reveal_file(&self, path: String) -> BoxFuture<Result<(), String>>;
    fn load_settings(&self) -> AppSettings;
}

static HOOKS: OnceLock<&'static dyn AppHooks> = OnceLock::new();

pub fn install(hooks: &'static dyn AppHooks) {
    let _ = HOOKS.set(hooks);
}

pub fn mcp_ask_first() -> bool {
    HOOKS.get().is_some_and(|h| h.mcp_ask_first())
}

pub async fn browser_show(url: Option<String>, force: Option<bool>) -> Result<Value, String> {
    let Some(h) = HOOKS.get() else {
        return Err("desktop hooks not installed".into());
    };
    h.browser_show(url, force).await
}

pub async fn reveal_file(path: String) -> Result<(), String> {
    let Some(h) = HOOKS.get() else {
        return Err("desktop hooks not installed".into());
    };
    h.reveal_file(path).await
}

pub fn load_settings() -> AppSettings {
    HOOKS.get().map(|h| h.load_settings()).unwrap_or_default()
}

pub fn generate_token() -> String {
    let mut buf = [0u8; 32];
    rand::Rng::fill_bytes(&mut rand::rng(), &mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

fn parse_range(h: &str, len: u64) -> Option<(u64, u64)> {
    let spec = h.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    let (start, end) = if a.is_empty() {
        let n: u64 = b.parse().ok()?;
        (len.saturating_sub(n), len.saturating_sub(1))
    } else {
        let s: u64 = a.parse().ok()?;
        let e = if b.is_empty() {
            len.saturating_sub(1)
        } else {
            b.parse::<u64>().ok()?.min(len.saturating_sub(1))
        };
        (s, e)
    };
    (start <= end && start < len).then_some((start, end))
}

pub async fn serve_file(path: &str, mime: &str, headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let len = match file.metadata().await {
        Ok(m) => m.len(),
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| parse_range(h, len));
    let (start, end, code) = match range {
        Some((s, e)) => (s, e, StatusCode::PARTIAL_CONTENT),
        None => (0, len.saturating_sub(1), StatusCode::OK),
    };
    if headers.contains_key(header::RANGE) && range.is_none() && len > 0 {
        let mut r = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
        r.headers_mut().insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!("bytes */{len}"))
                .unwrap_or(HeaderValue::from_static("")),
        );
        return r;
    }
    if file.seek(SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let count = if len == 0 { 0 } else { end - start + 1 };
    let body = Body::from_stream(tokio_util::io::ReaderStream::new(file.take(count)));
    let mut resp = Response::new(body);
    *resp.status_mut() = code;
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(count));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if code == StatusCode::PARTIAL_CONTENT {
        if let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{len}")) {
            h.insert(header::CONTENT_RANGE, v);
        }
    }
    resp
}

pub mod test_env {
    use std::sync::{Mutex, MutexGuard, OnceLock};

    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();

    pub struct EnvGuard {
        _guard: MutexGuard<'static, ()>,
        previous: std::cell::RefCell<Vec<(String, Option<String>)>>,
    }

    impl EnvGuard {
        pub fn acquire() -> Self {
            let guard = LOCK
                .get_or_init(|| Mutex::new(()))
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Self {
                _guard: guard,
                previous: std::cell::RefCell::new(Vec::new()),
            }
        }

        pub fn set(&self, key: &str, value: Option<&str>) {
            self.previous
                .borrow_mut()
                .push((key.to_string(), std::env::var(key).ok()));
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for (key, value) in self.previous.borrow().iter().rev() {
                match value {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}
