use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use omniget_link::files::{self, Ask, Clash};
use omniget_link::proto::Permissions;
use omniget_link::service::{ComputerView, Service};
use omniget_link::sync::plan::{Choice, Direction};
use omniget_link::sync::store::Project;
use omniget_link::sync::{HistoryChoice, SyncRequest};
use omniget_link::{net, says, LinkError};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::AppHandle;

use crate::link::errands::{self, Copy, Way};
use crate::link::seats::To;
use crate::link::{self, windows};
use crate::mcp::ToolDef;

pub const TOOLS: &[&str] = &["peer_files", "project_sync"];
const READ_FILE_OPS: &[&str] = &["places", "list", "transfers"];
const ALL_FILE_OPS: &[&str] = &[
    "places",
    "list",
    "transfers",
    "copy",
    "cancel",
    "make_folder",
    "rename",
    "trash",
];
const READ_PROJECT_OPS: &[&str] = &["list", "compare"];
const ALL_PROJECT_OPS: &[&str] = &["list", "compare", "save", "remove", "sync", "stop"];

const DEFAULT_WAIT: u64 = 45;
const MAX_WAIT: u64 = 50;
const DEFAULT_ENTRIES: usize = 200;
const MAX_ENTRIES: usize = 2000;
const MAX_PATHS: usize = 500;
const MAX_CHOICES: usize = 2000;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct FilesAsk {
    op: String,
    peer: Option<String>,
    path: Option<String>,
    name: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
    to: Option<Way>,
    folder: Option<String>,
    clash: Option<Clash>,
    transfer: Option<String>,
    limit: Option<usize>,
    wait_secs: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ProjectAsk {
    op: String,
    project: Option<String>,
    peer: Option<String>,
    here: Option<String>,
    there: Option<String>,
    name: Option<String>,
    direction: Option<Direction>,
    live: Option<bool>,
    env: Option<bool>,
    gitignored: Option<bool>,
    ignore: Option<Vec<String>>,
    #[serde(default)]
    choices: HashMap<String, Choice>,
    all: Option<Choice>,
    deletes: Option<usize>,
    history: Option<HistoryChoice>,
    wait_secs: Option<u64>,
}

fn text(description: &str) -> Value {
    json!({"type": "string", "description": description, "maxLength": 4096})
}

fn flag(description: &str) -> Value {
    json!({"type": "boolean", "description": description})
}

fn one_of(values: &[&str], description: &str) -> Value {
    json!({"type": "string", "enum": values, "description": description})
}

fn wait_secs() -> Value {
    json!({
        "type": "integer",
        "minimum": 0,
        "maximum": MAX_WAIT,
        "description": "Seconds to wait for the end before answering that it is still running (default 45)"
    })
}

pub fn defs(can_write: bool) -> Vec<ToolDef> {
    let (file_ops, project_ops) = if can_write {
        (ALL_FILE_OPS, ALL_PROJECT_OPS)
    } else {
        (READ_FILE_OPS, READ_PROJECT_OPS)
    };
    vec![
        ToolDef {
            name: "peer_files",
            description: "Copy files and folders between this computer and another one on the same network, and list, create, rename or trash there. op=copy with to=there sends paths of this computer; with to=here it brings paths of the other one. It answers when the copy ends, or with a transfer id while it still runs (op=transfers follows it). Nothing is overwritten unless clash=replace, and removed items go to the trash of that computer. Computer names come from peer_manage op=list.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "op": one_of(file_ops, "Operation"),
                    "peer": text("Computer name or id, or 'local' for this one (not for op=copy)"),
                    "path": text("Folder to list, folder to create, or item to rename; ~ is the home folder"),
                    "name": text("New name for op=rename, without the folder"),
                    "paths": {"type": "array", "items": {"type": "string", "maxLength": 4096}, "maxItems": MAX_PATHS, "description": "Files and folders to copy or to move to the trash"},
                    "to": one_of(&["there", "here"], "Direction of op=copy"),
                    "folder": text("Destination folder of op=copy (default: Downloads)"),
                    "clash": one_of(&["keepBoth", "replace", "skip"], "What to do when the name already exists (default keepBoth)"),
                    "transfer": text("Transfer id, for op=transfers and op=cancel"),
                    "limit": {"type": "integer", "minimum": 1, "maximum": MAX_ENTRIES, "description": "Most entries returned by op=list (default 200)"},
                    "waitSecs": wait_secs()
                },
                "required": ["op"],
                "additionalProperties": false
            }),
        },
        ToolDef {
            name: "project_sync",
            description: "Keep a project folder equal on this computer and another one on the same network. Only what changed travels, dependencies and build output stay out, Git history goes along, and replaced files are kept as versions. op=list shows the projects, op=save adds or changes one, op=compare shows what would travel, op=sync does it. When both computers changed a file, or many files would be deleted, the answer has waiting: ask the person and call op=sync again with what they chose (choices, all, deletes, history). Never choose for them.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "op": one_of(project_ops, "Operation"),
                    "project": text("Project name or id from op=list; with op=save it changes that project"),
                    "peer": text("Computer name or id from peer_manage op=list; filters op=list, required to add a project"),
                    "here": text("Project folder on this computer (required to add)"),
                    "there": text("Project folder on the other computer, created when missing (required to add)"),
                    "name": text("Project name (default: the folder name)"),
                    "direction": one_of(&["both", "send", "receive"], "Which way changes travel (default both)"),
                    "live": flag("Sync by itself whenever a file changes"),
                    "env": flag("Also carry .env files, which hold secrets (default false)"),
                    "gitignored": flag("Also carry what .gitignore leaves out, such as private notes and agent instructions (default false)"),
                    "ignore": {"type": "array", "items": {"type": "string", "maxLength": 512}, "minItems": 0, "maxItems": 100, "description": "More patterns to leave out, written as in .gitignore"},
                    "choices": {"type": "object", "additionalProperties": {"type": "string", "enum": ["here", "there", "both"]}, "description": "The person's choice for each file changed on both sides: path to here, there or both"},
                    "all": one_of(&["here", "there", "both"], "The person's choice for every other file changed on both sides"),
                    "deletes": {"type": "integer", "minimum": 0, "description": "How many deletions the person approved, as counted in waiting"},
                    "history": one_of(&["here", "there", "skip"], "The person's choice when the Git history of both sides went separate ways"),
                    "waitSecs": wait_secs()
                },
                "required": ["op"],
                "additionalProperties": false
            }),
        },
    ]
}

