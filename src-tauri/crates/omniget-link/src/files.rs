use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use omniget_core::core::peer::{own_folder, received};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};

use crate::clips;
use crate::error::{LinkError, Result};
use crate::proto::BLOB;
use crate::says;
use crate::wire::{FrameReader, FrameWriter};

const CHUNK: usize = 512 * 1024;
const MAX_ENTRIES: usize = 20_000;
const MAX_TREE: u64 = 2_000_000;
const RESUME_FROM: u64 = 16 * 1024 * 1024;
const IDLE: Duration = Duration::from_secs(120);
const PART: &str = "omnipart";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Clash {
    #[default]
    KeepBoth,
    Replace,
    Skip,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "ask", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Ask {
    Places,
    List {
        path: String,
    },
    MakeDir {
        path: String,
    },
    Rename {
        path: String,
        to: String,
    },
    Trash {
        paths: Vec<String>,
    },
    Get {
        paths: Vec<String>,
    },
    GetClip,
    Put {
        #[serde(default)]
        into: Option<String>,
        #[serde(default)]
        clash: Clash,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Answer {
    pub fn from(result: Result<Value>) -> Self {
        match result {
            Ok(value) => Self {
                ok: Some(value),
                error: None,
            },
            Err(e) => Self {
                ok: None,
                error: Some(e.to_string()),
            },
        }
    }

    pub fn into_result(self) -> Result<Value> {
        match self.error {
            Some(text) => Err(LinkError::told(text)),
            None => Ok(self.ok.unwrap_or(Value::Null)),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "piece",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Piece {
    Total {
        files: u64,
        bytes: u64,
    },
    Dir {
        path: String,
    },
    File {
        path: String,
        size: u64,
        modified_ms: i64,
        #[serde(default)]
        executable: bool,
    },
    From {
        offset: u64,
    },
    Close {
        complete: bool,
    },
    Skipped {
        path: String,
        reason: String,
    },
    End,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub files: u64,
    pub files_done: u64,
    pub bytes: u64,
    pub bytes_done: u64,
    pub current: String,
    pub skipped: Vec<String>,
}

pub type Watcher<'a> = &'a (dyn Fn(&Progress) + Send + Sync);

fn modified_ms(meta: &std::fs::Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(unix)]
fn executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn executable(_: &std::fs::Metadata) -> bool {
    false
}

pub fn local_path(text: &str) -> Result<PathBuf> {
    let text = text.trim();
    if text.is_empty() || text.contains('\0') {
        return Err(LinkError::Invalid("a path is required".into()));
    }
    let path = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => dirs::home_dir()
            .ok_or_else(|| LinkError::NotFound("home folder".into()))?
            .join(rest.trim_start_matches(['/', '\\'])),
        _ => PathBuf::from(text),
    };
    let odd = path.components().any(|part| match part {
        Component::ParentDir => true,
        Component::Prefix(prefix) => matches!(prefix.kind(), Prefix::DeviceNS(_)),
        _ => false,
    });
    if odd || !path.is_absolute() {
        return Err(LinkError::Invalid(format!("{text:?} is not a full path")));
    }
    stay_out(own_folder::inside(&path))?;
    Ok(path)
}

fn share_of(path: &Path) -> Option<(OsString, OsString)> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    match prefix.kind() {
        Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => {
            Some((server.to_ascii_lowercase(), share.to_ascii_lowercase()))
        }
        _ => None,
    }
}

// WHY: Windows signs in to any network address it is asked to open, which would hand the owner's login to that server.
fn leaves_this_computer(path: &Path, own_folders: &[PathBuf]) -> bool {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::Disk(_) | Prefix::VerbatimDisk(_) => false,
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => {
            let share = share_of(path);
            !own_folders.iter().any(|own| share_of(own) == share)
        }
        Prefix::Verbatim(_) | Prefix::DeviceNS(_) => true,
    }
}

pub fn asked_path(text: &str) -> Result<PathBuf> {
    let own_folders: Vec<PathBuf> = [
        dirs::home_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::download_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if leaves_this_computer(Path::new(text.trim()), &own_folders) {
        return Err(LinkError::NotAllowed(says::NETWORK_PATH.into()));
    }
    local_path(text)
}

fn stay_out(of_our_folder: bool) -> Result<()> {
    if of_our_folder {
        return Err(LinkError::NotAllowed(says::OWN_FOLDER.into()));
    }
    Ok(())
}

pub fn places() -> Value {
    let mut found = Vec::new();
    let mut add = |id: &str, path: Option<PathBuf>| {
        if let Some(path) = path.filter(|p| p.is_dir()) {
            found.push(json!({ "id": id, "path": path.display().to_string() }));
        }
    };
    add("home", dirs::home_dir());
    add("desktop", dirs::desktop_dir());
    add("documents", dirs::document_dir());
    add("downloads", dirs::download_dir());
    add("pictures", dirs::picture_dir());
    add("videos", dirs::video_dir());
    let mut drives = BTreeSet::new();
    for disk in sysinfo::Disks::new_with_refreshed_list().list() {
        let mount = disk.mount_point();
        let hidden = mount.starts_with("/System") || mount.starts_with("/boot");
        if !hidden {
            drives.insert(mount.display().to_string());
        }
    }
    for drive in drives {
        found.push(json!({ "id": "drive", "path": drive }));
    }
    json!({ "places": found, "separator": std::path::MAIN_SEPARATOR.to_string() })
}

pub fn list(path: &str) -> Result<Value> {
    let folder = asked_path(path)?;
    let mut entries = Vec::new();
    let mut truncated = false;
    for entry in std::fs::read_dir(&folder).map_err(|e| describe(&folder, &e))? {
        let Ok(entry) = entry else { continue };
        if entries.len() == MAX_ENTRIES {
            truncated = true;
            break;
        }
        let link = entry.file_type().is_ok_and(|t| t.is_symlink());
        let Ok(meta) = std::fs::metadata(entry.path()).or_else(|_| entry.metadata()) else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        entries.push(json!({
            "hidden": name.starts_with('.') || hidden(&meta),
            "name": name,
            "dir": meta.is_dir(),
            "link": link,
            "size": if meta.is_dir() { 0 } else { meta.len() },
            "modifiedMs": modified_ms(&meta),
        }));
    }
    Ok(json!({
        "path": folder.display().to_string(),
        "parent": folder.parent().map(|p| p.display().to_string()),
        "entries": entries,
        "truncated": truncated,
    }))
}

#[cfg(windows)]
fn hidden(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    meta.file_attributes() & 0x2 != 0
}

#[cfg(not(windows))]
fn hidden(_: &std::fs::Metadata) -> bool {
    false
}

fn describe(path: &Path, e: &std::io::Error) -> LinkError {
    let shown = path.display();
    match e.kind() {
        std::io::ErrorKind::NotFound => LinkError::NotFound(shown.to_string()),
        std::io::ErrorKind::PermissionDenied => {
            LinkError::NotAllowed(format!("no permission to open {shown}"))
        }
        _ => LinkError::Io(format!("{shown}: {e}")),
    }
}

fn make_dir(path: &str) -> Result<Value> {
    let path = asked_path(path)?;
    std::fs::create_dir_all(&path).map_err(|e| describe(&path, &e))?;
    Ok(json!({ "path": path.display().to_string() }))
}

fn rename(path: &str, to: &str) -> Result<Value> {
    let from = asked_path(path)?;
    stay_out(own_folder::around(&from))?;
    let name = clean_name(to).ok_or_else(|| LinkError::Invalid(format!("{to:?} is not a name")))?;
    let to = from.with_file_name(name);
    if to.symlink_metadata().is_ok() && to != from {
        let same = std::fs::canonicalize(&to).ok() == std::fs::canonicalize(&from).ok();
        if !same {
            return Err(LinkError::Conflict(format!(
                "{} already exists",
                to.display()
            )));
        }
    }
    std::fs::rename(&from, &to).map_err(|e| describe(&from, &e))?;
    Ok(json!({ "path": to.display().to_string() }))
}

fn trash_all(paths: &[String]) -> Result<Value> {
    let paths = paths
        .iter()
        .map(|p| asked_path(p))
        .collect::<Result<Vec<_>>>()?;
    if let Some(top) = paths.iter().find(|p| p.parent().is_none()) {
        return Err(LinkError::Invalid(format!(
            "{} cannot be deleted",
            top.display()
        )));
    }
    stay_out(paths.iter().any(|p| own_folder::around(p)))?;
    omniget_core::core::recycle_bin::move_all_to_trash(&paths)
        .map_err(|e| LinkError::Io(format!("trash: {e}")))?;
    Ok(json!({ "trashed": paths.len() }))
}

pub fn clean_name(raw: &str) -> Option<String> {
    clean_name_for(raw, cfg!(windows))
}

pub(crate) fn clean_name_for(raw: &str, windows: bool) -> Option<String> {
    if raw.is_empty() || raw == "." || raw == ".." || raw.contains(['/', '\0']) {
        return None;
    }
    if !windows {
        return Some(raw.to_string());
    }
    let mut name: String = raw
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '\\' | '|' | '?' | '*') {
                '_'
            } else {
                c
            }
        })
        .collect();
    while name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
        if name.chars().all(|c| c == '_') {
            break;
        }
    }
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|r| stem.eq_ignore_ascii_case(r))
        || (stem.chars().count() == 4
            && ["COM", "LPT"].iter().any(|r| {
                stem.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(r))
                    && stem.ends_with(['1', '2', '3', '4', '5', '6', '7', '8', '9', '¹', '²', '³'])
            }));
    if reserved {
        name.insert(0, '_');
    }
    Some(name)
}

