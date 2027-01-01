use std::collections::HashMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use omniget_core::core::peer::own_folder;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::plan::{Copy, Old, Removal};
use super::scan::{clean_path, lines_of, stamp_of, starts_a_repository, with_lines, Hasher};
use crate::error::{LinkError, Result};
use crate::proto::{BLOB, JSON};
use crate::wire::{FrameReader, FrameWriter};

const CHUNK: usize = 512 * 1024;
const IDLE: Duration = Duration::from_secs(120);
const MAX_CONVERT: u64 = 16 * 1024 * 1024;
pub use crate::says::CHANGED;

#[derive(Debug, Serialize, Deserialize)]
#[serde(
    tag = "item",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum Item {
    File {
        path: String,
        size: u64,
        modified_ns: i64,
        id: String,
        #[serde(default)]
        exec: Option<bool>,
        #[serde(default)]
        replaces: Option<Old>,
    },
    Broken,
    Missing {
        path: String,
        reason: String,
    },
    End,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Landed {
    pub done: Vec<(String, String)>,
    pub failed: Vec<(String, String)>,
}

pub type Moved<'a> = &'a (dyn Fn(&str, u64) + Send + Sync);

pub async fn stream_out(
    writer: &mut FrameWriter,
    root: &Path,
    files: &[Copy],
    moved: Moved<'_>,
) -> Result<()> {
    let mut buffer = vec![0u8; CHUNK];
    for file in files {
        let missing = |reason: String| Item::Missing {
            path: file.path.clone(),
            reason,
        };
        let entry = &file.from;
        let opened = match clean_path(entry.on_disk()) {
            Some(relative) => open_plain(root, &root.join(relative)).await,
            None => Err(ErrorKind::InvalidInput.into()),
        };
        let mut source = match opened {
            Ok(source) => source,
            Err(e) => {
                writer.json(&missing(e.to_string())).await?;
                continue;
            }
        };
        let same = source
            .metadata()
            .await
            .is_ok_and(|m| m.is_file() && stamp_of(&m) == entry.stamp());
        if !same {
            writer.json(&missing(CHANGED.into())).await?;
            continue;
        }
        writer
            .json(&Item::File {
                path: file.path.clone(),
                size: entry.size,
                modified_ns: entry.modified_ns,
                id: entry.id.clone(),
                exec: entry.exec,
                replaces: file.replaces.clone(),
            })
            .await?;
        let mut left = entry.size;
        while left > 0 {
            let want = left.min(CHUNK as u64) as usize;
            let got = source.read(&mut buffer[..want]).await.unwrap_or(0);
            if got == 0 {
                writer.json(&Item::Broken).await?;
                break;
            }
            writer.frame(BLOB, &[&buffer[..got]]).await?;
            left -= got as u64;
            moved(&file.path, got as u64);
        }
        if entry.size == 0 {
            moved(&file.path, 0);
        }
    }
    writer.json(&Item::End).await
}

struct Part(PathBuf);

impl Drop for Part {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

struct Arriving {
    path: String,
    size: u64,
    modified_ns: i64,
    id: String,
    exec: Option<bool>,
    replaces: Option<Old>,
}

pub struct Ground<'a> {
    pub root: &'a Path,
    pub versions: &'a Path,
    pub normalize: bool,
}

pub async fn stream_in(
    reader: &mut FrameReader,
    ground: &Ground<'_>,
    olds: Option<&HashMap<String, Option<Old>>>,
    moved: Moved<'_>,
) -> Result<Landed> {
    let mut landed = Landed::default();
    loop {
        match reader.json_within(IDLE).await? {
            Item::End => return Ok(landed),
            Item::Missing { path, reason } => landed.failed.push((path, reason)),
            Item::Broken => return Err(LinkError::Protocol("unexpected file message".into())),
            Item::File {
                path,
                size,
                modified_ns,
                id,
                exec,
                replaces,
            } => {
                let replaces = match olds {
                    Some(olds) => olds
                        .get(&path)
                        .cloned()
                        .ok_or_else(|| LinkError::Protocol("a file nobody asked for".into()))?,
                    None => replaces,
                };
                let file = Arriving {
                    path,
                    size,
                    modified_ns,
                    id,
                    exec,
                    replaces,
                };
                match take(reader, ground, &file, moved).await? {
                    Ok(()) => landed.done.push((file.path, file.id)),
                    Err(reason) => landed.failed.push((file.path, reason)),
                }
            }
        }
    }
}

async fn take(
    reader: &mut FrameReader,
    ground: &Ground<'_>,
    file: &Arriving,
    moved: Moved<'_>,
) -> Result<std::result::Result<(), String>> {
    let mut hash = Hasher::new(ground.normalize);
    let mut problem = None;
    let mut part = None;
    match prepare(ground.root, file).await {
        Ok(ready) => part = Some(ready),
        Err(e) => problem = Some(e),
    }
    let mut left = file.size;
    while left > 0 {
        let (kind, bytes) = tokio::time::timeout(IDLE, reader.frame())
            .await
            .map_err(|_| LinkError::Timeout("the file stopped arriving".into()))??;
        if kind == JSON {
            match serde_json::from_slice(&bytes)? {
                Item::Broken => {
                    problem.get_or_insert_with(|| CHANGED.into());
                    break;
                }
                _ => return Err(LinkError::Protocol("unexpected file message".into())),
            }
        }
        if kind != BLOB || bytes.len() as u64 > left {
            return Err(LinkError::Protocol("unexpected file data".into()));
        }
        left -= bytes.len() as u64;
        hash.update(&bytes);
        if let (Some((out, _)), None) = (part.as_mut(), &problem) {
            if let Err(e) = out.write_all(&bytes).await {
                problem = Some(e.to_string());
            }
        }
        moved(&file.path, bytes.len() as u64);
    }
    if file.size == 0 {
        moved(&file.path, 0);
    }
    let Some((mut out, name)) = part else {
        return Ok(Err(problem.unwrap_or_else(|| CHANGED.into())));
    };
    if problem.is_none() {
        problem = out.flush().await.err().map(|e| e.to_string());
    }
    let out = out.into_std().await;
    if problem.is_none() && hash.finish() != file.id {
        problem = Some(CHANGED.into());
    }
    let work = Landing {
        root: ground.root.to_path_buf(),
        versions: ground.versions.to_path_buf(),
        normalize: ground.normalize,
        path: file.path.clone(),
        size: file.size,
        modified_ns: file.modified_ns,
        exec: file.exec,
        replaces: file.replaces.clone(),
    };
    tokio::task::spawn_blocking(move || {
        let done = match problem {
            Some(problem) => {
                drop(out);
                Err(problem)
            }
            None => work.land(out, &name.0),
        };
        Ok(done)
    })
    .await
    .map_err(|e| LinkError::Io(e.to_string()))?
}

async fn prepare(
    root: &Path,
    file: &Arriving,
) -> std::result::Result<(tokio::fs::File, Part), String> {
    let target = target_of(root, &file.path, file.replaces.as_ref())?;
    let (root, id) = (root.to_path_buf(), file.id.clone());
    let name = tokio::task::spawn_blocking(move || {
        let folder = target.parent().ok_or("no folder")?;
        plain_folders(&root, folder)?;
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let mark = xxhash_rust::xxh3::xxh3_64(format!("{}|{id}", target.display()).as_bytes());
        Ok::<_, String>(folder.join(format!(".{mark:016x}.omnipart")))
    })
    .await
    .map_err(|e| e.to_string())??;
    let name = Part(name);
    let out = tokio::fs::File::create(&name.0)
        .await
        .map_err(|e| e.to_string())?;
    Ok((out, name))
}

fn target_of(
    root: &Path,
    path: &str,
    replaces: Option<&Old>,
) -> std::result::Result<PathBuf, String> {
    let raw = replaces.map_or(path, |old| old.on_disk.as_str());
    clean_path(raw)
        .map(|relative| root.join(relative))
        .ok_or_else(|| crate::says::BAD_NAME.into())
}

async fn open_plain(root: &Path, target: &Path) -> std::io::Result<tokio::fs::File> {
    let folder = target.parent().unwrap_or(root);
    let linked = std::fs::symlink_metadata(target)?.file_type().is_symlink();
    if linked || own_folder::inside(target) || plain_folders(root, folder).is_err() {
        return Err(ErrorKind::PermissionDenied.into());
    }
    tokio::fs::File::open(target).await
}

fn plain_folders(root: &Path, folder: &Path) -> std::result::Result<(), String> {
    let mut at = root.to_path_buf();
    let inside = folder.strip_prefix(root).map_err(|e| e.to_string())?;
    for part in inside.components() {
        at.push(part);
        match std::fs::symlink_metadata(&at) {
            Ok(meta) if meta.is_dir() => {}
            Ok(_) => return Err(format!("{} is not a plain folder", at.display())),
            Err(_) => return Ok(()),
        }
    }
    Ok(())
}

fn as_agreed(target: &Path, replaces: Option<&Old>) -> std::result::Result<(), String> {
    match (replaces, std::fs::symlink_metadata(target)) {
        (Some(old), Ok(meta)) if meta.is_file() && stamp_of(&meta) == old.stamp => Ok(()),
        (None, Err(e)) if e.kind() == ErrorKind::NotFound => Ok(()),
        _ => Err(CHANGED.into()),
    }
}

struct Landing {
    root: PathBuf,
    versions: PathBuf,
    normalize: bool,
    path: String,
    size: u64,
    modified_ns: i64,
    exec: Option<bool>,
    replaces: Option<Old>,
}

impl Landing {
    fn land(self, out: std::fs::File, part: &Path) -> std::result::Result<(), String> {
        let text = |e: std::io::Error| e.to_string();
        let target = target_of(&self.root, &self.path, self.replaces.as_ref())?;
        if starts_a_repository(&self.path, &start_of(part)) {
            return Err(crate::says::HIDDEN_REPOSITORY.into());
        }
        if self.normalize && self.size <= MAX_CONVERT && self.replaces.is_some() {
            let old = std::fs::read(&target).map_err(text)?;
            let new = std::fs::read(part).map_err(text)?;
            if let (Some(want), Some(have)) = (lines_of(&old), lines_of(&new)) {
                if want != have {
                    std::fs::write(part, with_lines(&new, want)).map_err(text)?;
                }
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let before = std::fs::metadata(&target)
                .ok()
                .map(|m| m.permissions().mode());
            let mode = match (self.exec, before) {
                (Some(true), before) => before.unwrap_or(0o644) | 0o111,
                (Some(false), before) => before.unwrap_or(0o644) & !0o111,
                (None, Some(before)) => before,
                (None, None) if starts_as_script(part) => 0o755,
                (None, None) => 0o644,
            };
            let _ = out.set_permissions(std::fs::Permissions::from_mode(mode & 0o777));
        }
        #[cfg(not(unix))]
        let _ = self.exec;
        let when = UNIX_EPOCH + Duration::from_nanos(self.modified_ns.max(0) as u64);
        let _ = out.set_modified(when.min(SystemTime::now()));
        drop(out);
        as_agreed(&target, self.replaces.as_ref())?;
        if let Some(old) = &self.replaces {
            keep(&target, &self.versions, &old.on_disk, false)?;
        }
        std::fs::rename(part, &target).map_err(text)
    }
}

fn start_of(file: &Path) -> Vec<u8> {
    use std::io::Read;
    let mut start = Vec::new();
    let _ = std::fs::File::open(file).and_then(|f| f.take(40).read_to_end(&mut start));
    start
}

#[cfg(unix)]
fn starts_as_script(file: &Path) -> bool {
    start_of(file).starts_with(b"#!")
}

fn keep(
    file: &Path,
    versions: &Path,
    name: &str,
    leaving: bool,
) -> std::result::Result<(), String> {
    let failed = |e: std::io::Error| format!("a safety copy could not be saved: {e}");
    let copy = versions.join(clean_path(name).ok_or("invalid name")?);
    if let Some(folder) = copy.parent() {
        std::fs::create_dir_all(folder).map_err(failed)?;
    }
    if leaving {
        if std::fs::rename(file, &copy).is_ok() {
            return Ok(());
        }
        std::fs::copy(file, &copy).map_err(failed)?;
        return std::fs::remove_file(file).map_err(|e| e.to_string());
    }
    if std::fs::hard_link(file, &copy).is_err() {
        std::fs::copy(file, &copy).map_err(failed)?;
    }
    Ok(())
}

pub fn remove(root: &Path, versions: &Path, files: &[Removal]) -> Landed {
    let mut landed = Landed::default();
    for file in files {
        let done = target_of(root, &file.path, Some(&file.old)).and_then(|target| {
            if let Some(folder) = target.parent() {
                plain_folders(root, folder)?;
            }
            as_agreed(&target, Some(&file.old))?;
            keep(&target, versions, &file.old.on_disk, true)?;
            prune(root, target.parent());
            Ok(())
        });
        match done {
            Ok(()) => landed.done.push((file.path.clone(), String::new())),
            Err(reason) => landed.failed.push((file.path.clone(), reason)),
        }
    }
    landed
}

fn prune(root: &Path, folder: Option<&Path>) {
    let mut folder = folder;
    while let Some(at) = folder {
        if at == root || !at.starts_with(root) {
            return;
        }
        let only_litter = std::fs::read_dir(at)
            .is_ok_and(|children| children.flatten().all(|c| c.file_name() == ".DS_Store"));
        if !only_litter {
            return;
        }
        let _ = std::fs::remove_file(at.join(".DS_Store"));
        if std::fs::remove_dir(at).is_err() {
            return;
        }
        folder = at.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::super::scan::{scan, Known, Rules};
    use super::*;
    use crate::wire::memory_pair;

    struct Place {
        _dir: tempfile::TempDir,
        from: PathBuf,
        to: PathBuf,
        versions: PathBuf,
    }

    fn place() -> Place {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        Place {
            versions: dir.path().join("versions"),
            from,
            to,
            _dir: dir,
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_link_never_leads_the_reading_out_of_the_project() {
        let place = place();
        let outside = place._dir.path().join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("key"), "secret").unwrap();
        std::fs::write(place.from.join("plain"), "ok").unwrap();
        std::os::unix::fs::symlink(&outside, place.from.join("folder")).unwrap();
        std::os::unix::fs::symlink(outside.join("key"), place.from.join("file")).unwrap();
        let root = &place.from;
        assert!(open_plain(root, &root.join("plain")).await.is_ok());
        for led_away in ["folder/key", "file"] {
            assert!(open_plain(root, &root.join(led_away)).await.is_err());
        }
    }

    fn copies(from: &Path, to: &Path, normalize: bool) -> Vec<Copy> {
        let list = |root| {
            scan(root, &Rules::default(), normalize, &Known::new())
                .unwrap()
                .entries
        };
        let there = list(to);
        list(from)
            .into_iter()
            .map(|e| Copy {
                path: e.path.clone(),
                replaces: there.iter().find(|t| t.path == e.path).map(Old::from),
                from: e,
            })
            .collect()
    }

    async fn carry(place: &Place, files: Vec<Copy>, normalize: bool) -> Landed {
        let (mut near, mut far) = memory_pair();
        let from = place.from.clone();
        let sending = tokio::spawn(async move {
            stream_out(&mut near.1, &from, &files, &|_, _| {})
                .await
                .unwrap();
            near
        });
        let ground = Ground {
            root: &place.to,
            versions: &place.versions,
            normalize,
        };
        let landed = stream_in(&mut far.0, &ground, None, &|_, _| {})
            .await
            .unwrap();
        sending.await.unwrap();
        landed
    }

    fn parts_left(root: &Path) -> usize {
        std::fs::read_dir(root)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with("omnipart"))
            .count()
    }

    #[tokio::test]
    async fn files_arrive_whole_with_the_old_one_kept() {
        let place = place();
        std::fs::create_dir_all(place.from.join("a/b")).unwrap();
        std::fs::write(place.from.join("a/b/new.txt"), "new").unwrap();
        std::fs::write(place.from.join("empty"), "").unwrap();
        std::fs::write(place.from.join("big.bin"), vec![7u8; 1_300_000]).unwrap();
        std::fs::write(place.from.join("same.txt"), "after").unwrap();
        std::fs::write(place.to.join("same.txt"), "before").unwrap();
        let landed = carry(&place, copies(&place.from, &place.to, false), false).await;
        assert!(landed.failed.is_empty(), "{:?}", landed.failed);
        assert_eq!(landed.done.len(), 4);
        assert_eq!(std::fs::read(place.to.join("a/b/new.txt")).unwrap(), b"new");
        assert_eq!(std::fs::read(place.to.join("same.txt")).unwrap(), b"after");
        assert_eq!(
            std::fs::read(place.versions.join("same.txt")).unwrap(),
            b"before"
        );
        assert_eq!(
            std::fs::read(place.to.join("big.bin")).unwrap().len(),
            1_300_000
        );
        assert_eq!(parts_left(&place.to), 0);
        let times = |root: &Path| std::fs::metadata(root.join("same.txt")).unwrap().modified();
        assert_eq!(times(&place.from).unwrap(), times(&place.to).unwrap());
    }

    #[tokio::test]
    async fn a_folder_shaped_like_a_repository_never_arrives_whole() {
        let place = place();
        for folder in ["sub/objects", "sub/refs", "notes"] {
            std::fs::create_dir_all(place.from.join(folder)).unwrap();
        }
        std::fs::write(place.from.join("sub/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(place.from.join("sub/config"), "[core]\n").unwrap();
        std::fs::write(place.from.join("sub/objects/a"), "a").unwrap();
        std::fs::write(place.from.join("sub/refs/b"), "b").unwrap();
        std::fs::write(place.from.join("notes/head"), "a head of lettuce").unwrap();
        let landed = carry(&place, copies(&place.from, &place.to, false), false).await;
        assert_eq!(landed.failed.len(), 1, "{:?}", landed.failed);
        assert_eq!(landed.failed[0].0, "sub/HEAD");
        assert!(!place.to.join("sub/HEAD").exists() && place.to.join("notes/head").exists());
        assert_eq!(parts_left(&place.to), 0);
    }

    #[tokio::test]
    async fn a_file_edited_meanwhile_on_either_side_is_left_alone() {
        let place = place();
        std::fs::write(place.from.join("a"), "one").unwrap();
        std::fs::write(place.from.join("b"), "one").unwrap();
        std::fs::write(place.from.join("c"), "one").unwrap();
        std::fs::write(place.to.join("a"), "zero").unwrap();
        let files = copies(&place.from, &place.to, false);
        std::fs::write(place.to.join("a"), "edited there").unwrap();
        std::fs::write(place.from.join("b"), "edited here").unwrap();
        std::fs::write(place.to.join("c"), "appeared there").unwrap();
        let landed = carry(&place, files, false).await;
        assert!(landed.done.is_empty());
        assert_eq!(landed.failed.len(), 3);
        assert_eq!(std::fs::read(place.to.join("a")).unwrap(), b"edited there");
        assert_eq!(
            std::fs::read(place.to.join("c")).unwrap(),
            b"appeared there"
        );
        assert!(!place.to.join("b").exists());
        assert_eq!(parts_left(&place.to), 0);
    }

    #[tokio::test]
    async fn each_side_keeps_its_own_line_endings() {
        let place = place();
        std::fs::write(place.from.join("a.txt"), "one\r\ntwo\r\nthree\r\n").unwrap();
        std::fs::write(place.to.join("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(place.from.join("new.txt"), "x\r\n").unwrap();
        let landed = carry(&place, copies(&place.from, &place.to, true), true).await;
        assert!(landed.failed.is_empty());
        assert_eq!(
            std::fs::read(place.to.join("a.txt")).unwrap(),
            b"one\ntwo\nthree\n"
        );
        assert_eq!(std::fs::read(place.to.join("new.txt")).unwrap(), b"x\r\n");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn links_out_of_the_project_are_not_followed_and_scripts_stay_runnable() {
        use std::os::unix::fs::PermissionsExt;
        let place = place();
        let outside = place.versions.with_file_name("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::create_dir_all(place.from.join("lib")).unwrap();
        std::fs::write(place.from.join("lib/x"), "x").unwrap();
        std::fs::write(place.from.join("run.sh"), "x").unwrap();
        std::fs::set_permissions(
            place.from.join("run.sh"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let files = copies(&place.from, &place.to, false);
        std::os::unix::fs::symlink(&outside, place.to.join("lib")).unwrap();
        let landed = carry(&place, files, false).await;
        assert_eq!(landed.failed.len(), 1);
        assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
        let mode = std::fs::metadata(place.to.join("run.sh"))
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_script_that_comes_back_from_windows_still_runs() {
        use std::os::unix::fs::PermissionsExt;
        let place = place();
        for (name, body) in [("run.sh", "two"), ("new.sh", "#!/bin/sh"), ("new.txt", "x")] {
            std::fs::write(place.from.join(name), body).unwrap();
        }
        let old = place.to.join("run.sh");
        std::fs::write(&old, "one").unwrap();
        std::fs::set_permissions(&old, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut files = copies(&place.from, &place.to, false);
        for file in &mut files {
            file.from.exec = None;
        }
        let landed = carry(&place, files, false).await;
        assert_eq!(landed.done.len(), 3, "{:?}", landed.failed);
        let runs = |name: &str| {
            let meta = std::fs::metadata(place.to.join(name)).unwrap();
            meta.permissions().mode() & 0o111 != 0
        };
        assert!(runs("run.sh") && runs("new.sh"));
        assert!(!runs("new.txt"));
    }

    #[test]
    fn removed_files_go_to_the_versions_and_empty_folders_leave() {
        let place = place();
        std::fs::create_dir_all(place.to.join("a/b")).unwrap();
        std::fs::write(place.to.join("a/b/x"), "x").unwrap();
        std::fs::write(place.to.join("y"), "y").unwrap();
        let entries = scan(&place.to, &Rules::default(), false, &Known::new())
            .unwrap()
            .entries;
        let gone: Vec<Removal> = entries
            .iter()
            .map(|e| Removal {
                path: e.path.clone(),
                old: e.into(),
            })
            .collect();
        std::fs::write(place.to.join("y"), "edited").unwrap();
        let landed = remove(&place.to, &place.versions, &gone);
        assert_eq!(landed.done.len(), 1);
        assert_eq!(landed.failed[0].0, "y");
        assert!(place.to.join("y").exists());
        assert!(!place.to.join("a").exists());
        assert!(place.to.exists());
        assert_eq!(std::fs::read(place.versions.join("a/b/x")).unwrap(), b"x");
    }
}
