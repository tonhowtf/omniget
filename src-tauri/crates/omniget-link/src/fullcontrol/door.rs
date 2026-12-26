use std::borrow::Cow;
use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use futures::stream::{FuturesUnordered, StreamExt};

use super::{Door, Reach, CTRL_ALT_DEL};
use crate::admission::Admitted;
use crate::error::{LinkError, Result};
use crate::outbox::{outbox, Outbox};
use crate::proto::{Gate, Open, ToHost, ToViewer, JSON, VIDEO};
use crate::says;
use crate::service::Service;
use crate::video::{Head, CHUNK, CONFIG, KEY, SEQ};
use crate::viewer::{Viewed, Window};
use crate::wire::{Conn, FrameReader};

const HEAD_START: Duration = Duration::from_millis(1500);
const KNOCK: Duration = Duration::from_millis(2500);
const LET_IN: Duration = Duration::from_secs(20);
const PING: Duration = Duration::from_secs(5);
const SILENT: Duration = Duration::from_secs(20);
const RETRY: [u64; 4] = [1, 3, 8, 20];
const LOOK_AGAIN: Duration = Duration::from_secs(3);
const OPEN_AGAIN: Duration = Duration::from_secs(45);
const STRETCHES: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    App,
    Door,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Took {
    Shown,
    Skipped(Option<u32>),
}

struct Stretch {
    side: Side,
    first: u32,
    last: u32,
    shift: u32,
}

struct Splice {
    front: Side,
    shown: u32,
    own: [u32; 2],
    seen: [u32; 2],
    stretches: VecDeque<Stretch>,
    broken: bool,
}

impl Splice {
    fn new(front: Side) -> Self {
        Self {
            front,
            shown: 0,
            own: [0; 2],
            seen: [0; 2],
            stretches: VecDeque::new(),
            broken: false,
        }
    }

    // WHY: the page draws only growing numbers, and each side counts its own pictures.
    fn take(&mut self, side: Side, frame: &mut [u8]) -> Took {
        let Some((head, _)) = Head::read(frame) else {
            return Took::Skipped(None);
        };
        let at = side as usize;
        if head.seq <= self.own[at] {
            self.stretches.retain(|s| s.side != side);
            self.seen[at] = 0;
        }
        self.own[at] = head.seq;
        let whole = head.kind != CHUNK || !self.broken || head.flags & KEY != 0;
        if head.kind != CONFIG && (side != self.front || !whole) {
            self.broken |= head.kind == CHUNK;
            return Took::Skipped(self.saw(side, head.seq));
        }
        if head.kind == CHUNK {
            self.broken = false;
        }
        self.shown += 1;
        let shift = self.shown.wrapping_sub(head.seq);
        frame[SEQ].copy_from_slice(&self.shown.to_be_bytes());
        match self.stretches.back_mut() {
            Some(last) if last.side == side && last.shift == shift => last.last = self.shown,
            _ => {
                if self.stretches.len() == STRETCHES {
                    self.stretches.pop_front();
                }
                self.stretches.push_back(Stretch {
                    side,
                    first: self.shown,
                    last: self.shown,
                    shift,
                });
            }
        }
        Took::Shown
    }

    fn saw(&mut self, side: Side, own: u32) -> Option<u32> {
        let seen = &mut self.seen[side as usize];
        (own > *seen).then(|| {
            *seen = own;
            own
        })
    }

    fn acknowledged(&mut self, shown: u32) -> Option<(Side, u32)> {
        let on = self
            .stretches
            .iter()
            .find(|s| (s.first..=s.last).contains(&shown))?;
        let (side, own) = (on.side, shown.wrapping_sub(on.shift));
        self.saw(side, own).map(|own| (side, own))
    }
}

struct State {
    main: Side,
    splice: Splice,
    outbox: Option<Outbox>,
    reach: Reach,
    looks: Option<ToHost>,
}

pub(crate) struct Beside(Mutex<State>);

