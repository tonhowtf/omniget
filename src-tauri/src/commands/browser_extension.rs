use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager};

const FIREFOX_STORE_URL: &str = "https://addons.mozilla.org/firefox/addon/omniget/";

#[derive(Debug, Clone, Serialize)]
pub struct BrowserExtensionStatus {
    pub browser: String,
    pub supported: bool,
    pub bundled_version: Option<String>,
    pub installable: bool,
    pub install_hint_key: String,
    pub store_url: Option<String>,
    pub zip_url: Option<String>,
}

fn read_bundled_manifest_version(app: &AppHandle, browser: &str) -> Option<String> {
    let resource = format!("browser-extension/{}/manifest.json", browser);
    let path = app
        .path()
        .resolve(resource, tauri::path::BaseDirectory::Resource)
        .ok()?;
    let raw = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.get("version")?.as_str().map(|s| s.to_string())
}

fn chrome_zip_url() -> String {
    let version = env!("CARGO_PKG_VERSION");
    format!("https://github.com/tonhowtf/omniget/releases/download/v{version}/omniget-chrome-extension-v{version}.zip")
}

fn extension_export_dir(app: &AppHandle, browser: &str) -> Option<PathBuf> {
    // WHY: a moved data folder keeps the old location, which is where the browser loads the extension from.
    let base = if std::env::var_os("OMNIGET_DATA_DIR").is_some() {
        omniget_core::core::paths::app_data_dir()?
    } else {
        app.path().app_data_dir().ok()?
    };
    Some(base.join("browser-extension").join(browser))
}

fn copy_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    if !src.exists() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} not found", src.display()),
        ));
    }
    if src.is_file() {
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(src, dst)?;
        return Ok(());
    }
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        copy_recursive(&from, &to)?;
    }
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn browser_extension_status(
    app: AppHandle,
) -> Result<Vec<BrowserExtensionStatus>, String> {
    // WHY: the Windows portable build has no resources/, so installable depends on the bundled manifest really existing (#310).
    // `installable` used to be a hardcoded `true`. The Windows portable build
    // is the bare `omniget.exe` with no `resources/` folder beside it, so the
    // export copied nothing and still reported a path — the user opened an
    // empty folder and had no idea why (issue #310). Ask the bundle whether the
    // extension is actually there; when it is not, the UI falls back to the
    // store link.
    let chrome_v = read_bundled_manifest_version(&app, "chrome");
    let firefox_v = read_bundled_manifest_version(&app, "firefox");
    Ok(vec![
        BrowserExtensionStatus {
            browser: "chrome".into(),
            supported: true,
            installable: chrome_v.is_some(),
            zip_url: chrome_v.is_none().then(chrome_zip_url),
            bundled_version: chrome_v,
            install_hint_key: "chrome".into(),
            store_url: None,
        },
        BrowserExtensionStatus {
            browser: "firefox".into(),
            supported: true,
            installable: firefox_v.is_some(),
            bundled_version: firefox_v,
            install_hint_key: "firefox".into(),
            store_url: Some(FIREFOX_STORE_URL.into()),
            zip_url: None,
        },
        BrowserExtensionStatus {
            browser: "safari".into(),
            supported: false,
            bundled_version: None,
            installable: false,
            install_hint_key: "safari".into(),
            store_url: None,
            zip_url: None,
        },
    ])
}

#[derive(Debug, Clone, Serialize)]
pub struct ExtensionExportResult {
    pub path: String,
    pub version: Option<String>,
    pub browser: String,
}

fn replace_files(fresh: &Path, dst: &Path, backup: &Path) -> std::io::Result<()> {
    copy_recursive(dst, backup)?;
    if let Err(e) = copy_recursive(fresh, dst) {
        let _ = copy_recursive(backup, dst);
        return Err(e);
    }
    remove_leftovers(fresh, dst);
    Ok(())
}

fn remove_leftovers(fresh: &Path, dst: &Path) {
    for entry in std::fs::read_dir(dst).into_iter().flatten().flatten() {
        let (path, wanted) = (entry.path(), fresh.join(entry.file_name()));
        if !wanted.exists() {
            let _ = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
        } else if path.is_dir() {
            remove_leftovers(&wanted, &path);
        }
    }
}

