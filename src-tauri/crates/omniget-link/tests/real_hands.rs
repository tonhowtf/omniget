#![cfg(target_os = "linux")]

mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{friends, until};
use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::desktop;
use omniget_link::admission::{Prompt, Step};
use omniget_link::proto::{Permissions, Quality, ToHost, ToViewer};
use omniget_link::video::{Head, BANDS};
use omniget_link::viewer::{connect, Note, Request, Window};
use serde_json::json;
use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    InputFocus, KeyButMask, PropMode, WindowClass,
};
use x11rb::protocol::Event as XEvent;
use x11rb::wrapper::ConnectionExt as _;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;

struct Nobody;

impl Prompt for Nobody {
    fn step(&self, _: Step) -> BoxFuture<'_, Option<String>> {
        async { None }.boxed()
    }
}

struct Screen {
    pixels: Mutex<image::RgbImage>,
    bands: Mutex<usize>,
}

impl Window for Screen {
    fn media(&self, _: u8, frame: Vec<u8>) {
        let Some((head, mut body)) = Head::read(&frame) else {
            return;
        };
        if head.kind != BANDS {
            return;
        }
        assert_eq!(
            (u32::from(head.width), u32::from(head.height)),
            (WIDTH, HEIGHT)
        );
        while body.len() >= 8 {
            let top = u32::from(u16::from_be_bytes([body[0], body[1]]));
            let size = u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize;
            let band = image::load_from_memory(&body[8..8 + size])
                .unwrap()
                .to_rgb8();
            image::imageops::replace(&mut *self.pixels.lock().unwrap(), &band, 0, i64::from(top));
            *self.bands.lock().unwrap() += 1;
            body = &body[8 + size..];
        }
    }

    fn message(&self, _: &ToViewer) {}

    fn note(&self, _: &Note) {}
}

#[derive(Default)]
struct Seen {
    text: String,
    shortcuts: Vec<char>,
    buttons: Vec<u8>,
    pointer: (i16, i16),
    open: bool,
}

fn slow_app_with_its_own_window_manager(seen: &Mutex<Seen>) {
    let (x11, number) = x11rb::connect(None).unwrap();
    let screen = &x11.setup().roots[number];
    let atom = |name: &str| {
        let asked = x11.intern_atom(false, name.as_bytes()).unwrap();
        asked.reply().unwrap().atom
    };
    let active = atom("_NET_ACTIVE_WINDOW");
    let manage = ChangeWindowAttributesAux::new()
        .event_mask(EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY);
    x11.change_window_attributes(screen.root, &manage)
        .unwrap()
        .check()
        .unwrap();
    let window = x11.generate_id().unwrap();
    let look = CreateWindowAux::new()
        .background_pixel(screen.white_pixel)
        .event_mask(
            EventMask::KEY_PRESS
                | EventMask::BUTTON_PRESS
                | EventMask::POINTER_MOTION
                | EventMask::EXPOSURE,
        );
    x11.create_window(
        0,
        window,
        screen.root,
        100,
        100,
        800,
        500,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &look,
    )
    .unwrap();
    let (cardinal, windows) = (AtomEnum::CARDINAL, AtomEnum::WINDOW);
    let own = |name: &str, kind: u32, text: &[u8]| {
        x11.change_property8(PropMode::REPLACE, window, atom(name), kind, text)
            .unwrap();
    };
    own("WM_CLASS", AtomEnum::STRING.into(), b"notes\0Notes\0");
    own("_NET_WM_NAME", atom("UTF8_STRING"), "Anotações".as_bytes());
    let pid = [std::process::id()];
    let list = atom("_NET_CLIENT_LIST");
    x11.change_property32(
        PropMode::REPLACE,
        window,
        atom("_NET_WM_PID"),
        cardinal,
        &pid,
    )
    .unwrap();
    x11.change_property32(PropMode::REPLACE, screen.root, list, windows, &[window])
        .unwrap();
    x11.map_window(window).unwrap();
    x11.flush().unwrap();
    while let Ok(event) = x11.wait_for_event() {
        match event {
            XEvent::ClientMessage(e) if e.type_ == active => {
                x11.set_input_focus(InputFocus::PARENT, e.window, x11rb::CURRENT_TIME)
                    .unwrap();
                x11.change_property32(PropMode::REPLACE, screen.root, active, windows, &[e.window])
                    .unwrap();
                x11.flush().unwrap();
            }
            XEvent::Expose(_) => seen.lock().unwrap().open = true,
            XEvent::MotionNotify(e) => seen.lock().unwrap().pointer = (e.root_x, e.root_y),
            XEvent::ButtonPress(e) => seen.lock().unwrap().buttons.push(e.detail),
            XEvent::KeyPress(e) => {
                std::thread::sleep(Duration::from_millis(3));
                let map = x11
                    .get_keyboard_mapping(e.detail, 1)
                    .unwrap()
                    .reply()
                    .unwrap();
                let shifted = e.state.contains(KeyButMask::SHIFT);
                let sym = map.keysyms[usize::from(shifted)];
                let code = sym.checked_sub(0x0100_0000).unwrap_or(sym);
                let mut seen = seen.lock().unwrap();
                match char::from_u32(code).filter(|c| *c != '\0') {
                    _ if (0xFF00..0x1_0000).contains(&sym) => {}
                    Some(c) if e.state.contains(KeyButMask::CONTROL) => seen.shortcuts.push(c),
                    c => seen.text.push(c.unwrap_or('?')),
                }
            }
            _ => {}
        }
    }
}

