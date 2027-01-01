pub mod accounts;
pub mod claude;
pub mod codex;
pub mod codex_app_server;
pub mod parse;
pub mod session;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use futures::stream::BoxStream;

use super::agent::{AgentDef, RuntimeKind};
use super::error::LlmError;
use super::router::{Capacity, CapacitySource};
use super::runtime::AgentRuntime;
use super::types::{TurnEvent, TurnRequest};

pub use accounts::{
    detect, AccountStore, CliAccount, CliDetected, CliKind, SandboxMode, DENY_SHARE, SCRUB_ENV,
    SHARE_LINK,
};
pub use parse::{CliSignal, QuotaSource, RateSnapshot, RateStatus, RateWindow};
pub use session::{LineParser, SpawnSpec, WatchdogConfig};

pub const ERR_CLI_NOT_FOUND: &str = "ERR_CLI_NOT_FOUND";
pub const ERR_CLI_SPAWN: &str = "ERR_CLI_SPAWN";
pub const ERR_CLI_EXIT: &str = "ERR_CLI_EXIT";
pub const ERR_CLI_AUTH: &str = "ERR_CLI_AUTH";
pub const ERR_CLI_ACCOUNT: &str = "ERR_CLI_ACCOUNT";
pub const ERR_CLI_IO: &str = "ERR_CLI_IO";
pub const ERR_CLI_STALLED: &str = "ERR_CLI_STALLED";
pub const ERR_CLI_NO_START: &str = "ERR_CLI_NO_START";
pub use super::router::ERR_CLI_RATE;

#[derive(Debug, Default)]
pub struct CliCapacity {
    per_account: RwLock<HashMap<String, RateSnapshot>>,
}

impl CliCapacity {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, account_id: &str, snapshot: RateSnapshot) {
        if let Ok(mut map) = self.per_account.write() {
            map.insert(account_id.to_string(), snapshot);
        }
    }

    pub fn get(&self, account_id: &str) -> Option<RateSnapshot> {
        self.per_account.read().ok()?.get(account_id).cloned()
    }

    pub fn capacity_of_cli(
        &self,
        account_id: &str,
        disabled: bool,
        cli: Option<CliKind>,
    ) -> Capacity {
        if disabled {
            return Capacity::unavailable();
        }
        let code_specialist = cli == Some(CliKind::Codex);
        match self.get(account_id) {
            Some(snapshot) => Capacity {
                quota_remaining: snapshot.quota_remaining(),
                code_specialist,
                ..Capacity::default()
            },
            None => Capacity {
                code_specialist,
                ..Capacity::default()
            },
        }
    }
}

pub struct CliCapacitySource {
    capacity: Arc<CliCapacity>,
    accounts: Arc<AccountStore>,
}

impl CliCapacitySource {
    pub fn new(capacity: Arc<CliCapacity>, accounts: Arc<AccountStore>) -> Self {
        Self { capacity, accounts }
    }
}

impl CapacitySource for CliCapacitySource {
    fn capacity(&self, candidate: &super::agent::Candidate) -> Capacity {
        match &candidate.runtime {
            super::agent::CandidateRuntime::Cli { account_id } => {
                match self.accounts.get(account_id) {
                    Some(account) => self.capacity.capacity_of_cli(
                        account_id,
                        account.disabled,
                        Some(account.cli),
                    ),
                    None => Capacity::unavailable(),
                }
            }
            super::agent::CandidateRuntime::Native { .. } => Capacity::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CliRuntimeOptions {
    pub partial_messages: bool,
    pub cwd: Option<PathBuf>,
    pub sandbox_root: Option<PathBuf>,
}

impl Default for CliRuntimeOptions {
    fn default() -> Self {
        Self {
            partial_messages: true,
            cwd: None,
            sandbox_root: None,
        }
    }
}

fn conversation_envs(
) -> &'static std::sync::Mutex<HashMap<String, std::collections::BTreeMap<String, String>>> {
    static ENVS: std::sync::OnceLock<
        std::sync::Mutex<HashMap<String, std::collections::BTreeMap<String, String>>>,
    > = std::sync::OnceLock::new();
    ENVS.get_or_init(Default::default)
}

pub fn set_conversation_env(conversation: &str, env: std::collections::BTreeMap<String, String>) {
    conversation_envs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(conversation.to_string(), env);
}

pub fn clear_conversation_env(conversation: &str) {
    conversation_envs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(conversation);
}

pub fn conversation_env(conversation: &str) -> std::collections::BTreeMap<String, String> {
    conversation_envs()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(conversation)
        .cloned()
        .unwrap_or_default()
}

#[derive(Debug, Clone)]
pub struct LaunchPlan {
    pub cwd: Option<PathBuf>,
    pub projectless: bool,
    pub resume: Option<String>,
    pub resume_kind: crate::core::assist::runs::ResumeKind,
    pub mcp_config: Option<PathBuf>,
    pub permission_prompt_tool: Option<String>,
    pub restrict_tools: bool,
    pub external: bool,
    pub lean_project: bool,
    pub effort_flag: bool,
    pub run_mode: Option<super::run_mode::RunMode>,
    pub auto_mode: bool,
    pub approve_for_me: bool,
    pub hook_settings: Option<PathBuf>,
    pub baseline_request: Option<String>,
    pub app_server: Option<AppServerTurn>,
    pub side: Option<SideLaunch>,
    pub at_computer: bool,
    pub strict_mcp: bool,
    pub tool_server: Option<(String, String)>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SideLaunch {
    pub replace_system: bool,
    pub no_persist: bool,
    pub no_tools: bool,
    pub strict_mcp: bool,
}

#[derive(Debug, Clone)]
pub struct AppServerTurn {
    pub agent_id: String,
    pub request_id: String,
    pub conversation: String,
}

pub struct CliRuntime {
    accounts: Arc<AccountStore>,
    capacity: Arc<CliCapacity>,
    options: CliRuntimeOptions,
    binaries: RwLock<HashMap<CliKind, PathBuf>>,
    caps: RwLock<HashMap<CliKind, super::caps::RuntimeCaps>>,
    watchdog: RwLock<WatchdogConfig>,
    pause_probe: Option<PauseProbe>,
    broker: Option<std::sync::Weak<super::broker::ToolBroker>>,
}

pub type PauseProbe = Arc<dyn Fn(&str) -> bool + Send + Sync>;

impl std::fmt::Debug for CliRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CliRuntime")
            .field("accounts", &self.accounts.list().len())
            .finish()
    }
}

impl CliRuntime {
    pub fn new(accounts: Arc<AccountStore>, capacity: Arc<CliCapacity>) -> Self {
        Self {
            accounts,
            capacity,
            options: CliRuntimeOptions::default(),
            binaries: RwLock::new(HashMap::new()),
            caps: RwLock::new(HashMap::new()),
            watchdog: RwLock::new(WatchdogConfig::default()),
            pause_probe: None,
            broker: None,
        }
    }

