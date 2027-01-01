use std::net::SocketAddr;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};

use omniget_core::core::desktop::input::{self, Block};
use omniget_core::core::desktop::screen::{self, Display, Size};
use omniget_core::core::desktop::DesktopError;
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::about;
use crate::admission::{self, agree_as_host, password_as_host, Codes};
use crate::audio;
use crate::book::{now_ms, Access, Visit};
use crate::clips::{self, Content};
use crate::curtain::{self, Curtain};
use crate::error::{LinkError, Result};
use crate::hands::{self, Act, Hands};
use crate::net;
use crate::outbox::{outbox, Outbox};
use crate::power;
use crate::proto::{
    Clip, Gate, HostInfo, Permission, Permissions, ToHost, ToViewer, AUDIO, BLOB, JSON, MAX_CHAT,
    MAX_TEXT,
};
use crate::says;
use crate::service::{AskRequest, Decision, Event, Guest, Service, RESUME};
use crate::usual;
use crate::video::{Video, Wanted};
use crate::wire::{Conn, FrameReader};

const EYES: Duration = Duration::from_millis(33);
const LOOK_EVERY: Duration = Duration::from_millis(1500);
const MAX_STROKE: usize = 4096;
const SILENT: Duration = Duration::from_secs(25);
const CHECK: Duration = Duration::from_secs(5);
const GOODBYE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostedView {
    pub id: String,
    pub pin: String,
    pub name: String,
    pub os: String,
    pub address: String,
    pub started_ms: i64,
    pub grant: Permissions,
}

#[derive(Debug, Clone, Copy)]
struct Rights {
    now: Permissions,
    taken: Permissions,
}

impl Rights {
    fn change(&mut self, now: Permissions) {
        self.taken = self.taken.or(self.now).without(now);
        self.now = now;
    }
}

pub struct Hosted {
    pub id: String,
    pub guest: Guest,
    os: String,
    addr: SocketAddr,
    started_ms: i64,
    rights: RwLock<Rights>,
    regrant: tokio::sync::Notify,
    outbox: Outbox,
    over: CancellationToken,
    reason: OnceLock<String>,
}