#[ignore = "moves the real mouse and types on this computer"]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_linux_screen_is_seen_and_controlled_over_the_network() {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let app = seen.clone();
    std::thread::spawn(move || slow_app_with_its_own_window_manager(&app));
    until("the window to open", || seen.lock().unwrap().open).await;
    let (host, viewer) = friends().await;
    let shown = Arc::new(Screen {
        pixels: Mutex::new(image::RgbImage::new(WIDTH, HEIGHT)),
        bands: Mutex::new(0),
    });
    let request = Request {
        target: host.address().await,
        want: Permissions {
            clipboard: false,
            ..Permissions::ALL
        },
        password: false,
        resume: None,
    };
    let session = connect(&viewer.service, request, &Nobody, shown.clone())
        .await
        .unwrap();
    session
        .tell(&ToHost::Video {
            display: 0,
            quality: Quality::Best,
            h264: false,
            paused: false,
        })
        .await
        .unwrap();
    until("the first picture", || *shown.bands.lock().unwrap() > 0).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let inside = *shown.pixels.lock().unwrap().get_pixel(500, 550);
    let outside = *shown.pixels.lock().unwrap().get_pixel(1100, 50);
    assert!(
        inside[0] > 200,
        "the white window should be there: {inside:?}"
    );
    assert!(
        outside[0] < 60,
        "the empty screen should be dark: {outside:?}"
    );

    let (x, y) = (500.0 / f64::from(WIDTH), 550.0 / f64::from(HEIGHT));
    let tell = |message: ToHost| session.tell_now(&message).unwrap();
    tell(ToHost::Move { x, y });
    for down in [true, false] {
        tell(ToHost::Button {
            x,
            y,
            button: 0,
            down,
        });
    }
    tell(ToHost::Wheel { dx: 0.0, dy: 100.0 });
    for (code, down) in [
        ("ShiftLeft", true),
        ("KeyH", true),
        ("KeyH", false),
        ("ShiftLeft", false),
        ("KeyI", true),
        ("KeyI", false),
    ] {
        tell(ToHost::Key {
            code: code.into(),
            down,
        });
    }
    let text = " Olá, ação à noite: 你好 € ñ! The quick brown fox jumps over the lazy dog 0123456789 ĄĆĘŁŃÓŚŹŻ абвгдежзийклмнопрстуфхцчшщъыьэюя.";
    tell(ToHost::Text { text: text.into() });
    let mut before = 0;
    loop {
        tokio::time::sleep(Duration::from_millis(700)).await;
        let now = seen.lock().unwrap().text.chars().count();
        if now == before {
            break;
        }
        before = now;
    }
    {
        let mut seen = seen.lock().unwrap();
        assert_eq!(seen.text, format!("Hi{text}"));
        assert_eq!(seen.pointer, (500, 550));
        assert_eq!(seen.buttons, [1, 5]);
        *seen = Seen::default();
    }
    tell(ToHost::Text {
        text: "x".repeat(20_000),
    });
    until("a long text to start", || {
        seen.lock().unwrap().text.len() > 5
    })
    .await;
    session.leave().await;
    until("the session to end", || host.service.hosting().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let typed = std::mem::take(&mut *seen.lock().unwrap()).text.len();
    assert!(
        typed < 2_000,
        "the owner ended the session, but it kept typing"
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(seen.lock().unwrap().text.is_empty());

    let windows = desktop::list_windows().await.unwrap();
    assert_eq!(windows.len(), 1);
    assert_eq!(
        (&*windows[0].app, &*windows[0].title),
        ("Notes", "Anotações")
    );
    assert_eq!(windows[0].pid, std::process::id());
    let act = |body: serde_json::Value| async move {
        let request = serde_json::from_value(body).unwrap();
        desktop::act(request).await.unwrap()
    };
    act(json!({"action": "type", "app": "notes", "text": "Ação 1"})).await;
    act(json!({"action": "press", "key": "s", "modifiers": ["ctrl"]})).await;
    act(json!({"action": "scroll", "app": "notes", "deltaY": -240})).await;
    act(json!({"action": "right_click", "x": 300, "y": 300})).await;
    until("the right click", || {
        seen.lock().unwrap().buttons.ends_with(&[3])
    })
    .await;
    let picture = desktop::screenshot(serde_json::from_value(json!({"app": "notes"})).unwrap())
        .await
        .unwrap();
    assert_eq!((picture.width, picture.height), (800, 500));
    let seen = seen.lock().unwrap();
    assert_eq!(seen.text, "Ação 1");
    assert_eq!(seen.shortcuts, ['s']);
    assert_eq!(seen.buttons, [5, 5, 3]);
    assert_eq!(seen.pointer, (300, 300));
}
