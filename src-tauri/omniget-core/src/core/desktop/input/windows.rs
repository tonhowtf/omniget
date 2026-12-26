use std::mem::size_of;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    BlockInput, GetKeyState, GetKeyboardLayout, MapVirtualKeyExW, MapVirtualKeyW, SendInput,
    VkKeyScanExW, HKL, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MAPVK_VK_TO_VSC,
    MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
    MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL, MOUSEEVENTF_XDOWN,
    MOUSEEVENTF_XUP, MOUSEINPUT, VK_CAPITAL, VK_NUMLOCK, VK_PAUSE, VK_SNAPSHOT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowThreadProcessId, WindowFromPoint,
    SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_SWAPBUTTON, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    XBUTTON1, XBUTTON2,
};

use super::{Button, Key, Place};

#[path = "presses.rs"]
mod presses;

pub use presses::{clock, press_shown, show_presses, shown_press};

use crate::core::desktop::keys::{self, EXTENDED};
use crate::core::desktop::screen::DpiScope;
use crate::core::desktop::step_in;
use crate::core::desktop::types::DesktopError;
use crate::core::process;

const PIXELS_PER_NOTCH: f64 = 100.0;
const NOTCH: f64 = 120.0;
const WHEEL_STEP: f64 = 40.0;
const TEXT_CHUNK: usize = 64;
const SHIFT: u16 = 0x2A;
const LOOK_AT_THE_BLOCK: Duration = Duration::from_secs(1);

pub struct Backend {
    wheel: (f64, f64),
}

pub fn normalize(value: i32, origin: i32, size: i32) -> i32 {
    let size = i64::from(size.max(1));
    let offset = (i64::from(value) - i64::from(origin)).clamp(0, size - 1);
    ((offset * 65_536 + size - 1) / size).min(65_535) as i32
}

pub fn wheel_units(pending: &mut f64, pixels: f64) -> i32 {
    *pending += pixels * NOTCH / PIXELS_PER_NOTCH;
    let steps = (*pending / WHEEL_STEP).trunc();
    *pending -= steps * WHEEL_STEP;
    (steps * WHEEL_STEP) as i32
}

