pub mod downloads;
pub mod proxy;
pub mod rpc;

use std::collections::HashMap;
use std::convert::Infallible;
use std::io::SeekFrom;
use std::net::SocketAddr;
use std::path::{Component, Path as FsPath, PathBuf};
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use clap::Args;
use omniget_core::core::tube::client::TubeClient;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;
use tower_http::cors::{Any, CorsLayer};

use crate::commands::common;
use crate::reporter;

use self::downloads::{DownloadManager, EnqueuePayload};
use self::proxy::MediaProxyStore;

const SESSION_COOKIE: &str = "omniget_session";
const FALLBACK_WEB_UI: &str = include_str!("web_ui.html");

#[derive(Args, Debug, Clone)]
pub struct ServeArgs {
    #[arg(
        long,
        default_value = "127.0.0.1:47740",
        help = "Address and port to bind (e.g. 127.0.0.1:47740 or 0.0.0.0:47740)"
    )]
    pub bind: String,

    #[arg(
        long,
        help = "Access token required for API/Web requests (or env OMNIGET_SERVER_TOKEN; auto-generated when binding non-loopback)"
    )]
    pub token: Option<String>,

    #[arg(
        long,
        help = "Allow unauthenticated access even on non-loopback addresses (use only on trusted networks)"
    )]
    pub no_auth: bool,

    #[arg(
        long,
        help = "Directory with built SvelteKit web frontend (falls back to embedded Web Studio)"
    )]
    pub web_dir: Option<PathBuf>,

    #[arg(
        long,
        help = "Directory where server downloads are saved (default: ~/Downloads/OmniGet)"
    )]
    pub download_dir: Option<PathBuf>,

    #[arg(
        long,
        default_value = "en-US",
        help = "Language/region for YouTube and YouTube Music (e.g. pt-BR, en-US)"
    )]
    pub lang: String,

    #[arg(
        long,
        default_value = "3",
        help = "Maximum concurrent server downloads"
    )]
    pub max_concurrent: usize,
}

#[derive(Clone)]
pub struct AuthConfig {
    token: Option<String>,
    session_hash: Option<String>,
}

impl AuthConfig {
    pub fn new(token: Option<String>) -> Self {
        let token = token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let session_hash = token.as_deref().map(hash_token);
        Self {
            token,
            session_hash,
        }
    }

    pub fn is_required(&self) -> bool {
        self.token.is_some()
    }

    pub fn verify_token(&self, candidate: &str) -> bool {
        match self.token.as_deref() {
            None => true,
            Some(expected) => {
                constant_time_eq::constant_time_eq(candidate.trim().as_bytes(), expected.as_bytes())
            }
        }
    }

    pub fn verify_session_cookie(&self, cookie_header: &str) -> bool {
        let Some(expected) = self.session_hash.as_deref() else {
            return true;
        };
        for part in cookie_header.split(';') {
            let Some((k, v)) = part.trim().split_once('=') else {
                continue;
            };
            if k.trim() == SESSION_COOKIE
                && constant_time_eq::constant_time_eq(v.trim().as_bytes(), expected.as_bytes())
            {
                return true;
            }
        }
        false
    }

    pub fn is_request_authorized(&self, headers: &HeaderMap, query: Option<&str>) -> bool {
        if !self.is_required() {
            return true;
        }
        if let Some(auth) = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
        {
            if let Some(bearer) = auth
                .strip_prefix("Bearer ")
                .or_else(|| auth.strip_prefix("bearer "))
            {
                if self.verify_token(bearer) {
                    return true;
                }
            }
        }
        if let Some(tok) = headers.get("x-omniget-token").and_then(|v| v.to_str().ok()) {
            if self.verify_token(tok) {
                return true;
            }
        }
        if let Some(cookie) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) {
            if self.verify_session_cookie(cookie) {
                return true;
            }
        }
        if let Some(q) = query {
            for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
                if k == "token" && self.verify_token(&v) {
                    return true;
                }
            }
        }
        false
    }
}

pub struct ServerState {
    pub auth: AuthConfig,
    pub tube: Arc<TubeClient>,
    pub downloads: Arc<DownloadManager>,
    pub media_proxy: Arc<MediaProxyStore>,
    pub web_dir: Option<PathBuf>,
}

