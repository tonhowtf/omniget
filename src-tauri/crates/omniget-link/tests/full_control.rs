mod common;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{friends, until, Pc};
use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::peer::identity::Identity;
use omniget_link::admission::{Prompt, Step};
use omniget_link::book::Access;
use omniget_link::error::{LinkError, Result};
use omniget_link::fullcontrol::desk::Arrived;
use omniget_link::fullcontrol::porter::{House, Porter};
use omniget_link::fullcontrol::{
    Door, Notice, Reach, Switch, Viewer, CTRL_ALT_DEL, NOTICE, SWITCH, VERSION,
};
use omniget_link::proto::{Card, Gate, Open, Permissions, Quality, ToHost, ToViewer, JSON, VIDEO};
use omniget_link::says;
use omniget_link::video::{Head, BANDS, HEAD};
use omniget_link::viewer::{connect, Note, Request, Target, Viewed, Window};
use omniget_link::wire::{memory_pair, Conn, Frames, Tls};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

struct Nobody;

impl Prompt for Nobody {
    fn step(&self, _: Step) -> BoxFuture<'_, Option<String>> {
        async { None }.boxed()
    }
}

#[derive(Default)]
struct Screen {
    pictures: Mutex<Vec<(u32, u8)>>,
    messages: Mutex<Vec<String>>,
    ended: Mutex<Option<(String, bool)>>,
}

impl Screen {
    fn heard(&self, part: &str) -> bool {
        self.messages
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains(part))
    }
}

impl Screen {
    fn last_reach(&self) -> Option<String> {
        let messages = self.messages.lock().unwrap();
        let reach = messages.iter().rev().find(|m| m.contains(r#""t":"reach""#));
        reach.cloned()
    }

    fn shows_door(&self, on: bool) -> bool {
        let wanted = format!(r#""screen":{on}"#);
        self.last_reach().is_some_and(|m| m.contains(&wanted))
    }
}

impl Window for Screen {
    fn media(&self, lane: u8, frame: Vec<u8>) {
        assert_eq!(lane, VIDEO);
        let (head, body) = Head::read(&frame).unwrap();
        self.pictures.lock().unwrap().push((head.seq, body[0]));
    }

    fn message(&self, message: &ToViewer) {
        let text = serde_json::to_string(message).unwrap();
        self.messages.lock().unwrap().push(text);
    }

    fn note(&self, note: &Note) {
        if let Note::Ended { reason, again, .. } = note {
            *self.ended.lock().unwrap() = Some((reason.clone(), *again));
        }
    }
}

struct TestHouse {
    viewers: Vec<String>,
    shut: Mutex<Option<&'static str>>,
    app: Option<PathBuf>,
    desks: mpsc::UnboundedSender<Frames>,
    pressed: AtomicUsize,
    opened: AtomicUsize,
}

impl House for TestHouse {
    fn knows(&self, pin: &str) -> bool {
        self.viewers.iter().any(|v| v == pin)
    }

    fn allows(&self, pin: &str) -> std::result::Result<(), &'static str> {
        self.shut.lock().unwrap().map_or(Ok(()), Err)?;
        match &self.app {
            Some(folder) => Switch::read(folder).allows(pin, true),
            None => Ok(()),
        }
    }

    fn may_block(&self, pin: &str) -> bool {
        let folder = self.app.as_ref();
        folder.is_some_and(|folder| Switch::read(folder).may_block.iter().any(|p| p == pin))
    }

    fn desk(&self) -> BoxFuture<'static, Result<Frames>> {
        let (here, there) = memory_pair();
        let sent = self.desks.send(there);
        async move { sent.map(|()| here).map_err(|_| LinkError::Closed) }.boxed()
    }

    fn ctrl_alt_del(&self) -> BoxFuture<'static, Result<()>> {
        self.pressed.fetch_add(1, Ordering::SeqCst);
        async { Ok(()) }.boxed()
    }

    fn open_app(&self) -> BoxFuture<'static, Result<()>> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        async { Ok(()) }.boxed()
    }
}

struct Building {
    house: Arc<TestHouse>,
    door: Door,
    desks: mpsc::UnboundedReceiver<Frames>,
}

fn card(identity: &Identity) -> Card {
    Card {
        pin: identity.pin.clone(),
        name: "Host".into(),
        os: "windows".into(),
        arch: "x86_64".into(),
        version: "1.0.5".into(),
        port: 0,
    }
}

