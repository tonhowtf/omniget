use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

pub struct TorrentEntry {
    pub path: PathBuf,
    pub len: u64,
}

// WHY: the engine creates every file of the torrent, and pieces shared with a chosen file land in its neighbours.
pub fn remove(
    folder: &Path,
    entries: &[TorrentEntry],
    chosen: &[usize],
    piece_len: u64,
    started: SystemTime,
) -> usize {
    let mut removed = 0;
    for (index, entry) in entries.iter().enumerate() {
        if chosen.contains(&index) {
            continue;
        }
        let inside = entry
            .path
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
        let path = folder.join(&entry.path);
        if !inside || !is_leftover(&path, entry.len, piece_len, started) {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {
                removed += 1;
                remove_empty_parents(folder, &path);
            }
            Err(e) => tracing::warn!("[magnet] could not remove a file left out: {e}"),
        }
    }
    removed
}

fn is_leftover(path: &Path, len: u64, piece_len: u64, started: SystemTime) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    // WHY: content alone never proves that this download created the file.
    let ours = meta.created().is_ok_and(|created| created >= started);
    if !ours || !meta.is_file() || meta.len() > len {
        return false;
    }
    if meta.len() == len && len > piece_len.saturating_mul(2) {
        return is_blank(path, piece_len, len - piece_len).unwrap_or(false);
    }
    true
}

fn is_blank(path: &Path, from: u64, to: u64) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(from))?;
    let mut left = to - from;
    let mut buffer = vec![0u8; 1 << 20];
    while left > 0 {
        let want = left.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..want])?;
        if buffer[..want].iter().any(|b| *b != 0) {
            return Ok(false);
        }
        left -= want as u64;
    }
    Ok(true)
}

fn remove_empty_parents(folder: &Path, path: &Path) {
    let mut parent = path.parent();
    while let Some(dir) = parent.filter(|d| *d != folder && d.starts_with(folder)) {
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        parent = dir.parent();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const PIECE: u64 = 1024;

    fn entry(folder: &Path, name: &str, bytes: &[u8]) -> TorrentEntry {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
        TorrentEntry {
            path: name.into(),
            len: bytes.len() as u64,
        }
    }

    #[test]
    fn files_left_out_go_and_chosen_ones_stay() {
        let dir = tempfile::tempdir().unwrap();
        let started = SystemTime::now() - Duration::from_secs(5);
        let mut shared_edge = vec![0u8; 5000];
        shared_edge[..900].fill(7);
        let entries = [
            entry(dir.path(), "a.bin", &[1; 5000]),
            entry(dir.path(), "extra/b.bin", &shared_edge),
            entry(dir.path(), "c.txt", &[0; 100]),
        ];
        assert_eq!(remove(dir.path(), &entries, &[0], PIECE, started), 2);
        assert!(dir.path().join("a.bin").exists());
        assert!(!dir.path().join("extra").exists());
        assert!(!dir.path().join("c.txt").exists());
    }

    #[test]
    fn empty_and_partial_files_go_unless_they_were_there_before() {
        let dir = tempfile::tempdir().unwrap();
        let mut entries = [
            entry(dir.path(), "a.bin", &[1; 5000]),
            entry(dir.path(), "empty.txt", b""),
            entry(dir.path(), "partial.mp4", &[7; 900]),
        ];
        entries[1].len = 1500;
        entries[2].len = 90_000;
        let later = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(remove(dir.path(), &entries, &[0], PIECE, later), 0);
        let started = SystemTime::now() - Duration::from_secs(5);
        assert_eq!(remove(dir.path(), &entries, &[0], PIECE, started), 2);
        assert!(dir.path().join("a.bin").exists());
    }

    #[test]
    fn a_file_the_person_already_had_stays() {
        let dir = tempfile::tempdir().unwrap();
        let entries = [
            entry(dir.path(), "a.bin", &[1; 5000]),
            entry(dir.path(), "full.bin", &[9; 5000]),
            entry(dir.path(), "small.txt", b"notes"),
            entry(dir.path(), "blank.img", &[0; 5000]),
        ];
        let started = SystemTime::now() + Duration::from_secs(60);
        assert_eq!(remove(dir.path(), &entries, &[0], PIECE, started), 0);
        assert!(dir.path().join("full.bin").exists());
        assert!(dir.path().join("small.txt").exists());
        assert!(dir.path().join("blank.img").exists());
    }

    #[test]
    fn a_path_outside_the_folder_is_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("torrent");
        std::fs::create_dir(&folder).unwrap();
        let outside = entry(dir.path(), "outside.txt", b"keep");
        let started = SystemTime::now() - Duration::from_secs(5);
        for path in [dir.path().join(&outside.path), "../outside.txt".into()] {
            let entries = [TorrentEntry {
                path,
                len: outside.len,
            }];
            assert_eq!(remove(&folder, &entries, &[], PIECE, started), 0);
        }
        assert!(dir.path().join("outside.txt").exists());
    }
}