impl Beside {
    pub(crate) fn new(main: Side) -> Self {
        Self(Mutex::new(State {
            main,
            splice: Splice::new(main),
            outbox: None,
            reach: Reach::default(),
            looks: None,
        }))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn main(&self) -> Side {
        self.state().main
    }

    pub(crate) fn reach(&self) -> Reach {
        self.state().reach
    }

    pub(crate) fn note(&self, reach: Reach) {
        self.state().reach = reach;
    }

    pub(crate) fn take(&self, side: Side, frame: &mut [u8]) -> Took {
        self.state().splice.take(side, frame)
    }

    pub(crate) fn hides(&self, message: &ToViewer) -> bool {
        let state = self.state();
        match message {
            ToViewer::Cursor { .. } => state.reach.screen,
            ToViewer::Notice { detail, .. } => {
                state.reach.screen || state.outbox.is_some() && detail == says::WINDOWS_GUARDED
            }
            _ => false,
        }
    }

    pub(crate) fn sort<'a>(&self, message: &'a ToHost) -> Result<Option<Cow<'a, ToHost>>> {
        let mut state = self.state();
        let mine = Some(Cow::Borrowed(message));
        if let ToHost::Ack { seq } = message {
            let Some((side, seq)) = state.splice.acknowledged(*seq) else {
                return Ok(None);
            };
            let ack = ToHost::Ack { seq };
            if side == state.main {
                return Ok(Some(Cow::Owned(ack)));
            }
            state.tell_door(&ack);
            return Ok(None);
        }
        if matches!(message, ToHost::Video { .. }) {
            state.looks = Some(message.clone());
        }
        if state.main == Side::Door {
            return Ok(mine);
        }
        match message {
            ToHost::OpenApp => Ok(None),
            ToHost::Combo { name } if name == CTRL_ALT_DEL => {
                if !state.tell_door(message) {
                    return Err(LinkError::Unsupported(says::NEEDS_FULL_CONTROL.into()));
                }
                Ok(None)
            }
            ToHost::BlockInput { on } => {
                let taken = state.tell_door(message);
                Ok(mine.filter(|_| !taken || !on))
            }
            ToHost::Video { .. } | ToHost::Release => {
                state.tell_door(message);
                Ok(mine)
            }
            ToHost::Refresh if state.reach.screen => {
                state.tell_door(message);
                Ok(None)
            }
            ToHost::Move { .. }
            | ToHost::Button { .. }
            | ToHost::Wheel { .. }
            | ToHost::Key { .. }
            | ToHost::Text { .. }
            | ToHost::Combo { .. } => {
                let taken = state.reach.takes_input() && state.tell_door(message);
                Ok(mine.filter(|_| !taken))
            }
            _ => Ok(mine),
        }
    }

    fn opened(&self, outbox: Outbox) {
        let mut state = self.state();
        if let Some(looks) = &state.looks {
            let _ = outbox.json_now(looks);
        }
        state.outbox = Some(outbox);
    }

    fn turned(&self, reach: Reach) -> Turned {
        let mut state = self.state();
        let before = std::mem::replace(&mut state.reach, reach);
        let front = if reach.screen { Side::Door } else { Side::App };
        let back = state.splice.front == Side::Door && front == Side::App;
        state.splice.front = front;
        Turned {
            app_lets_go: !before.takes_input() && reach.takes_input(),
            app_shows_all: back,
        }
    }

    fn closed(&self) -> Turned {
        self.state().outbox = None;
        self.turned(Reach::default())
    }
}

impl State {
    fn tell_door(&self, message: &ToHost) -> bool {
        self.outbox
            .as_ref()
            .is_some_and(|outbox| outbox.json_now(message).is_ok())
    }
}

struct Turned {
    app_lets_go: bool,
    app_shows_all: bool,
}

pub(crate) enum Arrival {
    App(Conn),
    Door(Conn, Admitted),
}

async fn knock(service: &Service, addr: SocketAddr, door: &Door) -> Result<(Conn, Admitted)> {
    let me = service.card();
    let mut conn = Conn::dial(&service.tls, &me, addr, Some(&door.pin), None, KNOCK).await?;
    conn.writer.json(&Open::FullControl).await?;
    match conn.reader.json_within(LET_IN).await? {
        Gate::Ready {
            session,
            grant,
            info,
        } => {
            conn.welcome();
            Ok((
                conn,
                Admitted {
                    session,
                    grant,
                    info,
                },
            ))
        }
        Gate::Denied { reason } => Err(LinkError::Refused(reason)),
        _ => Err(LinkError::Protocol(says::UNEXPECTED.into())),
    }
}

