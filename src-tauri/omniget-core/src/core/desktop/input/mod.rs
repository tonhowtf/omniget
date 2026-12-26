#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
#[path = "unsupported.rs"]
mod platform;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use super::keys::{self, Key};
use super::types::DesktopError;

#[cfg(target_os = "windows")]
pub(super) use platform::allow_foreground_change;
#[cfg(target_os = "windows")]
pub use platform::{administrator_in_front, ignored_by_the_front_window, show_presses, Block};

#[cfg(not(target_os = "windows"))]
pub struct Block;

#[cfg(not(target_os = "windows"))]
impl Block {
    pub fn start() -> Result<Self, DesktopError> {
        Err(DesktopError::UnsupportedPlatform(
            "only Windows lets an app block the keyboard and mouse".into(),
        ))
    }

    pub fn holds(&self) -> bool {
        false
    }
}

#[cfg(not(target_os = "windows"))]
pub fn ignored_by_the_front_window() -> bool {
    false
}

static LAST_PRESS: AtomicU64 = AtomicU64::new(0);
static HELD: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "windows")]
use platform::{clock, press_shown, shown_press};

#[cfg(not(target_os = "windows"))]
fn clock() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    let start = START.get_or_init(std::time::Instant::now);
    start.elapsed().as_millis() as u64 + 1
}

#[cfg(not(target_os = "windows"))]
fn press_shown(_: u64) {}

#[cfg(not(target_os = "windows"))]
fn shown_press() -> u64 {
    0
}

pub(super) fn pressed() {
    let now = clock();
    LAST_PRESS.store(now, Ordering::Relaxed);
    press_shown(now);
}

pub fn pressed_within(time: Duration) -> bool {
    let lately =
        |last: u64| last != 0 && u128::from(clock().saturating_sub(last)) <= time.as_millis();
    HELD.load(Ordering::Relaxed) > 0
        || lately(LAST_PRESS.load(Ordering::Relaxed))
        || lately(shown_press())
}

pub fn still_holding() -> bool {
    let holding = HELD.load(Ordering::Relaxed) > 0;
    if holding {
        press_shown(clock());
    }
    holding
}

pub type Place = (Key, &'static [&'static str]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
    Back,
    Forward,
}

