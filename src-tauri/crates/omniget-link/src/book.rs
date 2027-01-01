use std::net::SocketAddr;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use base64::Engine as _;
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::error::{LinkError, Result};
use crate::fullcontrol::Door;
use crate::proto::{Card, Permission, Permissions, DEFAULT_PORT};
use crate::says;

const MAX_COMPUTERS: usize = 200;
const MAX_ADDRESSES: usize = 6;
const MAX_HISTORY: usize = 200;
const ROUNDS: u32 = 310_000;
const MIN_PASSWORD: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Access {
    #[default]
    Ask,
    Always,
    Never,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Computer {
    pub pin: String,
    pub name: String,
    #[serde(default)]
    pub alias: Option<String>,
    pub os: String,
    pub arch: String,
    pub version: String,
    #[serde(default)]
    pub addrs: Vec<SocketAddr>,
    #[serde(default)]
    pub macs: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_seen_ms: i64,
    #[serde(default)]
    pub last_session_ms: Option<i64>,
    #[serde(default)]
    pub access: Access,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door: Option<Door>,
}

impl Computer {
    pub fn label(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Verifier {
    salt: String,
    rounds: u32,
    key: String,
}

impl Verifier {
    pub(crate) fn new(password: &str) -> Result<Self> {
        let mut salt = [0u8; 16];
        random(&mut salt)?;
        Ok(Self {
            salt: encode(&salt),
            rounds: ROUNDS,
            key: encode(&stretch(password, &salt, ROUNDS)?),
        })
    }

    pub fn salt(&self) -> (&str, u32) {
        (&self.salt, self.rounds)
    }

    pub fn key(&self) -> Result<Vec<u8>> {
        decode(&self.key)
    }
}

pub fn stretch(password: &str, salt: &[u8], rounds: u32) -> Result<[u8; 32]> {
    let rounds = NonZeroU32::new(rounds)
        .filter(|r| (10_000..=5_000_000).contains(&r.get()))
        .ok_or_else(|| LinkError::Protocol("password rounds out of range".into()))?;
    let mut key = [0u8; 32];
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        rounds,
        salt,
        password.as_bytes(),
        &mut key,
    );
    Ok(key)
}

pub fn random(into: &mut [u8]) -> Result<()> {
    SystemRandom::new()
        .fill(into)
        .map_err(|_| LinkError::Io("the system has no random source".into()))
}

pub fn encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn decode(text: &str) -> Result<Vec<u8>> {
    base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|_| LinkError::Protocol("invalid base64".into()))
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub available: bool,
    pub name: Option<String>,
    pub port: u16,
    pub permissions: Permissions,
    pub idle_minutes: u32,
    pub lock_when_done: bool,
    pub password: Option<Verifier>,
    pub code_secret: Option<String>,
    pub paused: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            available: false,
            name: None,
            port: DEFAULT_PORT,
            permissions: Permissions::ALL,
            idle_minutes: 0,
            lock_when_done: false,
            password: None,
            code_secret: None,
            paused: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Visit {
    pub pin: String,
    pub name: String,
    pub incoming: bool,
    pub started_ms: i64,
    pub ended_ms: Option<i64>,
    pub reason: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Contents {
    pub settings: Settings,
    pub computers: Vec<Computer>,
    pub history: Vec<Visit>,
    pub used_code: u64,
}

pub struct Book {
    path: PathBuf,
    contents: Mutex<Contents>,
    changes: watch::Sender<()>,
}

impl Book {
    pub fn open(path: PathBuf) -> Self {
        let contents = std::fs::read(&path)
            .ok()
            .and_then(|bytes| match serde_json::from_slice(&bytes) {
                Ok(contents) => Some(contents),
                Err(e) => {
                    tracing::warn!("[link] {} is damaged, keeping a copy: {e}", path.display());
                    let _ = std::fs::rename(&path, path.with_extension("damaged.json"));
                    None
                }
            })
            .unwrap_or_default();
        Self {
            path,
            contents: Mutex::new(contents),
            changes: watch::Sender::new(()),
        }
    }

    pub(crate) fn changes(&self) -> &watch::Sender<()> {
        &self.changes
    }

    fn lock(&self) -> MutexGuard<'_, Contents> {
        self.contents.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, contents: &Contents) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(contents)?;
        let next = self.path.with_extension("next");
        omniget_core::core::secrets::write_private(&next, &bytes).map_err(LinkError::Io)?;
        std::fs::rename(&next, &self.path)?;
        Ok(())
    }

    pub fn read<T>(&self, look: impl FnOnce(&Contents) -> T) -> T {
        look(&self.lock())
    }

    pub fn write<T>(&self, change: impl FnOnce(&mut Contents) -> Result<T>) -> Result<T> {
        let mut contents = self.lock();
        let mut draft = contents.clone();
        let out = change(&mut draft)?;
        self.save(&draft)?;
        *contents = draft;
        self.changes.send_replace(());
        Ok(out)
    }

    pub fn settings(&self) -> Settings {
        self.read(|c| c.settings.clone())
    }

    pub fn get(&self, pin: &str) -> Option<Computer> {
        self.read(|c| c.computers.iter().find(|p| p.pin == pin).cloned())
    }

    pub fn find(&self, needle: &str) -> Result<Computer> {
        let needle = needle.trim();
        self.read(|c| {
            if let Some(exact) = c.computers.iter().find(|p| p.pin == needle) {
                return Ok(exact.clone());
            }
            let named: Vec<&Computer> = c
                .computers
                .iter()
                .filter(|p| {
                    p.name.eq_ignore_ascii_case(needle) || p.label().eq_ignore_ascii_case(needle)
                })
                .collect();
            match named.as_slice() {
                [one] => Ok((*one).clone()),
                [] => Err(LinkError::NotFound(format!("no computer named {needle:?}"))),
                _ => Err(LinkError::Invalid(format!(
                    "more than one computer is named {needle:?}"
                ))),
            }
        })
    }

    pub fn met(&self, card: &Card, addr: Option<SocketAddr>, macs: &[String]) -> Result<Computer> {
        self.write(|c| {
            let at = match c.computers.iter().position(|p| p.pin == card.pin) {
                Some(at) => at,
                None => {
                    if c.computers.len() >= MAX_COMPUTERS {
                        let oldest = c
                            .computers
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| !p.favorite && p.access == Access::Ask)
                            .min_by_key(|(_, p)| p.last_seen_ms)
                            .map(|(at, _)| at)
                            .ok_or_else(|| {
                                LinkError::Conflict("too many computers are saved".into())
                            })?;
                        c.computers.remove(oldest);
                    }
                    c.computers.push(Computer {
                        pin: card.pin.clone(),
                        name: String::new(),
                        alias: None,
                        os: String::new(),
                        arch: String::new(),
                        version: String::new(),
                        addrs: Vec::new(),
                        macs: Vec::new(),
                        favorite: false,
                        last_seen_ms: 0,
                        last_session_ms: None,
                        access: Access::Ask,
                        permissions: Permissions::NONE,
                        door: None,
                    });
                    c.computers.len() - 1
                }
            };
            let known = &mut c.computers[at];
            known.name.clone_from(&card.name);
            known.os.clone_from(&card.os);
            known.arch.clone_from(&card.arch);
            known.version.clone_from(&card.version);
            known.last_seen_ms = now_ms();
            if let Some(addr) = addr {
                known.addrs.retain(|a| *a != addr);
                known.addrs.insert(0, addr);
                known.addrs.truncate(MAX_ADDRESSES);
            }
            if !macs.is_empty() {
                known.macs = macs.iter().take(8).cloned().collect();
            }
            Ok(known.clone())
        })
    }

    pub fn change(&self, pin: &str, change: impl FnOnce(&mut Computer)) -> Result<Computer> {
        self.write(|c| {
            let known = c
                .computers
                .iter_mut()
                .find(|p| p.pin == pin)
                .ok_or_else(|| LinkError::NotFound("that computer is not saved here".into()))?;
            change(known);
            Ok(known.clone())
        })
    }

    pub fn forget(&self, pin: &str) -> Result<bool> {
        self.write(|c| {
            let before = c.computers.len();
            c.computers.retain(|p| p.pin != pin);
            Ok(c.computers.len() != before)
        })
    }

    pub fn standing(&self, pin: &str) -> (Access, Permissions) {
        self.read(|c| {
            c.computers.iter().find(|p| p.pin == pin).map_or(
                (Access::Ask, Permissions::NONE),
                |p| {
                    let granted = if p.access == Access::Always {
                        p.permissions
                    } else {
                        Permissions::NONE
                    };
                    (p.access, granted)
                },
            )
        })
    }

    pub fn always(&self, pin: &str, permission: Permission) -> bool {
        self.standing(pin).1.has(permission)
    }

    pub fn set_password(&self, password: Option<&str>) -> Result<()> {
        let verifier = match password {
            None => None,
            Some(p) if p.chars().count() < MIN_PASSWORD => {
                return Err(LinkError::Invalid(says::SHORT_PASSWORD.into()))
            }
            Some(p) => Some(Verifier::new(p)?),
        };
        self.write(|c| {
            if verifier.is_none() {
                c.settings.code_secret = None;
            }
            c.settings.password = verifier;
            Ok(())
        })
    }

    pub fn log(&self, visit: Visit) -> Result<()> {
        self.write(|c| {
            c.history.push(visit);
            let extra = c.history.len().saturating_sub(MAX_HISTORY);
            c.history.drain(..extra);
            Ok(())
        })
    }

    pub fn log_end(&self, pin: &str, started_ms: i64, reason: &str) -> Result<()> {
        self.write(|c| {
            if let Some(visit) = c
                .history
                .iter_mut()
                .rev()
                .find(|v| v.pin == pin && v.started_ms == started_ms)
            {
                visit.ended_ms = Some(now_ms());
                visit.reason = Some(reason.to_string());
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(pin: &str, name: &str) -> Card {
        Card {
            pin: pin.into(),
            name: name.into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            version: "1.0.5".into(),
            port: 47742,
        }
    }

    fn book() -> (tempfile::TempDir, Book) {
        let dir = tempfile::tempdir().unwrap();
        let book = Book::open(dir.path().join("link/book.json"));
        (dir, book)
    }

    #[test]
    fn a_new_computer_must_ask() {
        let (_dir, book) = book();
        book.met(&card("p1", "PC"), None, &[]).unwrap();
        assert_eq!(book.standing("p1"), (Access::Ask, Permissions::NONE));
        assert_eq!(book.standing("unknown"), (Access::Ask, Permissions::NONE));
    }

    #[test]
    fn permissions_only_count_while_access_is_always() {
        let (_dir, book) = book();
        book.met(&card("p1", "PC"), None, &[]).unwrap();
        book.change("p1", |c| {
            c.access = Access::Always;
            c.permissions = Permissions::ALL;
        })
        .unwrap();
        assert!(book.always("p1", Permission::Commands));
        book.change("p1", |c| c.access = Access::Never).unwrap();
        assert!(!book.always("p1", Permission::Commands));
    }

    #[test]
    fn what_was_saved_comes_back_and_addresses_stay_short() {
        let (dir, book) = book();
        for i in 0..10u8 {
            let addr: SocketAddr = format!("192.168.1.{i}:47742").parse().unwrap();
            book.met(&card("p1", "PC"), Some(addr), &["aa:bb:cc:dd:ee:ff".into()])
                .unwrap();
        }
        book.set_password(Some("correct horse")).unwrap();
        let again = Book::open(dir.path().join("link/book.json"));
        let known = again.find("pc").unwrap();
        assert_eq!(known.addrs.len(), MAX_ADDRESSES);
        assert_eq!(known.addrs[0], "192.168.1.9:47742".parse().unwrap());
        assert!(again.settings().password.is_some());
        let raw = std::fs::read_to_string(dir.path().join("link/book.json")).unwrap();
        assert!(!raw.contains("correct horse"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join("link/book.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("book.json");
        std::fs::write(&path, b"{not json").unwrap();
        let book = Book::open(path.clone());
        assert!(book.read(|c| c.computers.is_empty()));
        assert!(dir.path().join("book.damaged.json").exists());
    }

    #[test]
    fn short_passwords_are_refused() {
        let (_dir, book) = book();
        assert!(book.set_password(Some("1234567")).is_err());
        assert!(book.settings().password.is_none());
    }

    #[test]
    fn two_computers_with_one_name_need_the_key() {
        let (_dir, book) = book();
        book.met(&card("p1", "PC"), None, &[]).unwrap();
        book.met(&card("p2", "PC"), None, &[]).unwrap();
        assert!(matches!(book.find("PC"), Err(LinkError::Invalid(_))));
        assert_eq!(book.find("p2").unwrap().pin, "p2");
    }
}
