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
                hold(beside, &signature, None, UPDATER_PUBKEY)
            });
            match signed.await.map_err(|e| LinkError::Io(e.to_string()))? {
                Ok(program) => return Ok(program),
                Err(e) => tracing::warn!("[full control] the program beside the app: {e}"),
            }
        }
        Self::download(RELEASES, home, version, UPDATER_PUBKEY).await
    }

    async fn download(
        releases: &str,
        home: &Path,
        version: &str,
        key: &'static str,
    ) -> Result<Self> {
        let url = format!("{releases}/v{version}/omniget-fullcontrol_{version}_x64.exe");
        let bytes = fetch(&url, LARGEST).await?;
        let signature = fetch(&format!("{url}.sig"), SIGNATURE).await?;
        let path = home.join(PROGRAM);
        tokio::task::spawn_blocking(move || keep(path, &bytes, &signature, key))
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

fn verify(bytes: &[u8], signature: &[u8], key: &str) -> Result<()> {
    let signature = std::str::from_utf8(signature).map_err(|_| changed())?;
    verify_signature(bytes, signature, key).map_err(|_| changed())
}

fn keep(path: PathBuf, bytes: &[u8], signature: &[u8], key: &str) -> Result<Program> {
    verify(bytes, signature, key)?;
    std::fs::write(&path, bytes)?;
    hold(path, signature, Some(bytes), key)
}

fn hold(path: PathBuf, signature: &[u8], expected: Option<&[u8]>, key: &str) -> Result<Program> {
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
        None => verify(&kept, signature, key)?,
    }
    Ok(Program {
        path,
        _checked: Some(file),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // WHY: a throwaway key made for this test; its private half was not kept.
    const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IEY1Qjc2REVBRjdCQUY1RTcKUldUbjlicjM2bTIzOWVEQk0xRWVCUGdGNE5mRW5MUHhMWjlyUWMwRG1FQ2xoS3N4Y081OW5QdkYK";
    const TEST_SIGNATURE: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHRhdXJpIHNlY3JldCBrZXkKUlVUbjlicjM2bTIzOWVFM2pNVXcyN0RRS3kzSUtDbXJxR1BIdGFBY0VDVDRhL3pMTlFTRVoxNU5YbERjTFkrYWdxRmlidE04QXBZa1Z1YktSRnpWbVRUNk83M29LK1hudEFVPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxNzk4NzU0NjA5CWZpbGU6cHJvZy5leGUKZWE4T3Y2SlliMWZYMUYwZ3lQZWxsMDZManFLTldQSkt2YmdYZEJZOEV4bzRVT0hXeU1mcGpSUVUvVGVEQWNoWnY5WEY0ajBsZ2pTLzZXZk9MdG1GQ2c9PQo=";
    const TEST_PROGRAM: &[u8] = b"MZ this is only a test program\n";

    async fn release_site(program: Vec<u8>) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    match socket.read_u8().await {
                        Ok(byte) => request.push(byte),
                        Err(_) => break,
                    }
                }
                let request = String::from_utf8_lossy(&request).into_owned();
                let path = request.split_whitespace().nth(1).unwrap_or_default();
                let (status, body) = match path {
                    "/v9.9.9/omniget-fullcontrol_9.9.9_x64.exe" => ("200 OK", program.clone()),
                    "/v9.9.9/omniget-fullcontrol_9.9.9_x64.exe.sig" => {
                        ("200 OK", TEST_SIGNATURE.as_bytes().to_vec())
                    }
                    _ => ("404 Not Found", Vec::new()),
                };
                let head = format!(
                    "HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
            }
        });
        format!("http://{address}")
    }

    #[tokio::test]
    async fn the_published_program_is_downloaded_and_checked() {
        let dir = tempfile::tempdir().unwrap();
        let site = release_site(TEST_PROGRAM.to_vec()).await;
        let program = Program::download(&site, dir.path(), "9.9.9", TEST_KEY)
            .await
            .unwrap();
        assert_eq!(std::fs::read(&program.path).unwrap(), TEST_PROGRAM);
        assert!(std::fs::write(&program.path, b"MZ other").is_err());
    }

    #[tokio::test]
    async fn one_changed_byte_or_another_key_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let mut changed = TEST_PROGRAM.to_vec();
        changed[5] ^= 1;
        let site = release_site(changed).await;
        let got = Program::download(&site, dir.path(), "9.9.9", TEST_KEY).await;
        assert!(got.is_err());
        assert!(!dir.path().join(PROGRAM).exists());

        let site = release_site(TEST_PROGRAM.to_vec()).await;
        let got = Program::download(&site, dir.path(), "9.9.9", UPDATER_PUBKEY).await;
        assert!(got.is_err());
        assert!(!dir.path().join(PROGRAM).exists());
    }

    #[tokio::test]
    async fn a_version_without_the_program_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let site = release_site(TEST_PROGRAM.to_vec()).await;
        let got = Program::download(&site, dir.path(), "1.0.0", TEST_KEY).await;
        assert!(matches!(got, Err(LinkError::Unreachable(_))));
    }

    #[test]
    fn a_program_without_our_signature_is_not_held() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(PROGRAM);
        std::fs::write(&path, b"MZ planted").unwrap();
        assert!(hold(path, b"not a signature", None, UPDATER_PUBKEY).is_err());
    }

    #[test]
    fn a_held_program_cannot_be_swapped_before_it_starts() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let path = home.join(PROGRAM);
        std::fs::write(&path, b"MZ ours").unwrap();
        let other = home.join("other.exe");
        std::fs::write(&other, b"MZ theirs").unwrap();
        let held = hold(path.clone(), b"", Some(b"MZ ours"), UPDATER_PUBKEY).unwrap();
        assert!(std::fs::write(&path, b"MZ theirs").is_err());
        assert!(std::fs::remove_file(&path).is_err());
        assert!(std::fs::rename(&path, home.join("away.exe")).is_err());
        assert!(std::fs::rename(&other, &path).is_err());
        assert!(std::fs::rename(&home, dir.path().join("moved")).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ ours");
        drop(held);
        std::fs::rename(&other, &path).unwrap();
    }
}
