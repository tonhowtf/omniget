use std::collections::HashMap;
use std::time::{Duration, Instant};

use x11rb::connection::Connection as _;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, GetPropertyReply, MapState,
};
use x11rb::rust_connection::RustConnection;

use super::input::{modifiers_from_names, Button, Injector};
use super::refs::SnapshotRegistry;
use super::screen;
use super::types::{
    ActRequest, ActResult, ActionMode, AppInfo, DesktopAction, DesktopError, PermissionsStatus,
    Rect, ScreenshotRequest, ScreenshotResult, SnapshotRequest, SnapshotResponse, WindowInfo,
};
use crate::core::clitools::exec::which;

const FRONT_WAIT: Duration = Duration::from_millis(600);
const PAGER: u32 = 2;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_WM_NAME,
        _NET_WM_PID,
    }
}

fn failed(error: impl std::fmt::Display) -> DesktopError {
    DesktopError::ActionFailed(format!("X11: {error}"))
}

struct Desk {
    connection: RustConnection,
    root: u32,
    atoms: Atoms,
}

impl Desk {
    fn open() -> Result<Self, DesktopError> {
        let (connection, root, _) = screen::x11()?;
        let atoms = Atoms::new(&connection)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        Ok(Self {
            connection,
            root,
            atoms,
        })
    }

    fn property(&self, window: u32, name: Atom) -> Option<GetPropertyReply> {
        self.connection
            .get_property(false, window, name, AtomEnum::ANY, 0, 1024)
            .ok()?
            .reply()
            .ok()
    }

    fn numbers(&self, window: u32, name: Atom) -> Vec<u32> {
        self.property(window, name)
            .and_then(|p| Some(p.value32()?.collect()))
            .unwrap_or_default()
    }

    fn text(&self, window: u32, name: Atom) -> String {
        self.property(window, name)
            .map(|p| String::from_utf8_lossy(&p.value).into_owned())
            .unwrap_or_default()
    }

    fn active(&self) -> Option<u32> {
        let found = self.numbers(self.root, self.atoms._NET_ACTIVE_WINDOW);
        found.first().copied().filter(|id| *id != 0)
    }

    fn windows(&self) -> Vec<WindowInfo> {
        let active = self.active();
        self.numbers(self.root, self.atoms._NET_CLIENT_LIST)
            .into_iter()
            .filter_map(|id| self.describe(id, active))
            .collect()
    }