    pub fn with_broker(mut self, broker: std::sync::Weak<super::broker::ToolBroker>) -> Self {
        self.broker = Some(broker);
        self
    }

    pub fn with_pause_probe(mut self, probe: PauseProbe) -> Self {
        self.pause_probe = Some(probe);
        self
    }

    pub fn set_watchdog(&self, config: WatchdogConfig) {
        if let Ok(mut w) = self.watchdog.write() {
            *w = config;
        }
    }

    pub fn watchdog(&self) -> WatchdogConfig {
        self.watchdog.read().map(|w| *w).unwrap_or_default()
    }

    pub fn set_caps(&self, cli: CliKind, caps: super::caps::RuntimeCaps) {
        if let Ok(mut map) = self.caps.write() {
            map.insert(cli, caps);
        }
    }

    pub async fn caps_of(
        &self,
        cli: CliKind,
        binary: &std::path::Path,
    ) -> super::caps::RuntimeCaps {
        if let Some(c) = self.caps.read().ok().and_then(|m| m.get(&cli).cloned()) {
            return c;
        }
        let probed = super::caps::probe_binary(cli.bin(), binary).await;
        self.set_caps(cli, probed.clone());
        probed
    }

    fn sandbox_dir(&self, bot: &str) -> Option<PathBuf> {
        let root = self
            .options
            .sandbox_root
            .clone()
            .or_else(|| super::roster_store::llm_dir().map(|d| d.join("sandboxes")))?;
        let safe: String = bot
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let dir = root.join(if safe.is_empty() {
            "bot".to_string()
        } else {
            safe
        });
        std::fs::create_dir_all(&dir).ok()?;
        Some(dir)
    }

    pub fn set_binary(&self, cli: CliKind, path: PathBuf) {
        if let Ok(mut map) = self.binaries.write() {
            map.insert(cli, path);
        }
    }

    async fn binary(&self, cli: CliKind) -> Result<PathBuf, LlmError> {
        if let Some(path) = self.binaries.read().ok().and_then(|m| m.get(&cli).cloned()) {
            return Ok(path);
        }
        let found = crate::core::dependencies::find_tool(cli.bin())
            .await
            .ok_or_else(|| {
                LlmError::new(
                    ERR_CLI_NOT_FOUND,
                    format!("`{}` is not installed or not on PATH", cli.bin()),
                )
            })?;
        self.set_binary(cli, found.clone());
        Ok(found)
    }

    fn account(&self, id: &str) -> Result<CliAccount, LlmError> {
        let account = self
            .accounts
            .get(id)
            .ok_or_else(|| LlmError::new(ERR_CLI_ACCOUNT, format!("no CLI account `{id}`")))?;
        if account.disabled {
            return Err(LlmError::new(
                ERR_CLI_ACCOUNT,
                format!("account `{id}` is disabled"),
            ));
        }
        if !account.config_dir.as_os_str().is_empty() && !account.config_dir.is_dir() {
            return Err(LlmError::new(
                ERR_CLI_NOT_FOUND,
                format!(
                    "the config dir of `{id}` is gone: {}",
                    account.config_dir.display()
                ),
            ));
        }
        Ok(account)
    }

