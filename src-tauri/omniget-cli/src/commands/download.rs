use anyhow::Result;
use indicatif::{ProgressBar, ProgressStyle};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::mpsc;

use omniget_core::core::registry::PlatformRegistry;
use omniget_core::models::progress::ProgressUpdate;

use crate::commands::common;
use crate::output::{self, CliError, EXIT_ERROR};
use crate::reporter;

const PROGRESS_STYLE: &str =
    "{spinner:.cyan} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos:>3}% {msg}";
const SPINNER_STYLE: &str = "{spinner:.cyan} {msg:.dim}";

pub(crate) fn format_progress_json(update: &ProgressUpdate) -> serde_json::Value {
    serde_json::json!({
        "type": "progress",
        "percent": update.percent,
        "downloaded_bytes": update.downloaded_bytes,
        "total_bytes": update.total_bytes,
        "speed_bps": update.speed_bps,
        "eta_seconds": update.eta_seconds,
    })
}

pub async fn execute(
    url: String,
    quality: Option<u32>,
    output_dir: Option<String>,
    audio_only: bool,
    subs: Option<String>,
    format: Option<String>,
    proxy: Option<String>,
) -> Result<()> {
    common::init_cli_runtime(proxy.as_deref())?;
    let registry = Arc::new(common::core_platform_registry());
    let ytdlp_path = reporter::find_yt_dlp().await.ok();
    execute_with_shared(
        url, quality, output_dir, audio_only, subs, format, registry, ytdlp_path,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn execute_with_shared(
    url: String,
    quality: Option<u32>,
    output_dir: Option<String>,
    audio_only: bool,
    subs: Option<String>,
    format: Option<String>,
    registry: Arc<PlatformRegistry>,
    ytdlp_path: Option<PathBuf>,
) -> Result<()> {
    let json_mode = output::is_json_mode();
    let pb = if json_mode {
        ProgressBar::hidden()
    } else {
        let pb = ProgressBar::new(100);
        pb.set_style(
            ProgressStyle::default_bar()
                .template(SPINNER_STYLE)
                .unwrap(),
        );
        pb.set_message("Resolving media info...");
        pb
    };

    let output_path = match output_dir {
        Some(dir) => PathBuf::from(dir),
        None => reporter::default_output_dir(),
    };
    tokio::fs::create_dir_all(&output_path).await.ok();

    let (platform, info) = common::resolve_media_info(&registry, &url).await?;

    if !json_mode {
        pb.set_message(format!(
            "Starting {} download: {}",
            platform.name(),
            info.title
        ));
    }

    let (tx, mut rx) = mpsc::channel::<ProgressUpdate>(100);

    let pb_clone = pb.clone();
    let progress_task = tokio::spawn(async move {
        while let Some(update) = rx.recv().await {
            if json_mode {
                println!("{}", format_progress_json(&update));
            } else if update.percent >= 0.0 {
                pb_clone.set_position(update.percent.clamp(0.0, 100.0).round() as u64);
                pb_clone.set_style(
                    ProgressStyle::default_bar()
                        .template(PROGRESS_STYLE)
                        .unwrap(),
                );
                if let (Some(downloaded), Some(total)) =
                    (update.downloaded_bytes, update.total_bytes)
                {
                    pb_clone.set_message(format!("{} / {} bytes", downloaded, total));
                }
            } else {
                let phase = match update.percent as i32 {
                    -2 => "Connecting...",
                    -1 => "Starting...",
                    _ => "Preparing...",
                };
                pb_clone.set_message(phase);
            }
        }
    });

    let opts = common::download_options(output_path, quality, audio_only, subs, format, ytdlp_path);
    let result = common::download(platform.as_ref(), &info, &opts, tx.clone()).await;

    drop(tx);
    let _ = progress_task.await;
    if !json_mode {
        pb.finish();
    }

    match result {
        Ok(dl_result) => {
            if json_mode {
                let json = serde_json::json!({
                    "type": "complete",
                    "success": true,
                    "platform": platform.name(),
                    "file_path": dl_result.file_path,
                    "size": dl_result.file_size_bytes,
                    "duration": dl_result.duration_seconds,
                });
                println!("{}", json);
            } else {
                println!("✓ Downloaded to: {}", dl_result.file_path.display());
            }
            Ok(())
        }
        Err(e) => {
            if json_mode {
                let json = serde_json::json!({
                    "type": "complete",
                    "success": false,
                    "platform": platform.name(),
                    "error": e.to_string(),
                });
                println!("{}", json);
                Err(CliError::SilentExit { code: EXIT_ERROR }.into())
            } else {
                eprintln!("✗ Failed: {}", e);
                Err(CliError::SilentExit { code: EXIT_ERROR }.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_json_serializes_none_as_null_and_some_as_numbers() {
        let update = ProgressUpdate {
            percent: 42.5,
            downloaded_bytes: Some(1024),
            total_bytes: None,
            speed_bps: Some(512.0),
            eta_seconds: None,
            ..Default::default()
        };
        let line = format_progress_json(&update).to_string();
        let parsed: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(parsed["type"], "progress");
        assert_eq!(parsed["percent"], 42.5);
        assert_eq!(parsed["downloaded_bytes"], 1024);
        assert!(parsed["total_bytes"].is_null());
        assert_eq!(parsed["speed_bps"], 512.0);
        assert!(parsed["eta_seconds"].is_null());
    }
}
