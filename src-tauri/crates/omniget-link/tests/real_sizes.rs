#![cfg(target_os = "linux")]

mod common;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{friends, until};
use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::desktop::screen::{self, Size};
use omniget_link::admission::{Prompt, Step};
use omniget_link::proto::{Permissions, Quality, ToHost, ToViewer};
use omniget_link::video::{Head, BANDS};
use omniget_link::viewer::{connect, Note, Request, Window};
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::{ConnectionExt as _, ModeInfo};
use x11rb::protocol::xproto::{ChangeWindowAttributesAux, ConnectionExt as _};

const USUAL: Size = Size {
    width: 1280,
    height: 720,
};
const SMALL: Size = Size {
    width: 800,
    height: 600,
};

struct Nobody;

impl Prompt for Nobody {
    fn step(&self, _: Step) -> BoxFuture<'_, Option<String>> {
        async { None }.boxed()
    }
}

#[derive(Default)]
struct Screen {
    seq: AtomicU32,
    picture: Mutex<image::RgbImage>,
    displays: Mutex<Option<Size>>,
    sizes: Mutex<Option<(Vec<Size>, Size, bool)>>,
    about: Mutex<Option<omniget_link::about::About>>,
    notice: Mutex<Option<String>>,
}

impl Screen {
    fn shows(&self, size: Size) -> bool {
        let picture = self.picture.lock().unwrap();
        picture.dimensions() == (size.width, size.height)
            && picture.pixels().step_by(97).all(|p| p[0] > 200)
    }

    async fn sizes(&self) -> (Vec<Size>, Size, bool) {
        until("the sizes", || self.sizes.lock().unwrap().is_some()).await;
        self.sizes.lock().unwrap().take().unwrap()
    }
}

impl Window for Screen {
    fn media(&self, _: u8, frame: Vec<u8>) {
        let Some((head, mut body)) = Head::read(&frame) else {
            return;
        };
        if head.kind == BANDS {
            let mut picture = self.picture.lock().unwrap();
            let size = (u32::from(head.width), u32::from(head.height));
            if picture.dimensions() != size {
                *picture = image::RgbImage::new(size.0, size.1);
            }
            while body.len() >= 8 {
                let top = u32::from(u16::from_be_bytes([body[0], body[1]]));
                let size = u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize;
                let band = image::load_from_memory(&body[8..8 + size]).unwrap();
                image::imageops::replace(&mut *picture, &band.to_rgb8(), 0, i64::from(top));
                body = &body[8 + size..];
            }
        }
        self.seq.store(head.seq, Ordering::Relaxed);
    }

    fn message(&self, message: &ToViewer) {
        match message.clone() {
            ToViewer::Displays { displays } => {
                *self.displays.lock().unwrap() = displays.first().map(|d| d.size());
            }
            ToViewer::Sizes {
                sizes,
                now,
                changed,
                ..
            } => *self.sizes.lock().unwrap() = Some((sizes, now, changed)),
            ToViewer::About { about } => *self.about.lock().unwrap() = Some(*about),
            ToViewer::Notice { detail, .. } => *self.notice.lock().unwrap() = Some(detail),
            _ => {}
        }
    }

    fn note(&self, _: &Note) {}
}

fn offer_another_size_on_a_white_screen() -> impl Sized {
    let (x11, number) = x11rb::connect(None).unwrap();
    let (root, white) = {
        let screen = &x11.setup().roots[number];
        (screen.root, screen.white_pixel)
    };
    let look = ChangeWindowAttributesAux::new().background_pixel(white);
    x11.change_window_attributes(root, &look).unwrap();
    x11.clear_area(false, root, 0, 0, 0, 0).unwrap();
    let found = x11.randr_get_screen_resources_current(root).unwrap();
    let output = found.reply().unwrap().outputs[0];
    let name = "small";
    let mode = ModeInfo {
        width: SMALL.width as u16,
        height: SMALL.height as u16,
        name_len: name.len() as u16,
        ..Default::default()
    };
    let made = x11.randr_create_mode(root, mode, name.as_bytes()).unwrap();
    let mode = made.reply().unwrap().mode;
    x11.randr_add_output_mode(output, mode)
        .unwrap()
        .check()
        .unwrap();
    x11
}

