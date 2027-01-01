#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn check_portable_mode() {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("portable.txt").exists() || dir.join(".portable").exists() {
                let data_dir = dir.join("data");
                let _ = std::fs::create_dir_all(&data_dir);
                std::env::set_var("OMNIGET_PORTABLE", "1");
                std::env::set_var("OMNIGET_DATA_DIR", data_dir.to_string_lossy().to_string());

                #[cfg(windows)]
                if std::env::var("WEBVIEW2_USER_DATA_FOLDER").is_err() {
                    let webview_dir = data_dir.join("webview");
                    let _ = std::fs::create_dir_all(&webview_dir);
                    std::env::set_var(
                        "WEBVIEW2_USER_DATA_FOLDER",
                        webview_dir.to_string_lossy().to_string(),
                    );
                }

                let portable_settings = data_dir.join("settings.json");
                if !portable_settings.exists() {
                    if let Some(os_settings) = dirs::data_dir()
                        .map(|d| d.join("wtf.tonho.omniget").join("settings.json"))
                        .filter(|p| p.exists())
                    {
                        let _ = std::fs::copy(&os_settings, &portable_settings);
                    }
                }
            }
        }
    }
}

#[cfg(debug_assertions)]
fn use_dev_profile() {
    use omniget_lib::core::paths;
    let Some(dir) = paths::dev_profile_dir(
        std::env::var_os("OMNIGET_DATA_DIR")
            .filter(|d| !d.is_empty())
            .as_deref()
            .map(std::path::Path::new),
        std::env::var("OMNIGET_PORTABLE").ok().as_deref() == Some("1"),
        std::env::var(paths::DEV_REAL_PROFILE_ENV).ok().as_deref(),
        dirs::data_dir().as_deref(),
    ) else {
        return;
    };
    let _ = std::fs::create_dir_all(&dir);
    std::env::set_var("OMNIGET_DATA_DIR", &dir);
    std::env::set_var("OMNIGET_DEV_PROFILE", "1");
    if std::env::var_os("OMNIGET_KEYRING").is_none()
        && std::env::var_os("OMNIGET_OMNIDISC_KEYRING").is_none()
    {
        std::env::set_var("OMNIGET_KEYRING", "0");
    }
}

fn keep_second_profile_out_of_the_keyring() {
    if omniget_lib::core::portable::runs_on_second_profile()
        && std::env::var_os("OMNIGET_KEYRING").is_none()
        && std::env::var_os("OMNIGET_OMNIDISC_KEYRING").is_none()
    {
        std::env::set_var("OMNIGET_KEYRING", omniget_lib::secrets::KEYRING_NEVER);
    }
}

fn setup_environment() {
    std::env::remove_var("PYTHONHOME");
    std::env::remove_var("PYTHONPATH");

    if let Some(bin_dir) = omniget_lib::core::paths::app_data_dir().map(|d| d.join("bin")) {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let current = std::env::var("PATH").unwrap_or_default();
        std::env::set_var("PATH", format!("{}{}{}", bin_dir.display(), sep, current));
    }

    std::env::set_var("PYTHONIOENCODING", "utf-8");
    std::env::set_var("PYTHONUTF8", "1");
    std::env::set_var("PYTHONLEGACYWINDOWSSTDIO", "0");

    #[cfg(target_os = "linux")]
    if std::env::var("WEBKIT_DISABLE_DMABUF_RENDERER").is_err() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    // WHY: Prefer XWayland when available to avoid AppImage EGL conflicts (#199).
    #[cfg(target_os = "linux")]
    if omniget_lib::core::portable::should_use_appimage_x11(
        std::env::var_os("APPIMAGE").as_deref(),
        std::env::var_os("GDK_BACKEND").as_deref(),
        std::env::var_os("XDG_SESSION_TYPE").as_deref(),
        std::env::var_os("DISPLAY").as_deref(),
    ) {
        std::env::set_var("GDK_BACKEND", "x11");
    }
}

#[cfg(windows)]
fn check_fixed_webview_runtime() {
    if std::env::var_os("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER").is_some() {
        return;
    }
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    else {
        return;
    };
    if let Some(runtime) = omniget_lib::core::portable::find_fixed_runtime(&dir) {
        std::env::set_var("WEBVIEW2_BROWSER_EXECUTABLE_FOLDER", &runtime);
    }
}

fn main() {
    if let Some(code) = omniget_convert::convert::cad::worker_entry() {
        std::process::exit(code);
    }
    check_portable_mode();
    #[cfg(debug_assertions)]
    use_dev_profile();
    #[cfg(windows)]
    check_fixed_webview_runtime();
    keep_second_profile_out_of_the_keyring();
    setup_environment();
    omniget_lib::run()
}
