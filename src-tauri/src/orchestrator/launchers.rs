//! Real worker launchers for build jobs (T-012): turns a `WorkerContext` into a running
//! worker inside its task worktree. CLI tools (Claude Code, Antigravity, Codex) run as child
//! processes in a Windows Job Object (`providers::process`); raw models (Anthropic API,
//! Grok API, Ollama, FreeLLMAPI, Strata) run in the hub's own tool loop
//! (`harness::run_tool_loop`), confined to the worktree. Registered by
//! `register_real_providers`, called from lib.rs.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::driver::{
    ORCHESTRATOR_ALLOWED_TOOLS, ORCHESTRATOR_DISALLOWED_TOOLS, OrchestratorBackend,
    OrchestratorContext, OrchestratorLauncher, SUBAGENT_TOOLS,
};
use super::engine::{OrchestratorState, WorkerContext, WorkerLauncher};
use crate::approvals::{ApprovalSession, ApprovalSource, Approvals};
use crate::chats::runs::find_claude;
use crate::extensions::roots::Roots;
use crate::harness::cancel::CancelToken;
use crate::harness::raw_models::{AnthropicRawModel, OpenAiCompatRawModel};
use crate::harness::sandbox::CommandAllowlist;
use crate::harness::{HarnessConfig, RawModel, run_tool_loop};
use crate::providers::credentials::{CredentialStore, load_provider_key};
use crate::providers::process::{self, CliCommand, Limits};
use crate::providers::strata::{self, StrataHarness};
use crate::providers::{
    Effort, PermissionMode, RunningTask, antigravity, claude_cli, grok, grok_acp, ollama, openai,
};
use crate::rules::deliver::{check_job_fit, text_for, with_rules};
use crate::rules::{Audience, Loads};

/// Anthropic API root for raw-model workers.
const ANTHROPIC_API_BASE: &str = "https://api.anthropic.com";

/// How a worker is run, chosen from its provider and roster harness by `plan_launch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchPlan {
    /// `claude -p` in the worktree, optionally pointed at a local backend via env.
    ClaudeCli(Backend),
    /// `agy` in the worktree.
    AntigravityCli,
    /// `codex exec` in the worktree (T-071).
    CodexCli,
    /// `grok agent stdio` in the worktree (T-230).
    GrokCli,
    /// The hub's tool loop driving a raw model.
    ToolLoop(Backend),
    /// The hub's tool loop driving xAI's Grok API (cannot run through Claude Code).
    GrokApiToolLoop,
}

/// Which model service a worker talks to; shared with hub chats since T-034.
pub use crate::providers::claude_backend::Backend;

/// Maps a roster provider (`claudeCode`, `anthropicApi`, `ollama`, ...) and harness
/// (`claudeCode`, `hubToolLoop`, `agyCli`, `native`) to a launch plan. Local backends run
/// in the hub's tool loop unless the roster says `claudeCode`. Called by
/// `RealLauncher::launch`; kept pure so it can be tested.
pub fn plan_launch(provider: &str, harness: Option<&str>) -> Result<LaunchPlan, String> {
    let p = provider.trim().to_ascii_lowercase();
    let h = harness.map(|h| h.trim().to_ascii_lowercase());
    let via_claude = h.as_deref() == Some("claudecode");
    let backend = match p.as_str() {
        "claudecode" | "claude_code" | "claude-code" => {
            return Ok(LaunchPlan::ClaudeCli(Backend::Anthropic));
        }
        "antigravity" | "agy" => return Ok(LaunchPlan::AntigravityCli),
        "grok" => return Ok(LaunchPlan::GrokCli),
        "anthropicapi" | "anthropic" => Backend::AnthropicApi,
        "ollama" => Backend::Ollama,
        "freellmapi" | "freellm" => Backend::FreeLlm,
        "strata" => Backend::Strata,
        "codex" | "codexcli" => return Ok(LaunchPlan::CodexCli),
        "grokapi" | "grok_api" | "xai" => {
            if via_claude {
                return Err(
                    "Claude Code can't use the Grok API. Use the hub tool loop instead.".into(),
                );
            }
            return Ok(LaunchPlan::GrokApiToolLoop);
        }
        "openai" => {
            return Err(
                "OpenAI API workers are not supported yet. Use Codex for OpenAI models.".into(),
            );
        }
        other => return Err(format!("unknown provider '{other}'")),
    };
    Ok(if via_claude {
        LaunchPlan::ClaudeCli(backend)
    } else {
        LaunchPlan::ToolLoop(backend)
    })
}

/// What is left of the job's cost limit for one more Claude Code worker, as its
/// `--max-budget-usd` (T-073); `None` without a limit. Claude Code counts only its own run,
/// so it gets the rest of the job's cap, not the whole cap. Never below a cent: a job at its
/// limit is stopped by the hub, and a zero budget would read as no budget.
pub fn remaining_budget(limit: Option<f64>, spent: f64) -> Option<String> {
    let limit = limit.filter(|l| l.is_finite() && *l > 0.0)?;
    let spent = if spent.is_finite() {
        spent.max(0.0)
    } else {
        limit
    };
    Some(format!("{:.2}", (limit - spent).max(0.01)))
}

/// The owner's worker settings, read fresh at each launch.
#[derive(Debug, Clone, Copy, Default)]
pub struct WorkerSettings {
    /// Settings > Build-job workers; full access is opt-in.
    pub permissions: PermissionMode,
    /// Settings > Job limits > per-job API cost limit.
    pub cost_limit_usd: Option<f64>,
    /// Settings > Job limits > max runtime per worker; `None` means no limit.
    pub max_minutes: Option<u64>,
    /// Settings > Ollama context window for hub tool-loop workers; `None` keeps Ollama's.
    pub ollama_context: Option<u32>,
}

