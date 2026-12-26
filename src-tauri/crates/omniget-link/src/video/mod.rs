pub mod bands;
pub mod ffmpeg;
pub mod flv;
mod sps;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use omniget_core::core::desktop::screen::{self, Display, Grabber, Pixels};
use tokio::sync::watch;

use crate::error::{LinkError, Result};
use crate::outbox::Outbox;
use crate::proto::{Quality, ToViewer, VIDEO};
use ffmpeg::{Preset, Source};

pub const BANDS: u8 = 1;
pub const CONFIG: u8 = 2;
pub const CHUNK: u8 = 3;
pub(crate) const KEY: u8 = 1;

pub const HEAD: usize = 16;
pub(crate) const SEQ: std::ops::Range<usize> = 4..8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Head {
    pub kind: u8,
    pub flags: u8,
    pub display: u8,
    pub seq: u32,
    pub ts_ms: u32,
    pub width: u16,
    pub height: u16,
}

impl Head {
    pub fn read(frame: &[u8]) -> Option<(Self, &[u8])> {
        let (head, body) = frame.split_at_checked(HEAD)?;
        let long =
            |at: usize| u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let short = |at: usize| u16::from_be_bytes([head[at], head[at + 1]]);
        Some((
            Self {
                kind: head[0],
                flags: head[1],
                display: head[2],
                seq: long(4),
                ts_ms: long(8),
                width: short(12),
                height: short(14),
            },
            body,
        ))
    }

    fn write(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEAD);
        out.extend_from_slice(&[self.kind, self.flags, self.display, 0]);
        out.extend_from_slice(&self.seq.to_be_bytes());
        out.extend_from_slice(&self.ts_ms.to_be_bytes());
        out.extend_from_slice(&self.width.to_be_bytes());
        out.extend_from_slice(&self.height.to_be_bytes());
        out
    }
}

const FIRST_FRAME: Duration = Duration::from_secs(6);
const STALLED: Duration = Duration::from_secs(5);
const TELL_AFTER: u32 = 3;
const MAX_AHEAD_PICTURES: u32 = 2;
const MAX_AHEAD_FRAMES: u32 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    pub display: u32,
    pub quality: Quality,
    pub h264: bool,
    pub paused: bool,
}

impl Default for Wanted {
    fn default() -> Self {
        Self {
            display: 0,
            quality: Quality::default(),
            h264: false,
            paused: true,
        }
    }
}

pub type FindEncoder = Arc<dyn Fn() -> BoxFuture<'static, Option<PathBuf>> + Send + Sync>;

struct Flow {
    started: Instant,
    sent: AtomicU32,
    seen: AtomicU32,
    turn: Mutex<()>,
}

impl Flow {
    fn ahead(&self) -> u32 {
        self.sent
            .load(Ordering::Relaxed)
            .wrapping_sub(self.seen.load(Ordering::Relaxed))
    }

    fn ts(&self) -> u32 {
        self.started.elapsed().as_millis() as u32
    }
}

struct Shot {
    kind: u8,
    flags: u8,
    display: u8,
    size: (u32, u32),
    ts: u32,
    body: Vec<u8>,
}

fn send(outbox: &Outbox, flow: &Flow, over: &AtomicBool, shot: Shot) -> Result<bool> {
    let _turn = flow.turn.lock().unwrap_or_else(|e| e.into_inner());
    if over.load(Ordering::Relaxed) {
        return Ok(true);
    }
    let seq = flow.sent.load(Ordering::Relaxed).wrapping_add(1);
    let head = Head {
        kind: shot.kind,
        flags: shot.flags,
        display: shot.display,
        seq,
        ts_ms: shot.ts,
        width: shot.size.0 as u16,
        height: shot.size.1 as u16,
    };
    let taken = outbox.media_now(VIDEO, head.write(), shot.body)?;
    if taken {
        flow.sent.store(seq, Ordering::Relaxed);
    }
    Ok(taken)
}

pub struct Video {
    wanted: watch::Sender<(Wanted, u32)>,
    refresh: Arc<AtomicBool>,
    flow: Arc<Flow>,
    task: tokio::task::JoinHandle<()>,
}

impl Video {
    pub fn start(outbox: Outbox, find: FindEncoder) -> Self {
        let (wanted, rx) = watch::channel((Wanted::default(), 0));
        let refresh = Arc::new(AtomicBool::new(false));
        let flow = Arc::new(Flow {
            started: Instant::now(),
            sent: AtomicU32::new(0),
            seen: AtomicU32::new(0),
            turn: Mutex::new(()),
        });
        let stage = Stage {
            outbox,
            find,
            flow: flow.clone(),
            refresh: refresh.clone(),
        };
        Self {
            wanted,
            refresh,
            flow,
            task: tokio::spawn(stage.run(rx)),
        }
    }

