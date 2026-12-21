use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::json;

use crate::commands::common;
use crate::output;

#[derive(Subcommand, Debug)]
pub enum DepsCommand {
    #[command(about = "Show installed status and versions of managed server tools")]
    Status,
    #[command(about = "Install a managed tool (yt-dlp, ffmpeg, gallery-dl, or all)")]
    Install {
        #[arg(
            default_value = "all",
            help = "Tool name: yt-dlp, ffmpeg, gallery-dl, or all"
        )]
        tool: String,
    },
    #[command(about = "Update a managed tool (yt-dlp, ffmpeg, or all)")]
    Update {
        #[arg(default_value = "all", help = "Tool name: yt-dlp, ffmpeg, or all")]
        tool: String,
    },
}

pub async fn execute(cmd: DepsCommand, proxy: Option<String>) -> Result<()> {
    common::init_cli_runtime(proxy.as_deref())?;
    match cmd {
        DepsCommand::Status => crate::commands::doctor::execute(None, None).await,
        DepsCommand::Install { tool } => {
            let targets = expand_targets(&tool)?;
            let mut results = Vec::new();
            for target in targets {
                let res = match target {
                    "yt-dlp" => omniget_core::core::ytdlp::ensure_ytdlp()
                        .await
                        .map(|p| p.display().to_string()),
                    "ffmpeg" => omniget_core::core::dependencies::ensure_ffmpeg_bundle()
                        .await
                        .map(|p| p.display().to_string()),
                    "gallery-dl" => omniget_core::core::dependencies::ensure_gallerydl()
                        .await
                        .map(|p| p.display().to_string())
                        .ok_or_else(|| anyhow::anyhow!("gallery-dl installation failed")),
                    _ => unreachable!(),
                };
                match res {
                    Ok(path) => {
                        if !output::is_json_mode() {
                            println!("✓ {target} ready at {path}");
                        }
                        results.push(json!({ "tool": target, "ok": true, "path": path }));
                    }
                    Err(e) => {
                        if !output::is_json_mode() {
                            eprintln!("✗ {target}: {e}");
                        }
                        results
                            .push(json!({ "tool": target, "ok": false, "error": e.to_string() }));
                    }
                }
            }
            let had_failure = results.iter().any(|r| r["ok"] == false);
            if output::is_json_mode() {
                println!("{}", serde_json::to_string_pretty(&results)?);
                if had_failure {
                    return Err(output::CliError::SilentExit {
                        code: output::EXIT_ERROR,
                    }
                    .into());
                }
            } else if had_failure {
                bail!("one or more tools failed to install");
            }
            Ok(())
        }
        DepsCommand::Update { tool } => {
            let targets = expand_update_targets(&tool)?;
            let mut results = Vec::new();
            for target in targets {
                let res = match target {
                    "yt-dlp" => omniget_core::core::ytdlp::update_ytdlp()
                        .await
                        .map(|p| p.display().to_string()),
                    "ffmpeg" => omniget_core::core::dependencies::update_ffmpeg()
                        .await
                        .map(|p| p.display().to_string()),
                    _ => unreachable!(),
                };
                match res {
                    Ok(path) => {
                        if !output::is_json_mode() {
                            println!("✓ {target} updated at {path}");
                        }
                        results.push(json!({ "tool": target, "ok": true, "path": path }));
                    }
                    Err(e) => {
                        if !output::is_json_mode() {
                            eprintln!("✗ {target}: {e}");
                        }
                        results
                            .push(json!({ "tool": target, "ok": false, "error": e.to_string() }));
                    }
                }
            }
            let had_failure = results.iter().any(|r| r["ok"] == false);
            if output::is_json_mode() {
                println!("{}", serde_json::to_string_pretty(&results)?);
                if had_failure {
                    return Err(output::CliError::SilentExit {
                        code: output::EXIT_ERROR,
                    }
                    .into());
                }
            } else if had_failure {
                bail!("one or more tools failed to update");
            }
            Ok(())
        }
    }
}

fn expand_targets(tool: &str) -> Result<Vec<&'static str>> {
    match tool.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(vec!["yt-dlp", "ffmpeg", "gallery-dl"]),
        "yt-dlp" | "ytdlp" => Ok(vec!["yt-dlp"]),
        "ffmpeg" => Ok(vec!["ffmpeg"]),
        "gallery-dl" | "gallerydl" => Ok(vec!["gallery-dl"]),
        other => bail!("unknown tool '{other}' (expected: yt-dlp, ffmpeg, gallery-dl, all)"),
    }
}

fn expand_update_targets(tool: &str) -> Result<Vec<&'static str>> {
    match tool.trim().to_ascii_lowercase().as_str() {
        "all" => Ok(vec!["yt-dlp", "ffmpeg"]),
        "yt-dlp" | "ytdlp" => Ok(vec!["yt-dlp"]),
        "ffmpeg" => Ok(vec!["ffmpeg"]),
        other => bail!("unknown updatable tool '{other}' (expected: yt-dlp, ffmpeg, all)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_tool_aliases() {
        assert_eq!(
            expand_targets("all").unwrap(),
            vec!["yt-dlp", "ffmpeg", "gallery-dl"]
        );
        assert_eq!(expand_targets("ytdlp").unwrap(), vec!["yt-dlp"]);
        assert!(expand_targets("unknown").is_err());
    }
}