impl Hosted {
    fn rights(&self) -> Rights {
        *self.rights.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn grant(&self) -> Permissions {
        self.rights().now
    }

    pub(crate) fn set_grant(&self, grant: Permissions) {
        self.rights
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .change(grant);
        self.regrant.notify_one();
    }

    pub fn end(&self, reason: &str) {
        let _ = self.reason.set(reason.to_string());
        self.over.cancel();
    }

    pub(crate) fn is_over(&self) -> bool {
        self.over.is_cancelled()
    }

    pub(crate) fn allows(&self, permission: Permission) -> bool {
        !self.is_over() && self.grant().has(permission)
    }

    pub(crate) fn took_away(&self, permission: Permission) -> bool {
        !self.is_over() && self.rights().taken.has(permission)
    }

    pub async fn say(&self, text: &str) -> Result<()> {
        self.outbox
            .json(&ToViewer::Chat {
                text: tidy_chat(text),
            })
            .await
    }

    pub fn view(&self) -> HostedView {
        HostedView {
            id: self.id.clone(),
            pin: self.guest.pin.clone(),
            name: self.guest.name.clone(),
            os: self.os.clone(),
            address: self.addr.ip().to_string(),
            started_ms: self.started_ms,
            grant: self.grant(),
        }
    }
}

pub fn tidy_chat(text: &str) -> String {
    let mut out: String = text
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect();
    if out.len() > MAX_CHAT {
        let mut at = MAX_CHAT;
        while !out.is_char_boundary(at) {
            at -= 1;
        }
        out.truncate(at);
    }
    out
}

async fn refuse(conn: &mut Conn, reason: &str) -> Result<()> {
    conn.writer
        .json(&Gate::Denied {
            reason: reason.into(),
        })
        .await?;
    conn.writer.close().await;
    Err(LinkError::Refused(reason.into()))
}

fn warm_up(service: &Service) {
    let tool = service.desk.video_tool();
    tokio::spawn(async move {
        if let Some(program) = tool.await {
            crate::video::ffmpeg::encoder_for(&program).await;
        }
    });
}

async fn admit(
    service: &Arc<Service>,
    conn: &mut Conn,
    want: Permissions,
    password: bool,
    resume: Option<String>,
) -> Result<Permissions> {
    let grant = let_in(service, conn, want, password, resume).await?;
    if service.halted() {
        refuse(conn, says::PAUSED).await?;
    }
    if service.book.standing(&conn.pin).0 == Access::Never {
        refuse(conn, says::BLOCKED).await?;
    }
    conn.welcome();
    Ok(grant)
}

async fn let_in(
    service: &Arc<Service>,
    conn: &mut Conn,
    want: Permissions,
    password: bool,
    resume: Option<String>,
) -> Result<Permissions> {
    let pin = conn.pin.clone();
    if service.halted() {
        refuse(conn, says::PAUSED).await?;
    }
    let (access, standing) = service.book.standing(&pin);
    if access == Access::Never {
        refuse(conn, says::BLOCKED).await?;
    }
    if let Some(grant) = resume.and_then(|id| service.take_resume(&id, &pin)) {
        return Ok(want.within(grant));
    }
    if let Some(grant) = service.take_pass(&pin) {
        return Ok(want.within(grant));
    }
    if access == Access::Always {
        return Ok(want.within(standing));
    }
    let known = service.book.get(&pin).is_some();
    // WHY: anyone can make a new key, so a stranger is counted by the address it comes from.
    let who = if known {
        pin.clone()
    } else {
        conn.addr.ip().to_string()
    };
    if password {
        return with_password(service, conn, want, &who, known).await;
    }
    if service.refusals.check(&who, known).is_err() {
        refuse(conn, says::TRY_LATER).await?;
    }
    let settings = service.book.settings();
    let me = service.card();
    let number = agree_as_host(
        &mut conn.reader,
        &mut conn.writer,
        &me.pin,
        &pin,
        settings.password.is_some(),
    )
    .await?;
    let request = AskRequest {
        id: uuid::Uuid::new_v4().simple().to_string(),
        pin: pin.clone(),
        name: service.guest(conn).name,
        os: conn.card.os.clone(),
        address: conn.addr.ip().to_string(),
        number,
        want: want.within(settings.permissions),
        known,
    };
    let (id, answer) = match service.ask(request) {
        Ok(asked) => asked,
        Err(_) => {
            return Err(refuse(conn, says::BUSY)
                .await
                .err()
                .unwrap_or(LinkError::Closed))
        }
    };
    warm_up(service);
    let answered = tokio::select! {
        answer = answer => Ok(answer.unwrap_or_default()),
        () = tokio::time::sleep(admission::ASK_WAIT) => Err(LinkError::Refused(says::NO_ANSWER.into())),
        _ = conn.reader.frame() => Err(LinkError::Closed),
    };
    service.ask_closed(&id);
    let decision = match answered {
        Ok(decision) => decision,
        Err(e) => {
            if !known {
                let _ = service.refusals.attempt(&who, known);
            }
            if e.text() == says::NO_ANSWER {
                refuse(conn, says::NO_ANSWER).await?;
            }
            return Err(e);
        }
    };
    if decision.allow {
        service.refusals.passed(&who, known);
    } else {
        let _ = service.refusals.attempt(&who, known);
    }
    decide(service, conn, want, decision).await
}

async fn decide(
    service: &Arc<Service>,
    conn: &mut Conn,
    want: Permissions,
    decision: Decision,
) -> Result<Permissions> {
    let pin = conn.pin.clone();
    if !decision.allow {
        if decision.block {
            service.remember(&conn.card, None, &[])?;
            service.book.change(&pin, |c| c.access = Access::Never)?;
        }
        refuse(conn, says::REFUSED).await?;
    }
    if decision.always {
        service.remember(&conn.card, None, &[])?;
        service.book.change(&pin, |c| {
            c.access = Access::Always;
            c.permissions = decision.permissions;
        })?;
    }
    Ok(want.within(decision.permissions))
}

async fn with_password(
    service: &Arc<Service>,
    conn: &mut Conn,
    want: Permissions,
    who: &str,
    known: bool,
) -> Result<Permissions> {
    let settings = service.book.settings();
    let Some(verifier) = settings.password else {
        refuse(conn, says::NO_PASSWORD).await?;
        return Err(LinkError::Closed);
    };
    let me = service.card();
    let pin = conn.pin.clone();
    loop {
        if service.guard.check(who, known).is_err() {
            refuse(conn, says::TOO_MANY_PASSWORDS).await?;
        }
        let codes = Codes {
            secret: settings.code_secret.as_deref(),
            used: &service.used_code,
            attempt: &|| service.guard.attempt(who, known),
        };
        let tried = password_as_host(
            &mut conn.reader,
            &mut conn.writer,
            &verifier,
            codes,
            &me.pin,
            &pin,
        )
        .await;
        match tried {
            Ok(true) => {
                if settings.code_secret.is_some() {
                    let used = *service.used_code.lock().unwrap_or_else(|e| e.into_inner());
                    service.book.write(|c| {
                        c.used_code = used;
                        Ok(())
                    })?;
                }
                break;
            }
            Ok(false) => conn.writer.json(&Gate::Again).await?,
            Err(LinkError::Refused(reason)) => refuse(conn, &reason).await?,
            Err(e) => return Err(e),
        }
    }
    let now = service.book.settings();
    if now.password.as_ref() != Some(&verifier) || now.code_secret != settings.code_secret {
        refuse(conn, says::NO_PASSWORD).await?;
    }
    service.guard.passed(who, known);
    Ok(want.within(now.permissions))
}

fn info(service: &Service, pin: &str, grant: Permissions) -> HostInfo {
    let displays = if grant.screen {
        screen::displays().unwrap_or_default()
    } else {
        Vec::new()
    };
    HostInfo {
        card: service.card(),
        user: if grant.input {
            about::user()
        } else {
            String::new()
        },
        os_version: about::system(),
        displays,
        audio: audio::available(),
        block_input: hands::can_block(),
        privacy: curtain::available(),
        macs: if grant.power {
            net::my_macs()
        } else {
            Vec::new()
        },
        door: (grant.screen && grant.input)
            .then(|| service.door(pin))
            .flatten(),
    }
}

#[derive(Default)]
struct Eyes {
    stop: Arc<AtomicBool>,
    look_now: Arc<AtomicBool>,
}

impl Drop for Eyes {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct State {
    protected: bool,
    block_input: bool,
    privacy: bool,
    audio: bool,
    out_of_reach: bool,
}

type Blocking = Arc<Mutex<Option<Block>>>;

struct Room {
    service: Arc<Service>,
    hosted: Arc<Hosted>,
    outbox: Outbox,
    video: Video,
    hands: Hands,
    clip: Option<clips::Watch>,
    sound: Option<audio::Listener>,
    curtain: Option<Curtain>,
    block: Blocking,
    resized: Changes,
    state: Arc<Mutex<State>>,
    last_input: Arc<AtomicI64>,
    eyes: Eyes,
}

pub async fn run(
    service: &Arc<Service>,
    mut conn: Conn,
    want: Permissions,
    password: bool,
    resume: Option<String>,
) -> Result<()> {
    let grant = admit(service, &mut conn, want, password, resume).await?;
    warm_up(service);
    let id = uuid::Uuid::new_v4().simple().to_string();
    let (about, pin) = (service.clone(), conn.pin.clone());
    let info = tokio::task::spawn_blocking(move || info(&about, &pin, grant))
        .await
        .map_err(|e| LinkError::Io(e.to_string()))?;
    let guest = service.guest(&conn);
    let listening = SocketAddr::new(conn.addr.ip(), conn.card.port);
    let known = service.remember(&conn.card, Some(listening).filter(|a| a.port() != 0), &[])?;
    let started_ms = now_ms();
    service.book.log(Visit {
        pin: known.pin.clone(),
        name: known.label().to_string(),
        incoming: true,
        started_ms,
        ended_ms: None,
        reason: None,
    })?;
    let (outbox, mail) = outbox();
    let hosted = Arc::new(Hosted {
        id: id.clone(),
        guest: guest.clone(),
        os: conn.card.os.clone(),
        addr: conn.addr,
        started_ms,
        rights: RwLock::new(Rights {
            now: grant,
            taken: Permissions::NONE,
        }),
        regrant: tokio::sync::Notify::new(),
        outbox: outbox.clone(),
        over: CancellationToken::new(),
        reason: OnceLock::new(),
    });
    service
        .hosted
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id.clone(), hosted.clone());
    if service.halted() {
        hosted.end(says::OWNER_PAUSED);
    }
    if service.book.standing(&guest.pin).0 == Access::Never {
        hosted.end(says::OWNER_ENDED);
    }
    service.hosting_changed();
    let ready = Gate::Ready {
        session: id.clone(),
        grant,
        info: Box::new(info),
    };
    let told = conn.writer.json(&ready).await;
    let (mut writer, mut reader) = (conn.writer, conn.reader);
    let over = hosted.over.clone();
    let mut mailman = tokio::spawn(async move {
        let sent = mail.deliver(&mut writer).await;
        if sent.is_err() {
            over.cancel();
        }
        writer.close().await;
    });
    let room = match told {
        Ok(()) => Room::open(service, &hosted, outbox).await,
        Err(e) => Err(e),
    };
    let reason = match room {
        Ok(mut room) => {
            let reason = room.attend(&mut reader).await;
            room.leave().await;
            reason
        }
        Err(e) => e.to_string(),
    };
    service
        .hosted
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id);
    service.rights_changed();
    let back = hosted
        .reason
        .get()
        .is_none()
        .then(|| service.keep_for_resume(&id, &guest.pin, hosted.grant()));
    drop(hosted);
    if tokio::time::timeout(GOODBYE, &mut mailman).await.is_err() {
        mailman.abort();
    }
    service.book.log_end(&guest.pin, started_ms, &reason)?;
    service.hosting_changed();
    tokio::spawn(lock_when_done(service.clone(), back));
    let _ = service.settle().await;
    Ok(())
}

