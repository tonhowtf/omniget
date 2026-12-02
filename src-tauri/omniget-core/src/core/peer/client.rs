use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};

use super::store::PeerStore;
use super::tls::{normalize_pin, validate_lan_url};
use super::types::{ExecRequest, PeerError, PeerRecord, PeerView};

const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;

async fn read_json_bounded(resp: reqwest::Response) -> Result<(u16, Value), PeerError> {
    let status = resp.status().as_u16();
    let mut bytes = Vec::new();
    let mut stream = resp.bytes_stream();
    use futures::StreamExt;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| PeerError::Transport(e.to_string()))?;
        if bytes.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err(PeerError::Transport("response exceeds 8 MiB limit".into()));
        }
        bytes.extend_from_slice(&chunk);
    }
    let val = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "raw": String::from_utf8_lossy(&bytes).into_owned() }));
    Ok((status, val))
}

fn map_error(status: u16, body: &Value) -> PeerError {
    if let Some(err_obj) = body.get("error").and_then(Value::as_object) {
        if let Some(code) = err_obj
            .get("code")
            .and_then(Value::as_str)
            .filter(|c| !c.is_empty())
        {
            let raw_msg = err_obj
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("remote error");
            let prefix = format!("{code}: ");
            let clean_msg = raw_msg.strip_prefix(&prefix).unwrap_or(raw_msg).to_string();
            if code == "PEER_KILL_SWITCH" {
                return PeerError::KillSwitchActive(clean_msg);
            }
            let retryable = err_obj
                .get("retryable")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let next_step = err_obj
                .get("next_step")
                .and_then(Value::as_str)
                .unwrap_or("check the arguments and retry")
                .to_string();
            return PeerError::RemoteStructured {
                code: code.to_string(),
                message: clean_msg,
                retryable,
                next_step,
            };
        }
    }
    let code = body["error"].as_str().unwrap_or("");
    let msg = body["message"]
        .as_str()
        .map(str::to_string)
        .unwrap_or_else(|| format!("HTTP {status}: {body}"));
    if code == "PEER_KILL_SWITCH" || status == 503 {
        return PeerError::KillSwitchActive(msg);
    }
    match status {
        401 => PeerError::Unauthorized(msg),
        403 => PeerError::Forbidden(msg),
        408 | 504 => PeerError::Timeout(msg),
        _ => PeerError::RemoteError(msg),
    }
}

fn map_send_error(e: reqwest::Error) -> PeerError {
    let mut full = e.to_string();
    let mut cur: Option<&(dyn std::error::Error + 'static)> = std::error::Error::source(&e);
    while let Some(src) = cur {
        full.push_str(": ");
        full.push_str(&src.to_string());
        cur = src.source();
    }
    if full.contains("certificate pin mismatch") {
        PeerError::TlsPinMismatch(full)
    } else if e.is_timeout() {
        PeerError::Timeout(full)
    } else {
        PeerError::Transport(full)
    }
}

pub async fn pair_peer(
    store: &PeerStore,
    raw_url: &str,
    code: &str,
    name: Option<&str>,
    expected_pin: Option<&str>,
) -> Result<PeerView, PeerError> {
    let https_base = validate_lan_url(raw_url)?;
    let secret = code.trim();
    if secret.len() < 4 || secret.len() > 128 {
        return Err(PeerError::InvalidInput("pairing code is required".into()));
    }
    let device_name = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("OmniGet ({})", super::local_exec::hostname()));

    let (pair_url, client) = if let Some(pin) = expected_pin.filter(|p| !p.trim().is_empty()) {
        let client = store.pool().pinned(pin)?;
        (format!("{https_base}/remote/api/pair"), client)
    } else {
        // WHY: initial LAN pairing without a pre-shared pin uses HTTP on the private LAN to fetch
        // the Ed25519 SPKI pin, then immediately verifies it over pinned HTTPS before saving.
        let http_base = https_base.replacen("https://", "http://", 1);
        let client = store.pool().plain_lan()?;
        (format!("{http_base}/remote/api/pair"), client)
    };

    let resp = client
        .post(&pair_url)
        .timeout(Duration::from_secs(15))
        .json(&json!({ "secret": secret, "name": device_name }))
        .send()
        .await
        .map_err(map_send_error)?;
    let (status, body) = read_json_bounded(resp).await?;
    if status >= 300 {
        return Err(map_error(status, &body));
    }

    let token = body["token"]
        .as_str()
        .filter(|t| !t.is_empty())
        .ok_or_else(|| PeerError::RemoteError("pair response missing token".into()))?
        .to_string();
    let returned_pin = body["tls"]["pin"]
        .as_str()
        .ok_or_else(|| PeerError::RemoteError("pair response missing tls.pin".into()))?;
    let norm_pin = normalize_pin(returned_pin)?;
    if let Some(exp) = expected_pin.filter(|p| !p.trim().is_empty()) {
        if normalize_pin(exp)? != norm_pin {
            return Err(PeerError::TlsPinMismatch(
                "host TLS pin did not match expected pin".into(),
            ));
        }
    }
    let pin = format!("sha256/{norm_pin}");
    let scope = body["device"]["scope"]
        .as_str()
        .unwrap_or("drive")
        .to_string();

    let pinned_client = store.pool().pinned(&pin)?;
    let ping_resp = pinned_client
        .get(format!("{https_base}/remote/api/peer/ping"))
        .timeout(Duration::from_secs(10))
        .header("authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(map_send_error)?;
    let (ping_status, ping_body) = read_json_bounded(ping_resp).await?;
    let (hostname, os, arch) = if ping_status < 300 {
        (
            ping_body["hostname"].as_str().map(str::to_string),
            ping_body["os"].as_str().map(str::to_string),
            ping_body["arch"].as_str().map(str::to_string),
        )
    } else {
        (None, None, None)
    };

    let label = name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| hostname.clone())
        .unwrap_or_else(|| https_base.clone());

    let record = PeerRecord {
        id: uuid::Uuid::new_v4().to_string(),
        name: label,
        base_url: https_base,
        pin,
        token,
        scope,
        hostname,
        os,
        arch,
        paired_at: chrono::Utc::now().to_rfc3339(),
        last_seen_ms: Some(chrono::Utc::now().timestamp_millis()),
    };
    store.upsert(record)
}

