use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ignore::gitignore::{gitconfig_excludes_path, Gitignore, GitignoreBuilder};
use notify::{EventKind, RecursiveMode, Watcher};
use tokio::sync::Notify;

use super::scan::{is_cache, skips, Rules, IGNORE_FILE};
use crate::error::{LinkError, Result};

const QUIET: Duration = Duration::from_millis(1200);
const PATIENCE: Duration = Duration::from_secs(8);

pub struct Watch {
    _inner: notify::RecommendedWatcher,
    hit: Arc<Notify>,
}

struct Filter {
    root: PathBuf,
    rules: Rules,
    ignored: Gitignore,
    caches: Vec<PathBuf>,
}

impl Filter {
    fn new(root: PathBuf, rules: Rules) -> Self {
        let mut ignored = GitignoreBuilder::new(&root);
        if !rules.gitignored {
            let own = [".git/info/exclude", ".gitignore"].map(|file| root.join(file));
            for file in gitconfig_excludes_path().into_iter().chain(own) {
                let _ = ignored.add(file);
            }
        }
        let _ = ignored.add(root.join(IGNORE_FILE));
        for rule in &rules.extra {
            let _ = ignored.add_line(None, rule);
        }
        Self {
            ignored: ignored.build().unwrap_or_else(|_| Gitignore::empty()),
            root,
            rules,
            caches: Vec::new(),
        }
    }

    fn in_a_cache(&mut self, path: &Path) -> bool {
        if self.caches.iter().any(|cache| path.starts_with(cache)) {
            return true;
        }
        let found = path
            .ancestors()
            .take_while(|folder| *folder != self.root)
            .find(|folder| is_cache(folder))
            .map(Path::to_path_buf);
        let inside = found.is_some();
        self.caches.extend(found);
        inside
    }

    fn matters(&mut self, path: &Path) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root) else {
            return false;
        };
        if relative.starts_with(".git") {
            return [".git/HEAD", ".git/packed-refs", ".git/refs/heads"]
                .iter()
                .any(|part| relative.starts_with(part));
        }
        !skips(&self.rules, relative)
            && !self
                .ignored
                .matched_path_or_any_parents(relative, path.is_dir())
                .is_ignore()
            && !self.in_a_cache(path)
    }
}

impl Watch {
    pub fn start(root: &Path, rules: &Rules) -> Result<Self> {
        let failed = |e: notify::Error| LinkError::Io(format!("the folder cannot be watched: {e}"));
        let root = plain(std::fs::canonicalize(root)?);
        let hit = Arc::new(Notify::new());
        let (mut filter, told) = (Filter::new(root.clone(), rules.clone()), hit.clone());
        let mut inner = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let news = match event {
                Ok(event) if matches!(event.kind, EventKind::Access(_)) => false,
                Ok(event) => event.need_rescan() || event.paths.iter().any(|p| filter.matters(p)),
                Err(_) => true,
            };
            if news {
                told.notify_one();
            }
        })
        .map_err(failed)?;
        if cfg!(target_os = "linux") {
            for folder in super::scan::folders(&root, rules)? {
                inner
                    .watch(&folder, RecursiveMode::NonRecursive)
                    .map_err(failed)?;
            }
        } else {
            inner
                .watch(&root, RecursiveMode::Recursive)
                .map_err(failed)?;
        }
        Ok(Self { _inner: inner, hit })
    }

    pub async fn changed(&self) {
        self.hit.notified().await;
        let _ = tokio::time::timeout(PATIENCE, async {
            while tokio::time::timeout(QUIET, self.hit.notified())
                .await
                .is_ok()
            {}
        })
        .await;
    }
}

fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(short) if !short.starts_with("UNC") => PathBuf::from(short),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_git_noise_do_not_wake_the_sync() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".gitignore"), "dist/\n*.log\n").unwrap();
        std::fs::create_dir_all(dir.path().join(".git/info")).unwrap();
        std::fs::write(dir.path().join(".git/info/exclude"), "private/\n").unwrap();
        let mut filter = Filter::new(
            dir.path().to_path_buf(),
            Rules {
                extra: vec!["art/".into()],
                ..Rules::default()
            },
        );
        let mut matters = |p: &str| filter.matters(&dir.path().join(p));
        assert!(matters("src/main.rs"));
        assert!(matters(".git/HEAD"));
        assert!(matters(".git/refs/heads/main"));
        for quiet in [
            ".git/index.lock",
            ".git/objects/ab/cd",
            "node_modules/x/y.js",
            "dist/app.js",
            "a.log",
            "private/plan.txt",
            "art/x.psd",
            "src/.1f.omnipart",
            ".env",
        ] {
            assert!(!matters(quiet), "{quiet}");
        }
        assert!(!filter.matters(Path::new("/elsewhere/x")));
    }

    #[test]
    fn files_git_ignores_wake_the_sync_when_they_travel_and_builds_do_not() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(".gitignore"), "docs/\ntarget/\n").unwrap();
        let target = dir.path().join("api/target");
        std::fs::create_dir_all(target.join("debug")).unwrap();
        std::fs::write(
            target.join("CACHEDIR.TAG"),
            "Signature: 8a477f597d28d172789f06886806bc55\n",
        )
        .unwrap();
        let mut filter = Filter::new(
            dir.path().to_path_buf(),
            Rules {
                gitignored: true,
                ..Rules::default()
            },
        );
        assert!(filter.matters(&dir.path().join("docs/plan.md")));
        assert!(!filter.matters(&target.join("debug/app")));
        assert!(!filter.matters(&target.join("debug/deps/x.o")));
        assert_eq!(filter.caches, [target]);
        assert!(!filter.matters(&dir.path().join("node_modules/a.js")));
    }

    #[tokio::test]
    async fn an_edit_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("src")).unwrap();
        let watch = Watch::start(dir.path(), &Rules::default()).unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        std::fs::write(dir.path().join("src/a.txt"), "x").unwrap();
        tokio::time::timeout(Duration::from_secs(12), watch.changed())
            .await
            .expect("nothing was noticed");
    }
}
