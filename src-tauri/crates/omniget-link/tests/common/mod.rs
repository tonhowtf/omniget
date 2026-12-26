#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::peer::identity::Identity;
use omniget_link::book::Access;
use omniget_link::proto::{Permissions, Stroke};
use omniget_link::service::{AskRequest, Desk, Event, Guest, Service};
use omniget_link::viewer::Target;
use serde_json::{json, Value};
use tokio::sync::mpsc;

pub struct TestDesk {
    events: mpsc::UnboundedSender<Event>,
    working: Arc<AtomicUsize>,
    porter: PathBuf,
}

struct Working(Arc<AtomicUsize>);

impl Drop for Working {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Desk for TestDesk {
    fn event(&self, event: Event) {
        let _ = self.events.send(event);
    }

    fn video_tool(&self) -> BoxFuture<'static, Option<PathBuf>> {
        async { None }.boxed()
    }

    fn rpc(
        &self,
        guest: Guest,
        path: String,
        body: Value,
    ) -> BoxFuture<'static, std::result::Result<Value, String>> {
        let working = self.working.clone();
        async move {
            if path == "slow" {
                working.fetch_add(1, Ordering::SeqCst);
                let _until_dropped = Working(working);
                std::future::pending::<()>().await;
            }
            Ok(json!({ "path": path, "body": body, "from": guest.name }))
        }
        .boxed()
    }

    fn draw(&self, _: u32, _: Option<&Stroke>) {}

    fn porter(&self) -> Option<PathBuf> {
        Some(self.porter.clone())
    }
}

pub struct Pc {
    pub service: Arc<Service>,
    pub events: Mutex<mpsc::UnboundedReceiver<Event>>,
    pub dir: tempfile::TempDir,
    working: Arc<AtomicUsize>,
}

impl Pc {
    pub async fn on(name: &str) -> Self {
        let mut dir = tempfile::tempdir().unwrap();
        // WHY: Linux gives the inode of a removed folder to the next one, which would then count as the protected folder.
        dir.disable_cleanup(true);
        let (tx, rx) = mpsc::unbounded_channel();
        let working = Arc::new(AtomicUsize::new(0));
        let service = Service::new(
            dir.path().join("link/book.json"),
            Identity::generate().unwrap().1,
            "1.0.5",
            Arc::new(TestDesk {
                events: tx,
                working: working.clone(),
                porter: dir.path().join("porter"),
            }),
        )
        .unwrap();
        service.rename_me(Some(name.into())).unwrap();
        service
            .book
            .write(|c| {
                c.settings.available = true;
                Ok(())
            })
            .unwrap();
        service.settle().await.unwrap();
        Self {
            service,
            events: Mutex::new(rx),
            dir,
            working,
        }
    }

    pub fn porter(&self) -> PathBuf {
        self.dir.path().join("porter")
    }

    pub async fn hide(&self) {
        self.show(false).await;
    }

    pub async fn show(&self, on: bool) {
        self.service
            .book
            .write(|c| {
                c.settings.available = on;
                Ok(())
            })
            .unwrap();
        self.service.settle().await.unwrap();
    }

    pub fn working(&self) -> usize {
        self.working.load(Ordering::SeqCst)
    }

    pub fn pin(&self) -> String {
        self.service.card().pin
    }

    pub async fn address(&self) -> Target {
        Target::Address(format!("127.0.0.1:{}", self.service.port().await.unwrap()))
    }

    #[allow(clippy::await_holding_lock)]
    pub async fn asked(&self) -> AskRequest {
        let mut events = self.events.lock().unwrap();
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(Event::Asking { request }) = events.recv().await {
                    return request;
                }
            }
        })
        .await
        .expect("nobody asked")
    }
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("timed out waiting for {what}");
}

pub async fn friends() -> (Pc, Pc) {
    let (host, viewer) = (Pc::on("Host").await, Pc::on("Viewer").await);
    host.service
        .remember(&viewer.service.card(), None, &[])
        .unwrap();
    host.service
        .book
        .change(&viewer.pin(), |c| {
            c.access = Access::Always;
            c.permissions = Permissions::ALL;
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
    (host, viewer)
}
