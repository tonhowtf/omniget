use omniget_core::core::desktop::screen::{Display, Size};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::about::About;
use crate::fullcontrol::{Door, Reach};

pub const PROTOCOL: u32 = 1;
pub const ALPN: &[u8] = b"omniget-link/1";
pub const DEFAULT_PORT: u16 = 47742;
pub const DISCOVERY_PORT: u16 = 47743;

pub const JSON: u8 = 0;
pub const VIDEO: u8 = 1;
pub const AUDIO: u8 = 2;
pub const BLOB: u8 = 3;

pub const MAX_JSON: usize = 4 * 1024 * 1024;
pub const MAX_BLOB: usize = 32 * 1024 * 1024;
pub const MAX_CHAT: usize = 8 * 1024;
pub const MAX_TEXT: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub pin: String,
    pub name: String,
    pub os: String,
    pub arch: String,
    pub version: String,
    pub port: u16,
}

impl Card {
    pub fn tidy(mut self) -> Self {
        for (field, max) in [
            (&mut self.pin, 80),
            (&mut self.name, 64),
            (&mut self.os, 16),
            (&mut self.arch, 16),
            (&mut self.version, 24),
        ] {
            *field = field
                .chars()
                .filter(|c| !c.is_control())
                .take(max)
                .collect::<String>()
                .trim()
                .to_string();
        }
        if self.name.is_empty() {
            self.name = "?".into();
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Permissions {
    pub screen: bool,
    pub input: bool,
    pub audio: bool,
    pub clipboard: bool,
    pub files: bool,
    pub commands: bool,
    pub tunnel: bool,
    pub power: bool,
    pub block_input: bool,
    pub privacy: bool,
    pub record: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Permission {
    Screen,
    Input,
    Audio,
    Clipboard,
    Files,
    Commands,
    Tunnel,
    Power,
    BlockInput,
    Privacy,
    Record,
}

impl Permissions {
    pub const NONE: Self = Self {
        screen: false,
        input: false,
        audio: false,
        clipboard: false,
        files: false,
        commands: false,
        tunnel: false,
        power: false,
        block_input: false,
        privacy: false,
        record: false,
    };

    pub const ALL: Self = Self {
        screen: true,
        input: true,
        audio: true,
        clipboard: true,
        files: true,
        commands: true,
        tunnel: true,
        power: true,
        block_input: true,
        privacy: true,
        record: true,
    };

    pub const VIEW: Self = Self {
        screen: true,
        audio: true,
        ..Self::NONE
    };

    pub fn has(&self, permission: Permission) -> bool {
        match permission {
            Permission::Screen => self.screen,
            Permission::Input => self.input,
            Permission::Audio => self.audio,
            Permission::Clipboard => self.clipboard,
            Permission::Files => self.files,
            Permission::Commands => self.commands,
            Permission::Tunnel => self.tunnel,
            Permission::Power => self.power,
            Permission::BlockInput => self.block_input,
            Permission::Privacy => self.privacy,
            Permission::Record => self.record,
        }
    }

    pub fn within(self, limit: Self) -> Self {
        Self {
            screen: self.screen && limit.screen,
            input: self.input && limit.input,
            audio: self.audio && limit.audio,
            clipboard: self.clipboard && limit.clipboard,
            files: self.files && limit.files,
            commands: self.commands && limit.commands,
            tunnel: self.tunnel && limit.tunnel,
            power: self.power && limit.power,
            block_input: self.block_input && limit.block_input,
            privacy: self.privacy && limit.privacy,
            record: self.record && limit.record,
        }
    }
}

impl Permissions {
    pub fn without(self, taken: Self) -> Self {
        self.within(Self {
            screen: !taken.screen,
            input: !taken.input,
            audio: !taken.audio,
            clipboard: !taken.clipboard,
            files: !taken.files,
            commands: !taken.commands,
            tunnel: !taken.tunnel,
            power: !taken.power,
            block_input: !taken.block_input,
            privacy: !taken.privacy,
            record: !taken.record,
        })
    }

    pub fn or(self, more: Self) -> Self {
        Self::ALL.without(Self::ALL.without(self).without(more))
    }
}

impl Default for Permissions {
    fn default() -> Self {
        Self::NONE
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Hello {
    pub protocol: u32,
    pub card: Card,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Open {
    Session {
        want: Permissions,
        #[serde(default)]
        password: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        resume: Option<String>,
    },
    Files,
    Tunnel {
        host: String,
        port: u16,
    },
    Rpc {
        path: String,
        body: Value,
    },
    Sync,
    Offer,
    FullControl,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostInfo {
    pub card: Card,
    pub user: String,
    pub os_version: String,
    pub displays: Vec<Display>,
    pub audio: bool,
    pub block_input: bool,
    pub privacy: bool,
    pub macs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub door: Option<Door>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "gate",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Gate {
    Commit {
        hash: String,
        #[serde(default)]
        password: bool,
    },
    Nonce {
        nonce: String,
    },
    Reveal {
        nonce: String,
    },
    Exchange {
        salt: String,
        rounds: u32,
        message: String,
    },
    Proof {
        message: String,
        proof: String,
    },
    Confirmed {
        proof: String,
        #[serde(default)]
        code_needed: bool,
    },
    Code {
        code: String,
    },
    Again,
    Ready {
        session: String,
        grant: Permissions,
        info: Box<HostInfo>,
    },
    Denied {
        reason: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    Best,
    #[default]
    Balanced,
    Fast,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PowerAction {
    Lock,
    SignOut,
    Restart,
    ShutDown,
    Sleep,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stroke {
    pub color: String,
    pub width: f64,
    pub points: Vec<(f64, f64)>,
}

const THINNEST: f64 = 0.5;
const WIDEST: f64 = 40.0;

impl Stroke {
    pub fn tidy(mut self) -> Option<Self> {
        let digits = self.color.strip_prefix('#')?;
        if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.width = self.width.clamp(THINNEST, WIDEST);
        Some(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Clip {
    Text { text: String },
    Image { width: u32, height: u32 },
    Files { names: Vec<String>, bytes: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ToHost {
    Video {
        display: u32,
        #[serde(default)]
        quality: Quality,
        #[serde(default)]
        h264: bool,
        #[serde(default)]
        paused: bool,
    },
    Ack {
        seq: u32,
    },
    Refresh,
    Move {
        x: f64,
        y: f64,
    },
    Button {
        x: f64,
        y: f64,
        button: u8,
        down: bool,
    },
    Wheel {
        dx: f64,
        dy: f64,
    },
    Key {
        code: String,
        down: bool,
    },
    Text {
        text: String,
    },
    Release,
    Combo {
        name: String,
    },
    Clipboard {
        clip: Clip,
    },
    Audio {
        on: bool,
    },
    Chat {
        text: String,
    },
    Draw {
        stroke: Stroke,
    },
    ClearDrawing,
    BlockInput {
        on: bool,
    },
    Privacy {
        on: bool,
    },
    Power {
        action: PowerAction,
    },
    Sizes {
        display: u32,
    },
    Resize {
        display: u32,
        #[serde(default)]
        size: Option<Size>,
    },
    About,
    SwitchSides,
    OpenApp,
    Dial {
        nonce: String,
    },
    Ping {
        id: u32,
    },
    Bye,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum ToViewer {
    Displays {
        displays: Vec<Display>,
    },
    Video {
        display: u32,
        width: u32,
        height: u32,
        h264: bool,
        encoder: String,
    },
    Cursor {
        x: f64,
        y: f64,
        display: u32,
        shape: String,
    },
    State {
        protected: bool,
        block_input: bool,
        privacy: bool,
        audio: bool,
        #[serde(default)]
        out_of_reach: bool,
    },
    Reach(Reach),
    Clipboard {
        clip: Clip,
    },
    Chat {
        text: String,
    },
    Grant {
        grant: Permissions,
    },
    Notice {
        code: String,
        #[serde(default)]
        detail: String,
    },
    Sizes {
        display: u32,
        sizes: Vec<Size>,
        now: Size,
        changed: bool,
    },
    About {
        about: Box<About>,
    },
    Pong {
        id: u32,
    },
    Bye {
        reason: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_never_gets_more_than_the_owner_allows() {
        let wanted = Permissions::ALL;
        let limit = Permissions {
            screen: true,
            ..Permissions::NONE
        };
        assert_eq!(wanted.within(limit), limit);
        assert!(!wanted.within(limit).has(Permission::Commands));
        assert_eq!(
            Permissions::VIEW.within(Permissions::NONE),
            Permissions::NONE
        );
    }

    #[test]
    fn missing_permissions_are_denied() {
        let p: Permissions = serde_json::from_str(r#"{"screen":true}"#).unwrap();
        assert!(p.screen);
        assert!(!p.input && !p.files && !p.commands);
    }

    #[test]
    fn names_from_the_network_lose_control_characters_and_length() {
        let card = Card {
            pin: "x".repeat(500),
            name: format!("PC\u{1b}[31m\n{}", "a".repeat(500)),
            os: "windows".into(),
            arch: "x86_64".into(),
            version: "1.0.5".into(),
            port: 1,
        }
        .tidy();
        assert_eq!(card.pin.len(), 80);
        assert_eq!(card.name.chars().count(), 64);
        assert!(!card.name.chars().any(char::is_control));
    }

    #[test]
    fn messages_use_the_names_the_page_sends() {
        let m: ToHost =
            serde_json::from_str(r#"{"t":"button","x":0.5,"y":0.25,"button":0,"down":true}"#)
                .unwrap();
        assert!(matches!(
            m,
            ToHost::Button {
                button: 0,
                down: true,
                ..
            }
        ));
        let m: ToHost = serde_json::from_str(r#"{"t":"power","action":"signOut"}"#).unwrap();
        assert!(matches!(
            m,
            ToHost::Power {
                action: PowerAction::SignOut
            }
        ));
        assert!(serde_json::from_str::<ToHost>(r#"{"t":"exec","cmd":"calc"}"#).is_err());
    }
}
