use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::{PoisonError, RwLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Id {
    volume: u64,
    file: u64,
}

#[derive(Debug, Clone)]
struct Own {
    name: OsString,
    id: Id,
    above: Vec<Id>,
}

static OWN: RwLock<Vec<Own>> = RwLock::new(Vec::new());

#[cfg(unix)]
fn id_of(path: &Path) -> io::Result<Id> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path)?;
    Ok(Id {
        volume: meta.dev(),
        file: meta.ino(),
    })
}

#[cfg(windows)]
fn id_of(path: &Path) -> io::Result<Id> {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
    };
    let opened = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle stays open during the call and info is a valid place to write to.
    if unsafe { GetFileInformationByHandle(opened.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Id {
        volume: info.dwVolumeSerialNumber.into(),
        file: u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow),
    })
}

fn own() -> Vec<Own> {
    OWN.read().unwrap_or_else(PoisonError::into_inner).clone()
}

pub fn keep(folder: &Path) -> io::Result<()> {
    let real = std::fs::canonicalize(folder)?;
    let new = Own {
        name: real.file_name().unwrap_or_default().to_os_string(),
        id: id_of(&real)?,
        above: real
            .ancestors()
            .skip(1)
            .filter_map(|p| id_of(p).ok())
            .collect(),
    };
    let mut own = OWN.write().unwrap_or_else(PoisonError::into_inner);
    own.retain(|o| o.id != new.id);
    own.push(new);
    Ok(())
}

pub fn inside(path: &Path) -> bool {
    let own = own();
    if own.is_empty() {
        return false;
    }
    path.ancestors()
        .find_map(|p| std::fs::canonicalize(p).ok())
        .is_some_and(|real| {
            real.ancestors()
                .filter_map(|p| id_of(p).ok())
                .any(|id| own.iter().any(|o| o.id == id))
        })
}

pub fn around(path: &Path) -> bool {
    let own = own();
    !own.is_empty()
        && id_of(path).is_ok_and(|id| own.iter().any(|o| o.id == id || o.above.contains(&id)))
}

pub fn is_one(folder: &Path) -> bool {
    let Some(name) = folder.file_name() else {
        return false;
    };
    let own = own();
    own.iter().any(|o| o.name.eq_ignore_ascii_case(name))
        && id_of(folder).is_ok_and(|id| own.iter().any(|o| o.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_road_to_the_folder_is_recognized() {
        let mut dir = tempfile::tempdir().unwrap();
        // WHY: Linux gives the inode of a removed folder to the next one, which would then count as the protected folder.
        dir.disable_cleanup(true);
        let home = dir.path().join("Support");
        let data = home.join("omniget");
        std::fs::create_dir_all(data.join("remote")).unwrap();
        std::fs::write(data.join("remote/tls.json"), "key").unwrap();
        std::fs::create_dir_all(dir.path().join("Documents")).unwrap();
        assert!(!inside(&data.join("remote/tls.json")));
        keep(&data).unwrap();
        keep(&data).unwrap();

        for road in [
            "Support/omniget",
            "Support/omniget/remote/tls.json",
            "Support/omniget/not/here/yet.txt",
            "Documents/../Support/omniget/remote",
        ] {
            assert!(inside(&dir.path().join(road)), "{road}");
        }
        for other in ["Support", "Documents", "Support/other/omniget", "nothing"] {
            assert!(!inside(&dir.path().join(other)), "{other}");
        }
        assert!(is_one(&data) && !is_one(&home) && !is_one(&data.join("remote")));
        assert!(around(&data) && around(&home) && around(dir.path()));
        assert!(!around(&dir.path().join("Documents")) && !around(&data.join("remote")));

        let shouted = home.join("OMNIGET");
        assert_eq!(inside(&shouted.join("remote")), shouted.exists());

        #[cfg(unix)]
        {
            let link = dir.path().join("Documents/innocent");
            std::os::unix::fs::symlink(data.join("remote"), &link).unwrap();
            assert!(inside(&link) && inside(&link.join("tls.json")));
            let key = dir.path().join("Documents/notes.txt");
            std::os::unix::fs::symlink(data.join("remote/tls.json"), &key).unwrap();
            assert!(inside(&key));
        }

        let moved = dir.path().join("Moved");
        std::fs::rename(&home, &moved).unwrap();
        assert!(inside(&moved.join("omniget/remote/tls.json")));
        assert!(around(&moved) && is_one(&moved.join("omniget")));
    }
}
