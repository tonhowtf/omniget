use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path as FsPath, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::rejection::QueryRejection;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::serve::{IncomingStream, Listener};
use axum::{Json, Router};
use futures::StreamExt;
use omniget_core::core::phone::convert::{
    asset_json, job_json, scrub_paths, AssetInput, JobInput, JobState,
};
use omniget_core::core::phone::devices::{PhoneDevice, PhoneState, MAX_DEVICES};
use omniget_core::core::phone::pairing::Pairing;
use omniget_core::core::phone::range::{self, RangeOutcome};
use omniget_core::core::phone::{
    self as proto, PairLink, PhoneError, RateLimit, CLOSE_REVOKED, CLOSE_STOPPED, DEFAULT_PORT,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Listener as _, Manager};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, mpsc, watch, OwnedSemaphorePermit, Semaphore};
use tokio_rustls::rustls;
use tokio_rustls::server::TlsStream;
use tokio_util::io::ReaderStream;

use super::remote;

pub const CHANGED_EVENT: &str = "phone-changed";
const MAX_CONNECTIONS: usize = 64;
const MAX_BODY_BYTES: usize = 16 * 1024;
const MAX_URL_BYTES: usize = 4096;
const MAX_THUMB_BYTES: u64 = 8 * 1024 * 1024;
const MAX_WS_INCOMING: usize = 16 * 1024;
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const SEND_TIMEOUT: Duration = Duration::from_secs(10);
const PING_EVERY: Duration = Duration::from_secs(20);
const PUSH_GAP: Duration = Duration::from_millis(250);
const PAIR_WINDOW_MS: i64 = 5 * 60 * 1000;
const PAIR_REQUESTS_PER_IP: usize = 12;
const ASSET_CACHE_CAP: usize = 2000;
const ASSET_LOOKUPS_PER_SNAPSHOT: usize = 50;

