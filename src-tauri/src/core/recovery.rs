use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const RECOVERY_FILE: &str = "recovery.json";
const WAL_FILE: &str = "queue.wal";
const COMPACT_THRESHOLD: usize = 500;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPlaylist {
    pub positions: Vec<u32>,
    digest: String,
}

impl SavedPlaylist {
    pub fn from_info(info: &crate::models::media::MediaInfo) -> Option<Self> {
        use sha2::{Digest, Sha256};
        if info.media_type != crate::models::media::MediaType::Playlist {
            return None;
        }
        // WHY: Verify the selected videos after a restart without writing entry URLs to disk.
        let mut digest = Sha256::new();
        let mut positions = Vec::with_capacity(info.available_qualities.len());
        for (index, entry) in info.available_qualities.iter().enumerate() {
            positions.push(crate::core::ytdlp::playlist_position(entry, index) as u32);
            digest.update((entry.url.len() as u64).to_be_bytes());
            digest.update(entry.url.as_bytes());
        }
        Some(Self {
            positions,
            digest: hex::encode(digest.finalize()),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedInstagramAccount {
    saved_at_ms: u64,
    digest: String,
}

impl SavedInstagramAccount {
    pub fn new(slug: &str, saved_at_ms: u64) -> Self {
        use sha2::{Digest, Sha256};
        // WHY: Match the local account without recording its alias or cookies in the queue log.
        let digest = Sha256::new()
            .chain_update(saved_at_ms.to_be_bytes())
            .chain_update(slug.as_bytes())
            .finalize();
        Self {
            saved_at_ms,
            digest: hex::encode(digest),
        }
    }

    pub fn resolve(&self, accounts: &[crate::cookies::AccountEntry]) -> Option<String> {
        accounts
            .iter()
            .find(|entry| {
                // WHY: A removed account's slug may have been reused by a new import.
                u64::try_from(entry.captured_at_ms).is_ok_and(|ms| ms <= self.saved_at_ms)
                    && Self::new(&entry.slug, self.saved_at_ms) == *self
            })
            .map(|entry| entry.slug.clone())
    }

    pub fn accounts() -> Vec<crate::cookies::AccountEntry> {
        crate::cookies::load_registry()
            .buckets
            .remove("instagram.com")
            .unwrap_or_default()
            .accounts
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RecoveryItem {
    pub id: u64,
    pub url: String,
    pub title: String,
    pub platform: String,
    pub output_dir: String,
    #[serde(default)]
    pub download_mode: Option<String>,
    #[serde(default)]
    pub quality: Option<String>,
    #[serde(default)]
    pub format_id: Option<String>,
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instagram_account: Option<SavedInstagramAccount>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist: Option<SavedPlaylist>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub torrent_files: Option<Vec<usize>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_range: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixed_title: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RecoveryFile {
    #[serde(default)]
    items: Vec<RecoveryItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum WalRecord {
    Enqueued {
        #[serde(flatten)]
        item: Box<RecoveryItem>,
        #[serde(default)]
        position: u32,
    },
    Started {
        id: u64,
    },
    Progress {
        id: u64,
        #[serde(default)]
        percent: f64,
    },
    Completed {
        id: u64,
    },
    Failed {
        id: u64,
    },
    Cancelled {
        id: u64,
    },
    Removed {
        id: u64,
    },
}

impl WalRecord {
    fn terminal_id(&self) -> Option<u64> {
        match self {
            WalRecord::Completed { id }
            | WalRecord::Failed { id }
            | WalRecord::Cancelled { id }
            | WalRecord::Removed { id } => Some(*id),
            WalRecord::Enqueued { .. } | WalRecord::Started { .. } | WalRecord::Progress { .. } => {
                None
            }
        }
    }
}

pub struct RecoveryLog {
    wal_path: PathBuf,
    legacy_json_path: Option<PathBuf>,
    items: HashMap<u64, RecoveryItem>,
    pending: Vec<u64>,
}

impl RecoveryLog {
    pub fn open(wal_path: PathBuf, legacy_json_path: Option<PathBuf>) -> Self {
        let mut log = Self {
            wal_path,
            legacy_json_path,
            items: HashMap::new(),
            pending: Vec::new(),
        };
        log.load();
        log
    }

    fn load(&mut self) {
        self.items.clear();
        self.pending.clear();
        if let Ok(contents) = std::fs::read_to_string(&self.wal_path) {
            let (records, dropped) = decode_log(&contents);
            if dropped > 0 {
                tracing::warn!("[recovery] {} truncated record(s) discarded", dropped);
            }
            let (items, stale) = replay_items(&records);
            if needs_rewrite(stale, &records, items.len()) {
                rewrite_wal(&self.wal_path, &items);
            }
            for item in items {
                self.pending.push(item.id);
                self.items.insert(item.id, item);
            }
            return;
        }
        if let Some(json_path) = self.legacy_json_path.as_deref() {
            for item in migrate_from_json(&self.wal_path, json_path) {
                self.pending.push(item.id);
                self.items.insert(item.id, item);
            }
        }
    }

    pub fn persist(&mut self, item: RecoveryItem) {
        let item = scrub(item);
        let position = self.items.len() as u32;
        append_record(&self.wal_path, &enqueued_record(&item, position));
        self.pending.retain(|&id| id != item.id);
        self.items.insert(item.id, item);
    }

    pub fn remove(&mut self, id: u64) {
        if self.items.remove(&id).is_some() {
            append_record(&self.wal_path, &WalRecord::Removed { id });
        }
    }

    pub fn remove_many(&mut self, ids: &[u64]) {
        let mut removed = Vec::new();
        for &id in ids {
            if self.items.remove(&id).is_some() {
                removed.push(WalRecord::Removed { id });
            }
        }
        if !removed.is_empty() {
            append_records(&self.wal_path, &removed);
        }
    }

    pub fn list(&self) -> Vec<RecoveryItem> {
        self.pending
            .iter()
            .filter_map(|id| self.items.get(id))
            .cloned()
            .collect()
    }

    pub fn discard_pending(&mut self) {
        if self.pending.is_empty() {
            return;
        }
        for id in self.pending.drain(..) {
            self.items.remove(&id);
        }
        if self.items.is_empty() {
            let _ = std::fs::remove_file(&self.wal_path);
        } else {
            let mut remaining: Vec<_> = self.items.values().cloned().collect();
            remaining.sort_by_key(|item| item.id);
            rewrite_wal(&self.wal_path, &remaining);
        }
    }
}

static STORE: OnceLock<Mutex<Option<RecoveryLog>>> = OnceLock::new();

fn store() -> &'static Mutex<Option<RecoveryLog>> {
    STORE.get_or_init(|| Mutex::new(None))
}

fn default_paths() -> Option<(PathBuf, PathBuf)> {
    crate::core::paths::app_data_dir().map(|d| (d.join(WAL_FILE), d.join(RECOVERY_FILE)))
}

fn with_default_log<R>(f: impl FnOnce(&mut RecoveryLog) -> R) -> Option<R> {
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        let (wal, legacy) = default_paths()?;
        *guard = Some(RecoveryLog::open(wal, Some(legacy)));
    }
    guard.as_mut().map(f)
}

pub(crate) fn is_valid_time_range(r: &str) -> bool {
    let Some((a, b)) = r.split_once('-') else {
        return false;
    };
    let part_ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_digit() || c == ':' || c == '.')
    };
    part_ok(a) && (b == "inf" || part_ok(b))
}

pub(crate) fn clip_range(args: &[String]) -> Option<String> {
    let [flag, value, ..] = args else { return None };
    if flag != "--download-sections" {
        return None;
    }
    value
        .strip_prefix('*')
        .filter(|range| is_valid_time_range(range))
        .map(str::to_owned)
}

fn youtube_playlist_url(item: &RecoveryItem) -> Option<String> {
    if item.platform != "youtube" || item.playlist.is_none() {
        return None;
    }
    let url = url::Url::parse(&item.url).ok()?;
    if url.scheme() != "https"
        || !matches!(
            url.host_str()?,
            "www.youtube.com" | "youtube.com" | "m.youtube.com" | "music.youtube.com"
        )
        || !matches!(url.path(), "/playlist" | "/watch")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return None;
    }
    let mut lists = url.query_pairs().filter(|(name, _)| name == "list");
    let (_, id) = lists.next()?;
    if lists.next().is_some()
        || !matches!((id.get(..2)?, id.len()), ("PL", 34) | ("UU", 24))
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return None;
    }
    // WHY: Long playlist IDs look like tokens. Keep only the canonical playlist URL for recovery.
    Some(format!("https://www.youtube.com/playlist?list={id}"))
}

fn public_magnet_url(item: &RecoveryItem) -> Option<String> {
    if item.platform != "magnet" {
        return None;
    }
    let url = url::Url::parse(&item.url)
        .ok()
        .filter(|u| u.scheme() == "magnet")?;
    let mut hash = None;
    let mut sources = String::new();
    for (key, value) in url.query_pairs() {
        match key.split('.').next()? {
            "xt" => {
                let id = value.strip_prefix("urn:btih:")?;
                if !matches!(id.len(), 32 | 40) || !id.bytes().all(|c| c.is_ascii_alphanumeric()) {
                    return None;
                }
                hash = Some(id.to_owned());
            }
            // WHY: a private tracker carries the person's key in its address. Such a link is asked for again.
            name @ ("tr" | "ws") => {
                let source = url::Url::parse(&value).ok()?;
                if crate::core::flight_recorder::redact_url(source.as_str()) != source.as_str() {
                    return None;
                }
                sources.push_str(&format!("&{name}={}", urlencoding::encode(source.as_str())));
            }
            "dn" => sources.push_str(&format!(
                "&dn={}",
                urlencoding::encode(&crate::core::flight_recorder::redact_urls(&value))
            )),
            _ => {}
        }
    }
    Some(format!("magnet:?xt=urn:btih:{}{sources}", hash?))
}

fn scrub(mut item: RecoveryItem) -> RecoveryItem {
    use crate::core::flight_recorder::{redact_url, redact_urls};
    item.url = youtube_playlist_url(&item)
        .or_else(|| public_magnet_url(&item))
        .unwrap_or_else(|| redact_url(&item.url));
    item.title = redact_urls(&item.title);
    item.fixed_title = item.fixed_title.as_deref().map(redact_urls);
    item.referer = item.referer.as_deref().map(redact_url);
    item
}

pub fn is_expired(item: &RecoveryItem) -> bool {
    crate::core::flight_recorder::is_redacted_url(&item.url)
}

fn enqueued_record(item: &RecoveryItem, position: u32) -> WalRecord {
    WalRecord::Enqueued {
        item: Box::new(item.clone()),
        position,
    }
}

fn encode_record(record: &WalRecord) -> Option<String> {
    serde_json::to_string(record).ok()
}

fn decode_log(contents: &str) -> (Vec<WalRecord>, usize) {
    let mut records = Vec::new();
    let mut dropped = 0usize;
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match serde_json::from_str::<WalRecord>(line) {
            Ok(r) => records.push(r),
            Err(_) => dropped += 1,
        }
    }
    (records, dropped)
}

fn replay_items(records: &[WalRecord]) -> (Vec<RecoveryItem>, bool) {
    let mut live: HashMap<u64, (u32, RecoveryItem)> = HashMap::new();
    let mut stale = false;

    for r in records {
        match r {
            WalRecord::Enqueued { item, position } => {
                let clean = scrub(item.as_ref().clone());
                stale |= clean != **item;
                live.insert(item.id, (*position, clean));
            }
            other => {
                if let Some(id) = other.terminal_id() {
                    live.remove(&id);
                }
            }
        }
    }

    let mut ordered: Vec<(u32, RecoveryItem)> = live.into_values().collect();
    ordered.sort_by_key(|(pos, item)| (*pos, item.id));
    (ordered.into_iter().map(|(_, item)| item).collect(), stale)
}

fn needs_rewrite(stale: bool, records: &[WalRecord], live_len: usize) -> bool {
    stale || (records.len() > COMPACT_THRESHOLD && live_len * 4 < records.len())
}

fn append_record(path: &Path, record: &WalRecord) {
    append_records(path, std::slice::from_ref(record));
}

fn append_records(path: &Path, records: &[WalRecord]) {
    if records.is_empty() {
        return;
    }
    let Some(parent) = path.parent() else { return };
    if let Err(e) = std::fs::create_dir_all(parent) {
        tracing::warn!("[recovery] create_dir_all failed: {}", e);
        return;
    }
    let mut buf = String::new();
    for record in records {
        if let Some(line) = encode_record(record) {
            buf.push_str(&line);
            buf.push('\n');
        } else {
            tracing::warn!("[recovery] encode failed");
        }
    }
    if buf.is_empty() {
        return;
    }
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        f.write_all(buf.as_bytes())?;
        f.sync_all()?;
        Ok(())
    })();
    if let Err(e) = result {
        tracing::warn!("[recovery] append failed: {}", e);
    }
}

