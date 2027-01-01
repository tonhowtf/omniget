use super::access;
use super::policy::Principal;
use omniget_devtools::devtools::{http::NetworkAccess, DevError};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};
use std::sync::OnceLock;
use tauri::AppHandle;

const DEFAULT_TIMEOUT_S: u64 = 120;
const MAX_TIMEOUT_S: u64 = 600;
/// These carry the bridge itself; calling them through it would cut the line.
const RESERVED: &[&str] = &["native_agent_register", "native_agent_reply"];
const DENIED: &[&str] = &[
    "download_with_custom_args",
    "retry_download_with_command",
    "cookies_read",
    "cookies_export_to",
    "get_bridge_info",
    "rotate_bridge_token",
    "bridge_open_pairing",
    "guildchat_login_token",
    "canvas_term_ensure",
    "canvas_remote_pair_code",
    "connect_answer",
    "connect_tool",
    "connect_ai_create",
    "tool_mcp_access_set",
    "tool_mcp_client_create",
    "tool_mcp_auth_request_answer",
    "tool_mcp_execution_grant",
    "tool_mcp_gateway_grant",
    "tool_mcp_network_grant",
    "tool_mcp_root_grant",
    "washmybelly_call",
    "washmybelly_approval_answer",
    "social_approval_answer",
    "phonechat_send_file",
    "phonechat_contacts_export",
    "llm_tool_answer",
    "llm_budget_resolve",
    "canvas_checkpoint_restore",
    "canvas_checkpoint_undo",
    "branding_delete",
    "peer_host_pair_code",
    "peer_pair",
    "peer_kill_switch_set",
    "phone_set_enabled",
    "phone_pair_open",
];
const DENIED_PREFIXES: &[&str] = &["pty_", "term_", "secret", "quicktools_clipboard", "link_"];
/// Screen commands with a dedicated MCP permission or input policy.
const HAS_TOOL: &[(&str, &str)] = &[
    ("devtools_http_send", "dev_http"),
    ("devtools_scrape_select", "dev_scrape"),
    ("subtitle_translate_file", "media_subtitle_translate"),
    ("devtools_pack_plan", "dev_pack"),
    ("devtools_pack_build", "dev_pack"),
    ("phonechat_send_text", "wa_send"),
    ("phonechat_schedule", "wa_send"),
    ("phonechat_react", "wa_react"),
    ("phonechat_rule_save", "wa_rules"),
    ("phonechat_rule_enable", "wa_rules"),
    ("phonechat_rules_limits", "wa_rules"),
    ("social_call", "social_status"),
    ("telegram_call", "tg_status"),
    ("research_tool", "research_call"),
];

/// Reviewed commands, one per line. A command that is not listed here is refused, so a new one
/// stays out of MCP until someone adds it on purpose.
const ALLOWED: &str = include_str!("invoke_allowed.txt");

fn allowed(name: &str) -> bool {
    static NAMES: OnceLock<HashSet<&'static str>> = OnceLock::new();
    NAMES
        .get_or_init(|| {
            ALLOWED
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .collect()
        })
        .contains(name)
}

const DESTINATIONS: &[&str] = &[
    "dest",
    "destination",
    "destinationdir",
    "destinationpath",
    "dir",
    "librarydir",
    "outdir",
    "outpath",
    "outputdir",
    "outputpath",
];
const CHECKS_A_DESTINATION: &[&str] = &["preflight_batch", "validate_output_path"];

fn is_destination(key: &str) -> bool {
    let key = key.replace('_', "").to_lowercase();
    DESTINATIONS.contains(&key.as_str())
}

fn chosen_destination(args: &Value) -> Option<&str> {
    match args {
        Value::Object(map) => map.iter().find_map(|(key, value)| {
            let empty = value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty());
            if is_destination(key) && !empty {
                Some(key.as_str())
            } else {
                chosen_destination(value)
            }
        }),
        Value::Array(items) => items.iter().find_map(chosen_destination),
        _ => None,
    }
}

fn tool_for(name: &str) -> Option<&'static str> {
    HAS_TOOL.iter().find(|(c, _)| *c == name).map(|(_, t)| *t)
}

fn denied(name: &str) -> bool {
    !allowed(name)
        || DENIED.contains(&name)
        || DENIED_PREFIXES.iter().any(|p| name.starts_with(p))
        || tool_for(name).is_some()
}

fn catalog() -> &'static Vec<Value> {
    static CATALOG: OnceLock<Vec<Value>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("command_catalog.json")).unwrap_or_default()
    })
}

