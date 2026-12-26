use x11rb::connection::Connection;
use x11rb::protocol::randr::{ConnectionExt as _, Rotation, SetConfig};
use x11rb::protocol::xproto::{ConnectionExt as _, ImageFormat};
use x11rb::rust_connection::RustConnection;

use super::{Cursor, Display, Pixels, Size};
use crate::core::desktop::types::{DesktopError, Rect};

fn failed(error: impl std::fmt::Display) -> DesktopError {
    DesktopError::CaptureFailed(format!("X11 capture: {error}"))
}

const WAYLAND: &str =
    "this Linux session uses Wayland, which does not let apps show or control the screen";

pub fn wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

pub fn x11_only() -> Result<(), DesktopError> {
    if wayland() {
        return Err(DesktopError::UnsupportedPlatform(WAYLAND.into()));
    }
    Ok(())
}

pub fn connect() -> Result<(RustConnection, u32, (u16, u16)), DesktopError> {
    let (connection, screen) = x11rb::connect(None).map_err(|e| {
        DesktopError::UnsupportedPlatform(format!("this session has no X11 display to show: {e}"))
    })?;
    let root = &connection.setup().roots[screen];
    let (window, size) = (root.root, (root.width_in_pixels, root.height_in_pixels));
    Ok((connection, window, size))
}

fn display(name: String, area: (i16, i16, u16, u16), primary: bool, index: usize) -> Display {
    Display {
        index: index as u32,
        name,
        bounds: Rect {
            x: f64::from(area.0),
            y: f64::from(area.1),
            w: f64::from(area.2),
            h: f64::from(area.3),
        },
        width: u32::from(area.2),
        height: u32::from(area.3),
        scale: 1.0,
        primary,
        handle: index as u64,
    }
}

pub fn displays() -> Result<Vec<Display>, DesktopError> {
    x11_only()?;
    let (connection, root, size) = connect()?;
    let monitors = connection
        .randr_get_monitors(root, true)
        .ok()
        .and_then(|cookie| cookie.reply().ok())
        .map(|reply| reply.monitors)
        .unwrap_or_default();
    let mut found = Vec::new();
    for (index, monitor) in monitors.iter().enumerate() {
        let name = connection
            .get_atom_name(monitor.name)
            .ok()
            .and_then(|cookie| cookie.reply().ok())
            .map(|reply| String::from_utf8_lossy(&reply.name).into_owned())
            .unwrap_or_default();
        if monitor.width > 0 && monitor.height > 0 {
            found.push(display(
                name,
                (monitor.x, monitor.y, monitor.width, monitor.height),
                monitor.primary,
                index,
            ));
        }
    }
    if found.is_empty() {
        found.push(display(String::new(), (0, 0, size.0, size.1), true, 0));
    }
    Ok(found)
}

fn refused(error: impl std::fmt::Display) -> DesktopError {
    DesktopError::ActionFailed(format!("X11 resolution: {error}"))
}

struct Mode {
    id: u32,
    size: Size,
}

struct Output {
    connection: RustConnection,
    root: u32,
    stamp: u32,
    crtc: u32,
    others: Vec<u32>,
    mode: u32,
    modes: Vec<Mode>,
}

impl Output {
    fn of(display: &str) -> Result<Self, DesktopError> {
        x11_only()?;
        let (connection, root, _) = connect()?;
        let resources = connection
            .randr_get_screen_resources_current(root)
            .map_err(refused)?
            .reply()
            .map_err(refused)?;
        let stamp = resources.config_timestamp;
        for output in &resources.outputs {
            let about = connection
                .randr_get_output_info(*output, stamp)
                .map_err(refused)?
                .reply()
                .map_err(refused)?;
            if about.crtc == 0 || about.name != display.as_bytes() {
                continue;
            }
            let crtc = connection
                .randr_get_crtc_info(about.crtc, stamp)
                .map_err(refused)?
                .reply()
                .map_err(refused)?;
            let turned = crtc
                .rotation
                .intersects(Rotation::ROTATE90 | Rotation::ROTATE270);
            let modes = resources
                .modes
                .iter()
                .filter(|mode| about.modes.contains(&mode.id))
                .map(|mode| {
                    let (width, height) = (u32::from(mode.width), u32::from(mode.height));
                    let size = if turned {
                        Size {
                            width: height,
                            height: width,
                        }
                    } else {
                        Size { width, height }
                    };
                    Mode { id: mode.id, size }
                })
                .collect();
            return Ok(Self {
                root,
                stamp,
                crtc: about.crtc,
                others: resources
                    .crtcs
                    .iter()
                    .copied()
                    .filter(|other| *other != about.crtc)
                    .collect(),
                mode: crtc.mode,
                modes,
                connection,
            });
        }
        Err(DesktopError::UnsupportedPlatform(
            "this X11 screen has a fixed resolution".into(),
        ))
    }

