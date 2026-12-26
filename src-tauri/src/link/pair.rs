use std::path::PathBuf;
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::peer::identity::Identity;
use omniget_link::book::Access;
use omniget_link::proto::{Permissions, Stroke};
use omniget_link::service::{Desk, Event, Guest, Service};
use serde_json::{json, Value};

struct Quiet;

impl Desk for Quiet {
    fn event(&self, _: Event) {}

    fn video_tool(&self) -> BoxFuture<'static, Option<PathBuf>> {
        async { None }.boxed()
    }

    fn rpc(
        &self,
        _: Guest,
        path: String,
        body: Value,
    ) -> BoxFuture<'static, std::result::Result<Value, String>> {
        async move { Ok(json!({ "path": path, "body": body })) }.boxed()
    }

    fn draw(&self, _: u32, _: Option<&Stroke>) {}
}

pub struct Pc {
    pub service: Arc<Service>,
    pub dir: tempfile::TempDir,
}

impl Pc {
    async fn on(name: &str) -> Self {
        let mut dir = tempfile::tempdir().unwrap();
        // WHY: Linux gives the inode of a removed folder to the next one, which would then count as the protected folder.
        dir.disable_cleanup(true);
        let service = Service::new(
            dir.path().join("link/book.json"),
            Identity::generate().unwrap().1,
            "test",
            Arc::new(Quiet),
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
        Self { service, dir }
    }

    pub fn pin(&self) -> String {
        self.service.card().pin
    }
}

pub async fn desk_and_laptop() -> (Pc, Pc) {
    let (desk, laptop) = (Pc::on("Desk").await, Pc::on("Laptop").await);
    desk.service
        .remember(&laptop.service.card(), None, &[])
        .unwrap();
    desk.service
        .book
        .change(&laptop.pin(), |c| {
            c.access = Access::Always;
            c.permissions = Permissions::ALL;
        })
        .unwrap();
    let port = desk.service.port().await.unwrap();
    let address = format!("127.0.0.1:{port}").parse().unwrap();
    laptop
        .service
        .remember(&desk.service.card(), Some(address), &[])
        .unwrap();
    (desk, laptop)
}
