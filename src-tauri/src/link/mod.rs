mod desk;
pub mod errands;
pub mod guests;
pub mod helpers;
pub mod ink;
#[cfg(test)]
pub mod pair;
pub mod seats;
pub mod windows;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use omniget_core::core::peer::own_folder;
use omniget_link::service::Service;
use omniget_link::{LinkError, Result};
use tauri::AppHandle;

use crate::local_bridge::peer_host;

static SERVICE: OnceLock<Arc<Service>> = OnceLock::new();

fn home() -> Option<PathBuf> {
    Some(omniget_core::core::paths::app_data_dir()?.join("link"))
}

pub fn running() -> Option<Arc<Service>> {
    SERVICE.get().cloned()
}

pub fn service(app: &AppHandle) -> Result<Arc<Service>> {
    static MAKING: Mutex<()> = Mutex::new(());
    if let Some(service) = SERVICE.get() {
        return Ok(service.clone());
    }
    let _one = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(service) = SERVICE.get() {
        return Ok(service.clone());
    }
    let home = home().ok_or_else(|| LinkError::Io("no app data folder".into()))?;
    let identity = crate::local_bridge_remote::tls::identity().map_err(LinkError::Io)?;
    let service = Service::new(
        home.join("book.json"),
        identity.clone(),
        env!("CARGO_PKG_VERSION"),
        Arc::new(desk::AppDesk(app.clone())),
    )?;
    let service = SERVICE.get_or_init(|| service).clone();
    drop(_one);
    if service.halted() || peer_host::kill_switch() {
        peer_host::set_kill_switch(Some(app), true);
    }
    Ok(service)
}

pub fn halt(app: Option<&AppHandle>, on: bool) {
    let made = || service(app.filter(|_| on)?).ok();
    if let Some(service) = running().or_else(made) {
        service.halt(on);
    }
}

pub fn boot(app: AppHandle) {
    if let Some(data) = omniget_core::core::paths::app_data_dir() {
        if let Err(e) = own_folder::keep(&data) {
            tracing::warn!("[link] {} cannot be guarded: {e}", data.display());
        }
    }
    desk::answer_agents(&app);
    if !home().is_some_and(|home| home.join("book.json").exists()) {
        return;
    }
    let made = service(&app);
    tauri::async_runtime::spawn(async move {
        let started = match made {
            Ok(service) => service.start().await,
            Err(e) => Err(e),
        };
        if let Err(e) = started {
            tracing::warn!("[link] not reachable: {e}");
        }
        let _ = tokio::task::spawn_blocking(omniget_link::files::sweep_clipboard).await;
    });
}

pub async fn shutdown() {
    let Some(service) = running() else { return };
    if service.kick(None) == 0 {
        return;
    }
    for _ in 0..60 {
        if service.hosting().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}
