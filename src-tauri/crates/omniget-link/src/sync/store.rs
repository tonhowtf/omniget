use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use omniget_core::core::sqlite::{ensure_user_version, DbError, OpenOptions, SqliteDb};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use super::git::Mark;
use super::plan::{Agreed, Base, Direction};
use super::scan::{Entry, Known, Rules, Stamp};
use super::Waiting;
use crate::error::{LinkError, Result};

const KEEP_FOR: Duration = Duration::from_secs(30 * 86_400);
const KEEP_BYTES: u64 = 4 * 1024 * 1024 * 1024;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Last {
    pub at_ms: i64,
    pub sent: usize,
    pub received: usize,
    pub removed: usize,
    pub waiting: Option<Waiting>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub local: String,
    pub pin: String,
    pub remote: String,
    pub direction: Direction,
    pub live: bool,
    #[serde(flatten)]
    pub rules: Rules,
    pub git: Option<Mark>,
    pub last: Option<Last>,
}

pub struct Store {
    db: SqliteDb,
    home: PathBuf,
}

impl From<DbError> for LinkError {
    fn from(e: DbError) -> Self {
        Self::Io(format!("sync database: {e}"))
    }
}

const TABLES: &str = "
CREATE TABLE project (id TEXT PRIMARY KEY, body TEXT NOT NULL);
CREATE TABLE base (
    project TEXT NOT NULL, path TEXT NOT NULL, id TEXT NOT NULL,
    PRIMARY KEY (project, path)
) WITHOUT ROWID;
CREATE TABLE seen (
    root TEXT NOT NULL, path TEXT NOT NULL, size INTEGER NOT NULL,
    modified INTEGER NOT NULL, lines INTEGER NOT NULL, id TEXT NOT NULL,
    PRIMARY KEY (root, path)
) WITHOUT ROWID;
";

impl Store {
    pub fn open(home: &Path) -> Result<Self> {
        let options = OpenOptions {
            private: true,
            ..OpenOptions::default()
        };
        let db = SqliteDb::open(&home.join("sync.db"), options, |c| {
            ensure_user_version(c, 1, |c, _| c.execute_batch(TABLES))
        })?;
        Ok(Self {
            db,
            home: home.to_path_buf(),
        })
    }

    pub fn projects(&self) -> Result<Vec<Project>> {
        let bodies = self.db.read(|c| {
            c.prepare_cached("SELECT body FROM project")?
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<std::result::Result<Vec<_>, _>>()
        })?;
        let mut all: Vec<Project> = bodies
            .iter()
            .filter_map(|body| serde_json::from_str(body).ok())
            .collect();
        all.sort_by_key(|p| p.name.to_lowercase());
        Ok(all)
    }

    pub fn project(&self, id: &str) -> Result<Project> {
        let body: Option<String> = self.db.read(|c| {
            c.prepare_cached("SELECT body FROM project WHERE id = ?1")?
                .query_row([id], |row| row.get(0))
                .optional()
        })?;
        let body = body.ok_or_else(|| LinkError::NotFound("that project is not here".into()))?;
        Ok(serde_json::from_str(&body)?)
    }

    pub fn save(&self, project: &Project) -> Result<()> {
        let body = serde_json::to_string(project)?;
        self.db.read(|c| {
            c.prepare_cached(
                "INSERT INTO project (id, body) VALUES (?1, ?2)
                 ON CONFLICT (id) DO UPDATE SET body = excluded.body",
            )?
            .execute(params![project.id, body])
        })?;
        Ok(())
    }

    pub fn change(&self, id: &str, change: impl FnOnce(&mut Project)) -> Result<Project> {
        let mut project = self.project(id)?;
        change(&mut project);
        self.save(&project)?;
        Ok(project)
    }