fn mouse(dx: i32, dy: i32, data: i32, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn keyboard(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

struct Job {
    inputs: Vec<INPUT>,
    answer: mpsc::Sender<Result<(), DesktopError>>,
}

struct Gate {
    jobs: Option<mpsc::Sender<Job>>,
    lifted: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Gate {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

static GATE: Mutex<Weak<Gate>> = Mutex::new(Weak::new());

fn gate() -> std::sync::MutexGuard<'static, Weak<Gate>> {
    GATE.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Block(Arc<Gate>);

impl Block {
    pub fn start() -> Result<Self, DesktopError> {
        let mut known = gate();
        if let Some(gate) = known.upgrade() {
            if !gate.lifted.load(Ordering::Relaxed) {
                return Ok(Self(gate));
            }
        }
        let (jobs, inbox) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let lifted = Arc::new(AtomicBool::new(false));
        let flag = lifted.clone();
        let failed = |e: String| DesktopError::ActionFailed(format!("block the input: {e}"));
        let thread = std::thread::Builder::new()
            .name("input-block".into())
            .spawn(move || hold(&inbox, &ready, &flag))
            .map_err(|e| failed(e.to_string()))?;
        started.recv().map_err(|e| failed(e.to_string()))??;
        let fresh = Arc::new(Gate {
            jobs: Some(jobs),
            lifted,
            thread: Some(thread),
        });
        *known = Arc::downgrade(&fresh);
        Ok(Self(fresh))
    }

    pub fn holds(&self) -> bool {
        !self.0.lifted.load(Ordering::Relaxed)
    }
}

// WHY: while the input is blocked, Windows accepts it only from the thread that blocked it.
fn hold(
    inbox: &mpsc::Receiver<Job>,
    ready: &mpsc::Sender<Result<(), DesktopError>>,
    lifted: &AtomicBool,
) {
    // SAFETY: plain call; Windows gives the input back when this thread ends.
    if unsafe { BlockInput(1) } == 0 {
        let _ = ready.send(Err(DesktopError::PermissionDenied(
            "Windows lets only an administrator block the keyboard and mouse".into(),
        )));
        return;
    }
    let _ = ready.send(Ok(()));
    let mut looked = Instant::now();
    loop {
        match inbox.recv_timeout(LOOK_AT_THE_BLOCK) {
            Ok(job) => {
                let _ = job.answer.send(send_here(&job.inputs));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if looked.elapsed() < LOOK_AT_THE_BLOCK {
            continue;
        }
        looked = Instant::now();
        // WHY: blocking again works only when Ctrl+Alt+Del at that computer has lifted the block.
        // SAFETY: plain call, undone right below.
        if unsafe { BlockInput(1) } != 0 {
            lifted.store(true, Ordering::Relaxed);
            break;
        }
    }
    // SAFETY: plain call on the thread that blocked the input.
    unsafe { BlockInput(0) };
}

fn send(inputs: &[INPUT]) -> Result<(), DesktopError> {
    let through = gate().upgrade();
    if let Some(jobs) = through.as_ref().and_then(|gate| gate.jobs.as_ref()) {
        let (answer, answered) = mpsc::channel();
        let job = Job {
            inputs: inputs.to_vec(),
            answer,
        };
        if jobs.send(job).is_ok() {
            if let Ok(done) = answered.recv() {
                return done;
            }
        }
    }
    send_here(inputs)
}

fn send_here(inputs: &[INPUT]) -> Result<(), DesktopError> {
    step_in();
    // SAFETY: the pointer and length describe one live slice and cbSize is the size of its element.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        return Ok(());
    }
    tracing::debug!("SendInput: {}", std::io::Error::last_os_error());
    Err(DesktopError::PermissionDenied(
        "Windows blocked the input, usually because a protected window is in front".into(),
    ))
}

fn physical(button: Button, swapped: bool) -> Button {
    match button {
        Button::Left if swapped => Button::Right,
        Button::Right if swapped => Button::Left,
        other => other,
    }
}

fn owner(window: HWND) -> Option<u32> {
    let mut pid = 0u32;
    // SAFETY: read-only query of a window that may be null or gone; pid is a live local.
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    (pid != 0 && pid != std::process::id()).then_some(pid)
}

fn within_reach(answers: fn(u32) -> bool) -> bool {
    step_in();
    let _dpi = DpiScope::enter();
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: read-only queries of the front window and of the one under the pointer.
    let (front, under) = unsafe {
        let there = GetCursorPos(&mut at) != 0;
        let under = there.then(|| WindowFromPoint(at));
        (GetForegroundWindow(), under)
    };
    let front = owner(front);
    let under = under.and_then(owner).filter(|pid| Some(*pid) != front);
    front.into_iter().chain(under).any(answers)
}

// WHY: Windows drops input aimed at a program with more rights and still reports success.
pub fn ignored_by_the_front_window() -> bool {
    within_reach(process::stands_above)
}

pub fn administrator_in_front() -> bool {
    within_reach(process::runs_as_administrator)
}

// WHY: Windows lets only the process that produced the last input change the foreground window.
pub fn allow_foreground_change() {
    let _ = send(&[mouse(0, 0, 0, 0)]);
}

impl Backend {
    pub fn new() -> Result<Self, DesktopError> {
        Ok(Self { wheel: (0.0, 0.0) })
    }

    pub fn move_to(&mut self, x: f64, y: f64, _: Option<Button>) -> Result<(), DesktopError> {
        let _dpi = DpiScope::enter();
        // SAFETY: GetSystemMetrics only reads desktop metrics.
        let (left, top, width, height) = unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        };
        send(&[mouse(
            normalize(x.round() as i32, left, width),
            normalize(y.round() as i32, top, height),
            0,
            MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        )])
    }

    pub fn button(&mut self, button: Button, down: bool) -> Result<(), DesktopError> {
        // SAFETY: GetSystemMetrics only reads the mouse settings.
        let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
        let (flags, data) = match (physical(button, swapped), down) {
            (Button::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
            (Button::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
            (Button::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
            (Button::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
            (Button::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
            (Button::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
            (Button::Back, true) => (MOUSEEVENTF_XDOWN, XBUTTON1),
            (Button::Back, false) => (MOUSEEVENTF_XUP, XBUTTON1),
            (Button::Forward, true) => (MOUSEEVENTF_XDOWN, XBUTTON2),
            (Button::Forward, false) => (MOUSEEVENTF_XUP, XBUTTON2),
        };
        send(&[mouse(0, 0, i32::from(data), flags)])
    }

    pub fn wheel(&mut self, dx: f64, dy: f64) -> Result<(), DesktopError> {
        let vertical = wheel_units(&mut self.wheel.1, -dy);
        let horizontal = wheel_units(&mut self.wheel.0, dx);
        if vertical != 0 {
            send(&[mouse(0, 0, vertical, MOUSEEVENTF_WHEEL)])?;
        }
        if horizontal != 0 {
            send(&[mouse(0, 0, horizontal, MOUSEEVENTF_HWHEEL)])?;
        }
        Ok(())
    }

    pub fn key(&mut self, key: Key, down: bool) -> Result<(), DesktopError> {
        let up = if down { 0 } else { KEYEVENTF_KEYUP };
        let special = match key.code {
            "Pause" => Some((VK_PAUSE, 0)),
            "PrintScreen" => Some((VK_SNAPSHOT, KEYEVENTF_EXTENDEDKEY)),
            "NumLock" => Some((VK_NUMLOCK, KEYEVENTF_EXTENDEDKEY)),
            _ => None,
        };
        let input = match special {
            Some((vk, extended)) => {
                // SAFETY: MapVirtualKeyW is a pure lookup in the active keyboard layout.
                let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
                keyboard(vk, scan, up | extended)
            }
            None => {
                let extended = if key.scan & EXTENDED == EXTENDED {
                    KEYEVENTF_EXTENDEDKEY
                } else {
                    0
                };
                keyboard(0, key.scan & 0xFF, KEYEVENTF_SCANCODE | up | extended)
            }
        };
        send(&[input])
    }

    pub fn place_of(&self, c: char) -> Option<Place> {
        let layout = Layout::of_the_front_window();
        let (scan, shift) = layout.look_up(u16::try_from(u32::from(c)).ok()?)?;
        let needed: &[&str] = match shift {
            0 => &[],
            1 => &["ShiftLeft"],
            6 => &["AltRight"],
            7 => &["AltRight", "ShiftLeft"],
            _ => return None,
        };
        Some((keys::by_scan(scan)?, needed))
    }

    pub fn text(&mut self, text: &str) -> Result<(), DesktopError> {
        let layout = Layout::of_the_front_window();
        let mut inputs = Vec::with_capacity(TEXT_CHUNK + 4);
        for unit in text.encode_utf16() {
            let (scan, flags, shift) = match layout.key(unit) {
                Some((scan, shift)) => (scan, KEYEVENTF_SCANCODE, shift),
                None => (unit, KEYEVENTF_UNICODE, false),
            };
            if shift {
                inputs.push(keyboard(0, SHIFT, KEYEVENTF_SCANCODE));
            }
            inputs.push(keyboard(0, scan, flags));
            inputs.push(keyboard(0, scan, flags | KEYEVENTF_KEYUP));
            if shift {
                inputs.push(keyboard(0, SHIFT, KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP));
            }
            if inputs.len() >= TEXT_CHUNK {
                send(&inputs)?;
                inputs.clear();
            }
        }
        if inputs.is_empty() {
            Ok(())
        } else {
            send(&inputs)
        }
    }
}

struct Layout {
    handle: HKL,
    caps: bool,
}

impl Layout {
    fn of_the_front_window() -> Self {
        step_in();
        // SAFETY: read-only queries of the front window, its keyboard layout and Caps Lock.
        unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), std::ptr::null_mut());
            Self {
                handle: GetKeyboardLayout(thread),
                caps: GetKeyState(i32::from(VK_CAPITAL)) & 1 != 0,
            }
        }
    }

    fn key(&self, unit: u16) -> Option<(u16, bool)> {
        let c = char::from_u32(u32::from(unit))?;
        if c == ' ' {
            return keys::typed(c).map(|key| (key.scan, false));
        }
        if self.caps || !c.is_ascii_alphanumeric() {
            return None;
        }
        let (scan, shift) = self.look_up(unit)?;
        (shift <= 1).then_some((scan, shift == 1))
    }

    fn look_up(&self, unit: u16) -> Option<(u16, u8)> {
        if self.handle.is_null() {
            return None;
        }
        // SAFETY: both calls only look one character up in that layout.
        let (found, scan) = unsafe {
            let found = VkKeyScanExW(unit, self.handle);
            let vk = u32::from(found.to_le_bytes()[0]);
            (found, MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC, self.handle))
        };
        (found != -1 && scan != 0).then_some((scan as u16, found.to_le_bytes()[1]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_coordinates_land_on_the_same_pixel() {
        for (origin, size) in [(0, 1920), (-1920, 4480), (0, 2560), (0, 1366), (-7, 3841)] {
            for value in [origin, origin + 1, origin + size / 2, origin + size - 1] {
                let n = i64::from(normalize(value, origin, size));
                let back = n * i64::from(size) / 65_536 + i64::from(origin);
                assert_eq!(back, i64::from(value), "size {size} value {value}");
            }
        }
        assert_eq!(normalize(-50, 0, 100), 0);
        assert!(normalize(5000, 0, 100) <= 65_535);
    }

    #[test]
    fn swapped_buttons_are_swapped_back() {
        assert_eq!(physical(Button::Left, true), Button::Right);
        assert_eq!(physical(Button::Right, true), Button::Left);
        assert_eq!(physical(Button::Middle, true), Button::Middle);
        assert_eq!(physical(Button::Left, false), Button::Left);
    }

    #[test]
    fn the_wheel_keeps_what_does_not_fill_a_step() {
        let mut pending = 0.0;
        assert_eq!(wheel_units(&mut pending, 100.0), 120);
        assert_eq!(wheel_units(&mut pending, 10.0), 0);
        assert_eq!(wheel_units(&mut pending, 10.0), 0);
        assert_eq!(wheel_units(&mut pending, 15.0), 40);
        assert_eq!(wheel_units(&mut pending, -200.0), -200);
    }
}
