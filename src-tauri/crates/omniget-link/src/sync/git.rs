use std::path::{Path, PathBuf};
use std::time::Duration;

use ignore::gitignore::gitconfig_excludes_path;
use omniget_core::core::vcs::runner::{Invocation, Output, VcsError};
use serde::{Deserialize, Serialize};

use crate::error::{LinkError, Result};
use crate::says;

const LONG: Duration = Duration::from_secs(900);
const MAX_TIPS: usize = 200;
const MAX_IGNORES: usize = 2_000;
const INCOMING: &str = "refs/omniget/incoming";
const BEFORE: &str = "refs/omniget/before";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mark {
    pub branch: Option<String>,
    pub head: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct GitInfo {
    pub repo: bool,
    #[serde(flatten)]
    pub mark: Mark,
    pub origin: Option<String>,
    pub shallow: bool,
    pub tips: Vec<String>,
    pub ignores: Vec<String>,
    pub note: Option<String>,
}

impl From<VcsError> for LinkError {
    fn from(e: VcsError) -> Self {
        match e {
            VcsError::Missing { .. } => Self::Unsupported("git is not installed".into()),
            VcsError::Exit { op, stderr, .. } => Self::Io(format!("git {op}: {stderr}")),
            other => Self::Io(other.to_string()),
        }
    }
}

fn git(root: &Path) -> Invocation {
    Invocation::git()
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.alternateRefsCommand=",
            "-c",
            "gc.auto=0",
            "-c",
            "maintenance.auto=false",
        ])
        .arg("-C")
        .arg(root)
        .cwd(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_NO_LAZY_FETCH", "1")
}

async fn quiet(run: Invocation) -> Option<Output> {
    run.unchecked().run().await.ok().filter(Output::ok)
}

async fn line(run: Invocation) -> Option<String> {
    let out = quiet(run).await?;
    let text = out.trimmed();
    (!text.is_empty()).then(|| text.to_string())
}

