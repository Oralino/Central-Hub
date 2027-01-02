//! Provider adapters: one per agent kind (Claude Code CLI, Anthropic API, OpenAI/Codex,
//! Ollama, Strata, Antigravity, mock). Every adapter reports into the same `ProviderEvent`
//! stream, so the orchestrator, UI and usage tracking never care which model ran.

pub mod acp;
pub mod anthropic_api;
pub mod antigravity;
pub mod antigravity_acp;
pub mod api_models;
pub mod api_stream;
pub mod central_api;
pub mod chat_guide;
pub mod claude_backend;
pub mod claude_cli;
pub mod codex_app_server;
pub mod credentials;
pub mod freellm;
pub mod grok;
pub mod grok_acp;
pub mod mock;
pub mod ollama;
pub mod ollama_relay;
pub mod ollama_runtime;
pub mod openai;
pub mod process;
pub mod strata;
pub mod strata_runtime;
pub mod tasks;

pub use credentials::{delete_provider_key, set_provider_key};

use serde::{Deserialize, Serialize};
use std::sync::mpsc::Receiver;

/// Token counts as reported by a provider. Plan-based and billed usage are kept apart
/// by the usage module; this struct only carries the raw numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    /// Uncached input tokens, cache writes included.
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    /// The part of `input_tokens` that wrote the prompt cache (Anthropic bills it at 1.25x
    /// the input rate). Zero for providers that don't report it.
    pub cache_write_tokens: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }

    /// True when no token of any kind was counted.
    pub fn is_zero(&self) -> bool {
        self.input_tokens == 0
            && self.output_tokens == 0
            && self.cache_read_tokens == 0
            && self.cache_write_tokens == 0
    }

    /// Adds `delta`, saturating rather than wrapping.
    pub fn add(&mut self, delta: Usage) {
        self.input_tokens = self.input_tokens.saturating_add(delta.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(delta.output_tokens);
        self.cache_read_tokens = self
            .cache_read_tokens
            .saturating_add(delta.cache_read_tokens);
        self.cache_write_tokens = self
            .cache_write_tokens
            .saturating_add(delta.cache_write_tokens);
    }

    /// What `self`, a running total, added since `prev`; a count that went down adds nothing.
    pub fn since(self, prev: Usage) -> Usage {
        Usage {
            input_tokens: self.input_tokens.saturating_sub(prev.input_tokens),
            output_tokens: self.output_tokens.saturating_sub(prev.output_tokens),
            cache_read_tokens: self
                .cache_read_tokens
                .saturating_sub(prev.cache_read_tokens),
            cache_write_tokens: self
                .cache_write_tokens
                .saturating_sub(prev.cache_write_tokens),
        }
    }

    /// The larger of each count.
    pub fn max(self, other: Usage) -> Usage {
        Usage {
            input_tokens: self.input_tokens.max(other.input_tokens),
            output_tokens: self.output_tokens.max(other.output_tokens),
            cache_read_tokens: self.cache_read_tokens.max(other.cache_read_tokens),
            cache_write_tokens: self.cache_write_tokens.max(other.cache_write_tokens),
        }
    }
}

/// One background task of a Claude Code run: a shell command or a subagent that keeps working
/// after the reply (T-055). Built from the CLI's `task_*` and `background_tasks_changed` lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundTask {
    /// The CLI's id for the task; what `stop_task` takes.
    pub id: String,
    /// The CLI's `task_type`, such as "local_bash" or "local_agent".
    pub kind: String,
    pub description: String,
    /// "running", or the last status the CLI reported for it.
    pub status: String,
    /// Start time, milliseconds since the Unix epoch.
    pub started_ms: u64,
    /// File the task's output goes to, when the CLI names one.
    pub output_file: Option<String>,
}

/// One subagent the main agent spawned (T-087), from Claude Code's `Agent` tool, Antigravity's
/// `invoke_subagent` or Codex's multi-agent items (T-129). Sent as an upsert by `id` each time
/// its status or activity changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Subagent {
    /// The tool call's id (Claude Code, Antigravity) or the subagent's thread id (Codex); stable
    /// for the subagent's life.
    pub id: String,
    /// What kind: Claude Code's `subagent_type`, Antigravity's type name, Codex's model; empty
    /// when unknown.
    /// Not `kind`: the event's own tag uses that name.
    pub agent_type: String,
    pub description: String,
    /// "spawning", "running", "done", "failed", or "stopped" for a hub subagent (T-130) that the
    /// owner, its parent or the token budget ended.
    pub status: String,
    /// When the hub first saw it, milliseconds since the Unix epoch.
    pub started_ms: u64,
    /// The subagent's latest tool step (`Read src\a.ts`), empty until it reports one.
    pub activity: String,
    /// Left running after the main reply (Claude Code `run_in_background`).
    pub background: bool,
    /// Set for a subagent the hub itself runs on another model (T-130); `None` for the CLIs' own.
    pub hub: Option<Box<HubSubagentInfo>>,
}

/// What a hub-run subagent is (T-130): its model, role and access, where it works, its
/// tokens so far and the brief it was given. Mirrors `HubSubagentInfo` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubSubagentInfo {
    /// The team member it runs as, by name (T-144); empty in logs saved before.
    pub member: String,
    pub model_key: String,
    pub model: String,
    pub provider: String,
    pub role: String,
    pub access: String,
    pub place: String,
    /// New input plus output, what the chat's budget counts.
    pub tokens: u64,
    /// The same split up, with the input read from the cache and its tool steps (T-135).
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    pub steps: u64,
    pub brief: String,
    /// A worktree writer's branch (`hub/...`).
    pub branch: Option<String>,
    /// "none", "ready" (a finished worktree writer the owner can merge), "merging" or "merged".
    pub merge: String,
    /// What the last merge said ("Merged automatically.", or why it couldn't be).
    pub merge_note: Option<String>,
    /// The note is a failure (an automatic merge that didn't apply).
    pub merge_failed: bool,
    /// The rules it was given when it started (T-133).
    pub rules: Vec<crate::rules::RuleSource>,
}

/// Milliseconds since the Unix epoch, for `Subagent::started_ms`.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// One MCP server (connector) of a Claude Code session and its connection state, from the
/// `mcp_servers` list of the CLI's `system/init` line or an `mcp_status` answer (T-074).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct McpServerStatus {
    pub name: String,
    /// The CLI's own word: "connected", "failed", "needs-auth", "pending" or "disabled".
    pub status: String,
}

/// One part of a Claude Code session's context window and its size, from a
/// `get_context_usage` answer (T-074).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ContextCategory {
    pub name: String,
    pub tokens: u64,
}

/// One event in an agent's run. Adapters translate their CLI or API output into these.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProviderEvent {
    /// `session_id` is the tool's own chat id when it reports one (T-011: how a new chat
    /// learns its id); empty otherwise.
    Started {
        model: String,
        session_id: String,
    },
    TextDelta {
        text: String,
    },
    /// Part of the model's reasoning before or between replies (T-062). Shown in the chat
    /// as a collapsible "Thought for…" block; never part of the reply text.
    ThinkingDelta {
        text: String,
    },
    /// The model began a thinking block (T-116). Sent before any of its text, which can lag
    /// by seconds (summaries) or never come (a short thought), so the chat can say
    /// "Thinking…" at once. Adapters whose thinking streams as text right away don't send it.
    ThinkingStarted,
    ToolUse {
        tool: String,
        detail: String,
        /// What the step is for in the agent's own words, when it says so (`step_summary`, T-207).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    /// A command that ran and failed (T-207): the step with the same tool and detail. `error` is
    /// `exit_failure`'s text. Every tool that sends it says the same in its saved history, so the
    /// failure still shows after a reload.
    ToolFailed {
        tool: String,
        detail: String,
        error: String,
    },
    /// A step the agent wanted but its permission mode refused (T-010).
    Refused {
        tool: String,
        detail: String,
    },
    Usage(Usage),
    /// Who pays for the run, as the tool itself reports it (T-073): Claude Code's
    /// `apiKeySource`. `api_key` is true when an API key, billed per token, signs the run;
    /// false for the owner's subscription sign-in.
    Billing {
        api_key: bool,
    },
    /// The run's USD spend as the tool reports it (T-073): Claude Code's `total_cost_usd`, a
    /// running total for this process. `session_total` is true when it also counts the
    /// resumed session's earlier spend (Claude Code 2.1.277 and later).
    Cost {
        total_usd: f64,
        session_total: bool,
    },
    /// A line for the owner beside the reply, such as a cost limit warning (T-073).
    Notice {
        text: String,
    },
    /// Claude Code's task list after a `TaskCreate` or `TaskUpdate` changed it (T-048).
    Tasks {
        tasks: Vec<tasks::PlanTask>,
    },
    /// The full list of live background tasks, sent whenever it changes (T-055). The only
    /// event that may follow `Done`, and only on a run started with `process::start_interactive`:
    /// the process stays up while the list is not empty.
    BackgroundTasks {
        tasks: Vec<BackgroundTask>,
    },
    /// A subagent spawned, progressed or ended (T-087); the frontend upserts it by id. May follow
    /// `Done` on an interactive run, when a background subagent ends.
    Subagent(Subagent),
    /// The session's MCP servers and their state (T-074): at the start of a Claude Code run,
    /// and again after a reconnect. On an interactive run it may follow `Done`.
    McpServers {
        servers: Vec<McpServerStatus>,
    },
    /// What fills the context window, asked for as the reply ends (T-074). Only on an
    /// interactive run, where it follows `Done`.
    ContextUsage {
        categories: Vec<ContextCategory>,
        /// The window the CLI is running this model at (`maxTokens`), when it said.
        window_tokens: Option<u64>,
    },
    /// Emitted once when a chat run launches (T-187), so every connected view (desktop and
    /// phone) attaches the run to its chat, shows the user's message, and streams live.
    RunStarted {
        tool: crate::extensions::model::Tool,
        /// Empty for a new CLI chat until `Started { session_id }` arrives.
        chat_id: String,
        prompt: String,
        mode: PermissionMode,
        started_at_ms: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        from_tool: Option<crate::extensions::model::Tool>,
        #[serde(skip_serializing_if = "Option::is_none")]
        from_chat_id: Option<String>,
    },
    /// Emitted when a steer message enters a running reply (T-187), so other connected views
    /// show the steered message and clear its tag when `SteerRead` arrives.
    Steered {
        id: String,
        text: String,
        at_ms: u64,
    },
    /// A message the owner sent while the reply ran (T-110) has reached the model. Claude
    /// Code echoes it back (`isReplay`) as it reads it; `id` is the one `steer_chat_run`
    /// returned. May follow `Done` on an interactive run, when the message starts the CLI's
    /// next turn.
    SteerRead {
        id: String,
    },
    /// A line the parser needs written to the process's input (T-110): the next request of a
    /// JSON-RPC handshake or an answer to the agent's question (`antigravity_acp`). Written by
    /// `process::start_interactive_plain` and never forwarded, so never serialized.
    #[serde(skip)]
    Write {
        line: String,
    },
    Done {
        response: String,
    },
    Failed {
        error: String,
    },
    Cancelled,
}

