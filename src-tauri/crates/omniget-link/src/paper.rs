use std::path::Path;

use crate::error::{LinkError, Result};

const PRINTABLE: &[&str] = &[
    "bmp", "csv", "doc", "docx", "gif", "heic", "jfif", "jpeg", "jpg", "log", "md", "odp", "ods",
    "odt", "oxps", "pdf", "png", "ppt", "pptx", "rtf", "tif", "tiff", "txt", "webp", "xls", "xlsx",
    "xps",
];

pub fn accepts(name: &str) -> Result<()> {
    let kind = Path::new(name).extension().and_then(|e| e.to_str());
    if kind.is_some_and(|k| PRINTABLE.contains(&k.to_lowercase().as_str())) {
        return Ok(());
    }
    Err(LinkError::Unsupported(crate::says::NOBODY_PRINTS.into()))
}

pub fn print(file: &Path) -> Result<()> {
    accepts(&file.to_string_lossy())?;
    send(file)
}

#[cfg(windows)]
fn send(file: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::Foundation::ERROR_NO_ASSOCIATION;
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    let verb: Vec<u16> = "print\0".encode_utf16().collect();
    let file: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut request = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: both strings end in zero and outlive the call, the other pointers may be null, and
    // COM is only closed when this call opened it on this thread.
    let done = unsafe {
        let opened = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let done = if ShellExecuteExW(&mut request) == 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(())
        };
        if opened.is_ok() {
            CoUninitialize();
        }
        done
    };
    done.map_err(|e| {
        tracing::info!("[link] print: {e}");
        let nobody = e.raw_os_error() == Some(ERROR_NO_ASSOCIATION as i32);
        let said = if nobody {
            crate::says::NOBODY_PRINTS
        } else {
            crate::says::NOT_PRINTED
        };
        LinkError::Unsupported(said.into())
    })
}

#[cfg(not(windows))]
fn send(file: &Path) -> Result<()> {
    let done = omniget_core::core::process::std_command("lp")
        .arg("--")
        .arg(file)
        .output()?;
    if done.status.success() {
        return Ok(());
    }
    tracing::info!(
        "[link] lp: {}",
        String::from_utf8_lossy(&done.stderr).trim()
    );
    Err(LinkError::Unsupported(crate::says::NOT_PRINTED.into()))
}

#[cfg(test)]
mod tests {
    use super::accepts;

    #[test]
    fn only_papers_and_pictures_are_printed() {
        for name in ["Invoice.PDF", "photo.jpeg", "notes.txt", "a.b.docx"] {
            accepts(name).unwrap();
        }
        for name in [
            "setup.exe",
            "Invoice.pdf.lnk",
            "page.hta",
            "run.bat",
            "macro.docm",
            "README",
            "",
        ] {
            assert!(accepts(name).is_err(), "{name}");
        }
    }
}