    pub fn want(&self, wanted: Wanted) {
        self.wanted.send_if_modified(|(now, _)| {
            let changed = *now != wanted;
            *now = wanted;
            changed
        });
    }

    pub fn wanted(&self) -> Wanted {
        self.wanted.borrow().0
    }

    pub fn starter(&self) -> impl Fn() + Send + 'static {
        let wanted = self.wanted.clone();
        move || wanted.send_modify(|(_, turn)| *turn = turn.wrapping_add(1))
    }

    pub fn display(&self) -> u32 {
        self.wanted().display
    }

    pub fn seen(&self, seq: u32) {
        let sent = self.flow.sent.load(Ordering::Relaxed);
        if sent.wrapping_sub(seq) < u32::MAX / 2 {
            self.flow.seen.store(seq, Ordering::Relaxed);
        }
    }

    pub fn refresh(&self) {
        self.refresh.store(true, Ordering::Relaxed);
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Stage {
    outbox: Outbox,
    find: FindEncoder,
    flow: Arc<Flow>,
    refresh: Arc<AtomicBool>,
}

struct Pictures {
    stop: Arc<AtomicBool>,
    hold: Arc<AtomicBool>,
}

impl Drop for Pictures {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

enum Ended {
    Never,
    AfterWorking,
}

async fn guarded() -> bool {
    tokio::task::spawn_blocking(screen::protected_desktop)
        .await
        .unwrap_or(false)
}

const LAST_WORDS: usize = 2_000;

// WHY: a program blocks once nobody reads what it writes to the error pipe.
fn last_words<R>(errors: Option<R>) -> tokio::task::JoinHandle<String>
where
    R: tokio::io::AsyncRead + Send + Unpin + 'static,
{
    use tokio::io::AsyncReadExt;
    tokio::spawn(async move {
        let mut tail = Vec::new();
        if let Some(mut errors) = errors {
            let mut piece = [0u8; 1024];
            while let Ok(read @ 1..) = errors.read(&mut piece).await {
                tail.extend_from_slice(&piece[..read]);
                tail.drain(..tail.len().saturating_sub(LAST_WORDS));
            }
        }
        let text = String::from_utf8_lossy(&tail);
        let last = text.trim().lines().last();
        last.unwrap_or("no message").to_string()
    })
}

impl Stage {
    async fn run(self, mut wanted: watch::Receiver<(Wanted, u32)>) {
        loop {
            let (want, _) = *wanted.borrow_and_update();
            if want.paused {
                if wanted.changed().await.is_err() {
                    return;
                }
                continue;
            }
            let shown = tokio::select! {
                shown = self.show(want) => shown,
                changed = wanted.changed() => match changed {
                    Ok(()) => continue,
                    Err(_) => return,
                },
            };
            match shown {
                Err(LinkError::Closed) => return,
                Err(e) => {
                    let _ = self.outbox.json_now(&ToViewer::Notice {
                        code: e.code().into(),
                        detail: e.text().into(),
                    });
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(2)) => {}
                        changed = wanted.changed() => if changed.is_err() { return },
                    }
                }
                Ok(()) => {}
            }
        }
    }

    async fn show(&self, want: Wanted) -> Result<()> {
        let displays = tokio::task::spawn_blocking(screen::displays)
            .await
            .map_err(|e| LinkError::Io(e.to_string()))??;
        let display = displays
            .iter()
            .find(|d| d.index == want.display)
            .or_else(|| displays.first())
            .cloned()
            .ok_or_else(|| LinkError::NotFound("no display".into()))?;
        let preset = ffmpeg::preset(want.quality);
        let pictures = self.pictures(&display, preset);
        self.tell(&display, preset, None).await?;
        if want.h264 {
            self.stream(&display, preset, &pictures).await?;
        }
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            if self.outbox.is_closed() {
                return Err(LinkError::Closed);
            }
            if pictures.stop.load(Ordering::Relaxed) {
                return Err(LinkError::Io("the screen could not be captured".into()));
            }
        }
    }

    async fn tell(&self, display: &Display, preset: Preset, encoder: Option<&str>) -> Result<()> {
        let (width, height) = display.fit(preset.max_side);
        self.outbox
            .json(&ToViewer::Video {
                display: display.index,
                width,
                height,
                h264: encoder.is_some(),
                encoder: encoder.unwrap_or("jpeg").into(),
            })
            .await
    }

    async fn stream(&self, display: &Display, preset: Preset, pictures: &Pictures) -> Result<()> {
        let Some(program) = (self.find)().await else {
            return Ok(());
        };
        let Some(encoder) = ffmpeg::encoder_for(&program).await else {
            return Ok(());
        };
        let on = display.clone();
        let sources = tokio::task::spawn_blocking(move || ffmpeg::sources(&on))
            .await
            .unwrap_or_default();
        for source in sources {
            let mut quick_failures = 0;
            while quick_failures < 3 {
                while guarded().await {
                    tokio::time::sleep(Duration::from_millis(700)).await;
                }
                let since = Instant::now();
                let ended = self
                    .encode(&program, source, encoder, display, preset, pictures)
                    .await?;
                let quick = since.elapsed() < Duration::from_secs(5);
                pictures.hold.store(false, Ordering::Relaxed);
                self.tell(display, preset, None).await?;
                match ended {
                    _ if guarded().await => {}
                    Ended::Never => break,
                    Ended::AfterWorking if quick => quick_failures += 1,
                    Ended::AfterWorking => quick_failures = 0,
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
        }
        Ok(())
    }

    async fn encode(
        &self,
        program: &std::path::Path,
        source: Source,
        encoder: &'static str,
        display: &Display,
        preset: Preset,
        pictures: &Pictures,
    ) -> Result<Ended> {
        let mut child = omniget_core::core::process::command(program)
            .args(ffmpeg::capture_args(source, encoder, display, preset))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let errors = last_words(child.stderr.take());
        let mut reader = flv::Reader::new(
            child
                .stdout
                .take()
                .ok_or_else(|| LinkError::Io("the encoder has no output".into()))?,
        );
        let size = display.fit(preset.max_side);
        let mut config = None;
        let mut live = false;
        let mut skipping = false;
        loop {
            let wait = if live { STALLED } else { FIRST_FRAME };
            let unit = match tokio::time::timeout(wait, reader.next()).await {
                Ok(Ok(unit)) => unit,
                Ok(Err(_)) | Err(_) => break,
            };
            match unit {
                flv::Unit::Config(data) => config = Some(sps::config(&data)),
                flv::Unit::Frame { key, data, .. } => {
                    if !live {
                        let Some(description) = config.take().filter(|_| key) else {
                            continue;
                        };
                        live = true;
                        pictures.hold.store(true, Ordering::Relaxed);
                        self.tell(display, preset, Some(encoder)).await?;
                        self.flow
                            .seen
                            .store(self.flow.sent.load(Ordering::Relaxed), Ordering::Relaxed);
                        while !self.shot(CONFIG, 0, display, size, description.clone())? {
                            tokio::time::sleep(Duration::from_millis(5)).await;
                        }
                    }
                    if key {
                        skipping = false;
                    }
                    if skipping || self.flow.ahead() > MAX_AHEAD_FRAMES {
                        skipping = true;
                        continue;
                    }
                    let flags = if key { KEY } else { 0 };
                    let data = if key { sps::frame(data) } else { data };
                    if !self.shot(CHUNK, flags, display, size, data)? {
                        skipping = true;
                    }
                }
            }
        }
        let _ = child.start_kill();
        if let Ok(Ok(last)) = tokio::time::timeout(Duration::from_millis(500), errors).await {
            tracing::info!("[link] {source:?} with {encoder} stopped: {last}");
        }
        Ok(if live {
            Ended::AfterWorking
        } else {
            Ended::Never
        })
    }

    fn shot(
        &self,
        kind: u8,
        flags: u8,
        display: &Display,
        size: (u32, u32),
        body: Vec<u8>,
    ) -> Result<bool> {
        send(
            &self.outbox,
            &self.flow,
            &AtomicBool::new(false),
            Shot {
                kind,
                flags,
                display: display.index as u8,
                size,
                ts: self.flow.ts(),
                body,
            },
        )
    }

    fn pictures(&self, display: &Display, preset: Preset) -> Pictures {
        let stop = Arc::new(AtomicBool::new(false));
        let hold = Arc::new(AtomicBool::new(false));
        let shared = Pictures {
            stop: stop.clone(),
            hold: hold.clone(),
        };
        let (outbox, flow, refresh) =
            (self.outbox.clone(), self.flow.clone(), self.refresh.clone());
        let display = display.clone();
        let started = std::thread::Builder::new()
            .name("link-pictures".into())
            .spawn(move || {
                let size = display.fit(preset.max_side);
                let mut grabber = None;
                let mut pixels = Pixels::default();
                let mut bands = bands::Bands::default();
                let mut failures = 0u32;
                let pause = Duration::from_millis(33);
                while !stop.load(Ordering::Relaxed) {
                    let turn = Instant::now();
                    if hold.load(Ordering::Relaxed) || flow.ahead() >= MAX_AHEAD_PICTURES {
                        if hold.load(Ordering::Relaxed) {
                            bands.forget();
                            grabber = None;
                        }
                        std::thread::sleep(Duration::from_millis(8));
                        continue;
                    }
                    if refresh.swap(false, Ordering::Relaxed) {
                        bands.forget();
                    }
                    let grabbed = match grabber.as_mut() {
                        Some(ready) => Grabber::grab(ready, &mut pixels),
                        None => Grabber::new(&display, size).and_then(|mut fresh| {
                            let out = fresh.grab(&mut pixels);
                            grabber = Some(fresh);
                            out
                        }),
                    };
                    let sent = match grabbed {
                        Err(e) => {
                            grabber = None;
                            failures += 1;
                            if failures == TELL_AFTER {
                                tracing::info!("[link] capture failed: {e}");
                                let e = LinkError::from(e);
                                let _ = outbox.json_now(&ToViewer::Notice {
                                    code: e.code().into(),
                                    detail: e.text().into(),
                                });
                            }
                            std::thread::sleep(Duration::from_millis(300));
                            continue;
                        }
                        Ok(()) => match bands.encode(&pixels, preset.jpeg) {
                            Ok(None) => Ok(true),
                            Err(e) => Err(e),
                            Ok(Some(body)) => send(
                                &outbox,
                                &flow,
                                &stop,
                                Shot {
                                    kind: BANDS,
                                    flags: 0,
                                    display: display.index as u8,
                                    size: (pixels.width, pixels.height),
                                    ts: flow.ts(),
                                    body,
                                },
                            ),
                        },
                    };
                    failures = 0;
                    match sent {
                        Ok(true) => {}
                        Ok(false) => bands.forget(),
                        Err(_) => break,
                    }
                    if let Some(rest) = pause.checked_sub(turn.elapsed()) {
                        std::thread::sleep(rest);
                    }
                }
                stop.store(true, Ordering::Relaxed);
            });
        if started.is_err() {
            shared.stop.store(true, Ordering::Relaxed);
        }
        shared
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_picture_of_the_screen_shown_before_is_not_sent() {
        let (outbox, _mail) = crate::outbox::outbox();
        let flow = Flow {
            started: Instant::now(),
            sent: AtomicU32::new(7),
            seen: AtomicU32::new(7),
            turn: Mutex::new(()),
        };
        let shot = || Shot {
            kind: BANDS,
            flags: 0,
            display: 0,
            size: (640, 480),
            ts: 0,
            body: vec![1, 2, 3],
        };
        let over = AtomicBool::new(true);
        assert!(send(&outbox, &flow, &over, shot()).unwrap());
        assert_eq!(flow.sent.load(Ordering::Relaxed), 7);
        over.store(false, Ordering::Relaxed);
        assert!(send(&outbox, &flow, &over, shot()).unwrap());
        assert_eq!(flow.sent.load(Ordering::Relaxed), 8);
    }

    #[tokio::test]
    async fn a_talkative_encoder_is_read_to_the_end() {
        let (mut encoder, errors) = tokio::io::duplex(64);
        let last = last_words(Some(errors));
        tokio::spawn(async move {
            use tokio::io::AsyncWriteExt;
            for line in 0..2_000 {
                let line = format!("frame {line} came late\n");
                encoder.write_all(line.as_bytes()).await.unwrap();
            }
        });
        assert_eq!(last.await.unwrap(), "frame 1999 came late");
        let silent = last_words(None::<tokio::io::DuplexStream>);
        assert_eq!(silent.await.unwrap(), "no message");
    }

    #[test]
    fn a_frame_head_survives_the_trip() {
        let head = Head {
            kind: CHUNK,
            flags: KEY,
            display: 2,
            seq: 0x0102_0304,
            ts_ms: 99,
            width: 3840,
            height: 2160,
        };
        let mut frame = head.write();
        assert_eq!(frame.len(), HEAD);
        frame.extend_from_slice(b"body");
        assert_eq!(Head::read(&frame), Some((head, &b"body"[..])));
        assert!(Head::read(&frame[..10]).is_none());
    }
}
