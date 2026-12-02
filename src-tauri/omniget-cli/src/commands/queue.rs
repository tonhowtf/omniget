use std::time::{Duration, Instant};

use anyhow::{bail, Result};
use clap::Subcommand;
use serde_json::{json, Value};

#[derive(Subcommand)]
pub enum QueueCommand {
    #[command(about = "Probe a URL for size, filename, MIME type, and HTTP Range support")]
    Probe { url: String },
    #[command(
        about = "Add one URL or a --pattern (e.g. [001-050], {mp4,mkv}) to the running app queue"
    )]
    Add {
        url: String,
        #[arg(long, help = "Treat URL as a pattern template and expand it")]
        pattern: bool,
        #[arg(
            long,
            default_value = "500",
            help = "Maximum URLs when expanding a pattern"
        )]
        max_urls: usize,
        #[arg(long, help = "Open the app prefilled instead of auto-starting")]
        draft: bool,
    },
    #[command(about = "List items currently in the running app download queue")]
    List {
        #[arg(
            long,
            help = "Filter by status: queued, active, paused, seeding, complete, error"
        )]
        status: Option<String>,
    },
    #[command(about = "Show a single queue item by ID")]
    Get { id: u64 },
    #[command(about = "Pause an active download in the running app")]
    Pause { id: u64 },
    #[command(about = "Resume a paused download in the running app")]
    Resume { id: u64 },
    #[command(about = "Cancel a download in the running app")]
    Cancel { id: u64 },
    #[command(about = "Retry a failed download in the running app")]
    Retry { id: u64 },
    #[command(about = "Remove a download from the running app queue")]
    Remove {
        id: u64,
        #[arg(long, help = "Also delete the downloaded file from disk")]
        delete_file: bool,
    },
    #[command(about = "Wait until one or more download IDs finish (or timeout)")]
    Wait {
        ids: Vec<u64>,
        #[arg(long, default_value = "3600", help = "Timeout in seconds")]
        timeout: u64,
    },
}

fn status_name(item: &Value) -> &str {
    item["status"]["type"].as_str().unwrap_or("Unknown")
}

fn is_terminal(item: &Value) -> bool {
    matches!(status_name(item), "Complete" | "Error")
}

fn print_item_row(item: &Value) {
    let id = item["id"].as_u64().unwrap_or(0);
    let status = status_name(item);
    let pct = item["percent"]
        .as_f64()
        .map(|p| format!("{p:5.1}%"))
        .unwrap_or_else(|| "   -- ".to_string());
    let speed = item["speed_bytes_per_sec"].as_f64().unwrap_or(0.0);
    let speed_str = if speed > 1024.0 * 1024.0 {
        format!("{:.1} MB/s", speed / (1024.0 * 1024.0))
    } else if speed > 1024.0 {
        format!("{:.0} KB/s", speed / 1024.0)
    } else {
        "-".to_string()
    };
    let title = item["title"].as_str().unwrap_or("");
    println!("{id:<15} {status:<10} {pct}  {speed_str:<10} {title}");
}

