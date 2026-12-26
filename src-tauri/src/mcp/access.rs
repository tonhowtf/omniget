//! What other programs may do through MCP. A program needs the token its connection wrote,
//! unless the person opens the server in Settings › AI & agents. Web pages stay out regardless:
//! local_bridge refuses any Origin.

use super::policy::{self, Principal, SCOPES};
use omniget_core::core::agent_rules::{self, AgentRules};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        OnceLock, RwLock,
    },
};

pub const LOCAL_ID: &str = "local";
const ACCESS_VERSION: u32 = 1;
const MAX_ACCESS_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Access {
    #[serde(default)]
    pub access_version: u32,
    pub reconnect_required: bool,
    #[serde(skip)]
    pub config_unavailable: bool,
    pub enabled: bool,
    /// Programs on this computer connect without a token.
    pub open: bool,
    /// Writes to accounts, system cleanups and new connections wait for a click in the window.
    pub ask_first: bool,
    pub disabled_scopes: Vec<String>,
    pub disabled_areas: Vec<String>,
    pub agent_rules: AgentRules,
}

impl Default for Access {
    fn default() -> Self {
        Self {
            access_version: ACCESS_VERSION,
            reconnect_required: false,
            config_unavailable: false,
            enabled: true,
            open: false,
            ask_first: false,
            disabled_scopes: Vec::new(),
            disabled_areas: Vec::new(),
            agent_rules: agent_rules::STRICT,
        }
    }
}

impl Access {
    fn unavailable() -> Self {
        Self {
            enabled: false,
            config_unavailable: true,
            ask_first: true,
            disabled_scopes: SCOPES.iter().map(|s| s.to_string()).collect(),
            ..Self::default()
        }
    }

    pub fn effective_rules(&self) -> AgentRules {
        let rules = self.agent_rules;
        AgentRules {
            approve_telegram: rules.approve_telegram || self.ask_first,
            approve_whatsapp_rules: rules.approve_whatsapp_rules || self.ask_first,
            approve_cleanup: rules.approve_cleanup || self.ask_first,
            ..rules
        }
    }

    pub fn scopes(&self) -> Vec<String> {
        SCOPES
            .iter()
            .filter(|s| !self.disabled_scopes.iter().any(|d| d == *s))
            .map(|s| s.to_string())
            .collect()
    }
}

fn file() -> Option<std::path::PathBuf> {
    if cfg!(test) && std::env::var_os("OMNIGET_DATA_DIR").is_none() {
        return None;
    }
    omniget_core::core::tools::tools_dir().map(|d| d.join("mcp.json"))
}

