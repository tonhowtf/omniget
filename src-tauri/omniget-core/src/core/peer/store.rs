use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Mutex, OnceLock};

use serde::{Deserialize, Serialize};

use super::tls::{normalize_pin, validate_lan_url, ClientPool};
use super::types::{PeerError, PeerRecord, PeerView};

const MAX_PEERS: usize = 64;
const TOUCH_PERSIST_INTERVAL_MS: i64 = 60_000;

#[derive(Debug, Default, Serialize, Deserialize)]
struct PeersFile {
    version: u32,
    peers: Vec<PeerRecord>,
}

pub struct PeerStore {
    path: PathBuf,
    records: Mutex<Vec<PeerRecord>>,
    pool: ClientPool,
    last_touch_save_ms: AtomicI64,
}

impl PeerStore {
    pub fn open(path: PathBuf) -> Self {
        let loaded = load_file(&path).unwrap_or_default();
        Self {
            path,
            records: Mutex::new(loaded),
            pool: ClientPool::new(),
            last_touch_save_ms: AtomicI64::new(0),
        }
    }

    pub fn global() -> &'static Self {
        static STORE: OnceLock<PeerStore> = OnceLock::new();
        STORE.get_or_init(|| {
            let p = crate::core::paths::app_data_dir()
                .unwrap_or_else(std::env::temp_dir)
                .join("remote")
                .join("peers.json");
            PeerStore::open(p)
        })
    }

    pub fn pool(&self) -> &ClientPool {
        &self.pool
    }

    pub fn list(&self) -> Vec<PeerView> {
        let g = self.records.lock().unwrap_or_else(|e| e.into_inner());
        g.iter().map(PeerView::from).collect()
    }

    pub fn resolve(&self, key: &str) -> Result<PeerRecord, PeerError> {
        match self.named(key) {
            Err(PeerError::NotFound(_)) => self.only(key, |r, needle| {
                r.hostname
                    .as_deref()
                    .is_some_and(|h| h.eq_ignore_ascii_case(needle))
            }),
            found => found,
        }
    }

    pub fn named(&self, key: &str) -> Result<PeerRecord, PeerError> {
        self.only(key, |r, needle| r.id == needle)
            .or_else(|_| self.only(key, |r, needle| r.name.eq_ignore_ascii_case(needle)))
    }

    fn only(
        &self,
        key: &str,
        matches: impl Fn(&PeerRecord, &str) -> bool,
    ) -> Result<PeerRecord, PeerError> {
        let needle = key.trim();
        if needle.is_empty() {
            return Err(PeerError::InvalidInput(
                "peer id or name is required".into(),
            ));
        }
        let g = self.records.lock().unwrap_or_else(|e| e.into_inner());
        let found: Vec<&PeerRecord> = g.iter().filter(|r| matches(r, needle)).collect();
        match found.as_slice() {
            [one] => Ok((*one).clone()),
            [] => Err(PeerError::NotFound(format!(
                "no paired peer named {needle:?}"
            ))),
            many => Err(PeerError::InvalidInput(format!(
                "{} peers match {needle:?}; pass the peer id",
                many.len()
            ))),
        }
    }

    pub fn upsert(&self, mut record: PeerRecord) -> Result<PeerView, PeerError> {
        record.base_url = validate_lan_url(&record.base_url)?;
        let pin_clean = normalize_pin(&record.pin)?;
        record.pin = format!("sha256/{pin_clean}");
        record.name = record.name.trim().to_string();
        if record.name.is_empty() || record.name.len() > 80 {
            return Err(PeerError::InvalidInput(
                "peer name must be 1..=80 characters".into(),
            ));
        }
        if record.token.trim().is_empty() {
            return Err(PeerError::InvalidInput("missing peer token".into()));
        }
        let snapshot = {
            let mut g = self.records.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(pos) = g
                .iter()
                .position(|r| r.id == record.id || r.pin == record.pin)
            {
                g[pos] = record.clone();
            } else {
                if g.len() >= MAX_PEERS {
                    g.remove(0);
                }
                g.push(record.clone());
            }
            g.clone()
        };
        save_file(&self.path, &snapshot)?;
        self.last_touch_save_ms
            .store(chrono::Utc::now().timestamp_millis(), Ordering::Relaxed);
        Ok(PeerView::from(&record))
    }

    pub fn remove(&self, key: &str) -> Result<bool, PeerError> {
        let needle = key.trim();
        let (removed, snapshot) = {
            let mut g = self.records.lock().unwrap_or_else(|e| e.into_inner());
            let before = g.len();
            g.retain(|r| r.id != needle && !r.name.eq_ignore_ascii_case(needle));
            (g.len() != before, g.clone())
        };
        if removed {
            save_file(&self.path, &snapshot)?;
        }
        Ok(removed)
    }

    pub fn touch_seen(
        &self,
        id: &str,
        hostname: Option<String>,
        os: Option<String>,
        arch: Option<String>,
    ) {
        let now = chrono::Utc::now().timestamp_millis();
        let (meta_changed, snapshot) = {
            let mut g = self.records.lock().unwrap_or_else(|e| e.into_inner());
            let Some(rec) = g.iter_mut().find(|r| r.id == id) else {
                return;
            };
            rec.last_seen_ms = Some(now);
            let mut changed = false;
            if hostname.is_some() && rec.hostname != hostname {
                rec.hostname = hostname;
                changed = true;
            }
            if os.is_some() && rec.os != os {
                rec.os = os;
                changed = true;
            }
            if arch.is_some() && rec.arch != arch {
                rec.arch = arch;
                changed = true;
            }
            let last_saved = self.last_touch_save_ms.load(Ordering::Relaxed);
            let should_save = changed
                || last_saved == 0
                || now.saturating_sub(last_saved) >= TOUCH_PERSIST_INTERVAL_MS;
            if !should_save {
                return;
            }
            (changed, g.clone())
        };
        if save_file(&self.path, &snapshot).is_ok() || meta_changed {
            self.last_touch_save_ms.store(now, Ordering::Relaxed);
        }
    }
}

