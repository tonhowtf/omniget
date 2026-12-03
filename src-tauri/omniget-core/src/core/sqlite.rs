use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rusqlite::{Connection, Transaction, TransactionBehavior};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Durability {
    Normal,
    Full,
}

#[derive(Debug, Clone, Copy)]
pub struct OpenOptions {
    pub durability: Durability,
    pub private: bool,
    pub busy_timeout: Duration,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            durability: Durability::Normal,
            private: false,
            busy_timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Debug)]
pub enum DbError {
    Io(std::io::Error),
    Sqlite(rusqlite::Error),
    LockPoisoned,
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "sqlite io error: {e}"),
            Self::Sqlite(e) => write!(f, "sqlite error: {e}"),
            Self::LockPoisoned => write!(f, "sqlite connection lock poisoned"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<std::io::Error> for DbError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<rusqlite::Error> for DbError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Sqlite(e)
    }
}

pub fn open_connection(
    path: &Path,
    opts: OpenOptions,
    init: impl FnOnce(&Connection) -> Result<(), rusqlite::Error>,
) -> Result<Connection, DbError> {
    let is_memory = path == Path::new(":memory:");
    if !is_memory {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                #[cfg(unix)]
                let existed = parent.exists();
                std::fs::create_dir_all(parent)?;
                #[cfg(unix)]
                if opts.private {
                    use std::os::unix::fs::PermissionsExt;
                    let perms = std::fs::Permissions::from_mode(0o700);
                    if existed {
                        let _ = std::fs::set_permissions(parent, perms);
                    } else {
                        std::fs::set_permissions(parent, perms)?;
                    }
                }
            }
        }
    }

    let conn = if is_memory {
        Connection::open_in_memory()?
    } else {
        Connection::open(path)?
    };

    conn.busy_timeout(opts.busy_timeout)?;
    if !is_memory {
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
    }
    let sync_mode = match opts.durability {
        Durability::Normal => "NORMAL",
        Durability::Full => "FULL",
    };
    conn.pragma_update(None, "synchronous", sync_mode)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.pragma_update(None, "temp_store", "MEMORY")?;

    #[cfg(unix)]
    if !is_memory && opts.private && path.exists() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }

    init(&conn)?;
    Ok(conn)
}

pub fn ensure_user_version(
    conn: &Connection,
    target: i32,
    migrate: impl FnOnce(&Connection, i32) -> Result<(), rusqlite::Error>,
) -> Result<(), rusqlite::Error> {
    let current: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if current < target {
        migrate(conn, current)?;
        conn.pragma_update(None, "user_version", target)?;
    }
    Ok(())
}

pub struct SqliteDb {
    conn: Mutex<Connection>,
}

impl SqliteDb {
    pub fn open(
        path: &Path,
        opts: OpenOptions,
        init: impl FnOnce(&Connection) -> Result<(), rusqlite::Error>,
    ) -> Result<Self, DbError> {
        let conn = open_connection(path, opts, init)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn open_memory(
        opts: OpenOptions,
        init: impl FnOnce(&Connection) -> Result<(), rusqlite::Error>,
    ) -> Result<Self, DbError> {
        Self::open(Path::new(":memory:"), opts, init)
    }

    pub fn read<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, rusqlite::Error>,
    ) -> Result<T, DbError> {
        let guard = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        Ok(f(&guard)?)
    }

    pub fn with_conn<T, E>(
        &self,
        map_poison: impl FnOnce() -> E,
        f: impl FnOnce(&mut Connection) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut guard = self.conn.lock().map_err(|_| map_poison())?;
        f(&mut guard)
    }

    pub fn tx<T>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, rusqlite::Error>,
    ) -> Result<T, DbError> {
        let mut guard = self.conn.lock().map_err(|_| DbError::LockPoisoned)?;
        let tx = guard.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let out = f(&tx)?;
        tx.commit()?;
        Ok(out)
    }

    pub fn tx_with<T, E>(
        &self,
        map_db: impl Fn(DbError) -> E,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, E>,
    ) -> Result<T, E> {
        let mut guard = self
            .conn
            .lock()
            .map_err(|_| map_db(DbError::LockPoisoned))?;
        let tx = guard
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| map_db(DbError::Sqlite(e)))?;
        let out = f(&tx)?;
        tx.commit().map_err(|e| map_db(DbError::Sqlite(e)))?;
        Ok(out)
    }
}

type DbSlots = Vec<(PathBuf, Arc<SqliteDb>)>;

pub struct LazyDb {
    slots: std::sync::RwLock<Option<DbSlots>>,
}

impl LazyDb {
    pub const fn new() -> Self {
        Self {
            slots: std::sync::RwLock::new(None),
        }
    }