    pub fn plan_with(
        &self,
        account: &CliAccount,
        binary: PathBuf,
        req: &TurnRequest,
        system_prompt: Option<String>,
        launch: Option<&LaunchPlan>,
    ) -> (SpawnSpec, Arc<dyn LineParser>) {
        let legacy_cwd =
            || crate::core::llm::code_tools::workspace().or_else(|| self.options.cwd.clone());
        let cwd = match launch {
            Some(l) => l.cwd.clone(),
            None => legacy_cwd(),
        };
        let env = accounts::account_env(account);
        let scrub: Vec<String> = SCRUB_ENV.iter().map(|s| s.to_string()).collect();
        match account.cli {
            CliKind::Claude => {
                let side = launch.and_then(|l| l.side);
                let resume = launch
                    .filter(|_| side.is_none())
                    .and_then(|l| l.resume.clone());
                let (system_prompt, stdin) = match &resume {
                    None if side.is_some() => {
                        let talk: Vec<super::types::Message> = req
                            .messages
                            .iter()
                            .filter(|m| m.role != super::types::Role::System)
                            .cloned()
                            .collect();
                        (system_prompt, claude::render_prompt(&talk))
                    }
                    Some(_) => {
                        let sys = claude::system_text(&req.messages);
                        (
                            (!sys.trim().is_empty()).then_some(sys).or(system_prompt),
                            claude::last_user_text(&req.messages),
                        )
                    }
                    None => (system_prompt, claude::render_prompt(&req.messages)),
                };
                let at_computer = launch.is_some_and(|l| l.at_computer);
                let restrict = launch
                    .map(|l| (l.projectless || l.at_computer) && l.restrict_tools)
                    .unwrap_or(false);
                let external = launch.map(|l| l.external).unwrap_or(false);
                let mcp = launch
                    .and_then(|l| l.mcp_config.as_ref())
                    .map(|p| p.display().to_string());
                let lean = !external
                    && side.is_none()
                    && !restrict
                    && account.sandbox.writes()
                    && launch
                        .map(|l| l.lean_project && !l.projectless)
                        .unwrap_or(false);
                let system_prompt = if lean {
                    Some(match system_prompt {
                        Some(s) if !s.trim().is_empty() => {
                            format!("{s}\n\n{}", claude::PROJECT_BATCHING)
                        }
                        _ => claude::PROJECT_BATCHING.to_string(),
                    })
                } else {
                    system_prompt
                };
                let claude_permission = launch.filter(|_| !external).map(|l| {
                    super::run_mode::claude_permission(
                        l.run_mode.unwrap_or_default().under(account.sandbox),
                        l.auto_mode,
                    )
                });
                let has_prompt_tool = launch.is_some_and(|l| l.permission_prompt_tool.is_some());
                let args = claude::ClaudeArgs {
                    model: model_of(req),
                    system_prompt,
                    max_budget_usd: None,
                    partial_messages: self.options.partial_messages,
                    resume,
                    settings: launch
                        .filter(|_| !external)
                        .and_then(|l| l.hook_settings.as_ref())
                        .map(|p| p.display().to_string()),
                    permission_mode: Some(if external || at_computer {
                        "default"
                    } else {
                        claude_permission
                            .map_or_else(|| claude::permission_mode(account.sandbox), |p| p.flag)
                    }),
                    allowed_tools: if mcp.is_some() {
                        vec![format!(
                            "mcp__{}",
                            crate::core::assist::projection::SERVER_NAME
                        )]
                    } else {
                        Vec::new()
                    },
                    mcp_config: mcp,
                    tools: if external || side.is_some_and(|s| s.no_tools) {
                        Some(String::new())
                    } else if lean {
                        Some(claude::PROJECT_TOOLS.to_string())
                    } else {
                        restrict.then(|| claude::PROJECTLESS_TOOLS.to_string())
                    },
                    disallowed_tools: if external {
                        vec![claude::EXTERNAL_DENIED.to_string()]
                    } else if side.is_some() {
                        vec![claude::NO_MENTIONS_RULE.to_string()]
                    } else if restrict {
                        vec![claude::PROJECTLESS_DENIED.to_string()]
                    } else {
                        Vec::new()
                    },
                    permission_prompt_tool: launch.and_then(|l| l.permission_prompt_tool.clone()),
                    restricted: external,
                    strict_mcp: external
                        || lean
                        || side.is_some_and(|s| s.strict_mcp)
                        || launch.is_some_and(|l| l.at_computer && l.strict_mcp),
                    exclude_dynamic: lean,
                    effort: launch
                        .filter(|l| l.effort_flag)
                        .and_then(|_| {
                            req.params
                                .reasoning_effort
                                .as_deref()
                                .and_then(claude::effort_level)
                                .or(lean.then_some(claude::PROJECT_EFFORT))
                                .or(side.map(|_| claude::SIDE_EFFORT))
                        })
                        .map(String::from),
                    replace_system_prompt: side.is_some_and(|s| s.replace_system),
                    no_session_persistence: side.is_some_and(|s| s.no_persist),
                };
                let mut env = env;
                if side.is_some() {
                    for (k, v) in claude::SIDE_ENV {
                        env.insert(k.to_string(), v.to_string());
                    }
                }
                let spec = SpawnSpec {
                    program: binary,
                    args: claude::argv(&args),
                    env,
                    scrub,
                    cwd,
                    stdin: Some(claude::plain_mentions(&stdin)),
                    ..SpawnSpec::default()
                };
                let parser = claude::ClaudeParser::new(self.options.partial_messages);
                let parser = match claude_permission {
                    Some(p) => parser.with_permission(
                        p.flag == "auto",
                        super::run_mode::denial_note(p.applied, has_prompt_tool),
                    ),
                    None => parser,
                };
                let parser = match launch.and_then(|l| l.baseline_request.clone()) {
                    Some(request) => parser.with_baselines(request),
                    None => parser,
                };
                (spec, Arc::new(parser))
            }
            CliKind::Codex if launch.is_some_and(|l| l.app_server.is_some()) => {
                let l = launch.expect("checked above");
                let turn = l.app_server.clone().expect("checked above");
                let resumed = l.resume.clone();
                let mut instructions = system_prompt.unwrap_or_default();
                let sys = claude::system_text(&req.messages);
                if !sys.trim().is_empty() {
                    if !instructions.is_empty() {
                        instructions.push_str("\n\n");
                    }
                    instructions.push_str(&sys);
                }
                let history: Vec<_> = req
                    .messages
                    .iter()
                    .filter(|m| m.role != super::types::Role::System)
                    .cloned()
                    .collect();
                let last = claude::last_user_text(&req.messages);
                let replay = history
                    .iter()
                    .any(|m| m.role == super::types::Role::Assistant);
                let plan = codex_app_server::AppServerPlan {
                    cwd: cwd.as_ref().map(|p| p.display().to_string()),
                    model: model_of(req),
                    effort: req
                        .params
                        .reasoning_effort
                        .as_deref()
                        .and_then(codex_app_server::effort_of)
                        .or(l.side.map(|_| claude::SIDE_EFFORT.to_string())),
                    instructions: (!instructions.trim().is_empty()).then_some(instructions),
                    resume: resumed,
                    resume_text: last.clone(),
                    fresh_text: if replay {
                        codex::render_prompt(&history)
                    } else {
                        last
                    },
                    effective: Some(l.run_mode.unwrap_or_default().under(
                        if l.side.is_some() || l.at_computer {
                            accounts::SandboxMode::ReadOnly
                        } else {
                            account.sandbox
                        },
                    )),
                };
                let (mut args, mut env) = (vec!["app-server".to_string()], env);
                if l.at_computer {
                    args.extend(codex::without_local_reach(&codex_settings(account)));
                }
                if let Some((url, token)) = &l.tool_server {
                    args.extend(codex::tool_server(url));
                    env.insert(codex::TOOL_SERVER_TOKEN.into(), token.clone());
                }
                let spec = SpawnSpec {
                    program: binary,
                    args,
                    env,
                    scrub,
                    cwd,
                    stdin: Some(plan.prelude()),
                    ..SpawnSpec::default()
                };
                let asker = self.broker.clone().map(|broker| codex_app_server::Asker {
                    broker,
                    agent_id: turn.agent_id,
                    request_id: turn.request_id,
                    conversation: turn.conversation,
                    registry: crate::core::assist::runs::active(),
                });
                (
                    spec,
                    Arc::new(codex_app_server::AppServerParser::new(plan, asker)),
                )
            }
            CliKind::Codex => {
                let at_computer = launch.is_some_and(|l| l.at_computer);
                let permission = launch.map(|l| {
                    let ceiling = if at_computer {
                        accounts::SandboxMode::ReadOnly
                    } else {
                        account.sandbox
                    };
                    super::run_mode::codex_flags(
                        l.run_mode.unwrap_or_default().under(ceiling),
                        l.approve_for_me,
                    )
                });
                let args = codex::CodexArgs {
                    model: model_of(req),
                    cwd: self.options.cwd.as_ref().map(|p| p.display().to_string()),
                    sandbox: account.sandbox.into(),
                    resume: None,
                    permission: permission
                        .as_ref()
                        .map(|(flags, _)| flags.clone())
                        .unwrap_or_default(),
                };
                let (mut line, mut env) = (codex::argv(&args), env);
                if at_computer {
                    line.splice(1..1, codex::without_local_reach(&codex_settings(account)));
                }
                if let Some((url, token)) = launch.and_then(|l| l.tool_server.as_ref()) {
                    line.splice(1..1, codex::tool_server(url));
                    env.insert(codex::TOOL_SERVER_TOKEN.into(), token.clone());
                }
                let spec = SpawnSpec {
                    program: binary,
                    args: line,
                    env,
                    scrub,
                    cwd,
                    stdin: Some(codex::render_prompt(&req.messages)),
                    ..SpawnSpec::default()
                };
                let parser = match permission {
                    Some((_, applied)) => codex::CodexParser::new()
                        .with_denial_note(super::run_mode::denial_note(applied, false)),
                    None => codex::CodexParser::new(),
                };
                (spec, Arc::new(parser))
            }
        }
    }
}

fn codex_settings(account: &CliAccount) -> String {
    let home = if account.config_dir.as_os_str().is_empty() {
        std::env::var_os(CliKind::Codex.config_env())
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|home| home.join(".codex")))
    } else {
        Some(account.config_dir.clone())
    };
    home.and_then(|home| std::fs::read_to_string(home.join("config.toml")).ok())
        .unwrap_or_default()
}

