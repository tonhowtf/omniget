#[cfg(target_os = "macos")]
mod macho;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};
#[cfg(target_os = "macos")]
use std::{
    collections::{BTreeSet, VecDeque},
    sync::Arc,
    time::Duration,
};
fn error(code: &str) -> String {
    code.to_owned()
}
#[cfg(target_os = "macos")]
fn system(path: &Path) -> bool {
    path.starts_with("/System")
        || path.starts_with("/usr/lib")
        || path.starts_with("/Library/Apple/System/Library")
}
#[cfg(target_os = "macos")]
fn is_macho(path: &Path) -> Result<bool, String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|_| error("ENGINE_FILE_UNAVAILABLE"))?;
    if !file
        .metadata()
        .map_err(|_| error("ENGINE_FILE_UNAVAILABLE"))?
        .is_file()
    {
        return Err(error("ENGINE_FILE_INVALID"));
    }
    let mut magic = [0; 4];
    if file.read_exact(&mut magic).is_err() {
        return Ok(false);
    }
    Ok(matches!(
        magic,
        [0xfe, 0xed, 0xfa, 0xce]
            | [0xce, 0xfa, 0xed, 0xfe]
            | [0xfe, 0xed, 0xfa, 0xcf]
            | [0xcf, 0xfa, 0xed, 0xfe]
            | [0xca, 0xfe, 0xba, 0xbe]
            | [0xbe, 0xba, 0xfe, 0xca]
            | [0xca, 0xfe, 0xba, 0xbf]
            | [0xbf, 0xba, 0xfe, 0xca]
    ))
}
#[cfg(target_os = "macos")]
async fn metadata(
    path: &Path,
    required: Option<object::macho::CpuType>,
) -> Result<macho::Metadata, String> {
    let path = path.to_owned();
    let read = crate::core::blocking::spawn_blocking(move || macho::metadata(&path, required));
    tokio::time::timeout(Duration::from_secs(5), read)
        .await
        .map_err(|_| error("ENGINE_METADATA_TIMEOUT"))?
        .map_err(|_| error("ENGINE_METADATA_FAILED"))?
}
#[cfg(target_os = "macos")]
fn expand(raw: &str, owner: &Path, executable: &Path) -> Option<PathBuf> {
    // bare "@loader_path" (no slash) is a valid rpath, used by Homebrew's abseil since 27/11/2026
    if raw == "@loader_path" {
        return Some(owner.parent()?.to_path_buf());
    }
    if raw == "@executable_path" {
        return Some(executable.parent()?.to_path_buf());
    }
    if let Some(tail) = raw.strip_prefix("@loader_path/") {
        Some(owner.parent()?.join(tail))
    } else if let Some(tail) = raw.strip_prefix("@executable_path/") {
        Some(executable.parent()?.join(tail))
    } else if Path::new(raw).is_absolute() {
        Some(raw.into())
    } else {
        None
    }
}
#[cfg(unix)]
fn fingerprint(path: &Path) -> Option<(u64, u64, u64, i64, i64, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some((
        m.dev(),
        m.ino(),
        m.size(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    ))
}
#[cfg(not(unix))]
fn fingerprint(path: &Path) -> Option<(u64, u64, u64, i64, i64, i64, i64)> {
    let m = std::fs::metadata(path).ok()?;
    Some((0, 0, m.len(), 0, 0, 0, 0))
}
type Fingerprints = Vec<(PathBuf, (u64, u64, u64, i64, i64, i64, i64))>;
type Cache = BTreeMap<Vec<PathBuf>, (Vec<PathBuf>, Fingerprints)>;
static CACHE: std::sync::Mutex<Option<Cache>> = std::sync::Mutex::new(None);
fn fingerprints(paths: impl IntoIterator<Item = PathBuf>) -> Option<Fingerprints> {
    paths
        .into_iter()
        .map(|p| fingerprint(&p).map(|f| (p, f)))
        .collect()
}
fn cached(key: &[PathBuf]) -> Option<Vec<PathBuf>> {
    let guard = CACHE.lock().ok()?;
    let (files, prints) = guard.as_ref()?.get(key)?;
    let current = fingerprints(prints.iter().map(|(p, _)| p.clone()))?;
    (current == *prints).then(|| files.clone())
}
pub async fn dependency_files(binaries: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let key = binaries.to_vec();
    if let Some(hit) = cached(&key) {
        return Ok(hit);
    }
    let files = dependency_files_uncached(binaries).await?;
    let watched = binaries.iter().cloned().chain(files.iter().cloned());
    if let Some(prints) = fingerprints(watched) {
        if let Ok(mut guard) = CACHE.lock() {
            let map = guard.get_or_insert_with(BTreeMap::new);
            if map.len() >= 16 {
                map.clear();
            }
            map.insert(key, (files.clone(), prints));
        }
    }
    Ok(files)
}
async fn dependency_files_uncached(binaries: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = binaries;
        Err(error("ENGINE_SANDBOX_UNAVAILABLE"))
    }
    #[cfg(target_os = "macos")]
    tokio::time::timeout(Duration::from_secs(45), async {
        if binaries.len() > 8 {
            return Err(error("ENGINE_DEPENDENCY_LIMIT"));
        }
        let mut all = BTreeSet::new();
        let mut cache = BTreeMap::new();
        for binary in binaries {
            let binary = binary
                .canonicalize()
                .map_err(|_| error("ENGINE_FILE_UNAVAILABLE"))?;
            let mut queue = VecDeque::from([(binary.clone(), Arc::<[PathBuf]>::default())]);
            let mut cpu: Option<object::macho::CpuType> = None;
            let mut visited = BTreeSet::new();
            while let Some((path, inherited)) = queue.pop_front() {
                if system(&path) {
                    continue;
                }
                all.insert(path.clone());
                for ancestor in path.ancestors().skip(1) {
                    if let (Ok(base), Ok(tail)) =
                        (ancestor.canonicalize(), path.strip_prefix(ancestor))
                    {
                        let intermediate = base.join(tail);
                        if intermediate.is_file() {
                            all.insert(intermediate);
                        }
                    }
                }
                if all.len() > 256 {
                    return Err(error("ENGINE_DEPENDENCY_LIMIT"));
                }
                let path = path
                    .canonicalize()
                    .map_err(|_| error("ENGINE_FILE_UNAVAILABLE"))?;
                if !visited.insert(path.clone()) {
                    continue;
                }
                all.insert(path.clone());
                if all.len() > 256 {
                    return Err(error("ENGINE_DEPENDENCY_LIMIT"));
                }
                if !is_macho(&path)? {
                    continue;
                }
                let list = match cache.entry((path.clone(), cpu.map(|c| c.0))) {
                    std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::btree_map::Entry::Vacant(entry) => {
                        entry.insert(metadata(&path, cpu).await?)
                    }
                };
                cpu = Some(list.cpu);
                let mut search: Vec<_> = list
                    .rpaths
                    .iter()
                    .filter_map(|raw| expand(raw, &path, &binary))
                    .collect();
                search.extend_from_slice(&inherited);
                let search: Arc<[PathBuf]> = search.into();
                for raw in &list.dylibs {
                    let candidate = if let Some(tail) = raw.strip_prefix("@rpath/") {
                        search
                            .iter()
                            .map(|p| p.join(tail))
                            .find(|p| p.is_file())
                            .ok_or_else(|| error("ENGINE_RPATH_UNRESOLVED"))?
                    } else {
                        expand(raw, &path, &binary)
                            .ok_or_else(|| error("ENGINE_DEPENDENCY_INVALID"))?
                    };
                    if !system(&candidate) {
                        queue.push_back((candidate, Arc::clone(&search)))
                    }
                }
            }
        }
        Ok(all.into_iter().collect())
    })
    .await
    .map_err(|_| error("ENGINE_DEPENDENCY_TIMEOUT"))?
}
pub fn isolated_command(
    binary: &Path,
    read_files: &[PathBuf],
) -> Result<tokio::process::Command, String> {
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (binary, read_files);
        Err(error("ENGINE_SANDBOX_UNAVAILABLE"))
    }
    #[cfg(target_os = "macos")]
    {
        let binary = binary
            .canonicalize()
            .map_err(|_| error("ENGINE_FILE_UNAVAILABLE"))?;
        let mut profile=String::from("(version 1)(allow default)(deny network*)(deny file-read*)(deny file-write*)(deny mach-lookup)(deny mach-register)(deny appleevent-send)(allow file-read* (literal \"/\"))(allow file-read* (literal \"/private/var/select/sh\"))");
        for root in [
            "/System",
            "/usr",
            "/bin",
            "/sbin",
            "/Library",
            "/private/var/db/dyld",
        ] {
            if Path::new(root).exists() {
                profile.push_str(&format!(
                    "(allow file-read* (subpath {}))",
                    serde_json::to_string(root).unwrap()
                ));
            }
        }
        for file in std::iter::once(&binary).chain(read_files) {
            for ancestor in file.ancestors() {
                let raw = ancestor
                    .to_str()
                    .ok_or_else(|| error("ENGINE_FILE_INVALID"))?;
                profile.push_str(&format!(
                    "(allow file-read-metadata (literal {}))",
                    serde_json::to_string(raw).map_err(|_| error("ENGINE_FILE_INVALID"))?
                ));
            }
            let file = file
                .canonicalize()
                .map_err(|_| error("ENGINE_FILE_UNAVAILABLE"))?;
            if !file.is_file() {
                return Err(error("ENGINE_GRANT_MUST_BE_FILE"));
            }
            let file = file.to_str().ok_or_else(|| error("ENGINE_FILE_INVALID"))?;
            profile.push_str(&format!(
                "(allow file-read* (literal {}))",
                serde_json::to_string(file).map_err(|_| error("ENGINE_FILE_INVALID"))?
            ));
        }
        for device in ["/dev/null", "/dev/random", "/dev/urandom"] {
            profile.push_str(&format!(
                "(allow file-read* (literal {}))",
                serde_json::to_string(device).unwrap()
            ));
        }
        profile.push_str("(allow file-write* (literal \"/dev/null\"))");
        let mut command = tokio::process::Command::new("/usr/bin/sandbox-exec");
        command
            .arg("-p")
            .arg(profile)
            .arg(binary)
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .current_dir("/")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .process_group(0);
        let max = unsafe { libc::getdtablesize() };
        if max < 3 {
            return Err(error("ENGINE_DESCRIPTOR_LIMIT"));
        }
        unsafe {
            command.pre_exec(move || {
                for fd in 3..max {
                    let flags = libc::fcntl(fd, libc::F_GETFD);
                    if flags >= 0 && libc::fcntl(fd, libc::F_SETFD, flags | libc::FD_CLOEXEC) < 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
        Ok(command)
    }
}
