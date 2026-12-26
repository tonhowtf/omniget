use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use omniget_core::core::peer::identity::Identity;
use tokio::net::TcpListener;
use tokio::sync::{mpsc, Semaphore};

use super::desk::Arrived;
use super::CTRL_ALT_DEL;
use crate::error::{LinkError, Result};
use crate::host::notice;
use crate::lobby::Lobby;
use crate::net;
use crate::proto::{Card, Gate, HostInfo, Open, Permissions, ToHost, ToViewer, JSON};
use crate::says;
use crate::wire::{Conn, FrameReader, FrameWriter, Frames, Tls, HANDSHAKE};

const TOGETHER: usize = 4;
const CHECK: Duration = Duration::from_secs(1);
const SILENT: Duration = Duration::from_secs(25);
const NO_DESK: Duration = Duration::from_secs(15);
const FIRST_WORD: Duration = Duration::from_secs(10);
const STUCK: Duration = Duration::from_secs(5);
const AGAIN: Duration = Duration::from_millis(500);

pub const GRANT: Permissions = Permissions {
    screen: true,
    input: true,
    block_input: true,
    ..Permissions::NONE
};

pub trait House: Send + Sync + 'static {
    fn knows(&self, pin: &str) -> bool;
    fn allows(&self, pin: &str) -> std::result::Result<(), &'static str>;
    fn may_block(&self, pin: &str) -> bool;
    fn desk(&self) -> BoxFuture<'static, Result<Frames>>;
    fn ctrl_alt_del(&self) -> BoxFuture<'static, Result<()>>;
    fn open_app(&self) -> BoxFuture<'static, Result<()>>;
}

pub struct Porter {
    tls: Tls,
    card: Card,
    house: Arc<dyn House>,
    lobby: Arc<Lobby>,
    places: Semaphore,
}

enum Word {
    Say(Box<ToViewer>),
    AnotherDesk,
}

#[derive(Debug, PartialEq, Eq)]
enum Ended {
    Viewer,
    Desk,
}

impl Porter {
    pub fn new(identity: Identity, card: Card, house: Arc<dyn House>) -> Result<Arc<Self>> {
        let list = house.clone();
        Ok(Arc::new(Self {
            tls: Tls::only_for(identity, Arc::new(move |pin| list.knows(pin)))?,
            card,
            house,
            lobby: Arc::default(),
            places: Semaphore::new(TOGETHER),
        }))
    }

    pub async fn receive(self: Arc<Self>, listener: TcpListener) {
        loop {
            let Ok((tcp, from)) = listener.accept().await else {
                tokio::time::sleep(AGAIN).await;
                continue;
            };
            if !net::on_lan(from.ip()) {
                continue;
            }
            let Some(seat) = self.lobby.sit(from.ip()) else {
                continue;
            };
            let porter = self.clone();
            tokio::spawn(async move {
                let done = match Conn::accept(&porter.tls, &porter.card, tcp, from).await {
                    Ok(mut conn) => {
                        conn.seat = Some(seat);
                        porter.host(conn).await
                    }
                    Err(e) => Err(e),
                };
                if let Err(e) = done {
                    tracing::info!("[full control] {from}: {e}");
                }
            });
        }
    }

    async fn host(&self, mut conn: Conn) -> Result<()> {
        let open = conn.reader.json_within::<Open>(HANDSHAKE).await?;
        let place = self.places.try_acquire();
        let refused = match (&open, self.house.allows(&conn.pin), &place) {
            (Open::FullControl, Ok(()), Ok(_)) => None,
            (Open::FullControl, Err(reason), _) => Some(reason),
            (Open::FullControl, ..) => Some(says::BUSY),
            _ => Some(says::UNEXPECTED),
        };
        if let Some(reason) = refused {
            return refuse(&mut conn, reason).await;
        }
        conn.welcome();
        let served = self.serve(&mut conn).await;
        conn.writer.close().await;
        served
    }

    async fn serve(&self, conn: &mut Conn) -> Result<()> {
        let (words, mut heard) = mpsc::channel(32);
        let mut looks: Option<Vec<u8>> = None;
        let mut greeted = false;
        loop {
            let (mut eyes, mut hands, arrived) = match self.desk(&conn.pin).await {
                Ok(desk) => desk,
                Err(e) if greeted => {
                    let reason = e.text().to_string();
                    return conn.writer.json(&ToViewer::Bye { reason }).await;
                }
                Err(e) => return refuse(conn, e.text()).await,
            };
            if greeted {
                let displays = arrived.displays;
                conn.writer.json(&ToViewer::Displays { displays }).await?;
                if let Some(looks) = &looks {
                    let _ = hands.frame(JSON, &[looks]).await;
                }
            } else {
                conn.writer.json(&self.ready(&conn.pin, arrived)).await?;
                greeted = true;
            }
            let ended = tokio::select! {
                () = self.carry_in(&conn.pin, &mut conn.reader, &mut hands, &mut looks, &words) => Ended::Viewer,
                ended = self.carry_out(&conn.pin, &mut eyes, &mut conn.writer, &mut heard) => ended,
            };
            if ended == Ended::Viewer {
                return Ok(());
            }
            tokio::time::sleep(AGAIN).await;
        }
    }