async fn go_through(service: &Service, pin: &str, door: &Door) -> Result<(Conn, Admitted)> {
    let mut ips: Vec<_> = service.addresses(pin).iter().map(SocketAddr::ip).collect();
    ips.sort_unstable();
    ips.dedup();
    let mut tries: FuturesUnordered<_> = ips
        .into_iter()
        .map(|ip| knock(service, SocketAddr::new(ip, door.port), door))
        .collect();
    let mut last = LinkError::Unreachable(says::NOT_FOUND.into());
    while let Some(tried) = tries.next().await {
        match tried {
            Ok(entered) => return Ok(entered),
            Err(e) => last = e,
        }
    }
    Err(last)
}

pub(crate) async fn arrive(service: &Arc<Service>, pin: &str) -> Result<Arrival> {
    if let Some(conn) = service.take_found(pin) {
        return Ok(Arrival::App(conn));
    }
    let mut app = Box::pin(service.dial(pin));
    let Some(door) = service.book.get(pin).and_then(|c| c.door) else {
        return app.await.map(Arrival::App);
    };
    let through = |entered: Result<(Conn, Admitted)>| entered.map(|(c, a)| Arrival::Door(c, a));
    match tokio::time::timeout(HEAD_START, &mut app).await {
        Ok(Ok(conn)) => return Ok(Arrival::App(conn)),
        Ok(Err(e @ (LinkError::WrongDevice | LinkError::Version))) => return Err(e),
        Ok(Err(e)) => {
            let entered = go_through(service, pin, &door).await;
            return through(entered).map_err(|_| e);
        }
        Err(_) => {}
    }
    let mut side = Box::pin(go_through(service, pin, &door));
    tokio::select! {
        biased;
        came = &mut app => match came {
            Ok(conn) => Ok(Arrival::App(conn)),
            Err(e) => through(side.await).map_err(|_| e),
        },
        entered = &mut side => match entered {
            Ok((conn, admitted)) => Ok(Arrival::Door(conn, admitted)),
            Err(_) => app.await.map(Arrival::App),
        },
    }
}

pub(crate) async fn wait_for_app(service: Arc<Service>, viewed: Arc<Viewed>) {
    let mut ready = 0u32;
    let mut opened: Option<Instant> = None;
    loop {
        tokio::select! {
            () = viewed.over.cancelled() => return,
            () = tokio::time::sleep(LOOK_AGAIN) => {}
        }
        let reach = viewed.beside.reach();
        ready = if reach.signed_in && !reach.screen {
            ready + 1
        } else {
            0
        };
        if ready >= 2 && opened.is_none_or(|at| at.elapsed() > OPEN_AGAIN) {
            opened = Some(Instant::now());
            let _ = viewed.outbox.json_now(&ToHost::OpenApp);
        }
        let found = tokio::select! {
            () = viewed.over.cancelled() => return,
            found = service.dial(&viewed.pin) => found,
        };
        if let Ok(conn) = found {
            service.keep_found(&viewed.pin, conn);
            viewed.cut();
            return;
        }
    }
}

pub(crate) async fn stay_beside(
    service: Arc<Service>,
    viewed: Arc<Viewed>,
    window: Arc<dyn Window>,
    addr: SocketAddr,
    door: Door,
) {
    let mut failures = 0;
    while !viewed.over.is_cancelled() {
        let since = Instant::now();
        let visit = async {
            let (conn, _) = knock(&service, addr, &door).await?;
            visit(&viewed, &*window, conn).await
        };
        let ended = tokio::select! {
            () = viewed.over.cancelled() => return,
            ended = visit => ended,
        };
        if let Err(e) = ended {
            tracing::info!("[link] full control: {e}");
        }
        settle(&viewed, viewed.beside.closed());
        window.message(&ToViewer::Reach(Reach::default()));
        if since.elapsed() > SILENT {
            failures = 0;
        }
        let wait = RETRY[failures.min(RETRY.len() - 1)];
        failures += 1;
        tokio::select! {
            () = viewed.over.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(wait)) => {}
        }
    }
}

