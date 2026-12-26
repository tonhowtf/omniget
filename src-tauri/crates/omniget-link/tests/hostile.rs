mod common;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{friends, until, Pc};
use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::peer::identity::Identity;
use omniget_link::admission::{enter, Prompt, Step};
use omniget_link::error::{LinkError, Result};
use omniget_link::files::{self, Ask, Clash};
use omniget_link::proto::{Card, Clip, HostInfo, Open, Permission, Permissions, ToHost};
use omniget_link::says;
use omniget_link::service::{Decision, Event, Service};
use omniget_link::viewer::Target;
use omniget_link::wire::{Conn, Tls};

const QUIET: Permissions = Permissions {
    clipboard: false,
    ..Permissions::ALL
};

type Asked = Box<dyn Fn() -> Option<String> + Send + Sync>;

struct Words(Asked);

impl Prompt for Words {
    fn step(&self, step: Step) -> BoxFuture<'_, Option<String>> {
        let said = match step {
            Step::Asking { .. } => None,
            Step::Password { .. } | Step::Code => (self.0)(),
        };
        async move { said }.boxed()
    }
}

fn silent() -> Words {
    Words(Box::new(|| None))
}

struct Stranger {
    tls: Tls,
    card: Card,
}

impl Stranger {
    fn new(name: &str) -> Self {
        let identity = Identity::generate().unwrap().1;
        let card = Card {
            pin: identity.pin.clone(),
            name: name.into(),
            os: "linux".into(),
            arch: "x86_64".into(),
            version: "1.0.5".into(),
            port: 0,
        };
        Self {
            tls: Tls::new(identity).unwrap(),
            card,
        }
    }

    async fn knock(&self, host: &Pc) -> Conn {
        let port = host.service.port().await.unwrap();
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let wait = Duration::from_secs(5);
        Conn::dial(&self.tls, &self.card, addr, None, None, wait)
            .await
            .unwrap()
    }

    async fn ask(
        &self,
        host: &Pc,
        want: Permissions,
        password: bool,
        words: &dyn Prompt,
    ) -> Result<(Conn, HostInfo)> {
        let mut conn = self.knock(host).await;
        conn.writer
            .json(&Open::Session {
                want,
                password,
                resume: None,
            })
            .await?;
        let theirs = conn.card.clone();
        let entered = enter(
            &mut conn.reader,
            &mut conn.writer,
            &self.card,
            &theirs,
            words,
            false,
        )
        .await?;
        conn.welcome();
        Ok((conn, *entered.info))
    }

    async fn enter(&self, host: &Pc, want: Permissions) -> (Conn, HostInfo) {
        let quiet = silent();
        let (came, ()) = tokio::join!(self.ask(host, want, false, &quiet), async {
            let request = host.asked().await;
            let decision = Decision {
                allow: true,
                permissions: want,
                ..Decision::default()
            };
            assert!(host.service.answer(&request.id, decision));
        });
        came.unwrap()
    }
}

