use std::collections::HashMap;
use std::sync::OnceLock;

pub const EXTENDED: u16 = 0xE000;
const NONE: u16 = 0xFFFF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: &'static str,
    pub scan: u16,
    pub mac: Option<u16>,
    pub evdev: u16,
}

impl Key {
    pub fn is_modifier(&self) -> bool {
        matches!(
            self.code,
            "ControlLeft"
                | "ControlRight"
                | "ShiftLeft"
                | "ShiftRight"
                | "AltLeft"
                | "AltRight"
                | "MetaLeft"
                | "MetaRight"
        )
    }
}

const TABLE: &[(&str, u16, u16, u16)] = &[
    ("KeyA", 0x1E, 0x00, 30),
    ("KeyB", 0x30, 0x0B, 48),
    ("KeyC", 0x2E, 0x08, 46),
    ("KeyD", 0x20, 0x02, 32),
    ("KeyE", 0x12, 0x0E, 18),
    ("KeyF", 0x21, 0x03, 33),
    ("KeyG", 0x22, 0x05, 34),
    ("KeyH", 0x23, 0x04, 35),
    ("KeyI", 0x17, 0x22, 23),
    ("KeyJ", 0x24, 0x26, 36),
    ("KeyK", 0x25, 0x28, 37),
    ("KeyL", 0x26, 0x25, 38),
    ("KeyM", 0x32, 0x2E, 50),
    ("KeyN", 0x31, 0x2D, 49),
    ("KeyO", 0x18, 0x1F, 24),
    ("KeyP", 0x19, 0x23, 25),
    ("KeyQ", 0x10, 0x0C, 16),
    ("KeyR", 0x13, 0x0F, 19),
    ("KeyS", 0x1F, 0x01, 31),
    ("KeyT", 0x14, 0x11, 20),
    ("KeyU", 0x16, 0x20, 22),
    ("KeyV", 0x2F, 0x09, 47),
    ("KeyW", 0x11, 0x0D, 17),
    ("KeyX", 0x2D, 0x07, 45),
    ("KeyY", 0x15, 0x10, 21),
    ("KeyZ", 0x2C, 0x06, 44),
    ("Digit1", 0x02, 0x12, 2),
    ("Digit2", 0x03, 0x13, 3),
    ("Digit3", 0x04, 0x14, 4),
    ("Digit4", 0x05, 0x15, 5),
    ("Digit5", 0x06, 0x17, 6),
    ("Digit6", 0x07, 0x16, 7),
    ("Digit7", 0x08, 0x1A, 8),
    ("Digit8", 0x09, 0x1C, 9),
    ("Digit9", 0x0A, 0x19, 10),
    ("Digit0", 0x0B, 0x1D, 11),
    ("Enter", 0x1C, 0x24, 28),
    ("Escape", 0x01, 0x35, 1),
    ("Backspace", 0x0E, 0x33, 14),
    ("Tab", 0x0F, 0x30, 15),
    ("Space", 0x39, 0x31, 57),
    ("Minus", 0x0C, 0x1B, 12),
    ("Equal", 0x0D, 0x18, 13),
    ("BracketLeft", 0x1A, 0x21, 26),
    ("BracketRight", 0x1B, 0x1E, 27),
    ("Backslash", 0x2B, 0x2A, 43),
    ("Semicolon", 0x27, 0x29, 39),
    ("Quote", 0x28, 0x27, 40),
    ("Backquote", 0x29, 0x32, 41),
    ("Comma", 0x33, 0x2B, 51),
    ("Period", 0x34, 0x2F, 52),
    ("Slash", 0x35, 0x2C, 53),
    ("CapsLock", 0x3A, 0x39, 58),
    ("F1", 0x3B, 0x7A, 59),
    ("F2", 0x3C, 0x78, 60),
    ("F3", 0x3D, 0x63, 61),
    ("F4", 0x3E, 0x76, 62),
    ("F5", 0x3F, 0x60, 63),
    ("F6", 0x40, 0x61, 64),
    ("F7", 0x41, 0x62, 65),
    ("F8", 0x42, 0x64, 66),
    ("F9", 0x43, 0x65, 67),
    ("F10", 0x44, 0x6D, 68),
    ("F11", 0x57, 0x67, 87),
    ("F12", 0x58, 0x6F, 88),
    ("F13", 0x64, 0x69, 183),
    ("F14", 0x65, 0x6B, 184),
    ("F15", 0x66, 0x71, 185),
    ("F16", 0x67, 0x6A, 186),
    ("F17", 0x68, 0x40, 187),
    ("F18", 0x69, 0x4F, 188),
    ("F19", 0x6A, 0x50, 189),
    ("F20", 0x6B, 0x5A, 190),
    ("PrintScreen", 0xE037, NONE, 99),
    ("ScrollLock", 0x46, NONE, 70),
    ("Pause", 0x45, NONE, 119),
    ("Insert", 0xE052, 0x72, 110),
    ("Home", 0xE047, 0x73, 102),
    ("PageUp", 0xE049, 0x74, 104),
    ("Delete", 0xE053, 0x75, 111),
    ("End", 0xE04F, 0x77, 107),
    ("PageDown", 0xE051, 0x79, 109),
    ("ArrowRight", 0xE04D, 0x7C, 106),
    ("ArrowLeft", 0xE04B, 0x7B, 105),
    ("ArrowDown", 0xE050, 0x7D, 108),
    ("ArrowUp", 0xE048, 0x7E, 103),
    ("NumLock", 0xE045, 0x47, 69),
    ("NumpadDivide", 0xE035, 0x4B, 98),
    ("NumpadMultiply", 0x37, 0x43, 55),
    ("NumpadSubtract", 0x4A, 0x4E, 74),
    ("NumpadAdd", 0x4E, 0x45, 78),
    ("NumpadEnter", 0xE01C, 0x4C, 96),
    ("Numpad1", 0x4F, 0x53, 79),
    ("Numpad2", 0x50, 0x54, 80),
    ("Numpad3", 0x51, 0x55, 81),
    ("Numpad4", 0x4B, 0x56, 75),
    ("Numpad5", 0x4C, 0x57, 76),
    ("Numpad6", 0x4D, 0x58, 77),
    ("Numpad7", 0x47, 0x59, 71),
    ("Numpad8", 0x48, 0x5B, 72),
    ("Numpad9", 0x49, 0x5C, 73),
    ("Numpad0", 0x52, 0x52, 82),
    ("NumpadDecimal", 0x53, 0x41, 83),
    ("NumpadEqual", 0x59, 0x51, 117),
    ("NumpadComma", 0x7E, 0x5F, 121),
    ("IntlBackslash", 0x56, 0x0A, 86),
    ("IntlRo", 0x73, 0x5E, 89),
    ("IntlYen", 0x7D, 0x5D, 124),
    ("KanaMode", 0x70, 0x68, 93),
    ("Convert", 0x79, NONE, 92),
    ("NonConvert", 0x7B, NONE, 94),
    ("ContextMenu", 0xE05D, 0x6E, 127),
    ("ControlLeft", 0x1D, 0x3B, 29),
    ("ShiftLeft", 0x2A, 0x38, 42),
    ("AltLeft", 0x38, 0x3A, 56),
    ("MetaLeft", 0xE05B, 0x37, 125),
    ("ControlRight", 0xE01D, 0x3E, 97),
    ("ShiftRight", 0x36, 0x3C, 54),
    ("AltRight", 0xE038, 0x3D, 100),
    ("MetaRight", 0xE05C, 0x36, 126),
    ("AudioVolumeMute", 0xE020, 0x4A, 113),
    ("AudioVolumeDown", 0xE02E, 0x49, 114),
    ("AudioVolumeUp", 0xE030, 0x48, 115),
    ("MediaTrackNext", 0xE019, NONE, 163),
    ("MediaTrackPrevious", 0xE010, NONE, 165),
    ("MediaStop", 0xE024, NONE, 166),
    ("MediaPlayPause", 0xE022, NONE, 164),
];

