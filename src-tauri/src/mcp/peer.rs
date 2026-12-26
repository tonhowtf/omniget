use omniget_core::core::desktop;
use omniget_core::core::peer::{self, ExecRequest, PeerError, PeerStore};
use serde_json::{json, Value};
use tauri::AppHandle;

use crate::local_bridge::peer_host;
use crate::local_bridge_remote::{self as lbr, Scope};
use crate::mcp::computers::{self, NEXT_CONNECT, NEXT_LIST};
use crate::mcp::policy::Principal;
use crate::mcp::ToolDef;

pub const TOOLS: &[&str] = &["peer_manage", "peer_exec", "peer_desktop"];
pub const READ_MANAGE_OPS: &[&str] = &["status", "discover", "list", "ping", "benchmark"];
pub const ALL_MANAGE_OPS: &[&str] = &[
    "status",
    "discover",
    "list",
    "ping",
    "benchmark",
    "connect",
    "wake",
    "pair",
    "remove",
    "host_start",
    "host_stop",
    "host_code",
    "kill_switch",
];
pub const READ_EXEC_OPS: &[&str] = &["info", "read", "ls", "clipboard_get", "mcp_list"];
pub const ALL_EXEC_OPS: &[&str] = &[
    "info",
    "shell",
    "read",
    "write",
    "ls",
    "clipboard_get",
    "clipboard_set",
    "mcp_list",
    "mcp_call",
];
pub const READ_DESKTOP_OPS: &[&str] = &["permissions", "apps", "windows", "snapshot", "screenshot"];
pub const ALL_DESKTOP_OPS: &[&str] = &[
    "permissions",
    "apps",
    "windows",
    "snapshot",
    "act",
    "act_batch",
    "screenshot",
];

fn ty(t: &str) -> Value {
    json!({"type": t})
}

fn s(desc: &str) -> Value {
    json!({"type": "string", "description": desc})
}

fn b(desc: &str) -> Value {
    json!({"type": "boolean", "description": desc})
}

fn i(desc: &str, min: i64, max: i64) -> Value {
    json!({"type": "integer", "description": desc, "minimum": min, "maximum": max})
}

fn n(desc: &str) -> Value {
    json!({"type": "number", "description": desc})
}

fn e(vals: &[&str], desc: &str) -> Value {
    json!({"type": "string", "enum": vals, "description": desc})
}

