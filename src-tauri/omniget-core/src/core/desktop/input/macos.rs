use std::ffi::c_void;
use std::time::{Duration, Instant};

use super::{Button, Key, Place};
use crate::core::desktop::keys;
use crate::core::desktop::types::DesktopError;

const SOURCE_HID: i32 = 1;
const TAP_HID: u32 = 0;
const FIELD_CLICK_STATE: u32 = 1;
const FIELD_BUTTON_NUMBER: u32 = 3;
const FIELD_DELTA_X: u32 = 4;
const FIELD_DELTA_Y: u32 = 5;
const UNIT_PIXEL: u32 = 0;
const MOVED: u32 = 5;
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_SLOP: f64 = 6.0;
const TEXT_CHUNK: usize = 20;

const FLAG_CAPS: u64 = 1 << 16;
const FLAG_SHIFT: u64 = 1 << 17;
const FLAG_CONTROL: u64 = 1 << 18;
const FLAG_ALTERNATE: u64 = 1 << 19;
const FLAG_COMMAND: u64 = 1 << 20;
const FLAG_NUMPAD: u64 = 1 << 21;
const FLAG_FUNCTION: u64 = 1 << 23;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Point {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceCreate(state: i32) -> *const c_void;
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventGetLocation(event: *const c_void) -> Point;
    fn CGEventCreateMouseEvent(
        source: *const c_void,
        kind: u32,
        position: Point,
        button: u32,
    ) -> *const c_void;
    fn CGEventCreateKeyboardEvent(
        source: *const c_void,
        virtual_key: u16,
        down: bool,
    ) -> *const c_void;
    fn CGEventCreateScrollWheelEvent2(
        source: *const c_void,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> *const c_void;
    fn CGEventKeyboardSetUnicodeString(event: *const c_void, length: usize, units: *const u16);
    fn CGEventSetFlags(event: *const c_void, flags: u64);
    fn CGEventSetIntegerValueField(event: *const c_void, field: u32, value: i64);
    fn CGEventPost(tap: u32, event: *const c_void);
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(object: *const c_void);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

struct Owned(*const c_void);

// SAFETY: CGEventSource is an immutable CoreFoundation object that may be released from any thread.
unsafe impl Send for Owned {}

impl Owned {
    fn new(pointer: *const c_void) -> Result<Self, DesktopError> {
        if pointer.is_null() {
            return Err(DesktopError::ActionFailed(
                "macOS refused to create an input event".into(),
            ));
        }
        Ok(Self(pointer))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a CoreFoundation Create function and is released once.
        unsafe { CFRelease(self.0) }
    }
}

struct Click {
    at: Instant,
    button: Button,
    point: Point,
    count: i64,
}

pub struct Backend {
    source: Owned,
    point: Point,
    flags: u64,
    click: Option<Click>,
    wheel: (f64, f64),
}

fn modifier_flag(code: &str) -> u64 {
    match code {
        "ShiftLeft" | "ShiftRight" => FLAG_SHIFT,
        "ControlLeft" | "ControlRight" => FLAG_CONTROL,
        "AltLeft" | "AltRight" => FLAG_ALTERNATE,
        "MetaLeft" | "MetaRight" => FLAG_COMMAND,
        "CapsLock" => FLAG_CAPS,
        _ => 0,
    }
}

fn implied_flags(code: &str) -> u64 {
    match code {
        "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight" => FLAG_NUMPAD | FLAG_FUNCTION,
        "Home" | "End" | "PageUp" | "PageDown" | "Delete" | "Insert" => FLAG_FUNCTION,
        _ if code.starts_with("Numpad") => FLAG_NUMPAD,
        _ if code.starts_with('F') && code[1..].bytes().all(|b| b.is_ascii_digit()) => {
            FLAG_FUNCTION
        }
        _ => 0,
    }
}

fn button_events(button: Button) -> (u32, u32, u32, u32) {
    match button {
        Button::Left => (1, 2, 6, 0),
        Button::Right => (3, 4, 7, 1),
        Button::Middle => (25, 26, 27, 2),
        Button::Back => (25, 26, 27, 3),
        Button::Forward => (25, 26, 27, 4),
    }
}

fn click_count(last: Option<&Click>, now: Instant, button: Button, point: Point) -> i64 {
    match last {
        Some(c)
            if c.button == button
                && now.duration_since(c.at) <= DOUBLE_CLICK
                && (c.point.x - point.x).abs() <= DOUBLE_CLICK_SLOP
                && (c.point.y - point.y).abs() <= DOUBLE_CLICK_SLOP
                && c.count < 3 =>
        {
            c.count + 1
        }
        _ => 1,
    }
}

fn whole(pending: &mut f64, amount: f64) -> i32 {
    *pending += amount;
    let units = pending.trunc();
    *pending -= units;
    units as i32
}

impl Backend {
    pub fn new() -> Result<Self, DesktopError> {
        // SAFETY: read-only query of the Accessibility permission.
        if !unsafe { AXIsProcessTrusted() } {
            return Err(DesktopError::PermissionDenied(
                "macOS Accessibility permission is required to use the mouse and keyboard".into(),
            ));
        }
        // SAFETY: both calls return new CoreFoundation objects owned by this function.
        let (source, point) = unsafe {
            let source = Owned::new(CGEventSourceCreate(SOURCE_HID))?;
            let probe = Owned::new(CGEventCreate(source.0))?;
            let point = CGEventGetLocation(probe.0);
            (source, point)
        };
        Ok(Self {
            source,
            point,
            flags: 0,
            click: None,
            wheel: (0.0, 0.0),
        })
    }

    fn post_mouse(
        &self,
        kind: u32,
        number: u32,
        clicks: i64,
        delta: (f64, f64),
    ) -> Result<(), DesktopError> {
        // SAFETY: the event is created here, configured while owned and released after posting.
        unsafe {
            let event = Owned::new(CGEventCreateMouseEvent(
                self.source.0,
                kind,
                self.point,
                number,
            ))?;
            CGEventSetIntegerValueField(event.0, FIELD_CLICK_STATE, clicks);
            CGEventSetIntegerValueField(event.0, FIELD_BUTTON_NUMBER, i64::from(number));
            CGEventSetIntegerValueField(event.0, FIELD_DELTA_X, delta.0 as i64);
            CGEventSetIntegerValueField(event.0, FIELD_DELTA_Y, delta.1 as i64);
            CGEventSetFlags(event.0, self.flags);
            CGEventPost(TAP_HID, event.0);
        }
        Ok(())
    }

    pub fn move_to(&mut self, x: f64, y: f64, held: Option<Button>) -> Result<(), DesktopError> {
        let delta = (x - self.point.x, y - self.point.y);
        self.point = Point { x, y };
        match held {
            Some(button) => {
                let (_, _, dragged, number) = button_events(button);
                let clicks = self.click.as_ref().map_or(1, |c| c.count);
                self.post_mouse(dragged, number, clicks, delta)
            }
            None => self.post_mouse(MOVED, 0, 0, delta),
        }
    }

    pub fn button(&mut self, button: Button, down: bool) -> Result<(), DesktopError> {
        let (pressed, released, _, number) = button_events(button);
        if !down {
            let clicks = self.click.as_ref().map_or(1, |c| c.count);
            return self.post_mouse(released, number, clicks, (0.0, 0.0));
        }
        let now = Instant::now();
        let count = click_count(self.click.as_ref(), now, button, self.point);
        self.click = Some(Click {
            at: now,
            button,
            point: self.point,
            count,
        });
        self.post_mouse(pressed, number, count, (0.0, 0.0))
    }

    pub fn wheel(&mut self, dx: f64, dy: f64) -> Result<(), DesktopError> {
        let vertical = whole(&mut self.wheel.1, -dy);
        let horizontal = whole(&mut self.wheel.0, -dx);
        if vertical == 0 && horizontal == 0 {
            return Ok(());
        }
        // SAFETY: the event is created here and released after posting.
        unsafe {
            let event = Owned::new(CGEventCreateScrollWheelEvent2(
                self.source.0,
                UNIT_PIXEL,
                2,
                vertical,
                horizontal,
                0,
            ))?;
            CGEventSetFlags(event.0, self.flags);
            CGEventPost(TAP_HID, event.0);
        }
        Ok(())
    }

    pub fn place_of(&self, _: char) -> Option<Place> {
        None
    }

    pub fn key(&mut self, key: Key, down: bool) -> Result<(), DesktopError> {
        let Some(virtual_key) = key.mac else {
            return Ok(());
        };
        let flag = modifier_flag(key.code);
        if down {
            self.flags |= flag;
        } else {
            self.flags &= !flag;
        }
        // SAFETY: the event is created here, configured while owned and released after posting.
        unsafe {
            let event = Owned::new(CGEventCreateKeyboardEvent(self.source.0, virtual_key, down))?;
            CGEventSetFlags(event.0, self.flags | implied_flags(key.code));
            CGEventPost(TAP_HID, event.0);
        }
        Ok(())
    }

    fn type_units(&self, key: u16, units: &[u16], flags: u64) -> Result<(), DesktopError> {
        for down in [true, false] {
            // SAFETY: the pointer and length describe a live UTF-16 slice copied by the call.
            unsafe {
                let event = Owned::new(CGEventCreateKeyboardEvent(self.source.0, key, down))?;
                CGEventKeyboardSetUnicodeString(event.0, units.len(), units.as_ptr());
                CGEventSetFlags(event.0, flags);
                CGEventPost(TAP_HID, event.0);
            }
        }
        Ok(())
    }

    fn type_rest(&self, rest: &mut Vec<u16>) -> Result<(), DesktopError> {
        if !rest.is_empty() {
            self.type_units(0, rest, 0)?;
            rest.clear();
        }
        Ok(())
    }

    pub fn text(&mut self, text: &str) -> Result<(), DesktopError> {
        let mut rest = Vec::with_capacity(TEXT_CHUNK);
        for c in text.chars() {
            let key = keys::typed(c).and_then(|key| key.mac);
            if key.is_some() || rest.len() + c.len_utf16() > TEXT_CHUNK {
                self.type_rest(&mut rest)?;
            }
            let mut units = [0; 2];
            let units = c.encode_utf16(&mut units);
            match key {
                Some(key) if c.is_ascii_uppercase() => self.type_units(key, units, FLAG_SHIFT)?,
                Some(key) => self.type_units(key, units, 0)?,
                None => rest.extend_from_slice(units),
            }
        }
        self.type_rest(&mut rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_clicks_in_place_become_double_and_triple() {
        let now = Instant::now();
        let point = Point { x: 10.0, y: 10.0 };
        let mut last = Click {
            at: now,
            button: Button::Left,
            point,
            count: 1,
        };
        assert_eq!(click_count(None, now, Button::Left, point), 1);
        assert_eq!(click_count(Some(&last), now, Button::Left, point), 2);
        assert_eq!(click_count(Some(&last), now, Button::Right, point), 1);
        let far = Point { x: 40.0, y: 10.0 };
        assert_eq!(click_count(Some(&last), now, Button::Left, far), 1);
        let late = now + DOUBLE_CLICK + Duration::from_millis(1);
        assert_eq!(click_count(Some(&last), late, Button::Left, point), 1);
        last.count = 3;
        assert_eq!(click_count(Some(&last), now, Button::Left, point), 1);
    }

    #[test]
    fn small_scrolls_add_up() {
        let mut pending = 0.0;
        assert_eq!(whole(&mut pending, 0.4), 0);
        assert_eq!(whole(&mut pending, 0.4), 0);
        assert_eq!(whole(&mut pending, 0.4), 1);
        assert_eq!(whole(&mut pending, -3.0), -2);
    }

    #[test]
    fn navigation_keys_carry_the_flags_real_keyboards_send() {
        assert_ne!(implied_flags("ArrowLeft") & FLAG_FUNCTION, 0);
        assert_ne!(implied_flags("F5") & FLAG_FUNCTION, 0);
        assert_eq!(implied_flags("KeyF"), 0);
        assert_eq!(modifier_flag("MetaRight"), FLAG_COMMAND);
    }
}
