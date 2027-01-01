use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use axum::extract::{ConnectInfo, DefaultBodyLimit, Extension, Request};
use axum::http::{header, HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use omniget_core::core::desktop;
use omniget_core::core::peer::local_exec;
use omniget_core::core::peer::relay::told;
use omniget_core::core::peer::types::{ExecRequest, PeerError};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;

use crate::local_bridge_remote::{self as lbr, Peer, RemoteDevice, RemoteHub, Scope};

pub const EVENT_PEER_ACTIVITY: &str = "peer://activity";
pub const EVENT_PEER_KILL_SWITCH: &str = "peer://kill-switch";

const MAX_PEER_BODY: usize = 6 * 1024 * 1024;
const PING: &str = "/remote/api/peer/ping";
const EXEC: &str = "/remote/api/peer/exec";
const DESKTOP: &str = "/remote/api/peer/desktop";
const MCP: &str = "/remote/api/peer/mcp";
const PAUSED: &str = "remote peer control is paused by the kill switch on this computer";
const BLOCKED_REMOTE_TOOLS: &[&str] = &[
    "remote_pair",
    "approval_respond",
    "auth_connection_request",
    "omniget_invoke",
    "omniget_commands",
    "diagnostic_bundle_create",
    "project_sync",
];
const BLOCKED_REMOTE_SCOPES: &[&str] = &[
    "peer_read",
    "peer_write",
    "approvals_respond",
    "auth",
    "app_invoke",
];

static KILL_SWITCH: AtomicBool = AtomicBool::new(false);
static KILL_TOKEN: OnceLock<Mutex<CancellationToken>> = OnceLock::new();

fn kill_token_lock() -> &'static Mutex<CancellationToken> {
    KILL_TOKEN.get_or_init(|| Mutex::new(CancellationToken::new()))
}

fn current_kill_token() -> CancellationToken {
    kill_token_lock()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub fn kill_switch() -> bool {
    KILL_SWITCH.load(Ordering::Relaxed)
}

pub fn set_kill_switch(app: Option<&AppHandle>, on: bool) -> bool {
    KILL_SWITCH.store(on, Ordering::SeqCst);
    {
        let mut g = kill_token_lock().lock().unwrap_or_else(|e| e.into_inner());
        if on {
            g.cancel();
        } else {
            *g = CancellationToken::new();
        }
    }
    crate::link::halt(app, on);
    if let Some(a) = app {
        let _ = a.emit(EVENT_PEER_KILL_SWITCH, json!({ "active": on }));
    }
    on
}

pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route(PING, get(api_ping))
        .route(
            EXEC,
            post(api_exec).layer(DefaultBodyLimit::max(MAX_PEER_BODY)),
        )
        .route(
            DESKTOP,
            post(api_desktop).layer(DefaultBodyLimit::max(MAX_PEER_BODY)),
        )
        .route(
            MCP,
            post(api_mcp).layer(DefaultBodyLimit::max(MAX_PEER_BODY)),
        )
}

#[allow(clippy::result_large_err)]
fn gate(
    hub: &RemoteHub,
    headers: &HeaderMap,
    uri: &Uri,
    peer: &Peer,
    need_drive: bool,
    check_kill_switch: bool,
) -> Result<RemoteDevice, Response> {
    if !lbr::private_peer(peer.0.ip()) {
        return Err(lbr::fail_response(
            StatusCode::FORBIDDEN,
            "PEER_HOST_NOT_PRIVATE",
            "peer control accepts private LAN, loopback, link-local, or Tailscale addresses only",
        ));
    }
    let host = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.is_empty())
        .or_else(|| uri.authority().map(|a| a.as_str()))
        .unwrap_or("");
    if !crate::canvas::remote::host_allowed(host) {
        return Err(lbr::fail_response(
            StatusCode::FORBIDDEN,
            "host_forbidden",
            "peer endpoints require an IP, .local, or .ts.net host",
        ));
    }
    let dev = lbr::device_of_in(hub, headers, peer).ok_or_else(|| {
        lbr::fail_response(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "missing or invalid device token",
        )
    })?;
    if check_kill_switch && kill_switch() {
        return Err(lbr::tag_device(
            lbr::fail_response(StatusCode::SERVICE_UNAVAILABLE, "PEER_KILL_SWITCH", PAUSED),
            &dev,
        ));
    }
    if need_drive && dev.scope != Scope::Drive {
        return Err(lbr::tag_device(
            lbr::fail_response(
                StatusCode::FORBIDDEN,
                "insufficient_scope",
                "read-only device cannot run write or control operations",
            ),
            &dev,
        ));
    }
    Ok(dev)
}