    pub fn forget_base(&self, id: &str) -> Result<()> {
        self.db
            .read(|c| c.execute("DELETE FROM base WHERE project = ?1", [id]))?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<bool> {
        let gone = self.db.tx(|c| {
            c.execute("DELETE FROM base WHERE project = ?1", [id])?;
            c.execute("DELETE FROM project WHERE id = ?1", [id])
        })?;
        Ok(gone > 0)
    }

    pub fn base(&self, id: &str) -> Result<Base> {
        Ok(self.db.read(|c| {
            c.prepare_cached("SELECT path, id FROM base WHERE project = ?1")?
                .query_map([id], |row| {
                    Ok((row.get::<_, String>(0)?, Agreed { id: row.get(1)? }))
                })?
                .collect()
        })?)
    }

    pub fn settle(&self, id: &str, now: &[(String, String)], gone: &[String]) -> Result<()> {
        if now.is_empty() && gone.is_empty() {
            return Ok(());
        }
        self.db.tx(|c| {
            let mut put = c.prepare_cached(
                "INSERT INTO base (project, path, id) VALUES (?1, ?2, ?3)
                 ON CONFLICT (project, path) DO UPDATE SET id = excluded.id WHERE id <> excluded.id",
            )?;
            for (path, hash) in now {
                put.execute(params![id, path, hash])?;
            }
            let mut drop = c.prepare_cached("DELETE FROM base WHERE project = ?1 AND path = ?2")?;
            for path in gone {
                drop.execute(params![id, path])?;
            }
            Ok(())
        })?;
        Ok(())
    }

    pub fn known(&self, root: &Path) -> Result<Known> {
        let root = root.display().to_string();
        Ok(self.db.read(|c| {
            c.prepare_cached("SELECT path, size, modified, lines, id FROM seen WHERE root = ?1")?
                .query_map([&root], |row| {
                    let stamp = Stamp {
                        size: row.get(1)?,
                        modified_ns: row.get(2)?,
                    };
                    Ok((row.get::<_, String>(0)?, (stamp, row.get(3)?, row.get(4)?)))
                })?
                .collect()
        })?)
    }

    pub fn remember(
        &self,
        root: &Path,
        before: &Known,
        now: &[Entry],
        normalize: bool,
    ) -> Result<()> {
        let root = root.display().to_string();
        let mut gone: std::collections::HashSet<&String> = before.keys().collect();
        let fresh: Vec<&Entry> = now
            .iter()
            .filter(|entry| {
                gone.remove(&entry.path);
                before.get(&entry.path).is_none_or(|(stamp, lines, id)| {
                    *stamp != entry.stamp() || *lines != normalize || *id != entry.id
                })
            })
            .collect();
        if fresh.is_empty() && gone.is_empty() {
            return Ok(());
        }
        self.db.tx(|c| {
            let mut put = c.prepare_cached(
                "INSERT OR REPLACE INTO seen (root, path, size, modified, lines, id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for entry in &fresh {
                put.execute(params![
                    root,
                    entry.path,
                    entry.size,
                    entry.modified_ns,
                    normalize,
                    entry.id
                ])?;
            }
            let mut drop = c.prepare_cached("DELETE FROM seen WHERE root = ?1 AND path = ?2")?;
            for path in &gone {
                drop.execute(params![root, path])?;
            }
            Ok(())
        })?;
        Ok(())
    }

    pub fn versions_home(&self, root: &Path) -> PathBuf {
        let name: String = root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || "-_.".contains(c) {
                    c
                } else {
                    '_'
                }
            })
            .take(40)
            .collect();
        let mark = xxhash_rust::xxh3::xxh3_64(root.display().to_string().as_bytes());
        self.home
            .join("versions")
            .join(format!("{name}-{mark:016x}"))
    }

    pub fn versions_now(&self, root: &Path) -> PathBuf {
        let now = chrono::Local::now().format("%Y-%m-%d %H.%M.%S%.3f");
        self.versions_home(root).join(now.to_string())
    }

    pub fn sweep_versions(&self, root: &Path) {
        sweep(&self.versions_home(root), KEEP_FOR, KEEP_BYTES);
    }
}

