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
        #[arg(
            long,
            help = "Open one link in the app for review instead of auto-starting"
        )]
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
    matches!(status_name(item), "Complete" | "Error" | "Seeding")
}

fn all_requested_terminal(ids: &[u64], items: &[Value]) -> bool {
    !ids.is_empty() && ids.len() == items.len() && items.iter().all(is_terminal)
}

fn validate_draft(draft: bool, count: usize) -> Result<()> {
    if draft && count > 1 {
        return Err(crate::output::CliError::Coded {
            code: "ERR_USAGE",
            exit_code: crate::output::EXIT_USAGE,
            message: "--draft accepts one link at a time. Review each link separately.".into(),
            hint: None,
            launch: None,
        }
        .into());
    }
    Ok(())
}

fn partial_receipts(completed: &[Value]) -> Vec<Value> {
    completed
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let response = &item["response"];
            let action = response["action"]
                .as_str()
                .filter(|s| matches!(*s, "queued" | "already-queued" | "prefill"));
            json!({
                "index": index + 1,
                "response": {
                    "ok": true,
                    "action": action,
                    "downloadId": response["downloadId"].as_u64()
                }
            })
        })
        .collect()
}

fn add_message(receipt: &Value) -> String {
    match (receipt["action"].as_str(), receipt["downloadId"].as_u64()) {
        (Some("queued"), Some(id)) => format!("Queued download {id}."),
        (Some("already-queued"), Some(id)) => format!("Already in the queue as download {id}."),
        (Some("prefill"), _) => {
            "Review the link and destination in OmniGet before starting.".into()
        }
        _ => "Sent the link to OmniGet. Check the app or run queue list for its status.".into(),
    }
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
                omniget_core::core::url_template::expand_url_template(&url, max_urls)
                    .map_err(|error| match error {
                        omniget_core::core::url_template::TemplateError::InvalidRange(_) => {
                            anyhow::anyhow!("Invalid range in URL pattern")
                        }
                        other => other.into(),
                    })?
                    .urls
            } else {
                vec![url]
            };
            let count = urls.len();
            validate_draft(draft, count)?;
            let bridge = super::launch::connect().await?;
            let mut results = Vec::with_capacity(count);
            let mut pending_draft = false;
            for (index, u) in urls.into_iter().enumerate() {
                let outcome = if pending_draft {
                    Err((
                        "ERR_QUEUE_PREFILL",
                        "Review the previous link in OmniGet before adding more links.",
                    ))
                } else {
                    bridge.enqueue(&u, draft).await
                };
                let resp = outcome.map_err(|(code, message)| {
                    if json_out && !results.is_empty() {
                        crate::output::print_json(&partial_receipts(&results));
                    }
                    crate::output::CliError::Coded {
                        code,
                        exit_code: crate::output::EXIT_ERROR,
                        message: format!("Stopped at link {} of {count}. {message}", index + 1),
                        hint: None,
                        launch: None,
                    }
                })?;
                pending_draft = resp["action"] == "prefill";
                if json_out {
                    results.push(json!({ "url": u, "response": resp }));
                } else {
                    println!("{}", add_message(&resp));
                }
            }
            if json_out {
                println!("{}", serde_json::to_string_pretty(&results)?);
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
            let started = Instant::now();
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
                let all_done = all_requested_terminal(&ids, &items);
                if all_done || started.elapsed() >= Duration::from_secs(timeout) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_requires_every_requested_item_including_late_arrivals() {
        let done = json!({"id": 7, "status":{"type":"Complete"}});
        let failed = json!({"id": 8, "status":{"type":"Error"}});
        let active = json!({"id": 8, "status":{"type":"Active"}});
        assert!(!all_requested_terminal(
            &[7, 8],
            std::slice::from_ref(&done)
        ));
        assert!(!all_requested_terminal(&[7, 8], &[done.clone(), active]));
        assert!(all_requested_terminal(&[7, 8], &[done, failed]));
    }

    #[test]
    fn finished_torrents_can_keep_seeding() {
        let torrent = json!({"id": 7, "status": {"type": "Seeding"}, "percent": 100.0});
        assert!(all_requested_terminal(&[7], &[torrent]));
    }

    #[test]
    fn a_draft_can_only_fill_one_link() {
        assert!(validate_draft(true, 1).is_ok());
        assert!(validate_draft(false, 2).is_ok());
        assert!(validate_draft(true, 2).is_err());
    }

    #[test]
    fn partial_receipts_keep_ids_without_echoing_urls_or_other_data() {
        let completed = [json!({
            "url": "https://example.org/path?token=private",
            "response": {"ok": true, "action": "queued", "downloadId": 7, "note": "private"}
        })];
        let partial = partial_receipts(&completed);
        assert_eq!(partial[0]["response"]["downloadId"], 7);
        assert_eq!(partial[0]["index"], 1);
        assert!(!serde_json::to_string(&partial).unwrap().contains("private"));
    }

    #[test]
    fn distinguishes_downloads_from_unconfirmed_links() {
        assert!(add_message(&json!({"ok":true})).contains("queue list"));
        assert!(add_message(&json!({"action":"prefill","downloadId":null})).contains("Review"));
        assert_eq!(
            add_message(&json!({"action":"queued","downloadId":7})),
            "Queued download 7."
        );
        assert_eq!(
            add_message(&json!({"action":"already-queued","downloadId":7})),
            "Already in the queue as download 7."
        );
    }
}
