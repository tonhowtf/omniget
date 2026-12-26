mod common;

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{friends, until, Pc};
use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_link::admission::{Prompt, Step};
use omniget_link::book::Access;
use omniget_link::error::{LinkError, Result};
use omniget_link::files::{self, Ask, Clash};
use omniget_link::proto::{Permissions, ToHost, ToViewer};
use omniget_link::service::{Decision, Event};
use omniget_link::viewer::{connect, Note, Request, Target, Viewed, Window};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Default)]
struct TestWindow {
    messages: Mutex<Vec<String>>,
    ended: Mutex<Option<(String, bool)>>,
}

impl Window for TestWindow {
    fn media(&self, _: u8, _: Vec<u8>) {}

    fn message(&self, message: &ToViewer) {
        self.messages
            .lock()
            .unwrap()
            .push(serde_json::to_string(message).unwrap());
    }

    fn note(&self, note: &Note) {
        if let Note::Ended { reason, again, .. } = note {
            *self.ended.lock().unwrap() = Some((reason.clone(), *again));
        }
    }
}

#[derive(Default)]
struct TestPrompt {
    passwords: Mutex<Vec<&'static str>>,
    code: Option<String>,
    number: Mutex<Option<String>>,
}

impl Prompt for TestPrompt {
    fn step(&self, step: Step) -> BoxFuture<'_, Option<String>> {
        async move {
            match step {
                Step::Asking { number, .. } => {
                    *self.number.lock().unwrap() = Some(number);
                    None
                }
                Step::Password { .. } => self.passwords.lock().unwrap().pop().map(String::from),
                Step::Code => self.code.clone(),
            }
        }
        .boxed()
    }
}

const QUIET: Permissions = Permissions {
    clipboard: false,
    ..Permissions::ALL
};

fn request(target: Target) -> Request {
    Request {
        target,
        want: QUIET,
        password: false,
        resume: None,
    }
}

async fn open(
    viewer: &Pc,
    request: Request,
    prompt: Arc<TestPrompt>,
) -> (
    tokio::task::JoinHandle<Result<Arc<Viewed>>>,
    Arc<TestWindow>,
) {
    let window = Arc::new(TestWindow::default());
    let (service, shown) = (viewer.service.clone(), window.clone());
    let task = tokio::spawn(async move { connect(&service, request, &*prompt, shown).await });
    (task, window)
}

fn allow(always: bool, permissions: Permissions) -> Decision {
    Decision {
        allow: true,
        always,
        block: false,
        permissions,
    }
}