    pub fn get_or_open(
        &self,
        path: impl FnOnce() -> Option<PathBuf>,
        opts: OpenOptions,
        init: impl FnOnce(&Connection) -> Result<(), rusqlite::Error>,
    ) -> Result<Arc<SqliteDb>, DbError> {
        let path = path().ok_or_else(|| {
            DbError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                "no data directory",
            ))
        })?;
        {
            let guard = self.slots.read().map_err(|_| DbError::LockPoisoned)?;
            if let Some(list) = guard.as_ref() {
                if let Some((_, db)) = list.iter().find(|(p, _)| p == &path) {
                    return Ok(Arc::clone(db));
                }
            }
        }
        let mut guard = self.slots.write().map_err(|_| DbError::LockPoisoned)?;
        let list = guard.get_or_insert_with(Vec::new);
        if let Some((_, db)) = list.iter().find(|(p, _)| p == &path) {
            return Ok(Arc::clone(db));
        }
        list.retain(|(p, _)| p.exists());
        let db = Arc::new(SqliteDb::open(&path, opts, init)?);
        list.push((path, Arc::clone(&db)));
        Ok(db)
    }
}

impl Default for LazyDb {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_applies_wal_busy_timeout_foreign_keys_and_private_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("private");
        let path = sub.join("store.sqlite3");
        let db = SqliteDb::open(
            &path,
            OpenOptions {
                durability: Durability::Full,
                private: true,
                ..Default::default()
            },
            |c| {
                ensure_user_version(c, 1, |c, prev| {
                    assert_eq!(prev, 0);
                    c.execute_batch(
                        "CREATE TABLE items(id INTEGER PRIMARY KEY, name TEXT NOT NULL);",
                    )
                })
            },
        )
        .unwrap();

        let (mode, fk, sync, timeout, ver): (String, i64, i64, i64, i32) = db
            .read(|c| {
                Ok((
                    c.pragma_query_value(None, "journal_mode", |r| r.get(0))?,
                    c.pragma_query_value(None, "foreign_keys", |r| r.get(0))?,
                    c.pragma_query_value(None, "synchronous", |r| r.get(0))?,
                    c.pragma_query_value(None, "busy_timeout", |r| r.get(0))?,
                    c.pragma_query_value(None, "user_version", |r| r.get(0))?,
                ))
            })
            .unwrap();
        assert_eq!(mode.to_ascii_lowercase(), "wal");
        assert_eq!(fk, 1);
        assert_eq!(sync, 2);
        assert_eq!(timeout, 5000);
        assert_eq!(ver, 1);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir_mode = std::fs::metadata(&sub).unwrap().permissions().mode() & 0o777;
            let file_mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(dir_mode, 0o700);
            assert_eq!(file_mode, 0o600);
        }
    }

    #[test]
    fn tx_rolls_back_on_error_and_commits_on_ok() {
        let db = SqliteDb::open_memory(OpenOptions::default(), |c| {
            c.execute_batch("CREATE TABLE kv(k TEXT PRIMARY KEY, v TEXT NOT NULL);")
        })
        .unwrap();

        let err: Result<(), &str> = db.tx_with(
            |_| "db",
            |tx| {
                tx.execute("INSERT INTO kv(k, v) VALUES('a', '1')", [])
                    .unwrap();
                Err("abort")
            },
        );
        assert_eq!(err, Err("abort"));
        let count: i64 = db
            .read(|c| c.query_row("SELECT count(*) FROM kv", [], |r| r.get(0)))
            .unwrap();
        assert_eq!(count, 0);

        db.tx(|tx| tx.execute("INSERT INTO kv(k, v) VALUES('a', '1')", []))
            .unwrap();
        let count: i64 = db
            .read(|c| c.query_row("SELECT count(*) FROM kv", [], |r| r.get(0)))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn lazy_db_isolates_distinct_paths_in_tests_and_runs_init_once_per_path() {
        static LAZY: LazyDb = LazyDb::new();
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let pa = a.path().join("db.sqlite3");
        let pb = b.path().join("db.sqlite3");
        let inits = std::sync::atomic::AtomicUsize::new(0);

        let dba1 = LAZY
            .get_or_open(
                || Some(pa.clone()),
                OpenOptions::default(),
                |c| {
                    inits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    c.execute_batch("CREATE TABLE t(v INTEGER);")
                },
            )
            .unwrap();
        let dba2 = LAZY
            .get_or_open(
                || Some(pa.clone()),
                OpenOptions::default(),
                |c| {
                    inits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    c.execute_batch("CREATE TABLE t(v INTEGER);")
                },
            )
            .unwrap();
        let dbb = LAZY
            .get_or_open(
                || Some(pb.clone()),
                OpenOptions::default(),
                |c| {
                    inits.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    c.execute_batch("CREATE TABLE t(v INTEGER);")
                },
            )
            .unwrap();

        assert!(Arc::ptr_eq(&dba1, &dba2));
        assert!(!Arc::ptr_eq(&dba1, &dbb));
        assert_eq!(inits.load(std::sync::atomic::Ordering::SeqCst), 2);
    }
}
