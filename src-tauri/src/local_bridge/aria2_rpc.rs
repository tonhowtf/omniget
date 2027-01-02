use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use axum::{
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
use tokio::net::TcpListener;
use tokio::sync::{watch, Mutex};
use tower_http::cors::{AllowOrigin, Any, CorsLayer};

use crate::core::queue::{emit_queue_state_from_state, QueueItemInfo, QueueStatus};
use crate::AppState;

const ARIA2_BODY_LIMIT: usize = 2 * 1024 * 1024;
const ARIA2_COMPAT_VERSION: &str = "1.37.0";
const MAX_SUBCALLS: usize = 64;

struct RunningServer {
    port: u16,
    secret: String,
    shutdown: watch::Sender<bool>,
}

static SERVER: std::sync::OnceLock<Mutex<Option<RunningServer>>> = std::sync::OnceLock::new();

fn server_slot() -> &'static Mutex<Option<RunningServer>> {
    SERVER.get_or_init(|| Mutex::new(None))
}

#[derive(Clone)]
struct Aria2State {
    app: AppHandle,
    secret: Arc<String>,
}

pub async fn sync(app: &AppHandle, enabled: bool, port: u16, secret: String) {
    let mut guard = server_slot().lock().await;
    if !enabled || secret.trim().is_empty() {
        if let Some(running) = guard.take() {
            let _ = running.shutdown.send(true);
            tracing::info!("[aria2-rpc] stopped");
        }
        if enabled {
            tracing::warn!("[aria2-rpc] refusing to bind without a non-empty secret");
        }
        return;
    }

    omniget_core::core::llm::cli_runtime::session::register_secret_value(&secret);
    let port = if port < 1024 { 16800 } else { port };
    if let Some(running) = guard.as_ref() {
        if running.port == port && running.secret == secret {
            return;
        }
    }
    if let Some(prev) = guard.take() {
        let _ = prev.shutdown.send(true);
    }

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = match TcpListener::bind(addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::warn!("[aria2-rpc] failed to bind 127.0.0.1:{port}: {e}");
            return;
        }
    };

    let (tx, mut rx) = watch::channel(false);
    let state = Aria2State {
        app: app.clone(),
        secret: Arc::new(secret.clone()),
    };
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _| {
            is_allowed_origin(origin)
        }))
        .allow_methods([Method::POST, Method::OPTIONS])
        .allow_headers(Any);
    let router = Router::new()
        .route(
            "/jsonrpc",
            post(handle_jsonrpc).layer(DefaultBodyLimit::max(ARIA2_BODY_LIMIT)),
        )
        .with_state(state)
        .layer(cors);

    tracing::info!("[aria2-rpc] listening on http://127.0.0.1:{port}/jsonrpc");
    tokio::spawn(async move {
        let serve = axum::serve(listener, router).with_graceful_shutdown(async move {
            let _ = rx.wait_for(|v| *v).await;
        });
        if let Err(e) = serve.await {
            tracing::warn!("[aria2-rpc] server exited: {e}");
        }
    });

    *guard = Some(RunningServer {
        port,
        secret,
        shutdown: tx,
    });
}

fn rpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn rpc_err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        },
    })
}

fn is_allowed_origin(origin: &HeaderValue) -> bool {
    let Ok(raw) = origin.to_str() else {
        return false;
    };
    if raw.starts_with("chrome-extension://")
        || raw.starts_with("moz-extension://")
        || raw.starts_with("safari-web-extension://")
        || raw == "tauri://localhost"
        || raw == "http://tauri.localhost"
        || raw == "https://tauri.localhost"
    {
        return true;
    }
    url::Url::parse(raw).ok().is_some_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
            && u.username().is_empty()
    })
}

fn request_origin_and_host_allowed(headers: &HeaderMap) -> bool {
    let host = headers
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let valid_host = super::is_loopback_host(host);
    let valid_origin = match headers.get(header::ORIGIN) {
        None => true,
        Some(v) => is_allowed_origin(v),
    };
    valid_host && valid_origin
}