fn rewrite_wal(path: &Path, items: &[RecoveryItem]) {
    let tmp = path.with_extension("wal.tmp");
    let mut body = String::new();
    for (pos, item) in items.iter().enumerate() {
        if let Some(line) = encode_record(&enqueued_record(item, pos as u32)) {
            body.push_str(&line);
            body.push('\n');
        }
    }
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        tracing::warn!("[recovery] rewrite failed: {}", e);
    }
}

fn json_to_records(content: &str) -> Vec<WalRecord> {
    let parsed: RecoveryFile = match serde_json::from_str(content) {
        Ok(v) => v,
        Err(_) => return Vec::new(),
    };
    let mut items: Vec<RecoveryItem> = parsed.items.into_iter().map(scrub).collect();
    items.sort_by_key(|i| i.id);
    items
        .iter()
        .enumerate()
        .map(|(pos, item)| enqueued_record(item, pos as u32))
        .collect()
}

fn migrate_from_json(wal_path: &Path, json_path: &Path) -> Vec<RecoveryItem> {
    let Ok(content) = std::fs::read_to_string(json_path) else {
        return Vec::new();
    };
    let records = json_to_records(&content);
    if records.is_empty() && !content.trim().is_empty() {
        tracing::warn!("[recovery] recovery.json unreadable or empty, nothing migrated");
    }
    append_records(wal_path, &records);
    let (items, _) = replay_items(&records);
    let dest = json_path.with_extension("json.migrated");
    if let Err(e) = std::fs::rename(json_path, &dest) {
        tracing::warn!("[recovery] could not rename the migrated json: {}", e);
    }
    tracing::info!(
        "[recovery] {} items migrated from recovery.json",
        items.len()
    );
    items
}