pub async fn ping_peer(store: &PeerStore, key: &str) -> Result<Value, PeerError> {
    let rec = store.resolve(key)?;
    let client = store.pool().pinned(&rec.pin)?;
    let start = Instant::now();
    let resp = client
        .get(format!("{}/remote/api/peer/ping", rec.base_url))
        .timeout(Duration::from_secs(10))
        .header("authorization", format!("Bearer {}", rec.token))
        .send()
        .await
        .map_err(map_send_error)?;
    let rtt_ms = start.elapsed().as_millis() as u64;
    let (status, mut body) = read_json_bounded(resp).await?;
    if status >= 300 {
        return Err(map_error(status, &body));
    }
    store.touch_seen(
        &rec.id,
        body["hostname"].as_str().map(str::to_string),
        body["os"].as_str().map(str::to_string),
        body["arch"].as_str().map(str::to_string),
    );
    if let Some(obj) = body.as_object_mut() {
        obj.insert("rttMs".into(), json!(rtt_ms));
        obj.insert("peerId".into(), json!(rec.id));
        obj.insert("peerName".into(), json!(rec.name));
    }
    Ok(body)
}

pub async fn post_peer_json(
    store: &PeerStore,
    key: &str,
    path: &str,
    payload: &Value,
    timeout_secs: u64,
) -> Result<Value, PeerError> {
    let rec = store.resolve(key)?;
    let client = store.pool().pinned(&rec.pin)?;
    let start = Instant::now();
    let resp = client
        .post(format!("{}{path}", rec.base_url))
        .timeout(Duration::from_secs(timeout_secs.clamp(5, 180)))
        .header("authorization", format!("Bearer {}", rec.token))
        .json(payload)
        .send()
        .await
        .map_err(map_send_error)?;
    let rtt_ms = start.elapsed().as_millis() as u64;
    let (status, mut body) = read_json_bounded(resp).await?;
    if status >= 300 {
        return Err(map_error(status, &body));
    }
    if let Some(obj) = body.as_object_mut() {
        obj.insert("peer".into(), json!(rec.name));
        obj.insert("rttMs".into(), json!(rtt_ms));
    }
    Ok(body)
}

pub async fn exec_peer(
    store: &PeerStore,
    key: &str,
    req: &ExecRequest,
) -> Result<Value, PeerError> {
    let timeout = req
        .timeout_secs
        .unwrap_or(35)
        .saturating_add(10)
        .clamp(15, 150);
    let payload = serde_json::to_value(req).map_err(|e| PeerError::InvalidInput(e.to_string()))?;
    if matches!(req.op.as_str(), "mcp_list" | "mcp_call") {
        return post_peer_json(store, key, "/remote/api/peer/mcp", &payload, timeout).await;
    }
    post_peer_json(store, key, "/remote/api/peer/exec", &payload, timeout).await
}

