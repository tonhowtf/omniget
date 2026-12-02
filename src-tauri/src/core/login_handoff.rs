use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use base64::Engine as _;
use serde::{Deserialize, Serialize};

const HANDOFF_TTL_SECS: i64 = 600;
const MAX_PENDING_SESSIONS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HandoffStatus {
    Pending,
    Completed,
    Cancelled,
    Expired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoginHandoffSession {
    pub token: String,
    pub url: String,
    pub site: String,
    pub domains: Vec<String>,
    pub status: HandoffStatus,
    pub created_at: i64,
    pub expires_at: i64,
    pub cookie_count: usize,
}

static SESSIONS: OnceLock<Mutex<HashMap<String, LoginHandoffSession>>> = OnceLock::new();

fn store() -> &'static Mutex<HashMap<String, LoginHandoffSession>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

fn generate_token() -> String {
    let mut bytes = [0u8; 24];
    rand::Rng::fill_bytes(&mut rand::rng(), &mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

fn prune_locked(map: &mut HashMap<String, LoginHandoffSession>, now: i64) {
    map.retain(|_, s| s.expires_at > now - 300);
    if map.len() > MAX_PENDING_SESSIONS {
        let mut keys: Vec<(String, i64)> =
            map.iter().map(|(k, v)| (k.clone(), v.created_at)).collect();
        keys.sort_by_key(|(_, ts)| *ts);
        let to_drop = map.len().saturating_sub(MAX_PENDING_SESSIONS);
        for (k, _) in keys.into_iter().take(to_drop) {
            map.remove(&k);
        }
    }
}

pub fn begin(url: String, site: String, domains: Vec<String>) -> LoginHandoffSession {
    let now = now_secs();
    let token = generate_token();
    let session = LoginHandoffSession {
        token: token.clone(),
        url,
        site,
        domains,
        status: HandoffStatus::Pending,
        created_at: now,
        expires_at: now + HANDOFF_TTL_SECS,
        cookie_count: 0,
    };
    if let Ok(mut map) = store().lock() {
        prune_locked(&mut map, now);
        map.insert(token, session.clone());
    }
    session
}

pub fn get(token: &str) -> Option<LoginHandoffSession> {
    let now = now_secs();
    let mut map = store().lock().ok()?;
    let session = map.get_mut(token)?;
    if session.status == HandoffStatus::Pending && session.expires_at <= now {
        session.status = HandoffStatus::Expired;
    }
    Some(session.clone())
}

pub fn mark_completed(token: &str, cookie_count: usize) -> Option<LoginHandoffSession> {
    let now = now_secs();
    let mut map = store().lock().ok()?;
    let session = map.get_mut(token)?;
    if session.status != HandoffStatus::Pending || session.expires_at <= now {
        return None;
    }
    session.status = HandoffStatus::Completed;
    session.cookie_count = cookie_count;
    Some(session.clone())
}

pub fn cancel(token: &str) -> bool {
    let Ok(mut map) = store().lock() else {
        return false;
    };
    if let Some(s) = map.get_mut(token) {
        if s.status == HandoffStatus::Pending {
            s.status = HandoffStatus::Cancelled;
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_begin_complete_and_single_use() {
        let s = begin(
            "https://x.com/i/flow/login".into(),
            "X".into(),
            vec!["x.com".into(), "twitter.com".into()],
        );
        assert_eq!(s.status, HandoffStatus::Pending);
        let fetched = get(&s.token).unwrap();
        assert_eq!(fetched.site, "X");

        let done = mark_completed(&s.token, 5).unwrap();
        assert_eq!(done.status, HandoffStatus::Completed);
        assert_eq!(done.cookie_count, 5);
        assert!(mark_completed(&s.token, 1).is_none());
    }
}
