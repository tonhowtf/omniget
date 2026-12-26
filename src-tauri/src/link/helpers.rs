use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};

use futures::StreamExt;
use omniget_core::core::assist::computer;
use omniget_core::core::llm::agent::{AgentDef, CandidateRuntime, RuntimeKind};
use omniget_core::core::llm::types::TurnEvent;
use omniget_core::core::omni::bus::BusEvent;
use omniget_link::{says, LinkError, Result};
use serde::Serialize;
use serde_json::{json, Value};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};

use crate::llm_manager::{chain_of, provider_available, LlmManager};

const MAX_CALLS: u8 = 200;
const MAX_SHOWN: usize = 4000;
const MAX_ASK: usize = 20_000;

#[derive(Debug, Clone, Serialize)]
pub struct Helper {
    pub id: String,
    pub name: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "t", rename_all = "camelCase")]
pub enum Told {
    Text {
        text: String,
    },
    Step {
        id: String,
        tool: String,
        input: Value,
    },
    Done {
        id: String,
        ok: bool,
        output: String,
    },
    Ask {
        id: String,
        tool: String,
        preview: String,
    },
    Answered {
        id: String,
    },
}

#[derive(Default)]
struct Talk {
    conversation: String,
    request: Option<String>,
    busy: bool,
}

static TALKS: Mutex<BTreeMap<String, Talk>> = Mutex::new(BTreeMap::new());

fn talks() -> MutexGuard<'static, BTreeMap<String, Talk>> {
    TALKS.lock().unwrap_or_else(|e| e.into_inner())
}

fn llm(app: &AppHandle) -> Arc<LlmManager> {
    app.state::<crate::AppState>().llm.clone()
}

fn ready(llm: &LlmManager, agent: &AgentDef) -> bool {
    let account = |id: &str| llm.accounts().get(id).is_some_and(|a| !a.disabled);
    match &agent.runtime {
        RuntimeKind::Cli { account: id, .. } => account(id),
        // WHY: an ACP agent brings its own tools for this computer and none of them can be turned off.
        RuntimeKind::Acp { .. } => false,
        RuntimeKind::Native => chain_of(agent).iter().any(|c| match &c.runtime {
            CandidateRuntime::Native { provider } => provider_available(provider.as_str()),
            CandidateRuntime::Cli { account_id } => account(account_id),
        }),
    }
}

pub fn list(app: &AppHandle) -> Vec<Helper> {
    let llm = llm(app);
    let mut agents = llm.roster();
    agents.retain(|agent| ready(&llm, agent));
    agents.sort_by_key(|agent| matches!(agent.runtime, RuntimeKind::Native));
    agents
        .into_iter()
        .map(|agent| Helper {
            model: llm.model_label(&agent.id),
            id: agent.id,
            name: agent.name,
        })
        .collect()
}

fn short(mut text: String) -> String {
    if let Some((end, _)) = text.char_indices().nth(MAX_SHOWN) {
        text.truncate(end);
        text.push('…');
    }
    text
}

fn ending(text: String) -> String {
    match text.chars().count().checked_sub(MAX_SHOWN) {
        None | Some(0) => text,
        Some(extra) => format!("…{}", text.chars().skip(extra + 1).collect::<String>()),
    }
}

fn readable(content: String) -> String {
    let Ok(Value::Object(got)) = serde_json::from_str(&content) else {
        return content;
    };
    let text = |key: &str| got.get(key).and_then(Value::as_str);
    if let Some(code) = got.get("exitCode") {
        let failed = code.as_i64().filter(|c| *c != 0);
        let mut said: Vec<String> = ["stdout", "stderr"]
            .into_iter()
            .filter_map(text)
            .map(|t| t.trim_end().to_string())
            .chain(failed.map(|c| format!("exit {c}")))
            .collect();
        said.retain(|t| !t.is_empty());
        return ending(said.join("\n"));
    }
    if let Some(Value::Array(entries)) = got.get("entries") {
        let names: Vec<&str> = entries.iter().filter_map(|e| e["name"].as_str()).collect();
        return names.join("\n");
    }
    text("content").map_or_else(|| content.clone(), str::to_string)
}

fn trimmed(value: Value) -> Value {
    match value {
        Value::String(text) => Value::String(short(text)),
        Value::Array(items) => Value::Array(items.into_iter().map(trimmed).collect()),
        Value::Object(map) => map.into_iter().map(|(k, v)| (k, trimmed(v))).collect(),
        other => other,
    }
}

fn plain_name(tool: &str) -> String {
    tool.rfind("computer_")
        .map_or(tool, |at| &tool[at..])
        .to_string()
}