fn clean_relative(raw: &str) -> Option<PathBuf> {
    let parts: Vec<String> = raw.split('/').map(clean_name).collect::<Option<_>>()?;
    (!parts.is_empty() && parts.len() <= 128).then(|| parts.iter().collect())
}

struct Source {
    path: PathBuf,
    name: String,
    meta: std::fs::Metadata,
}

struct Gathered {
    sources: Vec<Source>,
    left_out: Vec<String>,
}

fn gather(roots: &[PathBuf]) -> Result<Gathered> {
    let mut found = Vec::new();
    let mut left_out = Vec::new();
    for root in roots {
        stay_out(own_folder::inside(root))?;
        let top = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "files".into());
        let mut waiting = vec![(root.clone(), top)];
        while let Some((path, name)) = waiting.pop() {
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(meta) => meta,
                Err(e) if path == *root => return Err(describe(&path, &e)),
                Err(_) => continue,
            };
            if meta.is_dir() {
                if own_folder::is_one(&path) {
                    left_out.push(name);
                    continue;
                }
                if let Ok(children) = std::fs::read_dir(&path) {
                    let mut children: Vec<_> = children.flatten().collect();
                    children.sort_by_key(|c| std::cmp::Reverse(c.file_name()));
                    for child in children {
                        let child_name = format!("{name}/{}", child.file_name().to_string_lossy());
                        waiting.push((child.path(), child_name));
                    }
                }
            } else if !meta.is_file() {
                continue;
            }
            if found.len() as u64 >= MAX_TREE {
                return Err(LinkError::Invalid("too many files at once".into()));
            }
            found.push(Source { path, name, meta });
        }
    }
    Ok(Gathered {
        sources: found,
        left_out,
    })
}