impl ServerState {
    pub async fn resolve_proxied_streams(
        &self,
        video_id: &str,
        music: bool,
    ) -> Result<Value, String> {
        let streams = self.tube.streams(video_id, music).await?;
        let proxy_audio_url = streams.audio.as_ref().and_then(|f| {
            self.media_proxy
                .register(f.url.clone(), Some(f.mime.clone()))
                .ok()
                .map(|t| format!("/api/v1/media/proxy/{t}"))
        });
        let proxy_video_url = streams.video.as_ref().and_then(|f| {
            self.media_proxy
                .register(f.url.clone(), Some(f.mime.clone()))
                .ok()
                .map(|t| format!("/api/v1/media/proxy/{t}"))
        });
        let proxy_muxed_url = streams.muxed.as_ref().and_then(|f| {
            self.media_proxy
                .register(f.url.clone(), Some(f.mime.clone()))
                .ok()
                .map(|t| format!("/api/v1/media/proxy/{t}"))
        });
        let mut val = serde_json::to_value(&streams).map_err(|e| e.to_string())?;
        if let Some(obj) = val.as_object_mut() {
            obj.insert("proxy_audio_url".into(), json!(proxy_audio_url));
            obj.insert("proxy_video_url".into(), json!(proxy_video_url));
            obj.insert("proxy_muxed_url".into(), json!(proxy_muxed_url));
        }
        Ok(val)
    }
}

pub async fn execute(args: ServeArgs, proxy: Option<String>) -> Result<()> {
    common::init_cli_runtime(proxy.as_deref())?;

    let addr: SocketAddr = args
        .bind
        .parse()
        .with_context(|| format!("invalid --bind address: {}", args.bind))?;
    let is_loopback = addr.ip().is_loopback();

    let explicit_token = args
        .token
        .or_else(|| std::env::var("OMNIGET_SERVER_TOKEN").ok())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());

    let (token, generated) = match (explicit_token, args.no_auth, is_loopback) {
        (Some(t), _, _) => (Some(t), false),
        (None, true, _) => (None, false),
        (None, false, true) => (None, false),
        (None, false, false) => (Some(generate_token()), true),
    };

    let download_dir = args
        .download_dir
        .unwrap_or_else(reporter::default_output_dir);
    let web_dir = args.web_dir.filter(|p| p.join("index.html").is_file());

    let state = Arc::new(ServerState {
        auth: AuthConfig::new(token.clone()),
        tube: Arc::new(TubeClient::from_language(&args.lang)),
        downloads: Arc::new(DownloadManager::new(
            download_dir.clone(),
            args.max_concurrent,
        )),
        media_proxy: Arc::new(MediaProxyStore::new()),
        web_dir: web_dir.clone(),
    });

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    let bound = listener.local_addr()?;

    println!("OmniGet server listening on http://{bound}");
    println!("  Download dir : {}", download_dir.display());
    println!(
        "  Web frontend : {}",
        web_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "embedded Web Studio".to_string())
    );
    if let Some(ref t) = token {
        if generated {
            println!("  Auth token   : {t}  (auto-generated for non-loopback bind)");
        } else {
            println!("  Auth         : enabled (token required)");
        }
    } else if !is_loopback {
        println!("  Auth         : DISABLED (--no-auth on non-loopback address)");
    } else {
        println!("  Auth         : disabled (loopback only)");
    }

    let app = build_router(state);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

