use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ignore::overrides::OverrideBuilder;
use ignore::WalkBuilder;
use omniget_core::core::peer::own_folder;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::error::{LinkError, Result};
use crate::says;

pub const MAX_FILES: usize = 500_000;
const MAX_NOTES: usize = 200;
const SETTLED_NS: i64 = 2_000_000_000;
const TEXT_LOOK: usize = 8_000;
pub const IGNORE_FILE: &str = ".omnigetignore";
const CACHE_TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";

const LONGEST_PATH: usize = 4_096;

const NEVER: &[&str] = &[
    ".git",
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".svelte-kit",
    ".next",
    ".nuxt",
    ".turbo",
    ".gradle",
    ".dart_tool",
    "Pods",
    "DerivedData",
    "*.omnipart",
    "*.swp",
    "*~",
];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rules {
    pub env: bool,
    pub gitignored: bool,
    pub extra: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub real: Option<String>,
    pub size: u64,
    pub modified_ns: i64,
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exec: Option<bool>,
}

impl Entry {
    pub fn on_disk(&self) -> &str {
        self.real.as_deref().unwrap_or(&self.path)
    }

    pub fn stamp(&self) -> Stamp {
        Stamp {
            size: self.size,
            modified_ns: self.modified_ns,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stamp {
    pub size: u64,
    pub modified_ns: i64,
}

#[derive(Debug, Clone, Default)]
pub struct Tree {
    pub entries: Vec<Entry>,
    pub notes: Vec<String>,
}

pub type Known = HashMap<String, (Stamp, bool, String)>;

pub fn stamp_of(meta: &std::fs::Metadata) -> Stamp {
    Stamp {
        size: meta.len(),
        modified_ns: meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as i64),
    }
}

#[cfg(unix)]
pub fn exec_of(meta: &std::fs::Metadata) -> Option<bool> {
    use std::os::unix::fs::PermissionsExt;
    Some(meta.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
pub fn exec_of(_: &std::fs::Metadata) -> Option<bool> {
    None
}

pub fn asked_root(text: &str) -> Result<PathBuf> {
    crate::files::asked_path(text)?;
    root_of(text)
}

pub fn root_of(text: &str) -> Result<PathBuf> {
    let root = crate::files::local_path(text)?;
    if root.parent().is_none() || dirs::home_dir().is_some_and(|h| h == root) {
        return Err(LinkError::Invalid(says::WHOLE_DISK.into()));
    }
    if own_folder::around(&root) {
        return Err(LinkError::NotAllowed(says::OWN_FOLDER.into()));
    }
    Ok(root)
}

fn seen_name(part: &str) -> String {
    let unseen = |c: &char| matches!(*c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}');
    let plain: String = part.chars().filter(|c| !unseen(c)).collect();
    plain.to_lowercase()
}

// WHY: Git treats any folder with HEAD, objects and refs as a repository and runs the commands its config names.
pub fn starts_a_repository(path: &str, start: &[u8]) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let points = start.starts_with(b"ref:")
        || (start.len() >= 40 && start[..40].iter().all(u8::is_ascii_hexdigit));
    points && seen_name(name).trim_end_matches(['.', ' ']) == "head"
}

fn names_the_repository(part: &str) -> bool {
    let plain = seen_name(part);
    let short = plain
        .strip_prefix("git~")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    short || plain.trim_end_matches(['.', ' ']) == ".git" || plain.starts_with(".git:")
}

pub fn stays_inside(raw: &str) -> bool {
    raw.len() <= LONGEST_PATH
        && raw.split('/').count() <= 128
        && raw.split('/').all(|part| {
            !names_the_repository(part)
                && crate::files::clean_name_for(part, false).as_deref() == Some(part)
        })
}

pub fn clean_path(raw: &str) -> Option<PathBuf> {
    let safe = stays_inside(raw)
        && raw
            .split('/')
            .all(|part| crate::files::clean_name(part).as_deref() == Some(part));
    safe.then(|| raw.split('/').collect())
}

pub fn fits_windows(path: &str) -> bool {
    path.split('/')
        .all(|part| crate::files::clean_name_for(part, true).as_deref() == Some(part))
}

pub struct Hasher {
    text: bool,
    normalize: bool,
    decided: bool,
    pending_cr: bool,
    head: Vec<u8>,
    inner: blake3::Hasher,
}

impl Hasher {
    pub fn new(normalize: bool) -> Self {
        Self {
            text: false,
            normalize,
            decided: !normalize,
            pending_cr: false,
            head: Vec::new(),
            inner: blake3::Hasher::new(),
        }
    }

    pub fn update(&mut self, bytes: &[u8]) {
        if self.decided {
            self.feed(bytes);
            return;
        }
        self.head.extend_from_slice(bytes);
        if self.head.len() >= TEXT_LOOK {
            self.decide();
        }
    }

    fn decide(&mut self) {
        let head = std::mem::take(&mut self.head);
        self.text = self.normalize && is_text(&head);
        self.decided = true;
        self.feed(&head);
    }

    fn feed(&mut self, bytes: &[u8]) {
        if !self.text {
            self.inner.update(bytes);
            return;
        }
        let mut rest = bytes;
        if self.pending_cr && !rest.is_empty() {
            if rest[0] != b'\n' {
                self.inner.update(b"\r");
            }
            self.pending_cr = false;
        }
        while let Some(at) = rest.iter().position(|b| *b == b'\r') {
            self.inner.update(&rest[..at]);
            match rest.get(at + 1) {
                None => {
                    self.pending_cr = true;
                    return;
                }
                Some(b'\n') => {}
                Some(_) => {
                    self.inner.update(b"\r");
                }
            }
            rest = &rest[at + 1..];
        }
        self.inner.update(rest);
    }

    pub fn finish(mut self) -> String {
        if !self.decided {
            self.decide();
        }
        if self.pending_cr {
            self.inner.update(b"\r");
        }
        self.inner.finalize().to_hex().to_string()
    }
}

pub fn is_text(head: &[u8]) -> bool {
    !head[..head.len().min(TEXT_LOOK)].contains(&0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    Lf,
    CrLf,
}

pub fn lines_of(bytes: &[u8]) -> Option<Lines> {
    let head = &bytes[..bytes.len().min(TEXT_LOOK)];
    if !is_text(head) {
        return None;
    }
    let at = head.iter().position(|b| *b == b'\n')?;
    Some(if at > 0 && head[at - 1] == b'\r' {
        Lines::CrLf
    } else {
        Lines::Lf
    })
}

pub fn with_lines(bytes: &[u8], lines: Lines) -> Vec<u8> {
    let plain = to_lf(bytes);
    if lines == Lines::Lf {
        return plain;
    }
    let mut out = Vec::with_capacity(plain.len() + plain.len() / 20);
    for byte in plain {
        if byte == b'\n' {
            out.push(b'\r');
        }
        out.push(byte);
    }
    out
}

fn to_lf(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
            at += 1;
        }
        out.push(bytes[at]);
        at += 1;
    }
    out
}

pub fn hash_file(path: &Path, normalize: bool) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hash = Hasher::new(normalize);
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let got = file.read(&mut buffer)?;
        if got == 0 {
            return Ok(hash.finish());
        }
        hash.update(&buffer[..got]);
    }
}