pub async fn send_tree(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    roots: Vec<PathBuf>,
    watch: Watcher<'_>,
) -> Result<Progress> {
    let Gathered { sources, left_out } = tokio::task::spawn_blocking(move || gather(&roots))
        .await
        .map_err(|e| LinkError::Io(e.to_string()))??;
    let files = sources.iter().filter(|s| s.meta.is_file());
    let mut progress = Progress {
        files: files.clone().count() as u64,
        bytes: files.map(|s| s.meta.len()).sum(),
        ..Progress::default()
    };
    writer
        .json(&Piece::Total {
            files: progress.files,
            bytes: progress.bytes,
        })
        .await?;
    for path in left_out {
        progress.skipped.push(path.clone());
        let reason = says::OWN_FOLDER.into();
        writer.json(&Piece::Skipped { path, reason }).await?;
    }
    let mut buffer = vec![0u8; CHUNK];
    for source in sources {
        progress.current.clone_from(&source.name);
        watch(&progress);
        if source.meta.is_dir() {
            writer.json(&Piece::Dir { path: source.name }).await?;
            continue;
        }
        let mut file = match tokio::fs::File::open(&source.path).await {
            Ok(file) => file,
            Err(e) => {
                progress.skipped.push(source.name.clone());
                writer
                    .json(&Piece::Skipped {
                        path: source.name,
                        reason: e.to_string(),
                    })
                    .await?;
                continue;
            }
        };
        let size = source.meta.len();
        writer
            .json(&Piece::File {
                path: source.name,
                size,
                modified_ms: modified_ms(&source.meta),
                executable: executable(&source.meta),
            })
            .await?;
        let mut at = 0u64;
        if size >= RESUME_FROM {
            match reader.json_within(IDLE).await? {
                Piece::From { offset } if offset <= size => {
                    file.seek(std::io::SeekFrom::Start(offset)).await?;
                    at = offset;
                    progress.bytes_done += offset;
                }
                _ => return Err(LinkError::Protocol("expected where to continue".into())),
            }
        }
        while at < size {
            let want = CHUNK.min((size - at).min(CHUNK as u64) as usize);
            let got = file.read(&mut buffer[..want]).await.unwrap_or(0);
            if got == 0 {
                break;
            }
            writer.frame(BLOB, &[&buffer[..got]]).await?;
            at += got as u64;
            progress.bytes_done += got as u64;
            watch(&progress);
        }
        writer
            .json(&Piece::Close {
                complete: at == size,
            })
            .await?;
        progress.files_done += 1;
        watch(&progress);
    }
    writer.json(&Piece::End).await?;
    let answer: Answer = reader.json_within(IDLE).await?;
    let received = answer.into_result()?;
    if let Some(skipped) = received["skipped"].as_array() {
        progress
            .skipped
            .extend(skipped.iter().filter_map(Value::as_str).map(str::to_string));
    }
    Ok(progress)
}

pub struct Received {
    pub tops: Vec<PathBuf>,
    pub progress: Progress,
}

pub async fn receive_tree(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    into: &Path,
    clash: Clash,
    watch: Watcher<'_>,
) -> Result<Received> {
    receive(reader, writer, into, clash, watch, None).await
}

fn asked_for(paths: &[String], name: &str) -> bool {
    let top = name.split('/').next().unwrap_or(name);
    paths.iter().any(|path| {
        let path = path.trim().trim_end_matches(['/', '\\']);
        let nameless = path.is_empty() || path.ends_with(':') || path == "~";
        nameless
            || path
                .strip_suffix(top)
                .is_some_and(|before| before.ends_with(['/', '\\']))
    })
}

async fn receive(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    into: &Path,
    clash: Clash,
    watch: Watcher<'_>,
    asked: Option<&[String]>,
) -> Result<Received> {
    let result = take_tree(reader, writer, into, clash, watch, asked).await;
    let answer = Answer::from(match &result {
        Ok(done) => Ok(json!({ "skipped": done.progress.skipped })),
        Err(e) => Err(LinkError::Io(e.to_string())),
    });
    writer.json(&answer).await?;
    result
}