pub fn build_router(state: Arc<ServerState>) -> Router {
    let public_api = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/capabilities", get(capabilities))
        .route("/api/v1/auth/status", get(auth_status))
        .route("/api/v1/auth/login", post(auth_login))
        .route("/api/v1/auth/logout", post(auth_logout))
        .route("/api/v1/media/proxy/{token}", get(media_proxy));

    let protected_api = Router::new()
        .route("/api/v1/info", get(media_info))
        .route(
            "/api/v1/downloads",
            get(list_downloads).post(create_download),
        )
        .route(
            "/api/v1/downloads/{id}",
            get(get_download).delete(delete_download),
        )
        .route("/api/v1/downloads/{id}/file", get(download_file))
        .route("/api/v1/events", get(events_sse))
        .route("/api/v1/tube/home", get(tube_home))
        .route("/api/v1/tube/search", get(tube_search))
        .route("/api/v1/tube/watch/{id}", get(tube_watch))
        .route("/api/v1/tube/channel/{id}", get(tube_channel))
        .route("/api/v1/tube/playlist/{id}", get(tube_playlist))
        .route("/api/v1/tube/streams/{id}", get(tube_streams))
        .route("/api/v1/music/home", get(music_home))
        .route("/api/v1/music/explore", get(music_explore))
        .route("/api/v1/music/search", get(music_search))
        .route("/api/v1/music/album/{id}", get(music_album))
        .route("/api/v1/music/artist/{id}", get(music_artist))
        .route("/api/v1/music/playlist/{id}", get(music_playlist))
        .route("/api/v1/music/streams/{id}", get(music_streams))
        .route("/api/v1/music/lyrics/{id}", get(music_lyrics))
        .route("/api/v1/rpc/{cmd}", post(rpc_call))
        .route_layer(middleware::from_fn_with_state(
            Arc::clone(&state),
            require_auth,
        ));

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods([Method::GET, Method::POST, Method::DELETE, Method::OPTIONS])
        .allow_headers(Any);

    Router::new()
        .merge(public_api)
        .merge(protected_api)
        .fallback(get(serve_web))
        .layer(cors)
        .with_state(state)
}

async fn require_auth(State(state): State<Arc<ServerState>>, req: Request, next: Next) -> Response {
    if state
        .auth
        .is_request_authorized(req.headers(), req.uri().query())
    {
        return next.run(req).await;
    }
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({ "error": "authentication required" })),
    )
        .into_response()
}

async fn health() -> impl IntoResponse {
    Json(json!({
        "ok": true,
        "mode": "server",
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn capabilities(State(state): State<Arc<ServerState>>) -> impl IntoResponse {
    let ytdlp = reporter::find_yt_dlp().await.is_ok();
    let ffmpeg = omniget_core::core::dependencies::find_tool("ffmpeg")
        .await
        .is_some();
    Json(json!({
        "mode": "server",
        "version": env!("CARGO_PKG_VERSION"),
        "auth_required": state.auth.is_required(),
        "web_frontend": if state.web_dir.is_some() { "svelte" } else { "embedded" },
        "features": {
            "tube": true,
            "music": true,
            "downloads": true,
            "rpc": true,
            "media_proxy": true,
        },
        "tools": {
            "yt_dlp": ytdlp,
            "ffmpeg": ffmpeg,
        },
        "rpc_commands": rpc::ALLOWED_COMMANDS,
    }))
}

async fn auth_status(
    State(state): State<Arc<ServerState>>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let authenticated = state.auth.is_request_authorized(&headers, None);
    Json(json!({
        "auth_required": state.auth.is_required(),
        "authenticated": authenticated,
    }))
}

#[derive(Deserialize)]
struct LoginReq {
    token: String,
}

async fn auth_login(State(state): State<Arc<ServerState>>, Json(body): Json<LoginReq>) -> Response {
    if !state.auth.verify_token(&body.token) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": "invalid token" })),
        )
            .into_response();
    }
    let mut resp = Json(json!({ "ok": true })).into_response();
    if let Some(ref hash) = state.auth.session_hash {
        let cookie =
            format!("{SESSION_COOKIE}={hash}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000");
        if let Ok(hv) = HeaderValue::from_str(&cookie) {
            resp.headers_mut().insert(header::SET_COOKIE, hv);
        }
    }
    resp
}

async fn auth_logout() -> Response {
    let mut resp = Json(json!({ "ok": true })).into_response();
    if let Ok(hv) = HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
    )) {
        resp.headers_mut().insert(header::SET_COOKIE, hv);
    }
    resp
}

async fn media_proxy(
    State(state): State<Arc<ServerState>>,
    Path(token): Path<String>,
    headers: HeaderMap,
) -> Response {
    state.media_proxy.stream(&token, &headers).await
}

