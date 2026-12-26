use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::book::now_ms;
use crate::clips::{self, Content};
use crate::error::{LinkError, Result};
use crate::files::{self, Clash, Progress};
use crate::service::{Event, Service};
use crate::tunnel;

const TELL_EVERY: Duration = Duration::from_millis(150);
const KEEP: usize = 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferView {
    pub id: String,
    pub pin: String,
    pub computer: String,
    pub receiving: bool,
    pub title: String,
    pub into: Option<String>,
    pub phase: Phase,
    pub error: Option<String>,
    pub started_ms: i64,
    pub results: Vec<String>,
    #[serde(flatten)]
    pub progress: Progress,
}

struct Entry {
    view: TransferView,
    cancel: CancellationToken,
    finished: watch::Sender<bool>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelView {
    pub id: String,
    pub pin: String,
    pub computer: String,
    pub local_port: u16,
    pub host: String,
    pub port: u16,
}

#[derive(Default)]
pub struct Works {
    transfers: Mutex<HashMap<String, Entry>>,
    tunnels: Mutex<HashMap<String, (TunnelView, CancellationToken)>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub enum Job {
    Get {
        paths: Option<Vec<String>>,
        into: PathBuf,
        clash: Clash,
        copy: bool,
    },
    Put {
        paths: Vec<PathBuf>,
        into: Option<String>,
        clash: Clash,
    },
}

impl Job {
    fn title(&self) -> String {
        let name = |path: &str| {
            path.rsplit(['/', '\\'])
                .find(|part| !part.is_empty())
                .unwrap_or(path)
                .to_string()
        };
        match self {
            Self::Get {
                paths: Some(paths), ..
            } => paths.first().map(|p| name(p)).unwrap_or_default(),
            Self::Get { paths: None, .. } => String::new(),
            Self::Put { paths, .. } => paths
                .first()
                .map(|p| name(&p.display().to_string()))
                .unwrap_or_default(),
        }
    }
}

impl Service {
    pub fn transfers(&self) -> Vec<TransferView> {
        let mut all: Vec<_> = lock(&self.works.transfers)
            .values()
            .map(|e| e.view.clone())
            .collect();
        all.sort_by_key(|t| std::cmp::Reverse(t.started_ms));
        all
    }

    pub fn transfer(self: &Arc<Self>, pin: &str, job: Job) -> String {
        let id = uuid::Uuid::new_v4().simple().to_string();
        let computer = self
            .book
            .get(pin)
            .map_or_else(String::new, |c| c.label().to_string());
        let (receiving, into) = match &job {
            Job::Get { into, .. } => (true, Some(into.display().to_string())),
            Job::Put { into, .. } => (false, into.clone()),
        };
        let cancel = CancellationToken::new();
        let entry = Entry {
            view: TransferView {
                id: id.clone(),
                pin: pin.to_string(),
                computer,
                receiving,
                title: job.title(),
                into,
                phase: Phase::Running,
                error: None,
                started_ms: now_ms(),
                results: Vec::new(),
                progress: Progress::default(),
            },
            cancel: cancel.clone(),
            finished: watch::channel(false).0,
        };
        {
            let mut all = lock(&self.works.transfers);
            if all.len() >= KEEP {
                let oldest = all
                    .iter()
                    .filter(|(_, e)| e.view.phase != Phase::Running)
                    .min_by_key(|(_, e)| e.view.started_ms)
                    .map(|(id, _)| id.clone());
                if let Some(oldest) = oldest {
                    all.remove(&oldest);
                }
            }
            all.insert(id.clone(), entry);
        }
        let (service, pin, key) = (self.clone(), pin.to_string(), id.clone());
        tokio::spawn(async move {
            let done = tokio::select! {
                done = service.carry(&pin, &key, job) => done,
                () = cancel.cancelled() => Err(LinkError::Closed),
            };
            let cancelled = cancel.is_cancelled();
            service.change_transfer(&key, |view| match done {
                Ok((progress, results)) => {
                    view.phase = Phase::Done;
                    view.progress = progress;
                    view.results = results;
                }
                Err(_) if cancelled => view.phase = Phase::Cancelled,
                Err(e) => {
                    view.phase = Phase::Failed;
                    view.error = Some(e.to_string());
                }
            });
            if let Some(entry) = lock(&service.works.transfers).get(&key) {
                entry.finished.send_replace(true);
            }
        });
        id
    }

    fn change_transfer(&self, id: &str, change: impl FnOnce(&mut TransferView)) {
        let view = {
            let mut all = lock(&self.works.transfers);
            let Some(entry) = all.get_mut(id) else { return };
            change(&mut entry.view);
            entry.view.clone()
        };
        self.desk.event(Event::Transfer { view });
    }