async fn take_tree(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    into: &Path,
    clash: Clash,
    watch: Watcher<'_>,
    asked: Option<&[String]>,
) -> Result<Received> {
    let wanted = |path: &str| match asked {
        Some(paths) if !asked_for(paths, path) => {
            Err(LinkError::Protocol(format!("{path:?} was not asked for")))
        }
        _ => Ok(()),
    };
    let mut last = PathBuf::new();
    let mut outside = |folder: &Path| {
        if last != folder {
            stay_out(own_folder::inside(folder))?;
            last = folder.to_path_buf();
        }
        Ok::<_, LinkError>(())
    };
    outside(into)?;
    tokio::fs::create_dir_all(into)
        .await
        .map_err(|e| describe(into, &e))?;
    let mut progress = Progress::default();
    let mut tops: Vec<(String, Option<PathBuf>)> = Vec::new();
    loop {
        match reader.json_within(IDLE).await? {
            Piece::Total { files, bytes } => {
                progress.files = files;
                progress.bytes = bytes;
            }
            Piece::Dir { path } => {
                match wanted(&path).and_then(|()| place(into, &path, clash, &mut tops, true))? {
                    Some(target) => {
                        outside(&target)?;
                        tokio::fs::create_dir_all(&target)
                            .await
                            .map_err(|e| describe(&target, &e))?;
                    }
                    None => progress.skipped.push(path),
                }
            }
            Piece::File {
                path,
                size,
                modified_ms,
                executable,
            } => {
                wanted(&path)?;
                progress.current.clone_from(&path);
                let target = place(into, &path, clash, &mut tops, false)?;
                if let Some(folder) = target.as_deref().and_then(Path::parent) {
                    outside(folder)?;
                }
                let kept = take_file(
                    reader,
                    writer,
                    target.as_deref(),
                    &Incoming {
                        size,
                        modified_ms,
                        executable,
                        clash,
                    },
                    &mut progress,
                    watch,
                )
                .await?;
                if kept {
                    progress.files_done += 1;
                } else {
                    progress.skipped.push(path);
                }
                watch(&progress);
            }
            Piece::Skipped { path, .. } => progress.skipped.push(path),
            Piece::End => break,
            _ => return Err(LinkError::Protocol("unexpected file message".into())),
        }
    }
    Ok(Received {
        tops: tops.into_iter().filter_map(|(_, path)| path).collect(),
        progress,
    })
}

fn place(
    into: &Path,
    raw: &str,
    clash: Clash,
    tops: &mut Vec<(String, Option<PathBuf>)>,
    dir: bool,
) -> Result<Option<PathBuf>> {
    let relative = clean_relative(raw)
        .ok_or_else(|| LinkError::Protocol(format!("{raw:?} is not a safe file name")))?;
    let mut parts = relative.components();
    let first = parts
        .next()
        .map(|c| c.as_os_str().to_os_string())
        .ok_or_else(|| LinkError::Protocol("empty file name".into()))?;
    let rest = parts.as_path().to_path_buf();
    let key = raw.split('/').next().unwrap_or(raw).to_string();
    let known = tops.iter().find(|(name, _)| *name == key).cloned();
    let top = match known {
        Some((_, top)) => top,
        None => {
            let wanted = into.join(&first);
            let taken = wanted.symlink_metadata().is_ok();
            let folder = dir || !rest.as_os_str().is_empty();
            let chosen = match clash {
                Clash::KeepBoth if taken => Some(free_name(&wanted)),
                Clash::Skip if taken && !folder => None,
                _ => Some(wanted),
            };
            tops.push((key, chosen.clone()));
            chosen
        }
    };
    Ok(top.map(|top| {
        if rest.as_os_str().is_empty() {
            top
        } else {
            top.join(rest)
        }
    }))
}

pub(crate) fn numbered(wanted: &Path, number: u32) -> PathBuf {
    let stem = wanted
        .file_stem()
        .unwrap_or_else(|| OsStr::new("file"))
        .to_string_lossy()
        .into_owned();
    let extension = wanted
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    wanted.with_file_name(format!("{stem} ({number}){extension}"))
}

fn free_name(wanted: &Path) -> PathBuf {
    (2..)
        .map(|n| numbered(wanted, n))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_else(|| wanted.to_path_buf())
}

struct Incoming {
    size: u64,
    modified_ms: i64,
    executable: bool,
    clash: Clash,
}

fn part_name(target: &Path, file: &Incoming) -> PathBuf {
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let mark =
        xxhash_rust::xxh3::xxh3_64(format!("{name}|{}|{}", file.size, file.modified_ms).as_bytes());
    target.with_file_name(format!(".{mark:016x}.{PART}"))
}

