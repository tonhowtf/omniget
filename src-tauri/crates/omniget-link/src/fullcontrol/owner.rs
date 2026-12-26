use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;

use super::{code, Door, Notice, Running, Switch};
use crate::book::Access;
use crate::proto::Permissions;
use crate::service::Service;

const MOVE_IN: Duration = Duration::from_secs(20);

fn pins_of(notice: &Notice) -> impl Iterator<Item = String> + '_ {
    notice.viewers.iter().map(|v| v.pin.clone())
}

fn whole(rights: Permissions) -> bool {
    rights.screen && rights.input
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FullControl {
    pub supported: bool,
    pub on: bool,
    pub outdated: bool,
    pub code: String,
    pub viewers: Vec<String>,
}

impl Service {
    fn notice(&self) -> Option<Notice> {
        Notice::read(self.porter.as_deref()?)
    }

    pub fn full_control(&self) -> FullControl {
        let (card, notice) = (self.card(), self.notice());
        FullControl {
            supported: self.porter.is_some(),
            on: notice.is_some(),
            outdated: notice.as_ref().is_some_and(|n| n.app != card.version),
            code: code(&card.pin),
            viewers: notice
                .map_or_else(Vec::new, |n| n.viewers.into_iter().map(|v| v.pin).collect()),
        }
    }

    pub(crate) fn door(&self, pin: &str) -> Option<Door> {
        self.notice()?.door_for(pin)
    }

    fn switch(&self, notice: &Notice) -> Switch {
        let stands = |pin: &str| {
            let (access, rights) = self.book.standing(pin);
            access == Access::Always && whole(rights)
        };
        let blocks = |pin: &str| stands(pin) && self.book.standing(pin).1.block_input;
        let hosted = self.hosted_now();
        let live = hosted.iter().filter(|h| whole(h.grant()));
        let here = !hosted.is_empty();
        let settled = self.settled.fetch_or(here, Ordering::Relaxed) || here;
        Switch {
            paused: self.halted() || !self.book.settings().available,
            blocked: pins_of(notice).filter(|pin| !stands(pin)).collect(),
            may_block: pins_of(notice).filter(|pin| blocks(pin)).collect(),
            app: settled
                .then(|| Running::this(live.map(|h| h.guest.pin.clone()).collect()))
                .flatten(),
        }
    }

    pub fn tell_porter(&self) {
        let Some(folder) = &self.porter else { return };
        let Some(notice) = Notice::read(folder) else {
            return;
        };
        if let Err(e) = self.switch(&notice).write(folder) {
            tracing::warn!("[link] full control was not told: {e}");
        }
    }

    pub fn follow_porter(self: &Arc<Self>) {
        if self.notice().is_none() {
            return;
        }
        self.tell_porter();
        if self.following.swap(true, Ordering::SeqCst) {
            return;
        }
        let mut changes = self.book.changes().subscribe();
        let service = Arc::downgrade(self);
        tokio::spawn(async move {
            let moving = tokio::time::sleep(MOVE_IN);
            tokio::pin!(moving);
            loop {
                let settled = tokio::select! {
                    () = &mut moving, if !moving.is_elapsed() => true,
                    changed = changes.changed() => match changed {
                        Ok(()) => false,
                        Err(_) => return,
                    },
                };
                let Some(service) = service.upgrade() else {
                    return;
                };
                service.settled.fetch_or(settled, Ordering::Relaxed);
                service.tell_porter();
            }
        });
    }
}

#[cfg(windows)]
mod switching {
    use super::*;
    use crate::error::{LinkError, Result};
    use crate::fullcontrol::order::{command_line, Order, BEHIND_FIREWALL, CANCELLED, REMOVE};
    use crate::fullcontrol::program::Program;
    use crate::fullcontrol::Viewer;
    use crate::says;

    impl Service {
        pub async fn turn_full_control_on(
            self: &Arc<Self>,
            pins: &[String],
            language: &str,
        ) -> Result<bool> {
            let known = |pin: &String| {
                let computer = self.book.find(pin)?;
                Ok(Viewer {
                    pin: computer.pin.clone(),
                    name: computer.label().to_string(),
                })
            };
            let order = Order {
                app: std::env::current_exe()?,
                owner: omniget_core::core::process::own_sid()?,
                language: language.into(),
                viewers: pins.iter().map(known).collect::<Result<_>>()?,
            };
            let args = order.args();
            Order::read(&args[1..]).map_err(|e| LinkError::Invalid(e.into()))?;
            let program = Program::find(self.home(), &self.card().version).await?;
            let open = match program.run(command_line(&args)).await? {
                0 => true,
                BEHIND_FIREWALL => false,
                CANCELLED => return Err(LinkError::NotAllowed(says::NOT_CHANGED.into())),
                _ => return Err(LinkError::Io("the service did not start".into())),
            };
            self.book.write(|c| {
                c.settings.available = true;
                for computer in c.computers.iter_mut().filter(|c| pins.contains(&c.pin)) {
                    computer.access = Access::Always;
                    computer.permissions.screen = true;
                    computer.permissions.input = true;
                }
                Ok(())
            })?;
            self.settle().await?;
            self.follow_porter();
            Ok(open)
        }

        pub async fn turn_full_control_off(&self) -> Result<()> {
            let Some(folder) = self.porter.as_deref() else {
                return Ok(());
            };
            match Program::installed(folder).run(REMOVE.into()).await? {
                0 => Ok(()),
                _ => Err(LinkError::Io("the service could not be removed".into())),
            }
        }
    }
}

#[cfg(not(windows))]
impl Service {
    pub async fn turn_full_control_on(
        self: &Arc<Self>,
        _: &[String],
        _: &str,
    ) -> crate::error::Result<bool> {
        let elsewhere = "full control is a Windows service".to_string();
        Err(crate::error::LinkError::Unsupported(elsewhere))
    }

    pub async fn turn_full_control_off(&self) -> crate::error::Result<()> {
        Ok(())
    }
}
