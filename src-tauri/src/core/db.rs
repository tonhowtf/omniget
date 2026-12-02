use std::path::PathBuf;
use std::sync::Arc;

use omniget_core::core::sqlite::{LazyDb, OpenOptions, SqliteDb};
use rusqlite::Connection;

const DB_FILE: &str = "omniget.db";
static DB: LazyDb = LazyDb::new();

fn db_path() -> Option<PathBuf> {
    crate::core::paths::app_data_dir().map(|d| d.join(DB_FILE))
}

fn handle() -> Option<Arc<SqliteDb>> {
    match DB.get_or_open(db_path, OpenOptions::default(), |_| Ok(())) {
        Ok(db) => Some(db),
        Err(e) => {
            tracing::error!("[db] failed to open omniget.db: {}", e);
            None
        }
    }
}

pub fn with_conn<T>(f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
    let db = handle()?;
    match db.read(f) {
        Ok(v) => Some(v),
        Err(e) => {
            tracing::warn!("[db] query failed: {}", e);
            None
        }
    }
}