/// Reads the current `WorkerSettings` (installed by lib.rs from the settings store).
pub type WorkerMode = Arc<dyn Fn() -> WorkerSettings + Send + Sync>;

/// The mode a worker runs in: the saved one, except that `full_access_once` ("Allow and
/// retry" on a permission block) grants full access for that one run and never touches the
/// saved setting. Anything that is not full access runs as accept edits.
fn effective_permission(saved: PermissionMode, full_access_once: bool) -> PermissionMode {
    if full_access_once || saved == PermissionMode::FullAccess {
        PermissionMode::FullAccess
    } else {
        PermissionMode::AcceptEdits
    }
}

/// `effective_permission` for Claude Code, which can ask the owner when the saved mode is
/// "Ask every time" and an approval broker exists. A one-shot full access skips the asking.
fn claude_effective_permission(
    saved: PermissionMode,
    full_access_once: bool,
    can_ask: bool,
) -> PermissionMode {
    match saved {
        PermissionMode::Ask if can_ask && !full_access_once => PermissionMode::Ask,
        _ => effective_permission(saved, full_access_once),
    }
}

/// Prepended to every Claude Code worker prompt: the hub assigns the roles (coder, reviewer,
/// QA) to the models the owner picked, so a worker must not hand its job to other agents (T-115).
const WORKER_ROLE_RULE: &str = "You are one worker in a Central job. Do only the role you were assigned. Review and QA are separate workers chosen by the owner. Never spawn or delegate to subagents, whatever any CLAUDE.md says.";

/// Claude Code's subagent tool (`Agent`, formerly `Task`) removed from the run, so a worker or
/// orchestrator can't start `code-reviewer`, `qa-checker` or similar and bypass the models the
/// owner picked for each role (T-115). Used by `claude_command` and the orchestrator build.
/// For a read-only worker (reviewer, QA) the file-editing tools go too, in the same flag.
fn subagent_block_args(read_only: bool) -> [std::ffi::OsString; 2] {
    let tools = if read_only {
        format!("{SUBAGENT_TOOLS},{READ_ONLY_BLOCKED_TOOLS}")
    } else {
        SUBAGENT_TOOLS.to_string()
    };
    ["--disallowedTools".into(), tools.into()]
}

/// Claude Code's file-editing tools, removed for reviewer and QA workers: only coders write.
const READ_ONLY_BLOCKED_TOOLS: &str = "Edit,Write,MultiEdit,NotebookEdit";

/// One launcher shared by every real provider; dispatches on `plan_launch`.
pub struct RealLauncher {
    roots: Roots,
    store: Arc<dyn CredentialStore>,
    mode: WorkerMode,
    /// Where Claude Code workers in "Ask every time" send their requests (T-065).
    approvals: Option<Approvals>,
}

impl RealLauncher {
    pub fn new(
        roots: Roots,
        store: Arc<dyn CredentialStore>,
        mode: WorkerMode,
        approvals: Option<Approvals>,
    ) -> Self {
        Self {
            roots,
            store,
            mode,
            approvals,
        }
    }

    /// File edits only unless the owner opted in to full access in Settings, or allowed it for
    /// this one run (`full_access_once`). Antigravity and the hub's tool loop can't ask, so
    /// "Ask every time" keeps them on file edits.
    fn permission(&self, full_access_once: bool) -> PermissionMode {
        effective_permission((self.mode)().permissions, full_access_once)
    }

    /// `permission` for a worker run: reviewer and QA workers (`read_only`) always get the
    /// read-only mode (Codex `read-only` sandbox, Antigravity `plan`), never edits or full access.
    fn worker_permission(&self, ctx: &WorkerContext) -> PermissionMode {
        if ctx.read_only {
            PermissionMode::Plan
        } else {
            self.permission(ctx.full_access)
        }
    }

    /// `permission`, except that Claude Code workers in "Ask every time" ask the owner
    /// through the approval broker (T-065).
    fn claude_permission(&self, full_access_once: bool) -> PermissionMode {
        claude_effective_permission(
            (self.mode)().permissions,
            full_access_once,
            self.approvals.is_some(),
        )
    }

    fn claude_command(
        &self,
        ctx: &WorkerContext,
        backend: Backend,
        mode: PermissionMode,
        approval: Option<&ApprovalSession>,
    ) -> Result<CliCommand, String> {
        let program = find_claude(&self.roots.home)
            .ok_or_else(|| "Claude Code (claude.exe) was not found on PATH.".to_string())?;
        let prompt = format!(
            "{WORKER_ROLE_RULE}

{}",
            ctx.prompt
        );
        let mut cmd = claude_cli::new_command(
            program,
            ctx.worktree_path.clone(),
            &prompt,
            mode,
            &ctx.model,
            parse_effort(ctx.effort.as_deref()),
        );
        cmd.args.extend(subagent_block_args(ctx.read_only));
        // Only the MCP servers the job shares, never the owner's global ones. A worker that
        // asks gets one config holding those servers plus the approval server.
        match approval {
            Some(a) => {
                a.arm(&mut cmd, mode);
            }
            None => {
                if let Some(path) = &ctx.mcp_config_path {
                    cmd.args.push("--mcp-config".into());
                    cmd.args.push(path.clone().into_os_string());
                }
            }
        }
        cmd.args.push("--strict-mcp-config".into());
        // Real API spend: Claude Code also stops itself once it has spent what is left of
        // the job's cost limit. Only on the saved key: on the owner's sign-in Claude Code
        // can still find a key in the environment, which the hub's meter catches instead.
        if backend == Backend::AnthropicApi
            && let Some(budget) =
                remaining_budget((self.mode)().cost_limit_usd, ctx.job_api_cost_usd)
        {
            cmd.args.push("--max-budget-usd".into());
            cmd.args.push(budget.into());
        }
        // Worker-only environment (shared with chats, T-034): the owner's Claude Code
        // settings are never touched.
        crate::providers::claude_backend::apply(
            &mut cmd,
            backend,
            self.store.as_ref(),
            Some(&ctx.model),
        )?;
        // The rules Claude Code doesn't load itself (T-133).
        crate::rules::deliver::arm_job_claude(&mut cmd, Audience::Subagent)?;
        Ok(cmd)
    }

