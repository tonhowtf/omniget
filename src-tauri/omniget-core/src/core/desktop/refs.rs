use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::types::{DesktopError, Rect};

const MAX_SNAPSHOTS: usize = 32;
const SNAPSHOT_TTL: Duration = Duration::from_secs(120);
const MAX_FRAME_HASHES: usize = 64;

#[derive(Debug, Clone)]
pub struct ElementLocator {
    pub pid: u32,
    pub window_index: usize,
    pub window_id: Option<u64>,
    pub path: Vec<usize>,
    pub role: String,
    pub title: Option<String>,
    pub bounds: Option<Rect>,
    pub actions: Vec<String>,
}

struct StoredSnapshot {
    id: String,
    created: Instant,
    elements: Vec<ElementLocator>,
}

struct RegistryInner {
    order: VecDeque<String>,
    snapshots: HashMap<String, StoredSnapshot>,
    frame_hashes: HashMap<String, String>,
    frame_order: VecDeque<String>,
}

pub struct SnapshotRegistry {
    inner: Mutex<RegistryInner>,
}

impl Default for SnapshotRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl SnapshotRegistry {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(RegistryInner {
                order: VecDeque::new(),
                snapshots: HashMap::new(),
                frame_hashes: HashMap::new(),
                frame_order: VecDeque::new(),
            }),
        }
    }

    pub fn global() -> &'static Self {
        static REG: OnceLock<SnapshotRegistry> = OnceLock::new();
        REG.get_or_init(SnapshotRegistry::new)
    }

    pub fn insert(&self, elements: Vec<ElementLocator>) -> String {
        let short = &uuid::Uuid::new_v4().simple().to_string()[..8];
        let id = format!("s{short}");
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune(&mut g);
        while g.order.len() >= MAX_SNAPSHOTS {
            if let Some(old) = g.order.pop_front() {
                g.snapshots.remove(&old);
            }
        }
        g.order.push_back(id.clone());
        g.snapshots.insert(
            id.clone(),
            StoredSnapshot {
                id: id.clone(),
                created: Instant::now(),
                elements,
            },
        );
        id
    }

    pub fn resolve(&self, ref_id: &str) -> Result<ElementLocator, DesktopError> {
        let (snap_id, index) = parse_ref(ref_id)?;
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        prune(&mut g);
        let Some(snap) = g.snapshots.get(snap_id) else {
            return Err(DesktopError::StaleRef(format!(
                "snapshot {snap_id} expired or evicted"
            )));
        };
        if snap.id != snap_id {
            return Err(DesktopError::StaleRef(format!(
                "snapshot {snap_id} mismatch"
            )));
        }
        snap.elements.get(index).cloned().ok_or_else(|| {
            DesktopError::ElementNotFound(format!("element {ref_id} not in snapshot"))
        })
    }

    pub fn record_frame_hash(&self, target_key: &str, hash: &str) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let changed = g
            .frame_hashes
            .get(target_key)
            .map(|prev| prev != hash)
            .unwrap_or(true);
        if !g.frame_hashes.contains_key(target_key) {
            while g.frame_order.len() >= MAX_FRAME_HASHES {
                if let Some(old) = g.frame_order.pop_front() {
                    g.frame_hashes.remove(&old);
                }
            }
            g.frame_order.push_back(target_key.to_string());
        }
        g.frame_hashes
            .insert(target_key.to_string(), hash.to_string());
        changed
    }
}

fn prune(g: &mut RegistryInner) {
    let now = Instant::now();
    while let Some(front) = g.order.front() {
        let expired = g
            .snapshots
            .get(front)
            .is_none_or(|s| now.duration_since(s.created) > SNAPSHOT_TTL);
        if expired {
            if let Some(old) = g.order.pop_front() {
                g.snapshots.remove(&old);
            }
        } else {
            break;
        }
    }
}

pub fn format_ref(snapshot_id: &str, index: usize) -> String {
    format!("@{snapshot_id}:e{index}")
}

pub fn parse_ref(raw: &str) -> Result<(&str, usize), DesktopError> {
    let trimmed = raw.trim();
    let body = trimmed.strip_prefix('@').ok_or_else(|| {
        DesktopError::InvalidInput(format!("ref {raw:?} must look like @s12345678:e0"))
    })?;
    let (snap, elem) = body.split_once(":e").ok_or_else(|| {
        DesktopError::InvalidInput(format!(
            "ref {raw:?} must include snapshot id and :e<index>"
        ))
    })?;
    if !snap.starts_with('s') || snap.len() < 4 || snap.len() > 24 {
        return Err(DesktopError::InvalidInput(format!(
            "invalid snapshot id in ref {raw:?}"
        )));
    }
    let idx = elem
        .parse::<usize>()
        .map_err(|_| DesktopError::InvalidInput(format!("invalid element index in ref {raw:?}")))?;
    Ok((snap, idx))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loc(pid: u32, role: &str) -> ElementLocator {
        ElementLocator {
            pid,
            window_index: 0,
            window_id: Some(42),
            path: vec![0, 2],
            role: role.into(),
            title: Some("Save".into()),
            bounds: Some(Rect {
                x: 10.0,
                y: 20.0,
                w: 80.0,
                h: 30.0,
            }),
            actions: vec!["AXPress".into()],
        }
    }

    #[test]
    fn parses_and_resolves_versioned_refs() {
        let reg = SnapshotRegistry::new();
        let snap = reg.insert(vec![loc(100, "AXButton"), loc(100, "AXTextField")]);
        let r0 = format_ref(&snap, 0);
        let r1 = format_ref(&snap, 1);
        assert_eq!(reg.resolve(&r0).unwrap().role, "AXButton");
        assert_eq!(reg.resolve(&r1).unwrap().role, "AXTextField");
        assert!(matches!(
            reg.resolve("@sdeadbeef:e0"),
            Err(DesktopError::StaleRef(_))
        ));
        assert!(matches!(
            reg.resolve("e0"),
            Err(DesktopError::InvalidInput(_))
        ));
    }

    #[test]
    fn evicts_oldest_snapshots_beyond_cap() {
        let reg = SnapshotRegistry::new();
        let first = reg.insert(vec![loc(1, "AXButton")]);
        for i in 0..MAX_SNAPSHOTS {
            reg.insert(vec![loc(i as u32 + 2, "AXButton")]);
        }
        assert!(matches!(
            reg.resolve(&format_ref(&first, 0)),
            Err(DesktopError::StaleRef(_))
        ));
    }

    #[test]
    fn tracks_frame_hash_changes() {
        let reg = SnapshotRegistry::new();
        assert!(reg.record_frame_hash("win:1", "aaa"));
        assert!(!reg.record_frame_hash("win:1", "aaa"));
        assert!(reg.record_frame_hash("win:1", "bbb"));
    }
}
