use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path as AxumPath, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use base64::Engine as _;
use omniget_core::core::media_library::{self, ClonedResource, MediaKind};
use omniget_core::core::share_ai::{self, ShareMeta};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

use crate::core::login_handoff;
use crate::extension_storage::ExtensionCookie;

const PAGE_BODY_LIMIT: usize = 32 * 1024 * 1024;
const SITE_BODY_LIMIT: usize = 64 * 1024 * 1024;
const REPLAY_ISOLATION: &str = "sandbox allow-popups allow-popups-to-escape-sandbox";

static REPLAY_TOKEN: OnceLock<String> = OnceLock::new();

pub fn replay_token() -> &'static str {
    REPLAY_TOKEN.get_or_init(|| {
        let mut bytes = [0u8; 24];
        rand::Rng::fill_bytes(&mut rand::rng(), &mut bytes);
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    })
}

pub fn replay_url_for(port: u16, item_id: i64) -> String {
    format!(
        "http://127.0.0.1:{port}/v1/replay/{}/{item_id}/",
        replay_token()
    )
}

#[derive(Clone)]
struct LibraryBridgeState {
    app: AppHandle,
    token: Arc<String>,
}

#[derive(Deserialize)]
struct CheckQuery {
    url: String,
}

async fn check_downloaded(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Query(q): Query<CheckQuery>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let url = q.url;
    let res = tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::check_url_downloaded(conn, &url))
    })
    .await;

    match res {
        Ok(Ok(Some(item))) => Json(serde_json::json!({
            "ok": true,
            "downloaded": true,
            "item": item,
        }))
        .into_response(),
        Ok(Ok(None)) => Json(serde_json::json!({
            "ok": true,
            "downloaded": false,
        }))
        .into_response(),
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct SavePagePayload {
    url: String,
    #[serde(default)]
    title: String,
    html: String,
}

async fn save_page(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Json(body): Json<SavePagePayload>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        let archive = media_library::default_archive_dir()?;
        media_library::with_default(|conn| {
            media_library::save_web_page(conn, &archive, &body.url, &body.title, &body.html)
        })
    })
    .await;

    match res {
        Ok(Ok(item)) => {
            let _ = st.app.emit("library-updated", &item);
            let port = super::MAIN_PORT.load(std::sync::atomic::Ordering::Relaxed);
            Json(serde_json::json!({
                "ok": true,
                "item": item,
                "replayUrl": replay_url_for(port, item.id),
            }))
            .into_response()
        }
        Ok(Err(e)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct SaveSitePayload {
    url: String,
    #[serde(default)]
    title: String,
    resources: Vec<ClonedResource>,
}

async fn save_site(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Json(body): Json<SaveSitePayload>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        let archive = media_library::default_archive_dir()?;
        media_library::with_default(|conn| {
            media_library::save_cloned_site(conn, &archive, &body.url, &body.title, &body.resources)
        })
    })
    .await;

    match res {
        Ok(Ok(item)) => {
            let _ = st.app.emit("library-updated", &item);
            let port = super::MAIN_PORT.load(std::sync::atomic::Ordering::Relaxed);
            Json(serde_json::json!({
                "ok": true,
                "item": item,
                "replayUrl": replay_url_for(port, item.id),
            }))
            .into_response()
        }
        Ok(Err(e)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct ShareAiPayload {
    item_id: Option<i64>,
    file_path: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    source_url: String,
    #[serde(default)]
    source_site: String,
    max_frames: Option<usize>,
    #[serde(default = "default_true")]
    copy: bool,
}

fn default_true() -> bool {
    true
}

async fn share_ai_endpoint(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Json(body): Json<ShareAiPayload>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let resolved = if let Some(id) = body.item_id {
        match tokio::task::spawn_blocking(move || {
            media_library::with_default(|conn| media_library::get_item(conn, id))
        })
        .await
        {
            Ok(Ok(it)) => Ok((
                PathBuf::from(it.file_path),
                ShareMeta {
                    title: it.title,
                    source_site: it.source_site,
                    source_url: it.source_url,
                    description: it.description,
                    duration_secs: it.duration_secs,
                },
                if it.transcript.trim().is_empty() {
                    None
                } else {
                    Some(it.transcript)
                },
                Some("library".to_string()),
            )),
            Ok(Err(e)) => Err(e.to_string()),
            Err(e) => Err(e.to_string()),
        }
    } else if let Some(fp) = body.file_path {
        Ok((
            PathBuf::from(fp),
            ShareMeta {
                title: body.title,
                source_site: body.source_site,
                source_url: body.source_url,
                description: String::new(),
                duration_secs: None,
            },
            None,
            None,
        ))
    } else {
        Err("item_id or file_path is required".to_string())
    };

    let (media_path, meta, transcript, source) = match resolved {
        Ok(v) => v,
        Err(msg) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "ok": false, "message": msg })),
            )
                .into_response();
        }
    };

    match share_ai::build_share_bundle(
        &media_path,
        meta,
        transcript,
        source,
        body.max_frames,
        body.copy,
    )
    .await
    {
        Ok(bundle) => Json(serde_json::json!({ "ok": true, "bundle": bundle })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct LoginSessionQuery {
    token: String,
}

async fn login_session_get(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Query(q): Query<LoginSessionQuery>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    match login_handoff::get(&q.token) {
        Some(session) => {
            Json(serde_json::json!({ "ok": true, "session": session })).into_response()
        }
        None => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "message": "handoff session not found" })),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginCookiesPayload {
    token: String,
    #[serde(default)]
    cookies: Vec<ExtensionCookie>,
    #[serde(default)]
    source_url: Option<String>,
}

#[derive(Clone, Serialize)]
struct LoginCompletedEvent {
    token: String,
    site: String,
    cookie_count: usize,
}

async fn login_cookies_post(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Json(body): Json<LoginCookiesPayload>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(session) = login_handoff::get(&body.token) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "ok": false, "message": "handoff session not found" })),
        )
            .into_response();
    };
    let sent_domains: Vec<String> = body.cookies.iter().map(|c| c.domain.clone()).collect();
    let scope = login_handoff::cookie_scope(&session.url, &session.domains, &sent_domains);
    let cookies: Vec<ExtensionCookie> = body
        .cookies
        .into_iter()
        .filter(|c| login_handoff::cookie_in_scope(&c.domain, &scope))
        .collect();
    if cookies.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(
                serde_json::json!({ "ok": false, "message": "no cookies supplied for this site" }),
            ),
        )
            .into_response();
    }

    let cookie_count = cookies.len();
    let source_url = body
        .source_url
        .clone()
        .or_else(|| Some(session.url.clone()));
    if let Err(e) = crate::cookies::ingest_batch(
        &cookies,
        crate::cookies::IngestSource {
            source_url,
            source_label: "Browser login handoff".to_string(),
            alias_hint: Some(session.site.clone()),
        },
    ) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "ok": false, "message": e.to_string() })),
        )
            .into_response();
    }

    let _ = login_handoff::mark_completed(&body.token, cookie_count);
    let _ = st.app.emit(
        "login-handoff-completed",
        LoginCompletedEvent {
            token: body.token,
            site: session.site,
            cookie_count,
        },
    );

    Json(serde_json::json!({ "ok": true, "cookieCount": cookie_count })).into_response()
}