async fn lock_when_done(service: Arc<Service>, back: Option<CancellationToken>) {
    if let Some(back) = back {
        tokio::select! {
            () = back.cancelled() => return,
            () = tokio::time::sleep(RESUME) => {}
        }
    }
    if service.book.settings().lock_when_done && service.hosted_now().is_empty() {
        let _ = power::act(crate::proto::PowerAction::Lock).await;
    }
}

impl Room {
    async fn open(service: &Arc<Service>, hosted: &Arc<Hosted>, outbox: Outbox) -> Result<Self> {
        let desk = service.desk.clone();
        let video = Video::start(outbox.clone(), Arc::new(move || desk.video_tool()));
        let trouble = outbox.clone();
        let owner = hosted.clone();
        let hands = Hands::start(
            move || owner.allows(Permission::Input),
            move |e| {
                let _ = trouble.json_now(&notice(&e));
            },
        )?;
        let watched = Watched {
            hosted: hosted.clone(),
            outbox: outbox.clone(),
            state: Arc::default(),
            block: Arc::default(),
        };
        let (state, block) = (watched.state.clone(), watched.block.clone());
        let eyes = Eyes::default();
        watch_screen(&eyes, watched, video.starter())?;
        let mut room = Self {
            service: service.clone(),
            hosted: hosted.clone(),
            outbox,
            video,
            hands,
            clip: None,
            sound: None,
            curtain: None,
            block,
            resized: Vec::new(),
            state,
            last_input: Arc::new(AtomicI64::new(now_ms())),
            eyes,
        };
        room.watch_clipboard();
        Ok(room)
    }

