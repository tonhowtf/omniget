mod uia;

use std::collections::HashMap;
use std::mem::size_of;
use std::time::{Duration, Instant};

use sysinfo::System;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, IsIconic, SetForegroundWindow, ShowWindowAsync, SW_RESTORE,
};

use super::input::{modifiers_from_names, Button, Injector};
use super::refs::{format_ref, ElementLocator, SnapshotRegistry};
use super::screen::{self, DpiScope};
use super::types::{
    ActRequest, ActResult, ActionMode, AppInfo, DesktopAction, DesktopError, ElementNode,
    PermissionsStatus, Rect, ScreenshotRequest, ScreenshotResult, SnapshotRequest,
    SnapshotResponse, WindowInfo,
};

const FOCUS_WAIT: Duration = Duration::from_millis(400);

pub fn permissions() -> PermissionsStatus {
    PermissionsStatus {
        os: "windows".into(),
        accessibility: true,
        screen_recording: true,
        guide: vec![
            "Windows UI Automation works by default for non-elevated apps; run OmniGet elevated only if you need to control Administrator windows".into(),
        ],
    }
}

fn cloaked(hwnd: HWND) -> bool {
    let mut state = 0u32;
    // SAFETY: the pointer and size describe a live u32, the type of this attribute.
    let status = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut state as *mut u32).cast(),
            size_of::<u32>() as u32,
        )
    };
    status >= 0 && state != 0
}

fn frame_of(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: both calls write one RECT through a live pointer; IsIconic only reads window state.
    unsafe {
        let status = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut r as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        );
        if status < 0 || IsIconic(hwnd) != 0 {
            (GetWindowRect(hwnd, &mut r) != 0).then_some(r)
        } else {
            Some(r)
        }
    }
}

pub fn list_windows() -> Result<Vec<WindowInfo>, DesktopError> {
    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::LPARAM;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
        IsWindowVisible,
    };

    let _dpi = DpiScope::enter();

    struct Collect {
        fg: HWND,
        items: Vec<(u64, u32, String, Rect, bool, bool)>,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        // SAFETY: lparam points to Collect live on the stack of list_windows for the duration of EnumWindows.
        let ctx = unsafe { &mut *(lparam as *mut Collect) };
        // SAFETY: Win32 window inspection calls on an HWND passed by EnumWindows.
        unsafe {
            if IsWindowVisible(hwnd) == 0 || cloaked(hwnd) {
                return 1;
            }
            let len = GetWindowTextLengthW(hwnd);
            if len <= 0 {
                return 1;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let got = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if got <= 0 {
                return 1;
            }
            let title = String::from_utf16_lossy(&buf[..got as usize]);
            if title == "Program Manager" {
                return 1;
            }
            let Some(r) = frame_of(hwnd) else {
                return 1;
            };
            let w = (r.right - r.left) as f64;
            let h = (r.bottom - r.top) as f64;
            if w < 20.0 || h < 20.0 {
                return 1;
            }
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == 0 {
                return 1;
            }
            ctx.items.push((
                hwnd as usize as u64,
                pid,
                title,
                Rect {
                    x: r.left as f64,
                    y: r.top as f64,
                    w,
                    h,
                },
                hwnd == ctx.fg,
                IsIconic(hwnd) == 0,
            ));
        }
        1
    }

    // SAFETY: GetForegroundWindow is read-only.
    let fg = unsafe { GetForegroundWindow() };
    let mut collect = Collect {
        fg,
        items: Vec::new(),
    };
    // SAFETY: callback only accesses collect while EnumWindows executes synchronously on this thread.
    unsafe {
        EnumWindows(Some(callback), (&mut collect as *mut Collect) as LPARAM);
    }

    let mut sys = System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    let windows = collect
        .items
        .into_iter()
        .map(|(id, pid, title, bounds, focused, on_screen)| {
            let app = sys
                .process(sysinfo::Pid::from_u32(pid))
                .map(|p| p.name().to_string_lossy().into_owned())
                .unwrap_or_else(|| format!("pid:{pid}"));
            WindowInfo {
                id,
                pid,
                app,
                title,
                bounds,
                on_screen,
                focused,
            }
        })
        .collect();
    Ok(windows)
}

