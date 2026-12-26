use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};

use omniget_link::book::now_ms;
use omniget_link::service::{Decision, Event};
use serde::Serialize;
use tauri::AppHandle;

const LINES: usize = 200;
const DEEDS: usize = 60;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub mine: bool,
    pub text: String,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deed {
    pub pin: String,
    pub name: String,
    pub area: String,
    pub detail: String,
    pub at_ms: i64,
}

#[derive(Default)]
struct Notes {
    lines: Option<HashMap<String, VecDeque<Line>>>,
    deeds: VecDeque<Deed>,
}

static NOTES: Mutex<Notes> = Mutex::new(Notes {
    lines: None,
    deeds: VecDeque::new(),
});

fn notes() -> MutexGuard<'static, Notes> {
    NOTES.lock().unwrap_or_else(|e| e.into_inner())
}

fn keep<T>(list: &mut VecDeque<T>, item: T, most: usize) {
    list.push_back(item);
    while list.len() > most {
        list.pop_front();
    }
}

fn say(notes: &mut Notes, session: &str, mine: bool, text: &str) {
    let lines = notes.lines.get_or_insert_with(HashMap::new);
    let line = Line {
        mine,
        text: text.to_string(),
        at_ms: now_ms(),
    };
    keep(lines.entry(session.to_string()).or_default(), line, LINES);
}

fn write(notes: &mut Notes, event: &Event) {
    match event {
        Event::Chat { session, text, .. } => say(notes, session, false, text),
        Event::Hosting { sessions } => {
            if let Some(lines) = &mut notes.lines {
                lines.retain(|id, _| sessions.iter().any(|s| s.id == *id));
            }
        }
        Event::Activity {
            pin,
            name,
            area,
            detail,
        } => {
            let deed = Deed {
                pin: pin.clone(),
                name: name.clone(),
                area: area.clone(),
                detail: detail.chars().take(300).collect(),
                at_ms: now_ms(),
            };
            keep(&mut notes.deeds, deed, DEEDS);
        }
        _ => {}
    }
}

pub fn note(event: &Event) {
    write(&mut notes(), event);
}

pub fn said(session: &str, text: &str) {
    say(&mut notes(), session, true, text);
}

pub fn lines(session: &str) -> Vec<Line> {
    notes()
        .lines
        .as_ref()
        .and_then(|l| l.get(session))
        .map(|l| l.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn deeds() -> Vec<Deed> {
    notes().deeds.iter().cloned().collect()
}

pub fn turn_away(_app: &AppHandle) {
    let Some(service) = super::running() else {
        return;
    };
    for request in service.asking() {
        service.answer(&request.id, Decision::default());
    }
    service.kick(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talk_ends_with_the_session_and_never_grows_without_end() {
        let mut notes = Notes {
            lines: None,
            deeds: VecDeque::new(),
        };
        for n in 0..LINES + 5 {
            say(&mut notes, "s1", n % 2 == 0, "hello");
        }
        assert_eq!(notes.lines.as_ref().unwrap()["s1"].len(), LINES);
        write(&mut notes, &Event::Hosting { sessions: vec![] });
        assert!(notes.lines.as_ref().unwrap().is_empty());
        for _ in 0..DEEDS * 2 {
            write(
                &mut notes,
                &Event::Activity {
                    pin: "p".into(),
                    name: "PC".into(),
                    area: "files".into(),
                    detail: "x".repeat(5000),
                },
            );
        }
        assert_eq!(notes.deeds.len(), DEEDS);
        assert!(notes.deeds.iter().all(|d| d.detail.len() == 300));
    }
}