    fn watch_clipboard(&mut self) {
        let grant = self.hosted.grant();
        if !grant.clipboard {
            self.clip = None;
            return;
        }
        if self.clip.is_some() {
            return;
        }
        let (outbox, hosted) = (self.outbox.clone(), self.hosted.clone());
        let handle = tokio::runtime::Handle::current();
        self.clip = clips::Watch::start(false, move |content| {
            if !hosted.allows(Permission::Clipboard) {
                return !hosted.is_over();
            }
            let over = hosted.over.clone();
            handle.block_on(async {
                tokio::select! {
                    () = over.cancelled() => false,
                    sent = share(&outbox, content) => sent.is_ok(),
                }
            })
        })
        .ok();
    }

    async fn attend(&mut self, reader: &mut FrameReader) -> String {
        let over = self.hosted.over.clone();
        let ended = tokio::select! {
            biased;
            () = over.cancelled() => None,
            reason = self.follow(reader) => Some(reason),
        };
        ended
            .or_else(|| self.hosted.reason.get().cloned())
            .unwrap_or_else(|| says::LOST.into())
    }

    async fn follow(&mut self, reader: &mut FrameReader) -> String {
        let mut check = tokio::time::interval(CHECK);
        let (mut arrived, mut heard) = (0, Instant::now());
        let mut picture = None;
        loop {
            let frame = tokio::select! {
                biased;
                () = self.hosted.regrant.notified() => {
                    if self.regrant().await.is_err() {
                        return says::LOST.into();
                    }
                    continue;
                }
                _ = check.tick() => {
                    if reader.arrived() != arrived {
                        (arrived, heard) = (reader.arrived(), Instant::now());
                    }
                    if heard.elapsed() > SILENT {
                        return says::LOST.into();
                    }
                    let limit = i64::from(self.service.book.settings().idle_minutes) * 60_000;
                    if limit > 0 && now_ms() - self.last_input.load(Ordering::Relaxed) > limit {
                        self.hosted.end(says::IDLE);
                    }
                    continue;
                }
                frame = reader.frame() => frame,
            };
            let body = match (frame, picture.take()) {
                (Ok((BLOB, png)), Some((width, height))) => {
                    self.put(Content::Image { width, height, png });
                    continue;
                }
                (Ok((JSON, body)), None) => body,
                (Ok(_) | Err(LinkError::Protocol(_)), _) => return says::UNEXPECTED.into(),
                (Err(_), _) => return says::LOST.into(),
            };
            match serde_json::from_slice(&body) {
                Ok(ToHost::Bye) => {
                    let _ = self.hosted.reason.set(says::THEY_FINISHED.into());
                    return says::THEY_FINISHED.into();
                }
                Ok(ToHost::Clipboard {
                    clip: Clip::Image { width, height },
                }) => picture = Some((width, height)),
                Ok(message) => {
                    if let Err(e) = self.obey(message).await {
                        if self.outbox.json(&notice(&e)).await.is_err() {
                            return says::LOST.into();
                        }
                    }
                }
                Err(e) if e.to_string().starts_with("unknown variant") => {}
                Err(e) => {
                    tracing::info!("[link] session ended: {e}");
                    return says::UNEXPECTED.into();
                }
            }
        }
    }

