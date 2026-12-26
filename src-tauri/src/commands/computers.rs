use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use omniget_core::core::desktop::{self, input};
use omniget_link::admission;
use omniget_link::book::{Access, Settings, Visit};
use omniget_link::clips::{self, Content};
use omniget_link::files::{self, Ask, Clash};
use omniget_link::net;
use omniget_link::paper;
use omniget_link::proto::{Permissions, ToHost};
use omniget_link::service::{Decision, Service};
use omniget_link::sync::store::Project;
use omniget_link::sync::{Outcome, Preview, ProjectView, SyncRequest};
use omniget_link::transfers::{Job, TransferView, TunnelView};
use omniget_link::viewer::ViewedInfo;
use omniget_link::{says, LinkError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::ipc::{Channel, InvokeBody, InvokeResponseBody, Request};
use tauri::{AppHandle, Webview};

use crate::link::seats::{self, Lines, SeatView, To};
use crate::link::{self, errands, guests, helpers, ink, windows};
use crate::local_bridge::peer_host;

const MAX_SHOT: usize = 64 * 1024 * 1024;
const HANDS_OFF: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Serialize)]
pub struct Fault {
    code: &'static str,
    key: Option<String>,
    message: String,
}

impl From<LinkError> for Fault {
    fn from(e: LinkError) -> Self {
        Self {
            code: e.code(),
            key: e.key(),
            message: e.text().to_string(),
        }
    }
}

type Answered<T> = Result<T, Fault>;

fn service(app: &AppHandle) -> Answered<Arc<Service>> {
    Ok(link::service(app)?)
}

fn only_here() -> Answered<()> {
    if input::pressed_within(HANDS_OFF) {
        return Err(LinkError::NotAllowed(says::ONLY_HERE.into()).into());
    }
    Ok(())
}

fn only_here_if(more: bool) -> Answered<()> {
    if more {
        only_here()?;
    }
    Ok(())
}