fn emit_activity(hub: &RemoteHub, dev: &RemoteDevice, area: &str, op: &str) {
    if let Some(app) = hub.app_handle() {
        let _ = app.emit(
            EVENT_PEER_ACTIVITY,
            json!({
                "deviceId": dev.id,
                "deviceName": dev.name,
                "area": area,
                "op": op,
                "atMs": chrono::Utc::now().timestamp_millis(),
            }),
        );
    }
}

async fn machine(scope: Scope, device: &str) -> Value {
    let perms = desktop::permissions_cached().await;
    let info = local_exec::machine_info();
    json!({
        "ok": true,
        "hostname": info["hostname"],
        "os": info["os"],
        "arch": info["arch"],
        "cpus": info["cpus"],
        "totalMemoryMb": info["totalMemoryMb"],
        "availableMemoryMb": info["availableMemoryMb"],
        "version": info["version"],
        "killSwitch": kill_switch(),
        "scope": scope,
        "deviceId": device,
        "desktopPermissions": perms,
    })
}

async fn api_ping(
    Extension(hub): Extension<Arc<RemoteHub>>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    req: Request,
) -> Response {
    let dev = match gate(&hub, req.headers(), req.uri(), &peer, false, false) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let resp = Json(machine(dev.scope, &dev.id).await).into_response();
    lbr::tag_device(resp, &dev)
}

async fn api_exec(
    Extension(hub): Extension<Arc<RemoteHub>>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    uri: Uri,
    headers: HeaderMap,
    Json(req): Json<ExecRequest>,
) -> Response {
    let dev = match gate(&hub, &headers, &uri, &peer, req.is_write(), true) {
        Ok(d) => d,
        Err(r) => return r,
    };
    emit_activity(&hub, &dev, "exec", &req.op);
    let cancel = current_kill_token();
    let resp = match local_exec::execute_local_cancellable(&req, Some(cancel)).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => {
            let status = match e.code() {
                "PEER_INVALID_INPUT" => StatusCode::BAD_REQUEST,
                "PEER_KILL_SWITCH" => StatusCode::SERVICE_UNAVAILABLE,
                "PEER_TIMEOUT" => StatusCode::GATEWAY_TIMEOUT,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
            lbr::fail_response(status, e.code(), e.to_string())
        }
    };
    lbr::tag_device(resp, &dev)
}

async fn api_desktop(
    Extension(hub): Extension<Arc<RemoteHub>>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let op = body["op"].as_str().unwrap_or("");
    let dev = match gate(&hub, &headers, &uri, &peer, desktop::is_write_op(op), true) {
        Ok(d) => d,
        Err(r) => return r,
    };
    emit_activity(&hub, &dev, "desktop", op);
    let resp = match desktop::dispatch_json(&body).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => {
            let status = match e.code() {
                "DESKTOP_INVALID_INPUT" => StatusCode::BAD_REQUEST,
                "DESKTOP_PERMISSION_DENIED" => StatusCode::FORBIDDEN,
                "DESKTOP_APP_NOT_FOUND"
                | "DESKTOP_WINDOW_NOT_FOUND"
                | "DESKTOP_ELEMENT_NOT_FOUND" => StatusCode::NOT_FOUND,
                "STALE_REF" => StatusCode::CONFLICT,
                "DESKTOP_TIMEOUT" => StatusCode::GATEWAY_TIMEOUT,
                _ => StatusCode::INTERNAL_SERVER_ERROR,
            };
            (status, Json(e.to_error_json())).into_response()
        }
    };
    lbr::tag_device(resp, &dev)
}

pub fn remote_tool_allowed(tool: &str) -> bool {
    !tool.starts_with("peer_") && !BLOCKED_REMOTE_TOOLS.contains(&tool)
}

