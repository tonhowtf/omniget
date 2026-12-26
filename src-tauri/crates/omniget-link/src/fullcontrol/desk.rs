use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omniget_core::core::desktop::input::Block;
use omniget_core::core::desktop::screen::{self, Display};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use super::Reach;
use crate::error::{LinkError, Result};
use crate::hands::{Act, Hands};
use crate::host::{notice, place_cursor};
use crate::outbox::{outbox, Outbox};
use crate::proto::{ToHost, ToViewer, JSON, MAX_TEXT};
use crate::video::{Video, Wanted};
use crate::wire::Frames;

const EYES: Duration = Duration::from_millis(33);
const LOOK_EVERY: u32 = 3;
const SCREENS_EVERY: Duration = Duration::from_millis(1500);
const GOODBYE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Arrived {
    pub displays: Vec<Display>,
    pub user: String,
    pub system: String,
}

pub trait Eyes: Send + Sync + 'static {
    fn reach(&self) -> Option<Reach>;
}

type Blocking = Arc<Mutex<Option<Block>>>;

fn holds(block: &Blocking) -> bool {
    let block = block.lock().unwrap_or_else(|e| e.into_inner());
    block.as_ref().is_some_and(Block::holds)
}

struct Desk {
    outbox: Outbox,
    video: Video,
    hands: Hands,
    wanted: Wanted,
    block: Blocking,
}

struct Watching(Arc<AtomicBool>);

impl Drop for Watching {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub async fn run(frames: Frames, arrived: Arrived, eyes: Arc<dyn Eyes>) -> Result<()> {
    let (mut reader, mut writer) = frames;
    writer.json(&arrived).await?;
    let (outbox, mail) = outbox();
    let mut mailman = tokio::spawn(async move {
        let _ = mail.deliver(&mut writer).await;
        writer.close().await;
    });
    let block = Blocking::default();
    let (known, held, trouble) = (eyes.clone(), block.clone(), outbox.clone());
    let hands = Hands::start(
        move || holds(&held) || known.reach().is_some_and(|r| r.takes_input()),
        move |e| {
            let _ = trouble.json_now(&notice(&e));
        },
    )?;
    let video = Video::start(
        outbox.clone(),
        Arc::new(|| Box::pin(std::future::ready(None))),
    );
    let (told, mut news) = watch::channel(None);
    let stop = Arc::new(AtomicBool::new(false));
    let _watching = Watching(stop.clone());
    watch_front(stop, eyes, told, block.clone(), outbox.clone())?;
    let mut desk = Desk {
        outbox,
        video,
        hands,
        wanted: Wanted::default(),
        block,
    };
    let mut now = Reach::default();
    let ended = loop {
        tokio::select! {
            changed = news.changed() => {
                let seen = *news.borrow_and_update();
                let (Ok(()), Some(reach)) = (changed, seen) else {
                    break Ok(());
                };
                if now.takes_input() && !reach.takes_input() {
                    desk.hands.act(Act::Release);
                }
                now = reach;
                desk.look(now);
                desk.outbox.json(&ToViewer::Reach(now)).await?;
            }
            frame = reader.frame() => match frame {
                Ok((JSON, body)) => match serde_json::from_slice(&body) {
                    Ok(ToHost::Bye) => break Ok(()),
                    Ok(message) => desk.obey(message, now).await,
                    Err(e) => tracing::debug!("[full control] ignored message: {e}"),
                },
                Ok(_) => {}
                Err(LinkError::Closed) => break Ok(()),
                Err(e) => break Err(e),
            },
            _ = &mut mailman => return Ok(()),
        }
    };
    desk.unblock();
    desk.hands.act(Act::Release);
    drop(desk);
    let _ = tokio::time::timeout(GOODBYE, mailman).await;
    ended
}

impl Desk {
    fn look(&self, reach: Reach) {
        self.video.want(Wanted {
            paused: self.wanted.paused || !reach.screen,
            ..self.wanted
        });
    }

