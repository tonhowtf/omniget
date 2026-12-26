use serde::{Serialize, Serializer};

#[derive(Debug, thiserror::Error)]
pub enum LinkError {
    #[error("LINK_UNREACHABLE: {0}")]
    Unreachable(String),
    #[error("LINK_REFUSED: {0}")]
    Refused(String),
    #[error(
        "LINK_WRONG_DEVICE: the computer at this address is not the one you connected to before"
    )]
    WrongDevice,
    #[error("LINK_NOT_ALLOWED: {0}")]
    NotAllowed(String),
    #[error("LINK_NOT_PRIVATE: {0} is not on a private network")]
    NotPrivate(String),
    #[error("LINK_VERSION: the other computer runs a version that cannot talk to this one")]
    Version,
    #[error("LINK_PROTOCOL: {0}")]
    Protocol(String),
    #[error("LINK_CLOSED: the other computer closed the connection")]
    Closed,
    #[error("LINK_NOT_FOUND: {0}")]
    NotFound(String),
    #[error("LINK_INVALID: {0}")]
    Invalid(String),
    #[error("LINK_CONFLICT: {0}")]
    Conflict(String),
    #[error("LINK_UNSUPPORTED: {0}")]
    Unsupported(String),
    #[error("LINK_TIMEOUT: {0}")]
    Timeout(String),
    #[error("LINK_IO: {0}")]
    Io(String),
}

impl LinkError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable(_) => "LINK_UNREACHABLE",
            Self::Refused(_) => "LINK_REFUSED",
            Self::WrongDevice => "LINK_WRONG_DEVICE",
            Self::NotAllowed(_) => "LINK_NOT_ALLOWED",
            Self::NotPrivate(_) => "LINK_NOT_PRIVATE",
            Self::Version => "LINK_VERSION",
            Self::Protocol(_) => "LINK_PROTOCOL",
            Self::Closed => "LINK_CLOSED",
            Self::NotFound(_) => "LINK_NOT_FOUND",
            Self::Invalid(_) => "LINK_INVALID",
            Self::Conflict(_) => "LINK_CONFLICT",
            Self::Unsupported(_) => "LINK_UNSUPPORTED",
            Self::Timeout(_) => "LINK_TIMEOUT",
            Self::Io(_) => "LINK_IO",
        }
    }

    pub fn told(text: String) -> Self {
        let Some((code, rest)) = text.split_once(": ") else {
            return Self::Refused(text);
        };
        let rest = rest.to_string();
        match code {
            "LINK_NOT_ALLOWED" => Self::NotAllowed(rest),
            "LINK_NOT_FOUND" => Self::NotFound(rest),
            "LINK_INVALID" => Self::Invalid(rest),
            "LINK_CONFLICT" => Self::Conflict(rest),
            "LINK_UNSUPPORTED" => Self::Unsupported(rest),
            "LINK_IO" => Self::Io(rest),
            _ => Self::Refused(text),
        }
    }

    pub fn key(&self) -> Option<String> {
        crate::says::key(self.text())
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Unreachable(m)
            | Self::Refused(m)
            | Self::NotAllowed(m)
            | Self::NotPrivate(m)
            | Self::Protocol(m)
            | Self::NotFound(m)
            | Self::Invalid(m)
            | Self::Conflict(m)
            | Self::Unsupported(m)
            | Self::Timeout(m)
            | Self::Io(m) => m,
            Self::WrongDevice | Self::Version | Self::Closed => "",
        }
    }
}

impl Serialize for LinkError {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl From<std::io::Error> for LinkError {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionAborted => Self::Closed,
            _ => Self::Io(e.to_string()),
        }
    }
}

impl From<serde_json::Error> for LinkError {
    fn from(e: serde_json::Error) -> Self {
        Self::Protocol(e.to_string())
    }
}

impl From<omniget_core::core::desktop::DesktopError> for LinkError {
    fn from(e: omniget_core::core::desktop::DesktopError) -> Self {
        use omniget_core::core::desktop::DesktopError as D;
        match e {
            D::UnsupportedPlatform(m) => Self::Unsupported(m),
            D::PermissionDenied(m) => Self::NotAllowed(m),
            other => Self::Io(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, LinkError>;