pub fn output_schema(name: &str) -> Option<Value> {
    let ty = |t: &str| json!({ "type": t });
    let many = || json!({"type": "array", "items": {"type": "object"}});
    let names = || json!({"type": "array", "items": {"type": "string"}});
    Some(match name {
        "peer_files" => json!({
            "type": "object",
            "properties": {
                "peer": ty("string"),
                "places": many(),
                "separator": ty("string"),
                "path": ty("string"),
                "parent": {"type": ["string", "null"]},
                "entries": many(),
                "total": ty("integer"),
                "truncated": ty("boolean"),
                "transfers": many(),
                "transfer": ty("string"),
                "state": ty("string"),
                "computer": ty("string"),
                "to": ty("string"),
                "files": ty("integer"),
                "filesDone": ty("integer"),
                "bytes": ty("integer"),
                "bytesDone": ty("integer"),
                "skipped": ty("integer"),
                "saved": names(),
                "canceled": ty("boolean"),
                "trashed": ty("integer"),
                "untrusted": ty("boolean")
            }
        }),
        "project_sync" => json!({
            "type": "object",
            "properties": {
                "projects": many(),
                "project": ty("object"),
                "removed": {"type": ["boolean", "integer"]},
                "stopped": ty("boolean"),
                "running": ty("boolean"),
                "totals": ty("object"),
                "send": many(),
                "receive": many(),
                "removeHere": names(),
                "removeThere": names(),
                "conflicts": many(),
                "impossible": names(),
                "manyDeletes": ty("boolean"),
                "sent": ty("integer"),
                "received": ty("integer"),
                "failed": ty("array"),
                "waiting": {"type": ["object", "null"]},
                "next": ty("string"),
                "untrusted": ty("boolean")
            }
        }),
        _ => return None,
    })
}

