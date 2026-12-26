pub mod agentkit;
pub mod aria2_rpc;
pub mod canvas;
pub mod company;
pub mod debug;
pub mod jobs;
pub mod library;
pub mod observe;
pub mod peer_host;
pub mod phone;
pub mod remote;
pub mod telegram;
pub mod tools;
pub mod wmb;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicI64, AtomicU16, Ordering};
use std::sync::Arc;

use axum::{
    extract::DefaultBodyLimit,
    extract::State,
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::Engine;
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use tauri::{AppHandle, Emitter};
use tokio::net::TcpListener;
use tower_http::cors::{Any, CorsLayer};

use crate::extension_storage::{
    cookie_limit, write_extension_metadata, ExtensionCookie, ExtensionPayload,
};
use crate::storage::config;
use tauri::Manager;

const PORT_RANGE: std::ops::Range<u16> = 47720..47730;

const DEV_PORT_RANGE: std::ops::Range<u16> = 47760..47770;

fn port_range() -> std::ops::Range<u16> {
    if cfg!(debug_assertions) && std::env::var("OMNIGET_DEV_PROFILE").ok().as_deref() == Some("1") {
        DEV_PORT_RANGE
    } else {
        PORT_RANGE
    }
}

#[derive(Clone)]
pub struct BridgeState {
    pub app: AppHandle,
    pub token: Arc<String>,
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    ok: bool,
    version: &'static str,
}

#[derive(Debug, Serialize)]
struct EnqueueResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EnqueueRequest {
    #[serde(flatten)]
    payload: ExtensionPayload,
    #[serde(default)]
    wait_for_result: bool,
    #[serde(default)]
    protocol_version: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CookiesRequest {
    #[serde(default)]
    cookies: Vec<ExtensionCookie>,
    #[serde(default)]
    protocol_version: Option<u32>,
    #[serde(default)]
    source_url: Option<String>,
    #[serde(default)]
    page_title: Option<String>,
    #[serde(default)]
    alias: Option<String>,
}

const HOST_MAX_PROTOCOL_VERSION: u32 = 1;

const MCP_BODY_LIMIT: usize = 36 * 1024 * 1024;
const ENQUEUE_BODY_LIMIT: usize = 8 * 1024 * 1024;

pub fn generate_token() -> String {
    let mut buf = [0u8; 32];
    rand::Rng::fill_bytes(&mut rand::rng(), &mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

fn bind_with_reuse(port: u16) -> std::io::Result<TcpListener> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&addr.into())?;
    socket.listen(128)?;
    let std_listener: std::net::TcpListener = socket.into();
    TcpListener::from_std(std_listener)
}

async fn bind_listener(preferred: u16) -> std::io::Result<(u16, TcpListener)> {
    let range = port_range();
    let keep_preferred = range != DEV_PORT_RANGE || range.contains(&preferred);
    if preferred != 0 && keep_preferred {
        if let Ok(listener) = bind_with_reuse(preferred) {
            return Ok((preferred, listener));
        }
    }

    for port in range {
        if let Ok(listener) = bind_with_reuse(port) {
            return Ok((port, listener));
        }
    }

    let listener = bind_with_reuse(0)?;
    let port = listener.local_addr()?.port();
    Ok((port, listener))
}

fn ensure_bridge_settings(app: &AppHandle, bound_port: u16) -> anyhow::Result<(String, u16)> {
    let settings = config::update_settings(app, |settings| {
        if settings.bridge.token.trim().is_empty() {
            settings.bridge.token = generate_token();
        }
        settings.bridge.port = bound_port;
    })?;

    Ok((settings.bridge.token, settings.bridge.port))
}

pub(crate) static MAIN_PORT: AtomicU16 = AtomicU16::new(0);
static CANVAS_PORT: AtomicU16 = AtomicU16::new(0);
static CANVAS_START: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn ensure_running_for_canvas(app: &AppHandle) -> Result<u16, String> {
    let main = MAIN_PORT.load(Ordering::Relaxed);
    if main != 0 {
        return Ok(main);
    }
    let settings = config::load_settings(app);
    if settings.bridge.enabled && settings.bridge.port != 0 {
        return Ok(settings.bridge.port);
    }
    let _g = CANVAS_START.lock().unwrap_or_else(|e| e.into_inner());
    let port = CANVAS_PORT.load(Ordering::Relaxed);
    if port != 0 {
        return Ok(port);
    }
    let bind = |p: u16| std::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], p)));
    let std_listener = match settings.bridge.canvas_port {
        0 => bind(0),
        saved => bind(saved).or_else(|_| bind(0)),
    }
    .map_err(|e| format!("CANVAS_IO: {e}"))?;
    std_listener
        .set_nonblocking(true)
        .map_err(|e| format!("CANVAS_IO: {e}"))?;
    let port = std_listener
        .local_addr()
        .map_err(|e| format!("CANVAS_IO: {e}"))?
        .port();
    let token = if settings.bridge.token.trim().is_empty() {
        generate_token()
    } else {
        settings.bridge.token.clone()
    };
    let state = BridgeState {
        app: app.clone(),
        token: Arc::new(token),
    };
    let router = Router::new()
        .route("/v1/health", get(health))
        .merge(crate::local_bridge_canvas::router(
            state.app.clone(),
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state).guard(),
        ))
        .with_state(state);
    tauri::async_runtime::spawn(async move {
        let listener = match TcpListener::from_std(std_listener) {
            Ok(l) => l,
            Err(error) => {
                tracing::warn!("canvas bridge failed to start: {error}");
                CANVAS_PORT.store(0, Ordering::Relaxed);
                return;
            }
        };
        if let Err(error) = axum::serve(listener, router).await {
            tracing::warn!("canvas bridge stopped: {error}");
        }
        CANVAS_PORT.store(0, Ordering::Relaxed);
    });
    CANVAS_PORT.store(port, Ordering::Relaxed);
    if settings.bridge.canvas_port != port {
        if let Err(e) = config::update_settings(app, |s| s.bridge.canvas_port = port) {
            tracing::warn!("canvas bridge port not saved: {e}");
        }
    }
    tracing::info!("canvas-only bridge listening on http://127.0.0.1:{port} (full bridge is off)");
    Ok(port)
}

pub fn canvas_port() -> Option<u16> {
    Some(CANVAS_PORT.load(Ordering::Relaxed)).filter(|p| *p != 0)
}

