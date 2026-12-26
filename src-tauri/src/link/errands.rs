use std::sync::Arc;
use std::time::Duration;

use omniget_link::files::{self, Ask, Clash};
use omniget_link::service::Service;
use omniget_link::sync::{Outcome, Preview, ProjectView, SyncRequest, Waiting};
use omniget_link::transfers::{Job, TransferView};
use omniget_link::{says, LinkError, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use tauri::AppHandle;

const MAX_LINES: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Way {
    There,
    Here,
}

#[derive(Debug, Deserialize)]
pub struct Copy {
    pub to: Way,
    pub paths: Vec<String>,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub clash: Option<Clash>,
}

pub fn start_copy(service: &Arc<Service>, pin: &str, ask: Copy) -> Result<String> {
    if ask.paths.is_empty() {
        return Err(LinkError::Invalid("paths is required".into()));
    }
    let clash = ask.clash.unwrap_or_default();
    let job = match ask.to {
        Way::There => Job::Put {
            paths: ask
                .paths
                .iter()
                .map(|p| files::local_path(p))
                .collect::<Result<Vec<_>>>()?,
            into: Some(ask.folder.unwrap_or_else(|| "~/Downloads".into())),
            clash,
        },
        Way::Here => Job::Get {
            paths: Some(ask.paths),
            into: match ask.folder {
                Some(folder) => files::local_path(&folder)?,
                None => dirs::download_dir()
                    .ok_or_else(|| LinkError::NotFound("no Downloads folder".into()))?,
            },
            clash,
            copy: false,
        },
    };
    Ok(service.transfer(pin, job))
}

pub async fn manage(service: &Arc<Service>, pin: Option<&str>, ask: Ask) -> Result<Value> {
    if matches!(ask, Ask::Get { .. } | Ask::GetClip | Ask::Put { .. }) {
        return Err(LinkError::Invalid("start a transfer to copy files".into()));
    }
    let Some(pin) = pin else {
        return files::manage(ask).await;
    };
    let mut conn = service.open_files(pin).await?;
    let answer = files::ask(&mut conn.reader, &mut conn.writer, &ask).await;
    conn.writer.close().await;
    answer
}

pub fn told(transfer: &TransferView) -> Value {
    let done = &transfer.progress;
    json!({
        "transfer": transfer.id,
        "state": transfer.phase,
        "computer": transfer.computer,
        "to": if transfer.receiving { "here" } else { "there" },
        "files": done.files,
        "filesDone": done.files_done,
        "bytes": done.bytes,
        "bytesDone": done.bytes_done,
        "skipped": done.skipped,
        "saved": transfer.results,
        "error": transfer.error,
    })
}

pub async fn finish_copy(
    service: &Arc<Service>,
    id: &str,
    wait: Option<Duration>,
) -> Result<Value> {
    let done = service.finished_transfer(id);
    let finished = match wait {
        None => Some(done.await?),
        Some(limit) => tokio::time::timeout(limit, done).await.ok().transpose()?,
    };
    if let Some(finished) = finished {
        return Ok(told(&finished));
    }
    service
        .transfers()
        .iter()
        .find(|t| t.id == id)
        .map(told)
        .ok_or_else(|| LinkError::NotFound("that transfer is gone".into()))
}

pub async fn projects(service: &Arc<Service>, pin: Option<&str>) -> Result<Vec<ProjectView>> {
    let all = service.clone();
    let mut found = crate::omniget_ipc::spawn_blocking(move || all.projects())
        .await
        .map_err(|e| LinkError::Io(e.to_string()))??;
    found.retain(|p| pin.is_none_or(|pin| p.project.pin == pin));
    Ok(found)
}

pub fn named<'a>(projects: &'a [ProjectView], name: &str) -> Result<&'a ProjectView> {
    let name = name.trim();
    projects
        .iter()
        .find(|p| p.project.id == name)
        .or_else(|| {
            projects
                .iter()
                .find(|p| p.project.name.eq_ignore_ascii_case(name))
        })
        .ok_or_else(|| LinkError::NotFound(says::NO_PROJECT.into()))
}

pub fn described(project: &ProjectView) -> Value {
    json!({
        "id": project.project.id,
        "name": project.project.name,
        "computer": project.computer,
        "online": project.online,
        "here": project.project.local,
        "there": project.project.remote,
        "direction": project.project.direction,
        "live": project.project.live,
        "last": project.project.last,
        "state": project.state,
    })
}

pub fn compared(mut now: Preview) -> Value {
    now.send.truncate(MAX_LINES);
    now.receive.truncate(MAX_LINES);
    now.remove_here.truncate(MAX_LINES);
    now.remove_there.truncate(MAX_LINES);
    now.conflicts.truncate(MAX_LINES);
    now.impossible.truncate(MAX_LINES);
    now.notes_here.truncate(MAX_LINES);
    now.notes_there.truncate(MAX_LINES);
    json!(now)
}

pub async fn sync(service: &Arc<Service>, id: &str, request: SyncRequest) -> Result<Value> {
    let outcome: Outcome = service.sync_project(id, request).await?;
    let conflicts = matches!(outcome.waiting, Some(Waiting::Conflicts { .. }));
    let mut answer = json!(outcome);
    if conflicts {
        let mut lines = service.compare_project(id).await?.conflicts;
        lines.truncate(MAX_LINES);
        answer["conflicts"] = json!(lines);
    }
    if outcome.waiting.is_some() {
        answer["next"] = json!("The person must decide before the rest is synced.");
    }
    Ok(answer)
}

pub async fn run(app: &AppHandle, pin: &str, name: &str, args: Value) -> Result<Value> {
    let service = super::service(app)?;
    match name {
        "copy" => {
            let ask: Copy =
                serde_json::from_value(args).map_err(|e| LinkError::Invalid(e.to_string()))?;
            let id = start_copy(&service, pin, ask)?;
            finish_copy(&service, &id, None).await
        }
        "sync" => {
            let found = projects(&service, Some(pin)).await?;
            match args["project"].as_str().filter(|p| !p.trim().is_empty()) {
                None => Ok(json!({
                    "projects": found.iter().map(described).collect::<Vec<_>>()
                })),
                Some(name) => {
                    let id = named(&found, name)?.project.id.clone();
                    sync(&service, &id, SyncRequest::default()).await
                }
            }
        }
        other => Err(LinkError::Unsupported(format!("unknown errand {other:?}"))),
    }
}
