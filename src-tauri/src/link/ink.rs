use std::sync::{Mutex, MutexGuard};

use omniget_core::core::desktop::screen;
use omniget_link::proto::Stroke;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use super::windows;

pub const EVENT: &str = "link://ink";
const MAX_POINTS: usize = 40_000;

#[derive(Default, Clone, Serialize)]
pub struct Drawing {
    display: u32,
    strokes: Vec<Stroke>,
}

impl Drawing {
    const fn blank() -> Self {
        Self {
            display: 0,
            strokes: Vec::new(),
        }
    }

    fn add(&mut self, display: u32, stroke: &Stroke) -> bool {
        let moved = self.display != display || self.strokes.is_empty();
        if self.display != display {
            self.strokes.clear();
            self.display = display;
        }
        self.strokes.push(stroke.clone());
        let mut points: usize = self.strokes.iter().map(|s| s.points.len()).sum();
        let mut extra = 0;
        while points > MAX_POINTS && extra + 1 < self.strokes.len() {
            points -= self.strokes[extra].points.len();
            extra += 1;
        }
        self.strokes.drain(..extra);
        moved
    }
}

static DRAWING: Mutex<Drawing> = Mutex::new(Drawing::blank());

fn drawing() -> MutexGuard<'static, Drawing> {
    DRAWING.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now() -> Drawing {
    drawing().clone()
}

pub fn draw(app: &AppHandle, display: u32, stroke: Option<&Stroke>) {
    let Some(stroke) = stroke else {
        let empty = std::mem::take(&mut *drawing()).strokes.is_empty();
        if !empty {
            windows::close(app, windows::INK);
        }
        return;
    };
    let moved = drawing().add(display, stroke);
    if moved {
        let found = screen::displays()
            .ok()
            .and_then(|all| all.into_iter().find(|d| d.index == display));
        if let Some(found) = found {
            windows::show_ink(app, found);
        }
    }
    let _ = app.emit_to(
        windows::INK,
        EVENT,
        serde_json::json!({ "fresh": moved, "stroke": stroke }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: usize) -> Stroke {
        Stroke {
            color: "#ff0000".into(),
            width: 3.0,
            points: vec![(0.5, 0.5); points],
        }
    }

    #[test]
    fn drawings_belong_to_one_screen_and_stay_small() {
        let mut drawing = Drawing::blank();
        assert!(drawing.add(0, &stroke(2)));
        assert!(!drawing.add(0, &stroke(2)));
        assert_eq!(drawing.strokes.len(), 2);
        assert!(drawing.add(1, &stroke(2)), "another screen starts clean");
        assert_eq!(drawing.strokes.len(), 1);
        for _ in 0..30 {
            drawing.add(1, &stroke(4000));
        }
        let points: usize = drawing.strokes.iter().map(|s| s.points.len()).sum();
        assert!(points <= MAX_POINTS, "{points}");
    }
}
