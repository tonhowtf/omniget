pub mod convert;
pub mod devices;
pub mod pairing;
pub mod range;

use std::collections::VecDeque;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const VERSION: u32 = 1;
pub const SERVICE_TYPE: &str = "_omniget._tcp";
pub const DEFAULT_PORT: u16 = 47863;
pub const PAIR_TTL_MS: i64 = 5 * 60 * 1000;
pub const PAIR_MAX_TRIES: u32 = 5;
pub const CLOSE_REVOKED: u16 = 4001;
pub const CLOSE_STOPPED: u16 = 4002;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PhoneError {
    #[error("unknown or revoked device token")]
    Unauthorized,
    #[error("this request is not available to phones")]
    NotAllowed,
    #[error("{0}")]
    BadRequest(String),
    #[error("not found")]
    NotFound,
    #[error("the pairing code expired")]
    PairExpired,
    #[error("wrong pairing code")]
    PairWrong { left: u32 },
    #[error("too many wrong attempts, the pairing code is void")]
    PairVoid,
    #[error("the computer is not showing a pairing code")]
    PairClosed,
    #[error("range not satisfiable")]
    Range,
    #[error("too many requests")]
    RateLimited,
    #[error("{0}")]
    Failed(String),
}

impl PhoneError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unauthorized => "UNAUTHORIZED",
            Self::NotAllowed => "NOT_ALLOWED",
            Self::BadRequest(_) => "BAD_REQUEST",
            Self::NotFound => "NOT_FOUND",
            Self::PairExpired => "PAIR_EXPIRED",
            Self::PairWrong { .. } => "PAIR_WRONG",
            Self::PairVoid => "PAIR_VOID",
            Self::PairClosed => "PAIR_CLOSED",
            Self::Range => "RANGE",
            Self::RateLimited => "RATE_LIMITED",
            Self::Failed(_) => "FAILED",
        }
    }

    pub fn status(&self) -> u16 {
        match self {
            Self::Unauthorized => 401,
            Self::NotAllowed | Self::PairWrong { .. } => 403,
            Self::BadRequest(_) | Self::Failed(_) => 400,
            Self::NotFound => 404,
            Self::PairExpired | Self::PairVoid => 410,
            Self::PairClosed => 409,
            Self::Range => 416,
            Self::RateLimited => 429,
        }
    }

    pub fn body(&self) -> Value {
        let mut v = json!({ "error": self.to_string(), "code": self.code() });
        if let Self::PairWrong { left } = self {
            v["left"] = json!(left);
        }
        v
    }
}

pub fn fingerprint(cert_der: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(cert_der))
}

pub fn token_hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn random_b64(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::Rng::fill_bytes(&mut rand::rng(), &mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn unb64(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(text.trim()).ok()
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let (da, db) = (Sha256::digest(a), Sha256::digest(b));
    let mut diff = 0u8;
    for (x, y) in da.iter().zip(db.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairLink {
    pub hosts: Vec<String>,
    pub port: u16,
    pub fp: String,
    pub code: String,
    pub name: String,
}

impl PairLink {
    pub fn to_uri(&self) -> String {
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        q.append_pair("h", &self.hosts.join(","));
        q.append_pair("p", &self.port.to_string());
        q.append_pair("fp", &self.fp);
        q.append_pair("c", &self.code);
        if !self.name.is_empty() {
            q.append_pair("n", &self.name);
        }
        format!("omniget://pair?{}", q.finish())
    }
}

pub struct RateLimit {
    window_ms: i64,
    max: usize,
    hits: VecDeque<(i64, String)>,
}

const RATE_LIMIT_CAP: usize = 2048;

impl RateLimit {
    pub fn new(window_ms: i64, max: usize) -> Self {
        Self {
            window_ms,
            max,
            hits: VecDeque::new(),
        }
    }

    pub fn allow(&mut self, key: &str, now_ms: i64) -> bool {
        while self
            .hits
            .front()
            .is_some_and(|(at, _)| now_ms - *at >= self.window_ms)
        {
            self.hits.pop_front();
        }
        if self.hits.iter().filter(|(_, k)| k == key).count() >= self.max {
            return false;
        }
        if self.hits.len() >= RATE_LIMIT_CAP {
            return false;
        }
        self.hits.push_back((now_ms, key.to_string()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_is_base64url_sha256_of_the_whole_certificate() {
        let fp = fingerprint(b"cert");
        assert_eq!(fp.len(), 43);
        assert!(!fp.contains('=') && !fp.contains('+') && !fp.contains('/'));
        assert_eq!(unb64(&fp).unwrap(), Sha256::digest(b"cert").to_vec());
    }

    #[test]
    fn token_hash_is_hex_sha256() {
        assert_eq!(
            token_hash("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn pair_link_round_trips_through_a_url_parser() {
        let link = PairLink {
            hosts: vec!["192.168.1.5".into(), "10.0.0.7".into()],
            port: 47863,
            fp: fingerprint(b"cert"),
            code: random_b64(16),
            name: "Ana's Mac & more".into(),
        };
        let uri = link.to_uri();
        assert!(uri.starts_with("omniget://pair?h="));
        let parsed = url::Url::parse(&uri).unwrap();
        assert_eq!(parsed.scheme(), "omniget");
        assert_eq!(parsed.host_str(), Some("pair"));
        let get = |k: &str| {
            parsed
                .query_pairs()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.into_owned())
        };
        assert_eq!(get("h").unwrap(), "192.168.1.5,10.0.0.7");
        assert_eq!(get("p").unwrap(), "47863");
        assert_eq!(get("fp").unwrap(), link.fp);
        assert_eq!(get("c").unwrap(), link.code);
        assert_eq!(get("n").unwrap(), link.name);
    }

    #[test]
    fn pair_link_omits_an_empty_name() {
        let link = PairLink {
            hosts: vec!["10.0.0.2".into()],
            port: 1,
            fp: "f".into(),
            code: "c".into(),
            name: String::new(),
        };
        assert!(!link.to_uri().contains("&n="));
    }

    #[test]
    fn errors_carry_the_codes_and_statuses_the_phone_parses() {
        assert_eq!(PhoneError::PairClosed.status(), 409);
        assert_eq!(PhoneError::PairExpired.status(), 410);
        assert_eq!(PhoneError::PairVoid.status(), 410);
        assert_eq!(PhoneError::Unauthorized.status(), 401);
        assert_eq!(PhoneError::NotAllowed.status(), 403);
        assert_eq!(PhoneError::Range.status(), 416);
        let wrong = PhoneError::PairWrong { left: 3 };
        assert_eq!(wrong.status(), 403);
        let body = wrong.body();
        assert_eq!(body["code"], "PAIR_WRONG");
        assert_eq!(body["left"], 3);
        assert!(body["error"].is_string());
        assert!(PhoneError::NotFound.body().get("left").is_none());
    }

    #[test]
    fn ct_eq_compares_content() {
        assert!(ct_eq(b"same", b"same"));
        assert!(!ct_eq(b"same", b"sama"));
        assert!(!ct_eq(b"same", b"same "));
    }

    #[test]
    fn rate_limit_counts_per_key_inside_the_window() {
        let mut rl = RateLimit::new(1000, 2);
        assert!(rl.allow("a", 0));
        assert!(rl.allow("a", 10));
        assert!(!rl.allow("a", 20));
        assert!(rl.allow("b", 20));
        assert!(rl.allow("a", 1000));
    }
}
