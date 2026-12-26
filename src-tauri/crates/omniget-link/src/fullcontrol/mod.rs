pub mod desk;
pub mod door;
pub mod order;
mod owner;
pub mod porter;
#[cfg(windows)]
mod program;
pub mod words;

use std::path::Path;

use omniget_core::core::process::start_token;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::says;

pub const PORT: u16 = 47744;
pub const VERSION: u32 = 1;
pub const CTRL_ALT_DEL: &str = "ctrlAltDel";
pub const SERVICE: &str = "OmniGetFullControl";
pub const PROGRAM: &str = "omniget-fullcontrol.exe";
pub const NOTICE: &str = "public.json";
pub const SWITCH: &str = "switch.json";
pub const MAX_VIEWERS: usize = 32;

const PIN: usize = 44;
const LARGEST: u64 = 64 * 1024;
const SWITCH_SIZE: usize = 4096;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Door {
    pub pin: String,
    pub port: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Reach {
    pub screen: bool,
    pub input: bool,
    pub blocked: bool,
    pub signed_in: bool,
}

impl Reach {
    pub fn takes_input(&self) -> bool {
        self.screen || self.input || self.blocked
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Viewer {
    pub pin: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub version: u32,
    pub app: String,
    pub pin: String,
    pub port: u16,
    pub viewers: Vec<Viewer>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switch {
    pub paused: bool,
    pub blocked: Vec<String>,
    #[serde(default)]
    pub may_block: Vec<String>,
    #[serde(default)]
    pub app: Option<Running>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    pub started: u64,
    pub live: Vec<String>,
}

impl Running {
    pub fn this(live: Vec<String>) -> Option<Self> {
        let pid = std::process::id();
        let started = start_token(pid)?;
        Some(Self { pid, started, live })
    }

    pub fn still(&self) -> bool {
        start_token(self.pid) == Some(self.started)
    }
}

#[cfg(windows)]
pub fn folder() -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath};
    let mut path = std::ptr::null_mut();
    // SAFETY: the returned text ends in a zero and is freed after it is copied.
    let programs = unsafe {
        let found =
            SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut path);
        let text = (found == 0 && !path.is_null()).then(|| {
            let long = (0..).take_while(|at| *path.add(*at) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, long))
        });
        CoTaskMemFree(path.cast());
        text
    };
    Some(std::path::PathBuf::from(programs?).join("OmniGet Full Control"))
}

pub fn is_pin(text: &str) -> bool {
    crate::book::decode(text).is_ok_and(|bytes| text.len() == PIN && bytes.len() == 32)
}

pub fn code(pin: &str) -> String {
    let bytes = crate::book::decode(pin).unwrap_or_default();
    let pairs: Vec<String> = bytes
        .chunks(2)
        .take(4)
        .map(|pair| pair.iter().map(|b| format!("{b:02X}")).collect())
        .collect();
    pairs.join("-")
}

pub fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    use std::io::Read;
    let mut text = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(LARGEST + 1).read_to_end(&mut text).ok()?;
    let fits = text.len() as u64 <= LARGEST;
    fits.then(|| serde_json::from_slice(&text).ok()).flatten()
}

impl Notice {
    pub fn read(folder: &Path) -> Option<Self> {
        read(&folder.join(NOTICE))
    }

    pub fn door_for(&self, pin: &str) -> Option<Door> {
        let listed = self.viewers.iter().any(|v| v.pin == pin);
        listed.then(|| Door {
            pin: self.pin.clone(),
            port: self.port,
        })
    }
}

impl Switch {
    pub fn shut() -> Self {
        Self {
            paused: true,
            ..Self::default()
        }
    }

    pub fn read(folder: &Path) -> Self {
        read(&folder.join(SWITCH)).unwrap_or_else(Self::shut)
    }

    // WHY: one write of a fixed size, so whoever reads meanwhile never sees half a file.
    pub fn write(&self, folder: &Path) -> std::io::Result<()> {
        use std::io::Write;
        let mut text = serde_json::to_vec(self)?;
        text.resize(text.len().max(SWITCH_SIZE), b' ');
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(folder.join(SWITCH))?;
        let before = file.metadata()?.len();
        file.write_all(&text)?;
        if before > text.len() as u64 {
            file.set_len(text.len() as u64)?;
        }
        Ok(())
    }

    pub fn app_runs(&self) -> bool {
        self.app.as_ref().is_some_and(Running::still)
    }