fn weight(folder: &Path) -> u64 {
    walk(folder).iter().map(|(_, size)| size).sum()
}

fn walk(folder: &Path) -> Vec<(PathBuf, u64)> {
    let mut found = Vec::new();
    let mut waiting = vec![folder.to_path_buf()];
    while let Some(folder) = waiting.pop() {
        let Ok(children) = std::fs::read_dir(folder) else {
            continue;
        };
        for child in children.flatten() {
            match child.metadata() {
                Ok(meta) if meta.is_dir() => waiting.push(child.path()),
                Ok(meta) => found.push((child.path(), meta.len())),
                Err(_) => {}
            }
        }
    }
    found
}

fn sweep(home: &Path, keep_for: Duration, keep_bytes: u64) {
    let Ok(runs) = std::fs::read_dir(home) else {
        return;
    };
    let mut runs: Vec<_> = runs.flatten().map(|r| r.path()).collect();
    runs.sort();
    runs.reverse();
    let mut kept = 0u64;
    for (at, run) in runs.iter().enumerate() {
        kept = kept.saturating_add(weight(run));
        let age = run
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .unwrap_or_default();
        if at > 0 && (age > keep_for || kept > keep_bytes) {
            let _ = std::fs::remove_dir_all(run);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projects_and_their_agreement_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let project = Project {
            id: "one".into(),
            name: "Site".into(),
            live: true,
            rules: Rules {
                env: true,
                gitignored: true,
                extra: vec!["*.psd".into()],
            },
            ..Project::default()
        };
        {
            let store = Store::open(dir.path()).unwrap();
            store.save(&project).unwrap();
            let pair = |p: &str, id: &str| (p.to_string(), id.to_string());
            store
                .settle("one", &[pair("a", "1"), pair("b", "1")], &[])
                .unwrap();
            store
                .settle("one", &[pair("a", "2")], &["b".into()])
                .unwrap();
        }
        let store = Store::open(dir.path()).unwrap();
        assert_eq!(store.project("one").unwrap(), project);
        let base = store.base("one").unwrap();
        assert_eq!(base.len(), 1);
        assert_eq!(base["a"].id, "2");
        assert!(store.remove("one").unwrap());
        assert!(store.project("one").is_err());
        assert!(store.base("one").unwrap().is_empty());
    }

    #[test]
    fn hashes_are_remembered_per_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let entry = |path: &str, id: &str| Entry {
            path: path.into(),
            real: None,
            size: 3,
            modified_ns: 9,
            id: id.into(),
            exec: None,
        };
        let root = Path::new("/a");
        let none = Known::new();
        store
            .remember(root, &none, &[entry("x", "1"), entry("y", "1")], true)
            .unwrap();
        let known = store.known(root).unwrap();
        assert_eq!(known.len(), 2);
        store
            .remember(root, &known, &[entry("x", "2")], true)
            .unwrap();
        let known = store.known(root).unwrap();
        assert_eq!(known.len(), 1);
        assert_eq!(known["x"].2, "2");
        assert!(store.known(Path::new("/b")).unwrap().is_empty());
    }

    #[test]
    fn old_versions_leave_first_and_the_newest_always_stays() {
        let dir = tempfile::tempdir().unwrap();
        for run in ["2026-01-01", "2026-01-02", "2026-01-03"] {
            std::fs::create_dir_all(dir.path().join(run)).unwrap();
            std::fs::write(dir.path().join(run).join("f"), vec![0u8; 1000]).unwrap();
        }
        sweep(dir.path(), KEEP_FOR, 2_500);
        assert!(!dir.path().join("2026-01-01").exists());
        assert!(dir.path().join("2026-01-02").exists());
        sweep(dir.path(), KEEP_FOR, 10);
        assert!(!dir.path().join("2026-01-02").exists());
        assert!(dir.path().join("2026-01-03").exists());
    }
}