pub async fn spawn(app: AppHandle) {
    let settings = config::load_settings(&app);

    if !settings.bridge.enabled {
        tracing::info!("local bridge disabled by settings; not starting HTTP server");
        return;
    }

    let preferred_port = settings.bridge.port;
    let (port, listener) = match bind_listener(preferred_port).await {
        Ok(pair) => pair,
        Err(error) => {
            tracing::warn!(
                "failed to bind local bridge on 127.0.0.1: {} — extension cookie path disabled",
                error
            );
            return;
        }
    };

    let (token, _port) = match ensure_bridge_settings(&app, port) {
        Ok(pair) => pair,
        Err(error) => {
            tracing::warn!("failed to persist bridge settings: {}", error);
            return;
        }
    };

    crate::bridge_tokens::legacy_flag().store(
        settings.bridge.legacy_agent_routes,
        std::sync::atomic::Ordering::Relaxed,
    );
    omniget_core::core::llm::cli_runtime::session::register_secret_value(&token);
    let state = BridgeState {
        app: app.clone(),
        token: Arc::new(token),
    };

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST, Method::OPTIONS])
        .allow_headers(Any);

    crate::commands::llm::ensure_wired(&state.app);
    let lib_app = state.app.clone();
    let lib_token = state.token.clone();
    let router = Router::new()
        .route("/v1/health", get(health))
        .route("/v1/pair", post(pair))
        .route(
            "/v1/pair/request",
            post(pair_request).layer(DefaultBodyLimit::max(PAIR_REQUEST_BODY_LIMIT)),
        )
        .route("/v1/extension/rules", get(extension_rules))
        .route("/v1/video/lookup", post(video_lookup_start))
        .route("/v1/video/lookup/{token}", get(video_lookup_poll))
        .route(
            "/v1/course",
            post(course_open).layer(DefaultBodyLimit::max(ENQUEUE_BODY_LIMIT)),
        )
        .route(
            "/v1/enqueue",
            post(enqueue).layer(DefaultBodyLimit::max(ENQUEUE_BODY_LIMIT)),
        )
        .route("/v1/queue", get(queue_state))
        .route("/v1/queue/stream", get(queue_stream))
        .route("/v1/queue/{id}/action", post(queue_action))
        .route("/v1/log/{id}", get(download_log))
        .route("/v1/cookies", post(cookies_export))
        .route(
            "/mcp",
            post(mcp_post)
                .get(mcp_get)
                .delete(mcp_get)
                .layer(DefaultBodyLimit::max(MCP_BODY_LIMIT)),
        )
        .route("/mcp/artifacts/{id}", get(mcp_artifact))
        .route(
            "/mcp/assist",
            post(assist_mcp_post).get(mcp_get).delete(mcp_get),
        )
        .merge(crate::local_bridge_company::router(
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state).guard(),
        ))
        .merge(crate::local_bridge_jobs::router(
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state),
        ))
        .merge(crate::local_bridge_observe::router(state.app.clone()))
        .merge(crate::connect::router(state.app.clone()))
        .merge(crate::local_bridge_agentkit::router(
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state).guard(),
        ))
        .merge(crate::local_bridge_telegram::router(
            state.token.clone(),
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state).guard(),
        ))
        .merge(crate::local_bridge_canvas::router(
            state.app.clone(),
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state).guard(),
        ))
        .merge(crate::local_bridge_tools::router(
            state.app.clone(),
            crate::local_bridge_jobs::JobsBridgeState::from_bridge(&state).guard(),
        ))
        .merge(crate::local_bridge_wmb::router(
            crate::local_bridge_wmb::WmbBridgeState::from_bridge(&state),
        ))
        .merge(crate::local_bridge_debug::router(
            state.app.clone(),
            state.token.clone(),
        ))
        .with_state(state)
        .merge(library::router(lib_app, lib_token))
        .layer(cors);

    tracing::info!("local bridge listening on http://127.0.0.1:{port}");
    MAIN_PORT.store(port, Ordering::Relaxed);
    omniget_core::core::assist::projection::set_endpoint(Some(format!(
        "http://127.0.0.1:{port}/mcp/assist"
    )));

    tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router).await {
            tracing::warn!("local bridge stopped: {error}");
        }
    });
}

fn bridge_or_cli_authorized(state: &BridgeState, headers: &HeaderMap) -> bool {
    let guard = crate::local_bridge_jobs::JobsBridgeState::from_bridge(state).guard();
    crate::local_bridge_telegram::authorized(headers, &state.token, &guard)
}

async fn queue_state(State(state): State<BridgeState>, headers: HeaderMap) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    let app_state = state.app.state::<crate::AppState>();
    let items = {
        let q = app_state.download_queue.lock().await;
        q.get_state()
    };
    let items = crate::core::queue::redacted_for_display(items);
    (StatusCode::OK, Json(items)).into_response()
}

#[derive(Debug, Deserialize)]
struct QueueActionRequest {
    action: String,
    #[serde(default)]
    delete_file: Option<bool>,
}

async fn queue_action(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<u64>,
    Json(req): Json<QueueActionRequest>,
) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    let app_state = state.app.state::<crate::AppState>();
    let res: Result<String, String> = match req.action.as_str() {
        "pause" => {
            crate::commands::downloads::pause_download(state.app.clone(), app_state, id).await
        }
        "resume" => {
            crate::commands::downloads::resume_download(state.app.clone(), app_state, id).await
        }
        "cancel" => {
            crate::commands::downloads::cancel_generic_download(state.app.clone(), app_state, id)
                .await
        }
        "retry" => {
            crate::commands::downloads::retry_download(state.app.clone(), app_state, id).await
        }
        "remove" => {
            crate::commands::downloads::remove_download(
                state.app.clone(),
                app_state,
                id,
                req.delete_file,
                None,
            )
            .await
        }
        "open_file" | "open_folder" => {
            let file_path = {
                let q = app_state.download_queue.lock().await;
                q.items
                    .iter()
                    .find(|i| i.id == id)
                    .and_then(|i| i.file_path.clone())
            };
            match file_path {
                Some(path) if req.action == "open_file" => {
                    crate::commands::downloads::open_path_default(path)
                        .await
                        .map(|_| "Opened".to_string())
                }
                Some(path) => crate::commands::downloads::reveal_file(path)
                    .await
                    .map(|_| "Revealed".to_string()),
                None => Err("No file path available for this download".to_string()),
            }
        }
        other => Err(format!("Unknown queue action: {other}")),
    };
    match res {
        Ok(message) => (
            StatusCode::OK,
            Json(serde_json::json!({ "ok": true, "message": message })),
        )
            .into_response(),
        Err(message) => error_response(StatusCode::BAD_REQUEST, "ACTION_FAILED", message),
    }
}

