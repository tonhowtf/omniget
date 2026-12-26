use std::path::PathBuf;

use super::{is_pin, Viewer, MAX_VIEWERS};

pub const INSTALL: &str = "install";
pub const REMOVE: &str = "remove";
pub const RUN: &str = "run";
pub const DESK: &str = "desk";
pub const CANCELLED: i32 = 2;
pub const BEHIND_FIREWALL: i32 = 3;

const MAX_NAME: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub app: PathBuf,
    pub owner: String,
    pub language: String,
    pub viewers: Vec<Viewer>,
}

impl Order {
    pub fn args(&self) -> Vec<String> {
        let mut args = vec![
            INSTALL.into(),
            self.app.display().to_string(),
            self.owner.clone(),
            self.language.clone(),
        ];
        for viewer in &self.viewers {
            args.extend([viewer.pin.clone(), plain(&viewer.name)]);
        }
        args
    }

    pub fn read(args: &[String]) -> Result<Self, &'static str> {
        let [app, owner, language, viewers @ ..] = args else {
            return Err("missing arguments");
        };
        let app = PathBuf::from(app);
        if !app.is_absolute() {
            return Err("the path of OmniGet is not complete");
        }
        let sid = owner.starts_with("S-1-")
            && owner.len() < 184
            && owner[4..].bytes().all(|b| b.is_ascii_digit() || b == b'-');
        if !sid {
            return Err("the owner is not valid");
        }
        let pairs = viewers.chunks_exact(2);
        if !pairs.remainder().is_empty() || !(1..=MAX_VIEWERS).contains(&pairs.len()) {
            return Err("the list of computers is not valid");
        }
        let viewers: Vec<Viewer> = pairs
            .map(|pair| Viewer {
                pin: pair[0].clone(),
                name: plain(&pair[1]),
            })
            .collect();
        if !viewers.iter().all(|v| is_pin(&v.pin)) {
            return Err("a computer is not valid");
        }
        Ok(Self {
            app,
            owner: owner.clone(),
            language: language.clone(),
            viewers,
        })
    }
}

pub fn plain(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '"')
        .take(MAX_NAME)
        .collect();
    let kept = kept.trim();
    if kept.is_empty() {
        "?".into()
    } else {
        kept.into()
    }
}

pub fn command_line(args: &[String]) -> String {
    args.iter()
        .map(|arg| quoted(arg))
        .collect::<Vec<_>>()
        .join(" ")
}

// WHY: Windows programs split their own command line, and a slash before a quote changes its meaning.
fn quoted(arg: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes + 1));
                slashes = 0;
            }
            _ => slashes = 0,
        }
        out.push(c);
    }
    out.push_str(&"\\".repeat(slashes));
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use omniget_core::core::peer::identity::Identity;

    fn order() -> Order {
        let app = if cfg!(windows) {
            r"C:\Users\Ana Maria\OmniGet\omniget.exe"
        } else {
            "/Applications/OmniGet.app"
        };
        Order {
            app: app.into(),
            owner: "S-1-5-21-1-2-3-1001".into(),
            language: "pt".into(),
            viewers: vec![Viewer {
                pin: Identity::generate().unwrap().1.pin,
                name: "Mac da Ana".into(),
            }],
        }
    }

    #[test]
    fn an_order_survives_the_command_line() {
        let order = order();
        let args = order.args();
        assert_eq!(args[0], INSTALL);
        assert_eq!(Order::read(&args[1..]).unwrap(), order);
    }

    #[test]
    fn a_strange_order_is_refused() {
        let good = order().args();
        let changed = |at: usize, text: &str| {
            let mut args = good[1..].to_vec();
            args[at] = text.into();
            args
        };
        assert!(Order::read(&changed(0, "omniget.exe")).is_err());
        assert!(Order::read(&changed(1, "Everyone")).is_err());
        assert!(Order::read(&changed(1, "S-1-1-0)(A;;FA;;;WD")).is_err());
        assert!(Order::read(&changed(3, "not a pin")).is_err());
        assert!(Order::read(&good[1..4]).is_err());
        assert!(Order::read(&good[1..5]).is_err());
        let named = Order::read(&changed(4, "a\n\"b\"\u{7}")).unwrap();
        assert_eq!(named.viewers[0].name, "ab");
    }

    #[test]
    fn quotes_and_slashes_keep_their_meaning() {
        for (arg, line) in [
            (r"C:\a b\", r#""C:\a b\\""#),
            (r#"say "hi""#, r#""say \"hi\"""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            ("", r#""""#),
        ] {
            assert_eq!(quoted(arg), line);
        }
        let two = ["a".to_string(), "b c".to_string()];
        assert_eq!(command_line(&two), r#""a" "b c""#);
    }
}