async fn media_info(Query(q): Query<HashMap<String, String>>) -> Response {
    let Some(url) = q.get("url").map(|s| s.trim()).filter(|s| !s.is_empty()) else {
        return err_json(StatusCode::BAD_REQUEST, "missing query parameter: url");
    };
    let registry = common::core_platform_registry();
    match common::resolve_media_info(&registry, url).await {
        Ok((platform, info)) => Json(json!({
            "platform": platform.name(),
            "info": info,
        }))
        .into_response(),
        Err(e) => err_json(StatusCode::BAD_GATEWAY, &e.to_string()),
    }
}

async fn list_downloads(State(state): State<Arc<ServerState>>) -> impl IntoResponse {
    Json(state.downloads.list())
}

async fn create_download(
    State(state): State<Arc<ServerState>>,
    Json(payload): Json<EnqueuePayload>,
) -> Response {
    match state.downloads.enqueue(payload) {
        Ok(job) => (StatusCode::ACCEPTED, Json(job)).into_response(),
        Err(e) => err_json(StatusCode::BAD_REQUEST, &e),
    }
}

async fn get_download(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    match state.downloads.get(&id) {
        Some(job) => Json(job).into_response(),
        None => err_json(StatusCode::NOT_FOUND, "download not found"),
    }
}

async fn delete_download(
    State(state): State<Arc<ServerState>>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let delete_file = q
        .get("delete_file")
        .is_some_and(|v| v == "1" || v == "true");
    if state.downloads.remove(&id, delete_file) {
        Json(json!({ "removed": true })).into_response()
    } else {
        err_json(StatusCode::NOT_FOUND, "download not found")
    }
}

async fn download_file(
    State(state): State<Arc<ServerState>>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(job) = state.downloads.get(&id) else {
        return err_json(StatusCode::NOT_FOUND, "download not found");
    };
    let Some(path_str) = job.output_path else {
        return err_json(StatusCode::CONFLICT, "download file not ready");
    };
    let path = PathBuf::from(&path_str);
    let Ok(canonical) = path.canonicalize() else {
        return err_json(StatusCode::NOT_FOUND, "file no longer exists on disk");
    };
    let Ok(base) = state.downloads.download_dir().canonicalize() else {
        return err_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "download dir unavailable",
        );
    };
    if !canonical.starts_with(&base) {
        return err_json(StatusCode::FORBIDDEN, "path outside download directory");
    }
    serve_file_with_range(&canonical, &headers).await
}

async fn events_sse(
    State(state): State<Arc<ServerState>>,
) -> Sse<impl futures::Stream<Item = Result<Event, Infallible>>> {
    let mut rx = state.downloads.subscribe();
    let stream = async_stream::stream! {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    if let Ok(data) = serde_json::to_string(&ev) {
                        yield Ok(Event::default().data(data));
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Sse::new(stream).keep_alive(KeepAlive::default())
}

async fn tube_home(
    State(state): State<Arc<ServerState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    to_json_resp(state.tube.home(q.get("params").map(String::as_str)).await)
}

async fn tube_search(
    State(state): State<Arc<ServerState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let query = q.get("q").map(String::as_str).unwrap_or("");
    let filter = q.get("filter").map(String::as_str);
    to_json_resp(state.tube.search(query, filter).await)
}

async fn tube_watch(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.tube.watch(&id).await)
}

async fn tube_channel(
    State(state): State<Arc<ServerState>>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    to_json_resp(
        state
            .tube
            .channel(&id, q.get("tab").map(String::as_str))
            .await,
    )
}

async fn tube_playlist(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.tube.playlist(&id).await)
}

async fn tube_streams(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.resolve_proxied_streams(&id, false).await)
}

async fn music_home(
    State(state): State<Arc<ServerState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    to_json_resp(
        state
            .tube
            .music_home(q.get("params").map(String::as_str))
            .await,
    )
}

async fn music_explore(State(state): State<Arc<ServerState>>) -> Response {
    to_json_resp(state.tube.music_explore().await)
}

async fn music_search(
    State(state): State<Arc<ServerState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let query = q.get("q").map(String::as_str).unwrap_or("");
    let filter = q.get("filter").map(String::as_str);
    to_json_resp(state.tube.music_search(query, filter).await)
}

async fn music_album(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.tube.music_album(&id).await)
}

