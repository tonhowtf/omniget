use anyhow::bail;
use serde_json::{json, Map, Value};

const BUNDLED_CATALOG: &str = include_str!("../../mcp-catalog.json");

pub fn parse_input(args: &[String]) -> anyhow::Result<Value> {
    if let [only] = args {
        if only.trim_start().starts_with('{') {
            let value: Value = serde_json::from_str(only)?;
            return Ok(value);
        }
    }
    let mut out = Map::new();
    for arg in args {
        let Some((key, raw)) = arg.split_once('=') else {
            bail!("expected key=value or one JSON object, got `{arg}`");
        };
        let value = serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()));
        out.insert(key.to_string(), value);
    }
    Ok(Value::Object(out))
}

fn is_cli_tool_family(name: &str) -> bool {
    name.starts_with("dev_")
        || name.starts_with("gd_")
        || name.starts_with("transfer_")
        || name.starts_with("research_")
        || name == "quick_tools"
}

pub fn offline_tool_listing(include_all: bool) -> anyhow::Result<Value> {
    let catalog: Value = serde_json::from_str(BUNDLED_CATALOG)?;
    let tools: Vec<Value> = catalog["tools"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|tool| include_all || tool["name"].as_str().is_some_and(is_cli_tool_family))
        .map(|tool| {
            json!({
                "name": tool["name"],
                "description": tool["description"],
            })
        })
        .collect();
    Ok(json!({ "tools": tools, "offline": true }))
}

fn print_tool_list(listed: &Value, json_out: bool) -> anyhow::Result<()> {
    if json_out {
        println!("{}", serde_json::to_string_pretty(listed)?);
        return Ok(());
    }
    for tool in listed["tools"].as_array().into_iter().flatten() {
        let description = tool["description"].as_str().unwrap_or("");
        let first = description.split(". ").next().unwrap_or(description);
        println!("{:<26} {first}", tool["name"].as_str().unwrap_or(""));
    }
    Ok(())
}

pub async fn execute(
    name: Option<String>,
    args: Vec<String>,
    list: bool,
    all: bool,
    json_out: bool,
) -> anyhow::Result<()> {
    if list || name.is_none() {
        if !all {
            if let Ok(bridge) = super::agent::Bridge::open() {
                if bridge.ready().await {
                    if let Ok(listed) = bridge.post("/v1/tool/list", json!({})).await {
                        return print_tool_list(&listed, json_out);
                    }
                }
            }
        }
        let offline = offline_tool_listing(all)?;
        return print_tool_list(&offline, json_out);
    }
    let name = name.unwrap_or_default();
    let bridge = super::launch::connect().await?;
    let out = bridge
        .post(&format!("/v1/tool/{name}"), parse_input(&args)?)
        .await?;
    println!("{}", serde_json::to_string_pretty(&out)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn one_json_object_is_taken_as_the_whole_input() {
        let input = parse_input(&args(&[r#"{"op":"list","limit":5}"#])).unwrap();
        assert_eq!(input, json!({ "op": "list", "limit": 5 }));
    }

    #[test]
    fn key_value_pairs_keep_numbers_booleans_and_plain_text() {
        let input = parse_input(&args(&[
            "op=kill",
            "port=3000",
            "confirm=true",
            "url=https://a.test/?q=1",
        ]))
        .unwrap();
        assert_eq!(
            input,
            json!({ "op": "kill", "port": 3000, "confirm": true, "url": "https://a.test/?q=1" })
        );
    }

    #[test]
    fn no_arguments_is_an_empty_object_and_a_bare_word_is_refused() {
        assert_eq!(parse_input(&[]).unwrap(), json!({}));
        assert!(parse_input(&args(&["list"])).is_err());
    }

    #[test]
    fn offline_catalog_lists_cli_tool_families_and_full_catalog() {
        let filtered = offline_tool_listing(false).unwrap();
        assert_eq!(filtered["offline"], true);
        let tools = filtered["tools"].as_array().unwrap();
        assert!(!tools.is_empty());
        assert!(tools.iter().any(|t| t["name"] == "dev_ports"));
        assert!(tools
            .iter()
            .all(|t| is_cli_tool_family(t["name"].as_str().unwrap())));

        let full = offline_tool_listing(true).unwrap();
        let all_tools = full["tools"].as_array().unwrap();
        assert!(all_tools.len() > tools.len());
    }
}
