use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures::future::BoxFuture;
use omniget_link::admission::{Prompt, Step};
use omniget_link::proto::{Permissions, ToViewer, AUDIO};
use omniget_link::says;
use omniget_link::viewer::{self, Note, Request, Target, Viewed, ViewedInfo, Window};
use omniget_link::{LinkError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::AppHandle;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

const TYPE_WAIT: Duration = Duration::from_secs(170);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum To {
    Known(String),
    Address(String),
    Offer(String),
}

impl To {
    fn target(&self) -> Target {
        match self {
            Self::Known(pin) => Target::Known(pin.clone()),
            Self::Address(address) => Target::Address(address.clone()),
            Self::Offer(pin) => Target::Offer(pin.clone()),
        }
    }

    fn pin(&self) -> Option<&str> {
        match self {
            Self::Known(pin) | Self::Offer(pin) => Some(pin),
            Self::Address(_) => None,
        }
    }
}

#[derive(Debug, Default)]
struct Attempt {
    cancel: CancellationToken,
    answer: Option<oneshot::Sender<String>>,
}

#[derive(Debug)]
pub struct Seat {
    pub to: To,
    pub name: String,
    pub want: Permissions,
    session: Option<String>,
    attempt: Option<Attempt>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SeatView {
    pub to: To,
    pub name: String,
    pub want: Permissions,
    pub connected: bool,
}

impl Seat {
    pub fn new(to: To, name: String, want: Permissions) -> Self {
        Self {
            to,
            name,
            want,
            session: None,
            attempt: Some(Attempt::default()),
        }
    }

    pub fn for_computer(pin: &str, name: &str) -> Self {
        Self::new(To::Known(pin.into()), name.into(), Permissions::ALL)
    }
}

static SEATS: Mutex<Option<HashMap<String, Seat>>> = Mutex::new(None);

struct Seats(MutexGuard<'static, Option<HashMap<String, Seat>>>);

impl std::ops::Deref for Seats {
    type Target = HashMap<String, Seat>;
    fn deref(&self) -> &Self::Target {
        static NONE: std::sync::LazyLock<HashMap<String, Seat>> =
            std::sync::LazyLock::new(HashMap::new);
        self.0.as_ref().unwrap_or(&NONE)
    }
}

impl std::ops::DerefMut for Seats {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.get_or_insert_with(HashMap::new)
    }
}

fn seats() -> Seats {
    Seats(SEATS.lock().unwrap_or_else(|e| e.into_inner()))
}

fn gone() -> LinkError {
    LinkError::NotFound(says::SESSION_OVER.into())
}

pub fn sit(label: &str, seat: Seat) {
    seats().insert(label.to_string(), seat);
}

pub fn window_for(seat: &Seat) -> Option<String> {
    let pin = seat.to.pin()?;
    seats()
        .iter()
        .find(|(_, s)| s.to.pin() == Some(pin))
        .map(|(label, _)| label.clone())
}

pub fn again(label: &str, seat: Seat) -> bool {
    if viewed(label).is_ok() {
        return false;
    }
    let mut all = seats();
    let Some(old) = all.get_mut(label) else {
        return false;
    };
    let offer = matches!(seat.to, To::Offer(_)) && old.to != seat.to;
    if old.attempt.is_some() && !offer {
        return false;
    }
    old.attempt.get_or_insert_default();
    (old.to, old.want) = (seat.to, seat.want);
    true
}

pub fn view(label: &str) -> Result<SeatView> {
    seats()
        .get(label)
        .map(|seat| SeatView {
            to: seat.to.clone(),
            name: seat.name.clone(),
            want: seat.want,
            connected: seat.session.is_some(),
        })
        .ok_or_else(gone)
}

pub fn viewed(label: &str) -> Result<Arc<Viewed>> {
    let id = seats()
        .get(label)
        .and_then(|seat| seat.session.clone())
        .ok_or_else(gone)?;
    super::running().ok_or_else(gone)?.viewing(&id)
}

pub fn leave(app: &AppHandle, label: &str) {
    let Some(seat) = seats().remove(label) else {
        return;
    };
    if let Some(pin) = seat.to.pin() {
        super::helpers::forget(app, pin);
    }
    if let Some(attempt) = seat.attempt {
        attempt.cancel.cancel();
    }
    crate::core::awake::set_session(label, false);
    let viewing = seat
        .session
        .and_then(|id| super::running()?.viewing(&id).ok());
    if let Some(viewing) = viewing {
        tauri::async_runtime::spawn(async move { viewing.leave().await });
    }
}

pub fn step(label: &str, text: String) -> Result<()> {
    let waiting = seats()
        .get_mut(label)
        .and_then(|seat| seat.attempt.as_mut()?.answer.take())
        .ok_or_else(gone)?;
    waiting.send(text).map_err(|_| gone())
}

pub fn give_up(label: &str) {
    let attempt = seats().get_mut(label).and_then(|s| s.attempt.take());
    if let Some(attempt) = attempt {
        attempt.cancel.cancel();
    }
}

pub struct Lines {
    pub label: String,
    pub says: Channel<Value>,
    pub picture: Channel<InvokeResponseBody>,
    pub sound: Channel<InvokeResponseBody>,
}

fn tell(channel: &Channel<Value>, message: &impl Serialize) {
    if let Ok(value) = serde_json::to_value(message) {
        let _ = channel.send(value);
    }
}

impl Window for Lines {
    fn media(&self, lane: u8, frame: Vec<u8>) {
        let channel = if lane == AUDIO {
            &self.sound
        } else {
            &self.picture
        };
        let _ = channel.send(InvokeResponseBody::Raw(frame));
    }

    fn message(&self, message: &ToViewer) {
        tell(&self.says, message);
    }

    fn note(&self, note: &Note) {
        if matches!(note, Note::Ended { .. }) {
            crate::core::awake::set_session(&self.label, false);
        }
        tell(&self.says, note);
    }
}

struct Asker {
    label: String,
    says: Channel<Value>,
}

impl Prompt for Asker {
    fn step(&self, step: Step) -> BoxFuture<'_, Option<String>> {
        let waits = !matches!(step, Step::Asking { .. });
        let (tx, rx) = oneshot::channel();
        if waits {
            let mut all = seats();
            if let Some(attempt) = all.get_mut(&self.label).and_then(|s| s.attempt.as_mut()) {
                attempt.answer = Some(tx);
            }
        }
        tell(&self.says, &step);
        Box::pin(async move {
            if !waits {
                return None;
            }
            tokio::time::timeout(TYPE_WAIT, rx).await.ok()?.ok()
        })
    }
}

pub async fn connect(app: &AppHandle, password: bool, lines: Lines) -> Result<ViewedInfo> {
    let service = super::service(app)?;
    let label = lines.label.clone();
    let cancel = CancellationToken::new();
    let (request, before) = {
        let mut all = seats();
        let seat = all.get_mut(&label).ok_or_else(gone)?;
        let attempt = Attempt {
            cancel: cancel.clone(),
            answer: None,
        };
        if let Some(old) = seat.attempt.replace(attempt) {
            old.cancel.cancel();
        }
        let request = Request {
            target: seat.to.target(),
            want: seat.want,
            password,
            resume: seat.session.clone(),
        };
        if let Some(pin) = seat.to.pin().map(str::to_string) {
            seat.to = To::Known(pin);
        }
        (request, seat.session.clone())
    };
    if let Some(old) = before.and_then(|id| service.viewing(&id).ok()) {
        old.cut();
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let asker = Asker {
        label: label.clone(),
        says: lines.says.clone(),
    };
    let viewed = tokio::select! {
        done = viewer::connect(&service, request, &asker, Arc::new(lines)) => done,
        () = cancel.cancelled() => return Err(LinkError::Closed),
    };
    let seated = seats()
        .get_mut(&label)
        .filter(|_| !cancel.is_cancelled())
        .map(|seat| {
            seat.attempt = None;
            if let Ok(viewed) = &viewed {
                seat.session = Some(viewed.id.clone());
                seat.to = To::Known(viewed.pin.clone());
                seat.name.clone_from(&viewed.name);
            }
        })
        .is_some();
    let viewed = viewed?;
    if !seated {
        viewed.leave().await;
        return Err(LinkError::Closed);
    }
    crate::core::awake::set_session(&label, true);
    Ok(viewed.about())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_computer_keeps_one_window() {
        sit("computer-view-901", Seat::for_computer("pin-901", "PC"));
        let same = Seat::new(To::Offer("pin-901".into()), "PC".into(), Permissions::VIEW);
        assert_eq!(window_for(&same).as_deref(), Some("computer-view-901"));
        let other = Seat::new(
            To::Address("10.0.0.9".into()),
            String::new(),
            Permissions::ALL,
        );
        assert_eq!(window_for(&other), None);
        assert!(viewed("computer-view-901").is_err());
        assert!(step("computer-view-901", "secret".into()).is_err());
        assert!(view("main").is_err());
        seats().remove("computer-view-901");
    }

    #[test]
    fn opening_again_connects_unless_it_is_already_on_its_way() {
        let label = "computer-view-902";
        let known = |want| Seat::new(To::Known("pin-902".into()), "PC".into(), want);
        let offer = || Seat::new(To::Offer("pin-902".into()), "PC".into(), Permissions::ALL);
        sit(label, known(Permissions::ALL));
        assert!(!again(label, known(Permissions::VIEW)));
        assert!(again(label, offer()));
        assert!(!again(label, offer()));
        give_up(label);
        assert!(again(label, known(Permissions::VIEW)));
        assert_eq!(view(label).unwrap().want, Permissions::VIEW);
        assert!(!again(label, known(Permissions::VIEW)));
        assert!(!again("computer-view-903", offer()));
        seats().remove(label);
    }

    #[test]
    fn the_page_says_where_to_connect() {
        let to: To = serde_json::from_str(r#"{"kind":"address","value":"192.168.0.10"}"#).unwrap();
        assert_eq!(to, To::Address("192.168.0.10".into()));
        assert!(serde_json::from_str::<To>(r#"{"kind":"shell","value":"calc"}"#).is_err());
    }
}
