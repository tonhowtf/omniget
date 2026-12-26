use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::admission::{enter, Admitted, Prompt};
use crate::book::{now_ms, Computer, Visit};
use crate::clips::{self, Content};
use crate::error::{LinkError, Result};
use crate::fullcontrol::door::{self, Arrival, Beside, Side, Took};
use crate::outbox::{outbox, Outbox};
use crate::proto::{Clip, HostInfo, Open, Permissions, ToHost, ToViewer, AUDIO, BLOB, JSON, VIDEO};
use crate::record::Recorder;
use crate::says;
use crate::service::Service;
use crate::video::{Head, CONFIG};
use crate::wire::{Conn, FrameReader};

const PING: Duration = Duration::from_secs(4);
const SILENT: Duration = Duration::from_secs(25);

#[derive(Debug, Clone)]
pub enum Target {
    Known(String),
    Address(String),
    Offer(String),
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "t", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Note {
    Latency {
        ms: u32,
    },
    Recorded {
        path: String,
    },
    RecordingFailed {
        reason: String,
    },
    Ended {
        reason: String,
        key: Option<String>,
        again: bool,
    },
}

pub trait Window: Send + Sync + 'static {
    fn media(&self, lane: u8, frame: Vec<u8>);
    fn message(&self, message: &ToViewer);
    fn note(&self, note: &Note);
}

pub struct Viewed {
    pub id: String,
    pub pin: String,
    pub name: String,
    pub info: HostInfo,
    started_ms: i64,
    grant: RwLock<Permissions>,
    pub(crate) outbox: Outbox,
    pub(crate) over: CancellationToken,
    pub(crate) beside: Beside,
    left: AtomicBool,
    reason: OnceLock<String>,
    clip: Mutex<Option<clips::Watch>>,
    config: Mutex<Option<Vec<u8>>>,
    recorder: Mutex<Option<Recorder>>,
    ping: Mutex<Option<(u32, Instant)>>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewedInfo {
    pub id: String,
    pub pin: String,
    pub name: String,
    pub grant: Permissions,
    pub info: HostInfo,
    pub alone: bool,
}

impl Viewed {
    pub fn about(&self) -> ViewedInfo {
        ViewedInfo {
            id: self.id.clone(),
            pin: self.pin.clone(),
            name: self.name.clone(),
            grant: self.grant(),
            info: self.info.clone(),
            alone: self.alone(),
        }
    }

    pub fn alone(&self) -> bool {
        self.beside.main() == Side::Door
    }

    pub fn grant(&self) -> Permissions {
        *self.grant.read().unwrap_or_else(|e| e.into_inner())
    }

    pub async fn tell(&self, message: &ToHost) -> Result<()> {
        match self.beside.sort(message)? {
            Some(message) => self.outbox.json(&*message).await,
            None => Ok(()),
        }
    }

    pub fn tell_now(&self, message: &ToHost) -> Result<()> {
        match self.beside.sort(message)? {
            Some(message) => self.outbox.json_now(&*message),
            None => Ok(()),
        }
    }

