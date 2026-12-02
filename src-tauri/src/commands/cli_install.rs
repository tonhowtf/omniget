use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliInstallStatus {
    pub installed: bool,
    pub target_path: Option<String>,
    pub binary_path: Option<String>,
    pub on_path: bool,
}

fn find_cli_binary() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe_dir = exe.parent()?;
    let name = if cfg!(windows) {
        "omniget.exe"
    } else {
        "omniget"
    };

    let candidates = [
        exe_dir.join(name),
        exe_dir.join("binaries").join(name),
        exe_dir.join("../Resources").join(name),
        exe_dir.join("../../../target/release").join(name),
        exe_dir.join("../../../target/debug").join(name),
    ];
    for candidate in candidates {
        if candidate.is_file() {
            if let Ok(canon) = std::fs::canonicalize(&candidate) {
                return Some(canon);
            }
            return Some(candidate);
        }
    }
    None
}

fn default_install_target() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let usr_local = PathBuf::from("/usr/local/bin");
        if usr_local.is_dir() && is_writable(&usr_local) {
            return Some(usr_local.join("omniget"));
        }
        dirs::home_dir().map(|h| h.join(".local").join("bin").join("omniget"))
    }
    #[cfg(target_os = "linux")]
    {
        dirs::home_dir().map(|h| h.join(".local").join("bin").join("omniget"))
    }
    #[cfg(target_os = "windows")]
    {
        dirs::data_local_dir().map(|d| d.join("OmniGet").join("bin").join("omniget.exe"))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        None
    }
}

#[cfg(target_os = "macos")]
fn is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".omniget-probe-{}", std::process::id()));
    if std::fs::File::create(&probe).is_ok() {
        let _ = std::fs::remove_file(&probe);
        true
    } else {
        false
    }
}

fn dir_is_on_path(dir: &Path) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    let target = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    std::env::split_paths(&path_var).any(|p| {
        let canon = std::fs::canonicalize(&p).unwrap_or(p);
        canon == target
    })
}

fn status_for(target: Option<&Path>, binary: Option<&Path>) -> CliInstallStatus {
    let installed = target.is_some_and(|t| {
        t.exists()
            || std::fs::symlink_metadata(t)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(false)
    });
    let on_path = target.and_then(|t| t.parent()).is_some_and(dir_is_on_path);
    CliInstallStatus {
        installed,
        target_path: target.map(|t| t.to_string_lossy().into_owned()),
        binary_path: binary.map(|b| b.to_string_lossy().into_owned()),
        on_path,
    }
}

#[tauri::command(root = "omniget_ipc")]
pub fn cli_install_status() -> CliInstallStatus {
    let target = default_install_target();
    let binary = find_cli_binary();
    status_for(target.as_deref(), binary.as_deref())
}

#[tauri::command(root = "omniget_ipc")]
pub fn install_cli_to_path() -> Result<CliInstallStatus, String> {
    let binary = find_cli_binary()
        .ok_or_else(|| "CLI binary not found next to the application bundle".to_string())?;
    let target = default_install_target()
        .ok_or_else(|| "Unable to determine PATH install directory".to_string())?;
    install_link(&binary, &target)?;
    Ok(status_for(Some(&target), Some(&binary)))
}

#[tauri::command(root = "omniget_ipc")]
pub fn uninstall_cli_from_path() -> Result<CliInstallStatus, String> {
    let target = default_install_target()
        .ok_or_else(|| "Unable to determine PATH install directory".to_string())?;
    if target.exists()
        || std::fs::symlink_metadata(&target)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    {
        std::fs::remove_file(&target)
            .map_err(|e| format!("Failed to remove {}: {e}", target.display()))?;
    }
    let binary = find_cli_binary();
    Ok(status_for(Some(&target), binary.as_deref()))
}

fn install_link(binary: &Path, target: &Path) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    if target.exists()
        || std::fs::symlink_metadata(target)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
    {
        let _ = std::fs::remove_file(target);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(binary, target).map_err(|e| {
            format!(
                "Failed to symlink {} -> {}: {e}",
                target.display(),
                binary.display()
            )
        })?;
    }
    #[cfg(windows)]
    {
        std::fs::copy(binary, target).map_err(|e| {
            format!(
                "Failed to copy {} -> {}: {e}",
                binary.display(),
                target.display()
            )
        })?;
        if let Some(dir) = target.parent() {
            add_windows_user_path(dir);
        }
    }
    Ok(())
}

#[cfg(windows)]
fn add_windows_user_path(dir: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let dir_str = dir.to_string_lossy().to_string();
    let script = format!(
        "$p=[Environment]::GetEnvironmentVariable('Path','User'); if ($p -notlike '*{}*') {{ [Environment]::SetEnvironmentVariable('Path', ($p.TrimEnd(';') + ';' + '{}'), 'User') }}",
        dir_str.replace('\'', "''"),
        dir_str.replace('\'', "''")
    );
    let _ = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn install_link_creates_and_replaces_target() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("omniget-bin");
        let dst = dir.path().join("bin").join("omniget");
        std::fs::write(&src, b"#!/bin/sh\n").unwrap();

        install_link(&src, &dst).unwrap();
        assert!(status_for(Some(&dst), Some(&src)).installed);

        install_link(&src, &dst).unwrap();
        assert!(dst.exists());
    }
}