    async fn desk(&self, pin: &str) -> Result<(FrameReader, FrameWriter, Arrived)> {
        let since = Instant::now();
        loop {
            self.house
                .allows(pin)
                .map_err(|reason| LinkError::Refused(reason.into()))?;
            let tried = match self.house.desk().await {
                Ok((mut eyes, hands)) => eyes
                    .json_within::<Arrived>(FIRST_WORD)
                    .await
                    .map(|arrived| (eyes, hands, arrived)),
                Err(e) => Err(e),
            };
            match tried {
                Ok(desk) => return Ok(desk),
                Err(e) if since.elapsed() > NO_DESK => {
                    tracing::warn!("[full control] no screen: {e}");
                    return Err(LinkError::Unreachable(says::NO_SCREEN.into()));
                }
                Err(e) => tracing::debug!("[full control] waiting for a screen: {e}"),
            }
            tokio::time::sleep(AGAIN).await;
        }
    }

    fn ready(&self, pin: &str, arrived: Arrived) -> Gate {
        let block_input = self.house.may_block(pin);
        Gate::Ready {
            session: uuid::Uuid::new_v4().simple().to_string(),
            grant: Permissions {
                block_input,
                ..GRANT
            },
            info: Box::new(HostInfo {
                card: self.card.clone(),
                user: arrived.user,
                os_version: arrived.system,
                displays: arrived.displays,
                audio: false,
                block_input,
                privacy: false,
                macs: Vec::new(),
                door: None,
            }),
        }
    }

    async fn carry_in(
        &self,
        pin: &str,
        reader: &mut FrameReader,
        hands: &mut FrameWriter,
        looks: &mut Option<Vec<u8>>,
        words: &mpsc::Sender<Word>,
    ) {
        let mut working = true;
        while let Ok(Ok((JSON, body))) = tokio::time::timeout(SILENT, reader.frame()).await {
            let done = match serde_json::from_slice(&body) {
                Ok(ToHost::Bye) => return,
                Ok(ToHost::Ping { id }) => {
                    let _ = words.send(Word::Say(Box::new(ToViewer::Pong { id }))).await;
                    continue;
                }
                Ok(ToHost::Combo { name }) if name == CTRL_ALT_DEL => {
                    self.house.ctrl_alt_del().await
                }
                Ok(ToHost::BlockInput { on: true }) if !self.house.may_block(pin) => continue,
                Ok(ToHost::OpenApp) => self.house.open_app().await,
                Ok(message) => {
                    if working {
                        let sent = tokio::time::timeout(STUCK, hands.frame(JSON, &[&body])).await;
                        working = matches!(sent, Ok(Ok(())));
                        if !working {
                            let _ = words.send(Word::AnotherDesk).await;
                        }
                    }
                    if matches!(message, ToHost::Video { .. }) {
                        *looks = Some(body);
                    }
                    continue;
                }
                Err(_) => continue,
            };
            if let Err(e) = done {
                let _ = words.send(Word::Say(Box::new(notice(&e)))).await;
            }
        }
    }

    // WHY: only this side ends a desk, because a frame cut in the middle would garble the connection.
    async fn carry_out(
        &self,
        pin: &str,
        eyes: &mut FrameReader,
        writer: &mut FrameWriter,
        heard: &mut mpsc::Receiver<Word>,
    ) -> Ended {
        let mut check = tokio::time::interval(CHECK);
        loop {
            let sent = tokio::select! {
                biased;
                word = heard.recv() => match word {
                    Some(Word::Say(message)) => writer.json(&*message).await,
                    Some(Word::AnotherDesk) | None => return Ended::Desk,
                },
                _ = check.tick() => match self.house.allows(pin) {
                    Ok(()) => continue,
                    Err(reason) => {
                        let _ = writer.json(&ToViewer::Bye { reason: reason.into() }).await;
                        return Ended::Viewer;
                    }
                },
                frame = eyes.frame() => match frame {
                    Ok((lane, body)) => writer.frame(lane, &[&body]).await,
                    Err(_) => return Ended::Desk,
                },
            };
            if sent.is_err() {
                return Ended::Viewer;
            }
        }
    }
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