pub fn defs(can_peer_write: bool, can_desktop_control: bool) -> Vec<ToolDef> {
    let manage_ops = if can_peer_write {
        ALL_MANAGE_OPS
    } else {
        READ_MANAGE_OPS
    };
    let exec_ops = if can_peer_write {
        ALL_EXEC_OPS
    } else {
        READ_EXEC_OPS
    };
    let desktop_ops = if can_desktop_control {
        ALL_DESKTOP_OPS
    } else {
        READ_DESKTOP_OPS
    };
    vec![
        ToolDef {
            name: "peer_manage",
            description: "Find, connect to and manage the other computers on this network that run OmniGet, over pinned Ed25519 TLS. op=list shows the known ones (connected and access=always mean the tools work there now), op=discover the ones nearby, op=connect opens the remote control window here and asks the person at that computer, op=wake turns on a sleeping one. op=pair joins an older OmniGet or a headless one with its 6-digit code. The kill switch stops all remote control of this computer.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "op": e(manage_ops, "Operation"),
                    "peer": s("Computer name or id (for ping, benchmark, connect, wake, remove); op=connect also takes a LAN IP"),
                    "url": s("Private LAN IP:port, .local, or .ts.net URL (for pair)"),
                    "code": s("6-digit pairing code shown on the target OmniGet (for pair)"),
                    "name": s("Friendly peer label (for pair, host_code)"),
                    "pin": s("Expected sha256/... TLS pin from discovery (optional for pair)"),
                    "bindIp": s("LAN interface IP to listen on (for host_start; defaults to first LAN IP)"),
                    "port": i("Port for host_start (default 47740)", 1024, 65535),
                    "scope": e(&["drive", "read"], "Access scope for host_code (default drive)"),
                    "on": b("Enable or disable kill_switch"),
                    "timeoutMs": i("LAN discovery timeout in ms (default 1200)", 250, 5000),
                    "iterations": i("Warm ping iterations for op=benchmark (default 10)", 3, 50)
                },
                "required": ["op"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "peer_exec",
            description: "Run shell commands, read/write files, sync clipboard, or proxy OmniGet MCP tools (browser gd_*, processes wmb_*, ports dev_ports) on a paired LAN notebook or locally without touching your mouse. Prefer this over GUI clicks whenever CLI, filesystem, or browser CDP can do the job.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "peer": s("Target peer name/id, or 'local' (default: local)"),
                    "op": e(exec_ops, "Operation"),
                    "command": s("Shell command (for op=shell) or tool filter query (for op=mcp_list)"),
                    "cwd": s("Working directory (for op=shell)"),
                    "env": {"type": "object", "additionalProperties": {"type": "string"}, "description": "Optional environment variables for op=shell (max 32)"},
                    "path": s("File or directory path (for read, write, ls)"),
                    "content": s("File content to write (for op=write)"),
                    "text": s("Clipboard text (for op=clipboard_set) or filter query (for op=mcp_list)"),
                    "offset": i("Start line offset for op=read", 0, 1000000),
                    "limit": i("Max lines/entries/tools returned", 1, 5000),
                    "maxBytes": i("Max inline output bytes (default 32768)", 1024, 524288),
                    "timeoutSecs": i("Command timeout in seconds (default 30)", 1, 120),
                    "createParents": b("Create missing parent folders for op=write"),
                    "tool": s("Remote OmniGet MCP tool name (for op=mcp_call)"),
                    "args": {"type": "object", "description": "Arguments JSON object for op=mcp_call"}
                },
                "required": ["op"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "peer_desktop",
            description: "Computer-Use 2.0 native GUI control for a paired LAN notebook or locally: inspect OS accessibility trees with versioned refs (@s...:e...), run single or batched background actions (op=act, op=act_batch) without stealing your mouse, or capture windows (JPEG default, materialized locally for remote peers). Always call op=snapshot first.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "peer": s("Target peer name/id, or 'local' (default: local)"),
                    "op": e(desktop_ops, "Operation"),
                    "app": s("Application name filter (e.g. Finder, Xcode, Safari)"),
                    "pid": i("Target process id", 1, 10000000),
                    "windowId": i("Target window id from op=windows", 1, 9007199254740991),
                    "interactiveOnly": b("Keep only interactive elements in op=snapshot (default true)"),
                    "query": s("Case-insensitive text filter in op=snapshot"),
                    "maxDepth": i("Max accessibility tree depth (default 8)", 1, 16),
                    "maxNodes": i("Max elements returned by op=snapshot (default 120)", 1, 400),
                    "limit": i("Max windows returned by op=windows (default 100)", 1, 200),
                    "action": e(&["click", "double_click", "right_click", "type", "set_value", "press", "scroll", "focus", "raise"], "GUI action (for op=act)"),
                    "ref": s("Versioned element ref from op=snapshot, e.g. @s12345678:e4"),
                    "x": n("Screen X coordinate fallback (only when ref bounds are unavailable)"),
                    "y": n("Screen Y coordinate fallback"),
                    "text": s("Text to type or set (for action=type|set_value)"),
                    "key": s("Key name (for action=press, e.g. Return, Escape, Tab, c)"),
                    "modifiers": {"type": "array", "items": {"type": "string"}, "description": "Modifier keys (cmd, shift, alt, ctrl)"},
                    "deltaX": n("Horizontal scroll pixels (for action=scroll)"),
                    "deltaY": n("Vertical scroll pixels (for action=scroll, negative scrolls down)"),
                    "mode": e(&["background", "auto", "input"], "Delivery ladder: background never moves cursor; auto falls back when needed (default auto)"),
                    "settleMs": i("Settle delay after act in ms (default 80)", 0, 2000),
                    "steps": {"type": "array", "items": {"type": "object"}, "description": "Ordered act step objects for op=act_batch (1..20 steps in one LAN roundtrip)"},
                    "stopOnError": b("Stop op=act_batch on first step error (default true)"),
                    "snapshotAfter": {"type": "object", "description": "Optional SnapshotRequest run automatically after op=act_batch completes"},
                    "maxSide": i("Longest screenshot side in px (default 1280)", 128, 4096),
                    "format": e(&["jpeg", "webp", "png"], "Screenshot format (default jpeg for fastest compact transfer)"),
                    "quality": i("JPEG quality 30..95 (default 80)", 30, 95),
                    "inlineBase64": b("Include base64 payload in tool response (default false; remote screenshots are auto-saved to local path)")
                },
                "required": ["op"],
                "additionalProperties": false
            }),
        },
    ]
}