#[derive(Default)]
struct Steps {
    open: HashMap<String, (String, String)>,
}

impl Steps {
    fn tell(&mut self, event: TurnEvent) -> Option<Told> {
        match event {
            TurnEvent::TextDelta { text } => Some(Told::Text { text }),
            TurnEvent::ToolCallStart { id, name } => {
                self.open.insert(id, (plain_name(&name), String::new()));
                None
            }
            TurnEvent::ToolCallDelta {
                id,
                input_json_delta,
            } => {
                if let Some((_, input)) = self.open.get_mut(&id) {
                    input.push_str(&input_json_delta);
                }
                None
            }
            TurnEvent::ToolCallEnd { id } => {
                let (tool, input) = self.open.remove(&id)?;
                Some(Told::Step {
                    id,
                    tool,
                    input: trimmed(serde_json::from_str(&input).unwrap_or(Value::Null)),
                })
            }
            TurnEvent::ToolResult {
                id,
                content,
                is_error,
            } => Some(Told::Done {
                id,
                ok: !is_error,
                output: short(readable(content)),
            }),
            _ => None,
        }
    }
}

fn begin(pin: &str) -> Result<String> {
    let mut all = talks();
    let talk = all.entry(pin.to_string()).or_insert_with(|| Talk {
        conversation: format!("computer-{}", uuid::Uuid::new_v4().simple()),
        ..Talk::default()
    });
    if talk.busy {
        return Err(LinkError::Conflict(says::HELPER_BUSY.into()));
    }
    talk.busy = true;
    Ok(talk.conversation.clone())
}

struct Working<'a> {
    pin: &'a str,
}

impl Drop for Working<'_> {
    fn drop(&mut self) {
        if let Some(talk) = talks().get_mut(self.pin) {
            talk.busy = false;
            talk.request = None;
        }
    }
}

pub async fn ask(
    app: &AppHandle,
    pin: &str,
    helper: &str,
    text: &str,
    careful: bool,
    says: &Channel<Told>,
) -> Result<()> {
    let text = text.trim();
    if text.is_empty() || text.len() > MAX_ASK {
        return Err(LinkError::Invalid("a request is required".into()));
    }
    let service = super::service(app)?;
    let known = service
        .book
        .get(pin)
        .ok_or_else(|| LinkError::NotFound(says::CHOOSE_COMPUTER.into()))?;
    let llm = llm(app);
    if !llm.agent(helper).is_some_and(|agent| ready(&llm, &agent)) {
        return Err(LinkError::Invalid("choose another AI".into()));
    }
    let conversation = begin(pin)?;
    let _working = Working { pin };
    computer::bind(&conversation, pin);
    let brief = computer::brief(known.label(), &known.os);
    let mut bus = llm.bus().subscribe();
    let (request, _, mut events) = llm
        .turn_stream_as(&conversation, helper, text, |agent| {
            agent.system_prompt = brief;
            agent.tools = computer::grants(careful);
            agent.skills.clear();
            agent.budget.max_tool_calls_per_turn = MAX_CALLS;
        })
        .await
        .map_err(LinkError::Io)?;
    if let Some(talk) = talks().get_mut(pin) {
        talk.request = Some(request.clone());
    }
    let mut steps = Steps::default();
    let mut failed = None;
    let mut listening = true;
    loop {
        let told = tokio::select! {
            event = events.next() => match event {
                None => break,
                Some(TurnEvent::Error { error }) => {
                    failed = Some(error.to_string());
                    None
                }
                Some(event) => steps.tell(event),
            },
            event = bus.recv(), if listening => match event {
                Ok(BusEvent::ToolAsk { request_id, tool_call_id, tool, preview, .. })
                    if request_id == request =>
                {
                    Some(Told::Ask {
                        id: tool_call_id,
                        tool: plain_name(&tool),
                        preview,
                    })
                }
                Ok(BusEvent::ToolAskResolved { request_id, tool_call_id, .. })
                    if request_id == request =>
                {
                    Some(Told::Answered { id: tool_call_id })
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                    listening = false;
                    None
                }
                _ => None,
            },
        };
        if let Some(told) = told {
            if says.send(told).is_err() {
                let _ = llm.cancel(&request);
            }
        }
    }
    llm.finish_turn(&request, helper);
    match failed {
        Some(why) => Err(LinkError::Io(why)),
        None => Ok(()),
    }
}

pub fn stop(app: &AppHandle, pin: &str) -> bool {
    let request = talks().get(pin).and_then(|talk| talk.request.clone());
    request.is_some_and(|request| llm(app).cancel(&request).is_ok())
}

