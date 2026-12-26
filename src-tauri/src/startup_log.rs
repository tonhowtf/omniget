use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

const MAX_BYTES: u64 = 1024 * 1024;
const FILE: &str = "omniget.log";
const OLD_FILE: &str = "omniget.old.log";
const OPENING: &str = "opening";

static LOG: LazyLock<Mutex<Option<LogFile>>> =
    LazyLock::new(|| Mutex::new(folder().and_then(|dir| LogFile::open(&dir, MAX_BYTES))));
static OPENED: AtomicBool = AtomicBool::new(false);

struct LogFile {
    dir: PathBuf,
    file: File,
    written: u64,
    limit: u64,
}

impl LogFile {
    fn open(dir: &Path, limit: u64) -> Option<Self> {
        std::fs::create_dir_all(dir).ok()?;
        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(FILE))
            .ok()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
        }
        let written = file.metadata().map(|m| m.len()).unwrap_or(0);
        Some(Self {
            dir: dir.to_path_buf(),
            file,
            written,
            limit,
        })
    }

    fn write(&mut self, line: &str) {
        let line: String = line.chars().take(4_000).collect();
        if self.written + line.len() as u64 > self.limit {
            let _ = std::fs::rename(self.dir.join(FILE), self.dir.join(OLD_FILE));
            let Some(fresh) = Self::open(&self.dir, self.limit) else {
                return;
            };
            *self = fresh;
        }
        if writeln!(self.file, "{line}").is_ok() {
            self.written += line.len() as u64 + 1;
        }
    }
}

fn folder() -> Option<PathBuf> {
    omniget_core::core::paths::app_data_dir().map(|dir| dir.join("logs"))
}

pub fn path() -> Option<PathBuf> {
    folder().map(|dir| dir.join(FILE))
}

pub fn files() -> Vec<PathBuf> {
    folder()
        .map(|dir| vec![dir.join(OLD_FILE), dir.join(FILE)])
        .unwrap_or_default()
}

fn without_link_secrets(text: &str) -> String {
    static QUERY: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r#"(?i)\b([a-z][a-z0-9+.-]*://)(?:[^\s/@"']+@)?([^\s?#"']*)(?:[?#][^\s"']*)?"#,
        )
        .expect("link pattern")
    });
    static HOME: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r#"(?i)([/\\](?:users|home)[/\\]+)[^/\\"'\r\n:]+"#).expect("home pattern")
    });
    static HEADER: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)\b((?:set-)?cookie|authorization)\b\s*[:=].*")
            .expect("header pattern")
    });
    let text = QUERY.replace_all(text, "$1$2");
    let text = HEADER.replace_all(&text, "$1: [REDACTED]");
    HOME.replace_all(&text, "$1[user]").into_owned()
}

fn clean(text: &str) -> String {
    static HOME_DIR: LazyLock<Option<String>> =
        LazyLock::new(|| dirs::home_dir().map(|h| h.to_string_lossy().into_owned()));
    static USER: LazyLock<Option<String>> = LazyLock::new(|| {
        std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .ok()
    });
    crate::canvas::diagnostics::redact(
        &without_link_secrets(text),
        HOME_DIR.as_deref(),
        USER.as_deref(),
    )
}

pub fn write(line: &str) {
    let line = clean(line);
    if let Ok(mut log) = LOG.lock() {
        if let Some(log) = log.as_mut() {
            log.write(&line);
        }
    }
}

fn message(kind: &str, language: &str, file: &Path) -> String {
    static TEXTS: LazyLock<serde_json::Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("startup_text.json")).unwrap_or_default()
    });
    let short = language.split(['-', '_']).next().unwrap_or_default();
    [language, short, "en"]
        .into_iter()
        .find_map(|lang| TEXTS[lang][kind].as_str())
        .unwrap_or_default()
        .replace("{path}", &file.to_string_lossy())
}

fn language() -> String {
    omniget_core::core::paths::app_data_dir()
        .and_then(|dir| std::fs::read(dir.join("settings.json")).ok())
        .and_then(|raw| serde_json::from_slice::<serde_json::Value>(&raw).ok())
        .and_then(|v| {
            v.pointer("/appearance/language")
                .and_then(|l| l.as_str())
                .map(str::to_string)
        })
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default()
}

fn tell(kind: &str) {
    if let Some(file) = path() {
        show_plain_window(&message(kind, &language(), &file));
    }
}

pub fn install() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        let on_main = std::thread::current().name() == Some("main");
        after_panic(
            &info.to_string(),
            on_main && !OPENED.load(Ordering::SeqCst),
            write,
            || tell("crash"),
        );
        if on_main {
            finished_opening();
        }
    }));
}

fn after_panic(what: &str, opening: bool, record: impl Fn(&str), show: impl Fn()) {
    record(&format!(
        "{} PANIC: {}",
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ"),
        what.replace('\n', " ")
    ));
    if opening {
        show();
    }
}

// WHY: a crash inside a system library skips the panic hook; the mark left behind tells the next start.
pub fn opening() {
    let Some(dir) = folder() else { return };
    if mark_opening(&dir) {
        write("The previous start did not finish.");
        std::thread::spawn(|| tell("last_time"));
    }
}

fn mark_opening(dir: &Path) -> bool {
    let mark = dir.join(OPENING);
    let unfinished = mark.exists();
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(&mark, b"");
    unfinished
}