    /// `codex exec` in the worktree, with the job's shared MCP servers and the owner's
    /// worker permission as the Codex sandbox. Signs in with the owner's own Codex login
    /// when there is one; otherwise with the saved OpenAI API key, set only in this
    /// worker's environment (`CODEX_API_KEY`).
    fn codex_command(&self, ctx: &WorkerContext) -> Result<CliCommand, String> {
        let codex = openai::find_codex_program()
            .ok_or_else(|| "The Codex CLI (codex) was not found on PATH.".to_string())?;
        let model = ctx.model.trim();
        let mut cmd = openai::codex_command(
            codex.program,
            ctx.worktree_path.clone(),
            &with_rules(
                &ctx.prompt,
                &ctx.worktree_path,
                Loads::Codex,
                Audience::Subagent,
            ),
            (!model.is_empty() && model != "default").then_some(model),
            parse_effort(ctx.effort.as_deref()),
            self.worker_permission(ctx),
        );
        // `node codex.js` when the npm shim was bypassed.
        cmd.args.splice(0..0, codex.prefix);
        if let Some(path) = &ctx.mcp_config_path {
            let text = std::fs::read_to_string(path)
                .map_err(|e| format!("Couldn't read the job's MCP servers: {e}."))?;
            let config: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| format!("The job's MCP server list is not valid JSON: {e}."))?;
            openai::codex_mcp_overrides(&mut cmd, &config)?;
        }
        if !openai::codex_logged_in(&self.roots.codex_dir()) {
            let key = load_provider_key(self.store.as_ref(), "openai")?.ok_or_else(|| {
                "Codex isn't signed in. Run `codex login`, or add an OpenAI API key in Settings > Providers."
                    .to_string()
            })?;
            cmd.env
                .push(("CODEX_API_KEY".into(), key.expose().to_string()));
        }
        Ok(cmd)
    }

    fn anthropic_key(&self) -> Result<crate::providers::credentials::SecretString, String> {
        load_provider_key(self.store.as_ref(), "anthropic")?.ok_or_else(|| {
            "No Anthropic API key is saved. Add one in Settings > Providers.".to_string()
        })
    }

    /// What `strata connect` reports for this PC (base URL, model, worker env).
    fn strata_connect(&self) -> Result<strata::StrataConnect, String> {
        let bin = strata::find_strata()
            .ok_or_else(|| "Strata (strata.exe) was not found.".to_string())?;
        strata::read_connect(&bin, StrataHarness::ClaudeCode, Duration::from_secs(15))
    }

    /// Builds an OpenAI-compatible `RawModel` for xAI's Grok API using the saved `xai` key.
    /// Fails before making a request if no Grok API key is configured. Called by
    /// `RealLauncher::start` and `OrchestratorLauncher::build`.
    fn grok_api_model(
        &self,
        model_name: &str,
        cancel: CancelToken,
    ) -> Result<Arc<dyn RawModel>, String> {
        let key = load_provider_key(self.store.as_ref(), "xai")?.ok_or_else(|| {
            "No Grok API key is saved. Add one in Settings > Providers.".to_string()
        })?;
        Ok(Arc::new(OpenAiCompatRawModel::new(
            openai::GROK_API_BASE_URL.to_string(),
            Some(key),
            model_name.to_string(),
            cancel,
        )))
    }

    fn raw_model(
        &self,
        ctx: &WorkerContext,
        backend: Backend,
    ) -> Result<Arc<dyn RawModel>, String> {
        self.build_raw_model(
            &ctx.model,
            ctx.effort.as_deref(),
            ctx.cancel.clone(),
            backend,
        )
    }

    fn build_raw_model(
        &self,
        model_name: &str,
        effort: Option<&str>,
        cancel: CancelToken,
        backend: Backend,
    ) -> Result<Arc<dyn RawModel>, String> {
        let model = model_name.to_string();
        let compat = |base: &str, token: Option<&str>| -> Result<Arc<dyn RawModel>, String> {
            let bearer = match token {
                Some(name) => load_provider_key(self.store.as_ref(), name)?,
                None => None,
            };
            Ok(Arc::new(OpenAiCompatRawModel::new(
                format!("{}/v1", base.trim_end_matches('/')),
                bearer,
                model.clone(),
                cancel.clone(),
            )))
        };
        match backend {
            Backend::Anthropic | Backend::AnthropicApi => {
                let key = self.anthropic_key()?;
                Ok(Arc::new(AnthropicRawModel::new(
                    ANTHROPIC_API_BASE.into(),
                    key,
                    model,
                    effort.map(str::to_string),
                    cancel,
                )))
            }
            Backend::Ollama => Ok(Arc::new(
                OpenAiCompatRawModel::new(
                    format!(
                        "{}/v1",
                        ollama::normalize_base_url(None).trim_end_matches('/')
                    ),
                    None,
                    model,
                    cancel,
                )
                .with_ollama_context((self.mode)().ollama_context),
            )),
            Backend::FreeLlm => {
                let base = crate::providers::central_api::base_url();
                if base.is_empty() {
                    return Err(crate::providers::central_api::NOT_CONNECTED.into());
                }
                compat(&base, Some("freellm"))
            }
            // The URL Strata reports for this PC; its default when that can't be read.
            Backend::Strata => {
                let base = self
                    .strata_connect()
                    .map(|c| c.base_url)
                    .unwrap_or_else(|_| strata::DEFAULT_BASE_URL.to_string());
                compat(&base, None)
            }
        }
    }
}