pub fn by_code(code: &str) -> Option<Key> {
    static MAP: OnceLock<HashMap<&'static str, Key>> = OnceLock::new();
    MAP.get_or_init(|| {
        TABLE
            .iter()
            .map(|&(code, scan, mac, evdev)| {
                let key = Key {
                    code,
                    scan,
                    mac: (mac != NONE).then_some(mac),
                    evdev,
                };
                (code, key)
            })
            .collect()
    })
    .get(code)
    .copied()
}

pub fn by_scan(scan: u16) -> Option<Key> {
    TABLE
        .iter()
        .find(|(_, found, _, _)| *found == scan)
        .and_then(|(code, ..)| by_code(code))
}

pub fn by_evdev(evdev: u16) -> Option<Key> {
    TABLE
        .iter()
        .find(|(_, _, _, found)| *found == evdev)
        .and_then(|(code, ..)| by_code(code))
}

pub fn typed(c: char) -> Option<Key> {
    match c {
        ' ' => by_code("Space"),
        '0'..='9' => by_code(&format!("Digit{c}")),
        'a'..='z' | 'A'..='Z' => by_code(&format!("Key{}", c.to_ascii_uppercase())),
        _ => None,
    }
}

pub fn by_name(name: &str) -> Option<Key> {
    let trimmed = name.trim();
    if let Some(key) = by_code(trimmed) {
        return Some(key);
    }
    let lower = trimmed.to_ascii_lowercase();
    let code = match lower.as_str() {
        "enter" | "return" => "Enter",
        "esc" | "escape" => "Escape",
        "tab" => "Tab",
        "space" | "spacebar" => "Space",
        "backspace" => "Backspace",
        "delete" | "del" | "forwarddelete" => "Delete",
        "insert" | "ins" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "PageUp",
        "pagedown" | "pgdn" | "pgdown" => "PageDown",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        "ctrl" | "control" => "ControlLeft",
        "shift" => "ShiftLeft",
        "alt" | "option" | "opt" => "AltLeft",
        "altgr" => "AltRight",
        "cmd" | "command" | "meta" | "super" | "win" | "windows" => "MetaLeft",
        "capslock" => "CapsLock",
        "menu" | "contextmenu" | "apps" => "ContextMenu",
        "printscreen" | "prtsc" | "prtscn" => "PrintScreen",
        "pause" => "Pause",
        "numlock" => "NumLock",
        "scrolllock" => "ScrollLock",
        "-" | "minus" => "Minus",
        "=" | "equal" => "Equal",
        "[" => "BracketLeft",
        "]" => "BracketRight",
        "\\" => "Backslash",
        ";" => "Semicolon",
        "'" => "Quote",
        "`" => "Backquote",
        "," => "Comma",
        "." => "Period",
        "/" => "Slash",
        other => {
            let mut chars = other.chars();
            let first = chars.next()?;
            if chars.next().is_none() {
                return match first {
                    'a'..='z' => by_code(&format!("Key{}", first.to_ascii_uppercase())),
                    '0'..='9' => by_code(&format!("Digit{first}")),
                    _ => None,
                };
            }
            if first == 'f' && other[1..].bytes().all(|b| b.is_ascii_digit()) {
                return by_code(&other.to_ascii_uppercase());
            }
            return None;
        }
    };
    by_code(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_digits_and_space_have_a_key_of_their_own() {
        assert_eq!(typed('k').map(|k| k.code), Some("KeyK"));
        assert_eq!(typed('K').map(|k| k.code), Some("KeyK"));
        assert_eq!(typed('7').map(|k| k.code), Some("Digit7"));
        assert_eq!(typed(' ').map(|k| k.code), Some("Space"));
        assert_eq!(typed('ç'), None);
        assert_eq!(typed('?'), None);
    }

    #[test]
    fn the_table_has_no_duplicates() {
        let mut codes = std::collections::HashSet::new();
        let mut scans = std::collections::HashSet::new();
        let mut evdevs = std::collections::HashSet::new();
        let mut macs = std::collections::HashSet::new();
        for (code, scan, mac, evdev) in TABLE {
            assert!(codes.insert(code), "{code}");
            assert!(scans.insert(scan), "{code} scan");
            assert!(evdevs.insert(evdev), "{code} evdev");
            assert!(*mac == NONE || macs.insert(mac), "{code} mac");
        }
    }

    #[test]
    fn names_written_by_agents_resolve() {
        assert_eq!(by_name("Return").unwrap().code, "Enter");
        assert_eq!(by_name("cmd").unwrap().code, "MetaLeft");
        assert_eq!(by_name("a").unwrap().scan, 0x1E);
        assert_eq!(by_name("A").unwrap().code, "KeyA");
        assert_eq!(by_name("7").unwrap().code, "Digit7");
        assert_eq!(by_name("f11").unwrap().code, "F11");
        assert_eq!(by_name("KeyQ").unwrap().mac, Some(0x0C));
        assert!(by_name("f99").is_none());
        assert!(by_name("").is_none());
        assert!(by_name("ação").is_none());
    }

    #[test]
    fn a_position_leads_back_to_its_key() {
        assert_eq!(by_scan(0x73).map(|k| k.code), Some("IntlRo"));
        assert_eq!(by_scan(0xE01C).map(|k| k.code), Some("NumpadEnter"));
        assert_eq!(by_evdev(53).map(|k| k.code), Some("Slash"));
        assert_eq!(by_scan(0), None);
    }

    #[test]
    fn modifiers_are_known() {
        assert!(by_code("ShiftRight").unwrap().is_modifier());
        assert!(!by_code("KeyA").unwrap().is_modifier());
    }
}