fn canonicalize_deepest(path: &Path) -> Option<PathBuf> {
    let mut existing = path.to_path_buf();
    let mut tail = Vec::new();
    while existing.symlink_metadata().is_err() {
        let name = existing.file_name()?.to_os_string();
        tail.push(name);
        existing = existing.parent()?.to_path_buf();
    }
    let mut canonical = std::fs::canonicalize(&existing).ok()?;
    for seg in tail.into_iter().rev() {
        canonical.push(seg);
    }
    Some(canonical)
}

pub fn resolve_aria2_output_dir(
    requested: Option<&str>,
    default_dir: &Path,
) -> Result<String, (i64, String)> {
    let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(default_dir.to_string_lossy().into_owned());
    };
    if raw.contains('\0') {
        return Err((-32602, "Invalid output directory".to_string()));
    }
    let path = Path::new(raw);
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err((
            -32602,
            "Output directory must be inside default download directory".to_string(),
        ));
    }
    let base = canonicalize_deepest(default_dir)
        .ok_or_else(|| (-32602, "Default download directory is invalid".to_string()))?;
    let resolved = canonicalize_deepest(path)
        .ok_or_else(|| (-32602, "Output directory is invalid".to_string()))?;
    if !resolved.starts_with(&base) {
        return Err((
            -32602,
            "Output directory outside allowed download directory".to_string(),
        ));
    }
    Ok(resolved.to_string_lossy().into_owned())
}

pub fn check_secret<'a>(params: &'a [Value], expected: &str) -> Option<&'a [Value]> {
    if expected.trim().is_empty() {
        return None;
    }
    let first = params.first().and_then(Value::as_str)?;
    let provided = first.strip_prefix("token:")?;
    if constant_time_eq::constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        Some(&params[1..])
    } else {
        None
    }
}

pub fn sanitize_aria2_out(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('\0')
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return None;
    }
    let path = Path::new(trimmed);
    let mut filename = None;
    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                if filename.is_some() {
                    return None;
                }
                filename = Some(seg.to_string_lossy().into_owned());
            }
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
            Component::CurDir => {}
        }
    }
    let name = filename?;
    if name == "." || name == ".." {
        return None;
    }
    let safe = sanitize_filename::sanitize(&name);
    (!safe.is_empty()).then_some(safe)
}

pub fn parse_aria2_headers(opts: &serde_json::Map<String, Value>) -> HashMap<String, String> {
    let mut headers = HashMap::new();
    let mut insert_line = |line: &str| {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if !key.is_empty()
                && !key.contains('\r')
                && !key.contains('\n')
                && !val.contains('\r')
                && !val.contains('\n')
            {
                headers.insert(key.to_string(), val.to_string());
            }
        }
    };

    if let Some(raw) = opts.get("header") {
        match raw {
            Value::String(s) => insert_line(s),
            Value::Array(items) => {
                for item in items {
                    if let Some(s) = item.as_str() {
                        insert_line(s);
                    }
                }
            }
            _ => {}
        }
    }
    if let Some(ua) = opts.get("user-agent").and_then(Value::as_str) {
        if !ua.trim().is_empty() {
            headers
                .entry("User-Agent".to_string())
                .or_insert_with(|| ua.trim().to_string());
        }
    }
    if let Some(referer) = opts.get("referer").and_then(Value::as_str) {
        if !referer.trim().is_empty() {
            headers
                .entry("Referer".to_string())
                .or_insert_with(|| referer.trim().to_string());
        }
    }
    headers
}

fn gid_from_id(id: u64) -> String {
    format!("{id:016x}")
}

fn id_from_gid(gid: &str) -> Option<u64> {
    let trimmed = gid.trim();
    if trimmed.len() == 16 && trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
        u64::from_str_radix(trimmed, 16).ok()
    } else {
        trimmed
            .parse::<u64>()
            .ok()
            .or_else(|| u64::from_str_radix(trimmed, 16).ok())
    }
}