async fn visit(viewed: &Viewed, window: &dyn Window, conn: Conn) -> Result<()> {
    let (mut reader, mut writer) = (conn.reader, conn.writer);
    let (outbox, mail) = outbox();
    viewed.beside.opened(outbox.clone());
    tokio::select! {
        delivered = mail.deliver(&mut writer) => delivered,
        ended = listen(viewed, window, &mut reader, &outbox) => ended,
    }
}

async fn listen(
    viewed: &Viewed,
    window: &dyn Window,
    reader: &mut FrameReader,
    outbox: &Outbox,
) -> Result<()> {
    let mut tick = tokio::time::interval(PING);
    let (mut arrived, mut heard) = (0, Instant::now());
    loop {
        let frame = tokio::select! {
            _ = tick.tick() => {
                if reader.arrived() != arrived {
                    (arrived, heard) = (reader.arrived(), Instant::now());
                }
                if heard.elapsed() > SILENT {
                    return Err(LinkError::Timeout(says::SILENT.into()));
                }
                outbox.json_now(&ToHost::Ping { id: 0 })?;
                continue;
            }
            frame = reader.frame() => frame?,
        };
        match frame {
            (VIDEO, mut body) => match viewed.beside.take(Side::Door, &mut body) {
                Took::Shown => window.media(VIDEO, body),
                Took::Skipped(Some(seq)) => outbox.json_now(&ToHost::Ack { seq })?,
                Took::Skipped(None) => {}
            },
            (JSON, body) => match serde_json::from_slice(&body) {
                Ok(ToViewer::Reach(reach)) => {
                    settle(viewed, viewed.beside.turned(reach));
                    window.message(&ToViewer::Reach(reach));
                }
                Ok(cursor @ ToViewer::Cursor { .. }) if viewed.beside.reach().screen => {
                    window.message(&cursor);
                }
                Ok(notice @ ToViewer::Notice { .. }) => window.message(&notice),
                Ok(ToViewer::Bye { reason }) => return Err(LinkError::Refused(reason)),
                _ => {}
            },
            _ => {}
        }
    }
}

