#![cfg(windows)]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use futures::FutureExt;
use omniget_core::core::app_launch::AUTOSTART_FLAG;
use omniget_core::core::desktop::input;
use omniget_core::core::peer::identity::Identity;
use omniget_core::core::process::{elevated, own_sid, process_rows};
use omniget_link::admission::{Prompt, Step};
use omniget_link::fullcontrol::order::{command_line, Order, BEHIND_FIREWALL, CANCELLED, REMOVE};
use omniget_link::fullcontrol::{folder, words, Door, Notice, Switch, Viewer, CTRL_ALT_DEL};
use omniget_link::proto::{Card, Permissions, Quality, Stroke, ToHost, ToViewer};
use omniget_link::says;
use omniget_link::service::{Desk, Event, Guest, Service};
use omniget_link::viewer::{connect, Note, Request, Target, Viewed, Window};
use serde_json::Value;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::StationsAndDesktops::{
    CreateDesktopW, OpenDesktopW, SetThreadDesktop, SwitchDesktop, HDESK,
};
use windows_sys::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DispatchMessageW, FindWindowW, GetMessageW, GetWindowTextW, PostMessageW,
    SetForegroundWindow, SetTimer, TranslateMessage, IDNO, IDYES, MESSAGEBOX_RESULT, MSG,
    WM_COMMAND, WS_POPUP, WS_VISIBLE,
};

const PROGRAM: &str = env!("CARGO_BIN_EXE_omniget-fullcontrol");
const ALL_RIGHTS: u32 = 0x1000_0000;
const AWAY_AT_MOST: Duration = Duration::from_secs(60);

struct Nobody;

impl Prompt for Nobody {
    fn step(&self, _: Step) -> BoxFuture<'_, Option<String>> {
        async { None }.boxed()
    }
}

struct NoDesk;

impl Desk for NoDesk {
    fn event(&self, _: Event) {}

    fn video_tool(&self) -> BoxFuture<'static, Option<PathBuf>> {
        async { None }.boxed()
    }

    fn rpc(&self, _: Guest, _: String, _: Value) -> BoxFuture<'static, Result<Value, String>> {
        async { Err(String::new()) }.boxed()
    }

    fn draw(&self, _: u32, _: Option<&Stroke>) {}
}

#[derive(Default)]
struct Page {
    pictures: Mutex<usize>,
    reach: Mutex<Option<(bool, bool)>>,
    notices: Mutex<Vec<String>>,
    ended: Mutex<Option<String>>,
}

impl Window for Page {
    fn media(&self, _: u8, _: Vec<u8>) {
        *self.pictures.lock().unwrap() += 1;
    }

    fn message(&self, message: &ToViewer) {
        match message {
            ToViewer::Reach(reach) => {
                *self.reach.lock().unwrap() = Some((reach.screen, reach.signed_in));
            }
            ToViewer::Notice { detail, .. } => {
                self.notices.lock().unwrap().push(detail.clone());
            }
            _ => {}
        }
    }

    fn note(&self, note: &Note) {
        if let Note::Ended { reason, .. } = note {
            *self.ended.lock().unwrap() = Some(reason.clone());
        }
    }
}

