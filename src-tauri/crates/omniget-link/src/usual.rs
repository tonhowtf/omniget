use std::path::Path;
use std::sync::Mutex;

use omniget_core::core::desktop::screen::{self, Display, Size};
use serde::{Deserialize, Serialize};

const FILE: &str = "screens.json";
static ONE: Mutex<()> = Mutex::new(());

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Changed {
    name: String,
    usual: Size,
    now: Size,
}

// WHY: a crash skips every Drop, so the size to go back to also has to be on disk.
fn edit(home: &Path, change: impl FnOnce(&mut Vec<Changed>)) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let path = home.join(FILE);
    let mut list = read(&path);
    change(&mut list);
    let saved = if list.is_empty() {
        std::fs::remove_file(&path)
    } else {
        std::fs::write(&path, serde_json::to_vec(&list).unwrap_or_default())
    };
    if let Err(e) = saved.or_else(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Ok(()),
        _ => Err(e),
    }) {
        tracing::warn!("[link] the usual screen size was not saved: {e}");
    }
}

fn read(path: &Path) -> Vec<Changed> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(crate) fn remember(home: &Path, before: &Display, now: Size) {
    edit(home, |list| {
        match list.iter_mut().find(|c| c.name == before.name) {
            Some(known) => known.now = now,
            None => list.push(Changed {
                name: before.name.clone(),
                usual: before.size(),
                now,
            }),
        }
    });
}

pub(crate) fn forget(home: &Path, name: &str) {
    edit(home, |list| list.retain(|c| c.name != name));
}

pub(crate) fn after_a_crash(home: &Path) {
    if home.join(FILE).is_file() {
        let displays = screen::displays().unwrap_or_default();
        put_back(home, &displays, screen::put_back);
    }
}

fn put_back<E: std::fmt::Display>(
    home: &Path,
    displays: &[Display],
    apply: impl Fn(&Display, Size) -> Result<(), E>,
) {
    edit(home, |list| {
        list.retain(|changed| {
            let Some(display) = displays.iter().find(|d| d.name == changed.name) else {
                return true;
            };
            // WHY: another size means that the person already chose one after the crash.
            if display.size() != changed.now || changed.now == changed.usual {
                return false;
            }
            match apply(display, changed.usual) {
                Ok(()) => false,
                Err(e) => {
                    tracing::warn!("[link] {} keeps the other size: {e}", changed.name);
                    true
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use omniget_core::core::desktop::types::Rect;

    use super::*;

    const USUAL: Size = Size {
        width: 1920,
        height: 1080,
    };
    const SMALL: Size = Size {
        width: 1280,
        height: 720,
    };

    fn display(name: &str, size: Size) -> Display {
        Display {
            index: 0,
            name: name.into(),
            bounds: Rect {
                x: 0.0,
                y: 0.0,
                w: f64::from(size.width),
                h: f64::from(size.height),
            },
            width: size.width,
            height: size.height,
            scale: 1.0,
            primary: true,
            handle: 0,
        }
    }

    fn opened(home: &Path, displays: &[Display], accepts: bool) -> Vec<(String, Size)> {
        let applied = RefCell::new(Vec::new());
        put_back(home, displays, |d, size| {
            applied.borrow_mut().push((d.name.clone(), size));
            accepts.then_some(()).ok_or("refused")
        });
        applied.into_inner()
    }

    #[test]
    fn the_usual_size_comes_back_after_a_crash() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        remember(home, &display("A", USUAL), SMALL);
        let other = Size {
            width: 1024,
            height: 768,
        };
        remember(home, &display("A", SMALL), other);

        let unplugged = opened(home, &[display("B", SMALL)], true);
        assert!(unplugged.is_empty());
        let refused = opened(home, &[display("A", other)], false);
        assert_eq!(refused, [("A".to_string(), USUAL)]);
        let back = opened(home, &[display("A", other)], true);
        assert_eq!(back, [("A".to_string(), USUAL)]);
        assert!(!home.join(FILE).exists());
        assert!(opened(home, &[display("A", other)], true).is_empty());
    }

    #[test]
    fn a_size_chosen_by_the_person_after_the_crash_stays() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        remember(home, &display("A", USUAL), SMALL);
        let chosen = display(
            "A",
            Size {
                width: 1600,
                height: 900,
            },
        );
        assert!(opened(home, &[chosen], true).is_empty());
        assert!(!home.join(FILE).exists());
    }

    #[test]
    fn an_ordinary_end_leaves_nothing_to_put_back() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        remember(home, &display("A", USUAL), SMALL);
        forget(home, "A");
        assert!(!home.join(FILE).exists());
    }
}