#[ignore = "changes the resolution of this computer"]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_resolution_changes_there_and_goes_back_when_the_session_ends() {
    let _x11 = offer_another_size_on_a_white_screen();
    let now = || screen::displays().unwrap()[0].size();
    assert_eq!(now(), USUAL);
    let (host, viewer) = friends().await;
    let shown = Arc::new(Screen::default());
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
    let (keeps_up, drawn) = (session.clone(), shown.clone());
    tokio::spawn(async move {
        let mut every = tokio::time::interval(Duration::from_millis(10));
        loop {
            every.tick().await;
            let seq = drawn.seq.load(Ordering::Relaxed);
            if keeps_up.tell(&ToHost::Ack { seq }).await.is_err() {
                break;
            }
        }
    });
    let tell = |message: ToHost| session.tell_now(&message).unwrap();
    tell(ToHost::Video {
        display: 0,
        quality: Quality::Best,
        h264: false,
        paused: false,
    });
    until("the first picture", || shown.shows(USUAL)).await;
    let pointer = || screen::cursor().map(|c| (c.x.round() as i32, c.y.round() as i32));
    tell(ToHost::Move { x: 0.5, y: 0.5 });
    until("the pointer in the middle", || {
        pointer() == Some((640, 360))
    })
    .await;

    tell(ToHost::Sizes { display: 0 });
    let (sizes, used, changed) = shown.sizes().await;
    assert!(
        sizes.contains(&USUAL) && sizes.contains(&SMALL),
        "{sizes:?}"
    );
    assert_eq!((used, changed), (USUAL, false));

    let small = ToHost::Resize {
        display: 0,
        size: Some(SMALL),
    };
    tell(small.clone());
    let (_, used, changed) = shown.sizes().await;
    assert_eq!((used, changed), (SMALL, true));
    tell(ToHost::Move { x: 0.25, y: 0.25 });
    until("the pointer in the new place", || {
        pointer() == Some((200, 150))
    })
    .await;
    until("the picture to follow", || shown.shows(SMALL)).await;
    assert_eq!(*shown.displays.lock().unwrap(), Some(SMALL));

    tell(ToHost::Resize {
        display: 0,
        size: Some(Size {
            width: 123,
            height: 77,
        }),
    });
    let (_, used, changed) = shown.sizes().await;
    assert_eq!((used, changed), (SMALL, true));
    until("the refusal", || {
        shown.notice.lock().unwrap().as_deref() == Some(omniget_link::says::SIZE_REFUSED)
    })
    .await;

    tell(ToHost::Resize {
        display: 0,
        size: None,
    });
    let (_, used, changed) = shown.sizes().await;
    assert_eq!((used, changed), (USUAL, false));
    until("the picture to go back", || shown.shows(USUAL)).await;

    let by_the_owner = screen::Resized::new(&screen::displays().unwrap()[0]).unwrap();
    by_the_owner.set(SMALL).unwrap();
    until("the change made there to show", || shown.shows(SMALL)).await;
    drop(by_the_owner);
    until("the change to be undone", || shown.shows(USUAL)).await;

    tell(ToHost::About);
    until("the summary", || shown.about.lock().unwrap().is_some()).await;
    let about = shown.about.lock().unwrap().take().unwrap();
    assert!(about.cores > 0 && about.memory > 0, "{about:?}");

    tell(small);
    until("the small picture", || shown.shows(SMALL)).await;
    session.leave().await;
    until("the session to end", || host.service.hosting().is_empty()).await;
    assert_eq!(now(), USUAL);
}