fn settle(viewed: &Viewed, turned: Turned) {
    if turned.app_lets_go {
        let _ = viewed.outbox.json_now(&ToHost::Release);
    }
    if turned.app_shows_all {
        let _ = viewed.outbox.json_now(&ToHost::Refresh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video::BANDS;

    fn frame(kind: u8, flags: u8, seq: u32) -> Vec<u8> {
        let mut frame = vec![0; crate::video::HEAD];
        frame[0] = kind;
        frame[1] = flags;
        frame[SEQ].copy_from_slice(&seq.to_be_bytes());
        frame
    }

    fn take(splice: &mut Splice, side: Side, kind: u8, seq: u32) -> Option<u32> {
        let mut frame = frame(kind, 0, seq);
        let took = splice.take(side, &mut frame);
        (took == Took::Shown).then(|| Head::read(&frame).unwrap().0.seq)
    }

    #[test]
    fn numbers_keep_growing_from_one_side_to_the_other() {
        let mut splice = Splice::new(Side::App);
        assert_eq!(take(&mut splice, Side::App, BANDS, 1), Some(1));
        assert_eq!(take(&mut splice, Side::App, BANDS, 2), Some(2));
        splice.front = Side::Door;
        assert_eq!(take(&mut splice, Side::App, BANDS, 3), None);
        assert_eq!(take(&mut splice, Side::Door, BANDS, 1), Some(3));
        assert_eq!(take(&mut splice, Side::Door, BANDS, 2), Some(4));
        splice.front = Side::App;
        assert_eq!(take(&mut splice, Side::App, BANDS, 4), Some(5));
        assert_eq!(splice.acknowledged(3), Some((Side::Door, 1)));
        assert_eq!(splice.acknowledged(5), Some((Side::App, 4)));
        assert_eq!(splice.acknowledged(4), Some((Side::Door, 2)));
        assert_eq!(splice.acknowledged(9), None);
    }

    #[test]
    fn an_answer_never_goes_backwards() {
        let mut splice = Splice::new(Side::App);
        take(&mut splice, Side::App, BANDS, 1);
        splice.front = Side::Door;
        let mut late = frame(BANDS, 0, 2);
        assert_eq!(
            splice.take(Side::App, &mut late),
            Took::Skipped(Some(2)),
            "the app still hears that the picture is gone"
        );
        assert_eq!(splice.acknowledged(1), None);
    }

    #[test]
    fn a_side_that_starts_over_is_shown_at_once() {
        let mut splice = Splice::new(Side::Door);
        for seq in 1..=40 {
            take(&mut splice, Side::Door, BANDS, seq);
        }
        assert_eq!(splice.acknowledged(38), Some((Side::Door, 38)));
        assert_eq!(take(&mut splice, Side::Door, BANDS, 1), Some(41));
        assert_eq!(splice.acknowledged(40), None);
        assert_eq!(splice.acknowledged(41), Some((Side::Door, 1)));
    }

    #[test]
    fn video_with_a_missing_piece_waits_for_a_whole_picture() {
        let mut splice = Splice::new(Side::App);
        assert_eq!(take(&mut splice, Side::App, CONFIG, 1), Some(1));
        assert_eq!(take(&mut splice, Side::App, CHUNK, 2), Some(2));
        splice.front = Side::Door;
        assert_eq!(take(&mut splice, Side::App, CHUNK, 3), None);
        assert_eq!(take(&mut splice, Side::App, CONFIG, 4), Some(3));
        splice.front = Side::App;
        assert_eq!(take(&mut splice, Side::App, CHUNK, 5), None);
        let mut key = frame(CHUNK, KEY, 6);
        assert_eq!(splice.take(Side::App, &mut key), Took::Shown);
        assert_eq!(take(&mut splice, Side::App, CHUNK, 7), Some(5));
        assert_eq!(splice.acknowledged(5), Some((Side::App, 7)));
    }

    fn beside(reach: Reach) -> (Beside, crate::outbox::Mailman) {
        let beside = Beside::new(Side::App);
        let (outbox, mail) = outbox();
        beside.opened(outbox);
        beside.turned(reach);
        (beside, mail)
    }

    fn goes_to_app(beside: &Beside, message: &ToHost) -> bool {
        beside.sort(message).unwrap().is_some()
    }

    #[test]
    fn keys_go_to_whoever_can_type_them() {
        let key = ToHost::Key {
            code: "KeyA".into(),
            down: true,
        };
        let (rest, _mail) = beside(Reach::default());
        assert!(goes_to_app(&rest, &key));
        for reach in [
            Reach {
                screen: true,
                ..Reach::default()
            },
            Reach {
                input: true,
                ..Reach::default()
            },
            Reach {
                blocked: true,
                ..Reach::default()
            },
        ] {
            let (raised, _mail) = beside(reach);
            assert!(!goes_to_app(&raised, &key), "{reach:?}");
            assert!(goes_to_app(&raised, &ToHost::Release));
            raised.closed();
            assert!(goes_to_app(&raised, &key), "the door is gone");
        }
    }

    #[test]
    fn ctrl_alt_del_needs_the_door() {
        let press = ToHost::Combo {
            name: CTRL_ALT_DEL.into(),
        };
        let (open, _mail) = beside(Reach::default());
        assert!(!goes_to_app(&open, &press));
        let none = Beside::new(Side::App);
        assert_eq!(
            none.sort(&press).unwrap_err().text(),
            says::NEEDS_FULL_CONTROL
        );
    }

    #[test]
    fn blocking_goes_to_the_door_and_lifting_goes_to_both() {
        let (open, _mail) = beside(Reach::default());
        assert!(!goes_to_app(&open, &ToHost::BlockInput { on: true }));
        assert!(goes_to_app(&open, &ToHost::BlockInput { on: false }));
        let none = Beside::new(Side::App);
        assert!(goes_to_app(&none, &ToHost::BlockInput { on: true }));
    }
}