/// Session-only Antigravity settings granting permission only to the ephemeral `central-hub` MCP server.
const AGY_ORCHESTRATOR_SETTINGS: &str =
    r#"{"permissions":{"allow":["mcp(central-hub:*)","mcp(central-hub/*)","mcp(central-hub)"]}}"#;

impl OrchestratorLauncher for RealLauncher {
    fn build(&self, ctx: &OrchestratorContext) -> Result<OrchestratorBackend, String> {
        let source = ctx.provider.trim().to_ascii_lowercase();
        check_job_fit(&ctx.repo_path, Audience::Main, &source, &ctx.model)?;
        match ctx.provider.trim().to_ascii_lowercase().as_str() {
            "claudecode" | "claude_code" | "claude-code" => {
                let program = find_claude(&self.roots.home)
                    .ok_or_else(|| "Claude Code (claude.exe) was not found on PATH.".to_string())?;
                let mut cmd = claude_cli::new_command(
                    program,
                    ctx.repo_path.clone(),
                    "",
                    PermissionMode::AcceptEdits,
                    &ctx.model,
                    parse_effort(ctx.effort.as_deref()),
                );
                cmd.args.extend([
                    "--allowedTools".into(),
                    ORCHESTRATOR_ALLOWED_TOOLS.into(),
                    "--disallowedTools".into(),
                    ORCHESTRATOR_DISALLOWED_TOOLS.into(),
                ]);
                crate::rules::deliver::arm_job_claude(&mut cmd, Audience::Main)?;
                Ok(OrchestratorBackend::ClaudeCli(cmd))
            }
            "anthropicapi" | "anthropic" => {
                Ok(OrchestratorBackend::RawModel(self.build_raw_model(
                    &ctx.model,
                    ctx.effort.as_deref(),
                    ctx.cancel.clone(),
                    Backend::AnthropicApi,
                )?))
            }
            "ollama" => Ok(OrchestratorBackend::RawModel(self.build_raw_model(
                &ctx.model,
                ctx.effort.as_deref(),
                ctx.cancel.clone(),
                Backend::Ollama,
            )?)),
            "freellmapi" | "freellm" => Ok(OrchestratorBackend::RawModel(self.build_raw_model(
                &ctx.model,
                ctx.effort.as_deref(),
                ctx.cancel.clone(),
                Backend::FreeLlm,
            )?)),
            "strata" => Ok(OrchestratorBackend::RawModel(self.build_raw_model(
                &ctx.model,
                ctx.effort.as_deref(),
                ctx.cancel.clone(),
                Backend::Strata,
            )?)),
            "grokapi" | "grok_api" | "xai" => Ok(OrchestratorBackend::RawModel(
                self.grok_api_model(&ctx.model, ctx.cancel.clone())?,
            )),
            "antigravity" | "agy" => {
                let exe = self.roots.agy_exe();
                if !exe.is_file() {
                    return Err(
                        "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                    );
                }
                let model = agy_model(&ctx.model, ctx.effort.as_deref());
                let mut cmd = antigravity::new_command(
                    exe,
                    &model,
                    ctx.runtime_dir.clone(),
                    "",
                    PermissionMode::Ask,
                );
                cmd.stdin.clear();
                cmd.args
                    .push(format!("--settings={AGY_ORCHESTRATOR_SETTINGS}").into());
                cmd.args.push("--add-dir".into());
                cmd.args.push(ctx.repo_path.clone().into_os_string());
                Ok(OrchestratorBackend::AgyCli(cmd))
            }
            other => Err(format!(
                "Provider '{other}' is not supported as an orchestrator; use Claude Code, Antigravity, or an API/local model."
            )),
        }
    }
}

impl WorkerLauncher for RealLauncher {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let cancel = ctx.cancel.clone();
        let limit_hit = Arc::clone(&ctx.runtime_limit_hit);
        let task = self.start(ctx)?;
        if let Some(minutes) = (self.mode)().max_minutes.filter(|m| *m > 0) {
            // The clock stops while the owner holds the worker (Take over, T-094).
            let procs = task.job();
            stop_after(
                cancel,
                Duration::from_secs(minutes * 60),
                Duration::from_secs(1),
                move || procs.as_ref().is_some_and(|j| j.is_suspended()),
                limit_hit,
            );
        }
        Ok(task)
    }
}

/// Cancels a worker that is still running after `limit` of run time (the owner's optional max
/// runtime). The clock only counts the time `held` is false, so a worker the owner holds with
/// Take over keeps its remaining time until Hand back (T-094). It checks every `tick` and ends
/// as soon as the worker's token is cancelled, which also happens when the worker finishes (the
/// engine releases it). Just before it cancels, it stores the limit in whole minutes (at least
/// 1) in `limit_hit`, so the engine records a max-runtime stop as a failure, not an owner cancel.
fn stop_after(
    cancel: crate::harness::cancel::CancelToken,
    limit: Duration,
    tick: Duration,
    held: impl Fn() -> bool + Send + 'static,
    limit_hit: Arc<AtomicU64>,
) {
    std::thread::spawn(move || {
        let mut left = limit;
        let mut last = std::time::Instant::now();
        while !left.is_zero() {
            if cancel.is_cancelled() {
                return;
            }
            std::thread::sleep(tick);
            let now = std::time::Instant::now();
            if !held() {
                left = left.saturating_sub(now - last);
            }
            last = now;
        }
        // A worker that ended in the last tick has its token cancelled already: no stop.
        if cancel.is_cancelled() {
            return;
        }
        limit_hit.store(limit.as_secs().div_ceil(60).max(1), Ordering::SeqCst);
        cancel.cancel();
    });
}