    async fn regrant(&mut self) -> Result<()> {
        let grant = self.hosted.grant();
        self.watch_clipboard();
        if !grant.screen {
            self.video.want(Wanted {
                paused: true,
                ..self.video.wanted()
            });
        }
        if !grant.audio {
            self.listen(false)?;
        }
        if !grant.block_input {
            self.block(false).await?;
        }
        if !grant.privacy {
            self.curtain = None;
        }
        if !grant.input {
            self.hands.act(Act::Release);
            self.service.desk.draw(self.video.display(), None);
            self.usual_sizes().await;
        }
        self.eyes.look_now.store(true, Ordering::Relaxed);
        self.change(|s| {
            s.block_input &= grant.block_input;
            s.privacy &= grant.privacy;
        });
        self.outbox.json(&ToViewer::Grant { grant }).await
    }

    fn put(&self, content: Content) {
        if !self.hosted.grant().clipboard {
            return;
        }
        if let Some(clip) = &self.clip {
            clip.put(content);
        }
    }

    async fn block(&self, on: bool) -> Result<()> {
        if !on {
            *self.block.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Ok(());
        }
        if !hands::can_block() {
            return Err(LinkError::NotAllowed(says::NEEDS_ADMIN.into()));
        }
        let started = tokio::task::spawn_blocking(Block::start)
            .await
            .map_err(|e| LinkError::Io(e.to_string()))?;
        let held = started.map_err(|e| match e {
            DesktopError::PermissionDenied(_) => LinkError::NotAllowed(says::NEEDS_ADMIN.into()),
            other => other.into(),
        })?;
        *self.block.lock().unwrap_or_else(|e| e.into_inner()) = Some(held);
        Ok(())
    }

    fn touch(&self) {
        self.last_input.store(now_ms(), Ordering::Relaxed);
    }