pub async fn execute(cmd: QueueCommand, json_out: bool, proxy: Option<String>) -> Result<()> {
    match cmd {
        QueueCommand::Probe { url } => {
            crate::commands::common::init_cli_runtime(proxy.as_deref())?;
            let client =
                omniget_core::core::http_client::apply_global_proxy(reqwest::Client::builder())
                    .timeout(Duration::from_secs(15))
                    .build()?;
            let normalized = omniget_core::core::wrapped_links::unwrap_link(&url).unwrap_or(url);
            let probe = omniget_core::core::http_fetcher::probe_remote(
                &client,
                &normalized,
                None,
                Duration::from_secs(12),
            )
            .await?;
            let out = json!({
                "url": normalized,
                "contentLength": probe.content_length,
                "acceptRanges": probe.accept_ranges,
                "lastModified": probe.last_modified,
                "filename": probe.filename,
                "contentType": probe.content_type,
            });
            if json_out {
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!("URL:           {}", normalized);
                println!(
                    "Filename:      {}",
                    probe.filename.as_deref().unwrap_or("-")
                );
                println!(
                    "Size:          {}",
                    probe
                        .content_length
                        .map(|n| format!("{n} bytes"))
                        .unwrap_or_else(|| "unknown".into())
                );
                println!(
                    "Content-Type:  {}",
                    probe.content_type.as_deref().unwrap_or("-")
                );
                println!("Accept-Ranges: {}", probe.accept_ranges);
            }
            Ok(())
        }
        QueueCommand::Add {
            url,
            pattern,
            max_urls,
            draft,
        } => {
            let urls = if pattern || omniget_core::core::url_template::has_template_tokens(&url) {
                omniget_core::core::url_template::expand_url_template(&url, max_urls)?.urls
            } else {
                vec![url]
            };
            let bridge = super::launch::connect().await?;
            let mut results = Vec::with_capacity(urls.len());
            for u in urls {
                let resp = bridge
                    .post(
                        "/v1/enqueue",
                        json!({
                            "url": u,
                            "draft": draft,
                        }),
                    )
                    .await?;
                results.push(json!({ "url": u, "response": resp }));
            }
            if json_out {
                println!("{}", serde_json::to_string_pretty(&results)?);
            } else {
                println!("Queued {} URL(s) in OmniGet.", results.len());
            }
            Ok(())
        }
        QueueCommand::List { status } => {
            let bridge = super::launch::connect().await?;
            let data = bridge.get("/v1/queue").await?;
            let mut items = data.as_array().cloned().unwrap_or_default();
            if let Some(ref filter) = status {
                items.retain(|i| status_name(i).eq_ignore_ascii_case(filter));
            }
            if json_out {
                println!("{}", serde_json::to_string_pretty(&items)?);
            } else if items.is_empty() {
                println!("Queue is empty.");
            } else {
                for item in &items {
                    print_item_row(item);
                }
            }
            Ok(())
        }
        QueueCommand::Get { id } => {
            let bridge = super::launch::connect().await?;
            let data = bridge.get("/v1/queue").await?;
            let item = data
                .as_array()
                .and_then(|arr| arr.iter().find(|i| i["id"].as_u64() == Some(id)))
                .cloned();
            let Some(item) = item else {
                bail!("Download {id} not found");
            };
            if json_out {
                println!("{}", serde_json::to_string_pretty(&item)?);
            } else {
                print_item_row(&item);
            }
            Ok(())
        }
        QueueCommand::Pause { id } => queue_action_cmd(id, "pause", None, json_out).await,
        QueueCommand::Resume { id } => queue_action_cmd(id, "resume", None, json_out).await,
        QueueCommand::Cancel { id } => queue_action_cmd(id, "cancel", None, json_out).await,
        QueueCommand::Retry { id } => queue_action_cmd(id, "retry", None, json_out).await,
        QueueCommand::Remove { id, delete_file } => {
            queue_action_cmd(id, "remove", Some(delete_file), json_out).await
        }
        QueueCommand::Wait { ids, timeout } => {
            if ids.is_empty() {
                bail!("Provide at least one download ID to wait for");
            }
            let bridge = super::launch::connect().await?;
            let deadline = Instant::now() + Duration::from_secs(timeout);
            loop {
                let data = bridge.get("/v1/queue").await?;
                let items: Vec<Value> = ids
                    .iter()
                    .filter_map(|id| {
                        data.as_array()
                            .and_then(|arr| arr.iter().find(|i| i["id"].as_u64() == Some(*id)))
                            .cloned()
                    })
                    .collect();
                let all_done = !items.is_empty() && items.iter().all(is_terminal);
                if all_done || Instant::now() >= deadline {
                    if json_out {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json!({
                                "allTerminal": all_done,
                                "timedOut": !all_done,
                                "items": items,
                            }))?
                        );
                        if !all_done {
                            return Err(crate::output::CliError::SilentExit {
                                code: crate::output::EXIT_TIMEOUT,
                            }
                            .into());
                        }
                    } else {
                        for item in &items {
                            print_item_row(item);
                        }
                        if !all_done {
                            return Err(crate::output::CliError::Coded {
                                code: "ERR_TIMEOUT",
                                exit_code: crate::output::EXIT_TIMEOUT,
                                message: "Timed out waiting for downloads".into(),
                                hint: None,
                                launch: None,
                            }
                            .into());
                        }
                    }
                    return Ok(());
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
}

async fn queue_action_cmd(
    id: u64,
    action: &str,
    delete_file: Option<bool>,
    json_out: bool,
) -> Result<()> {
    let bridge = super::launch::connect().await?;
    let mut payload = json!({ "action": action });
    if let Some(df) = delete_file {
        payload["delete_file"] = json!(df);
    }
    let resp = bridge
        .post(&format!("/v1/queue/{id}/action"), payload)
        .await?;
    if json_out {
        println!("{}", serde_json::to_string_pretty(&resp)?);
    } else {
        println!("{}", resp["message"].as_str().unwrap_or("Done"));
    }
    Ok(())
}
