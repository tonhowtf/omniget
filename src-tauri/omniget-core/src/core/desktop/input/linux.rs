use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection as _};
use x11rb::protocol::xproto::{
    ConnectionExt as _, KeyButMask, BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;

use super::{Button, Key, Place};
use crate::core::desktop::keys;
use crate::core::desktop::screen;
use crate::core::desktop::types::DesktopError;

const EVDEV_OFFSET: u16 = 8;
const PIXELS_PER_NOTCH: f64 = 100.0;
const MAX_NOTCHES: i32 = 20;
const CAPS_LOCK: u8 = 66;
const BETWEEN_KEYS: Duration = Duration::from_millis(4);
// WHY: programs look up what a key means after the press arrives, so a key keeps its character for a while.
const KEY_LIFE: Duration = Duration::from_millis(200);

pub struct Backend {
    connection: RustConnection,
    root: u32,
    spare: Vec<Spare>,
    wheel: (f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spare {
    code: u8,
    symbol: u32,
    used: Option<Instant>,
}

pub fn spare_keys(first: u8, width: usize, symbols: &[u32], ours: &[Spare]) -> Vec<Spare> {
    (first..=u8::MAX)
        .zip(symbols.chunks(width.max(1)))
        .filter_map(|(code, row)| {
            let known = ours.iter().find(|s| s.code == code);
            if row.iter().all(|s| *s == 0) {
                return Some(Spare {
                    code,
                    symbol: 0,
                    used: known.and_then(|s| s.used),
                });
            }
            known
                .filter(|s| s.symbol != 0 && row.iter().all(|r| *r == 0 || *r == s.symbol))
                .copied()
        })
        .collect()
}

pub fn fitting(symbols: &[u32], room: usize) -> (usize, Vec<u32>) {
    let mut different = Vec::new();
    for (at, symbol) in symbols.iter().enumerate() {
        if !different.contains(symbol) {
            if different.len() == room {
                return (at, different);
            }
            different.push(*symbol);
        }
    }
    (symbols.len(), different)
}

pub fn on_keyboard(first: u8, width: usize, symbols: &[u32], symbol: u32) -> Option<(u8, bool)> {
    let rows = || (first..=u8::MAX).zip(symbols.chunks(width.max(1)));
    let at = |level: usize| {
        rows()
            .find(|(_, row)| row.get(level) == Some(&symbol))
            .map(|(code, _)| (code, level == 1))
    };
    at(0).or_else(|| at(1))
}

fn failed(error: impl std::fmt::Display) -> DesktopError {
    DesktopError::ActionFailed(format!("X11 input: {error}"))
}

pub fn notches(pending: &mut f64, pixels: f64) -> i32 {
    *pending += pixels / PIXELS_PER_NOTCH;
    let whole = pending.trunc();
    *pending -= whole;
    (whole as i32).clamp(-MAX_NOTCHES, MAX_NOTCHES)
}

pub fn keysym(c: char) -> u32 {
    let code = u32::from(c);
    match code {
        0x20..=0x7E | 0xA0..=0xFF => code,
        _ => 0x0100_0000 | code,
    }
}

fn button_number(button: Button) -> u8 {
    match button {
        Button::Left => 1,
        Button::Middle => 2,
        Button::Right => 3,
        Button::Back => 8,
        Button::Forward => 9,
    }
}

impl Backend {
    pub fn new() -> Result<Self, DesktopError> {
        screen::x11_only()?;
        let (connection, root, _) = screen::x11()?;
        if connection
            .extension_information(xtest::X11_EXTENSION_NAME)
            .map_err(failed)?
            .is_none()
        {
            return Err(DesktopError::UnsupportedPlatform(
                "the X11 server has no XTEST extension".into(),
            ));
        }
        Ok(Self {
            connection,
            root,
            spare: Vec::new(),
            wheel: (0.0, 0.0),
        })
    }

    fn keyboard(&self) -> Result<(u8, usize, Vec<u32>), DesktopError> {
        let setup = self.connection.setup();
        let (first, last) = (setup.min_keycode, setup.max_keycode);
        let mapping = self
            .connection
            .get_keyboard_mapping(first, last - first + 1)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        let width = usize::from(mapping.keysyms_per_keycode);
        Ok((first, width, mapping.keysyms))
    }

    fn find_spare(&mut self) -> Result<(), DesktopError> {
        let (first, width, symbols) = self.keyboard()?;
        self.spare = spare_keys(first, width, &symbols, &self.spare);
        Ok(())
    }

    pub fn place_of(&self, c: char) -> Option<Place> {
        let (first, width, symbols) = self.keyboard().ok()?;
        let (code, shift) = on_keyboard(first, width, &symbols, keysym(c))?;
        let key = keys::by_evdev(u16::from(code).checked_sub(EVDEV_OFFSET)?)?;
        Some((key, if shift { &["ShiftLeft"] } else { &[] }))
    }

    fn give(&mut self, symbols: &[u32]) -> Result<(), DesktopError> {
        let missing: Vec<u32> = symbols
            .iter()
            .copied()
            .filter(|symbol| self.spare.iter().all(|s| s.symbol != *symbol))
            .collect();
        if missing.is_empty() {
            return Ok(());
        }
        let mut free: Vec<usize> = (0..self.spare.len())
            .filter(|at| !symbols.contains(&self.spare[*at].symbol))
            .collect();
        free.sort_by_key(|at| self.spare[*at].used);
        for (symbol, at) in missing.into_iter().zip(free) {
            self.rename(at, symbol)?;
        }
        self.settle()
    }

    fn rename(&mut self, at: usize, symbol: u32) -> Result<(), DesktopError> {
        let spare = &mut self.spare[at];
        if let Some(rest) = spare.used.and_then(|t| KEY_LIFE.checked_sub(t.elapsed())) {
            std::thread::sleep(rest);
        }
        self.connection
            .change_keyboard_mapping(1, spare.code, 2, &[symbol, symbol])
            .map_err(failed)?;
        *spare = Spare {
            symbol,
            used: None,
            ..*spare
        };
        Ok(())
    }

    fn settle(&self) -> Result<(), DesktopError> {
        self.connection
            .get_input_focus()
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        Ok(())
    }

    fn caps_lock(&self) -> Result<bool, DesktopError> {
        let pointer = self
            .connection
            .query_pointer(self.root)
            .map_err(failed)?
            .reply()
            .map_err(failed)?;
        Ok(pointer.mask.contains(KeyButMask::LOCK))
    }

    fn tap(&self, code: u8) -> Result<(), DesktopError> {
        self.fake(KEY_PRESS_EVENT, code, 0, 0)?;
        self.fake(KEY_RELEASE_EVENT, code, 0, 0)
    }

    fn type_symbols(&mut self, symbols: &[u32]) -> Result<(), DesktopError> {
        let mut rest = symbols;
        while !rest.is_empty() {
            let (count, different) = fitting(rest, self.spare.len());
            self.give(&different)?;
            for symbol in &rest[..count] {
                let Some(at) = self.spare.iter().position(|s| s.symbol == *symbol) else {
                    continue;
                };
                self.tap(self.spare[at].code)?;
                self.spare[at].used = Some(Instant::now());
                std::thread::sleep(BETWEEN_KEYS);
            }
            rest = &rest[count..];
        }
        Ok(())
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), DesktopError> {
        self.connection
            .xtest_fake_input(kind, detail, 0, self.root, x, y, 0)
            .map_err(failed)?;
        self.connection.flush().map_err(failed)
    }

    pub fn move_to(&mut self, x: f64, y: f64, _: Option<Button>) -> Result<(), DesktopError> {
        let clamp = |v: f64| v.round().clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        self.fake(MOTION_NOTIFY_EVENT, 0, clamp(x), clamp(y))
    }

    pub fn button(&mut self, button: Button, down: bool) -> Result<(), DesktopError> {
        let kind = if down {
            BUTTON_PRESS_EVENT
        } else {
            BUTTON_RELEASE_EVENT
        };
        self.fake(kind, button_number(button), 0, 0)
    }

    pub fn wheel(&mut self, dx: f64, dy: f64) -> Result<(), DesktopError> {
        let vertical = notches(&mut self.wheel.1, dy);
        let horizontal = notches(&mut self.wheel.0, dx);
        for (count, negative, positive) in [(vertical, 4, 5), (horizontal, 6, 7)] {
            let detail = if count < 0 { negative } else { positive };
            for _ in 0..count.abs() {
                self.fake(BUTTON_PRESS_EVENT, detail, 0, 0)?;
                self.fake(BUTTON_RELEASE_EVENT, detail, 0, 0)?;
            }
        }
        Ok(())
    }

    pub fn key(&mut self, key: Key, down: bool) -> Result<(), DesktopError> {
        let Ok(keycode) = u8::try_from(key.evdev + EVDEV_OFFSET) else {
            return Ok(());
        };
        let kind = if down {
            KEY_PRESS_EVENT
        } else {
            KEY_RELEASE_EVENT
        };
        self.fake(kind, keycode, 0, 0)
    }

    pub fn text(&mut self, text: &str) -> Result<(), DesktopError> {
        self.find_spare()?;
        if self.spare.is_empty() {
            return Err(DesktopError::ActionUnsupported(
                "the X11 keyboard has no free key to type text with".into(),
            ));
        }
        let symbols: Vec<u32> = text.chars().map(keysym).collect();
        let caps = self.caps_lock()?;
        if caps {
            self.tap(CAPS_LOCK)?;
        }
        let typed = self.type_symbols(&symbols);
        if caps {
            self.tap(CAPS_LOCK)?;
        }
        typed
    }
}

impl Drop for Backend {
    fn drop(&mut self) {
        for at in 0..self.spare.len() {
            if self.spare[at].symbol != 0 && self.rename(at, 0).is_err() {
                return;
            }
        }
        let _ = self.settle();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_become_the_keysyms_x11_expects() {
        assert_eq!(keysym('a'), 0x61);
        assert_eq!(keysym('ç'), 0xE7);
        assert_eq!(keysym('€'), 0x0100_20AC);
    }

    #[test]
    fn only_free_keys_and_the_ones_we_named_are_used() {
        let ours = [
            Spare {
                code: 10,
                symbol: 0xE7,
                used: None,
            },
            Spare {
                code: 11,
                symbol: 0xE1,
                used: None,
            },
        ];
        let map = [0x61, 0x41, 0, 0, 0xE7, 0xE7, 0x62, 0x42, 0, 0];
        let keys: Vec<_> = spare_keys(8, 2, &map, &ours)
            .iter()
            .map(|s| (s.code, s.symbol))
            .collect();
        assert_eq!(keys, [(9, 0), (10, 0xE7), (12, 0)]);
    }

    #[test]
    fn a_character_is_found_where_this_keyboard_has_it() {
        let french = [0x61, 0x41, 0x26, 0x31, 0, 0];
        assert_eq!(on_keyboard(24, 2, &french, 0x61), Some((24, false)));
        assert_eq!(on_keyboard(24, 2, &french, 0x31), Some((25, true)));
        assert_eq!(on_keyboard(24, 2, &french, 0x7A), None);
        assert_eq!(on_keyboard(24, 0, &[], 0x7A), None);
    }

    #[test]
    fn long_text_is_split_where_the_free_keys_run_out() {
        assert_eq!(fitting(&[1, 2, 1, 3, 1], 2), (3, vec![1, 2]));
        assert_eq!(fitting(&[1, 2, 1], 2), (3, vec![1, 2]));
        assert_eq!(fitting(&[], 2), (0, vec![]));
    }

    #[test]
    fn scrolling_moves_whole_notches() {
        let mut pending = 0.0;
        assert_eq!(notches(&mut pending, 60.0), 0);
        assert_eq!(notches(&mut pending, 60.0), 1);
        assert_eq!(notches(&mut pending, -400.0), -3);
    }
}