    async fn obey(&mut self, message: ToHost) -> Result<()> {
        let grant = self.hosted.grant();
        let needs = |allowed: bool| {
            allowed
                .then_some(())
                .ok_or_else(|| LinkError::NotAllowed(says::NOT_IN_SESSION.into()))
        };
        match message {
            ToHost::Video {
                display,
                quality,
                h264,
                paused,
            } => {
                needs(grant.screen)?;
                self.video.want(Wanted {
                    display,
                    quality,
                    h264,
                    paused,
                });
            }
            ToHost::Ack { seq } => self.video.seen(seq),
            ToHost::Refresh => self.video.refresh(),
            ToHost::Move { x, y } => {
                if grant.input {
                    self.touch();
                    self.hands.act(Act::Move {
                        display: self.video.display(),
                        x,
                        y,
                    });
                }
            }
            ToHost::Button { x, y, button, down } => {
                needs(grant.input)?;
                self.touch();
                self.hands.act(Act::Button {
                    display: self.video.display(),
                    x,
                    y,
                    button,
                    down,
                });
            }
            ToHost::Wheel { dx, dy } => {
                if grant.input {
                    self.touch();
                    self.hands.act(Act::Wheel { dx, dy });
                }
            }
            ToHost::Key { code, down } => {
                needs(grant.input)?;
                self.touch();
                self.hands.act(Act::Key { code, down });
            }
            ToHost::Text { text } => {
                needs(grant.input && text.len() <= MAX_TEXT)?;
                self.touch();
                self.hands.act(Act::Text(text));
            }
            ToHost::Release => self.hands.act(Act::Release),
            ToHost::Combo { name } => {
                needs(grant.input)?;
                self.touch();
                self.hands.act(Act::Combo(name));
            }
            ToHost::Clipboard {
                clip: Clip::Text { text },
            } => {
                if text.len() <= MAX_TEXT {
                    self.put(Content::Text(text));
                }
            }
            ToHost::Clipboard { .. } => {}
            ToHost::Audio { on } => {
                needs(!on || grant.audio)?;
                self.listen(on)?;
            }
            ToHost::Chat { text } => self.service.desk.event(Event::Chat {
                session: self.hosted.id.clone(),
                name: self.hosted.guest.name.clone(),
                text: tidy_chat(&text),
            }),
            ToHost::Draw { stroke } => {
                needs(grant.input && stroke.points.len() <= MAX_STROKE)?;
                if let Some(stroke) = stroke.tidy() {
                    self.service.desk.draw(self.video.display(), Some(&stroke));
                }
            }
            ToHost::ClearDrawing => self.service.desk.draw(self.video.display(), None),
            ToHost::BlockInput { on } => {
                needs(!on || grant.block_input)?;
                self.block(on).await?;
                self.change(|s| s.block_input = on);
            }
            ToHost::Privacy { on } => {
                needs(!on || grant.privacy)?;
                if !on {
                    self.curtain = None;
                } else if self.curtain.is_none() {
                    self.curtain = Some(
                        tokio::task::spawn_blocking(Curtain::close)
                            .await
                            .map_err(|e| LinkError::Io(e.to_string()))??,
                    );
                }
                self.change(|s| s.privacy = on);
            }
            ToHost::Power { action } => {
                needs(grant.power)?;
                power::act(action).await?;
            }
            ToHost::Sizes { display } => {
                needs(grant.input)?;
                self.tell_sizes(display).await?;
            }
            ToHost::Resize { display, size } => {
                needs(grant.input)?;
                self.touch();
                let done = self.resize(display, size).await;
                self.tell_sizes(display).await?;
                done?;
            }
            ToHost::About => {
                needs(grant.input)?;
                let about = tokio::task::spawn_blocking(about::this_computer)
                    .await
                    .map_err(|e| LinkError::Io(e.to_string()))?;
                self.outbox
                    .json(&ToViewer::About {
                        about: Box::new(about),
                    })
                    .await?;
            }
            ToHost::SwitchSides => self.service.offered_by(&self.hosted.guest),
            ToHost::Dial { nonce } => {
                let service = self.service.clone();
                let (pin, from) = (self.hosted.guest.pin.clone(), self.hosted.addr);
                tokio::spawn(async move { service.answer_dial(&pin, from, nonce).await });
            }
            ToHost::Ping { id } => self.outbox.json(&ToViewer::Pong { id }).await?,
            ToHost::OpenApp | ToHost::Bye => {}
        }
        Ok(())
    }

    async fn tell_sizes(&self, display: u32) -> Result<()> {
        let found = tokio::task::spawn_blocking(move || {
            let on = display_at(display)?;
            let sizes = screen::sizes(&on).unwrap_or_else(|_| vec![on.size()]);
            Ok::<_, LinkError>((on, sizes))
        });
        let (on, sizes) = found.await.map_err(|e| LinkError::Io(e.to_string()))??;
        self.outbox
            .json(&ToViewer::Sizes {
                display,
                sizes,
                now: on.size(),
                changed: self.resized.iter().any(|(_, r)| r.is_of(&on)),
            })
            .await
    }