impl Building {
    async fn beside(host: &Pc, viewers: &[String]) -> Self {
        let folder = host.porter();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(SWITCH), "").unwrap();
        let building = Self::new(viewers.to_vec(), Some(folder.clone())).await;
        let notice = Notice {
            version: VERSION,
            app: "1.0.5".into(),
            pin: building.door.pin.clone(),
            port: building.door.port,
            viewers: building.viewers(),
        };
        let text = serde_json::to_vec(&notice).unwrap();
        std::fs::write(folder.join(NOTICE), text).unwrap();
        host.service.follow_porter();
        building
    }

    async fn for_viewers(viewers: Vec<String>) -> Self {
        Self::new(viewers, None).await
    }

    fn viewers(&self) -> Vec<Viewer> {
        let named = |pin: &String| Viewer {
            pin: pin.clone(),
            name: "Viewer".into(),
        };
        self.house.viewers.iter().map(named).collect()
    }

    async fn new(viewers: Vec<String>, app: Option<PathBuf>) -> Self {
        let (tx, desks) = mpsc::unbounded_channel();
        let house = Arc::new(TestHouse {
            viewers,
            shut: Mutex::default(),
            app,
            desks: tx,
            pressed: AtomicUsize::new(0),
            opened: AtomicUsize::new(0),
        });
        let identity = Identity::generate().unwrap().1;
        let listener = TcpListener::bind("0.0.0.0:0").await.unwrap();
        let door = Door {
            pin: identity.pin.clone(),
            port: listener.local_addr().unwrap().port(),
        };
        let card = card(&identity);
        let porter = Porter::new(identity, card, house.clone()).unwrap();
        tokio::spawn(porter.receive(listener));
        Self { house, door, desks }
    }

    async fn desk(&mut self) -> TestDesk {
        let next = tokio::time::timeout(Duration::from_secs(10), self.desks.recv());
        let (reader, mut writer) = next.await.expect("nobody asked for a desk").unwrap();
        let arrived = Arrived {
            user: "ana".into(),
            ..Arrived::default()
        };
        writer.json(&arrived).await.unwrap();
        let mut desk = TestDesk {
            reader,
            writer,
            pictures: 0,
        };
        desk.reach(Reach::default()).await;
        desk
    }

    fn addr(&self) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], self.door.port))
    }
}

struct TestDesk {
    reader: omniget_link::wire::FrameReader,
    writer: omniget_link::wire::FrameWriter,
    pictures: u32,
}

const LOCKED: Reach = Reach {
    screen: true,
    input: false,
    blocked: false,
    signed_in: true,
};

impl TestDesk {
    async fn reach(&mut self, reach: Reach) {
        self.writer.json(&ToViewer::Reach(reach)).await.unwrap();
    }

    async fn picture(&mut self, mark: u8) {
        self.pictures += 1;
        let mut head = vec![0u8; HEAD];
        head[0] = BANDS;
        head[4..8].copy_from_slice(&self.pictures.to_be_bytes());
        self.writer.frame(VIDEO, &[&head, &[mark]]).await.unwrap();
    }

    async fn hears(&mut self, wanted: impl Fn(&ToHost) -> bool) -> ToHost {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                let (lane, body) = self.reader.frame().await.unwrap();
                assert_eq!(lane, JSON);
                let message = serde_json::from_slice(&body).unwrap();
                if wanted(&message) {
                    return message;
                }
            }
        })
        .await
        .expect("the desk did not hear it")
    }
}

const LOOKS: ToHost = ToHost::Video {
    display: 0,
    quality: Quality::Fast,
    h264: true,
    paused: true,
};

fn key(down: bool) -> ToHost {
    ToHost::Key {
        code: "KeyA".into(),
        down,
    }
}