impl ProviderEvent {
    /// `Done`, `Failed` and `Cancelled` end a run; nothing follows them, except
    /// `BackgroundTasks` on an interactive run (T-055).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            ProviderEvent::Done { .. } | ProviderEvent::Failed { .. } | ProviderEvent::Cancelled
        )
    }
}

pub use crate::chats::claude::shorten;

/// What a continued chat's agent may do without asking (T-010). The owner picks it per
/// chat; each adapter maps it to its CLI's flag. Chats start on Auto (owner, 2026-12-28, set in the
/// UI); the default here is what build-job workers get, which can't ask.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    /// "Ask every time": Claude Code asks the owner for each edit and risky command through
    /// the approval broker (T-065); Antigravity can't ask, so it refuses and lists them.
    Ask,
    /// Edits and safe commands run, and the tool's own checker decides what is risky (T-209). A model
    /// whose tool has none runs on Central's list (`approvals::safe`).
    Auto,
    /// File edits yes, risky commands refused.
    #[default]
    AcceptEdits,
    /// Reads and plans, changes nothing.
    Plan,
    /// Edits and runs any command without asking (Claude Code `bypassPermissions`,
    /// Antigravity `--dangerously-skip-permissions`). Opt-in for build-job workers in
    /// Settings and per-chat in the permission picker; never the default.
    FullAccess,
}

impl PermissionMode {
    /// The mode Claude Code itself runs in on a local or API model: its auto mode only works with
    /// Claude models, so there Central's own list decides (T-209, `chats::runs::cli_start`).
    pub fn without_own_checker(self) -> Self {
        match self {
            Self::Auto => Self::AcceptEdits,
            other => other,
        }
    }
}

/// Thinking level for a new chat (T-011). Claude Code takes it as `--effort`; for
/// Antigravity it picks the model variant (`<family>-<level>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Effort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::Xhigh,
        Effort::Max,
    ];

    /// The word both CLIs use (`--effort high`, `gemini-4-neon-high`).
    pub fn word(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::Xhigh => "xhigh",
            Effort::Max => "max",
        }
    }

    /// The level a CLI's word names; `None` for one Central doesn't offer.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|e| e.word() == word)
    }
}

/// `tool_detail` as one short line (80 characters, spaces collapsed): for permission requests and
/// job steps, where a whole script would flood the card or the log (T-116).
pub fn tool_detail_line(input: &serde_json::Value) -> String {
    crate::chats::claude::shorten(&tool_detail(input), 80)
}

/// The longest step detail kept (T-116): a whole command or script stays readable in the reply's
/// fold, which shows its first line and opens to the rest; the Working row shortens it itself.
pub const DETAIL_MAX: usize = 4000;

/// A step's detail, trimmed, with its line breaks kept, cut at `DETAIL_MAX` characters.
pub fn clip(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() <= DETAIL_MAX {
        return text.to_string();
    }
    let cut: String = text.chars().take(DETAIL_MAX - 1).collect();
    format!("{}…", cut.trim_end())
}

/// What the chat keeps of a command that failed (T-207): its "Exit code 1" line and the end of its
/// output, since a whole output can be huge. Called for live replies and saved ones alike, so a
/// failure reads the same after a reload: by the Claude Code, Codex and Antigravity parsers and by
/// `chats::codex` and `chats::agy_history`.
pub fn exit_failure(code: i64, output: &str) -> String {
    const TAIL_CHARS: usize = 1000;
    let output = output.trim();
    let skip = output.chars().count().saturating_sub(TAIL_CHARS);
    let tail: String = output.chars().skip(skip).collect();
    let cut = if skip > 0 { "…" } else { "" };
    format!("Exit code {code}\n{cut}{tail}")
        .trim_end()
        .to_string()
}

/// The short detail shown beside a tool step: the first of the usual "what" fields
/// (path, command, pattern, ...) in a tool's input, matched without regard to case.
pub fn tool_detail(input: &serde_json::Value) -> String {
    const KEYS: [&str; 12] = [
        "file_path",
        "notebook_path",
        "targetfile",
        "absolutepath",
        "path",
        "directorypath",
        "commandline",
        "command",
        "pattern",
        "url",
        "query",
        "description",
    ];
    let Some(map) = input.as_object() else {
        return String::new();
    };
    for key in KEYS {
        let hit = map
            .iter()
            .find(|(k, v)| k.eq_ignore_ascii_case(key) && v.is_string());
        if let Some((_, v)) = hit {
            return clip(v.as_str().unwrap_or(""));
        }
    }
    String::new()
}

/// The agent's own few words for a step: Claude Code's `description` of a command, Antigravity's
/// `toolSummary`. The chat shows them instead of the command (T-207). Codex sends none. Called by the
/// live parsers and by `chats::claude` and `chats::agy_history`.
pub fn step_summary(input: &serde_json::Value) -> Option<String> {
    // Other tools use `description` for what they work on, which `tool_detail` already takes.
    let text = input["toolSummary"].as_str().or_else(|| {
        input["command"].as_str()?;
        input["description"].as_str()
    })?;
    let text = shorten(text, 160);
    (!text.is_empty()).then_some(text)
}

/// What a worker is asked to do.
#[derive(Debug, Clone)]
pub struct TaskRequest {
    pub prompt: String,
    pub model: String,
    /// Earlier turns of a Plain chat (T-035), oldest first; empty for workers.
    pub history: Vec<ChatTurn>,
}

/// Who said a `ChatTurn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnRole {
    User,
    Assistant,
}

impl TurnRole {
    /// The role name every chat API uses.
    pub fn as_str(self) -> &'static str {
        match self {
            TurnRole::User => "user",
            TurnRole::Assistant => "assistant",
        }
    }
}

/// One earlier message of a Plain chat, sent again so the model remembers the chat (T-035).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatTurn {
    pub role: TurnRole,
    pub text: String,
}

/// The `messages` array of an OpenAI-style or Ollama chat request: `system` (if any), the
/// history in order, then the prompt. Called by the Ollama, Chat Completions and FreeLLMAPI
/// adapters; Anthropic (no system message) and Responses build theirs from `history_messages`.
pub fn chat_messages(
    system: Option<&str>,
    history: &[ChatTurn],
    prompt: &str,
) -> Vec<serde_json::Value> {
    let mut messages = Vec::new();
    if let Some(sys) = system.filter(|s| !s.trim().is_empty()) {
        messages.push(serde_json::json!({ "role": "system", "content": sys }));
    }
    messages.extend(history_messages(history, prompt));
    messages
}

/// The history in order, then the prompt, as `{ role, content }` objects.
pub fn history_messages(history: &[ChatTurn], prompt: &str) -> Vec<serde_json::Value> {
    history
        .iter()
        .map(|t| serde_json::json!({ "role": t.role.as_str(), "content": t.text }))
        .chain(std::iter::once(
            serde_json::json!({ "role": "user", "content": prompt }),
        ))
        .collect()
}

/// A running task: its event stream plus a way to stop it.
pub struct RunningTask {
    pub events: Receiver<ProviderEvent>,
    cancel: Box<dyn Fn() + Send>,
    /// A live channel into the process, for runs started with `process::start_interactive`.
    control: Option<std::sync::Arc<process::Control>>,
    /// The Job Object the task's processes run in, when it runs a CLI (T-063: its RAM).
    job: Option<std::sync::Arc<process::Job>>,
}

impl RunningTask {
    pub fn new(events: Receiver<ProviderEvent>, cancel: Box<dyn Fn() + Send>) -> Self {
        Self {
            events,
            cancel,
            control: None,
            job: None,
        }
    }

    /// Like `new`, with a channel into the running process (T-055).
    pub fn with_control(
        events: Receiver<ProviderEvent>,
        cancel: Box<dyn Fn() + Send>,
        control: std::sync::Arc<process::Control>,
    ) -> Self {
        Self {
            events,
            cancel,
            control: Some(control),
            job: None,
        }
    }

    /// The channel into the process, if this run was started interactive. Take it before
    /// `into_parts`.
    pub fn control(&self) -> Option<std::sync::Arc<process::Control>> {
        self.control.clone()
    }

    /// The same task, with the Job Object its processes run in. Called by `process::start`.
    pub fn with_job(mut self, job: std::sync::Arc<process::Job>) -> Self {
        self.job = Some(job);
        self
    }