fn model_of(req: &TurnRequest) -> Option<String> {
    let model = req.model.model.trim();
    if model.is_empty() || model == "default" {
        None
    } else {
        Some(model.to_string())
    }
}

#[async_trait]
impl AgentRuntime for CliRuntime {
    async fn turn(
        &self,
        agent: &AgentDef,
        req: TurnRequest,
    ) -> Result<BoxStream<'static, TurnEvent>, LlmError> {
        let RuntimeKind::Cli { cli, account } = &agent.runtime else {
            return Err(LlmError::new(
                ERR_CLI_ACCOUNT,
                format!("agent `{}` is not a CLI agent", agent.id),
            ));
        };
        let kind = CliKind::parse(cli)
            .ok_or_else(|| LlmError::new(ERR_CLI_NOT_FOUND, format!("unknown CLI `{cli}`")))?;
        let account = self.account(account)?;
        if account.cli != kind {
            return Err(LlmError::new(
                ERR_CLI_ACCOUNT,
                format!(
                    "account `{}` is a {} account, not {kind}",
                    account.id, account.cli
                ),
            ));
        }
        let binary = self.binary(kind).await?;
        let system_prompt = if agent.system_prompt.trim().is_empty() {
            None
        } else {
            Some(agent.system_prompt.clone())
        };