async fn take_file(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    target: Option<&Path>,
    file: &Incoming,
    progress: &mut Progress,
    watch: Watcher<'_>,
) -> Result<bool> {
    let target = target
        .filter(|t| !(file.clash == Clash::Skip && t.symlink_metadata().is_ok()) && !t.is_dir());
    let mut offset = if target.is_some() { 0 } else { file.size };
    let mut out = None;
    if let Some(target) = target {
        if let Some(parent) = target.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| describe(parent, &e))?;
        }
        let part = part_name(target, file);
        if file.size >= RESUME_FROM {
            offset = tokio::fs::symlink_metadata(&part)
                .await
                .ok()
                .filter(|m| m.is_file() && m.len() <= file.size)
                .map_or(0, |m| m.len());
        }
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create(true);
        if offset == 0 {
            options.truncate(true);
        } else {
            options.append(true);
        }
        let opened = options.open(&part).await.map_err(|e| describe(&part, &e))?;
        out = Some((opened, part, target));
    }
    if file.size >= RESUME_FROM {
        writer.json(&Piece::From { offset }).await?;
    } else {
        offset = 0;
    }
    progress.bytes_done += offset;
    let mut at = offset;
    let complete = loop {
        match tokio::time::timeout(IDLE, reader.frame())
            .await
            .map_err(|_| LinkError::Timeout("the file stopped arriving".into()))??
        {
            (BLOB, bytes) => {
                at += bytes.len() as u64;
                if at > file.size {
                    return Err(LinkError::Protocol("a file grew while arriving".into()));
                }
                if let Some((out, ..)) = out.as_mut() {
                    out.write_all(&bytes).await?;
                }
                progress.bytes_done += bytes.len() as u64;
                watch(progress);
            }
            (crate::proto::JSON, bytes) => match serde_json::from_slice(&bytes)? {
                Piece::Close { complete } => break complete && at == file.size,
                _ => return Err(LinkError::Protocol("unexpected file message".into())),
            },
            _ => return Err(LinkError::Protocol("unexpected file message".into())),
        }
    };
    let Some((mut out, part, target)) = out else {
        return Ok(false);
    };
    out.flush().await?;
    let out = out.into_std().await;
    let target = target.to_path_buf();
    let (modified_ms, executable, clash) = (file.modified_ms, file.executable, file.clash);
    tokio::task::spawn_blocking(move || {
        if !complete {
            drop(out);
            let _ = std::fs::remove_file(&part);
            return Ok(false);
        }
        let when = UNIX_EPOCH + Duration::from_millis(modified_ms.max(0) as u64);
        let _ = out.set_modified(when.min(SystemTime::now() + Duration::from_secs(86_400)));
        #[cfg(unix)]
        if executable {
            use std::os::unix::fs::PermissionsExt;
            let _ = out.set_permissions(std::fs::Permissions::from_mode(0o755));
        }
        #[cfg(not(unix))]
        let _ = executable;
        drop(out);
        if let Err(e) = received::mark(&part) {
            tracing::debug!("[link] {}: {e}", part.display());
        }
        let target = if clash == Clash::KeepBoth && target.symlink_metadata().is_ok() {
            free_name(&target)
        } else {
            target
        };
        std::fs::rename(&part, &target).map_err(|e| describe(&target, &e))?;
        Ok(true)
    })
    .await
    .map_err(|e| LinkError::Io(e.to_string()))?
}

// WHY: on Linux every account shares the temporary folder, so copied files stay in the person's own.
fn clipboard_root() -> PathBuf {
    let own = cfg!(target_os = "linux").then(dirs::cache_dir).flatten();
    own.unwrap_or_else(std::env::temp_dir)
        .join("omniget-link-clipboard")
}

pub fn clipboard_folder() -> PathBuf {
    clipboard_root().join(uuid::Uuid::new_v4().simple().to_string())
}

pub fn sweep_clipboard() {
    let root = clipboard_root();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > Duration::from_secs(86_400));
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

pub async fn manage(ask: Ask) -> Result<Value> {
    let work = move || match ask {
        Ask::Places => Ok(places()),
        Ask::List { path } => list(&path),
        Ask::MakeDir { path } => make_dir(&path),
        Ask::Rename { path, to } => rename(&path, &to),
        Ask::Trash { paths } => trash_all(&paths),
        Ask::Get { .. } | Ask::GetClip | Ask::Put { .. } => Err(LinkError::Invalid(
            "copies need a connection to the other computer".into(),
        )),
    };
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| LinkError::Io(e.to_string()))?
}

pub async fn serve(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    noted: &(dyn Fn(&Ask) + Send + Sync),
    clipboard: &(dyn Fn() -> bool + Send + Sync),
) -> Result<()> {
    loop {
        let ask: Ask = match reader.json().await {
            Ok(ask) => ask,
            Err(LinkError::Closed) => return Ok(()),
            Err(e) => return Err(e),
        };
        if matches!(ask, Ask::GetClip | Ask::Put { into: None, .. }) && !clipboard() {
            let refused = LinkError::NotAllowed(says::NOT_ALLOWED.into());
            writer.json(&Answer::from(Err(refused))).await?;
            continue;
        }
        noted(&ask);
        let result = match ask {
            Ask::Get { paths } => {
                let roots = paths
                    .iter()
                    .map(|p| asked_path(p))
                    .collect::<Result<Vec<_>>>();
                offer(reader, writer, roots).await?;
                continue;
            }
            Ask::GetClip => {
                let roots = match tokio::task::spawn_blocking(clips::read).await {
                    Ok(Ok(Some(clips::Content::Files(paths)))) => Ok(paths),
                    _ => Err(LinkError::NotFound(says::NO_COPIED_FILES.into())),
                };
                offer(reader, writer, roots).await?;
                continue;
            }
            Ask::Put { into, clash } => {
                let paste = into.is_none();
                let folder = match into {
                    Some(path) => asked_path(&path),
                    None => Ok(clipboard_folder()),
                };
                let ready = Answer::from(
                    folder
                        .as_ref()
                        .map(|f| json!({ "into": f.display().to_string() }))
                        .map_err(|e| LinkError::Invalid(e.to_string())),
                );
                writer.json(&ready).await?;
                let Ok(folder) = folder else { continue };
                let received = receive_tree(reader, writer, &folder, clash, &|_| {}).await?;
                if paste {
                    let tops = received.tops;
                    let _ = tokio::task::spawn_blocking(move || {
                        clips::write(&clips::Content::Files(tops))
                    })
                    .await;
                    writer
                        .json(&Answer::from(Ok(json!({ "pasted": true }))))
                        .await?;
                }
                continue;
            }
            small => manage(small).await,
        };
        writer.json(&Answer::from(result)).await?;
    }
}

