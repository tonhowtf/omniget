use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use futures::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

const PLUGIN_BIN_NAME: &str = if cfg!(windows) {
    "omniget-formats.exe"
} else {
    "omniget-formats"
};
const PLUGIN_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RareFormat {
    Cad,
    Psd,
    Jxl,
    Raw,
    PdfEditor,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BuiltinFormatCapabilities {
    pub cad: bool,
    pub psd: bool,
    pub jxl: bool,
    pub raw: bool,
    pub heic: bool,
    pub plugin_installed: bool,
    pub plugin_path: Option<String>,
}

pub fn plugin_path() -> Option<PathBuf> {
    crate::core::paths::app_data_dir().map(|dir| dir.join("bin").join(PLUGIN_BIN_NAME))
}

pub fn is_installed() -> bool {
    plugin_path().is_some_and(|p| p.is_file())
}

pub fn builtin_capabilities() -> BuiltinFormatCapabilities {
    let path = plugin_path();
    let installed = path.as_ref().is_some_and(|p| p.is_file());
    BuiltinFormatCapabilities {
        cad: cfg!(feature = "format-cad"),
        psd: cfg!(feature = "format-psd"),
        jxl: cfg!(feature = "format-jxl"),
        raw: cfg!(feature = "format-raw"),
        heic: cfg!(feature = "heic"),
        plugin_installed: installed,
        plugin_path: path.map(|p| p.to_string_lossy().to_string()),
    }
}

pub async fn install_from_url(url: &str, expected_sha256: &str) -> Result<PathBuf> {
    let expected = expected_sha256.trim().to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("invalid expected SHA-256 digest");
    }
    let dest = plugin_path().ok_or_else(|| anyhow!("app data directory unavailable"))?;
    if let Some(parent) = dest.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let tmp = dest.with_extension("new");

    let client = crate::core::http_client::apply_global_proxy(
        reqwest::Client::builder().connect_timeout(Duration::from_secs(15)),
    )
    .build()?;
    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("failed to download format helper from {url}"))?
        .error_for_status()?;

    let mut file = tokio::fs::File::create(&tmp).await?;
    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk?;
        hasher.update(&bytes);
        file.write_all(&bytes).await?;
    }
    file.flush().await?;
    drop(file);

    let actual = hex::encode(hasher.finalize());
    if actual != expected {
        let _ = tokio::fs::remove_file(&tmp).await;
        bail!("format helper SHA-256 mismatch: expected {expected}, got {actual}");
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))?;
    }

    tokio::fs::rename(&tmp, &dest).await?;
    Ok(dest)
}

pub fn convert_via_plugin(input: &Path, from: &str, output: &Path, to: &str) -> Result<(), String> {
    let bin = plugin_path()
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            format!(
                "Support for .{from} is provided by the on-demand format helper ({PLUGIN_BIN_NAME}), which is not installed yet."
            )
        })?;

    let mut cmd = std::process::Command::new(&bin);
    cmd.args(["convert", "--input"])
        .arg(input)
        .args(["--from", from, "--output"])
        .arg(output)
        .args(["--to", to])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to launch {PLUGIN_BIN_NAME}: {e}"))?;

    let deadline = std::time::Instant::now() + PLUGIN_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    return Ok(());
                }
                let mut err = String::new();
                if let Some(mut stderr) = child.stderr.take() {
                    use std::io::Read;
                    let _ = stderr.read_to_string(&mut err);
                }
                let msg = err.trim();
                return Err(if msg.is_empty() {
                    format!("{PLUGIN_BIN_NAME} failed with status {status}")
                } else {
                    msg.to_string()
                });
            }
            Ok(None) => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("{PLUGIN_BIN_NAME} timed out after 120s"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(format!("failed waiting on {PLUGIN_BIN_NAME}: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_builtin_format_capabilities() {
        let caps = builtin_capabilities();
        assert_eq!(caps.cad, cfg!(feature = "format-cad"));
        assert_eq!(caps.psd, cfg!(feature = "format-psd"));
        assert_eq!(caps.jxl, cfg!(feature = "format-jxl"));
        assert_eq!(caps.raw, cfg!(feature = "format-raw"));
    }

    #[tokio::test]
    async fn install_rejects_invalid_sha256_before_network() {
        let err = install_from_url("https://example.invalid/helper", "not-a-sha")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("invalid expected SHA-256"));
    }
}