pub fn areas() -> Vec<Value> {
    let mut counts = BTreeMap::<&str, usize>::new();
    for c in catalog() {
        if c["name"].as_str().is_some_and(denied) {
            continue;
        }
        *counts.entry(c["area"].as_str().unwrap_or("")).or_default() += 1;
    }
    counts
        .into_iter()
        .map(|(area, commands)| json!({"area": area, "commands": commands}))
        .collect()
}

pub fn commands(a: &Value) -> Result<Value, String> {
    let disabled = access::get().disabled_areas;
    let open = |c: &&Value| !disabled.iter().any(|d| c["area"] == d.as_str());
    let query = a["query"].as_str().unwrap_or("").trim().to_lowercase();
    let area = a["area"].as_str().unwrap_or("");
    if query.is_empty() && area.is_empty() {
        let list: Vec<Value> = areas()
            .into_iter()
            .filter(|v| !disabled.iter().any(|d| v["area"] == d.as_str()))
            .collect();
        return Ok(json!({
            "areas": list,
            "next": "Pass area or query to list commands, then call one with omniget_invoke.",
        }));
    }
    let matches: Vec<&Value> = catalog()
        .iter()
        .filter(open)
        .filter(|c| !c["name"].as_str().is_some_and(denied))
        .filter(|c| area.is_empty() || c["area"] == area)
        .filter(|c| {
            query.is_empty()
                || query
                    .split_whitespace()
                    .all(|w| c.to_string().to_lowercase().contains(w))
        })
        .collect();
    let cursor = a["cursor"].as_u64().unwrap_or(0) as usize;
    let limit = a["limit"].as_u64().unwrap_or(100).clamp(1, 500) as usize;
    let page: Vec<&Value> = matches.iter().skip(cursor).take(limit).copied().collect();
    Ok(json!({
        "total": matches.len(),
        "commands": page,
        "nextCursor": (cursor + limit < matches.len()).then_some(cursor + limit),
    }))
}

fn addresses(args: &Value, found: &mut Vec<url::Url>) {
    match args {
        Value::Object(map) => map.values().for_each(|v| addresses(v, found)),
        Value::Array(items) => items.iter().for_each(|v| addresses(v, found)),
        Value::String(text) => found.extend(url::Url::parse(text.trim()).ok().filter(|url| {
            matches!(
                url.scheme(),
                "http" | "https" | "ws" | "wss" | "ftp" | "socks4" | "socks5" | "socks5h"
            ) && url.host_str().is_some()
        })),
        _ => {}
    }
}

/// The aria2 commands also take an address without a scheme.
fn aria2_endpoint(name: &str, args: &Value) -> Option<Result<Value, String>> {
    let address = name
        .starts_with("aria2_remote_")
        .then(|| args["address"].as_str())??;
    Some(crate::commands::aria2_remote::normalize_endpoint(address).map(Value::String))
}

/// A command that receives an address follows the same list as the tools that take a url.
async fn check_addresses(access: &NetworkAccess, args: &Value) -> Result<(), String> {
    let mut found = Vec::new();
    addresses(args, &mut found);
    let mut seen = HashSet::new();
    for url in found {
        let place = (
            url.host_str().map(str::to_owned),
            url.port_or_known_default(),
        );
        if !seen.insert(place) {
            continue;
        }
        if let Err(DevError::Refused(reason)) = access.check(&url).await {
            return Err(reason);
        }
    }
    Ok(())
}