    fn describe(&self, id: u32, active: Option<u32>) -> Option<WindowInfo> {
        let x11 = &self.connection;
        let size = x11.get_geometry(id).ok()?.reply().ok()?;
        let corner = x11.translate_coordinates(id, self.root, 0, 0).ok()?;
        let corner = corner.reply().ok()?;
        let state = x11.get_window_attributes(id).ok()?.reply().ok()?;
        let class = self.text(id, AtomEnum::WM_CLASS.into());
        let title = Some(self.text(id, self.atoms._NET_WM_NAME))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| self.text(id, AtomEnum::WM_NAME.into()));
        let pid = self.numbers(id, self.atoms._NET_WM_PID);
        Some(WindowInfo {
            id: id.into(),
            pid: pid.first().copied().unwrap_or(0),
            app: class
                .rsplit('\0')
                .find(|part| !part.is_empty())
                .unwrap_or_default()
                .to_string(),
            title,
            bounds: Rect {
                x: corner.dst_x.into(),
                y: corner.dst_y.into(),
                w: size.width.into(),
                h: size.height.into(),
            },
            on_screen: state.map_state == MapState::VIEWABLE,
            focused: active == Some(id),
        })
    }

    fn front(&self, window: &WindowInfo) -> Result<(), DesktopError> {
        let id = window.id as u32;
        let ask = ClientMessageEvent::new(
            32,
            id,
            self.atoms._NET_ACTIVE_WINDOW,
            [PAGER, x11rb::CURRENT_TIME, 0, 0, 0],
        );
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                ask,
            )
            .map_err(failed)?;
        self.connection.flush().map_err(failed)?;
        let asked = Instant::now();
        while self.active() != Some(id) {
            if asked.elapsed() > FRONT_WAIT {
                return Err(DesktopError::ActionFailed(
                    "the desktop did not bring the target window to the front".into(),
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }
}

pub fn permissions() -> PermissionsStatus {
    let own = screen::displays();
    let grim = screen::wayland() && which("grim").is_some();
    let mut guide = Vec::new();
    if let Err(e) = &own {
        guide.push(e.to_string());
        if screen::wayland() && !grim {
            guide.push("Install grim for screenshots on Wayland".into());
        }
    }
    PermissionsStatus {
        os: "linux".into(),
        accessibility: own.is_ok(),
        screen_recording: own.is_ok() || grim,
        guide,
    }
}

pub fn list_windows() -> Result<Vec<WindowInfo>, DesktopError> {
    Ok(Desk::open()?.windows())
}

pub fn list_apps() -> Result<Vec<AppInfo>, DesktopError> {
    let mut by_pid: HashMap<u32, AppInfo> = HashMap::new();
    for w in list_windows()? {
        let entry = by_pid.entry(w.pid).or_insert_with(|| AppInfo {
            pid: w.pid,
            name: w.app.clone(),
            bundle_id: None,
            frontmost: false,
            windows: 0,
        });
        entry.frontmost |= w.focused;
        entry.windows += 1;
    }
    Ok(by_pid.into_values().collect())
}

pub fn snapshot(
    _req: &SnapshotRequest,
    _reg: &SnapshotRegistry,
) -> Result<SnapshotResponse, DesktopError> {
    Err(DesktopError::UnsupportedPlatform(
        "Linux AT-SPI2 snapshot is not yet implemented; use op=windows, op=screenshot, or peer_exec"
            .into(),
    ))
}

fn asks_for_a_window(app: Option<&str>, pid: Option<u32>, window_id: Option<u64>) -> bool {
    app.is_some() || pid.is_some() || window_id.is_some()
}

pub fn act(req: &ActRequest, _: &SnapshotRegistry) -> Result<ActResult, DesktopError> {
    let start = Instant::now();
    let only_focus = matches!(req.action, DesktopAction::Focus | DesktopAction::Raise);
    if req.mode == ActionMode::Background && !only_focus {
        return Err(DesktopError::ActionUnsupported(
            "Linux has no background actions; retry with mode=auto or mode=input".into(),
        ));
    }
    let mut hands = Injector::new()?;
    let mut window = None;
    if only_focus || asks_for_a_window(req.app.as_deref(), req.pid, req.window_id) {
        let desk = Desk::open()?;
        let target =
            super::pick_window(desk.windows(), req.app.as_deref(), req.pid, req.window_id)?;
        desk.front(&target)?;
        window = Some(target);
    }
    let point = req.x.zip(req.y);
    match req.action {
        DesktopAction::Focus | DesktopAction::Raise => {}
        DesktopAction::Click | DesktopAction::DoubleClick | DesktopAction::RightClick => {
            let (x, y) = point.ok_or_else(|| {
                DesktopError::InvalidInput("x and y are required on Linux".into())
            })?;
            hands.move_to(x, y)?;
            match req.action {
                DesktopAction::RightClick => hands.click(Button::Right, 1)?,
                DesktopAction::DoubleClick => hands.click(Button::Left, 2)?,
                _ => hands.click(Button::Left, 1)?,
            }
        }
        DesktopAction::Type | DesktopAction::SetValue => {
            let text = req
                .text
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("text is required".into()))?;
            if req.action == DesktopAction::SetValue {
                hands.press(&modifiers_from_names(&["ctrl".into()])?, "a")?;
            }
            hands.text(text)?;
        }
        DesktopAction::Press => {
            let name = req
                .key
                .as_deref()
                .ok_or_else(|| DesktopError::InvalidInput("key is required".into()))?;
            hands.press(&modifiers_from_names(&req.modifiers)?, name)?;
        }
        DesktopAction::Scroll => {
            if let Some((x, y)) = point.or(window.map(|w| w.bounds.center())) {
                hands.move_to(x, y)?;
            }
            hands.wheel(
                -req.delta_x.unwrap_or(0.0).clamp(-4000.0, 4000.0),
                -req.delta_y.unwrap_or(-240.0).clamp(-4000.0, 4000.0),
            )?;
        }
    }
    Ok(ActResult {
        ok: true,
        delivery: if only_focus {
            "window_manager"
        } else {
            "synthetic_input"
        }
        .into(),
        ref_id: req.target_ref.clone(),
        elapsed_ms: start.elapsed().as_millis() as u64,
        warning: None,
    })
}

pub fn screenshot(
    req: &ScreenshotRequest,
    reg: &SnapshotRegistry,
) -> Result<ScreenshotResult, DesktopError> {
    let start = Instant::now();
    if screen::wayland() {
        return super::finish_screenshot(req, reg, wayland_picture()?, None, start);
    }
    let window = asks_for_a_window(req.app.as_deref(), req.pid, req.window_id)
        .then(|| super::pick_window(list_windows()?, req.app.as_deref(), req.pid, req.window_id))
        .transpose()?;
    let pixels = match &window {
        Some(w) => screen::grab_rect(w.bounds)?,
        None => screen::grab_once(&screen::displays()?[0])?,
    };
    super::finish_screenshot(req, reg, pixels.to_image(), window.as_ref(), start)
}

fn wayland_picture() -> Result<image::DynamicImage, DesktopError> {
    let grim = which("grim").ok_or_else(|| {
        DesktopError::CaptureFailed("install grim for screenshots on Wayland".into())
    })?;
    let out = crate::core::process::std_command(grim)
        .args(["-t", "png", "-"])
        .output()
        .map_err(|e| DesktopError::CaptureFailed(e.to_string()))?;
    image::load_from_memory(&out.stdout)
        .map_err(|_| DesktopError::CaptureFailed("this desktop did not let grim see it".into()))
}