async fn queue_stream(State(state): State<BridgeState>, headers: HeaderMap) -> Response {
    use axum::response::sse::{Event, KeepAlive, Sse};
    use futures::stream;
    use std::convert::Infallible;

    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    let initial_json = {
        let app_state = state.app.state::<crate::AppState>();
        let q = app_state.download_queue.lock().await;
        let items = crate::core::queue::redacted_for_display(q.get_state());
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string())
    };
    let rx = crate::core::queue::subscribe_queue_snapshots();
    let initial = stream::once(async move {
        Ok::<Event, Infallible>(Event::default().event("queue").data(initial_json))
    });
    let updates = stream::unfold(rx, |mut rx| async move {
        loop {
            match rx.recv().await {
                Ok(json) => {
                    let ev = Ok::<Event, Infallible>(Event::default().event("queue").data(json));
                    return Some((ev, rx));
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    let combined = futures::StreamExt::chain(initial, updates);
    Sse::new(combined)
        .keep_alive(KeepAlive::new().interval(std::time::Duration::from_secs(15)))
        .into_response()
}

async fn download_log(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    axum::extract::Path(id): axum::extract::Path<u64>,
) -> Response {
    if !check_bearer(&headers, &state.token) {
        return unauthorized();
    }
    let lines = crate::core::download_log::get(id);
    (StatusCode::OK, Json(lines)).into_response()
}

async fn health() -> Json<HealthResponse> {
    Json(HealthResponse {
        ok: true,
        version: env!("CARGO_PKG_VERSION"),
    })
}

pub const PAIR_WINDOW_SECS: i64 = 120;
const PAIR_REQUEST_COOLDOWN_SECS: i64 = 15;

/// `origin` is the extension whose request the person approved. It is `None` when the window was
/// opened from Settings: only the known extension ID uses that one, and any other has to ask.
#[derive(Debug, Clone, PartialEq)]
struct PairWindow {
    until_ms: i64,
    origin: Option<String>,
}

impl PairWindow {
    fn admits(&self, origin: &str, now: i64) -> bool {
        self.until_ms > now && self.origin.as_deref().unwrap_or(KEYED_EXTENSION_ORIGIN) == origin
    }
}

static PAIR_WINDOW: std::sync::Mutex<Option<PairWindow>> = std::sync::Mutex::new(None);
static PAIR_REQUEST_LAST_MS: AtomicI64 = AtomicI64::new(0);

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn open_pairing_window() -> i64 {
    open_pairing_window_for(None)
}

fn open_pairing_window_for(origin: Option<String>) -> i64 {
    *PAIR_WINDOW.lock().unwrap_or_else(|e| e.into_inner()) = Some(PairWindow {
        until_ms: now_ms() + PAIR_WINDOW_SECS * 1000,
        origin,
    });
    PAIR_WINDOW_SECS
}

fn remaining_pair_window_secs(origin: &str, now: i64) -> Option<i64> {
    PAIR_WINDOW
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .filter(|w| w.admits(origin, now))
        .map(|w| ((w.until_ms - now) + 999) / 1000)
}

const PAIR_REQUEST_BODY_LIMIT: usize = 1024;
const PAIR_FIELD_MAX_CHARS: usize = 48;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairRequestBody {
    #[serde(default)]
    browser: Option<String>,
    #[serde(default)]
    extension_version: Option<String>,
}

fn sanitize_pair_field(raw: Option<&str>) -> Option<String> {
    let cleaned: String = raw?
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(PAIR_FIELD_MAX_CHARS)
        .collect();
    let trimmed = cleaned.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

const FIRST_EXTENSION_THAT_PAIRS: [u64; 3] = [0, 4, 2];

fn extension_is_too_old(version: Option<&str>) -> bool {
    let parts: Option<Vec<u64>> =
        version.and_then(|v| v.split('.').map(|part| part.parse().ok()).collect());
    parts.is_some_and(|parts| parts.as_slice() < FIRST_EXTENSION_THAT_PAIRS.as_slice())
}

fn show_old_extension_notice(app: &tauri::AppHandle, version: &str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    app.dialog()
        .message(format!(
            "The OmniGet extension in your browser is version {version}, which can't connect to this version of OmniGet.\n\n1. In OmniGet, open Settings > Integrations > Extension and update it.\n2. On your browser's extensions page, click Reload on OmniGet.\n3. Connect again from the extension."
        ))
        .title("Update the browser extension")
        .kind(MessageDialogKind::Info)
        .show(|_| {});
}

async fn pair_request(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    body: Result<Json<PairRequestBody>, axum::extract::rejection::JsonRejection>,
) -> Response {
    let Some(origin) = pair_origin(&headers) else {
        tracing::warn!("[bridge] pair/request rejected (bad Host or no extension Origin)");
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "ok": false, "code": "FORBIDDEN" })),
        )
            .into_response();
    };

    let now = now_ms();
    if let Some(remaining) = remaining_pair_window_secs(&origin, now) {
        return (
            StatusCode::OK,
            Json(serde_json::json!({
                "ok": true,
                "alreadyOpen": true,
                "pending": false,
                "windowSecs": remaining,
            })),
        )
            .into_response();
    }

    let last = PAIR_REQUEST_LAST_MS.load(Ordering::SeqCst);
    let cooldown_ms = PAIR_REQUEST_COOLDOWN_SECS * 1000;
    if last > 0 && now.saturating_sub(last) < cooldown_ms {
        let remaining_secs = ((cooldown_ms - now.saturating_sub(last)) + 999) / 1000;
        return (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({
                "ok": false,
                "code": "PAIR_COOLDOWN",
                "pending": true,
                "cooldownSecs": remaining_secs.max(1),
            })),
        )
            .into_response();
    }
    PAIR_REQUEST_LAST_MS.store(now, Ordering::SeqCst);

    let parsed = body.map(|Json(v)| v).unwrap_or_default();
    let browser = sanitize_pair_field(parsed.browser.as_deref());
    let extension_version = sanitize_pair_field(parsed.extension_version.as_deref());
    let old = extension_version.as_deref();
    if let Some(version) = old.filter(|v| extension_is_too_old(Some(v))) {
        crate::tray::show_window(&state.app);
        show_old_extension_notice(&state.app, version);
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "ok": false, "code": "EXTENSION_OUTDATED" })),
        )
            .into_response();
    }
    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let browser_label = browser.as_deref().unwrap_or("Browser").to_string();

    let _ = state.app.emit(
        "bridge-pair-request",
        serde_json::json!({
            "browser": browser,
            "extensionVersion": extension_version,
            "userAgent": user_agent,
        }),
    );
    crate::tray::show_window(&state.app);

    let app_for_dialog = state.app.clone();
    let prompt = format!(
        "An extension in {browser_label} wants to connect to OmniGet.\n\nExtension ID: {}\n\nAllow it only if you just asked to connect from the OmniGet extension. Your browser shows the ID of each extension on its extensions page.",
        origin.rsplit('/').next().unwrap_or(&origin)
    );
    {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};
        app_for_dialog
            .dialog()
            .message(prompt)
            .title("Pair Browser Extension")
            .kind(MessageDialogKind::Info)
            .buttons(MessageDialogButtons::OkCancelCustom(
                "Allow".to_string(),
                "Cancel".to_string(),
            ))
            .show(move |allowed| {
                if allowed {
                    open_pairing_window_for(Some(origin));
                    let _ = app_for_dialog.emit("bridge-pair-approved", serde_json::json!({}));
                }
            });
    }

    (
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "ok": true,
            "pending": true,
            "windowSecs": PAIR_WINDOW_SECS,
            "pollMs": 500,
            "cooldownSecs": PAIR_REQUEST_COOLDOWN_SECS,
        })),
    )
        .into_response()
}

const DEFAULT_EXTENSION_CAPTURE_TYPES: &[&str] = &[
    "zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst", "dmg", "pkg", "exe", "msi", "deb", "rpm",
    "appimage", "iso", "img", "apk", "ipa", "pdf", "epub", "mp4", "mkv", "webm", "mov", "avi",
    "mp3", "flac", "m4a", "wav", "ogg", "opus", "bin", "torrent",
];