pub fn finished_opening() {
    if !OPENED.swap(true, Ordering::SeqCst) {
        if let Some(dir) = folder() {
            let _ = std::fs::remove_file(dir.join(OPENING));
        }
    }
}

#[cfg(windows)]
pub fn leave_if_first_copy_is_stuck(identifier: &str) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL,
    };
    let class = HSTRING::from(format!("{identifier}-sic"));
    let title = HSTRING::from(format!("{identifier}-siw"));
    // SAFETY: both strings outlive the calls and WM_NULL carries no pointers.
    let answered = unsafe {
        let Ok(window) = FindWindowW(&class, &title) else {
            return;
        };
        SendMessageTimeoutW(
            window,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            5_000,
            None,
        )
    };
    if answered.0 == 0 {
        write("Another copy is open and did not answer in 5 seconds.");
        tell("stuck");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn show_plain_window(text: &str) {
    use windows::core::{w, HSTRING};
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND,
    };
    // SAFETY: the text outlives the call and no owner window is passed.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            w!("OmniGet"),
            MB_OK | MB_ICONWARNING | MB_SETFOREGROUND,
        );
    }
}

#[cfg(target_os = "macos")]
fn show_plain_window(text: &str) {
    let _ = omniget_core::core::process::std_command("/usr/bin/osascript")
        .args([
            "-e",
            "on run argv",
            "-e",
            "display dialog (item 1 of argv) with title \"OmniGet\" buttons {\"OK\"} default button 1 with icon caution",
            "-e",
            "end run",
        ])
        .arg(text)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(not(any(windows, target_os = "macos")))]
fn show_plain_window(text: &str) {
    let tries: [(&str, &[&str]); 3] = [
        (
            "zenity",
            &["--warning", "--no-markup", "--title=OmniGet", "--text"],
        ),
        ("kdialog", &["--title", "OmniGet", "--sorry"]),
        ("xmessage", &["-center"]),
    ];
    for (program, args) in tries {
        let shown = omniget_core::core::process::std_command(program)
            .args(args)
            .arg(text)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
        if shown.is_ok() {
            return;
        }
    }
    eprintln!("{text}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_crash_while_opening_leaves_the_file_and_shows_the_window() {
        let dir = tempfile::tempdir().unwrap();
        let log = std::cell::RefCell::new(LogFile::open(dir.path(), MAX_BYTES).unwrap());
        let shown = Cell::new(0);
        let crash = |opening| {
            after_panic(
                "panicked at src/lib.rs:1:\nboom",
                opening,
                |line| log.borrow_mut().write(line),
                || shown.set(shown.get() + 1),
            )
        };
        crash(true);
        assert_eq!(shown.get(), 1);
        crash(false);
        assert_eq!(shown.get(), 1);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert_eq!(text.matches("boom").count(), 2);
    }

    #[test]
    fn a_start_that_did_not_finish_is_noticed_by_the_next_one() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!mark_opening(dir.path()));
        assert!(mark_opening(dir.path()));
        std::fs::remove_file(dir.path().join(OPENING)).unwrap();
        assert!(!mark_opening(dir.path()));
    }

    #[test]
    fn the_file_stays_small() {
        let dir = tempfile::tempdir().unwrap();
        let mut log = LogFile::open(dir.path(), 1_000).unwrap();
        for n in 0..200 {
            log.write(&format!("line number {n}"));
        }
        let size = |name| std::fs::metadata(dir.path().join(name)).unwrap().len();
        assert!(size(FILE) <= 1_000);
        assert!(size(OLD_FILE) <= 1_000);
        let text = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(text.contains("line number 199"));
    }

    #[test]
    fn keys_cookies_and_the_persons_name_stay_out() {
        let line =
            r#"GET https://ana:pw@cdn.example/v.m3u8?token=abc123&e=9 Cookie: sid=zzz; other=yyy"#;
        let cleaned = clean(line);
        for secret in ["abc123", "ana:pw", "zzz", "yyy"] {
            assert!(!cleaned.contains(secret), "{cleaned}");
        }
        assert!(cleaned.contains("cdn.example/v.m3u8"));
        for path in [
            r"C:\Users\Maria Silva\Videos\a.mp4",
            r#""C:\\Users\\Maria Silva\\Videos\\a.mp4""#,
            "/Users/Maria Silva/Movies/a.mp4",
            "/home/maria/a.mp4",
        ] {
            let cleaned = clean(path).to_lowercase();
            assert!(
                !cleaned.contains("maria") && !cleaned.contains("silva"),
                "{cleaned}"
            );
            assert!(cleaned.contains("a.mp4"), "{cleaned}");
        }
    }

    #[test]
    fn the_message_names_the_file_in_every_language() {
        let file = Path::new("/tmp/omniget.log");
        for lang in [
            "en", "pt", "es", "fr", "it", "el", "ja", "zh", "zh-TW", "ru", "fa", "lo",
        ] {
            for kind in ["crash", "last_time", "stuck"] {
                assert!(
                    message(kind, lang, file).contains("/tmp/omniget.log"),
                    "{lang} {kind}"
                );
            }
        }
        assert_eq!(
            message("crash", "pt_BR.UTF-8", file),
            message("crash", "pt", file)
        );
        assert_eq!(message("crash", "de", file), message("crash", "en", file));
    }
}