impl RealLauncher {
    /// Launches a raw model inside the hub tool loop with the worker's sandbox and rules.
    /// Shared by `LaunchPlan::ToolLoop` and `LaunchPlan::GrokApiToolLoop`.
    fn start_tool_loop(&self, ctx: WorkerContext, model: Arc<dyn RawModel>) -> RunningTask {
        let rules = text_for(&ctx.worktree_path, Loads::Nothing, Audience::Subagent);
        let mut config = HarnessConfig {
            system_prompt: (!rules.is_empty()).then_some(rules),
            read_only: ctx.read_only,
            ..HarnessConfig::default()
        };
        if ctx.read_only {
            // Reviewer and QA: only `git` (the sandbox limits it to status, diff, log,
            // show, rev-parse, ls-files, grep). python, npm, cargo etc. can write.
            config.sandbox.allowlist = CommandAllowlist::from_names(["git"]);
        } else if self.worker_permission(&ctx) == PermissionMode::FullAccess {
            // Opt-in: any program, not only the build/test allowlist. File tools
            // stay confined to the worktree.
            config.sandbox.allowlist = CommandAllowlist::unrestricted();
        }
        run_tool_loop(
            PathBuf::from(&ctx.worktree_path),
            model,
            ctx.prompt,
            config,
            ctx.cancel,
        )
    }