pub fn answer(app: &AppHandle, pin: &str, id: &str, allow: bool) -> Result<()> {
    let gone = || LinkError::NotFound(says::REQUEST_GONE.into());
    let request = talks()
        .get(pin)
        .and_then(|talk| talk.request.clone())
        .ok_or_else(gone)?;
    let llm = llm(app);
    let ours = llm
        .pending_ask_list()
        .iter()
        .any(|ask| ask["request_id"] == request.as_str() && ask["tool_call_id"] == id);
    if !ours {
        return Err(gone());
    }
    llm.answer_tool(&request, id, allow, false)
        .map_err(|_| gone())?;
    let _ = tauri::Emitter::emit(
        app,
        "omni://tool-resolved",
        json!({ "request_id": request, "tool_call_id": id, "allow": allow }),
    );
    Ok(())
}

pub fn forget(app: &AppHandle, pin: &str) {
    stop(app, pin);
    let Some(talk) = talks().remove(pin) else {
        return;
    };
    computer::release(&talk.conversation);
    llm(app).drop_conversation(&talk.conversation);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_are_told_once_their_input_is_whole() {
        let mut steps = Steps::default();
        assert_eq!(
            steps.tell(TurnEvent::ToolCallStart {
                id: "1".into(),
                name: "mcp__omniget__computer_run".into(),
            }),
            None
        );
        for piece in ["{\"command\":", "\"hostname\"}"] {
            assert_eq!(
                steps.tell(TurnEvent::ToolCallDelta {
                    id: "1".into(),
                    input_json_delta: piece.into(),
                }),
                None
            );
        }
        assert_eq!(
            steps.tell(TurnEvent::ToolCallEnd { id: "1".into() }),
            Some(Told::Step {
                id: "1".into(),
                tool: "computer_run".into(),
                input: json!({ "command": "hostname" }),
            })
        );
        assert_eq!(steps.tell(TurnEvent::ToolCallEnd { id: "1".into() }), None);
        let long = "é".repeat(MAX_SHOWN + 10);
        let Some(Told::Done { ok, output, .. }) = steps.tell(TurnEvent::ToolResult {
            id: "1".into(),
            content: long,
            is_error: false,
        }) else {
            panic!("a result is told");
        };
        assert!(ok);
        assert_eq!(output.chars().count(), MAX_SHOWN + 1);
        assert_eq!(
            plain_name("omniget_computer.computer_look"),
            "computer_look"
        );
        assert_eq!(plain_name("WebSearch"), "WebSearch");
    }

    #[test]
    fn a_result_is_shown_as_a_person_would_read_it() {
        for (got, shown) in [
            (
                json!({ "ok": true, "exitCode": 0, "stdout": "hi\n", "stderr": "" }),
                "hi",
            ),
            (
                json!({ "ok": false, "exitCode": 2, "stdout": "one\n", "stderr": "no\n" }),
                "one\nno\nexit 2",
            ),
            (
                json!({ "entries": [{ "name": "a.txt", "kind": "file" }, { "name": "b" }] }),
                "a.txt\nb",
            ),
            (
                json!({ "ok": true, "content": "text of the file" }),
                "text of the file",
            ),
            (json!({ "bytesWritten": 16 }), "{\"bytesWritten\":16}"),
            (json!(["a"]), "[\"a\"]"),
        ] {
            assert_eq!(readable(got.to_string()), shown);
        }
        assert_eq!(
            readable("PEER_OFFLINE: no answer".into()),
            "PEER_OFFLINE: no answer"
        );
    }

    #[test]
    fn a_long_command_shows_how_it_ended() {
        let long = "é".repeat(MAX_SHOWN * 2);
        let shown = short(readable(
            json!({ "exitCode": 1, "stdout": long, "stderr": "broken" }).to_string(),
        ));
        assert!(shown.starts_with('…') && shown.ends_with("é\nbroken\nexit 1"));
        assert_eq!(shown.chars().count(), MAX_SHOWN);
        let exact = "a".repeat(MAX_SHOWN);
        assert_eq!(ending(exact.clone()), exact);
    }

    #[test]
    fn one_request_at_a_time_for_each_computer() {
        let first = begin("pin-helper-1").unwrap();
        {
            let _working = Working {
                pin: "pin-helper-1",
            };
            assert!(begin("pin-helper-1").is_err());
            assert_ne!(begin("pin-helper-2").unwrap(), first);
        }
        assert_eq!(begin("pin-helper-1").unwrap(), first);
        talks().retain(|pin, _| !pin.starts_with("pin-helper-"));
    }
}
