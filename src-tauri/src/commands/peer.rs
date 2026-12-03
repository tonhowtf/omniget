use omniget_core::core::desktop::{self, PermissionsStatus};
use omniget_core::core::peer::{self, DiscoveredPeer, PeerStore, PeerView};
use serde_json::{json, Value};
use tauri::AppHandle;

use crate::local_bridge::peer_host;
use crate::local_bridge_remote::{self as lbr, PairCode, RemoteStatus, Scope};

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_host_status(app: AppHandle) -> Result<Value, String> {
    let h = lbr::hub();
    h.set_app(&app);
    let status = h.status();
    let permissions = desktop::permissions().await;
    Ok(json!({
        "host": status,
        "killSwitch": peer_host::kill_switch(),
        "desktopPermissions": permissions,
        "hostname": peer::local_exec::hostname(),
    }))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_host_start(
    app: AppHandle,
    bind_ip: Option<String>,
    port: Option<u16>,
) -> Result<RemoteStatus, String> {
    let h = lbr::hub();
    h.set_app(&app);
    h.set_private_only(true);
    let ip = bind_ip
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let st = h.status();
            st.interfaces
                .iter()
                .find(|i| i.kind == "lan")
                .or_else(|| st.interfaces.iter().find(|i| i.kind == "tailscale"))
                .map(|i| i.ip.clone())
                .unwrap_or_else(|| "127.0.0.1".into())
        });
    lbr::start_for_app(&app, &ip, port).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_host_stop(app: AppHandle) -> Result<RemoteStatus, String> {
    let h = lbr::hub();
    h.set_app(&app);
    h.stop();
    Ok(h.status())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_host_pair_code(
    app: AppHandle,
    scope: Option<String>,
    label: Option<String>,
) -> Result<PairCode, String> {
    let h = lbr::hub();
    h.set_app(&app);
    if h.bound_addr().is_none() {
        return Err("REMOTE_NOT_RUNNING: start the LAN peer host first".into());
    }
    let parsed = Scope::parse(scope.as_deref().unwrap_or("drive"))?;
    Ok(h.create_code_pairing(parsed, label))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_kill_switch_set(app: AppHandle, on: bool) -> Result<bool, String> {
    Ok(peer_host::set_kill_switch(Some(&app), on))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_discover(timeout_ms: Option<u64>) -> Result<Vec<DiscoveredPeer>, String> {
    let own_pin = lbr::tls_info()["pin"].as_str().map(str::to_string);
    peer::discovery::discover_lan(timeout_ms.unwrap_or(1200), own_pin.as_deref())
        .await
        .map_err(|e| e.wire())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_list() -> Result<Vec<PeerView>, String> {
    Ok(PeerStore::global().list())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_pair(
    url: String,
    code: String,
    name: Option<String>,
    pin: Option<String>,
) -> Result<PeerView, String> {
    peer::client::pair_peer(
        PeerStore::global(),
        &url,
        &code,
        name.as_deref(),
        pin.as_deref(),
    )
    .await
    .map_err(|e| e.wire())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_ping(peer: String) -> Result<Value, String> {
    peer::client::ping_peer(PeerStore::global(), &peer)
        .await
        .map_err(|e| e.wire())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_remove(peer: String) -> Result<bool, String> {
    PeerStore::global().remove(&peer).map_err(|e| e.wire())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn peer_desktop_permissions() -> Result<PermissionsStatus, String> {
    Ok(desktop::permissions().await)
}