async fn music_artist(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.tube.music_artist(&id).await)
}

async fn music_playlist(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.tube.music_playlist(&id).await)
}

async fn music_streams(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.resolve_proxied_streams(&id, true).await)
}

async fn music_lyrics(State(state): State<Arc<ServerState>>, Path(id): Path<String>) -> Response {
    to_json_resp(state.tube.music_lyrics(&id).await)
}

async fn rpc_call(
    State(state): State<Arc<ServerState>>,
    Path(cmd): Path<String>,
    body: Option<Json<Value>>,
) -> Response {
    let args = body.map(|Json(v)| v).unwrap_or_else(|| json!({}));
    match rpc::dispatch(&state, &cmd, args).await {
        Ok(val) => Json(val).into_response(),
        Err((status, msg)) => err_json(status, &msg),
    }
}

async fn serve_web(State(state): State<Arc<ServerState>>, req: Request) -> Response {
    let req_path = req.uri().path();
    if req_path.starts_with("/api/") {
        return err_json(StatusCode::NOT_FOUND, "api endpoint not found");
    }
    let Some(ref web_dir) = state.web_dir else {
        return Html(FALLBACK_WEB_UI).into_response();
    };
    let rel = req_path.trim_start_matches('/');
    if !rel.is_empty() {
        if let Some(candidate) = safe_join(web_dir, rel) {
            if candidate.is_file() {
                return serve_static_file(&candidate).await;
            }
        }
    }
    serve_static_file(&web_dir.join("index.html")).await
}

fn safe_join(root: &FsPath, rel: &str) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    for comp in FsPath::new(rel).components() {
        match comp {
            Component::Normal(seg) => out.push(seg),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

async fn serve_static_file(path: &FsPath) -> Response {
    let Ok(bytes) = tokio::fs::read(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = guess_mime(path);
    ([(header::CONTENT_TYPE, mime)], bytes).into_response()
}

async fn serve_file_with_range(path: &FsPath, headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return err_json(StatusCode::NOT_FOUND, "unable to open file");
    };
    let Ok(meta) = file.metadata().await else {
        return err_json(StatusCode::INTERNAL_SERVER_ERROR, "unable to stat file");
    };
    let len = meta.len();
    let mime = guess_mime(path);
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("download");

    if let Some((start, end)) = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(|h| parse_range(h, len))
    {
        if start <= end && end < len {
            let count = end - start + 1;
            if file.seek(SeekFrom::Start(start)).await.is_ok() {
                let body = Body::from_stream(ReaderStream::new(file.take(count)));
                let mut resp = Response::new(body);
                *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
                let h = resp.headers_mut();
                h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
                h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                if let Ok(v) = HeaderValue::from_str(&count.to_string()) {
                    h.insert(header::CONTENT_LENGTH, v);
                }
                if let Ok(v) = HeaderValue::from_str(&format!("bytes {start}-{end}/{len}")) {
                    h.insert(header::CONTENT_RANGE, v);
                }
                return resp;
            }
        }
    }

    let body = Body::from_stream(ReaderStream::new(file));
    let mut resp = Response::new(body);
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(&len.to_string()) {
        h.insert(header::CONTENT_LENGTH, v);
    }
    if let Ok(v) = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        filename.replace('"', "")
    )) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    resp
}

fn parse_range(header_val: &str, len: u64) -> Option<(u64, u64)> {
    if len == 0 {
        return None;
    }
    let spec = header_val.strip_prefix("bytes=")?.split(',').next()?.trim();
    let (a, b) = spec.split_once('-')?;
    if a.is_empty() {
        let suffix: u64 = b.parse().ok()?;
        Some((len.saturating_sub(suffix), len - 1))
    } else {
        let start: u64 = a.parse().ok()?;
        let end = if b.is_empty() {
            len - 1
        } else {
            b.parse::<u64>().ok()?.min(len - 1)
        };
        Some((start, end))
    }
}

fn guess_mime(path: &FsPath) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mp3") => "audio/mpeg",
        Some("m4a") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("opus" | "ogg") => "audio/ogg",
        Some("wav") => "audio/wav",
        _ => "application/octet-stream",
    }
}

