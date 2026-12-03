use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, thiserror::Error)]
pub enum DesktopError {
    #[error("DESKTOP_UNSUPPORTED_PLATFORM: {0}")]
    UnsupportedPlatform(String),
    #[error("DESKTOP_PERMISSION_DENIED: {0}")]
    PermissionDenied(String),
    #[error("DESKTOP_APP_NOT_FOUND: {0}")]
    AppNotFound(String),
    #[error("DESKTOP_WINDOW_NOT_FOUND: {0}")]
    WindowNotFound(String),
    #[error("STALE_REF: {0}")]
    StaleRef(String),
    #[error("DESKTOP_ELEMENT_NOT_FOUND: {0}")]
    ElementNotFound(String),
    #[error("DESKTOP_ACTION_UNSUPPORTED: {0}")]
    ActionUnsupported(String),
    #[error("DESKTOP_ACTION_FAILED: {0}")]
    ActionFailed(String),
    #[error("DESKTOP_CAPTURE_FAILED: {0}")]
    CaptureFailed(String),
    #[error("DESKTOP_INVALID_INPUT: {0}")]
    InvalidInput(String),
    #[error("DESKTOP_TIMEOUT: {0}")]
    Timeout(String),
}

impl DesktopError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnsupportedPlatform(_) => "DESKTOP_UNSUPPORTED_PLATFORM",
            Self::PermissionDenied(_) => "DESKTOP_PERMISSION_DENIED",
            Self::AppNotFound(_) => "DESKTOP_APP_NOT_FOUND",
            Self::WindowNotFound(_) => "DESKTOP_WINDOW_NOT_FOUND",
            Self::StaleRef(_) => "STALE_REF",
            Self::ElementNotFound(_) => "DESKTOP_ELEMENT_NOT_FOUND",
            Self::ActionUnsupported(_) => "DESKTOP_ACTION_UNSUPPORTED",
            Self::ActionFailed(_) => "DESKTOP_ACTION_FAILED",
            Self::CaptureFailed(_) => "DESKTOP_CAPTURE_FAILED",
            Self::InvalidInput(_) => "DESKTOP_INVALID_INPUT",
            Self::Timeout(_) => "DESKTOP_TIMEOUT",
        }
    }

    pub fn retryable(&self) -> bool {
        matches!(self, Self::StaleRef(_) | Self::Timeout(_))
    }

    pub fn next_step(&self) -> &'static str {
        match self {
            Self::PermissionDenied(_) => "grant Accessibility and Screen Recording permissions to OmniGet on the target computer",
            Self::StaleRef(_) | Self::ElementNotFound(_) => "call peer_desktop with op=snapshot to get fresh element refs and retry",
            Self::AppNotFound(_) => "call peer_desktop with op=apps to inspect running applications",
            Self::WindowNotFound(_) => "call peer_desktop with op=windows to inspect open windows",
            Self::ActionUnsupported(_) => "retry with mode=auto or mode=input, or take a window screenshot",
            Self::Timeout(_) => "retry with a narrower app filter or lower maxDepth",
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

fn ser_coord<S: serde::Serializer>(val: &f64, s: S) -> Result<S::Ok, S::Error> {
    if !val.is_finite() {
        return s.serialize_i64(0);
    }
    let rounded = (val * 10.0).round() / 10.0;
    if (rounded - rounded.trunc()).abs() < 1e-6 && rounded.abs() < (i64::MAX as f64) {
        s.serialize_i64(rounded as i64)
    } else {
        s.serialize_f64(rounded)
    }
}

fn is_true(v: &bool) -> bool {
    *v
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Rect {
    #[serde(serialize_with = "ser_coord")]
    pub x: f64,
    #[serde(serialize_with = "ser_coord")]
    pub y: f64,
    #[serde(serialize_with = "ser_coord")]
    pub w: f64,
    #[serde(serialize_with = "ser_coord")]
    pub h: f64,
}

impl Rect {
    pub fn center(&self) -> (f64, f64) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionsStatus {
    pub os: String,
    pub accessibility: bool,
    pub screen_recording: bool,
    pub guide: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub pid: u32,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    pub frontmost: bool,
    pub windows: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    pub id: u64,
    pub pid: u32,
    pub app: String,
    pub title: String,
    pub bounds: Rect,
    pub on_screen: bool,
    pub focused: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ElementNode {
    #[serde(rename = "ref")]
    pub ref_id: String,
    pub role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub focused: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Rect>,
    pub depth: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotRequest {
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub window_id: Option<u64>,
    #[serde(default = "default_true")]
    pub interactive_only: bool,
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default = "default_depth")]
    pub max_depth: u8,
    #[serde(default = "default_nodes")]
    pub max_nodes: usize,
}

fn default_true() -> bool {
    true
}

fn default_depth() -> u8 {
    8
}

fn default_nodes() -> usize {
    120
}

impl Default for SnapshotRequest {
    fn default() -> Self {
        Self {
            app: None,
            pid: None,
            window_id: None,
            interactive_only: true,
            query: None,
            max_depth: 8,
            max_nodes: 120,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnapshotResponse {
    pub snapshot_id: String,
    pub app: String,
    pub pid: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Rect>,
    pub elements: Vec<ElementNode>,
    pub total_scanned: usize,
    pub truncated: bool,
    pub elapsed_ms: u64,
    pub untrusted: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum DesktopAction {
    Click,
    DoubleClick,
    RightClick,
    Type,
    SetValue,
    Press,
    Scroll,
    Focus,
    Raise,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActionMode {
    Background,
    #[default]
    Auto,
    Input,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActRequest {
    pub action: DesktopAction,
    #[serde(rename = "ref", default)]
    pub target_ref: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default)]
    pub window_id: Option<u64>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub modifiers: Vec<String>,
    #[serde(default)]
    pub delta_x: Option<f64>,
    #[serde(default)]
    pub delta_y: Option<f64>,
    #[serde(default)]
    pub mode: ActionMode,
    #[serde(default = "default_settle")]
    pub settle_ms: u64,
}

fn default_settle() -> u64 {
    80
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActResult {
    pub ok: bool,
    pub delivery: String,
    #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
    pub ref_id: Option<String>,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActBatchRequest {
    pub steps: Vec<ActRequest>,
    #[serde(default = "default_true")]
    pub stop_on_error: bool,
    #[serde(default)]
    pub snapshot_after: Option<SnapshotRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActBatchStepResult {
    pub index: usize,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<ActResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActBatchResult {
    pub ok: bool,
    pub executed: usize,
    pub total: usize,
    pub results: Vec<ActBatchStepResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<SnapshotResponse>,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    Webp,
    #[default]
    Jpeg,
    Png,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotRequest {
    #[serde(default)]
    pub window_id: Option<u64>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub pid: Option<u32>,
    #[serde(default = "default_max_side")]
    pub max_side: u32,
    #[serde(default)]
    pub format: ImageFormat,
    #[serde(default = "default_quality")]
    pub quality: u8,
    #[serde(default)]
    pub inline_base64: bool,
}

fn default_max_side() -> u32 {
    1280
}

fn default_quality() -> u8 {
    80
}

impl Default for ScreenshotRequest {
    fn default() -> Self {
        Self {
            window_id: None,
            app: None,
            pid: None,
            max_side: 1280,
            format: ImageFormat::Jpeg,
            quality: 80,
            inline_base64: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotResult {
    pub capture_id: String,
    pub hash: String,
    pub changed: bool,
    pub width: u32,
    pub height: u32,
    pub original_width: u32,
    pub original_height: u32,
    pub format: String,
    pub bytes: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base64: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window_id: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Rect>,
    pub elapsed_ms: u64,
    pub untrusted: bool,
}