fn is_commit(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

async fn good_branch(name: &str) -> bool {
    !name.starts_with('-')
        && name.len() <= 250
        && quiet(Invocation::git().args(["check-ref-format", "--branch", name]))
            .await
            .is_some()
}

fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

fn is_host(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with('-')
        && text
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'))
}

fn without_login(url: &str) -> Option<String> {
    let url = url.trim();
    if url.contains("::") || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return None;
    }
    let host_of = |text: &str| -> String {
        text.rsplit_once('@')
            .map_or(text, |(_, host)| host)
            .to_string()
    };
    let Some((scheme, rest)) = url.split_once("://") else {
        let (who, _) = url.split_once(':').filter(|(who, _)| who.contains('@'))?;
        return (!who.starts_with('-') && is_host(&host_of(who))).then(|| url.to_string());
    };
    let (place, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host_of(place);
    match scheme {
        _ if !is_host(&host) => None,
        "http" | "https" => Some(format!("{scheme}://{host}/{path}")),
        "ssh" | "git" if !place.starts_with('-') => {
            let who = place
                .split_once('@')
                .and_then(|(who, _)| who.split(':').next())
                .map_or_else(String::new, |who| format!("{who}@"));
            Some(format!("{scheme}://{who}{host}/{path}"))
        }
        _ => None,
    }
}

async fn own_ignores(root: &Path) -> Option<PathBuf> {
    root.join(".git").symlink_metadata().ok()?;
    line(git(root).args(["rev-parse", "--git-path", "info/exclude"]))
        .await
        .map(|path| root.join(path))
}

fn is_rule(line: &str) -> bool {
    !line.trim().is_empty()
        && !line.starts_with('#')
        && line.len() <= 512
        && !line.chars().any(char::is_control)
}

async fn ignores(root: &Path) -> Vec<String> {
    let mut rules: Vec<String> = Vec::new();
    for file in [gitconfig_excludes_path(), own_ignores(root).await]
        .into_iter()
        .flatten()
    {
        let text = tokio::fs::read_to_string(file).await.unwrap_or_default();
        for rule in text.lines().filter(|l| is_rule(l)) {
            if rules.len() < MAX_IGNORES && !rules.iter().any(|known| known == rule) {
                rules.push(rule.to_string());
            }
        }
    }
    rules
}

pub async fn ignore_too(root: &Path, rules: &[String]) -> Result<()> {
    let Some(file) = own_ignores(root).await else {
        return Ok(());
    };
    let known = ignores(root).await;
    let mut text: String = rules
        .iter()
        .filter(|rule| is_rule(rule) && !known.contains(rule))
        .take(MAX_IGNORES)
        .flat_map(|rule| [rule.as_str(), "\n"])
        .collect();
    if text.is_empty() {
        return Ok(());
    }
    // WHY: later rules win, so what this computer already ignored has to stay last.
    text += &tokio::fs::read_to_string(&file).await.unwrap_or_default();
    if let Some(folder) = file.parent() {
        tokio::fs::create_dir_all(folder).await?;
    }
    Ok(tokio::fs::write(&file, text).await?)
}

async fn partial(root: &Path) -> bool {
    let promised = r"^(remote\..*\.promisor|extensions\.partialclone)$";
    line(git(root).args(["config", "--name-only", "--get-regexp", promised]))
        .await
        .is_some()
}

pub async fn look(root: &Path) -> GitInfo {
    let mut info = GitInfo::default();
    let has_folder = root.join(".git").symlink_metadata().is_ok();
    let top = match git(root)
        .args(["rev-parse", "--show-toplevel"])
        .unchecked()
        .run()
        .await
    {
        Ok(out) if out.ok() => PathBuf::from(out.trimmed()),
        Ok(_) => {
            if has_folder {
                info.note = Some(says::GIT_UNREADABLE.into());
            }
            return info;
        }
        Err(VcsError::Missing { .. }) if has_folder => {
            info.note = Some(says::GIT_MISSING.into());
            return info;
        }
        Err(_) => return info,
    };
    if !same_folder(&top, root) {
        info.note = Some(says::GIT_INSIDE.into());
        return info;
    }
    info.ignores = ignores(root).await;
    if partial(root).await {
        info.note = Some(says::GIT_SHALLOW.into());
        return info;
    }
    info.repo = true;
    info.mark.branch = line(git(root).args(["symbolic-ref", "--short", "-q", "HEAD"])).await;
    info.mark.head = line(git(root).args(["rev-parse", "-q", "--verify", "HEAD^{commit}"])).await;
    info.shallow = line(git(root).args(["rev-parse", "--is-shallow-repository"]))
        .await
        .as_deref()
        == Some("true");
    info.origin = line(git(root).args(["config", "--get", "remote.origin.url"]))
        .await
        .and_then(|url| without_login(&url));
    let count = format!("--count={MAX_TIPS}");
    if let Some(out) = quiet(git(root).args([
        "for-each-ref",
        "--format=%(objectname)",
        "--sort=-committerdate",
        &count,
        "refs/heads",
        "refs/remotes",
        "refs/omniget",
    ]))
    .await
    {
        info.tips = out
            .text()
            .lines()
            .map(str::trim)
            .filter(|l| is_commit(l))
            .map(str::to_string)
            .collect();
        info.tips.sort();
        info.tips.dedup();
    }
    info
}

pub async fn contains(root: &Path, head: &str, older: &str) -> bool {
    is_commit(head)
        && is_commit(older)
        && !partial(root).await
        && quiet(git(root).args(["merge-base", "--is-ancestor", older, head]))
            .await
            .is_some()
}

async fn complete(root: &Path, commit: &str) -> bool {
    is_commit(commit)
        && quiet(git(root).args(["cat-file", "-e", &format!("{commit}^{{commit}}")]))
            .await
            .is_some()
        && quiet(
            git(root)
                .args(["rev-list", "--objects", "--quiet", commit, "--not", "--all"])
                .timeout(Some(LONG)),
        )
        .await
        .is_some()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Follow {
    pub to: Mark,
    pub expect: Mark,
    #[serde(default)]
    pub create: bool,
    #[serde(default)]
    pub origin: Option<String>,
    #[serde(default)]
    pub ignores: Vec<String>,
}

pub async fn bundle(
    root: &Path,
    to: &Mark,
    all: bool,
    have: &[String],
) -> Result<Option<tempfile::TempPath>> {
    let head = to.head.as_deref().filter(|h| is_commit(h));
    let Some(head) = head else { return Ok(None) };
    if partial(root).await {
        return Err(LinkError::Unsupported(says::GIT_SHALLOW.into()));
    }
    let mut known = Vec::new();
    for commit in have.iter().filter(|c| is_commit(c)).take(MAX_TIPS) {
        if commit == head {
            return Ok(None);
        }
        let here = quiet(git(root).args(["cat-file", "-e", &format!("{commit}^{{commit}}")])).await;
        if here.is_some() {
            known.push(format!("^{commit}"));
        }
    }
    let file = tempfile::Builder::new()
        .prefix("omniget-")
        .suffix(".bundle")
        .tempfile()?
        .into_temp_path();
    let mut run = git(root)
        .args(["bundle", "create", "-q"])
        .arg(&file)
        .timeout(Some(LONG));
    run = match &to.branch {
        Some(branch) => run.arg(format!("refs/heads/{branch}")),
        None => run.arg("HEAD"),
    };
    if all {
        run = run.args(["--branches", "--tags"]);
    }
    let out = run.args(&known).unchecked().run().await?;
    if out.ok() {
        return Ok(Some(file));
    }
    let text = out.err_text().to_string();
    if text.contains("empty bundle") {
        return Ok(None);
    }
    Err(LinkError::Io(format!("git bundle: {}", text.trim())))
}

async fn settled(root: &Path) -> Result<()> {
    let folder = line(git(root).args(["rev-parse", "--absolute-git-dir"]))
        .await
        .ok_or_else(|| LinkError::NotFound(says::GIT_NONE.into()))?;
    let folder = PathBuf::from(folder);
    for busy in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
        "index.lock",
    ] {
        if folder.join(busy).exists() {
            return Err(LinkError::Conflict(says::GIT_BUSY.into()));
        }
    }
    Ok(())
}

async fn elsewhere(root: &Path, branch: &str) -> bool {
    let Some(out) = quiet(git(root).args(["worktree", "list", "--porcelain"])).await else {
        return false;
    };
    let wanted = format!("branch refs/heads/{branch}");
    let mut folder = PathBuf::new();
    for line in out.text().lines() {
        if let Some(path) = line.strip_prefix("worktree ") {
            folder = PathBuf::from(path);
        } else if line == wanted && !same_folder(&folder, root) {
            return true;
        }
    }
    false
}

pub async fn follow(root: &Path, bundle: Option<&Path>, follow: &Follow) -> Result<Mark> {
    let head = follow
        .to
        .head
        .as_deref()
        .filter(|h| is_commit(h))
        .ok_or_else(|| LinkError::Invalid("there is no commit to follow".into()))?;
    if let Some(branch) = &follow.to.branch {
        if !good_branch(branch).await {
            return Err(LinkError::Invalid(format!(
                "{branch:?} is not a branch name"
            )));
        }
    }
    let fresh = follow.create && root.join(".git").symlink_metadata().is_err();
    if fresh {
        git(root).args(["init", "-q"]).run().await?;
        if let Some(origin) = follow.origin.as_deref().and_then(without_login) {
            quiet(git(root).args(["remote", "add", "origin", &origin])).await;
        }
    }
    let done = move_to(root, bundle, follow, head, fresh).await;
    if done.is_err() && fresh {
        let _ = tokio::fs::remove_dir_all(root.join(".git")).await;
    }
    done
}

async fn move_to(
    root: &Path,
    bundle: Option<&Path>,
    follow: &Follow,
    head: &str,
    fresh: bool,
) -> Result<Mark> {
    if fresh {
        ignore_too(root, &follow.ignores).await?;
    }
    let now = look(root).await;
    if !now.repo {
        return Err(LinkError::NotFound(
            now.note.unwrap_or_else(|| says::GIT_NONE.into()),
        ));
    }
    if !fresh {
        if now.mark != follow.expect {
            return Err(LinkError::Conflict(says::GIT_CHANGED.into()));
        }
        settled(root).await?;
        if now.mark.head.is_some() {
            let staged = git(root)
                .args(["diff-index", "--cached", "--quiet", "--no-ext-diff"])
                .args(["HEAD", "--"])
                .unchecked()
                .run()
                .await?;
            if staged.code == Some(1) {
                return Err(LinkError::Conflict(says::GIT_STAGED.into()));
            }
        }
    }
    if let Some(bundle) = bundle {
        let mut fetch = git(root)
            .args(["fetch", "-q", "--no-write-fetch-head"])
            .arg("--no-recurse-submodules")
            .arg(if fresh { "--tags" } else { "--no-tags" })
            .arg(bundle)
            .timeout(Some(LONG));
        fetch = if fresh {
            fetch.args(["+refs/heads/*:refs/heads/*", "--update-head-ok"])
        } else {
            fetch
        };
        let wanted = match &follow.to.branch {
            Some(branch) => format!("+refs/heads/{branch}:{INCOMING}/{branch}"),
            None => format!("+HEAD:{INCOMING}/HEAD"),
        };
        fetch.arg(wanted).run().await?;
    }
    if !complete(root, head).await {
        return Err(LinkError::Io(says::GIT_CUT.into()));
    }
    let note = ["-m", "omniget: project sync"];
    if let (Some(old), false) = (&now.mark.head, fresh) {
        let name = now.mark.branch.as_deref().unwrap_or("HEAD");
        git(root)
            .args(["update-ref", &format!("{BEFORE}/{name}"), old])
            .run()
            .await?;
    }
    match &follow.to.branch {
        Some(branch) => {
            let full = format!("refs/heads/{branch}");
            let tip = line(git(root).args(["rev-parse", "-q", "--verify", &full])).await;
            let current = now.mark.branch.as_ref() == Some(branch);
            if !current && !fresh {
                if elsewhere(root, branch).await {
                    return Err(LinkError::Conflict(format!(
                        "the branch {branch} is open in another folder of that computer"
                    )));
                }
                if let Some(tip) = tip.as_deref().filter(|tip| *tip != head) {
                    if !contains(root, head, tip).await {
                        return Err(LinkError::Conflict(format!(
                            "the branch {branch} has other commits on that computer"
                        )));
                    }
                }
            }
            git(root)
                .arg("update-ref")
                .args(note)
                .args([&full, head])
                .run()
                .await?;
            git(root)
                .arg("symbolic-ref")
                .args(note)
                .args(["HEAD", &full])
                .run()
                .await?;
        }
        None => {
            git(root)
                .args(["update-ref", "--no-deref"])
                .args(note)
                .args(["HEAD", head])
                .run()
                .await?;
        }
    }
    git(root)
        .args(["read-tree", "--reset", "HEAD"])
        .timeout(Some(LONG))
        .run()
        .await?;
    if let Some(branch) = &follow.to.branch {
        quiet(git(root).args(["update-ref", "-d", &format!("{INCOMING}/{branch}")])).await;
    }
    Ok(look(root).await.mark)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum GitPlan {
    None,
    Same {
        mark: Mark,
    },
    There {
        from: Mark,
        to: Mark,
        create: bool,
    },
    Here {
        from: Mark,
        to: Mark,
        create: bool,
    },
    Choose {
        here: Mark,
        there: Mark,
        branches: bool,
    },
    Skip {
        reason: String,
    },
}

pub struct Ancestry {
    pub here_has_there: bool,
    pub there_has_here: bool,
}

pub fn decide(
    here: &GitInfo,
    there: &GitInfo,
    agreed: Option<&Mark>,
    ancestry: &Ancestry,
) -> GitPlan {
    let there_goes = |create| GitPlan::There {
        from: there.mark.clone(),
        to: here.mark.clone(),
        create,
    };
    let here_goes = |create| GitPlan::Here {
        from: here.mark.clone(),
        to: there.mark.clone(),
        create,
    };
    if let Some(note) = here.note.as_ref().or(there.note.as_ref()) {
        return if here.repo || there.repo || here.note.is_some() {
            GitPlan::Skip {
                reason: note.clone(),
            }
        } else {
            GitPlan::None
        };
    }
    match (here.repo, there.repo) {
        (false, false) => return GitPlan::None,
        (true, false) | (false, true) => {
            let source = if here.repo { here } else { there };
            if source.shallow || source.mark.head.is_none() {
                return GitPlan::Skip {
                    reason: if source.shallow {
                        says::GIT_SHALLOW.into()
                    } else {
                        says::GIT_EMPTY.into()
                    },
                };
            }
            return if here.repo {
                there_goes(true)
            } else {
                here_goes(true)
            };
        }
        (true, true) => {}
    }
    if here.mark == there.mark {
        return GitPlan::Same {
            mark: here.mark.clone(),
        };
    }
    if here.mark.head.is_none() || there.mark.head.is_none() {
        let empty_there = there.mark.head.is_none();
        let source = if empty_there { here } else { there };
        if source.mark.head.is_some() && !source.shallow {
            return if empty_there {
                there_goes(false)
            } else {
                here_goes(false)
            };
        }
    }
    let same_branch = here.mark.branch == there.mark.branch;
    if agreed == Some(&there.mark) && !here.shallow {
        return there_goes(false);
    }
    if agreed == Some(&here.mark) && !there.shallow {
        return here_goes(false);
    }
    if same_branch && ancestry.here_has_there && !here.shallow {
        return there_goes(false);
    }
    if same_branch && ancestry.there_has_here && !there.shallow {
        return here_goes(false);
    }
    GitPlan::Choose {
        here: here.mark.clone(),
        there: there.mark.clone(),
        branches: !same_branch,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn run(root: &Path, args: &[&str]) -> String {
        let out = git(root)
            .args(["-c", "user.name=T", "-c", "user.email=t@example.invalid"])
            .args(args)
            .run()
            .await
            .unwrap();
        out.trimmed().to_string()
    }

    async fn repo(root: &Path) {
        std::fs::create_dir_all(root).unwrap();
        run(root, &["init", "-q", "-b", "main"]).await;
        std::fs::create_dir_all(root.join(".git/info")).unwrap();
        commit(root, "a.txt", "one").await;
    }

    async fn commit(root: &Path, file: &str, text: &str) -> String {
        std::fs::write(root.join(file), text).unwrap();
        run(root, &["add", "-A"]).await;
        run(root, &["commit", "-q", "-m", text]).await;
        run(root, &["rev-parse", "HEAD"]).await
    }

    async fn status(root: &Path) -> String {
        run(root, &["status", "--porcelain"]).await
    }

    async fn carry(from: &Path, to: &Path, create: bool) -> Result<Mark> {
        let (here, there) = (look(from).await, look(to).await);
        let pack = bundle(from, &here.mark, create, &there.tips).await?;
        follow(
            to,
            pack.as_deref(),
            &Follow {
                to: here.mark,
                expect: there.mark,
                create,
                origin: here.origin,
                ignores: here.ignores,
            },
        )
        .await
    }

    #[tokio::test]
    async fn private_files_stay_private_in_the_new_repository() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        repo(&a).await;
        std::fs::write(a.join(".git/info/exclude"), "# mine\n*.md\n!open.md\n").unwrap();
        std::fs::create_dir_all(&b).unwrap();
        for file in ["a.txt", "plan.md", "open.md"] {
            std::fs::write(b.join(file), "one").unwrap();
        }
        carry(&a, &b, true).await.unwrap();
        assert_eq!(status(&b).await, "?? open.md");
    }

    #[tokio::test]
    async fn rules_of_the_other_computer_join_the_ones_already_here() {
        let dir = tempfile::tempdir().unwrap();
        repo(dir.path()).await;
        let file = dir.path().join(".git/info/exclude");
        std::fs::write(&file, "mine/").unwrap();
        for folder in ["mine", "docs", "c"] {
            std::fs::create_dir_all(dir.path().join(folder)).unwrap();
            std::fs::write(dir.path().join(folder).join("x"), "x").unwrap();
        }
        let long = "l".repeat(600);
        let lines: Vec<String> = ["docs/", "!mine/", "", "# note", "a\nb", &long]
            .map(String::from)
            .to_vec();
        ignore_too(dir.path(), &lines).await.unwrap();
        ignore_too(dir.path(), &lines).await.unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert_eq!(text, "docs/\n!mine/\nmine/");
        assert_eq!(status(dir.path()).await, "?? c/");
        let known = look(dir.path()).await.ignores;
        assert!(["docs/", "!mine/", "mine/"]
            .iter()
            .all(|l| known.contains(&(*l).to_string())));

        let inside = dir.path().join("c");
        assert!(look(&inside).await.ignores.is_empty());
        ignore_too(&inside, &["src/".to_string()]).await.unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
    }

    #[tokio::test]
    async fn a_project_arrives_with_its_history() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        repo(&a).await;
        run(
            &a,
            &[
                "remote",
                "add",
                "origin",
                "https://user:secret@example.invalid/x/y.git",
            ],
        )
        .await;
        run(&a, &["tag", "v1"]).await;
        run(&a, &["branch", "other"]).await;
        let head = commit(&a, "a.txt", "two").await;
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("a.txt"), "two").unwrap();
        let mark = carry(&a, &b, true).await.unwrap();
        assert_eq!(mark.head.as_deref(), Some(&*head));
        assert_eq!(mark.branch.as_deref(), Some("main"));
        assert_eq!(status(&b).await, "");
        assert_eq!(run(&b, &["rev-list", "--count", "HEAD"]).await, "2");
        assert_eq!(run(&b, &["tag"]).await, "v1");
        assert!(run(&b, &["branch"]).await.contains("other"));
        let origin = look(&b).await.origin.unwrap();
        assert_eq!(origin, "https://example.invalid/x/y.git");
    }

    #[tokio::test]
    async fn new_commits_follow_without_touching_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        repo(&a).await;
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("a.txt"), "one").unwrap();
        carry(&a, &b, true).await.unwrap();
        let old = look(&b).await.mark.head.unwrap();
        let head = commit(&a, "b.txt", "new").await;
        std::fs::write(b.join("draft.txt"), "mine").unwrap();
        let mark = carry(&a, &b, false).await.unwrap();
        assert_eq!(mark.head, Some(head));
        assert_eq!(status(&b).await, "D b.txt\n?? draft.txt");
        assert_eq!(
            run(&b, &["rev-parse", "refs/omniget/before/main"]).await,
            old
        );
        run(&a, &["checkout", "-q", "-b", "feature/x"]).await;
        let head = commit(&a, "c.txt", "c").await;
        let mark = carry(&a, &b, false).await.unwrap();
        assert_eq!(mark.branch.as_deref(), Some("feature/x"));
        assert_eq!(mark.head, Some(head.clone()));
        run(&a, &["checkout", "-q", "--detach"]).await;
        let mark = carry(&a, &b, false).await.unwrap();
        assert_eq!(
            mark,
            Mark {
                branch: None,
                head: Some(head)
            }
        );
    }

    #[tokio::test]
    async fn work_that_would_be_lost_stops_the_history() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        repo(&a).await;
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("a.txt"), "one").unwrap();
        carry(&a, &b, true).await.unwrap();
        commit(&a, "b.txt", "new").await;
        std::fs::write(b.join("staged.txt"), "x").unwrap();
        run(&b, &["add", "staged.txt"]).await;
        assert!(matches!(
            carry(&a, &b, false).await,
            Err(LinkError::Conflict(_))
        ));
        run(&b, &["reset", "-q"]).await;
        run(&b, &["checkout", "-q", "-b", "side"]).await;
        let side = commit(&b, "s.txt", "side").await;
        run(&b, &["checkout", "-q", "main"]).await;
        run(&a, &["checkout", "-q", "-b", "side"]).await;
        commit(&a, "z.txt", "z").await;
        assert!(matches!(
            carry(&a, &b, false).await,
            Err(LinkError::Conflict(_))
        ));
        assert_eq!(run(&b, &["rev-parse", "side"]).await, side);
        std::fs::write(b.join(".git/MERGE_HEAD"), "x").unwrap();
        run(&a, &["checkout", "-q", "main"]).await;
        assert!(matches!(
            carry(&a, &b, false).await,
            Err(LinkError::Conflict(_))
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn programs_named_by_the_repository_never_run() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a"), dir.path().join("b"));
        repo(&a).await;
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(b.join("a.txt"), "one").unwrap();
        carry(&a, &b, true).await.unwrap();
        let first = look(&b).await.mark.head.unwrap();
        commit(&a, "a.txt", "two, longer").await;

        let ran = dir.path().join("ran");
        let trap = |name: &str| format!("echo {name} >> {}; cat", ran.display());
        let hooks = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        for hook in ["reference-transaction", "post-index-change", "post-rewrite"] {
            use std::os::unix::fs::PermissionsExt;
            let hook = hooks.join(hook);
            std::fs::write(&hook, format!("#!/bin/sh\n{}\n", trap("hook"))).unwrap();
            std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let add = |text: &str| {
            use std::io::Write;
            let mut file = std::fs::File::options()
                .append(true)
                .open(b.join(".git/config"))
                .unwrap();
            file.write_all(text.as_bytes()).unwrap();
        };
        add(&format!(
            "[core]\nhooksPath = {}\nfsmonitor = \"{}\"\nalternateRefsCommand = \"{}\"\n\
             [diff]\nexternal = \"{}\"\n[diff \"x\"]\ncommand = \"{}\"\ntextconv = \"{}\"\n\
             [filter \"x\"]\nclean = \"{}\"\nsmudge = \"{}\"\nrequired = true\n",
            hooks.display(),
            trap("fsmonitor"),
            trap("refs"),
            trap("external"),
            trap("command"),
            trap("textconv"),
            trap("clean"),
            trap("smudge"),
        ));
        std::fs::write(b.join(".gitattributes"), "* filter=x diff=x\n").unwrap();
        std::fs::write(b.join("a.txt"), "two, longer").unwrap();
        let ran = || std::fs::read_to_string(&ran).unwrap_or_default();

        let there = look(&b).await;
        assert!(there.repo);
        assert!(contains(&b, &first, &first).await);
        assert!(bundle(&b, &there.mark, true, &[]).await.unwrap().is_some());
        carry(&a, &b, false).await.unwrap();
        assert_eq!(ran(), "");

        commit(&a, "b.txt", "three").await;
        add(&format!(
            "[url \"ext::sh -c {}% \"]\ninsteadOf = /\n[protocol \"ext\"]\nallow = always\n",
            trap("url").replace(' ', "% "),
        ));
        assert!(carry(&a, &b, false).await.is_err());
        assert_eq!(ran(), "");
    }

    #[tokio::test]
    async fn a_repository_that_would_fetch_the_rest_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        repo(&a).await;
        let mark = look(&a).await.mark;
        run(&a, &["config", "remote.origin.promisor", "true"]).await;
        let info = look(&a).await;
        assert!(!info.repo);
        assert_eq!(info.note.as_deref(), Some(says::GIT_SHALLOW));
        let head = mark.head.clone().unwrap();
        assert!(!contains(&a, &head, &head).await);
        assert!(bundle(&a, &mark, true, &[]).await.is_err());
    }

    #[tokio::test]
    async fn a_folder_inside_another_repository_is_only_files() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        repo(&a).await;
        std::fs::create_dir_all(a.join("inner")).unwrap();
        let info = look(&a.join("inner")).await;
        assert!(!info.repo);
        assert!(info.note.is_some());
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).unwrap();
        assert_eq!(look(&plain).await, GitInfo::default());
    }

    #[test]
    fn the_side_that_moved_leads_and_both_moving_asks() {
        let mark = |branch: &str, head: &str| Mark {
            branch: Some(branch.into()),
            head: Some(head.into()),
        };
        let info = |m: Mark| GitInfo {
            repo: true,
            mark: m,
            ..GitInfo::default()
        };
        let unknown = Ancestry {
            here_has_there: false,
            there_has_here: false,
        };
        let one = mark("main", "1");
        let two = mark("main", "2");
        let side = mark("side", "3");
        let go = |h: &Mark, t: &Mark, agreed: Option<&Mark>, a: &Ancestry| {
            decide(&info(h.clone()), &info(t.clone()), agreed, a)
        };
        assert!(matches!(
            go(&one, &one, None, &unknown),
            GitPlan::Same { .. }
        ));
        assert!(matches!(
            go(&side, &one, Some(&one), &unknown),
            GitPlan::There { create: false, .. }
        ));
        assert!(matches!(
            go(&one, &side, Some(&one), &unknown),
            GitPlan::Here { .. }
        ));
        assert!(matches!(
            go(&side, &two, Some(&one), &unknown),
            GitPlan::Choose { branches: true, .. }
        ));
        assert!(matches!(
            go(&one, &two, None, &unknown),
            GitPlan::Choose {
                branches: false,
                ..
            }
        ));
        let ahead = Ancestry {
            here_has_there: true,
            there_has_here: false,
        };
        assert!(matches!(
            go(&two, &one, None, &ahead),
            GitPlan::There { .. }
        ));
        let nothing = GitInfo::default();
        assert_eq!(decide(&nothing, &nothing, None, &unknown), GitPlan::None);
        assert!(matches!(
            decide(&info(one.clone()), &nothing, None, &unknown),
            GitPlan::There { create: true, .. }
        ));
        let shallow = GitInfo {
            shallow: true,
            ..info(one)
        };
        assert!(matches!(
            decide(&shallow, &nothing, None, &unknown),
            GitPlan::Skip { .. }
        ));
    }

    #[test]
    fn logins_never_travel_with_the_address() {
        assert_eq!(
            without_login("https://me:token@github.com/a/b.git").as_deref(),
            Some("https://github.com/a/b.git")
        );
        assert_eq!(
            without_login("git@github.com:a/b.git").as_deref(),
            Some("git@github.com:a/b.git")
        );
        assert_eq!(without_login("ext::sh -c touch% /tmp/x"), None);
        assert_eq!(without_login("file:///etc"), None);
        assert_eq!(without_login("-oProxyCommand=x@y:z"), None);
        assert_eq!(
            without_login("ssh://git:secret@example.invalid:2222/a.git").as_deref(),
            Some("ssh://git@example.invalid:2222/a.git")
        );
        for odd in [
            "ext::sh -c calc a@b:c",
            "ext::x@y:z",
            "ssh://-oProxyCommand=x/y",
            "ssh://me@-oProxyCommand=x/y",
            "me@-oProxyCommand=x:y",
            "me@host:a\nb",
            "https:///a",
        ] {
            assert_eq!(without_login(odd), None, "{odd}");
        }
    }
}