async fn files_work(viewer: &Pc, host: &Pc) -> Result<Value> {
    let mut conn = viewer.service.open_files(&host.pin()).await?;
    files::ask(&mut conn.reader, &mut conn.writer, &Ask::Places).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn allowing_once_lasts_only_for_the_session() {
    let (host, viewer) = (Pc::on("Windows PC").await, Pc::on("Mac").await);
    let prompt = Arc::new(TestPrompt::default());
    let (task, window) = open(&viewer, request(host.address().await), prompt.clone()).await;
    let ask = host.asked().await;
    assert_eq!(ask.name, "Mac");
    until("the viewer to see the number", || {
        prompt.number.lock().unwrap().is_some()
    })
    .await;
    assert_eq!(prompt.number.lock().unwrap().as_deref(), Some(&*ask.number));
    assert!(host
        .service
        .may(&viewer.pin(), omniget_link::proto::Permission::Files)
        .is_err());
    assert!(host.service.answer(&ask.id, allow(false, QUIET)));
    let session = task.await.unwrap().unwrap();
    assert_eq!(session.name, "Windows PC");
    assert_eq!(session.grant(), QUIET);
    assert_eq!(host.service.hosting().len(), 1);

    let places = files_work(&viewer, &host).await.unwrap();
    assert!(places["places"].as_array().is_some_and(|p| !p.is_empty()));
    let said = viewer
        .service
        .rpc(
            &host.pin(),
            "exec",
            &json!({"op": "info"}),
            Duration::from_secs(5),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(said["from"], "Mac");

    session.leave().await;
    until("the session to end", || host.service.hosting().is_empty()).await;
    until("the window to know", || {
        window.ended.lock().unwrap().is_some()
    })
    .await;
    assert_eq!(
        *window.ended.lock().unwrap(),
        Some(("you finished".into(), false))
    );
    assert!(matches!(
        files_work(&viewer, &host).await,
        Err(LinkError::NotAllowed(_))
    ));
    assert!(viewer
        .service
        .rpc(&host.pin(), "exec", &json!({}), Duration::from_secs(5))
        .await
        .unwrap()
        .is_err());
    until("the visit to be written down", || {
        let history = host.service.book.read(|c| c.history.clone());
        history[0].incoming && history[0].ended_ms.is_some()
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn always_connects_without_asking_and_respects_limits() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    let look = Permissions {
        screen: true,
        files: true,
        ..Permissions::NONE
    };
    let (task, _) = open(
        &viewer,
        request(host.address().await),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let ask = host.asked().await;
    host.service.answer(&ask.id, allow(true, look));
    let session = task.await.unwrap().unwrap();
    assert_eq!(session.grant(), look);
    session.leave().await;
    until("the session to end", || host.service.hosting().is_empty()).await;

    files_work(&viewer, &host).await.unwrap();
    assert!(viewer
        .service
        .rpc(&host.pin(), "exec", &json!({}), Duration::from_secs(5))
        .await
        .unwrap()
        .is_err());
    let (task, _) = open(
        &viewer,
        request(Target::Known(host.pin())),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let session = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("it asked again")
        .unwrap()
        .unwrap();
    assert_eq!(session.grant(), look);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn refusing_and_blocking_close_the_door() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    let (task, _) = open(
        &viewer,
        request(host.address().await),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let ask = host.asked().await;
    host.service.answer(
        &ask.id,
        Decision {
            block: true,
            ..Decision::default()
        },
    );
    assert!(matches!(task.await.unwrap(), Err(LinkError::Refused(_))));
    assert_eq!(host.service.book.standing(&viewer.pin()).0, Access::Never);
    let (task, _) = open(
        &viewer,
        request(host.address().await),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let refused = tokio::time::timeout(Duration::from_secs(5), task).await;
    assert!(matches!(
        refused.unwrap().unwrap(),
        Err(LinkError::Refused(_))
    ));
    assert!(host.service.hosting().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_kept_out_of_its_network_says_so() {
    let pc = Pc::on("Mac").await;
    pc.hide().await;
    let mac = &pc.service;
    let why = async |address: &str| mac.dial_address(address).await.err().unwrap();
    assert_eq!(why("127.0.0.1:9").await.key(), None);
    mac.set_kept_out(true);
    let told = why("127.0.0.1:9").await;
    assert_eq!(told.key().as_deref(), Some("mac_network"));
    assert_eq!(told.code(), "LINK_UNREACHABLE");
    assert_eq!(why("8.8.8.8").await.code(), "LINK_NOT_PRIVATE");
    mac.settle().await.unwrap();
    assert_eq!(why("127.0.0.1:9").await.key(), None);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_password_opens_only_when_it_is_right() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    host.service.book.set_password(Some("open sesame")).unwrap();
    let with = |words: Vec<&'static str>| {
        Arc::new(TestPrompt {
            passwords: Mutex::new(words),
            ..TestPrompt::default()
        })
    };
    let mut ask = request(host.address().await);
    ask.password = true;
    let (task, _) = open(&viewer, ask, with(vec!["open sesame", "wrong one"])).await;
    let session = task.await.unwrap().unwrap();
    assert_eq!(session.grant(), QUIET);
    session.leave().await;
    until("the session to end", || host.service.hosting().is_empty()).await;

    let mut ask = request(host.address().await);
    ask.password = true;
    let (task, _) = open(
        &viewer,
        ask,
        with(vec!["bad", "bad", "bad", "bad", "bad", "bad"]),
    )
    .await;
    let failed = task.await.unwrap();
    assert!(
        matches!(failed, Err(LinkError::Refused(_))),
        "{:?}",
        failed.err()
    );
    assert!(host.service.hosting().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pausing_ends_everything_at_once() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    let (task, window) = open(
        &viewer,
        request(host.address().await),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let ask = host.asked().await;
    host.service.answer(&ask.id, allow(true, QUIET));
    let _session = task.await.unwrap().unwrap();
    host.service.halt(true);
    until("the session to end", || host.service.hosting().is_empty()).await;
    until("the window to know", || {
        window.ended.lock().unwrap().is_some()
    })
    .await;
    assert!(!window.ended.lock().unwrap().as_ref().unwrap().1);
    assert!(files_work(&viewer, &host).await.is_err());
    host.service.halt(false);
    files_work(&viewer, &host).await.unwrap();
}

async fn slow_command(viewer: &Pc, host: &Pc) -> tokio::task::JoinHandle<bool> {
    let (service, pin) = (viewer.service.clone(), host.pin());
    let running = tokio::spawn(async move {
        let answer = service
            .rpc(&pin, "slow", &json!({}), Duration::from_secs(30))
            .await;
        matches!(answer, Ok(Ok(_)))
    });
    until("the command to run", || host.working() == 1).await;
    running
}

async fn stopped(host: &Pc, running: tokio::task::JoinHandle<bool>, why: &str) {
    until(why, || host.working() == 0).await;
    let finished = tokio::time::timeout(Duration::from_secs(5), running).await;
    assert!(!finished.expect("the viewer still waits").unwrap(), "{why}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn work_in_progress_stops_with_the_permission_that_allowed_it() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    let once = |permissions| {
        let (host, viewer) = (&host, &viewer);
        async move {
            let (task, _) = open(
                viewer,
                request(host.address().await),
                Arc::new(TestPrompt::default()),
            )
            .await;
            let ask = host.asked().await;
            host.service.answer(&ask.id, allow(false, permissions));
            let session = task.await.unwrap().unwrap();
            until("the session to be listed", || {
                host.service.hosting().len() == 1
            })
            .await;
            session
        }
    };

    let session = once(QUIET).await;
    let running = slow_command(&viewer, &host).await;
    let less = Permissions {
        commands: false,
        ..QUIET
    };
    assert!(host.service.regrant(&session.id, less));
    stopped(&host, running, "the permission was taken back").await;
    assert_eq!(host.service.hosting().len(), 1);
    host.service.kick(None);
    until("the session to end", || host.service.hosting().is_empty()).await;

    once(QUIET).await;
    let running = slow_command(&viewer, &host).await;
    host.service.kick(None);
    stopped(&host, running, "the owner ended the session").await;

    let session = once(QUIET).await;
    let running = slow_command(&viewer, &host).await;
    session.leave().await;
    stopped(&host, running, "the session is over").await;

    host.service
        .remember(&viewer.service.card(), None, &[])
        .unwrap();
    let always = |access| {
        host.service
            .book
            .change(&viewer.pin(), |c| {
                c.access = access;
                c.permissions = Permissions::ALL;
            })
            .unwrap();
    };
    always(Access::Always);
    let running = slow_command(&viewer, &host).await;
    always(Access::Ask);
    stopped(&host, running, "it is not always allowed anymore").await;

    always(Access::Always);
    let running = slow_command(&viewer, &host).await;
    host.service.halt(true);
    stopped(&host, running, "remote access is paused").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dropped_session_comes_back_without_asking() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    let (task, _) = open(
        &viewer,
        request(host.address().await),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let ask = host.asked().await;
    host.service.answer(&ask.id, allow(false, QUIET));
    let session = task.await.unwrap().unwrap();
    let id = session.id.clone();
    session.cut();
    until("the session to end", || host.service.hosting().is_empty()).await;
    let mut again = request(Target::Known(host.pin()));
    again.resume = Some(id.clone());
    let (task, _) = open(&viewer, again, Arc::new(TestPrompt::default())).await;
    let back = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("it asked again")
        .unwrap()
        .unwrap();
    assert_eq!(back.grant(), QUIET);
    back.leave().await;
    until("the session to end", || host.service.hosting().is_empty()).await;

    let (task, _) = open(
        &viewer,
        request(Target::Known(host.pin())),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let ask = host.asked().await;
    host.service.answer(&ask.id, allow(false, QUIET));
    let before = task.await.unwrap().unwrap();
    let mut again = request(Target::Known(host.pin()));
    again.resume = Some(before.id.clone());
    let (task, _) = open(&viewer, again, Arc::new(TestPrompt::default())).await;
    let back = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("it asked although that computer had not noticed the loss yet")
        .unwrap()
        .unwrap();
    until("only the new session to stay", || {
        host.service.hosting().iter().all(|h| h.id == back.id)
    })
    .await;
    host.service.kick(None);
    until("the session to end", || host.service.hosting().is_empty()).await;
    for ended in [id, before.id.clone(), back.id.clone()] {
        let mut stolen = request(Target::Known(host.pin()));
        stolen.resume = Some(ended);
        let (task, _) = open(&viewer, stolen, Arc::new(TestPrompt::default())).await;
        let ask = host.asked().await;
        host.service.answer(&ask.id, Decision::default());
        assert!(task.await.unwrap().is_err());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_computer_behind_a_firewall_can_offer_its_screen() {
    let (host, viewer) = (Pc::on("Blocked PC").await, Pc::on("Mac").await);
    let port = viewer.service.port().await.unwrap();
    let mut card = viewer.service.card();
    card.port = port;
    host.service
        .remember(
            &card,
            Some(format!("127.0.0.1:{port}").parse().unwrap()),
            &[],
        )
        .unwrap();
    host.service.offer(&viewer.pin()).await.unwrap();
    until("the offer", || {
        let mut events = viewer.events.lock().unwrap();
        matches!(events.try_recv(), Ok(Event::Offered { .. }))
    })
    .await;
    let (task, _) = open(
        &viewer,
        request(Target::Offer(host.pin())),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let session = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("it asked")
        .unwrap()
        .unwrap();
    assert_eq!(session.name, "Blocked PC");
    until("the offer to leave the screen", || {
        let mut events = viewer.events.lock().unwrap();
        matches!(events.try_recv(), Ok(Event::AskClosed { id }) if id == host.pin())
    })
    .await;

    viewer
        .service
        .book
        .change(&host.pin(), |c| {
            c.addrs = vec!["127.0.0.1:9".parse().unwrap()];
        })
        .unwrap();
    files_work(&viewer, &host).await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_offer_never_waits_beside_an_open_session() {
    let (host, viewer) = friends().await;
    let port = viewer.service.port().await.unwrap();
    let there = Some(format!("127.0.0.1:{port}").parse().unwrap());
    host.service
        .remember(&viewer.service.card(), there, &[])
        .unwrap();
    host.service.offer(&viewer.pin()).await.unwrap();
    until("the offer", || !viewer.service.offered().is_empty()).await;
    let prompt = Arc::new(TestPrompt::default());
    let (task, _) = open(&viewer, request(Target::Known(host.pin())), prompt).await;
    task.await.unwrap().unwrap();
    assert!(viewer.service.offered().is_empty());

    host.service.offer(&viewer.pin()).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(viewer.service.offered().is_empty());
}

async fn slow_road(to: u16, going: Duration, coming: Duration) -> SocketAddr {
    let road = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = road.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut near, _) = road.accept().await.unwrap();
        let mut far = TcpStream::connect(("127.0.0.1", to)).await.unwrap();
        let ((mut near_in, mut near_out), (mut far_in, mut far_out)) = (near.split(), far.split());
        let greeted = AtomicBool::new(false);
        let go = async {
            let mut some = vec![0; 1 << 16];
            let mut first = true;
            while let Ok(got @ 1..) = near_in.read(&mut some).await {
                if !first {
                    greeted.store(true, Ordering::SeqCst);
                    tokio::time::sleep(going).await;
                }
                first = false;
                far_out.write_all(&some[..got]).await.unwrap();
            }
        };
        let come = async {
            let mut some = vec![0; 1 << 16];
            while let Ok(got @ 1..) = far_in.read(&mut some).await {
                if greeted.load(Ordering::SeqCst) {
                    tokio::time::sleep(coming).await;
                }
                if near_out.write_all(&some[..got]).await.is_err() {
                    break;
                }
            }
        };
        tokio::join!(go, come);
    });
    addr
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_address_given_up_does_not_replace_the_offer() {
    let host = Pc::on("Blocked PC").await;
    host.hide().await;
    let viewer = Pc::on("Mac").await;
    let port = viewer.service.port().await.unwrap();
    let (soon, never) = (Duration::from_millis(100), Duration::from_secs(600));
    let good = slow_road(port, Duration::ZERO, soon * 3).await;
    let given_up = slow_road(port, soon, never).await;
    host.service
        .remember(&viewer.service.card(), Some(good), &[])
        .unwrap();
    host.service
        .book
        .change(&viewer.pin(), |c| c.addrs = vec![given_up, good])
        .unwrap();
    host.service.offer(&viewer.pin()).await.unwrap();
    until("the offer", || !viewer.service.offered().is_empty()).await;
    let prompt = Arc::new(TestPrompt::default());
    let (task, _) = open(&viewer, request(Target::Offer(host.pin())), prompt).await;
    let session = tokio::time::timeout(Duration::from_secs(20), task).await;
    assert_eq!(session.unwrap().unwrap().unwrap().name, "Blocked PC");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn folders_travel_between_the_two() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    host.service
        .remember(&viewer.service.card(), None, &[])
        .unwrap();
    host.service
        .book
        .change(&viewer.pin(), |c| {
            c.access = Access::Always;
            c.permissions = Permissions {
                files: true,
                ..Permissions::NONE
            };
        })
        .unwrap();
    let port = host.service.port().await.unwrap();
    viewer
        .service
        .remember(
            &host.service.card(),
            Some(format!("127.0.0.1:{port}").parse().unwrap()),
            &[],
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("photos");
    std::fs::create_dir_all(from.join("2026")).unwrap();
    std::fs::write(from.join("2026/a.jpg"), b"picture").unwrap();
    let there = dir.path().join("there");
    let mut conn = viewer.service.open_files(&host.pin()).await.unwrap();
    let sent = files::give(
        &mut conn.reader,
        &mut conn.writer,
        vec![from],
        Some(there.display().to_string()),
        Clash::KeepBoth,
        &|_| {},
    )
    .await
    .unwrap();
    assert_eq!(sent.files_done, 1);
    assert_eq!(
        std::fs::read(there.join("photos/2026/a.jpg")).unwrap(),
        b"picture"
    );
    let back = dir.path().join("back");
    let got = files::fetch(
        &mut conn.reader,
        &mut conn.writer,
        Some(vec![there.join("photos").display().to_string()]),
        &back,
        Clash::KeepBoth,
        &|_| {},
    )
    .await
    .unwrap();
    assert_eq!(got.tops, vec![back.join("photos")]);
    let missing = files::fetch(
        &mut conn.reader,
        &mut conn.writer,
        Some(vec![there.join("nope").display().to_string()]),
        &back,
        Clash::KeepBoth,
        &|_| {},
    )
    .await;
    assert!(missing.is_err());
    files::ask(&mut conn.reader, &mut conn.writer, &Ask::Places)
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_was_not_allowed_is_answered_with_a_notice() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    let (task, window) = open(
        &viewer,
        request(host.address().await),
        Arc::new(TestPrompt::default()),
    )
    .await;
    let ask = host.asked().await;
    host.service
        .answer(&ask.id, allow(false, Permissions::VIEW));
    let session = task.await.unwrap().unwrap();
    session
        .tell(&ToHost::Text {
            text: "rm -rf".into(),
        })
        .await
        .unwrap();
    session
        .tell(&ToHost::Power {
            action: omniget_link::proto::PowerAction::ShutDown,
        })
        .await
        .unwrap();
    until("two notices", || {
        let messages = window.messages.lock().unwrap();
        messages
            .iter()
            .filter(|m| m.contains("LINK_NOT_ALLOWED"))
            .count()
            == 2
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn transfers_can_be_followed_and_cancelled() {
    use omniget_link::transfers::{Job, Phase};
    let (host, viewer) = friends().await;
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("a.bin");
    std::fs::write(&from, vec![7u8; 3_000_000]).unwrap();
    let there = dir.path().join("there").display().to_string();
    let id = viewer.service.transfer(
        &host.pin(),
        Job::Put {
            paths: vec![from.clone()],
            into: Some(there.clone()),
            clash: Clash::KeepBoth,
        },
    );
    let done = viewer.service.finished_transfer(&id).await.unwrap();
    assert_eq!(done.phase, Phase::Done, "{:?}", done.error);
    assert_eq!(done.progress.bytes_done, 3_000_000);
    let id = viewer.service.transfer(
        &host.pin(),
        Job::Get {
            paths: Some(vec!["/definitely/not/here".into()]),
            into: dir.path().join("back"),
            clash: Clash::KeepBoth,
            copy: false,
        },
    );
    let failed = viewer.service.finished_transfer(&id).await.unwrap();
    assert_eq!(failed.phase, Phase::Failed);
    let id = viewer.service.transfer(
        &host.pin(),
        Job::Put {
            paths: vec![from],
            into: Some(there),
            clash: Clash::KeepBoth,
        },
    );
    viewer.service.cancel_transfer(&id);
    let gone = viewer.service.finished_transfer(&id).await.unwrap();
    assert!(matches!(gone.phase, Phase::Cancelled | Phase::Done));
    assert_eq!(viewer.service.transfers().len(), 3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_port_of_the_other_computer_opens_here() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let (host, viewer) = friends().await;
    let there = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = there.local_addr().unwrap().port();
    tokio::spawn(async move {
        while let Ok((mut s, _)) = there.accept().await {
            tokio::spawn(async move {
                let mut word = [0u8; 4];
                if s.read_exact(&mut word).await.is_ok() {
                    let _ = s.write_all(b"pong").await;
                }
            });
        }
    });
    let tunnel = viewer
        .service
        .open_port(&host.pin(), 0, "localhost", port)
        .await
        .unwrap();
    for _ in 0..3 {
        let mut s = tokio::net::TcpStream::connect(("127.0.0.1", tunnel.local_port))
            .await
            .unwrap();
        s.write_all(b"ping").await.unwrap();
        let mut back = [0u8; 4];
        s.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"pong");
    }
    assert!(viewer.service.close_port(&tunnel.id));
    assert!(viewer.service.tunnels().is_empty());
    assert!(viewer
        .service
        .open_port(&host.pin(), 0, "8.8.8.8", 53)
        .await
        .is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_forgotten_computer_has_to_ask_again() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    for cut_first in [true, false] {
        let asking = request(host.address().await);
        let (task, _) = open(&viewer, asking, Arc::new(TestPrompt::default())).await;
        let ask = host.asked().await;
        host.service.answer(&ask.id, allow(false, QUIET));
        let session = task.await.unwrap().unwrap();
        let id = session.id.clone();
        if cut_first {
            session.cut();
            until("the session to end", || host.service.hosting().is_empty()).await;
        }
        host.service.forget(&viewer.pin()).unwrap();
        until("forgetting to end it", || host.service.hosting().is_empty()).await;
        let mut again = request(Target::Known(host.pin()));
        again.resume = Some(id);
        let (task, _) = open(&viewer, again, Arc::new(TestPrompt::default())).await;
        let ask = host.asked().await;
        host.service.answer(&ask.id, Decision::default());
        assert!(task.await.unwrap().is_err());
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_change_of_access_takes_the_way_back() {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    host.service.give_pass(&viewer.pin(), QUIET);
    host.service.withdraw(&viewer.pin());
    let asking = request(host.address().await);
    let (task, _) = open(&viewer, asking, Arc::new(TestPrompt::default())).await;
    let ask = host.asked().await;
    host.service.answer(&ask.id, Decision::default());
    assert!(task.await.unwrap().is_err());
}