async fn ends_quickly(host: &Pc, why: &str) {
    let started = Instant::now();
    host.service.kick(None);
    until(why, || host.service.hosting().is_empty()).await;
    assert!(started.elapsed() < Duration::from_secs(2), "{why}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_picture_that_never_arrives_does_not_hold_the_session() {
    let host = Pc::on("Host").await;
    let (mut conn, _) = Stranger::new("Guest").enter(&host, QUIET).await;
    let promised = ToHost::Clipboard {
        clip: Clip::Image {
            width: 10,
            height: 10,
        },
    };
    conn.writer.json(&promised).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(host.service.hosting().len(), 1);
    ends_quickly(&host, "the owner to end the session").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_that_never_reads_does_not_hold_the_session() {
    let host = Pc::on("Host").await;
    let (mut conn, _) = Stranger::new("Guest").enter(&host, QUIET).await;
    let flood = tokio::spawn(async move {
        for id in 0..400_000 {
            if conn.writer.json(&ToHost::Ping { id }).await.is_err() {
                break;
            }
        }
        conn
    });
    tokio::time::sleep(Duration::from_millis(700)).await;
    ends_quickly(&host, "the owner to end the session").await;
    flood.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn switching_sides_waits_for_a_click() {
    let host = Pc::on("Host").await;
    let (mut conn, _) = Stranger::new("Guest").enter(&host, QUIET).await;
    for _ in 0..3 {
        conn.writer.json(&ToHost::SwitchSides).await.unwrap();
    }
    until("the offer", || !host.service.offered().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    let offered = host.service.offered();
    assert_eq!(offered.len(), 1);
    assert_eq!(offered[0].name, "Guest");
    let mut events = host.events.lock().unwrap();
    let told = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|e| matches!(e, Event::Offered { .. }))
        .count();
    assert_eq!(told, 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn only_what_was_allowed_is_told_about_this_computer() {
    let host = Pc::on("Host").await;
    let only_files = Permissions {
        files: true,
        ..Permissions::NONE
    };
    let (_conn, info) = Stranger::new("Guest").enter(&host, only_files).await;
    assert!(info.displays.is_empty() && info.macs.is_empty() && info.user.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_address_cannot_keep_everyone_else_out() {
    let host = Pc::on("Host").await;
    let port = host.service.port().await.unwrap();
    let mut waiting = Vec::new();
    for name in ["One", "Two"] {
        let stranger = Stranger::new(name);
        let mut conn = stranger.knock(&host).await;
        let open = Open::Session {
            want: QUIET,
            password: false,
            resume: None,
        };
        conn.writer.json(&open).await.unwrap();
        waiting.push(tokio::spawn(async move {
            let theirs = conn.card.clone();
            let (reader, writer) = (&mut conn.reader, &mut conn.writer);
            let _ = enter(reader, writer, &stranger.card, &theirs, &silent(), false).await;
        }));
        assert_eq!(host.asked().await.name, name);
    }
    let order: Vec<_> = host.service.asking().into_iter().map(|a| a.name).collect();
    assert_eq!(order, ["One", "Two"]);
    let third = Stranger::new("Three")
        .ask(&host, QUIET, false, &silent())
        .await;
    assert!(matches!(third, Err(LinkError::Refused(why)) if why == says::BUSY));

    for asker in waiting {
        asker.abort();
    }
    until("the requests to go away", || {
        host.service.asking().is_empty()
    })
    .await;
    let mut asked = 2;
    let refused = loop {
        let stranger = Stranger::new("Again");
        let mut conn = stranger.knock(&host).await;
        let open = Open::Session {
            want: QUIET,
            password: false,
            resume: None,
        };
        conn.writer.json(&open).await.unwrap();
        let theirs = conn.card.clone();
        let quiet = silent();
        let entering = enter(
            &mut conn.reader,
            &mut conn.writer,
            &stranger.card,
            &theirs,
            &quiet,
            false,
        );
        let ended = tokio::time::timeout(Duration::from_millis(400), entering).await;
        if let Ok(Err(e)) = ended {
            break e;
        }
        asked += 1;
        assert!(asked < 20, "a stranger may ask without end");
        drop(conn);
        until("the request to go away", || {
            host.service.asking().is_empty()
        })
        .await;
    };
    assert!(matches!(refused, LinkError::Refused(why) if why == says::TRY_LATER));
    assert!(asked >= 5, "{asked}");
    assert_eq!(host.service.port().await, Some(port));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_password_changed_meanwhile_opens_nothing() {
    let host = Pc::on("Host").await;
    host.service
        .book
        .set_password(Some("the old password"))
        .unwrap();
    let service = host.service.clone();
    let words = Words(Box::new(move || {
        service.book.set_password(Some("the new password")).unwrap();
        Some("the old password".into())
    }));
    let came = Stranger::new("Guest").ask(&host, QUIET, true, &words).await;
    assert!(matches!(came, Err(LinkError::Refused(_))));
    assert!(host.service.hosting().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_right_taken_in_a_session_beats_the_standing_one() {
    let (host, viewer) = friends().await;
    let allowed = |permission| host.service.may(&viewer.pin(), permission).is_ok();
    let watching = Permissions {
        screen: true,
        input: true,
        ..Permissions::NONE
    };
    let window = Arc::new(Nothing);
    let request = omniget_link::viewer::Request {
        target: Target::Known(host.pin()),
        want: watching,
        password: false,
        resume: None,
    };
    let session = omniget_link::viewer::connect(&viewer.service, request, &silent(), window)
        .await
        .unwrap();
    until("the session", || host.service.hosting().len() == 1).await;
    assert!(
        allowed(Permission::Files),
        "asking for less takes nothing away"
    );

    let with_files = Permissions {
        files: true,
        ..watching
    };
    host.service.regrant(&session.id, with_files);
    host.service.regrant(&session.id, watching);
    assert!(!allowed(Permission::Files));
    assert!(viewer.service.open_files(&host.pin()).await.is_err());
    host.service.regrant(&session.id, with_files);
    assert!(allowed(Permission::Files));
    host.service.regrant(&session.id, watching);
    session.leave().await;
    until("the end", || host.service.hosting().is_empty()).await;
    assert!(allowed(Permission::Files));
}

struct Nothing;

impl omniget_link::viewer::Window for Nothing {
    fn media(&self, _: u8, _: Vec<u8>) {}
    fn message(&self, _: &omniget_link::proto::ToViewer) {}
    fn note(&self, _: &omniget_link::viewer::Note) {}
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_clipboard_is_not_part_of_the_files() {
    let (host, viewer) = friends().await;
    host.service
        .book
        .change(&viewer.pin(), |c| c.permissions = QUIET)
        .unwrap();
    let mut conn = viewer.service.open_files(&host.pin()).await.unwrap();
    let paste = Ask::Put {
        into: None,
        clash: Clash::KeepBoth,
    };
    for ask in [Ask::GetClip, paste] {
        let answer = files::ask(&mut conn.reader, &mut conn.writer, &ask).await;
        assert!(answer.is_err(), "{ask:?}");
    }
    files::ask(&mut conn.reader, &mut conn.writer, &Ask::Places)
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_pause_survives_a_restart() {
    let host = Pc::on("Host").await;
    host.service.halt(true);
    let file = host.dir.path().join("link/book.json");
    let again = |file| {
        Service::new(
            file,
            Identity::generate().unwrap().1,
            "1.0.5",
            Arc::new(Deaf),
        )
        .unwrap()
    };
    assert!(again(file.clone()).halted());
    host.service.halt(false);
    assert!(!again(file).halted());
}

struct Deaf;

impl omniget_link::service::Desk for Deaf {
    fn event(&self, _: Event) {}
    fn video_tool(&self) -> BoxFuture<'static, Option<std::path::PathBuf>> {
        async { None }.boxed()
    }
    fn rpc(
        &self,
        _: omniget_link::service::Guest,
        _: String,
        _: serde_json::Value,
    ) -> BoxFuture<'static, std::result::Result<serde_json::Value, String>> {
        async { Err("deaf".into()) }.boxed()
    }
    fn draw(&self, _: u32, _: Option<&omniget_link::proto::Stroke>) {}
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn guesses_made_at_the_same_time_do_not_pass_the_limit() {
    let host = Pc::on("Host").await;
    host.service
        .book
        .set_password(Some("the real password"))
        .unwrap();
    let wrong = Arc::new(Mutex::new(0));
    let mut tries = tokio::task::JoinSet::new();
    let port = host.service.port().await.unwrap();
    for _ in 0..12 {
        let wrong = wrong.clone();
        tries.spawn(async move {
            let stranger = Stranger::new("Guest");
            let addr = SocketAddr::from(([127, 0, 0, 1], port));
            let wait = Duration::from_secs(5);
            let mut conn = Conn::dial(&stranger.tls, &stranger.card, addr, None, None, wait)
                .await
                .unwrap();
            let open = Open::Session {
                want: QUIET,
                password: true,
                resume: None,
            };
            conn.writer.json(&open).await.unwrap();
            let theirs = conn.card.clone();
            let words = Words(Box::new(move || {
                *wrong.lock().unwrap() += 1;
                Some("a wrong password".into())
            }));
            let (reader, writer) = (&mut conn.reader, &mut conn.writer);
            enter(reader, writer, &stranger.card, &theirs, &words, false)
                .await
                .map(|_| ())
        });
    }
    while let Some(done) = tries.join_next().await {
        assert!(matches!(done.unwrap(), Err(LinkError::Refused(_))));
    }
    let last = Stranger::new("Late")
        .ask(&host, QUIET, true, &silent())
        .await;
    assert!(matches!(last, Err(LinkError::Refused(why)) if why == says::TOO_MANY_PASSWORDS));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_guest_cannot_order_endless_calls() {
    let host = Pc::on("Host").await;
    let door = tokio::net::TcpListener::bind("0.0.0.0:0").await.unwrap();
    let mut guest = Stranger::new("Guest");
    guest.card.port = door.local_addr().unwrap().port();
    let (mut conn, _) = guest.enter(&host, QUIET).await;
    let tls = Arc::new(guest);
    let (called, mut calls) = tokio::sync::mpsc::unbounded_channel();
    let answering = tokio::spawn(async move {
        while let Ok((tcp, from)) = door.accept().await {
            let (guest, called) = (tls.clone(), called.clone());
            tokio::spawn(async move {
                if let Ok(silent) = Conn::accept(&guest.tls, &guest.card, tcp, from).await {
                    let _ = called.send(silent);
                }
            });
        }
    });
    for n in 0..90 {
        let nonce = format!("n{n}");
        conn.writer.json(&ToHost::Dial { nonce }).await.unwrap();
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let mut held = Vec::new();
    while let Ok(silent) = calls.try_recv() {
        held.push(silent);
    }
    assert!(!held.is_empty(), "the host never called back");
    assert!(held.len() <= 32, "{} connections are held open", held.len());
    answering.abort();
}