    fn unblock(&self) {
        *self.block.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    async fn obey(&mut self, message: ToHost, reach: Reach) {
        let display = self.wanted.display;
        match message {
            ToHost::Video {
                display,
                quality,
                paused,
                ..
            } => {
                self.wanted = Wanted {
                    display,
                    quality,
                    h264: false,
                    paused,
                };
                self.look(reach);
            }
            ToHost::Ack { seq } => self.video.seen(seq),
            ToHost::Refresh => self.video.refresh(),
            ToHost::Move { x, y } => self.hands.act(Act::Move { display, x, y }),
            ToHost::Button { x, y, button, down } => self.hands.act(Act::Button {
                display,
                x,
                y,
                button,
                down,
            }),
            ToHost::Wheel { dx, dy } => self.hands.act(Act::Wheel { dx, dy }),
            ToHost::Key { code, down } => self.hands.act(Act::Key { code, down }),
            ToHost::Text { text } if text.len() <= MAX_TEXT => self.hands.act(Act::Text(text)),
            ToHost::Release => self.hands.act(Act::Release),
            ToHost::Combo { name } => self.hands.act(Act::Combo(name)),
            ToHost::BlockInput { on: false } => self.unblock(),
            ToHost::BlockInput { on: true } => {
                let started = tokio::task::spawn_blocking(Block::start).await;
                let started = started.map_err(|e| LinkError::Io(e.to_string()));
                match started.and_then(|done| done.map_err(LinkError::from)) {
                    Ok(held) => {
                        *self.block.lock().unwrap_or_else(|e| e.into_inner()) = Some(held);
                    }
                    Err(e) => {
                        let _ = self.outbox.json(&notice(&e)).await;
                    }
                }
            }
            _ => {}
        }
    }
}

fn watch_front(
    stop: Arc<AtomicBool>,
    eyes: Arc<dyn Eyes>,
    told: watch::Sender<Option<Reach>>,
    block: Blocking,
    outbox: Outbox,
) -> Result<()> {
    std::thread::Builder::new()
        .name("full-control-eyes".into())
        .spawn(move || {
            let mut reach = Reach::default();
            let mut displays = Vec::new();
            let mut looked: Option<Instant> = None;
            let mut cursor = None;
            for turn in 0u32.. {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                if turn % LOOK_EVERY == 0 {
                    let Some(seen) = eyes.reach() else { break };
                    reach = Reach {
                        blocked: holds(&block),
                        ..seen
                    };
                    told.send_if_modified(|last| last.replace(reach) != Some(reach));
                }
                if reach.screen {
                    if looked.is_none_or(|at| at.elapsed() > SCREENS_EVERY) {
                        looked = Some(Instant::now());
                        tell_displays(&mut displays, &outbox);
                    }
                    let seen = screen::cursor();
                    if seen != cursor {
                        if let Some(at) = seen.as_ref().and_then(|c| place_cursor(&displays, c)) {
                            let _ = outbox.json_now(&at);
                        }
                        cursor = seen;
                    }
                } else {
                    looked = None;
                }
                std::thread::sleep(EYES);
            }
        })?;
    Ok(())
}

fn tell_displays(known: &mut Vec<Display>, outbox: &Outbox) {
    let Ok(found) = screen::displays() else {
        return;
    };
    if found != *known {
        let displays = found.clone();
        let _ = outbox.json_now(&ToViewer::Displays { displays });
        *known = found;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::memory_pair;

    struct Front(Mutex<Option<Reach>>);

    impl Eyes for Front {
        fn reach(&self) -> Option<Reach> {
            *self.0.lock().unwrap()
        }
    }

    #[tokio::test]
    async fn the_desk_says_what_is_in_front_and_leaves_with_the_session() {
        let ((mut reader, mut writer), there) = memory_pair();
        let front = Arc::new(Front(Mutex::new(Some(Reach::default()))));
        let arrived = Arrived {
            user: "ana".into(),
            ..Arrived::default()
        };
        let desk = tokio::spawn(run(there, arrived, front.clone()));
        let first: Arrived = reader.json().await.unwrap();
        assert_eq!(first.user, "ana");
        let ToViewer::Reach(seen) = reader.json().await.unwrap() else {
            panic!("the front comes first");
        };
        assert_eq!(seen, Reach::default());
        writer
            .json(&ToHost::Video {
                display: 0,
                quality: crate::proto::Quality::Fast,
                h264: true,
                paused: true,
            })
            .await
            .unwrap();
        let elevated = Reach {
            input: true,
            signed_in: true,
            ..Reach::default()
        };
        *front.0.lock().unwrap() = Some(elevated);
        let ToViewer::Reach(seen) = reader.json().await.unwrap() else {
            panic!("a change is told");
        };
        assert_eq!(seen, elevated);
        *front.0.lock().unwrap() = None;
        tokio::time::timeout(Duration::from_secs(5), desk)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(reader.frame().await.is_err());
    }
}