fn replay_allowed(token: &str) -> bool {
    constant_time_eq::constant_time_eq(token.as_bytes(), replay_token().as_bytes())
}

// WHY: A saved page is someone else's code. Isolated, its scripts never run and it has no origin,
// so the address carries the permission instead of a cookie and must not reach other sites.
fn isolated(mut resp: Response) -> Response {
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(REPLAY_ISOLATION),
    );
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    resp
}

pub(crate) fn guess_content_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "application/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

async fn serve_file_with_range(path: &Path, headers: &HeaderMap) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(meta) = file.metadata().await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !meta.is_file() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let total = meta.len();
    let mime = guess_content_type(path);

    if let Some(range_val) = headers.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        if let Some(spec) = range_val.strip_prefix("bytes=") {
            if let Some((start_s, end_s)) = spec.split_once('-') {
                let parsed = if start_s.trim().is_empty() {
                    end_s.trim().parse::<u64>().ok().and_then(|suffix| {
                        (suffix > 0 && total > 0).then(|| (total.saturating_sub(suffix), total - 1))
                    })
                } else {
                    start_s.trim().parse::<u64>().ok().and_then(|start| {
                        let end = if end_s.trim().is_empty() {
                            total.checked_sub(1)?
                        } else {
                            end_s.trim().parse::<u64>().ok()?.min(total.checked_sub(1)?)
                        };
                        (start < total && start <= end).then_some((start, end))
                    })
                };
                match parsed {
                    Some((start, end)) => {
                        if file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
                            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
                        }
                        let len = end - start + 1;
                        let stream = ReaderStream::new(file.take(len));
                        let mut resp = Response::new(Body::from_stream(stream));
                        *resp.status_mut() = StatusCode::PARTIAL_CONTENT;
                        let h = resp.headers_mut();
                        h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
                        h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                        if let Ok(v) =
                            HeaderValue::from_str(&format!("bytes {start}-{end}/{total}"))
                        {
                            h.insert(header::CONTENT_RANGE, v);
                        }
                        if let Ok(v) = HeaderValue::from_str(&len.to_string()) {
                            h.insert(header::CONTENT_LENGTH, v);
                        }
                        return resp;
                    }
                    None => {
                        let mut resp = StatusCode::RANGE_NOT_SATISFIABLE.into_response();
                        if let Ok(v) = HeaderValue::from_str(&format!("bytes */{total}")) {
                            resp.headers_mut().insert(header::CONTENT_RANGE, v);
                        }
                        return resp;
                    }
                }
            }
        }
    }

    let stream = ReaderStream::new(file);
    let mut resp = Response::new(Body::from_stream(stream));
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(v) = HeaderValue::from_str(&total.to_string()) {
        h.insert(header::CONTENT_LENGTH, v);
    }
    resp
}