fn is_env(name: &str) -> bool {
    let sample = [".example", ".sample", ".template", ".dist"]
        .iter()
        .any(|end| name.ends_with(end));
    (name == ".env" || name.starts_with(".env.")) && !sample
}

pub fn is_cache(folder: &Path) -> bool {
    let mut start = [0; CACHE_TAG.len()];
    std::fs::File::open(folder.join("CACHEDIR.TAG"))
        .and_then(|mut tag| tag.read_exact(&mut start))
        .is_ok_and(|()| start == CACHE_TAG)
}

pub fn skips(rules: &Rules, relative: &Path) -> bool {
    relative.components().any(|part| {
        let name = part.as_os_str().to_string_lossy();
        (!rules.env && is_env(&name))
            || NEVER.iter().any(|never| match never.strip_prefix('*') {
                Some(end) => name.ends_with(end),
                None => *never == name,
            })
    })
}

fn walker(root: &Path, rules: &Rules) -> Result<ignore::Walk> {
    let mut overrides = OverrideBuilder::new(root);
    let bad = |e: ignore::Error| LinkError::Invalid(format!("ignore rule: {e}"));
    for name in NEVER {
        overrides.add(&format!("!{name}")).map_err(bad)?;
    }
    if root.join("Cargo.toml").exists() {
        overrides.add("!target").map_err(bad)?;
    }
    for rule in rules.extra.iter().take(200) {
        let rule = rule.trim();
        if rule.is_empty() || rule.starts_with('#') {
            continue;
        }
        overrides
            .add(&format!("!{}", rule.trim_start_matches('!')))
            .map_err(bad)?;
    }
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .ignore(false)
        .current_dir(root)
        .git_global(!rules.gitignored)
        .git_ignore(!rules.gitignored)
        .git_exclude(!rules.gitignored)
        .require_git(false)
        .parents(false)
        .follow_links(false)
        .add_custom_ignore_filename(IGNORE_FILE)
        .overrides(overrides.build().map_err(bad)?)
        .filter_entry(|item| {
            !item.file_type().is_some_and(|kind| kind.is_dir()) || !is_cache(item.path())
        });
    Ok(builder.build())
}

