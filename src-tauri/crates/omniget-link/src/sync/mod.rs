mod far;
pub mod git;
pub mod plan;
pub mod scan;
pub mod store;
pub mod tree;
pub mod watch;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::book::now_ms;
use crate::error::{LinkError, Result};
use crate::says;
use crate::service::{Event, Service};
use far::{blocking, survey, versions, Far, BATCH};
use git::{Ancestry, Follow, GitInfo, GitPlan, Mark};
use plan::{other_name, resolve, Choice, Conflict, Copy, Direction, Plan, Removal, Sides, Why};
use scan::{clean_path, really_gone, root_of, Entry};
use store::{Last, Project, Store};
use tree::{remove, Ground, Landed};
use watch::Watch;

pub(crate) use far::serve;

const SHOWN: usize = 500;
const TELL_EVERY: Duration = Duration::from_millis(200);
const RETRY_FIRST: Duration = Duration::from_secs(5);
const RETRY_LAST: Duration = Duration::from_secs(120);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Idle,
    Comparing,
    Copying,
    History,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "for", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Waiting {
    Conflicts {
        count: usize,
    },
    Deletes {
        count: usize,
    },
    History {
        here: Mark,
        there: Mark,
        branches: bool,
    },
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub phase: Phase,
    pub files: usize,
    pub files_done: usize,
    pub bytes: u64,
    pub bytes_done: u64,
    pub current: String,
    pub failed: Vec<(String, String)>,
    pub history_note: Option<String>,
    pub error: Option<String>,
    pub watching: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectView {
    #[serde(flatten)]
    pub project: Project,
    pub computer: String,
    pub online: bool,
    pub state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HistoryChoice {
    Here,
    There,
    Skip,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SyncRequest {
    pub choices: HashMap<String, Choice>,
    pub all: Option<Choice>,
    pub deletes: Option<usize>,
    pub history: Option<HistoryChoice>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub sent: usize,
    pub received: usize,
    pub removed: usize,
    pub failed: Vec<(String, String)>,
    pub waiting: Option<Waiting>,
    pub history: Option<Mark>,
    pub history_note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileLine {
    pub path: String,
    pub size: u64,
    pub new: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictLine {
    pub path: String,
    pub why: Why,
    pub here: Option<(u64, i64)>,
    pub there: Option<(u64, i64)>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub send: usize,
    pub send_bytes: u64,
    pub receive: usize,
    pub receive_bytes: u64,
    pub remove_here: usize,
    pub remove_there: usize,
    pub conflicts: usize,
    pub same: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub totals: Totals,
    pub send: Vec<FileLine>,
    pub receive: Vec<FileLine>,
    pub remove_here: Vec<String>,
    pub remove_there: Vec<String>,
    pub conflicts: Vec<ConflictLine>,
    pub impossible: Vec<String>,
    pub notes_here: Vec<String>,
    pub notes_there: Vec<String>,
    pub git: GitPlan,
    pub many_deletes: bool,
}

#[derive(Default)]
pub struct Running {
    state: State,
    cancel: Option<CancellationToken>,
    live: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct Syncs {
    store: Mutex<Option<Arc<Store>>>,
    running: Mutex<HashMap<String, Running>>,
}

struct Compared {
    far: Far,
    root: PathBuf,
    here_git: GitInfo,
    there_git: GitInfo,
    base: usize,
    plan: Plan,
    git: GitPlan,
    normalize: bool,
    notes_here: Vec<String>,
    notes_there: Vec<String>,
}

impl Compared {
    fn blocked(&self, request: &SyncRequest) -> Option<Waiting> {
        if let (
            GitPlan::Choose {
                here,
                there,
                branches,
            },
            None,
        ) = (&self.git, request.history)
        {
            return Some(Waiting::History {
                here: here.clone(),
                there: there.clone(),
                branches: *branches,
            });
        }
        let count = self.plan.removals();
        (self.plan.removes_a_lot(self.base)
            && request.deletes.is_none_or(|allowed| count > allowed))
        .then_some(Waiting::Deletes { count })
    }

    fn undecided(&self) -> Option<Waiting> {
        let count = self.plan.conflicts.len();
        (count > 0).then_some(Waiting::Conflicts { count })
    }
}

async fn compare(service: &Arc<Service>, project: &Project) -> Result<Compared> {
    let store = service.store()?;
    let root = root_of(&project.local)?;
    let (keeper, id) = (store.clone(), project.id.clone());
    let base = blocking(move || keeper.base(&id)).await?;
    let here_git = git::look(&root).await;
    let mut far = Far::open(service, &project.pin, &project.remote).await?;
    let first = base.is_empty();
    let (there, here) = tokio::join!(
        far.list(&project.rules, here_git.repo, first),
        survey(&store, &root, &project.rules, here_git.repo)
    );
    let (listing, theirs) = there?;
    let mut here = here?;
    if listing.normalize != here_git.repo {
        here = survey(&store, &root, &project.rules, listing.normalize).await?;
    }
    let listed: HashSet<&str> = theirs.iter().map(|e| e.path.as_str()).collect();
    let only_here: Vec<String> = here
        .entries
        .iter()
        .filter(|e| !listed.contains(e.path.as_str()))
        .map(|e| e.path.clone())
        .collect();
    let gone = far.gone(&only_here).await?;
    let mut plan = plan::plan(
        &base,
        &Sides {
            here: &here.entries,
            there: &theirs,
            there_is_windows: listing.windows,
            here_is_windows: cfg!(windows),
        },
        &|path| really_gone(&root, path),
        &|path| gone.contains(path),
    );
    plan.only(project.direction);
    let git = history(project, &root, &mut far, &here_git, &listing.git).await?;
    Ok(Compared {
        far,
        root,
        here_git,
        there_git: listing.git,
        base: base.len(),
        plan,
        git,
        normalize: listing.normalize,
        notes_here: here.notes,
        notes_there: listing.notes,
    })
}

async fn history(
    project: &Project,
    root: &Path,
    far: &mut Far,
    here: &GitInfo,
    there: &GitInfo,
) -> Result<GitPlan> {
    let mut ancestry = Ancestry {
        here_has_there: false,
        there_has_here: false,
    };
    if let (Some(ours), Some(theirs)) = (&here.mark.head, &there.mark.head) {
        if ours != theirs {
            ancestry.here_has_there = git::contains(root, ours, theirs).await;
            if !ancestry.here_has_there {
                ancestry.there_has_here = far.contains(theirs, ours).await?;
            }
        }
    }
    let plan = git::decide(here, there, project.git.as_ref(), &ancestry);
    let against = match project.direction {
        Direction::Both => false,
        Direction::Send => matches!(plan, GitPlan::Here { .. }),
        Direction::Receive => matches!(plan, GitPlan::There { .. }),
    };
    if against {
        return Ok(GitPlan::Skip {
            reason: says::ONE_WAY.into(),
        });
    }
    Ok(plan)
}

fn line(copy: &Copy) -> FileLine {
    FileLine {
        path: copy.path.clone(),
        size: copy.from.size,
        new: copy.replaces.is_none(),
    }
}

fn about(entry: &Option<Entry>) -> Option<(u64, i64)> {
    entry.as_ref().map(|e| (e.size, e.modified_ns / 1_000_000))
}

impl Compared {
    fn preview(&self) -> Preview {
        let plan = &self.plan;
        let names = |list: &[Removal]| list.iter().take(SHOWN).map(|r| r.path.clone()).collect();
        let bytes = |list: &[Copy]| list.iter().map(|c| c.from.size).sum();
        Preview {
            totals: Totals {
                send: plan.send.len(),
                send_bytes: bytes(&plan.send),
                receive: plan.receive.len(),
                receive_bytes: bytes(&plan.receive),
                remove_here: plan.remove_here.len(),
                remove_there: plan.remove_there.len(),
                conflicts: plan.conflicts.len(),
                same: plan.settled.len(),
            },
            send: plan.send.iter().take(SHOWN).map(line).collect(),
            receive: plan.receive.iter().take(SHOWN).map(line).collect(),
            remove_here: names(&plan.remove_here),
            remove_there: names(&plan.remove_there),
            conflicts: plan
                .conflicts
                .iter()
                .take(SHOWN)
                .map(|c| ConflictLine {
                    path: c.path.clone(),
                    why: c.why,
                    here: about(&c.here),
                    there: about(&c.there),
                })
                .collect(),
            impossible: plan.impossible.iter().take(SHOWN).cloned().collect(),
            notes_here: self.notes_here.clone(),
            notes_there: self.notes_there.clone(),
            git: self.git.clone(),
            many_deletes: plan.removes_a_lot(self.base),
        }
    }
}

struct Turn {
    service: Arc<Service>,
    id: String,
    cancel: CancellationToken,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.service.sync_state(&self.id, |running| {
            running.state.phase = Phase::Idle;
            running.state.current.clear();
            running.cancel = None;
        });
    }
}

struct Pass<'a> {
    service: &'a Arc<Service>,
    project: &'a Project,
    store: Arc<Store>,
    run: String,
    now: Compared,
    outcome: Outcome,
}

impl Pass<'_> {
    fn begin_copying(&self) {
        let plan = &self.now.plan;
        let all = plan.send.iter().chain(&plan.receive);
        let bytes = all.clone().map(|c| c.from.size).sum();
        let files = all.count();
        self.service.sync_state(&self.project.id, |running| {
            running.state.phase = Phase::Copying;
            running.state.files = files;
            running.state.bytes = bytes;
        });
    }

    fn agreed(
        &self,
        now: Vec<(String, String)>,
        gone: Vec<String>,
    ) -> impl std::future::Future<Output = Result<()>> + Send + 'static {
        let (store, id) = (self.store.clone(), self.project.id.clone());
        blocking(move || store.settle(&id, &now, &gone))
    }

    async fn landed(&mut self, landed: Landed, removed: bool) -> Result<usize> {
        let count = landed.done.len();
        self.outcome.failed.extend(landed.failed);
        if removed {
            let gone = landed.done.into_iter().map(|(path, _)| path).collect();
            self.agreed(Vec::new(), gone).await?;
        } else {
            self.agreed(landed.done, Vec::new()).await?;
        }
        Ok(count)
    }

    async fn ignores(&mut self) -> Result<()> {
        if !self.project.rules.gitignored {
            return Ok(());
        }
        let (here, there) = (&self.now.here_git.ignores, &self.now.there_git.ignores);
        let missing = |from: &[String], to: &[String]| -> Vec<String> {
            let new = from.iter().filter(|rule| !to.contains(rule));
            new.cloned().collect()
        };
        let (coming, going) = (missing(there, here), missing(here, there));
        if self.project.direction != Direction::Send && !coming.is_empty() {
            git::ignore_too(&self.now.root, &coming).await?;
        }
        if self.project.direction != Direction::Receive && !going.is_empty() {
            self.now.far.ignore(going).await?;
        }
        Ok(())
    }

    async fn files(&mut self, both: Vec<(String, Conflict)>) -> Result<()> {
        self.begin_copying();
        let plan = std::mem::take(&mut self.now.plan);
        self.agreed(plan.settled, plan.dropped).await?;
        let place = versions(&self.store, &self.now.root, &self.run);
        let root = self.now.root.clone();
        let ground = Ground {
            root: &root,
            versions: &place,
            normalize: self.now.normalize,
        };
        let meter = Meter::new(self.service, &self.project.id);
        let moved = |path: &str, bytes: u64| meter.moved(path, bytes);
        let (twins, mut send) = self.twins(both, plan.send);
        if !twins.is_empty() {
            let landed = self.now.far.get(&twins, &ground, &moved).await?;
            let missing: HashSet<String> = landed.failed.iter().map(|(p, _)| p.clone()).collect();
            let lost: HashSet<&str> = twins
                .iter()
                .filter(|t| missing.contains(&t.path))
                .map(|t| t.from.path.as_str())
                .collect();
            send.retain(|copy| !lost.contains(copy.path.as_str()));
            self.outcome.received += landed.done.len();
            self.outcome.failed.extend(landed.failed);
        }
        for part in plan.receive.chunks(BATCH) {
            let landed = self.now.far.get(part, &ground, &moved).await?;
            self.outcome.received += self.landed(landed, false).await?;
        }
        for part in send.chunks(BATCH) {
            let landed = self
                .now
                .far
                .put(&root, part, self.now.normalize, &self.run, &moved)
                .await?;
            self.outcome.sent += self.landed(landed, false).await?;
        }
        for part in plan.remove_there.chunks(BATCH) {
            let landed = self.now.far.remove(part, &self.run).await?;
            self.outcome.removed += self.landed(landed, true).await?;
        }
        if !plan.remove_here.is_empty() {
            let (root, place, files) = (root.clone(), place.clone(), plan.remove_here);
            let landed = blocking(move || Ok(remove(&root, &place, &files))).await?;
            self.outcome.removed += self.landed(landed, true).await?;
        }
        Ok(())
    }

    fn twins(&self, both: Vec<(String, Conflict)>, mut send: Vec<Copy>) -> (Vec<Copy>, Vec<Copy>) {
        let owner = self
            .service
            .book
            .get(&self.project.pin)
            .map_or_else(|| "2".into(), |c| c.label().to_string());
        let mut twins = Vec::new();
        for (path, conflict) in both {
            let (Some(here), Some(there)) = (conflict.here, conflict.there) else {
                continue;
            };
            let name = (1..100)
                .map(|n| match n {
                    1 => other_name(&path, &owner),
                    n => other_name(&path, &format!("{owner} {n}")),
                })
                .find(|name| {
                    clean_path(name)
                        .is_some_and(|p| self.now.root.join(p).symlink_metadata().is_err())
                });
            let Some(name) = name else { continue };
            send.push(Copy {
                path,
                from: here,
                replaces: Some((&there).into()),
            });
            twins.push(Copy {
                path: name,
                from: there,
                replaces: None,
            });
        }
        (twins, send)
    }

    async fn history(&mut self, choice: Option<HistoryChoice>) -> Result<()> {
        let (here, there) = (self.now.here_git.clone(), self.now.there_git.clone());
        let forced = matches!(self.now.git, GitPlan::Choose { .. });
        let plan = match (&self.now.git, choice) {
            (GitPlan::Choose { .. }, Some(HistoryChoice::Here)) => GitPlan::There {
                from: there.mark.clone(),
                to: here.mark.clone(),
                create: false,
            },
            (GitPlan::Choose { .. }, Some(HistoryChoice::There)) => GitPlan::Here {
                from: here.mark.clone(),
                to: there.mark.clone(),
                create: false,
            },
            (plan, _) => plan.clone(),
        };
        if matches!(plan, GitPlan::There { .. } | GitPlan::Here { .. }) {
            self.service.sync_state(&self.project.id, |running| {
                running.state.phase = Phase::History;
            });
        }
        let done = match plan {
            GitPlan::There { from, to, create } => {
                let pack = git::bundle(&self.now.root, &to, create, &there.tips).await?;
                let follow = Follow {
                    to,
                    expect: from,
                    create,
                    origin: here.origin.clone(),
                    ignores: here.ignores.clone(),
                };
                self.now.far.follow(pack.as_deref(), &follow).await
            }
            GitPlan::Here { from, to, create } => {
                let pack = self.now.far.history(&to, create, &here.tips).await?;
                let follow = Follow {
                    to,
                    expect: from,
                    create,
                    origin: there.origin.clone(),
                    ignores: there.ignores.clone(),
                };
                git::follow(&self.now.root, pack.as_deref(), &follow).await
            }
            GitPlan::Same { mark } => Ok(mark),
            GitPlan::Skip { reason } => {
                self.outcome.history_note = Some(reason);
                return Ok(());
            }
            GitPlan::None | GitPlan::Choose { .. } => return Ok(()),
        };
        match done {
            Ok(mark) => {
                self.store
                    .change(&self.project.id, |p| p.git = Some(mark.clone()))?;
                self.outcome.history = Some(mark);
                Ok(())
            }
            Err(e) if forced => Err(e),
            Err(e) => {
                self.outcome.history_note = Some(e.to_string());
                Ok(())
            }
        }
    }
}

struct Meter<'a> {
    service: &'a Arc<Service>,
    id: &'a str,
    count: Mutex<(String, usize, u64, Instant)>,
}

impl<'a> Meter<'a> {
    fn new(service: &'a Arc<Service>, id: &'a str) -> Self {
        Self {
            service,
            id,
            count: Mutex::new((String::new(), 0, 0, Instant::now())),
        }
    }

    fn moved(&self, path: &str, bytes: u64) {
        let mut count = lock(&self.count);
        if count.0 != path {
            count.0 = path.to_string();
            count.1 += 1;
        }
        count.2 += bytes;
        if count.3.elapsed() < TELL_EVERY {
            return;
        }
        count.3 = Instant::now();
        let (path, files, bytes) = (count.0.clone(), count.1, count.2);
        drop(count);
        self.service.sync_state(self.id, |running| {
            running.state.current = path;
            running.state.files_done = files.saturating_sub(1);
            running.state.bytes_done = bytes;
        });
    }
}

async fn pass(
    service: &Arc<Service>,
    project: &Project,
    request: &SyncRequest,
) -> Result<(Outcome, bool)> {
    let mut now = compare(service, project).await?;
    let blocked = now.blocked(request);
    if blocked.is_some() {
        let stopped = Outcome {
            waiting: blocked,
            ..Outcome::default()
        };
        return Ok((stopped, false));
    }
    let both = resolve(&mut now.plan, &request.choices, request.all);
    now.plan.only(project.direction);
    let twice = !both.is_empty();
    let undecided = now.undecided();
    let store = service.store()?;
    let run = chrono::Local::now()
        .format("%Y-%m-%d %H.%M.%S%.3f")
        .to_string();
    let mut pass = Pass {
        service,
        project,
        store,
        run,
        now,
        outcome: Outcome::default(),
    };
    pass.ignores().await?;
    pass.files(both).await?;
    pass.history(request.history).await?;
    pass.now.far.conn.writer.close().await;
    pass.outcome.waiting = undecided;
    Ok((pass.outcome, twice))
}

impl Service {
    pub fn store(&self) -> Result<Arc<Store>> {
        let mut store = lock(&self.syncs.store);
        if let Some(store) = &*store {
            return Ok(store.clone());
        }
        let opened = Arc::new(Store::open(self.home())?);
        *store = Some(opened.clone());
        Ok(opened)
    }

    fn sync_state(&self, id: &str, change: impl FnOnce(&mut Running)) {
        change(lock(&self.syncs.running).entry(id.to_string()).or_default());
        self.desk.event(Event::Project { id: id.to_string() });
    }

    fn view(&self, project: Project) -> ProjectView {
        let state = lock(&self.syncs.running)
            .get(&project.id)
            .map(|r| r.state.clone())
            .unwrap_or_default();
        ProjectView {
            computer: self
                .book
                .get(&project.pin)
                .map_or_else(String::new, |c| c.label().to_string()),
            online: self.near(&project.pin),
            state,
            project,
        }
    }

    pub fn projects(&self) -> Result<Vec<ProjectView>> {
        if !self.home().join("sync.db").exists() {
            return Ok(Vec::new());
        }
        let all = self.store()?.projects()?;
        Ok(all.into_iter().map(|p| self.view(p)).collect())
    }

    pub fn project(&self, id: &str) -> Result<ProjectView> {
        Ok(self.view(self.store()?.project(id)?))
    }

    pub(crate) fn any_live(&self) -> bool {
        self.projects()
            .is_ok_and(|all| all.iter().any(|p| p.project.live))
    }

    pub async fn save_project(self: &Arc<Self>, mut project: Project) -> Result<ProjectView> {
        let root = root_of(&project.local)?;
        if self.book.get(&project.pin).is_none() {
            return Err(LinkError::NotFound(says::CHOOSE_COMPUTER.into()));
        }
        if project.remote.trim().is_empty() {
            return Err(LinkError::Invalid(says::CHOOSE_REMOTE.into()));
        }
        if !root.is_dir() {
            if !root.parent().is_some_and(Path::is_dir) {
                return Err(LinkError::NotFound(root.display().to_string()));
            }
            std::fs::create_dir(&root)?;
        }
        project.local = root.display().to_string();
        project.remote = project.remote.trim().to_string();
        project.name = project.name.trim().chars().take(80).collect();
        if project.name.is_empty() {
            project.name = root
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
        }
        let store = self.store()?;
        let all = store.projects()?;
        let twin = all.iter().any(|other| {
            other.id != project.id && other.pin == project.pin && other.local == project.local
        });
        if twin {
            return Err(LinkError::Conflict(says::FOLDER_TWICE.into()));
        }
        match all.iter().find(|other| other.id == project.id) {
            Some(before) => {
                let moved = before.local != project.local
                    || before.remote != project.remote
                    || before.pin != project.pin;
                if moved {
                    self.stop_sync(&project.id);
                    store.forget_base(&project.id)?;
                    project.git = None;
                    project.last = None;
                } else {
                    project.git.clone_from(&before.git);
                    project.last.clone_from(&before.last);
                }
            }
            None => {
                project.id = uuid::Uuid::new_v4().simple().to_string();
                project.git = None;
                project.last = None;
            }
        }
        store.save(&project)?;
        self.follow_projects(Some(&project.id))?;
        self.settle().await?;
        self.sync_state(&project.id, |_| {});
        self.project(&project.id)
    }

    pub async fn remove_project(self: &Arc<Self>, id: &str) -> Result<bool> {
        let gone = self.store()?.remove(id)?;
        if let Some(running) = lock(&self.syncs.running).remove(id) {
            if let Some(cancel) = running.cancel {
                cancel.cancel();
            }
            if let Some(live) = running.live {
                live.abort();
            }
        }
        self.desk.event(Event::Project { id: id.to_string() });
        self.settle().await?;
        Ok(gone)
    }

    fn turn(self: &Arc<Self>, id: &str) -> Result<Turn> {
        let cancel = CancellationToken::new();
        let mut running = lock(&self.syncs.running);
        let entry = running.entry(id.to_string()).or_default();
        if entry.cancel.is_some() {
            return Err(LinkError::Conflict(says::ALREADY_SYNCING.into()));
        }
        entry.cancel = Some(cancel.clone());
        let watching = entry.state.watching;
        entry.state = State {
            phase: Phase::Comparing,
            watching,
            ..State::default()
        };
        drop(running);
        self.desk.event(Event::Project { id: id.to_string() });
        Ok(Turn {
            service: self.clone(),
            id: id.to_string(),
            cancel,
        })
    }

    pub async fn compare_project(self: &Arc<Self>, id: &str) -> Result<Preview> {
        let store = self.store()?;
        let project = store.project(id)?;
        let turn = self.turn(id)?;
        let now = tokio::select! {
            () = turn.cancel.cancelled() => Err(LinkError::Closed),
            done = compare(self, &project) => done,
        }?;
        let waiting = now
            .blocked(&SyncRequest::default())
            .or_else(|| now.undecided());
        store.change(id, |p| {
            if let Some(last) = &mut p.last {
                last.waiting = waiting;
                last.error = None;
            }
        })?;
        Ok(now.preview())
    }

    pub async fn sync_project(self: &Arc<Self>, id: &str, request: SyncRequest) -> Result<Outcome> {
        let store = self.store()?;
        let project = store.project(id)?;
        let turn = self.turn(id)?;
        let work = async {
            let (mut outcome, twice) = pass(self, &project, &request).await?;
            if twice {
                let project = store.project(id)?;
                let (second, _) = pass(self, &project, &SyncRequest::default()).await?;
                outcome.sent += second.sent;
                outcome.failed.extend(second.failed);
            }
            Ok(outcome)
        };
        let done = tokio::select! {
            () = turn.cancel.cancelled() => Err(LinkError::Closed),
            done = work => done,
        };
        let cancelled = turn.cancel.is_cancelled();
        self.sync_state(id, |running| match &done {
            Ok(outcome) => {
                running.state.failed = outcome.failed.iter().take(SHOWN).cloned().collect();
                running.state.history_note.clone_from(&outcome.history_note);
            }
            Err(_) if cancelled => {}
            Err(e) => running.state.error = Some(e.to_string()),
        });
        if !cancelled {
            let _ = store.change(id, |p| p.last.get_or_insert_default().take_in(&done));
        }
        done
    }

    pub fn stop_sync(&self, id: &str) -> bool {
        lock(&self.syncs.running)
            .get(id)
            .and_then(|r| r.cancel.as_ref())
            .map(CancellationToken::cancel)
            .is_some()
    }

    pub fn versions_of(&self, id: &str) -> Result<PathBuf> {
        let store = self.store()?;
        let project = store.project(id)?;
        Ok(store.versions_home(&root_of(&project.local)?))
    }

    pub fn follow_projects(self: &Arc<Self>, changed: Option<&str>) -> Result<()> {
        if !self.home().join("sync.db").exists() {
            return Ok(());
        }
        for project in self.store()?.projects()? {
            let mut running = lock(&self.syncs.running);
            let entry = running.entry(project.id.clone()).or_default();
            let restart = changed == Some(project.id.as_str());
            if let Some(live) = entry
                .live
                .take_if(|l| restart || !project.live || l.is_finished())
            {
                live.abort();
                entry.state.watching = false;
            }
            if project.live && entry.live.is_none() {
                let (service, id) = (self.clone(), project.id.clone());
                entry.live = Some(tokio::spawn(async move { service.stay(id).await }));
            }
        }
        Ok(())
    }

    async fn stay(self: Arc<Self>, id: String) {
        let mut wait = RETRY_FIRST;
        loop {
            let Ok(project) = self.store().and_then(|s| s.project(&id)) else {
                return;
            };
            if !project.live {
                return;
            }
            let started = Instant::now();
            let ended = self.stay_once(&project).await;
            self.sync_state(&id, |running| {
                running.state.watching = false;
                if let Err(e) = &ended {
                    running.state.error = Some(e.to_string());
                }
            });
            wait = if started.elapsed() > RETRY_LAST {
                RETRY_FIRST
            } else {
                (wait * 2).min(RETRY_LAST)
            };
            tokio::select! {
                () = self.someone_came() => tokio::time::sleep(Duration::from_secs(2)).await,
                () = tokio::time::sleep(wait) => {}
            }
        }
    }

    async fn stay_once(self: &Arc<Self>, project: &Project) -> Result<()> {
        self.keep_going(&project.id).await?;
        let root = root_of(&project.local)?;
        let rules = project.rules.clone();
        let here = blocking(move || Watch::start(&root, &rules)).await?;
        let mut far = Far::open(self, &project.pin, &project.remote).await?;
        far.watch(&project.rules).await?;
        self.sync_state(&project.id, |running| {
            running.state.watching = true;
            running.state.error = None;
        });
        loop {
            self.keep_going(&project.id).await?;
            tokio::select! {
                () = here.changed() => {}
                news = far.news() => news?,
            }
        }
    }

    async fn keep_going(self: &Arc<Self>, id: &str) -> Result<()> {
        loop {
            match self.sync_project(id, SyncRequest::default()).await {
                Err(LinkError::Conflict(_)) => tokio::time::sleep(Duration::from_secs(2)).await,
                Err(LinkError::Closed) if !self.syncing(id) => return Ok(()),
                done => return done.map(|_| ()),
            }
        }
    }

    fn syncing(&self, id: &str) -> bool {
        lock(&self.syncs.running)
            .get(id)
            .is_some_and(|r| r.cancel.is_some())
    }
}

impl Last {
    fn take_in(&mut self, done: &Result<Outcome>) {
        self.error = done.as_ref().err().map(ToString::to_string);
        self.waiting = None;
        let Ok(o) = done else {
            return;
        };
        self.waiting.clone_from(&o.waiting);
        if !matches!(
            o.waiting,
            Some(Waiting::Deletes { .. } | Waiting::History { .. })
        ) {
            self.at_ms = now_ms();
        }
        if o.sent + o.received + o.removed > 0 {
            (self.sent, self.received, self.removed) = (o.sent, o.received, o.removed);
        }
    }
}