pub const NEXT_LIST: &str =
    "peer_manage op=list shows the known computers and op=discover the ones nearby";
pub const NEXT_CONNECT: &str = "peer_manage op=connect asks the person at that computer";

pub fn told(e: LinkError) -> String {
    let next = match &e {
        LinkError::NotFound(what) if what.starts_with("no computer named") => NEXT_LIST,
        LinkError::NotAllowed(what) if what == says::NOT_ALLOWED => NEXT_CONNECT,
        _ => return e.to_string(),
    };
    format!("{e}; {next}")
}

fn needed<'a>(value: Option<&'a str>, name: &str, op: &str) -> Result<&'a str, String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .ok_or_else(|| format!("LINK_INVALID: {name} is required for op={op}"))
}

fn waiting(secs: Option<u64>) -> Duration {
    Duration::from_secs(secs.unwrap_or(DEFAULT_WAIT).min(MAX_WAIT))
}

fn is_here(peer: &str) -> bool {
    matches!(peer, "local" | "self")
}

fn marked(mut answer: Value, peer: &str) -> Value {
    answer["peer"] = json!(peer);
    answer["untrusted"] = json!(true);
    answer
}

fn shortened(mut listing: Value, limit: usize) -> Value {
    let Some(entries) = listing.get_mut("entries").and_then(Value::as_array_mut) else {
        return listing;
    };
    let total = entries.len();
    entries.truncate(limit);
    listing["total"] = json!(total);
    if total > limit {
        listing["truncated"] = json!(true);
    }
    listing
}

pub fn described(service: &Service, computer: &ComputerView) -> Value {
    json!({
        "id": computer.pin,
        "name": computer.name,
        "hostname": computer.hostname,
        "os": computer.os,
        "arch": computer.arch,
        "online": computer.online,
        "address": computer.address,
        "connected": service.connected(&computer.pin),
        "access": computer.access,
        "canWake": computer.can_wake,
        "lastSeenMs": computer.last_seen_ms,
        "via": "computers",
    })
}

pub fn known(app: &AppHandle) -> Vec<Value> {
    let Ok(service) = link::service(app) else {
        return Vec::new();
    };
    let mut all = service.computers();
    all.retain(|c| c.known);
    all.iter().map(|c| described(&service, c)).collect()
}

pub async fn nearby(app: &AppHandle, time: Duration) -> Vec<Value> {
    let Ok(service) = link::service(app) else {
        return Vec::new();
    };
    match service.search(time).await {
        Ok(found) => found
            .iter()
            .filter(|c| c.online)
            .map(|c| {
                let mut told = described(&service, c);
                told["known"] = json!(c.known);
                told
            })
            .collect(),
        Err(e) => {
            tracing::warn!("[link] search: {e}");
            Vec::new()
        }
    }
}

pub async fn connect(app: &AppHandle, peer: &str) -> Result<Value, String> {
    let service = link::service(app).map_err(told)?;
    let (to, name) = match service.book.find(peer) {
        Ok(known) => (To::Known(known.pin.clone()), known.label().to_string()),
        Err(missing) => {
            let near = service
                .computers()
                .into_iter()
                .find(|c| c.pin == peer.trim() || c.name.eq_ignore_ascii_case(peer.trim()));
            match near {
                Some(near) => (To::Known(near.pin), near.name),
                None if net::parse_address(peer).is_ok() => {
                    (To::Address(peer.trim().into()), peer.trim().into())
                }
                None => return Err(told(missing)),
            }
        }
    };
    windows::open(app, to, Permissions::ALL).map_err(told)?;
    Ok(json!({
        "opened": true,
        "peer": name,
        "next": "The session window opened on this computer. Unless access is always, the person at the other computer has to accept. peer_manage op=list shows connected once they do.",
    }))
}

