use std::path::Path;

const MAX_CLIPBOARD_FILE_SIZE: u64 = 1_073_741_824;

pub async fn copy_file_to_clipboard(path: &Path) -> anyhow::Result<()> {
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_CLIPBOARD_FILE_SIZE {
        tracing::info!(
            "[clipboard] skipping copy: file too large ({} bytes)",
            metadata.len()
        );
        return Ok(());
    }

    copy_file(path).await
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
async fn copy_file(path: &Path) -> anyhow::Result<()> {
    let file = path.to_path_buf();
    with_clipboard(move |clipboard| {
        // WHY: on Windows arboard adds the file to what is already there, and the old text or image gets pasted.
        clipboard.clear()?;
        clipboard.set().file_list(&[file])
    })
    .await?;
    tracing::info!("[clipboard] copied file to clipboard");
    Ok(())
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn file_uri(path: &Path) -> anyhow::Result<String> {
    url::Url::from_file_path(path)
        .map(String::from)
        .map_err(|()| anyhow::anyhow!("not an absolute path"))
}

#[cfg(target_os = "linux")]
async fn copy_file(path: &Path) -> anyhow::Result<()> {
    let uri = file_uri(path)?;

    let uri_clone = uri.clone();
    let xclip_result = crate::core::blocking::spawn_blocking(move || {
        let mut child = match crate::core::process::std_command("xclip")
            .args(["-selection", "clipboard", "-target", "text/uri-list"])
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return Err(anyhow::anyhow!("xclip not found")),
        };
        if let Some(ref mut stdin) = child.stdin {
            use std::io::Write;
            let _ = stdin.write_all(uri_clone.as_bytes());
        }
        let output = child.wait_with_output()?;
        if output.status.success() {
            Ok(true)
        } else {
            Ok(false)
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("{}", e))?;

    if let Ok(true) = xclip_result {
        tracing::info!("[clipboard] copied file to clipboard (xclip)");
        return Ok(());
    }

    let uri_clone = uri.clone();
    let xsel_result = crate::core::blocking::spawn_blocking(move || {
        let mut child = match crate::core::process::std_command("xsel")
            .args(["--clipboard", "--input"])
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return Err(anyhow::anyhow!("xsel not found")),
        };
        if let Some(ref mut stdin) = child.stdin {
            use std::io::Write;
            let _ = stdin.write_all(uri_clone.as_bytes());
        }
        let output = child.wait_with_output()?;
        if output.status.success() {
            Ok(true)
        } else {
            Ok(false)
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("{}", e))?;

    if let Ok(true) = xsel_result {
        tracing::info!("[clipboard] copied file URI to clipboard (xsel)");
        return Ok(());
    }

    let uri_clone = uri.clone();
    let wl_result = crate::core::blocking::spawn_blocking(move || {
        let mut child = match crate::core::process::std_command("wl-copy")
            .args(["--type", "text/uri-list"])
            .stdin(std::process::Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(_) => return Err(anyhow::anyhow!("wl-copy not found")),
        };
        if let Some(ref mut stdin) = child.stdin {
            use std::io::Write;
            let _ = stdin.write_all(uri_clone.as_bytes());
        }
        let output = child.wait_with_output()?;
        if output.status.success() {
            Ok(true)
        } else {
            Ok(false)
        }
    })
    .await
    .map_err(|e| anyhow::anyhow!("{}", e))?;

    if let Ok(true) = wl_result {
        tracing::info!("[clipboard] copied file to clipboard (wl-copy)");
        return Ok(());
    }

    Err(anyhow::anyhow!(
        "No clipboard tool found (tried xclip, xsel, wl-copy)"
    ))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) async fn with_clipboard<T: Send + 'static>(
    work: impl FnOnce(&mut arboard::Clipboard) -> Result<T, arboard::Error> + Send + 'static,
) -> anyhow::Result<T> {
    crate::core::blocking::spawn_blocking(move || {
        let mut clipboard = arboard::Clipboard::new()?;
        work(&mut clipboard)
    })
    .await
    .map_err(|e| anyhow::anyhow!("spawn_blocking failed: {e}"))?
    .map_err(|e| anyhow::anyhow!("clipboard: {e}"))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_cannot_break_out_of_its_address() {
        let uri = file_uri(Path::new("/tmp/100% \"a\" & b\nfile:///etc/passwd.mp4")).unwrap();
        assert_eq!(uri.lines().count(), 1);
        assert_eq!(
            url::Url::parse(&uri).unwrap().to_file_path().unwrap(),
            Path::new("/tmp/100% \"a\" & b\nfile:///etc/passwd.mp4")
        );
        assert!(file_uri(Path::new("only-a-name.mp4")).is_err());
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    #[tokio::test]
    #[ignore = "replaces what is on the clipboard of this computer"]
    async fn a_copied_file_can_be_pasted() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("maçã & 100%.txt");
        std::fs::write(&file, "x").unwrap();
        with_clipboard(|c| c.set_text("copied before"))
            .await
            .unwrap();
        copy_file_to_clipboard(&file).await.unwrap();
        assert!(with_clipboard(|c| c.get_text()).await.is_err());
        let found = with_clipboard(|c| c.get().file_list()).await.unwrap();
        assert_eq!(found, [file]);
    }
}