    async fn carry(
        self: &Arc<Self>,
        pin: &str,
        id: &str,
        job: Job,
    ) -> Result<(Progress, Vec<String>)> {
        let mut conn = self.open_files(pin).await?;
        let told = Mutex::new(Instant::now() - TELL_EVERY);
        let watch = |progress: &Progress| {
            let mut told = lock(&told);
            if told.elapsed() < TELL_EVERY {
                return;
            }
            *told = Instant::now();
            drop(told);
            self.change_transfer(id, |view| view.progress = progress.clone());
        };
        let done = match job {
            Job::Get {
                paths,
                into,
                clash,
                copy,
            } => {
                let got = files::fetch(
                    &mut conn.reader,
                    &mut conn.writer,
                    paths,
                    &into,
                    clash,
                    &watch,
                )
                .await?;
                let results = got.tops.iter().map(|p| p.display().to_string()).collect();
                if copy {
                    let tops = got.tops;
                    tokio::task::spawn_blocking(move || clips::write(&Content::Files(tops)))
                        .await
                        .map_err(|e| LinkError::Io(e.to_string()))??;
                }
                (got.progress, results)
            }
            Job::Put { paths, into, clash } => {
                if let Some(missing) = paths.iter().find(|p| p.symlink_metadata().is_err()) {
                    return Err(LinkError::NotFound(missing.display().to_string()));
                }
                let results = into.iter().cloned().collect();
                let sent = files::give(
                    &mut conn.reader,
                    &mut conn.writer,
                    paths,
                    into,
                    clash,
                    &watch,
                )
                .await?;
                (sent, results)
            }
        };
        conn.writer.close().await;
        Ok(done)
    }

    pub fn cancel_transfer(&self, id: &str) -> bool {
        lock(&self.works.transfers)
            .get(id)
            .filter(|e| e.view.phase == Phase::Running)
            .map(|e| e.cancel.cancel())
            .is_some()
    }

    pub fn forget_transfers(&self) {
        lock(&self.works.transfers).retain(|_, e| e.view.phase == Phase::Running);
    }

    pub async fn finished_transfer(&self, id: &str) -> Result<TransferView> {
        let mut finished = lock(&self.works.transfers)
            .get(id)
            .map(|e| e.finished.subscribe())
            .ok_or_else(|| LinkError::NotFound("that transfer is gone".into()))?;
        let _ = finished.wait_for(|done| *done).await;
        lock(&self.works.transfers)
            .get(id)
            .map(|e| e.view.clone())
            .ok_or_else(|| LinkError::NotFound("that transfer is gone".into()))
    }

    pub fn tunnels(&self) -> Vec<TunnelView> {
        let mut all: Vec<_> = lock(&self.works.tunnels)
            .values()
            .map(|(view, _)| view.clone())
            .collect();
        all.sort_by_key(|t| t.local_port);
        all
    }

    pub async fn open_port(
        self: &Arc<Self>,
        pin: &str,
        local_port: u16,
        host: &str,
        port: u16,
    ) -> Result<TunnelView> {
        self.open_tunnel(pin, host, port)
            .await?
            .writer
            .close()
            .await;
        let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, local_port))
            .await
            .map_err(|e| LinkError::Conflict(format!("port {local_port} is not free here: {e}")))?;
        let view = TunnelView {
            id: uuid::Uuid::new_v4().simple().to_string(),
            pin: pin.to_string(),
            computer: self
                .book
                .get(pin)
                .map_or_else(String::new, |c| c.label().to_string()),
            local_port: listener.local_addr()?.port(),
            host: host.to_string(),
            port,
        };
        let cancel = CancellationToken::new();
        lock(&self.works.tunnels).insert(view.id.clone(), (view.clone(), cancel.clone()));
        let (service, shown) = (self.clone(), view.clone());
        tokio::spawn(async move {
            loop {
                let client = tokio::select! {
                    () = cancel.cancelled() => break,
                    client = listener.accept() => client,
                };
                let Ok((client, _)) = client else {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                };
                let (service, view, cancel) = (service.clone(), shown.clone(), cancel.clone());
                tokio::spawn(async move {
                    let carried = async {
                        let conn = service
                            .open_tunnel(&view.pin, &view.host, view.port)
                            .await?;
                        tunnel::pump(conn.reader, conn.writer, client).await
                    };
                    tokio::select! {
                        () = cancel.cancelled() => {}
                        done = carried => if let Err(e) = done {
                            tracing::debug!("[link] tunnel {}: {e}", view.local_port);
                        },
                    }
                });
            }
        });
        Ok(view)
    }

    pub fn close_port(&self, id: &str) -> bool {
        match lock(&self.works.tunnels).remove(id) {
            Some((_, cancel)) => {
                cancel.cancel();
                true
            }
            None => false,
        }
    }
}