pub fn forget(app: &AppHandle, peer: &str) -> Result<bool, String> {
    let service = link::service(app).map_err(told)?;
    match service.book.find(peer) {
        Ok(known) => service.forget(&known.pin).map_err(told),
        Err(LinkError::NotFound(_)) => Ok(false),
        Err(e) => Err(told(e)),
    }
}

pub async fn wake(app: &AppHandle, peer: &str) -> Result<Value, String> {
    let service = link::service(app).map_err(told)?;
    let known = service.book.find(peer).map_err(told)?;
    let (sender, pin) = (service.clone(), known.pin.clone());
    tokio::task::spawn_blocking(move || sender.wake(&pin))
        .await
        .map_err(|e| e.to_string())?
        .map_err(told)?;
    Ok(json!({ "sent": true, "peer": known.label() }))
}

enum Asked {
    Files(FilesAsk),
    Project(ProjectAsk),
}

fn parsed(can_write: bool, name: &str, args: &Value) -> Result<Asked, String> {
    let invalid = |e: serde_json::Error| format!("LINK_INVALID: {e}");
    let args = args.clone();
    let (asked, op, reads) = match name {
        "peer_files" => {
            let ask: FilesAsk = serde_json::from_value(args).map_err(invalid)?;
            let op = ask.op.clone();
            (Asked::Files(ask), op, READ_FILE_OPS)
        }
        "project_sync" => {
            let ask: ProjectAsk = serde_json::from_value(args).map_err(invalid)?;
            let op = ask.op.clone();
            (Asked::Project(ask), op, READ_PROJECT_OPS)
        }
        other => return Err(format!("LINK_INVALID: unknown tool {other:?}")),
    };
    if !can_write && !reads.contains(&op.as_str()) {
        return Err(format!(
            "TOOL_NOT_AUTHORIZED: {name} op={op} requires the peer_write scope"
        ));
    }
    Ok(asked)
}

async fn answered(service: &Arc<Service>, asked: Asked) -> Result<Value, String> {
    match asked {
        Asked::Files(ask) => peer_files(service, ask).await,
        Asked::Project(ask) => project_sync(service, ask).await,
    }
}

pub async fn call(
    app: &AppHandle,
    can_write: bool,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let asked = parsed(can_write, name, args)?;
    answered(&link::service(app).map_err(told)?, asked).await
}

async fn peer_files(service: &Arc<Service>, ask: FilesAsk) -> Result<Value, String> {
    let op = ask.op.as_str();
    let wait = waiting(ask.wait_secs);
    match op {
        "transfers" => {
            return match ask.transfer.as_deref() {
                Some(id) => errands::finish_copy(service, id, Some(wait))
                    .await
                    .map_err(told),
                None => Ok(json!({
                    "transfers": service.transfers().iter().map(errands::told).collect::<Vec<_>>()
                })),
            };
        }
        "cancel" => {
            let id = needed(ask.transfer.as_deref(), "transfer", op)?;
            return Ok(json!({ "canceled": service.cancel_transfer(id) }));
        }
        _ => {}
    }
    let peer = needed(ask.peer.as_deref(), "peer", op)?;
    let far = if is_here(peer) {
        None
    } else {
        Some(service.book.find(peer).map_err(told)?)
    };
    let pin = far.as_ref().map(|c| c.pin.as_str());
    let label = far.as_ref().map_or("local", |c| c.label());
    let request = match op {
        "copy" => {
            let pin = pin.ok_or("LINK_INVALID: op=copy needs another computer in peer")?;
            let copy = Copy {
                to: ask.to.ok_or("LINK_INVALID: to is required for op=copy")?,
                paths: ask.paths,
                folder: ask.folder,
                clash: ask.clash,
            };
            let id = errands::start_copy(service, pin, copy).map_err(told)?;
            return errands::finish_copy(service, &id, Some(wait))
                .await
                .map_err(told);
        }
        "places" => Ask::Places,
        "list" => Ask::List {
            path: ask.path.unwrap_or_else(|| "~".into()),
        },
        "make_folder" => Ask::MakeDir {
            path: needed(ask.path.as_deref(), "path", op)?.into(),
        },
        "rename" => Ask::Rename {
            path: needed(ask.path.as_deref(), "path", op)?.into(),
            to: needed(ask.name.as_deref(), "name", op)?.into(),
        },
        "trash" if ask.paths.is_empty() => {
            return Err("LINK_INVALID: paths is required for op=trash".into())
        }
        "trash" => Ask::Trash { paths: ask.paths },
        other => return Err(format!("LINK_INVALID: unknown peer_files op {other:?}")),
    };
    let answer = errands::manage(service, pin, request).await.map_err(told)?;
    let limit = ask.limit.unwrap_or(DEFAULT_ENTRIES).clamp(1, MAX_ENTRIES);
    Ok(marked(shortened(answer, limit), label))
}