impl Page {
    fn shows(&self, screen: bool) -> bool {
        self.reach.lock().unwrap().is_some_and(|r| r.0 == screen)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn on_wine() -> bool {
    // SAFETY: only asks a library that is always loaded for a name.
    unsafe {
        let library = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        GetProcAddress(library, c"wine_get_version".as_ptr().cast()).is_some()
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(
            since.elapsed() < Duration::from_secs(40),
            "timed out: {what}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn press(button: MESSAGEBOX_RESULT) {
    std::thread::spawn(move || {
        for _ in 0..400 {
            std::thread::sleep(Duration::from_millis(50));
            // SAFETY: the title ends in a zero and the message carries no pointers.
            unsafe {
                let found = FindWindowW(std::ptr::null(), wide(words::TITLE).as_ptr());
                if !found.is_null() {
                    PostMessageW(found, WM_COMMAND, button as usize, 0);
                    return;
                }
            }
        }
    });
}

fn install(order: &Order, answer: MESSAGEBOX_RESULT) -> i32 {
    press(answer);
    let line = command_line(&order.args());
    let done = Command::new(PROGRAM).raw_arg(line).status().unwrap();
    done.code().unwrap()
}

struct Removed;

impl Drop for Removed {
    fn drop(&mut self) {
        let _ = Command::new(PROGRAM).arg(REMOVE).status();
    }
}

struct Protected {
    first: HDESK,
    other: HDESK,
    typed: Arc<Mutex<String>>,
}

// SAFETY: desktop handles belong to the process and may be used from any thread.
unsafe impl Send for Protected {}

impl Protected {
    fn new() -> Self {
        // SAFETY: the names end in a zero; both desktops stay open for the whole test.
        let (first, other) = unsafe {
            (
                OpenDesktopW(wide("Default").as_ptr(), 0, 0, ALL_RIGHTS),
                CreateDesktopW(
                    wide("OmniGetTest").as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    ALL_RIGHTS,
                    std::ptr::null(),
                ),
            )
        };
        assert!(!first.is_null() && !other.is_null());
        let typed = Arc::new(Mutex::new(String::new()));
        let (ready, is_ready) = mpsc::channel();
        let (there, text) = (other as usize, typed.clone());
        std::thread::spawn(move || field_on(there as HDESK, &ready, &text));
        is_ready.recv_timeout(Duration::from_secs(10)).unwrap();
        Self {
            first,
            other,
            typed,
        }
    }

    fn show(&self) {
        // SAFETY: the desktop is open.
        assert_ne!(unsafe { SwitchDesktop(self.other) }, 0);
        let first = self.first as usize;
        std::thread::spawn(move || {
            std::thread::sleep(AWAY_AT_MOST);
            // SAFETY: the desktop stays open for the whole process.
            unsafe { SwitchDesktop(first as HDESK) };
        });
    }

    fn hide(&self) {
        // SAFETY: the desktop is open.
        unsafe { SwitchDesktop(self.first) };
    }
}

impl Drop for Protected {
    fn drop(&mut self) {
        self.hide();
    }
}

fn field_on(desktop: HDESK, ready: &mpsc::Sender<()>, typed: &Mutex<String>) {
    // SAFETY: this thread has no windows yet, every text ends in a zero, and the window is only
    // used by the thread that made it.
    unsafe {
        assert_ne!(SetThreadDesktop(desktop), 0);
        let field: HWND = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            std::ptr::null(),
            WS_POPUP | WS_VISIBLE,
            40,
            40,
            400,
            200,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null(),
        );
        assert!(!field.is_null());
        SetForegroundWindow(field);
        SetTimer(field, 1, 100, None);
        ready.send(()).unwrap();
        let mut message: MSG = std::mem::zeroed();
        while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
            let mut text = [0u16; 64];
            let long = GetWindowTextW(field, text.as_mut_ptr(), text.len() as i32);
            *typed.lock().unwrap() = String::from_utf16_lossy(&text[..long.max(0) as usize]);
        }
    }
}

struct Computer {
    service: Arc<Service>,
    host: String,
    _dir: tempfile::TempDir,
}

impl Computer {
    fn new(me: Identity) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let book = dir.path().join("link/book.json");
        let service = Service::new(book, me, "1.0.5", Arc::new(NoDesk)).unwrap();
        let card = Card {
            pin: Identity::generate().unwrap().1.pin,
            name: "This PC".into(),
            os: "windows".into(),
            arch: "x86_64".into(),
            version: "1.0.5".into(),
            port: 1,
        };
        let nobody_there = Some("127.0.0.1:1".parse().unwrap());
        service.remember(&card, nobody_there, &[]).unwrap();
        Self {
            service,
            host: card.pin,
            _dir: dir,
        }
    }

    async fn enter(&self, door: &Door, page: &Arc<Page>) -> Result<Arc<Viewed>, String> {
        let book = &self.service.book;
        book.change(&self.host, |c| c.door = Some(door.clone()))
            .unwrap();
        let request = Request {
            target: Target::Known(self.host.clone()),
            want: Permissions::ALL,
            password: false,
            resume: None,
        };
        connect(&self.service, request, &Nobody, page.clone())
            .await
            .map_err(|e| e.text().to_string())
    }
}

fn pretend_app(dir: &Path) -> PathBuf {
    let app = dir.join("Pretend OmniGet.exe");
    let shell = std::env::var_os("ComSpec").expect("Windows has a shell");
    std::fs::copy(shell, &app).unwrap();
    app
}

fn opened(app: &Path) -> Option<u32> {
    let name = app.file_name().unwrap().to_str().unwrap();
    process_rows(None, true)
        .into_iter()
        .find(|row| row.name == name)
        .inspect(|row| assert!(on_wine() || row.command.contains(AUTOSTART_FLAG)))
        .map(|row| row.pid)
}

fn close(pid: u32) {
    // SAFETY: the handle is checked and only ends the program this test had opened.
    unsafe {
        let process = OpenProcess(PROCESS_TERMINATE, 0, pid);
        assert!(!process.is_null());
        TerminateProcess(process, 0);
    }
}

fn key(code: &str, down: bool) -> ToHost {
    ToHost::Key {
        code: code.into(),
        down,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "installs the real service: run as administrator, with nobody using the screen"]
async fn the_service_is_installed_used_and_removed() {
    assert!(elevated(), "run it as administrator");
    let wine = on_wine();
    let place = folder().unwrap();
    assert!(!place.exists(), "turn full control off in OmniGet first");
    let files = tempfile::tempdir().unwrap();
    let app = pretend_app(files.path());
    let me = Identity::generate().unwrap().1;
    let order = Order {
        app: app.clone(),
        owner: own_sid().unwrap(),
        language: "pt".into(),
        viewers: vec![Viewer {
            pin: me.pin.clone(),
            name: "Mac da Ana".into(),
        }],
    };

    assert_eq!(install(&order, IDNO), CANCELLED);
    assert!(!place.exists(), "a no leaves nothing behind");

    let removed = Removed;
    let code = install(&order, IDYES);
    assert!(code == 0 || wine && code == BEHIND_FIREWALL, "{code}");
    let notice = Notice::read(&place).expect("the service says where it is");
    assert_eq!(notice.viewers, order.viewers);
    println!("installed on port {}", notice.port);

    let mac = Computer::new(me);
    let door = Door {
        pin: notice.pin.clone(),
        port: notice.port,
    };
    let page = Arc::new(Page::default());
    let session = mac.enter(&door, &page).await.unwrap();
    assert!(session.alone());
    println!("entered: {:?}", session.info);
    assert!(!session.info.displays.is_empty());
    until("the usual desktop", || page.shows(false)).await;
    assert!(
        page.reach.lock().unwrap().unwrap().1,
        "someone is signed in"
    );

    let mut pid = None;
    until("OmniGet to be opened", || {
        let said = page.notices.lock().unwrap();
        assert!(said.is_empty(), "{said:?}");
        pid = opened(&app);
        pid.is_some()
    })
    .await;
    close(pid.unwrap());
    println!("the app was opened");

    let looks = ToHost::Video {
        display: 0,
        quality: Quality::Fast,
        h264: false,
        paused: false,
    };
    session.tell(&looks).await.unwrap();
    let protected = Protected::new();
    protected.show();
    until("the protected screen", || page.shows(true)).await;
    if !wine {
        until("pictures", || *page.pictures.lock().unwrap() > 0).await;
    }
    for (code, down) in [
        ("KeyA", true),
        ("KeyA", false),
        ("KeyB", true),
        ("KeyB", false),
    ] {
        session.tell(&key(code, down)).await.unwrap();
    }
    until("the typed letters", || {
        *protected.typed.lock().unwrap() == "ab"
    })
    .await;
    assert!(
        input::pressed_within(Duration::from_secs(5)),
        "OmniGet knows that these keys came from the other computer"
    );
    println!("typed on the protected screen");
    protected.hide();
    until("the usual desktop again", || page.shows(false)).await;

    if !wine {
        let press = ToHost::Combo {
            name: CTRL_ALT_DEL.into(),
        };
        session.tell(&press).await.unwrap();
        until("the security screen", || page.shows(true)).await;
        tokio::time::sleep(Duration::from_secs(1)).await;
        session.tell(&key("Escape", true)).await.unwrap();
        session.tell(&key("Escape", false)).await.unwrap();
        until("the way back", || page.shows(false)).await;
    }
    println!("notices: {:?}", page.notices.lock().unwrap());

    let paused = Switch {
        paused: true,
        ..Switch::default()
    };
    paused.write(&place).unwrap();
    until("the end", || page.ended.lock().unwrap().is_some()).await;
    assert_eq!(page.ended.lock().unwrap().as_deref(), Some(says::PAUSED));
    let refused = mac.enter(&door, &Arc::default()).await;
    assert!(refused.is_err());
    Switch::default().write(&place).unwrap();

    let code = install(&order, IDYES);
    assert!(code == 0 || wine && code == BEHIND_FIREWALL, "{code}");
    let again = Notice::read(&place).unwrap();
    assert_eq!(again.pin, notice.pin, "it keeps its identity");
    println!("installed again over itself");

    drop(removed);
    assert!(Notice::read(&place).is_none());
    assert!(!place.join("service.json").exists());
    assert!(mac.enter(&door, &Arc::default()).await.is_err());
    println!("removed");
}
