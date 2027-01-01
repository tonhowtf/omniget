use std::path::PathBuf;

use omniget_core::core::media_library::{
    self, AiApplyResult, AiOrganizePlan, CategoriesSummary, LibraryCategory, LibraryItem,
    LibraryPage, LibraryQuery, UpsertItemInput,
};
use omniget_core::core::share_ai::{self, ShareBundle, ShareMeta};
use omniget_core::core::subtitle_translate::{self, TranslateResult};

use crate::core::login_handoff::{self, LoginHandoffSession};

fn map_err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_query(query: Option<LibraryQuery>) -> Result<LibraryPage, String> {
    let q = query.unwrap_or_default();
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::query_items(conn, &q)).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_get(id: i64) -> Result<LibraryItem, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::get_item(conn, id)).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_upsert(input: UpsertItemInput) -> Result<LibraryItem, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::upsert_item(conn, &input))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_delete(id: i64, trash_file: Option<bool>) -> Result<(), String> {
    let trash = trash_file.unwrap_or(false);
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::delete_item(conn, id, trash))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_check_url(url: String) -> Result<Option<LibraryItem>, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::check_url_downloaded(conn, &url))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_categories() -> Result<CategoriesSummary, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::list_categories(conn)).map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_category_create(
    name: String,
    color: Option<String>,
) -> Result<LibraryCategory, String> {
    let c = color.unwrap_or_default();
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::create_category(conn, &name, &c))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_category_rename(id: i64, new_name: String) -> Result<LibraryCategory, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::rename_category(conn, id, &new_name))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_category_merge(from_id: i64, into_id: i64) -> Result<usize, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::merge_categories(conn, from_id, into_id))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_category_delete(id: i64) -> Result<(), String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::delete_category(conn, id))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_set_category(
    item_id: i64,
    category_id: Option<i64>,
    category_name: Option<String>,
) -> Result<(), String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| {
            if let Some(name) = category_name.filter(|s| !s.trim().is_empty()) {
                media_library::set_item_category_by_name(conn, item_id, &name, true)?;
                Ok(())
            } else {
                media_library::set_item_category(conn, item_id, category_id, true)
            }
        })
        .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_add_tag(item_id: i64, tag: String) -> Result<(), String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::add_tag(conn, item_id, &tag, "user"))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_remove_tag(item_id: i64, tag: String) -> Result<(), String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::remove_tag(conn, item_id, &tag))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_update_transcript(item_id: i64, transcript: String) -> Result<(), String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| {
            media_library::update_transcript(conn, item_id, &transcript)
        })
        .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_ai_propose() -> Result<AiOrganizePlan, String> {
    let (items, existing) = omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| {
            let page = media_library::query_items(
                conn,
                &LibraryQuery {
                    limit: Some(80),
                    ..Default::default()
                },
            )?;
            let cats = media_library::list_categories(conn)?;
            let unlocked: Vec<LibraryItem> = page
                .items
                .into_iter()
                .filter(|i| !i.category_locked)
                .collect();
            let names: Vec<String> = cats.categories.into_iter().map(|c| c.name).collect();
            Ok((unlocked, names))
        })
        .map_err(map_err)
    })
    .await
    .map_err(map_err)??;

    media_library::propose_ai_organization(items, existing)
        .await
        .map_err(map_err)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_ai_apply(plan: AiOrganizePlan) -> Result<AiApplyResult, String> {
    omniget_core::core::blocking::spawn_blocking(move || {
        media_library::with_default(|conn| media_library::apply_ai_organization(conn, &plan))
            .map_err(map_err)
    })
    .await
    .map_err(map_err)?
}

#[tauri::command(root = "omniget_ipc")]
pub fn library_replay_url(item_id: i64) -> Result<String, String> {
    let port = crate::local_bridge::MAIN_PORT.load(std::sync::atomic::Ordering::Relaxed);
    if port == 0 {
        return Err("Local bridge is not running".into());
    }
    Ok(crate::local_bridge::library::replay_url_for(port, item_id))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn library_share_ai(
    item_id: Option<i64>,
    file_path: Option<String>,
    max_frames: Option<usize>,
    copy_to_clipboard: Option<bool>,
) -> Result<ShareBundle, String> {
    let copy = copy_to_clipboard.unwrap_or(true);
    let (path, meta, transcript, source) = if let Some(id) = item_id {
        omniget_core::core::blocking::spawn_blocking(move || {
            let it = media_library::with_default(|conn| media_library::get_item(conn, id))
                .map_err(map_err)?;
            let tr = if it.transcript.trim().is_empty() {
                None
            } else {
                Some(it.transcript)
            };
            Ok::<_, String>((
                PathBuf::from(it.file_path),
                ShareMeta {
                    title: it.title,
                    source_site: it.source_site,
                    source_url: it.source_url,
                    description: it.description,
                    duration_secs: it.duration_secs,
                },
                tr,
                Some("library".to_string()),
            ))
        })
        .await
        .map_err(map_err)??
    } else if let Some(fp) = file_path {
        let p = PathBuf::from(&fp);
        let title = p
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Media")
            .to_string();
        (
            p,
            ShareMeta {
                title,
                ..Default::default()
            },
            None,
            None,
        )
    } else {
        return Err("item_id or file_path is required".into());
    };

    share_ai::build_share_bundle(&path, meta, transcript, source, max_frames, copy)
        .await
        .map_err(map_err)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn subtitle_translate_file(
    input_path: String,
    target_lang: String,
    output_path: Option<String>,
) -> Result<TranslateResult, String> {
    translate_subtitles(input_path, target_lang, output_path, true).await
}

pub async fn translate_subtitles(
    input_path: String,
    target_lang: String,
    output_path: Option<String>,
    replace: bool,
) -> Result<TranslateResult, String> {
    let inp = PathBuf::from(input_path);
    let out = output_path.map(PathBuf::from);
    subtitle_translate::translate_subtitle_file(&inp, &target_lang, out.as_deref(), replace)
        .await
        .map_err(map_err)
}

#[tauri::command(root = "omniget_ipc")]
pub fn login_handoff_begin(
    url: String,
    site: String,
    domains: Option<Vec<String>>,
) -> Result<LoginHandoffSession, String> {
    let doms = domains.unwrap_or_else(|| {
        url::Url::parse(&url)
            .ok()
            .and_then(|u| u.host_str().map(|h| vec![h.to_string()]))
            .unwrap_or_default()
    });
    Ok(login_handoff::begin(url, site, doms))
}

#[tauri::command(root = "omniget_ipc")]
pub fn login_handoff_status(token: String) -> Option<LoginHandoffSession> {
    login_handoff::get(&token)
}

#[tauri::command(root = "omniget_ipc")]
pub fn login_handoff_cancel(token: String) -> bool {
    login_handoff::cancel(&token)
}