async fn replay_root(
    AxumPath((token, id)): AxumPath<(String, i64)>,
    headers: HeaderMap,
) -> Response {
    if !replay_allowed(&token) {
        return StatusCode::FORBIDDEN.into_response();
    }

    let item = match tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::get_item(conn, id))
    })
    .await
    {
        Ok(Ok(it)) => it,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };

    match item.kind {
        MediaKind::Page => {
            isolated(serve_file_with_range(Path::new(&item.file_path), &headers).await)
        }
        MediaKind::Site => {
            let index = Path::new(&item.file_path).join("files").join("index.html");
            isolated(serve_file_with_range(&index, &headers).await)
        }
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

async fn replay_asset(
    AxumPath((token, id, rel_path)): AxumPath<(String, i64, String)>,
    headers: HeaderMap,
) -> Response {
    if !replay_allowed(&token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(safe_rel) = media_library::sanitize_archive_relpath(&rel_path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };

    let item = match tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::get_item(conn, id))
    })
    .await
    {
        Ok(Ok(it)) => it,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };

    if item.kind != MediaKind::Site {
        return StatusCode::NOT_FOUND.into_response();
    }
    let root = Path::new(&item.file_path).join("files");
    let target = root.join(safe_rel);
    isolated(serve_file_with_range(&target, &headers).await)
}

#[derive(Deserialize)]
struct MobileLibraryQuery {
    q: Option<String>,
    kind: Option<String>,
    site: Option<String>,
    tag: Option<String>,
    days: Option<i64>,
    limit: Option<usize>,
    offset: Option<usize>,
}

async fn mobile_library_list(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    Query(q): Query<MobileLibraryQuery>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let query = media_library::LibraryQuery {
        q: q.q,
        kind: q.kind,
        site: q.site,
        tag: q.tag,
        days: q.days,
        limit: q.limit,
        offset: q.offset,
        ..Default::default()
    };
    let res = tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::query_items(conn, &query))
    })
    .await;
    match res {
        Ok(Ok(page)) => Json(page).into_response(),
        _ => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn mobile_library_get(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let res = tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::get_item(conn, id))
    })
    .await;
    match res {
        Ok(Ok(item)) => Json(item).into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn mobile_library_file(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let item = match tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::get_item(conn, id))
    })
    .await
    {
        Ok(Ok(it)) => it,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    serve_file_with_range(Path::new(&item.file_path), &headers).await
}

async fn mobile_library_thumb(
    State(st): State<LibraryBridgeState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<i64>,
) -> Response {
    if !super::check_bearer(&headers, &st.token) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let item = match tokio::task::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::get_item(conn, id))
    })
    .await
    {
        Ok(Ok(it)) => it,
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    if item.thumb_path.trim().is_empty() || item.thumb_path.starts_with("http") {
        return StatusCode::NOT_FOUND.into_response();
    }
    serve_file_with_range(Path::new(&item.thumb_path), &headers).await
}