pub struct TlsIdentity {
    pub cert_der: Vec<u8>,
    pub key_pkcs8: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendEvent {
    Jobs,
    Library,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AddJob {
    pub url: String,
    #[serde(default)]
    pub quality: Option<String>,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(default)]
    pub audio_only: bool,
    #[serde(default)]
    pub preset: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LibQuery {
    pub q: Option<String>,
    pub kind: Option<String>,
    pub site: Option<String>,
    pub format: Option<String>,
    pub days: Option<i64>,
    pub tag: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobAction {
    Pause,
    Resume,
    Toggle,
    Cancel,
    Retry,
    Remove,
}

impl JobAction {
    fn parse(raw: &str) -> Option<Self> {
        Some(match raw {
            "pause" => Self::Pause,
            "resume" => Self::Resume,
            "toggle" => Self::Toggle,
            "cancel" => Self::Cancel,
            "retry" => Self::Retry,
            "remove" => Self::Remove,
            _ => return None,
        })
    }
}

pub struct AssetRecord {
    pub asset: AssetInput,
    pub file: Option<PathBuf>,
    pub thumb: Option<PathBuf>,
}

#[async_trait::async_trait]
pub trait PhoneBackend: Send + Sync + 'static {
    fn computer_name(&self) -> String;
    async fn jobs(&self) -> Vec<JobInput>;
    async fn add_job(&self, job: AddJob, from: &str) -> Result<JobInput, PhoneError>;
    async fn act(&self, id: u64, action: JobAction) -> Result<(), PhoneError>;
    async fn library(&self, query: LibQuery) -> Result<(Vec<AssetInput>, i64), PhoneError>;
    async fn asset(&self, id: i64) -> Result<AssetRecord, PhoneError>;
    async fn asset_of_finished(&self, job: &JobInput) -> Option<i64>;
    fn subscribe(&self) -> broadcast::Receiver<BackendEvent>;
    fn changed(&self) {}
    fn advertise(&self) -> bool {
        false
    }
}

#[derive(Clone)]
enum Push {
    Text(Arc<str>),
    Revoked(String),
}

struct Running {
    addr: SocketAddr,
    fingerprint: String,
    name: String,
    stop: watch::Sender<bool>,
    events: broadcast::Sender<Push>,
    advertised: bool,
    #[cfg(target_os = "macos")]
    _advert: Option<advert::Advert>,
}

struct Inner {
    state: PhoneState,
    pairing: Pairing,
    limiter: RateLimit,
    running: Option<Running>,
    last_error: Option<String>,
}

pub struct PhoneHub {
    dir: Option<PathBuf>,
    inner: Mutex<Inner>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingStatus {
    pub expires_at: i64,
    pub attempts_left: u32,
    pub voided: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub hosts: Vec<String>,
    pub name: String,
    pub fingerprint: Option<String>,
    pub advertised: bool,
    pub error: Option<String>,
    pub devices: usize,
    pub pairing: Option<PairingStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairOpen {
    pub qr_svg: String,
    pub digits: String,
    pub expires_at: i64,
    pub attempts_left: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceView {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub paired_at: i64,
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn lan_hosts() -> Vec<String> {
    remote::candidate_interfaces()
        .into_iter()
        .filter_map(|i| i.ip.parse::<IpAddr>().ok())
        .filter(|ip| ip.is_ipv4() && !ip.is_loopback() && remote::private_peer(*ip))
        .map(|ip| ip.to_string())
        .collect()
}

pub fn default_computer_name() -> String {
    let host = omniget_core::core::peer::local_exec::hostname();
    let short = host.trim().trim_end_matches(".local").trim();
    if short.is_empty() || short == "unknown-host" {
        "OmniGet".to_string()
    } else {
        short.to_string()
    }
}

static HUB: OnceLock<Arc<PhoneHub>> = OnceLock::new();

pub fn hub() -> Arc<PhoneHub> {
    HUB.get_or_init(|| {
        PhoneHub::new(omniget_core::core::paths::app_data_dir().map(|d| d.join("phone")))
    })
    .clone()
}

impl PhoneHub {
    pub fn new(dir: Option<PathBuf>) -> Arc<Self> {
        let state = dir
            .as_ref()
            .map(|d| PhoneState::load(&d.join("state.json")))
            .unwrap_or_default();
        Arc::new(Self {
            dir,
            inner: Mutex::new(Inner {
                state,
                pairing: Pairing::default(),
                limiter: RateLimit::new(PAIR_WINDOW_MS, PAIR_REQUESTS_PER_IP),
                running: None,
                last_error: None,
            }),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn persist(&self, inner: &Inner) {
        let Some(dir) = self.dir.as_ref() else {
            return;
        };
        if let Err(e) = inner.state.save(&dir.join("state.json")) {
            tracing::warn!("[phone] could not save the phone state: {e}");
        }
    }

    pub fn enabled(&self) -> bool {
        self.lock().state.enabled
    }

    pub fn set_enabled_flag(&self, on: bool) {
        let mut g = self.lock();
        if g.state.enabled != on {
            g.state.enabled = on;
            self.persist(&g);
        }
    }

    pub fn set_error(&self, error: Option<String>) {
        self.lock().last_error = error;
    }

    pub fn status(&self) -> PhoneStatus {
        let g = self.lock();
        let running = g.running.as_ref();
        PhoneStatus {
            enabled: g.state.enabled,
            running: running.is_some(),
            port: running.map(|r| r.addr.port()).unwrap_or(g.state.port),
            hosts: if running.is_some() {
                lan_hosts()
            } else {
                Vec::new()
            },
            name: running
                .map(|r| r.name.clone())
                .unwrap_or_else(default_computer_name),
            fingerprint: running.map(|r| r.fingerprint.clone()),
            advertised: running.is_some_and(|r| r.advertised),
            error: g.last_error.clone(),
            devices: g.state.devices.len(),
            pairing: g.pairing.view(now_ms()).map(|v| PairingStatus {
                expires_at: v.expires_at_ms,
                attempts_left: v.attempts_left,
                voided: v.void,
            }),
        }
    }

    pub fn devices(&self) -> Vec<DeviceView> {
        self.lock()
            .state
            .devices
            .iter()
            .map(|d| DeviceView {
                id: d.id.clone(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                paired_at: d.paired_at_ms,
            })
            .collect()
    }

    pub fn revoke(&self, id: &str) -> bool {
        let mut g = self.lock();
        if !g.state.revoke(id) {
            return false;
        }
        self.persist(&g);
        if let Some(r) = g.running.as_ref() {
            let _ = r.events.send(Push::Revoked(id.to_string()));
        }
        true
    }

    pub fn pair_open(&self) -> Result<PairOpen, String> {
        let mut g = self.lock();
        let Some(r) = g.running.as_ref() else {
            return Err("PHONE_NOT_RUNNING: turn the phone connection on first".into());
        };
        let (port, fp, name) = (r.addr.port(), r.fingerprint.clone(), r.name.clone());
        let hosts = lan_hosts();
        if hosts.is_empty() {
            return Err("PHONE_NO_NETWORK: this computer has no local network address".into());
        }
        let view = g.pairing.open(now_ms());
        let code = g.pairing.qr_code().unwrap_or_default().to_string();
        let link = PairLink {
            hosts,
            port,
            fp,
            code,
            name,
        };
        let qr_svg = match remote::render_qr(&link.to_uri()) {
            Ok(svg) => svg,
            Err(e) => {
                g.pairing.close();
                return Err(e);
            }
        };
        Ok(PairOpen {
            qr_svg,
            digits: view.digits,
            expires_at: view.expires_at_ms,
            attempts_left: view.attempts_left,
        })
    }

    pub fn pair_close(&self) {
        self.lock().pairing.close();
    }

    fn device_of(&self, headers: &HeaderMap) -> Result<PhoneDevice, PhoneError> {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| {
                v.strip_prefix("Bearer ")
                    .or_else(|| v.strip_prefix("bearer "))
            })
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .ok_or(PhoneError::Unauthorized)?;
        self.lock()
            .state
            .find_by_token(token)
            .cloned()
            .ok_or(PhoneError::Unauthorized)
    }

    fn has_device(&self, id: &str) -> bool {
        self.lock().state.devices.iter().any(|d| d.id == id)
    }

    fn admit(g: &mut Inner, ip: IpAddr, now: i64) -> Result<(), PhoneError> {
        if g.pairing.view(now).is_none() {
            return Ok(());
        }
        if !g.limiter.allow(&ip.to_string(), now) {
            return Err(PhoneError::RateLimited);
        }
        if g.state.devices.len() >= MAX_DEVICES {
            return Err(PhoneError::Failed(
                "too many paired phones, remove one on the computer first".into(),
            ));
        }
        Ok(())
    }

    fn enroll(
        &self,
        g: &mut Inner,
        name: &str,
        platform: &str,
        now: i64,
    ) -> Result<Value, PhoneError> {
        let (token, device) = g.state.add(name, platform, now)?;
        self.persist(g);
        let computer = g
            .running
            .as_ref()
            .map(|r| r.name.clone())
            .unwrap_or_default();
        Ok(json!({ "token": token, "device": device.id, "name": computer }))
    }

    fn pair_qr(
        &self,
        ip: IpAddr,
        code: &str,
        name: &str,
        platform: &str,
    ) -> Result<Value, PhoneError> {
        let now = now_ms();
        let mut g = self.lock();
        Self::admit(&mut g, ip, now)?;
        g.pairing.claim_qr(code, now)?;
        self.enroll(&mut g, name, platform, now)
    }

    fn pair_start(&self, ip: IpAddr, msg: &[u8]) -> Result<Value, PhoneError> {
        let now = now_ms();
        let mut g = self.lock();
        Self::admit(&mut g, ip, now)?;
        let Some((fp, name)) = g
            .running
            .as_ref()
            .map(|r| (r.fingerprint.clone(), r.name.clone()))
        else {
            return Err(PhoneError::PairClosed);
        };
        let reply = g.pairing.spake_start(msg, &fp, now)?;
        Ok(json!({
            "session": reply.session,
            "msg": proto::b64(&reply.msg),
            "confirm": proto::b64(&reply.confirm),
            "name": name,
        }))
    }

    fn pair_finish(
        &self,
        ip: IpAddr,
        session: &str,
        confirm: &[u8],
        name: &str,
        platform: &str,
    ) -> Result<Value, PhoneError> {
        let now = now_ms();
        let mut g = self.lock();
        Self::admit(&mut g, ip, now)?;
        g.pairing.spake_finish(session, confirm, now)?;
        self.enroll(&mut g, name, platform, now)
    }

    pub fn stop(&self) {
        let running = {
            let mut g = self.lock();
            g.pairing.close();
            g.running.take()
        };
        if let Some(r) = running {
            let _ = r.stop.send(true);
        }
    }

    pub async fn start(
        self: &Arc<Self>,
        backend: Arc<dyn PhoneBackend>,
        identity: &TlsIdentity,
        ip: IpAddr,
        port: Option<u16>,
    ) -> Result<SocketAddr, String> {
        if let Some(r) = self.lock().running.as_ref() {
            return Ok(r.addr);
        }
        let acceptor = acceptor_for(identity)?;
        let listener = match port {
            Some(p) => TcpListener::bind(SocketAddr::new(ip, p)).await,
            None => {
                let wanted = match self.lock().state.port {
                    0 => DEFAULT_PORT,
                    p => p,
                };
                match TcpListener::bind(SocketAddr::new(ip, wanted)).await {
                    Ok(l) => Ok(l),
                    Err(_) => TcpListener::bind(SocketAddr::new(ip, 0)).await,
                }
            }
        }
        .map_err(|e| format!("PHONE_BIND: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("PHONE_BIND: {e}"))?;
        let (stop_tx, stop_rx) = watch::channel(false);
        let (events, _) = broadcast::channel(64);
        let fingerprint = proto::fingerprint(&identity.cert_der);
        let name = backend.computer_name();
        let ctx = Ctx {
            hub: self.clone(),
            backend,
            name: Arc::from(name.as_str()),
            events: events.clone(),
            stop: stop_rx.clone(),
            known: Arc::new(Mutex::new(None)),
        };
        #[cfg(target_os = "macos")]
        let advert = if ctx.backend.advertise() {
            let (n, fp, p) = (name.clone(), fingerprint.clone(), addr.port());
            tokio::task::spawn_blocking(move || advert::Advert::register(&n, p, &fp))
                .await
                .ok()
                .flatten()
        } else {
            None
        };
        #[cfg(target_os = "macos")]
        let advertised = advert.is_some();
        #[cfg(not(target_os = "macos"))]
        let advertised = false;
        {
            let mut g = self.lock();
            if let Some(r) = g.running.as_ref() {
                return Ok(r.addr);
            }
            g.running = Some(Running {
                addr,
                fingerprint,
                name,
                stop: stop_tx,
                events,
                advertised,
                #[cfg(target_os = "macos")]
                _advert: advert,
            });
            g.last_error = None;
            if g.state.port != addr.port() && self.dir.is_some() {
                g.state.port = addr.port();
                self.persist(&g);
            }
        }
        let (conn_tx, conn_rx) = mpsc::channel(16);
        tokio::spawn(accept_loop(listener, acceptor, conn_tx, stop_rx.clone()));
        let app = router(ctx.clone()).into_make_service_with_connect_info::<PhonePeer>();
        let mut serve_stop = stop_rx;
        tokio::spawn(async move {
            let listener = PhoneListener {
                rx: conn_rx,
                local: addr,
            };
            let served = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = serve_stop.changed().await;
                })
                .await;
            if let Err(e) = served {
                tracing::warn!("[phone] listener ended: {e}");
            }
        });
        tokio::spawn(push_loop(ctx));
        Ok(addr)
    }
}

fn acceptor_for(identity: &TlsIdentity) -> Result<tokio_rustls::TlsAcceptor, String> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("PHONE_TLS: {e}"))?
        .with_no_client_auth()
        .with_single_cert(
            vec![rustls::pki_types::CertificateDer::from(
                identity.cert_der.clone(),
            )],
            rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
                identity.key_pkcs8.clone(),
            )),
        )
        .map_err(|e| format!("PHONE_TLS: {e}"))?;
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(tokio_rustls::TlsAcceptor::from(Arc::new(cfg)))
}

struct Guarded {
    inner: TlsStream<TcpStream>,
    _permit: OwnedSemaphorePermit,
}

impl AsyncRead for Guarded {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for Guarded {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

struct PhoneListener {
    rx: mpsc::Receiver<(Guarded, SocketAddr)>,
    local: SocketAddr,
}

impl Listener for PhoneListener {
    type Io = Guarded;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.rx.recv().await {
            Some(pair) => pair,
            None => std::future::pending().await,
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        Ok(self.local)
    }
}

#[derive(Clone, Copy, Debug)]
struct PhonePeer(SocketAddr);

impl axum::extract::connect_info::Connected<IncomingStream<'_, PhoneListener>> for PhonePeer {
    fn connect_info(stream: IncomingStream<'_, PhoneListener>) -> Self {
        PhonePeer(*stream.remote_addr())
    }
}

async fn accept_loop(
    listener: TcpListener,
    acceptor: tokio_rustls::TlsAcceptor,
    tx: mpsc::Sender<(Guarded, SocketAddr)>,
    mut stop: watch::Receiver<bool>,
) {
    let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
    loop {
        let accepted = tokio::select! {
            _ = stop.changed() => break,
            r = listener.accept() => r,
        };
        let Ok((stream, peer)) = accepted else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        if !remote::private_peer(peer.ip()) {
            continue;
        }
        let Ok(permit) = slots.clone().try_acquire_owned() else {
            continue;
        };
        let (acceptor, tx) = (acceptor.clone(), tx.clone());
        tokio::spawn(async move {
            let _ = stream.set_nodelay(true);
            if let Ok(Ok(tls)) =
                tokio::time::timeout(HANDSHAKE_TIMEOUT, acceptor.accept(stream)).await
            {
                let io = Guarded {
                    inner: tls,
                    _permit: permit,
                };
                let _ = tx.send((io, peer)).await;
            }
        });
    }
}

#[derive(Clone)]
struct Ctx {
    hub: Arc<PhoneHub>,
    backend: Arc<dyn PhoneBackend>,
    name: Arc<str>,
    events: broadcast::Sender<Push>,
    stop: watch::Receiver<bool>,
    known: Arc<Mutex<Option<HashMap<u64, bool>>>>,
}

impl Ctx {
    fn known(&self) -> MutexGuard<'_, Option<HashMap<u64, bool>>> {
        self.known.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn done_map(jobs: &[JobInput]) -> HashMap<u64, bool> {
        jobs.iter()
            .map(|j| (j.id, j.state == JobState::Done))
            .collect()
    }

    fn baseline(&self, jobs: &[JobInput]) {
        let mut g = self.known();
        if g.is_none() {
            *g = Some(Self::done_map(jobs));
        }
    }

    fn forget(&self) {
        *self.known() = None;
    }

    fn observe(&self, jobs: &[JobInput]) -> Vec<JobInput> {
        let mut g = self.known();
        let finished = match g.as_ref() {
            Some(prev) => jobs
                .iter()
                .filter(|j| j.state == JobState::Done && !prev.get(&j.id).copied().unwrap_or(false))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        *g = Some(Self::done_map(jobs));
        finished
    }
}

fn jobs_message(jobs: &[JobInput]) -> Arc<str> {
    let list: Vec<Value> = jobs.iter().map(job_json).collect();
    Arc::from(json!({ "type": "jobs", "jobs": list }).to_string())
}

fn job_updates(jobs: &[JobInput], sent: &mut Option<HashMap<u64, String>>) -> Vec<Arc<str>> {
    let now: HashMap<u64, String> = jobs
        .iter()
        .map(|j| (j.id, job_json(j).to_string()))
        .collect();
    let same_set = sent
        .as_ref()
        .is_some_and(|prev| prev.len() == now.len() && now.keys().all(|id| prev.contains_key(id)));
    let out = if same_set {
        let prev = sent.as_ref().expect("checked above");
        jobs.iter()
            .filter_map(|j| {
                let body = now.get(&j.id)?;
                (prev.get(&j.id) != Some(body))
                    .then(|| Arc::from(format!(r#"{{"type":"job","job":{body}}}"#)))
            })
            .collect()
    } else {
        vec![jobs_message(jobs)]
    };
    *sent = Some(now);
    out
}

async fn push_loop(ctx: Ctx) {
    let mut rx = ctx.backend.subscribe();
    let mut stop = ctx.stop.clone();
    let mut last = Instant::now() - PUSH_GAP;
    let mut sent: Option<HashMap<u64, String>> = None;
    loop {
        let (mut jobs, mut library) = (false, false);
        tokio::select! {
            _ = stop.changed() => break,
            ev = rx.recv() => match ev {
                Ok(BackendEvent::Jobs) => jobs = true,
                Ok(BackendEvent::Library) => library = true,
                Err(broadcast::error::RecvError::Lagged(_)) => jobs = true,
                Err(broadcast::error::RecvError::Closed) => break,
            },
        }
        let wait = PUSH_GAP.saturating_sub(last.elapsed());
        if !wait.is_zero() {
            tokio::select! {
                _ = stop.changed() => break,
                _ = tokio::time::sleep(wait) => {}
            }
        }
        while let Some(more) = match rx.try_recv() {
            Ok(ev) => Some(ev),
            Err(broadcast::error::TryRecvError::Lagged(_)) => Some(BackendEvent::Jobs),
            Err(_) => None,
        } {
            match more {
                BackendEvent::Jobs => jobs = true,
                BackendEvent::Library => library = true,
            }
        }
        if ctx.events.receiver_count() == 0 {
            ctx.forget();
            sent = None;
            continue;
        }
        if jobs {
            let list = ctx.backend.jobs().await;
            let finished = ctx.observe(&list);
            for msg in job_updates(&list, &mut sent) {
                let _ = ctx.events.send(Push::Text(msg));
            }
            for job in finished {
                let asset = ctx.backend.asset_of_finished(&job).await;
                let msg = json!({
                    "type": "finished",
                    "id": job.id,
                    "title": scrub_paths(job.title.trim()),
                    "asset_id": asset,
                });
                let _ = ctx.events.send(Push::Text(Arc::from(msg.to_string())));
                library = true;
            }
        }
        if library {
            let msg = json!({ "type": "library" }).to_string();
            let _ = ctx.events.send(Push::Text(Arc::from(msg)));
        }
        last = Instant::now();
    }
}

fn fail(e: PhoneError) -> Response {
    let status = StatusCode::from_u16(e.status()).unwrap_or(StatusCode::BAD_REQUEST);
    (status, Json(e.body())).into_response()
}

fn parse<T: DeserializeOwned>(body: &Bytes) -> Result<T, PhoneError> {
    if body.is_empty() || body.len() > MAX_BODY_BYTES {
        return Err(PhoneError::BadRequest("invalid request size".into()));
    }
    serde_json::from_slice(body).map_err(|_| PhoneError::BadRequest("malformed request".into()))
}

async fn not_allowed() -> Response {
    fail(PhoneError::NotAllowed)
}

fn router(ctx: Ctx) -> Router {
    Router::new()
        .route("/v1/info", get(info))
        .route("/v1/pair", post(pair))
        .route("/v1/pair/start", post(pair_start))
        .route("/v1/pair/finish", post(pair_finish))
        .route("/v1/me", get(me))
        .route("/v1/jobs", get(jobs_list).post(jobs_add))
        .route("/v1/jobs/{id}/action", post(jobs_action))
        .route("/v1/library", get(library_list))
        .route("/v1/library/{id}", get(library_get))
        .route("/v1/library/{id}/thumb", get(library_thumb))
        .route("/v1/library/{id}/file", get(library_file))
        .route("/v1/events", get(events))
        .fallback(not_allowed)
        .method_not_allowed_fallback(not_allowed)
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .with_state(ctx)
}

async fn info(State(ctx): State<Ctx>) -> Response {
    Json(json!({
        "app": "omniget",
        "v": proto::VERSION,
        "version": env!("CARGO_PKG_VERSION"),
        "name": &*ctx.name,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PairBody {
    code: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    platform: String,
}

async fn pair(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<PhonePeer>,
    body: Bytes,
) -> Response {
    let paired = parse::<PairBody>(&body)
        .and_then(|b| ctx.hub.pair_qr(peer.0.ip(), &b.code, &b.name, &b.platform));
    ctx.backend.changed();
    match paired {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct StartBody {
    msg: String,
}

async fn pair_start(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<PhonePeer>,
    body: Bytes,
) -> Response {
    let started = parse::<StartBody>(&body).and_then(|b| {
        let msg = proto::unb64(&b.msg).unwrap_or_default();
        ctx.hub.pair_start(peer.0.ip(), &msg)
    });
    ctx.backend.changed();
    match started {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct FinishBody {
    session: String,
    confirm: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    platform: String,
}

async fn pair_finish(
    State(ctx): State<Ctx>,
    ConnectInfo(peer): ConnectInfo<PhonePeer>,
    body: Bytes,
) -> Response {
    let paired = parse::<FinishBody>(&body).and_then(|b| {
        let confirm = proto::unb64(&b.confirm).unwrap_or_default();
        ctx.hub
            .pair_finish(peer.0.ip(), &b.session, &confirm, &b.name, &b.platform)
    });
    ctx.backend.changed();
    match paired {
        Ok(v) => Json(v).into_response(),
        Err(e) => fail(e),
    }
}

async fn me(State(ctx): State<Ctx>, headers: HeaderMap) -> Response {
    match ctx.hub.device_of(&headers) {
        Ok(d) => Json(json!({
            "device": d.id,
            "name": d.name,
            "computer": &*ctx.name,
            "version": env!("CARGO_PKG_VERSION"),
        }))
        .into_response(),
        Err(e) => fail(e),
    }
}

async fn jobs_list(State(ctx): State<Ctx>, headers: HeaderMap) -> Response {
    if let Err(e) = ctx.hub.device_of(&headers) {
        return fail(e);
    }
    let list: Vec<Value> = ctx.backend.jobs().await.iter().map(job_json).collect();
    Json(list).into_response()
}

async fn jobs_add(State(ctx): State<Ctx>, headers: HeaderMap, body: Bytes) -> Response {
    let device = match ctx.hub.device_of(&headers) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    let job = match parse::<AddJob>(&body) {
        Ok(j) => j,
        Err(e) => return fail(e),
    };
    match ctx.backend.add_job(job, &device.name).await {
        Ok(created) => Json(job_json(&created)).into_response(),
        Err(e) => fail(e),
    }
}

#[derive(Deserialize)]
struct ActionBody {
    action: String,
}

async fn jobs_action(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    Path(id): Path<String>,
    body: Bytes,
) -> Response {
    if let Err(e) = ctx.hub.device_of(&headers) {
        return fail(e);
    }
    let Ok(id) = id.parse::<u64>() else {
        return fail(PhoneError::NotFound);
    };
    let action = match parse::<ActionBody>(&body) {
        Ok(b) => b.action,
        Err(e) => return fail(e),
    };
    let Some(action) = JobAction::parse(action.trim()) else {
        return fail(PhoneError::NotAllowed);
    };
    match ctx.backend.act(id, action).await {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(e) => fail(e),
    }
}

async fn library_list(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    query: Result<Query<LibQuery>, QueryRejection>,
) -> Response {
    if let Err(e) = ctx.hub.device_of(&headers) {
        return fail(e);
    }
    let Ok(Query(query)) = query else {
        return fail(PhoneError::BadRequest("malformed query".into()));
    };
    match ctx.backend.library(query).await {
        Ok((items, total)) => {
            let items: Vec<Value> = items.iter().map(asset_json).collect();
            Json(json!({ "items": items, "total": total })).into_response()
        }
        Err(e) => fail(e),
    }
}

async fn asset_record(ctx: &Ctx, headers: &HeaderMap, id: &str) -> Result<AssetRecord, PhoneError> {
    ctx.hub.device_of(headers)?;
    let id = id.parse::<i64>().map_err(|_| PhoneError::NotFound)?;
    ctx.backend.asset(id).await
}

async fn library_get(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    match asset_record(&ctx, &headers, &id).await {
        Ok(rec) => Json(asset_json(&rec.asset)).into_response(),
        Err(e) => fail(e),
    }
}

async fn library_thumb(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let rec = match asset_record(&ctx, &headers, &id).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let Some(path) = rec.thumb else {
        return fail(PhoneError::NotFound);
    };
    let small = tokio::fs::metadata(&path)
        .await
        .is_ok_and(|m| m.is_file() && m.len() <= MAX_THUMB_BYTES);
    if !small {
        return fail(PhoneError::NotFound);
    }
    let Ok(bytes) = tokio::fs::read(&path).await else {
        return fail(PhoneError::NotFound);
    };
    let mime = super::library::guess_content_type(&path);
    ([(header::CONTENT_TYPE, mime)], bytes).into_response()
}

async fn library_file(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let rec = match asset_record(&ctx, &headers, &id).await {
        Ok(r) => r,
        Err(e) => return fail(e),
    };
    let Some(path) = rec.file else {
        return fail(PhoneError::NotFound);
    };
    serve_file(&path, &rec.asset.title, &headers, ctx.stop.clone()).await
}

fn set_header(resp: &mut Response, name: header::HeaderName, value: &str) {
    if let Ok(v) = HeaderValue::from_str(value) {
        resp.headers_mut().insert(name, v);
    }
}

async fn serve_file(
    path: &FsPath,
    title: &str,
    headers: &HeaderMap,
    mut stop: watch::Receiver<bool>,
) -> Response {
    let Ok(mut file) = tokio::fs::File::open(path).await else {
        return fail(PhoneError::NotFound);
    };
    let Ok(meta) = file.metadata().await else {
        return fail(PhoneError::NotFound);
    };
    if !meta.is_file() {
        return fail(PhoneError::NotFound);
    }
    let total = meta.len();
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let tag = range::etag(total, modified);
    let text = |name: header::HeaderName| headers.get(name).and_then(|v| v.to_str().ok());
    let outcome = range::resolve(text(header::RANGE), text(header::IF_RANGE), &tag, total);
    let (status, start, len) = match outcome {
        RangeOutcome::Unsatisfiable => {
            let mut resp = fail(PhoneError::Range);
            set_header(
                &mut resp,
                header::CONTENT_RANGE,
                &format!("bytes */{total}"),
            );
            set_header(&mut resp, header::ETAG, &tag);
            return resp;
        }
        RangeOutcome::Full => (StatusCode::OK, 0, total),
        RangeOutcome::Partial { start, end } => {
            (StatusCode::PARTIAL_CONTENT, start, end - start + 1)
        }
    };
    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return fail(PhoneError::Failed("could not read the file".into()));
    }
    let stream = ReaderStream::new(file.take(len)).take_until(Box::pin(async move {
        let _ = stop.changed().await;
    }));
    let mut resp = Response::new(Body::from_stream(stream));
    *resp.status_mut() = status;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    set_header(
        &mut resp,
        header::CONTENT_TYPE,
        super::library::guess_content_type(path),
    );
    set_header(&mut resp, header::ACCEPT_RANGES, "bytes");
    set_header(&mut resp, header::ETAG, &tag);
    set_header(&mut resp, header::CONTENT_LENGTH, &len.to_string());
    set_header(
        &mut resp,
        header::CONTENT_DISPOSITION,
        &range::content_disposition(title, ext),
    );
    if status == StatusCode::PARTIAL_CONTENT {
        let end = start + len - 1;
        set_header(
            &mut resp,
            header::CONTENT_RANGE,
            &format!("bytes {start}-{end}/{total}"),
        );
    }
    resp
}

async fn events(
    State(ctx): State<Ctx>,
    headers: HeaderMap,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Response {
    let device = match ctx.hub.device_of(&headers) {
        Ok(d) => d,
        Err(e) => return fail(e),
    };
    let Ok(ws) = ws else {
        return fail(PhoneError::BadRequest("websocket upgrade expected".into()));
    };
    ws.max_message_size(MAX_WS_INCOMING)
        .max_frame_size(MAX_WS_INCOMING)
        .on_upgrade(move |socket| event_socket(socket, ctx, device.id))
}

async fn send(socket: &mut WebSocket, msg: Message) -> bool {
    matches!(
        tokio::time::timeout(SEND_TIMEOUT, socket.send(msg)).await,
        Ok(Ok(()))
    )
}

async fn close(socket: &mut WebSocket, code: u16, reason: &'static str) {
    let frame = CloseFrame {
        code,
        reason: reason.into(),
    };
    let _ = send(socket, Message::Close(Some(frame))).await;
}

async fn send_snapshot(socket: &mut WebSocket, ctx: &Ctx) -> bool {
    let jobs = ctx.backend.jobs().await;
    ctx.baseline(&jobs);
    send(socket, Message::Text(jobs_message(&jobs).as_ref().into())).await
}

async fn event_socket(mut socket: WebSocket, ctx: Ctx, device: String) {
    let mut rx = ctx.events.subscribe();
    let mut stop = ctx.stop.clone();
    if *stop.borrow() {
        close(&mut socket, CLOSE_STOPPED, "stopped").await;
        return;
    }
    if !send_snapshot(&mut socket, &ctx).await {
        return;
    }
    let mut ping = tokio::time::interval_at(tokio::time::Instant::now() + PING_EVERY, PING_EVERY);
    loop {
        tokio::select! {
            _ = stop.changed() => {
                close(&mut socket, CLOSE_STOPPED, "stopped").await;
                break;
            }
            pushed = rx.recv() => match pushed {
                Ok(Push::Text(text)) => {
                    if !send(&mut socket, Message::Text(text.as_ref().into())).await {
                        break;
                    }
                }
                Ok(Push::Revoked(id)) => {
                    if id == device {
                        close(&mut socket, CLOSE_REVOKED, "revoked").await;
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    if !send_snapshot(&mut socket, &ctx).await {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => {
                    close(&mut socket, CLOSE_STOPPED, "stopped").await;
                    break;
                }
            },
            _ = ping.tick() => {
                if !ctx.hub.has_device(&device) {
                    close(&mut socket, CLOSE_REVOKED, "revoked").await;
                    break;
                }
                if !send(&mut socket, Message::Ping(Bytes::new())).await {
                    break;
                }
            }
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
        }
    }
}

#[cfg(target_os = "macos")]
mod advert {
    use std::ffi::{c_char, c_void, CString};

    const MAX_INSTANCE_BYTES: usize = 63;

    extern "C" {
        fn DNSServiceRegister(
            sd_ref: *mut *mut c_void,
            flags: u32,
            interface_index: u32,
            name: *const c_char,
            regtype: *const c_char,
            domain: *const c_char,
            host: *const c_char,
            port: u16,
            txt_len: u16,
            txt_record: *const c_void,
            callback: *const c_void,
            context: *mut c_void,
        ) -> i32;
        fn DNSServiceRefDeallocate(sd_ref: *mut c_void);
    }

    pub struct Advert(*mut c_void);

    // SAFETY: the handle is an opaque connection to the system resolver that is
    // only used once more, by `Drop`, so moving it to another thread is sound.
    unsafe impl Send for Advert {}

    fn instance_name(name: &str) -> String {
        let mut out = String::new();
        for ch in name.chars().filter(|c| !c.is_control()) {
            if out.len() + ch.len_utf8() > MAX_INSTANCE_BYTES {
                break;
            }
            out.push(ch);
        }
        out
    }

    pub fn txt_record(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (k, v) in pairs {
            let mut entry = format!("{k}={v}").into_bytes();
            entry.truncate(255);
            out.push(entry.len() as u8);
            out.extend_from_slice(&entry);
        }
        out
    }

    impl Advert {
        pub fn register(name: &str, port: u16, fingerprint: &str) -> Option<Self> {
            let instance = instance_name(name);
            let c_name = CString::new(instance.clone()).ok()?;
            let c_type = CString::new(omniget_core::core::phone::SERVICE_TYPE).ok()?;
            let txt = txt_record(&[("v", "1"), ("fp", fingerprint), ("name", &instance)]);
            let mut handle: *mut c_void = std::ptr::null_mut();
            // SAFETY: every pointer outlives the call, the TXT length matches its
            // buffer, and a null callback is allowed by dns_sd for fire-and-forget
            // registrations; the port is passed in network byte order as required.
            let rc = unsafe {
                DNSServiceRegister(
                    &mut handle,
                    0,
                    0,
                    c_name.as_ptr(),
                    c_type.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    port.to_be(),
                    txt.len() as u16,
                    txt.as_ptr().cast(),
                    std::ptr::null(),
                    std::ptr::null_mut(),
                )
            };
            if rc != 0 || handle.is_null() {
                tracing::warn!("[phone] Bonjour registration failed: {rc}");
                return None;
            }
            Some(Self(handle))
        }
    }

    impl Drop for Advert {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful DNSServiceRegister and is
            // released exactly once; this also withdraws the advertisement.
            unsafe { DNSServiceRefDeallocate(self.0) }
        }
    }
}

pub struct AppBackend {
    app: AppHandle,
    events: broadcast::Sender<BackendEvent>,
    from: Mutex<HashMap<u64, String>>,
    assets: Mutex<HashMap<u64, Option<i64>>>,
    forward: tokio::task::JoinHandle<()>,
    progress: tauri::EventId,
}

impl Drop for AppBackend {
    fn drop(&mut self) {
        self.app.unlisten(self.progress);
        self.forward.abort();
    }
}

fn state_of(status: &crate::core::queue::QueueStatus) -> (JobState, Option<String>) {
    use crate::core::queue::QueueStatus;
    match status {
        QueueStatus::Queued => (JobState::Queue, None),
        QueueStatus::Active => (JobState::Run, None),
        QueueStatus::Paused => (JobState::Pause, None),
        QueueStatus::Seeding | QueueStatus::Complete { success: true } => (JobState::Done, None),
        QueueStatus::Complete { success: false } => (JobState::Failed, None),
        QueueStatus::Error { message, .. } => (JobState::Failed, Some(message.clone())),
    }
}

fn job_input(
    info: &crate::core::queue::QueueItemInfo,
    from: Option<String>,
    asset_id: Option<i64>,
) -> JobInput {
    let (state, error) = state_of(&info.status);
    let audio_only = info.download_mode.as_deref() == Some("audio");
    JobInput {
        id: info.id,
        url: info.url.clone(),
        platform: info.platform.clone(),
        title: info.title.clone(),
        state,
        error,
        downloaded_bytes: info.downloaded_bytes,
        total_bytes: info.total_bytes.or(info.file_size_bytes),
        speed_bytes_per_sec: info.speed_bytes_per_sec,
        thumbnail_url: info.thumbnail_url.clone(),
        format: info.quality.clone(),
        audio_only,
        duration_seconds: info.duration_seconds,
        merging: info
            .phase
            .as_deref()
            .is_some_and(|p| p == "postprocessing" || p.contains("merg")),
        finished_at_ms: info.finished_at_ms,
        from,
        asset_id,
    }
}

fn asset_input(item: &omniget_core::core::media_library::LibraryItem) -> AssetRecord {
    let file = Some(PathBuf::from(&item.file_path)).filter(|p| p.is_file());
    let thumb = Some(PathBuf::from(&item.thumb_path)).filter(|p| {
        let image = p
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .is_some_and(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp"));
        image && !item.thumb_path.trim().is_empty() && p.is_absolute() && p.is_file()
    });
    AssetRecord {
        asset: AssetInput {
            id: item.id,
            kind: item.kind.as_str().to_string(),
            title: item.title.clone(),
            description: item.description.clone(),
            source_url: item.source_url.clone(),
            source_site: item.source_site.clone(),
            format: item.format.clone(),
            width: item.width,
            height: item.height,
            duration_secs: item.duration_secs,
            size_bytes: item.size_bytes,
            tags: item.tags.clone(),
            created_at: item.created_at,
            is_live: item.is_live,
            exists: file.is_some(),
            has_thumb: thumb.is_some(),
        },
        file,
        thumb,
    }
}

fn quality_of(raw: Option<&str>) -> Option<String> {
    let q = raw?.trim().to_ascii_lowercase();
    let digits = q.strip_suffix('p')?;
    let valid = (3..=4).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit());
    valid.then_some(q)
}

fn clean_url(raw: &str) -> Result<String, PhoneError> {
    let trimmed = raw.trim();
    let bad = || PhoneError::BadRequest("the link is not a valid http(s) address".into());
    if trimmed.is_empty() || trimmed.len() > MAX_URL_BYTES {
        return Err(bad());
    }
    let normalized = crate::core::url_resolver::normalize_input_url(trimmed);
    let parsed = url::Url::parse(&normalized).map_err(|_| bad())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(bad());
    }
    Ok(normalized)
}

async fn lookup_assets(urls: Vec<(u64, String)>) -> Vec<(u64, Option<i64>)> {
    use omniget_core::core::media_library as lib;
    tokio::task::spawn_blocking(move || {
        lib::with_default(|conn| {
            Ok(urls
                .iter()
                .map(|(id, url)| {
                    let found = lib::check_url_downloaded(conn, url).ok().flatten();
                    (*id, found.map(|item| item.id))
                })
                .collect::<Vec<_>>())
        })
        .unwrap_or_default()
    })
    .await
    .unwrap_or_default()
}

impl AppBackend {
    pub fn new(app: AppHandle) -> Arc<Self> {
        let (events, _) = broadcast::channel(16);
        let tx = events.clone();
        let forward = tokio::spawn(async move {
            let mut rx = crate::core::queue::subscribe_queue_snapshots();
            while !matches!(rx.recv().await, Err(broadcast::error::RecvError::Closed)) {
                let _ = tx.send(BackendEvent::Jobs);
            }
        });
        let tx = events.clone();
        let progress = app.listen("queue-item-progress", move |_| {
            let _ = tx.send(BackendEvent::Jobs);
        });
        Arc::new(Self {
            app,
            events,
            from: Mutex::new(HashMap::new()),
            assets: Mutex::new(HashMap::new()),
            forward,
            progress,
        })
    }

    fn origin_of(&self, id: u64) -> Option<String> {
        self.from
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
    }

    fn remember_assets(&self, found: Vec<(u64, Option<i64>)>) {
        let mut g = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() + found.len() > ASSET_CACHE_CAP {
            g.clear();
        }
        g.extend(found);
    }

    async fn raw_jobs(&self) -> Vec<crate::core::queue::QueueItemInfo> {
        let state = self.app.state::<crate::AppState>();
        let queue = state.download_queue.lock().await;
        queue.get_state()
    }

    async fn inputs(&self, raw: Vec<crate::core::queue::QueueItemInfo>) -> Vec<JobInput> {
        let missing: Vec<(u64, String)> = {
            let g = self.assets.lock().unwrap_or_else(|e| e.into_inner());
            raw.iter()
                .filter(|i| state_of(&i.status).0 == JobState::Done && !g.contains_key(&i.id))
                .take(ASSET_LOOKUPS_PER_SNAPSHOT)
                .map(|i| (i.id, i.url.clone()))
                .collect()
        };
        if !missing.is_empty() {
            let found = lookup_assets(missing).await;
            self.remember_assets(found);
        }
        let shown = crate::core::queue::redacted_for_display(raw);
        let assets = self.assets.lock().unwrap_or_else(|e| e.into_inner());
        shown
            .iter()
            .map(|i| {
                let asset = assets.get(&i.id).copied().flatten();
                job_input(i, self.origin_of(i.id), asset)
            })
            .collect()
    }
}

#[async_trait::async_trait]
impl PhoneBackend for AppBackend {
    fn computer_name(&self) -> String {
        default_computer_name()
    }

    async fn jobs(&self) -> Vec<JobInput> {
        let raw = self.raw_jobs().await;
        self.inputs(raw).await
    }

    async fn add_job(&self, job: AddJob, from: &str) -> Result<JobInput, PhoneError> {
        let url = clean_url(&job.url)?;
        let settings = crate::storage::config::load_settings(&self.app);
        let folder = &settings.download.default_output_dir;
        if folder.as_os_str().is_empty() || !folder.is_dir() {
            return Err(PhoneError::Failed(
                "choose a default download folder on the computer first".into(),
            ));
        }
        let mode = job.audio_only.then(|| "audio".to_string());
        let quality = quality_of(job.quality.as_deref());
        crate::external_url::queue_url_with_quality(&self.app, url.clone(), false, mode, quality)
            .await
            .map_err(|e| PhoneError::Failed(scrub_paths(&e)))?;
        let wanted = crate::core::queue::canonicalize_url_for_dedup(&url);
        let raw = self.raw_jobs().await;
        let created = raw
            .into_iter()
            .filter(|i| crate::core::queue::canonicalize_url_for_dedup(&i.url) == wanted)
            .max_by_key(|i| i.id)
            .ok_or_else(|| PhoneError::Failed("the download could not be queued".into()))?;
        {
            let mut g = self.from.lock().unwrap_or_else(|e| e.into_inner());
            if g.len() >= ASSET_CACHE_CAP {
                g.clear();
            }
            g.entry(created.id).or_insert_with(|| from.to_string());
        }
        self.inputs(vec![created])
            .await
            .pop()
            .ok_or_else(|| PhoneError::Failed("the download could not be queued".into()))
    }

    async fn act(&self, id: u64, action: JobAction) -> Result<(), PhoneError> {
        use crate::commands::downloads as dl;
        let current = self
            .raw_jobs()
            .await
            .into_iter()
            .find(|i| i.id == id)
            .map(|i| state_of(&i.status).0)
            .ok_or(PhoneError::NotFound)?;
        let action = match (action, current) {
            (JobAction::Toggle, JobState::Pause) => JobAction::Resume,
            (JobAction::Toggle, JobState::Run | JobState::Queue) => JobAction::Pause,
            (JobAction::Toggle, _) => return Err(PhoneError::NotAllowed),
            (other, _) => other,
        };
        let app = self.app.clone();
        let state = self.app.state::<crate::AppState>();
        let done = match action {
            JobAction::Pause => dl::pause_download(app, state, id).await,
            JobAction::Resume => dl::resume_download(app, state, id).await,
            JobAction::Cancel => dl::cancel_generic_download(app, state, id).await,
            JobAction::Retry => dl::retry_download(app, state, id).await,
            JobAction::Remove => dl::remove_download(app, state, id, Some(false), None).await,
            JobAction::Toggle => return Err(PhoneError::NotAllowed),
        };
        done.map(|_| ())
            .map_err(|e| PhoneError::Failed(scrub_paths(&e)))
    }

    async fn library(&self, query: LibQuery) -> Result<(Vec<AssetInput>, i64), PhoneError> {
        use omniget_core::core::media_library as lib;
        let q = lib::LibraryQuery {
            q: query.q,
            kind: query.kind,
            site: query.site,
            format: query.format,
            tag: query.tag,
            days: query.days,
            limit: query.limit.map(|n| n as usize),
            offset: query.offset.map(|n| n as usize),
            ..Default::default()
        };
        tokio::task::spawn_blocking(move || {
            let page = lib::with_default(|conn| lib::query_items(conn, &q))
                .map_err(|_| PhoneError::Failed("the library could not be read".into()))?;
            let items = page.items.iter().map(|i| asset_input(i).asset).collect();
            Ok((items, page.total))
        })
        .await
        .map_err(|_| PhoneError::Failed("the library could not be read".into()))?
    }

    async fn asset(&self, id: i64) -> Result<AssetRecord, PhoneError> {
        use omniget_core::core::media_library as lib;
        tokio::task::spawn_blocking(move || {
            lib::with_default(|conn| lib::get_item(conn, id))
                .map(|item| asset_input(&item))
                .map_err(|_| PhoneError::NotFound)
        })
        .await
        .map_err(|_| PhoneError::NotFound)?
    }

    async fn asset_of_finished(&self, job: &JobInput) -> Option<i64> {
        let url = self
            .raw_jobs()
            .await
            .into_iter()
            .find(|i| i.id == job.id)
            .map(|i| i.url)?;
        for attempt in 0..3 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
            let found = lookup_assets(vec![(job.id, url.clone())]).await;
            if found.iter().any(|(_, asset)| asset.is_some()) {
                let asset = found.first().and_then(|(_, a)| *a);
                self.remember_assets(found);
                return asset;
            }
        }
        None
    }

    fn subscribe(&self) -> broadcast::Receiver<BackendEvent> {
        self.events.subscribe()
    }

    fn changed(&self) {
        let _ = self.app.emit(CHANGED_EVENT, ());
    }

    fn advertise(&self) -> bool {
        true
    }
}

fn app_identity() -> Result<TlsIdentity, String> {
    let id = remote::tls::identity()?;
    Ok(TlsIdentity {
        cert_der: id.cert_der.clone(),
        key_pkcs8: id.key_pkcs8.clone(),
    })
}

pub async fn start_for_app(app: &AppHandle) -> Result<PhoneStatus, String> {
    let h = hub();
    let started = match app_identity() {
        Ok(identity) => {
            let backend: Arc<dyn PhoneBackend> = AppBackend::new(app.clone());
            h.start(backend, &identity, IpAddr::V4(Ipv4Addr::UNSPECIFIED), None)
                .await
        }
        Err(e) => Err(e),
    };
    match started {
        Ok(_) => {
            h.set_enabled_flag(true);
            Ok(h.status())
        }
        Err(e) => {
            h.set_error(Some(e.clone()));
            Err(e)
        }
    }
}

pub fn stop_for_app() -> PhoneStatus {
    let h = hub();
    h.stop();
    h.set_enabled_flag(false);
    h.set_error(None);
    h.status()
}

pub async fn boot(app: AppHandle) {
    let h = hub();
    if !h.enabled() {
        return;
    }
    let Ok(identity) = app_identity() else {
        h.set_error(Some("PHONE_TLS: no identity".into()));
        return;
    };
    let backend: Arc<dyn PhoneBackend> = AppBackend::new(app);
    if let Err(e) = h
        .start(backend, &identity, IpAddr::V4(Ipv4Addr::UNSPECIFIED), None)
        .await
    {
        tracing::warn!("[phone] could not restore the phone listener: {e}");
        h.set_error(Some(e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spake2::{Ed25519Group, Identity, Password, Spake2};
    use tokio_tungstenite::tungstenite;

    struct FakeBackend {
        jobs: Mutex<Vec<JobInput>>,
        events: broadcast::Sender<BackendEvent>,
        file: PathBuf,
    }

    fn job(id: u64, state: JobState) -> JobInput {
        JobInput {
            id,
            url: format!("https://example.com/v/{id}"),
            platform: "generic".into(),
            title: format!("Video {id}"),
            state,
            error: None,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bytes_per_sec: 0.0,
            thumbnail_url: None,
            format: None,
            audio_only: false,
            duration_seconds: None,
            merging: false,
            finished_at_ms: None,
            from: None,
            asset_id: None,
        }
    }

    fn asset(id: i64) -> AssetInput {
        AssetInput {
            id,
            kind: "video".into(),
            title: "Sample clip".into(),
            description: String::new(),
            source_url: "https://example.com/v/1".into(),
            source_site: "example".into(),
            format: "mp4".into(),
            width: None,
            height: None,
            duration_secs: None,
            size_bytes: 16,
            tags: Vec::new(),
            created_at: 1,
            is_live: false,
            exists: true,
            has_thumb: false,
        }
    }

    #[async_trait::async_trait]
    impl PhoneBackend for FakeBackend {
        fn computer_name(&self) -> String {
            "Test Mac".into()
        }

        async fn jobs(&self) -> Vec<JobInput> {
            self.jobs.lock().unwrap().clone()
        }

        async fn add_job(&self, add: AddJob, from: &str) -> Result<JobInput, PhoneError> {
            let mut created = job(77, JobState::Queue);
            created.url = add.url;
            created.from = Some(from.to_string());
            self.jobs.lock().unwrap().push(created.clone());
            let _ = self.events.send(BackendEvent::Jobs);
            Ok(created)
        }

        async fn act(&self, id: u64, action: JobAction) -> Result<(), PhoneError> {
            let mut jobs = self.jobs.lock().unwrap();
            let found = jobs
                .iter_mut()
                .find(|j| j.id == id)
                .ok_or(PhoneError::NotFound)?;
            if action == JobAction::Pause {
                found.state = JobState::Pause;
            }
            Ok(())
        }

        async fn library(&self, _query: LibQuery) -> Result<(Vec<AssetInput>, i64), PhoneError> {
            Ok((vec![asset(9)], 1))
        }

        async fn asset(&self, id: i64) -> Result<AssetRecord, PhoneError> {
            if id != 9 {
                return Err(PhoneError::NotFound);
            }
            Ok(AssetRecord {
                asset: asset(9),
                file: Some(self.file.clone()),
                thumb: None,
            })
        }

        async fn asset_of_finished(&self, _job: &JobInput) -> Option<i64> {
            Some(9)
        }

        fn subscribe(&self) -> broadcast::Receiver<BackendEvent> {
            self.events.subscribe()
        }
    }

    #[derive(Debug)]
    struct PinnedFingerprint {
        want: String,
        provider: Arc<rustls::crypto::CryptoProvider>,
    }

    impl rustls::client::danger::ServerCertVerifier for PinnedFingerprint {
        fn verify_server_cert(
            &self,
            end_entity: &rustls::pki_types::CertificateDer<'_>,
            _intermediates: &[rustls::pki_types::CertificateDer<'_>],
            _server_name: &rustls::pki_types::ServerName<'_>,
            _ocsp: &[u8],
            _now: rustls::pki_types::UnixTime,
        ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
            if proto::fingerprint(end_entity.as_ref()) == self.want {
                Ok(rustls::client::danger::ServerCertVerified::assertion())
            } else {
                Err(rustls::Error::General("fingerprint mismatch".into()))
            }
        }

        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &rustls::pki_types::CertificateDer<'_>,
            dss: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls12_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }

        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &rustls::pki_types::CertificateDer<'_>,
            dss: &rustls::DigitallySignedStruct,
        ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls13_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }

        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }

    fn client_tls(fingerprint: &str) -> rustls::ClientConfig {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
            .with_safe_default_protocol_versions()
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(PinnedFingerprint {
                want: fingerprint.to_string(),
                provider,
            }))
            .with_no_client_auth();
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        cfg
    }

    struct Rig {
        hub: Arc<PhoneHub>,
        backend: Arc<FakeBackend>,
        addr: SocketAddr,
        fingerprint: String,
        http: reqwest::Client,
        _dir: tempfile::TempDir,
    }

    impl Rig {
        async fn start() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let file = dir.path().join("sample.mp4");
            std::fs::write(&file, b"0123456789abcdef").unwrap();
            let (events, _) = broadcast::channel(16);
            let backend = Arc::new(FakeBackend {
                jobs: Mutex::new(vec![job(1, JobState::Run)]),
                events,
                file,
            });
            let id = remote::tls::ephemeral();
            let identity = TlsIdentity {
                cert_der: id.cert_der.clone(),
                key_pkcs8: id.key_pkcs8.clone(),
            };
            let hub = PhoneHub::new(None);
            let addr = hub
                .start(
                    backend.clone(),
                    &identity,
                    IpAddr::V4(Ipv4Addr::LOCALHOST),
                    Some(0),
                )
                .await
                .unwrap();
            let fingerprint = proto::fingerprint(&identity.cert_der);
            let http = reqwest::Client::builder()
                .use_preconfigured_tls(client_tls(&fingerprint))
                .no_proxy()
                .build()
                .unwrap();
            Self {
                hub,
                backend,
                addr,
                fingerprint,
                http,
                _dir: dir,
            }
        }

        fn url(&self, path: &str) -> String {
            format!("https://127.0.0.1:{}{path}", self.addr.port())
        }

        fn open_round(&self) -> (String, String) {
            let mut g = self.hub.lock();
            let view = g.pairing.open(now_ms());
            (
                g.pairing.qr_code().unwrap_or_default().to_string(),
                view.digits,
            )
        }

        async fn pair(&self) -> (String, String) {
            let (code, _) = self.open_round();
            let r = self
                .http
                .post(self.url("/v1/pair"))
                .json(&json!({ "code": code, "name": "Test Phone", "platform": "ios" }))
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), 200);
            let v: Value = r.json().await.unwrap();
            (
                v["token"].as_str().unwrap().to_string(),
                v["device"].as_str().unwrap().to_string(),
            )
        }

        async fn events(
            &self,
            token: &str,
        ) -> Result<
            tokio_tungstenite::WebSocketStream<tokio_rustls::client::TlsStream<TcpStream>>,
            tungstenite::Error,
        > {
            use tungstenite::client::IntoClientRequest;
            let tcp = TcpStream::connect(self.addr).await.unwrap();
            let connector =
                tokio_rustls::TlsConnector::from(Arc::new(client_tls(&self.fingerprint)));
            let name = rustls::pki_types::ServerName::try_from("127.0.0.1").unwrap();
            let tls = connector.connect(name, tcp).await.unwrap();
            let mut req = format!("wss://127.0.0.1:{}/v1/events", self.addr.port())
                .into_client_request()
                .unwrap();
            req.headers_mut()
                .insert("authorization", format!("Bearer {token}").parse().unwrap());
            tokio_tungstenite::client_async(req, tls)
                .await
                .map(|(ws, _)| ws)
        }
    }

    async fn next_json<S>(ws: &mut S) -> Value
    where
        S: futures::Stream<Item = Result<tungstenite::Message, tungstenite::Error>> + Unpin,
    {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
                .await
                .expect("timed out waiting for an event")
                .expect("socket ended")
                .expect("socket error");
            if let tungstenite::Message::Text(text) = msg {
                return serde_json::from_str(text.as_str()).unwrap();
            }
        }
    }

    async fn next_close<S>(ws: &mut S) -> u16
    where
        S: futures::Stream<Item = Result<tungstenite::Message, tungstenite::Error>> + Unpin,
    {
        loop {
            let msg = tokio::time::timeout(Duration::from_secs(5), ws.next())
                .await
                .expect("timed out waiting for the close frame")
                .expect("socket ended without a close frame")
                .expect("socket error");
            if let tungstenite::Message::Close(frame) = msg {
                return frame.map(|f| u16::from(f.code)).unwrap_or(0);
            }
        }
    }

    async fn error_of(r: reqwest::Response) -> (u16, String, Value) {
        let status = r.status().as_u16();
        let v: Value = r.json().await.unwrap();
        (
            status,
            v["code"].as_str().unwrap_or_default().to_string(),
            v,
        )
    }

    #[tokio::test]
    async fn info_is_public_and_everything_unknown_is_not_allowed() {
        let rig = Rig::start().await;
        let v: Value = rig
            .http
            .get(rig.url("/v1/info"))
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(v["app"], "omniget");
        assert_eq!(v["v"], 1);
        assert_eq!(v["name"], "Test Mac");
        assert!(v["version"].is_string());

        for (method, path) in [
            (reqwest::Method::GET, "/"),
            (reqwest::Method::GET, "/v1/settings"),
            (reqwest::Method::GET, "/v1/enqueue"),
            (reqwest::Method::POST, "/v1/probe"),
            (reqwest::Method::POST, "/v1/jobs/1/variant"),
            (reqwest::Method::POST, "/v1/jobs/1/entries"),
            (reqwest::Method::DELETE, "/v1/library/9"),
            (reqwest::Method::POST, "/v1/info"),
        ] {
            let r = rig
                .http
                .request(method.clone(), rig.url(path))
                .send()
                .await
                .unwrap();
            let (status, code, _) = error_of(r).await;
            assert_eq!(
                (status, code.as_str()),
                (403, "NOT_ALLOWED"),
                "{method} {path}"
            );
        }
        rig.hub.stop();
    }

    #[tokio::test]
    async fn qr_pairing_issues_a_token_that_opens_the_authenticated_routes() {
        let rig = Rig::start().await;
        let r = rig
            .http
            .post(rig.url("/v1/pair"))
            .json(&json!({ "code": "x", "name": "p", "platform": "ios" }))
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.0, 409);

        let (code, _) = rig.open_round();
        let r = rig
            .http
            .post(rig.url("/v1/pair"))
            .json(&json!({ "code": "wrong", "name": "p", "platform": "ios" }))
            .send()
            .await
            .unwrap();
        let (status, err, body) = error_of(r).await;
        assert_eq!((status, err.as_str()), (403, "PAIR_WRONG"));
        assert_eq!(body["left"], 4);

        let r = rig
            .http
            .post(rig.url("/v1/pair"))
            .json(&json!({ "code": code, "name": "Test Phone", "platform": "ios" }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let paired: Value = r.json().await.unwrap();
        let token = paired["token"].as_str().unwrap();
        assert_eq!(paired["name"], "Test Mac");
        assert_eq!(proto::unb64(token).unwrap().len(), 32);

        let stored = rig.hub.lock().state.devices.clone();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].token_hash, proto::token_hash(token));
        assert_ne!(stored[0].token_hash, token);

        let me: Value = rig
            .http
            .get(rig.url("/v1/me"))
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(me["device"], paired["device"]);
        assert_eq!(me["name"], "Test Phone");
        assert_eq!(me["computer"], "Test Mac");

        for auth in [None, Some("not-the-token")] {
            let mut req = rig.http.get(rig.url("/v1/me"));
            if let Some(t) = auth {
                req = req.bearer_auth(t);
            }
            let (status, err, _) = error_of(req.send().await.unwrap()).await;
            assert_eq!((status, err.as_str()), (401, "UNAUTHORIZED"));
        }

        let r = rig
            .http
            .post(rig.url("/v1/pair"))
            .json(&json!({ "code": code, "name": "again", "platform": "ios" }))
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.1, "PAIR_CLOSED");
        rig.hub.stop();
    }

    #[tokio::test]
    async fn six_digit_pairing_runs_spake2_bound_to_the_certificate() {
        let rig = Rig::start().await;
        let (_, digits) = rig.open_round();
        let (state, msg_phone) = Spake2::<Ed25519Group>::start_a(
            &Password::new(digits.as_bytes()),
            &Identity::new(b"omniget phone"),
            &Identity::new(b"omniget desktop"),
        );
        let r = rig
            .http
            .post(rig.url("/v1/pair/start"))
            .json(&json!({ "msg": proto::b64(&msg_phone) }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let started: Value = r.json().await.unwrap();
        assert_eq!(started["name"], "Test Mac");
        let msg_desktop = proto::unb64(started["msg"].as_str().unwrap()).unwrap();
        let key = state.finish(&msg_desktop).unwrap();
        let theirs = proto::unb64(started["confirm"].as_str().unwrap()).unwrap();
        use omniget_core::core::phone::pairing::{confirm, confirm_matches};
        assert!(confirm_matches(
            &key,
            b"desktop",
            &rig.fingerprint,
            &msg_phone,
            &msg_desktop,
            &theirs
        ));
        let mine = confirm(&key, b"phone", &rig.fingerprint, &msg_phone, &msg_desktop);
        let r = rig
            .http
            .post(rig.url("/v1/pair/finish"))
            .json(&json!({
                "session": started["session"],
                "confirm": proto::b64(&mine),
                "name": "Digits Phone",
                "platform": "android",
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let paired: Value = r.json().await.unwrap();
        let r = rig
            .http
            .get(rig.url("/v1/me"))
            .bearer_auth(paired["token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        rig.hub.stop();
    }

    #[tokio::test]
    async fn jobs_can_be_listed_added_and_acted_on() {
        let rig = Rig::start().await;
        let (token, _) = rig.pair().await;
        let list: Value = rig
            .http
            .get(rig.url("/v1/jobs"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(list[0]["id"], 1);
        assert_eq!(list[0]["state"], "run");

        let r = rig
            .http
            .post(rig.url("/v1/jobs"))
            .bearer_auth(&token)
            .json(&json!({ "url": "https://example.com/new", "audio_only": true }))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), 200);
        let created: Value = r.json().await.unwrap();
        assert_eq!(created["id"], 77);
        assert_eq!(created["from"], "Test Phone");

        let r = rig
            .http
            .post(rig.url("/v1/jobs"))
            .bearer_auth(&token)
            .json(&json!({ "url": "https://example.com/x", "output_dir": "/tmp" }))
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.1, "BAD_REQUEST");

        let act = |id: &str, action: &str| {
            rig.http
                .post(rig.url(&format!("/v1/jobs/{id}/action")))
                .bearer_auth(&token)
                .json(&json!({ "action": action }))
                .send()
        };
        let ok: Value = act("1", "pause").await.unwrap().json().await.unwrap();
        assert_eq!(ok["ok"], true);
        assert_eq!(rig.backend.jobs.lock().unwrap()[0].state, JobState::Pause);
        assert_eq!(
            error_of(act("1", "now").await.unwrap()).await.1,
            "NOT_ALLOWED"
        );
        assert_eq!(error_of(act("999", "pause").await.unwrap()).await.0, 404);
        assert_eq!(error_of(act("abc", "pause").await.unwrap()).await.0, 404);

        let r = rig.http.get(rig.url("/v1/jobs")).send().await.unwrap();
        assert_eq!(error_of(r).await.0, 401);
        rig.hub.stop();
    }

    #[tokio::test]
    async fn library_lists_assets_and_serves_ranges_with_validators() {
        let rig = Rig::start().await;
        let (token, _) = rig.pair().await;
        let page: Value = rig
            .http
            .get(rig.url("/v1/library?q=clip&limit=10&offset=0"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["items"][0]["id"], 9);
        assert!(page["items"][0].get("file_path").is_none());

        let r = rig
            .http
            .get(rig.url("/v1/library?path=/etc"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.1, "BAD_REQUEST");

        let file = rig.url("/v1/library/9/file");
        let full = rig
            .http
            .get(&file)
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(full.status(), 200);
        let etag = full.headers()["etag"].to_str().unwrap().to_string();
        assert!(full.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .contains("Sample clip.mp4"));
        assert_eq!(&full.bytes().await.unwrap()[..], b"0123456789abcdef");

        let part = rig
            .http
            .get(&file)
            .bearer_auth(&token)
            .header("range", "bytes=4-")
            .header("if-range", &etag)
            .send()
            .await
            .unwrap();
        assert_eq!(part.status(), 206);
        assert_eq!(part.headers()["content-range"], "bytes 4-15/16");
        assert_eq!(&part.bytes().await.unwrap()[..], b"456789abcdef");

        let stale = rig
            .http
            .get(&file)
            .bearer_auth(&token)
            .header("range", "bytes=4-")
            .header("if-range", "\"other\"")
            .send()
            .await
            .unwrap();
        assert_eq!(stale.status(), 200);

        let done = rig
            .http
            .get(&file)
            .bearer_auth(&token)
            .header("range", "bytes=16-")
            .header("if-range", &etag)
            .send()
            .await
            .unwrap();
        let (status, code, _) = error_of(done).await;
        assert_eq!((status, code.as_str()), (416, "RANGE"));

        let r = rig
            .http
            .get(rig.url("/v1/library/9/thumb"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.0, 404);
        let r = rig
            .http
            .get(rig.url("/v1/library/12/file"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.0, 404);
        let r = rig.http.get(&file).send().await.unwrap();
        assert_eq!(error_of(r).await.0, 401);
        rig.hub.stop();
    }

    #[tokio::test]
    async fn events_send_a_snapshot_then_changes_and_close_on_revoke() {
        let rig = Rig::start().await;
        let (token, device) = rig.pair().await;

        match rig.events("not-the-token").await {
            Err(tungstenite::Error::Http(resp)) => assert_eq!(resp.status(), 401),
            other => panic!("expected a 401 on the upgrade, got {:?}", other.map(|_| ())),
        }

        let mut ws = rig.events(&token).await.unwrap();
        let first = next_json(&mut ws).await;
        assert_eq!(first["type"], "jobs");
        assert_eq!(first["jobs"][0]["id"], 1);
        assert_eq!(first["jobs"][0]["state"], "run");

        rig.backend.jobs.lock().unwrap()[0].state = JobState::Done;
        let _ = rig.backend.events.send(BackendEvent::Jobs);
        let snapshot = next_json(&mut ws).await;
        assert_eq!(snapshot["type"], "jobs");
        assert_eq!(snapshot["jobs"][0]["state"], "done");
        let finished = next_json(&mut ws).await;
        assert_eq!(finished["type"], "finished");
        assert_eq!(finished["id"], 1);
        assert_eq!(finished["title"], "Video 1");
        assert_eq!(finished["asset_id"], 9);
        assert_eq!(next_json(&mut ws).await["type"], "library");

        assert!(rig.hub.revoke(&device));
        assert_eq!(next_close(&mut ws).await, CLOSE_REVOKED);
        let r = rig
            .http
            .get(rig.url("/v1/me"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(error_of(r).await.0, 401);
        rig.hub.stop();
    }

    #[tokio::test]
    async fn a_change_to_one_job_is_sent_as_a_single_job_event() {
        let rig = Rig::start().await;
        let (token, _) = rig.pair().await;
        let mut ws = rig.events(&token).await.unwrap();
        assert_eq!(next_json(&mut ws).await["type"], "jobs");

        rig.backend.jobs.lock().unwrap()[0].state = JobState::Pause;
        let _ = rig.backend.events.send(BackendEvent::Jobs);
        assert_eq!(next_json(&mut ws).await["type"], "jobs");

        rig.backend.jobs.lock().unwrap()[0].state = JobState::Run;
        let _ = rig.backend.events.send(BackendEvent::Jobs);
        let update = next_json(&mut ws).await;
        assert_eq!(update["type"], "job");
        assert_eq!(update["job"]["id"], 1);
        assert_eq!(update["job"]["state"], "run");
        rig.hub.stop();
    }

    #[tokio::test]
    async fn stopping_the_service_closes_event_sockets_with_the_stop_code() {
        let rig = Rig::start().await;
        let (token, _) = rig.pair().await;
        let mut ws = rig.events(&token).await.unwrap();
        assert_eq!(next_json(&mut ws).await["type"], "jobs");
        rig.hub.stop();
        assert_eq!(next_close(&mut ws).await, CLOSE_STOPPED);
        let _ = ws.close(None).await;
        assert!(!rig.hub.status().running);
    }

    #[tokio::test]
    async fn job_snapshots_are_throttled() {
        let rig = Rig::start().await;
        let (token, _) = rig.pair().await;
        let mut ws = rig.events(&token).await.unwrap();
        assert_eq!(next_json(&mut ws).await["type"], "jobs");
        rig.backend.jobs.lock().unwrap()[0].state = JobState::Pause;
        let _ = rig.backend.events.send(BackendEvent::Jobs);
        assert_eq!(next_json(&mut ws).await["type"], "jobs");
        let sent = Instant::now();
        rig.backend.jobs.lock().unwrap()[0].state = JobState::Run;
        for _ in 0..5 {
            let _ = rig.backend.events.send(BackendEvent::Jobs);
        }
        assert_eq!(next_json(&mut ws).await["type"], "job");
        assert!(sent.elapsed() >= PUSH_GAP - Duration::from_millis(30));
        let quiet = tokio::time::timeout(Duration::from_millis(400), ws.next()).await;
        assert!(quiet.is_err(), "burst must collapse into one update");
        rig.hub.stop();
    }

    #[test]
    fn quality_and_url_inputs_are_validated() {
        assert_eq!(quality_of(Some("1080P")).as_deref(), Some("1080p"));
        assert_eq!(quality_of(Some("best")), None);
        assert_eq!(quality_of(Some("1080p; rm -rf")), None);
        assert_eq!(quality_of(None), None);
        assert!(clean_url("https://example.com/a").is_ok());
        assert!(clean_url("file:///etc/passwd").is_err());
        assert!(clean_url("magnet:?xt=urn:btih:abc").is_err());
        assert!(clean_url("").is_err());
        assert!(clean_url(&format!("https://example.com/{}", "a".repeat(5000))).is_err());
    }

    #[test]
    fn actions_outside_the_allowed_set_do_not_parse() {
        for ok in ["pause", "resume", "toggle", "cancel", "retry", "remove"] {
            assert!(JobAction::parse(ok).is_some());
        }
        for no in ["now", "up", "down", "segretry", "pickgo", "stop", ""] {
            assert!(JobAction::parse(no).is_none());
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn txt_record_is_length_prefixed() {
        let txt = advert::txt_record(&[("v", "1"), ("fp", "abc")]);
        assert_eq!(txt, b"\x03v=1\x06fp=abc");
    }

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "talks to the system resolver"]
    fn bonjour_registration_is_accepted_by_the_system() {
        let advert = advert::Advert::register("OmniGet test", 9, "fingerprint");
        assert!(advert.is_some());
    }
}
