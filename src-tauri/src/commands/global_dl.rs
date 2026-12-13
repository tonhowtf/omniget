use std::collections::HashSet;
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use omniget_core::core::global_dl::{
    browser, connector, course_domains, host_of, jobs, market, page, profiles, sniffer, tools, Node,
};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::cookies::parsers;
use crate::cookies::platform::root_domain_of;
use crate::cookies::storage::{self, IngestSource};
use crate::extension_storage::ExtensionCookie;

fn unix_secs_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn extension_cookie_to_cdp(c: &ExtensionCookie, now_secs: i64) -> Option<Value> {
    if c.name.trim().is_empty() || c.value.is_empty() {
        return None;
    }
    if c.expires > 0 && c.expires <= now_secs {
        return None;
    }
    let domain = c.domain.trim();
    if domain.is_empty() {
        return None;
    }
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), json!(c.name));
    obj.insert("value".into(), json!(c.value));
    obj.insert("domain".into(), json!(domain));
    obj.insert(
        "path".into(),
        json!(if c.path.is_empty() {
            "/"
        } else {
            c.path.as_str()
        }),
    );
    obj.insert("secure".into(), json!(c.secure));
    obj.insert("httpOnly".into(), json!(c.http_only));
    if c.expires > 0 {
        obj.insert("expires".into(), json!(c.expires as f64));
    }
    if let Some(ref ss) = c.same_site {
        let mapped = match ss.to_ascii_lowercase().as_str() {
            "strict" => Some("Strict"),
            "lax" => Some("Lax"),
            "none" | "no_restriction" => Some("None"),
            _ => None,
        };
        if let Some(s) = mapped {
            obj.insert("sameSite".into(), json!(s));
        }
    }
    Some(Value::Object(obj))
}

fn stored_cookies_for_domains(domains: &[String]) -> Vec<ExtensionCookie> {
    let mut roots = Vec::new();
    let mut seen = HashSet::new();
    for d in domains {
        let root = root_domain_of(d);
        if !root.is_empty() && seen.insert(root.clone()) {
            roots.push(root);
        }
    }
    if roots.is_empty() {
        return Vec::new();
    }
    let registry = storage::load_registry();
    let mut out = Vec::new();
    for root in &roots {
        if let Some(bucket) = registry.buckets.get(root) {
            let preferred = bucket
                .accounts
                .iter()
                .find(|a| a.slug == "_default")
                .or_else(|| bucket.accounts.first());
            if let Some(account) = preferred {
                if let Ok(raw) = storage::read_account_file(root, &account.slug) {
                    if let Ok(parsed) = parsers::parse_netscape(&raw) {
                        out.extend(parsed);
                        continue;
                    }
                }
            }
        }
        let legacy = crate::extension_storage::extension_cookie_file_path();
        if let Ok(raw) = std::fs::read_to_string(&legacy) {
            if let Ok(parsed) = parsers::parse_netscape(&raw) {
                out.extend(
                    parsed
                        .into_iter()
                        .filter(|c| root_domain_of(&c.domain) == *root),
                );
            }
        }
    }
    out
}

async fn sync_stored_cookies_to_browser(
    b: &browser::Browser,
    domains: &[String],
) -> Result<usize, String> {
    let now = unix_secs_now();
    let cdp: Vec<Value> = stored_cookies_for_domains(domains)
        .iter()
        .filter_map(|c| extension_cookie_to_cdp(c, now))
        .collect();
    if cdp.is_empty() {
        return Ok(0);
    }
    b.inject_cookies(&cdp).await
}

fn normalize_find_url(url: &str) -> String {
    let trimmed = url.trim();
    if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    }
}

const HOTMART_OIDC_PROBE_JS: &str = r#"(() => {
  try {
    const check = (store) => {
      for (let i = 0; i < store.length; i++) {
        const k = store.key(i);
        if (!k || !k.startsWith('oidc.user:')) continue;
        const entry = JSON.parse(store.getItem(k) || 'null');
        if (!entry || !entry.access_token) continue;
        if (entry.expires_at && entry.expires_at * 1000 <= Date.now() + 60000) continue;
        return true;
      }
      return false;
    };
    return check(localStorage) || check(sessionStorage);
  } catch (_) { return false; }
})()"#;

