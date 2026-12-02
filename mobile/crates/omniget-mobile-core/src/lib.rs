//! OmniGet 核心库。桌面端（Tauri）、命令行和 MCP Server 共用。
//!
//! 外部工具（yt-dlp、ffmpeg、aria2、faster-whisper）一律通过子进程调用，
//! 本库不链接它们的代码。

pub mod agent;
pub mod categorize;
// 只有桌面端用（desktop feature），手机端不编进去，见 Cargo.toml
#[cfg(feature = "desktop")]
pub mod api;
pub mod clipboard;
pub mod config;
pub mod detect;
pub mod douyin;
pub mod engine;
pub mod errors;
pub mod ffmpeg;
pub mod i18n;
pub mod library;
pub mod llm;
pub mod login;
// 只有桌面端用（desktop feature），手机端不编进去，见 Cargo.toml
#[cfg(feature = "desktop")]
pub mod mcp;
pub mod model;
// 只有桌面端用（desktop feature），手机端不编进去，见 Cargo.toml
#[cfg(feature = "desktop")]
pub mod native_host;
pub mod net;
pub mod presets;
pub mod probe;
pub mod queue;
pub mod recordings;
pub mod sample;
pub mod share;
// 复刻整站的本机回放服务（axum），只有桌面端用
#[cfg(feature = "desktop")]
pub mod site;
pub mod sniff;
pub mod subtitle;
pub mod tasks;
pub mod tools;
pub mod updater;
pub mod util;
// 插件交来的存网页、复刻整站入库（经插件宿主和本机控制接口），只有桌面端用
#[cfg(feature = "desktop")]
pub mod web;
pub mod webpage;
pub mod whisper_setup;

pub use config::{Paths, Settings};
pub use model::*;
pub use queue::{Core, Options};
