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

fn bare_domain(domain: &str) -> String {
    domain.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn within(host: &str, base: &str) -> bool {
    host == base
        || host
            .strip_suffix(base)
            .is_some_and(|rest| rest.ends_with('.'))
}

pub fn cookie_scope(url: &str, domains: &[String], cookie_domains: &[String]) -> Vec<String> {
    let mut bases: Vec<String> = domains
        .iter()
        .map(|d| bare_domain(d))
        .filter(|d| d.contains('.'))
        .collect();
    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(bare_domain));
    if let Some(host) = host {
        let floor = crate::cookies::root_domain_of(&host);
        let widest = cookie_domains
            .iter()
            .map(|d| bare_domain(d))
            .filter(|d| d.contains('.') && within(&host, d) && within(d, &floor))
            .min_by_key(|d| d.len())
            .unwrap_or_else(|| host.clone());
        bases.push(widest);
    }
    bases
}

pub fn cookie_in_scope(domain: &str, bases: &[String]) -> bool {
    let domain = bare_domain(domain);
    bases.iter().any(|base| within(&domain, base))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn scope_never_widens_to_a_public_suffix() {
        let sent = strings(&[
            ".example.co.uk",
            "co.uk",
            ".other.co.uk",
            "shop.other.co.uk",
        ]);
        let bases = cookie_scope("https://example.co.uk/login", &[], &sent);
        assert_eq!(bases, strings(&["example.co.uk"]));
        assert!(cookie_in_scope(".example.co.uk", &bases));
        assert!(cookie_in_scope("www.example.co.uk", &bases));
        assert!(!cookie_in_scope("co.uk", &bases));
        assert!(!cookie_in_scope(".other.co.uk", &bases));
        assert!(!cookie_in_scope("notexample.co.uk", &bases));
    }

    #[test]
    fn scope_covers_parent_cookies_and_session_domains() {
        let sent = strings(&[".example.com", "accounts.example.com", "www.example.com"]);
        let bases = cookie_scope(
            "https://accounts.example.com/signin",
            &strings(&["Example.net", ".media.example.org"]),
            &sent,
        );
        assert!(cookie_in_scope("www.example.com", &bases));
        assert!(cookie_in_scope(".example.com", &bases));
        assert!(cookie_in_scope("cdn.example.net", &bases));
        assert!(cookie_in_scope("media.example.org", &bases));
        assert!(!cookie_in_scope("example.org", &bases));
        assert!(!cookie_in_scope("evil.com", &bases));
    }

    #[test]
    fn scope_stays_on_the_host_without_a_parent_cookie() {
        let sent = strings(&["accounts.example.com", "www.example.com"]);
        let bases = cookie_scope("https://accounts.example.com/", &[], &sent);
        assert_eq!(bases, strings(&["accounts.example.com"]));
        assert!(!cookie_in_scope("www.example.com", &bases));
    }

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