pub fn init_from_disk() {
    let mut guard = store().lock().unwrap_or_else(|e| e.into_inner());
    if let Some((wal, legacy)) = default_paths() {
        *guard = Some(RecoveryLog::open(wal, Some(legacy)));
    } else {
        *guard = None;
    }
}

pub fn persist(item: RecoveryItem) {
    let _ = with_default_log(|log| log.persist(item));
}

pub fn remove(id: u64) {
    let _ = with_default_log(|log| log.remove(id));
}

pub fn remove_many(ids: &[u64]) {
    let _ = with_default_log(|log| log.remove_many(ids));
}

pub fn list() -> Vec<RecoveryItem> {
    with_default_log(|log| log.list()).unwrap_or_default()
}

pub fn discard_pending() {
    let _ = with_default_log(RecoveryLog::discard_pending);
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON_0_7_X: &str = r#"{
      "items": [
        {
          "id": 7,
          "url": "https://exemplo.com/b",
          "title": "Segundo",
          "platform": "youtube",
          "output_dir": "/downloads",
          "download_mode": "audio",
          "quality": "720p",
          "format_id": "140",
          "referer": "https://exemplo.com/pagina"
        },
        {
          "id": 2,
          "url": "https://exemplo.com/a",
          "title": "Primeiro",
          "platform": "instagram",
          "output_dir": "/downloads"
        }
      ]
    }"#;

    #[test]
    fn a_selected_youtube_playlist_can_reopen_without_tracking_parameters() {
        let id = "PL0123456789abcdefghijklmnopqrstuv";
        let canonical = format!("https://www.youtube.com/playlist?list={id}");
        let recover = |url: String| {
            scrub(RecoveryItem {
                platform: "youtube".to_owned(),
                url,
                playlist: Some(SavedPlaylist {
                    positions: vec![2],
                    digest: "a".repeat(64),
                }),
                ..Default::default()
            })
        };
        for original in [
            canonical.clone(),
            format!("https://m.youtube.com/watch?v=abc123&list={id}&si=SYNTHETIC_SECRET"),
        ] {
            let item = recover(original);
            assert_eq!(item.url, canonical);
            assert_eq!(scrub(item.clone()), item);
            assert!(!is_expired(&item));
        }
        for original in [
            format!("https://youtube.com.example.org/playlist?list={id}"),
            format!("https://www.youtube.com/other?list={id}"),
            format!("https://www.youtube.com/playlist?list={id}extra"),
            format!("https://www.youtube.com/playlist?list={id}&list={id}"),
            format!("https://www.youtube.com/playlist?list=eyJ{id}"),
        ] {
            assert!(is_expired(&recover(original)));
        }
    }

    #[test]
    fn a_public_magnet_can_reopen_and_a_private_tracker_key_is_never_saved() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let recover = |url: String| {
            scrub(RecoveryItem {
                platform: "magnet".to_owned(),
                url,
                torrent_files: Some(vec![0, 2]),
                ..Default::default()
            })
        };
        let item = recover(format!(
            "magnet:?xt=urn:btih:{hash}&dn=Big+Buck+Bunny&tr=udp%3A%2F%2Ftracker.example.org%3A1337&ws=https%3A%2F%2Fexample.org%2Ffiles%2F&x.pe=10.0.0.1:1"
        ));
        assert_eq!(
            item.url,
            format!("magnet:?xt=urn:btih:{hash}&dn=Big%20Buck%20Bunny&tr=udp%3A%2F%2Ftracker.example.org%3A1337&ws=https%3A%2F%2Fexample.org%2Ffiles%2F")
        );
        assert_eq!(scrub(item.clone()), item);
        assert!(!is_expired(&item));
        for original in [
            format!("magnet:?xt=urn:btih:{hash}&tr=https%3A%2F%2Ftracker.example.org%2F{hash}%2Fannounce"),
            format!("magnet:?xt=urn:btih:{hash}&tr=https%3A%2F%2Ftracker.example.org%2Fannounce%3Fpasskey%3DSYNTHETIC_SECRET"),
            "magnet:?xt=urn:btih:short".to_owned(),
            "magnet:?dn=nothing".to_owned(),
        ] {
            let item = recover(original);
            assert!(is_expired(&item), "{}", item.url);
        }
    }

    #[test]
    fn only_the_requested_clip_is_saved_without_other_downloader_arguments() {
        let args = |value: &str| {
            vec![
                "--download-sections".to_owned(),
                value.to_owned(),
                "--add-header".to_owned(),
                "X-Example:SYNTHETIC_SECRET".to_owned(),
            ]
        };
        assert_eq!(
            clip_range(&args("*00:03-00:07.5")).as_deref(),
            Some("00:03-00:07.5")
        );
        assert_eq!(clip_range(&args("*10-inf")).as_deref(), Some("10-inf"));
        assert_eq!(clip_range(&args("*10-SYNTHETIC_SECRET")), None);
        assert_eq!(clip_range(&args("Chapter")), None);
        assert_eq!(clip_range(&[]), None);
    }

    #[test]
    fn queue_constraints_survive_replay_and_compaction() {
        let raw = serde_json::json!({
            "op":"enqueued","id":17,"url":"https://example.com/list","title":"List",
            "platform":"youtube","output_dir":"/d","position":3,
            "playlist":{"positions":[2,4],"digest":"a".repeat(64)},
            "instagram_account":{"digest":"b".repeat(64), "saved_at_ms":123},
            "scheduled_at_ms":123,"stop_at_ms":456,"torrent_files":[0,3],"time_range":"10-25"
        });
        let (records, dropped) = decode_log(&raw.to_string());
        assert_eq!(dropped, 0);
        let (items, _) = replay_items(&records);
        let replayed = serde_json::to_value(enqueued_record(&items[0], 3)).unwrap();
        for field in [
            "playlist",
            "instagram_account",
            "scheduled_at_ms",
            "stop_at_ms",
            "torrent_files",
            "time_range",
            "position",
        ] {
            assert_eq!(replayed[field], raw[field], "{field}");
        }
    }

    #[test]
    fn instagram_recovery_never_replaces_a_missing_account_with_another_import() {
        let account = |slug: &str, captured_at_ms| crate::cookies::AccountEntry {
            slug: slug.into(),
            alias: slug.into(),
            captured_at_ms,
            source_url: None,
            source_label: None,
            cookie_count: 1,
            last_used_at_ms: None,
        };
        let saved = SavedInstagramAccount::new("chosen-account", 20);
        assert!(!serde_json::to_string(&saved)
            .unwrap()
            .contains("chosen-account"));
        let mut entries = vec![account("_default", 9), account("chosen-account", 10)];
        assert_eq!(saved.resolve(&entries).as_deref(), Some("chosen-account"));
        entries.pop();
        assert!(saved.resolve(&entries).is_none());
        entries.push(account("chosen-account", 30));
        assert!(saved.resolve(&entries).is_none());
    }

    #[test]
    fn migration_preserves_fields_and_order() {
        let (items, _) = replay_items(&json_to_records(JSON_0_7_X));
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, 2);
        assert_eq!(items[1].id, 7);
        assert_eq!(
            items[1].referer.as_deref(),
            Some("https://exemplo.com/pagina")
        );
        assert_eq!(items[1].download_mode.as_deref(), Some("audio"));
        assert_eq!(items[1].quality.as_deref(), Some("720p"));
        assert_eq!(items[1].format_id.as_deref(), Some("140"));
        assert!(!is_expired(&items[1]));
    }

    #[test]
    fn corrupted_json_returns_empty() {
        assert!(json_to_records("{ invalid").is_empty());
        assert!(json_to_records("").is_empty());
    }

    #[test]
    fn signed_url_is_redacted_on_disk_and_marked_expired() {
        let dir = tempfile::tempdir().unwrap();
        let wal = dir.path().join("queue.wal");
        let mut log = RecoveryLog::open(wal.clone(), None);
        log.persist(RecoveryItem {
            id: 9,
            url: "https://cdn.example.com/v.mp4?X-Amz-Signature=SYNTHETIC_SECRET&token=SYNTHETIC_SECRET".into(),
            title: "https://cdn.example.com/v.mp4?X-Amz-Signature=SYNTHETIC_SECRET".into(),
            platform: "generic".into(),
            output_dir: "/d".into(),
            referer: Some("https://example.com/p?access_token=SYNTHETIC_SECRET".into()),
            ..Default::default()
        });
        let raw = std::fs::read_to_string(&wal).unwrap();
        assert!(!raw.contains("SYNTHETIC_SECRET"), "{raw}");

        let reopened = RecoveryLog::open(wal, None);
        let items = reopened.list();
        assert_eq!(items.len(), 1);
        assert!(is_expired(&items[0]));
    }

    #[test]
    fn persist_remove_and_reopen_roundtrip_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let wal = dir.path().join("queue.wal");
        {
            let mut log = RecoveryLog::open(wal.clone(), None);
            log.persist(RecoveryItem {
                id: 1,
                url: "https://example.com/1".into(),
                title: "One".into(),
                platform: "youtube".into(),
                output_dir: "/d".into(),
                ..Default::default()
            });
            log.persist(RecoveryItem {
                id: 2,
                url: "https://example.com/2".into(),
                title: "Two".into(),
                platform: "youtube".into(),
                output_dir: "/d".into(),
                ..Default::default()
            });
            log.remove(1);
        }
        let reopened = RecoveryLog::open(wal, None);
        let items = reopened.list();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 2);
    }

    #[test]
    fn discarding_last_session_preserves_downloads_added_after_launch() {
        let dir = tempfile::tempdir().unwrap();
        let wal = dir.path().join("queue.wal");
        let sample = |id| RecoveryItem {
            id,
            url: format!("https://example.com/{id}"),
            ..Default::default()
        };
        RecoveryLog::open(wal.clone(), None).persist(sample(1));
        let mut restarted = RecoveryLog::open(wal.clone(), None);
        restarted.persist(sample(2));
        assert_eq!(restarted.list(), vec![sample(1)]);
        restarted.discard_pending();
        assert!(restarted.list().is_empty());
        assert!(!std::fs::read_to_string(&wal)
            .unwrap()
            .contains("example.com/1"));
        assert_eq!(RecoveryLog::open(wal, None).list(), vec![sample(2)]);
    }

    #[test]
    fn a_lesson_keeps_its_name_after_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let wal = dir.path().join("queue.wal");
        let lesson = RecoveryItem {
            id: 7,
            url: "https://vimeo.com/1".into(),
            fixed_title: Some("02 - Lesson 1.5".into()),
            ..Default::default()
        };
        RecoveryLog::open(wal.clone(), None).persist(lesson.clone());
        assert_eq!(RecoveryLog::open(wal, None).list(), vec![lesson]);
    }

    #[test]
    fn truncated_lines_and_legacy_ops_are_handled_safely() {
        let raw = concat!(
            r#"{"op":"enqueued","id":1,"url":"https://example.com/1","title":"A","platform":"yt","output_dir":"/d","position":0}"#,
            "\n",
            r#"{"op":"started","id":1}"#,
            "\n",
            r#"{"op":"progress","id":1,"percent":50.0}"#,
            "\n",
            r#"{"op":"enqueued","id":2,"url":"https://example.com/2","title":"B","platform":"yt","output_dir":"/d","position":1}"#,
            "\n",
            r#"{"op":"completed","id":1,"file_path":"/d/a.mp4"}"#,
            "\n",
            "{truncated"
        );
        let (records, dropped) = decode_log(raw);
        assert_eq!(dropped, 1);
        let (items, _) = replay_items(&records);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 2);
    }

    #[test]
    fn bloated_log_triggers_compaction_on_open() {
        let mut records = Vec::new();
        for id in 0..400u64 {
            records.extend(json_to_records(&format!(
                r#"{{"items":[{{"id":{id},"url":"https://exemplo.com/{id}","title":"t","platform":"youtube","output_dir":"/d"}}]}}"#
            )));
            records.push(WalRecord::Removed { id });
        }
        assert!(needs_rewrite(false, &records, 0));
    }
}
