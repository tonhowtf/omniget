use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use omniget_core::core::desktop::input::{Button, Injector};
use omniget_core::core::desktop::keys;
use omniget_core::core::desktop::screen::{self, Display};
use omniget_core::core::desktop::DesktopError;

use crate::error::{LinkError, Result};

const MAX_WAITING: usize = 4096;
const MAX_MOVES_WAITING: usize = 512;
const DISPLAYS_FRESH: Duration = Duration::from_secs(2);
const PIECE: usize = 64;
const BETWEEN_PIECES: Duration = Duration::from_millis(5);
const REST: Duration = Duration::from_secs(60);
const AGAIN: Duration = Duration::from_millis(500);
const LAST_TRIES: u32 = 5;

type Done = std::result::Result<(), DesktopError>;

#[derive(Debug, Clone)]
pub enum Act {
    Move {
        display: u32,
        x: f64,
        y: f64,
    },
    Button {
        display: u32,
        x: f64,
        y: f64,
        button: u8,
        down: bool,
    },
    Wheel {
        dx: f64,
        dy: f64,
    },
    Key {
        code: String,
        down: bool,
    },
    Text(String),
    Combo(String),
    Release,
    LookAgain,
}

struct Shared {
    waiting: AtomicUsize,
    over: AtomicBool,
    allowed: Box<dyn Fn() -> bool + Send + Sync>,
}

impl Shared {
    fn stopped(&self) -> bool {
        self.over.load(Ordering::Relaxed) || !(self.allowed)()
    }
}

pub struct Hands {
    acts: mpsc::SyncSender<Act>,
    shared: Arc<Shared>,
}

impl Drop for Hands {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::Relaxed);
    }
}

impl Hands {
    pub fn start(
        allowed: impl Fn() -> bool + Send + Sync + 'static,
        report: impl Fn(LinkError) + Send + 'static,
    ) -> Result<Self> {
        Self::with(Body::default, allowed, report)
    }

    fn with<B: Limbs>(
        body: impl FnOnce() -> B + Send + 'static,
        allowed: impl Fn() -> bool + Send + Sync + 'static,
        report: impl Fn(LinkError) + Send + 'static,
    ) -> Result<Self> {
        let (acts, inbox) = mpsc::sync_channel(MAX_WAITING);
        let shared = Arc::new(Shared {
            waiting: AtomicUsize::new(0),
            over: AtomicBool::new(false),
            allowed: Box::new(allowed),
        });
        let known = shared.clone();
        std::thread::Builder::new()
            .name("link-input".into())
            .spawn(move || work(body(), &inbox, &known, &report))?;
        Ok(Self { acts, shared })
    }