    fn room(&self, x: i16, y: i16, size: Size) -> Result<(u16, u16), DesktopError> {
        let edge = |at: i16, side: u32| (i32::from(at).max(0) as u32).saturating_add(side);
        let mut room = (edge(x, size.width), edge(y, size.height));
        for other in &self.others {
            let area = self
                .connection
                .randr_get_crtc_info(*other, self.stamp)
                .map_err(refused)?
                .reply()
                .map_err(refused)?;
            if area.mode != 0 {
                room.0 = room.0.max(edge(area.x, u32::from(area.width)));
                room.1 = room.1.max(edge(area.y, u32::from(area.height)));
            }
        }
        let side = |side: u32| u16::try_from(side).map_err(refused);
        Ok((side(room.0)?, side(room.1)?))
    }

    fn make_room(&self, (width, height): (u16, u16)) -> Result<(), DesktopError> {
        let millimeters = |side: u16| (f64::from(side) * 25.4 / 96.0) as u32;
        self.connection
            .randr_set_screen_size(
                self.root,
                width,
                height,
                millimeters(width),
                millimeters(height),
            )
            .map_err(refused)?
            .check()
            .map_err(refused)
    }

    fn apply(&self, id: u32) -> Result<(), DesktopError> {
        let mode = self
            .modes
            .iter()
            .find(|mode| mode.id == id)
            .ok_or_else(|| refused("unknown mode"))?;
        let crtc = self
            .connection
            .randr_get_crtc_info(self.crtc, self.stamp)
            .map_err(refused)?
            .reply()
            .map_err(refused)?;
        let now = self
            .connection
            .get_geometry(self.root)
            .map_err(refused)?
            .reply()
            .map_err(refused)?;
        let room = self.room(crtc.x, crtc.y, mode.size)?;
        let both = (room.0.max(now.width), room.1.max(now.height));
        if both != (now.width, now.height) {
            self.make_room(both)?;
        }
        let answer = self
            .connection
            .randr_set_crtc_config(
                self.crtc,
                x11rb::CURRENT_TIME,
                self.stamp,
                crtc.x,
                crtc.y,
                mode.id,
                crtc.rotation,
                &crtc.outputs,
            )
            .map_err(refused)?
            .reply()
            .map_err(refused)?;
        if answer.status != SetConfig::SUCCESS {
            return Err(refused(format!("{:?}", answer.status)));
        }
        if room != both {
            self.make_room(room)?;
        }
        Ok(())
    }
}

pub fn sizes(display: &Display) -> Result<Vec<Size>, DesktopError> {
    let output = Output::of(&display.name)?;
    Ok(output.modes.iter().map(|mode| mode.size).collect())
}

pub struct Before {
    display: String,
    mode: u32,
}

impl Before {
    pub fn of(display: &Display) -> Result<Self, DesktopError> {
        Ok(Self {
            mode: Output::of(&display.name)?.mode,
            display: display.name.clone(),
        })
    }

    pub fn is_of(&self, display: &Display) -> bool {
        self.display == display.name
    }

    pub fn change(&self, size: Size) -> Result<(), DesktopError> {
        let output = Output::of(&self.display)?;
        let same = |id: u32| {
            output
                .modes
                .iter()
                .any(|mode| mode.id == id && mode.size == size)
        };
        let id = if same(self.mode) {
            self.mode
        } else {
            output
                .modes
                .iter()
                .find(|mode| mode.size == size)
                .ok_or_else(|| refused("the screen does not offer this size"))?
                .id
        };
        output.apply(id)
    }