pub fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "peer_manage" => json!({
            "type": "object",
            "properties": {
                "ok": ty("boolean"),
                "host": ty("object"),
                "killSwitch": ty("boolean"),
                "peers": {"type": "array", "items": ty("object")},
                "discovered": {"type": "array", "items": ty("object")},
                "peer": {"type": ["object", "string"]},
                "pairCode": ty("object"),
                "removed": ty("boolean"),
                "opened": ty("boolean"),
                "sent": ty("boolean"),
                "next": ty("string"),
                "rttMs": ty("integer"),
                "pingMinMs": ty("number"),
                "pingP50Ms": ty("number"),
                "pingP95Ms": ty("number"),
                "pingP99Ms": ty("number"),
                "pingRps": ty("number"),
                "burst16WallMs": ty("number"),
                "burst16Rps": ty("number"),
                "windowsMs": {"type": ["number", "null"]},
                "hostname": ty("string"),
                "os": ty("string"),
                "arch": ty("string"),
                "desktopPermissions": ty("object")
            }
        }),
        "peer_exec" => json!({
            "type": "object",
            "properties": {
                "ok": ty("boolean"),
                "peer": ty("string"),
                "rttMs": ty("integer"),
                "hostname": ty("string"),
                "os": ty("string"),
                "exitCode": {"type": ["integer", "null"]},
                "stdout": ty("string"),
                "stderr": ty("string"),
                "content": ty("string"),
                "entries": {"type": "array", "items": ty("object")},
                "tools": {"type": "array", "items": ty("object")},
                "result": {},
                "truncated": ty("boolean"),
                "untrusted": ty("boolean")
            }
        }),
        "peer_desktop" => json!({
            "type": "object",
            "properties": {
                "ok": ty("boolean"),
                "peer": ty("string"),
                "rttMs": ty("integer"),
                "os": ty("string"),
                "accessibility": ty("boolean"),
                "screenRecording": ty("boolean"),
                "apps": {"type": "array", "items": ty("object")},
                "windows": {"type": "array", "items": ty("object")},
                "snapshotId": ty("string"),
                "elements": {"type": "array", "items": ty("object")},
                "delivery": ty("string"),
                "executed": ty("integer"),
                "results": {"type": "array", "items": ty("object")},
                "snapshot": ty("object"),
                "captureId": ty("string"),
                "hash": ty("string"),
                "changed": ty("boolean"),
                "path": ty("string"),
                "remotePath": ty("string"),
                "materializedLocally": ty("boolean"),
                "base64": ty("string"),
                "truncated": ty("boolean"),
                "untrusted": ty("boolean")
            }
        }),
        _ => return None,
    })
}

fn is_local_target(peer_arg: Option<&str>) -> bool {
    matches!(peer_arg.map(str::trim), None | Some("" | "local" | "self"))
}

fn explained(e: PeerError) -> String {
    let next = match e.code() {
        "PEER_NOT_FOUND" => NEXT_LIST,
        "PEER_NOT_ALLOWED" => NEXT_CONNECT,
        _ => return e.wire(),
    };
    format!("{}; {next}", e.wire())
}

fn paired(store: &PeerStore) -> Vec<Value> {
    store
        .list()
        .iter()
        .map(|peer| {
            let mut told = json!(peer);
            told["via"] = json!("paired");
            told
        })
        .collect()
}

fn everyone(app: &AppHandle, store: &PeerStore) -> Vec<Value> {
    let mut all = computers::known(app);
    all.extend(paired(store));
    all
}

fn has_scope(p: &Principal, scope: &str) -> bool {
    p.scopes.iter().any(|s| s == scope)
}

fn pick_default_lan_ip() -> String {
    let status = lbr::hub().status();
    status
        .interfaces
        .iter()
        .find(|i| i.kind == "lan")
        .or_else(|| status.interfaces.iter().find(|i| i.kind == "tailscale"))
        .map(|i| i.ip.clone())
        .unwrap_or_else(|| "127.0.0.1".into())
}