    async fn resize(&mut self, display: u32, size: Option<Size>) -> Result<()> {
        let mut resized = std::mem::take(&mut self.resized);
        let home = self.service.home().to_path_buf();
        let work = tokio::task::spawn_blocking(move || {
            let done = resize(&home, &mut resized, display, size);
            (resized, done)
        });
        let (resized, done) = work.await.map_err(|e| LinkError::Io(e.to_string()))?;
        self.resized = resized;
        self.eyes.look_now.store(true, Ordering::Relaxed);
        self.hands.act(Act::LookAgain);
        self.service.desk.draw(display, None);
        done
    }

    async fn usual_sizes(&mut self) {
        let resized = std::mem::take(&mut self.resized);
        if !resized.is_empty() {
            let home = self.service.home().to_path_buf();
            let _ = tokio::task::spawn_blocking(move || {
                for (name, change) in resized {
                    drop(change);
                    usual::forget(&home, &name);
                }
            })
            .await;
        }
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut state);
        let _ = self.outbox.json_now(&say_state(*state));
    }

    fn listen(&mut self, on: bool) -> Result<()> {
        if !on {
            self.sound = None;
        } else if self.sound.is_none() {
            let (outbox, trouble) = (self.outbox.clone(), self.outbox.clone());
            self.sound = Some(audio::Listener::start(
                move |sound| {
                    let (head, body) = sound.packet();
                    outbox.media_now(AUDIO, head, body).is_ok()
                },
                move |e| {
                    let _ = trouble.json_now(&notice(&e));
                },
            )?);
        }
        let playing = self.sound.is_some();
        self.change(|s| s.audio = playing);
        Ok(())
    }

    async fn leave(mut self) {
        let _ = self.block(false).await;
        self.hands.act(Act::Release);
        self.usual_sizes().await;
        self.service.desk.draw(self.video.display(), None);
        if let Some(reason) = self.hosted.reason.get() {
            let _ = self.outbox.json_now(&ToViewer::Bye {
                reason: reason.clone(),
            });
        }
    }
}

fn display_at(index: u32) -> Result<Display> {
    screen::displays()?
        .into_iter()
        .find(|d| d.index == index)
        .ok_or_else(|| LinkError::NotFound(says::SCREEN_GONE.into()))
}

type Changes = Vec<(String, screen::Resized)>;

fn resize(home: &Path, resized: &mut Changes, display: u32, size: Option<Size>) -> Result<()> {
    let on = display_at(display)?;
    let place = resized.iter().position(|(_, r)| r.is_of(&on));
    let Some(size) = size else {
        if let Some(place) = place {
            let (name, change) = resized.swap_remove(place);
            drop(change);
            usual::forget(home, &name);
        }
        return Ok(());
    };
    let refused = |e: DesktopError| {
        tracing::info!("[link] {e}");
        LinkError::Unsupported(says::SIZE_REFUSED.into())
    };
    match place {
        Some(place) => resized[place].1.set(size).map_err(refused)?,
        None => {
            let change = screen::Resized::new(&on).map_err(refused)?;
            change.set(size).map_err(refused)?;
            resized.push((on.name.clone(), change));
        }
    }
    usual::remember(home, &on, size);
    Ok(())
}

fn say_state(state: State) -> ToViewer {
    ToViewer::State {
        protected: state.protected,
        block_input: state.block_input,
        privacy: state.privacy,
        audio: state.audio,
        out_of_reach: state.out_of_reach,
    }
}

pub(crate) fn notice(e: &LinkError) -> ToViewer {
    ToViewer::Notice {
        code: e.code().into(),
        detail: e.text().into(),
    }
}

async fn share(outbox: &Outbox, content: Content) -> Result<()> {
    match content {
        Content::Text(text) => {
            outbox
                .json(&ToViewer::Clipboard {
                    clip: Clip::Text { text },
                })
                .await
        }
        Content::Image { width, height, png } => {
            outbox
                .json_with_blob(
                    &ToViewer::Clipboard {
                        clip: Clip::Image { width, height },
                    },
                    png,
                )
                .await
        }
        Content::Files(paths) => {
            let bytes = paths
                .iter()
                .filter_map(|p| p.metadata().ok())
                .filter(|m| m.is_file())
                .map(|m| m.len())
                .sum();
            let names = paths
                .iter()
                .take(50)
                .filter_map(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .collect();
            outbox
                .json(&ToViewer::Clipboard {
                    clip: Clip::Files { names, bytes },
                })
                .await
        }
    }
}

struct Watched {
    hosted: Arc<Hosted>,
    outbox: Outbox,
    state: Arc<Mutex<State>>,
    block: Blocking,
}

impl Watched {
    fn block_was_lifted(&self) -> bool {
        let mut block = self.block.lock().unwrap_or_else(|e| e.into_inner());
        let lifted = block.as_ref().is_some_and(|b| !b.holds());
        if lifted {
            *block = None;
        }
        lifted
    }

    fn look(&self, told: &mut State) {
        let lifted = self.block_was_lifted();
        let protected = screen::protected_desktop();
        let out_of_reach = !protected
            && self.hosted.allows(Permission::Input)
            && input::ignored_by_the_front_window();
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            state.protected = protected;
            state.out_of_reach = out_of_reach;
            state.block_input &= !lifted;
            if *state != *told && self.outbox.json_now(&say_state(*state)).is_ok() {
                *told = *state;
            }
        }
        if lifted {
            let said = LinkError::NotAllowed(says::BLOCK_LIFTED.into());
            let _ = self.outbox.json_now(&notice(&said));
        }
    }
}

