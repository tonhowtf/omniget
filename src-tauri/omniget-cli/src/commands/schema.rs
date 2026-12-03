use clap::{Arg, Command};
use serde_json::{json, Value};

use crate::output::{self, CliError};

fn arg_schema(arg: &Arg) -> Value {
    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(arg.get_id().as_str()));
    if let Some(long) = arg.get_long() {
        obj.insert("long".into(), json!(format!("--{long}")));
    }
    if let Some(short) = arg.get_short() {
        obj.insert("short".into(), json!(format!("-{short}")));
    }
    if arg.is_positional() {
        obj.insert("positional".into(), json!(true));
    }
    if arg.is_required_set() {
        obj.insert("required".into(), json!(true));
    }
    if arg.is_global_set() {
        obj.insert("global".into(), json!(true));
    }
    let defaults: Vec<String> = arg
        .get_default_values()
        .iter()
        .map(|v| v.to_string_lossy().into_owned())
        .collect();
    if !defaults.is_empty() {
        obj.insert(
            "default".into(),
            if defaults.len() == 1 {
                json!(defaults[0])
            } else {
                json!(defaults)
            },
        );
    }
    let possible: Vec<String> = arg
        .get_possible_values()
        .into_iter()
        .filter(|v| !v.is_hide_set())
        .map(|v| v.get_name().to_string())
        .collect();
    if !possible.is_empty() {
        obj.insert("possibleValues".into(), json!(possible));
    }
    if let Some(help) = arg.get_help() {
        obj.insert("help".into(), json!(help.to_string()));
    }
    Value::Object(obj)
}

fn command_schema(cmd: &Command) -> Value {
    let args: Vec<Value> = cmd
        .get_arguments()
        .filter(|a| !a.is_hide_set() && a.get_id() != "help" && a.get_id() != "version")
        .filter(|a| !a.is_global_set())
        .map(arg_schema)
        .collect();
    let subcommands: Vec<Value> = cmd
        .get_subcommands()
        .filter(|s| !s.is_hide_set() && s.get_name() != "help")
        .map(command_schema)
        .collect();
    let mut obj = serde_json::Map::new();
    obj.insert("name".into(), json!(cmd.get_name()));
    if let Some(about) = cmd.get_about() {
        obj.insert("about".into(), json!(about.to_string()));
    }
    obj.insert("args".into(), json!(args));
    if !subcommands.is_empty() {
        obj.insert("subcommands".into(), json!(subcommands));
    }
    Value::Object(obj)
}

pub fn build_schema(root: &Command, path: &[String]) -> anyhow::Result<Value> {
    if path.is_empty() {
        let global_args: Vec<Value> = root
            .get_arguments()
            .filter(|a| a.is_global_set() && !a.is_hide_set())
            .map(arg_schema)
            .collect();
        let commands: Vec<Value> = root
            .get_subcommands()
            .filter(|s| !s.is_hide_set() && s.get_name() != "help")
            .map(command_schema)
            .collect();
        return Ok(json!({
            "name": root.get_name(),
            "version": root.get_version().unwrap_or(env!("CARGO_PKG_VERSION")),
            "exitCodes": {
                "0": "ok",
                "1": "runtime_error",
                "2": "usage_error",
                "69": "app_not_running",
                "124": "timeout",
            },
            "globalArgs": global_args,
            "commands": commands,
        }));
    }

    let mut current = root;
    for part in path {
        let Some(next) = current
            .get_subcommands()
            .find(|s| s.get_name() == part.as_str() || s.get_all_aliases().any(|a| a == part))
        else {
            return Err(CliError::Coded {
                code: "ERR_USAGE",
                exit_code: output::EXIT_USAGE,
                message: format!("unknown subcommand `{}`", path.join(" ")),
                hint: Some("Run `omniget schema` to inspect all available commands".into()),
                launch: None,
            }
            .into());
        };
        current = next;
    }
    Ok(command_schema(current))
}

pub fn execute(root: &Command, path: Vec<String>) -> anyhow::Result<()> {
    let schema = build_schema(root, &path)?;
    println!("{}", serde_json::to_string_pretty(&schema)?);
    Ok(())
}
