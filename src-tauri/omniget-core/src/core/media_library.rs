use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;

const DB_FILE: &str = "media_library.sqlite3";
const MAX_AI_CATEGORIES: usize = 8;
const MAX_AI_ITEMS_PER_BATCH: usize = 80;
const MAX_TRANSCRIPT_SNIPPET_CHARS: usize = 300;
const MAX_DESC_SNIPPET_CHARS: usize = 240;

#[derive(Debug, Error)]
pub enum LibraryError {
    #[error("library directory unavailable")]
    NoDataDir,
    #[error("item not found: {0}")]
    ItemNotFound(i64),
    #[error("category not found: {0}")]
    CategoryNotFound(i64),
    #[error("invalid argument: {0}")]
    InvalidArg(String),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("ai error: {0}")]
    Ai(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MediaKind {
    Video,
    Audio,
    Image,
    Page,
    Site,
}

impl MediaKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
            Self::Image => "image",
            Self::Page => "page",
            Self::Site => "site",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "audio" => Self::Audio,
            "image" => Self::Image,
            "page" => Self::Page,
            "site" => Self::Site,
            _ => Self::Video,
        }
    }

    pub fn infer_from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "mp3" | "m4a" | "flac" | "wav" | "ogg" | "opus" | "aac" | "wma" => Self::Audio,
            "jpg" | "jpeg" | "png" | "webp" | "gif" | "avif" | "heic" | "heif" | "bmp" | "tiff" => {
                Self::Image
            }
            "html" | "htm" | "mhtml" => Self::Page,
            _ => Self::Video,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryItem {
    pub id: i64,
    pub kind: MediaKind,
    pub title: String,
    pub description: String,
    pub source_site: String,
    pub source_url: String,
    pub file_path: String,
    pub thumb_path: String,
    pub duration_secs: Option<f64>,
    pub size_bytes: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub format: String,
    pub category_id: Option<i64>,
    pub category_name: Option<String>,
    pub category_locked: bool,
    pub transcript: String,
    pub is_clip: bool,
    pub is_live: bool,
    pub tags: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryCategory {
    pub id: i64,
    pub name: String,
    pub color: String,
    pub count: i64,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoriesSummary {
    pub categories: Vec<LibraryCategory>,
    pub uncategorized_count: i64,
    pub total_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct UpsertItemInput {
    pub kind: Option<MediaKind>,
    pub title: String,
    pub description: String,
    pub source_site: String,
    pub source_url: String,
    pub file_path: String,
    pub thumb_path: String,
    pub duration_secs: Option<f64>,
    pub size_bytes: i64,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub format: String,
    pub transcript: String,
    pub is_clip: bool,
    pub is_live: bool,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryQuery {
    pub q: Option<String>,
    pub kind: Option<String>,
    pub site: Option<String>,
    pub format: Option<String>,
    pub category_id: Option<i64>,
    pub uncategorized: bool,
    pub tag: Option<String>,
    pub days: Option<i64>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryPage {
    pub items: Vec<LibraryItem>,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClonedResource {
    pub url: String,
    pub rel_path: String,
    pub content_type: String,
    pub status: u16,
    pub body_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClonedSiteManifest {
    pub entry_url: String,
    pub title: String,
    pub captured_at: i64,
    pub resources: Vec<ClonedSiteEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClonedSiteEntry {
    pub url: String,
    pub rel_path: String,
    pub content_type: String,
    pub status: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiAssignment {
    pub item_id: i64,
    pub category: String,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiOrganizePlan {
    pub categories: Vec<String>,
    pub assignments: Vec<AiAssignment>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiApplyResult {
    pub categories_created: usize,
    pub items_updated: usize,
    pub tags_added: usize,
}

pub fn default_db_path() -> Result<PathBuf, LibraryError> {
    let dir = crate::core::paths::app_data_dir().ok_or(LibraryError::NoDataDir)?;
    Ok(dir.join(DB_FILE))
}

pub fn default_archive_dir() -> Result<PathBuf, LibraryError> {
    let dir = crate::core::paths::app_data_dir().ok_or(LibraryError::NoDataDir)?;
    Ok(dir.join("library"))
}

static DEFAULT_DB: crate::core::sqlite::LazyDb = crate::core::sqlite::LazyDb::new();
const MEDIA_LIBRARY_SCHEMA_VERSION: i32 = 1;

pub fn with_default<T>(
    f: impl FnOnce(&mut Connection) -> Result<T, LibraryError>,
) -> Result<T, LibraryError> {
    let db = DEFAULT_DB
        .get_or_open(
            || default_db_path().ok(),
            crate::core::sqlite::OpenOptions::default(),
            migrate_sqlite,
        )
        .map_err(|e| match e {
            crate::core::sqlite::DbError::Sqlite(se) => LibraryError::Db(se),
            crate::core::sqlite::DbError::Io(io) => LibraryError::Io(io),
            crate::core::sqlite::DbError::LockPoisoned => {
                LibraryError::InvalidArg("media library lock poisoned".into())
            }
        })?;
    db.with_conn(
        || LibraryError::InvalidArg("media library lock poisoned".into()),
        f,
    )
}

pub fn open_default() -> Result<Connection, LibraryError> {
    let path = default_db_path()?;
    open_at(&path)
}

pub fn open_at(path: &Path) -> Result<Connection, LibraryError> {
    crate::core::sqlite::open_connection(
        path,
        crate::core::sqlite::OpenOptions::default(),
        migrate_sqlite,
    )
    .map_err(|e| match e {
        crate::core::sqlite::DbError::Sqlite(se) => LibraryError::Db(se),
        crate::core::sqlite::DbError::Io(io) => LibraryError::Io(io),
        crate::core::sqlite::DbError::LockPoisoned => {
            LibraryError::InvalidArg("media library lock poisoned".into())
        }
    })
}

fn migrate_sqlite(conn: &Connection) -> Result<(), rusqlite::Error> {
    crate::core::sqlite::ensure_user_version(conn, MEDIA_LIBRARY_SCHEMA_VERSION, |c, _| {
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS categories (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                name TEXT NOT NULL UNIQUE COLLATE NOCASE,
                color TEXT NOT NULL DEFAULT '',
                created_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS items (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                kind TEXT NOT NULL,
                title TEXT NOT NULL,
                description TEXT NOT NULL DEFAULT '',
                source_site TEXT NOT NULL DEFAULT '',
                source_url TEXT NOT NULL DEFAULT '',
                file_path TEXT NOT NULL UNIQUE,
                thumb_path TEXT NOT NULL DEFAULT '',
                duration_secs REAL,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                width INTEGER,
                height INTEGER,
                format TEXT NOT NULL DEFAULT '',
                category_id INTEGER REFERENCES categories(id) ON DELETE SET NULL,
                category_locked INTEGER NOT NULL DEFAULT 0,
                transcript TEXT NOT NULL DEFAULT '',
                is_clip INTEGER NOT NULL DEFAULT 0,
                is_live INTEGER NOT NULL DEFAULT 0,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS item_tags (
                item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
                tag TEXT NOT NULL COLLATE NOCASE,
                source TEXT NOT NULL DEFAULT 'user',
                PRIMARY KEY (item_id, tag)
            );
            CREATE INDEX IF NOT EXISTS idx_items_source_url ON items(source_url);
            CREATE INDEX IF NOT EXISTS idx_items_kind ON items(kind);
            CREATE INDEX IF NOT EXISTS idx_items_category ON items(category_id);
            CREATE INDEX IF NOT EXISTS idx_items_created ON items(created_at DESC);
            CREATE INDEX IF NOT EXISTS idx_item_tags_tag ON item_tags(tag COLLATE NOCASE);",
        )
    })
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

fn load_tags(conn: &Connection, item_id: i64) -> Result<Vec<String>, LibraryError> {
    let mut stmt = conn.prepare("SELECT tag FROM item_tags WHERE item_id = ?1 ORDER BY tag ASC")?;
    let rows = stmt
        .query_map(params![item_id], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

fn load_tags_batch(
    conn: &Connection,
    ids: &[i64],
) -> Result<std::collections::HashMap<i64, Vec<String>>, LibraryError> {
    let mut map: std::collections::HashMap<i64, Vec<String>> =
        std::collections::HashMap::with_capacity(ids.len());
    if ids.is_empty() {
        return Ok(map);
    }
    const BATCH: usize = 32;
    let mut stmt = conn.prepare_cached(
        "SELECT item_id, tag FROM item_tags WHERE item_id IN (\
         ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,\
         ?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32)",
    )?;
    for chunk in ids.chunks(BATCH) {
        let pad = chunk[chunk.len() - 1];
        let mut params_arr = [pad; BATCH];
        params_arr[..chunk.len()].copy_from_slice(chunk);
        let mut rows = stmt.query(rusqlite::params_from_iter(params_arr.iter()))?;
        while let Some(row) = rows.next()? {
            let item_id: i64 = row.get(0)?;
            let tag: String = row.get(1)?;
            map.entry(item_id).or_default().push(tag);
        }
    }
    for tags in map.values_mut() {
        tags.sort_unstable_by(|a, b| {
            a.to_ascii_lowercase()
                .cmp(&b.to_ascii_lowercase())
                .then_with(|| a.cmp(b))
        });
    }
    Ok(map)
}

fn row_to_item_with_tags(
    row: &rusqlite::Row<'_>,
    tags: Vec<String>,
) -> Result<LibraryItem, LibraryError> {
    let id: i64 = row.get(0)?;
    let kind_str: String = row.get(1)?;
    Ok(LibraryItem {
        id,
        kind: MediaKind::parse(&kind_str),
        title: row.get(2)?,
        description: row.get(3)?,
        source_site: row.get(4)?,
        source_url: row.get(5)?,
        file_path: row.get(6)?,
        thumb_path: row.get(7)?,
        duration_secs: row.get(8)?,
        size_bytes: row.get(9)?,
        width: row.get(10)?,
        height: row.get(11)?,
        format: row.get(12)?,
        category_id: row.get(13)?,
        category_name: row.get(14)?,
        category_locked: row.get::<_, i64>(15)? != 0,
        transcript: row.get(16)?,
        is_clip: row.get::<_, i64>(17)? != 0,
        is_live: row.get::<_, i64>(18)? != 0,
        tags,
        created_at: row.get(19)?,
        updated_at: row.get(20)?,
    })
}

fn row_to_item(conn: &Connection, row: &rusqlite::Row<'_>) -> Result<LibraryItem, LibraryError> {
    let id: i64 = row.get(0)?;
    let tags = load_tags(conn, id)?;
    row_to_item_with_tags(row, tags)
}

const SELECT_ITEM_COLS: &str =
    "i.id, i.kind, i.title, i.description, i.source_site, i.source_url, \
    i.file_path, i.thumb_path, i.duration_secs, i.size_bytes, i.width, i.height, i.format, \
    i.category_id, c.name, i.category_locked, i.transcript, i.is_clip, i.is_live, \
    i.created_at, i.updated_at";

pub fn upsert_item(
    conn: &Connection,
    input: &UpsertItemInput,
) -> Result<LibraryItem, LibraryError> {
    let file_path = input.file_path.trim();
    if file_path.is_empty() {
        return Err(LibraryError::InvalidArg("file_path is required".into()));
    }
    let kind = input
        .kind
        .unwrap_or_else(|| MediaKind::infer_from_path(Path::new(file_path)));
    let title = if input.title.trim().is_empty() {
        Path::new(file_path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Untitled")
            .to_string()
    } else {
        input.title.trim().to_string()
    };
    let size_bytes = if input.size_bytes > 0 {
        input.size_bytes
    } else {
        std::fs::metadata(file_path)
            .map(|m| m.len() as i64)
            .unwrap_or(0)
    };
    let format = if input.format.trim().is_empty() {
        Path::new(file_path)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    } else {
        input.format.trim().to_ascii_lowercase()
    };
    let ts = now_secs();

    conn.execute(
        "INSERT INTO items (
            kind, title, description, source_site, source_url, file_path, thumb_path,
            duration_secs, size_bytes, width, height, format, transcript, is_clip, is_live,
            created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?16)
        ON CONFLICT(file_path) DO UPDATE SET
            kind = excluded.kind,
            title = excluded.title,
            description = CASE WHEN excluded.description != '' THEN excluded.description ELSE items.description END,
            source_site = CASE WHEN excluded.source_site != '' THEN excluded.source_site ELSE items.source_site END,
            source_url = CASE WHEN excluded.source_url != '' THEN excluded.source_url ELSE items.source_url END,
            thumb_path = CASE WHEN excluded.thumb_path != '' THEN excluded.thumb_path ELSE items.thumb_path END,
            duration_secs = COALESCE(excluded.duration_secs, items.duration_secs),
            size_bytes = CASE WHEN excluded.size_bytes > 0 THEN excluded.size_bytes ELSE items.size_bytes END,
            width = COALESCE(excluded.width, items.width),
            height = COALESCE(excluded.height, items.height),
            format = CASE WHEN excluded.format != '' THEN excluded.format ELSE items.format END,
            transcript = CASE WHEN excluded.transcript != '' THEN excluded.transcript ELSE items.transcript END,
            is_clip = excluded.is_clip,
            is_live = excluded.is_live,
            updated_at = excluded.updated_at",
        params![
            kind.as_str(),
            title,
            input.description.trim(),
            input.source_site.trim(),
            input.source_url.trim(),
            file_path,
            input.thumb_path.trim(),
            input.duration_secs,
            size_bytes,
            input.width,
            input.height,
            format,
            input.transcript,
            i64::from(input.is_clip),
            i64::from(input.is_live),
            ts,
        ],
    )?;

    let id: i64 = conn.query_row(
        "SELECT id FROM items WHERE file_path = ?1",
        params![file_path],
        |r| r.get(0),
    )?;

    for raw_tag in &input.tags {
        let tag = raw_tag.trim();
        if !tag.is_empty() {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO item_tags (item_id, tag, source) VALUES (?1, ?2, 'user')",
                params![id, tag],
            );
        }
    }

    get_item(conn, id)
}

pub fn get_item(conn: &Connection, id: i64) -> Result<LibraryItem, LibraryError> {
    let sql = format!(
        "SELECT {SELECT_ITEM_COLS} FROM items i LEFT JOIN categories c ON i.category_id = c.id WHERE i.id = ?1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(params![id])?;
    let Some(row) = rows.next()? else {
        return Err(LibraryError::ItemNotFound(id));
    };
    row_to_item(conn, row)
}

pub fn query_items(conn: &Connection, q: &LibraryQuery) -> Result<LibraryPage, LibraryError> {
    let mut clauses: Vec<String> = Vec::new();
    let mut values: Vec<rusqlite::types::Value> = Vec::new();

    if let Some(ref kind) = q.kind {
        let k = kind.trim().to_ascii_lowercase();
        if k == "web" {
            clauses.push("i.kind IN ('page', 'site')".to_string());
        } else if !k.is_empty() && k != "all" {
            values.push(k.into());
            clauses.push(format!("i.kind = ?{}", values.len()));
        }
    }

    if let Some(ref site) = q.site {
        let s = site.trim();
        if !s.is_empty() {
            values.push(format!("%{}%", s.to_ascii_lowercase()).into());
            clauses.push(format!("LOWER(i.source_site) LIKE ?{}", values.len()));
        }
    }

    if let Some(ref format) = q.format {
        let f = format.trim().trim_start_matches('.');
        if !f.is_empty() {
            values.push(f.to_ascii_lowercase().into());
            clauses.push(format!("LOWER(i.format) = ?{}", values.len()));
        }
    }

    if q.uncategorized {
        clauses.push("i.category_id IS NULL".to_string());
    } else if let Some(cid) = q.category_id {
        values.push(cid.into());
        clauses.push(format!("i.category_id = ?{}", values.len()));
    }

    if let Some(ref tag) = q.tag {
        let t = tag.trim();
        if !t.is_empty() {
            values.push(t.to_string().into());
            clauses.push(format!(
                "EXISTS (SELECT 1 FROM item_tags it WHERE it.item_id = i.id AND LOWER(it.tag) = LOWER(?{}))",
                values.len()
            ));
        }
    }

    if let Some(days) = q.days {
        if days > 0 {
            let cutoff = now_secs() - days * 86_400;
            values.push(cutoff.into());
            clauses.push(format!("i.created_at >= ?{}", values.len()));
        }
    }

    if let Some(ref search) = q.q {
        let s = search.trim();
        if !s.is_empty() {
            let like = format!("%{}%", s.to_ascii_lowercase());
            values.push(like.into());
            let idx = values.len();
            clauses.push(format!(
                "(LOWER(i.title) LIKE ?{idx} OR LOWER(i.description) LIKE ?{idx} \
                 OR LOWER(i.transcript) LIKE ?{idx} OR LOWER(i.source_site) LIKE ?{idx} \
                 OR EXISTS (SELECT 1 FROM item_tags it WHERE it.item_id = i.id AND LOWER(it.tag) LIKE ?{idx}))"
            ));
        }
    }

    let where_sql = if clauses.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", clauses.join(" AND "))
    };

    let count_sql = format!("SELECT COUNT(*) FROM items i {where_sql}");
    let total: i64 =
        conn.query_row(&count_sql, rusqlite::params_from_iter(values.iter()), |r| {
            r.get(0)
        })?;

    let limit = q.limit.unwrap_or(60).clamp(1, 200) as i64;
    let offset = q.offset.unwrap_or(0) as i64;
    values.push(limit.into());
    let lim_idx = values.len();
    values.push(offset.into());
    let off_idx = values.len();

    let list_sql = format!(
        "SELECT {SELECT_ITEM_COLS} FROM items i \
         LEFT JOIN categories c ON i.category_id = c.id \
         {where_sql} ORDER BY i.created_at DESC, i.id DESC LIMIT ?{lim_idx} OFFSET ?{off_idx}"
    );

    let mut stmt = conn.prepare(&list_sql)?;
    let mut rows = stmt.query(rusqlite::params_from_iter(values.iter()))?;
    let mut items = Vec::new();
    while let Some(row) = rows.next()? {
        items.push(row_to_item_with_tags(row, Vec::new())?);
    }
    drop(rows);
    drop(stmt);

    let ids: Vec<i64> = items.iter().map(|i| i.id).collect();
    let mut tags_map = load_tags_batch(conn, &ids)?;
    for item in &mut items {
        if let Some(tags) = tags_map.remove(&item.id) {
            item.tags = tags;
        }
    }

    Ok(LibraryPage { items, total })
}

pub fn delete_item(conn: &Connection, id: i64, trash_file: bool) -> Result<(), LibraryError> {
    let item = get_item(conn, id)?;
    conn.execute("DELETE FROM items WHERE id = ?1", params![id])?;
    if trash_file {
        let p = Path::new(&item.file_path);
        if p.exists() {
            let _ = trash::delete(p);
        }
    }
    Ok(())
}

pub fn check_url_downloaded(
    conn: &Connection,
    url: &str,
) -> Result<Option<LibraryItem>, LibraryError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    // WHY: partial clips, live recordings, and archived web pages must not mark a video URL as already downloaded.
    let sql = format!(
        "SELECT {SELECT_ITEM_COLS} FROM items i \
         LEFT JOIN categories c ON i.category_id = c.id \
         WHERE i.source_url = ?1 AND i.is_clip = 0 AND i.is_live = 0 \
         AND i.kind NOT IN ('page', 'site') \
         ORDER BY i.created_at DESC LIMIT 1"
    );
    let mut stmt = conn.prepare(&sql)?;
    let mut rows = stmt.query(params![trimmed])?;
    if let Some(row) = rows.next()? {
        Ok(Some(row_to_item(conn, row)?))
    } else {
        Ok(None)
    }
}

pub fn list_categories(conn: &Connection) -> Result<CategoriesSummary, LibraryError> {
    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.color, COUNT(i.id), c.created_at \
         FROM categories c \
         LEFT JOIN items i ON i.category_id = c.id \
         GROUP BY c.id \
         ORDER BY COUNT(i.id) DESC, c.name ASC",
    )?;
    let categories = stmt
        .query_map([], |row| {
            Ok(LibraryCategory {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                count: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let uncategorized_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM items WHERE category_id IS NULL",
        [],
        |r| r.get(0),
    )?;
    let total_count: i64 = conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))?;

    Ok(CategoriesSummary {
        categories,
        uncategorized_count,
        total_count,
    })
}

pub fn create_category(
    conn: &Connection,
    name: &str,
    color: &str,
) -> Result<LibraryCategory, LibraryError> {
    let clean = name.trim();
    if clean.is_empty() {
        return Err(LibraryError::InvalidArg("category name is required".into()));
    }
    let ts = now_secs();
    conn.execute(
        "INSERT OR IGNORE INTO categories (name, color, created_at) VALUES (?1, ?2, ?3)",
        params![clean, color.trim(), ts],
    )?;
    let (id, stored_name, stored_color, created_at): (i64, String, String, i64) = conn.query_row(
        "SELECT id, name, color, created_at FROM categories WHERE LOWER(name) = LOWER(?1)",
        params![clean],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM items WHERE category_id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    Ok(LibraryCategory {
        id,
        name: stored_name,
        color: stored_color,
        count,
        created_at,
    })
}

pub fn rename_category(
    conn: &Connection,
    id: i64,
    new_name: &str,
) -> Result<LibraryCategory, LibraryError> {
    let clean = new_name.trim();
    if clean.is_empty() {
        return Err(LibraryError::InvalidArg("category name is required".into()));
    }
    let updated = conn.execute(
        "UPDATE categories SET name = ?1 WHERE id = ?2",
        params![clean, id],
    )?;
    if updated == 0 {
        return Err(LibraryError::CategoryNotFound(id));
    }
    let (stored_name, stored_color, created_at): (String, String, i64) = conn.query_row(
        "SELECT name, color, created_at FROM categories WHERE id = ?1",
        params![id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM items WHERE category_id = ?1",
        params![id],
        |r| r.get(0),
    )?;
    Ok(LibraryCategory {
        id,
        name: stored_name,
        color: stored_color,
        count,
        created_at,
    })
}

pub fn merge_categories(
    conn: &mut Connection,
    from_id: i64,
    into_id: i64,
) -> Result<usize, LibraryError> {
    if from_id == into_id {
        return Ok(0);
    }
    let tx = conn.transaction()?;
    let exists_from: Option<i64> = tx
        .query_row(
            "SELECT id FROM categories WHERE id = ?1",
            params![from_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists_from.is_none() {
        return Err(LibraryError::CategoryNotFound(from_id));
    }
    let exists_into: Option<i64> = tx
        .query_row(
            "SELECT id FROM categories WHERE id = ?1",
            params![into_id],
            |r| r.get(0),
        )
        .optional()?;
    if exists_into.is_none() {
        return Err(LibraryError::CategoryNotFound(into_id));
    }
    let moved = tx.execute(
        "UPDATE items SET category_id = ?1, updated_at = ?2 WHERE category_id = ?3",
        params![into_id, now_secs(), from_id],
    )?;
    tx.execute("DELETE FROM categories WHERE id = ?1", params![from_id])?;
    tx.commit()?;
    Ok(moved)
}

pub fn delete_category(conn: &Connection, id: i64) -> Result<(), LibraryError> {
    let deleted = conn.execute("DELETE FROM categories WHERE id = ?1", params![id])?;
    if deleted == 0 {
        return Err(LibraryError::CategoryNotFound(id));
    }
    Ok(())
}

pub fn set_item_category(
    conn: &Connection,
    item_id: i64,
    category_id: Option<i64>,
    manual: bool,
) -> Result<(), LibraryError> {
    let locked = i64::from(manual);
    let updated = conn.execute(
        "UPDATE items SET category_id = ?1, category_locked = CASE WHEN ?2 = 1 THEN 1 ELSE category_locked END, updated_at = ?3 WHERE id = ?4",
        params![category_id, locked, now_secs(), item_id],
    )?;
    if updated == 0 {
        return Err(LibraryError::ItemNotFound(item_id));
    }
    Ok(())
}

pub fn set_item_category_by_name(
    conn: &Connection,
    item_id: i64,
    category_name: &str,
    manual: bool,
) -> Result<LibraryCategory, LibraryError> {
    let cat = create_category(conn, category_name, "")?;
    set_item_category(conn, item_id, Some(cat.id), manual)?;
    Ok(cat)
}

pub fn add_tag(
    conn: &Connection,
    item_id: i64,
    tag: &str,
    source: &str,
) -> Result<(), LibraryError> {
    let clean = tag.trim();
    if clean.is_empty() {
        return Err(LibraryError::InvalidArg("tag cannot be empty".into()));
    }
    let _ = get_item(conn, item_id)?;
    conn.execute(
        "INSERT OR IGNORE INTO item_tags (item_id, tag, source) VALUES (?1, ?2, ?3)",
        params![item_id, clean, source],
    )?;
    conn.execute(
        "UPDATE items SET updated_at = ?1 WHERE id = ?2",
        params![now_secs(), item_id],
    )?;
    Ok(())
}

pub fn remove_tag(conn: &Connection, item_id: i64, tag: &str) -> Result<(), LibraryError> {
    conn.execute(
        "DELETE FROM item_tags WHERE item_id = ?1 AND LOWER(tag) = LOWER(?2)",
        params![item_id, tag.trim()],
    )?;
    Ok(())
}

pub fn update_transcript(
    conn: &Connection,
    item_id: i64,
    transcript: &str,
) -> Result<(), LibraryError> {
    let updated = conn.execute(
        "UPDATE items SET transcript = ?1, updated_at = ?2 WHERE id = ?3",
        params![transcript, now_secs(), item_id],
    )?;
    if updated == 0 {
        return Err(LibraryError::ItemNotFound(item_id));
    }
    Ok(())
}

fn is_windows_reserved_stem(stem: &str) -> bool {
    let lower = stem.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

pub fn sanitize_archive_relpath(rel: &str) -> Result<PathBuf, LibraryError> {
    let normalized = rel.replace('\\', "/");
    let mut out = PathBuf::new();
    for part in normalized.split('/') {
        let p = part.trim();
        if p.is_empty() || p == "." {
            continue;
        }
        if p == ".." {
            return Err(LibraryError::InvalidArg(format!(
                "path traversal not allowed: {rel}"
            )));
        }
        let cleaned = crate::core::conflict::sanitize_portable(p);
        let stem = Path::new(&cleaned)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let safe_part = if is_windows_reserved_stem(stem) {
            format!("_{cleaned}")
        } else {
            cleaned
        };
        out.push(sanitize_filename::sanitize(safe_part));
    }
    if out.as_os_str().is_empty() {
        out.push("index.html");
    }
    Ok(out)
}

fn slug_for_archive(title: &str, url: &str) -> String {
    let base = if !title.trim().is_empty() {
        title.trim()
    } else {
        url.trim()
    };
    let safe = sanitize_filename::sanitize(base);
    let truncated: String = safe.chars().take(64).collect();
    let trimmed = truncated.trim().trim_matches('.');
    let stem = if trimmed.is_empty() { "page" } else { trimmed };
    let ts = now_secs();
    format!("{stem}-{ts}")
}

fn host_from_url(raw: &str) -> String {
    url::Url::parse(raw)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_string()))
        .unwrap_or_default()
}

pub fn save_web_page(
    conn: &Connection,
    archive_dir: &Path,
    url: &str,
    title: &str,
    html: &str,
) -> Result<LibraryItem, LibraryError> {
    let pages_dir = archive_dir.join("pages");
    std::fs::create_dir_all(&pages_dir)?;
    let slug = slug_for_archive(title, url);
    let file_path = pages_dir.join(format!("{slug}.html"));
    std::fs::write(&file_path, html.as_bytes())?;

    let input = UpsertItemInput {
        kind: Some(MediaKind::Page),
        title: if title.trim().is_empty() {
            host_from_url(url)
        } else {
            title.trim().to_string()
        },
        description: String::new(),
        source_site: host_from_url(url),
        source_url: url.trim().to_string(),
        file_path: file_path.to_string_lossy().to_string(),
        thumb_path: String::new(),
        duration_secs: None,
        size_bytes: html.len() as i64,
        width: None,
        height: None,
        format: "html".to_string(),
        transcript: String::new(),
        is_clip: false,
        is_live: false,
        tags: vec!["webpage".to_string()],
    };
    upsert_item(conn, &input)
}

pub fn save_cloned_site(
    conn: &Connection,
    archive_dir: &Path,
    entry_url: &str,
    title: &str,
    resources: &[ClonedResource],
) -> Result<LibraryItem, LibraryError> {
    use base64::Engine as _;

    if resources.is_empty() {
        return Err(LibraryError::InvalidArg(
            "cloned site requires at least one resource".into(),
        ));
    }
    let sites_dir = archive_dir.join("sites");
    let slug = slug_for_archive(title, entry_url);
    let site_root = sites_dir.join(&slug);
    let files_root = site_root.join("files");
    std::fs::create_dir_all(&files_root)?;

    let mut manifest_entries = Vec::with_capacity(resources.len());
    let mut total_bytes: i64 = 0;

    for res in resources {
        let rel = sanitize_archive_relpath(&res.rel_path)?;
        let dst = files_root.join(&rel);
        if let Some(parent) = dst.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(res.body_base64.trim())
            .map_err(|e| LibraryError::InvalidArg(format!("invalid base64 resource: {e}")))?;
        total_bytes += decoded.len() as i64;
        std::fs::write(&dst, &decoded)?;
        manifest_entries.push(ClonedSiteEntry {
            url: res.url.clone(),
            rel_path: rel.to_string_lossy().replace('\\', "/"),
            content_type: res.content_type.clone(),
            status: res.status,
        });
    }

    let manifest = ClonedSiteManifest {
        entry_url: entry_url.trim().to_string(),
        title: title.trim().to_string(),
        captured_at: now_secs(),
        resources: manifest_entries,
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| LibraryError::InvalidArg(e.to_string()))?;
    std::fs::write(site_root.join("manifest.json"), manifest_json.as_bytes())?;

    let input = UpsertItemInput {
        kind: Some(MediaKind::Site),
        title: if title.trim().is_empty() {
            host_from_url(entry_url)
        } else {
            title.trim().to_string()
        },
        description: format!("{} archived resources", resources.len()),
        source_site: host_from_url(entry_url),
        source_url: entry_url.trim().to_string(),
        file_path: site_root.to_string_lossy().to_string(),
        thumb_path: String::new(),
        duration_secs: None,
        size_bytes: total_bytes,
        width: None,
        height: None,
        format: "site".to_string(),
        transcript: String::new(),
        is_clip: false,
        is_live: false,
        tags: vec!["site-clone".to_string()],
    };
    upsert_item(conn, &input)
}

fn truncate_chars(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

pub fn build_ai_organize_prompt(items: &[LibraryItem], existing_categories: &[String]) -> String {
    let payload: Vec<serde_json::Value> = items
        .iter()
        .take(MAX_AI_ITEMS_PER_BATCH)
        .map(|it| {
            let mut obj = serde_json::json!({
                "id": it.id,
                "kind": it.kind.as_str(),
                "title": truncate_chars(&it.title, 120),
                "source": it.source_site,
            });
            if !it.description.trim().is_empty() {
                obj["description"] = serde_json::Value::String(truncate_chars(
                    &it.description,
                    MAX_DESC_SNIPPET_CHARS,
                ));
            }
            if !it.transcript.trim().is_empty() {
                obj["transcript_start"] = serde_json::Value::String(truncate_chars(
                    &it.transcript,
                    MAX_TRANSCRIPT_SNIPPET_CHARS,
                ));
            }
            obj
        })
        .collect();

    serde_json::json!({
        "existing_categories": existing_categories,
        "max_categories": MAX_AI_CATEGORIES,
        "items": payload,
    })
    .to_string()
}

pub fn parse_ai_organize_response(raw: &str) -> Result<AiOrganizePlan, LibraryError> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .map(|s| s.trim())
        .and_then(|s| s.strip_suffix("```"))
        .map(|s| s.trim())
        .unwrap_or(trimmed);

    let json_slice = match (stripped.find('{'), stripped.rfind('}')) {
        (Some(start), Some(end)) if end >= start => &stripped[start..=end],
        _ => stripped,
    };

    let mut plan: AiOrganizePlan = serde_json::from_str(json_slice)
        .map_err(|e| LibraryError::Ai(format!("invalid AI organization JSON: {e}")))?;

    let mut seen = HashSet::new();
    let mut clean_cats = Vec::new();
    for cat in plan.categories {
        let name = cat.trim().to_string();
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if seen.insert(key) {
            clean_cats.push(name);
            if clean_cats.len() >= MAX_AI_CATEGORIES {
                break;
            }
        }
    }

    let allowed: HashSet<String> = clean_cats.iter().map(|c| c.to_ascii_lowercase()).collect();
    plan.categories = clean_cats;
    plan.assignments.retain_mut(|a| {
        a.category = a.category.trim().to_string();
        a.tags = a
            .tags
            .iter()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .take(5)
            .collect();
        !a.category.is_empty() && allowed.contains(&a.category.to_ascii_lowercase())
    });

    if plan.categories.is_empty() {
        return Err(LibraryError::Ai(
            "AI response contained no valid categories".into(),
        ));
    }

    Ok(plan)
}

pub async fn propose_ai_organization(
    items: Vec<LibraryItem>,
    existing_categories: Vec<String>,
) -> Result<AiOrganizePlan, LibraryError> {
    if items.is_empty() {
        return Err(LibraryError::InvalidArg(
            "no unlocked items available to organize".into(),
        ));
    }
    let system = "You organize a user's personal media library into concise, intuitive categories \
        (at most 8 categories total) and 1 to 3 short tags per item. Reuse existing_categories \
        whenever appropriate. Respond with strictly valid JSON matching: \
        {\"categories\":[\"Name\"],\"assignments\":[{\"item_id\":1,\"category\":\"Name\",\"tags\":[\"tag1\"]}]}. \
        No prose or markdown outside the JSON object.";
    let user = build_ai_organize_prompt(&items, &existing_categories);
    let reply = crate::core::ai::chat(system, &user)
        .await
        .map_err(LibraryError::Ai)?;
    parse_ai_organize_response(&reply)
}

pub fn apply_ai_organization(
    conn: &mut Connection,
    plan: &AiOrganizePlan,
) -> Result<AiApplyResult, LibraryError> {
    let tx = conn.transaction()?;
    let mut cat_ids: BTreeMap<String, i64> = BTreeMap::new();
    let mut categories_created = 0usize;

    {
        let mut stmt = tx.prepare("SELECT id, name FROM categories")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (id, name) = row?;
            cat_ids.insert(name.to_ascii_lowercase(), id);
        }
    }

    let ts = now_secs();
    for raw_name in &plan.categories {
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if let std::collections::btree_map::Entry::Vacant(e) = cat_ids.entry(key) {
            tx.execute(
                "INSERT INTO categories (name, color, created_at) VALUES (?1, '', ?2)",
                params![name, ts],
            )?;
            e.insert(tx.last_insert_rowid());
            categories_created += 1;
        }
    }

    let mut items_updated = 0usize;
    let mut tags_added = 0usize;

    for a in &plan.assignments {
        let Some(&cid) = cat_ids.get(&a.category.trim().to_ascii_lowercase()) else {
            continue;
        };
        // WHY: never overwrite a category that the user manually assigned.
        let changed = tx.execute(
            "UPDATE items SET category_id = ?1, updated_at = ?2 WHERE id = ?3 AND category_locked = 0",
            params![cid, ts, a.item_id],
        )?;
        if changed > 0 {
            items_updated += 1;
        }
        for tag in &a.tags {
            let clean = tag.trim();
            if !clean.is_empty() {
                let inserted = tx.execute(
                    "INSERT OR IGNORE INTO item_tags (item_id, tag, source) VALUES (?1, ?2, 'ai')",
                    params![a.item_id, clean],
                )?;
                tags_added += inserted;
            }
        }
    }

    tx.commit()?;
    Ok(AiApplyResult {
        categories_created,
        items_updated,
        tags_added,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_conn() -> (tempfile::TempDir, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let conn = open_at(&dir.path().join("lib.sqlite3")).unwrap();
        (dir, conn)
    }

    #[test]
    fn query_filters_by_format_ignoring_case_and_dot() {
        let (_dir, conn) = temp_conn();
        for (name, format) in [("a", "mp4"), ("b", "MP3")] {
            upsert_item(
                &conn,
                &UpsertItemInput {
                    title: name.into(),
                    file_path: format!("/tmp/{name}.{format}"),
                    format: format.into(),
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let found = query_items(
            &conn,
            &LibraryQuery {
                format: Some(".mp3".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found.total, 1);
        assert_eq!(found.items[0].title, "b");
    }

    #[test]
    fn upsert_query_and_transcript_search() {
        let (_dir, conn) = temp_conn();
        let item = upsert_item(
            &conn,
            &UpsertItemInput {
                kind: Some(MediaKind::Video),
                title: "Rust Concurrency Deep Dive".into(),
                source_site: "YouTube".into(),
                source_url: "https://youtube.com/watch?v=abc".into(),
                file_path: "/tmp/rust-concurrency.mp4".into(),
                transcript: "Today we explain async channels and lock-free queues".into(),
                tags: vec!["rust".into(), "systems".into()],
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(item.kind, MediaKind::Video);
        assert_eq!(item.tags, vec!["rust", "systems"]);

        let found = query_items(
            &conn,
            &LibraryQuery {
                q: Some("lock-free".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found.total, 1);
        assert_eq!(found.items[0].id, item.id);
    }

    #[test]
    fn clip_and_live_do_not_mark_url_as_already_downloaded() {
        let (_dir, conn) = temp_conn();
        upsert_item(
            &conn,
            &UpsertItemInput {
                kind: Some(MediaKind::Video),
                title: "Clip".into(),
                source_url: "https://example.com/v1".into(),
                file_path: "/tmp/clip.mp4".into(),
                is_clip: true,
                ..Default::default()
            },
        )
        .unwrap();
        upsert_item(
            &conn,
            &UpsertItemInput {
                kind: Some(MediaKind::Video),
                title: "Live".into(),
                source_url: "https://example.com/live".into(),
                file_path: "/tmp/live.mp4".into(),
                is_live: true,
                ..Default::default()
            },
        )
        .unwrap();

        assert!(check_url_downloaded(&conn, "https://example.com/v1")
            .unwrap()
            .is_none());
        assert!(check_url_downloaded(&conn, "https://example.com/live")
            .unwrap()
            .is_none());

        upsert_item(
            &conn,
            &UpsertItemInput {
                kind: Some(MediaKind::Video),
                title: "Full".into(),
                source_url: "https://example.com/v1".into(),
                file_path: "/tmp/full.mp4".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let hit = check_url_downloaded(&conn, "https://example.com/v1")
            .unwrap()
            .unwrap();
        assert_eq!(hit.title, "Full");
    }

    #[test]
    fn category_crud_merge_and_manual_lock() {
        let (_dir, mut conn) = temp_conn();
        let item1 = upsert_item(
            &conn,
            &UpsertItemInput {
                title: "Manual Item".into(),
                file_path: "/tmp/m1.mp4".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let item2 = upsert_item(
            &conn,
            &UpsertItemInput {
                title: "Auto Item".into(),
                file_path: "/tmp/m2.mp4".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let c1 = create_category(&conn, "Tutorials", "#3b82f6").unwrap();
        let c2 = create_category(&conn, "Guides", "#10b981").unwrap();
        set_item_category(&conn, item1.id, Some(c1.id), true).unwrap();

        let plan = parse_ai_organize_response(
            r#"```json
            {"categories":["Coding","Music"],"assignments":[
                {"item_id":1,"category":"Music","tags":["ai-tag"]},
                {"item_id":2,"category":"Coding","tags":["dev"]}
            ]}
            ```"#,
        )
        .unwrap();
        let res = apply_ai_organization(&mut conn, &plan).unwrap();
        assert_eq!(res.categories_created, 2);
        assert_eq!(res.items_updated, 1);

        let updated1 = get_item(&conn, item1.id).unwrap();
        assert_eq!(updated1.category_id, Some(c1.id));
        assert!(updated1.category_locked);

        let updated2 = get_item(&conn, item2.id).unwrap();
        assert_eq!(updated2.category_name.as_deref(), Some("Coding"));
        assert!(updated2.tags.contains(&"dev".to_string()));

        let moved = merge_categories(&mut conn, c1.id, c2.id).unwrap();
        assert_eq!(moved, 1);
        assert_eq!(get_item(&conn, item1.id).unwrap().category_id, Some(c2.id));
    }

    #[test]
    fn save_web_page_and_cloned_site_sanitize_paths() {
        let (dir, conn) = temp_conn();
        let archive = dir.path().join("library");
        let page = save_web_page(
            &conn,
            &archive,
            "https://example.com/docs",
            "Example Docs",
            "<!doctype html><html><body>Hello</body></html>",
        )
        .unwrap();
        assert_eq!(page.kind, MediaKind::Page);
        assert!(Path::new(&page.file_path).is_file());

        use base64::Engine as _;
        let site = save_cloned_site(
            &conn,
            &archive,
            "https://example.com/",
            "Example Site",
            &[
                ClonedResource {
                    url: "https://example.com/".into(),
                    rel_path: "index.html".into(),
                    content_type: "text/html".into(),
                    status: 200,
                    body_base64: base64::engine::general_purpose::STANDARD
                        .encode(b"<html>ok</html>"),
                },
                ClonedResource {
                    url: "https://example.com/nul.js".into(),
                    rel_path: "assets/nul.js".into(),
                    content_type: "application/javascript".into(),
                    status: 200,
                    body_base64: base64::engine::general_purpose::STANDARD
                        .encode(b"console.log(1)"),
                },
            ],
        )
        .unwrap();
        assert_eq!(site.kind, MediaKind::Site);
        assert!(Path::new(&site.file_path)
            .join("files/assets/_nul.js")
            .is_file());
        assert!(sanitize_archive_relpath("../secret.txt").is_err());

        let web_only = query_items(
            &conn,
            &LibraryQuery {
                kind: Some("web".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(web_only.total, 2);
    }
}
