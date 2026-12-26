use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, thiserror::Error)]
pub enum PeerError {
    #[error("PEER_INVALID_INPUT: {0}")]
    InvalidInput(String),
    #[error("PEER_INVALID_URL: {0}")]
    InvalidUrl(String),
    #[error("PEER_HOST_NOT_PRIVATE: {0}")]
    HostNotPrivate(String),
    #[error("PEER_NOT_FOUND: {0}")]
    NotFound(String),
    #[error("PEER_TLS_PIN_MISMATCH: {0}")]
    TlsPinMismatch(String),
    #[error("PEER_UNAUTHORIZED: {0}")]
    Unauthorized(String),
    #[error("PEER_FORBIDDEN: {0}")]
    Forbidden(String),
    #[error("PEER_KILL_SWITCH: {0}")]
    KillSwitchActive(String),
    #[error("PEER_TIMEOUT: {0}")]
    Timeout(String),
    #[error("PEER_TRANSPORT: {0}")]
    Transport(String),
    #[error("PEER_REMOTE_ERROR: {0}")]
    RemoteError(String),
    #[error("{code}: {message}")]
    RemoteStructured {
        code: String,
        message: String,
        retryable: bool,
        next_step: String,
    },
    #[error("PEER_IO: {0}")]
    Io(String),
}

impl PeerError {
    pub fn code(&self) -> &str {
        match self {
            Self::InvalidInput(_) => "PEER_INVALID_INPUT",
            Self::InvalidUrl(_) => "PEER_INVALID_URL",
            Self::HostNotPrivate(_) => "PEER_HOST_NOT_PRIVATE",
            Self::NotFound(_) => "PEER_NOT_FOUND",
            Self::TlsPinMismatch(_) => "PEER_TLS_PIN_MISMATCH",
            Self::Unauthorized(_) => "PEER_UNAUTHORIZED",
            Self::Forbidden(_) => "PEER_FORBIDDEN",
            Self::KillSwitchActive(_) => "PEER_KILL_SWITCH",
            Self::Timeout(_) => "PEER_TIMEOUT",
            Self::Transport(_) => "PEER_TRANSPORT",
            Self::RemoteError(_) => "PEER_REMOTE_ERROR",
            Self::RemoteStructured { code, .. } => code.as_str(),
            Self::Io(_) => "PEER_IO",
        }
    }

    pub fn retryable(&self) -> bool {
        match self {
            Self::Timeout(_) | Self::Transport(_) => true,
            Self::RemoteStructured { retryable, .. } => *retryable,
            _ => false,
        }
    }

    pub fn next_step(&self) -> &str {
        match self {
            Self::HostNotPrivate(_) => {
                "use a private LAN IP, .local hostname, or Tailscale .ts.net address"
            }
            Self::NotFound(_) => {
                "call peer_manage with op=list or op=discover; a new computer connects from Computers in OmniGet, or with op=pair"
            }
            Self::TlsPinMismatch(_) => {
                "re-pair the peer with op=pair after confirming the host fingerprint"
            }
            Self::Unauthorized(_) => "re-pair the peer because the token was revoked on the host",
            Self::Forbidden(_) => {
                "pair the peer with scope=drive to allow remote execution or control"
            }
            Self::KillSwitchActive(_) => {
                "disable the kill switch on the target computer before retrying"
            }
            Self::Timeout(_) | Self::Transport(_) => {
                "verify OmniGet remote host is running on the target LAN machine and retry"
            }
            Self::RemoteStructured { next_step, .. } if !next_step.is_empty() => next_step.as_str(),
            _ => "check the arguments and retry",
        }
    }

    pub fn wire(&self) -> String {
        self.to_string()
    }

    pub fn to_error_json(&self) -> Value {
        json!({
            "error": {
                "code": self.code(),
                "message": self.to_string(),
                "retryable": self.retryable(),
                "next_step": self.next_step(),
            }
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerRecord {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub pin: String,
    pub token: String,
    pub scope: String,
    #[serde(default)]
    pub hostname: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    #[serde(default)]
    pub arch: Option<String>,
    pub paired_at: String,
    #[serde(default)]
    pub last_seen_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub pin: String,
    pub scope: String,
    pub hostname: Option<String>,
    pub os: Option<String>,
    pub arch: Option<String>,
    pub paired_at: String,
    pub last_seen_ms: Option<i64>,
}

impl From<&PeerRecord> for PeerView {
    fn from(r: &PeerRecord) -> Self {
        Self {
            id: r.id.clone(),
            name: r.name.clone(),
            base_url: r.base_url.clone(),
            pin: r.pin.clone(),
            scope: r.scope.clone(),
            hostname: r.hostname.clone(),
            os: r.os.clone(),
            arch: r.arch.clone(),
            paired_at: r.paired_at.clone(),
            last_seen_ms: r.last_seen_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPeer {
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub ip: String,
    pub port: u16,
    pub base_url: String,
    pub pin: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostAnnounce {
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub port: u16,
    pub pin: String,
    pub version: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecRequest {
    pub op: String,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Option<HashMap<String, String>>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub offset: Option<usize>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub create_parents: Option<bool>,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub args: Option<Value>,
}

impl ExecRequest {
    pub fn is_write(&self) -> bool {
        matches!(
            self.op.as_str(),
            "shell" | "write" | "clipboard_set" | "mcp_call"
        )
    }
}