        let capacity = self.capacity.clone();
        let account_id = account.id.clone();
        let mut hooks = session::TurnHooks {
            rate: Some(Arc::new(move |snapshot: RateSnapshot| {
                capacity.record(&account_id, snapshot);
            })),
            ..Default::default()
        };

        let turn = super::code_tools::current_turn();
        let registry = crate::core::assist::runs::active();
        let mut launch: Option<LaunchPlan> = None;
        let mut turn_hooks: Option<super::claude_hooks::TurnHooks> = None;
        if let Some(turn) = &turn {
            let caps = self.caps_of(kind, &binary).await;
            let external = crate::core::assist::authority::external(&turn.conversation);
            let at_computer = crate::core::assist::computer::bound(&turn.conversation);
            let workspace = if external {
                None
            } else {
                super::code_tools::workspace_of(&turn.conversation)
            };
            let projectless = workspace.is_none();
            let cwd = workspace.or_else(|| {
                self.sandbox_dir(&if external {
                    format!("external-{}", agent.id)
                } else {
                    agent.id.clone()
                })
            });
            let has_history = req
                .messages
                .iter()
                .any(|m| m.role == super::types::Role::Assistant);
            let mut plan = LaunchPlan {
                cwd: cwd.clone(),
                projectless,
                resume: None,
                resume_kind: if has_history {
                    crate::core::assist::runs::ResumeKind::Replay
                } else {
                    crate::core::assist::runs::ResumeKind::New
                },
                mcp_config: None,
                permission_prompt_tool: None,
                restrict_tools: caps.has_flag("--tools") || caps.has_flag("--disallowedTools"),
                external,
                lean_project: kind == CliKind::Claude
                    && caps.has_flag("--tools")
                    && caps.has_flag("--strict-mcp-config")
                    && caps.has_flag("--exclude-dynamic-system-prompt-sections"),
                effort_flag: kind == CliKind::Claude && caps.has_flag("--effort"),
                run_mode: super::run_mode::of(&turn.conversation),
                auto_mode: caps.permission_modes.iter().any(|m| m == "auto"),
                approve_for_me: caps.has_flag("--approve-for-me"),
                hook_settings: None,
                baseline_request: Some(turn.request.clone()),
                app_server: (kind == CliKind::Codex && codex_app_server::wanted(caps.app_server))
                    .then(|| AppServerTurn {
                        agent_id: agent.id.clone(),
                        request_id: turn.request.clone(),
                        conversation: turn.conversation.clone(),
                    }),
                side: crate::core::llm::router::is_side_conversation(&turn.conversation).then(
                    || SideLaunch {
                        replace_system: caps.has_flag("--system-prompt"),
                        no_persist: caps.has_flag("--no-session-persistence"),
                        no_tools: caps.has_flag("--tools"),
                        strict_mcp: caps.has_flag("--strict-mcp-config"),
                    },
                ),
                at_computer,
                strict_mcp: caps.has_flag("--strict-mcp-config"),
                tool_server: crate::core::assist::projection::current_turn()
                    .filter(|_| at_computer && kind == CliKind::Codex)
                    .map(|p| (p.url, p.token)),
            };
            let native_resume = match kind {
                CliKind::Claude => caps.native_resume,
                CliKind::Codex => plan.app_server.is_some(),
            };
            if let Some(reg) = &registry {
                let pins = crate::core::assist::runs::SessionPins {
                    runtime: format!("cli:{kind}"),
                    account: Some(format!("{}@{}", account.id, account.config_dir.display())),
                    exe_version: caps.version.clone(),
                    cwd: cwd.as_ref().map(|p| p.display().to_string()),
                    context_kind: if projectless {
                        "projectless"
                    } else {
                        "project"
                    }
                    .into(),
                    native_resume,
                };
                match reg.open_session(&turn.conversation, &agent.id, &pins) {
                    Ok((sess, repinned)) => {
                        let resumable = has_history || sess.provider_handle.is_some();
                        if native_resume && !repinned && resumable {
                            if let Some(handle) = sess.provider_handle.clone() {
                                plan.resume = Some(handle);
                                plan.resume_kind = crate::core::assist::runs::ResumeKind::Native;
                            }
                        }
                        let _ = reg.bind_session(
                            &turn.request,
                            &sess.id,
                            plan.resume_kind,
                            plan.cwd
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .as_deref(),
                        );
                        let (r, sid) = (reg.clone(), sess.id.clone());
                        hooks.session = Some(Arc::new(move |handle: String| {
                            let _ = r.set_handle(&sid, &handle);
                        }));
                        let (r, run) = (reg.clone(), turn.request.clone());
                        hooks.spawned = Some(Arc::new(move |pid, launch_id: &str| {
                            let _ = r.set_process(&run, launch_id, pid);
                        }));
                    }
                    Err(e) => tracing::warn!("[cli] session record: {e}"),
                }
            }
            if kind == CliKind::Claude && caps.has_flag("--mcp-config") && plan.side.is_none() {
                if let Some(p) = crate::core::assist::projection::current_turn() {
                    let dir = std::env::temp_dir().join("omniget-mcp");
                    match crate::core::assist::projection::write_mcp_config(&dir, &p.url, &p.token)
                    {
                        Ok(path) => {
                            if caps.interactive_permissions {
                                plan.permission_prompt_tool = Some(format!(
                                    "mcp__{}__{}",
                                    crate::core::assist::projection::SERVER_NAME,
                                    crate::core::assist::projection::PERMISSION_TOOL
                                ));
                            }
                            plan.mcp_config = Some(path);
                        }
                        Err(e) => tracing::warn!("[cli] projection config: {e}"),
                    }
                }
            }
            if kind == CliKind::Claude
                && !external
                && plan.side.is_none()
                && caps.has_flag("--settings")
            {
                match super::claude_hooks::resolve_shim() {
                    Some(shim) => {
                        let policy = super::claude_hooks::Policy {
                            agent: agent.id.clone(),
                            rules_file: super::perm::store_file(),
                            rules: Vec::new(),
                            run_mode: plan.run_mode,
                            workspace: (!projectless).then(|| plan.cwd.clone()).flatten(),
                        };
                        match super::claude_hooks::prepare(
                            &super::claude_hooks::default_root(),
                            &shim,
                            &policy,
                        ) {
                            Ok(h) => {
                                plan.hook_settings = Some(h.settings.clone());
                                turn_hooks = Some(h);
                            }
                            Err(e) => tracing::warn!("[cli] permission hooks: {e}"),
                        }
                    }
                    None => {
                        static SAID: std::sync::atomic::AtomicBool =
                            std::sync::atomic::AtomicBool::new(false);
                        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                            tracing::warn!(
                                "[cli] no hook binary (omniget-hook sidecar / omniget-hook-shim): Claude Code turns run without OmniGet's permission hooks; its permission mode alone judges its tools"
                            );
                        } else {
                            tracing::debug!("[cli] no hook binary: turn without permission hooks");
                        }
                    }
                }
            }
            launch = Some(plan);
        }

        let (mut spec, parser) =
            self.plan_with(&account, binary, &req, system_prompt, launch.as_ref());
        self.watchdog().apply(&mut spec);
        if let Some(turn) = &turn {
            spec.env.extend(conversation_env(&turn.conversation));
        }
        if let (Some(probe), Some(turn)) = (&self.pause_probe, &turn) {
            let (probe, request) = (probe.clone(), turn.request.clone());
            hooks.paused = Some(Arc::new(move || probe(&request)));
        }
        let mcp_config = launch.as_ref().and_then(|l| l.mcp_config.clone());
        if mcp_config.is_some() || turn_hooks.is_some() {
            hooks.cleanup = Some(Arc::new(move || {
                if let Some(path) = &mcp_config {
                    let _ = std::fs::remove_file(path);
                }
                if let Some(h) = &turn_hooks {
                    h.cleanup();
                }
            }));
        }
        let stream = session::spawn_turn_with(spec, parser, req.cancel.clone(), hooks)?;
        let forget = match (&launch, &registry, &turn) {
            (Some(l), Some(reg), Some(t)) if l.resume.is_some() => reg
                .session(&t.conversation, &agent.id)
                .map(|s| (reg.clone(), s.id)),
            _ => None,
        };
        Ok(match forget {
            Some((reg, sid)) => {
                use futures::StreamExt;
                stream
                    .inspect(move |e| {
                        if let TurnEvent::Error { error } = e {
                            let m = error.message.to_ascii_lowercase();
                            if m.contains("no conversation found")
                                || m.contains("session") && m.contains("not found")
                            {
                                let _ = reg.drop_handle(&sid);
                            }
                        }
                    })
                    .boxed()
            }
            None => stream,
        })
    }
}