async fn extension_rules(State(state): State<BridgeState>, headers: HeaderMap) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    let settings = config::load_settings(&state.app);
    let header_preset_hosts: Vec<String> = settings
        .download
        .header_presets
        .iter()
        .map(|p| p.host_pattern.trim().to_string())
        .filter(|h| !h.is_empty())
        .collect();
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "ok": true,
            "version": 1,
            "capture": true,
            "minKb": 1024,
            "excludedSites": ["localhost", "127.0.0.1"],
            "excludedAddresses": [],
            "types": DEFAULT_EXTENSION_CAPTURE_TYPES,
            "headerPresetHosts": header_preset_hosts,
        })),
    )
        .into_response()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoLookupChoice {
    id: String,
    label: String,
    ext: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fps: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vcodec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    acodec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    approx: bool,
    audio: bool,
    silent: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoLookupSubtitle {
    lang: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    auto: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct VideoLookupSnapshot {
    ok: bool,
    token: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    thumbnail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    extractor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    choices: Vec<VideoLookupChoice>,
    subtitles: Vec<VideoLookupSubtitle>,
}

struct VideoLookupEntry {
    url: String,
    created_at: std::time::Instant,
    snapshot: std::sync::Mutex<VideoLookupSnapshot>,
    notify: tokio::sync::Notify,
}

#[derive(Default)]
struct VideoLookupCache {
    by_token: std::collections::HashMap<String, Arc<VideoLookupEntry>>,
    by_url: std::collections::HashMap<String, String>,
}

static VIDEO_LOOKUPS: std::sync::LazyLock<std::sync::Mutex<VideoLookupCache>> =
    std::sync::LazyLock::new(Default::default);

const VIDEO_LOOKUP_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(60);
const VIDEO_LOOKUP_MAX_ENTRIES: usize = 64;

fn prune_video_lookups(cache: &mut VideoLookupCache) {
    let expired: Vec<String> = cache
        .by_token
        .iter()
        .filter(|(_, e)| e.created_at.elapsed() > VIDEO_LOOKUP_CACHE_TTL * 2)
        .map(|(k, _)| k.clone())
        .collect();
    for tok in expired {
        if let Some(entry) = cache.by_token.remove(&tok) {
            if cache.by_url.get(&entry.url).is_some_and(|t| t == &tok) {
                cache.by_url.remove(&entry.url);
            }
        }
    }
    while cache.by_token.len() > VIDEO_LOOKUP_MAX_ENTRIES {
        let oldest = cache
            .by_token
            .iter()
            .max_by_key(|(_, e)| e.created_at.elapsed())
            .map(|(k, _)| k.clone());
        let Some(tok) = oldest else { break };
        if let Some(entry) = cache.by_token.remove(&tok) {
            if cache.by_url.get(&entry.url).is_some_and(|t| t == &tok) {
                cache.by_url.remove(&entry.url);
            }
        }
    }
}

fn parse_video_lookup_json(token: String, info: &serde_json::Value) -> VideoLookupSnapshot {
    let title = info
        .get("title")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let duration = info.get("duration").and_then(|v| v.as_f64());
    let thumbnail = info
        .get("thumbnail")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let extractor = info
        .get("extractor_key")
        .or_else(|| info.get("extractor"))
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .map(str::to_string);

    let mut choices: Vec<VideoLookupChoice> = Vec::new();
    let mut best_audio_id: Option<(String, u64)> = None;

    if let Some(formats) = info.get("formats").and_then(|f| f.as_array()) {
        for fmt in formats {
            let Some(id) = fmt.get("format_id").and_then(|v| v.as_str()) else {
                continue;
            };
            let ext = fmt
                .get("ext")
                .and_then(|v| v.as_str())
                .unwrap_or("mp4")
                .to_string();
            let vcodec = fmt
                .get("vcodec")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "none")
                .map(str::to_string);
            let acodec = fmt
                .get("acodec")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "none")
                .map(str::to_string);
            if vcodec.is_none() && acodec.is_none() {
                continue;
            }
            let exact_size = fmt.get("filesize").and_then(|v| v.as_u64());
            let approx_size = fmt.get("filesize_approx").and_then(|v| v.as_u64());
            let size = exact_size.or(approx_size);
            let approx = exact_size.is_none() && approx_size.is_some();
            let width = fmt.get("width").and_then(|v| v.as_u64()).map(|n| n as u32);
            let height = fmt.get("height").and_then(|v| v.as_u64()).map(|n| n as u32);
            let fps = fmt.get("fps").and_then(|v| v.as_f64());
            let is_audio_only = vcodec.is_none() && acodec.is_some();
            let is_silent = vcodec.is_some() && acodec.is_none();

            if is_audio_only {
                let abr = fmt.get("abr").and_then(|v| v.as_f64()).unwrap_or(0.0) as u64;
                if best_audio_id.as_ref().is_none_or(|(_, best)| abr > *best) {
                    best_audio_id = Some((id.to_string(), abr));
                }
            }

            let label = if is_audio_only {
                let abr = fmt
                    .get("abr")
                    .and_then(|v| v.as_f64())
                    .map(|b| format!(" {:.0}kbps", b))
                    .unwrap_or_default();
                format!(
                    "Audio {} ({}){}",
                    ext.to_uppercase(),
                    acodec.as_deref().unwrap_or("audio"),
                    abr
                )
            } else if let Some(h) = height {
                let fps_str = fps
                    .filter(|f| *f >= 45.0)
                    .map(|f| format!("{:.0}", f))
                    .unwrap_or_default();
                format!("{h}p{fps_str} {}", ext.to_uppercase())
            } else {
                fmt.get("format_note")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|n| format!("{n} {}", ext.to_uppercase()))
                    .unwrap_or_else(|| format!("{id} {}", ext.to_uppercase()))
            };

            choices.push(VideoLookupChoice {
                id: id.to_string(),
                label,
                ext,
                width,
                height,
                fps,
                vcodec,
                acodec,
                size,
                approx,
                audio: is_audio_only,
                silent: is_silent,
            });
        }
    }

    if let Some((ref best_audio, _)) = best_audio_id {
        for c in &mut choices {
            if c.silent {
                c.id = format!("{}+{}", c.id, best_audio);
                c.silent = false;
            }
        }
    }

    choices.sort_by(|a, b| {
        a.audio
            .cmp(&b.audio)
            .then_with(|| b.height.unwrap_or(0).cmp(&a.height.unwrap_or(0)))
            .then_with(|| b.size.unwrap_or(0).cmp(&a.size.unwrap_or(0)))
    });
    choices.truncate(32);

    let mut subtitles: Vec<VideoLookupSubtitle> = Vec::new();
    for (field, is_auto) in [("subtitles", false), ("automatic_captions", true)] {
        if let Some(map) = info.get(field).and_then(|v| v.as_object()) {
            for (lang, entries) in map {
                if lang == "live_chat" {
                    continue;
                }
                let name = entries
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|e| e.get("name"))
                    .and_then(|n| n.as_str())
                    .map(str::to_string);
                subtitles.push(VideoLookupSubtitle {
                    lang: lang.clone(),
                    name,
                    auto: is_auto,
                });
            }
        }
    }
    subtitles.sort_by(|a, b| a.auto.cmp(&b.auto).then_with(|| a.lang.cmp(&b.lang)));
    subtitles.truncate(40);

    VideoLookupSnapshot {
        ok: true,
        token,
        state: "ready",
        title,
        duration,
        thumbnail,
        extractor,
        error: None,
        choices,
        subtitles,
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoLookupRequest {
    url: String,
    #[serde(default)]
    referer: Option<String>,
    #[serde(default)]
    headers: Option<std::collections::HashMap<String, String>>,
    #[serde(default)]
    cookies: Option<Vec<ExtensionCookie>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VideoLookupQuery {
    #[serde(default)]
    wait_ms: Option<u64>,
}

async fn video_lookup_start(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    Json(req): Json<VideoLookupRequest>,
) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    let normalized = crate::core::url_resolver::normalize_input_url(&req.url);
    if !crate::external_url::is_external_url(&normalized) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "INVALID_URL",
            "The requested URL is invalid".to_string(),
        );
    }
    if omniget_core::core::platform_optout::is_opted_out(&normalized) {
        return error_response(
            StatusCode::FORBIDDEN,
            "PLATFORM_OPTED_OUT",
            omniget_core::core::platform_optout::OPTED_OUT_ERROR.to_string(),
        );
    }
    if let Some(ref cookies) = req.cookies {
        if cookies.len() > cookie_limit() {
            return error_response(
                StatusCode::BAD_REQUEST,
                "TOO_MANY_COOKIES",
                format!(
                    "Request contains {} cookies; max allowed is {}",
                    cookies.len(),
                    cookie_limit()
                ),
            );
        }
        if !cookies.is_empty() {
            let _ = crate::cookies::ingest_batch(
                cookies,
                crate::cookies::IngestSource {
                    source_url: req.referer.clone().or_else(|| Some(normalized.clone())),
                    source_label: "Browser extension (video lookup)".to_string(),
                    alias_hint: None,
                },
            );
        }
    }

    let existing = {
        let mut cache = VIDEO_LOOKUPS.lock().unwrap_or_else(|e| e.into_inner());
        prune_video_lookups(&mut cache);
        cache
            .by_url
            .get(&normalized)
            .and_then(|tok| cache.by_token.get(tok))
            .filter(|e| e.created_at.elapsed() < VIDEO_LOOKUP_CACHE_TTL)
            .cloned()
    };
    if let Some(entry) = existing {
        let snap = entry
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let status = if snap.state == "pending" {
            StatusCode::ACCEPTED
        } else {
            StatusCode::OK
        };
        return (status, Json(snap)).into_response();
    }

    let token = uuid::Uuid::new_v4().simple().to_string();
    let pending = VideoLookupSnapshot {
        ok: true,
        token: token.clone(),
        state: "pending",
        title: None,
        duration: None,
        thumbnail: None,
        extractor: None,
        error: None,
        choices: Vec::new(),
        subtitles: Vec::new(),
    };
    let entry = Arc::new(VideoLookupEntry {
        url: normalized.clone(),
        created_at: std::time::Instant::now(),
        snapshot: std::sync::Mutex::new(pending.clone()),
        notify: tokio::sync::Notify::new(),
    });
    {
        let mut cache = VIDEO_LOOKUPS.lock().unwrap_or_else(|e| e.into_inner());
        cache.by_url.insert(normalized.clone(), token.clone());
        cache.by_token.insert(token.clone(), Arc::clone(&entry));
    }

    let referer = req.referer.clone();
    let req_headers = req.headers.clone();
    let entry_bg = Arc::clone(&entry);
    let tok_bg = token.clone();
    tokio::spawn(async move {
        let mut extra_flags: Vec<String> = Vec::new();
        if let Some(ref r) = referer {
            if !r.trim().is_empty() {
                extra_flags.push("--referer".to_string());
                extra_flags.push(r.clone());
            }
        }
        if let Some(ref hdrs) = req_headers {
            for (k, v) in hdrs {
                if k.eq_ignore_ascii_case("user-agent") && !v.trim().is_empty() {
                    extra_flags.push("--user-agent".to_string());
                    extra_flags.push(v.clone());
                }
            }
        }
        let result = match crate::core::ytdlp::ensure_ytdlp().await {
            Ok(ytdlp_path) => {
                omniget_core::core::ytdlp::get_video_info(&ytdlp_path, &normalized, &extra_flags)
                    .await
            }
            Err(e) => Err(e),
        };
        let next_snap = match result {
            Ok(info) => parse_video_lookup_json(tok_bg, &info),
            Err(e) => VideoLookupSnapshot {
                ok: true,
                token: tok_bg,
                state: "failed",
                title: None,
                duration: None,
                thumbnail: None,
                extractor: None,
                error: Some(e.to_string()),
                choices: Vec::new(),
                subtitles: Vec::new(),
            },
        };
        *entry_bg.snapshot.lock().unwrap_or_else(|e| e.into_inner()) = next_snap;
        entry_bg.notify.notify_waiters();
    });

    (StatusCode::ACCEPTED, Json(pending)).into_response()
}