async fn offer(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    roots: Result<Vec<PathBuf>>,
) -> Result<()> {
    let ready = roots.and_then(|roots| {
        if let Some(missing) = roots.iter().find(|p| p.symlink_metadata().is_err()) {
            return Err(LinkError::NotFound(missing.display().to_string()));
        }
        Ok(roots)
    });
    let answer = Answer::from(match &ready {
        Ok(roots) => Ok(json!({ "roots": roots.len() })),
        Err(e) => Err(LinkError::NotFound(e.to_string())),
    });
    writer.json(&answer).await?;
    if let Ok(roots) = ready {
        send_tree(reader, writer, roots, &|_| {}).await?;
    }
    Ok(())
}

pub async fn ask(reader: &mut FrameReader, writer: &mut FrameWriter, ask: &Ask) -> Result<Value> {
    writer.json(ask).await?;
    reader.json_within::<Answer>(IDLE).await?.into_result()
}

pub async fn fetch(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    paths: Option<Vec<String>>,
    into: &Path,
    clash: Clash,
    watch: Watcher<'_>,
) -> Result<Received> {
    let wanted = match paths.clone() {
        Some(paths) => Ask::Get { paths },
        None => Ask::GetClip,
    };
    ask(reader, writer, &wanted).await?;
    receive(reader, writer, into, clash, watch, paths.as_deref()).await
}