pub fn router(app: AppHandle, token: Arc<String>) -> Router {
    let state = LibraryBridgeState { app, token };
    Router::new()
        .route("/v1/library", get(mobile_library_list))
        .route("/v1/library/{id}", get(mobile_library_get))
        .route("/v1/library/{id}/thumb", get(mobile_library_thumb))
        .route("/v1/library/{id}/file", get(mobile_library_file))
        .route("/v1/library/check", get(check_downloaded))
        .route(
            "/v1/library/page",
            post(save_page).layer(DefaultBodyLimit::max(PAGE_BODY_LIMIT)),
        )
        .route(
            "/v1/library/site",
            post(save_site).layer(DefaultBodyLimit::max(SITE_BODY_LIMIT)),
        )
        .route("/v1/library/share-ai", post(share_ai_endpoint))
        .route("/v1/login/session", get(login_session_get))
        .route("/v1/login/cookies", post(login_cookies_post))
        .route("/v1/replay/{token}/{id}/", get(replay_root))
        .route("/v1/replay/{token}/{id}/{*rel_path}", get(replay_asset))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::to_bytes;

    #[tokio::test]
    async fn serve_file_with_range_streams_full_partial_and_416() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("sample.mp4");
        std::fs::write(&file_path, b"0123456789abcdef").unwrap();

        let full = serve_file_with_range(&file_path, &HeaderMap::new()).await;
        assert_eq!(full.status(), StatusCode::OK);
        assert_eq!(full.headers().get(header::CONTENT_LENGTH).unwrap(), "16");
        assert_eq!(
            full.headers().get(header::CONTENT_TYPE).unwrap(),
            "video/mp4"
        );
        let body = to_bytes(full.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"0123456789abcdef");

        let mut partial_headers = HeaderMap::new();
        partial_headers.insert(header::RANGE, HeaderValue::from_static("bytes=4-9"));
        let partial = serve_file_with_range(&file_path, &partial_headers).await;
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(
            partial.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 4-9/16"
        );
        assert_eq!(partial.headers().get(header::CONTENT_LENGTH).unwrap(), "6");
        let body = to_bytes(partial.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"456789");

        let mut open_headers = HeaderMap::new();
        open_headers.insert(header::RANGE, HeaderValue::from_static("bytes=12-"));
        let open = serve_file_with_range(&file_path, &open_headers).await;
        assert_eq!(open.status(), StatusCode::PARTIAL_CONTENT);
        let body = to_bytes(open.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"cdef");

        let mut oob_headers = HeaderMap::new();
        oob_headers.insert(header::RANGE, HeaderValue::from_static("bytes=99-120"));
        let oob = serve_file_with_range(&file_path, &oob_headers).await;
        assert_eq!(oob.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            oob.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes */16"
        );

        let empty_path = dir.path().join("empty.bin");
        std::fs::write(&empty_path, b"").unwrap();
        let empty = serve_file_with_range(&empty_path, &HeaderMap::new()).await;
        assert_eq!(empty.status(), StatusCode::OK);
        assert_eq!(empty.headers().get(header::CONTENT_LENGTH).unwrap(), "0");

        let missing = serve_file_with_range(&dir.path().join("nope.bin"), &HeaderMap::new()).await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn a_saved_page_opens_without_running_its_scripts() {
        let dir = tempfile::tempdir().unwrap();
        let page = dir.path().join("index.html");
        std::fs::write(&page, "<img src=a.png><script>fetch('/v1/health')</script>").unwrap();
        let resp = isolated(serve_file_with_range(&page, &HeaderMap::new()).await);
        assert_eq!(resp.status(), StatusCode::OK);
        let policy = resp.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        let rules: Vec<&str> = policy.split_whitespace().collect();
        assert_eq!(rules[0], "sandbox");
        assert!(!rules.contains(&"allow-scripts"));
        assert!(!rules.contains(&"allow-same-origin"));
        assert_eq!(resp.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(resp.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[test]
    fn a_saved_page_needs_the_current_permission_in_its_address() {
        assert!(replay_allowed(replay_token()));
        assert!(!replay_allowed("wrong"));
        let url = replay_url_for(47720, 7);
        assert!(url.ends_with(&format!("/v1/replay/{}/7/", replay_token())));
        assert!(!url.contains('?'));
    }
}