async fn video_lookup_poll(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    axum::extract::Path(token): axum::extract::Path<String>,
    axum::extract::Query(query): axum::extract::Query<VideoLookupQuery>,
) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    let entry = {
        let mut cache = VIDEO_LOOKUPS.lock().unwrap_or_else(|e| e.into_inner());
        prune_video_lookups(&mut cache);
        cache.by_token.get(&token).cloned()
    };
    let Some(entry) = entry else {
        return error_response(
            StatusCode::NOT_FOUND,
            "NOT_FOUND",
            "Video lookup token not found or expired".to_string(),
        );
    };

    let wait_ms = query.wait_ms.unwrap_or(1500).min(5000);
    if wait_ms > 0 {
        let notified = entry.notify.notified();
        let is_pending = entry
            .snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .state
            == "pending";
        if is_pending {
            let _ = tokio::time::timeout(std::time::Duration::from_millis(wait_ms), notified).await;
        }
    }

    let snap = entry
        .snapshot
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    (StatusCode::OK, Json(snap)).into_response()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CourseOpenRequest {
    url: String,
    #[serde(default)]
    cookies: Option<Vec<ExtensionCookie>>,
    #[serde(default)]
    page_url: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    open_app: Option<bool>,
}

async fn course_open(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    Json(req): Json<CourseOpenRequest>,
) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }
    if !crate::external_url::is_external_url(&req.url) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "INVALID_URL",
            "The requested URL is invalid".to_string(),
        );
    }
    if omniget_core::core::platform_optout::is_opted_out(&req.url) {
        return error_response(
            StatusCode::FORBIDDEN,
            "PLATFORM_OPTED_OUT",
            omniget_core::core::platform_optout::OPTED_OUT_ERROR.to_string(),
        );
    }
    if let Some(ref cookies) = req.cookies {
        if cookies.len() > cookie_limit() {
            return error_response(
                StatusCode::BAD_REQUEST,
                "TOO_MANY_COOKIES",
                format!(
                    "Request contains {} cookies; max allowed is {}",
                    cookies.len(),
                    cookie_limit()
                ),
            );
        }
        if !cookies.is_empty() {
            if let Err(error) = crate::cookies::ingest_batch(
                cookies,
                crate::cookies::IngestSource {
                    source_url: req.page_url.clone().or_else(|| Some(req.url.clone())),
                    source_label: "Browser extension (course)".to_string(),
                    alias_hint: req.title.clone(),
                },
            ) {
                tracing::warn!("failed to ingest course cookies: {error}");
            }
        }
    }

    let payload = ExtensionPayload {
        url: req.url.clone(),
        cookies: None,
        referer: None,
        headers: None,
        media_type: None,
        content_type: None,
        title: req.title,
        thumbnail: None,
        open_app: req.open_app.or(Some(true)),
        page_url: req.page_url,
        user_agent: None,
        manifest_text: None,
        audio_url: None,
        audio_headers: None,
        draft: None,
        filename: None,
        size: None,
        decryption_keys: None,
        final_url: None,
        expected_mime: None,
        expected_size: None,
        post_body: None,
        post_type: None,
        subtitles: None,
        start_seconds: None,
        format_id: None,
        action: Some("course".to_string()),
    };
    let _ = write_extension_metadata(&payload);

    match crate::external_url::handle_external_url_with_receipt(&state.app, req.url, "bridge", None)
        .await
    {
        Ok((action, _)) => (
            StatusCode::OK,
            Json(serde_json::json!({ "ok": true, "action": action.as_str() })),
        )
            .into_response(),
        Err(message) => error_response(StatusCode::UNPROCESSABLE_ENTITY, "COURSE_FAILED", message),
    }
}

/// Takes the window once. Another extension leaves it open for the one the person approved.
fn claim_pairing_window_at(
    window: &std::sync::Mutex<Option<PairWindow>>,
    origin: &str,
    now: i64,
) -> bool {
    let mut window = window.lock().unwrap_or_else(|e| e.into_inner());
    let open = window.as_ref().is_some_and(|w| w.admits(origin, now));
    if open {
        *window = None;
    }
    open
}

#[derive(Debug, Serialize)]
struct PairResponse {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    token: Option<String>,
}

pub(crate) fn is_loopback_host(host: &str) -> bool {
    url::Url::parse(&format!("http://{host}"))
        .ok()
        .is_some_and(|u| {
            matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
                && u.username().is_empty()
                && u.password().is_none()
                && u.path() == "/"
                && u.query().is_none()
                && u.fragment().is_none()
        })
}

/// Derived by the browser from the "key" in browser-extension/chrome/manifest.json. The release
/// package has no key, so those installs get an ID of their own.
const KEYED_EXTENSION_ORIGIN: &str = "chrome-extension://dkjelkhaaakffpghdfalobccaaipajip";

// WHY: Pairing hands out the bridge token. A missing Origin is refused because saved pages served
// by this bridge, no-cors pages and other extensions all omit it on GET. The extension ID differs
// between installs, so the approval binds the window to the origin that asked.
fn pair_origin(headers: &HeaderMap) -> Option<String> {
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let origin = headers.get("origin")?.to_str().ok()?;
    let chromium = origin
        .strip_prefix("chrome-extension://")
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| matches!(b, b'a'..=b'p')));
    let firefox = origin
        .strip_prefix("moz-extension://")
        .is_some_and(|id| uuid::Uuid::parse_str(id).is_ok());
    (is_loopback_host(host) && (chromium || firefox)).then(|| origin.to_string())
}

async fn pair(State(state): State<BridgeState>, headers: HeaderMap) -> Response {
    let Some(origin) = pair_origin(&headers) else {
        tracing::warn!("[bridge] pairing request rejected (bad Host or no extension Origin)");
        return (
            StatusCode::FORBIDDEN,
            Json(PairResponse {
                ok: false,
                token: None,
            }),
        )
            .into_response();
    };
    if !claim_pairing_window_at(&PAIR_WINDOW, &origin, now_ms()) {
        return (
            StatusCode::FORBIDDEN,
            Json(PairResponse {
                ok: false,
                token: None,
            }),
        )
            .into_response();
    }
    tracing::info!("[bridge] pairing token handed out (window closed, single-use)");

    let user_agent = headers
        .get("user-agent")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    if let Err(error) = state.app.emit(
        "bridge-paired",
        serde_json::json!({ "userAgent": user_agent }),
    ) {
        tracing::warn!("[bridge] failed to emit bridge-paired event: {error}");
    }

    (
        StatusCode::OK,
        Json(PairResponse {
            ok: true,
            token: Some((*live_token(&state.token)).clone()),
        }),
    )
        .into_response()
}

fn unauthorized() -> Response {
    let body = Json(EnqueueResponse {
        ok: false,
        code: Some("UNAUTHORIZED"),
        message: Some("Invalid or missing bearer token".to_string()),
    });
    (StatusCode::UNAUTHORIZED, body).into_response()
}

static ROTATED_TOKEN: std::sync::RwLock<Option<Arc<String>>> = std::sync::RwLock::new(None);

pub fn set_rotated_token(token: &str) {
    *ROTATED_TOKEN.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(token.to_string()));
}

pub fn live_token(spawned: &Arc<String>) -> Arc<String> {
    ROTATED_TOKEN
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(|| spawned.clone())
}