fn gives_more(before: Permissions, after: Permissions) -> bool {
    after.without(before) != Permissions::NONE
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Changes {
    available: Option<bool>,
    name: Option<String>,
    permissions: Option<Permissions>,
    idle_minutes: Option<u32>,
    lock_when_done: Option<bool>,
}

impl Changes {
    fn opens(&self, now: &Settings) -> bool {
        self.available == Some(true)
            || self.lock_when_done == Some(false)
            || self
                .permissions
                .is_some_and(|p| gives_more(now.permissions, p))
            || self
                .idle_minutes
                .is_some_and(|m| m == 0 || m > now.idle_minutes)
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct ComputerChanges {
    name: Option<String>,
    favorite: Option<bool>,
    access: Option<Access>,
    permissions: Option<Permissions>,
}

impl ComputerChanges {
    fn opens(&self, access: Access, permissions: Permissions) -> bool {
        self.name.is_some()
            || self
                .access
                .is_some_and(|new| new != access && new != Access::Never)
            || self
                .permissions
                .is_some_and(|new| gives_more(permissions, new))
    }
}

async fn state(service: &Arc<Service>) -> Value {
    let settings = service.book.settings();
    json!({
        "me": service.card(),
        "addresses": net::my_addresses(),
        "port": service.port().await,
        "halted": service.halted(),
        "keptOut": service.kept_out(),
        "settings": {
            "available": settings.available,
            "name": settings.name,
            "permissions": settings.permissions,
            "idleMinutes": settings.idle_minutes,
            "lockWhenDone": settings.lock_when_done,
            "hasPassword": settings.password.is_some(),
            "hasCode": settings.code_secret.is_some(),
        },
        "computers": service.computers(),
        "fullControl": service.full_control(),
        "asking": service.asking(),
        "hosting": service.hosting(),
        "desktop": desktop::permissions_cached().await,
    })
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_sentences() -> HashMap<&'static str, String> {
    says::sentences()
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_state(app: AppHandle) -> Answered<Value> {
    Ok(state(&service(&app)?).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_look(app: AppHandle, on: bool) -> Answered<Value> {
    let service = service(&app)?;
    service.look(on).await?;
    Ok(state(&service).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_settings(app: AppHandle, changes: Changes) -> Answered<Value> {
    let service = service(&app)?;
    only_here_if(changes.opens(&service.book.settings()))?;
    if let Some(name) = changes.name {
        service.rename_me(Some(name))?;
    }
    service.book.write(|c| {
        let s = &mut c.settings;
        s.available = changes.available.unwrap_or(s.available);
        s.permissions = changes.permissions.unwrap_or(s.permissions);
        s.idle_minutes = changes.idle_minutes.unwrap_or(s.idle_minutes).min(1440);
        s.lock_when_done = changes.lock_when_done.unwrap_or(s.lock_when_done);
        Ok(())
    })?;
    service.settle().await?;
    Ok(state(&service).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_password(app: AppHandle, password: Option<String>) -> Answered<Value> {
    let service = service(&app)?;
    only_here_if(password.is_some())?;
    let (book, text) = (service.clone(), password);
    blocking(move || book.book.set_password(text.as_deref())).await??;
    Ok(state(&service).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_code_new(app: AppHandle) -> Answered<Value> {
    let name = service(&app)?.card().name;
    let secret = admission::new_code_secret()?;
    let uri = format!(
        "otpauth://totp/OmniGet:{}?secret={secret}&issuer=OmniGet",
        urlencoding::encode(&name)
    );
    let picture = crate::local_bridge_remote::render_qr(&uri).map_err(LinkError::Io)?;
    Ok(json!({ "secret": secret, "picture": picture }))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_code_set(
    app: AppHandle,
    secret: Option<String>,
    code: Option<String>,
) -> Answered<Value> {
    let service = service(&app)?;
    only_here()?;
    if let Some(secret) = &secret {
        if service.book.settings().password.is_none() {
            return Err(LinkError::Invalid(says::PASSWORD_FIRST.into()).into());
        }
        if !admission::code_matches(secret, code.as_deref().unwrap_or("")) {
            return Err(LinkError::Refused(says::WRONG_CODE.into()).into());
        }
    }
    service.book.write(|c| {
        c.settings.code_secret = secret;
        Ok(())
    })?;
    Ok(state(&service).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_change(app: AppHandle, pin: String, changes: ComputerChanges) -> Answered<Value> {
    let service = service(&app)?;
    let (access, permissions) = service.book.standing(&pin);
    only_here_if(changes.opens(access, permissions))?;
    service.book.change(&pin, |c| {
        if let Some(name) = changes.name {
            let name = name.trim().chars().take(64).collect::<String>();
            c.alias = Some(name).filter(|n| !n.is_empty() && *n != c.name);
        }
        c.favorite = changes.favorite.unwrap_or(c.favorite);
        c.access = changes.access.unwrap_or(c.access);
        c.permissions = changes.permissions.unwrap_or(c.permissions);
    })?;
    if changes.access == Some(Access::Never) {
        service.send_away(&pin);
    } else if changes.access.is_some() || changes.permissions.is_some() {
        service.withdraw(&pin);
    }
    Ok(state(&service).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_forget(app: AppHandle, pin: String) -> Answered<Value> {
    let service = service(&app)?;
    only_here_if(service.book.standing(&pin).0 == Access::Never)?;
    service.forget(&pin)?;
    Ok(state(&service).await)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_full_control(
    app: AppHandle,
    pins: Option<Vec<String>>,
    language: String,
) -> Answered<Value> {
    let service = service(&app)?;
    let open = match pins {
        Some(pins) => {
            only_here()?;
            service.turn_full_control_on(&pins, &language).await?
        }
        None => {
            service.turn_full_control_off().await?;
            true
        }
    };
    let mut now = state(&service).await;
    now["behindFirewall"] = json!(!open);
    Ok(now)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_history(app: AppHandle, clear: Option<bool>) -> Answered<Vec<Visit>> {
    let service = service(&app)?;
    if clear == Some(true) {
        only_here()?;
        service.book.write(|c| {
            c.history.retain(|v| v.ended_ms.is_none());
            Ok(())
        })?;
    }
    Ok(service
        .book
        .read(|c| c.history.iter().rev().cloned().collect()))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_answer(app: AppHandle, id: String, decision: Decision) -> Answered<bool> {
    let service = service(&app)?;
    only_here_if(decision.allow)?;
    let refused = !decision.allow && service.take_offer(&id).is_some();
    Ok(refused || service.answer(&id, decision))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_kick(app: AppHandle, session: Option<String>) -> Answered<usize> {
    Ok(service(&app)?.kick(session.as_deref()))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_grant(
    app: AppHandle,
    session: String,
    permissions: Permissions,
) -> Answered<Value> {
    let service = service(&app)?;
    let before = service.hosting().into_iter().find(|h| h.id == session);
    only_here_if(before.is_some_and(|h| gives_more(h.grant, permissions)))?;
    service.regrant(&session, permissions);
    Ok(json!(service.hosting()))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_say(app: AppHandle, session: String, text: String) -> Answered<Value> {
    let service = service(&app)?;
    let hosted = service
        .hosted_now()
        .into_iter()
        .find(|h| h.id == session)
        .ok_or_else(|| LinkError::NotFound(says::SESSION_OVER.into()))?;
    hosted.say(&text).await?;
    guests::said(&session, &text);
    Ok(json!(guests::lines(&session)))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_guests(app: AppHandle, height: Option<f64>) -> Answered<Value> {
    let service = service(&app)?;
    match height {
        Some(height) => windows::fit_guests(&app, height),
        None => windows::show_guests(&app, false),
    }
    let hosting = service.hosting();
    let talk: serde_json::Map<String, Value> = hosting
        .iter()
        .map(|h| (h.id.clone(), json!(guests::lines(&h.id))))
        .collect();
    Ok(json!({
        "asking": service.asking(),
        "offers": service.offered(),
        "hosting": hosting,
        "talk": talk,
        "deeds": guests::deeds(),
        "halted": service.halted(),
    }))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_halt(app: AppHandle, on: bool) -> Answered<bool> {
    service(&app)?;
    only_here_if(!on)?;
    Ok(peer_host::set_kill_switch(Some(&app), on))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_ink() -> ink::Drawing {
    ink::now()
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_open(app: AppHandle, to: To, want: Permissions) -> Answered<()> {
    Ok(windows::open(&app, to, want)?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_seat(webview: Webview) -> Answered<SeatView> {
    Ok(seats::view(webview.label())?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_connect(
    app: AppHandle,
    webview: Webview,
    password: bool,
    says: Channel<Value>,
    picture: Channel<InvokeResponseBody>,
    sound: Channel<InvokeResponseBody>,
) -> Answered<ViewedInfo> {
    let lines = Lines {
        label: webview.label().to_string(),
        says,
        picture,
        sound,
    };
    Ok(seats::connect(&app, password, lines).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_step(webview: Webview, text: Option<String>) -> Answered<()> {
    match text {
        Some(text) => Ok(seats::step(webview.label(), text)?),
        None => {
            seats::give_up(webview.label());
            Ok(())
        }
    }
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_tell(webview: Webview, messages: Vec<ToHost>) -> Answered<()> {
    let viewed = seats::viewed(webview.label())?;
    for message in &messages {
        viewed.tell(message).await?;
    }
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_focus(webview: Webview, on: bool, clipboard: bool) -> Answered<()> {
    let viewed = seats::viewed(webview.label())?;
    viewed.sync_clipboard(clipboard)?;
    viewed.focus(on);
    Ok(())
}

fn keep_in(folder: Option<PathBuf>, name: &str, ending: &str) -> Answered<PathBuf> {
    let folder = folder
        .ok_or_else(|| LinkError::NotFound("no folder to save in".into()))?
        .join("OmniGet");
    std::fs::create_dir_all(&folder).map_err(LinkError::from)?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
    let file = sanitize_filename::sanitize(format!("{name} {stamp}.{ending}"));
    Ok(folder.join(file))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_record(app: AppHandle, webview: Webview, on: bool) -> Answered<String> {
    let viewed = seats::viewed(webview.label())?;
    let path = if on {
        let path = keep_in(
            dirs::video_dir().or_else(dirs::download_dir),
            &viewed.name,
            "mp4",
        )?;
        viewed.record(path.clone())?;
        path
    } else {
        let _ = service(&app)?;
        let ffmpeg = omniget_core::core::dependencies::find_tool("ffmpeg").await;
        viewed.stop_recording(ffmpeg.as_deref()).await?
    };
    Ok(path.display().to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_shot(webview: Webview, request: Request<'_>) -> Answered<String> {
    let viewed = seats::viewed(webview.label())?;
    let png = match request.body() {
        InvokeBody::Raw(png) if png.starts_with(b"\x89PNG") && png.len() <= MAX_SHOT => png.clone(),
        _ => return Err(LinkError::Invalid("a picture is required".into()).into()),
    };
    let path = keep_in(
        dirs::picture_dir().or_else(dirs::download_dir),
        &viewed.name,
        "png",
    )?;
    let to = path.clone();
    blocking(move || std::fs::write(to, png))
        .await?
        .map_err(LinkError::from)?;
    Ok(path.display().to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_leave(app: AppHandle, webview: Webview) -> Answered<()> {
    let label = webview.label().to_string();
    seats::leave(&app, &label);
    windows::close(&app, &label);
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_switch(app: AppHandle, webview: Webview) -> Answered<()> {
    let viewed = seats::viewed(webview.label())?;
    only_here()?;
    let service = service(&app)?;
    service.give_pass(&viewed.pin, service.book.settings().permissions);
    viewed.tell(&ToHost::SwitchSides).await?;
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_paste_files(app: AppHandle, webview: Webview) -> Answered<Option<String>> {
    let viewed = seats::viewed(webview.label())?;
    let copied = blocking(clips::read).await??;
    let Some(Content::Files(paths)) = copied else {
        return Ok(None);
    };
    let job = Job::Put {
        paths,
        into: None,
        clash: Clash::KeepBoth,
    };
    Ok(Some(service(&app)?.transfer(&viewed.pin, job)))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_files(app: AppHandle, pin: String) -> Answered<()> {
    let known = service(&app)?
        .book
        .get(&pin)
        .ok_or_else(|| LinkError::NotFound(says::CHOOSE_COMPUTER.into()))?;
    windows::open_files(&app, &pin, known.label());
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_manage(app: AppHandle, pin: Option<String>, ask: Ask) -> Answered<Value> {
    Ok(errands::manage(&service(&app)?, pin.as_deref(), ask).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_get(
    app: AppHandle,
    pin: String,
    paths: Option<Vec<String>>,
    into: Option<String>,
    clash: Option<Clash>,
) -> Answered<String> {
    let service = service(&app)?;
    let copy = paths.is_none();
    let into = match into {
        Some(path) => files::local_path(&path)?,
        None if copy => files::clipboard_folder(),
        None => {
            dirs::download_dir().ok_or_else(|| LinkError::NotFound("no Downloads folder".into()))?
        }
    };
    let job = Job::Get {
        paths,
        into,
        clash: clash.unwrap_or_default(),
        copy,
    };
    Ok(service.transfer(&pin, job))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_put(
    app: AppHandle,
    pin: String,
    paths: Vec<String>,
    into: String,
    clash: Option<Clash>,
) -> Answered<String> {
    let service = service(&app)?;
    let paths = paths
        .iter()
        .map(|p| files::local_path(p))
        .collect::<Result<Vec<_>, _>>()?;
    let job = Job::Put {
        paths,
        into: Some(into),
        clash: clash.unwrap_or_default(),
    };
    Ok(service.transfer(&pin, job))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_transfers(app: AppHandle, clear: Option<bool>) -> Answered<Vec<TransferView>> {
    let service = service(&app)?;
    if clear == Some(true) {
        service.forget_transfers();
    }
    Ok(service.transfers())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_transfer_cancel(app: AppHandle, id: String) -> Answered<bool> {
    Ok(service(&app)?.cancel_transfer(&id))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_print(app: AppHandle, pin: String, path: String) -> Answered<()> {
    let service = service(&app)?;
    let asked = path.rsplit(['/', '\\']).next().unwrap_or("").to_string();
    paper::accepts(&asked)?;
    let job = Job::Get {
        paths: Some(vec![path]),
        into: files::clipboard_folder(),
        clash: Clash::KeepBoth,
        copy: false,
    };
    let id = service.transfer(&pin, job);
    let done = service.finished_transfer(&id).await?;
    if let Some(error) = done.error {
        return Err(LinkError::told(error).into());
    }
    let file = done
        .results
        .into_iter()
        .map(PathBuf::from)
        .find(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_str() == Some(&asked)))
        .ok_or_else(|| LinkError::Invalid(says::ONLY_FILES.into()))?;
    blocking(move || paper::print(&file)).await??;
    Ok(())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_tunnels(app: AppHandle) -> Answered<Vec<TunnelView>> {
    Ok(service(&app)?.tunnels())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_tunnel_open(
    app: AppHandle,
    pin: String,
    local_port: u16,
    host: String,
    port: u16,
) -> Answered<TunnelView> {
    Ok(service(&app)?
        .open_port(&pin, local_port, host.trim(), port)
        .await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_tunnel_close(app: AppHandle, id: String) -> Answered<bool> {
    Ok(service(&app)?.close_port(&id))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_wake(app: AppHandle, pin: String) -> Answered<()> {
    let service = service(&app)?;
    Ok(blocking(move || service.wake(&pin)).await??)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_offer(app: AppHandle, pin: String) -> Answered<()> {
    let service = service(&app)?;
    only_here()?;
    Ok(service.offer(&pin).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_projects(app: AppHandle) -> Answered<Vec<ProjectView>> {
    let service = service(&app)?;
    Ok(blocking(move || service.projects()).await??)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_project_save(app: AppHandle, project: Project) -> Answered<ProjectView> {
    Ok(service(&app)?.save_project(project).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_project_remove(app: AppHandle, id: String) -> Answered<bool> {
    Ok(service(&app)?.remove_project(&id).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_project_compare(app: AppHandle, id: String) -> Answered<Preview> {
    Ok(service(&app)?.compare_project(&id).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_project_sync(
    app: AppHandle,
    id: String,
    request: SyncRequest,
) -> Answered<Outcome> {
    Ok(service(&app)?.sync_project(&id, request).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_project_stop(app: AppHandle, id: String) -> Answered<bool> {
    Ok(service(&app)?.stop_sync(&id))
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_project_versions(app: AppHandle, id: String) -> Answered<String> {
    let folder = service(&app)?.versions_of(&id)?;
    std::fs::create_dir_all(&folder).map_err(LinkError::from)?;
    Ok(folder.display().to_string())
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_ai(app: AppHandle) -> Vec<helpers::Helper> {
    helpers::list(&app)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_ai_ask(
    app: AppHandle,
    pin: String,
    helper: String,
    text: String,
    careful: bool,
    says: Channel<helpers::Told>,
) -> Answered<()> {
    Ok(helpers::ask(&app, &pin, &helper, &text, careful, &says).await?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_ai_answer(app: AppHandle, pin: String, id: String, allow: bool) -> Answered<()> {
    Ok(helpers::answer(&app, &pin, &id, allow)?)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_ai_stop(app: AppHandle, pin: String) -> bool {
    helpers::stop(&app, &pin)
}

#[tauri::command(root = "omniget_ipc")]
pub async fn link_ai_forget(app: AppHandle, pin: String) {
    helpers::forget(&app, &pin);
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Answered<T> {
    crate::omniget_ipc::spawn_blocking(work)
        .await
        .map_err(|e| LinkError::Io(e.to_string()).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEES: Permissions = Permissions::VIEW;

    fn settings(changes: Value) -> Changes {
        serde_json::from_value(changes).unwrap()
    }

    fn computer(changes: Value) -> ComputerChanges {
        serde_json::from_value(changes).unwrap()
    }

    #[test]
    fn only_what_opens_this_computer_needs_someone_at_it() {
        let now = Settings {
            permissions: SEES,
            idle_minutes: 30,
            ..Settings::default()
        };
        for opens in [
            json!({ "available": true }),
            json!({ "permissions": Permissions::ALL }),
            json!({ "idleMinutes": 0 }),
            json!({ "idleMinutes": 60 }),
            json!({ "lockWhenDone": false }),
        ] {
            assert!(settings(opens.clone()).opens(&now), "{opens}");
        }
        for closes in [
            json!({ "available": false }),
            json!({ "permissions": Permissions::NONE }),
            json!({ "idleMinutes": 5 }),
            json!({ "lockWhenDone": true, "name": "PC" }),
        ] {
            assert!(!settings(closes.clone()).opens(&now), "{closes}");
        }
        for opens in [
            json!({ "access": "always" }),
            json!({ "permissions": Permissions::ALL }),
            json!({ "name": "My laptop" }),
        ] {
            assert!(computer(opens.clone()).opens(Access::Ask, SEES), "{opens}");
        }
        assert!(computer(json!({ "access": "ask" })).opens(Access::Never, SEES));
        for closes in [
            json!({ "access": "never" }),
            json!({ "access": "ask", "permissions": SEES }),
            json!({ "favorite": true }),
        ] {
            assert!(
                !computer(closes.clone()).opens(Access::Ask, SEES),
                "{closes}"
            );
        }
    }

    #[tokio::test]
    async fn a_remote_hand_cannot_open_this_computer() {
        only_here_if(false).unwrap();
        let nothing = json!({ "op": "act", "action": "set_value", "ref": "gone" });
        assert!(desktop::dispatch_json(&nothing).await.is_err());
        only_here_if(false).unwrap();
        let refused = only_here_if(true).unwrap_err();
        assert_eq!(refused.key.as_deref(), Some("only_here"));
    }
}