pub fn folders(root: &Path, rules: &Rules) -> Result<Vec<PathBuf>> {
    let mut found: Vec<PathBuf> = walker(root, rules)?
        .flatten()
        .filter(|item| item.file_type().is_some_and(|kind| kind.is_dir()))
        .map(ignore::DirEntry::into_path)
        .take(100_000)
        .collect();
    found.extend(
        [".git", ".git/refs/heads"]
            .iter()
            .map(|p| root.join(p))
            .filter(|p| p.is_dir()),
    );
    Ok(found)
}

fn env_files(root: &Path, listed: &HashSet<PathBuf>) -> Vec<PathBuf> {
    let mut folders: HashSet<PathBuf> = listed
        .iter()
        .filter_map(|p| p.parent().map(Path::to_path_buf))
        .collect();
    folders.insert(root.to_path_buf());
    let mut found = Vec::new();
    for folder in folders {
        let Ok(children) = std::fs::read_dir(&folder) else {
            continue;
        };
        for child in children.flatten() {
            let env = is_env(&child.file_name().to_string_lossy());
            if env && child.path().is_file() && !listed.contains(&child.path()) {
                found.push(child.path());
            }
        }
    }
    found.sort();
    found
}

fn is_empty(folder: &Path) -> bool {
    std::fs::read_dir(folder)
        .is_ok_and(|children| children.flatten().all(|c| c.file_name() == ".DS_Store"))
}