pub async fn call(app: &AppHandle, p: &Principal, name: &str, a: &Value) -> Result<Value, String> {
    let op = a["op"]
        .as_str()
        .ok_or("PEER_INVALID_INPUT: op is required")?;
    let can_peer_write = has_scope(p, "peer_write");
    let can_desktop_control = has_scope(p, "desktop_control");
    let store = PeerStore::global();

    match name {
        "peer_manage" => match op {
            "status" => {
                let h = lbr::hub();
                h.set_app(app);
                let status = h.status();
                let perms = desktop::permissions().await;
                Ok(json!({
                    "ok": true,
                    "host": status,
                    "killSwitch": peer_host::kill_switch(),
                    "peers": everyone(app, store),
                    "desktopPermissions": perms,
                }))
            }
            "list" => {
                let peers = everyone(app, store);
                Ok(json!({
                    "ok": true,
                    "total": peers.len(),
                    "peers": peers,
                }))
            }
            "discover" => {
                let timeout = a["timeoutMs"].as_u64().unwrap_or(1200);
                let own_pin = lbr::tls_info()["pin"].as_str().map(str::to_string);
                let time = std::time::Duration::from_millis(timeout.clamp(1500, 5000));
                let (mut discovered, older) = tokio::join!(
                    computers::nearby(app, time),
                    peer::discovery::discover_lan(timeout, own_pin.as_deref())
                );
                let older = older.map_err(|e| e.wire())?;
                discovered.extend(older.iter().map(|peer| {
                    let mut told = json!(peer);
                    told["via"] = json!("pairing");
                    told
                }));
                Ok(json!({
                    "ok": true,
                    "total": discovered.len(),
                    "discovered": discovered,
                }))
            }
            "ping" => {
                let target = a["peer"]
                    .as_str()
                    .ok_or("PEER_INVALID_INPUT: peer is required for op=ping")?;
                peer::client::ping_peer(store, target)
                    .await
                    .map_err(explained)
            }
            "benchmark" => {
                let target = a["peer"]
                    .as_str()
                    .ok_or("PEER_INVALID_INPUT: peer is required for op=benchmark")?;
                let iters = a["iterations"].as_u64().unwrap_or(10) as usize;
                peer::client::benchmark_peer(store, target, iters)
                    .await
                    .map_err(explained)
            }
            "connect" | "wake" | "pair" | "remove" | "host_start" | "host_stop" | "host_code"
            | "kill_switch"
                if !can_peer_write =>
            {
                Err(format!(
                    "TOOL_NOT_AUTHORIZED: peer_manage op={op} requires the peer_write scope"
                ))
            }
            "connect" | "wake" => {
                let target = a["peer"]
                    .as_str()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .ok_or("PEER_INVALID_INPUT: peer is required")?;
                if op == "wake" {
                    computers::wake(app, target).await
                } else {
                    computers::connect(app, target).await
                }
            }
            "pair" => {
                let url = a["url"]
                    .as_str()
                    .ok_or("PEER_INVALID_INPUT: url is required for op=pair")?;
                let code = a["code"]
                    .as_str()
                    .ok_or("PEER_INVALID_INPUT: code is required for op=pair")?;
                let view = peer::client::pair_peer(
                    store,
                    url,
                    code,
                    a["name"].as_str(),
                    a["pin"].as_str(),
                )
                .await
                .map_err(|e| e.wire())?;
                Ok(json!({ "ok": true, "peer": view }))
            }
            "remove" => {
                let target = a["peer"]
                    .as_str()
                    .ok_or("PEER_INVALID_INPUT: peer is required for op=remove")?;
                let removed =
                    store.remove(target).map_err(|e| e.wire())? || computers::forget(app, target)?;
                Ok(json!({ "ok": true, "removed": removed }))
            }
            "host_start" => {
                let ip = a["bindIp"]
                    .as_str()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(pick_default_lan_ip);
                let port = a["port"].as_u64().and_then(|v| u16::try_from(v).ok());
                let h = lbr::hub();
                h.set_app(app);
                h.set_private_only(true);
                let status = lbr::start_for_app(app, &ip, port).await?;
                Ok(json!({
                    "ok": true,
                    "host": status,
                    "killSwitch": peer_host::kill_switch(),
                }))
            }
            "host_stop" => {
                let h = lbr::hub();
                h.set_app(app);
                h.stop();
                Ok(json!({ "ok": true, "host": h.status() }))
            }
            "host_code" => {
                let h = lbr::hub();
                h.set_app(app);
                if h.bound_addr().is_none() {
                    return Err(
                        "REMOTE_NOT_RUNNING: start the host first with op=host_start".into(),
                    );
                }
                let scope = Scope::parse(a["scope"].as_str().unwrap_or("drive"))?;
                let code = h.create_code_pairing(scope, a["name"].as_str().map(str::to_string));
                let status = h.status();
                Ok(json!({
                    "ok": true,
                    "pairCode": code,
                    "endpoints": status.endpoints,
                    "tls": status.tls,
                }))
            }
            "kill_switch" => {
                let on = a["on"]
                    .as_bool()
                    .ok_or("PEER_INVALID_INPUT: on (boolean) is required for op=kill_switch")?;
                let active = peer_host::set_kill_switch(Some(app), on);
                Ok(json!({ "ok": true, "killSwitch": active }))
            }
            other => Err(format!(
                "PEER_INVALID_INPUT: unknown peer_manage op {other:?}"
            )),
        },
        "peer_exec" => {
            let req: ExecRequest = serde_json::from_value(a.clone())
                .map_err(|e| format!("PEER_INVALID_INPUT: {e}"))?;
            if req.is_write() && !can_peer_write {
                return Err(format!(
                    "TOOL_NOT_AUTHORIZED: peer_exec op={} requires the peer_write scope",
                    req.op
                ));
            }
            let target = a["peer"].as_str();
            if is_local_target(target) {
                match req.op.as_str() {
                    "mcp_list" => {
                        let query = req
                            .text
                            .as_deref()
                            .or(req.command.as_deref())
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase();
                        let mut tools: Vec<Value> = crate::mcp::downloads::tools(p)
                            .into_iter()
                            .filter(|t| peer_host::remote_tool_allowed(t.name))
                            .filter(|t| {
                                query.is_empty()
                                    || t.name.to_ascii_lowercase().contains(&query)
                                    || t.description.to_ascii_lowercase().contains(&query)
                            })
                            .map(|t| json!({ "name": t.name, "description": t.description }))
                            .collect();
                        let total = tools.len();
                        let limit = req.limit.unwrap_or(60).clamp(1, 200);
                        let truncated = total > limit;
                        tools.truncate(limit);
                        Ok(json!({
                            "peer": "local",
                            "tools": tools,
                            "total": total,
                            "truncated": truncated,
                        }))
                    }
                    "mcp_call" => {
                        let tool = req
                            .tool
                            .as_deref()
                            .ok_or("PEER_INVALID_INPUT: tool is required for op=mcp_call")?;
                        if !peer_host::remote_tool_allowed(tool) {
                            return Err(format!(
                                "PEER_TOOL_BLOCKED: tool {tool:?} cannot be called via peer_exec"
                            ));
                        }
                        let args = req.args.unwrap_or_else(|| json!({}));
                        let res = Box::pin(crate::mcp::downloads::call(app, p, tool, args)).await?;
                        Ok(json!({
                            "ok": true,
                            "peer": "local",
                            "tool": tool,
                            "result": res,
                            "untrusted": true,
                        }))
                    }
                    _ => {
                        let mut v = peer::local_exec::execute_local(&req)
                            .await
                            .map_err(|e| e.wire())?;
                        if let Some(obj) = v.as_object_mut() {
                            obj.insert("peer".into(), json!("local"));
                        }
                        Ok(v)
                    }
                }
            } else {
                let peer_key = target.unwrap_or_default();
                peer::client::exec_peer(store, peer_key, &req)
                    .await
                    .map_err(explained)
            }
        }
        "peer_desktop" => {
            if desktop::is_write_op(op) && !can_desktop_control {
                return Err(format!(
                    "TOOL_NOT_AUTHORIZED: peer_desktop op={op} requires the desktop_control scope"
                ));
            }
            let target = a["peer"].as_str();
            if is_local_target(target) {
                let mut v = desktop::dispatch_json(a).await.map_err(|e| e.wire())?;
                if let Some(obj) = v.as_object_mut() {
                    obj.insert("peer".into(), json!("local"));
                }
                Ok(v)
            } else {
                let mut payload = a.clone();
                if let Some(obj) = payload.as_object_mut() {
                    obj.remove("peer");
                }
                peer::client::desktop_peer(store, target.unwrap_or_default(), &payload)
                    .await
                    .map_err(explained)
            }
        }
        other => Err(format!("PEER_INVALID_INPUT: unknown tool {other:?}")),
    }
}