pub fn start_background(app: AppHandle) {
    connector::set_app_version(&app.package_info().version.to_string());
    let mut rx = omniget_core::core::global_dl::events().subscribe();
    let emitter = app.clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let _ = emitter.emit("global-dl:event", ev);
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => break,
            }
        }
    });
    jobs::set_handoff(Box::new(move |url| {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let _ = crate::external_url::handle_external_url(&app, url, "global-dl").await;
        });
    }));
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_status() -> Value {
    json!({
        "browser": browser::status(),
        "connectors": connector::list(),
        "invalid_connectors": connector::list_invalid(),
        "jobs": jobs::list(),
        "out_dir": tools::default_out_dir(),
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_browser_start(url: Option<String>) -> Result<Value, String> {
    let b = browser::start(url, true).await?;
    Ok(json!({ "tabs": b.tabs() }))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_browser_stop(force: Option<bool>) -> Result<(), String> {
    if browser::current().is_some() {
        browser::ensure_no_running_job(force == Some(true))?;
    }
    browser::stop().await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_tab(
    action: String,
    tab_id: Option<String>,
    url: Option<String>,
) -> Result<Value, String> {
    let b = browser::require()?;
    let need_tab = || tab_id.clone().ok_or("tab_id is required".to_string());
    match action.as_str() {
        "open" => {
            let id = b.open_tab(url.as_deref().unwrap_or("about:blank")).await?;
            return Ok(json!({ "id": id }));
        }
        "close" => b.close_tab(&need_tab()?).await?,
        "focus" => b.activate_tab(&need_tab()?).await?,
        "navigate" => {
            b.navigate(&need_tab()?, url.as_deref().unwrap_or("about:blank"))
                .await?
        }
        other => return Err(format!("unknown tab action {other}")),
    }
    Ok(json!({ "tabs": b.tabs() }))
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_sniffed(tab_id: Option<String>) -> Value {
    json!(sniffer::sniffed(tab_id.as_deref()))
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_sniffed_clear(tab_id: Option<String>) {
    sniffer::clear(tab_id.as_deref());
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_resolve(url: String, tab_id: Option<String>) -> Result<Value, String> {
    let r = connector::resolve(&url, None, tab_id, None).await?;
    serde_json::to_value(r).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_find(
    url: String,
    reload: Option<bool>,
    auto_install: Option<bool>,
) -> Result<Value, String> {
    let url = normalize_find_url(&url);
    omniget_core::core::platform_optout::ensure_allowed(&url)?;

    if auto_install.unwrap_or(true) && connector::find_for(&url).is_none() {
        let lookup = market::lookup(&url).await;
        if let Some(entry) = lookup.catalog {
            if entry.compatible && entry.state == "not_installed" {
                if let Err(e) = market::install_from_catalog(&entry.entry.id).await {
                    tracing::warn!("[global-dl] auto-install of {} failed: {e}", entry.entry.id);
                }
            }
        } else if let Some(course) = course_domains::detect_course_url(&url) {
            if market::has_bundled(&course.id) && connector::find_by_id(&course.id).is_none() {
                if let Err(e) = market::install_from_catalog(&course.id).await {
                    tracing::warn!("[global-dl] auto-install of {} failed: {e}", course.id);
                }
            }
        }
    }

    let b = browser::start(None, true).await?;

    let matched_id = connector::find_for(&url)
        .map(|c| c.manifest.id)
        .or_else(|| course_domains::detect_course_url(&url).map(|c| c.id));
    if let Some(host) = host_of(&url) {
        let mut sync_domains = vec![host.clone()];
        let auth_names: &[&str] = match matched_id.as_deref() {
            Some(id) => {
                for d in course_domains::auth_domains_for_connector(id) {
                    if !sync_domains.contains(&d) {
                        sync_domains.push(d);
                    }
                }
                course_domains::auth_cookie_names_for_connector(id)
            }
            None => &[],
        };
        let browser_has_auth = b.has_auth_cookies(&host, auth_names).await;
        if !browser_has_auth {
            let _ = sync_stored_cookies_to_browser(&b, &sync_domains).await;
        }
    }

    let tab = match b.tabs().into_iter().rev().find(|t| t.url == url) {
        Some(t) => {
            if reload == Some(true) {
                b.history(&t.id, "reload").await?;
            }
            t.id
        }
        None => b.open_tab(&url).await?,
    };
    let load = page::wait_ready_and_clear_challenge(&b, &tab, Duration::from_secs(20)).await;

    if load.cloudflare_blocked {
        let mut tree = Node {
            title: if load.title.is_empty() {
                url.clone()
            } else {
                load.title
            },
            kind: "folder".into(),
            note: Some(
                "Cloudflare security check is blocking this page. Open it in the browser window, complete the check, then try again."
                    .into(),
            ),
            origin: Some(url.clone()),
            ..Default::default()
        };
        tree.assign_ids("0");
        let blocked = connector::ResolveResult {
            connector: None,
            tree,
            logs: Vec::new(),
            items: 0,
            drm: 0,
            ms: 0,
            fallback_reason: Some("cloudflare_blocked".into()),
            suggested_connector: matched_id,
            images_only: false,
        };
        return serde_json::to_value(blocked).map_err(|e| e.to_string());
    }

    let effective_url = if (load.final_url.starts_with("http://")
        || load.final_url.starts_with("https://"))
        && (connector::find_for(&load.final_url).is_some() || connector::find_for(&url).is_none())
    {
        load.final_url
    } else {
        url
    };

    let r = connector::resolve(&effective_url, None, Some(tab), None).await?;
    serde_json::to_value(r).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_sync_cookies(domains: Vec<String>) -> Result<usize, String> {
    if domains.is_empty() {
        return Ok(0);
    }
    let b = browser::start(None, true).await?;
    sync_stored_cookies_to_browser(&b, &domains).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_import_cookie_text(domain: String, raw: String) -> Result<usize, String> {
    let root = root_domain_of(&domain);
    if root.is_empty() {
        return Err("A valid site domain is required.".to_string());
    }
    let cookies = parsers::parse_for_domain(&raw, &root).map_err(|e| e.to_string())?;
    if cookies.is_empty() {
        return Err("No valid cookies were found in the pasted text.".to_string());
    }
    storage::ingest_batch(
        &cookies,
        IngestSource {
            source_url: Some(format!("https://{root}/")),
            source_label: "Imported in Courses".to_string(),
            alias_hint: None,
        },
    )
    .map_err(|e| e.to_string())?;
    if let Some(b) = browser::current() {
        let now = unix_secs_now();
        let cdp: Vec<Value> = cookies
            .iter()
            .filter_map(|c| extension_cookie_to_cdp(c, now))
            .collect();
        let _ = b.inject_cookies(&cdp).await;
    }
    Ok(cookies.len())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_session_status(connector_id: String) -> Result<Value, String> {
    let id = connector_id.trim().to_ascii_lowercase();
    let domains = course_domains::auth_domains_for_connector(&id);
    let auth_names = course_domains::auth_cookie_names_for_connector(&id);
    let primary_domain = domains.first().cloned().unwrap_or_default();

    if let Some(b) = browser::current() {
        if id == "hotmart" {
            for tab in b.tabs() {
                let is_hotmart = host_of(&tab.url).is_some_and(|h| {
                    h == "consumer.hotmart.com" || h.ends_with(".hotmart.com") || h == "hotmart.com"
                });
                if is_hotmart {
                    if let Ok(Value::Bool(true)) = b
                        .eval(&tab.id, HOTMART_OIDC_PROBE_JS, Duration::from_secs(2))
                        .await
                    {
                        return Ok(json!({
                            "signed_in": true,
                            "source": "browser",
                            "hint": "Signed in via OmniGet browser",
                            "domain": "hotmart.com",
                        }));
                    }
                }
            }
        }
        for d in &domains {
            if b.has_auth_cookies(d, auth_names).await {
                return Ok(json!({
                    "signed_in": true,
                    "source": "browser",
                    "hint": "Signed in via OmniGet browser",
                    "domain": d,
                }));
            }
        }
    }

    let now = unix_secs_now();
    let registry = storage::load_registry();
    let mut checked_roots = HashSet::new();
    for d in &domains {
        let root = root_domain_of(d);
        if root.is_empty() || !checked_roots.insert(root.clone()) {
            continue;
        }
        let Some(bucket) = registry.buckets.get(&root) else {
            continue;
        };
        for account in &bucket.accounts {
            let Ok(raw) = storage::read_account_file(&root, &account.slug) else {
                continue;
            };
            let Ok(parsed) = parsers::parse_netscape(&raw) else {
                continue;
            };
            let has_valid = parsed.iter().any(|c| {
                let alive = c.expires <= 0 || c.expires > now;
                let non_empty = !c.value.is_empty();
                let name_ok = auth_names.is_empty() || auth_names.contains(&c.name.as_str());
                alive && non_empty && name_ok
            });
            if has_valid {
                let label = account.source_label.as_deref().unwrap_or("");
                let from_ext = label.to_ascii_lowercase().contains("extension")
                    || label.to_ascii_lowercase().contains("bridge");
                let source = if from_ext { "extension" } else { "cookies" };
                let hint = if from_ext {
                    "Signed in via browser extension"
                } else {
                    "Signed in via imported cookies"
                };
                return Ok(json!({
                    "signed_in": true,
                    "source": source,
                    "hint": hint,
                    "domain": root,
                }));
            }
        }
    }

    Ok(json!({
        "signed_in": false,
        "source": "none",
        "hint": "Sign in to load enrolled courses",
        "domain": primary_domain,
    }))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_browser_show(url: Option<String>, force: Option<bool>) -> Result<Value, String> {
    if browser::mode() != "window" || browser::current().is_some_and(|b| b.headless) {
        if browser::current().is_some() {
            browser::ensure_no_running_job(force == Some(true))?;
        }
        browser::switch_mode("window").await?;
    }
    let b = browser::start(None, true).await?;
    let url = url.filter(|u| !u.trim().is_empty());
    let existing = b
        .tabs()
        .into_iter()
        .rev()
        .find(|t| url.as_deref().is_none_or(|u| t.url == u));
    let tab = match (existing, url) {
        (Some(t), _) => t.id,
        (None, Some(u)) => b.open_tab(&u).await?,
        (None, None) => b.open_tab("about:blank").await?,
    };
    b.show_window(&tab).await?;
    Ok(json!({ "tabs": b.tabs(), "mode": "window" }))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_browser_hide(force: Option<bool>) -> Result<(), String> {
    if browser::mode() == "window" {
        if browser::current().is_some() {
            browser::ensure_no_running_job(force == Some(true))?;
        }
        browser::switch_mode("embedded").await?;
    }
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_browser_sources() -> Value {
    json!({ "sources": profiles::sources(), "imported": profiles::imported() })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_browser_import(source: String, profile: Option<String>) -> Result<Value, String> {
    profiles::import(&source, profile.as_deref().unwrap_or_default()).await
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_download(
    tree: Node,
    selected: Option<Vec<String>>,
    out_dir: Option<String>,
    max_height: Option<u32>,
) -> Result<Value, String> {
    let out = out_dir
        .filter(|d| !d.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(tools::default_out_dir);
    let job = jobs::start(tree, selected, out, max_height)?;
    serde_json::to_value(job).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_download_sniffed(id: u64, out_dir: Option<String>) -> Result<Value, String> {
    let tree = tools::tree_for_sniffed(id)?;
    gd_download(tree, None, out_dir, None).await
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_job_cancel(id: u64) -> bool {
    jobs::cancel(id)
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_jobs_clear() {
    jobs::clear_finished();
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_install_dev(dir: String) -> Result<Value, String> {
    let m = connector::install_dev(&PathBuf::from(dir))?;
    serde_json::to_value(m).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_remove(id: String) -> Result<(), String> {
    connector::remove(&id)
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_remove_invalid(dir: String) -> Result<(), String> {
    connector::remove_invalid(&PathBuf::from(dir))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_market_list(refresh: Option<bool>) -> Value {
    json!(market::view(refresh.unwrap_or(false)).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_market_install(id: String) -> Result<Value, String> {
    let m = market::install_from_catalog(&id).await?;
    serde_json::to_value(m).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_market_update(id: String) -> Result<Value, String> {
    let m = market::update_from_catalog(&id).await?;
    serde_json::to_value(m).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_inspect_file(path: String) -> Result<Value, String> {
    let s = market::inspect_file(&PathBuf::from(path))?;
    serde_json::to_value(s).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_install_file(path: String) -> Result<Value, String> {
    let m = market::install_file(&PathBuf::from(path))?;
    serde_json::to_value(m).map_err(|e| e.to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn gd_connector_for_url(url: String) -> Value {
    json!(market::lookup(&url).await)
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_options(id: String) -> Result<Value, String> {
    connector::get_options(&id)
}

#[tauri::command(root = "omniget_ipc")]
pub fn gd_connector_options_set(id: String, values: Value) -> Result<Value, String> {
    connector::set_options(&id, &values)
}
