use serde_json::{json, Value};

use omniget_core::core::branding::{self, store, sync, LoadOutcome, Report, Status};

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    omniget_core::core::blocking::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_load() -> Result<LoadOutcome, String> {
    blocking(branding::load).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_list() -> Result<Value, String> {
    blocking(|| {
        let data = branding::load()?.data;
        let list: Vec<Value> = data["brands"]
            .as_array()
            .map(|a| a.iter().map(branding::brand_summary).collect())
            .unwrap_or_default();
        Ok(json!({"brands": list, "sync": sync::status()}))
    })
    .await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_get(key: String) -> Result<Value, String> {
    blocking(move || {
        let data = branding::load()?.data;
        branding::find(&data, key.trim()).cloned().ok_or_else(|| {
            format!("No brand called \"{key}\". Use branding_list to see the brands.")
        })
    })
    .await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_save(brand: Value) -> Result<Value, String> {
    blocking(move || branding::update(|f| branding::upsert(f, &brand))).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_delete(id: String) -> Result<(), String> {
    blocking(move || {
        branding::update(|f| {
            branding::remove(f, &id).ok_or_else(|| "That brand is already gone.".to_string())?;
            sync::mark_deleted(f, &id);
            Ok(())
        })
    })
    .await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_status() -> Result<Status, String> {
    Ok(sync::status())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_connect(
    url: String,
    user: String,
    password: String,
) -> Result<Status, String> {
    sync::connect(&url, &user, &password).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_disconnect() -> Result<Status, String> {
    blocking(sync::disconnect).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_sync() -> Result<Report, String> {
    sync::sync().await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn branding_store_path() -> Result<Option<String>, String> {
    Ok(store::store_path().map(|p| p.to_string_lossy().into_owned()))
}