fn watch_screen(
    eyes: &Eyes,
    watched: Watched,
    start_again: impl Fn() + Send + 'static,
) -> Result<()> {
    let (stop, look_now) = (eyes.stop.clone(), eyes.look_now.clone());
    let outbox = watched.outbox.clone();
    std::thread::Builder::new()
        .name("link-eyes".into())
        .spawn(move || {
            let mut cursor = None;
            let mut told = State::default();
            let sees = || watched.hosted.allows(Permission::Screen);
            let mut displays = if sees() {
                screen::displays().unwrap_or_default()
            } else {
                Vec::new()
            };
            let mut looked = Instant::now();
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(EYES);
                let now = if sees() { screen::cursor() } else { None };
                if now != cursor {
                    let told = now
                        .as_ref()
                        .and_then(|found| place_cursor(&displays, found))
                        .is_none_or(|message| outbox.json_now(&message).is_ok());
                    if told {
                        cursor = now;
                    } else if outbox.is_closed() {
                        break;
                    }
                }
                if looked.elapsed() < LOOK_EVERY && !look_now.swap(false, Ordering::Relaxed) {
                    continue;
                }
                looked = Instant::now();
                watched.look(&mut told);
                if !sees() {
                    displays.clear();
                    continue;
                }
                if let Ok(found) = screen::displays() {
                    let told = found == displays
                        || outbox
                            .json_now(&ToViewer::Displays {
                                displays: found.clone(),
                            })
                            .is_ok();
                    if told {
                        if found != displays {
                            start_again();
                        }
                        displays = found;
                    }
                }
            }
        })?;
    Ok(())
}

pub(crate) fn place_cursor(
    displays: &[screen::Display],
    cursor: &screen::Cursor,
) -> Option<ToViewer> {
    let on = displays.iter().find(|d| {
        cursor.x >= d.bounds.x
            && cursor.y >= d.bounds.y
            && cursor.x < d.bounds.x + d.bounds.w
            && cursor.y < d.bounds.y + d.bounds.h
    })?;
    Some(ToViewer::Cursor {
        x: (cursor.x - on.bounds.x) / on.bounds.w.max(1.0),
        y: (cursor.y - on.bounds.y) / on.bounds.h.max(1.0),
        display: on.index,
        shape: cursor.shape.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_text_loses_control_codes_and_length() {
        assert_eq!(tidy_chat("a\u{7}b\nc"), "ab\nc");
        let long = tidy_chat(&"é".repeat(MAX_CHAT));
        assert!(long.len() <= MAX_CHAT);
    }

    #[test]
    fn the_cursor_is_told_as_a_fraction_of_its_screen() {
        let display = |index, x: f64| screen::Display {
            index,
            name: String::new(),
            bounds: omniget_core::core::desktop::types::Rect {
                x,
                y: 0.0,
                w: 1000.0,
                h: 500.0,
            },
            width: 1000,
            height: 500,
            scale: 1.0,
            primary: index == 0,
            handle: 0,
        };
        let all = [display(0, 0.0), display(1, 1000.0)];
        let at = |x, y| {
            place_cursor(
                &all,
                &screen::Cursor {
                    x,
                    y,
                    shape: "text".into(),
                },
            )
        };
        match at(1250.0, 125.0) {
            Some(ToViewer::Cursor { x, y, display, .. }) => {
                assert_eq!((x, y, display), (0.25, 0.25, 1));
            }
            other => panic!("{other:?}"),
        }
        assert!(at(-5.0, 0.0).is_none());
    }
}