fn remote_principal(scope: Scope) -> crate::mcp::policy::Principal {
    let mut p = crate::mcp::access::local();
    p.scopes
        .retain(|s| !BLOCKED_REMOTE_SCOPES.contains(&s.as_str()));
    if scope != Scope::Drive {
        p.scopes.retain(|s| {
            s.ends_with("_read")
                || matches!(
                    s.as_str(),
                    "app_observe" | "discover" | "history" | "diagnostics" | "library"
                )
        });
    }
    p
}

struct Refusal {
    status: StatusCode,
    code: &'static str,
    message: String,
}

impl Refusal {
    fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
        }
    }
}

async fn mcp_answer(
    app: Option<AppHandle>,
    scope: Scope,
    body: &Value,
    seen: impl FnOnce(&str),
) -> Result<Value, Refusal> {
    let principal = remote_principal(scope);
    match body["op"].as_str().unwrap_or("") {
        "mcp_list" => {
            seen("mcp_list");
            let query = body["text"]
                .as_str()
                .or_else(|| body["command"].as_str())
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase();
            let mut tools: Vec<Value> = crate::mcp::downloads::tools(&principal)
                .into_iter()
                .filter(|t| remote_tool_allowed(t.name))
                .filter(|t| {
                    query.is_empty()
                        || t.name.to_ascii_lowercase().contains(&query)
                        || t.description.to_ascii_lowercase().contains(&query)
                })
                .map(|t| json!({ "name": t.name, "description": t.description }))
                .collect();
            let total = tools.len();
            let limit = body["limit"].as_u64().unwrap_or(60).clamp(1, 200) as usize;
            let truncated = total > limit;
            tools.truncate(limit);
            Ok(json!({
                "tools": tools,
                "total": total,
                "truncated": truncated,
            }))
        }
        "mcp_call" => {
            let tool = body["tool"].as_str().unwrap_or("").trim();
            if tool.is_empty() {
                return Err(Refusal::new(
                    StatusCode::BAD_REQUEST,
                    "PEER_INVALID_INPUT",
                    "tool is required for op=mcp_call",
                ));
            }
            if !remote_tool_allowed(tool) {
                return Err(Refusal::new(
                    StatusCode::FORBIDDEN,
                    "PEER_TOOL_BLOCKED",
                    format!("tool {tool:?} cannot be called over peer proxy"),
                ));
            }
            let Some(app) = app else {
                return Err(Refusal::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "APP_NOT_READY",
                    "target OmniGet app handle is not ready",
                ));
            };
            seen(tool);
            let args = body
                .get("args")
                .cloned()
                .filter(Value::is_object)
                .unwrap_or_else(|| json!({}));
            match Box::pin(crate::mcp::downloads::call(&app, &principal, tool, args)).await {
                Ok(result) => Ok(json!({
                    "ok": true,
                    "tool": tool,
                    "result": result,
                    "untrusted": true,
                })),
                Err(e) => {
                    let status = if e.starts_with("TOOL_NOT_AUTHORIZED") {
                        StatusCode::FORBIDDEN
                    } else {
                        StatusCode::BAD_REQUEST
                    };
                    Err(Refusal::new(status, "PEER_MCP_CALL_FAILED", e))
                }
            }
        }
        other => Err(Refusal::new(
            StatusCode::BAD_REQUEST,
            "PEER_INVALID_INPUT",
            format!("unknown mcp op {other:?}"),
        )),
    }
}

async fn api_mcp(
    Extension(hub): Extension<Arc<RemoteHub>>,
    ConnectInfo(peer): ConnectInfo<Peer>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let need_drive = body["op"].as_str() == Some("mcp_call");
    let dev = match gate(&hub, &headers, &uri, &peer, need_drive, true) {
        Ok(d) => d,
        Err(r) => return r,
    };
    let seen = |what: &str| emit_activity(&hub, &dev, "mcp", what);
    let resp = match mcp_answer(hub.app_handle(), dev.scope, &body, seen).await {
        Ok(value) => Json(value).into_response(),
        Err(no) => lbr::fail_response(no.status, no.code, no.message),
    };
    lbr::tag_device(resp, &dev)
}