    fn start(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let plan = plan_launch(&ctx.provider, ctx.harness.as_deref())?;
        if let LaunchPlan::ClaudeCli(backend) | LaunchPlan::ToolLoop(backend) = &plan {
            let source = match backend {
                Backend::Ollama => "ollama",
                Backend::Strata => "strata",
                _ => "",
            };
            check_job_fit(&ctx.worktree_path, Audience::Subagent, source, &ctx.model)?;
        } else if matches!(plan, LaunchPlan::GrokApiToolLoop) {
            check_job_fit(&ctx.worktree_path, Audience::Subagent, "", &ctx.model)?;
        }
        match plan {
            LaunchPlan::ClaudeCli(backend) => {
                // Reviewer and QA workers run in plan mode whatever is saved, and never ask
                // the owner to approve a write: only coders write.
                let mode = if ctx.read_only {
                    PermissionMode::Plan
                } else {
                    self.claude_permission(ctx.full_access)
                };
                let approval = match &self.approvals {
                    Some(a) if !ctx.read_only && claude_cli::asks_owner(mode) => Some(a.open(
                        ApprovalSource::Job {
                            job_id: ctx.job_id.clone(),
                            task_id: ctx.task_id.clone(),
                            agent_id: ctx.agent_id.clone(),
                            role: ctx.role.clone(),
                            provider: ctx.provider.clone(),
                            model: ctx.model.clone(),
                        },
                        &ctx.worktree_path,
                        ctx.mcp_config_path.as_deref(),
                    )?),
                    _ => None,
                };
                let cmd = self.claude_command(&ctx, backend, mode, approval.as_ref())?;
                let mut parser = claude_cli::Parser::default();
                let parse: process::LineParser = Box::new(move |l| parser.line(l));
                match approval {
                    // Tied to the run: Stop or the worker's exit denies what it waits on.
                    Some(a) => a.start(cmd, parse, Limits::default()),
                    None => process::start(cmd, parse, Limits::default()),
                }
                .map_err(|e| format!("Couldn't start Claude Code: {e}."))
            }
            LaunchPlan::GrokCli => {
                // As with Claude Code: a reader can't change anything, and "Ask every time" asks.
                let mode = self.claude_permission(ctx.full_access);
                let access = if ctx.read_only {
                    grok_acp::Access::ReadOnly
                } else {
                    grok_acp::Access::Mode(mode)
                };
                let approval = match &self.approvals {
                    Some(a) if !ctx.read_only && mode == PermissionMode::Ask => Some(a.open_acp(
                        "Grok",
                        ApprovalSource::Job {
                            job_id: ctx.job_id.clone(),
                            task_id: ctx.task_id.clone(),
                            agent_id: ctx.agent_id.clone(),
                            role: ctx.role.clone(),
                            provider: ctx.provider.clone(),
                            model: ctx.model.clone(),
                        },
                        &ctx.worktree_path,
                        None,
                    )?),
                    _ => None,
                };
                let prompt = with_rules(
                    &ctx.prompt,
                    &ctx.worktree_path,
                    Loads::Grok,
                    Audience::Subagent,
                );
                let model = ctx.model.trim();
                let (cmd, parser) = grok::run(
                    &self.roots,
                    self.store.as_ref(),
                    grok::Start {
                        open: grok_acp::Open::New,
                        cwd: ctx.worktree_path.clone(),
                        model: (!model.is_empty() && model != "default").then(|| model.to_string()),
                        effort: parse_effort(ctx.effort.as_deref()),
                        access,
                        prompt: &prompt,
                    },
                )?;
                // Only the MCP servers the job shares.
                let parser = match &ctx.mcp_config_path {
                    Some(path) => {
                        let text = std::fs::read_to_string(path)
                            .map_err(|e| format!("Couldn't read the job's MCP servers: {e}."))?;
                        let servers = crate::providers::acp::servers_of(&text)?;
                        crate::subagents::parent::rewrite_writes(parser, move |v| {
                            crate::providers::acp::add_servers(v, &servers);
                        })
                    }
                    None => parser,
                };
                match approval {
                    Some(a) => a.start_acp(cmd, parser, Limits::default()),
                    None => process::start_interactive_plain(cmd, parser, Limits::default()),
                }
                .map_err(|e| format!("Couldn't start Grok: {e}."))
            }
            LaunchPlan::AntigravityCli => {
                let exe = self.roots.agy_exe();
                if !exe.is_file() {
                    return Err(
                        "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                    );
                }
                let cmd = antigravity::new_command(
                    exe,
                    &agy_model(&ctx.model, ctx.effort.as_deref()),
                    ctx.worktree_path.clone(),
                    &with_rules(
                        &ctx.prompt,
                        &ctx.worktree_path,
                        Loads::Antigravity,
                        Audience::Subagent,
                    ),
                    self.worker_permission(&ctx),
                );
                let mut parser = antigravity::Parser::default();
                process::start(cmd, Box::new(move |l| parser.line(l)), Limits::default())
                    .map_err(|e| format!("Couldn't start Antigravity: {e}."))
            }
            LaunchPlan::CodexCli => {
                let cmd = self.codex_command(&ctx)?;
                let shim = cmd
                    .program
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
                let mut parser = openai::CodexParser::with_model(ctx.model.trim());
                process::start(cmd, Box::new(move |l| parser.line(l)), Limits::default())
                    .map_err(|e| {
                        if shim {
                            // Rust won't pass some characters (`%`, line breaks) through
                            // a .cmd shim, and Node.js wasn't found to run Codex directly.
                            format!(
                                "Couldn't start Codex through codex.cmd: {e}. Install Node.js on PATH or the native codex.exe so the hub can run Codex without the shim."
                            )
                        } else {
                            format!("Couldn't start Codex: {e}.")
                        }
                    })
            }
            LaunchPlan::ToolLoop(backend) => {
                let model = self.raw_model(&ctx, backend)?;
                Ok(self.start_tool_loop(ctx, model))
            }
            LaunchPlan::GrokApiToolLoop => {
                let model = self.grok_api_model(&ctx.model, ctx.cancel.clone())?;
                Ok(self.start_tool_loop(ctx, model))
            }
        }
    }
}

/// Registers the real launcher under every supported roster provider name. The mock
/// provider stays registered for smoke jobs. Called once from lib.rs setup.
pub fn register_real_providers(
    state: &OrchestratorState,
    roots: Roots,
    store: Arc<dyn CredentialStore>,
    mode: WorkerMode,
    approvals: Option<Approvals>,
) {
    let real = Arc::new(RealLauncher::new(roots, store, mode, approvals));
    let launcher: Arc<dyn WorkerLauncher> = real.clone();
    for name in [
        "claudeCode",
        "antigravity",
        "grok",
        "codex",
        "anthropicApi",
        "grokApi",
        "ollama",
        "freeLlmApi",
        "strata",
    ] {
        state.register_launcher(name, Arc::clone(&launcher));
    }
    state.set_orchestrator_launcher(real);
}

fn parse_effort(raw: Option<&str>) -> Option<Effort> {
    let raw = raw?.trim().to_ascii_lowercase();
    Effort::ALL.into_iter().find(|e| e.word() == raw)
}

/// Antigravity picks the thinking level through the model id (`gemini-4-neon-high`).
/// Built-in orchestrators (`gemini-pro-orchestrator*`) have no level suffixes; legacy Claude
/// short aliases (`opus`, `sonnet`) normalize to their Antigravity equivalents before suffixing.
fn agy_model(model: &str, effort: Option<&str>) -> String {
    let model = model.trim();
    if model.starts_with("gemini-pro-orchestrator") {
        return model.to_string();
    }
    let (normalized, legacy_alias) = match model {
        "opus" => ("claude-opus-5-5", true),
        "sonnet" => ("claude-sonnet-5-5", true),
        other => (other, false),
    };
    let chosen_effort = parse_effort(effort).or_else(|| legacy_alias.then_some(Effort::Medium));
    match chosen_effort {
        Some(e)
            if !Effort::ALL
                .iter()
                .any(|x| normalized.ends_with(&format!("-{}", x.word()))) =>
        {
            format!("{normalized}-{}", e.word())
        }
        _ => normalized.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn claude_runs_in_a_job_cannot_use_the_subagent_tool() {
        let args = subagent_block_args(false);
        assert_eq!(args[0], "--disallowedTools");
        assert_eq!(args[1], "Agent,Task");
        // Reviewer and QA workers also lose every file-editing tool.
        let ro = subagent_block_args(true);
        assert_eq!(ro[1], "Agent,Task,Edit,Write,MultiEdit,NotebookEdit");
        assert!(ORCHESTRATOR_DISALLOWED_TOOLS.contains("Agent,Task"));
        assert!(WORKER_ROLE_RULE.contains("Never spawn or delegate"));
    }

    use super::*;

    #[test]
    fn a_worker_gets_what_is_left_of_the_job_budget() {
        assert_eq!(remaining_budget(None, 1.0), None);
        assert_eq!(remaining_budget(Some(0.0), 1.0), None);
        assert_eq!(remaining_budget(Some(5.0), 0.0).as_deref(), Some("5.00"));
        assert_eq!(remaining_budget(Some(5.0), 3.254).as_deref(), Some("1.75"));
        assert_eq!(remaining_budget(Some(5.0), 7.0).as_deref(), Some("0.01"));
        assert_eq!(
            remaining_budget(Some(5.0), f64::NAN).as_deref(),
            Some("0.01")
        );
    }

    #[test]
    fn launch_plans_follow_provider_and_harness() {
        assert_eq!(
            plan_launch("claudeCode", Some("claudeCode")).unwrap(),
            LaunchPlan::ClaudeCli(Backend::Anthropic)
        );
        assert_eq!(
            plan_launch("antigravity", None).unwrap(),
            LaunchPlan::AntigravityCli
        );
        assert_eq!(plan_launch("grok", None).unwrap(), LaunchPlan::GrokCli);
        assert_eq!(
            plan_launch("anthropicApi", Some("hubToolLoop")).unwrap(),
            LaunchPlan::ToolLoop(Backend::AnthropicApi)
        );
        assert_eq!(
            plan_launch("anthropicApi", Some("claudeCode")).unwrap(),
            LaunchPlan::ClaudeCli(Backend::AnthropicApi)
        );
        assert_eq!(
            plan_launch("ollama", None).unwrap(),
            LaunchPlan::ToolLoop(Backend::Ollama)
        );
        assert_eq!(
            plan_launch("freeLlmApi", Some("claudeCode")).unwrap(),
            LaunchPlan::ClaudeCli(Backend::FreeLlm)
        );
        assert_eq!(
            plan_launch("strata", Some("hubToolLoop")).unwrap(),
            LaunchPlan::ToolLoop(Backend::Strata)
        );
        assert_eq!(
            plan_launch("codex", Some("native")).unwrap(),
            LaunchPlan::CodexCli
        );
        assert_eq!(
            plan_launch("grokApi", None).unwrap(),
            LaunchPlan::GrokApiToolLoop
        );
        assert_eq!(
            plan_launch("grokApi", Some("hubToolLoop")).unwrap(),
            LaunchPlan::GrokApiToolLoop
        );
        assert_eq!(
            plan_launch("xai", Some("native")).unwrap(),
            LaunchPlan::GrokApiToolLoop
        );
        assert!(plan_launch("grokApi", Some("claudeCode")).is_err());
        assert!(plan_launch("openAi", None).is_err());
        assert!(plan_launch("nope", None).is_err());
    }

    #[test]
    fn antigravity_model_gets_the_effort_suffix_once() {
        assert_eq!(
            agy_model("gemini-4-neon", Some("high")),
            "gemini-4-neon-high"
        );
        assert_eq!(
            agy_model("gemini-4-neon-low", Some("high")),
            "gemini-4-neon-low"
        );
        assert_eq!(agy_model("gemini-4-neon", None), "gemini-4-neon");
        assert_eq!(
            agy_model("gemini-pro-orchestrator-neon", Some("high")),
            "gemini-pro-orchestrator-neon"
        );
        assert_eq!(
            agy_model("gemini-pro-orchestrator", Some("medium")),
            "gemini-pro-orchestrator"
        );
        assert_eq!(
            agy_model("gemini-pro-orchestrator-argon", Some("low")),
            "gemini-pro-orchestrator-argon"
        );
        assert_eq!(agy_model("opus", Some("high")), "claude-opus-5-5-high");
        assert_eq!(agy_model(" opus ", Some("high")), "claude-opus-5-5-high");
        assert_eq!(
            agy_model(" gemini-pro-orchestrator-neon ", Some("high")),
            "gemini-pro-orchestrator-neon"
        );
    }

    #[test]
    fn antigravity_orchestrator_builds_agy_cli_backend() {
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots::new(dir.path().to_path_buf());
        let agy_exe = roots.agy_exe();
        std::fs::create_dir_all(agy_exe.parent().unwrap()).unwrap();
        std::fs::write(&agy_exe, b"").unwrap();

        let launcher = RealLauncher::new(
            roots,
            Arc::new(crate::providers::credentials::WindowsCredentialStore),
            Arc::new(WorkerSettings::default),
            None,
        );
        let runtime_dir = dir.path().join("runtime");
        let repo_path = dir.path().join("repo");
        let ctx = OrchestratorContext {
            job_id: "j-1".into(),
            provider: "antigravity".into(),
            model: "gemini-pro-orchestrator-neon".into(),
            effort: Some("medium".into()),
            goal: "Test".into(),
            repo_path: repo_path.clone(),
            job_branch: "hub/job-j-1".into(),
            workers: Vec::new(),
            runtime_dir: runtime_dir.clone(),
            cancel: CancelToken::new(),
        };
        let backend = launcher.build(&ctx).unwrap();
        match backend {
            OrchestratorBackend::AgyCli(cmd) => {
                assert_eq!(cmd.cwd, runtime_dir);
                assert!(cmd.stdin.is_empty());
                assert!(
                    !cmd.args
                        .iter()
                        .any(|a| a == "--dangerously-skip-permissions")
                );
                assert!(cmd.args.iter().any(|a| {
                    let s = a.to_string_lossy();
                    s.starts_with("--settings=") && s.contains("central-hub")
                }));
                assert!(
                    cmd.args
                        .iter()
                        .any(|a| a == "--model=gemini-pro-orchestrator-neon")
                );
                assert!(cmd.args.iter().any(|a| a == "--add-dir"));
                assert!(cmd.args.iter().any(|a| a == repo_path.as_os_str()));
            }
            _ => panic!("expected AgyCli backend"),
        }
    }

    #[test]
    fn the_runtime_clock_stops_while_a_worker_is_held() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let cancel = crate::harness::cancel::CancelToken::new();
        let held = Arc::new(AtomicBool::new(true));
        let flag = Arc::clone(&held);
        stop_after(
            cancel.clone(),
            Duration::from_millis(300),
            Duration::from_millis(10),
            move || flag.load(Ordering::SeqCst),
            Arc::default(),
        );
        // Held for well past the 300 ms deadline: still alive.
        std::thread::sleep(Duration::from_millis(900));
        assert!(
            !cancel.is_cancelled(),
            "a held worker must not be cancelled"
        );
        // Handed back: the full 300 ms still apply, then the limit ends it.
        held.store(false, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(100));
        assert!(!cancel.is_cancelled(), "the remaining time still applies");
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !cancel.is_cancelled() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cancel.is_cancelled(), "after Hand back the limit applies");
    }