    pub async fn leave(&self) {
        self.left.store(true, Ordering::Relaxed);
        let _ = self.outbox.json(&ToHost::Bye).await;
        let over = self.over.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            over.cancel();
        });
    }

    pub fn cut(&self) {
        self.over.cancel();
    }

    pub fn focus(&self, on: bool) {
        if let Some(clip) = &*self.clip.lock().unwrap_or_else(|e| e.into_inner()) {
            clip.pause(!on);
        }
    }

    pub fn sync_clipboard(self: &Arc<Self>, on: bool) -> Result<()> {
        let mut clip = self.clip.lock().unwrap_or_else(|e| e.into_inner());
        if !on || !self.grant().clipboard {
            *clip = None;
            return Ok(());
        }
        if clip.is_some() {
            return Ok(());
        }
        let (outbox, over) = (self.outbox.clone(), self.over.clone());
        let handle = tokio::runtime::Handle::current();
        *clip = Some(clips::Watch::start(true, move |content| {
            handle.block_on(async {
                tokio::select! {
                    () = over.cancelled() => false,
                    sent = share(&outbox, content) => sent.is_ok(),
                }
            })
        })?);
        Ok(())
    }

    fn put(&self, content: Content) {
        if let Some(clip) = &*self.clip.lock().unwrap_or_else(|e| e.into_inner()) {
            clip.put(content);
        }
    }

    pub fn record(&self, target: PathBuf) -> Result<()> {
        if !self.grant().record {
            return Err(LinkError::NotAllowed(says::NO_RECORDING.into()));
        }
        let config = self
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| LinkError::Unsupported(says::RECORD_LATER.into()))?;
        let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
        if recorder.is_none() {
            *recorder = Some(Recorder::start(target, config)?);
        }
        Ok(())
    }

    pub async fn stop_recording(&self, ffmpeg: Option<&Path>) -> Result<PathBuf> {
        let recorder = self
            .recorder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or_else(|| LinkError::NotFound("nothing is being recorded".into()))?;
        recorder.finish(ffmpeg).await
    }

    fn film(self: &Arc<Self>, service: &Arc<Service>, window: &Arc<dyn Window>, frame: &[u8]) {
        let Some((head, body)) = Head::read(frame) else {
            return;
        };
        if head.kind == CONFIG {
            *self.config.lock().unwrap_or_else(|e| e.into_inner()) = Some(body.to_vec());
        }
        let (ended, goes_on) = {
            let mut recorder = self.recorder.lock().unwrap_or_else(|e| e.into_inner());
            let ended = match recorder.as_mut().map(|r| r.take(&head, body)) {
                Some(Ok(false)) => {
                    let next = recorder.as_ref().and_then(|r| r.next(body).ok());
                    std::mem::replace(&mut *recorder, next)
                }
                Some(Err(_)) => recorder.take(),
                _ => None,
            };
            (ended, recorder.is_some())
        };
        if let Some(part) = ended {
            let (service, window) = (service.clone(), window.clone());
            tokio::spawn(async move {
                if goes_on {
                    let ffmpeg = service.desk.video_tool().await;
                    let _ = part.finish(ffmpeg.as_deref()).await;
                } else {
                    finish(&service, &*window, part).await;
                }
            });
        }
    }
}

async fn finish(service: &Service, window: &dyn Window, recorder: Recorder) {
    let ffmpeg = service.desk.video_tool().await;
    match recorder.finish(ffmpeg.as_deref()).await {
        Ok(path) => window.note(&Note::Recorded {
            path: path.display().to_string(),
        }),
        Err(e) => window.note(&Note::RecordingFailed {
            reason: e.to_string(),
        }),
    }
}

async fn share(outbox: &Outbox, content: Content) -> Result<()> {
    match content {
        Content::Text(text) => {
            outbox
                .json(&ToHost::Clipboard {
                    clip: Clip::Text { text },
                })
                .await
        }
        Content::Image { width, height, png } => {
            outbox
                .json_with_blob(
                    &ToHost::Clipboard {
                        clip: Clip::Image { width, height },
                    },
                    png,
                )
                .await
        }
        Content::Files(_) => Ok(()),
    }
}

pub struct Request {
    pub target: Target,
    pub want: Permissions,
    pub password: bool,
    pub resume: Option<String>,
}