    /// The Job Object the task's processes run in, if any, for the RAM tracker (T-063).
    pub fn job(&self) -> Option<std::sync::Arc<process::Job>> {
        self.job.clone()
    }

    /// The event stream and the stop function, for owners that keep them apart
    /// (`chats::runs` forwards events on one thread and stops from a command).
    pub fn into_parts(self) -> (Receiver<ProviderEvent>, Box<dyn Fn() + Send>) {
        (self.events, self.cancel)
    }

    /// Asks the task to stop. The stream ends with `Cancelled` once the provider has stopped.
    pub fn cancel(&self) {
        (self.cancel)();
    }
}

/// The contract every adapter implements. Called by the orchestrator (later ticket).
pub trait Provider: Send + Sync {
    fn name(&self) -> &str;
    fn start(&self, request: TaskRequest) -> RunningTask;
}

/// How the hub talks to a provider, for UI grouping in settings/roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    Cli,
    Api,
    Local,
}

/// Safe UI status for one provider (never exposes API keys or auth tokens).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStatus {
    pub id: String,
    pub label: String,
    pub kind: ProviderKind,
    pub available: bool,
    pub configured: bool,
    pub masked_key: Option<String>,
    pub detail: Option<String>,
    pub models: Vec<String>,
}

/// Builds status entries for all built-in providers using the given credential store
/// and paths/URLs (testable without touching the owner's real Credential Manager).
pub fn provider_statuses_with(
    store: &dyn credentials::CredentialStore,
    roots: Option<&crate::extensions::roots::Roots>,
    ollama_url: &str,
    strata_bin: Option<&std::path::Path>,
    strata_url: &str,
    freellm_url: &str,
) -> Vec<ProviderStatus> {
    let probe_timeout = std::time::Duration::from_millis(500);

    let claude_ok = roots.is_some_and(|r| crate::chats::runs::find_claude(&r.home).is_some());
    let agy_ok = roots.is_some_and(|r| r.agy_exe().is_file());

    let anthropic_key = credentials::provider_key_status(store, "anthropic").ok();
    let openai_key = credentials::provider_key_status(store, "openai").ok();
    let xai_key = credentials::provider_key_status(store, "xai").ok();
    let freellm_key = credentials::provider_key_status(store, "freellm").ok();
    // Workers run the codex program, so only a found program counts as installed (T-071).
    let grok_installed = roots.is_some_and(|r| r.grok_exe().is_file());
    let grok_signed_in = roots.is_some_and(grok::signed_in);
    let grok_key = xai_key
        .as_ref()
        .filter(|k| k.configured && !grok_signed_in)
        .and_then(|k| k.masked.clone());
    let grok_ready = grok_signed_in || grok_key.is_some();
    let codex_installed = openai::find_codex().is_some();
    let codex_signed_in = roots.is_some_and(|r| openai::codex_logged_in(&r.codex_dir()))
        || openai_key.as_ref().is_some_and(|k| k.configured);

    let ollama_status = ollama::check_status(ollama_url, probe_timeout);
    let ollama_models = if ollama_status.running {
        ollama::list_models(ollama_url, probe_timeout)
            .map(|list| list.into_iter().map(|m| m.name).collect())
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    let strata_status = strata::check_status(strata_bin, strata_url, probe_timeout);
    let freellm_status = freellm::check_status(freellm_url, Some(store), probe_timeout);

    vec![
        ProviderStatus {
            id: "claude_code".into(),
            label: "Claude Code".into(),
            kind: ProviderKind::Cli,
            available: claude_ok,
            configured: claude_ok,
            masked_key: None,
            detail: (!claude_ok).then(|| "claude.exe not found on PATH".into()),
            models: Vec::new(),
        },
        ProviderStatus {
            id: "anthropic".into(),
            label: "Anthropic API".into(),
            kind: ProviderKind::Api,
            available: anthropic_key.as_ref().is_some_and(|k| k.configured),
            configured: anthropic_key.as_ref().is_some_and(|k| k.configured),
            masked_key: anthropic_key.and_then(|k| k.masked),
            detail: None,
            models: Vec::new(),
        },
        ProviderStatus {
            id: "openai".into(),
            label: "OpenAI API".into(),
            kind: ProviderKind::Api,
            available: openai_key.as_ref().is_some_and(|k| k.configured),
            configured: openai_key.as_ref().is_some_and(|k| k.configured),
            masked_key: openai_key.and_then(|k| k.masked),
            detail: None,
            models: Vec::new(),
        },
        ProviderStatus {
            id: "xai".into(),
            label: "Grok API".into(),
            kind: ProviderKind::Api,
            available: xai_key.as_ref().is_some_and(|k| k.configured),
            configured: xai_key.as_ref().is_some_and(|k| k.configured),
            masked_key: xai_key.and_then(|k| k.masked),
            detail: None,
            models: Vec::new(),
        },
        // Codex CLI is its own row: it signs in by itself and needs no OpenAI API key.
        ProviderStatus {
            id: "codex".into(),
            label: "Codex CLI".into(),
            kind: ProviderKind::Cli,
            available: codex_installed,
            configured: codex_installed && codex_signed_in,
            masked_key: None,
            detail: if !codex_installed {
                Some("codex not found on PATH".into())
            } else if !codex_signed_in {
                Some("not signed in: run codex login or add an OpenAI key".into())
            } else {
                None
            },
            models: Vec::new(),
        },
        ProviderStatus {
            id: "ollama".into(),
            label: "Ollama".into(),
            kind: ProviderKind::Local,
            available: ollama_status.running,
            configured: ollama_status.running,
            masked_key: None,
            detail: ollama_status
                .version
                .map(|v| format!("v{v}"))
                .or(ollama_status.error),
            models: ollama_models,
        },
        ProviderStatus {
            id: "strata".into(),
            label: "Strata".into(),
            kind: ProviderKind::Local,
            available: strata_status.running,
            configured: strata_status.installed || strata_status.running,
            masked_key: None,
            // The one model `strata connect` serves, also listed for the new-chat picker (T-033).
            models: strata_status.model.clone().into_iter().collect(),
            detail: strata_status
                .model
                .or(strata_status.base_url)
                .or(strata_status.error),
        },
        ProviderStatus {
            id: "freellm".into(),
            label: central_api::LABEL.into(),
            kind: ProviderKind::Local,
            available: freellm_status.running,
            configured: !freellm_url.is_empty(),
            masked_key: freellm_key.and_then(|k| k.masked),
            // The token problem beats the URL: it's the one thing the owner must fix (T-033).
            detail: Some(
                freellm_status
                    .error
                    .clone()
                    .filter(|e| e == freellm::NEEDS_TOKEN)
                    .unwrap_or_else(|| freellm::normalize_base_url(Some(freellm_url))),
            ),
            // The router chooses, whatever it lists (T-205).
            models: if freellm_status.running {
                vec![central_api::AUTO.into()]
            } else {
                Vec::new()
            },
        },
        ProviderStatus {
            id: "grok".into(),
            label: "Grok".into(),
            kind: ProviderKind::Cli,
            available: grok_installed,
            configured: grok_installed && grok_ready,
            // Only when the key is what signs Grok in: Settings says which one is used.
            masked_key: grok_key,
            detail: if !grok_installed {
                Some("not installed".into())
            } else if !grok_ready {
                Some("not signed in".into())
            } else {
                None
            },
            models: Vec::new(),
        },
        ProviderStatus {
            id: "antigravity".into(),
            label: "Antigravity".into(),
            kind: ProviderKind::Cli,
            available: agy_ok,
            configured: agy_ok,
            masked_key: None,
            detail: (!agy_ok).then(|| "agy.exe not found (~\\.gemini\\bin\\agy.exe)".into()),
            models: Vec::new(),
        },
    ]
}

/// Tauri command: reports availability and masked key status for every provider.
#[tauri::command]
pub async fn provider_statuses() -> Result<Vec<ProviderStatus>, String> {
    crate::guard::answered(async move {
        tauri::async_runtime::spawn_blocking(|| {
            let roots = crate::extensions::roots::Roots::from_env();
            let strata_bin = strata::find_strata();
            Ok(provider_statuses_with(
                &credentials::WindowsCredentialStore,
                roots.as_ref(),
                ollama::DEFAULT_BASE_URL,
                strata_bin.as_deref(),
                strata::DEFAULT_BASE_URL,
                &central_api::base_url(),
            ))
        })
        .await
        .map_err(|e| format!("Failed to check provider statuses: {e}"))?
    })
    .await
}

/// Shared HTTP/1.1 (`TcpStream` for local `http://`) and HTTPS (`WinHTTP` on Windows)
/// streaming helper plus SSE line accumulator.
pub(crate) mod http {
    use std::ffi::c_void;
    use std::io::{ErrorKind, Read, Write};
    use std::net::{Shutdown, TcpStream, ToSocketAddrs};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use serde_json::Value;

    use super::shorten;

    const MAX_HEADER_BYTES: usize = 64 * 1024;
    const MAX_LINE_BYTES: usize = 2 * 1024 * 1024;
    const MAX_ERROR_BODY: usize = 8 * 1024;
    const MAX_JSON_BODY: usize = 16 * 1024 * 1024;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum StreamOutcome {
        Completed,
        Cancelled,
    }

    /// Lets a provider's cancel thread interrupt the blocking HTTP call of its worker thread.
    /// One slot per request. `abort` may run before, during or after the request:
    /// - before: the slot remembers it, and the worker gives up as soon as it registers.
    /// - TCP: the socket is shut down (the worker's reads also poll `cancelled`).
    /// - WinHTTP: the request handle is closed only while the worker is blocked inside a
    ///   WinHTTP call on it (the documented way to cancel synchronous WinHTTP). Between calls
    ///   the worker checks the slot under the lock and never touches a handle `abort` closed,
    ///   so a closed handle value is not reused by mistake. Used by `tcp_stream` and
    ///   `win::send_and_read`; `abort` is called by the provider adapters' cancel paths.
    #[derive(Default)]
    pub struct CancelSlot(Mutex<SlotState>);

    #[derive(Default)]
    enum SlotState {
        #[default]
        Empty,
        Tcp(TcpStream),
        #[cfg(windows)]
        WinIdle(SendHandle),
        #[cfg(windows)]
        WinInCall(SendHandle),
        /// `abort` ran; `closed` is true when it closed the WinHTTP handle itself.
        Aborted {
            #[cfg_attr(not(windows), allow(dead_code))]
            closed: bool,
        },
    }

    #[cfg(windows)]
    struct SendHandle(*mut c_void);

    #[cfg(windows)]
    // SAFETY: the handle is only closed from another thread while the owning thread is
    // blocked in a WinHTTP call on it, which WinHTTP supports as cancellation.
    unsafe impl Send for SendHandle {}

    impl CancelSlot {
        fn state(&self) -> std::sync::MutexGuard<'_, SlotState> {
            self.0.lock().unwrap_or_else(|e| e.into_inner())
        }

        /// Registers the socket; shuts it down at once if `abort` already ran.
        fn set_tcp(&self, stream: TcpStream) {
            let mut st = self.state();
            if matches!(*st, SlotState::Aborted { .. }) {
                let _ = stream.shutdown(Shutdown::Both);
            } else {
                *st = SlotState::Tcp(stream);
            }
        }

        /// Registers the request handle. Returns false if `abort` already ran.
        #[cfg(windows)]
        fn set_winhttp(&self, handle: *mut c_void) -> bool {
            let mut st = self.state();
            if matches!(*st, SlotState::Aborted { .. }) {
                return false;
            }
            *st = SlotState::WinIdle(SendHandle(handle));
            true
        }

        /// Marks the worker as entering a blocking WinHTTP call. False means cancelled:
        /// do not make the call.
        #[cfg(windows)]
        fn begin_call(&self) -> bool {
            let mut st = self.state();
            match std::mem::take(&mut *st) {
                SlotState::WinIdle(h) => {
                    *st = SlotState::WinInCall(h);
                    true
                }
                other => {
                    *st = other;
                    false
                }
            }
        }

        /// Marks the blocking call as finished. False means `abort` ran meanwhile.
        #[cfg(windows)]
        fn end_call(&self) -> bool {
            let mut st = self.state();
            match std::mem::take(&mut *st) {
                SlotState::WinInCall(h) => {
                    *st = SlotState::WinIdle(h);
                    true
                }
                other => {
                    *st = other;
                    false
                }
            }
        }

        /// Ends the request. Returns true when `abort` already closed the WinHTTP handle,
        /// so the caller must not close it again.
        fn clear(&self) -> bool {
            matches!(
                std::mem::take(&mut *self.state()),
                SlotState::Aborted { closed: true }
            )
        }

        pub fn abort(&self) {
            let mut st = self.state();
            let mut closed = false;
            match std::mem::take(&mut *st) {
                SlotState::Tcp(stream) => {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                #[cfg(windows)]
                SlotState::WinInCall(SendHandle(h)) => {
                    // SAFETY: the worker is blocked in a call on `h` and will not use it again
                    // (its `end_call` sees `Aborted`), so it is closed exactly once, here.
                    unsafe { win::WinHttpCloseHandle(h) };
                    closed = true;
                }
                // Idle: the worker sees `Aborted` before its next call and closes it itself.
                #[cfg(windows)]
                SlotState::WinIdle(_) => {}
                SlotState::Aborted { closed: c } => closed = c,
                SlotState::Empty => {}
            }
            *st = SlotState::Aborted { closed };
        }
    }

    /// Stateful Server-Sent Events (SSE) line accumulator.
    #[derive(Debug, Default)]
    pub struct SseFeed {
        event: String,
        data: Vec<String>,
    }

    impl SseFeed {
        pub fn line(&mut self, line: &str) -> Option<(String, String)> {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                return self.flush();
            }
            if line.starts_with(':') {
                return None;
            }
            if let Some(rest) = line.strip_prefix("event:") {
                self.event = rest.trim().to_string();
            } else if let Some(rest) = line.strip_prefix("data:") {
                let payload = rest.strip_prefix(' ').unwrap_or(rest);
                self.data.push(payload.to_string());
            }
            None
        }

        pub fn flush(&mut self) -> Option<(String, String)> {
            if self.data.is_empty() {
                self.event.clear();
                return None;
            }
            let event = if self.event.is_empty() {
                "message".to_string()
            } else {
                std::mem::take(&mut self.event)
            };
            let payload = self.data.join("\n");
            self.data.clear();
            Some((event, payload))
        }
    }

    struct ParsedUrl<'a> {
        https: bool,
        host: &'a str,
        port: u16,
        path: &'a str,
    }

    /// Splits `url` for `get_json` / `stream_lines` and refuses unsafe targets: control
    /// characters or spaces (request-line and header injection), `user:pass@` credentials,
    /// and plain `http://` to anything but this PC, so an API key is never sent in cleartext
    /// over the network. Local providers (Ollama, FreeLLMAPI, Strata) use `http://localhost`.
    fn parse_url(url: &str) -> Result<ParsedUrl<'_>, String> {
        if url.chars().any(|c| c.is_control() || c == ' ') {
            return Err("URL contains spaces or control characters.".into());
        }
        let parsed = split_url(url)?;
        if parsed.host.contains('@') {
            return Err("URLs with user names or passwords are not allowed.".into());
        }
        if !parsed.https && !is_loopback_host(parsed.host) {
            return Err(format!(
                "Plain http:// is only allowed to this PC (localhost); use https:// for {}.",
                parsed.host
            ));
        }
        Ok(parsed)
    }

    /// The rules of `parse_url` for an address the owner typed. Called by `central_api`.
    pub(super) fn check_address(url: &str) -> Result<(), String> {
        parse_url(url).map(|_| ())
    }

    /// True for `localhost`, `127.x.x.x` and `::1`. Called by `parse_url`.
    pub(super) fn is_loopback_host(host: &str) -> bool {
        if host.eq_ignore_ascii_case("localhost") {
            return true;
        }
        host.parse::<std::net::IpAddr>()
            .map(|ip| ip.is_loopback())
            .unwrap_or(false)
    }

    /// Refuses header names or values that could inject extra header lines.
    fn check_headers(headers: &[(&str, &str)]) -> Result<(), String> {
        for (k, v) in headers {
            let bad = |s: &str| s.chars().any(|c| c == '\r' || c == '\n' || c == '\0');
            if k.is_empty() || bad(k) || k.contains(':') || bad(v) {
                return Err(format!("Invalid HTTP header '{}'.", shorten(k, 40)));
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod url_tests {
        use super::*;

        #[test]
        fn unsafe_urls_and_headers_are_refused() {
            for bad in [
                "http://api.example.com/v1",
                "http://192.168.1.5:11434/api",
                "https://user:pw@api.example.com/v1",
                "https://api.example.com/v1\r\nX-Evil: 1",
                "https://api.example.com/v 1",
            ] {
                assert!(parse_url(bad).is_err(), "{bad}");
            }
            for ok in [
                "http://127.0.0.1:31415/v1/models",
                "http://localhost:11434/api/chat",
                "http://[::1]:8080/",
                "https://api.anthropic.com/v1/messages",
            ] {
                assert!(parse_url(ok).is_ok(), "{ok}");
            }
            assert!(check_headers(&[("x-api-key", "a\r\nX-Evil: 1")]).is_err());
            assert!(check_headers(&[("Bad:Name", "v")]).is_err());
            assert!(check_headers(&[("Authorization", "Bearer abc")]).is_ok());
        }

        #[test]
        fn abort_before_registration_cancels_the_request() {
            let slot = CancelSlot::default();
            slot.abort();
            #[cfg(windows)]
            assert!(!slot.set_winhttp(std::ptr::null_mut()));
            assert!(!slot.clear(), "nothing was closed by abort");
        }

        #[cfg(windows)]
        #[test]
        fn abort_between_calls_does_not_close_the_handle() {
            let slot = CancelSlot::default();
            assert!(slot.set_winhttp(std::ptr::null_mut()));
            assert!(slot.begin_call());
            assert!(slot.end_call());
            slot.abort(); // idle: must leave closing to the owner
            assert!(!slot.begin_call());
            assert!(!slot.clear());
        }
    }

    fn split_url(url: &str) -> Result<ParsedUrl<'_>, String> {
        let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = url.strip_prefix("http://") {
            (false, r)
        } else {
            return Err("URL must start with http:// or https://".into());
        };
        let (authority, path) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        let default_port = if https { 443 } else { 80 };
        let (host, port) = if authority.starts_with('[') {
            if let Some(end) = authority.find(']') {
                let h = &authority[1..end];
                let after = &authority[end + 1..];
                let p = if let Some(ps) = after.strip_prefix(':') {
                    ps.parse::<u16>()
                        .map_err(|_| "Invalid URL port.".to_string())?
                } else {
                    default_port
                };
                (h, p)
            } else {
                return Err("Invalid IPv6 host in URL.".into());
            }
        } else if let Some((h, ps)) = authority.rsplit_once(':') {
            let p = ps
                .parse::<u16>()
                .map_err(|_| "Invalid URL port.".to_string())?;
            (h, p)
        } else {
            (authority, default_port)
        };
        if host.is_empty() {
            return Err("URL host is empty.".into());
        }
        Ok(ParsedUrl {
            https,
            host,
            port,
            path,
        })
    }

    /// Counts a request that can load or run a model on this PC's Ollama as a use of it, so an
    /// update never cuts it off (T-132). Probes (`GET`) don't count.
    fn ollama_use(
        method: &str,
        url: &ParsedUrl<'_>,
    ) -> Result<Option<crate::tools::gate::Use>, String> {
        let local = url.port == 11434 && matches!(url.host, "127.0.0.1" | "localhost");
        if !local || method == "GET" {
            return Ok(None);
        }
        crate::tools::gate::enter_ollama()
            .map(Some)
            .map_err(|e| format!("{e}."))
    }

    pub fn get_json(
        url: &str,
        headers: &[(&str, &str)],
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), String> {
        request_json("GET", url, headers, None, timeout)
    }

    pub fn post_json(
        url: &str,
        headers: &[(&str, &str)],
        req_body: &[u8],
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), String> {
        request_json("POST", url, headers, Some(req_body), timeout)
    }

    fn request_json(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        req_body: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), String> {
        let parsed = parse_url(url)?;
        check_headers(headers)?;
        let _tool = ollama_use(method, &parsed)?;
        if parsed.https {
            return win::request(method, &parsed, headers, req_body, timeout);
        }
        tcp_request(method, &parsed, headers, req_body, timeout)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stream_lines(
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        cancelled: &Arc<AtomicBool>,
        slot: &Arc<CancelSlot>,
        idle_timeout: Duration,
        on_line: &mut dyn FnMut(&str) -> bool,
    ) -> Result<StreamOutcome, String> {
        let parsed = parse_url(url)?;
        check_headers(headers)?;
        let _tool = ollama_use(method, &parsed)?;
        if parsed.https {
            return win::stream(
                method,
                &parsed,
                headers,
                body,
                cancelled,
                slot,
                idle_timeout,
                on_line,
            );
        }
        tcp_stream(
            method,
            &parsed,
            headers,
            body,
            cancelled,
            slot,
            idle_timeout,
            on_line,
        )
    }

    fn connect_tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
        let addr = (host, port)
            .to_socket_addrs()
            .map_err(|e| format!("Could not resolve {host}:{port}: {e}"))?
            .next()
            .ok_or_else(|| format!("No address found for {host}:{port}"))?;
        TcpStream::connect_timeout(&addr, timeout)
            .map_err(|e| format!("Could not connect to {host}:{port}: {e}"))
    }

    fn write_http_request(
        stream: &mut TcpStream,
        method: &str,
        parsed: &ParsedUrl<'_>,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
    ) -> Result<(), String> {
        let mut req = format!(
            "{method} {} HTTP/1.1\r\nHost: {}:{}\r\nConnection: close\r\n",
            parsed.path, parsed.host, parsed.port
        );
        for (k, v) in headers {
            req.push_str(k);
            req.push_str(": ");
            req.push_str(v);
            req.push_str("\r\n");
        }
        if let Some(b) = body {
            req.push_str(&format!("Content-Length: {}\r\n", b.len()));
        }
        req.push_str("\r\n");
        stream
            .write_all(req.as_bytes())
            .map_err(|e| format!("Failed sending HTTP request: {e}"))?;
        if let Some(b) = body {
            stream
                .write_all(b)
                .map_err(|e| format!("Failed sending HTTP request body: {e}"))?;
        }
        Ok(())
    }

    struct HeaderInfo {
        status: u16,
        chunked: bool,
        content_length: Option<usize>,
        leftover: Vec<u8>,
    }

    fn read_headers(
        stream: &mut TcpStream,
        cancelled: &AtomicBool,
        idle_timeout: Duration,
    ) -> Result<Result<HeaderInfo, StreamOutcome>, String> {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 2048];
        let mut last = Instant::now();
        let split_at = loop {
            if cancelled.load(Ordering::SeqCst) {
                return Ok(Err(StreamOutcome::Cancelled));
            }
            match stream.read(&mut tmp) {
                Ok(0) => {
                    return Err("Connection closed before HTTP headers arrived.".into());
                }
                Ok(n) => {
                    last = Instant::now();
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = find_header_end(&buf) {
                        break pos;
                    }
                    if buf.len() > MAX_HEADER_BYTES {
                        return Err("HTTP response headers exceeded 64 KB.".into());
                    }
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if cancelled.load(Ordering::SeqCst) {
                        return Ok(Err(StreamOutcome::Cancelled));
                    }
                    if last.elapsed() >= idle_timeout {
                        return Err("Timed out waiting for HTTP response headers.".into());
                    }
                }
                Err(e) => {
                    if cancelled.load(Ordering::SeqCst) {
                        return Ok(Err(StreamOutcome::Cancelled));
                    }
                    return Err(format!("Failed reading HTTP headers: {e}"));
                }
            }
        };

        let (head_bytes, sep_len) = split_at;
        let head = String::from_utf8_lossy(&buf[..head_bytes]);
        let mut lines = head.lines();
        let status_line = lines.next().unwrap_or_default();
        let status = status_line
            .split_whitespace()
            .nth(1)
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| "Invalid HTTP status line.".to_string())?;

        let mut chunked = false;
        let mut content_length = None;
        for line in lines {
            if let Some((name, val)) = line.split_once(':') {
                let name = name.trim();
                let val = val.trim();
                if name.eq_ignore_ascii_case("transfer-encoding")
                    && val.to_ascii_lowercase().contains("chunked")
                {
                    chunked = true;
                } else if name.eq_ignore_ascii_case("content-length") {
                    content_length = val.parse::<usize>().ok();
                }
            }
        }

        let leftover = buf[head_bytes + sep_len..].to_vec();
        Ok(Ok(HeaderInfo {
            status,
            chunked,
            content_length,
            leftover,
        }))
    }

    fn find_header_end(buf: &[u8]) -> Option<(usize, usize)> {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            return Some((pos, 4));
        }
        buf.windows(2)
            .position(|w| w == b"\n\n")
            .map(|pos| (pos, 2))
    }

    struct BufferedTcp<'a> {
        stream: &'a mut TcpStream,
        buf: Vec<u8>,
        pos: usize,
        cancelled: &'a AtomicBool,
        idle_timeout: Duration,
        last_activity: Instant,
    }

    impl<'a> BufferedTcp<'a> {
        fn new(
            stream: &'a mut TcpStream,
            leftover: Vec<u8>,
            cancelled: &'a AtomicBool,
            idle_timeout: Duration,
        ) -> Self {
            Self {
                stream,
                buf: leftover,
                pos: 0,
                cancelled,
                idle_timeout,
                last_activity: Instant::now(),
            }
        }

        fn fill(&mut self) -> Result<Option<usize>, String> {
            if self.pos < self.buf.len() {
                return Ok(Some(self.buf.len() - self.pos));
            }
            self.buf.clear();
            self.pos = 0;
            let mut tmp = [0u8; 4096];
            loop {
                if self.cancelled.load(Ordering::SeqCst) {
                    return Ok(None);
                }
                match self.stream.read(&mut tmp) {
                    Ok(0) => return Ok(Some(0)),
                    Ok(n) => {
                        self.last_activity = Instant::now();
                        self.buf.extend_from_slice(&tmp[..n]);
                        return Ok(Some(n));
                    }
                    Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                        if self.cancelled.load(Ordering::SeqCst) {
                            return Ok(None);
                        }
                        if self.last_activity.elapsed() >= self.idle_timeout {
                            return Err("HTTP stream timed out without data.".into());
                        }
                    }
                    Err(e) => {
                        if self.cancelled.load(Ordering::SeqCst) {
                            return Ok(None);
                        }
                        return Err(format!("HTTP read failed: {e}"));
                    }
                }
            }
        }

        fn read_some(&mut self, max: usize) -> Result<Option<Vec<u8>>, String> {
            match self.fill()? {
                None => Ok(None),
                Some(0) => Ok(Some(Vec::new())),
                Some(_) => {
                    let take = (self.buf.len() - self.pos).min(max);
                    let out = self.buf[self.pos..self.pos + take].to_vec();
                    self.pos += take;
                    Ok(Some(out))
                }
            }
        }

        fn read_exact_or_cancel(&mut self, len: usize) -> Result<Option<Vec<u8>>, String> {
            let mut out = Vec::with_capacity(len.min(64 * 1024));
            while out.len() < len {
                match self.read_some(len - out.len())? {
                    None => return Ok(None),
                    Some(chunk) if chunk.is_empty() => {
                        return Err("Unexpected EOF in HTTP body.".into());
                    }
                    Some(chunk) => out.extend_from_slice(&chunk),
                }
            }
            Ok(Some(out))
        }

        fn read_crlf_line(&mut self) -> Result<Option<String>, String> {
            let mut line = Vec::new();
            loop {
                match self.fill()? {
                    None => return Ok(None),
                    Some(0) => {
                        if line.is_empty() {
                            return Err("Unexpected EOF reading HTTP chunk header.".into());
                        }
                        break;
                    }
                    Some(_) => {
                        if let Some(rel) = self.buf[self.pos..].iter().position(|&b| b == b'\n') {
                            line.extend_from_slice(&self.buf[self.pos..self.pos + rel]);
                            self.pos += rel + 1;
                            break;
                        }
                        line.extend_from_slice(&self.buf[self.pos..]);
                        self.pos = self.buf.len();
                        if line.len() > 4096 {
                            return Err("Chunked size line too long.".into());
                        }
                    }
                }
            }
            Ok(Some(
                String::from_utf8_lossy(&line)
                    .trim_end_matches('\r')
                    .to_string(),
            ))
        }
    }

    fn read_decoded_body(
        reader: &mut BufferedTcp<'_>,
        info: &HeaderInfo,
        max_bytes: usize,
        mut on_chunk: impl FnMut(&[u8]) -> bool,
    ) -> Result<StreamOutcome, String> {
        let mut total = 0usize;
        if info.chunked {
            loop {
                let Some(size_line) = reader.read_crlf_line()? else {
                    return Ok(StreamOutcome::Cancelled);
                };
                let hex = size_line.split(';').next().unwrap_or("").trim();
                let size = usize::from_str_radix(hex, 16)
                    .map_err(|_| "Invalid HTTP chunk size.".to_string())?;
                if size == 0 {
                    break;
                }
                let to_read = size.min(max_bytes.saturating_sub(total));
                if to_read > 0 {
                    let Some(bytes) = reader.read_exact_or_cancel(to_read)? else {
                        return Ok(StreamOutcome::Cancelled);
                    };
                    total += bytes.len();
                    if !on_chunk(&bytes) {
                        return Ok(StreamOutcome::Completed);
                    }
                }
                if total >= max_bytes {
                    break;
                }
                // Consume trailing \r\n after chunk data.
                if reader.read_crlf_line()?.is_none() {
                    return Ok(StreamOutcome::Cancelled);
                }
            }
            Ok(StreamOutcome::Completed)
        } else if let Some(mut remaining) = info.content_length {
            remaining = remaining.min(max_bytes);
            while remaining > 0 {
                let Some(chunk) = reader.read_some(remaining)? else {
                    return Ok(StreamOutcome::Cancelled);
                };
                if chunk.is_empty() {
                    break;
                }
                remaining -= chunk.len();
                if !on_chunk(&chunk) {
                    return Ok(StreamOutcome::Completed);
                }
            }
            Ok(StreamOutcome::Completed)
        } else {
            while total < max_bytes {
                let Some(chunk) = reader.read_some(max_bytes - total)? else {
                    return Ok(StreamOutcome::Cancelled);
                };
                if chunk.is_empty() {
                    break;
                }
                total += chunk.len();
                if !on_chunk(&chunk) {
                    return Ok(StreamOutcome::Completed);
                }
            }
            Ok(StreamOutcome::Completed)
        }
    }

    fn tcp_request(
        method: &str,
        parsed: &ParsedUrl<'_>,
        headers: &[(&str, &str)],
        req_body: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<(u16, Vec<u8>), String> {
        let mut stream = connect_tcp(parsed.host, parsed.port, timeout)?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
        let _ = stream.set_write_timeout(Some(timeout));
        write_http_request(&mut stream, method, parsed, headers, req_body)?;
        let cancelled = AtomicBool::new(false);
        let info = match read_headers(&mut stream, &cancelled, timeout)? {
            Ok(i) => i,
            Err(_) => return Err("Request cancelled.".into()),
        };
        let mut reader = BufferedTcp::new(&mut stream, info.leftover.clone(), &cancelled, timeout);
        let mut body = Vec::new();
        read_decoded_body(&mut reader, &info, MAX_JSON_BODY, |chunk| {
            body.extend_from_slice(chunk);
            true
        })?;
        Ok((info.status, body))
    }

    #[allow(clippy::too_many_arguments)]
    fn tcp_stream(
        method: &str,
        parsed: &ParsedUrl<'_>,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        cancelled: &Arc<AtomicBool>,
        slot: &Arc<CancelSlot>,
        idle_timeout: Duration,
        on_line: &mut dyn FnMut(&str) -> bool,
    ) -> Result<StreamOutcome, String> {
        let mut stream = connect_tcp(parsed.host, parsed.port, Duration::from_secs(10))?;
        let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
        let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));
        if let Ok(cloned) = stream.try_clone() {
            slot.set_tcp(cloned);
        }

        let res = (|| -> Result<StreamOutcome, String> {
            write_http_request(&mut stream, method, parsed, headers, body)?;
            let info = match read_headers(&mut stream, cancelled, idle_timeout)? {
                Ok(i) => i,
                Err(outcome) => return Ok(outcome),
            };
            let mut reader =
                BufferedTcp::new(&mut stream, info.leftover.clone(), cancelled, idle_timeout);

            if !(200..=299).contains(&info.status) {
                let mut err_body = Vec::new();
                let _ = read_decoded_body(&mut reader, &info, MAX_ERROR_BODY, |chunk| {
                    err_body.extend_from_slice(chunk);
                    true
                });
                return Err(format_http_error(info.status, &err_body));
            }

            let mut line_buf = Vec::new();
            let mut stopped_early = false;
            let outcome = read_decoded_body(&mut reader, &info, usize::MAX, |chunk| {
                for &b in chunk {
                    if b == b'\n' {
                        let s = String::from_utf8_lossy(&line_buf);
                        let trimmed = s.trim_end_matches('\r');
                        let keep_going = on_line(trimmed);
                        line_buf.clear();
                        if !keep_going {
                            stopped_early = true;
                            return false;
                        }
                    } else if line_buf.len() < MAX_LINE_BYTES {
                        line_buf.push(b);
                    }
                }
                true
            })?;

            if outcome == StreamOutcome::Cancelled {
                return Ok(StreamOutcome::Cancelled);
            }
            if !stopped_early && !line_buf.is_empty() {
                let s = String::from_utf8_lossy(&line_buf);
                let _ = on_line(s.trim_end_matches('\r'));
            }
            Ok(StreamOutcome::Completed)
        })();

        let _ = slot.clear();
        res
    }

    pub(super) fn format_http_error(status: u16, body: &[u8]) -> String {
        let text = String::from_utf8_lossy(body);
        if let Ok(v) = serde_json::from_str::<Value>(text.trim())
            && let Some(msg) = v["error"]["message"]
                .as_str()
                .or_else(|| v["error"].as_str())
                .or_else(|| v["message"].as_str())
                .filter(|s| !s.trim().is_empty())
        {
            return format!("HTTP {status}: {}", shorten(msg.trim(), 240));
        }
        let cleaned = text.trim();
        if cleaned.is_empty() {
            format!("HTTP {status}")
        } else {
            format!("HTTP {status}: {}", shorten(cleaned, 240))
        }
    }

    #[cfg(windows)]
    mod win {
        use super::{
            CancelSlot, MAX_ERROR_BODY, MAX_JSON_BODY, MAX_LINE_BYTES, ParsedUrl, StreamOutcome,
            format_http_error,
        };
        use std::ffi::{c_int, c_void};
        use std::io;
        use std::ptr;
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;

        const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
        const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
        const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
        const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;
        const WINHTTP_OPTION_REDIRECT_POLICY: u32 = 88;
        const WINHTTP_OPTION_REDIRECT_POLICY_NEVER: u32 = 0;

        #[link(name = "winhttp")]
        unsafe extern "system" {
            fn WinHttpOpen(
                agent: *const u16,
                access_type: u32,
                proxy: *const u16,
                proxy_bypass: *const u16,
                flags: u32,
            ) -> *mut c_void;
            pub(super) fn WinHttpCloseHandle(handle: *mut c_void) -> i32;
            fn WinHttpConnect(
                session: *mut c_void,
                server_name: *const u16,
                server_port: u16,
                reserved: u32,
            ) -> *mut c_void;
            fn WinHttpOpenRequest(
                connect: *mut c_void,
                verb: *const u16,
                object_name: *const u16,
                version: *const u16,
                referrer: *const u16,
                accept_types: *const *const u16,
                flags: u32,
            ) -> *mut c_void;
            fn WinHttpSetTimeouts(
                handle: *mut c_void,
                resolve_timeout: c_int,
                connect_timeout: c_int,
                send_timeout: c_int,
                receive_timeout: c_int,
            ) -> i32;
            fn WinHttpSendRequest(
                request: *mut c_void,
                headers: *const u16,
                headers_length: u32,
                optional: *const c_void,
                optional_length: u32,
                total_length: u32,
                context: usize,
            ) -> i32;
            fn WinHttpReceiveResponse(request: *mut c_void, reserved: *mut c_void) -> i32;
            fn WinHttpSetOption(
                handle: *mut c_void,
                option: u32,
                buffer: *const c_void,
                buffer_length: u32,
            ) -> i32;
            fn WinHttpQueryHeaders(
                request: *mut c_void,
                info_level: u32,
                name: *const u16,
                buffer: *mut c_void,
                buffer_length: *mut u32,
                index: *mut u32,
            ) -> i32;
            fn WinHttpReadData(
                request: *mut c_void,
                buffer: *mut c_void,
                bytes_to_read: u32,
                bytes_read: *mut u32,
            ) -> i32;
        }

        struct Handle(*mut c_void);
        impl Drop for Handle {
            fn drop(&mut self) {
                if !self.0.is_null() {
                    // SAFETY: owned handle closed once on drop.
                    unsafe { WinHttpCloseHandle(self.0) };
                }
            }
        }

        fn to_wide(s: &str) -> Vec<u16> {
            s.encode_utf16().chain(std::iter::once(0)).collect()
        }

        fn format_headers(headers: &[(&str, &str)]) -> Vec<u16> {
            let mut s = String::new();
            for (k, v) in headers {
                s.push_str(k);
                s.push_str(": ");
                s.push_str(v);
                s.push_str("\r\n");
            }
            s.encode_utf16().collect()
        }

        pub fn request(
            method: &str,
            parsed: &ParsedUrl<'_>,
            headers: &[(&str, &str)],
            req_body: Option<&[u8]>,
            timeout: Duration,
        ) -> Result<(u16, Vec<u8>), String> {
            let mut body = Vec::new();
            let status = send_and_read(
                method,
                parsed,
                headers,
                req_body,
                &AtomicBool::new(false),
                None,
                timeout,
                |status, chunk| {
                    if status >= 300 && body.len() >= MAX_ERROR_BODY {
                        return false;
                    }
                    let cap = if status >= 300 {
                        MAX_ERROR_BODY
                    } else {
                        MAX_JSON_BODY
                    };
                    let take = chunk.len().min(cap.saturating_sub(body.len()));
                    body.extend_from_slice(&chunk[..take]);
                    body.len() < cap
                },
            )?;
            Ok((status.0, body))
        }

        #[allow(clippy::too_many_arguments)]
        pub fn stream(
            method: &str,
            parsed: &ParsedUrl<'_>,
            headers: &[(&str, &str)],
            body: Option<&[u8]>,
            cancelled: &Arc<AtomicBool>,
            slot: &Arc<CancelSlot>,
            idle_timeout: Duration,
            on_line: &mut dyn FnMut(&str) -> bool,
        ) -> Result<StreamOutcome, String> {
            let mut err_body = Vec::new();
            let mut line_buf = Vec::new();
            let mut stopped_early = false;
            let mut response_status = 0u16;

            let (status, outcome) = send_and_read(
                method,
                parsed,
                headers,
                body,
                cancelled.as_ref(),
                Some(slot),
                idle_timeout,
                |status, chunk| {
                    response_status = status;
                    if !(200..=299).contains(&status) {
                        let take = chunk
                            .len()
                            .min(MAX_ERROR_BODY.saturating_sub(err_body.len()));
                        err_body.extend_from_slice(&chunk[..take]);
                        return err_body.len() < MAX_ERROR_BODY;
                    }
                    for &b in chunk {
                        if b == b'\n' {
                            let s = String::from_utf8_lossy(&line_buf);
                            let keep_going = on_line(s.trim_end_matches('\r'));
                            line_buf.clear();
                            if !keep_going {
                                stopped_early = true;
                                return false;
                            }
                        } else if line_buf.len() < MAX_LINE_BYTES {
                            line_buf.push(b);
                        }
                    }
                    true
                },
            )?;

            if outcome == StreamOutcome::Cancelled {
                return Ok(StreamOutcome::Cancelled);
            }
            if !(200..=299).contains(&status) {
                return Err(format_http_error(status, &err_body));
            }
            if !stopped_early && !line_buf.is_empty() {
                let s = String::from_utf8_lossy(&line_buf);
                let _ = on_line(s.trim_end_matches('\r'));
            }
            Ok(StreamOutcome::Completed)
        }

        #[allow(clippy::too_many_arguments)]
        fn send_and_read(
            method: &str,
            parsed: &ParsedUrl<'_>,
            headers: &[(&str, &str)],
            body: Option<&[u8]>,
            cancelled: &AtomicBool,
            slot: Option<&Arc<CancelSlot>>,
            idle_timeout: Duration,
            mut on_bytes: impl FnMut(u16, &[u8]) -> bool,
        ) -> Result<(u16, StreamOutcome), String> {
            let agent = to_wide("CentralHub/1.0");
            // SAFETY: WinHTTP session with automatic system proxy detection.
            let session_raw = unsafe {
                WinHttpOpen(
                    agent.as_ptr(),
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    ptr::null(),
                    ptr::null(),
                    0,
                )
            };
            if session_raw.is_null() {
                return Err(format!(
                    "WinHttpOpen failed: {}",
                    io::Error::last_os_error()
                ));
            }
            let session = Handle(session_raw);

            let recv_ms = idle_timeout.as_millis().min(i32::MAX as u128) as c_int;
            // SAFETY: `session.0` is a valid session handle.
            unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, recv_ms) };

            let host_w = to_wide(parsed.host);
            // SAFETY: `host_w` is NUL-terminated.
            let conn_raw = unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) };
            if conn_raw.is_null() {
                return Err(format!(
                    "WinHttpConnect failed: {}",
                    io::Error::last_os_error()
                ));
            }
            let conn = Handle(conn_raw);

            let verb_w = to_wide(method);
            let path_w = to_wide(parsed.path);
            let flags = if parsed.https { WINHTTP_FLAG_SECURE } else { 0 };
            // SAFETY: valid connection handle and NUL-terminated verb/path strings.
            let req_raw = unsafe {
                WinHttpOpenRequest(
                    conn.0,
                    verb_w.as_ptr(),
                    path_w.as_ptr(),
                    ptr::null(),
                    ptr::null(),
                    ptr::null(),
                    flags,
                )
            };
            if req_raw.is_null() {
                return Err(format!(
                    "WinHttpOpenRequest failed: {}",
                    io::Error::last_os_error()
                ));
            }
            let mut req = Handle(req_raw);

            // Never follow redirects: WinHTTP would resend `x-api-key` / `Authorization` to
            // the new host. A 3xx is reported as an error like the TCP path does.
            let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            // SAFETY: valid request handle; the option takes a 4-byte DWORD.
            let set = unsafe {
                WinHttpSetOption(
                    req.0,
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    (&raw const never).cast(),
                    size_of::<u32>() as u32,
                )
            };
            if set == 0 {
                return Err(format!(
                    "Could not turn off HTTP redirects: {}",
                    io::Error::last_os_error()
                ));
            }

            if let Some(s) = slot
                && !s.set_winhttp(req_raw)
            {
                return Ok((0, StreamOutcome::Cancelled));
            }
            // Wraps each blocking WinHTTP call so `CancelSlot::abort` can interrupt it.
            // `None` means cancelled: either before the call or while it ran (then the handle
            // is already closed and must not be used again).
            let guarded = |call: &mut dyn FnMut() -> i32| -> Option<i32> {
                if let Some(s) = slot {
                    if !s.begin_call() {
                        return None;
                    }
                    let r = call();
                    if !s.end_call() {
                        return None;
                    }
                    Some(r)
                } else {
                    Some(call())
                }
            };

            let res = (|| -> Result<(u16, StreamOutcome), String> {
                let hdr_w = format_headers(headers);
                let (hdr_ptr, hdr_len) = if hdr_w.is_empty() {
                    (ptr::null(), 0)
                } else {
                    (hdr_w.as_ptr(), hdr_w.len() as u32)
                };
                let (opt_ptr, opt_len) = match body {
                    Some(b) if !b.is_empty() => (b.as_ptr().cast::<c_void>(), b.len() as u32),
                    _ => (ptr::null(), 0),
                };
                // SAFETY: header and body buffers outlive the synchronous send call.
                let req_h = req.0;
                let Some(sent) = guarded(&mut || unsafe {
                    WinHttpSendRequest(req_h, hdr_ptr, hdr_len, opt_ptr, opt_len, opt_len, 0)
                }) else {
                    return Ok((0, StreamOutcome::Cancelled));
                };
                if sent == 0 {
                    if cancelled.load(Ordering::SeqCst) {
                        return Ok((0, StreamOutcome::Cancelled));
                    }
                    return Err(format!(
                        "HTTPS request failed: {}",
                        io::Error::last_os_error()
                    ));
                }

                // SAFETY: `req_h` was sent successfully and is still open (guarded).
                let Some(received) =
                    guarded(&mut || unsafe { WinHttpReceiveResponse(req_h, ptr::null_mut()) })
                else {
                    return Ok((0, StreamOutcome::Cancelled));
                };
                if received == 0 {
                    if cancelled.load(Ordering::SeqCst) {
                        return Ok((0, StreamOutcome::Cancelled));
                    }
                    return Err(format!(
                        "HTTPS response failed: {}",
                        io::Error::last_os_error()
                    ));
                }

                let mut status_code: u32 = 0;
                let mut len: u32 = size_of::<u32>() as u32;
                // SAFETY: `status_code` is a 4-byte integer buffer matching `len`.
                let Some(ok) = guarded(&mut || unsafe {
                    WinHttpQueryHeaders(
                        req_h,
                        WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                        ptr::null(),
                        (&raw mut status_code).cast(),
                        &raw mut len,
                        ptr::null_mut(),
                    )
                }) else {
                    return Ok((0, StreamOutcome::Cancelled));
                };
                if ok == 0 {
                    return Err(format!(
                        "Could not read HTTP status: {}",
                        io::Error::last_os_error()
                    ));
                }
                let status = status_code as u16;

                let mut buf = [0u8; 8192];
                loop {
                    if cancelled.load(Ordering::SeqCst) {
                        return Ok((status, StreamOutcome::Cancelled));
                    }
                    let mut read_len: u32 = 0;
                    // SAFETY: `buf` is writable for `buf.len()` bytes.
                    let buf_ptr = buf.as_mut_ptr();
                    let Some(ok) = guarded(&mut || unsafe {
                        WinHttpReadData(req_h, buf_ptr.cast(), 8192, &raw mut read_len)
                    }) else {
                        return Ok((status, StreamOutcome::Cancelled));
                    };
                    if ok == 0 {
                        if cancelled.load(Ordering::SeqCst) {
                            return Ok((status, StreamOutcome::Cancelled));
                        }
                        return Err(format!(
                            "HTTPS stream read failed: {}",
                            io::Error::last_os_error()
                        ));
                    }
                    if read_len == 0 {
                        break;
                    }
                    if !on_bytes(status, &buf[..read_len as usize]) {
                        break;
                    }
                }
                Ok((status, StreamOutcome::Completed))
            })();

            // If `abort()` closed the handle during a call, disarm `Handle::drop` so it is
            // never closed twice.
            if let Some(s) = slot
                && s.clear()
            {
                req.0 = ptr::null_mut();
            }
            res
        }
    }

    #[cfg(not(windows))]
    mod win {
        use super::{CancelSlot, ParsedUrl, StreamOutcome};
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;
        use std::time::Duration;

        pub fn get(
            _parsed: &ParsedUrl<'_>,
            _headers: &[(&str, &str)],
            _timeout: Duration,
        ) -> Result<(u16, Vec<u8>), String> {
            Err("HTTPS requests via WinHTTP are only supported on Windows.".into())
        }

        #[allow(clippy::too_many_arguments)]
        pub fn stream(
            _method: &str,
            _parsed: &ParsedUrl<'_>,
            _headers: &[(&str, &str)],
            _body: Option<&[u8]>,
            _cancelled: &Arc<AtomicBool>,
            _slot: &Arc<CancelSlot>,
            _idle_timeout: Duration,
            _on_line: &mut dyn FnMut(&str) -> bool,
        ) -> Result<StreamOutcome, String> {
            Err("HTTPS requests via WinHTTP are only supported on Windows.".into())
        }
    }

    #[cfg(test)]
    pub(crate) fn read_test_http_request(stream: &mut TcpStream) -> String {
        let mut raw = Vec::new();
        let mut buf = [0u8; 2048];
        let mut header_end = None;
        let mut expected_total = None;
        loop {
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&buf[..n]);
            if header_end.is_none()
                && let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
            {
                let end = pos + 4;
                header_end = Some(end);
                let hdr = String::from_utf8_lossy(&raw[..end]);
                let cl = hdr
                    .lines()
                    .find_map(|l| {
                        let (k, v) = l.split_once(':')?;
                        k.trim()
                            .eq_ignore_ascii_case("content-length")
                            .then(|| v.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                expected_total = Some(end + cl);
            }
            if let Some(total) = expected_total
                && raw.len() >= total
            {
                break;
            }
        }
        String::from_utf8_lossy(&raw).into_owned()
    }

    #[cfg(test)]
    pub(crate) fn write_test_http_response(stream: &mut TcpStream, resp: &[u8]) {
        stream.write_all(resp).unwrap();
        let _ = stream.flush();
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut drain = [0u8; 64];
        while matches!(stream.read(&mut drain), Ok(n) if n > 0) {}
    }

    /// Serves one request with `body` as a 200 reply and hands back the request's JSON body,
    /// so a test can check what a provider sent (T-035).
    #[cfg(test)]
    pub(crate) fn serve_once_capturing_body(
        content_type: &'static str,
        body: &'static str,
    ) -> (
        std::net::SocketAddr,
        std::thread::JoinHandle<serde_json::Value>,
    ) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_test_http_request(&mut stream);
            let json = req.split_once("\r\n\r\n").map_or("", |(_, b)| b);
            let sent = serde_json::from_str(json).unwrap();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            write_test_http_response(&mut stream, resp.as_bytes());
            sent
        });
        (addr, handle)
    }
}

