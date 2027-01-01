pub mod approvals;
pub mod apps;
pub mod caps;
pub mod clean;
pub mod disk;
pub mod elevate;
pub mod fsops;
pub mod game;
pub mod hosts;
pub mod maintenance;
pub mod monitor;
pub mod packages;
pub mod parse;
pub mod perf;
pub mod plan;
pub mod power;
pub mod privacy;
pub mod protect;
pub mod quarantine;
pub mod receipt;
pub mod security;
pub mod startup;
pub mod store;
pub mod tools;
pub mod tweaks;
pub mod ui;
#[cfg(windows)]
pub mod windows_query;
#[cfg(not(windows))]
pub mod windows_query {
    const ELSEWHERE: &str = "only Windows can answer this";

    pub fn scheduled_tasks() -> Result<Vec<(String, String, bool)>, String> {
        Err(ELSEWHERE.into())
    }

    pub fn store_app_names() -> Result<Vec<String>, String> {
        Err(ELSEWHERE.into())
    }

    pub fn optional_feature(_: &str) -> Result<Option<i64>, String> {
        Err(ELSEWHERE.into())
    }

    pub fn graphics_and_model() -> Result<(Vec<(String, String)>, String), String> {
        Err(ELSEWHERE.into())
    }
}

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};

pub use omniget_core::core::os::{current_os, Os};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Read,
    Reversible,
    Destructive,
    Extreme,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Destination {
    Unlink,
    Quarantine,
    Trash,
}

#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub task: String,
    pub stage: String,
    pub done: u64,
    pub total: u64,
    pub message: String,
}

type Sink = Arc<dyn Fn(Progress) + Send + Sync>;

static SINK: RwLock<Option<Sink>> = RwLock::new(None);

pub fn set_progress_sink(sink: Sink) {
    if let Ok(mut s) = SINK.write() {
        *s = Some(sink);
    }
}

pub fn progress(task: &str, stage: &str, done: u64, total: u64, message: impl Into<String>) {
    let sink = SINK.read().ok().and_then(|s| s.clone());
    if let Some(sink) = sink {
        sink(Progress {
            task: task.to_string(),
            stage: stage.to_string(),
            done,
            total,
            message: message.into(),
        });
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoreSettings {
    pub enabled: bool,
    pub quarantine_days: u32,
    pub protected_paths_extra: Vec<String>,
    pub perf_tool_path: String,
}

impl Default for CoreSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            quarantine_days: 7,
            protected_paths_extra: Vec::new(),
            perf_tool_path: String::new(),
        }
    }
}

static SETTINGS: RwLock<Option<CoreSettings>> = RwLock::new(None);

pub fn set_settings(s: CoreSettings) {
    omniget_core::core::llm::tool_table::set_feature_enabled("washmybelly", s.enabled);
    if let Ok(mut cur) = SETTINGS.write() {
        *cur = Some(s);
    }
}

pub fn settings() -> CoreSettings {
    SETTINGS
        .read()
        .ok()
        .and_then(|s| s.clone())
        .unwrap_or_default()
}

pub fn data_dir() -> Result<PathBuf, String> {
    let base = omniget_core::core::paths::app_data_dir().ok_or("no app data dir")?;
    let dir = base.join("washmybelly");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// for it (privacy.sexy is AGPL-3.0 and the MCP can serve its output).
pub const SOURCE_URL: &str = "https://github.com/tonhowtf/omniget";
pub const PRIVACY_SEXY_SOURCE_URL: &str = "https://github.com/undergroundwires/privacy.sexy";