fn item_to_aria2_status(item: &QueueItemInfo) -> Value {
    let status = match &item.status {
        QueueStatus::Active | QueueStatus::Seeding => "active",
        QueueStatus::Queued => "waiting",
        QueueStatus::Paused => "paused",
        QueueStatus::Complete { success: true } => "complete",
        QueueStatus::Complete { success: false } | QueueStatus::Error { .. } => "error",
    };
    let error_msg = match &item.status {
        QueueStatus::Error { message, .. } => Some(message.as_str()),
        _ => None,
    };
    let total = item.total_bytes.or(item.file_size_bytes).unwrap_or(0);
    let completed = if matches!(item.status, QueueStatus::Complete { success: true }) {
        total.max(item.downloaded_bytes)
    } else {
        item.downloaded_bytes
    };
    let file_path = item.file_path.clone().unwrap_or_default();
    let dir = Path::new(&file_path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();

    json!({
        "gid": gid_from_id(item.id),
        "status": status,
        "totalLength": total.to_string(),
        "completedLength": completed.to_string(),
        "uploadLength": "0",
        "downloadSpeed": (item.speed_bytes_per_sec.max(0.0) as u64).to_string(),
        "uploadSpeed": "0",
        "dir": dir,
        "files": [{
            "index": "1",
            "path": file_path,
            "length": total.to_string(),
            "completedLength": completed.to_string(),
            "selected": "true",
            "uris": [{ "uri": item.url, "status": "used" }],
        }],
        "errorMessage": error_msg,
    })
}

async fn handle_jsonrpc(
    State(state): State<Aria2State>,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Response {
    if !request_origin_and_host_allowed(&headers) {
        tracing::warn!("[aria2-rpc] rejected request with disallowed Host or Origin");
        return (
            StatusCode::FORBIDDEN,
            Json(rpc_err(Value::Null, 1, "Forbidden origin or host")),
        )
            .into_response();
    }
    let mut budget = MAX_SUBCALLS;
    let mut throttled = false;
    match payload {
        Value::Array(calls) => {
            if calls.is_empty() {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(rpc_err(Value::Null, -32600, "Empty batch")),
                )
                    .into_response();
            }
            let mut results = Vec::with_capacity(MAX_SUBCALLS);
            for call in calls.into_iter().take(MAX_SUBCALLS) {
                results.push(dispatch_single(&state, call, &mut budget, &mut throttled).await);
            }
            (StatusCode::OK, Json(Value::Array(results))).into_response()
        }
        Value::Object(_) => {
            let res = dispatch_single(&state, payload, &mut budget, &mut throttled).await;
            (StatusCode::OK, Json(res)).into_response()
        }
        _ => (
            StatusCode::BAD_REQUEST,
            Json(rpc_err(Value::Null, -32600, "Invalid Request")),
        )
            .into_response(),
    }
}

fn claim_subcalls(budget: &mut usize, requested: usize) -> (usize, bool) {
    let allowed = (*budget).min(requested);
    *budget -= allowed;
    (allowed, requested > allowed)
}

fn should_throttle_auth(throttled: &mut bool) -> bool {
    if *throttled {
        false
    } else {
        *throttled = true;
        true
    }
}

async fn dispatch_single(
    state: &Aria2State,
    call: Value,
    budget: &mut usize,
    throttled: &mut bool,
) -> Value {
    let id = call.get("id").cloned().unwrap_or(Value::Null);
    let Some(method) = call.get("method").and_then(Value::as_str) else {
        return rpc_err(id, -32600, "Missing method");
    };
    let params = call
        .get("params")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    if method == "system.multicall" {
        let Some(subcalls) = params.first().and_then(Value::as_array) else {
            return rpc_err(id, -32602, "system.multicall expects an array");
        };
        let (allowed, truncated) = claim_subcalls(budget, subcalls.len());
        let mut out = Vec::with_capacity(allowed + usize::from(truncated));
        for sub in subcalls.iter().take(allowed) {
            let sub_method = sub
                .get("methodName")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let sub_params = sub
                .get("params")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let res = dispatch_method(state, sub_method, &sub_params, throttled).await;
            match res {
                Ok(v) => out.push(json!([v])),
                Err((code, msg)) => out.push(json!({ "code": code, "message": msg })),
            }
        }
        if truncated {
            out.push(json!({ "code": -32600, "message": "Subcall limit exceeded" }));
        }
        return rpc_ok(id, Value::Array(out));
    }

    let (allowed, _) = claim_subcalls(budget, 1);
    if allowed == 0 {
        return rpc_err(id, -32600, "Subcall limit exceeded");
    }

    match dispatch_method(state, method, &params, throttled).await {
        Ok(v) => rpc_ok(id, v),
        Err((code, msg)) => rpc_err(id, code, msg),
    }
}

async fn dispatch_method(
    state: &Aria2State,
    method: &str,
    raw_params: &[Value],
    throttled: &mut bool,
) -> Result<Value, (i64, String)> {
    let Some(params) = check_secret(raw_params, &state.secret) else {
        if should_throttle_auth(throttled) {
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        return Err((1, "Unauthorized".to_string()));
    };

    match method {
        "aria2.getVersion" => Ok(json!({
            "version": ARIA2_COMPAT_VERSION,
            "enabledFeatures": ["BitTorrent", "HTTPS", "Message Digest", "OmniGet"],
        })),
        "aria2.getGlobalOption" => {
            let settings = crate::storage::config::load_settings(&state.app);
            Ok(json!({
                "dir": settings.download.default_output_dir.to_string_lossy(),
                "max-concurrent-downloads": settings.advanced.max_concurrent_downloads.to_string(),
                "max-overall-download-limit": settings.download.speed_limit,
                "split": settings.advanced.max_concurrent_segments.to_string(),
            }))
        }
        "aria2.getGlobalStat" => {
            let app_state = state.app.state::<AppState>();
            let items = {
                let q = app_state.download_queue.lock().await;
                q.get_state()
            };
            let active = items
                .iter()
                .filter(|i| matches!(i.status, QueueStatus::Active | QueueStatus::Seeding))
                .count();
            let waiting = items
                .iter()
                .filter(|i| matches!(i.status, QueueStatus::Queued | QueueStatus::Paused))
                .count();
            let stopped = items
                .iter()
                .filter(|i| {
                    matches!(
                        i.status,
                        QueueStatus::Complete { .. } | QueueStatus::Error { .. }
                    )
                })
                .count();
            let speed: f64 = items
                .iter()
                .filter(|i| i.status == QueueStatus::Active)
                .map(|i| i.speed_bytes_per_sec)
                .sum();
            Ok(json!({
                "downloadSpeed": (speed.max(0.0) as u64).to_string(),
                "uploadSpeed": "0",
                "numActive": active.to_string(),
                "numWaiting": waiting.to_string(),
                "numStopped": stopped.to_string(),
                "numStoppedTotal": stopped.to_string(),
            }))
        }
        "aria2.addUri" => {
            let uris = params
                .first()
                .and_then(Value::as_array)
                .ok_or_else(|| (-32602, "Expected URIs array".to_string()))?;
            let raw_url = uris
                .iter()
                .find_map(Value::as_str)
                .map(str::trim)
                .filter(|u| !u.is_empty())
                .ok_or_else(|| (-32602, "Empty URI list".to_string()))?;

            let url = crate::core::url_resolver::normalize_input_url(raw_url);
            let url = crate::external_url::normalize_external_url(&url).unwrap_or(url);
            if !crate::external_url::is_external_url(&url) {
                return Err((1, "Invalid URI".to_string()));
            }
            omniget_core::core::platform_optout::ensure_allowed(&url).map_err(|e| (1, e))?;

            let opts = params.get(1).and_then(Value::as_object);
            let settings = crate::storage::config::load_settings(&state.app);
            let requested_dir = opts.and_then(|o| o.get("dir")).and_then(Value::as_str);
            let output_dir =
                resolve_aria2_output_dir(requested_dir, &settings.download.default_output_dir)?;
            if let Err(err) = crate::core::path_limits::validate_output_dir(&output_dir) {
                return Err((1, format!("Output directory invalid: {}", err.current)));
            }

            let out_name = opts
                .and_then(|o| o.get("out"))
                .and_then(Value::as_str)
                .map(|raw| {
                    sanitize_aria2_out(raw).ok_or_else(|| {
                        (
                            -32602,
                            "Invalid output filename (path traversal rejected)".to_string(),
                        )
                    })
                })
                .transpose()?;
            let headers = opts.map(parse_aria2_headers).unwrap_or_default();
            let referer = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("referer"))
                .map(|(_, v)| v.clone());
            let user_agent = headers
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
                .map(|(_, v)| v.clone());
            let extra_headers = (!headers.is_empty()).then_some(headers);

            let app_state = state.app.state::<AppState>();
            let resolved = crate::core::url_resolver::resolve_downloader(&app_state.registry, &url)
                .await
                .ok_or_else(|| (1, "No downloader available for URI".to_string()))?;
            let ytdlp_path = crate::core::ytdlp::find_ytdlp_cached().await;

            let mut download_id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            let title = out_name.unwrap_or_else(|| crate::core::flight_recorder::redact_url(&url));

            let snapshot = {
                let mut q = app_state.download_queue.lock().await;
                download_id = q.next_available_id(download_id);
                q.enqueue(
                    download_id,
                    url,
                    resolved.platform_name,
                    title,
                    output_dir,
                    None,
                    None,
                    None,
                    referer,
                    extra_headers,
                    None,
                    user_agent,
                    None,
                    None,
                    None,
                    resolved.downloader,
                    ytdlp_path,
                    false,
                    None,
                    None,
                    None,
                    None,
                    None,
                );
                q.get_state()
            };
            emit_queue_state_from_state(&state.app, snapshot);
            tokio::spawn(crate::core::queue::try_start_next(
                state.app.clone(),
                app_state.download_queue.clone(),
            ));

            Ok(Value::String(gid_from_id(download_id)))
        }
        "aria2.tellActive" => {
            let app_state = state.app.state::<AppState>();
            let items = {
                let q = app_state.download_queue.lock().await;
                crate::core::queue::redacted_for_display(q.get_state())
            };
            let active: Vec<Value> = items
                .iter()
                .filter(|i| matches!(i.status, QueueStatus::Active | QueueStatus::Seeding))
                .map(item_to_aria2_status)
                .collect();
            Ok(Value::Array(active))
        }
        "aria2.tellWaiting" => {
            let offset = params.first().and_then(Value::as_u64).unwrap_or(0) as usize;
            let num = params.get(1).and_then(Value::as_u64).unwrap_or(100) as usize;
            let app_state = state.app.state::<AppState>();
            let items = {
                let q = app_state.download_queue.lock().await;
                crate::core::queue::redacted_for_display(q.get_state())
            };
            let waiting: Vec<Value> = items
                .iter()
                .filter(|i| matches!(i.status, QueueStatus::Queued | QueueStatus::Paused))
                .skip(offset)
                .take(num)
                .map(item_to_aria2_status)
                .collect();
            Ok(Value::Array(waiting))
        }
        "aria2.tellStopped" => {
            let offset = params.first().and_then(Value::as_u64).unwrap_or(0) as usize;
            let num = params.get(1).and_then(Value::as_u64).unwrap_or(100) as usize;
            let app_state = state.app.state::<AppState>();
            let items = {
                let q = app_state.download_queue.lock().await;
                crate::core::queue::redacted_for_display(q.get_state())
            };
            let stopped: Vec<Value> = items
                .iter()
                .filter(|i| {
                    matches!(
                        i.status,
                        QueueStatus::Complete { .. } | QueueStatus::Error { .. }
                    )
                })
                .skip(offset)
                .take(num)
                .map(item_to_aria2_status)
                .collect();
            Ok(Value::Array(stopped))
        }
        "aria2.pause" | "aria2.forcePause" => {
            let gid = params
                .first()
                .and_then(Value::as_str)
                .ok_or_else(|| (-32602, "Missing gid".to_string()))?;
            let id = id_from_gid(gid).ok_or_else(|| (1, "Invalid gid".to_string()))?;
            let app_state = state.app.state::<AppState>();
            let (snapshot, tid) = {
                let mut q = app_state.download_queue.lock().await;
                if !q.pause(id) {
                    return Err((1, "Download cannot be paused".to_string()));
                }
                let tid = q
                    .items
                    .iter()
                    .find(|i| i.id == id)
                    .and_then(|i| i.torrent_id);
                (q.get_state(), tid)
            };
            if let Some(tid) = tid {
                let session = { app_state.torrent_session.lock().await.as_ref().cloned() };
                if let Some(session) = session {
                    if let Some(h) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                        let _ = session.pause(&h).await;
                    }
                }
            }
            emit_queue_state_from_state(&state.app, snapshot);
            Ok(Value::String(gid_from_id(id)))
        }
        "aria2.unpause" => {
            let gid = params
                .first()
                .and_then(Value::as_str)
                .ok_or_else(|| (-32602, "Missing gid".to_string()))?;
            let id = id_from_gid(gid).ok_or_else(|| (1, "Invalid gid".to_string()))?;
            let app_state = state.app.state::<AppState>();
            let (snapshot, tid) = {
                let mut q = app_state.download_queue.lock().await;
                if !q.resume(id) {
                    return Err((1, "Download cannot be resumed".to_string()));
                }
                let tid = q
                    .items
                    .iter()
                    .find(|i| i.id == id)
                    .and_then(|i| i.torrent_id);
                (q.get_state(), tid)
            };
            if let Some(tid) = tid {
                let session = { app_state.torrent_session.lock().await.as_ref().cloned() };
                if let Some(session) = session {
                    if let Some(h) = session.get(librqbit::api::TorrentIdOrHash::Id(tid)) {
                        let _ = session.unpause(&h).await;
                    }
                }
            }
            emit_queue_state_from_state(&state.app, snapshot);
            tokio::spawn(crate::core::queue::try_start_next(
                state.app.clone(),
                app_state.download_queue.clone(),
            ));
            Ok(Value::String(gid_from_id(id)))
        }
        "aria2.remove" | "aria2.forceRemove" => {
            let gid = params
                .first()
                .and_then(Value::as_str)
                .ok_or_else(|| (-32602, "Missing gid".to_string()))?;
            let id = id_from_gid(gid).ok_or_else(|| (1, "Invalid gid".to_string()))?;
            let app_state = state.app.state::<AppState>();
            let (snapshot, tid) = {
                let mut q = app_state.download_queue.lock().await;
                let Some(tid) = q.remove(id) else {
                    return Err((1, "Download not found".to_string()));
                };
                (q.get_state(), tid)
            };
            if let Some(tid) = tid {
                let session = { app_state.torrent_session.lock().await.as_ref().cloned() };
                if let Some(session) = session {
                    let _ = session
                        .delete(librqbit::api::TorrentIdOrHash::Id(tid), false)
                        .await;
                }
            }
            emit_queue_state_from_state(&state.app, snapshot);
            Ok(Value::String(gid_from_id(id)))
        }
        _ => Err((-32601, format!("Method not found: {method}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn check_secret_enforces_constant_time_token_and_fails_closed_when_blank() {
        let params = vec![json!("token:supersecret"), json!(["https://a.test/f.bin"])];
        let rest = check_secret(&params, "supersecret").unwrap();
        assert_eq!(rest.len(), 1);
        assert!(check_secret(&params, "wrong").is_none());
        assert!(check_secret(&[json!(["https://a.test/f.bin"])], "supersecret").is_none());
        assert!(check_secret(&params, "").is_none());
        assert!(check_secret(&params, "   ").is_none());
    }

    #[test]
    fn origin_and_host_allowlist_blocks_cross_origin_and_dns_rebinding() {
        let make = |host: &str, origin: Option<&str>| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, HeaderValue::from_str(host).unwrap());
            if let Some(o) = origin {
                h.insert(header::ORIGIN, HeaderValue::from_str(o).unwrap());
            }
            h
        };
        assert!(request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            None
        )));
        assert!(request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            Some("chrome-extension://abcdef")
        )));
        assert!(request_origin_and_host_allowed(&make(
            "localhost:16800",
            Some("moz-extension://1234")
        )));
        assert!(request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            Some("safari-web-extension://5678")
        )));
        assert!(request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            Some("tauri://localhost")
        )));
        assert!(request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            Some("http://127.0.0.1:1420")
        )));
        assert!(!request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            Some("https://evil.example")
        )));
        assert!(!request_origin_and_host_allowed(&make(
            "127.0.0.1:16800",
            Some("null")
        )));
        assert!(!request_origin_and_host_allowed(&make(
            "evil.example:16800",
            None
        )));
        assert!(!request_origin_and_host_allowed(&make(
            ":pass@127.0.0.1:16800",
            None
        )));
        assert!(!request_origin_and_host_allowed(&make(
            "127.0.0.1:16800?x=1",
            None
        )));
    }

    #[test]
    fn subcall_budget_and_auth_throttle_are_bounded_per_request() {
        let mut budget = MAX_SUBCALLS;
        assert_eq!(claim_subcalls(&mut budget, 40), (40, false));
        assert_eq!(claim_subcalls(&mut budget, 40), (24, true));
        assert_eq!(claim_subcalls(&mut budget, 1), (0, true));

        let mut throttled = false;
        assert!(should_throttle_auth(&mut throttled));
        assert!(!should_throttle_auth(&mut throttled));
        assert!(!should_throttle_auth(&mut throttled));
    }

    #[test]
    fn resolve_aria2_output_dir_confines_to_default_root() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let default_dir = root.path().join("downloads");
        std::fs::create_dir_all(default_dir.join("sub")).unwrap();

        let fallback = resolve_aria2_output_dir(None, &default_dir).unwrap();
        assert_eq!(Path::new(&fallback), default_dir.as_path());

        let sub = default_dir.join("sub").join("nested");
        let resolved = resolve_aria2_output_dir(Some(sub.to_str().unwrap()), &default_dir).unwrap();
        assert!(Path::new(&resolved).starts_with(std::fs::canonicalize(&default_dir).unwrap()));

        assert!(
            resolve_aria2_output_dir(Some(outside.path().to_str().unwrap()), &default_dir).is_err()
        );
        let traversal = format!("{}/../outside", default_dir.display());
        assert!(resolve_aria2_output_dir(Some(&traversal), &default_dir).is_err());
        assert!(resolve_aria2_output_dir(Some("relative/path"), &default_dir).is_err());

        #[cfg(unix)]
        {
            let link = default_dir.join("escape");
            std::os::unix::fs::symlink(outside.path(), &link).unwrap();
            let escaped = link.join("child");
            assert!(
                resolve_aria2_output_dir(Some(escaped.to_str().unwrap()), &default_dir).is_err()
            );

            let broken_link = default_dir.join("broken_escape");
            let missing_outside = outside.path().join("does_not_exist_yet");
            std::os::unix::fs::symlink(&missing_outside, &broken_link).unwrap();
            assert!(
                resolve_aria2_output_dir(Some(broken_link.to_str().unwrap()), &default_dir)
                    .is_err()
            );
        }
    }

    #[test]
    fn sanitize_aria2_out_rejects_path_traversal() {
        assert_eq!(
            sanitize_aria2_out("ubuntu.iso").as_deref(),
            Some("ubuntu.iso")
        );
        assert_eq!(sanitize_aria2_out("../etc/passwd"), None);
        assert_eq!(sanitize_aria2_out("/etc/passwd"), None);
        assert_eq!(sanitize_aria2_out("sub/file.bin"), None);
        assert_eq!(sanitize_aria2_out("bad\0name"), None);
        assert_eq!(sanitize_aria2_out("   "), None);
    }

    #[test]
    fn parses_headers_user_agent_and_referer_from_aria2_options() {
        let opts = json!({
            "header": ["Authorization: Bearer abc", "X-Test: 42", "Bad\r\nHeader: nope"],
            "user-agent": "CustomAgent/1.0",
            "referer": "https://origin.example/"
        });
        let parsed = parse_aria2_headers(opts.as_object().unwrap());
        assert_eq!(
            parsed.get("Authorization").map(String::as_str),
            Some("Bearer abc")
        );
        assert_eq!(parsed.get("X-Test").map(String::as_str), Some("42"));
        assert_eq!(
            parsed.get("User-Agent").map(String::as_str),
            Some("CustomAgent/1.0")
        );
        assert_eq!(
            parsed.get("Referer").map(String::as_str),
            Some("https://origin.example/")
        );
        assert!(!parsed.keys().any(|k| k.contains('\r')));
    }

    #[test]
    fn gid_round_trips_hex_and_decimal() {
        let gid = gid_from_id(1_700_000_000_123);
        assert_eq!(gid.len(), 16);
        assert_eq!(id_from_gid(&gid), Some(1_700_000_000_123));
        assert_eq!(id_from_gid("42"), Some(42));
    }
}