pub async fn answer_link(
    app: Option<AppHandle>,
    guest: &str,
    path: &str,
    body: &Value,
) -> Result<Value, String> {
    if kill_switch() {
        return Err(told(&PeerError::KillSwitchActive(PAUSED.into())));
    }
    match path {
        PING => Ok(machine(Scope::Drive, guest).await),
        EXEC => {
            let request = ExecRequest::deserialize(body)
                .map_err(|e| told(&PeerError::InvalidInput(e.to_string())))?;
            local_exec::execute_local_cancellable(&request, Some(current_kill_token()))
                .await
                .map_err(|e| told(&e))
        }
        DESKTOP => desktop::dispatch_json(body)
            .await
            .map_err(|e| e.to_error_json().to_string()),
        MCP => mcp_answer(app, Scope::Drive, body, |_| {})
            .await
            .map_err(|no| {
                told(&PeerError::RemoteStructured {
                    code: no.code.into(),
                    message: no.message,
                    retryable: no.status == StatusCode::SERVICE_UNAVAILABLE,
                    next_step: String::new(),
                })
            }),
        other => Err(told(&PeerError::InvalidInput(format!(
            "unknown path {other:?}"
        )))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omniget_core::core::peer::{client, PeerError, PeerRecord, PeerStore};
    use omniget_core::core::threads::ThreadsEngine;

    struct DummyBackend;

    #[async_trait::async_trait]
    impl lbr::RemoteBackend for DummyBackend {
        async fn engine(&self) -> Result<Arc<ThreadsEngine>, String> {
            Err("unused in peer test".into())
        }

        async fn diff(&self, _thread_id: &str, _turn: Option<u32>) -> Result<Value, String> {
            Ok(json!({}))
        }
    }

    #[test]
    fn blocks_recursive_and_privileged_remote_tools() {
        assert!(!remote_tool_allowed("peer_manage"));
        assert!(!remote_tool_allowed("peer_exec"));
        for tool in crate::mcp::computers::TOOLS {
            assert!(
                !remote_tool_allowed(tool),
                "{tool} would let a guest reach a third computer"
            );
        }
        assert!(!remote_tool_allowed("peer_desktop"));
        assert!(!remote_tool_allowed("remote_pair"));
        assert!(!remote_tool_allowed("approval_respond"));
        assert!(!remote_tool_allowed("auth_connection_request"));
        assert!(!remote_tool_allowed("omniget_invoke"));
        assert!(remote_tool_allowed("gd_snapshot"));
        assert!(remote_tool_allowed("wmb_processes"));
        assert!(remote_tool_allowed("dev_ports"));
    }

    async fn calls_from_the_network_link_pass_the_same_rules() {
        let ask = |path: &'static str, body: Value| async move {
            answer_link(None, "guest", path, &body).await
        };
        let code = |refused: Result<Value, String>| {
            let text = refused.unwrap_err();
            serde_json::from_str::<Value>(&text).unwrap()["error"]["code"]
                .as_str()
                .unwrap()
                .to_string()
        };

        let ping = ask(PING, Value::Null).await.unwrap();
        assert_eq!(ping["ok"], true);
        assert_eq!(ping["deviceId"], "guest");
        let ran = ask(
            EXEC,
            json!({ "op": "shell", "command": "echo over-the-link" }),
        )
        .await
        .unwrap();
        assert!(ran["stdout"].as_str().unwrap().contains("over-the-link"));

        let twice = ask(MCP, json!({ "op": "mcp_call", "tool": "peer_exec" })).await;
        assert_eq!(code(twice), "PEER_TOOL_BLOCKED");
        let approve = ask(MCP, json!({ "op": "mcp_call", "tool": "approval_respond" })).await;
        assert_eq!(code(approve), "PEER_TOOL_BLOCKED");
        assert_eq!(code(ask(EXEC, json!([1])).await), "PEER_INVALID_INPUT");
        assert_eq!(code(ask("/mcp", json!({})).await), "PEER_INVALID_INPUT");
        let empty = ask(DESKTOP, json!({ "op": "act_batch", "steps": [] })).await;
        assert_eq!(code(empty), "DESKTOP_INVALID_INPUT");

        set_kill_switch(None, true);
        assert_eq!(code(ask(PING, Value::Null).await), "PEER_KILL_SWITCH");
        set_kill_switch(None, false);
    }

    #[tokio::test]
    async fn end_to_end_pinned_tls_peer_pair_exec_desktop_and_security_guards() {
        set_kill_switch(None, false);
        let host_dir = tempfile::tempdir().unwrap();
        let client_dir = tempfile::tempdir().unwrap();
        crate::mcp::policy::set_test_dir(host_dir.path().join("policy"));
        calls_from_the_network_link_pass_the_same_rules().await;
        let hub = RemoteHub::new(Some(host_dir.path().to_path_buf()));
        let addr = hub
            .start(Arc::new(DummyBackend), "127.0.0.1", 0)
            .await
            .unwrap();
        let base_url = format!("127.0.0.1:{}", addr.port());
        let store = PeerStore::open(client_dir.path().join("peers.json"));

        let drive_pair = hub.create_code_pairing(Scope::Drive, Some("Notebook A".into()));
        let view = client::pair_peer(
            &store,
            &base_url,
            &drive_pair.code,
            Some("Notebook B"),
            None,
        )
        .await
        .unwrap();
        assert_eq!(view.name, "Notebook B");
        assert!(view.pin.starts_with("sha256/"));

        let ping = client::ping_peer(&store, "Notebook B").await.unwrap();
        assert_eq!(ping["ok"], true);
        assert_eq!(ping["killSwitch"], false);
        assert!(ping["rttMs"].as_u64().is_some());

        let exec_res = client::exec_peer(
            &store,
            "Notebook B",
            &ExecRequest {
                op: "shell".into(),
                command: Some("echo lan-fast-ok".into()),
                timeout_secs: Some(10),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(exec_res["ok"], true);
        assert!(exec_res["stdout"].as_str().unwrap().contains("lan-fast-ok"));

        let desk = client::desktop_peer(&store, "Notebook B", &json!({ "op": "permissions" }))
            .await
            .unwrap();
        assert_eq!(desk["os"], std::env::consts::OS);

        let bad_desktop = client::desktop_peer(
            &store,
            "Notebook B",
            &json!({ "op": "act_batch", "steps": [] }),
        )
        .await
        .unwrap_err();
        assert_eq!(bad_desktop.code(), "DESKTOP_INVALID_INPUT");

        let bench = client::benchmark_peer(&store, "Notebook B", 5)
            .await
            .unwrap();
        assert_eq!(bench["ok"], true);
        assert!(bench["pingP50Ms"].as_f64().is_some());
        assert!(bench["burst16Rps"].as_f64().unwrap_or(0.0) > 0.0);

        let inflight_store = PeerStore::open(client_dir.path().join("peers.json"));
        // WHY: cmd has no sleep, and timeout refuses to run without a console.
        let wait = if cfg!(windows) {
            "ping -n 31 127.0.0.1 >nul"
        } else {
            "sleep 30"
        };
        let inflight = tokio::spawn(async move {
            client::exec_peer(
                &inflight_store,
                "Notebook B",
                &ExecRequest {
                    op: "shell".into(),
                    command: Some(wait.into()),
                    timeout_secs: Some(30),
                    ..Default::default()
                },
            )
            .await
        });
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        let kill_start = std::time::Instant::now();
        set_kill_switch(None, true);
        let aborted = inflight.await.unwrap();
        assert!(matches!(aborted, Err(PeerError::KillSwitchActive(_))));
        assert!(
            kill_start.elapsed() < std::time::Duration::from_secs(2),
            "in-flight kill took {:?}",
            kill_start.elapsed()
        );

        let blocked = client::exec_peer(
            &store,
            "Notebook B",
            &ExecRequest {
                op: "info".into(),
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(blocked, Err(PeerError::KillSwitchActive(_))));
        set_kill_switch(None, false);

        let read_pair = hub.create_code_pairing(Scope::Read, Some("Guest".into()));
        let read_store = PeerStore::open(client_dir.path().join("read_peers.json"));
        client::pair_peer(
            &read_store,
            &base_url,
            &read_pair.code,
            Some("ReadPeer"),
            None,
        )
        .await
        .unwrap();
        let read_shell = client::exec_peer(
            &read_store,
            "ReadPeer",
            &ExecRequest {
                op: "shell".into(),
                command: Some("echo nope".into()),
                timeout_secs: Some(5),
                ..Default::default()
            },
        )
        .await;
        assert!(matches!(read_shell, Err(PeerError::Forbidden(_))));

        let bad_pin_store = PeerStore::open(client_dir.path().join("bad_pin.json"));
        let real_rec = store.resolve("Notebook B").unwrap();
        bad_pin_store
            .upsert(PeerRecord {
                pin: format!("sha256/{}=", "Z".repeat(43)),
                ..real_rec
            })
            .unwrap();
        let bad_tls = client::ping_peer(&bad_pin_store, "Notebook B").await;
        assert!(matches!(bad_tls, Err(PeerError::TlsPinMismatch(_))));

        for dev in hub.devices() {
            hub.revoke(&dev.id);
        }
        let revoked = client::ping_peer(&store, "Notebook B").await;
        assert!(matches!(revoked, Err(PeerError::Unauthorized(_))));

        hub.stop();
        crate::mcp::policy::close_test_db();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    #[ignore]
    async fn benchmark_peer_transport_suite() {
        use std::time::Instant;

        fn stats(samples_us: &mut [u128]) -> (f64, f64, f64, f64, f64) {
            samples_us.sort_unstable();
            let n = samples_us.len();
            let p = |q: f64| -> f64 {
                let idx = ((n as f64 - 1.0) * q).round() as usize;
                samples_us[idx.min(n - 1)] as f64 / 1000.0
            };
            (p(0.0), p(0.50), p(0.95), p(0.99), p(1.0))
        }

        set_kill_switch(None, false);
        let host_dir = tempfile::tempdir().unwrap();
        let client_dir = tempfile::tempdir().unwrap();
        let peers_path = client_dir.path().join("peers.json");
        let hub = RemoteHub::new(Some(host_dir.path().to_path_buf()));
        let addr = hub
            .start(Arc::new(DummyBackend), "127.0.0.1", 0)
            .await
            .unwrap();
        let base_url = format!("127.0.0.1:{}", addr.port());
        let store = Arc::new(PeerStore::open(peers_path.clone()));

        let t_pair = Instant::now();
        let drive_pair = hub.create_code_pairing(Scope::Drive, Some("Bench A".into()));
        client::pair_peer(&store, &base_url, &drive_pair.code, Some("BenchB"), None)
            .await
            .unwrap();
        let pair_ms = t_pair.elapsed().as_secs_f64() * 1000.0;

        println!("\n=== PEER LAN TRANSPORT BENCHMARK (loopback pinned Ed25519 TLS + HTTP/2) ===");
        println!("pair_peer (cold HTTP+HTTPS verify): {pair_ms:.2}ms");

        let cold_store = PeerStore::open(peers_path.clone());
        let t_cold = Instant::now();
        client::ping_peer(&cold_store, "BenchB").await.unwrap();
        let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
        println!("ping_peer cold #1 (new TCP + Ed25519 TLS + h2): {cold_ms:.2}ms");

        let mut ping_us = Vec::with_capacity(100);
        let mut last_mtime = std::fs::metadata(&peers_path)
            .ok()
            .and_then(|m| m.modified().ok());
        let mut disk_rewrites = 0usize;
        let t_ping_all = Instant::now();
        for _ in 0..100 {
            let t = Instant::now();
            client::ping_peer(&store, "BenchB").await.unwrap();
            ping_us.push(t.elapsed().as_micros());
            let cur_mtime = std::fs::metadata(&peers_path)
                .ok()
                .and_then(|m| m.modified().ok());
            if cur_mtime != last_mtime {
                disk_rewrites += 1;
                last_mtime = cur_mtime;
            }
        }
        let ping_wall = t_ping_all.elapsed().as_secs_f64();
        let (min, p50, p95, p99, max) = stats(&mut ping_us);
        println!(
            "ping_peer warm seq (100x): min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms max={max:.2}ms rps={:.1} peers.json_mtime_changes={disk_rewrites}",
            100.0 / ping_wall
        );

        let mut mixed_us = Vec::with_capacity(40);
        let t_mixed_cold = Instant::now();
        let fresh_mixed = PeerStore::open(peers_path.clone());
        for i in 0..10 {
            let t0 = Instant::now();
            client::ping_peer(&fresh_mixed, "BenchB").await.unwrap();
            mixed_us.push(t0.elapsed().as_micros());

            let t1 = Instant::now();
            client::exec_peer(
                &fresh_mixed,
                "BenchB",
                &ExecRequest {
                    op: "info".into(),
                    timeout_secs: Some(15 + (i as u64)),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            mixed_us.push(t1.elapsed().as_micros());

            let t2 = Instant::now();
            client::desktop_peer(&fresh_mixed, "BenchB", &json!({ "op": "permissions" }))
                .await
                .unwrap();
            mixed_us.push(t2.elapsed().as_micros());

            let t3 = Instant::now();
            client::exec_peer(
                &fresh_mixed,
                "BenchB",
                &ExecRequest {
                    op: "info".into(),
                    timeout_secs: Some(40 + (i as u64)),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            mixed_us.push(t3.elapsed().as_micros());
        }
        let mixed_wall_ms = t_mixed_cold.elapsed().as_secs_f64() * 1000.0;
        let (min, p50, p95, p99, max) = stats(&mut mixed_us);
        println!(
            "mixed-op varying timeouts (40 ops): wall={mixed_wall_ms:.2}ms min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms max={max:.2}ms"
        );

        let mut join_set = tokio::task::JoinSet::new();
        let t_burst = Instant::now();
        for _ in 0..32 {
            let s = Arc::clone(&store);
            join_set.spawn(async move {
                let t = Instant::now();
                client::exec_peer(
                    &s,
                    "BenchB",
                    &ExecRequest {
                        op: "info".into(),
                        timeout_secs: Some(15),
                        ..Default::default()
                    },
                )
                .await
                .unwrap();
                t.elapsed().as_micros()
            });
        }
        let mut burst_us = Vec::with_capacity(32);
        while let Some(res) = join_set.join_next().await {
            burst_us.push(res.unwrap());
        }
        let burst_wall = t_burst.elapsed().as_secs_f64();
        let (min, p50, p95, p99, max) = stats(&mut burst_us);
        println!(
            "burst 32x concurrent exec(info): wall={:.2}ms rps={:.1} min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms max={max:.2}ms",
            burst_wall * 1000.0,
            32.0 / burst_wall
        );

        let mut shell_us = Vec::with_capacity(20);
        for _ in 0..20 {
            let t = Instant::now();
            client::exec_peer(
                &store,
                "BenchB",
                &ExecRequest {
                    op: "shell".into(),
                    command: Some("echo ok".into()),
                    timeout_secs: Some(10),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            shell_us.push(t.elapsed().as_micros());
        }
        let (min, p50, p95, p99, max) = stats(&mut shell_us);
        println!("exec(shell 'echo ok', 20x): min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms max={max:.2}ms");

        let read_file_path = host_dir.path().join("payload64k.txt");
        let payload =
            "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcde\n".repeat(1024);
        std::fs::write(&read_file_path, &payload).unwrap();
        let mut read_us = Vec::with_capacity(30);
        let t_read_all = Instant::now();
        for _ in 0..30 {
            let t = Instant::now();
            let res = client::exec_peer(
                &store,
                "BenchB",
                &ExecRequest {
                    op: "read".into(),
                    path: Some(read_file_path.display().to_string()),
                    limit: Some(1200),
                    max_bytes: Some(128 * 1024),
                    timeout_secs: Some(15),
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            assert_eq!(res["content"].as_str().unwrap().len(), payload.len());
            read_us.push(t.elapsed().as_micros());
        }
        let read_wall = t_read_all.elapsed().as_secs_f64();
        let mb_s = (30.0 * payload.len() as f64) / (1024.0 * 1024.0) / read_wall;
        let (min, p50, p95, p99, max) = stats(&mut read_us);
        println!("exec(read 64KiB, 30x): min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms max={max:.2}ms throughput={mb_s:.1} MiB/s");

        let mut win_us = Vec::with_capacity(50);
        for _ in 0..50 {
            let t = Instant::now();
            client::desktop_peer(&store, "BenchB", &json!({ "op": "windows" }))
                .await
                .unwrap();
            win_us.push(t.elapsed().as_micros());
        }
        let (min, p50, p95, p99, max) = stats(&mut win_us);
        println!("desktop(windows, 50x): min={min:.2}ms p50={p50:.2}ms p95={p95:.2}ms p99={p99:.2}ms max={max:.2}ms");

        hub.stop();
    }
}
