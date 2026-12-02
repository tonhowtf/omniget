use std::sync::atomic::{AtomicBool, Ordering};

use omniget_core::core::app_launch::ERR_APP_NOT_RUNNING;
use serde_json::{json, Value};

use crate::commands::launch::AppNotRunning;

pub const EXIT_OK: i32 = 0;
pub const EXIT_ERROR: i32 = 1;
pub const EXIT_USAGE: i32 = 2;
pub const EXIT_APP_NOT_RUNNING: i32 = 69;
pub const EXIT_TIMEOUT: i32 = 124;

static JSON_MODE: AtomicBool = AtomicBool::new(false);

pub fn set_json_mode(enabled: bool) {
    JSON_MODE.store(enabled, Ordering::SeqCst);
}

pub fn is_json_mode() -> bool {
    JSON_MODE.load(Ordering::SeqCst)
}

pub fn print_json<T: serde::Serialize>(value: &T) {
    match serde_json::to_string_pretty(value) {
        Ok(json) => println!("{}", json),
        Err(e) => eprintln!("JSON serialization error: {}", e),
    }
}

#[derive(Debug)]
pub enum CliError {
    SilentExit {
        code: i32,
    },
    Coded {
        code: &'static str,
        exit_code: i32,
        message: String,
        hint: Option<String>,
        launch: Option<String>,
    },
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::SilentExit { code } => write!(f, "exit {code}"),
            CliError::Coded { code, message, .. } => write!(f, "{code}: {message}"),
        }
    }
}

impl std::error::Error for CliError {}

pub fn error_envelope(
    code: &str,
    message: &str,
    hint: Option<&str>,
    launch: Option<&str>,
) -> Value {
    let mut err = serde_json::Map::new();
    err.insert("code".into(), json!(code));
    err.insert("message".into(), json!(message));
    if let Some(h) = hint {
        err.insert("hint".into(), json!(h));
    }
    if let Some(l) = launch {
        err.insert("launch".into(), json!(l));
    }
    json!({ "ok": false, "error": Value::Object(err) })
}

pub fn format_error(err: &anyhow::Error, json_mode: bool) -> (Option<String>, i32) {
    if let Some(cli) = err.downcast_ref::<CliError>() {
        return match cli {
            CliError::SilentExit { code } => (None, *code),
            CliError::Coded {
                code,
                exit_code,
                message,
                hint,
                launch,
            } => {
                if json_mode {
                    let env = error_envelope(code, message, hint.as_deref(), launch.as_deref());
                    (Some(env.to_string()), *exit_code)
                } else {
                    let mut text = format!("Error: {message}");
                    if let Some(h) = hint {
                        text.push_str(&format!("\nHint: {h}"));
                    }
                    (Some(text), *exit_code)
                }
            }
        };
    }

    if let Some(down) = err.downcast_ref::<AppNotRunning>() {
        if json_mode {
            let env = error_envelope(
                ERR_APP_NOT_RUNNING,
                &down.message,
                Some("Start the OmniGet desktop app or run the launch command"),
                down.launch.as_deref(),
            );
            return (Some(env.to_string()), EXIT_APP_NOT_RUNNING);
        }
        return (Some(format!("Error: {down}")), EXIT_APP_NOT_RUNNING);
    }

    if json_mode {
        let env = error_envelope("ERR_RUNTIME", &format!("{err:#}"), None, None);
        return (Some(env.to_string()), EXIT_ERROR);
    }
    (Some(format!("Error: {err:#}")), EXIT_ERROR)
}

pub fn emit_error(err: &anyhow::Error, json_mode: bool) -> i32 {
    let (rendered, code) = format_error(err, json_mode);
    if let Some(line) = rendered {
        eprintln!("{line}");
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_not_running_maps_to_exit_69_and_json_envelope() {
        let err: anyhow::Error = AppNotRunning {
            message: "not running".into(),
            launch: Some("omniget --background".into()),
        }
        .into();
        let (rendered, code) = format_error(&err, true);
        assert_eq!(code, EXIT_APP_NOT_RUNNING);
        let v: Value = serde_json::from_str(&rendered.unwrap()).unwrap();
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], ERR_APP_NOT_RUNNING);
        assert_eq!(v["error"]["message"], "not running");
        assert_eq!(v["error"]["launch"], "omniget --background");
    }

    #[test]
    fn silent_exit_produces_no_extra_stderr_line() {
        let err: anyhow::Error = CliError::SilentExit { code: EXIT_TIMEOUT }.into();
        let (rendered, code) = format_error(&err, true);
        assert_eq!(code, EXIT_TIMEOUT);
        assert!(rendered.is_none());
    }

    #[test]
    fn generic_anyhow_error_maps_to_exit_1_json_envelope() {
        let err = anyhow::anyhow!("boom \"quoted\"");
        let (rendered, code) = format_error(&err, true);
        assert_eq!(code, EXIT_ERROR);
        let v: Value = serde_json::from_str(&rendered.unwrap()).unwrap();
        assert_eq!(v["ok"], false);
        assert_eq!(v["error"]["code"], "ERR_RUNTIME");
        assert_eq!(v["error"]["message"], "boom \"quoted\"");
    }
}