async fn session(viewer: &Pc, host: &Pc, screen: &Arc<Screen>) -> Result<Arc<Viewed>> {
    let request = Request {
        target: Target::Known(host.pin()),
        want: Permissions {
            clipboard: false,
            ..Permissions::ALL
        },
        password: false,
        resume: None,
    };
    connect(&viewer.service, request, &Nobody, screen.clone()).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_lock_screen_comes_and_goes_inside_the_same_session() {
    let (host, viewer) = friends().await;
    let mut building = Building::beside(&host, &[viewer.pin()]).await;
    let screen = Arc::new(Screen::default());
    let session = session(&viewer, &host, &screen).await.unwrap();
    assert!(!session.alone());
    session.tell(&LOOKS).await.unwrap();
    let mut desk = building.desk().await;
    desk.hears(|m| matches!(m, ToHost::Video { paused: true, .. }))
        .await;
    let known = viewer.service.book.get(&host.pin()).unwrap();
    assert_eq!(known.door.as_ref(), Some(&building.door));

    desk.reach(LOCKED).await;
    until("the page to hear about the lock screen", || {
        screen.heard(r#""t":"reach","screen":true"#)
    })
    .await;
    desk.picture(7).await;
    until("the lock screen", || {
        screen.pictures.lock().unwrap().contains(&(1, 7))
    })
    .await;
    session.tell(&ToHost::Ack { seq: 1 }).await.unwrap();
    session.tell(&key(true)).await.unwrap();
    session.tell(&key(false)).await.unwrap();
    desk.hears(|m| matches!(m, ToHost::Ack { seq: 1 })).await;
    desk.hears(|m| matches!(m, ToHost::Key { down: true, .. }))
        .await;
    let press = ToHost::Combo {
        name: CTRL_ALT_DEL.into(),
    };
    session.tell(&press).await.unwrap();
    until("Ctrl+Alt+Del", || {
        building.house.pressed.load(Ordering::SeqCst) == 1
    })
    .await;

    desk.reach(Reach::default()).await;
    until("the desktop to come back", || {
        screen.heard(r#""t":"reach","screen":false"#)
    })
    .await;
    session.leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn another_desk_takes_over_with_the_same_wishes() {
    let (host, viewer) = friends().await;
    let mut building = Building::beside(&host, &[viewer.pin()]).await;
    let screen = Arc::new(Screen::default());
    let session = session(&viewer, &host, &screen).await.unwrap();
    session.tell(&LOOKS).await.unwrap();
    let mut first = building.desk().await;
    first.hears(|m| matches!(m, ToHost::Video { .. })).await;
    first.reach(LOCKED).await;
    first.picture(1).await;
    first.picture(2).await;
    until("two pictures", || {
        screen.pictures.lock().unwrap().len() == 2
    })
    .await;
    drop(first);

    let mut second = building.desk().await;
    second.hears(|m| matches!(m, ToHost::Video { .. })).await;
    second.reach(LOCKED).await;
    second.picture(3).await;
    until("the picture of the new desk", || {
        screen.pictures.lock().unwrap().len() == 3
    })
    .await;
    assert_eq!(
        *screen.pictures.lock().unwrap(),
        [(1, 1), (2, 2), (3, 3)],
        "numbers keep growing when the desk starts over"
    );
    session.leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_listed_computers_reach_the_door() {
    let stranger = Identity::generate().unwrap().1;
    let guest = Identity::generate().unwrap().1;
    let mut building = Building::for_viewers(vec![guest.pin.clone()]).await;
    let wait = Duration::from_secs(5);
    let refused = async {
        let me = card(&stranger);
        let tls = Tls::new(stranger).unwrap();
        let pin = Some(building.door.pin.as_str());
        let mut conn = Conn::dial(&tls, &me, building.addr(), pin, None, wait).await?;
        conn.writer.json(&Open::FullControl).await?;
        conn.reader.json_within::<Gate>(wait).await
    };
    assert!(refused.await.is_err());

    let me = card(&guest);
    let tls = Tls::new(guest).unwrap();
    let dial = || {
        let pin = Some(building.door.pin.as_str());
        Conn::dial(&tls, &me, building.addr(), pin, None, wait)
    };
    let mut curious = dial().await.unwrap();
    curious.writer.json(&Open::Files).await.unwrap();
    let Gate::Denied { .. } = curious.reader.json_within(wait).await.unwrap() else {
        panic!("files do not pass through this door");
    };
    *building.house.shut.lock().unwrap() = Some(says::PAUSED);
    let mut paused = dial().await.unwrap();
    paused.writer.json(&Open::FullControl).await.unwrap();
    let Gate::Denied { reason } = paused.reader.json_within(wait).await.unwrap() else {
        panic!("paused means nobody enters");
    };
    assert_eq!(reason, says::PAUSED);
    assert!(building.desks.try_recv().is_err(), "no desk was opened");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pausing_ends_a_visit_at_once() {
    let guest = Identity::generate().unwrap().1;
    let mut building = Building::for_viewers(vec![guest.pin.clone()]).await;
    let wait = Duration::from_secs(5);
    let me = card(&guest);
    let tls = Tls::new(guest).unwrap();
    let pin = Some(building.door.pin.clone());
    let mut conn = Conn::dial(&tls, &me, building.addr(), pin.as_deref(), None, wait)
        .await
        .unwrap();
    conn.writer.json(&Open::FullControl).await.unwrap();
    let mut desk = building.desk().await;
    let Gate::Ready { grant, .. } = conn.reader.json_within(wait).await.unwrap() else {
        panic!("a listed computer enters");
    };
    assert!(grant.screen && grant.input && !grant.block_input);
    assert!(!grant.files && !grant.commands && !grant.power);
    conn.welcome();
    desk.reach(LOCKED).await;
    *building.house.shut.lock().unwrap() = Some(says::BLOCKED);
    let reason = tokio::time::timeout(wait, async {
        loop {
            if let ToViewer::Bye { reason } = conn.reader.json().await.unwrap() {
                return reason;
            }
        }
    });
    assert_eq!(reason.await.unwrap(), says::BLOCKED);
    assert!(conn.reader.frame().await.is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_door_serves_alone_until_omniget_is_open_there() {
    let (host, viewer) = friends().await;
    let mut building = Building::for_viewers(vec![viewer.pin()]).await;
    viewer
        .service
        .book
        .change(&host.pin(), |c| c.door = Some(building.door.clone()))
        .unwrap();
    let port = host.service.port().await.unwrap();
    host.service
        .book
        .write(|c| {
            c.settings.port = port;
            Ok(())
        })
        .unwrap();
    host.hide().await;
    let screen = Arc::new(Screen::default());
    let entering = session(&viewer, &host, &screen);
    let (entered, mut desk) = tokio::join!(entering, building.desk());
    let entered = entered.unwrap();
    assert!(entered.alone() && entered.about().alone);
    assert_eq!(entered.pin, host.pin());
    let grant = entered.grant();
    assert!(grant.screen && grant.input && !grant.files && !grant.block_input);

    desk.reach(LOCKED).await;
    until("the sign-in screen", || {
        screen.heard(r#""t":"reach","screen":true"#)
    })
    .await;
    let block = ToHost::BlockInput { on: true };
    entered.tell(&block).await.unwrap();
    entered.tell(&key(true)).await.unwrap();
    entered.tell(&key(false)).await.unwrap();
    let first = |m: &ToHost| matches!(m, ToHost::BlockInput { .. } | ToHost::Key { .. });
    let heard = desk.hears(first).await;
    assert!(matches!(heard, ToHost::Key { down: true, .. }));
    assert_eq!(building.house.opened.load(Ordering::SeqCst), 0);
    desk.reach(Reach {
        signed_in: true,
        ..Reach::default()
    })
    .await;
    tokio::time::timeout(Duration::from_secs(40), async {
        while building.house.opened.load(Ordering::SeqCst) == 0 {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("OmniGet is opened there");
    host.show(true).await;
    tokio::time::timeout(Duration::from_secs(40), async {
        while screen.ended.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the session moves to the app");
    let (_, again) = screen.ended.lock().unwrap().clone().unwrap();
    assert!(again);
    let back = Arc::new(Screen::default());
    let session = session(&viewer, &host, &back).await.unwrap();
    assert!(!session.alone());
    session.leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_door_follows_the_session_of_the_open_app() {
    let (host, viewer) = friends().await;
    let mut building = Building::beside(&host, &[viewer.pin()]).await;
    let folder = host.porter();
    until("the app to say nothing yet", || {
        let told = Switch::read(&folder);
        assert!(told.paused || told.may_block == [viewer.pin()]);
        !told.paused && told.blocked.is_empty() && told.app.is_none()
    })
    .await;
    let screen = Arc::new(Screen::default());
    let session = session(&viewer, &host, &screen).await.unwrap();
    session.tell(&LOOKS).await.unwrap();
    let mut desk = building.desk().await;
    desk.reach(LOCKED).await;
    until("the door to be in use", || screen.shows_door(true)).await;
    let live = |folder: &PathBuf| Switch::read(folder).app.map(|app| app.live);
    assert_eq!(live(&folder), Some(vec![viewer.pin()]));

    let id = host.service.hosting()[0].id.clone();
    let looking = Permissions {
        screen: true,
        ..Permissions::NONE
    };
    host.service.regrant(&id, looking);
    until("the door to close with the right to control", || {
        screen.shows_door(false)
    })
    .await;
    host.service.regrant(&id, Permissions::ALL);
    until("the app to give it back", || {
        live(&folder) == Some(vec![viewer.pin()])
    })
    .await;
    let mut desk = building.desk().await;
    desk.reach(LOCKED).await;
    until("the door to be back", || screen.shows_door(true)).await;

    host.service.kick(None);
    until("the end of the session", || {
        screen.ended.lock().unwrap().is_some()
    })
    .await;
    until("nobody to be left at the door", || {
        live(&folder) == Some(Vec::new())
    })
    .await;
    let allowed = building.house.allows(&viewer.pin());
    assert_eq!(allowed, Err(says::APP_FIRST));
    host.service
        .book
        .change(&viewer.pin(), |c| c.access = Access::Ask)
        .unwrap();
    until("the change of access", || {
        building.house.allows(&viewer.pin()) == Err(says::BLOCKED)
    })
    .await;
    host.service.halt(true);
    until("the pause", || {
        building.house.allows(&viewer.pin()) == Err(says::PAUSED)
    })
    .await;
}
