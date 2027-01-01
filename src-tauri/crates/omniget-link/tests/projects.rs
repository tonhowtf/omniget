mod common;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use common::{friends, until, Pc};
use omniget_link::book::Access;
use omniget_link::error::LinkError;
use omniget_link::sync::git::{look, GitPlan};
use omniget_link::sync::plan::{Choice, Direction};
use omniget_link::sync::store::{Last, Project};
use omniget_link::sync::{HistoryChoice, Outcome, Preview, SyncRequest, Waiting};

struct Pair {
    mac: Pc,
    pc: Pc,
    here: PathBuf,
    there: PathBuf,
    id: String,
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn read(root: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(root.join(path)).ok()
}

static HOME: LazyLock<tempfile::TempDir> = LazyLock::new(|| {
    let home = tempfile::tempdir().unwrap();
    write(home.path(), "git/ignore", "*.mine\n");
    for name in ["HOME", "USERPROFILE", "XDG_CONFIG_HOME"] {
        std::env::set_var(name, home.path());
    }
    home
});

impl Pair {
    async fn new(prepare: impl FnOnce(&Path)) -> Self {
        LazyLock::force(&HOME);
        let (pc, mac) = friends().await;
        let here = mac.dir.path().join("work/site");
        let there = pc.dir.path().join("Projects/site");
        std::fs::create_dir_all(&here).unwrap();
        prepare(&here);
        let saved = mac
            .service
            .save_project(Project {
                local: here.display().to_string(),
                remote: there.display().to_string(),
                pin: pc.pin(),
                ..Project::default()
            })
            .await
            .unwrap();
        assert_eq!(saved.project.name, "site");
        Self {
            id: saved.project.id,
            mac,
            pc,
            here,
            there,
        }
    }

    async fn sync(&self, request: SyncRequest) -> Outcome {
        self.mac
            .service
            .sync_project(&self.id, request)
            .await
            .unwrap()
    }

    async fn plain(&self) -> Outcome {
        self.sync(SyncRequest::default()).await
    }

    fn last(&self) -> Option<Last> {
        self.mac.service.project(&self.id).unwrap().project.last
    }

    async fn compare(&self) -> Preview {
        self.mac.service.compare_project(&self.id).await.unwrap()
    }

