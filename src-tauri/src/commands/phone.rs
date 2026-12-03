use tauri::AppHandle;

use crate::local_bridge::phone::{self, DeviceView, PairOpen, PhoneStatus};

#[tauri::command(root = "omniget_ipc")]
pub async fn phone_status() -> Result<PhoneStatus, String> {
    Ok(phone::hub().status())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn phone_set_enabled(app: AppHandle, on: bool) -> Result<PhoneStatus, String> {
    if on {
        phone::start_for_app(&app).await
    } else {
        Ok(phone::stop_for_app())
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn phone_pair_open() -> Result<PairOpen, String> {
    phone::hub().pair_open()
}

#[tauri::command(root = "omniget_ipc")]
pub async fn phone_pair_close() -> Result<(), String> {
    phone::hub().pair_close();
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn phone_devices() -> Result<Vec<DeviceView>, String> {
    Ok(phone::hub().devices())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn phone_device_revoke(id: String) -> Result<bool, String> {
    Ok(phone::hub().revoke(&id))
}