/// "Thinking…" in the quiet gaps of an agent that says nothing while it thinks (T-116). Codex
/// and Antigravity send their reasoning on some turns only (probes, 2026-12-15), so, as with
/// Claude, the chat says "Thinking…" where the agent is working out its next step: from the
/// prompt's start and after the last running step ends, until its next output. One thought is
/// open at a time; anything the chat shows besides thinking ends it.
#[derive(Default)]
pub struct QuietThinking {
    /// Nothing but thinking was sent since the last `ThinkingStarted`.
    open: bool,
    /// Steps started and not yet ended: "Thinking…" waits until the last one ends.
    running: std::collections::HashSet<String>,
}

impl QuietThinking {
    pub fn step_started(&mut self, id: &str) {
        self.running.insert(id.to_string());
    }

    /// A step ended: "Thinking…" when no other step still runs.
    pub fn step_ended(&mut self, id: &str) -> Option<ProviderEvent> {
        self.running.remove(id);
        self.running
            .is_empty()
            .then_some(ProviderEvent::ThinkingStarted)
    }

    /// Passes a line's events on, dropping a `ThinkingStarted` while a thought is already open.
    pub fn filter(&mut self, events: Vec<ProviderEvent>) -> Vec<ProviderEvent> {
        let mut out = Vec::with_capacity(events.len());
        for ev in events {
            match ev {
                ProviderEvent::ThinkingStarted if self.open => continue,
                ProviderEvent::ThinkingStarted | ProviderEvent::ThinkingDelta { .. } => {
                    self.open = true
                }
                // Lines to the agent and read receipts of steered messages don't show in the chat.
                // Nor do token counts, which can arrive in the middle of a thought.
                ProviderEvent::Write { .. }
                | ProviderEvent::SteerRead { .. }
                | ProviderEvent::Usage(_) => {}
                _ => self.open = false,
            }
            out.push(ev);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use credentials::{MemoryCredentialStore, save_provider_key};
    use std::net::TcpListener;

    #[test]
    fn a_step_summary_is_the_agents_own_words_for_a_command() {
        let of = |v: serde_json::Value| step_summary(&v);
        assert_eq!(
            of(serde_json::json!({"command": "npm test", "description": "Run the tests"})),
            Some("Run the tests".into())
        );
        assert_eq!(
            of(serde_json::json!({"CommandLine": "npm test", "toolSummary": "Run tests"})),
            Some("Run tests".into())
        );
        // An Agent call's description is what it works on, not a summary of a command.
        assert_eq!(
            of(serde_json::json!({"description": "Find it", "prompt": "x"})),
            None
        );
        assert_eq!(of(serde_json::json!({"command": "ls"})), None);
    }

    #[test]
    fn chat_messages_put_system_then_history_then_prompt() {
        let history = [
            ChatTurn {
                role: TurnRole::User,
                text: "one".into(),
            },
            ChatTurn {
                role: TurnRole::Assistant,
                text: "two".into(),
            },
        ];
        let roles = |m: Vec<serde_json::Value>| -> Vec<String> {
            m.iter()
                .map(|v| {
                    format!(
                        "{}:{}",
                        v["role"].as_str().unwrap(),
                        v["content"].as_str().unwrap()
                    )
                })
                .collect()
        };
        assert_eq!(
            roles(chat_messages(Some("be brief"), &history, "three")),
            ["system:be brief", "user:one", "assistant:two", "user:three"]
        );
        assert_eq!(roles(chat_messages(Some("  "), &[], "hi")), ["user:hi"]);
    }

    #[test]
    fn provider_statuses_reports_masked_keys_and_local_endpoints() {
        let ollama_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let ollama_addr = ollama_listener.local_addr().unwrap();
        let freellm_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let freellm_addr = freellm_listener.local_addr().unwrap();

        let ollama_server = std::thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = ollama_listener.accept().unwrap();
                let _ = http::read_test_http_request(&mut stream);
                let body = if idx == 0 {
                    r#"{"version":"0.40.19"}"#
                } else {
                    r#"{"models":[{"name":"qwen3:8b"}]}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                http::write_test_http_response(&mut stream, resp.as_bytes());
            }
        });

        let freellm_server = std::thread::spawn(move || {
            let (mut stream, _) = freellm_listener.accept().unwrap();
            let _ = http::read_test_http_request(&mut stream);
            let body = r#"{"data":[{"id":"gemini-2.5-flash"}]}"#;
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            http::write_test_http_response(&mut stream, resp.as_bytes());
        });

        let store = MemoryCredentialStore::new();
        save_provider_key(&store, "anthropic", "sk-ant-secret-1234").unwrap();
        save_provider_key(&store, "xai", "xai-secret-9876").unwrap();
        save_provider_key(&store, "freellm", "gw-secret-5678").unwrap();

        let tmp = tempfile::tempdir().unwrap();
        let roots = crate::extensions::roots::Roots::new(tmp.path().to_path_buf());
        let ollama_url = format!("http://{ollama_addr}");
        let freellm_url = format!("http://{freellm_addr}");
        std::fs::create_dir_all(roots.grok_dir().join("bin")).unwrap();
        std::fs::write(roots.grok_dir().join("bin").join("grok.exe"), b"").unwrap();
        let statuses = provider_statuses_with(
            &store,
            Some(&roots),
            &ollama_url,
            None,
            "http://127.0.0.1:1",
            &freellm_url,
        );
        ollama_server.join().unwrap();
        freellm_server.join().unwrap();

        let anthropic = statuses.iter().find(|s| s.id == "anthropic").unwrap();
        assert!(anthropic.configured);
        assert!(anthropic.available);
        assert_eq!(anthropic.masked_key.as_deref(), Some("••••1234"));

        let xai = statuses.iter().find(|s| s.id == "xai").unwrap();
        assert_eq!(xai.label, "Grok API");
        assert_eq!(xai.kind, ProviderKind::Api);
        assert!(xai.configured);
        assert!(xai.available);
        assert_eq!(xai.masked_key.as_deref(), Some("••••9876"));

        // Installed but not signed in: the saved key runs it, and the row says so.
        let grok = statuses.iter().find(|s| s.id == "grok").unwrap();
        assert!(grok.available && grok.configured);
        assert_eq!(grok.masked_key.as_deref(), Some("••••9876"));

        let ollama = statuses.iter().find(|s| s.id == "ollama").unwrap();
        assert!(ollama.available);
        assert_eq!(ollama.detail.as_deref(), Some("v0.40.19"));
        assert_eq!(ollama.models, vec!["qwen3:8b"]);

        let freellm = statuses.iter().find(|s| s.id == "freellm").unwrap();
        assert_eq!(freellm.label, "Central API");
        assert_eq!(freellm.kind, ProviderKind::Local);
        assert!(freellm.available);
        assert!(freellm.configured);
        assert_eq!(freellm.masked_key.as_deref(), Some("••••5678"));
        assert_eq!(freellm.detail.as_deref(), Some(freellm_url.as_str()));
        assert_eq!(freellm.models, vec!["auto"]);
    }
}