pub async fn invoke(app: &AppHandle, p: &Principal, a: &Value) -> Result<Value, String> {
    let name = a["command"].as_str().unwrap_or("").trim();
    if let Some(tool) = tool_for(name) {
        return Err(format!(
            "COMMAND_HAS_TOOL: `{name}` is the screen's side of a dedicated tool; start from `{tool}` and call the dedicated tools instead"
        ));
    }
    let entry = catalog()
        .iter()
        .find(|c| c["name"] == name)
        .ok_or_else(|| format!("UNKNOWN_COMMAND: `{name}`; find it with omniget_commands"))?;
    if denied(name) {
        return Err(format!(
            "COMMAND_DENIED: `{name}` is unavailable through omniget_invoke. Use its dedicated tool if there is one, or the OmniGet window."
        ));
    }
    let area = entry["area"].as_str().unwrap_or("");
    if RESERVED.contains(&name) {
        return Err(format!("COMMAND_RESERVED: `{name}` runs this bridge"));
    }
    if entry["channel"] == true {
        return Err(format!(
            "COMMAND_STREAMS: `{name}` needs a live channel; use the canvas_terminal_* tools"
        ));
    }
    if access::get().disabled_areas.iter().any(|d| d == area) {
        return Err(format!("AREA_DISABLED: `{area}` is turned off in OmniGet"));
    }
    let args = match &a["args"] {
        Value::Null => json!({}),
        v @ Value::Object(_) => v.clone(),
        _ => return Err("INVALID_ARGUMENT: args must be an object".into()),
    };
    if let Some(key) = chosen_destination(&args).filter(|_| !CHECKS_A_DESTINATION.contains(&name)) {
        return Err(format!(
            "DESTINATION_DENIED: leave `{key}` out; `{name}` saves to the folder chosen in OmniGet"
        ));
    }
    let network = super::downloads::devtools_network(p)?;
    check_addresses(&network, &args).await?;
    if let Some(endpoint) = aria2_endpoint(name, &args) {
        check_addresses(&network, &endpoint?).await?;
    }
    let seconds = a["timeoutSeconds"]
        .as_u64()
        .unwrap_or(DEFAULT_TIMEOUT_S)
        .clamp(1, MAX_TIMEOUT_S);
    let window = a["windowId"].as_str().unwrap_or("main");
    let reply = crate::native_agent::bridge_for(
        app,
        window,
        "invoke",
        json!({"command": name, "args": args}),
        seconds,
    )
    .await?;
    if let Some(error) = reply.get("invokeError") {
        return Err(error
            .as_str()
            .map_or_else(|| error.to_string(), str::to_owned));
    }
    if let Some(code) = reply["error"]["code"].as_str() {
        return Err(code.to_string());
    }
    Ok(json!({"command": name, "result": reply["result"]}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn registered() -> Vec<&'static str> {
        include_str!("../handlers.rs")
            .lines()
            .filter_map(|l| l.trim().strip_suffix(','))
            .filter(|l| l.contains("::") && !l.contains(' '))
            .filter_map(|l| l.rsplit("::").next())
            .collect()
    }

    #[test]
    fn catalog_lists_every_registered_command() {
        let known: Vec<&str> = catalog()
            .iter()
            .filter_map(|c| c["name"].as_str())
            .collect();
        let missing: Vec<&str> = registered()
            .into_iter()
            .filter(|n| !known.contains(n))
            .collect();
        assert!(
            missing.is_empty(),
            "command_catalog.json is stale, run node scripts/mcp-commands.mjs: {missing:?}"
        );
        assert!(known.len() >= 1000);
    }

    #[test]
    fn custom_download_commands_are_local_only() {
        for name in ["download_with_custom_args", "retry_download_with_command"] {
            assert!(denied(name));
            let found = commands(&json!({"query": name})).unwrap();
            assert_eq!(found["total"], 0);
        }
        assert!(!denied("retry_download"));
    }

    #[test]
    fn credentials_approvals_and_terminals_are_denied() {
        for name in [
            "cookies_read",
            "cookies_export_to",
            "get_bridge_info",
            "rotate_bridge_token",
            "guildchat_login_token",
            "pty_open",
            "pty_write",
            "term_text",
            "secret_get",
            "secrets_list",
            "llm_budget_resolve",
            "canvas_checkpoint_restore",
            "canvas_checkpoint_undo",
            "connect_answer",
            "washmybelly_approval_answer",
            "tool_mcp_access_set",
        ] {
            assert!(denied(name), "{name}");
        }
        for name in ["music_status", "cookies_list"] {
            assert!(!denied(name), "{name}");
        }
    }

    #[test]
    fn the_clipboard_history_cannot_be_read_or_driven_through_invoke() {
        for name in ["quicktools_clipboard", "quicktools_clipboard_act"] {
            assert!(denied(name), "{name}");
            assert!(
                catalog().iter().any(|c| c["name"] == name),
                "{name} is not in command_catalog.json"
            );
            let found = commands(&json!({"query": name})).unwrap();
            assert!(found["commands"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["name"] != name));
        }
        assert!(!denied("quicktools_status"));
    }

    #[test]
    fn screen_sends_are_not_a_way_around_asking_first() {
        for (command, tool) in HAS_TOOL {
            assert!(denied(command), "{command}");
            assert!(
                catalog().iter().any(|c| c["name"] == *command),
                "{command} is not in command_catalog.json"
            );
            assert!(
                crate::mcp::policy::scope(tool).is_some(),
                "{tool} is not a tool"
            );
            let found = commands(&json!({"query": command})).unwrap();
            assert!(found["commands"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["name"] != *command));
        }
    }

    #[test]
    fn http_requests_use_the_dedicated_tool() {
        assert!(denied("devtools_http_send"));
        assert_eq!(tool_for("devtools_http_send"), Some("dev_http"));
    }

    #[test]
    fn telegram_writes_cannot_skip_the_approval_through_invoke() {
        assert!(denied("telegram_call"));
        assert_eq!(tool_for("telegram_call"), Some("tg_status"));
    }

    #[test]
    fn paid_research_cannot_skip_its_own_permission_through_invoke() {
        assert!(denied("research_tool"));
        assert_eq!(tool_for("research_tool"), Some("research_call"));
        assert!(!denied("research_key_status"));
    }

    #[test]
    fn every_denied_name_is_a_real_command() {
        for name in DENIED {
            assert!(
                catalog().iter().any(|c| c["name"] == *name),
                "{name} is not in command_catalog.json"
            );
        }
    }

    #[test]
    fn the_allowlist_names_real_commands_once() {
        let mut seen = HashSet::new();
        for name in ALLOWED.lines() {
            assert!(seen.insert(name), "{name} is listed twice");
            assert!(!denied(name), "{name} is both allowed and denied");
            assert!(
                catalog().iter().any(|c| c["name"] == name),
                "{name} is not in command_catalog.json"
            );
        }
        assert!(denied("a_command_added_tomorrow"));
    }

    #[test]
    fn commands_that_run_programs_or_loosen_security_are_refused() {
        for name in [
            "cookies_clear",
            "cookies_clear_batch",
            "cookies_import",
            "cookies_import_file",
            "cookies_add_account",
            "cookies_rename",
            "guildchat_send",
            "guildchat_edit",
            "guildchat_delete",
            "guildchat_logout",
            "phonechat_rule_delete",
            "phonechat_logout",
            "phonechat_pair_phone",
            "phonechat_opt_in",
            "after_downloads_set",
            "video_anilist_set_token",
            "open_path_default",
            "llm_mcp_upsert",
            "llm_mcp_test",
            "components_run",
            "run_loop_prepare",
            "agentkit_apply",
            "set_dependency_path",
            "read_tool_set_path",
            "gd_connector_install_dev",
            "gd_connector_install_file",
            "video_op_run",
            "yt_templates_save",
            "canvas_apply",
            "canvas_chat_send",
            "canvas_floor_hooks_set",
            "canvas_floor_run_hook",
            "canvas_env_set",
            "canvas_mcp_server_test",
            "canvas_settings_replace",
            "settings_patch_v3",
            "get_aria2_rpc_info",
            "devtools_scrape_fetch",
            "download_from_url",
            "edit_download_task",
            "transfer_put",
            "peer_host_start",
            "remote_start",
            "vcs_commit",
            "vcs_push",
        ] {
            assert!(
                catalog().iter().any(|c| c["name"] == name),
                "{name} is not in command_catalog.json"
            );
            assert!(denied(name), "{name}");
        }
    }

    #[test]
    fn no_allowed_command_needs_the_caller_to_choose_where_to_write() {
        for c in catalog() {
            let name = c["name"].as_str().unwrap();
            if denied(name) || CHECKS_A_DESTINATION.contains(&name) {
                continue;
            }
            for arg in c["args"].as_array().into_iter().flatten() {
                let (key, kind) = (arg["name"].as_str().unwrap(), arg["type"].as_str().unwrap());
                assert!(
                    !is_destination(key) || kind.starts_with("Option<"),
                    "{name} cannot run without {key}"
                );
            }
        }
        for name in [
            "export_ytdlp_archive",
            "music_export_m3u",
            "music_playlist_export",
            "pdf_save",
            "phonechat_export",
            "read_annotations_export",
            "read_backup_export",
            "read_convert",
            "read_vocab_export",
            "tube_export_subs",
        ] {
            assert!(denied(name), "{name}");
        }
    }

    #[test]
    fn direct_file_mutations_are_unavailable_even_with_generic_path_arguments() {
        for name in [
            "deduplicate_files",
            "export_link_list",
            "motion_png_save",
            "motion_timeline_save",
            "photos_move",
            "photos_remove",
            "photos_set_folders",
            "studio_save_text",
        ] {
            assert!(catalog().iter().any(|c| c["name"] == name), "{name}");
            assert!(denied(name), "{name}");
            let result = commands(&json!({"query": name})).unwrap();
            assert_eq!(result["total"], 0, "{name}");
        }
        for name in ["motion_timeline_load", "studio_read_text", "photos_preview"] {
            assert!(!denied(name), "{name}");
        }
    }

    #[test]
    fn commands_that_move_files_or_fetch_pages_freely_are_unavailable() {
        for name in [
            "read_organize",
            "read_save_url",
            "read_translate_page",
            "devtools_scrape_select",
            "subtitle_translate_file",
        ] {
            assert!(catalog().iter().any(|c| c["name"] == name), "{name}");
            assert!(denied(name), "{name}");
        }
        for name in ["read_books", "read_scan", "devtools_util"] {
            assert!(!denied(name), "{name}");
        }
    }

    #[tokio::test]
    async fn an_address_in_any_argument_follows_the_network_list() {
        let access = NetworkAccess::PublicOnly;
        for args in [
            json!({"url": "http://127.0.0.1:8080/a"}),
            json!({"urls": ["https://8.8.8.8/", " http://192.168.0.1/ "]}),
            json!({"request": {"server": "http://[::1]:9/"}}),
            json!({"proxy": "socks5://127.0.0.1:7890"}),
        ] {
            assert_eq!(
                check_addresses(&access, &args).await,
                Err("LOCAL_NETWORK_NOT_GRANTED".into()),
                "{args}"
            );
        }
        for args in [
            json!({"url": "https://8.8.8.8/"}),
            json!({"text": "see http://127.0.0.1/ for details"}),
            json!({"path": "C:/a/b.txt", "id": 3}),
        ] {
            assert_eq!(check_addresses(&access, &args).await, Ok(()), "{args}");
        }
    }

    #[tokio::test]
    async fn an_aria2_address_without_a_scheme_follows_the_list() {
        let listed = |list: &[&str]| {
            NetworkAccess::Listed(std::sync::Arc::new(
                list.iter().map(|a| a.parse().unwrap()).collect(),
            ))
        };
        for address in ["192.168.1.10", "127.0.0.1:6800", "http://127.0.0.1:6800"] {
            let args = json!({ "address": address, "secret": "" });
            let endpoint = aria2_endpoint("aria2_remote_overview", &args)
                .unwrap()
                .unwrap();
            assert!(
                check_addresses(&listed(&[]), &endpoint).await.is_err(),
                "{address}"
            );
            let open = listed(&["192.168.1.10:6800", "127.0.0.1:6800"]);
            assert_eq!(check_addresses(&open, &endpoint).await, Ok(()), "{address}");
        }
        assert!(aria2_endpoint("queue_add", &json!({ "address": "127.0.0.1" })).is_none());
    }

    #[test]
    fn a_chosen_destination_is_found_at_any_depth() {
        for args in [
            json!({"outDir": "/tmp"}),
            json!({"dest": "/tmp"}),
            json!({"request": {"destination_path": "/tmp/item"}}),
            json!({"request": {"out_dir": "/tmp"}}),
            json!({"items": [{"options": {"outputPath": "/tmp/a"}}]}),
            json!({"dir": "~/Library/LaunchAgents"}),
        ] {
            assert!(chosen_destination(&args).is_some(), "{args}");
        }
        for args in [
            json!({}),
            json!({"outDir": null, "path": "/tmp/a"}),
            json!({"request": {"outDir": " "}}),
        ] {
            assert_eq!(chosen_destination(&args), None, "{args}");
        }
    }

    #[test]
    fn denied_commands_stay_out_of_the_listing() {
        for query in ["cookies_read", "pty_open", "rotate_bridge_token"] {
            let found = commands(&json!({"query": query})).unwrap();
            let listed = found["commands"].as_array().unwrap();
            assert!(listed.iter().all(|c| c["name"] != query), "{query}");
        }
        let cookies = commands(&json!({"area": "cookies"})).unwrap();
        assert!(cookies["commands"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["name"] == "cookies_list"));
    }

    #[test]
    fn listing_starts_with_areas_and_filters_by_query() {
        assert!(
            commands(&json!({})).unwrap()["areas"]
                .as_array()
                .unwrap()
                .len()
                > 20
        );
        let found = commands(&json!({"query": "music_status"})).unwrap();
        assert_eq!(found["commands"][0]["name"], "music_status");
        assert_eq!(found["commands"][0]["area"], "music");
    }
}