    pub fn act(&self, act: Act) {
        let waiting = &self.shared.waiting;
        let can_skip = matches!(act, Act::Move { .. } | Act::Wheel { .. });
        if can_skip && waiting.load(Ordering::Relaxed) >= MAX_MOVES_WAITING {
            return;
        }
        waiting.fetch_add(1, Ordering::Relaxed);
        if self.acts.try_send(act).is_err() {
            waiting.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

trait Limbs {
    fn perform(&mut self, act: Act, shared: &Shared) -> Done;
    fn owes(&self) -> bool;
    fn let_go(&mut self) -> bool;
}

fn work<B: Limbs>(
    mut body: B,
    inbox: &mpsc::Receiver<Act>,
    shared: &Shared,
    report: &dyn Fn(LinkError),
) {
    let mut told: Option<&'static str> = None;
    let mut tried = Instant::now();
    loop {
        let owes = body.owes();
        let act = match inbox.recv_timeout(if owes { AGAIN } else { REST }) {
            Ok(act) => Some(act),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        // WHY: Windows refuses a key release while a password or administrator prompt is open.
        if owes && tried.elapsed() >= AGAIN {
            tried = Instant::now();
            let _ = body.perform(Act::Release, shared);
        }
        let Some(act) = act else { continue };
        shared.waiting.fetch_sub(1, Ordering::Relaxed);
        if shared.over.load(Ordering::Relaxed) {
            break;
        }
        if shared.stopped() && !matches!(act, Act::Release | Act::LookAgain) {
            continue;
        }
        match body.perform(act, shared) {
            Ok(()) => told = None,
            Err(e) => {
                let e = LinkError::from(e);
                if told != Some(e.code()) {
                    told = Some(e.code());
                    report(e);
                }
            }
        }
    }
    let mut left = LAST_TRIES;
    while !body.let_go() && left > 0 {
        std::thread::sleep(AGAIN);
        if !screen::protected_desktop() {
            left -= 1;
        }
    }
}

struct Body {
    injector: Option<Injector>,
    displays: Vec<Display>,
    looked: Instant,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            injector: None,
            displays: Vec::new(),
            looked: Instant::now(),
        }
    }
}

impl Body {
    fn hands(&mut self) -> std::result::Result<&mut Injector, DesktopError> {
        match &mut self.injector {
            Some(ready) => Ok(ready),
            missing => Ok(missing.insert(Injector::new()?)),
        }
    }

    fn go(&mut self, display: u32, x: f64, y: f64) -> Done {
        if self.displays.is_empty() || self.looked.elapsed() > DISPLAYS_FRESH {
            self.displays = screen::displays()?;
            self.looked = Instant::now();
        }
        let on = self.displays.iter().find(|d| d.index == display);
        let Some(target) = on.or_else(|| self.displays.first()) else {
            return Ok(());
        };
        let (x, y) = target.point(x, y);
        self.hands()?.move_to(x, y)
    }
}

impl Limbs for Body {
    fn perform(&mut self, act: Act, shared: &Shared) -> Done {
        match act {
            Act::Move { display, x, y } => self.go(display, x, y),
            Act::Button {
                display,
                x,
                y,
                button,
                down,
            } => {
                let there = self.go(display, x, y);
                let Some(button) = Button::from_dom(button) else {
                    return there;
                };
                if down {
                    there?;
                }
                self.hands()?.button(button, down)
            }
            Act::Wheel { dx, dy } => self
                .hands()?
                .wheel(dx.clamp(-4000.0, 4000.0), dy.clamp(-4000.0, 4000.0)),
            Act::Key { code, down } => match keys::by_code(&code) {
                Some(key) => self.hands()?.key(key, down),
                None => Ok(()),
            },
            Act::Text(text) => {
                for (at, piece) in pieces(&text).enumerate() {
                    if at > 0 {
                        std::thread::sleep(BETWEEN_PIECES);
                    }
                    if shared.stopped() {
                        break;
                    }
                    self.hands()?.text(piece)?;
                }
                Ok(())
            }
            Act::Combo(name) => {
                let (modifiers, key) = combo(&name).ok_or_else(|| {
                    DesktopError::InvalidInput(format!("{name:?} is not a known shortcut"))
                })?;
                let held: Vec<_> = modifiers.iter().filter_map(|n| keys::by_code(n)).collect();
                self.hands()?.press(&held, key)
            }
            Act::Release => {
                self.let_go();
                Ok(())
            }
            Act::LookAgain => {
                self.displays.clear();
                Ok(())
            }
        }
    }

    fn owes(&self) -> bool {
        self.injector.as_ref().is_some_and(Injector::owes)
    }

    fn let_go(&mut self) -> bool {
        self.injector.as_mut().is_none_or(Injector::release_all)
    }
}

fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let end = rest
            .char_indices()
            .nth(PIECE)
            .map_or(rest.len(), |(at, _)| at);
        let (piece, after) = rest.split_at(end);
        rest = after;
        (!piece.is_empty()).then_some(piece)
    })
}

type Shortcut = (&'static [&'static str], &'static str);

fn combo(name: &str) -> Option<Shortcut> {
    const MAC: bool = cfg!(target_os = "macos");
    Some(match (name, MAC) {
        ("taskManager", false) => (&["ControlLeft", "ShiftLeft"], "Escape"),
        ("taskManager", true) => (&["MetaLeft", "AltLeft"], "Escape"),
        ("start", false) => (&[], "MetaLeft"),
        ("start", true) => (&["MetaLeft"], "Space"),
        ("switchApp", false) => (&["AltLeft"], "Tab"),
        ("switchApp", true) => (&["MetaLeft"], "Tab"),
        ("showDesktop", false) => (&["MetaLeft"], "d"),
        ("showDesktop", true) => (&[], "F11"),
        ("closeWindow", false) => (&["AltLeft"], "F4"),
        ("closeWindow", true) => (&["MetaLeft"], "w"),
        ("printScreen", false) => (&[], "PrintScreen"),
        ("printScreen", true) => (&["MetaLeft", "ShiftLeft"], "5"),
        ("run", false) => (&["MetaLeft"], "r"),
        ("files", false) => (&["MetaLeft"], "e"),
        ("copy", false) => (&["ControlLeft"], "c"),
        ("copy", true) => (&["MetaLeft"], "c"),
        ("paste", false) => (&["ControlLeft"], "v"),
        ("paste", true) => (&["MetaLeft"], "v"),
        _ => return None,
    })
}

