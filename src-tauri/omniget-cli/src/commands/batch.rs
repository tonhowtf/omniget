use anyhow::{bail, Context, Result};
use std::sync::Arc;
use tokio::sync::Semaphore;

use crate::commands::common;
use crate::output::{self, CliError, EXIT_ERROR};
use crate::reporter;

pub async fn execute(
    file: Option<String>,
    pattern: Option<String>,
    max_concurrent: usize,
    output_dir: Option<String>,
    proxy: Option<String>,
) -> Result<()> {
    let mut urls: Vec<String> = Vec::new();
    if let Some(ref pat) = pattern {
        let expanded = omniget_core::core::url_template::expand_url_template(
            pat,
            omniget_core::core::url_template::DEFAULT_MAX_EXPANDED_URLS,
        )?;
        urls.extend(expanded.urls);
    }
    if let Some(ref file) = file {
        let content = tokio::fs::read_to_string(file)
            .await
            .with_context(|| format!("Failed to read {}", file))?;
        for line in content
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.starts_with('#'))
        {
            if omniget_core::core::url_template::has_template_tokens(line) {
                let expanded = omniget_core::core::url_template::expand_url_template(
                    line,
                    omniget_core::core::url_template::DEFAULT_MAX_EXPANDED_URLS,
                )?;
                urls.extend(expanded.urls);
            } else {
                urls.push(line.to_string());
            }
        }
    }

    let json_mode = output::is_json_mode();
    if urls.is_empty() {
        if json_mode {
            println!(
                "{}",
                serde_json::json!({ "total": 0, "success": 0, "failed": 0 })
            );
        } else {
            println!("No URLs found");
        }
        return Ok(());
    }

    let total = urls.len();
    if !json_mode {
        println!(
            "Batch downloading {} URLs (max concurrent: {})",
            total, max_concurrent
        );
    }

    common::init_cli_runtime(proxy.as_deref())?;
    let registry = Arc::new(common::core_platform_registry());
    let ytdlp_path = reporter::find_yt_dlp().await.ok();

    let semaphore = Arc::new(Semaphore::new(max_concurrent.max(1)));
    let mut handles = Vec::with_capacity(total);

    for url in urls {
        let permit = semaphore.clone().acquire_owned().await?;
        let dir = output_dir.clone();
        let reg = Arc::clone(&registry);
        let ytdlp = ytdlp_path.clone();

        handles.push(tokio::spawn(async move {
            let _permit = permit;
            crate::commands::download::execute_with_shared(
                url, None, dir, false, None, None, reg, ytdlp,
            )
            .await
        }));
    }

    let mut success = 0usize;
    let mut failed = 0usize;

    for handle in handles {
        match handle.await {
            Ok(Ok(())) => success += 1,
            Ok(Err(e)) => {
                if !json_mode && e.downcast_ref::<CliError>().is_none() {
                    eprintln!("Error: {}", e);
                }
                failed += 1;
            }
            Err(e) => {
                if !json_mode {
                    eprintln!("Task panicked: {}", e);
                }
                failed += 1;
            }
        }
    }

    if json_mode {
        println!(
            "{}",
            serde_json::json!({ "total": total, "success": success, "failed": failed })
        );
        if failed > 0 {
            return Err(CliError::SilentExit { code: EXIT_ERROR }.into());
        }
    } else {
        println!("Done: {} ok, {} failed", success, failed);
        if failed > 0 {
            bail!("{failed} of {total} downloads failed");
        }
    }

    Ok(())
}
