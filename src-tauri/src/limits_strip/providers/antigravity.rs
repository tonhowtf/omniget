use crate::limits_strip::{
    iso_ms, json_or_error, num, LimitWindow, ReadError, Reading, Secret, UsageProvider, HOUR_MS,
};
use std::path::{Path, PathBuf};

const STATUS_PATH: &str = "/exa.language_server_pb.LanguageServerService/GetUserStatus";
const WINDOW_MS: i64 = 5 * HOUR_MS;
const MAX_TRIES: usize = 3;

pub struct Antigravity;

pub struct Endpoint {
    pub port: u16,
    pub token: Secret,
}

pub fn daemon_dir() -> Option<PathBuf> {
    crate::limits_strip::home().map(|h| h.join(".gemini").join("antigravity").join("daemon"))
}

pub fn endpoints(dir: &Path) -> Vec<Endpoint> {
    let mut hubs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.starts_with("hub_") && name.ends_with(".json")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    hubs.sort_by_key(|h| std::cmp::Reverse(h.0));
    hubs.iter()
        .filter_map(|(_, path)| {
            let v = crate::limits_strip::read_json(path)?;
            let port = u16::try_from(v.get("httpPort")?.as_u64()?).ok()?;
            let token = Secret::new(v.get("csrfToken")?.as_str()?)?;
            Some(Endpoint { port, token })
        })
        .take(MAX_TRIES)
        .collect()
}

fn pool_label(labels: &[&str]) -> String {
    let mut names: Vec<&str> = Vec::new();
    for l in labels {
        let first = l.split_whitespace().next().unwrap_or("");
        if !first.is_empty() && first != "Orchestrator" && !names.contains(&first) {
            names.push(first);
        }
    }
    format!("{} models", names.join(", "))
}

struct Pool<'a> {
    resets: Option<i64>,
    left: f64,
    gemini: bool,
    labels: Vec<&'a str>,
}