impl Button {
    pub fn from_dom(button: u8) -> Option<Self> {
        Some(match button {
            0 => Self::Left,
            1 => Self::Middle,
            2 => Self::Right,
            3 => Self::Back,
            4 => Self::Forward,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Key(Key),
    Button(Button),
}

#[derive(Debug, Default)]
struct Held {
    down: Vec<Part>,
    stuck: Vec<Part>,
}

fn take(parts: &mut Vec<Part>, part: Part) -> bool {
    let place = parts.iter().position(|p| *p == part);
    place.map(|at| parts.remove(at)).is_some()
}

impl Held {
    fn note(&mut self, part: Part, down: bool, done: bool) {
        if done {
            take(&mut self.stuck, part);
            take(&mut self.down, part);
            if down {
                self.down.push(part);
            }
        } else if !down && take(&mut self.down, part) {
            self.stuck.push(part);
        }
    }

    fn button(&self) -> Option<Button> {
        self.down.iter().find_map(|part| match part {
            Part::Button(button) => Some(*button),
            Part::Key(_) => None,
        })
    }

    fn count(&self) -> usize {
        self.down.len() + self.stuck.len()
    }
}

pub struct Injector {
    backend: platform::Backend,
    held: Held,
}

impl Injector {
    pub fn new() -> Result<Self, DesktopError> {
        Ok(Self {
            backend: platform::Backend::new()?,
            held: Held::default(),
        })
    }

    pub fn move_to(&mut self, x: f64, y: f64) -> Result<(), DesktopError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(DesktopError::InvalidInput(
                "pointer position must be a number".into(),
            ));
        }
        self.backend.move_to(x, y, self.held.button())
    }

    fn put(&mut self, part: Part, down: bool) -> Result<(), DesktopError> {
        pressed();
        let done = match part {
            Part::Key(key) => self.backend.key(key, down),
            Part::Button(button) => self.backend.button(button, down),
        };
        let before = self.held.count();
        self.held.note(part, down, done.is_ok());
        let now = self.held.count();
        HELD.fetch_add(now.saturating_sub(before), Ordering::Relaxed);
        HELD.fetch_sub(before.saturating_sub(now), Ordering::Relaxed);
        done
    }

    pub fn button(&mut self, button: Button, down: bool) -> Result<(), DesktopError> {
        self.put(Part::Button(button), down)
    }

    pub fn click(&mut self, button: Button, times: u8) -> Result<(), DesktopError> {
        for _ in 0..times.clamp(1, 3) {
            self.button(button, true)?;
            self.button(button, false)?;
        }
        Ok(())
    }

    pub fn wheel(&mut self, dx: f64, dy: f64) -> Result<(), DesktopError> {
        if !dx.is_finite() || !dy.is_finite() {
            return Ok(());
        }
        self.backend
            .wheel(dx.clamp(-10_000.0, 10_000.0), dy.clamp(-10_000.0, 10_000.0))
    }

    pub fn key(&mut self, key: Key, down: bool) -> Result<(), DesktopError> {
        self.put(Part::Key(key), down)
    }

    fn find(&self, name: &str) -> Result<Place, DesktopError> {
        let mut letters = name.trim().chars();
        if let (Some(c), None) = (letters.next(), letters.next()) {
            let small = c.to_lowercase().next().unwrap_or(c);
            if let Some(place) = self.backend.place_of(small) {
                return Ok(place);
            }
        }
        keys::by_name(name)
            .map(|key| (key, &[] as &[&str]))
            .ok_or_else(|| DesktopError::InvalidInput(format!("unsupported key {name:?}")))
    }

    pub fn press(&mut self, modifiers: &[Key], name: &str) -> Result<(), DesktopError> {
        let (key, needed) = self.find(name)?;
        let mut together = modifiers.to_vec();
        for more in needed.iter().filter_map(|code| keys::by_code(code)) {
            if !together.contains(&more) {
                together.push(more);
            }
        }
        self.chord(&together, key)
    }

    pub fn chord(&mut self, modifiers: &[Key], key: Key) -> Result<(), DesktopError> {
        let result = (|| {
            for m in modifiers {
                self.key(*m, true)?;
            }
            self.key(key, true)
        })();
        let _ = self.key(key, false);
        for m in modifiers.iter().rev() {
            let _ = self.key(*m, false);
        }
        result
    }

    pub fn text(&mut self, text: &str) -> Result<(), DesktopError> {
        let mut plain = String::new();
        for c in text.chars() {
            let key = match c {
                '\r' => continue,
                '\n' => "Enter",
                '\t' => "Tab",
                _ => {
                    plain.push(c);
                    continue;
                }
            };
            self.flush_text(&mut plain)?;
            if let Some(key) = keys::by_code(key) {
                self.key(key, true)?;
                self.key(key, false)?;
            }
        }
        self.flush_text(&mut plain)
    }

    fn flush_text(&mut self, plain: &mut String) -> Result<(), DesktopError> {
        if plain.is_empty() {
            return Ok(());
        }
        pressed();
        let result = self.backend.text(plain);
        pressed();
        plain.clear();
        result
    }

    pub fn release_all(&mut self) -> bool {
        for part in self.held.down.clone().into_iter().rev() {
            let _ = self.put(part, false);
        }
        self.settle()
    }

    pub fn owes(&self) -> bool {
        !self.held.stuck.is_empty()
    }

    pub fn settle(&mut self) -> bool {
        for part in self.held.stuck.clone() {
            let _ = self.put(part, false);
        }
        !self.owes()
    }
}

impl Drop for Injector {
    fn drop(&mut self) {
        self.release_all();
        HELD.fetch_sub(self.held.count(), Ordering::Relaxed);
    }
}

pub fn modifiers_from_names(names: &[String]) -> Result<Vec<Key>, DesktopError> {
    names
        .iter()
        .map(|name| {
            keys::by_name(name)
                .filter(Key::is_modifier)
                .ok_or_else(|| DesktopError::InvalidInput(format!("unknown modifier {name:?}")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_input_is_tracked_once_and_forgotten_on_release() {
        let mut held = Held::default();
        let shift = Part::Key(keys::by_code("ShiftLeft").unwrap());
        let left = Part::Button(Button::Left);
        held.note(shift, true, true);
        held.note(shift, true, true);
        held.note(left, true, true);
        assert_eq!(held.down, [shift, left]);
        assert_eq!(held.button(), Some(Button::Left));
        held.note(shift, false, true);
        held.note(left, false, true);
        assert!(held.down.is_empty() && held.stuck.is_empty());
        assert_eq!(held.button(), None);
    }

    #[test]
    fn a_refused_release_is_owed_until_it_works() {
        let mut held = Held::default();
        let shift = Part::Key(keys::by_code("ShiftLeft").unwrap());
        held.note(shift, false, false);
        assert!(held.stuck.is_empty(), "nothing was held");
        held.note(shift, true, false);
        assert!(held.down.is_empty(), "a refused press holds nothing");
        held.note(shift, true, true);
        held.note(shift, false, false);
        assert_eq!((held.down.len(), held.stuck.len()), (0, 1));
        held.note(shift, false, false);
        assert_eq!(held.stuck, [shift]);
        held.note(shift, false, true);
        assert!(held.stuck.is_empty());
        held.note(shift, true, true);
        held.note(shift, false, false);
        held.note(shift, true, true);
        assert_eq!((held.down.len(), held.stuck.len()), (1, 0));
    }

    #[test]
    fn dom_buttons_map_to_the_five_real_ones() {
        assert_eq!(Button::from_dom(0), Some(Button::Left));
        assert_eq!(Button::from_dom(2), Some(Button::Right));
        assert_eq!(Button::from_dom(4), Some(Button::Forward));
        assert_eq!(Button::from_dom(9), None);
    }

    #[test]
    fn only_modifiers_are_accepted_as_modifiers() {
        let ok = modifiers_from_names(&["ctrl".into(), "shift".into()]).unwrap();
        assert_eq!(ok[0].code, "ControlLeft");
        assert!(modifiers_from_names(&["a".into()]).is_err());
        assert!(modifiers_from_names(&["; rm -rf".into()]).is_err());
    }
}