    pub fn restore(&self) {
        if let Err(e) = Output::of(&self.display).and_then(|output| output.apply(self.mode)) {
            tracing::warn!("[desktop] {e}");
        }
    }
}

pub struct Grabber {
    connection: RustConnection,
    root: u32,
    area: (i16, i16, u16, u16),
    size: (u32, u32),
}

impl Grabber {
    pub fn new(display: &Display, size: (u32, u32)) -> Result<Self, DesktopError> {
        let (connection, root, _) = connect()?;
        Ok(Self {
            connection,
            root,
            area: (
                display.bounds.x as i16,
                display.bounds.y as i16,
                display.width as u16,
                display.height as u16,
            ),
            size,
        })
    }

    pub fn grab(&mut self, into: &mut Pixels) -> Result<(), DesktopError> {
        let (x, y, w, h) = self.area;
        let reply = self
            .connection
            .get_image(ImageFormat::Z_PIXMAP, self.root, x, y, w, h, u32::MAX)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        let source_stride = usize::from(w) * 4;
        if reply.data.len() < source_stride * usize::from(h) {
            return Err(DesktopError::UnsupportedPlatform(
                "only 32-bit X11 screens can be shown".into(),
            ));
        }
        if self.size == (u32::from(w), u32::from(h)) {
            into.width = self.size.0;
            into.height = self.size.1;
            into.stride = source_stride;
            into.bgra = reply.data;
            return Ok(());
        }
        shrink(
            &reply.data,
            source_stride,
            (u32::from(w), u32::from(h)),
            self.size,
            into,
        );
        Ok(())
    }
}

fn shrink(source: &[u8], stride: usize, from: (u32, u32), to: (u32, u32), into: &mut Pixels) {
    into.width = to.0;
    into.height = to.1;
    into.stride = to.0 as usize * 4;
    into.bgra.clear();
    into.bgra.reserve(into.stride * to.1 as usize);
    for y in 0..to.1 {
        let row = (u64::from(y) * u64::from(from.1) / u64::from(to.1)) as usize * stride;
        for x in 0..to.0 {
            let at = row + (u64::from(x) * u64::from(from.0) / u64::from(to.0)) as usize * 4;
            into.bgra.extend_from_slice(&source[at..at + 4]);
        }
    }
}

pub fn grab_rect(bounds: Rect) -> Result<Pixels, DesktopError> {
    let (connection, root, size) = connect()?;
    let inside = |at: f64, limit: u16| at.round().clamp(0.0, f64::from(limit));
    let (left, top) = (inside(bounds.x, size.0), inside(bounds.y, size.1));
    let (w, h) = (
        inside(bounds.x + bounds.w, size.0) - left,
        inside(bounds.y + bounds.h, size.1) - top,
    );
    if w < 1.0 || h < 1.0 {
        return Err(DesktopError::CaptureFailed(
            "that window is outside the screen".into(),
        ));
    }
    let mut pixels = Pixels::default();
    Grabber {
        connection,
        root,
        area: (left as i16, top as i16, w as u16, h as u16),
        size: (w as u32, h as u32),
    }
    .grab(&mut pixels)?;
    Ok(pixels)
}

pub fn cursor() -> Option<Cursor> {
    let (connection, root, _) = connect().ok()?;
    let reply = connection.query_pointer(root).ok()?.reply().ok()?;
    Some(Cursor {
        x: f64::from(reply.root_x),
        y: f64::from(reply.root_y),
        shape: "default".into(),
    })
}

pub fn protected_desktop() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shrinking_keeps_the_corners() {
        let mut source = vec![0u8; 4 * 4 * 4];
        source[0] = 10;
        source[(2 * 4 + 2) * 4] = 20;
        let mut out = Pixels::default();
        shrink(&source, 16, (4, 4), (2, 2), &mut out);
        assert_eq!(out.bgra.len(), 16);
        assert_eq!(out.bgra[0], 10);
        assert_eq!(out.bgra[12], 20);
    }
}