pub fn parse_status(v: &serde_json::Value) -> (Vec<LimitWindow>, Option<String>, Option<String>) {
    let status = v.get("userStatus").unwrap_or(v);
    let mut pools: Vec<Pool> = Vec::new();
    for c in status
        .pointer("/cascadeModelConfigData/clientModelConfigs")
        .and_then(|x| x.as_array())
        .into_iter()
        .flatten()
    {
        let Some(quota) = c.get("quotaInfo") else {
            continue;
        };
        let resets = iso_ms(quota.get("resetTime"));
        let left = num(quota.get("remainingFraction"))
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        let label = c.get("label").and_then(|x| x.as_str()).unwrap_or("");
        let gemini = c
            .get("modelId")
            .and_then(|x| x.as_str())
            .is_some_and(|m| m.starts_with("gemini"));
        match pools
            .iter_mut()
            .find(|p| p.resets == resets && p.left == left)
        {
            Some(p) => {
                p.gemini |= gemini;
                p.labels.push(label);
            }
            None => pools.push(Pool {
                resets,
                left,
                gemini,
                labels: vec![label],
            }),
        }
    }
    pools.sort_by_key(|p| !p.gemini);
    let windows = pools
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let (id, label) = if p.gemini && i == 0 {
                ("session".to_string(), "Gemini models".to_string())
            } else {
                (format!("pool_{}", i + 1), pool_label(&p.labels))
            };
            LimitWindow {
                id,
                label,
                used: Some((1.0 - p.left) as f32),
                ..Default::default()
            }
            .resets(p.resets)
            .span(WINDOW_MS)
        })
        .collect();
    let text = |p: &str| {
        status
            .pointer(p)
            .and_then(|x| x.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    (
        windows,
        text("/planStatus/planInfo/planName"),
        text("/email"),
    )
}

#[async_trait::async_trait]
impl UsageProvider for Antigravity {
    fn id(&self) -> &str {
        "antigravity"
    }
    fn label(&self) -> &'static str {
        "Gemini (Antigravity)"
    }
    fn beta(&self) -> bool {
        false
    }

    async fn detect(&self) -> bool {
        daemon_dir().is_some_and(|d| !endpoints(&d).is_empty())
    }

    async fn read(&self) -> Result<Reading, ReadError> {
        let Some(dir) = daemon_dir() else {
            return Ok(super::not_running());
        };
        let body = serde_json::json!({"metadata": {"ideName": "antigravity", "extensionName": "antigravity", "locale": "en"}});
        let mut last = None;
        for e in endpoints(&dir) {
            let url = format!("http://127.0.0.1:{}{STATUS_PATH}", e.port);
            let Ok(resp) = super::loopback()
                .post(&url)
                .header("Connect-Protocol-Version", "1")
                .header("X-Codeium-Csrf-Token", e.token.expose())
                .json(&body)
                .send()
                .await
            else {
                continue;
            };
            match json_or_error(resp).await {
                Ok(v) => {
                    let (windows, plan, email) = parse_status(&v);
                    return Ok(Reading {
                        windows,
                        plan,
                        account: email,
                        ..Default::default()
                    });
                }
                Err(err) => last = Some(err),
            }
        }
        last.map_or_else(|| Ok(super::not_running()), Err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn status() -> serde_json::Value {
        json!({"userStatus": {
            "email": "pessoa@example.com",
            "planStatus": {"planInfo": {"planName": "Pro"}},
            "cascadeModelConfigData": {"clientModelConfigs": [
                {"label": "Gemini 4 Neon (High)", "modelId": "gemini-4-neon-high",
                 "quotaInfo": {"remainingFraction": 0.75, "resetTime": "2026-11-25T00:01:27Z"}},
                {"label": "Orchestrator (Neon)", "modelId": "gemini-pro-orchestrator-neon",
                 "quotaInfo": {"remainingFraction": 0.75, "resetTime": "2026-11-25T00:01:27Z"}},
                {"label": "Claude Opus 5.5 (High)", "modelId": "claude-opus-5-5-high",
                 "quotaInfo": {"remainingFraction": 1, "resetTime": "2026-11-25T01:29:57Z"}},
                {"label": "GPT-OSS 120B (Medium)", "modelId": "gpt-oss-120b-medium",
                 "quotaInfo": {"remainingFraction": 1, "resetTime": "2026-11-25T01:29:57Z"}},
                {"label": "Model without quota", "modelId": "plain"}
            ]}
        }})
    }

    #[test]
    fn the_gemini_models_are_the_main_window_and_other_pools_follow() {
        let (windows, plan, email) = parse_status(&status());
        assert_eq!(plan.as_deref(), Some("Pro"));
        assert_eq!(email.as_deref(), Some("pessoa@example.com"));
        assert_eq!(windows.len(), 2);
        let main = &windows[0];
        assert_eq!(
            (main.id.as_str(), main.label.as_str()),
            ("session", "Gemini models")
        );
        assert!((main.used.unwrap() - 0.25).abs() < 1e-6);
        assert_eq!(main.resets_at, iso_ms(Some(&json!("2026-11-25T00:01:27Z"))));
        assert_eq!(main.span_ms, Some(5 * crate::limits_strip::HOUR_MS));
        let other = &windows[1];
        assert_eq!(other.label, "Claude, GPT-OSS models");
        assert_eq!(other.used, Some(0.0));
        assert_eq!(
            other.resets_at,
            iso_ms(Some(&json!("2026-11-25T01:29:57Z")))
        );
    }

    #[test]
    fn a_pool_without_a_remaining_fraction_is_used_up() {
        let v = json!({"userStatus": {"cascadeModelConfigData": {"clientModelConfigs": [
            {"label": "Gemini 4 Neon (High)", "modelId": "gemini-4-neon-high",
             "quotaInfo": {"resetTime": "2026-11-25T00:01:27Z"}}
        ]}}});
        let (windows, _, _) = parse_status(&v);
        assert_eq!(windows[0].used, Some(1.0));
    }

    #[test]
    fn the_newest_announcement_of_the_local_server_is_tried_first() {
        let dir = std::env::temp_dir().join(format!("omniget-agy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let older = dir.join("hub_1.json");
        std::fs::write(
            &older,
            r#"{"pid": 1, "httpPort": 1111, "csrfToken": "old"}"#,
        )
        .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(
            dir.join("hub_2.json"),
            r#"{"pid": 2, "httpPort": 2222, "csrfToken": "new"}"#,
        )
        .unwrap();
        std::fs::write(dir.join("hub_3.json"), "not json").unwrap();
        std::fs::write(
            dir.join("notes.json"),
            r#"{"httpPort": 3333, "csrfToken": "x"}"#,
        )
        .unwrap();
        let found = endpoints(&dir);
        assert_eq!(
            found.iter().map(|e| e.port).collect::<Vec<_>>(),
            vec![2222, 1111]
        );
        assert_eq!(found[0].token.expose(), "new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn no_announcement_means_nothing_to_read() {
        let dir = std::env::temp_dir().join(format!("omniget-agy-none-{}", std::process::id()));
        assert!(endpoints(&dir).is_empty());
    }

    #[tokio::test]
    #[ignore = "needs Antigravity open on this computer"]
    async fn reads_the_running_antigravity() {
        let reading = Antigravity.read().await.unwrap();
        assert!(reading.note.is_none(), "{:?}", reading.note);
        assert_eq!(reading.windows[0].id, "session");
        assert!(reading.windows[0].used.is_some());
        assert!(reading.windows[0].resets_at.is_some());
    }
}
