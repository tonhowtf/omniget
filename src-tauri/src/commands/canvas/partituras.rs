use omniget_canvas_core::canvas::export::ImportResult;
use omniget_canvas_core::canvas::model::Point;
use omniget_canvas_core::canvas::partituras::{
    self, ImportPreview, LibraryImport, LibraryPartitura, PartituraSummary, SaveRequest,
    StampOptions,
};
use omniget_canvas_core::canvas::store::CanvasStore;
use serde_json::{Map, Value};
use tauri::AppHandle;

fn store(app: &AppHandle) -> std::sync::Arc<CanvasStore> {
    crate::canvas::routines::start(app);
    crate::canvas::doc::host().bind(app).store().clone()
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    crate::omniget_ipc::spawn_blocking(f)
        .await
        .map_err(|e| format!("CANVAS_TASK: {e}"))?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_list(
    app: AppHandle,
    scope: Option<String>,
    query: Option<String>,
) -> Result<Vec<PartituraSummary>, String> {
    let s = store(&app);
    blocking(move || Ok(partituras::list(&s, scope.as_deref(), query.as_deref()))).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_save(
    app: AppHandle,
    workspace_id: String,
    floor_id: String,
    request: SaveRequest,
) -> Result<LibraryPartitura, String> {
    let s = store(&app);
    blocking(move || partituras::save(&s, &workspace_id, &floor_id, request)).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_edit(
    app: AppHandle,
    id: String,
    patch: Map<String, Value>,
) -> Result<LibraryPartitura, String> {
    let s = store(&app);
    blocking(move || partituras::edit(&s, &id, patch)).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_delete(app: AppHandle, id: String) -> Result<(), String> {
    let s = store(&app);
    blocking(move || partituras::delete(&s, &id)).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_preview(
    app: AppHandle,
    workspace_id: String,
    id: Option<String>,
    partitura: Option<LibraryPartitura>,
) -> Result<ImportPreview, String> {
    let s = store(&app);
    blocking(move || {
        let p = partituras::resolve(&s, id.as_deref(), partitura)?;
        Ok(partituras::preview(&s, &workspace_id, &p))
    })
    .await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_import(
    app: AppHandle,
    workspace_id: String,
    floor_id: String,
    id: Option<String>,
    partitura: Option<LibraryPartitura>,
    at: Point,
    options: Option<StampOptions>,
) -> Result<ImportResult, String> {
    let s = store(&app);
    blocking(move || {
        let p = partituras::resolve(&s, id.as_deref(), partitura)?;
        partituras::stamp(
            &s,
            &workspace_id,
            &floor_id,
            &p,
            at,
            &options.unwrap_or_default(),
        )
    })
    .await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_read_file(
    app: AppHandle,
    path: String,
) -> Result<Vec<LibraryPartitura>, String> {
    store(&app);
    blocking(move || partituras::read_file(std::path::Path::new(&path))).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_add_to_library(
    app: AppHandle,
    items: Vec<LibraryPartitura>,
) -> Result<LibraryImport, String> {
    let s = store(&app);
    blocking(move || partituras::add_to_library(&s, items)).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn canvas_partitura_export_file(
    app: AppHandle,
    ids: Vec<String>,
    path: String,
) -> Result<(), String> {
    let s = store(&app);
    blocking(move || partituras::export_file(&s, &ids, std::path::Path::new(&path))).await
}