#[cfg(test)]
#[cfg_attr(not(unix), allow(dead_code))]
mod tests {
    use super::*;
    use crate::core::llm::agent::{AgentRole, Budget, ModelPolicy};

    use crate::core::llm::types::{GenParams, Message, ModelRef, ProviderId, Role};
    #[cfg(unix)]
    use futures::StreamExt;
    use tokio_util::sync::CancellationToken;

    fn tmp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("omniget-cli-rt-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn store_with(root: &std::path::Path, cli: CliKind) -> Arc<AccountStore> {
        let store = AccountStore::at(root.join("accounts.json"));
        store
            .create(CliAccount {
                id: "max-1".into(),
                cli,
                config_dir: root.join("max-1"),
                label: "Max #1".into(),
                disabled: false,
                sandbox: SandboxMode::default(),
            })
            .unwrap();
        Arc::new(store)
    }

    fn cli_agent(cli: &str, account: &str) -> AgentDef {
        AgentDef {
            id: "worker".into(),
            name: "Worker".into(),
            role: AgentRole::Worker,
            system_prompt: "be brief".into(),
            model: ModelPolicy::Fixed {
                model: ModelRef {
                    provider: ProviderId::new("cli"),
                    model: "sonnet".into(),
                },
            },
            tools: vec![],
            skills: vec![],
            budget: Budget::default(),
            runtime: RuntimeKind::Cli {
                cli: cli.into(),
                account: account.into(),
            },
            skin: None,
        }
    }

    fn request(model: &str) -> TurnRequest {
        TurnRequest {
            model: ModelRef {
                provider: ProviderId::new("cli"),
                model: model.into(),
            },
            messages: vec![Message::text(Role::User, "responda ok")],
            tools: vec![],
            params: GenParams::default(),
            cancel: CancellationToken::new(),
            agent_id: Some("worker".into()),
        }
    }