pub fn scan(root: &Path, rules: &Rules, normalize: bool, known: &Known) -> Result<Tree> {
    if !root.is_dir() {
        return Err(LinkError::NotFound(format!(
            "the folder {} is not there",
            root.display()
        )));
    }
    let mut tree = Tree::default();
    let note = |tree: &mut Tree, text: String| {
        if tree.notes.len() < MAX_NOTES {
            tree.notes.push(text);
        }
    };
    let about = |item: &ignore::DirEntry, why: &str| {
        let path = item.path().strip_prefix(root).unwrap_or(item.path());
        format!("{}: {why}", path.display())
    };
    let mut files = Vec::new();
    let mut listed = HashSet::new();
    for item in walker(root, rules)? {
        let item = match item {
            Ok(item) => item,
            Err(e) => {
                note(&mut tree, e.to_string());
                continue;
            }
        };
        match item.file_type() {
            Some(kind) if kind.is_file() => {
                if rules.env {
                    listed.insert(item.path().to_path_buf());
                } else if is_env(&item.file_name().to_string_lossy()) {
                    continue;
                }
                files.push(item.into_path());
            }
            Some(kind) if kind.is_symlink() => note(&mut tree, about(&item, says::LINKS_STAY)),
            Some(_) if item.depth() > 0 && item.path().join(".git").exists() => {
                note(&mut tree, about(&item, says::HISTORY_STAYS));
            }
            Some(kind) if kind.is_dir() && item.depth() > 0 && is_empty(item.path()) => {
                note(&mut tree, about(&item, says::EMPTY_STAYS));
            }
            _ => {}
        }
        if files.len() > MAX_FILES {
            return Err(LinkError::Invalid(format!(
                "this folder has more than {MAX_FILES} files"
            )));
        }
    }
    if rules.env {
        files.extend(env_files(root, &listed));
    }
    let now_ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as i64);
    let mut seen = HashSet::new();
    for file in files {
        let Ok(relative) = file.strip_prefix(root) else {
            continue;
        };
        let Some(real) = relative
            .components()
            .map(|c| c.as_os_str().to_str())
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join("/"))
        else {
            note(
                &mut tree,
                format!("{}: {}", relative.display(), says::NAME_UNREADABLE),
            );
            continue;
        };
        let path: String = real.nfc().collect();
        if !stays_inside(&path) {
            note(&mut tree, format!("{path}: {}", says::NAME_UNREADABLE));
            continue;
        }
        if !seen.insert(path.to_lowercase()) {
            note(&mut tree, format!("{path}: {}", says::SAME_NAME));
            continue;
        }
        let meta = match std::fs::metadata(&file) {
            Ok(meta) => meta,
            Err(e) => {
                note(&mut tree, format!("{path}: {e}"));
                continue;
            }
        };
        let stamp = stamp_of(&meta);
        let settled = now_ns - stamp.modified_ns > SETTLED_NS;
        let remembered = known
            .get(&path)
            .filter(|(at, kind, _)| settled && *at == stamp && *kind == normalize)
            .map(|(.., id)| id.clone());
        let id = match remembered {
            Some(id) => id,
            None => match hash_file(&file, normalize) {
                Ok(id) => id,
                Err(e) => {
                    note(&mut tree, format!("{path}: {e}"));
                    continue;
                }
            },
        };
        tree.entries.push(Entry {
            real: (real != path).then_some(real),
            path,
            size: stamp.size,
            modified_ns: stamp.modified_ns,
            id,
            exec: exec_of(&meta),
        });
    }
    tree.entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(tree)
}

pub fn remember(tree: &[Entry], normalize: bool) -> Known {
    tree.iter()
        .map(|e| (e.path.clone(), (e.stamp(), normalize, e.id.clone())))
        .collect()
}