    async fn carry(&self, gitignored: bool) -> Outcome {
        let mut project = self.mac.service.project(&self.id).unwrap().project;
        project.rules.gitignored = gitignored;
        self.mac.service.save_project(project).await.unwrap();
        self.plain().await
    }
}

fn git(root: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn repository(root: &Path) {
    git(root, &["init", "-q", "-b", "main"]);
    write(root, ".gitignore", "dist/\n");
    write(root, "src/app.js", "one\n");
    git(root, &["add", "-A"]);
    git(root, &["commit", "-q", "-m", "first"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edits_new_files_and_deletions_travel_both_ways() {
    let pair = Pair::new(|root| {
        for n in 0..6 {
            write(root, &format!("src/{n}.txt"), "one");
        }
        write(root, "node_modules/x/index.js", "x");
        write(root, ".env", "KEY=1");
    })
    .await;
    let first = pair.plain().await;
    assert_eq!((first.sent, first.received, first.removed), (6, 0, 0));
    assert!(first.waiting.is_none() && first.failed.is_empty());
    assert_eq!(read(&pair.there, "src/3.txt").as_deref(), Some("one"));
    assert!(!pair.there.join("node_modules").exists());
    assert!(!pair.there.join(".env").exists());

    write(&pair.here, "src/0.txt", "edited here");
    write(&pair.there, "src/1.txt", "edited there");
    write(&pair.there, "docs/new.txt", "new there");
    std::fs::remove_file(pair.here.join("src/2.txt")).unwrap();
    std::fs::remove_file(pair.there.join("src/3.txt")).unwrap();
    let second = pair.plain().await;
    assert_eq!((second.sent, second.received, second.removed), (1, 2, 2));
    assert_eq!(
        read(&pair.there, "src/0.txt").as_deref(),
        Some("edited here")
    );
    assert_eq!(
        read(&pair.here, "src/1.txt").as_deref(),
        Some("edited there")
    );
    assert_eq!(
        read(&pair.here, "docs/new.txt").as_deref(),
        Some("new there")
    );
    assert!(!pair.there.join("src/2.txt").exists());
    assert!(!pair.here.join("src/3.txt").exists());
    let kept = pair.mac.service.versions_of(&pair.id).unwrap();
    let run = std::fs::read_dir(kept)
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    assert_eq!(read(&run, "src/1.txt").as_deref(), Some("one"));
    assert_eq!(read(&run, "src/3.txt").as_deref(), Some("one"));

    let third = pair.plain().await;
    assert_eq!((third.sent, third.received, third.removed), (0, 0, 0));
    let shown = pair.mac.service.project(&pair.id).unwrap();
    assert_eq!(shown.computer, "Host");
    let last = shown.project.last.unwrap();
    assert_eq!((last.sent, last.received, last.removed), (1, 2, 2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_conflict_waits_for_a_person_and_nothing_is_lost() {
    let pair = Pair::new(|root| {
        write(root, "a.txt", "one");
        write(root, "b.txt", "one");
        write(root, "c.txt", "one");
    })
    .await;
    pair.plain().await;
    for name in ["a.txt", "b.txt", "c.txt"] {
        write(&pair.here, name, "mine");
        write(&pair.there, name, "theirs");
    }
    write(&pair.here, "d.txt", "free");
    let stuck = pair.plain().await;
    assert_eq!(stuck.waiting, Some(Waiting::Conflicts { count: 3 }));
    assert_eq!(stuck.sent, 1);
    assert_eq!(read(&pair.here, "a.txt").as_deref(), Some("mine"));
    assert_eq!(read(&pair.there, "a.txt").as_deref(), Some("theirs"));
    let preview = pair.compare().await;
    assert_eq!(preview.conflicts.len(), 3);
    assert_eq!(preview.totals.same, 1);
    let still = pair.last().unwrap().waiting;
    assert_eq!(still, Some(Waiting::Conflicts { count: 3 }));

    let done = pair
        .sync(SyncRequest {
            choices: HashMap::from([
                ("a.txt".into(), Choice::Here),
                ("b.txt".into(), Choice::There),
                ("c.txt".into(), Choice::Both),
            ]),
            ..SyncRequest::default()
        })
        .await;
    assert!(done.waiting.is_none(), "{done:?}");
    assert_eq!(read(&pair.there, "a.txt").as_deref(), Some("mine"));
    assert_eq!(read(&pair.here, "b.txt").as_deref(), Some("theirs"));
    for root in [&pair.here, &pair.there] {
        assert_eq!(read(root, "c.txt").as_deref(), Some("mine"));
        assert_eq!(read(root, "c (Host).txt").as_deref(), Some("theirs"));
    }
    let after = pair.mac.service.compare_project(&pair.id).await.unwrap();
    assert_eq!(after.totals.same, 5);
    assert!(after.conflicts.is_empty() && after.send.is_empty() && after.receive.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn looking_tells_what_still_waits_and_when_it_was_last_equal() {
    let pair = Pair::new(|root| write(root, "a.txt", "one")).await;
    pair.compare().await;
    assert_eq!(pair.last(), None);
    pair.plain().await;
    let equal = pair.last().unwrap();
    assert!(equal.at_ms > 0 && equal.waiting.is_none());

    write(&pair.here, "a.txt", "mine");
    write(&pair.there, "a.txt", "theirs");
    pair.compare().await;
    let found = pair.last().unwrap();
    assert_eq!(found.waiting, Some(Waiting::Conflicts { count: 1 }));
    assert_eq!(found.at_ms, equal.at_ms);

    write(&pair.there, "a.txt", "mine");
    pair.compare().await;
    assert_eq!(pair.last(), Some(equal));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn emptying_a_folder_never_empties_the_other_without_asking() {
    let pair = Pair::new(|root| {
        for n in 0..5 {
            write(root, &format!("{n}.txt"), "x");
        }
    })
    .await;
    pair.plain().await;
    for n in 0..5 {
        std::fs::remove_file(pair.here.join(format!("{n}.txt"))).unwrap();
    }
    let equal = pair.last().unwrap().at_ms;
    let asked = pair.plain().await;
    assert_eq!(asked.waiting, Some(Waiting::Deletes { count: 5 }));
    let stopped = pair.last().unwrap();
    assert_eq!((stopped.at_ms, stopped.waiting), (equal, asked.waiting));
    assert!(pair.there.join("0.txt").exists());
    std::fs::remove_dir_all(&pair.here).unwrap();
    let missing = pair
        .mac
        .service
        .sync_project(&pair.id, SyncRequest::default())
        .await;
    assert!(matches!(missing, Err(LinkError::NotFound(_))));
    assert!(pair.there.join("0.txt").exists());
    std::fs::create_dir_all(&pair.here).unwrap();
    let agreed = pair
        .sync(SyncRequest {
            deletes: Some(5),
            ..SyncRequest::default()
        })
        .await;
    assert_eq!(agreed.removed, 5);
    assert!(!pair.there.join("0.txt").exists());
    std::fs::remove_dir_all(&pair.there).unwrap();
    write(&pair.here, "new.txt", "x");
    assert_eq!(pair.plain().await.sent, 1);
    std::fs::remove_dir_all(&pair.there).unwrap();
    let missing = pair
        .mac
        .service
        .sync_project(&pair.id, SyncRequest::default())
        .await;
    assert!(missing.is_err());
    assert!(pair.here.join("new.txt").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_repository_travels_with_its_history() {
    let pair = Pair::new(repository).await;
    let first = pair.plain().await;
    assert_eq!(first.sent, 2);
    assert!(first.history_note.is_none(), "{:?}", first.history_note);
    assert_eq!(git(&pair.there, &["status", "--porcelain"]), "");
    assert_eq!(
        git(&pair.there, &["rev-parse", "HEAD"]),
        git(&pair.here, &["rev-parse", "HEAD"])
    );

    write(&pair.there, "src/app.js", "two\n");
    git(&pair.there, &["commit", "-q", "-am", "second"]);
    write(&pair.there, "src/draft.js", "not committed\n");
    pair.plain().await;
    assert_eq!(git(&pair.here, &["log", "--format=%s"]), "second\nfirst");
    assert_eq!(
        git(&pair.here, &["status", "--porcelain"]),
        "?? src/draft.js"
    );

    git(&pair.here, &["checkout", "-q", "-b", "idea"]);
    write(&pair.here, "src/app.js", "three\n");
    git(&pair.here, &["commit", "-q", "-am", "third"]);
    pair.plain().await;
    assert_eq!(git(&pair.there, &["branch", "--show-current"]), "idea");
    assert_eq!(
        git(&pair.there, &["status", "--porcelain"]),
        "?? src/draft.js"
    );

    write(&pair.here, "src/app.js", "mine\n");
    git(&pair.here, &["commit", "-q", "-am", "mine"]);
    write(&pair.there, "other.js", "theirs\n");
    git(&pair.there, &["add", "other.js"]);
    git(&pair.there, &["commit", "-q", "-m", "theirs"]);
    let theirs = git(&pair.there, &["rev-parse", "HEAD"]);
    let asked = pair.plain().await;
    assert!(matches!(
        asked.waiting,
        Some(Waiting::History {
            branches: false,
            ..
        })
    ));
    assert_eq!(read(&pair.there, "src/app.js").as_deref(), Some("three\n"));
    let done = pair
        .sync(SyncRequest {
            history: Some(HistoryChoice::Here),
            ..SyncRequest::default()
        })
        .await;
    assert!(done.waiting.is_none());
    assert_eq!(read(&pair.there, "src/app.js").as_deref(), Some("mine\n"));
    assert_eq!(read(&pair.here, "other.js").as_deref(), Some("theirs\n"));
    assert_eq!(
        git(&pair.there, &["rev-parse", "refs/omniget/before/idea"]),
        theirs
    );
    let calm = pair.mac.service.compare_project(&pair.id).await.unwrap();
    assert!(matches!(calm.git, GitPlan::Same { .. }));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_git_ignores_follows_when_asked_and_stays_when_it_no_longer_does() {
    let pair = Pair::new(|root| {
        repository(root);
        write(root, "dist/notes.md", "mine");
        let tag = "Signature: 8a477f597d28d172789f06886806bc55\n";
        write(root, "api/target/CACHEDIR.TAG", tag);
        write(root, "api/target/app", "x");
    })
    .await;
    assert_eq!(pair.plain().await.sent, 2);
    assert!(!pair.there.join("dist").exists());

    assert_eq!(pair.carry(true).await.sent, 1);
    assert_eq!(read(&pair.there, "dist/notes.md").as_deref(), Some("mine"));
    assert!(!pair.there.join("api").exists());

    write(&pair.here, ".git/info/exclude", "private/\n");
    write(&pair.here, "private/plan.txt", "mine");
    assert_eq!(pair.plain().await.sent, 1);
    assert!(pair.there.join("private/plan.txt").exists());
    let shown = git(&pair.there, &["status", "--porcelain", "-uall"]);
    assert!(!shown.contains("private"), "{shown}");

    write(&pair.there, "dist/notes.md", "edited there");
    assert_eq!(pair.plain().await.received, 1);
    let back = read(&pair.here, "dist/notes.md");
    assert_eq!(back.as_deref(), Some("edited there"));

    let off = pair.carry(false).await;
    assert_eq!((off.sent, off.received, off.removed), (0, 0, 0));
    assert!(pair.here.join("dist/notes.md").exists());
    assert!(pair.there.join("dist/notes.md").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn what_the_person_ignores_everywhere_stays_too_until_asked() {
    let pair = Pair::new(|root| {
        repository(root);
        write(root, "docs/plan.mine", "mine");
    })
    .await;
    assert_eq!(pair.plain().await.sent, 2);
    assert!(!pair.there.join("docs").exists());

    assert_eq!(pair.carry(true).await.sent, 1);
    assert!(pair.there.join("docs/plan.mine").exists());
    let told = look(&pair.here).await.ignores;
    assert!(told.contains(&"*.mine".to_string()), "{told:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_project_can_start_on_the_other_computer_and_go_one_way() {
    let (pc, mac) = friends().await;
    let there = pc.dir.path().join("game");
    write(&there, "main.lua", "print(1)");
    let here = mac.dir.path().join("game");
    let saved = mac
        .service
        .save_project(Project {
            local: here.display().to_string(),
            remote: there.display().to_string(),
            pin: pc.pin(),
            direction: Direction::Receive,
            ..Project::default()
        })
        .await
        .unwrap();
    let id = saved.project.id;
    let sync = || mac.service.sync_project(&id, SyncRequest::default());
    assert_eq!(sync().await.unwrap().received, 1);
    write(&here, "mine.lua", "x");
    write(&there, "main.lua", "print(2)");
    let done = sync().await.unwrap();
    assert_eq!((done.sent, done.received), (0, 1));
    assert!(!there.join("mine.lua").exists());
    let twin = mac
        .service
        .save_project(Project {
            local: here.display().to_string(),
            remote: "/elsewhere".into(),
            pin: pc.pin(),
            ..Project::default()
        })
        .await;
    assert!(matches!(twin, Err(LinkError::Conflict(_))));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_the_files_permission_nothing_is_listed() {
    let pair = Pair::new(|root| write(root, "a.txt", "one")).await;
    pair.plain().await;
    pair.pc
        .service
        .book
        .change(&pair.mac.pin(), |c| c.access = Access::Ask)
        .unwrap();
    let refused = pair
        .mac
        .service
        .sync_project(&pair.id, SyncRequest::default())
        .await;
    assert!(
        matches!(refused, Err(LinkError::NotAllowed(_))),
        "{refused:?}"
    );
    let shown = pair.mac.service.project(&pair.id).unwrap();
    assert!(shown.state.error.is_some());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_project_follows_edits_on_both_sides() {
    let pair = Pair::new(|root| write(root, "a.txt", "one")).await;
    let mut project = pair.mac.service.project(&pair.id).unwrap().project;
    project.live = true;
    pair.mac
        .service
        .save_project(project.clone())
        .await
        .unwrap();
    until("the first copy", || pair.there.join("a.txt").exists()).await;
    let watching = || pair.mac.service.project(&pair.id).unwrap().state.watching;
    until("both sides being watched", watching).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    write(&pair.here, "b.txt", "from here");
    for _ in 0..3 {
        if pair.there.join("b.txt").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    assert_eq!(read(&pair.there, "b.txt").as_deref(), Some("from here"));
    write(&pair.there, "c.txt", "from there");
    for _ in 0..3 {
        if pair.here.join("c.txt").exists() {
            break;
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    assert_eq!(read(&pair.here, "c.txt").as_deref(), Some("from there"));
    project.live = false;
    pair.mac.service.save_project(project).await.unwrap();
    assert!(!watching());
    assert!(pair.mac.service.remove_project(&pair.id).await.unwrap());
    assert!(pair.here.join("a.txt").exists() && pair.there.join("a.txt").exists());
}