async fn project_sync(service: &Arc<Service>, ask: ProjectAsk) -> Result<Value, String> {
    let op = ask.op.clone();
    let pin = match ask.peer.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(peer) => Some(service.book.find(peer).map_err(told)?.pin),
        None => None,
    };
    let found = errands::projects(service, None).await.map_err(told)?;
    if op == "list" {
        let shown = found
            .iter()
            .filter(|p| pin.as_ref().is_none_or(|pin| p.project.pin == *pin))
            .map(errands::described)
            .collect::<Vec<_>>();
        return Ok(json!({ "projects": shown }));
    }
    let chosen = ask
        .project
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty());
    if op == "save" {
        let start = match chosen {
            Some(name) => errands::named(&found, name).map_err(told)?.project.clone(),
            None => Project::default(),
        };
        let project = changed(start, ask, pin)?;
        let saved = service.save_project(project).await.map_err(told)?;
        return Ok(json!({ "project": errands::described(&saved) }));
    }
    let id = errands::named(&found, needed(chosen, "project", &op)?)
        .map_err(told)?
        .project
        .id
        .clone();
    match op.as_str() {
        "compare" => {
            let now = service.compare_project(&id).await.map_err(told)?;
            let mut answer = errands::compared(now);
            answer["untrusted"] = json!(true);
            Ok(answer)
        }
        "remove" => {
            let removed = service.remove_project(&id).await.map_err(told)?;
            Ok(json!({ "removed": removed }))
        }
        "stop" => Ok(json!({ "stopped": service.stop_sync(&id) })),
        "sync" => {
            if ask.choices.len() > MAX_CHOICES {
                return Err("LINK_INVALID: too many choices; use all for the rest".into());
            }
            let request = SyncRequest {
                choices: ask.choices,
                all: ask.all,
                deletes: ask.deletes,
                history: ask.history,
            };
            let work = {
                let (service, id) = (service.clone(), id.clone());
                tokio::spawn(async move { errands::sync(&service, &id, request).await })
            };
            match tokio::time::timeout(waiting(ask.wait_secs), work).await {
                Ok(done) => {
                    let mut answer = done.map_err(|e| e.to_string())?.map_err(told)?;
                    answer["untrusted"] = json!(true);
                    Ok(answer)
                }
                Err(_) => {
                    let now = service.project(&id).map_err(told)?;
                    Ok(json!({
                        "running": true,
                        "project": errands::described(&now),
                        "next": "Still copying. op=list shows state and last when it ends.",
                    }))
                }
            }
        }
        other => Err(format!("LINK_INVALID: unknown project_sync op {other:?}")),
    }
}