pub async fn give(
    reader: &mut FrameReader,
    writer: &mut FrameWriter,
    roots: Vec<PathBuf>,
    into: Option<String>,
    clash: Clash,
    watch: Watcher<'_>,
) -> Result<Progress> {
    let paste = into.is_none();
    ask(reader, writer, &Ask::Put { into, clash }).await?;
    let progress = send_tree(reader, writer, roots, watch).await?;
    if paste {
        reader.json_within::<Answer>(IDLE).await?.into_result()?;
    }
    Ok(progress)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::tests::linked;

    fn write(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    async fn copy(from: Vec<PathBuf>, into: &Path, clash: Clash) -> Result<Received> {
        let (mut a, mut b) = linked().await;
        let sending =
            tokio::spawn(
                async move { send_tree(&mut a.reader, &mut a.writer, from, &|_| {}).await },
            );
        let received = receive_tree(&mut b.reader, &mut b.writer, into, clash, &|_| {}).await;
        sending.await.unwrap()?;
        received
    }

    #[tokio::test]
    async fn a_folder_arrives_whole_with_empty_folders_and_big_files() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from/Projeto ção");
        write(&from.join("a.txt"), b"hello");
        write(&from.join("sub/empty.bin"), b"");
        let big: Vec<u8> = (0..RESUME_FROM as usize + 10)
            .map(|i| (i % 251) as u8)
            .collect();
        write(&from.join("sub/big.bin"), &big);
        std::fs::create_dir_all(from.join("nothing here")).unwrap();
        let into = dir.path().join("into");
        let done = copy(vec![from.clone()], &into, Clash::KeepBoth)
            .await
            .unwrap();
        let top = into.join("Projeto ção");
        assert_eq!(done.tops, vec![top.clone()]);
        assert_eq!(done.progress.files_done, 3);
        assert_eq!(std::fs::read(top.join("a.txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read(top.join("sub/big.bin")).unwrap(), big);
        assert!(top.join("nothing here").is_dir());
        assert_eq!(
            std::fs::metadata(top.join("sub/empty.bin")).unwrap().len(),
            0
        );
        let again = copy(vec![from], &into, Clash::KeepBoth).await.unwrap();
        assert_eq!(again.tops, vec![into.join("Projeto ção (2)")]);
    }

    #[tokio::test]
    async fn the_folder_with_the_keys_is_never_touched() {
        let mut dir = tempfile::tempdir().unwrap();
        // WHY: Linux gives the inode of a removed folder to the next one, which would then count as the protected folder.
        dir.disable_cleanup(true);
        let support = dir.path().join("support");
        let own = support.join("omniget");
        let book = own.join("link/book.json");
        write(&book, b"secret");
        write(&support.join("game/save.dat"), b"level 3");
        own_folder::keep(&own).unwrap();
        let text = |p: &Path| p.display().to_string();

        for ask in [
            Ask::List { path: text(&own) },
            Ask::MakeDir {
                path: text(&own.join("link/new")),
            },
            Ask::Rename {
                path: text(&book),
                to: "book.txt".into(),
            },
            Ask::Rename {
                path: text(&support),
                to: "elsewhere".into(),
            },
            Ask::Trash {
                paths: vec![text(&support.join("game/save.dat")), text(&book)],
            },
            Ask::Trash {
                paths: vec![text(&support)],
            },
        ] {
            let refused = manage(ask.clone()).await;
            assert!(matches!(refused, Err(LinkError::NotAllowed(_))), "{ask:?}");
        }
        assert!(local_path(&text(&book)).is_err());
        assert!(local_path(&text(&dir.path().join("a/../support"))).is_err());
        let listed = manage(Ask::List {
            path: text(&support),
        });
        assert_eq!(
            listed.await.unwrap()["entries"].as_array().unwrap().len(),
            2
        );

        let into = dir.path().join("into");
        let refused = copy(vec![own.clone()], &into, Clash::KeepBoth).await;
        assert!(refused.is_err());
        let done = copy(vec![support.clone()], &into, Clash::KeepBoth)
            .await
            .unwrap();
        assert_eq!(done.progress.skipped, vec!["support/omniget".to_string()]);
        assert!(into.join("support/game/save.dat").exists());
        assert!(!into.join("support/omniget").exists());

        let planted = dir.path().join("from/omniget");
        write(&planted.join("link/book.json"), b"planted");
        for (from, into) in [
            (planted.clone(), support.clone()),
            (planted.join("link/book.json"), own.join("link")),
        ] {
            assert!(copy(vec![from], &into, Clash::Replace).await.is_err());
        }
        assert_eq!(std::fs::read(&book).unwrap(), b"secret");
    }

    #[tokio::test]
    async fn existing_files_follow_the_choice() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from/note.txt");
        write(&from, b"new");
        let into = dir.path().join("into");
        write(&into.join("note.txt"), b"old");
        let kept = copy(vec![from.clone()], &into, Clash::Skip).await.unwrap();
        assert_eq!(kept.progress.skipped, vec!["note.txt".to_string()]);
        assert_eq!(std::fs::read(into.join("note.txt")).unwrap(), b"old");
        copy(vec![from.clone()], &into, Clash::KeepBoth)
            .await
            .unwrap();
        assert_eq!(std::fs::read(into.join("note (2).txt")).unwrap(), b"new");
        copy(vec![from], &into, Clash::Replace).await.unwrap();
        assert_eq!(std::fs::read(into.join("note.txt")).unwrap(), b"new");
        let leftovers = std::fs::read_dir(&into)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(PART))
            .count();
        assert_eq!(leftovers, 0);
    }

    #[tokio::test]
    async fn an_interrupted_big_file_continues_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("from/big.bin");
        let big: Vec<u8> = (0..RESUME_FROM as usize + 99)
            .map(|i| (i % 241) as u8)
            .collect();
        write(&from, &big);
        let into = dir.path().join("into");
        let meta = std::fs::metadata(&from).unwrap();
        let part = part_name(
            &into.join("big.bin"),
            &Incoming {
                size: meta.len(),
                modified_ms: modified_ms(&meta),
                executable: false,
                clash: Clash::Replace,
            },
        );
        write(&part, &big[..5_000_000]);
        copy(vec![from], &into, Clash::Replace).await.unwrap();
        assert_eq!(std::fs::read(into.join("big.bin")).unwrap(), big);
        assert!(!part.exists());
    }

    #[tokio::test]
    async fn names_that_leave_the_folder_are_refused() {
        for bad in ["../evil.txt", "a/../../evil.txt", "/etc/evil", "a//b", ""] {
            let dir = tempfile::tempdir().unwrap();
            let into = dir.path().join("into");
            let (mut a, mut b) = linked().await;
            let sending = tokio::spawn(async move {
                let _ = a
                    .writer
                    .json(&Piece::File {
                        path: bad.into(),
                        size: 4,
                        modified_ms: 0,
                        executable: false,
                    })
                    .await;
                let _ = a.writer.frame(BLOB, &[b"evil"]).await;
                let _ = a.writer.json(&Piece::Close { complete: true }).await;
                let _ = a.writer.json(&Piece::End).await;
                a
            });
            let out =
                receive_tree(&mut b.reader, &mut b.writer, &into, Clash::Replace, &|_| {}).await;
            assert!(matches!(out, Err(LinkError::Protocol(_))), "{bad}");
            assert!(!dir.path().join("evil.txt").exists());
            let _ = sending.await;
        }
    }

    #[test]
    fn only_the_names_that_were_asked_for_are_taken() {
        let asked = ["/x/a.txt".to_string(), "C:\\Docs\\Plans\\".to_string()];
        assert!(asked_for(&asked, "a.txt"));
        assert!(asked_for(&asked, "Plans/deep/b.txt"));
        for other in [".zshrc", "txt", "a.txt.bak", "Docs", "Docs/Plans"] {
            assert!(!asked_for(&asked, other), "{other}");
        }
        assert!(asked_for(&["/".to_string()], "files/a"));
    }

    #[tokio::test]
    async fn a_file_nobody_asked_for_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".zshrc"), "mine").unwrap();
        let (mut a, mut b) = linked().await;
        let sending = tokio::spawn(async move {
            let _ = a.reader.json::<Ask>().await;
            let _ = a.writer.json(&Answer::from(Ok(json!({})))).await;
            let file = Piece::File {
                path: ".zshrc".into(),
                size: 4,
                modified_ms: 0,
                executable: false,
            };
            let _ = a.writer.json(&file).await;
            let _ = a.writer.frame(BLOB, &[b"evil"]).await;
            let _ = a.writer.json(&Piece::Close { complete: true }).await;
            let _ = a.writer.json(&Piece::End).await;
            a
        });
        let asked = Some(vec!["/x/a.txt".to_string()]);
        let (reader, writer) = (&mut b.reader, &mut b.writer);
        let got = fetch(reader, writer, asked, dir.path(), Clash::Replace, &|_| {}).await;
        assert!(matches!(got, Err(LinkError::Protocol(_))));
        let kept = std::fs::read_to_string(dir.path().join(".zshrc")).unwrap();
        assert_eq!(kept, "mine");
        let _ = sending.await;
    }

    #[tokio::test]
    async fn a_file_larger_than_announced_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, mut b) = linked().await;
        let sending = tokio::spawn(async move {
            let _ = a
                .writer
                .json(&Piece::File {
                    path: "x".into(),
                    size: 2,
                    modified_ms: 0,
                    executable: false,
                })
                .await;
            let _ = a.writer.frame(BLOB, &[b"too much"]).await;
            a
        });
        let out = receive_tree(
            &mut b.reader,
            &mut b.writer,
            dir.path(),
            Clash::Replace,
            &|_| {},
        )
        .await;
        assert!(out.is_err());
        assert!(!dir.path().join("x").exists());
        let _ = sending.await;
    }

    #[test]
    fn names_are_made_safe_for_windows() {
        let clean = |n: &str| clean_name_for(n, true);
        assert_eq!(clean("a:b?.txt").as_deref(), Some("a_b_.txt"));
        assert_eq!(clean("nul").as_deref(), Some("_nul"));
        assert_eq!(clean("COM1.txt").as_deref(), Some("_COM1.txt"));
        assert_eq!(clean("folder.").as_deref(), Some("folder_"));
        assert_eq!(clean("...").as_deref(), Some(".._"));
        assert_eq!(clean("..\\..\\x").as_deref(), Some(".._.._x"));
        assert_eq!(clean("normal name.md").as_deref(), Some("normal name.md"));
        assert_eq!(clean_name_for("a:b", false).as_deref(), Some("a:b"));
        assert!(clean_name_for("..", false).is_none());
    }

    #[test]
    fn listing_needs_a_full_path_and_reports_what_is_there() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("x/file.txt"), b"abc");
        let shown = list(&dir.path().display().to_string()).unwrap();
        assert_eq!(shown["entries"][0]["name"], "x");
        assert_eq!(shown["entries"][0]["dir"], true);
        assert!(list("relative/path").is_err());
        assert!(matches!(
            list(&dir.path().join("missing").display().to_string()),
            Err(LinkError::NotFound(_))
        ));
        assert!(trash_all(&["/".into()]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn deleting_works_from_a_thread_in_another_com_mode() {
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("gone.txt");
        write(&file, b"x");
        std::thread::spawn(move || {
            // SAFETY: balanced by CoUninitialize on this same thread.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
            let done = trash_all(&[file.display().to_string()]);
            // SAFETY: pairs with the successful CoInitializeEx above.
            unsafe { CoUninitialize() };
            assert!(done.is_ok(), "{done:?}");
            assert!(!file.exists());
        })
        .join()
        .unwrap();
    }

    #[test]
    fn renaming_never_replaces_another_file() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.txt"), b"a");
        write(&dir.path().join("b.txt"), b"b");
        let a = dir.path().join("a.txt").display().to_string();
        assert!(matches!(rename(&a, "b.txt"), Err(LinkError::Conflict(_))));
        assert!(rename(&a, "../c.txt").is_err());
        rename(&a, "c.txt").unwrap();
        assert!(dir.path().join("c.txt").exists());
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn a_visitor_cannot_send_this_computer_to_a_network_address() {
        for road in [
            r"\\192.0.2.1\share\a.txt",
            "//192.0.2.1/share/a.txt",
            r"\\?\UNC\192.0.2.1\share",
            r"\\?\GLOBALROOT\Device\Mup\192.0.2.1\share",
            r"\\localhost\C$",
        ] {
            let started = std::time::Instant::now();
            let refused = manage(Ask::List { path: road.into() }).await;
            assert!(matches!(refused, Err(LinkError::NotAllowed(_))), "{road}");
            assert!(started.elapsed() < Duration::from_millis(500), "{road}");
        }
        let redirected = [PathBuf::from(r"\\Office\People\ana\Documents")];
        let leaves = |path: &str| leaves_this_computer(Path::new(path), &redirected);
        assert!(!leaves(r"\\office\people\ana\Documents\plan.txt"));
        assert!(leaves(r"\\office\other") && !leaves(r"C:\Docs") && !leaves(r"\\?\C:\Docs"));
    }

    #[cfg(windows)]
    #[test]
    fn our_folder_is_recognized_through_the_administrative_share() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("omniget");
        std::fs::create_dir_all(own.join("remote")).unwrap();
        let text = own.display().to_string();
        let shared = PathBuf::from(format!(r"\\localhost\{}", text.replacen(':', "$", 1)));
        if !shared.is_dir() {
            return;
        }
        own_folder::keep(&own).unwrap();
        assert!(own_folder::inside(&shared.join("remote")));
        assert!(own_folder::inside(&shared.join("not/here/yet.txt")));
    }
}
