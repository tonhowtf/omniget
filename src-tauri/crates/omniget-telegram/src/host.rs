use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

pub trait TelegramHost: Send + Sync + 'static {
    fn emit(&self, event: &str, payload: serde_json::Value);
    fn data_dir(&self) -> PathBuf;
    fn settings(&self) -> serde_json::Value;
    fn save_settings(&self, settings: serde_json::Value);
    fn default_output_dir(&self) -> PathBuf;
}

static HOST: OnceLock<Arc<dyn TelegramHost>> = OnceLock::new();

pub fn install(host: Arc<dyn TelegramHost>) {
    let _ = HOST.set(host);
}

pub fn get() -> Option<Arc<dyn TelegramHost>> {
    HOST.get().cloned()
}

fn app_dir() -> Option<PathBuf> {
    omniget_core::core::paths::app_data_dir().map(|d| d.join("telegram"))
}

fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if !std::fs::symlink_metadata(dir)?.is_dir() {
        return Err(std::io::Error::other("Invalid Telegram directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn session_dir_in(dir: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    let dir = dir.filter(|path| path.is_absolute()).ok_or_else(|| {
        anyhow::anyhow!("app data directory not found; cannot store the Telegram session")
    })?;
    create_private_dir(&dir)?;
    Ok(dir)
}

pub fn session_dir() -> anyhow::Result<PathBuf> {
    // The desktop and CLI cache directories can fall back to temporary storage.
    session_dir_in(app_dir())
}

pub fn data_dir() -> PathBuf {
    let dir = get()
        .map(|h| h.data_dir())
        .or_else(app_dir)
        .unwrap_or_else(|| std::env::temp_dir().join("telegram"));
    let _ = create_private_dir(&dir);
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_dir_is_an_error_without_an_app_data_dir() {
        assert!(session_dir_in(None).is_err());
        assert!(session_dir_in(Some(PathBuf::from("telegram"))).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn session_dir_rejects_a_symlink_before_changing_permissions() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("other");
        let dir = tmp.path().join("telegram");
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).unwrap();
        symlink(&target, &dir).unwrap();
        assert!(session_dir_in(Some(dir)).is_err());
        let mode = std::fs::metadata(target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn session_dir_is_created_private_and_tightens_an_existing_one() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("telegram");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        let got = session_dir_in(Some(dir.clone())).unwrap();
        assert_eq!(got, dir);
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
    }
}