pub(crate) fn check_bearer(headers: &HeaderMap, expected: &str) -> bool {
    let rotated = ROTATED_TOKEN
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    bearer_matches(headers, rotated.as_deref().map(String::as_str), expected)
}

fn bearer_matches(headers: &HeaderMap, rotated: Option<&str>, spawned: &str) -> bool {
    let expected = rotated.unwrap_or(spawned);
    let header = match headers.get("authorization") {
        Some(v) => v,
        None => return false,
    };
    let raw = match header.to_str() {
        Ok(s) => s,
        Err(_) => return false,
    };
    let provided = match raw
        .strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
    {
        Some(s) => s.trim(),
        None => return false,
    };
    constant_time_eq::constant_time_eq(provided.as_bytes(), expected.as_bytes())
}

async fn enqueue(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    Json(request): Json<EnqueueRequest>,
) -> Response {
    if !bridge_or_cli_authorized(&state, &headers) {
        return unauthorized();
    }

    if let Some(client_version) = request.protocol_version {
        if client_version > HOST_MAX_PROTOCOL_VERSION {
            return error_response(
                StatusCode::BAD_REQUEST,
                "UNSUPPORTED_PROTOCOL",
                format!(
                    "Extension protocol v{client_version} is newer than host v{HOST_MAX_PROTOCOL_VERSION}. Please update OmniGet."
                ),
            );
        }
    }

    let payload = request.payload;

    if !crate::external_url::is_external_url(&payload.url) {
        return error_response(
            StatusCode::BAD_REQUEST,
            "INVALID_URL",
            "The requested URL is invalid".to_string(),
        );
    }

    if omniget_core::core::platform_optout::is_opted_out(&payload.url) {
        return error_response(
            StatusCode::FORBIDDEN,
            "PLATFORM_OPTED_OUT",
            omniget_core::core::platform_optout::OPTED_OUT_ERROR.to_string(),
        );
    }

    if let Some(ref cookies) = payload.cookies {
        if cookies.len() > cookie_limit() {
            return error_response(
                StatusCode::BAD_REQUEST,
                "TOO_MANY_COOKIES",
                format!(
                    "Request contains {} cookies; max allowed is {}",
                    cookies.len(),
                    cookie_limit()
                ),
            );
        }
        if !cookies.is_empty() {
            if let Err(error) = crate::cookies::ingest_batch(
                cookies,
                crate::cookies::IngestSource {
                    source_url: payload
                        .page_url
                        .clone()
                        .or_else(|| Some(payload.url.clone())),
                    source_label: "Browser extension".to_string(),
                    alias_hint: payload.title.clone(),
                },
            ) {
                tracing::warn!("failed to ingest cookies into manager: {error}");
            }
        }
    }

    if payload.referer.is_some()
        || payload.headers.is_some()
        || payload.media_type.is_some()
        || payload.title.is_some()
        || payload.thumbnail.is_some()
        || payload.open_app.is_some()
        || payload.page_url.is_some()
        || payload.user_agent.is_some()
        || payload.audio_url.is_some()
        || payload.draft.is_some()
        || payload.filename.is_some()
        || payload.size.is_some()
        || payload.decryption_keys.is_some()
        || payload.final_url.is_some()
        || payload.expected_mime.is_some()
        || payload.expected_size.is_some()
        || payload.post_body.is_some()
        || payload.post_type.is_some()
        || payload.subtitles.is_some()
        || payload.start_seconds.is_some()
        || payload.format_id.is_some()
        || payload.action.is_some()
    {
        if let Err(error) = write_extension_metadata(&payload) {
            tracing::warn!("failed to write extension metadata: {error}");
        }
    }

    if let Some(text) = payload.manifest_text.as_deref() {
        if !text.trim().is_empty() {
            match omniget_core::core::extension_manifest::store_manifest(&payload.url, text) {
                Ok(()) => tracing::info!(
                    "stored extension-captured playlist ({} bytes) for {}",
                    text.len(),
                    payload.url
                ),
                Err(error) => {
                    tracing::warn!("failed to store extension playlist text: {error}")
                }
            }
        }
    }

    let app = state.app.clone();
    let url = payload.url;
    let draft = payload.draft;
    if request.wait_for_result {
        return match crate::external_url::handle_external_url_with_receipt(
            &app, url, "bridge", draft,
        )
        .await
        {
            Ok((action, id)) => Json(serde_json::json!({
                "ok": true,
                "action": action.as_str(),
                "downloadId": id,
            }))
            .into_response(),
            Err(_) => error_response(
                StatusCode::UNPROCESSABLE_ENTITY,
                "QUEUE_REJECTED",
                "OmniGet could not add the link to the queue".into(),
            ),
        };
    }
    tauri::async_runtime::spawn(async move {
        if crate::external_url::handle_external_url_with_receipt(&app, url, "bridge", draft)
            .await
            .is_err()
        {
            tracing::warn!("failed to handle bridge URL");
        }
    });

    let body = Json(EnqueueResponse {
        ok: true,
        code: None,
        message: None,
    });
    (StatusCode::OK, body).into_response()
}

async fn cookies_export(
    State(state): State<BridgeState>,
    headers: HeaderMap,
    Json(request): Json<CookiesRequest>,
) -> Response {
    if !check_bearer(&headers, &state.token) {
        return unauthorized();
    }

    if let Some(client_version) = request.protocol_version {
        if client_version > HOST_MAX_PROTOCOL_VERSION {
            return error_response(
                StatusCode::BAD_REQUEST,
                "UNSUPPORTED_PROTOCOL",
                format!(
                    "Extension protocol v{client_version} is newer than host v{HOST_MAX_PROTOCOL_VERSION}. Please update OmniGet."
                ),
            );
        }
    }

    if request.cookies.len() > cookie_limit() {
        return error_response(
            StatusCode::BAD_REQUEST,
            "TOO_MANY_COOKIES",
            format!(
                "cookies:export contains {} cookies; max is {}",
                request.cookies.len(),
                cookie_limit()
            ),
        );
    }

    if !request.cookies.is_empty() {
        let label = if request.source_url.is_some() || request.alias.is_some() {
            "Browser extension (manual capture)".to_string()
        } else {
            "Browser extension (auto-capture)".to_string()
        };
        let alias_hint = request.alias.clone().or_else(|| request.page_title.clone());
        if let Err(error) = crate::cookies::ingest_batch(
            &request.cookies,
            crate::cookies::IngestSource {
                source_url: request.source_url.clone(),
                source_label: label,
                alias_hint,
            },
        ) {
            return error_response(
                StatusCode::INTERNAL_SERVER_ERROR,
                "WRITE_FAILED",
                format!("ingest cookies: {error}"),
            );
        }
    }

    let body = Json(EnqueueResponse {
        ok: true,
        code: None,
        message: None,
    });
    (StatusCode::OK, body).into_response()
}

fn error_response(status: StatusCode, code: &'static str, message: String) -> Response {
    let body = Json(EnqueueResponse {
        ok: false,
        code: Some(code),
        message: Some(message),
    });
    (status, body).into_response()
}

