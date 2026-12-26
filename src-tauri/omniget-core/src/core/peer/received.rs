use std::io;
use std::path::Path;

#[cfg(target_os = "macos")]
pub fn mark(file: &Path) -> io::Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let value = format!("0081;{now:08x};OmniGet;");
    let path = std::ffi::CString::new(file.as_os_str().as_bytes())?;
    // SAFETY: both strings end in NUL and value outlives the call, which reads value.len() bytes.
    let done = unsafe {
        libc::setxattr(
            path.as_ptr(),
            c"com.apple.quarantine".as_ptr(),
            value.as_ptr().cast(),
            value.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    if done == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
pub fn mark(file: &Path) -> io::Result<()> {
    // WHY: writing the stream of a missing file would create that file.
    std::fs::metadata(file)?;
    let mut stream = file.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn mark(file: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut now = std::fs::metadata(file)?.permissions();
    now.set_mode(now.mode() & !0o111);
    std::fs::set_permissions(file, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_is_told_that_the_file_came_from_elsewhere() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("tool.sh");
        std::fs::write(&file, "echo").unwrap();
        mark(&file).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"echo");
        #[cfg(target_os = "macos")]
        {
            let said = std::process::Command::new("/usr/bin/xattr")
                .args(["-p", "com.apple.quarantine"])
                .arg(&file)
                .output()
                .unwrap();
            assert!(String::from_utf8_lossy(&said.stdout).contains(";OmniGet;"));
        }
        assert!(mark(&dir.path().join("missing")).is_err());
    }
}
