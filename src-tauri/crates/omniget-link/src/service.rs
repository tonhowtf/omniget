use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use futures::stream::{FuturesUnordered, StreamExt};
use omniget_core::core::peer::identity::Identity;
use omniget_core::core::peer::own_folder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{oneshot, Semaphore};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::admission::Guard;
use crate::book::{Access, Book, Computer};
use crate::error::{LinkError, Result};
use crate::files::{self, Answer};
use crate::fullcontrol;
use crate::host::{self, Hosted, HostedView};
use crate::lobby::{Lobby, Seat};
use crate::net;
use crate::presence::{self, Beacon, Nearby, Radio};
use crate::proto::{Card, Open, Permission, Permissions, Stroke, ToHost, PROTOCOL};
use crate::says;
use crate::tunnel;
use crate::viewer::Viewed;
use crate::wire::{Conn, Tls};

const LOOKING_EVERY: Duration = Duration::from_millis(2500);
const WAITING_EVERY: Duration = Duration::from_secs(10);
const DIRECT: Duration = Duration::from_millis(2500);
const CALL_BACK: Duration = Duration::from_secs(14);
pub(crate) const RESUME: Duration = Duration::from_secs(180);
const SEARCH: Duration = Duration::from_secs(5);
const FOUND_LASTS: Duration = Duration::from_secs(12);
const MAX_CALLS: usize = 8;
const NEWS_EVERY: Duration = Duration::from_millis(150);
const OFFER_LASTS: Duration = Duration::from_secs(120);
const PASS_LASTS: Duration = Duration::from_secs(130);
const MAX_OFFERS: usize = 8;
const MAX_ASKS: usize = 6;
const ASKS_FROM_ONE_ADDRESS: usize = 2;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AskRequest {
    pub id: String,
    pub pin: String,
    pub name: String,
    pub os: String,
    pub address: String,
    pub number: String,
    pub want: Permissions,
    pub known: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Decision {
    pub allow: bool,
    pub always: bool,
    pub block: bool,
    pub permissions: Permissions,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "event",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Nearby,
    Asking {
        request: AskRequest,
    },
    AskClosed {
        id: String,
    },
    Hosting {
        sessions: Vec<HostedView>,
    },
    Chat {
        session: String,
        name: String,
        text: String,
    },
    Offered {
        pin: String,
        name: String,
    },
    Activity {
        pin: String,
        name: String,
        area: String,
        detail: String,
    },
    Transfer {
        view: crate::transfers::TransferView,
    },
    Project {
        id: String,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct Guest {
    pub pin: String,
    pub name: String,
}

pub trait Desk: Send + Sync + 'static {
    fn event(&self, event: Event);
    fn video_tool(&self) -> BoxFuture<'static, Option<PathBuf>>;
    fn rpc(
        &self,
        guest: Guest,
        path: String,
        body: Value,
    ) -> BoxFuture<'static, std::result::Result<Value, String>>;
    fn draw(&self, display: u32, stroke: Option<&Stroke>);
    fn porter(&self) -> Option<PathBuf> {
        None
    }
}

struct Pending {
    order: u64,
    request: AskRequest,
    answer: oneshot::Sender<Decision>,
}

pub struct Offer {
    name: String,
    at: Instant,
    pub(crate) conn: Option<Conn>,
}

struct OnAir {
    port: u16,
    radio: Option<Arc<Radio>>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for OnAir {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

struct Searching(Arc<Service>);

impl Searching {
    async fn start(service: &Arc<Service>) -> Result<Self> {
        service.searches.fetch_add(1, Ordering::SeqCst);
        let searching = Self(service.clone());
        service.settle().await?;
        Ok(searching)
    }
}

impl Drop for Searching {
    fn drop(&mut self) {
        self.0.searches.fetch_sub(1, Ordering::SeqCst);
        let service = self.0.clone();
        tokio::spawn(async move { service.settle().await });
    }
}

struct Resume {
    pin: String,
    grant: Permissions,
    until: Instant,
    back: CancellationToken,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerView {
    pub pin: String,
    pub code: String,
    pub name: String,
    pub hostname: String,
    pub os: String,
    pub arch: String,
    pub version: String,
    pub online: bool,
    pub known: bool,
    pub favorite: bool,
    pub address: Option<String>,
    pub last_seen_ms: i64,
    pub last_session_ms: Option<i64>,
    pub access: Access,
    pub permissions: Permissions,
    pub can_wake: bool,
}

pub struct Service {
    pub(crate) tls: Arc<Tls>,
    card: RwLock<Card>,
    pub book: Book,
    pub(crate) desk: Arc<dyn Desk>,
    seen: Mutex<Nearby>,
    calls: Mutex<HashMap<String, String>>,
    waiting: Mutex<HashMap<String, (String, oneshot::Sender<Conn>)>>,
    found: Mutex<Option<(String, Instant, Conn)>>,
    offers: Mutex<HashMap<String, Offer>>,
    asks: Mutex<HashMap<String, Pending>>,
    asked: AtomicU64,
    lobby: Arc<Lobby>,
    calling: Arc<Semaphore>,
    news: AtomicBool,
    resumes: Mutex<HashMap<String, Resume>>,
    passes: Mutex<HashMap<String, (Permissions, Instant)>>,
    pub(crate) hosted: Mutex<HashMap<String, Arc<Hosted>>>,
    pub(crate) viewed: Mutex<HashMap<String, Arc<Viewed>>>,
    pub(crate) guard: Guard,
    pub(crate) refusals: Guard,
    pub(crate) used_code: Mutex<u64>,
    pub(crate) works: crate::transfers::Works,
    pub(crate) syncs: crate::sync::Syncs,
    home: PathBuf,
    arrivals: tokio::sync::Notify,
    on_air: tokio::sync::Mutex<Option<OnAir>>,
    looking: AtomicBool,
    searches: AtomicUsize,
    halted: AtomicBool,
    kept_out: AtomicBool,
    pub(crate) porter: Option<PathBuf>,
    pub(crate) following: AtomicBool,
    pub(crate) settled: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Service {
    pub fn new(
        file: PathBuf,
        identity: Identity,
        version: &str,
        desk: Arc<dyn Desk>,
    ) -> Result<Arc<Self>> {
        let home = file
            .parent()
            .map(std::path::Path::to_path_buf)
            .ok_or_else(|| LinkError::Invalid("no folder for the settings".into()))?;
        let kept = std::fs::create_dir_all(&home).and_then(|()| own_folder::keep(&home));
        if let Err(e) = kept {
            tracing::warn!("[link] {} cannot be guarded: {e}", home.display());
        }
        let book = Book::open(file);
        let paused = book.settings().paused;
        let used_code = crate::admission::used_before(book.read(|c| c.used_code));
        let card = Card {
            pin: identity.pin.clone(),
            name: book
                .settings()
                .name
                .unwrap_or_else(omniget_core::core::peer::local_exec::hostname),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            version: version.into(),
            port: 0,
        }
        .tidy();
        Ok(Arc::new(Self {
            tls: Arc::new(Tls::new(identity)?),
            card: RwLock::new(card),
            book,
            porter: desk.porter(),
            following: AtomicBool::new(false),
            settled: AtomicBool::new(false),
            desk,
            seen: Mutex::default(),
            calls: Mutex::default(),
            waiting: Mutex::default(),
            found: Mutex::default(),
            offers: Mutex::default(),
            asks: Mutex::default(),
            asked: AtomicU64::new(0),
            lobby: Arc::default(),
            calling: Arc::new(Semaphore::new(MAX_CALLS)),
            news: AtomicBool::new(false),
            resumes: Mutex::default(),
            passes: Mutex::default(),
            hosted: Mutex::default(),
            viewed: Mutex::default(),
            guard: Guard::default(),
            refusals: Guard::default(),
            used_code: Mutex::new(used_code),
            works: crate::transfers::Works::default(),
            syncs: crate::sync::Syncs::default(),
            home,
            arrivals: tokio::sync::Notify::new(),
            on_air: tokio::sync::Mutex::default(),
            looking: AtomicBool::new(false),
            searches: AtomicUsize::new(0),
            halted: AtomicBool::new(paused),
            kept_out: AtomicBool::new(false),
        }))
    }

    pub(crate) fn home(&self) -> &std::path::Path {
        &self.home
    }

    pub(crate) async fn someone_came(&self) {
        self.arrivals.notified().await;
    }

    pub(crate) fn near(&self, pin: &str) -> bool {
        lock(&self.seen)
            .get(pin)
            .is_some_and(|s| s.online(Instant::now()))
    }

    pub async fn start(self: &Arc<Self>) -> Result<()> {
        let home = self.home.clone();
        tokio::task::spawn_blocking(move || crate::usual::after_a_crash(&home));
        self.follow_porter();
        self.follow_projects(None)?;
        self.settle().await
    }

    pub fn card(&self) -> Card {
        self.card.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn rename_me(&self, name: Option<String>) -> Result<Card> {
        let name = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty());
        self.book.write(|c| {
            c.settings.name.clone_from(&name);
            Ok(())
        })?;
        let mut card = self.card.write().unwrap_or_else(|e| e.into_inner());
        card.name = name.unwrap_or_else(omniget_core::core::peer::local_exec::hostname);
        *card = card.clone().tidy();
        Ok(card.clone())
    }

    pub fn halted(&self) -> bool {
        self.halted.load(Ordering::Relaxed)
    }

    pub fn halt(&self, on: bool) {
        self.halted.store(on, Ordering::SeqCst);
        if on {
            for session in self.hosted_now() {
                session.end(says::OWNER_PAUSED);
            }
            lock(&self.asks).clear();
            lock(&self.resumes).clear();
            lock(&self.passes).clear();
        }
        let saved = self.book.write(|c| {
            c.settings.paused = on;
            Ok(())
        });
        if let Err(e) = saved {
            tracing::warn!("[link] the pause will not survive a restart: {e}");
        }
        self.rights_changed();
    }

    pub(crate) fn rights_changed(&self) {
        self.book.changes().send_replace(());
    }

    pub fn regrant(&self, session: &str, permissions: Permissions) -> bool {
        let Some(hosted) = lock(&self.hosted).get(session).cloned() else {
            return false;
        };
        hosted.set_grant(permissions);
        self.rights_changed();
        true
    }

    fn looking(&self) -> bool {
        self.looking.load(Ordering::Relaxed) || self.searches.load(Ordering::Relaxed) > 0
    }

    pub async fn look(self: &Arc<Self>, on: bool) -> Result<()> {
        self.looking.store(on, Ordering::Relaxed);
        self.settle().await
    }

    pub async fn search(self: &Arc<Self>, time: Duration) -> Result<Vec<ComputerView>> {
        let searching = Searching::start(self).await?;
        tokio::time::sleep(time).await;
        let found = self.computers();
        drop(searching);
        Ok(found)
    }

    pub async fn settle(self: &Arc<Self>) -> Result<()> {
        let wanted = self.looking() || self.book.settings().available || self.any_live();
        let busy = !lock(&self.hosted).is_empty() || !lock(&self.viewed).is_empty();
        let mut on_air = self.on_air.lock().await;
        if !wanted && !busy {
            *on_air = None;
            self.set_kept_out(false);
            return Ok(());
        }
        if on_air.is_none() {
            *on_air = Some(self.clone().go_on_air()?);
        }
        Ok(())
    }

    fn go_on_air(self: Arc<Self>) -> Result<OnAir> {
        let (listener, port) = presence::listen(self.book.settings().port)?;
        self.card.write().unwrap_or_else(|e| e.into_inner()).port = port;
        let mut tasks = Vec::new();
        let service = self.clone();
        tasks.push(tokio::spawn(async move {
            loop {
                match listener.accept().await {
                    Ok((tcp, from)) => {
                        if !net::on_lan(from.ip()) {
                            tracing::info!("[link] refused {}: not on this network", from.ip());
                            continue;
                        }
                        let Some(seat) = service.seat(from.ip()) else {
                            tracing::debug!("[link] {from}: too many connections are waiting");
                            continue;
                        };
                        let service = service.clone();
                        tokio::spawn(async move {
                            let card = service.card();
                            match Conn::accept(&service.tls, &card, tcp, from).await {
                                Ok(mut conn) => {
                                    conn.seat = Some(seat);
                                    service.arrived(conn).await;
                                }
                                Err(e) => tracing::debug!("[link] {from}: {e}"),
                            }
                        });
                    }
                    Err(_) => tokio::time::sleep(Duration::from_millis(100)).await,
                }
            }
        }));
        let radio = match Radio::open() {
            Ok(radio) => Some(Arc::new(radio)),
            Err(e) => {
                tracing::warn!("[link] computers nearby cannot be listed: {e}");
                None
            }
        };
        if let Some(radio) = radio.clone() {
            let (service, ears) = (self.clone(), radio.clone());
            tasks.push(tokio::spawn(async move {
                while let Ok((beacon, from)) = ears.hear().await {
                    service.heard(&ears, beacon, from).await;
                }
            }));
            let service = self.clone();
            tasks.push(tokio::spawn(async move {
                loop {
                    let looking = service.looking();
                    let beacon = Beacon::new(&service.card(), looking, None);
                    service.set_kept_out(radio.shout(&beacon).await);
                    tokio::time::sleep(if looking {
                        LOOKING_EVERY
                    } else {
                        WAITING_EVERY
                    })
                    .await;
                }
            }));
        }
        tracing::info!("[link] reachable on port {port}");
        Ok(OnAir { port, radio, tasks })
    }

    pub fn kept_out(&self) -> bool {
        self.kept_out.load(Ordering::Relaxed)
    }

    pub fn set_kept_out(self: &Arc<Self>, on: bool) {
        if self.kept_out.swap(on, Ordering::Relaxed) != on {
            self.tell_news();
        }
    }

    fn plainly(&self, e: LinkError) -> LinkError {
        match e {
            LinkError::Unreachable(_) if self.kept_out() => {
                LinkError::Unreachable(says::MAC_NETWORK.into())
            }
            e => e,
        }
    }

    pub async fn port(&self) -> Option<u16> {
        self.on_air.lock().await.as_ref().map(|a| a.port)
    }

    async fn radio(&self) -> Option<Arc<Radio>> {
        self.on_air
            .lock()
            .await
            .as_ref()
            .and_then(|a| a.radio.clone())
    }

    async fn heard(self: &Arc<Self>, radio: &Radio, beacon: Beacon, from: SocketAddr) {
        let me = self.card();
        if beacon.card.pin == me.pin {
            return;
        }
        let pin = beacon.card.pin.clone();
        let addr = SocketAddr::new(from.ip(), beacon.card.port);
        let heard = lock(&self.seen).hear(&beacon, from, Instant::now());
        let Some(heard) = heard else { return };
        if heard.news {
            self.arrivals.notify_waiters();
            self.tell_news();
        }
        let call = lock(&self.calls).get(&pin).cloned();
        if call.is_some() || heard.answer {
            radio.tell(&Beacon::new(&me, false, call), from).await;
        }
        let Some(nonce) = beacon.call.filter(|_| heard.call) else {
            return;
        };
        let Ok(turn) = self.calling.clone().try_acquire_owned() else {
            return;
        };
        let Some(seat) = self.seat(from.ip()) else {
            return;
        };
        let service = self.clone();
        tokio::spawn(async move {
            if let Some(mut conn) = service.call_back(&pin, addr, nonce).await {
                drop(turn);
                conn.seat = Some(seat);
                service.serve(conn).await;
            }
        });
    }

    fn seat(&self, from: IpAddr) -> Option<Seat> {
        let known = self.book.read(|c| {
            c.computers
                .iter()
                .any(|k| k.addrs.iter().any(|a| a.ip() == from))
        });
        if known {
            self.lobby.sit(from)
        } else {
            self.lobby.sit_stranger(from)
        }
    }

    fn tell_news(self: &Arc<Self>) {
        if self.news.swap(true, Ordering::Relaxed) {
            return;
        }
        let service = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(NEWS_EVERY).await;
            service.news.store(false, Ordering::Relaxed);
            service.desk.event(Event::Nearby);
        });
    }

    async fn call_back(&self, pin: &str, addr: SocketAddr, nonce: String) -> Option<Conn> {
        let me = self.card();
        Conn::dial(&self.tls, &me, addr, Some(pin), Some(nonce), DIRECT)
            .await
            .map_err(|e| tracing::debug!("[link] calling back {addr}: {e}"))
            .ok()
    }

    async fn arrived(self: &Arc<Self>, mut conn: Conn) {
        let Some(answer) = conn.answer.take() else {
            self.serve(conn).await;
            return;
        };
        let waiter = {
            let mut waiting = lock(&self.waiting);
            match waiting.get(&answer) {
                Some((pin, _)) if *pin == conn.pin => waiting.remove(&answer),
                _ => None,
            }
        };
        if let Some((_, waiter)) = waiter {
            let _ = waiter.send(conn);
        }
    }

    fn serve(self: &Arc<Self>, conn: Conn) -> BoxFuture<'static, ()> {
        let service = self.clone();
        Box::pin(async move { service.serve_open(conn).await })
    }

    pub(crate) fn offered_by(self: &Arc<Self>, guest: &Guest) {
        self.keep_offer(guest, None);
    }

    fn keep_offer(self: &Arc<Self>, guest: &Guest, conn: Option<Conn>) {
        let unwanted = self.book.standing(&guest.pin).0 == Access::Never;
        if self.halted() || unwanted || self.connected(&guest.pin) {
            return;
        }
        let offer = Offer {
            name: guest.name.clone(),
            at: Instant::now(),
            conn,
        };
        {
            let mut offers = lock(&self.offers);
            offers.retain(|_, o| o.at.elapsed() < OFFER_LASTS);
            let new = !offers.contains_key(&guest.pin);
            if new && offers.len() >= MAX_OFFERS {
                return;
            }
            offers.insert(guest.pin.clone(), offer);
            if !new {
                return;
            }
        }
        let (service, id) = (self.clone(), guest.pin.clone());
        tokio::spawn(async move {
            while let Some(left) = service.offer_left(&id) {
                tokio::time::sleep(left).await;
            }
            service.desk.event(Event::AskClosed { id });
        });
        self.desk.event(Event::Offered {
            pin: guest.pin.clone(),
            name: guest.name.clone(),
        });
    }

    fn offer_left(&self, pin: &str) -> Option<Duration> {
        let since = lock(&self.offers).get(pin)?.at.elapsed();
        OFFER_LASTS.checked_sub(since).filter(|d| !d.is_zero())
    }

    async fn serve_open(self: Arc<Self>, mut conn: Conn) {
        if self.may(&conn.pin, Permission::Commands).is_ok() {
            conn.reader.trust();
        }
        let open: Open = match conn.reader.json_within(Duration::from_secs(20)).await {
            Ok(open) => open,
            Err(e) => {
                tracing::debug!("[link] {}: {e}", conn.addr);
                return;
            }
        };
        let who = conn.card.name.clone();
        let done = match open {
            Open::Session {
                want,
                password,
                resume,
            } => host::run(&self, conn, want, password, resume).await,
            Open::Files => self.serve_files(conn).await,
            Open::Tunnel { host, port } => self.serve_tunnel(conn, &host, port).await,
            Open::Rpc { path, body } => self.serve_rpc(conn, path, body).await,
            Open::Sync => self.serve_sync(conn).await,
            Open::Offer => {
                let guest = self.guest(&conn);
                self.keep_offer(&guest, Some(conn));
                Ok(())
            }
            Open::FullControl => Err(LinkError::Unsupported(says::UNEXPECTED.into())),
        };
        if let Err(e) = done {
            tracing::info!("[link] {who}: {e}");
        }
    }

    pub fn may(&self, pin: &str, permission: Permission) -> Result<()> {
        if self.halted() {
            return Err(LinkError::NotAllowed(says::PAUSED.into()));
        }
        let (live, taken) = {
            let hosted = lock(&self.hosted);
            let here = || hosted.values().filter(|h| h.guest.pin == pin);
            (
                here().any(|h| h.allows(permission)),
                here().any(|h| h.took_away(permission)),
            )
        };
        if live || (!taken && self.book.always(pin, permission)) {
            return Ok(());
        }
        Err(LinkError::NotAllowed(says::NOT_ALLOWED.into()))
    }

    async fn admit(&self, conn: &mut Conn, permission: Permission) -> Result<()> {
        let allowed = self.may(&conn.pin, permission);
        if let Err(e) = allowed {
            let text = e.to_string();
            conn.writer.json(&Answer::from(Err(e))).await?;
            conn.writer.close().await;
            return Err(LinkError::NotAllowed(text));
        }
        conn.welcome();
        Ok(())
    }

    async fn while_allowed<T>(
        &self,
        pin: &str,
        permission: Permission,
        work: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        let mut changes = self.book.changes().subscribe();
        tokio::pin!(work);
        loop {
            self.may(pin, permission)?;
            tokio::select! {
                done = &mut work => return done,
                _ = changes.changed() => {}
            }
        }
    }

    pub(crate) fn noted(&self, guest: &Guest, area: &str, detail: String) {
        self.desk.event(Event::Activity {
            pin: guest.pin.clone(),
            name: guest.name.clone(),
            area: area.into(),
            detail,
        });
    }

    pub(crate) fn guest(&self, conn: &Conn) -> Guest {
        let name = self
            .book
            .get(&conn.pin)
            .map_or_else(|| conn.card.name.clone(), |c| c.label().to_string());
        Guest {
            pin: conn.pin.clone(),
            name,
        }
    }

    async fn serve_files(&self, mut conn: Conn) -> Result<()> {
        self.admit(&mut conn, Permission::Files).await?;
        let guest = self.guest(&conn);
        conn.writer
            .json(&Answer::from(Ok(serde_json::json!({}))))
            .await?;
        let noted = |ask: &files::Ask| {
            let (area, detail) = match ask {
                files::Ask::Get { paths } => ("took", paths.join(", ")),
                files::Ask::GetClip => ("took", String::new()),
                files::Ask::Put { into, .. } => ("put", into.clone().unwrap_or_default()),
                files::Ask::Trash { paths } => ("trashed", paths.join(", ")),
                files::Ask::Rename { path, to } => ("renamed", format!("{path} → {to}")),
                files::Ask::MakeDir { path } => ("folder", path.clone()),
                files::Ask::Places | files::Ask::List { .. } => return,
            };
            self.noted(&guest, area, detail);
        };
        let clipboard = || self.may(&guest.pin, Permission::Clipboard).is_ok();
        let work = files::serve(&mut conn.reader, &mut conn.writer, &noted, &clipboard);
        self.while_allowed(&guest.pin, Permission::Files, work)
            .await
    }

    async fn serve_tunnel(&self, mut conn: Conn, host: &str, port: u16) -> Result<()> {
        self.admit(&mut conn, Permission::Tunnel).await?;
        self.noted(&self.guest(&conn), "tunnel", format!("{host}:{port}"));
        let work = tunnel::serve(conn.reader, conn.writer, host, port);
        self.while_allowed(&conn.pin, Permission::Tunnel, work)
            .await
    }

    async fn serve_rpc(&self, mut conn: Conn, path: String, body: Value) -> Result<()> {
        self.admit(&mut conn, Permission::Commands).await?;
        let pin = conn.pin.clone();
        let work = self.desk.rpc(self.guest(&conn), path, body);
        let answered = async {
            let answer = tokio::select! {
                result = work => match result {
                    Ok(value) => Answer { ok: Some(value), error: None },
                    Err(text) => Answer { ok: None, error: Some(text) },
                },
                _ = conn.reader.frame() => return Ok(()),
            };
            conn.writer.json(&answer).await?;
            conn.writer.close().await;
            Ok(())
        };
        self.while_allowed(&pin, Permission::Commands, answered)
            .await
    }

    async fn serve_sync(self: &Arc<Self>, mut conn: Conn) -> Result<()> {
        self.admit(&mut conn, Permission::Files).await?;
        conn.writer
            .json(&Answer::from(Ok(serde_json::json!({}))))
            .await?;
        let pin = conn.pin.clone();
        let work = crate::sync::serve(self, &mut conn);
        self.while_allowed(&pin, Permission::Files, work).await
    }

    pub fn computers(&self) -> Vec<ComputerView> {
        let (seen, now) = (lock(&self.seen), Instant::now());
        let mut out: Vec<ComputerView> = self.book.read(|c| {
            c.computers
                .iter()
                .map(|known| {
                    let near = seen.get(&known.pin);
                    ComputerView {
                        pin: known.pin.clone(),
                        code: fullcontrol::code(&known.pin),
                        name: known.label().to_string(),
                        hostname: known.name.clone(),
                        os: known.os.clone(),
                        arch: known.arch.clone(),
                        version: near.map_or(&known.version, |s| &s.card.version).clone(),
                        online: near.is_some_and(|s| s.online(now)),
                        known: true,
                        favorite: known.favorite,
                        address: near
                            .and_then(|s| s.address(now))
                            .or_else(|| known.addrs.first().map(SocketAddr::ip))
                            .map(|ip| ip.to_string()),
                        last_seen_ms: known.last_seen_ms,
                        last_session_ms: known.last_session_ms,
                        access: known.access,
                        permissions: known.permissions,
                        can_wake: !known.macs.is_empty(),
                    }
                })
                .collect()
        });
        for (pin, near) in seen.iter() {
            if !near.online(now) || out.iter().any(|c| c.pin == *pin) {
                continue;
            }
            out.push(ComputerView {
                pin: pin.clone(),
                code: fullcontrol::code(pin),
                name: near.card.name.clone(),
                hostname: near.card.name.clone(),
                os: near.card.os.clone(),
                arch: near.card.arch.clone(),
                version: near.card.version.clone(),
                online: true,
                known: false,
                favorite: false,
                address: near.address(now).map(|ip| ip.to_string()),
                last_seen_ms: crate::book::now_ms(),
                last_session_ms: None,
                access: Access::Ask,
                permissions: Permissions::NONE,
                can_wake: false,
            });
        }
        out.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then(b.favorite.cmp(&a.favorite))
                .then(b.last_session_ms.cmp(&a.last_session_ms))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        out
    }

    pub fn asking(&self) -> Vec<AskRequest> {
        let asks = lock(&self.asks);
        let mut waiting: Vec<&Pending> = asks.values().collect();
        waiting.sort_by_key(|p| p.order);
        waiting.into_iter().map(|p| p.request.clone()).collect()
    }

    pub fn deciding(&self) -> bool {
        !lock(&self.asks).is_empty() || !self.offered().is_empty()
    }

    pub fn answer(&self, id: &str, decision: Decision) -> bool {
        lock(&self.asks)
            .remove(id)
            .is_some_and(|p| p.answer.send(decision).is_ok())
    }

    pub(crate) fn ask(&self, request: AskRequest) -> Result<(String, oneshot::Receiver<Decision>)> {
        let mut asks = lock(&self.asks);
        let neighbours = asks
            .values()
            .filter(|p| p.request.address == request.address)
            .count();
        let again = asks.values().any(|p| p.request.pin == request.pin);
        if again || asks.len() >= MAX_ASKS || neighbours >= ASKS_FROM_ONE_ADDRESS {
            return Err(LinkError::Refused(says::BUSY.into()));
        }
        let (tx, rx) = oneshot::channel();
        let id = request.id.clone();
        asks.insert(
            id.clone(),
            Pending {
                order: self.asked.fetch_add(1, Ordering::Relaxed),
                request: request.clone(),
                answer: tx,
            },
        );
        drop(asks);
        self.desk.event(Event::Asking { request });
        Ok((id, rx))
    }

    pub(crate) fn ask_closed(&self, id: &str) {
        lock(&self.asks).remove(id);
        self.desk.event(Event::AskClosed { id: id.into() });
    }

    pub(crate) fn keep_for_resume(
        &self,
        session: &str,
        pin: &str,
        grant: Permissions,
    ) -> CancellationToken {
        let back = CancellationToken::new();
        let mut resumes = lock(&self.resumes);
        resumes.retain(|_, r| r.until > Instant::now());
        resumes.insert(
            session.to_string(),
            Resume {
                pin: pin.to_string(),
                grant,
                until: Instant::now() + RESUME,
                back: back.clone(),
            },
        );
        back
    }

    pub(crate) fn take_resume(&self, session: &str, pin: &str) -> Option<Permissions> {
        let still_here = lock(&self.hosted)
            .get(session)
            .filter(|h| h.guest.pin == pin && !h.is_over())
            .cloned();
        if let Some(before) = still_here {
            let grant = before.grant();
            before.end(says::LOST);
            return Some(grant);
        }
        let mut resumes = lock(&self.resumes);
        resumes.retain(|_, r| r.until > Instant::now());
        if resumes.get(session).is_some_and(|r| r.pin == pin) {
            let resume = resumes.remove(session)?;
            resume.back.cancel();
            return Some(resume.grant);
        }
        None
    }

    pub fn give_pass(&self, pin: &str, permissions: Permissions) {
        lock(&self.passes).insert(pin.to_string(), (permissions, Instant::now() + PASS_LASTS));
    }

    pub(crate) fn take_pass(&self, pin: &str) -> Option<Permissions> {
        let mut passes = lock(&self.passes);
        passes.retain(|_, (_, until)| *until > Instant::now());
        passes.remove(pin).map(|(permissions, _)| permissions)
    }

    pub fn hosted_now(&self) -> Vec<Arc<Hosted>> {
        lock(&self.hosted).values().cloned().collect()
    }

    pub fn hosting(&self) -> Vec<HostedView> {
        let mut all: Vec<_> = self.hosted_now().iter().map(|h| h.view()).collect();
        all.sort_by_key(|h| h.started_ms);
        all
    }

    pub(crate) fn hosting_changed(&self) {
        self.tell_porter();
        self.desk.event(Event::Hosting {
            sessions: self.hosting(),
        });
    }

    pub fn kick(&self, session: Option<&str>) -> usize {
        let targets: Vec<_> = self
            .hosted_now()
            .into_iter()
            .filter(|h| session.is_none_or(|s| s == h.id))
            .collect();
        for target in &targets {
            target.end(says::OWNER_ENDED);
        }
        lock(&self.resumes).retain(|_, r| targets.iter().all(|t| t.guest.pin != r.pin));
        self.rights_changed();
        targets.len()
    }

    pub fn withdraw(&self, pin: &str) {
        lock(&self.resumes).retain(|_, r| r.pin != pin);
        lock(&self.passes).remove(pin);
    }

    pub fn send_away(&self, pin: &str) {
        self.withdraw(pin);
        for hosted in self.hosted_now() {
            if hosted.guest.pin == pin {
                hosted.end(says::OWNER_ENDED);
            }
        }
    }

    pub fn forget(&self, pin: &str) -> Result<bool> {
        let known = self.book.forget(pin)?;
        self.send_away(pin);
        Ok(known)
    }

    pub fn connected(&self, pin: &str) -> bool {
        lock(&self.viewed).values().any(|v| v.pin == pin)
    }

    pub fn viewing(&self, session: &str) -> Result<Arc<Viewed>> {
        lock(&self.viewed)
            .get(session)
            .cloned()
            .ok_or_else(|| LinkError::NotFound(says::SESSION_OVER.into()))
    }

    pub fn offered(&self) -> Vec<Guest> {
        let mut offers = lock(&self.offers);
        offers.retain(|_, o| o.at.elapsed() < OFFER_LASTS);
        let mut waiting: Vec<_> = offers.iter().collect();
        waiting.sort_by_key(|(_, o)| o.at);
        waiting
            .into_iter()
            .map(|(pin, offer)| Guest {
                pin: pin.clone(),
                name: offer.name.clone(),
            })
            .collect()
    }

    pub fn take_offer(&self, pin: &str) -> Option<Offer> {
        let offer = lock(&self.offers).remove(pin)?;
        self.desk.event(Event::AskClosed { id: pin.into() });
        Some(offer).filter(|o| o.at.elapsed() < OFFER_LASTS)
    }

    pub async fn offer(self: &Arc<Self>, pin: &str) -> Result<()> {
        let addrs = self.addresses(pin);
        let mut conn = self.first_of(&self.card(), &addrs, Some(pin)).await?;
        self.give_pass(pin, self.book.settings().permissions);
        if let Err(e) = conn.writer.json(&Open::Offer).await {
            self.take_pass(pin);
            return Err(e);
        }
        let service = self.clone();
        tokio::spawn(async move { service.serve_offer(conn).await });
        Ok(())
    }

    async fn serve_offer(self: Arc<Self>, mut conn: Conn) {
        let waited = conn.reader.json_within::<Open>(OFFER_LASTS).await;
        if let Ok(Open::Session {
            want,
            password,
            resume,
        }) = waited
        {
            let _ = host::run(&self, conn, want, password, resume).await;
        }
    }

    pub(crate) fn addresses(&self, pin: &str) -> Vec<SocketAddr> {
        let mut out = lock(&self.seen).addresses(pin);
        if let Some(known) = self.book.get(pin) {
            for addr in known.addrs {
                if !out.contains(&addr) {
                    out.push(addr);
                }
            }
        }
        out.retain(|a| a.port() != 0 && net::on_lan(a.ip()));
        out
    }

    pub(crate) async fn first_of(
        &self,
        me: &Card,
        addrs: &[SocketAddr],
        expected: Option<&str>,
    ) -> Result<Conn> {
        let mut tries: FuturesUnordered<_> = addrs
            .iter()
            .map(|addr| Conn::dial(&self.tls, me, *addr, expected, None, DIRECT))
            .collect();
        let mut worst = LinkError::Unreachable(says::NOT_FOUND.into());
        while let Some(tried) = tries.next().await {
            match tried {
                Ok(conn) => return Ok(conn),
                Err(e @ (LinkError::WrongDevice | LinkError::Version)) => worst = e,
                Err(e) if matches!(worst, LinkError::Unreachable(_)) => worst = e,
                Err(_) => {}
            }
        }
        Err(self.plainly(worst))
    }

    pub(crate) fn keep_found(&self, pin: &str, conn: Conn) {
        *lock(&self.found) = Some((pin.to_string(), Instant::now(), conn));
    }

    pub(crate) fn take_found(&self, pin: &str) -> Option<Conn> {
        let mut found = lock(&self.found);
        let fits = |(whose, at, _): &mut (String, Instant, Conn)| {
            whose == pin && at.elapsed() < FOUND_LASTS
        };
        found.take_if(fits).map(|(.., conn)| conn)
    }

    pub async fn dial(self: &Arc<Self>, pin: &str) -> Result<Conn> {
        let mut conn = self.reach(pin).await?;
        conn.welcome();
        Ok(conn)
    }

    async fn reach(self: &Arc<Self>, pin: &str) -> Result<Conn> {
        let me = self.card();
        let addrs = self.addresses(pin);
        let direct = self.first_of(&me, &addrs, Some(pin)).await;
        let failed = match direct {
            Ok(conn) => return Ok(conn),
            Err(e @ LinkError::Version) => return Err(e),
            Err(e) => e,
        };
        let found = if self.near(pin) {
            None
        } else {
            Some(self.search_for(pin).await?)
        };
        let fresh: Vec<SocketAddr> = self
            .addresses(pin)
            .into_iter()
            .filter(|a| !addrs.contains(a))
            .collect();
        if !fresh.is_empty() {
            if let Ok(conn) = self.first_of(&self.card(), &fresh, Some(pin)).await {
                return Ok(conn);
            }
        }
        let called = self.dial_back(pin).await;
        drop(found);
        called.map_err(|_| self.plainly(failed))
    }

    async fn search_for(self: &Arc<Self>, pin: &str) -> Result<Searching> {
        let searching = Searching::start(self).await?;
        let until = Instant::now() + SEARCH;
        while !self.near(pin) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let _ = tokio::time::timeout(left.min(Duration::from_millis(500)), self.someone_came())
                .await;
        }
        Ok(searching)
    }

    async fn dial_back(self: &Arc<Self>, pin: &str) -> Result<Conn> {
        let nonce = uuid::Uuid::new_v4().simple().to_string();
        let (tx, rx) = oneshot::channel();
        let live = lock(&self.viewed)
            .values()
            .find(|v| v.pin == pin && !v.alone())
            .cloned();
        let radios = lock(&self.seen).radios(pin);
        if live.is_none() && radios.is_empty() {
            return Err(LinkError::Unreachable("not seen nearby".into()));
        }
        {
            let mut waiting = lock(&self.waiting);
            waiting.retain(|_, (_, answer)| !answer.is_closed());
            waiting.insert(nonce.clone(), (pin.to_string(), tx));
        }
        if let Some(live) = live {
            live.tell(&ToHost::Dial {
                nonce: nonce.clone(),
            })
            .await?;
        } else if let Some(radio) = self.radio().await {
            lock(&self.calls).insert(pin.to_string(), nonce.clone());
            let beacon = Beacon::new(&self.card(), true, Some(nonce.clone()));
            for to in radios {
                radio.tell(&beacon, to).await;
            }
        }
        let got = tokio::time::timeout(CALL_BACK, rx).await;
        lock(&self.waiting).remove(&nonce);
        lock(&self.calls).remove(pin);
        match got {
            Ok(Ok(conn)) => Ok(conn),
            _ => Err(LinkError::Unreachable(says::NO_CALL_BACK.into())),
        }
    }

    pub(crate) async fn answer_dial(self: &Arc<Self>, pin: &str, from: SocketAddr, nonce: String) {
        if nonce.len() > 64 {
            return;
        }
        let addrs = self.addresses(pin);
        let Some(addr) = addrs.into_iter().find(|a| a.ip() == from.ip()) else {
            return;
        };
        let (Ok(turn), Some(seat)) = (
            self.calling.clone().try_acquire_owned(),
            self.seat(from.ip()),
        ) else {
            return;
        };
        if let Some(mut conn) = self.call_back(pin, addr, nonce).await {
            drop(turn);
            conn.seat = Some(seat);
            self.serve(conn).await;
        }
    }

    pub async fn dial_address(self: &Arc<Self>, address: &str) -> Result<Conn> {
        let address = address.to_string();
        let addrs = tokio::task::spawn_blocking(move || net::parse_address(&address))
            .await
            .map_err(|e| LinkError::Io(e.to_string()))??;
        self.first_of(&self.card(), &addrs, None).await
    }

    pub async fn open(self: &Arc<Self>, pin: &str, open: &Open) -> Result<Conn> {
        let mut conn = self.dial(pin).await?;
        conn.writer.json(open).await?;
        Ok(conn)
    }

    pub async fn open_files(self: &Arc<Self>, pin: &str) -> Result<Conn> {
        let mut conn = self.open(pin, &Open::Files).await?;
        conn.reader
            .json_within::<Answer>(DIRECT * 4)
            .await?
            .into_result()?;
        Ok(conn)
    }

    pub async fn open_tunnel(self: &Arc<Self>, pin: &str, host: &str, port: u16) -> Result<Conn> {
        let open = Open::Tunnel {
            host: host.into(),
            port,
        };
        let mut conn = self.open(pin, &open).await?;
        conn.reader
            .json_within::<Answer>(DIRECT * 4)
            .await?
            .into_result()?;
        Ok(conn)
    }

    pub async fn rpc(
        self: &Arc<Self>,
        pin: &str,
        path: &str,
        body: &Value,
        wait: Duration,
    ) -> Result<std::result::Result<Value, String>> {
        let open = Open::Rpc {
            path: path.into(),
            body: body.clone(),
        };
        let mut conn = self.open(pin, &open).await?;
        let answer: Answer = conn.reader.json_within(wait).await?;
        Ok(match answer.error {
            Some(text) => Err(text),
            None => Ok(answer.ok.unwrap_or(Value::Null)),
        })
    }

    pub fn wake(&self, pin: &str) -> Result<()> {
        let known = self
            .book
            .get(pin)
            .ok_or_else(|| LinkError::NotFound("that computer is not saved here".into()))?;
        net::wake(&known.macs)
    }

    pub fn remember(
        &self,
        card: &Card,
        addr: Option<SocketAddr>,
        macs: &[String],
    ) -> Result<Computer> {
        let known = self.book.met(card, addr, macs)?;
        self.desk.event(Event::Nearby);
        Ok(known)
    }

    pub fn protocol(&self) -> u32 {
        PROTOCOL
    }
}