    #[test]
    fn the_one_shot_flag_grants_full_access_without_changing_the_saved_mode() {
        use PermissionMode::{AcceptEdits, Ask, FullAccess, Plan};
        // Without the flag the saved setting decides, as before.
        assert_eq!(effective_permission(AcceptEdits, false), AcceptEdits);
        assert_eq!(effective_permission(Plan, false), AcceptEdits);
        assert_eq!(effective_permission(Ask, false), AcceptEdits);
        assert_eq!(effective_permission(FullAccess, false), FullAccess);
        // With it, the run is full access whatever the saved mode says.
        for saved in [AcceptEdits, Plan, Ask, FullAccess] {
            assert_eq!(effective_permission(saved, true), FullAccess);
            assert_eq!(claude_effective_permission(saved, true, true), FullAccess);
        }
        // Claude Code still asks in "Ask every time" when nothing was allowed.
        assert_eq!(claude_effective_permission(Ask, false, true), Ask);
        assert_eq!(claude_effective_permission(Ask, false, false), AcceptEdits);
        assert_eq!(
            claude_effective_permission(AcceptEdits, false, true),
            AcceptEdits
        );

        // The launcher reads the saved mode live: AcceptEdits stays what `mode()` says while
        // the one-shot run is full access.
        let dir = tempfile::tempdir().unwrap();
        let launcher = RealLauncher::new(
            Roots::new(dir.path().to_path_buf()),
            Arc::new(crate::providers::credentials::WindowsCredentialStore),
            Arc::new(|| WorkerSettings {
                permissions: AcceptEdits,
                ..WorkerSettings::default()
            }),
            None,
        );
        assert_eq!(launcher.permission(false), AcceptEdits);
        assert_eq!(launcher.permission(true), FullAccess);
        assert_eq!(launcher.claude_permission(false), AcceptEdits);
        assert_eq!(launcher.claude_permission(true), FullAccess);
        assert_eq!((launcher.mode)().permissions, AcceptEdits);
    }

