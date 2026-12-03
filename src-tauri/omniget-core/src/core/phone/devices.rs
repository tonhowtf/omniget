use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{ct_eq, random_b64, token_hash, PhoneError};

pub const MAX_DEVICES: usize = 32;
const MAX_NAME_CHARS: usize = 64;
const TOKEN_BYTES: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub paired_at_ms: i64,
    pub token_hash: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PhoneState {
    pub enabled: bool,
    pub port: u16,
    pub devices: Vec<PhoneDevice>,
}

pub fn clean_label(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let cut: String = cleaned.chars().take(MAX_NAME_CHARS).collect();
    if cut.is_empty() {
        fallback.to_string()
    } else {
        cut
    }
}

pub fn clean_platform(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "ios" => "ios",
        "android" => "android",
        _ => "other",
    }
}

impl PhoneState {
    pub fn load(path: &Path) -> Self {
        std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let body = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        crate::core::secrets::write_private(path, &body)
    }

    pub fn add(
        &mut self,
        name: &str,
        platform: &str,
        now_ms: i64,
    ) -> Result<(String, PhoneDevice), PhoneError> {
        if self.devices.len() >= MAX_DEVICES {
            return Err(PhoneError::Failed(
                "too many paired phones, remove one on the computer first".into(),
            ));
        }
        let token = random_b64(TOKEN_BYTES);
        let device = PhoneDevice {
            id: random_b64(9),
            name: clean_label(name, "Phone"),
            platform: clean_platform(platform).to_string(),
            paired_at_ms: now_ms,
            token_hash: token_hash(&token),
        };
        self.devices.push(device.clone());
        Ok((token, device))
    }

    pub fn find_by_token(&self, token: &str) -> Option<&PhoneDevice> {
        let hash = token_hash(token);
        let mut found = None;
        for device in &self.devices {
            if ct_eq(device.token_hash.as_bytes(), hash.as_bytes()) {
                found = Some(device);
            }
        }
        found
    }

    pub fn revoke(&mut self, id: &str) -> bool {
        let before = self.devices.len();
        self.devices.retain(|d| d.id != id);
        self.devices.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_returns_a_256_bit_token_and_stores_only_its_hash() {
        let mut st = PhoneState::default();
        let (token, device) = st.add("  Ana's\tiPhone\n", "iOS", 42).unwrap();
        assert_eq!(crate::core::phone::unb64(&token).unwrap().len(), 32);
        assert_eq!(token.len(), 43);
        assert_eq!(device.name, "Ana's iPhone");
        assert_eq!(device.platform, "ios");
        assert_eq!(device.paired_at_ms, 42);
        assert_eq!(device.token_hash, token_hash(&token));
        let stored = serde_json::to_string(&st).unwrap();
        assert!(!stored.contains(&token));
        assert!(stored.contains(&device.token_hash));
    }

    #[test]
    fn find_by_token_matches_only_the_right_device() {
        let mut st = PhoneState::default();
        let (t1, d1) = st.add("one", "android", 1).unwrap();
        let (t2, d2) = st.add("two", "ios", 2).unwrap();
        assert_eq!(st.find_by_token(&t1).unwrap().id, d1.id);
        assert_eq!(st.find_by_token(&t2).unwrap().id, d2.id);
        assert!(st.find_by_token("nope").is_none());
        assert!(st.find_by_token(&d1.token_hash).is_none());
    }

    #[test]
    fn revoke_removes_the_device_and_its_token() {
        let mut st = PhoneState::default();
        let (token, device) = st.add("one", "android", 1).unwrap();
        assert!(st.revoke(&device.id));
        assert!(!st.revoke(&device.id));
        assert!(st.find_by_token(&token).is_none());
    }

    #[test]
    fn labels_are_bounded_and_never_empty() {
        assert_eq!(clean_label("", "Phone"), "Phone");
        assert_eq!(clean_label("\u{0}\u{7}", "Phone"), "Phone");
        assert_eq!(clean_label(&"x".repeat(500), "Phone").chars().count(), 64);
        assert_eq!(clean_platform("windows"), "other");
    }

    #[test]
    fn the_device_list_is_capped() {
        let mut st = PhoneState::default();
        for i in 0..MAX_DEVICES {
            st.add(&format!("p{i}"), "ios", 0).unwrap();
        }
        assert!(matches!(
            st.add("more", "ios", 0),
            Err(PhoneError::Failed(_))
        ));
    }

    #[test]
    fn state_round_trips_through_disk_and_tolerates_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("phone").join("state.json");
        assert_eq!(PhoneState::load(&path), PhoneState::default());
        let mut st = PhoneState {
            enabled: true,
            port: 47863,
            devices: Vec::new(),
        };
        st.add("one", "android", 7).unwrap();
        st.save(&path).unwrap();
        assert_eq!(PhoneState::load(&path), st);
        st.devices.clear();
        st.save(&path).unwrap();
        assert_eq!(PhoneState::load(&path), st);
        std::fs::write(&path, b"{not json").unwrap();
        assert_eq!(PhoneState::load(&path), PhoneState::default());
    }
}