    fn launch_plan() -> LaunchPlan {
        LaunchPlan {
            cwd: None,
            projectless: false,
            resume: None,
            resume_kind: crate::core::assist::runs::ResumeKind::New,
            mcp_config: None,
            permission_prompt_tool: None,
            restrict_tools: true,
            external: false,
            lean_project: false,
            effort_flag: false,
            run_mode: None,
            auto_mode: false,
            approve_for_me: false,
            hook_settings: None,
            baseline_request: None,
            app_server: None,
            side: None,
            at_computer: false,
            strict_mcp: false,
            tool_server: None,
        }
    }

    #[test]
    fn an_agent_at_another_computer_has_no_reach_on_this_one() {
        let root = tmp("at-computer");
        std::fs::write(
            root.join("config.toml"),
            "[mcp_servers.mail]\ncommand = \"mail\"\n",
        )
        .unwrap();
        let launch = LaunchPlan {
            mcp_config: Some(root.join("mcp.json")),
            permission_prompt_tool: Some("mcp__omniget__approve".into()),
            lean_project: true,
            run_mode: Some(crate::core::llm::run_mode::RunMode::FullAccess),
            auto_mode: true,
            approve_for_me: true,
            at_computer: true,
            strict_mcp: true,
            ..launch_plan()
        };
        let line = |cli: CliKind| {
            let account = CliAccount {
                id: "max-1".into(),
                cli,
                config_dir: root.clone(),
                label: "Max #1".into(),
                disabled: false,
                sandbox: SandboxMode::Full,
            };
            let accounts = Arc::new(AccountStore::at(root.join("accounts.json")));
            let runtime = CliRuntime::new(accounts, Arc::new(CliCapacity::new()));
            let (spec, _) = runtime.plan_with(
                &account,
                PathBuf::from("agent"),
                &request("sonnet"),
                None,
                Some(&launch),
            );
            spec.args.join(" ")
        };

        let claude = line(CliKind::Claude);
        assert!(claude.contains("--permission-mode default"), "{claude}");
        assert!(claude.contains("--strict-mcp-config"), "{claude}");
        assert!(
            claude.contains(&format!("--tools {}", claude::PROJECTLESS_TOOLS)),
            "{claude}"
        );

        let codex = line(CliKind::Codex);
        assert!(codex.contains("--sandbox read-only"), "{codex}");
        assert!(codex.contains("features.shell_tool=false"), "{codex}");
        assert!(codex.contains("mcp_servers.mail.enabled=false"), "{codex}");
        assert!(!codex.contains("--approve-for-me"), "{codex}");
    }

    fn claude_spec(root: &std::path::Path, req: &TurnRequest, launch: &LaunchPlan) -> SpawnSpec {
        let account = CliAccount {
            id: "max-1".into(),
            cli: CliKind::Claude,
            config_dir: root.to_path_buf(),
            label: "Max #1".into(),
            disabled: false,
            sandbox: SandboxMode::Full,
        };
        let accounts = Arc::new(AccountStore::at(root.join("accounts.json")));
        CliRuntime::new(accounts, Arc::new(CliCapacity::new()))
            .plan_with(&account, PathBuf::from("claude"), req, None, Some(launch))
            .0
    }

    #[test]
    fn a_turn_without_file_tools_opens_no_file_its_text_names() {
        let root = tmp("mentions");
        let side = SideLaunch {
            replace_system: true,
            no_persist: true,
            no_tools: true,
            strict_mcp: true,
        };
        let turns = [
            LaunchPlan {
                side: Some(side),
                ..launch_plan()
            },
            LaunchPlan {
                external: true,
                projectless: true,
                ..launch_plan()
            },
            LaunchPlan {
                at_computer: true,
                ..launch_plan()
            },
            LaunchPlan {
                projectless: true,
                ..launch_plan()
            },
        ];
        for launch in &turns {
            let spec = claude_spec(&root, &request("sonnet"), launch);
            let at = spec.args.iter().position(|a| a == "--disallowedTools");
            let denied = at.map(|i| spec.args[i + 1].as_str()).unwrap_or_default();
            assert!(denied.ends_with("Read(//**)"), "{launch:?}: {denied}");
            let off = spec.env.get("CLAUDE_CODE_DISABLE_ATTACHMENTS");
            assert_eq!(off.is_some(), launch.side.is_some(), "{launch:?}");
        }
    }

    #[test]
    fn a_turn_with_file_tools_keeps_only_the_mentions_of_its_folder() {
        let root = tmp("mentions-folder");
        let mut req = request("sonnet");
        req.messages = vec![
            Message::text(Role::System, "@/etc/hosts"),
            Message::text(Role::Assistant, "@~/.ssh/id_rsa"),
            Message::text(Role::User, "fix @src/main.rs like @../other/main.rs"),
        ];
        let first = claude_spec(&root, &req, &launch_plan());
        assert_eq!(
            first.stdin.as_deref(),
            Some("System: \\@/etc/hosts\n\nAssistant: \\@~/.ssh/id_rsa\n\nUser: fix @src/main.rs like \\@../other/main.rs")
        );
        assert!(!first.args.iter().any(|a| a.contains("Read(//**)")));
        let resumed = LaunchPlan {
            resume: Some("s-1".into()),
            ..launch_plan()
        };
        assert_eq!(
            claude_spec(&root, &req, &resumed).stdin.as_deref(),
            Some("fix @src/main.rs like \\@../other/main.rs")
        );
    }