pub fn really_gone(root: &Path, path: &str) -> bool {
    match clean_path(path) {
        None => false,
        Some(relative) => matches!(
            std::fs::symlink_metadata(root.join(relative)),
            Err(e) if matches!(
                e.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            )
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, path: &str, bytes: &[u8]) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn names(tree: &Tree) -> Vec<&str> {
        tree.entries.iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn an_empty_folder_is_named_among_what_stays() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "full/a", b"x");
        std::fs::create_dir_all(dir.path().join("logs/old")).unwrap();
        let tree = scan(dir.path(), &Rules::default(), false, &Known::new()).unwrap();
        let old = Path::new("logs").join("old");
        assert_eq!(
            tree.notes,
            [format!("{}: {}", old.display(), says::EMPTY_STAYS)]
        );
    }

    #[test]
    fn dependencies_builds_and_the_repository_stay_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, ".gitignore", b"dist/\n*.log\n.env\n");
        write(root, ".git/config", b"x");
        write(root, "node_modules/a/index.js", b"x");
        write(root, "dist/app.js", b"x");
        write(root, "debug.log", b"x");
        write(root, ".env", b"KEY=1");
        write(root, "src/main.rs", b"fn main() {}");
        write(root, "secret/plan.txt", b"x");
        write(root, ".env.example", b"KEY=");
        write(root, "api/.env.local", b"KEY=2");
        let rules = Rules {
            extra: vec!["secret/".into()],
            ..Rules::default()
        };
        let tree = scan(root, &rules, true, &Known::new()).unwrap();
        assert_eq!(
            names(&tree),
            vec![".env.example", ".gitignore", "src/main.rs"]
        );
        let rules = Rules {
            env: true,
            ..Rules::default()
        };
        let tree = scan(root, &rules, true, &Known::new()).unwrap();
        assert_eq!(
            names(&tree),
            vec![
                ".env",
                ".env.example",
                ".gitignore",
                "api/.env.local",
                "secret/plan.txt",
                "src/main.rs"
            ]
        );
        assert!(skips(&Rules::default(), Path::new("a/.git/HEAD")));
        assert!(skips(&Rules::default(), Path::new("a/.1f.omnipart")));
        assert!(!skips(&Rules::default(), Path::new("src/main.rs")));
    }

    #[test]
    fn what_git_ignores_travels_only_when_asked_and_caches_never_do() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, ".gitignore", b"docs/\nAGENTS.md\ntarget/\n.env\n");
        write(root, ".git/info/exclude", b"private/\n");
        write(root, IGNORE_FILE, b"huge/\n");
        write(root, "AGENTS.md", b"x");
        write(root, "docs/plan.md", b"x");
        write(root, "private/a.txt", b"x");
        write(root, "huge/b.bin", b"x");
        write(root, "node_modules/a/index.js", b"x");
        write(
            root,
            "api/target/CACHEDIR.TAG",
            &[CACHE_TAG, b"\n"].concat(),
        );
        write(root, "api/target/debug/app", b"x");
        write(root, "notes/CACHEDIR.TAG", b"a file with that name");
        write(root, "notes/target/a.txt", b"x");
        write(root, ".env", b"KEY=1");
        write(root, "a.txt", b"x");
        let seen = |gitignored| {
            let rules = Rules {
                gitignored,
                ..Rules::default()
            };
            let tree = scan(root, &rules, true, &Known::new()).unwrap();
            names(&tree).join(" ")
        };
        assert_eq!(
            seen(false),
            ".gitignore .omnigetignore a.txt notes/CACHEDIR.TAG"
        );
        assert_eq!(
            seen(true),
            ".gitignore .omnigetignore AGENTS.md a.txt docs/plan.md \
             notes/CACHEDIR.TAG notes/target/a.txt private/a.txt"
        );
    }

    #[test]
    fn what_stays_behind_is_told_in_sentences_the_screen_translates() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, ".git/HEAD", b"x");
        write(root, "api/.git/HEAD", b"x");
        write(root, "api/a.txt", b"x");
        write(root, "copy/.git", b"gitdir: elsewhere");
        write(root, "copy/b.txt", b"x");
        let tree = scan(root, &Rules::default(), true, &Known::new()).unwrap();
        assert_eq!(names(&tree), vec!["api/a.txt", "copy/b.txt"]);
        let mut told: Vec<_> = tree
            .notes
            .iter()
            .filter_map(|note| note.rsplit_once(": "))
            .map(|(path, why)| (path, says::key(why)))
            .collect();
        told.sort();
        let stays = Some("history_stays".to_string());
        assert_eq!(told, vec![("api", stays.clone()), ("copy", stays)]);
    }

    #[test]
    fn line_endings_do_not_make_text_different_in_repositories() {
        let id = |bytes: &[u8], normalize| {
            let mut hash = Hasher::new(normalize);
            for part in bytes.chunks(3) {
                hash.update(part);
            }
            hash.finish()
        };
        assert_eq!(id(b"a\r\nb\r\n", true), id(b"a\nb\n", true));
        assert_ne!(id(b"a\r\nb\r\n", false), id(b"a\nb\n", false));
        assert_ne!(id(b"a\rb", true), id(b"a\nb", true));
        assert_ne!(id(b"a\r", true), id(b"a", true));
        assert_ne!(id(b"\0a\r\n", true), id(b"\0a\n", true));
        let long: Vec<u8> = b"line one\r\n".repeat(5_000);
        assert_eq!(id(&long, true), id(&to_lf(&long), true));
        assert_eq!(to_lf(b"a\r\nb\rc\r"), b"a\nb\rc\r");
        assert_eq!(lines_of(b"a\r\nb"), Some(Lines::CrLf));
        assert_eq!(lines_of(b"a\nb\r\n"), Some(Lines::Lf));
        assert_eq!(lines_of(b"\0\r\n"), None);
        assert_eq!(with_lines(b"a\nb\r\n", Lines::CrLf), b"a\r\nb\r\n");
    }

    #[test]
    fn remembered_hashes_are_used_only_for_untouched_files() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a.txt", b"one");
        let file = std::fs::File::options()
            .write(true)
            .open(dir.path().join("a.txt"))
            .unwrap();
        let old = SystemTime::now() - std::time::Duration::from_secs(60);
        file.set_modified(old).unwrap();
        let tree = scan(dir.path(), &Rules::default(), false, &Known::new()).unwrap();
        let mut known = remember(&tree.entries, false);
        known.get_mut("a.txt").unwrap().2 = "remembered".into();
        let again = scan(dir.path(), &Rules::default(), false, &known).unwrap();
        assert_eq!(again.entries[0].id, "remembered");
        let other = scan(dir.path(), &Rules::default(), true, &known).unwrap();
        assert_ne!(other.entries[0].id, "remembered");
        write(dir.path(), "a.txt", b"two");
        let changed = scan(dir.path(), &Rules::default(), false, &known).unwrap();
        assert_ne!(changed.entries[0].id, "remembered");
    }

    #[test]
    fn a_missing_folder_is_an_error_and_never_an_empty_one() {
        let mut dir = tempfile::tempdir().unwrap();
        // WHY: Linux gives the inode of a removed folder to the next one, which would then count as the protected folder.
        dir.disable_cleanup(true);
        let gone = dir.path().join("gone");
        assert!(matches!(
            scan(&gone, &Rules::default(), false, &Known::new()),
            Err(LinkError::NotFound(_))
        ));
        assert!(root_of("/").is_err());
        let own = dir.path().join("support/omniget");
        std::fs::create_dir_all(own.join("link")).unwrap();
        own_folder::keep(&own).unwrap();
        for folder in [&own, &own.join("link"), &dir.path().join("support")] {
            assert!(root_of(&folder.display().to_string()).is_err());
        }
        assert!(root_of(&dirs::home_dir().unwrap().display().to_string()).is_err());
    }

    #[test]
    fn paths_from_the_other_side_stay_inside_and_out_of_git() {
        assert!(clean_path("src/main.rs").is_some());
        for bad in [
            "../x",
            "/etc/x",
            "a/../b",
            ".git/hooks/post-checkout",
            "a/.GIT/x",
            "GIT~1/config",
            "a/git~12/config",
            ".git./config",
            ".git /config",
            ".git::$INDEX_ALLOCATION/config",
            ".g\u{200c}it/config",
            "\u{feff}.git/config",
            "",
            "a//b",
        ] {
            assert!(clean_path(bad).is_none(), "{bad}");
        }
        for good in [".gitignore", ".github/a.yml", "git~/a", "git/a", "a.git/b"] {
            assert!(clean_path(good).is_some(), "{good}");
        }
        assert!(clean_path(&"a".repeat(5_000)).is_none());
        assert!(stays_inside("a:b/nul.txt") && !stays_inside("a/../b"));
        assert!(fits_windows("src/a.txt"));
        assert!(!fits_windows("src/a:b.txt"));
        assert!(!fits_windows("aux/a.txt"));
    }

    #[test]
    fn gone_means_gone() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a/b.txt", b"x");
        assert!(!really_gone(dir.path(), "a/b.txt"));
        assert!(really_gone(dir.path(), "a/c.txt"));
        assert!(really_gone(dir.path(), "a/b.txt/deeper"));
        assert!(!really_gone(dir.path(), "../outside"));
    }
}