pub fn build_pairing_url(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

async fn mcp_post(
    State(state): State<BridgeState>,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let principal = match crate::mcp::access::resolve(bearer_of(&headers).as_deref()) {
        Some(p) => p,
        None => return unauthorized(),
    };
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !is_loopback_host(host) || headers.contains_key("origin") {
        return (
            StatusCode::FORBIDDEN,
            "MCP does not accept calls from web pages",
        )
            .into_response();
    }
    mcp_serve(&state.app, principal, uri, headers, body).await
}

pub(crate) async fn mcp_serve(
    app: &AppHandle,
    principal: crate::mcp::policy::Principal,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    if headers
        .get("mcp-protocol-version")
        .is_some_and(|v| !matches!(v.to_str(), Ok("2025-03-26" | "2025-06-18")))
    {
        return (StatusCode::BAD_REQUEST, "Unsupported MCP protocol version").into_response();
    }
    if !headers
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .is_some_and(|s| s.split(';').next() == Some("application/json"))
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }
    if body.len() > MCP_BODY_LIMIT {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            "PAYLOAD_TOO_LARGE: the request is over 36 MB; send files by path or url instead of base64",
        )
            .into_response();
    }
    let accept = headers
        .get("accept")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if !accept.contains("application/json") || !accept.contains("text/event-stream") {
        return StatusCode::NOT_ACCEPTABLE.into_response();
    }

    if !principal.id.starts_with(crate::mcp::SESSION_PREFIX) && !crate::mcp::enabled() {
        return (StatusCode::FORBIDDEN, Json(serde_json::json!({ "error": "MCP server is disabled in OmniGet → Settings → AI & agents" }))).into_response();
    }
    let msg: serde_json::Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": format!("parse error: {}", e) } })),
            )
                .into_response()
        }
    };
    let protocol = headers
        .get("mcp-protocol-version")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let lean = uri
        .query()
        .is_some_and(|q| q.split('&').any(|p| p == "lean=1" || p == "lean=true"))
        || headers
            .get("x-omniget-lean")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    match crate::mcp::REQUEST_PROTOCOL
        .scope(
            protocol,
            crate::mcp::LEAN.scope(lean, crate::mcp::handle_body(app, &principal, &msg)),
        )
        .await
    {
        Some(resp) => (StatusCode::OK, Json(resp)).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

pub(crate) fn bearer_of(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get("authorization")?.to_str().ok()?;
    raw.strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(|s| s.trim().to_string())
}

async fn mcp_artifact(
    axum::extract::Path(id): axum::extract::Path<String>,
    headers: HeaderMap,
) -> Response {
    use tokio::io::{AsyncReadExt, AsyncSeekExt};
    if !crate::mcp::enabled() {
        return StatusCode::FORBIDDEN.into_response();
    }
    let principal = match crate::mcp::access::resolve(bearer_of(&headers).as_deref()) {
        Some(p) => p,
        None => return unauthorized(),
    };
    let host = headers
        .get("host")
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if headers.contains_key("origin") || !is_loopback_host(host) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(digest) = headers
        .get("if-match")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim_matches('"').to_owned())
    else {
        return StatusCode::PRECONDITION_REQUIRED.into_response();
    };
    let (_, last) = match crate::mcp::artifacts::preflight(&principal, &id, &digest, None) {
        Ok(size) => size,
        Err(e) if e == "ARTIFACT_REVISION_MISMATCH" => {
            return StatusCode::PRECONDITION_FAILED.into_response()
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if crate::mcp::artifacts::range(headers.get("range").and_then(|v| v.to_str().ok()), last + 1)
        .is_err()
    {
        return (
            StatusCode::RANGE_NOT_SATISFIABLE,
            [("content-range", format!("bytes */{}", last + 1))],
        )
            .into_response();
    }
    let permit = match crate::mcp::artifacts::admit() {
        Ok(p) => p,
        Err(_) => return StatusCode::TOO_MANY_REQUESTS.into_response(),
    };
    let p = principal.clone();
    let aid = id.clone();
    let (snapshot, permit) = match omniget_core::core::blocking::spawn_blocking(move || {
        crate::mcp::artifacts::open(&p, &aid, &digest).map(|s| (s, permit))
    })
    .await
    {
        Ok(Ok(s)) => s,
        Ok(Err(e)) if e == "ARTIFACT_REVISION_MISMATCH" => {
            return StatusCode::PRECONDITION_FAILED.into_response()
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let bytes = snapshot.bytes;
    let (start, end) = match crate::mcp::artifacts::range(
        headers.get("range").and_then(|v| v.to_str().ok()),
        bytes,
    ) {
        Ok(r) => r,
        Err(_) => {
            return (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [("content-range", format!("bytes */{bytes}"))],
            )
                .into_response()
        }
    };
    let digest = snapshot.digest;
    let mut file = tokio::fs::File::from_std(snapshot.file);
    if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let length = end - start + 1;
    let stream = futures::stream::try_unfold(
        (file, length, principal, id, permit),
        |(mut file, left, p, id, permit)| async move {
            if left == 0 {
                return Ok::<_, std::io::Error>(None);
            }
            let cp = p.clone();
            let cid = id.clone();
            let permitted = omniget_core::core::blocking::spawn_blocking(move || {
                crate::mcp::artifacts::authorized(&cp, &cid)
            })
            .await;
            if !matches!(permitted, Ok(Ok(()))) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "ARTIFACT_ACCESS_REVOKED",
                ));
            }
            let mut buf = vec![0u8; left.min(65536) as usize];
            let n = file.read(&mut buf).await?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "ARTIFACT_INCOMPLETE",
                ));
            }
            buf.truncate(n);
            Ok(Some((buf, (file, left - n as u64, p, id, permit))))
        },
    );
    let partial = headers.contains_key("range");
    let mut response = Response::builder()
        .status(if partial {
            StatusCode::PARTIAL_CONTENT
        } else {
            StatusCode::OK
        })
        .header("content-type", "application/octet-stream")
        .header("content-length", length)
        .header("etag", format!("\"{digest}\""))
        .header("accept-ranges", "bytes")
        .header("cache-control", "private, no-store")
        .header("x-content-type-options", "nosniff")
        .header("content-disposition", "attachment");
    if partial {
        response = response.header("content-range", format!("bytes {start}-{end}/{bytes}"));
    }
    response
        .body(axum::body::Body::from_stream(stream))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

pub async fn assist_mcp_response(
    db: &omniget_core::core::assist::db::AssistDb,
    headers: &HeaderMap,
    body: &[u8],
) -> (StatusCode, Option<serde_json::Value>) {
    if body.len() > MCP_BODY_LIMIT {
        return (StatusCode::PAYLOAD_TOO_LARGE, None);
    }
    // WHY: Authenticate before allocating a JSON tree. Dispatch rechecks expiry and revocation.
    let Some(token) = bearer_of(headers)
        .filter(|t| omniget_core::core::assist::projection::validate(db, t, now_ms()).is_some())
    else {
        return (StatusCode::UNAUTHORIZED, None);
    };
    let msg: serde_json::Value = match serde_json::from_slice(body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Some(
                    serde_json::json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": "parse error" } }),
                ),
            );
        }
    };
    if let Some(err) = msg
        .as_array()
        .and_then(|batch| crate::mcp::batch_shape_error(batch))
    {
        return (StatusCode::OK, Some(err));
    }
    match omniget_core::core::assist::projection::handle(db, Some(&token), &msg).await {
        Err(_) => (StatusCode::UNAUTHORIZED, None),
        Ok(Some(reply)) => (StatusCode::OK, Some(reply)),
        Ok(None) => (StatusCode::ACCEPTED, None),
    }
}