pub fn list_apps() -> Result<Vec<AppInfo>, DesktopError> {
    let windows = list_windows()?;
    let mut by_pid: HashMap<u32, AppInfo> = HashMap::new();
    for w in windows {
        let entry = by_pid.entry(w.pid).or_insert_with(|| AppInfo {
            pid: w.pid,
            name: w.app.clone(),
            bundle_id: None,
            frontmost: w.focused,
            windows: 0,
        });
        if w.focused {
            entry.frontmost = true;
        }
        entry.windows += 1;
    }
    let mut apps: Vec<AppInfo> = by_pid.into_values().collect();
    apps.sort_by(|a, b| {
        b.frontmost
            .cmp(&a.frontmost)
            .then_with(|| a.name.cmp(&b.name))
    });
    Ok(apps)
}

fn resolve_window(
    app: Option<&str>,
    pid: Option<u32>,
    window_id: Option<u64>,
) -> Result<WindowInfo, DesktopError> {
    super::pick_window(list_windows()?, app, pid, window_id)
}

pub fn snapshot(
    req: &SnapshotRequest,
    reg: &SnapshotRegistry,
) -> Result<SnapshotResponse, DesktopError> {
    let start = Instant::now();
    let _dpi = DpiScope::enter();
    let win = resolve_window(req.app.as_deref(), req.pid, req.window_id)?;
    let scan = uia::Session::open()?.scan(
        win.id,
        &uia::Limits {
            max_depth: req.max_depth.clamp(1, 16),
            max_nodes: req.max_nodes.clamp(1, 400),
            interactive_only: req.interactive_only,
            query: req.query.as_deref().unwrap_or(""),
        },
    )?;

    let mut locators = Vec::with_capacity(scan.found.len());
    let mut nodes = Vec::with_capacity(scan.found.len());
    for item in scan.found {
        locators.push(ElementLocator {
            pid: win.pid,
            window_index: 0,
            window_id: Some(win.id),
            path: item.path,
            role: item.role.into(),
            title: item.title.clone(),
            bounds: item.bounds,
            actions: item.actions.clone(),
        });
        nodes.push(ElementNode {
            ref_id: String::new(),
            role: item.role.into(),
            title: item.title,
            value: item.value,
            description: None,
            enabled: item.enabled,
            focused: item.focused,
            actions: item.actions,
            bounds: item.bounds,
            depth: item.depth,
        });
    }

    let snapshot_id = reg.insert(locators);
    for (idx, node) in nodes.iter_mut().enumerate() {
        node.ref_id = format_ref(&snapshot_id, idx);
    }

    Ok(SnapshotResponse {
        snapshot_id,
        app: win.app,
        pid: win.pid,
        window_id: Some(win.id),
        window_title: Some(win.title),
        bounds: Some(win.bounds),
        elements: nodes,
        total_scanned: scan.scanned,
        truncated: scan.truncated,
        elapsed_ms: start.elapsed().as_millis() as u64,
        untrusted: true,
    })
}