fn read_checked(path: &Path) -> io::Result<Access> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Access::default()),
        Err(err) => return Err(err),
    };
    let mut bytes = Vec::new();
    file.take(MAX_ACCESS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_ACCESS_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

fn save_at(path: &Path, access: &Access) -> io::Result<()> {
    read_checked(path)?;
    let bytes = serde_json::to_vec_pretty(access).map_err(io::Error::other)?;
    if access.config_unavailable || bytes.len() as u64 > MAX_ACCESS_BYTES {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(&bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

fn read_at(path: &Path) -> Access {
    let mut access = match read_checked(path) {
        Ok(access) => access,
        Err(err) => {
            tracing::warn!("MCP disabled: could not read permissions ({})", err.kind());
            return Access::unavailable();
        }
    };
    for scope in &mut access.disabled_scopes {
        *scope = policy::current_scope(scope).to_string();
    }
    for area in &mut access.disabled_areas {
        *area = policy::current_area(area).to_string();
    }
    if access.access_version < ACCESS_VERSION {
        access.access_version = ACCESS_VERSION;
        if access.open {
            access.open = false;
            access.reconnect_required = true;
            if let Err(err) = save_at(path, &access) {
                tracing::warn!("Could not persist MCP access migration: {}", err.kind());
            }
        }
    }
    access
}

fn current() -> &'static RwLock<Access> {
    static CURRENT: OnceLock<RwLock<Access>> = OnceLock::new();
    CURRENT.get_or_init(|| {
        let access = match file() {
            Some(path) => read_at(&path),
            None if cfg!(test) => Access::default(),
            None => Access::unavailable(),
        };
        agent_rules::set(access.effective_rules());
        RwLock::new(access)
    })
}

pub fn get() -> Access {
    current()
        .read()
        .map(|a| a.clone())
        .unwrap_or_else(|_| Access::unavailable())
}

enum Change {
    Enabled(bool),
    Permissions(Access),
}

fn apply_change(current: Access, change: Change) -> Result<Access, &'static str> {
    if current.config_unavailable {
        return Err("MCP_CONFIG_UNAVAILABLE");
    }
    let mut next = match change {
        Change::Enabled(enabled) => Access { enabled, ..current },
        Change::Permissions(mut permissions) => {
            permissions.enabled = current.enabled;
            permissions.reconnect_required &= current.reconnect_required && !permissions.open;
            permissions
        }
    };
    next.access_version = ACCESS_VERSION;
    Ok(next)
}

fn write_change(change: Change) -> Result<(), String> {
    let path = file().ok_or("no data dir")?;
    let access = apply_change(get(), change)?;
    save_at(&path, &access).map_err(|e| e.to_string())?;
    *current().write().map_err(|_| "MCP_CONFIG_UNAVAILABLE")? = access.clone();
    agent_rules::set(access.effective_rules());
    policy::sync_local(&access.scopes())
}

fn update(change: Change) -> Result<(), String> {
    static SAVING: AtomicBool = AtomicBool::new(false);
    if SAVING.swap(true, Ordering::Acquire) {
        return Err("MCP_CONFIG_BUSY".into());
    }
    let result = write_change(change);
    SAVING.store(false, Ordering::Release);
    result
}

pub fn set(access: Access) -> Result<(), String> {
    update(Change::Permissions(access))
}

pub fn set_enabled(enabled: bool) -> Result<(), String> {
    update(Change::Enabled(enabled))
}

pub fn local() -> Principal {
    static SYNCED: OnceLock<()> = OnceLock::new();
    let scopes = get().scopes();
    SYNCED.get_or_init(|| {
        let _ = policy::sync_local(&scopes);
    });
    Principal {
        id: LOCAL_ID.into(),
        name: "Local".into(),
        scopes,
    }
}

pub fn resolve(token: Option<&str>) -> Option<Principal> {
    let access = get();
    if access.config_unavailable {
        return None;
    }
    if let Some(token) = token {
        if let Ok(mut principal) = policy::authenticate(token) {
            principal
                .scopes
                .retain(|scope| !access.disabled_scopes.contains(scope));
            return Some(principal);
        }
        return super::session_principal(token);
    }
    access.open.then(local)
}

pub fn sees_everything(p: &Principal) -> bool {
    p.id == LOCAL_ID
}

pub fn describe() -> Value {
    let access = get();
    json!({
        "reconnectRequired": access.reconnect_required,
        "configUnavailable": access.config_unavailable,
        "access": access,
        "scopes": SCOPES,
        "areas": super::invoke::areas(),
    })
}

#[cfg(test)]
pub fn close_for_test() {
    if let Ok(mut slot) = current().write() {
        slot.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_needs_a_token_by_default() {
        assert!(!Access::default().open);
        close_for_test();
        assert!(resolve(None).is_none());
    }

    #[test]
    fn everything_is_on_until_turned_off() {
        let a = Access::default();
        assert!(a.enabled && !a.open && !a.ask_first);
        assert_eq!(a.scopes().len(), SCOPES.len());
        let off = Access {
            disabled_scopes: vec!["social_write".into()],
            ..Access::default()
        };
        assert!(!off.scopes().iter().any(|s| s == "social_write"));
    }

    #[test]
    fn agent_rules_stay_strict_until_the_file_relaxes_them() -> Result<(), serde_json::Error> {
        let old: Access = serde_json::from_str(r#"{"askFirst":false}"#)?;
        assert_eq!(old.effective_rules(), agent_rules::STRICT);
        assert_eq!(Access::unavailable().agent_rules, agent_rules::STRICT);
        let mut access: Access = serde_json::from_str(
            r#"{"agentRules":{"socialActionsPerWindow":0,"approveTelegram":false,"approveCleanup":false}}"#,
        )?;
        let rules = access.effective_rules();
        assert_eq!(rules.social_actions_per_window, 0);
        assert!(!rules.approve_telegram && !rules.approve_cleanup);
        assert!(rules.approve_whatsapp_rules && rules.company_owner_only);
        access.ask_first = true;
        let rules = access.effective_rules();
        assert!(rules.approve_telegram && rules.approve_cleanup);
        Ok(())
    }

    #[test]
    fn missing_open_defaults_to_closed() {
        let a: Access = serde_json::from_str(r#"{"enabled":true}"#).unwrap();
        assert!(!a.open && a.enabled);
        assert_eq!(a.access_version, 0);
    }

    #[test]
    fn migrates_unversioned_open_access_once_and_preserves_preferences() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mcp.json");
        std::fs::write(
            &path,
            r#"{"enabled":false,"open":true,"askFirst":true,"disabledScopes":["history"],"disabledAreas":["music"]}"#,
        )?;
        let mut access = read_at(&path);
        assert!(!access.open && access.reconnect_required);
        assert!(!access.enabled && access.ask_first);
        assert_eq!(access.disabled_scopes, ["history"]);
        assert_eq!(access.disabled_areas, ["music"]);

        let persisted = read_at(&path);
        assert!(!persisted.open && persisted.reconnect_required);
        access = apply_change(persisted, Change::Enabled(true)).map_err(io::Error::other)?;
        save_at(&path, &access)?;
        assert!(read_at(&path).reconnect_required);
        access.reconnect_required = false;
        save_at(&path, &access)?;
        assert!(!read_at(&path).reconnect_required);
        access.open = true;
        save_at(&path, &access)?;
        assert!(read_at(&path).open);
        Ok(())
    }

    #[test]
    fn missing_and_closed_profiles_have_no_reconnect_prompt() -> std::io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mcp.json");
        assert_eq!(read_at(&path), Access::default());
        assert!(!path.exists());
        std::fs::write(&path, r#"{"open":false}"#)?;
        let access = read_at(&path);
        assert!(!access.open && !access.reconnect_required);
        Ok(())
    }

    #[test]
    fn invalid_access_stays_off_and_is_not_overwritten() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("mcp.json");
        let mut oversized = br#"{"enabled":true,"open":true}"#.to_vec();
        oversized.resize(MAX_ACCESS_BYTES as usize + 1, b' ');
        for bytes in [Vec::new(), br#"{"enabled":true,"#.to_vec(), oversized] {
            std::fs::write(&path, &bytes)?;
            let access = read_at(&path);
            assert!(!access.enabled && !access.open && access.config_unavailable);
            assert!(apply_change(access, Change::Enabled(true)).is_err());
            assert!(save_at(&path, &Access::default()).is_err());
            assert_eq!(std::fs::read(&path)?, bytes);
        }
        let unreadable = read_at(dir.path());
        assert!(!unreadable.enabled && unreadable.config_unavailable);
        Ok(())
    }

    #[test]
    fn stale_permissions_do_not_reenable_the_server() -> Result<(), &'static str> {
        let stale = Access {
            ask_first: true,
            ..Access::default()
        };
        let off = apply_change(Access::default(), Change::Enabled(false))?;
        let saved = apply_change(off, Change::Permissions(stale))?;
        assert!(!saved.enabled && saved.ask_first);
        let on = apply_change(saved, Change::Enabled(true))?;
        assert!(on.enabled && on.ask_first);
        Ok(())
    }
}