pub async fn connect(
    service: &Arc<Service>,
    request: Request,
    prompt: &dyn Prompt,
    window: Arc<dyn Window>,
) -> Result<Arc<Viewed>> {
    let mut conn: Conn = match &request.target {
        Target::Known(pin) => match door::arrive(service, pin).await? {
            Arrival::App(conn) => conn,
            Arrival::Door(conn, admitted) => return alone(service, pin, conn, admitted, window),
        },
        Target::Address(address) => service.dial_address(address).await?,
        Target::Offer(pin) => {
            let offer = service
                .take_offer(pin)
                .ok_or_else(|| LinkError::NotFound(says::OFFER_GONE.into()))?;
            match offer.conn {
                Some(conn) => conn,
                None => service.dial(pin).await?,
            }
        }
    };
    let me = service.card();
    if conn.pin == me.pin {
        return Err(LinkError::Invalid(says::THIS_ONE.into()));
    }
    let must_prove = request.password && service.book.get(&conn.pin).is_none();
    conn.writer
        .json(&Open::Session {
            want: request.want,
            password: request.password,
            resume: request.resume,
        })
        .await?;
    let host = conn.card.clone();
    let admitted = enter(
        &mut conn.reader,
        &mut conn.writer,
        &me,
        &host,
        prompt,
        must_prove,
    )
    .await?;
    conn.welcome();
    let address = std::net::SocketAddr::new(conn.addr.ip(), host.port);
    let macs: Vec<String> = admitted
        .info
        .macs
        .iter()
        .filter(|m| crate::net::mac_from(m).is_some())
        .cloned()
        .collect();
    let known = service.remember(&host, Some(address).filter(|a| a.port() != 0), &macs)?;
    let beside = admitted.info.door.clone();
    if admitted.grant.screen && admitted.grant.input && known.door != beside {
        let door = beside.clone();
        service.book.change(&known.pin, |c| c.door = door)?;
    }
    let viewed = begin(service, &known, Side::App, conn, admitted, window.clone())?;
    if let Some(door) = beside {
        let at = std::net::SocketAddr::new(address.ip(), door.port);
        tokio::spawn(door::stay_beside(
            service.clone(),
            viewed.clone(),
            window,
            at,
            door,
        ));
    }
    Ok(viewed)
}

fn alone(
    service: &Arc<Service>,
    pin: &str,
    conn: Conn,
    admitted: Admitted,
    window: Arc<dyn Window>,
) -> Result<Arc<Viewed>> {
    let known = service.book.find(pin)?;
    let viewed = begin(service, &known, Side::Door, conn, admitted, window)?;
    tokio::spawn(door::wait_for_app(service.clone(), viewed.clone()));
    Ok(viewed)
}

fn begin(
    service: &Arc<Service>,
    known: &Computer,
    main: Side,
    conn: Conn,
    admitted: Admitted,
    window: Arc<dyn Window>,
) -> Result<Arc<Viewed>> {
    let started_ms = now_ms();
    service
        .book
        .change(&known.pin, |c| c.last_session_ms = Some(started_ms))?;
    service.book.log(Visit {
        pin: known.pin.clone(),
        name: known.label().to_string(),
        incoming: false,
        started_ms,
        ended_ms: None,
        reason: None,
    })?;
    let (outbox, mail) = outbox();
    let viewed = Arc::new(Viewed {
        id: admitted.session,
        pin: known.pin.clone(),
        name: known.label().to_string(),
        info: *admitted.info,
        started_ms,
        grant: RwLock::new(admitted.grant),
        outbox,
        over: CancellationToken::new(),
        beside: Beside::new(main),
        left: AtomicBool::new(false),
        reason: OnceLock::new(),
        clip: Mutex::default(),
        config: Mutex::default(),
        recorder: Mutex::default(),
        ping: Mutex::default(),
    });
    service
        .viewed
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(viewed.id.clone(), viewed.clone());
    drop(service.take_offer(&viewed.pin));
    let mut writer = conn.writer;
    let over = viewed.over.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = mail.deliver(&mut writer) => {}
            () = over.cancelled() => {}
        }
        over.cancel();
        writer.close().await;
    });
    tokio::spawn(follow(service.clone(), viewed.clone(), conn.reader, window));
    Ok(viewed)
}