    #[test]
    fn a_worker_that_is_never_held_is_cancelled_at_its_deadline() {
        let cancel = crate::harness::cancel::CancelToken::new();
        stop_after(
            cancel.clone(),
            Duration::from_millis(100),
            Duration::from_millis(10),
            || false,
            Arc::default(),
        );
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !cancel.is_cancelled() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cancel.is_cancelled());
    }

    #[test]
    fn the_max_runtime_stop_says_so_before_it_cancels() {
        let cancel = crate::harness::cancel::CancelToken::new();
        let hit = Arc::new(AtomicU64::new(0));
        stop_after(
            cancel.clone(),
            Duration::from_millis(100),
            Duration::from_millis(10),
            || false,
            Arc::clone(&hit),
        );
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while !cancel.is_cancelled() && std::time::Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(cancel.is_cancelled());
        // The flag is set before the cancel, so whoever sees the cancel sees the limit.
        assert_eq!(hit.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_worker_that_ends_first_is_not_recorded_as_a_max_runtime_stop() {
        let cancel = crate::harness::cancel::CancelToken::new();
        let hit = Arc::new(AtomicU64::new(0));
        stop_after(
            cancel.clone(),
            Duration::from_millis(200),
            Duration::from_millis(10),
            || false,
            Arc::clone(&hit),
        );
        // The engine releases the token when the worker ends.
        cancel.cancel();
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(hit.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn grok_api_launcher_uses_only_the_xai_key_for_workers_and_orchestrator() {
        use crate::providers::credentials::{MemoryCredentialStore, save_provider_key};
        let dir = tempfile::tempdir().unwrap();
        let roots = Roots::new(dir.path().to_path_buf());

        // An OpenAI key alone must never satisfy a Grok API worker or orchestrator.
        let openai_only = Arc::new(MemoryCredentialStore::new());
        save_provider_key(openai_only.as_ref(), "openai", "sk-openai-only-1234").unwrap();
        let launcher_no_xai = RealLauncher::new(
            roots.clone(),
            openai_only,
            Arc::new(WorkerSettings::default),
            None,
        );
        let err = launcher_no_xai
            .grok_api_model("grok-4.7", CancelToken::new())
            .err()
            .unwrap();
        assert!(err.contains("Grok API"), "{err}");
        assert!(!err.contains("sk-openai-only-1234"), "{err}");

        // With an xAI key saved, both the worker raw model and orchestrator backend build.
        let with_xai = Arc::new(MemoryCredentialStore::new());
        save_provider_key(with_xai.as_ref(), "xai", "xai-worker-secret-5678").unwrap();
        let launcher = RealLauncher::new(roots, with_xai, Arc::new(WorkerSettings::default), None);
        let model = launcher
            .grok_api_model("grok-4.7", CancelToken::new())
            .unwrap();
        assert_eq!(model.model_name(), "grok-4.7");

        let ctx = OrchestratorContext {
            job_id: "j-grok".into(),
            provider: "grokApi".into(),
            model: "grok-4.7".into(),
            effort: None,
            goal: "Test".into(),
            repo_path: dir.path().join("repo"),
            job_branch: "hub/job-j-grok".into(),
            workers: Vec::new(),
            runtime_dir: dir.path().join("runtime"),
            cancel: CancelToken::new(),
        };
        assert!(matches!(
            launcher.build(&ctx).unwrap(),
            OrchestratorBackend::RawModel(m) if m.model_name() == "grok-4.7"
        ));
    }
}
