use std::fs::{File, OpenOptions};
use std::io::Read;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use omniget_core::core::global_dl::market::{get_capped, verify_signature, UPDATER_PUBKEY};
use omniget_core::core::process::run_as_administrator;
use windows_sys::Win32::Foundation::ERROR_CANCELLED;
use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;

use super::PROGRAM;
use crate::error::{LinkError, Result};
use crate::says;

const RELEASES: &str = "https://github.com/tonhowtf/omniget/releases/download";
const LARGEST: usize = 64 << 20;
const SIGNATURE: usize = 8 << 10;

pub(super) struct Program {
    path: PathBuf,
    // WHY: nobody can change the file between the check and its start while this keeps it open.
    _checked: Option<File>,
}

impl Program {
    pub(super) fn installed(folder: &Path) -> Self {
        Self {
            path: folder.join(PROGRAM),
            _checked: None,
        }
    }

    pub(super) async fn find(home: &Path, version: &str) -> Result<Self> {
        let beside = std::env::current_exe()?.with_file_name(PROGRAM);
        if beside.is_file() {
            if cfg!(debug_assertions) {
                return Ok(Self {
                    path: beside,
                    _checked: None,
                });
            }
            let signed = tokio::task::spawn_blocking(move || {
                let signature = std::fs::read(beside.with_extension("exe.sig"))?;
                hold(beside, &signature, None)
            });
            match signed.await.map_err(|e| LinkError::Io(e.to_string()))? {
                Ok(program) => return Ok(program),
                Err(e) => tracing::warn!("[full control] the program beside the app: {e}"),
            }
        }
        let url = format!("{RELEASES}/v{version}/omniget-fullcontrol_{version}_x64.exe");
        let bytes = fetch(&url, LARGEST).await?;
        let signature = fetch(&format!("{url}.sig"), SIGNATURE).await?;
        let path = home.join(PROGRAM);
        tokio::task::spawn_blocking(move || keep(path, &bytes, &signature))
            .await
            .map_err(|e| LinkError::Io(e.to_string()))?
    }

    pub(super) async fn run(self, args: String) -> Result<i32> {
        let done = tokio::task::spawn_blocking(move || run_as_administrator(&self.path, &args));
        match done.await.map_err(|e| LinkError::Io(e.to_string()))? {
            Err(e) if e.raw_os_error() == Some(ERROR_CANCELLED as i32) => {
                Err(LinkError::NotAllowed(says::NOT_CHANGED.into()))
            }
            done => Ok(done?),
        }
    }
}

async fn fetch(url: &str, largest: usize) -> Result<Vec<u8>> {
    get_capped(url, largest, |_, _| {}).await.map_err(|e| {
        tracing::warn!("[full control] {e}");
        LinkError::Unreachable(says::NO_PROGRAM.into())
    })
}

fn changed() -> LinkError {
    LinkError::Invalid("the downloaded program is not the published one".into())
}

fn verify(bytes: &[u8], signature: &[u8]) -> Result<()> {
    let signature = std::str::from_utf8(signature).map_err(|_| changed())?;
    verify_signature(bytes, signature, UPDATER_PUBKEY).map_err(|_| changed())
}

fn keep(path: PathBuf, bytes: &[u8], signature: &[u8]) -> Result<Program> {
    verify(bytes, signature)?;
    std::fs::write(&path, bytes)?;
    hold(path, signature, Some(bytes))
}

fn hold(path: PathBuf, signature: &[u8], expected: Option<&[u8]>) -> Result<Program> {
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)?;
    let mut kept = Vec::new();
    file.by_ref()
        .take(LARGEST as u64 + 1)
        .read_to_end(&mut kept)?;
    match expected {
        Some(bytes) if kept == bytes => {}
        Some(_) => return Err(changed()),
        None => verify(&kept, signature)?,
    }
    Ok(Program {
        path,
        _checked: Some(file),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_without_our_signature_is_not_held() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PROGRAM);
        std::fs::write(&path, b"MZ planted").unwrap();
        assert!(hold(path, b"not a signature", None).is_err());
    }
}