fn export_extension_files(src: &Path, dst: &Path, browser: &str) -> Result<(), String> {
    if !src.join("manifest.json").is_file() {
        return Err(format!(
            "This build ships an empty {browser} extension folder at {}. Install the extension from the store or reinstall OmniGet.",
            src.display()
        ));
    }
    let sibling = |suffix: &str| {
        let mut name = dst.file_name().unwrap_or_default().to_os_string();
        name.push(suffix);
        dst.with_file_name(name)
    };
    let (fresh, old) = (sibling(".new"), sibling(".old"));
    let _ = std::fs::remove_dir_all(&fresh);
    let _ = std::fs::remove_dir_all(&old);
    let copied = copy_recursive(src, &fresh).map_err(|e| format!("copy extension: {}", e));
    if copied.is_err() || !fresh.join("manifest.json").is_file() {
        let _ = std::fs::remove_dir_all(&fresh);
        copied?;
        return Err(format!(
            "Could not copy the {browser} extension files to {}.",
            dst.display()
        ));
    }
    if dst.exists() {
        // WHY: Windows refuses to rename the folder while the browser that loaded it is open.
        if std::fs::rename(dst, &old).is_err() {
            let replaced = replace_files(&fresh, dst, &old);
            let _ = std::fs::remove_dir_all(&fresh);
            if replaced.is_ok() {
                let _ = std::fs::remove_dir_all(&old);
            }
            return replaced.map_err(|e| format!("replace {}: {e}", dst.display()));
        }
    }
    if let Err(e) = std::fs::rename(&fresh, dst) {
        let _ = std::fs::rename(&old, dst);
        let _ = std::fs::remove_dir_all(&fresh);
        return Err(format!("replace {}: {e}", dst.display()));
    }
    let _ = std::fs::remove_dir_all(&old);
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn browser_extension_export(
    app: AppHandle,
    browser: String,
) -> Result<ExtensionExportResult, String> {
    if browser != "chrome" && browser != "firefox" {
        return Err(format!("browser '{}' cannot be exported", browser));
    }
    let resource = format!("browser-extension/{}", browser);
    let src = app
        .path()
        .resolve(resource, tauri::path::BaseDirectory::Resource)
        .map_err(|e| format!("resolve resource: {}", e))?;
    if !src.exists() {
        return Err(format!(
            "This build does not ship the {} extension files (the Windows portable .exe carries no resources folder). Install it from the store instead.",
            browser
        ));
    }
    let dst = extension_export_dir(&app, &browser)
        .ok_or_else(|| "could not derive extension dir".to_string())?;
    export_extension_files(&src, &dst, &browser)?;

    let version = read_bundled_manifest_version(&app, &browser);

    Ok(ExtensionExportResult {
        path: dst.to_string_lossy().into_owned(),
        version,
        browser,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn browser_extension_open_folder(path: String) -> Result<(), String> {
    let path = PathBuf::from(&path);
    if !path.exists() {
        return Err(format!("path not found: {}", path.display()));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("explorer: {}", e))?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("open: {}", e))?;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| format!("xdg-open: {}", e))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exporting_an_empty_bundled_folder_fails_instead_of_leaving_an_empty_folder() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(&src).unwrap();
        let dst = dir.path().join("dst");
        let err = export_extension_files(&src, &dst, "firefox").unwrap_err();
        assert!(err.contains("empty firefox extension folder"), "{err}");
        assert!(!dst.exists());
    }

    #[test]
    fn exporting_copies_the_whole_extension() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("popup")).unwrap();
        std::fs::write(src.join("manifest.json"), "{}").unwrap();
        std::fs::write(src.join("popup").join("popup.js"), "x").unwrap();
        let dst = dir.path().join("dst");
        export_extension_files(&src, &dst, "chrome").unwrap();
        assert!(dst.join("manifest.json").is_file());
        assert!(dst.join("popup").join("popup.js").is_file());
    }

    #[test]
    fn an_update_works_while_the_browser_holds_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("chrome"));
        for (root, text) in [(&src, "new"), (&dst, "old")] {
            std::fs::create_dir_all(root.join("popup")).unwrap();
            std::fs::write(root.join("manifest.json"), text).unwrap();
            std::fs::write(root.join("popup").join("popup.js"), text).unwrap();
        }
        std::fs::write(dst.join("popup").join("gone.js"), "old").unwrap();
        let held = std::fs::File::open(dst.join("popup").join("popup.js")).unwrap();
        export_extension_files(&src, &dst, "chrome").unwrap();
        drop(held);
        for file in ["manifest.json", "popup/popup.js"] {
            assert_eq!(std::fs::read(dst.join(file)).unwrap(), b"new", "{file}");
        }
        assert!(!dst.join("popup").join("gone.js").exists());
        assert!(!dir.path().join("chrome.old").exists());
        assert!(!dir.path().join("chrome.new").exists());
    }

    #[test]
    fn a_failed_update_keeps_the_copy_the_browser_is_using() {
        let dir = tempfile::tempdir().unwrap();
        let (src, dst) = (dir.path().join("src"), dir.path().join("chrome"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("manifest.json"), "new").unwrap();
        std::fs::create_dir_all(&dst).unwrap();
        std::fs::write(dst.join("manifest.json"), "old").unwrap();
        std::fs::write(dst.join("gone.js"), "x").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("nowhere", src.join("broken.js")).unwrap();
            assert!(export_extension_files(&src, &dst, "chrome").is_err());
            assert_eq!(std::fs::read(dst.join("manifest.json")).unwrap(), b"old");
            std::fs::remove_file(src.join("broken.js")).unwrap();
        }
        export_extension_files(&src, &dst, "chrome").unwrap();
        assert_eq!(std::fs::read(dst.join("manifest.json")).unwrap(), b"new");
        assert!(!dst.join("gone.js").exists());
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
        assert_eq!(left.len(), 2);
    }

    #[test]
    fn the_zip_offered_is_the_one_released_with_this_version() {
        let version = env!("CARGO_PKG_VERSION");
        assert!(chrome_zip_url().ends_with(&format!(
            "/v{version}/omniget-chrome-extension-v{version}.zip"
        )));
    }
}