pub async fn desktop_peer(
    store: &PeerStore,
    key: &str,
    payload: &Value,
) -> Result<Value, PeerError> {
    let op = payload["op"].as_str().unwrap_or("");
    let timeout = if op == "act_batch" { 60 } else { 30 };
    if op == "screenshot" {
        let caller_wants_b64 = payload["inlineBase64"].as_bool().unwrap_or(false);
        let mut wire = payload.clone();
        if let Some(obj) = wire.as_object_mut() {
            obj.insert("inlineBase64".into(), json!(true));
        }
        let mut body =
            post_peer_json(store, key, "/remote/api/peer/desktop", &wire, timeout).await?;
        if let Some(b64) = body["base64"].as_str().map(str::to_string) {
            if let Ok(decoded) = base64::engine::general_purpose::STANDARD.decode(&b64) {
                let ext = body["format"].as_str().unwrap_or("jpg");
                if let Ok((_, local_path)) =
                    crate::core::desktop::write_bounded_temp_capture(ext, &decoded)
                {
                    if let Some(obj) = body.as_object_mut() {
                        if let Some(remote_path) = obj.get("path").cloned() {
                            obj.insert("remotePath".into(), remote_path);
                        }
                        obj.insert("path".into(), json!(local_path.display().to_string()));
                        obj.insert("materializedLocally".into(), json!(true));
                        if !caller_wants_b64 {
                            obj.remove("base64");
                        }
                    }
                }
            }
        }
        return Ok(body);
    }
    post_peer_json(store, key, "/remote/api/peer/desktop", payload, timeout).await
}

fn percentile_ms(samples_us: &[u128], q: f64) -> f64 {
    if samples_us.is_empty() {
        return 0.0;
    }
    let idx = ((samples_us.len() as f64 - 1.0) * q).round() as usize;
    ((samples_us[idx.min(samples_us.len() - 1)] as f64 / 1000.0) * 100.0).round() / 100.0
}

pub async fn benchmark_peer(
    store: &PeerStore,
    key: &str,
    iterations: usize,
) -> Result<Value, PeerError> {
    let n = iterations.clamp(3, 50);
    let t_first = Instant::now();
    let first = ping_peer(store, key).await?;
    let first_ms = ((t_first.elapsed().as_micros() as f64 / 1000.0) * 100.0).round() / 100.0;

    let mut ping_us = Vec::with_capacity(n);
    let t_seq = Instant::now();
    for _ in 0..n {
        let t = Instant::now();
        ping_peer(store, key).await?;
        ping_us.push(t.elapsed().as_micros());
    }
    let seq_secs = t_seq.elapsed().as_secs_f64().max(1e-6);
    ping_us.sort_unstable();

    let info_req = ExecRequest {
        op: "info".into(),
        ..Default::default()
    };
    let t_burst = Instant::now();
    let futs = (0..16).map(|_| exec_peer(store, key, &info_req));
    let _ = futures::future::try_join_all(futs).await?;
    let burst_secs = t_burst.elapsed().as_secs_f64().max(1e-6);

    let t_win = Instant::now();
    let win_ok = desktop_peer(store, key, &json!({ "op": "windows" }))
        .await
        .is_ok();
    let windows_ms = if win_ok {
        Some(((t_win.elapsed().as_micros() as f64 / 1000.0) * 100.0).round() / 100.0)
    } else {
        None
    };

    Ok(json!({
        "ok": true,
        "peerId": first["peerId"],
        "peerName": first["peerName"],
        "hostname": first["hostname"],
        "os": first["os"],
        "arch": first["arch"],
        "iterations": n,
        "firstPingMs": first_ms,
        "pingMinMs": percentile_ms(&ping_us, 0.0),
        "pingP50Ms": percentile_ms(&ping_us, 0.50),
        "pingP95Ms": percentile_ms(&ping_us, 0.95),
        "pingP99Ms": percentile_ms(&ping_us, 0.99),
        "pingRps": ((n as f64 / seq_secs) * 10.0).round() / 10.0,
        "burst16WallMs": ((burst_secs * 1000.0) * 100.0).round() / 100.0,
        "burst16Rps": ((16.0 / burst_secs) * 10.0).round() / 10.0,
        "windowsMs": windows_ms,
    }))
}
