use std::path::{Path, PathBuf};
use std::{fs, io};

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
    cli_next_to(&std::env::current_exe().ok()?)
}

fn cli_next_to(exe: &Path) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    let name = if exe
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        "omniget-cli.exe"
    } else {
        "omniget-cli"
    };

    let desktop = exe.canonicalize().ok()?;
    [
        exe_dir.join(name),
        exe_dir.join("binaries").join(name),
        exe_dir.join("../Resources").join(name),
    ]
    .into_iter()
    .filter_map(|candidate| candidate.canonicalize().ok())
    .find(|candidate| *candidate != desktop && candidate.is_file())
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
    tempfile::NamedTempFile::new_in(dir).is_ok()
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
    let installed = target
        .zip(binary)
        .is_some_and(|(t, b)| managed_alias(b, t, t));
    let on_path = installed && target.and_then(|t| t.parent()).is_some_and(dir_is_on_path);
    let occupied = !installed && target.is_some_and(alias_occupied);
    CliInstallStatus {
        installed,
        target_path: target.map(|t| t.to_string_lossy().into_owned()),
        binary_path: binary
            .filter(|_| !occupied)
            .map(|b| b.to_string_lossy().into_owned()),
        on_path,
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn cli_install_status() -> Result<CliInstallStatus, String> {
    apart(|| {
        let target = default_install_target();
        let binary = find_cli_binary();
        Ok(status_for(target.as_deref(), binary.as_deref()))
    })
    .await
}

async fn apart(
    work: impl FnOnce() -> Result<CliInstallStatus, String> + Send + 'static,
) -> Result<CliInstallStatus, String> {
    crate::omniget_ipc::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command(root = "omniget_ipc")]
pub async fn install_cli_to_path() -> Result<CliInstallStatus, String> {
    apart(install).await
}

fn install() -> Result<CliInstallStatus, String> {
    let binary = find_cli_binary()
        .ok_or_else(|| "CLI binary not found next to the application bundle".to_string())?;
    let target = default_install_target()
        .ok_or_else(|| "Unable to determine PATH install directory".to_string())?;
    install_link(&binary, &target).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    if let Some(dir) = target.parent() {
        add_windows_user_path(dir);
    }
    Ok(status_for(Some(&target), Some(&binary)))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn uninstall_cli_from_path() -> Result<CliInstallStatus, String> {
    apart(uninstall).await
}

fn uninstall() -> Result<CliInstallStatus, String> {
    let target = default_install_target()
        .ok_or_else(|| "Unable to determine PATH install directory".to_string())?;
    let binary = find_cli_binary().ok_or("CLI binary unavailable")?;
    uninstall_link(&binary, &target).map_err(|e| e.to_string())?;
    Ok(status_for(Some(&target), Some(&binary)))
}

fn managed_alias(binary: &Path, _target: &Path, path: &Path) -> bool {
    if !binary.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        path.is_file() && path.read_link().is_ok_and(|p| p == binary)
    }
    #[cfg(windows)]
    {
        owns_copy(_target, path)
    }
}

fn alias_occupied(target: &Path) -> bool {
    target.symlink_metadata().is_ok()
        || (cfg!(windows)
            && target
                .with_extension("exe.omniget")
                .symlink_metadata()
                .is_ok())
}

fn install_link(binary: &Path, target: &Path) -> io::Result<()> {
    if managed_alias(binary, target, target) {
        return Ok(());
    }
    if alias_occupied(target) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if !binary.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(binary, target)?;
    #[cfg(windows)]
    copy_cli(binary, target)?;
    Ok(())
}

fn uninstall_link(binary: &Path, target: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let stamp = copy_stamp(target)?;
    remove_checked(target, |path| managed_alias(binary, target, path))?;
    #[cfg(windows)]
    remove_checked(&target.with_extension("exe.omniget"), |p| {
        receipt_matches(p, &stamp)
    })?;
    Ok(())
}

fn remove_checked(path: &Path, ours: impl Fn(&Path) -> bool) -> io::Result<()> {
    if !ours(path) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let dir = tempfile::tempdir_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let held = dir.path().join("held");
    fs::rename(path, &held)?;
    if !ours(&held) {
        // WHY: A concurrent replacement belongs to the user. Never drop it or overwrite another entry.
        let dir = dir.keep();
        let mut saved = tempfile::TempPath::try_from_path(&held)?;
        saved.disable_cleanup(true);
        saved.persist_noclobber(path).map_err(|_| {
            io::Error::other(format!("CLI changed. File preserved at {}", held.display()))
        })?;
        let _ = fs::remove_dir(dir);
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    fs::remove_file(held)
}

#[cfg(any(windows, test))]
fn copy_stamp(path: &Path) -> io::Result<String> {
    use omniget_core::core::{checksum::sha256_reader, secure_files::Root};
    if !path.symlink_metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let dir = path
        .parent()
        .ok_or(io::ErrorKind::InvalidInput)?
        .canonicalize()?;
    let root = Root::open(&dir, None)?;
    let id = root.identity_of(Path::new(
        path.file_name().ok_or(io::ErrorKind::InvalidInput)?,
    ))?;
    let (hash, _) = sha256_reader(fs::File::open(path)?)?;
    Ok(format!("{}:{}:{hash}", id.device, id.inode))
}

#[cfg(any(windows, test))]
fn receipt_matches(receipt: &Path, expected: &str) -> bool {
    use io::Read;
    receipt
        .symlink_metadata()
        .is_ok_and(|m| m.is_file() && m.len() == expected.len() as u64)
        && fs::File::open(receipt).is_ok_and(|file| {
            let mut contents = String::new();
            file.take(128).read_to_string(&mut contents).is_ok() && contents == expected
        })
}

#[cfg(any(windows, test))]
fn owns_copy(target: &Path, path: &Path) -> bool {
    let receipt = target.with_extension("exe.omniget");
    receipt.is_file() && copy_stamp(path).is_ok_and(|stamp| receipt_matches(&receipt, &stamp))
}

#[cfg(any(windows, test))]
fn copy_cli(binary: &Path, target: &Path) -> io::Result<()> {
    use io::Write;
    let parent = target.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut copy = tempfile::NamedTempFile::new_in(parent)?;
    io::copy(&mut fs::File::open(binary)?, &mut copy)?;
    copy.as_file().sync_all()?;
    let stamp = copy_stamp(copy.path())?;
    let mut receipt = tempfile::NamedTempFile::new_in(parent)?;
    receipt.write_all(stamp.as_bytes())?;
    copy.persist_noclobber(target)?;
    if let Err(e) = receipt.persist_noclobber(target.with_extension("exe.omniget")) {
        remove_checked(target, |path| copy_stamp(path).is_ok_and(|s| s == stamp))?;
        return Err(e.error);
    }
    Ok(())
}

#[cfg(any(windows, test))]
fn path_with(current: &str, dir: &str) -> Option<String> {
    let same = |entry: &str| {
        entry
            .trim()
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(dir.trim_end_matches('\\'))
    };
    if current.split(';').any(same) {
        return None;
    }
    let kept = current.trim_end_matches(';');
    Some(if kept.is_empty() {
        dir.to_string()
    } else {
        format!("{kept};{dir}")
    })
}

#[cfg(windows)]
fn add_windows_user_path(dir: &Path) {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
    };
    use winreg::enums::{RegType, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};
    use winreg::{RegKey, RegValue};

    let Ok(environment) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_READ | KEY_SET_VALUE)
    else {
        return;
    };
    let current = match environment.get_value::<String, _>("Path") {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(_) => return,
    };
    let Some(updated) = path_with(&current, &dir.to_string_lossy()) else {
        return;
    };
    let bytes: Vec<u8> = updated
        .encode_utf16()
        .chain(std::iter::once(0))
        .flat_map(u16::to_le_bytes)
        .collect();
    let value = RegValue {
        bytes,
        vtype: RegType::REG_EXPAND_SZ,
    };
    if environment.set_raw_value("Path", &value).is_err() {
        return;
    }
    // SAFETY: the broadcast carries a static string that stays valid for the whole call.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Environment").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            2000,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_added_to_path_only_once() {
        let dir = r"C:\Users\me\AppData\Local\OmniGet\bin";
        assert_eq!(path_with("", dir).as_deref(), Some(dir));
        assert_eq!(
            path_with(r"C:\Tools;%USERPROFILE%\go\bin;", dir).unwrap(),
            format!(r"C:\Tools;%USERPROFILE%\go\bin;{dir}")
        );
        assert_eq!(
            path_with(r"C:\Tools;c:\users\me\appdata\local\omniget\bin\", dir),
            None
        );
    }

    #[test]
    fn installer_only_picks_the_cli_next_to_the_windows_app() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let app = dir.path().join("omniget.exe");
        std::fs::write(&app, b"desktop")?;
        assert_eq!(cli_next_to(&app), None);
        let cli = dir.path().join("omniget-cli.exe");
        std::fs::write(&cli, b"cli")?;
        assert_eq!(cli_next_to(&app), Some(cli.canonicalize()?));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn installer_ignores_a_cli_symlink_to_the_app() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let app = dir.path().join("omniget");
        std::fs::write(&app, b"desktop")?;
        std::os::unix::fs::symlink(&app, dir.path().join("omniget-cli"))?;
        assert_eq!(cli_next_to(&app), None);
        Ok(())
    }

    #[test]
    fn macos_bundle_resolves_the_cli_in_resources_and_beside_the_app() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let contents = dir.path().join("OmniGet.app/Contents");
        let macos = contents.join("MacOS");
        let resources = contents.join("Resources");
        std::fs::create_dir_all(&macos)?;
        std::fs::create_dir_all(&resources)?;
        let app = macos.join("omniget");
        std::fs::write(&app, b"desktop")?;
        assert_eq!(cli_next_to(&app), None);
        let cli = resources.join("omniget-cli");
        std::fs::write(&cli, b"cli")?;
        assert_eq!(cli_next_to(&app), Some(cli.canonicalize()?));
        let sidecar = macos.join("omniget-cli");
        std::fs::write(&sidecar, b"sidecar")?;
        assert_eq!(cli_next_to(&app), Some(sidecar.canonicalize()?));
        Ok(())
    }

    #[test]
    fn installing_twice_is_idempotent_and_only_removes_the_alias() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("omniget-bin");
        let dst = dir.path().join("bin").join("omniget");
        std::fs::write(&src, b"#!/bin/sh\n").unwrap();

        install_link(&src, &dst).unwrap();
        assert!(status_for(Some(&dst), Some(&src)).installed);

        install_link(&src, &dst).unwrap();
        assert!(dst.exists());
        uninstall_link(&src, &dst).unwrap();
        assert!(!dst.exists());
        assert!(src.is_file());
    }

    #[test]
    fn foreign_files_and_directories_are_never_installed_or_removed() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("omniget-cli");
        let dst = dir.path().join("omniget");
        std::fs::write(&src, b"cli").unwrap();
        std::fs::write(&dst, b"mine").unwrap();
        for path in [dst.as_path(), dir.path()] {
            assert!(!status_for(Some(path), Some(&src)).installed);
            assert!(install_link(&src, path).is_err());
            assert!(uninstall_link(&src, path).is_err());
        }
        assert_eq!(std::fs::read(dst).unwrap(), b"mine");
    }

    #[cfg(unix)]
    #[test]
    fn broken_links_and_legacy_links_to_the_gui_are_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("omniget-cli");
        let gui = dir.path().join("desktop");
        let dst = dir.path().join("omniget");
        std::fs::write(&src, b"cli").unwrap();
        std::os::unix::fs::symlink(&gui, &dst).unwrap();
        for _ in 0..2 {
            assert!(!status_for(Some(&dst), Some(&src)).installed);
            assert!(install_link(&src, &dst).is_err());
            assert!(uninstall_link(&src, &dst).is_err());
            assert_eq!(std::fs::read_link(&dst).unwrap(), gui);
            std::fs::write(&gui, b"gui").unwrap();
        }
    }

    #[test]
    fn uninstall_restores_a_replacement_without_deleting_it() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("omniget");
        std::fs::write(&dst, b"cli").unwrap();
        let result = remove_checked(&dst, |path| {
            if path == dst {
                std::fs::write(path, b"new").unwrap();
                return true;
            }
            false
        });
        assert!(result.is_err());
        assert_eq!(std::fs::read(dst).unwrap(), b"new");
    }

    #[test]
    fn a_second_race_preserves_both_replacements() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("omniget");
        fs::write(&dst, b"first").unwrap();
        let result = remove_checked(&dst, |path| {
            if path == dst {
                return true;
            }
            fs::write(&dst, b"second").unwrap();
            false
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&dst).unwrap(), b"second");
        let saved = fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .find(|p| p.is_dir())
            .unwrap()
            .join("held");
        assert_eq!(fs::read(saved).unwrap(), b"first");
    }

    #[test]
    fn a_receipt_collision_rolls_back_only_the_new_copy() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("omniget-cli.exe");
        let dst = dir.path().join("omniget.exe");
        let receipt = dst.with_extension("exe.omniget");
        fs::write(&src, b"cli").unwrap();
        fs::write(&receipt, b"unrelated").unwrap();
        assert!(copy_cli(&src, &dst).is_err());
        assert!(!dst.exists());
        assert_eq!(fs::read(receipt).unwrap(), b"unrelated");
    }

    #[test]
    fn a_windows_copy_requires_an_intact_receipt_and_never_clobbers() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("omniget-cli.exe");
        let dst = dir.path().join("omniget.exe");
        std::fs::write(&src, b"cli").unwrap();
        std::fs::write(&dst, b"mine").unwrap();
        assert!(copy_cli(&src, &dst).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"mine");
        assert!(!owns_copy(&dst, &dst));
        std::fs::remove_file(&dst).unwrap();
        copy_cli(&src, &dst).unwrap();
        assert!(owns_copy(&dst, &dst));
        std::fs::write(&dst, b"new").unwrap();
        assert!(!owns_copy(&dst, &dst));
        assert!(copy_cli(&src, &dst).is_err());
        assert_eq!(std::fs::read(&dst).unwrap(), b"new");
    }
}
