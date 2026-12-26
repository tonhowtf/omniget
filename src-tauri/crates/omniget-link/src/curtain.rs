use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use crate::error::{LinkError, Result};

#[cfg(any(windows, target_os = "macos"))]
const AGAIN: Duration = Duration::from_millis(100);

pub struct Curtain {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Curtain {
    pub fn close() -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready, started) = mpsc::channel();
        let flag = stop.clone();
        let thread = std::thread::Builder::new()
            .name("link-curtain".into())
            .spawn(move || platform::hold(&flag, &ready))?;
        let curtain = Self {
            stop,
            thread: Some(thread),
        };
        match started.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(curtain),
            Ok(Err(e)) => Err(e),
            Err(_) => Err(LinkError::Unsupported(crate::says::NOT_HIDDEN.into())),
        }
    }
}

impl Drop for Curtain {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

pub fn available() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

#[cfg(any(windows, test))]
fn leaves_the_picture(build: Option<&str>) -> bool {
    build
        .and_then(|b| b.trim().parse::<u32>().ok())
        .is_none_or(|b| b >= 19_041)
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{mpsc, AtomicBool, LinkError, Ordering, Result, AGAIN};

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGSetDisplayTransferByFormula(
            display: u32,
            red_min: f32,
            red_max: f32,
            red_gamma: f32,
            green_min: f32,
            green_max: f32,
            green_gamma: f32,
            blue_min: f32,
            blue_max: f32,
            blue_gamma: f32,
        ) -> i32;
        fn CGDisplayRestoreColorSyncSettings();
    }

    fn darken() -> bool {
        let mut displays = [0u32; 16];
        let mut count = 0u32;
        // SAFETY: the buffer holds 16 ids and `count` receives how many were written.
        let listed = unsafe { CGGetActiveDisplayList(16, displays.as_mut_ptr(), &mut count) };
        let found = displays.get(..count as usize).unwrap_or_default();
        listed == 0
            && !found.is_empty()
            && found.iter().all(|display| {
                // SAFETY: a plain call on a display id the system just returned.
                unsafe {
                    CGSetDisplayTransferByFormula(
                        *display, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0,
                    ) == 0
                }
            })
    }

    pub fn hold(stop: &AtomicBool, ready: &mpsc::Sender<Result<()>>) {
        if darken() {
            let _ = ready.send(Ok(()));
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(AGAIN);
                if !stop.load(Ordering::Relaxed) {
                    darken();
                }
            }
        } else {
            let _ = ready.send(Err(LinkError::Unsupported(
                "this Mac did not let the screen be hidden".into(),
            )));
        }
        // SAFETY: takes no arguments and only restores the color settings of the user.
        unsafe { CGDisplayRestoreColorSyncSettings() };
    }
}

#[cfg(windows)]
mod platform {
    use super::{mpsc, AtomicBool, LinkError, Ordering, Result, AGAIN};
    use omniget_core::core::desktop::screen::DpiScope;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetSystemMetrics,
        PeekMessageW, RegisterClassW, SetLayeredWindowAttributes, SetWindowDisplayAffinity,
        SetWindowPos, HWND_TOPMOST, LWA_ALPHA, MSG, PM_REMOVE, SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_NOACTIVATE, SWP_SHOWWINDOW,
        WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };

    // SAFETY: only called by the system with a live window of the class registered below.
    unsafe extern "system" fn keep(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(window, message, w, l)
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn hang() -> Option<HWND> {
        let class = wide("OmniGetCurtain");
        // SAFETY: the class name outlives both calls; the window belongs to this thread and is
        // destroyed here when it cannot be hidden from capture.
        unsafe {
            let module = GetModuleHandleW(std::ptr::null());
            let shape = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(keep),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: module,
                hIcon: std::ptr::null_mut(),
                hCursor: std::ptr::null_mut(),
                hbrBackground: GetStockObject(BLACK_BRUSH),
                lpszMenuName: std::ptr::null(),
                lpszClassName: class.as_ptr(),
            };
            RegisterClassW(&shape);
            let window = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module,
                std::ptr::null(),
            );
            if window.is_null() {
                return None;
            }
            let hidden = SetLayeredWindowAttributes(window, 0, 255, LWA_ALPHA) != 0
                && SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE) != 0;
            if !hidden {
                DestroyWindow(window);
                return None;
            }
            Some(window)
        }
    }

    fn cover(window: HWND) {
        // SAFETY: `window` is alive on this thread; the rest are plain numbers.
        unsafe {
            SetWindowPos(
                window,
                HWND_TOPMOST,
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }

    pub fn hold(stop: &AtomicBool, ready: &mpsc::Sender<Result<()>>) {
        let _dpi = DpiScope::enter();
        let build = sysinfo::System::kernel_version();
        let window = super::leaves_the_picture(build.as_deref())
            .then(hang)
            .flatten();
        let Some(window) = window else {
            let _ = ready.send(Err(LinkError::Unsupported(crate::says::OLD_WINDOWS.into())));
            return;
        };
        cover(window);
        let _ = ready.send(Ok(()));
        let mut covered = std::time::Instant::now();
        while !stop.load(Ordering::Relaxed) {
            // SAFETY: MSG is plain data the system fills; the loop only touches this thread.
            unsafe {
                let mut message: MSG = std::mem::zeroed();
                while PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&message);
                }
            }
            if covered.elapsed() > AGAIN {
                cover(window);
                covered = std::time::Instant::now();
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        // SAFETY: created on this thread and not destroyed before.
        unsafe { DestroyWindow(window) };
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::{mpsc, AtomicBool, LinkError, Result};

    pub fn hold(_: &AtomicBool, ready: &mpsc::Sender<Result<()>>) {
        let _ = ready.send(Err(LinkError::Unsupported(crate::says::CANNOT_HIDE.into())));
    }
}

#[cfg(test)]
mod tests {
    use super::leaves_the_picture;

    #[test]
    fn older_windows_would_send_a_black_picture() {
        assert!(!leaves_the_picture(Some("17763")));
        assert!(!leaves_the_picture(Some("19040")));
        assert!(leaves_the_picture(Some("19041")));
        assert!(leaves_the_picture(Some("26100")));
        assert!(leaves_the_picture(None));
    }
}