pub fn can_block() -> bool {
    #[cfg(target_os = "windows")]
    {
        omniget_core::core::process::elevated()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[derive(Default)]
    struct Log {
        typed: String,
        done: Vec<&'static str>,
        refuses: bool,
        stuck: bool,
    }

    struct Puppet(Arc<Mutex<Log>>);

    impl Limbs for Puppet {
        fn perform(&mut self, act: Act, shared: &Shared) -> Done {
            match act {
                Act::Text(text) => {
                    for piece in pieces(&text) {
                        if shared.stopped() {
                            break;
                        }
                        self.0.lock().unwrap().typed.push_str(piece);
                        std::thread::sleep(Duration::from_millis(5));
                    }
                }
                Act::Key { down, .. } => {
                    let mut log = self.0.lock().unwrap();
                    log.done.push(if down { "down" } else { "up" });
                    log.stuck = log.refuses && !down;
                }
                Act::Release => {
                    self.let_go();
                    self.0.lock().unwrap().done.push("release");
                }
                _ => self.0.lock().unwrap().done.push("other"),
            }
            Ok(())
        }

        fn owes(&self) -> bool {
            self.0.lock().unwrap().stuck
        }

        fn let_go(&mut self) -> bool {
            let mut log = self.0.lock().unwrap();
            log.stuck &= log.refuses;
            !log.stuck
        }
    }

    fn puppet() -> (Hands, Arc<Mutex<Log>>, Arc<AtomicBool>) {
        let log = Arc::new(Mutex::new(Log::default()));
        let right = Arc::new(AtomicBool::new(true));
        let (body, allowed) = (Puppet(log.clone()), right.clone());
        let allowed = move || allowed.load(Ordering::Relaxed);
        (
            Hands::with(move || body, allowed, |_| {}).unwrap(),
            log,
            right,
        )
    }

    fn until(what: &str, ready: impl Fn() -> bool) {
        let started = Instant::now();
        while !ready() {
            assert!(started.elapsed() < Duration::from_secs(10), "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn key(down: bool) -> Act {
        Act::Key {
            code: "ShiftLeft".into(),
            down,
        }
    }

    #[test]
    fn typing_stops_the_moment_the_owner_takes_the_right_away() {
        let (hands, log, right) = puppet();
        hands.act(Act::Text("a".repeat(PIECE * 2_000)));
        hands.act(key(true));
        until("typing starts", || !log.lock().unwrap().typed.is_empty());
        right.store(false, Ordering::Relaxed);
        hands.act(Act::Release);
        until("everything is let go", || {
            log.lock().unwrap().done.contains(&"release")
        });
        right.store(true, Ordering::Relaxed);
        hands.act(key(false));
        until("allowed again", || log.lock().unwrap().done.contains(&"up"));
        let log = log.lock().unwrap();
        assert!(log.typed.len() < PIECE * 1_000, "{}", log.typed.len());
        assert_eq!(log.done.first(), Some(&"release"), "{:?}", log.done);
    }

    #[test]
    fn a_refused_release_is_tried_again_even_after_the_session() {
        let (hands, log, _right) = puppet();
        log.lock().unwrap().refuses = true;
        hands.act(key(true));
        hands.act(key(false));
        until("the key is stuck", || log.lock().unwrap().stuck);
        drop(hands);
        std::thread::sleep(Duration::from_millis(100));
        log.lock().unwrap().refuses = false;
        until("the key is let go", || !log.lock().unwrap().stuck);
    }

    #[test]
    fn long_text_is_typed_in_pieces_and_nothing_is_lost() {
        let text = "Ação 你好 🙂 ".repeat(40);
        let parts: Vec<_> = pieces(&text).collect();
        assert!(parts.len() > 5);
        assert!(parts.iter().all(|p| p.chars().count() <= PIECE));
        assert_eq!(parts.concat(), text);
        assert_eq!(pieces("").count(), 0);
    }

    #[test]
    fn every_shortcut_uses_known_keys() {
        for name in [
            "taskManager",
            "start",
            "switchApp",
            "showDesktop",
            "closeWindow",
            "printScreen",
            "copy",
            "paste",
        ] {
            let (modifiers, key) = combo(name).unwrap();
            assert!(keys::by_name(key).is_some(), "{name}: {key}");
            for code in modifiers {
                assert!(keys::by_code(code).is_some(), "{name}: {code}");
            }
        }
        assert!(combo("format disk").is_none());
    }
}
