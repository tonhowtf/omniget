use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omniget_core::core::desktop::{input, screen};
use omniget_link::about;
use omniget_link::fullcontrol::desk::{self, Arrived, Eyes};
use omniget_link::fullcontrol::Reach;
use omniget_link::wire::trusted;
use tokio::net::windows::named_pipe::ClientOptions;
use windows_sys::Win32::Foundation::GENERIC_WRITE;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, GetThreadDesktop, GetUserObjectInformationW, OpenInputDesktop, SetThreadDesktop,
    DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW, DESKTOP_ENUMERATE, DESKTOP_HOOKCONTROL,
    DESKTOP_READOBJECTS, DESKTOP_SWITCHDESKTOP, DESKTOP_WRITEOBJECTS, HDESK, UOI_NAME,
};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;

use crate::sessions;

const RIGHTS: u32 = DESKTOP_CREATEMENU
    | DESKTOP_CREATEWINDOW
    | DESKTOP_ENUMERATE
    | DESKTOP_HOOKCONTROL
    | DESKTOP_READOBJECTS
    | DESKTOP_SWITCHDESKTOP
    | DESKTOP_WRITEOBJECTS
    | GENERIC_WRITE;
const USUAL: &str = "Default";
const PERSON_FRESH: Duration = Duration::from_secs(1);
const SCREENS: u32 = 20;

struct Input(HDESK);

impl Input {
    fn open() -> Option<Self> {
        // SAFETY: the handle is checked here and closed on drop.
        let desk = unsafe { OpenInputDesktop(0, 0, RIGHTS) };
        (!desk.is_null()).then_some(Self(desk))
    }

    fn name(&self) -> Option<String> {
        let mut text = [0u16; 128];
        let mut size = 0;
        // SAFETY: the handle is open and the buffer matches the size passed.
        let known = unsafe {
            GetUserObjectInformationW(
                self.0,
                UOI_NAME,
                text.as_mut_ptr().cast(),
                std::mem::size_of_val(&text) as u32,
                &mut size,
            )
        };
        let long = text.iter().position(|c| *c == 0)?;
        (known != 0).then(|| String::from_utf16_lossy(&text[..long]))
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to this value and no thread stands on it anymore.
        unsafe { CloseDesktop(self.0) };
    }
}

struct Standing {
    first: HDESK,
    on: Option<(String, Input)>,
}

impl Drop for Standing {
    fn drop(&mut self) {
        // SAFETY: the first desktop of the thread stays open for the whole process.
        unsafe { SetThreadDesktop(self.first) };
    }
}

thread_local! {
    static STANDING: RefCell<Standing> = RefCell::new(Standing {
        // SAFETY: only reads the desktop of the calling thread.
        first: unsafe { GetThreadDesktop(GetCurrentThreadId()) },
        on: None,
    });
}

fn step_in() {
    let Some(input) = Input::open() else { return };
    let Some(name) = input.name() else { return };
    let _ = STANDING.try_with(|standing| {
        let mut standing = standing.borrow_mut();
        if standing.on.as_ref().is_some_and(|(on, _)| *on == name) {
            return;
        }
        // SAFETY: the desktop stays open while the thread stands on it.
        if unsafe { SetThreadDesktop(input.0) } != 0 {
            standing.on = Some((name, input));
        }
    });
}

fn shielded() -> bool {
    Input::open()
        .and_then(|input| input.name())
        .is_some_and(|name| !name.eq_ignore_ascii_case(USUAL))
}

struct Front {
    session: u32,
    person: Mutex<Option<(Instant, bool)>>,
}

impl Front {
    fn signed_in(&self) -> bool {
        let mut person = self.person.lock().unwrap_or_else(|e| e.into_inner());
        match *person {
            Some((at, known)) if at.elapsed() < PERSON_FRESH => known,
            _ => {
                let known = !sessions::user_in(self.session).is_empty();
                *person = Some((Instant::now(), known));
                known
            }
        }
    }
}

impl Eyes for Front {
    fn reach(&self) -> Option<Reach> {
        if sessions::console() != Some(self.session) {
            return None;
        }
        input::still_holding();
        let screen = shielded();
        Some(Reach {
            screen,
            input: !screen && input::administrator_in_front(),
            blocked: false,
            signed_in: self.signed_in(),
        })
    }
}

fn screens() -> Vec<screen::Display> {
    for _ in 0..SCREENS {
        match screen::displays() {
            Ok(found) if !found.is_empty() => return found,
            _ => std::thread::sleep(Duration::from_millis(250)),
        }
    }
    Vec::new()
}

pub fn serve(pipe: &str) -> i32 {
    omniget_core::core::desktop::step_in_with(step_in);
    if input::show_presses().is_err() {
        return 1;
    }
    let Some(session) = sessions::mine() else {
        return 1;
    };
    let Ok(runtime) = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
    else {
        return 1;
    };
    let served = runtime.block_on(async {
        let frames = trusted(ClientOptions::new().open(pipe)?);
        let arrived = tokio::task::spawn_blocking(move || Arrived {
            displays: screens(),
            user: sessions::user_in(session),
            system: about::system(),
        });
        let arrived = arrived.await.unwrap_or_default();
        let front = Front {
            session,
            person: Mutex::default(),
        };
        desk::run(frames, arrived, Arc::new(front)).await
    });
    i32::from(served.is_err())
}