fn bring_to_front(window: u64) -> bool {
    let hwnd = window as usize as HWND;
    // SAFETY: the calls accept any handle value and report failure for windows that are gone.
    unsafe {
        if GetForegroundWindow() == hwnd {
            return true;
        }
        if IsIconic(hwnd) != 0 {
            ShowWindowAsync(hwnd, SW_RESTORE);
        }
        super::input::allow_foreground_change();
        SetForegroundWindow(hwnd);
    }
    let started = Instant::now();
    while started.elapsed() < FOCUS_WAIT {
        // SAFETY: GetForegroundWindow is read-only.
        if unsafe { GetForegroundWindow() } == hwnd {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

struct Target {
    locator: Option<ElementLocator>,
    window: Option<u64>,
}

impl Target {
    fn resolve(req: &ActRequest, reg: &SnapshotRegistry) -> Result<Self, DesktopError> {
        let locator = req
            .target_ref
            .as_deref()
            .map(|r| reg.resolve(r))
            .transpose()?;
        let asked = req.app.is_some() || req.pid.is_some() || req.window_id.is_some();
        let window = match locator.as_ref().and_then(|l| l.window_id) {
            Some(id) => Some(id),
            None if asked => Some(resolve_window(req.app.as_deref(), req.pid, req.window_id)?.id),
            None => None,
        };
        Ok(Self { locator, window })
    }

    fn front(&self) -> Result<(), DesktopError> {
        match self.window {
            Some(id) if !bring_to_front(id) => Err(DesktopError::ActionFailed(
                "Windows did not let the target window come to the front".into(),
            )),
            _ => Ok(()),
        }
    }
}

pub fn act(req: &ActRequest, reg: &SnapshotRegistry) -> Result<ActResult, DesktopError> {
    let start = Instant::now();
    let _dpi = DpiScope::enter();
    let target = Target::resolve(req, reg)?;
    let mut warning = None;
    let delivery = match req.action {
        DesktopAction::Focus | DesktopAction::Raise => {
            let window = match target.window {
                Some(id) => id,
                None => resolve_window(None, None, None)?.id,
            };
            if !bring_to_front(window) {
                return Err(DesktopError::ActionFailed(
                    "Windows did not let the target window come to the front".into(),
                ));
            }
            if let Some(locator) = &target.locator {
                let session = uia::Session::open()?;
                uia::focus(&session.find(locator)?);
            }
            "uia_background"
        }
        DesktopAction::Click | DesktopAction::DoubleClick | DesktopAction::RightClick => {
            click(req, &target, &mut warning)?
        }
        DesktopAction::SetValue => set_value(req, &target)?,
        DesktopAction::Type => {
            let text = required_text(req)?;
            if req.mode == ActionMode::Background {
                return Err(DesktopError::ActionUnsupported(
                    "Windows types into the window in front; use set_value to change a field in background".into(),
                ));
            }
            target.front()?;
            if let Some(locator) = &target.locator {
                let session = uia::Session::open()?;
                uia::focus(&session.find(locator)?);
            }
            hands()?.text(text)?;
            "synthetic_input"
        }
        DesktopAction::Press => {
            let name = req
                .key
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("key is required".into()))?;
            let modifiers = modifiers_from_names(&req.modifiers)?;
            target.front()?;
            hands()?.press(&modifiers, name)?;
            "synthetic_input"
        }
        DesktopAction::Scroll => {
            target.front()?;
            let mut injector = hands()?;
            if let Some((x, y)) = pointer(req, &target)? {
                injector.move_to(x, y)?;
            }
            let dy = req.delta_y.unwrap_or(-240.0).clamp(-4000.0, 4000.0);
            let dx = req.delta_x.unwrap_or(0.0).clamp(-4000.0, 4000.0);
            injector.wheel(-dx, -dy)?;
            "synthetic_input"
        }
    };

    Ok(ActResult {
        ok: true,
        delivery: delivery.into(),
        ref_id: req.target_ref.clone(),
        elapsed_ms: start.elapsed().as_millis() as u64,
        warning,
    })
}

fn hands() -> Result<Injector, DesktopError> {
    if super::input::ignored_by_the_front_window() {
        return Err(DesktopError::PermissionDenied(
            "the window in front runs as administrator and ignores input from OmniGet; open OmniGet as administrator on that computer or use another window".into(),
        ));
    }
    Injector::new()
}

fn required_text(req: &ActRequest) -> Result<&str, DesktopError> {
    req.text
        .as_deref()
        .ok_or_else(|| DesktopError::InvalidInput("text is required".into()))
}

fn pointer(req: &ActRequest, target: &Target) -> Result<Option<(f64, f64)>, DesktopError> {
    if let (Some(x), Some(y)) = (req.x, req.y) {
        return Ok(Some((x, y)));
    }
    if let Some(locator) = &target.locator {
        let session = uia::Session::open()?;
        let element = session.find(locator)?;
        return Ok(uia::bounds(&element).or(locator.bounds).map(|b| b.center()));
    }
    let Some(id) = target.window else {
        return Ok(None);
    };
    Ok(Some(resolve_window(None, None, Some(id))?.bounds.center()))
}

fn click(
    req: &ActRequest,
    target: &Target,
    warning: &mut Option<String>,
) -> Result<&'static str, DesktopError> {
    if req.action == DesktopAction::Click && req.mode != ActionMode::Input {
        if let Some(locator) = &target.locator {
            let session = uia::Session::open()?;
            match uia::invoke(&session.find(locator)?) {
                uia::Invoked::Done => return Ok("uia_background"),
                uia::Invoked::Unconfirmed => {
                    *warning = Some(
                        "the app took too long to confirm; check the screen before repeating"
                            .into(),
                    );
                    return Ok("uia_background");
                }
                uia::Invoked::Unsupported => {}
            }
        }
    }
    if req.mode == ActionMode::Background {
        return Err(DesktopError::ActionUnsupported(
            "this element has no background action; retry with mode=auto or mode=input".into(),
        ));
    }
    target.front()?;
    let explicit = req.x.is_some() && req.y.is_some();
    if !explicit && target.locator.is_none() {
        return Err(DesktopError::InvalidInput(
            "click needs ref with bounds or x/y".into(),
        ));
    }
    let (x, y) = pointer(req, target)?
        .ok_or_else(|| DesktopError::InvalidInput("click needs ref with bounds or x/y".into()))?;
    let mut injector = hands()?;
    injector.move_to(x, y)?;
    match req.action {
        DesktopAction::RightClick => injector.click(Button::Right, 1)?,
        DesktopAction::DoubleClick => injector.click(Button::Left, 2)?,
        _ => injector.click(Button::Left, 1)?,
    }
    Ok("synthetic_input")
}

fn set_value(req: &ActRequest, target: &Target) -> Result<&'static str, DesktopError> {
    let text = required_text(req)?;
    let locator = target
        .locator
        .as_ref()
        .ok_or_else(|| DesktopError::InvalidInput("ref is required for set_value".into()))?;
    let session = uia::Session::open()?;
    let element = session.find(locator)?;
    if uia::set_value(&element, text) {
        return Ok("uia_background");
    }
    if req.mode == ActionMode::Background {
        return Err(DesktopError::ActionUnsupported(
            "this element does not accept a value in background".into(),
        ));
    }
    target.front()?;
    if !uia::focus(&element) {
        return Err(DesktopError::ActionUnsupported(
            "this element can be neither changed nor focused".into(),
        ));
    }
    let mut injector = hands()?;
    injector.press(&modifiers_from_names(&["ctrl".into()])?, "a")?;
    injector.text(text)?;
    Ok("synthetic_input")
}

pub fn screenshot(
    req: &ScreenshotRequest,
    reg: &SnapshotRegistry,
) -> Result<ScreenshotResult, DesktopError> {
    let start = Instant::now();
    let _dpi = DpiScope::enter();
    let win = if req.window_id.is_some() || req.app.is_some() || req.pid.is_some() {
        Some(resolve_window(req.app.as_deref(), req.pid, req.window_id)?)
    } else {
        None
    };
    let pixels = match &win {
        Some(w) => screen::grab_rect(w.bounds)?,
        None => {
            let displays = screen::displays()?;
            screen::grab_once(&displays[0])?
        }
    };
    super::finish_screenshot(req, reg, pixels.to_image(), win.as_ref(), start)
}