fn load_file(path: &Path) -> Option<Vec<PeerRecord>> {
    let raw = std::fs::read(path).ok()?;
    let parsed: PeersFile = serde_json::from_slice(&raw).ok()?;
    Some(parsed.peers)
}

fn save_file(path: &Path, peers: &[PeerRecord]) -> Result<(), PeerError> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| PeerError::Io(e.to_string()))?;
    }
    let body = serde_json::to_vec_pretty(&PeersFile {
        version: 1,
        peers: peers.to_vec(),
    })
    .map_err(|e| PeerError::Io(e.to_string()))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &body).map_err(|e| PeerError::Io(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, path).map_err(|e| PeerError::Io(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_record(name: &str, pin_char: char) -> PeerRecord {
        PeerRecord {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            base_url: "192.168.1.50:47740".into(),
            pin: format!("sha256/{}=", pin_char.to_string().repeat(43)),
            token: "secret-bearer-token-never-exposed".into(),
            scope: "drive".into(),
            hostname: Some("notebook-b".into()),
            os: Some("macos".into()),
            arch: Some("aarch64".into()),
            paired_at: "2026-11-30T22:00:00Z".into(),
            last_seen_ms: None,
        }
    }

    #[test]
    fn persists_peers_and_never_exposes_token_in_view() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("peers.json");
        let store = PeerStore::open(path.clone());
        let view = store.upsert(sample_record("MacBook B", 'A')).unwrap();
        let serialized = serde_json::to_string(&view).unwrap();
        assert!(!serialized.contains("secret-bearer-token"));
        assert_eq!(view.base_url, "https://192.168.1.50:47740");

        let reopened = PeerStore::open(path);
        assert_eq!(reopened.list().len(), 1);
        let found = reopened.resolve("macbook b").unwrap();
        assert_eq!(found.token, "secret-bearer-token-never-exposed");
        assert!(reopened.remove("MacBook B").unwrap());
        assert!(reopened.list().is_empty());
    }

    #[test]
    fn the_name_the_owner_gave_comes_before_what_a_computer_says_of_itself() {
        let dir = tempfile::tempdir().unwrap();
        let store = PeerStore::open(dir.path().join("peers.json"));
        store.upsert(sample_record("Office", 'A')).unwrap();
        let other = store.upsert(sample_record("Old laptop", 'B')).unwrap();
        store.touch_seen(&other.id, Some("Office".into()), None, None);
        assert_eq!(store.resolve("office").unwrap().name, "Office");
        assert_eq!(store.resolve(&other.id).unwrap().name, "Old laptop");
        assert_eq!(store.resolve("NOTEBOOK-B").unwrap().name, "Office");
        assert!(matches!(
            store.named("notebook-b"),
            Err(PeerError::NotFound(_))
        ));
        store.upsert(sample_record("Third", 'C')).unwrap();
        assert!(matches!(
            store.resolve("notebook-b"),
            Err(PeerError::InvalidInput(_))
        ));
    }

    #[test]
    fn rejects_public_host_on_upsert() {
        let dir = tempfile::tempdir().unwrap();
        let store = PeerStore::open(dir.path().join("peers.json"));
        let mut rec = sample_record("Bad", 'B');
        rec.base_url = "https://8.8.8.8:47740".into();
        assert!(matches!(
            store.upsert(rec),
            Err(PeerError::HostNotPrivate(_))
        ));
    }
}