async fn assist_mcp_post(headers: HeaderMap, body: axum::body::Bytes) -> Response {
    let db = match omniget_core::core::assist::db::global() {
        Ok(db) => db,
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    match assist_mcp_response(&db, &headers, &body).await {
        (status, Some(v)) => (status, Json(v)).into_response(),
        (StatusCode::UNAUTHORIZED, None) => unauthorized(),
        (status, None) => status.into_response(),
    }
}

async fn mcp_get() -> Response {
    StatusCode::METHOD_NOT_ALLOWED.into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn assist_requires_a_grant_before_parsing_and_limits_batches() {
        use omniget_core::core::assist::{db::AssistDb, projection};
        let db = AssistDb::open_in_memory().unwrap();
        let mut headers = HeaderMap::new();
        assert_eq!(
            assist_mcp_response(&db, &headers, b"{").await,
            (StatusCode::UNAUTHORIZED, None)
        );
        let grant = projection::issue(&db, "sample", "fixture", None, &[], false, 60_000).unwrap();
        headers.insert(
            "authorization",
            format!("Bearer {}", grant.token).parse().unwrap(),
        );
        assert_eq!(
            assist_mcp_response(&db, &headers, b"{").await.0,
            StatusCode::BAD_REQUEST
        );
        let ping = serde_json::json!({"jsonrpc":"2.0", "id":1, "method":"ping"});
        let batch = serde_json::to_vec(&vec![ping.clone(); crate::mcp::BATCH_MAX + 1]).unwrap();
        let (_, error) = assist_mcp_response(&db, &headers, &batch).await;
        assert_eq!(error.unwrap()["error"]["code"], -32600);
        let (_, ok) = assist_mcp_response(&db, &headers, ping.to_string().as_bytes()).await;
        assert_eq!(ok.unwrap()["result"], serde_json::json!({}));
    }

    #[test]
    fn queue_receipts_are_opt_in_and_keep_draft_intent() {
        let request: EnqueueRequest =
            serde_json::from_str(r#"{"url":"https://example.org/video"}"#).unwrap();
        assert!(!request.wait_for_result);
        let request: EnqueueRequest = serde_json::from_str(
            r#"{"url":"https://example.org/video","draft":true,"waitForResult":true}"#,
        )
        .unwrap();
        assert!(request.wait_for_result);
        assert_eq!(request.payload.draft, Some(true));
    }

    fn headers(host: &str, origin: Option<&str>) -> HeaderMap {
        let mut h = HeaderMap::new();
        h.insert("host", host.parse().unwrap());
        if let Some(o) = origin {
            h.insert("origin", o.parse().unwrap());
        }
        h
    }

    #[test]
    fn the_old_token_is_refused_after_rotation() {
        let bearer = |token: &str| {
            let mut h = HeaderMap::new();
            h.insert("authorization", format!("Bearer {token}").parse().unwrap());
            h
        };
        assert!(bearer_matches(&bearer("old"), None, "old"));
        assert!(!bearer_matches(&bearer("old"), Some("new"), "old"));
        assert!(bearer_matches(&bearer("new"), Some("new"), "old"));
        assert!(!bearer_matches(&HeaderMap::new(), Some("new"), "old"));
    }

    const FIREFOX: &str = "moz-extension://3f1c2a9e-5b7d-4c11-9a0e-6f2d8b7c4e10";

    #[test]
    fn an_extension_that_cannot_pair_is_recognized() {
        for old in ["0.4.1", "0.4", "0.3.9"] {
            assert!(extension_is_too_old(Some(old)), "{old}");
        }
        for fine in [Some("0.4.2"), Some("0.4.10"), Some("1.0"), Some("x"), None] {
            assert!(!extension_is_too_old(fine), "{fine:?}");
        }
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../../browser-extension/chrome/manifest.json"
        ))
        .unwrap();
        assert!(!extension_is_too_old(manifest["version"].as_str()));
    }

    #[test]
    fn pairing_needs_an_extension_origin() {
        for (host, origin) in [
            ("127.0.0.1:47720", KEYED_EXTENSION_ORIGIN),
            ("localhost:47721", FIREFOX),
        ] {
            assert_eq!(
                pair_origin(&headers(host, Some(origin))).as_deref(),
                Some(origin)
            );
        }
        for (host, origin) in [
            ("127.0.0.1:47720", None),
            ("127.0.0.1:47720", Some("chrome-extension://abcdef")),
            (
                "127.0.0.1:47720",
                Some("chrome-extension://dkjelkhaaakffpghdfalobccaaipajip.evil.example"),
            ),
            ("127.0.0.1:47720", Some("moz-extension://evil.example")),
            ("127.0.0.1:47720", Some("http://127.0.0.1:47720")),
            ("127.0.0.1:47720", Some("https://evil.example")),
            ("127.0.0.1:47720", Some("null")),
            ("evil.example:47720", None),
            ("evil.example:47720", Some(KEYED_EXTENSION_ORIGIN)),
        ] {
            assert_eq!(
                pair_origin(&headers(host, origin)),
                None,
                "{host} {origin:?}"
            );
        }
    }

    #[test]
    fn the_pinned_chrome_id_matches_the_manifest_key() {
        use base64::Engine as _;
        use sha2::Digest as _;
        let manifest: serde_json::Value = serde_json::from_str(include_str!(
            "../../../browser-extension/chrome/manifest.json"
        ))
        .unwrap();
        let key = base64::engine::general_purpose::STANDARD
            .decode(manifest["key"].as_str().unwrap())
            .unwrap();
        let id: String = hex::encode(sha2::Sha256::digest(key))[..32]
            .chars()
            .map(|c| (b'a' + c.to_digit(16).unwrap() as u8) as char)
            .collect();
        assert_eq!(KEYED_EXTENSION_ORIGIN, format!("chrome-extension://{id}"));
    }

    fn window(until_ms: i64, origin: Option<&str>) -> std::sync::Mutex<Option<PairWindow>> {
        std::sync::Mutex::new(Some(PairWindow {
            until_ms,
            origin: origin.map(str::to_string),
        }))
    }

    #[test]
    fn another_extension_cannot_take_or_close_an_approved_window() {
        let w = window(2_000, Some(FIREFOX));
        let other = "moz-extension://00000000-0000-4000-8000-000000000000";
        assert!(!claim_pairing_window_at(&w, other, 1_000));
        assert!(claim_pairing_window_at(&w, FIREFOX, 1_000));
        assert!(!claim_pairing_window_at(&w, FIREFOX, 1_000));
    }

    #[test]
    fn a_window_opened_from_settings_admits_only_the_known_id() {
        let unknown = "chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
        let w = window(2_000, None);
        assert!(!claim_pairing_window_at(&w, unknown, 1_000));
        assert!(!claim_pairing_window_at(&w, FIREFOX, 1_000));
        assert!(claim_pairing_window_at(&w, KEYED_EXTENSION_ORIGIN, 1_000));
    }

    #[test]
    fn pairing_window_claim_is_atomic_and_single_use() {
        let now = 1_000_000i64;
        assert!(!claim_pairing_window_at(
            &window(now, Some(FIREFOX)),
            FIREFOX,
            now
        ));

        let window = Arc::new(window(now + 60_000, Some(FIREFOX)));
        let barrier = Arc::new(std::sync::Barrier::new(16));
        let handles: Vec<_> = (0..16)
            .map(|_| {
                let w = Arc::clone(&window);
                let b = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    b.wait();
                    claim_pairing_window_at(&w, FIREFOX, now)
                })
            })
            .collect();
        let winners = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|&ok| ok)
            .count();
        assert_eq!(winners, 1);
        assert_eq!(*window.lock().unwrap(), None);
    }

    #[test]
    fn video_lookup_parser_builds_merged_choices_and_subtitles() {
        let sample = serde_json::json!({
            "title": "Sample Video",
            "duration": 90.5,
            "thumbnail": "https://cdn.example/thumb.jpg",
            "extractor_key": "Youtube",
            "formats": [
                { "format_id": "137", "ext": "mp4", "width": 1920, "height": 1080, "fps": 60.0, "vcodec": "avc1", "acodec": "none", "filesize": 50000000 },
                { "format_id": "140", "ext": "m4a", "vcodec": "none", "acodec": "mp4a", "abr": 128.0, "filesize_approx": 1500000 }
            ],
            "subtitles": {
                "en": [{ "name": "English" }]
            },
            "automatic_captions": {
                "pt": [{ "name": "Portuguese" }]
            }
        });
        let snap = parse_video_lookup_json("tok123".to_string(), &sample);
        assert_eq!(snap.state, "ready");
        assert_eq!(snap.title.as_deref(), Some("Sample Video"));
        assert_eq!(snap.choices.len(), 2);
        assert_eq!(snap.choices[0].id, "137+140");
        assert!(!snap.choices[0].silent);
        assert!(snap.choices[1].audio);
        assert!(snap.choices[1].approx);
        assert_eq!(snap.subtitles.len(), 2);
        assert!(!snap.subtitles[0].auto);
        assert!(snap.subtitles[1].auto);
    }

    #[test]
    fn sanitize_pair_field_strips_controls_and_bounds_length() {
        assert_eq!(sanitize_pair_field(None), None);
        assert_eq!(sanitize_pair_field(Some("  \r\n\t  ")), None);
        assert_eq!(
            sanitize_pair_field(Some("  Chrome\n\t134  ")),
            Some("Chrome134".to_string())
        );
        let long = "a".repeat(PAIR_FIELD_MAX_CHARS + 20);
        assert_eq!(
            sanitize_pair_field(Some(&long)).unwrap().len(),
            PAIR_FIELD_MAX_CHARS
        );
    }
}
