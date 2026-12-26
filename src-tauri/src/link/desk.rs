use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use omniget_core::core::dependencies;
use omniget_core::core::peer::relay::{set_relay, Answer, Relay};
use omniget_link::proto::Stroke;
use omniget_link::service::{Desk, Event, Guest};
use omniget_link::LinkError;
use serde_json::Value;
use tauri::{AppHandle, Emitter};

use super::{errands, guests, ink, windows};

pub const EVENT: &str = "link://event";

pub struct AppDesk(pub AppHandle);

impl Desk for AppDesk {
    fn event(&self, event: Event) {
        match &event {
            Event::Asking { .. } | Event::Offered { .. } => {
                ink::draw(&self.0, 0, None);
                windows::show_guests(&self.0, true);
            }
            Event::Hosting { sessions } => {
                crate::core::awake::set_session("hosting", !sessions.is_empty());
                if !sessions.is_empty() {
                    windows::show_guests(&self.0, false);
                }
            }
            Event::Chat { .. } => windows::show_guests(&self.0, true),
            _ => {}
        }
        guests::note(&event);
        let _ = self.0.emit(EVENT, &event);
    }

    fn video_tool(&self) -> BoxFuture<'static, Option<PathBuf>> {
        Box::pin(async {
            match dependencies::find_tool("ffmpeg").await {
                Some(path) => Some(path),
                None => dependencies::ensure_ffmpeg()
                    .await
                    .map_err(|e| tracing::warn!("[link] no video encoder: {e}"))
                    .ok(),
            }
        })
    }

    fn rpc(
        &self,
        guest: Guest,
        path: String,
        body: Value,
    ) -> BoxFuture<'static, Result<Value, String>> {
        if let Some((area, detail)) = deed(&path, &body) {
            self.event(Event::Activity {
                pin: guest.pin.clone(),
                name: guest.name.clone(),
                area: area.into(),
                detail,
            });
        }
        let app = self.0.clone();
        Box::pin(async move {
            crate::local_bridge::peer_host::answer_link(Some(app), &guest.pin, &path, &body).await
        })
    }

    #[cfg(windows)]
    fn porter(&self) -> Option<PathBuf> {
        omniget_link::fullcontrol::folder()
    }

    fn draw(&self, display: u32, stroke: Option<&Stroke>) {
        if stroke.is_some() && super::running().is_some_and(|s| s.deciding()) {
            return;
        }
        ink::draw(&self.0, display, stroke);
    }
}

fn deed(path: &str, body: &Value) -> Option<(&'static str, String)> {
    let said = |key: &str| body[key].as_str().unwrap_or("").to_string();
    let op = said("op");
    match (path.rsplit('/').next()?, op.as_str()) {
        ("exec", "shell") => Some(("commands", said("command"))),
        ("exec", "read") => Some(("read", said("path"))),
        ("exec", "write") => Some(("wrote", said("path"))),
        ("exec", "clipboard_get" | "clipboard_set") => Some(("clipboard", String::new())),
        ("mcp", "mcp_call") => Some(("tools", said("tool"))),
        ("desktop", _) => Some(("desktop", op)),
        _ => None,
    }
}

struct Agents(AppHandle);

fn plain(e: LinkError) -> String {
    match e.text() {
        "" => e.to_string(),
        text => text.to_string(),
    }
}

impl Relay for Agents {
    fn knows(&self, key: &str) -> Option<(String, String)> {
        let known = super::service(&self.0).ok()?.book.find(key).ok()?;
        Some((known.pin.clone(), known.label().to_string()))
    }

    fn ask(
        &self,
        id: &str,
        path: &str,
        body: Value,
        wait: Duration,
    ) -> BoxFuture<'static, Result<Answer, String>> {
        let (app, id, path) = (self.0.clone(), id.to_string(), path.to_string());
        Box::pin(async move {
            let service = super::service(&app).map_err(plain)?;
            let answer = service.rpc(&id, &path, &body, wait).await.map_err(plain)?;
            Ok(answer.map_err(|text| {
                if text.starts_with('{') {
                    text
                } else {
                    plain(LinkError::told(text))
                }
            }))
        })
    }

    fn errand(
        &self,
        id: &str,
        name: &str,
        args: Value,
    ) -> BoxFuture<'static, Result<Value, String>> {
        let (app, id, name) = (self.0.clone(), id.to_string(), name.to_string());
        Box::pin(async move { errands::run(&app, &id, &name, args).await.map_err(plain) })
    }
}

pub fn answer_agents(app: &AppHandle) {
    set_relay(Arc::new(Agents(app.clone())));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_owner_reads_what_was_done() {
        let of = |path: &str, body: Value| deed(&format!("/remote/api/peer/{path}"), &body);
        assert_eq!(
            of(
                "exec",
                json!({"op": "shell", "command": "npm test", "path": null})
            ),
            Some(("commands", "npm test".into()))
        );
        assert_eq!(
            of(
                "exec",
                json!({"op": "write", "command": null, "path": "C:/a.txt"})
            ),
            Some(("wrote", "C:/a.txt".into()))
        );
        assert_eq!(
            of("exec", json!({"op": "read", "path": "C:/a.txt"})),
            Some(("read", "C:/a.txt".into()))
        );
        assert_eq!(
            of("mcp", json!({"op": "mcp_call", "tool": "download_enqueue"})),
            Some(("tools", "download_enqueue".into()))
        );
        assert_eq!(
            of("desktop", json!({"op": "steps"})),
            Some(("desktop", "steps".into()))
        );
        assert_eq!(of("ping", json!({})), None);
        assert_eq!(of("exec", json!({"op": "info"})), None);
    }
}