async fn follow(
    service: Arc<Service>,
    viewed: Arc<Viewed>,
    mut reader: FrameReader,
    window: Arc<dyn Window>,
) {
    let mut tick = tokio::time::interval(PING);
    let (mut arrived, mut heard) = (0, Instant::now());
    let mut count = 0u32;
    let mut picture = None;
    let main = viewed.beside.main();
    let lost = loop {
        let frame = tokio::select! {
            biased;
            () = viewed.over.cancelled() => break None,
            _ = tick.tick() => {
                if reader.arrived() != arrived {
                    (arrived, heard) = (reader.arrived(), Instant::now());
                }
                if heard.elapsed() > SILENT {
                    break Some(LinkError::Timeout(says::SILENT.into()));
                }
                count = count.wrapping_add(1);
                *viewed.ping.lock().unwrap_or_else(|e| e.into_inner()) = Some((count, Instant::now()));
                let _ = viewed.outbox.json_now(&ToHost::Ping { id: count });
                continue;
            }
            frame = reader.frame() => frame,
        };
        match frame {
            Err(e) => break Some(e),
            Ok((BLOB, png)) => match picture.take() {
                Some((width, height)) => {
                    viewed.put(Content::Image { width, height, png });
                    window.message(&ToViewer::Clipboard {
                        clip: Clip::Image { width, height },
                    });
                }
                None => break Some(LinkError::Protocol(says::UNEXPECTED.into())),
            },
            Ok((AUDIO, body)) => window.media(AUDIO, body),
            Ok((VIDEO, mut body)) => match viewed.beside.take(main, &mut body) {
                Took::Shown => {
                    viewed.film(&service, &window, &body);
                    window.media(VIDEO, body);
                }
                Took::Skipped(Some(seq)) => {
                    let _ = viewed.outbox.json_now(&ToHost::Ack { seq });
                }
                Took::Skipped(None) => {}
            },
            Ok((JSON, body)) => {
                let message = match serde_json::from_slice::<ToViewer>(&body) {
                    Ok(message) => message,
                    Err(e) => {
                        tracing::debug!("[link] ignored message: {e}");
                        continue;
                    }
                };
                match &message {
                    ToViewer::Bye { reason } => {
                        let _ = viewed.reason.set(reason.clone());
                        break None;
                    }
                    ToViewer::Pong { id } => {
                        let sent = *viewed.ping.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some((_, at)) = sent.filter(|(sent, _)| sent == id) {
                            window.note(&Note::Latency {
                                ms: at.elapsed().as_millis() as u32,
                            });
                        }
                        continue;
                    }
                    ToViewer::Grant { grant } => {
                        *viewed.grant.write().unwrap_or_else(|e| e.into_inner()) = *grant;
                    }
                    ToViewer::Clipboard {
                        clip: Clip::Text { text },
                    } => viewed.put(Content::Text(text.clone())),
                    ToViewer::Clipboard {
                        clip: Clip::Image { width, height },
                    } => {
                        picture = Some((*width, *height));
                        continue;
                    }
                    ToViewer::Reach(reach) => viewed.beside.note(*reach),
                    _ if viewed.beside.hides(&message) => continue,
                    _ => {}
                }
                window.message(&message);
            }
            Ok(_) => {}
        }
    };
    viewed.over.cancel();
    service
        .viewed
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&viewed.id);
    *viewed.clip.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let recorder = viewed
        .recorder
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take();
    if let Some(recorder) = recorder {
        finish(&service, &*window, recorder).await;
    }
    let left = viewed.left.load(Ordering::Relaxed);
    let reason = match (left, viewed.reason.get(), lost) {
        (true, ..) => says::YOU_FINISHED.to_string(),
        (false, Some(reason), _) => reason.clone(),
        (false, None, Some(e)) if !e.text().is_empty() => e.text().to_string(),
        (false, None, Some(_)) => says::LOST.into(),
        (false, None, None) => says::LOST.into(),
    };
    let again = !left && viewed.reason.get().is_none();
    let _ = service
        .book
        .log_end(&viewed.pin, viewed.started_ms, &reason);
    window.note(&Note::Ended {
        key: says::key(&reason),
        reason,
        again,
    });
    service.desk.event(crate::service::Event::Nearby);
    let _ = service.settle().await;
}