    // WHY: while OmniGet is open there, its own session is what shows the visit to the owner.
    pub fn allows(&self, pin: &str, app_runs: bool) -> std::result::Result<(), &'static str> {
        if self.paused {
            return Err(says::PAUSED);
        }
        if self.blocked.iter().any(|b| b == pin) {
            return Err(says::BLOCKED);
        }
        let shown = |app: &Running| app.live.iter().any(|l| l == pin);
        if app_runs && !self.app.as_ref().is_some_and(shown) {
            return Err(says::APP_FIRST);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notice() -> Notice {
        Notice {
            version: VERSION,
            app: "1.0.5".into(),
            pin: "service".into(),
            port: PORT,
            viewers: vec![Viewer {
                pin: "mac".into(),
                name: "Mac".into(),
            }],
        }
    }

    #[test]
    fn only_a_listed_computer_hears_about_the_door() {
        let door = notice().door_for("mac").unwrap();
        assert_eq!((door.pin.as_str(), door.port), ("service", PORT));
        assert_eq!(notice().door_for("someone"), None);
    }

    #[test]
    fn the_switch_decides_who_passes() {
        assert!(Switch::default().allows("mac", false).is_ok());
        assert_eq!(Switch::shut().allows("mac", false), Err(says::PAUSED));
        let blocked = Switch {
            blocked: vec!["mac".into()],
            ..Switch::default()
        };
        assert_eq!(blocked.allows("mac", false), Err(says::BLOCKED));
        assert!(blocked.allows("pc", false).is_ok());
        let open = Switch {
            app: Running::this(vec!["mac".into()]),
            ..Switch::default()
        };
        assert!(open.app_runs());
        assert!(open.allows("mac", true).is_ok());
        assert_eq!(open.allows("pc", true), Err(says::APP_FIRST));
        assert!(open.allows("pc", false).is_ok(), "OmniGet was closed there");
        let gone = Running {
            started: 1,
            ..open.app.unwrap()
        };
        assert!(!gone.still(), "another program took its number");
    }

    #[test]
    fn a_code_is_short_and_tells_computers_apart() {
        use omniget_core::core::peer::identity::Identity;
        let (a, b) = (
            Identity::generate().unwrap().1,
            Identity::generate().unwrap().1,
        );
        assert!(is_pin(&a.pin) && !is_pin("AAAA") && !is_pin(&format!("{} ", a.pin)));
        assert_eq!(code(&a.pin).len(), 19);
        assert_eq!(
            code(&a.pin).replace('-', "").to_lowercase(),
            a.pin_hex[..16]
        );
        assert_ne!(code(&a.pin), code(&b.pin));
    }

    #[test]
    fn a_switch_is_rewritten_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let open = Switch::default();
        assert!(open.write(dir.path()).is_err(), "it never creates the file");
        std::fs::write(dir.path().join(SWITCH), "").unwrap();
        let many = Switch {
            blocked: (0..200).map(|n| format!("{n:044}")).collect(),
            ..Switch::default()
        };
        many.write(dir.path()).unwrap();
        assert_eq!(Switch::read(dir.path()), many);
        open.write(dir.path()).unwrap();
        assert_eq!(Switch::read(dir.path()), open);
        let long = std::fs::metadata(dir.path().join(SWITCH)).unwrap().len();
        assert_eq!(long, SWITCH_SIZE as u64);
    }

    #[test]
    fn a_switch_that_cannot_be_read_keeps_the_door_shut() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            Switch::read(dir.path()).allows("mac", false),
            Err(says::PAUSED)
        );
        let file = dir.path().join(SWITCH);
        for text in ["", "{", r#"{"paused":false}"#] {
            std::fs::write(&file, text).unwrap();
            assert!(Switch::read(dir.path()).paused, "{text:?}");
        }
        let long = format!(
            r#"{{"paused":false,"blocked":[]}}{}"#,
            " ".repeat(LARGEST as usize)
        );
        std::fs::write(&file, long).unwrap();
        assert!(Switch::read(dir.path()).paused);
        std::fs::write(&file, r#"{"paused":false,"blocked":["pc"]}"#).unwrap();
        let switch = Switch::read(dir.path());
        assert_eq!(switch.allows("mac", false), Ok(()));
        assert_eq!(switch.allows("pc", false), Err(says::BLOCKED));
    }
}