fn changed(mut project: Project, ask: ProjectAsk, pin: Option<String>) -> Result<Project, String> {
    if project.id.is_empty() {
        needed(ask.peer.as_deref(), "peer", "save")?;
        needed(ask.here.as_deref(), "here", "save")?;
        needed(ask.there.as_deref(), "there", "save")?;
    }
    if let Some(pin) = pin {
        project.pin = pin;
    }
    if let Some(here) = ask.here {
        project.local = files::local_path(&here)
            .map_err(told)?
            .display()
            .to_string();
    }
    project.remote = ask.there.unwrap_or(project.remote);
    project.name = ask.name.unwrap_or(project.name);
    project.direction = ask.direction.unwrap_or(project.direction);
    project.live = ask.live.unwrap_or(project.live);
    project.rules.env = ask.env.unwrap_or(project.rules.env);
    project.rules.gitignored = ask.gitignored.unwrap_or(project.rules.gitignored);
    project.rules.extra = ask.ignore.unwrap_or(project.rules.extra);
    Ok(project)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::pair::{desk_and_laptop, Pc};
    use omniget_link::book::Access;
    use std::path::Path;

    async fn tool(pc: &Pc, name: &str, args: Value) -> Result<Value, String> {
        answered(&pc.service, parsed(true, name, &args)?).await
    }

    fn write(path: impl AsRef<Path>, text: &str) {
        std::fs::create_dir_all(path.as_ref().parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: impl AsRef<Path>) -> Option<String> {
        std::fs::read_to_string(path).ok()
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn files_go_and_come_back_through_the_tool() {
        let (desk, laptop) = desk_and_laptop().await;
        let files = |args: Value| tool(&laptop, "peer_files", args);
        let inbox = desk.dir.path().join("inbox");
        let note = laptop.dir.path().join("out/note.txt");
        write(&note, "first");

        files(json!({"op": "make_folder", "peer": "Desk", "path": inbox}))
            .await
            .unwrap();
        let copy = |clash: &str| {
            json!({
                "op": "copy", "peer": "desk", "to": "there",
                "paths": [note], "folder": inbox, "clash": clash
            })
        };
        let sent = files(copy("keepBoth")).await.unwrap();
        assert_eq!(
            (&sent["state"], &sent["files"]),
            (&json!("done"), &json!(1)),
            "{sent}"
        );
        assert_eq!(read(inbox.join("note.txt")).as_deref(), Some("first"));

        write(&note, "second");
        files(copy("keepBoth")).await.unwrap();
        assert_eq!(read(inbox.join("note.txt")).as_deref(), Some("first"));
        files(copy("skip")).await.unwrap();
        assert_eq!(read(inbox.join("note.txt")).as_deref(), Some("first"));
        files(copy("replace")).await.unwrap();
        assert_eq!(read(inbox.join("note.txt")).as_deref(), Some("second"));

        let listed = files(json!({"op": "list", "peer": "Desk", "path": inbox, "limit": 1}))
            .await
            .unwrap();
        assert_eq!(
            (&listed["total"], &listed["truncated"]),
            (&json!(2), &json!(true))
        );
        assert_eq!(
            (&listed["peer"], &listed["untrusted"]),
            (&json!("Desk"), &json!(true))
        );

        let back = laptop.dir.path().join("back");
        let brought = files(json!({
            "op": "copy", "peer": "Desk", "to": "here",
            "paths": [inbox.join("note.txt")], "folder": back
        }))
        .await
        .unwrap();
        assert_eq!(brought["state"], "done", "{brought}");
        assert_eq!(read(back.join("note.txt")).as_deref(), Some("second"));
        let all = files(json!({"op": "transfers"})).await.unwrap();
        assert_eq!(all["transfers"].as_array().unwrap().len(), 5);

        files(json!({
            "op": "rename", "peer": "Desk", "path": inbox.join("note.txt"), "name": "kept.txt"
        }))
        .await
        .unwrap();
        assert_eq!(read(inbox.join("kept.txt")).as_deref(), Some("second"));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn hostile_file_requests_change_nothing() {
        let (desk, laptop) = desk_and_laptop().await;
        let files = |args: Value| tool(&laptop, "peer_files", args);
        let secret = desk.dir.path().join("home/secret.txt");
        write(&secret, "x");
        let outside = desk.dir.path().join("stolen.txt");
        for name in [
            "../stolen.txt",
            "a/../../stolen.txt",
            "..",
            "/etc/stolen",
            "",
        ] {
            let refused = files(json!({
                "op": "rename", "peer": "Desk", "path": secret, "name": name
            }))
            .await;
            assert!(refused.is_err(), "{name:?} was accepted");
        }
        assert!(secret.exists() && !outside.exists());

        let stranger = files(json!({"op": "list", "peer": "Nobody"}))
            .await
            .unwrap_err();
        assert!(stranger.starts_with("LINK_NOT_FOUND"), "{stranger}");
        assert!(stranger.contains("op=list"), "{stranger}");
        for args in [
            json!({"op": "copy", "peer": "local", "to": "there", "paths": [secret]}),
            json!({"op": "copy", "peer": "Desk", "to": "there", "paths": []}),
            json!({"op": "copy", "peer": "Desk", "paths": [secret]}),
            json!({"op": "trash", "peer": "Desk"}),
            json!({"op": "format", "peer": "Desk"}),
        ] {
            assert!(files(args.clone()).await.is_err(), "{args}");
        }

        let reader = |args: Value| parsed(false, "peer_files", &args).err();
        assert!(reader(json!({"op": "list", "peer": "Desk"})).is_none());
        let denied = reader(json!({"op": "trash", "peer": "Desk", "paths": [secret]})).unwrap();
        assert!(denied.starts_with("TOOL_NOT_AUTHORIZED"), "{denied}");

        desk.service
            .book
            .change(&laptop.pin(), |c| c.access = Access::Ask)
            .unwrap();
        let refused = files(json!({"op": "list", "peer": "Desk"}))
            .await
            .unwrap_err();
        assert!(refused.starts_with("LINK_NOT_ALLOWED"), "{refused}");
        assert!(refused.contains("op=connect"), "{refused}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_project_syncs_and_hard_choices_go_back_to_the_person() {
        let (desk, laptop) = desk_and_laptop().await;
        let sync = |args: Value| tool(&laptop, "project_sync", args);
        let here = laptop.dir.path().join("work/site");
        let there = desk.dir.path().join("Projects/site");
        write(here.join("a.txt"), "one");
        write(here.join(".env"), "KEY=1");

        let saved = sync(json!({"op": "save", "peer": "Desk", "here": here, "there": there}))
            .await
            .unwrap();
        assert_eq!(saved["project"]["name"], "site");
        assert_eq!(saved["project"]["computer"], "Desk");
        let first = sync(json!({"op": "compare", "project": "site"}))
            .await
            .unwrap();
        assert_eq!(first["send"].as_array().unwrap().len(), 1, "{first}");
        assert!(!there.join("a.txt").exists(), "comparing must not copy");
        let done = sync(json!({"op": "sync", "project": "Site"}))
            .await
            .unwrap();
        assert_eq!(
            (&done["sent"], &done["waiting"]),
            (&json!(1), &Value::Null),
            "{done}"
        );
        assert_eq!(read(there.join("a.txt")).as_deref(), Some("one"));
        assert!(
            !there.join(".env").exists(),
            "secrets stay unless asked for"
        );

        write(here.join("a.txt"), "mine");
        write(there.join("a.txt"), "theirs");
        let stuck = sync(json!({"op": "sync", "project": "site"}))
            .await
            .unwrap();
        assert_eq!(stuck["waiting"]["count"], 1, "{stuck}");
        assert_eq!(stuck["conflicts"].as_array().unwrap().len(), 1);
        assert!(stuck["next"].as_str().unwrap().contains("person"));
        assert_eq!(read(here.join("a.txt")).as_deref(), Some("mine"));
        assert_eq!(read(there.join("a.txt")).as_deref(), Some("theirs"));

        for choices in [
            json!({"../../b.txt": "here"}),
            json!({"/etc/hosts": "there"}),
        ] {
            let same = sync(json!({"op": "sync", "project": "site", "choices": choices}))
                .await
                .unwrap();
            assert_eq!(same["waiting"]["count"], 1, "{same}");
        }
        let settled = sync(json!({
            "op": "sync", "project": "site", "choices": {"a.txt": "here"}
        }))
        .await
        .unwrap();
        assert_eq!(settled["waiting"], Value::Null, "{settled}");
        assert_eq!(read(there.join("a.txt")).as_deref(), Some("mine"));

        for op in ["save", "remove", "sync", "stop"] {
            let denied = parsed(false, "project_sync", &json!({"op": op, "project": "site"}));
            assert!(
                denied.err().unwrap().starts_with("TOOL_NOT_AUTHORIZED"),
                "{op}"
            );
        }
        let gone = sync(json!({"op": "remove", "project": "site"}))
            .await
            .unwrap();
        assert_eq!(gone["removed"], json!(true), "{gone}");
        assert_eq!(read(there.join("a.txt")).as_deref(), Some("mine"));
        assert!(sync(json!({"op": "sync", "project": "site"}))
            .await
            .is_err());
    }

    fn asked(args: Value) -> ProjectAsk {
        serde_json::from_value(args).unwrap()
    }

    #[test]
    fn a_new_project_needs_both_folders_and_a_computer() {
        let missing = |args: Value| changed(Project::default(), asked(args), None).unwrap_err();
        assert!(missing(json!({"op": "save"})).contains("peer"));
        assert!(missing(json!({"op": "save", "peer": "Desk"})).contains("here"));
        assert!(missing(json!({"op": "save", "peer": "Desk", "here": "~/a"})).contains("there"));
        let made = changed(
            Project::default(),
            asked(json!({
                "op": "save", "peer": "Desk", "here": "~/a", "there": "C:/a",
                "direction": "send", "ignore": ["*.log"]
            })),
            Some("sha256/x".into()),
        )
        .unwrap();
        assert_eq!(made.pin, "sha256/x");
        assert_eq!(made.remote, "C:/a");
        assert_eq!(made.direction, Direction::Send);
        assert!(!made.rules.env, "secrets stay out unless asked for");
        assert!(!made.rules.gitignored, "private notes stay out as well");
        assert_eq!(made.rules.extra, vec!["*.log"]);
    }

    #[test]
    fn changing_a_project_keeps_what_was_not_mentioned() {
        let before = Project {
            id: "1".into(),
            name: "site".into(),
            local: "/a".into(),
            pin: "sha256/x".into(),
            remote: "C:/a".into(),
            direction: Direction::Receive,
            ..Project::default()
        };
        let after = changed(
            before.clone(),
            asked(json!({"op": "save", "project": "site", "live": true})),
            None,
        )
        .unwrap();
        assert_eq!(
            after,
            Project {
                live: true,
                ..before
            }
        );
    }

    #[test]
    fn long_listings_are_cut_and_say_so() {
        let all =
            json!({"entries": [{"name": "a"}, {"name": "b"}, {"name": "c"}], "truncated": false});
        let cut = shortened(all.clone(), 2);
        assert_eq!(cut["entries"].as_array().unwrap().len(), 2);
        assert_eq!(
            (&cut["total"], &cut["truncated"]),
            (&json!(3), &json!(true))
        );
        assert_eq!(shortened(all, 3)["truncated"], json!(false));
        assert_eq!(shortened(json!({"path": "/a"}), 1), json!({"path": "/a"}));
    }

    #[test]
    fn a_refusal_says_what_to_do_next() {
        let refused = told(LinkError::NotAllowed(says::NOT_ALLOWED.into()));
        assert!(refused.starts_with("LINK_NOT_ALLOWED: "), "{refused}");
        assert!(refused.contains("op=connect"), "{refused}");
        let unknown = told(LinkError::NotFound("no computer named \"x\"".into()));
        assert!(unknown.contains("op=list"), "{unknown}");
        let folder = told(LinkError::NotAllowed("no permission to open /x".into()));
        assert!(!folder.contains("op="), "{folder}");
    }

    #[test]
    fn arguments_outside_the_schema_are_refused() {
        let bad = [
            json!({"op": "copy", "to": "elsewhere"}),
            json!({"op": "copy", "clash": "destroy"}),
            json!({"op": "list", "sudo": true}),
        ];
        for args in bad {
            assert!(
                serde_json::from_value::<FilesAsk>(args.clone()).is_err(),
                "{args}"
            );
        }
        let bad = json!({"op": "sync", "choices": {"a.txt": "delete"}});
        assert!(serde_json::from_value::<ProjectAsk>(bad).is_err());
    }
}