    #[test]
    fn only_a_mention_that_leaves_the_folder_turns_into_text() {
        let out = claude::plain_mentions;
        for path in [
            "@/etc/hosts",
            "@~/.ssh/id_rsa",
            "@~",
            "@..",
            "@..#L1",
            "@../secret",
            "@./../secret",
            "@src/../../secret",
            "@src\\..\\..\\secret",
            "@\"/etc/my hosts\"",
            "@\" ~/my notes\"",
            "@\"src/../../my secret\"",
            "@C:\\Users\\ana",
            "@\"C:/Users/ana maria\"",
            "@\\\\server\\share",
            "@files:note://1",
            "@files:note:1",
        ] {
            for before in ["", "see ", "a\n", "a\t", "a。"] {
                let text = format!("{before}{path} ok");
                let safe = format!("{before}\\{path} ok");
                assert_eq!(out(&text), safe);
                assert_eq!(out(&safe), safe);
            }
        }
        for text in [
            "@src/main.rs @.env @. @\"my notes.md\" @a..b",
            "@água/x.md @文档/说明.md @ملف/x.md @документы/x.md @メモ/x.md",
            "ask @ana about @types/node@20 and mail ana@/x",
            "import x from \"@/lib/x\"; (@/lib/x) `@/lib/x`",
            "@@ -1,2 +1,2 @@\nm @ .. => 1\n@media print\n@",
            "@src/main.rs:12 @ana: <a @update:open=\"x\">",
            "@Get(':id/items/:itemId') @app.route(\"/a/<int:b>/c/<int:d>\")",
        ] {
            assert_eq!(out(text), text);
        }
        for long in [
            format!("@{}../../secret", "./".repeat(2000)),
            format!("@\"{}/etc/hosts\"", " ".repeat(2000)),
            format!("@\" {}../secret\"", "./".repeat(256)),
        ] {
            assert_eq!(out(&long), format!("\\{long}"));
        }
    }

    #[test]
    fn a_character_that_is_not_drawn_hides_no_mention() {
        for hidden in [
            '\u{1b}',
            '\u{85}',
            '\u{a0}',
            '\u{ad}',
            '\u{34f}',
            '\u{61c}',
            '\u{115f}',
            '\u{1c89}',
            '\u{200b}',
            '\u{202e}',
            '\u{2800}',
            '\u{3000}',
            '\u{3164}',
            '\u{e000}',
            '\u{fe0f}',
            '\u{feff}',
            '\u{ffa0}',
            '\u{16d40}',
            '\u{e0041}',
        ] {
            for (text, safe) in [
                (format!("a{hidden}@~/x"), format!("a{hidden}\\@~/x")),
                (format!("a @{hidden}/x"), format!("a \\@{hidden}/x")),
                (format!("a @.{hidden}./x"), format!("a \\@.{hidden}./x")),
                (
                    format!("a @{hidden}\"/x y\""),
                    format!("a \\@{hidden}\"/x y\""),
                ),
            ] {
                assert_eq!(claude::plain_mentions(&text), safe, "{hidden:?}");
            }
        }
    }

    #[test]
    fn a_paste_is_read_and_never_acted_on() {
        for text in [
            "!cat notes.txt",
            "\n\u{1b}!cat notes.txt",
            "/Users/ana/a.png",
            "'~/my picture.JPG'",
            "\\/Users/ana/my\\ picture.webp",
            "C:\\Users\\ana\\a.jpeg",
            "/Users/ana/a.pn\\g",
            "/Users/ana/a.png /Users/ana/notes.txt",
            "/Users/ana/notes.txt /Users/ana/a.png",
        ] {
            assert_eq!(claude::plain_paste(text), format!("({text})"));
        }
        for text in [
            "run the tests!",
            "/compact",
            "shots/a.png",
            "compare a.png and /Users/ana/b.png",
        ] {
            assert_eq!(claude::plain_paste(text), text);
        }
        assert_eq!(claude::plain_paste("see @~/x"), "see \\@~/x");
    }

    #[cfg(unix)]
    fn fake_cli_replaying(name: &str, fixture_name: &str) -> PathBuf {
        let fixture_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("cli_fixtures")
            .join(fixture_name);
        let path =
            std::env::temp_dir().join(format!("omniget-replay-{name}-{}.sh", std::process::id()));
        crate::core::process::test_exec::script(
            &path,
            &format!("cat > /dev/null\ncat {}\n", fixture_path.display()),
        );
        path
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_replayed_fixture_runs_a_whole_turn_through_the_runtime() {
        let root = tmp("replay");
        let accounts = store_with(&root, CliKind::Claude);
        let runtime = CliRuntime::new(accounts, Arc::new(CliCapacity::new()));
        let fake = fake_cli_replaying("hello", "claude-2.1.276-hello.jsonl");
        runtime.set_binary(CliKind::Claude, fake.clone());
        let events: Vec<TurnEvent> = runtime
            .turn(&cli_agent("claude", "max-1"), request("sonnet"))
            .await
            .unwrap()
            .collect()
            .await;
        let text: String = events
            .iter()
            .filter_map(|e| match e {
                TurnEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(text, "ok");
        assert!(events.iter().any(|e| matches!(e, TurnEvent::Usage { .. })));
        let _ = std::fs::remove_file(fake);
        let _ = std::fs::remove_dir_all(&root);
    }
}