fn to_json_resp<T: Serialize>(res: Result<T, String>) -> Response {
    match res {
        Ok(v) => Json(v).into_response(),
        Err(e) => err_json(StatusCode::BAD_GATEWAY, &e),
    }
}

fn err_json(status: StatusCode, msg: &str) -> Response {
    (status, Json(json!({ "error": msg }))).into_response()
}

fn hash_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

fn generate_token() -> String {
    let mut buf = [0u8; 24];
    rand::Rng::fill_bytes(&mut rand::rng(), &mut buf);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(buf)
}

pub fn normalize_server_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = url::Url::parse(trimmed).with_context(|| format!("invalid server URL: {raw}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("server URL must use http or https");
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn spawn_test_server(token: Option<&str>) -> (SocketAddr, reqwest::Client) {
        let state = Arc::new(ServerState {
            auth: AuthConfig::new(token.map(str::to_string)),
            tube: Arc::new(TubeClient::new("en", "US")),
            downloads: Arc::new(DownloadManager::new(std::env::temp_dir(), 2)),
            media_proxy: Arc::new(MediaProxyStore::new()),
            web_dir: None,
        });
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("bind test listener");
        let addr = listener.local_addr().expect("local addr");
        let app = build_router(state);
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        let client = reqwest::Client::builder()
            .no_proxy()
            .build()
            .expect("build reqwest client");
        (addr, client)
    }

    #[tokio::test]
    async fn health_capabilities_and_web_ui_are_served() {
        let (addr, client) = spawn_test_server(None).await;
        let base = format!("http://{addr}");

        let health: Value = client
            .get(format!("{base}/api/v1/health"))
            .send()
            .await
            .expect("health")
            .json()
            .await
            .expect("json");
        assert_eq!(health["ok"], true);
        assert_eq!(health["mode"], "server");

        let caps: Value = client
            .get(format!("{base}/api/v1/capabilities"))
            .send()
            .await
            .expect("caps")
            .json()
            .await
            .expect("json");
        assert_eq!(caps["features"]["tube"], true);
        assert_eq!(caps["features"]["music"], true);
        assert_eq!(caps["features"]["downloads"], true);

        let html = client
            .get(format!("{base}/"))
            .send()
            .await
            .expect("root")
            .text()
            .await
            .expect("html");
        assert!(html.contains("OmniGet"));
    }

    #[tokio::test]
    async fn auth_blocks_protected_routes_until_token_provided() {
        let (addr, client) = spawn_test_server(Some("secret-token-123")).await;
        let base = format!("http://{addr}");

        let unauth = client
            .get(format!("{base}/api/v1/downloads"))
            .send()
            .await
            .expect("unauth");
        assert_eq!(unauth.status(), reqwest::StatusCode::UNAUTHORIZED);

        let authed = client
            .get(format!("{base}/api/v1/downloads"))
            .header("Authorization", "Bearer secret-token-123")
            .send()
            .await
            .expect("authed");
        assert_eq!(authed.status(), reqwest::StatusCode::OK);

        let denied_rpc = client
            .post(format!("{base}/api/v1/rpc/cookies_read"))
            .header("Authorization", "Bearer secret-token-123")
            .json(&json!({}))
            .send()
            .await
            .expect("denied rpc");
        assert_eq!(denied_rpc.status(), reqwest::StatusCode::FORBIDDEN);

        let allowed_rpc = client
            .post(format!("{base}/api/v1/rpc/get_queue"))
            .header("Authorization", "Bearer secret-token-123")
            .json(&json!({}))
            .send()
            .await
            .expect("allowed rpc");
        assert_eq!(allowed_rpc.status(), reqwest::StatusCode::OK);
    }

    #[test]
    fn safe_join_blocks_traversal() {
        let root = FsPath::new("/srv/web");
        assert_eq!(
            safe_join(root, "assets/app.js"),
            Some(PathBuf::from("/srv/web/assets/app.js"))
        );
        assert_eq!(safe_join(root, "../etc/passwd"), None);
    }

    #[test]
    fn parses_http_byte_ranges() {
        assert_eq!(parse_range("bytes=0-99", 1000), Some((0, 99)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=0-5000", 1000), Some((0, 999)));
    }
}
