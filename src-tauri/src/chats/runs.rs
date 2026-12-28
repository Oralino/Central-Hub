//! Continuing an imported chat from the hub (T-010). `send_chat_message` resumes a Claude
//! Code or Antigravity chat through its CLI and streams `chat-event`s to the chat view
//! (`src/chats/api.ts`); `cancel_chat_run` stops it. One run per chat at a time. The
//! chat's id and folder come from the hub's own index (`ChatsState`), never from the UI.
//! `start_chat` and `list_models` (T-011) start a new chat in a folder the owner picked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::ChatsState;
use super::backends::ChatBackend;
use super::claude_models;
use super::hub::{StoredMessage, StoredRole};
use super::model::{ChatSummary, Tool};
use super::names;
use super::next_prompt;
use crate::approvals::{ApprovalSource, Approvals};
use crate::extensions::roots::Roots;
use crate::providers::antigravity::{ModelFamily, ModelGroup};
use crate::providers::claude_backend::{self, Backend};
use crate::providers::credentials::{CredentialStore, WindowsCredentialStore};
use crate::providers::process::{self, CliCommand, Control, Limits, LineParser};
use crate::providers::{
    ChatTurn, ContextCategory, Effort, PermissionMode, Provider, ProviderEvent, RunningTask,
    TaskRequest, TurnRole, antigravity, antigravity_acp, claude_cli, codex_app_server, openai,
};
use crate::tools::{ToolId, gate};

/// Longest prompt the hub sends (characters); far above anything typed by hand.
const MAX_PROMPT: usize = 200_000;

/// Why an Antigravity app chat can't be continued from the hub.
pub const APP_CHAT: &str = "This chat was started in the Antigravity app. Continue a copy in the hub first, or continue it in Antigravity.";

/// Paid API models offered when the API's own list can't be read (`api_models::list`, T-131);
/// the same ids the Roster suggests (`src/roster/api.ts`).
pub const ANTHROPIC_API_MODELS: [&str; 4] = [
    "claude-fable-5-2",
    "claude-opus-5-6",
    "claude-sonnet-5-6",
    "claude-haiku-5-5",
];
pub const OPENAI_API_MODELS: [&str; 3] = ["gpt-5.2", "gpt-5.2-mini", "o4-mini"];

/// How a chat on a Local · API model runs (T-033): Claude Code pointed at the model
/// (T-034), the hub talking to the model's API itself, text only (T-035), or the Codex CLI on
/// Central's API router (T-193).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    ClaudeCode,
    Plain,
    Codex,
}

impl Engine {
    /// The tool whose chats this engine runs.
    fn tool(self) -> Tool {
        match self {
            Engine::ClaudeCode => Tool::ClaudeCode,
            Engine::Plain => Tool::Hub,
            Engine::Codex => Tool::Codex,
        }
    }

    /// The engine of a switch to a Local · API model, when it names none.
    fn of_target(target: &SwitchTarget) -> Engine {
        target.engine.unwrap_or(match target.tool {
            Tool::Hub => Engine::Plain,
            Tool::Codex => Engine::Codex,
            _ => Engine::ClaudeCode,
        })
    }
}

/// One source in the picker's Local · API group. Mirrors `LocalSource` in `api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSource {
    /// `ollama`, `strata`, `freellm`, `anthropic`, `openai` or `router` (the provider ids).
    pub id: String,
    pub label: String,
    /// How it's paid for, shown beside each model: local, free or per token.
    pub hint: String,
    pub models: Vec<ModelFamily>,
    /// Why `models` is empty: the server isn't running, or no key is saved.
    pub note: Option<String>,
    /// The engines this source can run; Claude Code needs an Anthropic-style endpoint.
    pub engines: Vec<Engine>,
    /// Why "Claude Code tools" isn't offered, when it isn't (shown in the Engine picker).
    pub tools_note: Option<String>,
    /// A short fact per model id, such as Ollama's download size ("6 GB") (T-089).
    #[serde(default)]
    pub model_details: std::collections::HashMap<String, String>,
}

/// Target model for `get_chat_handoff` and `switch_chat_model` (T-046).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchTarget {
    pub tool: Tool,
    pub model: String,
    #[serde(default)]
    pub effort: Option<Effort>,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub engine: Option<Engine>,
}

/// Preview and token counts for the handoff dialog and switch menu (T-046).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffInfo {
    pub status: String,
    pub text: String,
    pub tokens_est: u64,
    pub full_history_tokens_est: u64,
    pub updated_ms: Option<u64>,
    pub writer: Option<String>,
    pub is_switch_back: bool,
    /// Optional on-disk `HANDOFF.md` relative path when replacing generated summaries (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_file: Option<String>,
}

/// Live context window breakdown and reset/compact capabilities for an open chat (T-046).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatContextInfo {
    pub used_tokens: u64,
    pub window_tokens: u64,
    pub exact: bool,
    pub messages_tokens: u64,
    pub cached_tokens: u64,
    pub system_tokens: u64,
    pub handoff_tokens: u64,
    pub handoff_file: Option<String>,
    pub can_compact: bool,
    pub can_reset: bool,
    pub model_label: String,
    pub handoff_text: String,
    /// What fills the window, part by part, as Claude Code last reported it (T-074). Only for a
    /// Claude Code chat that has had a reply in this app session; the view then falls back to
    /// the two-part split above.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<ContextCategory>>,
}

/// Outcome returned immediately by `switch_chat_model` (T-046).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchChatResult {
    pub run_id: String,
    pub thread_id: String,
    pub active_tool: Tool,
    pub active_id: Option<String>,
    pub active_via: Option<String>,
}

/// True when a provider error message indicates a quota, usage, or rate limit (T-046, T-130).
pub fn is_quota_error(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "usage limit",
        "rate limit",
        "rate_limit",
        "too many requests",
        "429",
        "resource_exhausted",
        "insufficient_quota",
        "quota",
        "5-hour limit",
        "out of credits",
        "credit balance",
        "hit your limit",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

/// One `codex debug models` result and when it was read (T-108).
type CodexModelsRead = (std::time::Instant, Result<Vec<ModelFamily>, String>);

/// Runs in flight, by run id, plus the Antigravity model list once read (T-011).
#[derive(Default)]
pub struct ChatRuns {
    runs: Mutex<HashMap<String, Run>>,
    /// Active (and background-task) runs with their coalesced events, so a desktop or phone
    /// view opening or reconnecting mid-run catches up without losing live state (T-187).
    live: Mutex<HashMap<String, LiveRunState>>,
    next: AtomicU64,
    /// The last `agy models` list and when it was read; kept when a later read fails (T-131).
    agy_models: Mutex<Option<(std::time::Instant, Vec<ModelFamily>)>>,
    /// The last `codex debug models` result and when it was read (T-108). A failure is kept
    /// too, briefly, so a hung Codex doesn't make every picker open wait for the timeout.
    codex_models: Mutex<Option<CodexModelsRead>>,
    /// Last finished turn's reported usage and source id for Hub (Plain) chats (T-046).
    last_usage: Mutex<HashMap<(Tool, String), (crate::providers::Usage, String)>>,
    /// Claude Code runs whose process may outlive its reply because of background tasks, by
    /// run id (T-055). Kept apart from `runs`: a run is freed the moment its reply ends, but
    /// the Stop button for a task still needs the run's input.
    background: Mutex<HashMap<String, BackgroundRun>>,
    /// The last context usage Claude Code reported per chat (session id) (T-074).
    context_categories: Mutex<HashMap<String, Vec<ContextCategory>>>,
    /// The window Claude Code said it runs each chat's model at, per chat (session id).
    context_windows: Mutex<HashMap<String, u64>>,
}

/// A run that can take control lines while it works (T-055).
struct BackgroundRun {
    tool: Tool,
    /// Empty for a new chat until its `Started` event names it.
    chat_id: String,
    control: Arc<Control>,
    /// Ids of the tasks the run last listed; only these can be stopped.
    tasks: Vec<String>,
    /// Names of the MCP servers the run last listed; only these can be reconnected (T-074).
    mcp_servers: Vec<String>,
}

/// What the new-chat model picker offers (T-011). Mirrors `ModelCatalog` in `api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalog {
    pub claude: Vec<ModelFamily>,
    pub claude_installed: bool,
    pub antigravity: Vec<ModelFamily>,
    /// Why Antigravity's list is empty (not installed, or `agy models` failed).
    pub antigravity_error: Option<String>,
    /// Codex's models, from `codex debug models` (T-108); empty when it isn't installed.
    pub codex: Vec<ModelFamily>,
    /// Why Codex's list is empty (not installed, not signed in, or the listing failed).
    pub codex_error: Option<String>,
    /// Ollama, Strata, FreeLLMAPI and the paid APIs, in that order (T-033).
    pub local: Vec<LocalSource>,
}

/// Cap on stored replay bytes per live run so a very long stream never grows RAM unbounded.
const MAX_LIVE_EVENT_BYTES: usize = 2 * 1024 * 1024;

/// Metadata about a newly launched run, carried into `RunStarted` and `ActiveChatRun` (T-187).
struct RunMeta {
    prompt: String,
    mode: PermissionMode,
    /// When this run switched from another chat segment, the segment it left.
    from: Option<(Tool, String)>,
}

/// Snapshot of one active chat run (or one whose process still holds background tasks),
/// returned by `list_active_chat_runs` so any view opening or reconnecting mid-run catches up.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveChatRun {
    pub run_id: String,
    pub tool: Tool,
    pub chat_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_tool: Option<Tool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_chat_id: Option<String>,
    pub prompt: String,
    pub mode: PermissionMode,
    pub started_at_ms: u64,
    pub active: bool,
    pub seq: u64,
    pub events: Vec<ProviderEvent>,
}

struct LiveRunState {
    run_id: String,
    tool: Tool,
    chat_id: String,
    from_tool: Option<Tool>,
    from_chat_id: Option<String>,
    prompt: String,
    mode: PermissionMode,
    started_at_ms: u64,
    active: bool,
    seq: u64,
    events: Vec<ProviderEvent>,
    events_bytes: usize,
}

fn approx_event_bytes(ev: &ProviderEvent) -> usize {
    match ev {
        ProviderEvent::TextDelta { text } | ProviderEvent::ThinkingDelta { text } => {
            text.len() + 32
        }
        ProviderEvent::ToolUse { tool, detail } | ProviderEvent::Refused { tool, detail } => {
            tool.len() + detail.len() + 32
        }
        ProviderEvent::Notice { text } => text.len() + 32,
        ProviderEvent::Steered { id, text, .. } => id.len() + text.len() + 48,
        ProviderEvent::SteerRead { id } => id.len() + 32,
        _ => 128,
    }
}

impl LiveRunState {
    fn new(run_id: String, tool: Tool, chat_id: String, meta: RunMeta, started_at_ms: u64) -> Self {
        let (from_tool, from_chat_id) = match meta.from {
            Some((t, id)) => (Some(t), Some(id)),
            None => (None, None),
        };
        Self {
            run_id,
            tool,
            chat_id,
            from_tool,
            from_chat_id,
            prompt: meta.prompt,
            mode: meta.mode,
            started_at_ms,
            active: true,
            seq: 1,
            events: Vec::new(),
            events_bytes: 0,
        }
    }

    fn has_background_tasks(&self) -> bool {
        self.events.iter().any(|e| match e {
            ProviderEvent::BackgroundTasks { tasks } => !tasks.is_empty(),
            _ => false,
        })
    }

    fn push_bounded(&mut self, event: ProviderEvent) {
        let cost = approx_event_bytes(&event);
        if self.events_bytes + cost <= MAX_LIVE_EVENT_BYTES {
            self.events_bytes += cost;
            self.events.push(event);
        }
    }

    /// Folds an emitted event into the replay buffer, merging adjacent text/thinking deltas and
    /// replacing snapshot-style events (`Tasks`, `BackgroundTasks`, `McpServers`, `Usage`).
    fn record(&mut self, event: &ProviderEvent, bump_seq: bool) -> Option<u64> {
        let seq = if bump_seq {
            self.seq += 1;
            Some(self.seq)
        } else {
            None
        };
        match event {
            ProviderEvent::Started { session_id, .. } => {
                if self.chat_id.is_empty() && !session_id.is_empty() {
                    self.chat_id = session_id.clone();
                }
            }
            ProviderEvent::Done { .. }
            | ProviderEvent::Failed { .. }
            | ProviderEvent::Cancelled => {
                self.active = false;
                // Keep only post-turn state (background tasks, MCP connectors, subagents, and
                // still-unread steers) so a process staying up for background tasks stays compact.
                let read_ids: std::collections::HashSet<String> = self
                    .events
                    .iter()
                    .filter_map(|e| match e {
                        ProviderEvent::SteerRead { id } => Some(id.clone()),
                        _ => None,
                    })
                    .collect();
                self.events.retain(|e| match e {
                    ProviderEvent::BackgroundTasks { .. }
                    | ProviderEvent::McpServers { .. }
                    | ProviderEvent::Subagent(_) => true,
                    ProviderEvent::Steered { id, .. } => !read_ids.contains(id),
                    _ => false,
                });
                self.events_bytes = self.events.iter().map(approx_event_bytes).sum();
            }
            ProviderEvent::ThinkingDelta { text } => {
                self.active = true;
                if let Some(ProviderEvent::ThinkingDelta { text: prev }) = self.events.last_mut() {
                    if self.events_bytes + text.len() <= MAX_LIVE_EVENT_BYTES {
                        prev.push_str(text);
                        self.events_bytes += text.len();
                    }
                } else {
                    self.push_bounded(event.clone());
                }
            }
            ProviderEvent::ThinkingStarted => {
                self.active = true;
                self.push_bounded(ProviderEvent::ThinkingStarted);
            }
            ProviderEvent::TextDelta { text } => {
                self.active = true;
                if let Some(ProviderEvent::TextDelta { text: prev }) = self.events.last_mut() {
                    if self.events_bytes + text.len() <= MAX_LIVE_EVENT_BYTES {
                        prev.push_str(text);
                        self.events_bytes += text.len();
                    }
                } else {
                    self.push_bounded(event.clone());
                }
            }
            ProviderEvent::ToolUse { .. } => {
                self.active = true;
                self.push_bounded(event.clone());
            }
            ProviderEvent::Refused { .. }
            | ProviderEvent::Notice { .. }
            | ProviderEvent::Steered { .. } => {
                self.push_bounded(event.clone());
            }
            ProviderEvent::SteerRead { id } => {
                if self
                    .events
                    .iter()
                    .any(|e| matches!(e, ProviderEvent::Steered { id: sid, .. } if sid == id))
                {
                    self.active = true;
                }
                self.push_bounded(event.clone());
            }
            ProviderEvent::Usage(u) => {
                if let Some(ProviderEvent::Usage(prev)) = self
                    .events
                    .iter_mut()
                    .find(|e| matches!(e, ProviderEvent::Usage(_)))
                {
                    prev.output_tokens = prev.output_tokens.max(u.output_tokens);
                    prev.input_tokens = prev.input_tokens.max(u.input_tokens);
                    prev.cache_read_tokens = prev.cache_read_tokens.max(u.cache_read_tokens);
                } else {
                    self.push_bounded(ProviderEvent::Usage(*u));
                }
            }
            // Each of these holds the whole list, so the newest replaces the one before.
            ProviderEvent::Tasks { .. }
            | ProviderEvent::BackgroundTasks { .. }
            | ProviderEvent::McpServers { .. } => {
                let same = std::mem::discriminant(event);
                match self
                    .events
                    .iter_mut()
                    .find(|e| std::mem::discriminant(*e) == same)
                {
                    Some(slot) => *slot = event.clone(),
                    None => self.push_bounded(event.clone()),
                }
            }
            ProviderEvent::Subagent(sub) => {
                if let Some(ProviderEvent::Subagent(slot)) = self
                    .events
                    .iter_mut()
                    .find(|e| matches!(e, ProviderEvent::Subagent(s) if s.id == sub.id))
                {
                    *slot = sub.clone();
                } else {
                    self.push_bounded(ProviderEvent::Subagent(sub.clone()));
                }
            }
            ProviderEvent::RunStarted { .. }
            | ProviderEvent::Billing { .. }
            | ProviderEvent::Cost { .. }
            | ProviderEvent::ContextUsage { .. }
            | ProviderEvent::Answered(_)
            | ProviderEvent::Write { .. } => {}
        }
        seq
    }

    fn snapshot(&self) -> ActiveChatRun {
        ActiveChatRun {
            run_id: self.run_id.clone(),
            tool: self.tool,
            chat_id: self.chat_id.clone(),
            from_tool: self.from_tool,
            from_chat_id: self.from_chat_id.clone(),
            prompt: self.prompt.clone(),
            mode: self.mode,
            started_at_ms: self.started_at_ms,
            active: self.active,
            seq: self.seq,
            events: self.events.clone(),
        }
    }
}

struct Run {
    tool: Tool,
    chat_id: String,
    ollama_model: Option<String>,
    cancel: Option<Box<dyn Fn() + Send>>,
    cancel_requested: bool,
}

impl ChatRuns {
    /// Registers a newly launched run in the live ledger and returns its `RunStarted` event
    /// (`seq: 1`) for broadcast to all connected desktop and phone views (T-187).
    fn start_live(&self, run_id: &str, tool: Tool, chat_id: &str, meta: RunMeta) -> ChatEvent {
        let started_at_ms = crate::providers::now_ms();
        let state = LiveRunState::new(
            run_id.to_string(),
            tool,
            chat_id.to_string(),
            meta,
            started_at_ms,
        );
        let event = ProviderEvent::RunStarted {
            tool: state.tool,
            chat_id: state.chat_id.clone(),
            prompt: state.prompt.clone(),
            mode: state.mode,
            started_at_ms,
            from_tool: state.from_tool,
            from_chat_id: state.from_chat_id.clone(),
        };
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(run_id.to_string(), state);
        ChatEvent {
            run_id: run_id.to_string(),
            seq: Some(1),
            event,
        }
    }

    /// Records a sequenced run event and returns its sequence number for `ChatEvent`.
    fn record_event(&self, run_id: &str, event: &ProviderEvent) -> Option<u64> {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(run_id)
            .and_then(|s| s.record(event, true))
    }

    /// Records an out-of-band event (`Steered`) without advancing the forwarder's sequence.
    fn record_unsequenced(&self, run_id: &str, event: &ProviderEvent) {
        if let Some(s) = self
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(run_id)
        {
            s.record(event, false);
        }
    }

    /// Updates a new chat run's `chat_id` once its CLI reports `Started { session_id }`.
    fn set_live_chat_id(&self, run_id: &str, chat_id: &str) {
        if let Some(s) = self
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(run_id)
        {
            s.chat_id = chat_id.to_string();
        }
    }

    /// Removes a run from the live ledger once its forwarding thread exits.
    fn remove_live(&self, run_id: &str) {
        self.live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(run_id);
    }

    /// Snapshots every currently streaming run (or one still holding background tasks).
    fn active_snapshots(&self) -> Vec<ActiveChatRun> {
        let mut out: Vec<ActiveChatRun> = self
            .live
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|s| s.active || s.has_background_tasks())
            .map(LiveRunState::snapshot)
            .collect();
        out.sort_by_key(|s| s.started_at_ms);
        out
    }

    /// Has the picker read Antigravity's and Codex's lists again. Called after an update of
    /// either (T-132).
    pub fn expire_models(&self) {
        *self.agy_models.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.codex_models.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// Models currently running Ollama chat turns or switches in flight.
    pub fn active_ollama_models(&self) -> Vec<String> {
        self.runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter_map(|r| r.ollama_model.clone())
            .collect()
    }

    /// The chat a browser tool call belongs to (T-125), as the panel's chat key
    /// (`<tool>:<chat id>`). `run` is the call's `X-Hub-Run`: a reply in flight, or one whose
    /// process still waits on background tasks. With no run (Antigravity, whose MCP config is
    /// per folder), the only Antigravity reply running, if exactly one does. `None` when the
    /// run is unknown, its chat has no id yet, or the call can't be tied to one chat.
    pub fn browser_owner(&self, run: Option<&str>) -> Option<String> {
        // One lock at a time: `active_run_count` takes `background` before `runs`.
        let found = match run {
            Some(run) => {
                let replying = self
                    .runs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(run)
                    .map(|r| (r.tool, r.chat_id.clone()));
                replying.or_else(|| {
                    self.background
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(run)
                        .map(|b| (b.tool, b.chat_id.clone()))
                })
            }
            None => {
                let map = self.runs.lock().unwrap_or_else(|e| e.into_inner());
                let mut agy = map
                    .values()
                    .filter(|r| r.tool == Tool::Antigravity && !r.chat_id.is_empty());
                match (agy.next(), agy.next()) {
                    (Some(r), None) => Some((r.tool, r.chat_id.clone())),
                    _ => None,
                }
            }
        };
        let (tool, chat_id) = found.filter(|(_, id)| !id.is_empty())?;
        let tool = serde_json::to_value(tool).ok()?;
        Some(format!("{}:{chat_id}", tool.as_str()?))
    }

    /// True if any in-flight run belongs to `(tool, chat_id)`.
    pub fn is_chat_running(&self, tool: Tool, chat_id: &str) -> bool {
        self.runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|r| r.tool == tool && r.chat_id == chat_id)
    }

    /// Number of chat turns or switches currently in flight.
    /// Used by `updater::get_active_work_counts` to warn before restarting for an update (T-054).
    pub fn active_run_count(&self) -> usize {
        let replying = self.runs.lock().unwrap_or_else(|e| e.into_inner()).len();
        // A run that finished its reply but still has background tasks counts too (T-055).
        let waiting = self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(id, b)| {
                !b.tasks.is_empty()
                    && !self
                        .runs
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains_key(*id)
            })
            .count();
        replying + waiting
    }

    /// Sends the owner's message into a reply that is still running (T-110). A Claude Code
    /// reply takes it as a `priority: "next"` user line on its open input (T-055); an
    /// Antigravity reply (`agy acp`) as a second `session/prompt`; a Codex reply (`codex
    /// app-server`) as `turn/steer`. Returns the message's id,
    /// which the run's `SteerRead` event carries once the agent takes it. Any other run, or
    /// one whose reply has ended, is refused with `NOT_STEERABLE`; the chat then queues the
    /// message for the next turn. Called by `steer_chat_run`.
    pub fn steer(&self, run_id: &str, text: &str) -> Result<String, String> {
        if text.trim().is_empty() {
            return Err("Type a message first.".into());
        }
        if text.chars().count() > MAX_PROMPT {
            return Err("This message is too long to send.".into());
        }
        let replying = self
            .runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(run_id);
        let (tool, chat_id, control) = self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(run_id)
            .filter(|b| matches!(b.tool, Tool::ClaudeCode | Tool::Antigravity | Tool::Codex))
            .map(|b| (b.tool, b.chat_id.clone(), Arc::clone(&b.control)))
            .ok_or(NOT_STEERABLE)?;
        // While the reply runs, or (T-127) after a Claude Code reply whose process still runs
        // background tasks with its input open: the message then starts the CLI's next turn on
        // that process, so the tasks keep going. Any other ended reply has closed its input, and
        // the message goes out as a normal next turn.
        if !replying && !(tool == Tool::ClaudeCode && workers_listening(&control)) {
            return Err(NOT_STEERABLE.into());
        }
        let id = new_uuid();
        if tool == Tool::Antigravity {
            // The session id is known once the run reported it (`Started`).
            if !crate::providers::antigravity_acp::steer(&chat_id, &id, text, |l| {
                control.send_line(l)
            }) {
                return Err(NOT_STEERABLE.into());
            }
        } else if tool == Tool::Codex {
            // `turn/steer` names the running turn, known once `turn/start` answered.
            if !crate::providers::codex_app_server::steer(&chat_id, &id, text, |l| {
                control.send_line(l)
            }) {
                return Err(NOT_STEERABLE.into());
            }
        } else {
            control
                .send_line(&claude_cli::steer_line(&id, text))
                .map_err(|_| NOT_STEERABLE.to_string())?;
        }
        Ok(id)
    }

    /// Starts tracking a run's control channel (T-055): Claude Code's background tasks and, for
    /// Claude Code, Antigravity and Codex runs, where `steer` writes (T-110).
    fn track_background(&self, run_id: &str, tool: Tool, chat_id: &str, control: Arc<Control>) {
        self.background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                run_id.to_string(),
                BackgroundRun {
                    tool,
                    chat_id: chat_id.to_string(),
                    control,
                    tasks: Vec::new(),
                    mcp_servers: Vec::new(),
                },
            );
    }

    /// Records which MCP servers a run last listed (T-074).
    fn set_background_mcp(&self, run_id: &str, names: Vec<String>) {
        if let Some(b) = self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(run_id)
        {
            b.mcp_servers = names;
        }
    }

    /// Reconnects one MCP server of a run whose process is still up (T-074). The refreshed
    /// state arrives as an `McpServers` event.
    fn reconnect_mcp(&self, run_id: &str, server: &str) -> Result<(), String> {
        let control = {
            let map = self.background.lock().unwrap_or_else(|e| e.into_inner());
            let run = map
                .get(run_id)
                .ok_or("This chat isn't running, so its connectors can't be reconnected now.")?;
            if !run.mcp_servers.iter().any(|n| n == server) {
                return Err("That connector isn't in this chat any more.".into());
            }
            Arc::clone(&run.control)
        };
        let [reconnect, status] = claude_cli::reconnect_requests(server);
        for line in [reconnect, status] {
            control.send_line(&line).map_err(|e| {
                format!("Couldn't reach the chat to reconnect the connector ({e}).")
            })?;
        }
        Ok(())
    }

    /// Keeps what Claude Code last reported about a chat's context (T-074): its parts and the
    /// window it runs the model at. An empty list or a missing window keeps the earlier value.
    fn record_context(&self, chat_id: &str, categories: &[ContextCategory], window: Option<u64>) {
        if chat_id.is_empty() {
            return;
        }
        if !categories.is_empty() {
            self.context_categories
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(chat_id.to_string(), categories.to_vec());
        }
        if let Some(w) = window {
            self.context_windows
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(chat_id.to_string(), w);
        }
    }

    /// The window Claude Code reported for a chat, if it has said.
    fn reported_window(&self, chat_id: &str) -> Option<u64> {
        self.context_windows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(chat_id)
            .copied()
    }

    /// The parts of the window Claude Code last reported for a chat.
    fn reported_categories(&self, chat_id: &str) -> Option<Vec<ContextCategory>> {
        self.context_categories
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(chat_id)
            .cloned()
    }

    /// A new chat learned its id from the CLI's `Started` event.
    fn set_background_chat(&self, run_id: &str, chat_id: &str) {
        if let Some(b) = self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(run_id)
        {
            b.chat_id = chat_id.to_string();
        }
    }

    /// Records which tasks a run last listed.
    fn set_background_tasks(&self, run_id: &str, ids: Vec<String>) {
        if let Some(b) = self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(run_id)
        {
            b.tasks = ids;
        }
    }

    /// Forgets a run once its event stream has closed (its process is gone).
    fn untrack_background(&self, run_id: &str) {
        self.background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(run_id);
    }

    /// Ends the processes of this chat's earlier replies that are only waiting on background
    /// tasks, so the next reply doesn't run beside them on the same session (T-055 v1: a new
    /// message ends the old tasks, as it always did; also called before a chat is archived or
    /// deleted, so no CLI outlives it). Waits briefly for them to go.
    pub(crate) fn stop_background_of(&self, tool: Tool, chat_id: &str) {
        if chat_id.is_empty() {
            return;
        }
        let controls: Vec<Arc<Control>> = self
            .background
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|b| b.tool == tool && b.chat_id == chat_id)
            .map(|b| Arc::clone(&b.control))
            .collect();
        if controls.is_empty() {
            return;
        }
        for c in &controls {
            c.kill();
        }
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while std::time::Instant::now() < end {
            let left = self
                .background
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .values()
                .any(|b| b.tool == tool && b.chat_id == chat_id);
            if !left {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }

    /// Stops one background task of a run, by id. Only a task the run last listed can be
    /// stopped, so a stale button can't send a made-up id to the CLI.
    fn stop_background_task(&self, run_id: &str, task_id: &str) -> Result<(), String> {
        let control = {
            let map = self.background.lock().unwrap_or_else(|e| e.into_inner());
            let run = map
                .get(run_id)
                .ok_or("That chat has no background tasks running.")?;
            if !run.tasks.iter().any(|t| t == task_id) {
                return Err("That task isn't running any more.".into());
            }
            Arc::clone(&run.control)
        };
        control
            .send_line(&claude_cli::stop_request(task_id))
            .map_err(|e| format!("Couldn't reach the chat to stop the task ({e})."))
    }
}

/// Payload of the `chat-event` Tauri event.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEvent {
    pub run_id: String,
    /// Per-run sequence number (1, 2, 3...) so views hydrated from `list_active_chat_runs`
    /// deduplicate cleanly; `None` for out-of-band events (`Subagent`, `Steered`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    pub event: ProviderEvent,
}

/// Ids are the tools' own UUIDs; anything else is refused so an id can never be read
/// as a command-line flag.
pub fn valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len())
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Model ids from a source's own list (Ollama `qwen3:8b`, FreeLLMAPI `org/model`); anything
/// else is refused so a model can never be read as a flag (T-034).
pub fn valid_model(model: &str) -> bool {
    (1..=200).contains(&model.len())
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:/@+".contains(c))
}

/// Builds the CLI run and its parser for one chat. Pure apart from the file checks, so
/// the folder and program rules are testable. A Claude Code chat with a `backend` (started
/// on a Local · API model, T-034) gets that model and source again on every reply, as does a
/// Codex chat on the API router (T-193).
pub fn plan_run(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    chat: &ChatSummary,
    prompt: &str,
    mode: PermissionMode,
    backend: Option<&ChatBackend>,
    store: &dyn CredentialStore,
) -> Result<(CliCommand, LineParser), String> {
    let folder = chat
        .folder
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    match chat.tool {
        Tool::ClaudeCode => {
            let cwd = folder.ok_or(
                "This chat's folder is gone, and Claude Code can only continue a chat from its own folder.",
            )?;
            let exe = claude_exe.ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            let session_file =
                crate::providers::tasks::find_claude_session(&roots.home, &cwd, &chat.id);
            let mut cmd = claude_cli::command(exe, &chat.id, cwd, prompt, mode);
            // Turn on Claude Code's task tools, which headless runs leave out (T-048).
            claude_cli::add_chat_tools(&mut cmd);
            if let Some(b) = backend {
                let source = Backend::from_source(&b.source)
                    .filter(|_| valid_model(&b.model))
                    .ok_or("This chat's model settings can't be read. Start a new chat.")?;
                cmd.args.extend(["--model".into(), b.model.clone().into()]);
                claude_backend::apply(&mut cmd, source, store, Some(&b.model))?;
            } else {
                claude_cli::apply_fast_mode(&mut cmd);
            }
            // Continue the session's task list so the run's TaskUpdate ids line up (T-048).
            let board = session_file
                .map(|p| crate::providers::tasks::TaskBoard::from_session(&p))
                .unwrap_or_default();
            let mut parser = claude_cli::Parser::with_tasks(board);
            Ok((cmd, Box::new(move |l: &str| parser.line(l))))
        }
        Tool::Antigravity => {
            let exe = roots.agy_exe();
            if !exe.is_file() {
                return Err(
                    "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                );
            }
            if !super::can_continue(roots, Tool::Antigravity, &chat.id) {
                return Err(APP_CHAT.into());
            }
            let cwd = folder.unwrap_or_else(|| roots.home.clone());
            // `session/resume` takes the default model, so the reply sets the one the
            // conversation last ran on (T-110).
            let model = super::agy_conversation_file(roots, &chat.id)
                .and_then(|p| antigravity_acp::last_model(&p));
            let mut parser = antigravity_acp::Parser::new(
                antigravity_acp::Open::Resume {
                    session_id: chat.id.clone(),
                },
                &cwd,
                model,
                mode,
                prompt,
            )
            .with_conversations(roots.agy_cli_conversations());
            // The browser tools reach `agy` through the folder's workspace config for this reply (T-067).
            let browser_guard = crate::browser::agy::guard(&cwd);
            Ok((
                antigravity_acp::command(exe, cwd, mode),
                Box::new(move |l: &str| {
                    let _ = &browser_guard;
                    parser.line(l)
                }),
            ))
        }
        Tool::Codex => {
            let cwd = match (&chat.folder, folder) {
                // Edits in the home folder would cover all of it: only a read-only reply is safe.
                (None, _) if !matches!(mode, PermissionMode::Ask | PermissionMode::Plan) => {
                    return Err(
                        "This Codex chat has no folder, so it can only be continued in Ask or Plan mode."
                            .into(),
                    );
                }
                (None, _) => roots.home.clone(),
                (Some(_), Some(f)) => f,
                (Some(_), None) => {
                    return Err(
                        "This chat's folder is gone, and Codex can only continue a chat from its own folder."
                            .into(),
                    );
                }
            };
            // The id is checked before the sessions folder is walked for its file.
            let session = super::can_continue(roots, Tool::Codex, &chat.id)
                .then(|| super::codex::find_file(&super::codex_sessions(roots), &chat.id))
                .flatten();
            let Some(session) = session else {
                return Err(
                    "This Codex chat's saved history can't be found, so it can't be continued."
                        .into(),
                );
            };
            // No model or effort on a reply: Codex keeps the ones the chat was saved with; the
            // last turn's model labels the reply until the thread reports its own. The
            // session's running total is taken off what the turn ends with.
            let (model, baseline) = super::codex::resume_state(&session);
            let model = Some(model.as_str()).filter(|m| !m.is_empty());
            // A chat started on the API router stays there, on its saved model (T-193).
            let router = match backend {
                Some(b) => Some(
                    Some(b.model.as_str())
                        .filter(|m| b.source == crate::routing::SOURCE && valid_model(m))
                        .ok_or("This chat's model settings can't be read. Start a new chat.")?,
                ),
                None => None,
            };
            codex_run(
                roots,
                store,
                cwd,
                prompt,
                model,
                None,
                mode,
                Some((&chat.id, baseline)),
                router,
            )
        }
        other => Err(format!(
            "Continuing {} chats from the hub isn't supported.",
            other.label()
        )),
    }
}

/// `claude.exe` on PATH, else the native installer's `~\.local\bin`. A `claude.cmd`
/// (npm install) is the last resort; std runs it through cmd.exe.
pub fn find_claude(home: &Path) -> Option<PathBuf> {
    if let Some(custom) = crate::tools::override_for(crate::tools::ToolId::Claude) {
        return Some(custom);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let local = home.join(".local").join("bin");
    ["claude.exe", "claude.cmd"].iter().find_map(|name| {
        dirs.iter()
            .chain(std::iter::once(&local))
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    })
}

/// Async so the PATH scan, spawn and thread snapshot stay off the UI thread.
#[tauri::command]
pub fn send_chat_message(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
    prompt: String,
    mode: PermissionMode,
) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
    }
    if !valid_id(&id) {
        return Err("This chat's id isn't one the hub can continue.".into());
    }
    let chat = chats
        .summary(tool, &id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;
    {
        let existing_thread = chats.threads.find_by_chat(tool, &id);
        let map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if is_thread_busy(&map, tool, &id, existing_thread.as_ref()) {
            return Err("This chat is still replying. Stop it or wait for it to finish.".into());
        }
    }
    // A Hub chat is the hub's own: no CLI, and the permission mode doesn't apply (T-035).
    if tool == Tool::Hub {
        return reply_hub(&app, &chats, &runs, &id, prompt, None);
    }

    let claude = (tool == Tool::ClaudeCode)
        .then(|| find_claude(&chats.roots.home))
        .flatten();
    let backend = matches!(tool, Tool::ClaudeCode | Tool::Codex)
        .then(|| chats.backends.get(&id))
        .flatten();
    let (mut cmd, parser) = plan_run(
        &chats.roots,
        claude,
        &chat,
        &prompt,
        mode,
        backend.as_ref(),
        &WindowsCredentialStore,
    )?;
    if backend.as_ref().is_some_and(|b| b.source == "anthropic") {
        add_budget(&app, &mut cmd, tool, &id);
    }
    let start = cli_start(
        &app,
        tool,
        cmd,
        parser,
        mode,
        Some(id.clone()),
        backend,
        None,
    );
    launch(
        &app,
        &runs,
        tool,
        id,
        Launch::Reply,
        RunMeta {
            prompt,
            mode,
            from: None,
        },
        start,
    )
}

/// What `launch` starts: a reply in a known chat, a new chat, or a switched segment (T-046).
enum Launch {
    Reply,
    New(Option<ChatBackend>),
    HubNew(HubRun),
    HubReply(HubRun),
    SwitchNew {
        backend: Option<ChatBackend>,
        switch: PendingSwitch,
    },
    SwitchResume {
        backend_update: BackendUpdate,
        switch: PendingSwitch,
    },
}

struct PendingSwitch {
    thread_id: String,
    left_at_count: usize,
    next_segment: super::threads::Segment,
}

enum BackendUpdate {
    Keep,
    Set(ChatBackend),
    Remove,
}

impl BackendUpdate {
    /// The Local · API model the switched run uses, when it is one.
    fn backend(&self) -> Option<ChatBackend> {
        match self {
            BackendUpdate::Set(b) => Some(b.clone()),
            BackendUpdate::Keep | BackendUpdate::Remove => None,
        }
    }
}

/// The Hub chat a run belongs to: its saved id and the source and model it runs on.
#[derive(Clone)]
struct HubRun {
    id: String,
    source: String,
    model: String,
}

/// The start step of a CLI run, for `launch`: spawns the process tree. A Claude Code run in
/// Ask or Plan mode first opens its approvals (T-065), so each permission request reaches the
/// owner; `chat_id` is `None` for a new chat, whose id arrives with the run's first line, and
/// `new_team` is the team picked for that new chat.
#[allow(clippy::too_many_arguments)]
fn cli_start(
    app: &AppHandle,
    tool: Tool,
    cmd: CliCommand,
    parser: LineParser,
    mode: PermissionMode,
    chat_id: Option<String>,
    local: Option<ChatBackend>,
    new_team: Option<String>,
) -> impl FnOnce(&str) -> Result<RunningTask, String> {
    let budget_ids = chat_id
        .as_deref()
        .map(|id| subagent_budget_ids(app, tool, id))
        .unwrap_or_default();
    let team = match chat_id.as_deref() {
        Some(id) => chat_team(app, tool, id),
        None => new_team,
    };
    cli_start_with_budget(
        app, tool, cmd, parser, mode, chat_id, local, budget_ids, team,
    )
}

/// The team the owner picked for the conversation `chat_id` belongs to (T-144).
fn chat_team(app: &AppHandle, tool: Tool, chat_id: &str) -> Option<String> {
    app.state::<crate::subagents::Subagents>()
        .team_of_chat(&cost_cap_ids(app, tool, chat_id))
}

/// A conversation's session ids: all of them, and those since its last context reset, which
/// share the team's token budget. Called by `subagents::get_chat_team`.
pub(crate) fn conversation_ids(
    app: &AppHandle,
    tool: Tool,
    chat_id: &str,
) -> (Vec<String>, Vec<String>) {
    (
        cost_cap_ids(app, tool, chat_id),
        subagent_budget_ids(app, tool, chat_id),
    )
}

/// Like `cli_start`, with an explicit list of session ids whose subagent token budgets belong
/// to this chat (used by `switch_chat_model` for `SwitchNew`: empty on a context reset, or the
/// thread's active post-reset segments on a model switch). `local` is the Local · API model the
/// run uses, whose context window has to hold the owner's rules (T-133).
#[allow(clippy::too_many_arguments)]
fn cli_start_with_budget(
    app: &AppHandle,
    tool: Tool,
    mut cmd: CliCommand,
    parser: LineParser,
    mode: PermissionMode,
    chat_id: Option<String>,
    local: Option<ChatBackend>,
    budget_ids: Vec<String>,
    team: Option<String>,
) -> impl FnOnce(&str) -> Result<RunningTask, String> {
    let all_approvals = matches!(tool, Tool::ClaudeCode | Tool::Antigravity)
        .then(|| app.state::<Approvals>().inner().clone());
    // A chat sent in Plan or Full access has left the modes that ask: its saved "Allow for this
    // chat" rules go, so choosing Ask again later starts from nothing (T-065). Accept edits also
    // asks (T-089), so it keeps them.
    if !matches!(mode, PermissionMode::Ask | PermissionMode::AcceptEdits)
        && let (Some(a), Some(id)) = (&all_approvals, &chat_id)
    {
        a.broker().forget_chat_rules(id);
    }
    // Every Claude Code chat gets the approval server: in Accept edits it carries what the CLI
    // would ask about, in Full access only the agent's questions (cards).
    let approvals = all_approvals;
    let new_chat_app = chat_id.is_none().then(|| app.clone());
    let subagents = app.state::<crate::subagents::Subagents>().inner().clone();
    move |run_id: &str| {
        let failed = |e: std::io::Error| format!("Couldn't start {}: {e}.", tool.label());
        // What the folder holds before a new chat's agent touches it, for Overview's Result.
        if let Some(app) = &new_chat_app {
            app.state::<super::workspace_info::WorkspaceBaselines>()
                .begin(run_id, &cmd.cwd);
        }
        // The browser tools' config sends this back with every call, so the hub knows which
        // chat's browser the agent means (T-125).
        cmd.env
            .push((crate::browser::mcp::RUN_ENV.into(), run_id.to_string()));
        // The owner's and the project's rules the CLI doesn't load itself (T-133). Before the
        // subagents tools are armed, so a run refused here leaves nothing open.
        let parser = crate::rules::deliver::arm_chat(
            tool,
            &mut cmd,
            parser,
            chat_id.as_deref(),
            local
                .as_ref()
                .map(|b| (b.source.as_str(), b.model.as_str())),
        )?;
        // The chat's team (T-130, T-144): the hub agents tools with this run's token, when chats
        // use a team. Ended in `launch_with_reservation` with the run.
        let parser = subagents.arm_parent(
            tool,
            run_id,
            mode,
            chat_id.clone(),
            budget_ids,
            team,
            &mut cmd,
            parser,
        );
        // A Claude Code chat runs with its input open, so a background task can be listed and
        // stopped on its own while the process outlives the reply (T-055). Everything else is
        // a one-shot run.
        let interactive = tool == Tool::ClaudeCode;
        if interactive {
            claude_cli::make_interactive(&mut cmd);
        }
        match approvals {
            // Antigravity asks over its own output (T-140); in Full access it never does.
            Some(a) if tool == Tool::Antigravity && mode != PermissionMode::FullAccess => {
                let source = ApprovalSource::Chat {
                    chat_id,
                    model: None,
                };
                let session = a.open_acp(source, &cmd.cwd.clone(), None)?;
                session
                    .start_acp(cmd, parser, Limits::default())
                    .map_err(failed)
            }
            Some(a) if tool == Tool::ClaudeCode => {
                let cwd = cmd.cwd.clone();
                let session = a.open(
                    ApprovalSource::Chat {
                        chat_id,
                        model: None,
                    },
                    &cwd,
                    None,
                )?;
                if claude_cli::asks_owner(mode) {
                    session.arm(&mut cmd, mode);
                } else if mode == PermissionMode::AcceptEdits {
                    // Edits go through; anything else the CLI would ask about asks the owner (T-089).
                    session.arm_asking(&mut cmd);
                } else {
                    session.arm_questions_only(&mut cmd);
                }
                if interactive {
                    session.start_interactive(cmd, parser, Limits::default())
                } else {
                    session.start(cmd, parser, Limits::default())
                }
                .map_err(failed)
            }
            _ if interactive => {
                process::start_interactive(cmd, parser, Limits::default()).map_err(failed)
            }
            // An Antigravity chat runs `agy acp`, a Codex chat `codex app-server` (T-110):
            // JSON-RPC both ways while it replies, so a message can be steered into it.
            _ if matches!(tool, Tool::Antigravity | Tool::Codex) => {
                process::start_interactive_plain(cmd, parser, Limits::default()).map_err(failed)
            }
            _ => process::start(cmd, parser, Limits::default()).map_err(failed),
        }
    }
}

/// Real API spend in a chat stops at Settings > Job limits' cost limit, counted per chat
/// (T-034, T-073): Claude Code gets what is left of it for the conversation `chat_id` belongs
/// to (empty for a new one) as its own budget, and the hub's meter stops the reply at the cap
/// as well. Claude Code counts only the run's own spend against it, not a resumed session's.
fn add_budget(app: &AppHandle, cmd: &mut CliCommand, tool: Tool, chat_id: &str) {
    let limit = app
        .state::<crate::store::StoreState>()
        .get_settings()
        .cost_limit_usd;
    let spent = if chat_id.is_empty() {
        0.0
    } else {
        app.state::<crate::usage::UsageState>()
            .chat_api_cost(&cost_cap_ids(app, tool, chat_id))
            .unwrap_or(f64::NAN)
    };
    if let Some(budget) = crate::orchestrator::launchers::remaining_budget(limit, spent) {
        cmd.args.push("--max-budget-usd".into());
        cmd.args.push(budget.into());
    }
}

struct PendingRunGuard<'a> {
    runs: &'a ChatRuns,
    run_id: Option<String>,
}

impl Drop for PendingRunGuard<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.run_id.take() {
            self.runs
                .runs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        }
    }
}

fn is_thread_busy(
    map: &HashMap<String, Run>,
    tool: Tool,
    id: &str,
    existing_thread: Option<&super::threads::Thread>,
) -> bool {
    map.values().any(|r| {
        (r.tool == tool && r.chat_id == id)
            || existing_thread.is_some_and(|t| {
                t.segments
                    .iter()
                    .any(|s| s.tool == r.tool && s.chat_id == r.chat_id)
            })
    })
}

/// Starts a run through `start`, records it as busy for its chat, and forwards its events as
/// `chat-event`s. `start` runs after the chat is marked busy, so a refused second run has no
/// side effects. For a new chat the index is rescanned before the final event goes out, so
/// the chat view's history reload and the sidebar both find the chat. A Hub run (T-035) also
/// announces its chat with a `Started` event, keeps the reply text, saves it on the run's
/// last event and records its usage.
fn launch(
    app: &AppHandle,
    runs: &ChatRuns,
    tool: Tool,
    chat_id: String,
    kind: Launch,
    meta: RunMeta,
    start: impl FnOnce(&str) -> Result<RunningTask, String>,
) -> Result<String, String> {
    launch_with_reservation(app, runs, None, tool, chat_id, kind, meta, start)
}

#[allow(clippy::too_many_arguments)]
fn launch_with_reservation(
    app: &AppHandle,
    runs: &ChatRuns,
    reserve: Option<&mut PendingRunGuard<'_>>,
    tool: Tool,
    chat_id: String,
    kind: Launch,
    meta: RunMeta,
    start: impl FnOnce(&str) -> Result<RunningTask, String>,
) -> Result<String, String> {
    let (new_chat, backend, hub, pending_switch, resume_switch) = match kind {
        Launch::Reply => (false, None, None, None, None),
        Launch::New(b) => (true, b, None, None, None),
        Launch::HubNew(h) => (true, None, Some(h), None, None),
        Launch::HubReply(h) => (false, None, Some(h), None, None),
        Launch::SwitchNew { backend, switch } => (true, backend, None, Some(switch), None),
        Launch::SwitchResume {
            backend_update,
            switch,
        } => (false, None, None, None, Some((backend_update, switch))),
    };
    let running_on = run_backend(
        app,
        new_chat,
        hub.as_ref(),
        backend.as_ref(),
        resume_switch.as_ref().map(|(update, _)| update),
        &chat_id,
    );
    // Who pays for this reply, for its usage meter and the chat's cost limit (T-073).
    let source = running_on.as_ref().map(|b| b.source.clone());
    // A reply on Strata keeps the model the hub started from its idle stop (T-038).
    let on_strata = source.as_deref() == Some("strata");
    let ollama_model = running_on.filter(|b| b.source == "ollama").map(|b| b.model);
    let model = hub
        .as_ref()
        .map(|h| h.model.clone())
        .or_else(|| backend.as_ref().map(|b| b.model.clone()))
        .unwrap_or_default();
    let mut meter = chat_meter(tool, source.as_deref(), model);
    if !new_chat && tool == Tool::ClaudeCode && !chat_id.is_empty() {
        let baseline = app
            .state::<crate::usage::UsageState>()
            .session_baseline(&chat_id);
        meter = meter.resuming(chat_id.clone(), baseline);
    }
    let cost_limit = app
        .state::<crate::store::StoreState>()
        .get_settings()
        .cost_limit_usd
        .filter(|l| l.is_finite() && *l > 0.0);
    // A chat at its cost limit doesn't start another reply that would be API-billed; one on
    // the plan or a local model costs nothing and may go on.
    if let Some(max) = cost_limit
        && !new_chat
        && meter.billing() == crate::usage::BillingKind::ApiBilled
        && let crate::usage::LimitStatus::Exceeded { reason, .. } = crate::usage::chat_limit_status(
            &app.state::<crate::usage::UsageState>(),
            max,
            &cost_cap_ids(app, tool, &chat_id),
            0.0,
        )
    {
        return Err(format!(
            "{reason}. This chat is at its API cost limit; raise it in Settings > Job limits to continue."
        ));
    }
    let run_id = {
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = reserve.and_then(|g| g.run_id.take()) {
            map.remove(&id);
        }
        if !new_chat && map.values().any(|r| r.tool == tool && r.chat_id == chat_id) {
            return Err("This chat is still replying. Stop it or wait for it to finish.".into());
        }
        let run_id = format!("run-{}", runs.next.fetch_add(1, Ordering::SeqCst) + 1);
        map.insert(
            run_id.clone(),
            Run {
                tool,
                chat_id: chat_id.clone(),
                ollama_model,
                cancel: None,
                cancel_requested: false,
            },
        );
        run_id
    };
    // Takes the chat's busy mark back however the start below fails, a crash included.
    let mut entry = PendingRunGuard {
        runs,
        run_id: Some(run_id.clone()),
    };
    // The previous reply's process may still be waiting on background tasks (T-055). A new
    // reply ends it first, so two processes never share one session.
    if !new_chat {
        runs.stop_background_of(tool, &chat_id);
    }

    // Held from before `start()` through the forwarded run thread so an idle stop or
    // auto-unload can never terminate Strata mid-launch or mid-reply (T-038, T-046).
    let strata_use = if on_strata {
        Some(crate::providers::strata_runtime::StrataUse::try_new(
            app.clone(),
        )?)
    } else {
        None
    };
    let task = match start(&run_id) {
        Ok(task) => task,
        Err(e) => {
            app.state::<crate::subagents::Subagents>()
                .parent_ended(&run_id);
            return Err(e);
        }
    };
    if let Some((backend_update, switch)) = resume_switch {
        let chats = app.state::<ChatsState>();
        match backend_update {
            BackendUpdate::Keep => {}
            BackendUpdate::Set(b) => {
                if let Err(e) = chats.backends.set(&chat_id, b) {
                    eprintln!("central-hub: couldn't update a chat's backend ({e})");
                }
            }
            BackendUpdate::Remove => {
                if let Err(e) = chats.backends.remove(&chat_id) {
                    eprintln!("central-hub: couldn't clear a chat's backend ({e})");
                }
            }
        }
        if let Err(e) = chats.threads.commit_switch(
            &switch.thread_id,
            switch.left_at_count,
            switch.next_segment,
        ) {
            eprintln!("central-hub: couldn't record model switch ({e})");
        }
        chats.list();
        let _ = app.emit("chats-changed", ());
    }
    // Its processes' RAM shows beside the reply while it runs (T-063).
    if let Some(job) = task.job() {
        let provider = match tool {
            Tool::ClaudeCode | Tool::ClaudeAi => "claude",
            Tool::Antigravity => "antigravity",
            Tool::Codex => "codex",
            Tool::Hub => hub.as_ref().map_or("hub", |h| h.source.as_str()),
        };
        crate::ram::track(
            crate::ram::Owner::Chat {
                chat_id: chat_id.clone(),
                run_id: run_id.clone(),
            },
            tool.label(),
            provider,
            &job,
        );
    }
    if let Some(control) = task.control() {
        runs.track_background(&run_id, tool, &chat_id, control);
    }
    let answers = task.answers();
    let (events, cancel) = task.into_parts();
    {
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = map.get_mut(&run_id) {
            if r.cancel_requested {
                cancel();
            } else {
                r.cancel = Some(cancel);
            }
        }
    }

    // Announce the launched run before spawning the forwarder so `seq: 1` (`RunStarted`)
    // always precedes every streaming event on both desktop and phone views (T-187).
    let started_ev = runs.start_live(&run_id, tool, &chat_id, meta);
    let _ = app.emit("chat-event", started_ev);
    if hub.is_some() && new_chat {
        app.state::<ChatsState>().list();
        let _ = app.emit("chats-changed", ());
    }

    // A new chat's model names it in its first reply (T-186). A model switch also starts a new
    // session, but that chat already has its name.
    let naming = (new_chat && pending_switch.is_none()).then(String::new);
    let forwarder = RunForwarder {
        app: app.clone(),
        run_id: run_id.clone(),
        tool,
        new_chat,
        initial_chat_id: chat_id,
        // A Hub chat is rescanned after every run, new or reply, as its file just changed.
        created_id: hub.as_ref().map(|h| h.id.clone()),
        unlisted: new_chat && hub.is_none(),
        hub,
        backend,
        pending_switch,
        naming,
        meter,
        cost_limit,
        limit_warned: false,
        limit_tripped: false,
        held: None,
        open: true,
        answers,
        answered: None,
        reply: String::new(),
        thinking: String::new(),
        thought_from: None,
        thought_for: Duration::ZERO,
        _strata_use: strata_use,
    };
    entry.run_id = None; // the forwarder frees it from here
    let (crash_app, crash_id) = (app.clone(), run_id.clone());
    std::thread::spawn(move || {
        // `events` goes with the closure, which ends the run's process tree.
        if crate::guard::caught("a chat's reply", move || forwarder.run(&events)).is_none() {
            end_crashed_run(&crash_app, &crash_id);
        }
    });
    Ok(run_id)
}

/// What the chat says when Central itself failed during a reply (T-183).
const REPLY_CRASHED: &str = "Central had a problem while reading this reply and stopped it";

/// Ends a run whose forwarding thread crashed: frees its chat and tells the UI, which would else
/// show it as working until a restart (T-183). Called by `launch_with_reservation`.
fn end_crashed_run(app: &AppHandle, run_id: &str) {
    let runs = app.state::<ChatRuns>();
    free_run(app, run_id);
    if let Some(b) = runs
        .background
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(run_id)
    {
        b.control.kill();
    }
    runs.untrack_background(run_id);
    app.state::<crate::subagents::Subagents>()
        .parent_ended(run_id);
    let event = ProviderEvent::Failed {
        error: REPLY_CRASHED.into(),
    };
    let seq = runs.record_event(run_id, &event);
    runs.remove_live(run_id);
    let _ = app.emit(
        "chat-event",
        ChatEvent {
            run_id: run_id.to_string(),
            seq,
            event,
        },
    );
    let _ = app.emit("chats-changed", ());
}

/// Marks a run's chat free for its next message.
fn free_run(app: &AppHandle, run_id: &str) {
    app.state::<super::workspace_info::WorkspaceBaselines>()
        .forget(run_id);
    app.state::<ChatRuns>()
        .runs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(run_id);
}

/// The Local · API source and model a run uses, or `None` for the tool's own plan: the Hub chat's,
/// the new chat's, the one a switch sets, else the one saved for the chat. Called by
/// `launch_with_reservation`.
fn run_backend(
    app: &AppHandle,
    new_chat: bool,
    hub: Option<&HubRun>,
    backend: Option<&ChatBackend>,
    switch: Option<&BackendUpdate>,
    chat_id: &str,
) -> Option<ChatBackend> {
    if let Some(h) = hub {
        return Some(ChatBackend {
            source: h.source.clone(),
            model: h.model.clone(),
        });
    }
    if backend.is_some() {
        return backend.cloned();
    }
    match switch {
        Some(BackendUpdate::Set(b)) => Some(b.clone()),
        Some(BackendUpdate::Remove) => None,
        _ if new_chat => None,
        _ => app.state::<ChatsState>().backends.get(chat_id),
    }
}

/// Forwards one run's events to the UI on its own thread and does the bookkeeping they call for:
/// the new chat's id, usage and cost limits, a Hub chat's saved reply. Made by
/// `launch_with_reservation`.
struct RunForwarder {
    app: AppHandle,
    run_id: String,
    tool: Tool,
    new_chat: bool,
    /// The chat's id when the run began; empty for a new CLI chat.
    initial_chat_id: String,
    /// The id of a chat this run created, or of a Hub chat.
    created_id: Option<String>,
    /// A new CLI chat whose list entry hasn't been announced yet.
    unlisted: bool,
    hub: Option<HubRun>,
    backend: Option<ChatBackend>,
    pending_switch: Option<PendingSwitch>,
    /// The start of a new chat's first reply, until its title line is found or given up on.
    naming: Option<String>,
    meter: crate::usage::RunMeter,
    cost_limit: Option<f64>,
    /// Whether this reply already warned about, or was stopped at, the cost limit.
    limit_warned: bool,
    limit_tripped: bool,
    /// A new chat's final event, waiting for the chat to be listed, and since when.
    held: Option<(ProviderEvent, Instant)>,
    /// A turn runs whose end hasn't come yet.
    open: bool,
    /// The relay's notes on who answers, on Central API (T-195), and who wrote the reply that
    /// just ended.
    answers: Option<crate::routing::answers::Log>,
    answered: Option<crate::routing::answers::AnsweredBy>,
    reply: String,
    /// A Hub run's thinking, saved beside its reply (T-062), and when it began and ended.
    thinking: String,
    thought_from: Option<Instant>,
    thought_for: Duration,
    _strata_use: Option<crate::providers::strata_runtime::StrataUse>,
}

impl RunForwarder {
    /// How long a new chat's final event waits for the chat to be listed. It doesn't wait for the
    /// stream to close: with input open and background tasks the CLI can stay alive long after
    /// its reply (T-073).
    const HOLD_LIMIT: Duration = Duration::from_secs(5);

    fn run(mut self, events: &std::sync::mpsc::Receiver<ProviderEvent>) {
        // A Hub run says which chat it is before anything else; the provider's own `Started`
        // (no chat id) is dropped.
        if let Some(h) = &self.hub {
            let started = ProviderEvent::Started {
                model: h.model.clone(),
                session_id: h.id.clone(),
            };
            self.handle(started);
        }
        while let Some(event) = self.next(events) {
            if self.hub.is_none() || !matches!(event, ProviderEvent::Started { .. }) {
                self.handle(event);
            }
        }
        // Every turn ends with a final event, unless the thread that reads the tool crashed.
        if self.open {
            self.handle(ProviderEvent::Failed {
                error: REPLY_CRASHED.into(),
            });
        }
        self.finish();
    }

    /// The next event, or `None` once the stream closed. While a final event is held, looks
    /// twice a second whether its chat is listed now.
    fn next(&mut self, events: &std::sync::mpsc::Receiver<ProviderEvent>) -> Option<ProviderEvent> {
        use std::sync::mpsc::RecvTimeoutError;
        while let Some(since) = self.held.as_ref().map(|(_, since)| *since) {
            match events.recv_timeout(Duration::from_millis(500)) {
                Ok(e) => return Some(e),
                Err(RecvTimeoutError::Disconnected) => return None,
                Err(RecvTimeoutError::Timeout) => {
                    let chats = self.app.state::<ChatsState>();
                    chats.list();
                    let listed = self
                        .created_id
                        .as_deref()
                        .is_none_or(|id| chats.summary(self.tool, id).is_some());
                    if listed || since.elapsed() >= Self::HOLD_LIMIT {
                        self.release_held();
                    }
                }
            }
        }
        events.recv().ok()
    }

    /// The chat the run belongs to now.
    fn active(&self) -> &str {
        self.created_id.as_deref().unwrap_or(&self.initial_chat_id)
    }

    fn emit(&self, event: ProviderEvent) {
        let seq = self
            .app
            .state::<ChatRuns>()
            .record_event(&self.run_id, &event);
        let _ = self.app.emit(
            "chat-event",
            ChatEvent {
                run_id: self.run_id.clone(),
                seq,
                event,
            },
        );
    }

    /// Emits a held final event, the list change and the handoff check (once per run).
    fn release_held(&mut self) {
        let Some((event, _)) = self.held.take() else {
            return;
        };
        let is_done = matches!(event, ProviderEvent::Done { .. });
        self.app.state::<ChatsState>().list();
        self.emit(event);
        let _ = self.app.emit("chats-changed", ());
        self.check_handoff(is_done);
    }

    fn check_handoff(&self, is_done: bool) {
        if is_done && !self.active().is_empty() {
            maybe_enqueue_handoff(&self.app, self.tool, self.active());
        }
    }

    fn handle(&mut self, event: ProviderEvent) {
        let terminal = event.is_terminal();
        let is_done = matches!(event, ProviderEvent::Done { .. });
        let output = matches!(
            event,
            ProviderEvent::TextDelta { .. }
                | ProviderEvent::ThinkingDelta { .. }
                | ProviderEvent::ThinkingStarted
                | ProviderEvent::ToolUse { .. }
        );
        // After the reply, output starts the CLI's own next turn (T-100).
        self.open = !terminal && (output || self.open);
        // A second final event never overwrites or doubles a held one: that one goes out first.
        if terminal {
            self.release_held();
        }
        self.note(&event);
        self.name_chat(&event);
        self.count(&event);
        if terminal {
            self.note_answer(is_done);
            // The reply (or what the owner saw of it) is saved before the chat is listed.
            self.save_hub_reply(&event);
            // Free the chat as soon as its reply ends, so a quick follow-up isn't refused
            // while the CLI spends its grace period exiting (that tree is still closed).
            free_run(&self.app, &self.run_id);
            if let Some(id) = &self.created_id {
                let chats = self.app.state::<ChatsState>();
                chats.list();
                if is_done && chats.summary(self.tool, id).is_none() {
                    self.held = Some((event, Instant::now()));
                    return;
                }
            }
        }
        // A tool writes its chat's file by its first output. Other views learn of the chat then, not
        // only when its reply ends, or a phone would say it doesn't exist (T-187).
        self.emit(event);
        if terminal || (self.unlisted && output) {
            self.unlisted = false;
            let _ = self.app.emit("chats-changed", ());
        }
        self.check_handoff(is_done);
    }

    /// The reply ended: says which model wrote it, and keeps that for a chat whose own file can't
    /// (`save_hub_reply` does it for the others). A reply that failed or was stopped has none.
    fn note_answer(&mut self, is_done: bool) {
        self.answered = self
            .answers
            .as_ref()
            .and_then(|log| log.take())
            .filter(|_| is_done);
        let Some(by) = self.answered.clone() else {
            return;
        };
        self.emit(ProviderEvent::Answered(by.clone()));
        if self.hub.is_none()
            && !self.active().is_empty()
            && let Err(e) = self.app.state::<ChatsState>().answers.add(
                self.tool,
                self.active(),
                by,
                crate::providers::now_ms(),
            )
        {
            eprintln!("central-hub: couldn't keep who answered ({e})");
        }
    }

    /// Passes what an event says about the run on to the state that tracks it.
    fn note(&mut self, event: &ProviderEvent) {
        let runs = self.app.state::<ChatRuns>();
        match event {
            ProviderEvent::Started { session_id, .. }
                if self.new_chat && !session_id.is_empty() =>
            {
                self.adopt(session_id);
            }
            ProviderEvent::BackgroundTasks { tasks } => runs
                .set_background_tasks(&self.run_id, tasks.iter().map(|t| t.id.clone()).collect()),
            ProviderEvent::McpServers { servers } => runs.set_background_mcp(
                &self.run_id,
                servers.iter().map(|s| s.name.clone()).collect(),
            ),
            ProviderEvent::ContextUsage {
                categories,
                window_tokens,
            } => runs.record_context(self.active(), categories, *window_tokens),
            _ => {}
        }
        if self.hub.is_none() {
            return;
        }
        match event {
            ProviderEvent::ThinkingDelta { text } => {
                self.thinking.push_str(text);
                self.thought_from.get_or_insert_with(Instant::now);
            }
            // The thought's time counts from its start, not from its first text (T-116).
            ProviderEvent::ThinkingStarted => {
                self.thought_from.get_or_insert_with(Instant::now);
            }
            _ => {
                if let Some(from) = self.thought_from.take() {
                    self.thought_for += from.elapsed();
                }
            }
        }
        if let ProviderEvent::TextDelta { text } = event {
            self.reply.push_str(text);
        }
    }

    /// A new chat got its id: everything kept under the run moves to the chat.
    fn adopt(&mut self, session_id: &str) {
        self.created_id = Some(session_id.to_string());
        let chats = self.app.state::<ChatsState>();
        // Recorded before the chat is listed, so its first sidebar row has the tag.
        if let Some(b) = &self.backend
            && let Err(e) = chats.backends.set(session_id, b.clone())
        {
            eprintln!("central-hub: couldn't save a chat's model ({e})");
        }
        if let Some(mut sw) = self.pending_switch.take() {
            sw.next_segment.chat_id = session_id.to_string();
            if let Err(e) =
                chats
                    .threads
                    .commit_switch(&sw.thread_id, sw.left_at_count, sw.next_segment)
            {
                eprintln!("central-hub: couldn't record model switch ({e})");
            }
            chats.list();
            let _ = self.app.emit("chats-changed", ());
        }
        let runs = self.app.state::<ChatRuns>();
        if let Some(r) = runs
            .runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&self.run_id)
        {
            r.chat_id = session_id.to_string();
        }
        self.app
            .state::<super::workspace_info::WorkspaceBaselines>()
            .adopt(&self.run_id, self.tool, session_id);
        runs.set_live_chat_id(&self.run_id, session_id);
        runs.set_background_chat(&self.run_id, session_id);
        self.app
            .state::<crate::subagents::Subagents>()
            .bind_parent_chat(&self.run_id, session_id);
    }

    /// Saves the name a new chat's model opened its first reply with. Called by `handle`, after
    /// `note` has given the chat its id.
    fn name_chat(&mut self, event: &ProviderEvent) {
        let Some(head) = &mut self.naming else {
            // A chat that couldn't be named before (no connection, no quota, the app closed).
            if matches!(event, ProviderEvent::Done { .. }) && !self.active().is_empty() {
                super::naming::name_later(&self.app, self.tool, self.active());
            }
            return;
        };
        if let ProviderEvent::TextDelta { text } = event {
            // The title line comes at the start: the rest of a long reply isn't kept.
            if head.len() < 8000 {
                head.push_str(text);
            }
        } else if matches!(event, ProviderEvent::ToolUse { .. }) {
            // Text after a tool is a new piece, so a title there still starts its own line.
            head.push('\n');
        }
        let found = names::name_in_reply(head).or_else(|| match event {
            ProviderEvent::Done { response } => names::name_in_reply(response),
            _ => None,
        });
        let done_looking = event.is_terminal();
        match (found, self.created_id.as_deref()) {
            (Some(name), Some(id)) if !id.is_empty() => {
                let chats = self.app.state::<ChatsState>();
                let key = super::archives::archive_key(self.tool, id);
                if let Err(e) = chats.names.set_auto(&[key], &name) {
                    eprintln!("central-hub: {e}");
                }
                let _ = self.app.emit("chats-changed", ());
                self.naming = None;
            }
            (_, id) if done_looking => {
                // Models skip the title line now and then: ask for a name in a call of its own.
                // Not after a failure, which that call would meet too, nor over the cost limit:
                // the chat's next reply asks then.
                if let Some(id) = id.filter(|id| !id.is_empty()) {
                    let chats = self.app.state::<ChatsState>();
                    let key = super::archives::archive_key(self.tool, id);
                    if let Err(e) = chats.names.set_unnamed(&key) {
                        eprintln!("central-hub: {e}");
                    }
                    if !matches!(event, ProviderEvent::Failed { .. }) && !self.limit_tripped {
                        super::naming::name_later(&self.app, self.tool, id);
                    }
                }
                self.naming = None;
            }
            _ => {}
        }
    }

    /// Records what an event cost and applies the chat's cost limit.
    fn count(&mut self, event: &ProviderEvent) {
        let Some(delta) = self.meter.observe(event) else {
            return;
        };
        let status = crate::usage::record_chat_usage(
            &self.app.state::<crate::usage::UsageState>(),
            self.cost_limit,
            self.active(),
            &cost_cap_ids(&self.app, self.tool, self.active()),
            &delta,
        );
        enforce_chat_limit(
            &self.app,
            &self.run_id,
            status,
            &mut self.limit_warned,
            &mut self.limit_tripped,
        );
    }

    /// Saves a Hub chat's reply when its run ends, with its thinking and last usage.
    fn save_hub_reply(&mut self, end: &ProviderEvent) {
        let Some(h) = &self.hub else { return };
        let text = match end {
            ProviderEvent::Done { response } if !response.trim().is_empty() => response.as_str(),
            _ => self.reply.as_str(),
        };
        let mut message = StoredMessage::new(StoredRole::Assistant, text);
        message.answered = self.answered.take();
        if !self.thinking.trim().is_empty() {
            message.thinking = Some(std::mem::take(&mut self.thinking));
            message.thought_seconds = Some(self.thought_for.as_secs().max(1));
        }
        if let Err(e) = self
            .app
            .state::<ChatsState>()
            .hub
            .append_message(&h.id, message)
        {
            eprintln!("central-hub: couldn't save a Hub chat's reply ({e})");
        }
        let seen = self.meter.seen();
        if matches!(end, ProviderEvent::Done { .. }) && !seen.is_zero() {
            self.app
                .state::<ChatRuns>()
                .last_usage
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert((Tool::Hub, h.id.clone()), (seen, h.source.clone()));
        }
    }

    /// The stream closed: the process tree is gone (process::start ends the job).
    fn finish(mut self) {
        // A cost the tool never reported (stopped, crashed) is recorded as estimated.
        if let Some(delta) = self.meter.finish() {
            crate::usage::record_chat_usage(
                &self.app.state::<crate::usage::UsageState>(),
                None,
                self.active(),
                &[],
                &delta,
            );
        }
        free_run(&self.app, &self.run_id);
        let runs = self.app.state::<ChatRuns>();
        runs.untrack_background(&self.run_id);
        runs.remove_live(&self.run_id);
        // The subagents it started stop too (T-130).
        self.app
            .state::<crate::subagents::Subagents>()
            .parent_ended(&self.run_id);
        self.release_held();
    }
}

fn maybe_enqueue_handoff(app: &AppHandle, tool: Tool, chat_id: &str) {
    let chats = app.state::<ChatsState>();
    let thread = chats.threads.find_by_chat(tool, chat_id);
    let existing = thread.as_ref().and_then(|t| t.handoff.as_ref());
    let covered_chars = existing.map_or(0, |h| h.covers_chars);
    let covered_count = existing.map_or(0, |h| h.covers_count);
    if let Ok(collected) = chats.collect_thread_messages(tool, chat_id)
        && super::handoff::should_refresh_handoff(
            collected.total_chars,
            covered_chars,
            super::handoff::delta_turn_count(&collected.messages, covered_count),
        )
    {
        chats.handoffs.enqueue(
            app.clone(),
            tool,
            chat_id.to_string(),
            thread.map(|t| t.id),
            false,
        );
    }
}

/// The usage meter for one chat reply (T-035, T-073). `source` is the chat's Local · API
/// source when it has one. Claude Code on the owner's sign-in or the saved Anthropic key lets
/// Claude Code's own report settle who pays, so a key in Windows' environment is billed.
pub(crate) fn chat_meter(
    tool: Tool,
    source: Option<&str>,
    model: String,
) -> crate::usage::RunMeter {
    use crate::usage::{BillingKind, RunMeter, pricing};
    match (tool, source) {
        (Tool::Hub, Some(src)) => RunMeter::new(src, model, pricing::billing_for(src), false),
        (Tool::ClaudeCode, Some("anthropic")) => {
            RunMeter::new("claudeCode", model, BillingKind::ApiBilled, true)
        }
        (Tool::ClaudeCode, Some(src)) => {
            RunMeter::new(src, model, pricing::billing_for(src), false)
        }
        (Tool::ClaudeCode, None) => RunMeter::new("claudeCode", model, BillingKind::Plan, true),
        (Tool::Antigravity, _) => RunMeter::new("antigravity", model, BillingKind::Quota, false),
        // On the API router (T-193): the router's quota, not the Codex plan.
        (Tool::Codex, Some(src)) => RunMeter::new(src, model, pricing::billing_for(src), false),
        (Tool::Codex, None) => RunMeter::new("codex", model, BillingKind::Plan, false),
        (Tool::ClaudeAi | Tool::Hub, _) => RunMeter::new("claude", model, BillingKind::Plan, false),
    }
}

/// Session ids in `thread` from the latest context reset (`is_reset == true`) onwards, so the
/// chat's subagent token budget carries across replies and model switches and resets cleanly
/// when the owner clicks "Reset with handoff" (T-130).
fn subagent_budget_ids_for_thread(thread: &super::threads::Thread) -> Vec<String> {
    let start = thread
        .segments
        .iter()
        .rposition(|s| s.is_reset)
        .unwrap_or(0);
    let mut ids: Vec<String> = thread.segments[start..]
        .iter()
        .filter(|s| !s.chat_id.is_empty())
        .map(|s| s.chat_id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// Session ids that share the active subagent token budget with `chat_id` (all segments since
/// the last context reset; just `chat_id` outside a thread).
fn subagent_budget_ids(app: &AppHandle, tool: Tool, chat_id: &str) -> Vec<String> {
    if chat_id.is_empty() {
        return Vec::new();
    }
    let mut ids = app
        .state::<ChatsState>()
        .threads
        .find_by_chat(tool, chat_id)
        .map(|t| subagent_budget_ids_for_thread(&t))
        .unwrap_or_default();
    if !ids.iter().any(|id| id == chat_id) {
        ids.push(chat_id.to_string());
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Every session id of the conversation `chat_id` belongs to (its segments across model
/// switches), so the cost limit counts the whole chat (T-073); just `chat_id` outside a thread.
fn cost_cap_ids(app: &AppHandle, tool: Tool, chat_id: &str) -> Vec<String> {
    if chat_id.is_empty() {
        return Vec::new();
    }
    let mut ids: Vec<String> = app
        .state::<ChatsState>()
        .threads
        .find_by_chat(tool, chat_id)
        .map(|t| t.segments.into_iter().map(|s| s.chat_id).collect())
        .unwrap_or_default();
    if !ids.iter().any(|id| id == chat_id) {
        ids.push(chat_id.to_string());
    }
    ids.sort();
    ids.dedup();
    ids
}

/// Acts on where a reply stands against the chat's cost limit (T-073): one notice at 80%, and
/// at the cap a notice and a stop of the run and everything it started.
fn enforce_chat_limit(
    app: &AppHandle,
    run_id: &str,
    status: crate::usage::LimitStatus,
    warned: &mut bool,
    tripped: &mut bool,
) {
    use crate::usage::LimitStatus;
    let text = match status {
        LimitStatus::NearLimit { reason, .. } if !*warned => {
            *warned = true;
            format!("{reason}. This chat stops at the limit set in Settings > Job limits.")
        }
        LimitStatus::Exceeded { reason, .. } if !*tripped => {
            *tripped = true;
            format!(
                "Stopped: {reason}. Raise the limit in Settings > Job limits to continue this chat."
            )
        }
        _ => return,
    };
    let event = ProviderEvent::Notice { text };
    let seq = app.state::<ChatRuns>().record_event(run_id, &event);
    let _ = app.emit(
        "chat-event",
        ChatEvent {
            run_id: run_id.to_string(),
            seq,
            event,
        },
    );
    if *tripped {
        let runs = app.state::<ChatRuns>();
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(run) = map.get_mut(run_id) {
            match &run.cancel {
                Some(cancel) => cancel(),
                None => run.cancel_requested = true,
            }
        }
    }
}

/// System message for a Plain chat: the shared chat guide (T-121), plus the next-message
/// suggestion instruction (T-101) when `suggest` is on. Called by `plain_provider`.
fn plain_system_prompt(suggest: bool) -> String {
    next_prompt::append_to_system_when(crate::providers::chat_guide::plain(), suggest)
}

/// The provider that answers a Plain chat on `source` (T-035). The sources are the picker's;
/// keys are read by the providers from `store` at send time. Strata's address comes from
/// `strata connect`, falling back to its default. The rule files (`rules`) are left out: they are
/// for an agent that works, and come with the Claude Code or Codex engine. Here they made "hello"
/// 6,000 tokens (T-194). Called by `start_chat` and `reply_hub`.
pub(crate) fn plain_provider(
    source: &str,
    store: Arc<dyn CredentialStore>,
) -> Result<Box<dyn Provider>, String> {
    // A Plain chat's system message: charts, file paths, question cards (T-121), and (when on)
    // the next-message suggestion instruction (T-101).
    let system = plain_system_prompt(next_prompt::enabled());
    build_plain_provider(source, store, None, Some(system))
}

/// A plain provider with no system message, for the hub's own calls (the handoff writer).
pub(crate) fn plain_provider_with_timeout(
    source: &str,
    store: Arc<dyn CredentialStore>,
    idle_timeout: Option<std::time::Duration>,
) -> Result<Box<dyn Provider>, String> {
    build_plain_provider(source, store, idle_timeout, None)
}

fn build_plain_provider(
    source: &str,
    store: Arc<dyn CredentialStore>,
    idle_timeout: Option<std::time::Duration>,
    system: Option<String>,
) -> Result<Box<dyn Provider>, String> {
    use crate::providers::openai::{OpenAiApiMode, OpenAiConfig, OpenAiProvider};
    use crate::providers::{anthropic_api, freellm, ollama, strata};
    Ok(match source {
        "ollama" => {
            let mut p = ollama::OllamaProvider::default();
            // The owner's context window and idle time from the model menu (T-089).
            (p.num_ctx, p.keep_alive) = ollama::run_options();
            if let Some(t) = idle_timeout {
                p.idle_timeout = t;
            }
            p.system = system;
            Box::new(p)
        }
        "freellm" => {
            freellm::check_enabled()?;
            Box::new(freellm::FreeLlmProvider::with_config(
                store,
                freellm::FreeLlmConfig {
                    system,
                    ..freellm::FreeLlmConfig::default()
                },
            ))
        }
        // Central's own API router (T-193): the same streaming code, pointed at the relay with a
        // token of its own.
        crate::routing::SOURCE => Box::new(freellm::FreeLlmProvider::through_relay(
            crate::routing::issue()?,
            freellm::FreeLlmConfig {
                system,
                ..freellm::FreeLlmConfig::default()
            },
        )),
        "strata" => {
            let base = strata::find_strata()
                .and_then(|bin| {
                    strata::read_connect(
                        &bin,
                        strata::StrataHarness::ClaudeCode,
                        std::time::Duration::from_secs(15),
                    )
                    .ok()
                })
                .map(|c| c.base_url)
                .unwrap_or_else(|| strata::DEFAULT_BASE_URL.to_string());
            Box::new(strata::StrataProvider::with_system(
                format!("{}/v1", base.trim_end_matches('/')),
                OpenAiApiMode::ChatCompletions,
                system,
            ))
        }
        "anthropic" => Box::new(anthropic_api::AnthropicApiProvider::with_config(
            store,
            anthropic_api::AnthropicConfig {
                system,
                ..anthropic_api::AnthropicConfig::default()
            },
        )),
        "openai" => Box::new(OpenAiProvider::with_config(
            store,
            OpenAiConfig {
                api_mode: OpenAiApiMode::ChatCompletions,
                system,
                ..OpenAiConfig::default()
            },
        )),
        _ => return Err("Pick a model from the list.".into()),
    })
}

/// The newest turns of a saved chat whose texts add up to at most `budget` characters, oldest
/// dropped first (T-035). The newest turn is always kept (its end, if it alone is over the
/// budget), so one long answer never wipes the whole context. Turns of the same role in a
/// row (a reply that failed) are joined, and a leading assistant turn is dropped, as some
/// APIs need turns to alternate starting with the owner. Called by `reply_hub`; the stored
/// chat is never trimmed.
fn trim_history(messages: &[StoredMessage], budget: usize) -> Vec<ChatTurn> {
    let role = |r: StoredRole| match r {
        StoredRole::User => TurnRole::User,
        StoredRole::Assistant => TurnRole::Assistant,
    };
    let mut used = 0;
    let mut kept: Vec<ChatTurn> = Vec::new();
    for m in messages.iter().rev() {
        let len = m.text.chars().count();
        if used + len > budget {
            if kept.is_empty() {
                let skip = len - budget;
                kept.push(ChatTurn {
                    role: role(m.role),
                    text: m.text.chars().skip(skip).collect(),
                });
            }
            break;
        }
        used += len;
        kept.push(ChatTurn {
            role: role(m.role),
            text: m.text.clone(),
        });
    }
    kept.reverse();
    let mut joined: Vec<ChatTurn> = Vec::with_capacity(kept.len());
    for t in kept {
        match joined.last_mut() {
            Some(prev) if prev.role == t.role => {
                prev.text.push_str("\n\n");
                prev.text.push_str(&t.text);
            }
            _ => joined.push(t),
        }
    }
    if joined
        .first()
        .is_some_and(|t| t.role == TurnRole::Assistant)
    {
        joined.remove(0);
    }
    joined
}

/// The request for a Hub reply: an unanswered owner turn left by a failed reply is folded
/// into this prompt, so the model sees one owner message, as the APIs expect. Called by
/// `reply_hub`.
fn hub_request(mut history: Vec<ChatTurn>, prompt: String, model: String) -> TaskRequest {
    let prompt = match history.last() {
        Some(t) if t.role == TurnRole::User => {
            let earlier = history.pop().map(|t| t.text).unwrap_or_default();
            format!("{earlier}\n\n{prompt}")
        }
        _ => prompt,
    };
    TaskRequest {
        prompt,
        model,
        history,
    }
}

/// A reply in a Hub chat (T-035): the owner's message is saved to the chat file first, so it
/// survives a crash, then the chat's model answers with the (trimmed) earlier turns.
/// When the active segment on a Hub chat was switched with `Carry::Handoff` (`start_index > 0`),
/// it sends `[User(handoff_text), ...turns from start_index..]` trimmed to the target's budget.
fn reply_hub(
    app: &AppHandle,
    chats: &ChatsState,
    runs: &ChatRuns,
    id: &str,
    prompt: String,
    reserve: Option<&mut PendingRunGuard<'_>>,
) -> Result<String, String> {
    let stored = chats.hub.load(id)?;
    if !valid_model(&stored.model) {
        return Err("This chat's model settings can't be read. Start a new chat.".into());
    }
    let provider = plain_provider(&stored.source, Arc::new(WindowsCredentialStore))?;
    // Chats run at the model's own context; `ollama_context_tokens` is for tool-loop workers.
    let ollama_ctx: Option<u32> = None;
    let window = super::handoff::context_window_tokens(
        Tool::Hub,
        Some(&stored.source),
        &stored.model,
        ollama_ctx,
    );
    let target_budget = super::handoff::full_history_budget_chars(window);
    let handoff_slice = chats
        .threads
        .find_by_chat(Tool::Hub, id)
        .and_then(|t| t.segments.into_iter().last())
        .filter(|s| {
            s.tool == Tool::Hub
                && s.chat_id == id
                && s.carry == Some(crate::store::model::SwitchCarry::Handoff)
                && s.start_index > 0
        })
        .and_then(|s| s.handoff_text.map(|txt| (s.start_index, txt)));
    let hub = HubRun {
        id: id.to_string(),
        source: stored.source,
        model: stored.model,
    };
    let model = hub.model.clone();
    let meta = RunMeta {
        prompt: prompt.clone(),
        mode: PermissionMode::AcceptEdits,
        from: None,
    };
    launch_with_reservation(
        app,
        runs,
        reserve,
        Tool::Hub,
        id.to_string(),
        Launch::HubReply(hub),
        meta,
        |_: &str| {
            let chat = chats.hub.append(id, StoredRole::User, &prompt)?;
            let earlier = &chat.messages[..chat.messages.len().saturating_sub(1)];
            let history = if let Some((start_idx, seed)) = handoff_slice {
                let mut seeded = Vec::with_capacity(1 + earlier.len().saturating_sub(start_idx));
                seeded.push(StoredMessage::new(StoredRole::User, seed));
                if start_idx < earlier.len() {
                    seeded.extend_from_slice(&earlier[start_idx..]);
                }
                trim_history(&seeded, target_budget)
            } else {
                trim_history(earlier, target_budget)
            };
            Ok(provider.start(hub_request(history, prompt, model)))
        },
    )
}

/// Reads `agy models` once (about 3 s, it asks Antigravity's servers) and keeps the result.
/// Splits a full Antigravity model id as a conversation records it (`gemini-4-neon-low`)
/// into the picker's family id, level and label ("Gemini 4 Neon (Low)", as `agy models`
/// names it), so a chat shows its model's name (T-112). Without the model list, the level
/// comes from the id's suffix and the label from the id itself. Uses the model list only once
/// it is cached, so opening a chat never waits on `agy models`. Called by `load_transcript`.
pub fn agy_model_named(runs: &ChatRuns, raw: &str) -> (String, Option<Effort>, String) {
    // Levels as `agy models` writes them ("Low", "XHigh").
    let level = |e: Effort| match e {
        Effort::Xhigh => "XHigh".to_string(),
        _ => {
            let mut w = e.word().to_string();
            if let Some(first) = w.get_mut(0..1) {
                first.make_ascii_uppercase();
            }
            w
        }
    };
    // Only a list already read: opening a chat never waits on `agy models` (the picker reads it).
    let cached = runs
        .agy_models
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|(_, families)| families.clone());
    if let Some(families) = cached {
        for f in &families {
            if f.id == raw {
                return (f.id.clone(), None, f.label.clone());
            }
            if let Some(&e) = f
                .efforts
                .iter()
                .find(|e| f.model_id(Some(**e)).as_deref() == Some(raw))
            {
                return (f.id.clone(), Some(e), format!("{} ({})", f.label, level(e)));
            }
        }
    }
    // Not in the list (or the list couldn't be read): name it from the id.
    let (family, effort) = Effort::ALL
        .iter()
        .find_map(|e| {
            raw.strip_suffix(&format!("-{}", e.word()))
                .map(|f| (f, Some(*e)))
        })
        .unwrap_or((raw, None));
    // Words are capitalized; a version split by dashes joins with dots ("sonnet-4-6" is "Sonnet 4.6").
    let mut name = String::new();
    let mut prev_digit = false;
    for w in family.split('-').filter(|w| !w.is_empty()) {
        let digit = w.len() <= 2 && w.bytes().all(|b| b.is_ascii_digit());
        if !name.is_empty() {
            name.push(if digit && prev_digit { '.' } else { ' ' });
        }
        let mut c = w.chars();
        if let Some(f) = c.next() {
            name.extend(f.to_uppercase().chain(c));
        }
        // Only short parts are a version ("4-6"); a date ("20250514") stands apart.
        prev_digit = digit && w.len() <= 2;
    }
    if let Some(e) = effort {
        name = format!("{name} ({})", level(e));
    }
    (family.to_string(), effort, name)
}

/// Antigravity's models. The picker (`for_picker`) reads a list older than ten minutes again,
/// as an Antigravity update can add models, and keeps the old one if that fails; starting a
/// chat takes any list already read, since a read takes a few seconds.
pub(crate) fn agy_models(
    roots: &Roots,
    runs: &ChatRuns,
    for_picker: bool,
) -> Result<Vec<ModelFamily>, String> {
    const MAX_AGE: std::time::Duration = std::time::Duration::from_secs(600);
    let cached = runs
        .agy_models
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    match cached {
        Some((at, models))
            if !for_picker || at.elapsed() < MAX_AGE || gate::updating(ToolId::Antigravity) =>
        {
            Ok(models)
        }
        Some((_, old)) => Ok(read_agy_models(roots, runs).unwrap_or(old)),
        // The picker says so at once instead of waiting for the update (T-132).
        None if for_picker && gate::updating(ToolId::Antigravity) => {
            Err("Antigravity is being updated.".into())
        }
        None => read_agy_models(roots, runs),
    }
}

/// Runs `agy models` and remembers the result. Called by `agy_models`.
fn read_agy_models(roots: &Roots, runs: &ChatRuns) -> Result<Vec<ModelFamily>, String> {
    let exe = roots.agy_exe();
    if !exe.is_file() {
        return Err("The Antigravity CLI isn't installed.".into());
    }
    let cmd = CliCommand {
        program: exe,
        args: vec!["models".into()],
        cwd: roots.home.clone(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    // Each line comes back as a text event; the run ends without a result, which is fine.
    let parser: LineParser = Box::new(|l: &str| {
        vec![ProviderEvent::TextDelta {
            text: l.to_string(),
        }]
    });
    let limits = Limits {
        idle: std::time::Duration::from_secs(60),
        grace: std::time::Duration::from_secs(5),
        raw_lines: false,
        stderr_lines: false,
    };
    let task = process::start(cmd, parser, limits)
        .map_err(|e| format!("Couldn't run agy models: {e}."))?;
    let mut text = String::new();
    let mut failed: Option<String> = None;
    for e in task.events.iter() {
        match e {
            ProviderEvent::TextDelta { text: t } => {
                text.push_str(&t);
                text.push('\n');
            }
            ProviderEvent::Failed { error } => failed = Some(error),
            _ => {}
        }
    }
    let models = antigravity::parse_models(&text);
    if models.is_empty() {
        if let Some(err) = failed.filter(|e| !e.contains("exit code 0")) {
            return Err(format!("Antigravity couldn't list models: {err}"));
        }
        return Err(
            "Antigravity didn't list any models. Check that you're signed in to it.".into(),
        );
    }
    *runs.agy_models.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((std::time::Instant::now(), models.clone()));
    Ok(models)
}

/// The models the new-chat picker offers. Each CLI's come from the CLI itself (T-131).
#[tauri::command]
pub fn list_models(chats: State<'_, ChatsState>, runs: State<'_, ChatRuns>) -> ModelCatalog {
    let claude_exe = find_claude(&chats.roots.home);
    if let Some(exe) = &claude_exe {
        claude_models::refresh(exe);
    }
    let (antigravity, antigravity_error) = match agy_models(&chats.roots, &runs, true) {
        Ok(m) => (m, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let (codex, codex_error) = match codex_models(&runs, true) {
        Ok(m) => (m, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    ModelCatalog {
        claude: claude_models::offered(),
        claude_installed: claude_exe.is_some(),
        antigravity,
        antigravity_error,
        codex,
        codex_error,
        local: current_local_sources(&chats.roots, None),
    }
}

/// The Local · API sources right now: short probes of the local servers (500 ms each) and
/// whether API keys are saved; never a paid call. Used by `list_models` and `start_chat`.
///
/// `only` names the source a chat is starting on, so that an API's list isn't fetched to check
/// another source's model.
pub(crate) fn current_local_sources(roots: &Roots, only: Option<&str>) -> Vec<LocalSource> {
    let mut statuses = crate::providers::provider_statuses_with(
        &WindowsCredentialStore,
        Some(roots),
        crate::providers::ollama::DEFAULT_BASE_URL,
        crate::providers::strata::find_strata().as_deref(),
        crate::providers::strata::DEFAULT_BASE_URL,
        crate::providers::freellm::ENABLED.then_some(crate::providers::freellm::DEFAULT_BASE_URL),
    );
    // What each saved key can use, from the API's free model list (T-131).
    for s in statuses
        .iter_mut()
        .filter(|s| s.configured && only.is_none_or(|o| o == s.id))
    {
        let builtin: &[&str] = match s.id.as_str() {
            "anthropic" => &ANTHROPIC_API_MODELS,
            "openai" => &OPENAI_API_MODELS,
            _ => continue,
        };
        s.models = crate::providers::api_models::list(&WindowsCredentialStore, &s.id, builtin)
            .unwrap_or_default();
    }
    let mut sources = local_sources(&statuses);
    // Ollama's download sizes for the picker's model list (T-089); a short probe, skipped
    // when Ollama has nothing to list.
    if let Some(src) = sources
        .iter_mut()
        .find(|s| s.id == "ollama" && !s.models.is_empty())
        && let Ok(list) = crate::providers::ollama::list_models(
            crate::providers::ollama::DEFAULT_BASE_URL,
            std::time::Duration::from_millis(500),
        )
    {
        for m in list {
            if let Some(bytes) = m.size {
                let text = format_gb(bytes);
                if let Some(short) = m.name.strip_suffix(":latest") {
                    src.model_details.insert(short.to_string(), text.clone());
                }
                src.model_details.insert(m.name, text);
            }
        }
    }
    // The owner's API providers (T-193), from the cached lists: the picker never waits on one.
    // A chat or a subagent starting on a model waits for a list that was never read.
    if let Some(router) = crate::routing::shared() {
        if only == Some(crate::routing::SOURCE) {
            router.fill_model_lists();
        }
        router.refresh_stale();
        let mut source = router_source(
            &router.picker_models(),
            openai::find_codex_program().is_some(),
        );
        source
            .model_details
            .insert(crate::routing::AUTO.into(), router.auto_hint().into());
        sources.push(source);
    }
    sources
}

/// The `router` source (T-193): Auto, then each provider's switched-on models under its name,
/// with their context windows. The Codex engine is offered when Codex is installed (`codex`);
/// Claude Code stays the default. Called by `current_local_sources`.
fn router_source(models: &[crate::routing::PickerModel], codex: bool) -> LocalSource {
    let mut engines = vec![Engine::ClaudeCode, Engine::Plain];
    if codex {
        engines.push(Engine::Codex);
    }
    LocalSource {
        id: crate::routing::SOURCE.into(),
        label: crate::routing::LABEL.into(),
        hint: "your keys".into(),
        note: models
            .is_empty()
            .then(|| "No models yet. Add a key on the Central API page.".into()),
        engines,
        tools_note: None,
        model_details: models
            .iter()
            .filter_map(|m| Some((m.id.clone(), format_window(m.context_window?))))
            .collect(),
        models: models
            .iter()
            .map(|m| ModelFamily {
                id: m.id.clone(),
                label: m.label.clone(),
                efforts: Vec::new(),
                group: (!m.entry_id.is_empty()).then(|| ModelGroup {
                    id: m.entry_id.clone(),
                    name: m.entry_name.clone(),
                }),
            })
            .collect(),
    }
}

/// "128K" or "1M" for a context window in tokens, whether it counts in 1000s or 1024s.
fn format_window(tokens: u64) -> String {
    let unit = if tokens.is_multiple_of(1000) {
        1000
    } else {
        1024
    };
    if tokens >= unit * unit {
        let millions = (tokens as f64 / (unit * unit) as f64 * 10.0).round() / 10.0;
        format!("{millions}M")
    } else if tokens >= unit {
        format!("{}K", (tokens as f64 / unit as f64).round() as u64)
    } else {
        tokens.to_string()
    }
}

/// "6 GB", "1.8 GB" or "420 MB" for a size in bytes.
fn format_gb(bytes: u64) -> String {
    let gb = bytes as f64 / 1_073_741_824.0;
    if gb >= 10.0 {
        format!("{} GB", gb.round() as u64)
    } else if gb >= 1.0 {
        let one = (gb * 10.0).round() / 10.0;
        if one.fract() == 0.0 {
            format!("{} GB", one as u64)
        } else {
            format!("{one:.1} GB")
        }
    } else {
        format!("{} MB", (bytes as f64 / 1_048_576.0).round() as u64)
    }
}

/// Builds the picker's Local · API sources from the provider statuses (T-033). Pure, so the
/// notes and engine rules are testable. Called by `list_models`.
pub fn local_sources(statuses: &[crate::providers::ProviderStatus]) -> Vec<LocalSource> {
    let find = |id: &str| statuses.iter().find(|s| s.id == id);
    let family = |id: &str| ModelFamily {
        id: id.to_string(),
        label: id.to_string(),
        efforts: Vec::new(),
        group: None,
    };
    let both = vec![Engine::ClaudeCode, Engine::Plain];
    let local = |id: &str, label: &str, hint: &str, down: String| {
        let status = find(id);
        let models: Vec<ModelFamily> = status
            .filter(|s| s.available)
            .map(|s| s.models.iter().map(|m| family(m)).collect())
            .unwrap_or_default();
        let note = if !status.is_some_and(|s| s.available) {
            Some(down)
        } else if models.is_empty() {
            Some(format!("{label} has no models yet."))
        } else {
            None
        };
        LocalSource {
            id: id.into(),
            label: label.into(),
            hint: hint.into(),
            models,
            note,
            engines: both.clone(),
            tools_note: None,
            model_details: Default::default(),
        }
    };
    let paid = |id: &str, label: &str, list: &[&str], engines: Vec<Engine>| {
        let status = find(id).filter(|s| s.configured);
        let keyed = status.is_some();
        let live = status.map(|s| s.models.as_slice()).unwrap_or_default();
        LocalSource {
            id: id.into(),
            label: label.into(),
            hint: "per token".into(),
            models: if !live.is_empty() {
                live.iter().map(|m| family(m)).collect()
            } else if keyed {
                list.iter().map(|m| family(m)).collect()
            } else {
                Vec::new()
            },
            note: (!keyed).then(|| "No key saved. Add one in Settings > Providers.".into()),
            tools_note: (!engines.contains(&Engine::ClaudeCode))
                .then(|| "Claude Code can't use OpenAI's API.".into()),
            engines,
            model_details: Default::default(),
        }
    };
    // Ollama runs Claude Code through the hub's shaping relay (T-040), which reshapes the
    // requests its chat templates (Qwen's) would otherwise refuse.
    let mut out = vec![
        local("ollama", "Ollama", "local", "Ollama isn't running.".into()),
        local(
            "strata",
            "Strata",
            "local",
            if find("strata").is_some_and(|s| s.configured) {
                "Strata isn't serving a model. Start one in Strata.".into()
            } else {
                "Strata isn't installed.".into()
            },
        ),
        local(
            "freellm",
            "FreeLLMAPI",
            "free",
            // Up but refusing the hub reads as such, not as "not running".
            if find("freellm").and_then(|s| s.detail.as_deref())
                == Some(crate::providers::freellm::NEEDS_TOKEN)
            {
                "It's running but refused the hub. Add its access token in Settings > Providers."
                    .into()
            } else {
                format!(
                    "FreeLLMAPI isn't running at {}.",
                    crate::providers::freellm::DEFAULT_BASE_URL.trim_start_matches("http://")
                )
            },
        ),
        paid(
            "anthropic",
            "Anthropic API",
            &ANTHROPIC_API_MODELS,
            both.clone(),
        ),
        // Claude Code can't speak OpenAI's API, so OpenAI models are plain chat only.
        paid(
            "openai",
            "OpenAI API",
            &OPENAI_API_MODELS,
            vec![Engine::Plain],
        ),
    ];
    // No status row: the FreeLLMAPI connection is switched off (`freellm::ENABLED`).
    if find("freellm").is_none() {
        out.retain(|s| s.id != "freellm");
    }
    out
}

/// A Codex chat run over `codex app-server` (T-110): the program (through `node` when the npm
/// shim can be bypassed), the owner's sign-in, and the parser that opens or resumes the thread
/// and runs one turn. The thread is saved to Codex's own history, so the chat is listed and
/// continued as in T-108. Signs in with the owner's Codex login when there is one, else with
/// the saved OpenAI API key, set only in this run's environment. With `router` (a model of
/// Central's API router, T-193) it runs that model through the relay instead, with neither.
/// Called by `plan_run`, `plan_new_codex`, `plan_new_local` and `codex_resume_switch`.
#[allow(clippy::too_many_arguments)]
fn codex_run(
    roots: &Roots,
    store: &dyn CredentialStore,
    cwd: PathBuf,
    prompt: &str,
    model: Option<&str>,
    effort: Option<Effort>,
    mode: PermissionMode,
    resume: Option<(&str, (u64, u64, u64))>,
    router: Option<&str>,
) -> Result<(CliCommand, LineParser), String> {
    // The id goes to Codex as the thread to resume: only a plain id.
    if resume.is_some_and(|(id, _)| !valid_id(id)) {
        return Err("This chat's id isn't one the hub can continue.".into());
    }
    let codex = installed_codex()
        .ok_or("The Codex CLI isn't installed where the hub can find it (codex on PATH).")?;
    let model = router
        .or(model)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_string);
    let (open, baseline) = match resume {
        Some((id, baseline)) => (
            codex_app_server::Open::Resume {
                thread_id: id.to_string(),
            },
            baseline,
        ),
        None => (codex_app_server::Open::New, (0, 0, 0)),
    };
    let mut parser =
        codex_app_server::Parser::new(open, &cwd, model, effort, mode, baseline, prompt);
    if router.is_some() {
        // Last, so a refused run leaves no token behind.
        let (relay, token) = crate::routing::endpoint()?;
        let mut parser = parser.through_relay();
        let cmd = codex_app_server::relay_command(codex, cwd, &relay, token);
        return Ok((cmd, Box::new(move |l: &str| parser.line(l))));
    }
    // app-server ignores `CODEX_API_KEY`: an owner not signed in to Codex is logged in with
    // the saved key over stdin, kept in memory only (see `codex_app_server`).
    let key_login = !openai::codex_logged_in(&roots.codex_dir());
    if key_login {
        let key = crate::providers::credentials::load_provider_key(store, "openai")?.ok_or(
            "Codex isn't signed in. Run `codex login`, or add an OpenAI API key in Settings > Providers.",
        )?;
        parser = parser.with_api_key(key);
    }
    let cmd = codex_app_server::command(codex, cwd, key_login);
    Ok((cmd, Box::new(move |l: &str| parser.line(l))))
}

/// The installed Codex, for `codex_run`.
#[cfg(not(test))]
fn installed_codex() -> Option<openai::CodexProgram> {
    openai::find_codex_program()
}

/// A stand-in, so tests can plan runs without Codex installed.
#[cfg(test)]
fn installed_codex() -> Option<openai::CodexProgram> {
    Some(openai::CodexProgram {
        program: PathBuf::from("codex.exe"),
        prefix: Vec::new(),
    })
}

/// Builds a new Codex chat (T-108). The model must be one `codex debug models` lists now and
/// the level one that model offers, so nothing from the UI can be read as a flag. The chat's
/// id arrives with the run's `Started` event, when `thread/start` answers (T-110).
#[allow(clippy::too_many_arguments)]
pub fn plan_new_codex(
    roots: &Roots,
    store: &dyn CredentialStore,
    models: &[ModelFamily],
    model: &str,
    effort: Option<Effort>,
    folder: Option<&str>,
    prompt: &str,
    mode: PermissionMode,
) -> Result<(CliCommand, LineParser), String> {
    let cwd = chat_cwd(roots, folder)?;
    let family = models
        .iter()
        .find(|f| f.id == model && valid_model(&f.id))
        .ok_or("Pick a Codex model from the list.")?;
    if effort.is_some_and(|e| !family.efforts.contains(&e)) {
        return Err("Pick a thinking level this model offers.".into());
    }
    codex_run(
        roots,
        store,
        cwd,
        prompt,
        Some(model),
        effort,
        mode,
        None,
        None,
    )
}

/// Reads Codex's model list (`codex debug models`, about 0.3 s, no quota) and keeps it for ten
/// minutes. A failure is kept for one minute for the picker (`for_picker`), which asks on every
/// open while the listing can take its full 10 s timeout; starting a chat or a switch asks
/// Codex again instead, so it isn't refused by an old error once Codex works.
pub(crate) fn codex_models(runs: &ChatRuns, for_picker: bool) -> Result<Vec<ModelFamily>, String> {
    /// A Codex upgrade can add models; the list is read again after this long.
    const MAX_AGE: std::time::Duration = std::time::Duration::from_secs(600);
    /// How long a failed listing is reported before Codex is asked again.
    const FAILED_AGE: std::time::Duration = std::time::Duration::from_secs(60);
    if let Some((at, result)) = runs
        .codex_models
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        && (result.is_ok() || for_picker)
        && (at.elapsed() < if result.is_ok() { MAX_AGE } else { FAILED_AGE }
            || gate::updating(ToolId::Codex))
    {
        return result.clone();
    }
    if for_picker && gate::updating(ToolId::Codex) {
        return Err("Codex is being updated.".into());
    }
    let result = match openai::find_codex_program() {
        // Not installed is cheap to check, so it isn't kept: an install shows up at once.
        None => return Err("The Codex CLI isn't installed.".into()),
        Some(codex) => openai::list_codex_models(&codex),
    };
    *runs.codex_models.lock().unwrap_or_else(|e| e.into_inner()) =
        Some((std::time::Instant::now(), result.clone()));
    result
}

/// Builds the run for a new chat. When a folder is given, it must be an existing absolute
/// directory; when `None`, it runs in the user's home folder for general questions. The model
/// must be one the picker offered, so it can't be read as a flag.
#[allow(clippy::too_many_arguments)]
pub fn plan_new(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    agy: &[ModelFamily],
    tool: Tool,
    model: &str,
    effort: Option<Effort>,
    folder: Option<&str>,
    prompt: &str,
    mode: PermissionMode,
) -> Result<(CliCommand, LineParser), String> {
    let cwd = chat_cwd(roots, folder)?;
    match tool {
        Tool::ClaudeCode => {
            if !claude_models::is_offered(model) {
                return Err("Pick a Claude Code model from the list.".into());
            }
            let exe = claude_exe.ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            let mut parser = claude_cli::Parser::default();
            let mut cmd = claude_cli::new_command(exe, cwd, prompt, mode, model, effort);
            // Turn on Claude Code's task tools, which headless runs leave out (T-048).
            claude_cli::add_chat_tools(&mut cmd);
            claude_cli::apply_fast_mode(&mut cmd);
            Ok((cmd, Box::new(move |l: &str| parser.line(l))))
        }
        Tool::Antigravity => {
            let family = agy
                .iter()
                .find(|f| f.id == model)
                .ok_or("Pick an Antigravity model from the list.")?;
            let id = family
                .model_id(effort)
                .ok_or("Pick a thinking level this model offers.")?;
            let mut parser = antigravity_acp::Parser::new(
                antigravity_acp::Open::New,
                &cwd,
                Some(id),
                mode,
                prompt,
            )
            .with_conversations(roots.agy_cli_conversations());
            // The browser tools reach `agy` through the folder's workspace config for this reply (T-067).
            let browser_guard = crate::browser::agy::guard(&cwd);
            Ok((
                antigravity_acp::command(roots.agy_exe(), cwd, mode),
                Box::new(move |l: &str| {
                    let _ = &browser_guard;
                    parser.line(l)
                }),
            ))
        }
        other => Err(format!(
            "Starting {} chats from the hub isn't supported yet.",
            other.label()
        )),
    }
}

/// A new chat's folder: an existing absolute directory, or the home folder when none.
fn chat_cwd(roots: &Roots, folder: Option<&str>) -> Result<PathBuf, String> {
    match folder.map(str::trim).filter(|s| !s.is_empty()) {
        Some(f) => {
            let p = PathBuf::from(f);
            if !p.is_absolute() || !p.is_dir() {
                return Err("Pick a folder that exists for this chat.".into());
            }
            Ok(p)
        }
        None => Ok(roots.home.clone()),
    }
}

/// Checks that a new Local · API chat's source, model and engine are ones the picker offers
/// now (`sources` is a fresh `local_sources`), so nothing from the UI is trusted. Called by
/// `plan_new_local` and `plan_new_plain`.
fn check_local(
    sources: &[LocalSource],
    source: &str,
    model: &str,
    engine: Engine,
) -> Result<(), String> {
    let s = sources
        .iter()
        .find(|s| s.id == source)
        .ok_or("Pick a model from the list.")?;
    if !s.models.iter().any(|m| m.id == model) || !valid_model(model) {
        return Err(match &s.note {
            Some(note) => format!("{}: {note}", s.label),
            None => format!(
                "{} doesn't list {model} any more. Pick another model.",
                s.label
            ),
        });
    }
    if !s.engines.contains(&engine) {
        return Err(format!("{} can't run this engine.", s.label));
    }
    Ok(())
}

/// Checks a new Plain chat (T-035) and returns the folder to save with it: the picked
/// folder if it exists, `None` when none was given (the chat is listed as loose). Plain chats
/// run no tools, so the folder is only where the chat is filed.
pub fn plan_new_plain(
    roots: &Roots,
    sources: &[LocalSource],
    source: &str,
    model: &str,
    folder: Option<&str>,
) -> Result<Option<String>, String> {
    check_local(sources, source, model, Engine::Plain)?;
    let has_folder = folder.is_some_and(|f| !f.trim().is_empty());
    let cwd = chat_cwd(roots, folder)?;
    Ok(has_folder.then(|| cwd.to_string_lossy().into_owned()))
}

/// Builds a new chat on a Local · API model (T-034): Claude Code pointed at the source, or Codex
/// on the API router's relay (T-193), with the folder rules of `plan_new_codex`. Plain chats (T-035) go through `plan_new_plain` instead.
#[allow(clippy::too_many_arguments)]
pub fn plan_new_local(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    sources: &[LocalSource],
    source: &str,
    model: &str,
    engine: Engine,
    folder: Option<&str>,
    prompt: &str,
    mode: PermissionMode,
    store: &dyn CredentialStore,
) -> Result<(CliCommand, LineParser, ChatBackend), String> {
    let cwd = chat_cwd(roots, folder)?;
    check_local(sources, source, model, engine)?;
    if engine == Engine::Plain {
        return Err("Plain chat doesn't run through Claude Code.".into());
    }
    let chat_backend = ChatBackend {
        source: source.to_string(),
        model: model.to_string(),
    };
    if engine == Engine::Codex {
        if source != crate::routing::SOURCE {
            return Err("Only Central API models can run on Codex.".into());
        }
        let (cmd, parser) = codex_run(
            roots,
            store,
            cwd,
            prompt,
            None,
            None,
            mode,
            None,
            Some(model),
        )?;
        return Ok((cmd, parser, chat_backend));
    }
    let backend = Backend::from_source(source).ok_or("Pick a model from the list.")?;
    let exe = claude_exe
        .ok_or("Claude Code isn't installed where the hub can find it (claude.exe on PATH).")?;
    let mut cmd = claude_cli::new_command(exe, cwd, prompt, mode, model, None);
    claude_cli::add_chat_tools(&mut cmd);
    claude_backend::apply(&mut cmd, backend, store, Some(model))?;
    let mut parser = claude_cli::Parser::default();
    Ok((cmd, Box::new(move |l: &str| parser.line(l)), chat_backend))
}

/// Starts a new chat in the tool's own CLI (T-011); returns the run id. The chat's id
/// arrives in the run's `started` event.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn start_chat(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    model: String,
    effort: Option<Effort>,
    folder: Option<String>,
    prompt: String,
    mode: PermissionMode,
    source: Option<String>,
    engine: Option<Engine>,
    team: Option<String>,
) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
    }
    // A Local · API model (T-034): checked against what the sources list right now.
    if let Some(source) = source {
        if engine == Some(Engine::Plain) {
            return start_plain_chat(
                &app,
                &chats,
                &runs,
                &source,
                &model,
                folder.as_deref(),
                prompt,
                team.as_deref(),
            );
        }
        let engine = engine.unwrap_or(Engine::ClaudeCode);
        let (mut cmd, parser, backend) = plan_new_local(
            &chats.roots,
            find_claude(&chats.roots.home),
            &current_local_sources(&chats.roots, Some(&source)),
            &source,
            &model,
            engine,
            folder.as_deref(),
            &prompt,
            mode,
            &WindowsCredentialStore,
        )?;
        if backend.source == "anthropic" {
            add_budget(&app, &mut cmd, Tool::ClaudeCode, "");
        }
        return launch(
            &app,
            &runs,
            engine.tool(),
            String::new(),
            Launch::New(Some(backend.clone())),
            RunMeta {
                prompt,
                mode,
                from: None,
            },
            cli_start(
                &app,
                engine.tool(),
                cmd,
                parser,
                mode,
                None,
                Some(backend),
                team,
            ),
        );
    }
    if tool == Tool::Codex {
        let (cmd, parser) = plan_new_codex(
            &chats.roots,
            &WindowsCredentialStore,
            &codex_models(&runs, false)?,
            &model,
            effort,
            folder.as_deref(),
            &prompt,
            mode,
        )?;
        return launch(
            &app,
            &runs,
            tool,
            String::new(),
            Launch::New(None),
            RunMeta {
                prompt,
                mode,
                from: None,
            },
            cli_start(&app, tool, cmd, parser, mode, None, None, team),
        );
    }
    let agy = if tool == Tool::Antigravity {
        agy_models(&chats.roots, &runs, false)?
    } else {
        Vec::new()
    };
    let claude = (tool == Tool::ClaudeCode)
        .then(|| find_claude(&chats.roots.home))
        .flatten();
    let (cmd, parser) = plan_new(
        &chats.roots,
        claude,
        &agy,
        tool,
        &model,
        effort,
        folder.as_deref(),
        &prompt,
        mode,
    )?;
    launch(
        &app,
        &runs,
        tool,
        String::new(),
        Launch::New(None),
        RunMeta {
            prompt,
            mode,
            from: None,
        },
        cli_start(&app, tool, cmd, parser, mode, None, None, team),
    )
}

/// Starts a new Plain chat (T-035): checks the source, model and engine against what the
/// sources list now, saves the chat with the owner's first message, and starts the model.
/// The chat's `Started` event carries its Hub id, which the chat view adopts.
#[allow(clippy::too_many_arguments)]
fn start_plain_chat(
    app: &AppHandle,
    chats: &ChatsState,
    runs: &ChatRuns,
    source: &str,
    model: &str,
    folder: Option<&str>,
    prompt: String,
    team: Option<&str>,
) -> Result<String, String> {
    let folder = plan_new_plain(
        &chats.roots,
        &current_local_sources(&chats.roots, Some(source)),
        source,
        model,
        folder,
    )?;
    let provider = plain_provider(source, Arc::new(WindowsCredentialStore))?;
    let chat = chats.hub.create(folder, source, model, &prompt)?;
    // A Plain chat has no tools to use a team with, but one may join when it switches model.
    app.state::<crate::subagents::Subagents>()
        .set_chat_team(&chat.id, team);
    let hub = HubRun {
        id: chat.id.clone(),
        source: source.to_string(),
        model: model.to_string(),
    };
    let model = model.to_string();
    let meta = RunMeta {
        prompt: prompt.clone(),
        mode: PermissionMode::AcceptEdits,
        from: None,
    };
    launch(
        app,
        runs,
        Tool::Hub,
        chat.id,
        Launch::HubNew(hub),
        meta,
        |_: &str| {
            Ok(provider.start(TaskRequest {
                prompt,
                model,
                history: Vec::new(),
            }))
        },
    )
}

/// Why a message can't go into a running reply (T-110): the composer queues it instead.
pub const NOT_STEERABLE: &str = "This reply can't take a message while it runs.";

/// A random version-4 UUID for a steered message's id (T-110): Claude Code echoes it back
/// when it reads the message. Not for anything secret. Called by `ChatRuns::steer`.
pub(crate) fn new_uuid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let mut bytes = [0u8; 16];
    for (i, chunk) in bytes.chunks_mut(8).enumerate() {
        // Each RandomState is seeded from the OS, so two halves never repeat.
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(nanos);
        h.write_usize(i);
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// Sends the owner's message into a running reply (T-110); see `ChatRuns::steer`. Returns
/// the message's id, or `NOT_STEERABLE` when the chat should queue it instead.
#[tauri::command]
pub fn steer_chat_run(
    app: AppHandle,
    runs: State<'_, ChatRuns>,
    run_id: String,
    text: String,
) -> Result<String, String> {
    let id = runs.steer(&run_id, &text)?;
    let event = ProviderEvent::Steered {
        id: id.clone(),
        text,
        at_ms: crate::providers::now_ms(),
    };
    runs.record_unsequenced(&run_id, &event);
    let _ = app.emit(
        "chat-event",
        ChatEvent {
            run_id,
            seq: None,
            event,
        },
    );
    Ok(id)
}

/// Returns snapshots of every chat run currently streaming (or waiting on background tasks),
/// so desktop and phone views catch up live when opening or reconnecting mid-run (T-187).
#[tauri::command]
pub fn list_active_chat_runs(runs: State<'_, ChatRuns>) -> Vec<ActiveChatRun> {
    runs.active_snapshots()
}

/// Stops a run and everything it started. A run that already ended is not an error. Returns
/// whether the run was still live here: when it was not, no `cancelled` event will come, so the
/// chat ends the reply itself rather than show "Working" forever (T-126).
#[tauri::command]
pub fn cancel_chat_run(runs: State<'_, ChatRuns>, run_id: String) -> bool {
    cancel_run(&runs, &run_id)
}

fn cancel_run(runs: &ChatRuns, run_id: &str) -> bool {
    let replying = {
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        match map.get_mut(run_id) {
            Some(run) => {
                if let Some(cancel) = &run.cancel {
                    cancel();
                } else {
                    run.cancel_requested = true;
                }
                true
            }
            None => false,
        }
    };
    // A run whose reply is done but that still waits on background tasks (T-055).
    let found = runs
        .background
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(run_id)
        .map(|b| (b.tool, Arc::clone(&b.control)));
    let Some((tool, control)) = found else {
        return replying;
    };
    // Stop during the CLI's own next turn (a steered message or a finished task's answer,
    // T-100/T-127) while background tasks still run: interrupt only that turn, so the tasks
    // keep going (T-127). Anything else ends the whole process tree.
    // With no turn running there is nothing to stop and no `cancelled` will come: not live.
    if !replying
        && tool == Tool::ClaudeCode
        && workers_listening(&control)
        && let Ok(sent) = control.interrupt()
    {
        return sent;
    }
    control.kill();
    true
}

/// Whether a Claude Code run whose reply has ended can still take a line on its input: it is
/// waiting on background tasks and its input is open (T-127). Called by `ChatRuns::steer` and
/// `cancel_run`.
fn workers_listening(control: &Control) -> bool {
    control.tasks_active() && control.is_open()
}

/// Stops one background task of a chat's run, such as a long command or a subagent (T-055).
/// The run's process keeps going; the task list updates when the CLI confirms.
#[tauri::command]
pub fn stop_background_task(
    runs: State<'_, ChatRuns>,
    run_id: String,
    task_id: String,
) -> Result<(), String> {
    runs.stop_background_task(&run_id, &task_id)
}

/// Reconnects one MCP server (connector) of a chat's live run (T-074). Works only while the
/// run's process is up; the new state arrives as a `mcp_servers` event.
#[tauri::command]
pub fn reconnect_mcp_server(
    runs: State<'_, ChatRuns>,
    run_id: String,
    server: String,
) -> Result<(), String> {
    runs.reconnect_mcp(&run_id, &server)
}

/// Preview of the handoff or switch-back context that would be sent when switching to `target` (T-046).
#[tauri::command]
pub fn get_chat_handoff(
    _app: AppHandle,
    chats: State<'_, ChatsState>,
    tool: Tool,
    id: String,
    target: Option<SwitchTarget>,
) -> Result<HandoffInfo, String> {
    if !valid_id(&id) {
        return Err("This chat's id isn't valid.".into());
    }
    let summary = chats
        .summary(tool, &id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;
    let thread = chats.threads.find_by_chat(tool, &id);
    let collected = chats.collect_thread_messages(tool, &id)?;
    let raw_full_tokens: u64 = collected
        .messages
        .iter()
        .map(|m| super::handoff::estimate_tokens(&m.text))
        .sum();

    let (t_tool, t_source, t_model, t_effort, _) = match &target {
        Some(t) => {
            let (tt, ts, tm, te) = resolve_target_preview(t)?;
            (tt, ts, tm.clone(), te, tm)
        }
        None => current_model_tuple(&chats, &summary, thread.as_ref()),
    };
    let window = super::handoff::context_window_tokens(
        t_tool,
        t_source.as_deref(),
        &t_model,
        // Chats run at the model's own context; the setting is for tool-loop workers only.
        None,
    );
    let handoff_budget = super::handoff::handoff_budget_chars(window);
    let full_budget_chars = super::handoff::full_history_budget_chars(window);
    let full_budget_tokens = super::handoff::full_history_budget_tokens(window);
    let rendered_full = super::handoff::render_full_history(&collected.messages, full_budget_chars);
    let rendered_full_tokens = super::handoff::estimate_tokens(&rendered_full);
    let full_tokens = rendered_full_tokens.max(raw_full_tokens);

    if target.is_some()
        && let Some(th) = &thread
        && let Some(sb) =
            find_switch_back_candidate(&chats, th, t_tool, &t_model, t_source.as_deref(), t_effort)
    {
        let delta = collect_switch_back_delta(&chats, th, t_tool, &sb.chat_id);
        let text = super::handoff::render_switch_back(&delta, handoff_budget);
        let tokens_est = super::handoff::estimate_tokens(&text);
        return Ok(HandoffInfo {
            status: "ready".into(),
            text,
            tokens_est,
            full_history_tokens_est: rendered_full_tokens,
            updated_ms: None,
            writer: None,
            is_switch_back: true,
            handoff_file: None,
        });
    }

    let active_msgs = active_segment_messages(&chats, tool, &id, thread.as_ref(), &collected);
    let (text, detected_file) =
        resolve_handoff_preview(&summary, thread.as_ref(), &collected, &active_msgs, window);
    let tokens_est = super::handoff::estimate_tokens(&text);
    let same_native = t_tool == tool && t_tool == Tool::ClaudeCode;
    let full_history_tokens_est = if same_native {
        full_tokens
    } else {
        rendered_full_tokens.min(full_budget_tokens)
    };
    let existing = thread.as_ref().and_then(|t| t.handoff.as_ref());
    let updating = detected_file.is_none()
        && chats
            .handoffs
            .is_updating(tool, &id, thread.as_ref().map(|t| t.id.as_str()));
    let status = if updating {
        "updating"
    } else if detected_file.is_some() || existing.is_some() || !text.trim().is_empty() {
        "ready"
    } else {
        "none"
    };
    let (updated_ms, writer, handoff_file) = match detected_file {
        Some(f) => (
            Some(f.modified_ms),
            Some(f.display_name.clone()),
            Some(f.display_name),
        ),
        None => (
            existing.map(|h| h.updated_ms),
            existing.map(|h| h.writer.clone()),
            None,
        ),
    };
    Ok(HandoffInfo {
        status: status.into(),
        text,
        tokens_est,
        full_history_tokens_est,
        updated_ms,
        writer,
        is_switch_back: false,
        handoff_file,
    })
}

/// Live context usage breakdown and reset/compact state for an open chat (T-046).
#[tauri::command]
pub fn get_chat_context(
    _app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
) -> Result<ChatContextInfo, String> {
    if !valid_id(&id) {
        return Err("This chat's id isn't valid.".into());
    }
    let summary = chats
        .summary(tool, &id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;
    let thread = chats.threads.find_by_chat(tool, &id);
    let (t_tool, t_source, t_model, _t_effort, model_label) =
        current_model_tuple(&chats, &summary, thread.as_ref());
    let plain_claude = t_tool == Tool::ClaudeCode && t_source.is_none();
    let window_tokens = super::handoff::context_window_tokens(
        t_tool,
        t_source.as_deref(),
        &t_model,
        // Chats run at the model's own context; the setting is for tool-loop workers only.
        None,
    );
    let active_id = thread
        .as_ref()
        .and_then(|t| t.segments.last())
        .map_or(id.as_str(), |s| s.chat_id.as_str());
    // What Claude Code itself reported for this chat beats any size the hub could guess.
    let reported_window = plain_claude
        .then(|| runs.reported_window(active_id))
        .flatten();
    let window_tokens = reported_window.unwrap_or(window_tokens);
    // One parse of the live session serves the messages, the collected history (single
    // segment) and the active segment slice; only multi-segment threads re-read for stitching.
    let active_raw = chats
        .read_raw_messages(t_tool, active_id)
        .ok()
        .map(|(r, _)| r);
    let mut session_clean = Vec::new();
    if let Some(raw) = &active_raw {
        super::push_clean_user_assistant(raw, &mut session_clean);
    }
    let multi = thread.as_ref().is_some_and(|t| t.segments.len() > 1);
    let (collected, active_msgs) = match (&active_raw, thread.as_ref()) {
        (Some(_), None) => (
            super::CollectedMessages::from_clean(session_clean.clone(), false),
            session_clean.clone(),
        ),
        (Some(_), Some(t))
            if !multi
                && t.segments
                    .first()
                    .is_none_or(|s| s.start_index == 0 && s.left_at_count.is_none()) =>
        {
            (
                super::CollectedMessages::from_clean(session_clean.clone(), false),
                session_clean.clone(),
            )
        }
        (Some(raw), Some(t)) => {
            let collected = chats.collect_thread_messages(tool, &id)?;
            let active = match t.segments.last() {
                Some(last) if multi => active_messages_from_raw(raw, last),
                _ => collected.messages.clone(),
            };
            (collected, active)
        }
        (None, _) => {
            let collected = chats.collect_thread_messages(tool, &id)?;
            let active = active_segment_messages(&chats, tool, &id, thread.as_ref(), &collected);
            (collected, active)
        }
    };
    // Count all clean User/Assistant text actually retained in this live session (Full resume
    // and switch-back keep pre-switch turns inside the same session file).
    let session_msgs = if active_raw.is_some() {
        session_clean
    } else {
        active_msgs.clone()
    };
    let messages_tokens: u64 = session_msgs
        .iter()
        .map(|m| super::handoff::estimate_tokens(&m.text))
        .sum();

    let (used_tokens, exact, cached_tokens, system_tokens) = match t_tool {
        Tool::ClaudeCode => {
            if let Some(u) = chats
                .claude_path(active_id)
                .and_then(|p| super::claude::read_last_turn_usage(&p))
            {
                let total = u.total_context();
                (
                    total,
                    true,
                    u.cache_read_tokens,
                    total.saturating_sub(messages_tokens),
                )
            } else {
                (messages_tokens, false, 0, 0)
            }
        }
        Tool::Hub => {
            let last = runs
                .last_usage
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&(Tool::Hub, active_id.to_string()))
                .cloned();
            if let Some((u, source)) = last {
                // OpenAI-compatible endpoints report `prompt_tokens` inclusive of cached tokens;
                // Anthropic and local relays report cache reads separately.
                let total = if matches!(source.as_str(), "openai" | "freellm" | "router") {
                    u.input_tokens + u.output_tokens
                } else {
                    u.input_tokens + u.cache_read_tokens + u.output_tokens
                };
                (
                    total,
                    true,
                    u.cache_read_tokens,
                    total.saturating_sub(messages_tokens),
                )
            } else {
                (messages_tokens, false, 0, 0)
            }
        }
        _ => (messages_tokens, false, 0, 0),
    };

    let shown_window_unknown = plain_claude && reported_window.is_none();
    let (handoff_text, detected_file) = resolve_handoff_preview(
        &summary,
        thread.as_ref(),
        &collected,
        &active_msgs,
        window_tokens,
    );
    let handoff_tokens = super::handoff::estimate_tokens(&handoff_text);
    let can_continue = super::can_continue(&chats.roots, t_tool, active_id);
    let can_compact = t_tool == Tool::ClaudeCode && t_source.is_none() && can_continue;
    let can_reset = can_continue && !collected.messages.is_empty();

    Ok(ChatContextInfo {
        used_tokens,
        // 0 when unknown: only the CLI knows what window it runs a Claude model at, and it says
        // so after a reply; the meter shows the tokens used until then.
        window_tokens: if shown_window_unknown {
            0
        } else {
            window_tokens
        },
        exact,
        messages_tokens,
        cached_tokens,
        system_tokens,
        handoff_tokens,
        handoff_file: detected_file.map(|f| f.display_name),
        can_compact,
        can_reset,
        model_label,
        handoff_text,
        categories: (t_tool == Tool::ClaudeCode)
            .then(|| runs.reported_categories(active_id))
            .flatten(),
    })
}

/// Triggers an immediate handoff summary refresh and returns the updated `HandoffInfo` (T-046).
#[tauri::command]
pub fn refresh_chat_handoff(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    tool: Tool,
    id: String,
) -> Result<HandoffInfo, String> {
    if !valid_id(&id) {
        return Err("This chat's id isn't valid.".into());
    }
    if chats.summary(tool, &id).is_none() {
        return Err("This chat is no longer in the list. Refresh and try again.".into());
    }
    let thread_id = chats.threads.find_by_chat(tool, &id).map(|t| t.id);
    chats.handoffs.run_and_wait(
        app.clone(),
        tool,
        id.clone(),
        thread_id,
        true,
        super::handoff::REFRESH_WAIT_TIMEOUT,
    )?;
    get_chat_handoff(app, chats, tool, id, None)
}

/// Switches an open chat to `target` with `carry` (Handoff or Full) and sends `prompt` (T-046).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn switch_chat_model(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
    target: SwitchTarget,
    carry: crate::store::model::SwitchCarry,
    prompt: String,
    mode: PermissionMode,
    reset_context: Option<bool>,
) -> Result<SwitchChatResult, String> {
    let is_reset = reset_context.unwrap_or(false);

    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
    }
    if !valid_id(&id) {
        return Err("This chat's id isn't one the hub can continue.".into());
    }
    let chat = chats
        .summary(tool, &id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;

    let existing_thread = chats.threads.find_by_chat(tool, &id);
    let mut pending_guard = {
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if is_thread_busy(&map, tool, &id, existing_thread.as_ref()) {
            return Err("This chat is still replying. Stop it or wait for it to finish.".into());
        }
        let reserve_id = format!("switch-{}", runs.next.fetch_add(1, Ordering::SeqCst) + 1);
        map.insert(
            reserve_id.clone(),
            Run {
                tool,
                chat_id: id.clone(),
                ollama_model: None,
                cancel: None,
                cancel_requested: false,
            },
        );
        PendingRunGuard {
            runs: &runs,
            run_id: Some(reserve_id),
        }
    };

    let validated = validate_switch_target(&chats, &runs, &target)?;
    // Mark the reservation with its Ollama target so `unload_other_local_models` keeps it loaded
    // while the handoff is written and the switched run starts.
    if validated.source.as_deref() == Some("ollama")
        && let Some(reserve_id) = pending_guard.run_id.as_ref()
        && let Some(r) = runs
            .runs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(reserve_id)
    {
        r.ollama_model = Some(validated.model.clone());
    }
    let (_, raw_model) = chats
        .read_raw_messages(tool, &id)
        .unwrap_or((Vec::new(), None));
    let initial_seg = super::handoff::build_initial_segment(&chats, &chat, raw_model.as_deref());
    // The thread keeps the chat's own title; Central's name for it is applied when shown.
    let own = chats.own_summary(tool, &id).unwrap_or_else(|| chat.clone());
    let thread = chats.threads.ensure_thread(&own, initial_seg)?;
    let current_raw_len = chats.raw_message_len(tool, &id);
    let window = super::handoff::context_window_tokens(
        validated.tool,
        validated.source.as_deref(),
        &validated.model,
        // Chats run at the model's own context; the setting is for tool-loop workers only.
        None,
    );
    let active_via = validated.source.as_ref().map(|s| {
        ChatBackend {
            source: s.clone(),
            model: validated.model.clone(),
        }
        .label()
    });
    let folder = thread.folder.clone().or_else(|| chat.folder.clone());
    let now = crate::usage::now_ms();

    let request = SwitchRequest {
        app: &app,
        chats: &chats,
        runs: &runs,
        tool,
        id,
        thread,
        validated,
        carry,
        prompt,
        mode,
        is_reset,
        window,
        folder,
        now,
        current_raw_len,
        active_via,
    };
    let guard = &mut pending_guard;
    if is_reset {
        return request.new_session(guard);
    }
    if let Some(back) = find_switch_back_candidate(
        &chats,
        &request.thread,
        request.validated.tool,
        &request.validated.model,
        request.validated.source.as_deref(),
        request.validated.effort,
    ) {
        return request.back_to_segment(guard, back);
    }
    let to = request.validated.tool;
    let on_router = request.chats.backends.get(&request.id).is_some();
    let to_router = request.validated.source.is_some();
    if resumes_in_place(carry, tool, to, on_router, to_router) {
        match tool {
            Tool::Hub => return request.in_place_hub(guard),
            Tool::ClaudeCode | Tool::Codex => return request.in_place_cli(guard),
            _ => {}
        }
    }
    request.new_session(guard)
}

/// Whether a switch carries on in the same session: only with full history on the same tool, and
/// never for a Codex thread moving between the API router and the owner's own models (T-193).
/// Its saved history belongs to one provider, so it goes on in a new thread. Called by
/// `switch_chat_model`.
fn resumes_in_place(
    carry: crate::store::model::SwitchCarry,
    from: Tool,
    to: Tool,
    on_router: bool,
    to_router: bool,
) -> bool {
    carry == crate::store::model::SwitchCarry::Full
        && from == to
        && (to != Tool::Codex || on_router == to_router)
}

/// A checked model switch, ready to start. `switch_chat_model` picks one of its four ways.
struct SwitchRequest<'a> {
    app: &'a AppHandle,
    chats: &'a ChatsState,
    runs: &'a ChatRuns,
    tool: Tool,
    id: String,
    thread: super::threads::Thread,
    validated: ValidatedTarget,
    carry: crate::store::model::SwitchCarry,
    prompt: String,
    mode: PermissionMode,
    is_reset: bool,
    window: u64,
    folder: Option<String>,
    now: u64,
    current_raw_len: usize,
    active_via: Option<String>,
}

impl SwitchRequest<'_> {
    /// Resumes an earlier CLI session of this chat that ran on the same model, telling it only
    /// what happened since.
    fn back_to_segment(
        self,
        pending_guard: &mut PendingRunGuard<'_>,
        sb: SwitchBackMatch,
    ) -> Result<SwitchChatResult, String> {
        use super::threads::Segment;
        use crate::store::model::SwitchCarry;
        let SwitchRequest {
            app,
            chats,
            runs,
            tool,
            id,
            thread,
            validated,
            carry,
            prompt,
            mode,
            window,
            folder,
            now,
            current_raw_len,
            active_via,
            ..
        } = self;
        let delta = collect_switch_back_delta(chats, &thread, validated.tool, &sb.chat_id);
        let budget = match carry {
            SwitchCarry::Handoff => super::handoff::handoff_budget_chars(window),
            SwitchCarry::Full => super::handoff::full_history_budget_chars(window),
        };
        let seed = super::handoff::render_switch_back(&delta, budget);
        let tokens_est = super::handoff::estimate_tokens(&seed);
        let wrapped = super::handoff::wrap_seeded_prompt(&seed, &prompt);
        let old_raw_len = chats.raw_message_len(validated.tool, &sb.chat_id);

        let (cmd, parser, backend_update) = build_resume_switch_cmd(
            app,
            chats,
            validated.tool,
            &sb.chat_id,
            &validated.model,
            validated.source.as_deref(),
            validated.effort,
            folder.as_deref(),
            &wrapped,
            mode,
        )?;
        let next_segment = Segment {
            tool: validated.tool,
            chat_id: sb.chat_id.clone(),
            model: validated.model,
            model_label: validated.label,
            source: validated.source,
            engine: validated.engine,
            effort: validated.effort,
            carry: Some(carry),
            handoff_text: Some(seed),
            handoff_tokens: Some(tokens_est),
            is_switch_back: true,
            is_reset: false,
            started_ms: now,
            start_index: old_raw_len,
            left_at_count: None,
        };
        let local = backend_update.backend();
        let run_id = launch_with_reservation(
            app,
            runs,
            Some(pending_guard),
            validated.tool,
            sb.chat_id.clone(),
            Launch::SwitchResume {
                backend_update,
                switch: PendingSwitch {
                    thread_id: thread.id.clone(),
                    left_at_count: current_raw_len,
                    next_segment,
                },
            },
            RunMeta {
                prompt,
                mode,
                from: Some((tool, id.clone())),
            },
            cli_start(
                app,
                validated.tool,
                cmd,
                parser,
                mode,
                Some(sb.chat_id.clone()),
                local,
                None,
            ),
        )?;
        // Switch-back resumed another session, so end the old session's background workers now
        // that launch succeeded (T-127; a failed switch keeps them alive). When it resumed the
        // same `(tool, id)`, `launch_with_reservation` already stopped old background runs first.
        if validated.tool != tool || sb.chat_id != id {
            runs.stop_background_of(tool, &id);
        }
        Ok(SwitchChatResult {
            run_id,
            thread_id: thread.id,
            active_tool: validated.tool,
            active_id: Some(sb.chat_id),
            active_via,
        })
    }

    /// Full history from one Hub model to another: the same chat goes on with the new model.
    fn in_place_hub(
        self,
        pending_guard: &mut PendingRunGuard<'_>,
    ) -> Result<SwitchChatResult, String> {
        use super::threads::Segment;
        use crate::store::model::SwitchCarry;
        let SwitchRequest {
            app,
            chats,
            runs,
            tool,
            id,
            thread,
            validated,
            prompt,
            now,
            current_raw_len,
            active_via,
            ..
        } = self;
        let src = validated
            .source
            .as_deref()
            .ok_or("Pick a model from the list.")?;
        // Verify provider resolves before changing stored model or thread state.
        let _ = plain_provider(src, Arc::new(WindowsCredentialStore))?;
        let collected = chats.collect_thread_messages(tool, &id)?;
        let raw_tokens: u64 = collected
            .messages
            .iter()
            .map(|m| super::handoff::estimate_tokens(&m.text))
            .sum();
        let prev_hub = chats.hub.load(&id)?;
        let prev_left_at = thread.segments.last().and_then(|s| s.left_at_count);
        chats.hub.set_model(&id, src, &validated.model)?;
        let next_segment = Segment {
            tool: Tool::Hub,
            chat_id: id.clone(),
            model: validated.model,
            model_label: validated.label,
            source: validated.source,
            engine: validated.engine,
            effort: None,
            carry: Some(SwitchCarry::Full),
            handoff_text: None,
            handoff_tokens: Some(raw_tokens),
            is_switch_back: false,
            is_reset: false,
            started_ms: now,
            start_index: current_raw_len,
            left_at_count: None,
        };
        if let Err(e) = chats
            .threads
            .commit_switch(&thread.id, current_raw_len, next_segment)
        {
            let _ = chats.hub.set_model(&id, &prev_hub.source, &prev_hub.model);
            return Err(e);
        }
        let run_id = match reply_hub(app, chats, runs, &id, prompt, Some(pending_guard)) {
            Ok(rid) => rid,
            Err(e) => {
                let _ = chats.hub.set_model(&id, &prev_hub.source, &prev_hub.model);
                let _ = chats
                    .threads
                    .rollback_last_switch(&thread.id, now, prev_left_at);
                return Err(e);
            }
        };
        chats.list();
        let _ = app.emit("chats-changed", ());
        Ok(SwitchChatResult {
            run_id,
            thread_id: thread.id,
            active_tool: Tool::Hub,
            active_id: Some(id),
            active_via,
        })
    }

    /// Full history on the same CLI tool (Claude Code or Codex): its session resumes in place.
    fn in_place_cli(
        self,
        pending_guard: &mut PendingRunGuard<'_>,
    ) -> Result<SwitchChatResult, String> {
        use super::threads::Segment;
        use crate::store::model::SwitchCarry;
        let SwitchRequest {
            app,
            chats,
            runs,
            tool,
            id,
            thread,
            validated,
            prompt,
            mode,
            folder,
            now,
            current_raw_len,
            active_via,
            ..
        } = self;
        let collected = chats.collect_thread_messages(tool, &id)?;
        let raw_tokens: u64 = collected
            .messages
            .iter()
            .map(|m| super::handoff::estimate_tokens(&m.text))
            .sum();
        let (cmd, parser, backend_update) = build_resume_switch_cmd(
            app,
            chats,
            tool,
            &id,
            &validated.model,
            validated.source.as_deref(),
            validated.effort,
            folder.as_deref(),
            &prompt,
            mode,
        )?;
        let next_segment = Segment {
            tool,
            chat_id: id.clone(),
            model: validated.model,
            model_label: validated.label,
            source: validated.source,
            engine: validated.engine,
            effort: validated.effort,
            carry: Some(SwitchCarry::Full),
            handoff_text: None,
            handoff_tokens: Some(raw_tokens),
            is_switch_back: false,
            is_reset: false,
            started_ms: now,
            start_index: current_raw_len,
            left_at_count: None,
        };
        let local = backend_update.backend();
        let run_id = launch_with_reservation(
            app,
            runs,
            Some(pending_guard),
            tool,
            id.clone(),
            Launch::SwitchResume {
                backend_update,
                switch: PendingSwitch {
                    thread_id: thread.id.clone(),
                    left_at_count: current_raw_len,
                    next_segment,
                },
            },
            RunMeta {
                prompt,
                mode,
                from: Some((tool, id.clone())),
            },
            cli_start(app, tool, cmd, parser, mode, Some(id.clone()), local, None),
        )?;
        Ok(SwitchChatResult {
            run_id,
            thread_id: thread.id,
            active_tool: tool,
            active_id: Some(id),
            active_via,
        })
    }

    /// Everything else (a handoff, a reset, or another tool): a new session, seeded with what the
    /// chat was about.
    fn new_session(
        self,
        pending_guard: &mut PendingRunGuard<'_>,
    ) -> Result<SwitchChatResult, String> {
        use crate::store::model::SwitchCarry;
        let seed = match self.carry {
            SwitchCarry::Handoff => build_handoff_seed(
                self.app,
                self.chats,
                self.tool,
                &self.id,
                &self.thread,
                self.window,
            ),
            SwitchCarry::Full => {
                let collected = self.chats.collect_thread_messages(self.tool, &self.id)?;
                let budget = super::handoff::full_history_budget_chars(self.window);
                super::handoff::render_full_history(&collected.messages, budget)
            }
        };
        if self.validated.tool == Tool::Hub {
            self.new_hub_session(pending_guard, seed)
        } else {
            self.new_cli_session(pending_guard, seed)
        }
    }

    /// `new_session` in a new Hub chat.
    fn new_hub_session(
        self,
        pending_guard: &mut PendingRunGuard<'_>,
        seed: String,
    ) -> Result<SwitchChatResult, String> {
        use super::threads::Segment;
        let SwitchRequest {
            app,
            chats,
            runs,
            tool,
            id,
            thread,
            validated,
            carry,
            prompt,
            mode,
            is_reset,
            folder,
            now,
            current_raw_len,
            active_via,
            ..
        } = self;
        let tokens_est = super::handoff::estimate_tokens(&seed);
        let wrapped = super::handoff::wrap_seeded_prompt(&seed, &prompt);
        let src = validated
            .source
            .as_deref()
            .ok_or("Pick a model from the list.")?;
        let hub_folder = plan_new_plain(
            &chats.roots,
            &validated.local_sources,
            src,
            &validated.model,
            folder.as_deref(),
        )?;
        let provider = plain_provider(src, Arc::new(WindowsCredentialStore))?;
        let hub_chat = chats
            .hub
            .create(hub_folder, src, &validated.model, &wrapped)?;
        let next_segment = Segment {
            tool: Tool::Hub,
            chat_id: hub_chat.id.clone(),
            model: validated.model.clone(),
            model_label: validated.label,
            source: validated.source.clone(),
            engine: validated.engine,
            effort: None,
            carry: Some(carry),
            handoff_text: Some(seed),
            handoff_tokens: Some(tokens_est),
            is_switch_back: false,
            is_reset,
            started_ms: now,
            start_index: 0,
            left_at_count: None,
        };
        let hub_run = HubRun {
            id: hub_chat.id.clone(),
            source: src.to_string(),
            model: validated.model,
        };
        let run_model = hub_run.model.clone();
        let active_id = hub_chat.id.clone();
        let prev_left_at = thread.segments.last().and_then(|s| s.left_at_count);
        if let Err(e) = chats
            .threads
            .commit_switch(&thread.id, current_raw_len, next_segment)
        {
            chats.hub.delete_unstarted(&active_id);
            return Err(e);
        }
        let run_id = match launch_with_reservation(
            app,
            runs,
            Some(pending_guard),
            Tool::Hub,
            hub_chat.id,
            Launch::HubNew(hub_run),
            RunMeta {
                prompt,
                mode,
                from: Some((tool, id.clone())),
            },
            |_: &str| {
                Ok(provider.start(TaskRequest {
                    prompt: wrapped,
                    model: run_model,
                    history: Vec::new(),
                }))
            },
        ) {
            Ok(rid) => rid,
            Err(e) => {
                chats.hub.delete_unstarted(&active_id);
                let _ = chats
                    .threads
                    .rollback_last_switch(&thread.id, now, prev_left_at);
                return Err(e);
            }
        };
        // The switch started a new Hub session, so end the old session's background workers now
        // that launch succeeded (T-127; a failed switch keeps them alive).
        runs.stop_background_of(tool, &id);
        chats.list();
        let _ = app.emit("chats-changed", ());
        Ok(SwitchChatResult {
            run_id,
            thread_id: thread.id,
            active_tool: Tool::Hub,
            active_id: Some(active_id),
            active_via,
        })
    }

    /// `new_session` in a new session of a CLI tool.
    fn new_cli_session(
        self,
        pending_guard: &mut PendingRunGuard<'_>,
        seed: String,
    ) -> Result<SwitchChatResult, String> {
        use super::threads::Segment;
        let SwitchRequest {
            app,
            chats,
            runs,
            tool,
            id,
            thread,
            validated,
            carry,
            prompt,
            mode,
            is_reset,
            folder,
            now,
            current_raw_len,
            active_via,
            ..
        } = self;
        let tokens_est = super::handoff::estimate_tokens(&seed);
        let wrapped = super::handoff::wrap_seeded_prompt(&seed, &prompt);
        let (cmd, parser, backend) = if let Some(src) = validated.source.as_deref() {
            let (mut cmd, parser, backend) = plan_new_local(
                &chats.roots,
                find_claude(&chats.roots.home),
                &validated.local_sources,
                src,
                &validated.model,
                validated.engine.unwrap_or(Engine::ClaudeCode),
                folder.as_deref(),
                &wrapped,
                mode,
                &WindowsCredentialStore,
            )?;
            // The new session continues this conversation, so it gets what is left of its cap.
            if backend.source == "anthropic" {
                add_budget(app, &mut cmd, tool, &id);
            }
            (cmd, parser, Some(backend))
        } else if validated.tool == Tool::Codex {
            let (cmd, parser) = plan_new_codex(
                &chats.roots,
                &WindowsCredentialStore,
                &validated.codex_models,
                &validated.model,
                validated.effort,
                folder.as_deref(),
                &wrapped,
                mode,
            )?;
            (cmd, parser, None)
        } else {
            let (cmd, parser) = plan_new(
                &chats.roots,
                find_claude(&chats.roots.home),
                &validated.agy_models,
                validated.tool,
                &validated.model,
                validated.effort,
                folder.as_deref(),
                &wrapped,
                mode,
            )?;
            (cmd, parser, None)
        };

        let next_segment = Segment {
            tool: validated.tool,
            chat_id: String::new(),
            model: validated.model,
            model_label: validated.label,
            source: validated.source,
            engine: validated.engine,
            effort: validated.effort,
            carry: Some(carry),
            handoff_text: Some(seed),
            handoff_tokens: Some(tokens_est),
            is_switch_back: false,
            is_reset,
            started_ms: now,
            start_index: 0,
            left_at_count: None,
        };
        let budget_ids = if is_reset {
            Vec::new()
        } else {
            subagent_budget_ids_for_thread(&thread)
        };
        // The conversation keeps its team across a model switch and a reset.
        let team = chat_team(app, tool, &id);
        let local = backend.clone();
        let run_id = launch_with_reservation(
            app,
            runs,
            Some(pending_guard),
            validated.tool,
            String::new(),
            Launch::SwitchNew {
                backend,
                switch: PendingSwitch {
                    thread_id: thread.id.clone(),
                    left_at_count: current_raw_len,
                    next_segment,
                },
            },
            RunMeta {
                prompt,
                mode,
                from: Some((tool, id.clone())),
            },
            cli_start_with_budget(
                app,
                validated.tool,
                cmd,
                parser,
                mode,
                None,
                local,
                budget_ids,
                team,
            ),
        )?;
        // The switch started a new CLI session, so end the old session's background workers now
        // that launch succeeded (T-127; a failed switch keeps them alive).
        runs.stop_background_of(tool, &id);
        Ok(SwitchChatResult {
            run_id,
            thread_id: thread.id,
            active_tool: validated.tool,
            active_id: None,
            active_via,
        })
    }
}

struct ValidatedTarget {
    tool: Tool,
    model: String,
    label: String,
    source: Option<String>,
    engine: Option<Engine>,
    effort: Option<Effort>,
    local_sources: Vec<LocalSource>,
    agy_models: Vec<ModelFamily>,
    /// Codex's model list when the target is a Codex model (T-108).
    codex_models: Vec<ModelFamily>,
}

fn resolve_target_preview(
    target: &SwitchTarget,
) -> Result<(Tool, Option<String>, String, Option<Effort>), String> {
    if !valid_model(&target.model) {
        return Err("Pick a valid model from the list.".into());
    }
    if let Some(src) = target.source.as_deref() {
        let tool = Engine::of_target(target).tool();
        return Ok((tool, Some(src.to_string()), target.model.clone(), None));
    }
    Ok((target.tool, None, target.model.clone(), target.effort))
}

pub(crate) fn current_model_tuple(
    chats: &ChatsState,
    summary: &ChatSummary,
    thread: Option<&super::threads::Thread>,
) -> (Tool, Option<String>, String, Option<Effort>, String) {
    if let Some(seg) = thread.and_then(|t| t.segments.last()) {
        return (
            seg.tool,
            seg.source.clone(),
            seg.model.clone(),
            seg.effort,
            seg.model_label.clone(),
        );
    }
    let (_, raw_model) = chats
        .read_raw_messages(summary.tool, &summary.id)
        .unwrap_or((Vec::new(), None));
    let initial = super::handoff::build_initial_segment(chats, summary, raw_model.as_deref());
    (
        initial.tool,
        initial.source,
        initial.model,
        initial.effort,
        initial.model_label,
    )
}

fn validate_switch_target(
    chats: &ChatsState,
    runs: &ChatRuns,
    target: &SwitchTarget,
) -> Result<ValidatedTarget, String> {
    if let Some(src) = target.source.as_deref() {
        let engine = Engine::of_target(target);
        if target.tool == Tool::Hub && engine != Engine::Plain {
            return Err("Hub chats only run in Plain mode.".into());
        }
        if !matches!(target.tool, Tool::ClaudeCode | Tool::Hub)
            && !(target.tool == Tool::Codex && engine == Engine::Codex)
        {
            return Err("Pick a valid model from the list.".into());
        }
        let sources = current_local_sources(&chats.roots, Some(src));
        check_local(&sources, src, &target.model, engine)?;
        if engine == Engine::ClaudeCode && find_claude(&chats.roots.home).is_none() {
            return Err(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH)."
                    .into(),
            );
        }
        let effective_tool = engine.tool();
        let label = ChatBackend {
            source: src.to_string(),
            model: target.model.clone(),
        }
        .label();
        return Ok(ValidatedTarget {
            tool: effective_tool,
            model: target.model.clone(),
            label,
            source: Some(src.to_string()),
            engine: Some(engine),
            effort: None,
            local_sources: sources,
            agy_models: Vec::new(),
            codex_models: Vec::new(),
        });
    }

    match target.tool {
        Tool::ClaudeCode => {
            if !claude_models::is_offered(&target.model) {
                return Err("Pick a Claude Code model from the list.".into());
            }
            if target.engine.is_some_and(|e| e != Engine::ClaudeCode) {
                return Err("Claude Code models run through Claude Code.".into());
            }
            if find_claude(&chats.roots.home).is_none() {
                return Err(
                    "Claude Code isn't installed where the hub can find it (claude.exe on PATH)."
                        .into(),
                );
            }
            Ok(ValidatedTarget {
                tool: Tool::ClaudeCode,
                model: target.model.clone(),
                label: claude_models::label(&target.model),
                source: None,
                engine: None,
                effort: target.effort,
                local_sources: Vec::new(),
                agy_models: Vec::new(),
                codex_models: Vec::new(),
            })
        }
        Tool::Antigravity => {
            if !chats.roots.agy_exe().is_file() {
                return Err(
                    "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                );
            }
            let agy = agy_models(&chats.roots, runs, false)?;
            let family = agy
                .iter()
                .find(|f| f.id == target.model)
                .ok_or("Pick an Antigravity model from the list.")?;
            let _ = family
                .model_id(target.effort)
                .ok_or("Pick a thinking level this model offers.")?;
            let label = match target.effort {
                Some(e) => {
                    let mut w = e.word().to_string();
                    if let Some(first) = w.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    format!("{} ({w})", family.label)
                }
                None => family.label.clone(),
            };
            Ok(ValidatedTarget {
                tool: Tool::Antigravity,
                model: target.model.clone(),
                label,
                source: None,
                engine: None,
                effort: target.effort,
                local_sources: Vec::new(),
                agy_models: agy,
                codex_models: Vec::new(),
            })
        }
        Tool::Codex => {
            if target.engine.is_some_and(|e| e != Engine::ClaudeCode) {
                return Err("Codex models run through Codex.".into());
            }
            let models = codex_models(runs, false)?;
            let family = models
                .iter()
                .find(|f| f.id == target.model)
                .ok_or("Pick a Codex model from the list.")?;
            if target.effort.is_some_and(|e| !family.efforts.contains(&e)) {
                return Err("Pick a thinking level this model offers.".into());
            }
            Ok(ValidatedTarget {
                tool: Tool::Codex,
                model: target.model.clone(),
                label: family.label.clone(),
                source: None,
                engine: None,
                effort: target.effort,
                local_sources: Vec::new(),
                agy_models: Vec::new(),
                codex_models: models.clone(),
            })
        }
        _ => Err("Switching to this tool isn't supported.".into()),
    }
}

struct SwitchBackMatch {
    chat_id: String,
}

fn find_switch_back_candidate(
    chats: &ChatsState,
    thread: &super::threads::Thread,
    target_tool: Tool,
    target_model: &str,
    target_source: Option<&str>,
    target_effort: Option<Effort>,
) -> Option<SwitchBackMatch> {
    if thread.segments.len() < 2
        || !matches!(
            target_tool,
            Tool::ClaudeCode | Tool::Antigravity | Tool::Codex
        )
    {
        return None;
    }
    let active = thread.segments.last()?;
    for seg in thread.segments[..thread.segments.len() - 1].iter().rev() {
        if seg.tool != target_tool || seg.chat_id == active.chat_id {
            continue;
        }
        if seg.model != target_model || seg.source.as_deref() != target_source {
            continue;
        }
        if target_tool == Tool::Antigravity && seg.effort != target_effort {
            continue;
        }
        if !super::can_continue(&chats.roots, seg.tool, &seg.chat_id) {
            continue;
        }
        if seg.tool == Tool::ClaudeCode && chats.claude_path(&seg.chat_id).is_none() {
            continue;
        }
        if seg.tool == Tool::Codex
            && super::codex::find_file(&super::codex_sessions(&chats.roots), &seg.chat_id).is_none()
        {
            continue;
        }
        return Some(SwitchBackMatch {
            chat_id: seg.chat_id.clone(),
        });
    }
    None
}

fn collect_switch_back_delta(
    chats: &ChatsState,
    thread: &super::threads::Thread,
    target_tool: Tool,
    target_chat_id: &str,
) -> Vec<super::model::Message> {
    let Some(last_idx) = thread
        .segments
        .iter()
        .rposition(|s| s.tool == target_tool && s.chat_id == target_chat_id)
    else {
        return Vec::new();
    };
    let mut delta = Vec::new();
    for seg in &thread.segments[last_idx + 1..] {
        let Ok((raw, _)) = chats.read_raw_messages(seg.tool, &seg.chat_id) else {
            continue;
        };
        // Segment positions skip `Thinking` messages (T-062).
        let (start, end) = super::segment_range(&raw, seg.start_index, seg.left_at_count);
        for m in &raw[start..end] {
            if !matches!(
                m.role,
                super::model::Role::User | super::model::Role::Assistant
            ) {
                continue;
            }
            let txt = if m.role == super::model::Role::User {
                super::handoff::strip_seeded_prompt(&m.text).trim()
            } else {
                m.text.trim()
            };
            if !txt.is_empty() {
                delta.push(super::model::Message::new(m.role, txt));
            }
        }
    }
    delta
}

fn active_segment_messages(
    chats: &ChatsState,
    tool: Tool,
    id: &str,
    thread: Option<&super::threads::Thread>,
    collected: &super::CollectedMessages,
) -> Vec<super::model::Message> {
    let Some(last) = thread.and_then(|t| t.segments.last()) else {
        return collected.messages.clone();
    };
    let Ok((raw, _)) = chats.read_raw_messages(last.tool, &last.chat_id) else {
        return if last.tool == tool && last.chat_id == id {
            collected.messages.clone()
        } else {
            Vec::new()
        };
    };
    active_messages_from_raw(&raw, last)
}

/// Clean `User`/`Assistant` turns of `last`'s own slice of its session. Called by
/// `active_segment_messages` and `get_chat_context` (which already holds the parsed session).
fn active_messages_from_raw(
    raw: &[super::model::Message],
    last: &super::threads::Segment,
) -> Vec<super::model::Message> {
    // Segment positions skip `Thinking` messages (T-062).
    let (start, end) = super::segment_range(raw, last.start_index, last.left_at_count);
    if start >= end {
        return Vec::new();
    }
    let mut out = Vec::new();
    super::push_clean_user_assistant(&raw[start..end], &mut out);
    out
}

fn detect_chat_handoff_file(
    summary: &ChatSummary,
    thread: Option<&super::threads::Thread>,
    active_msgs: &[super::model::Message],
) -> Option<super::handoff::DetectedHandoffFile> {
    let folder = summary
        .folder
        .as_deref()
        .or_else(|| thread.and_then(|t| t.folder.as_deref()));
    let min_mtime = thread.and_then(|t| {
        (t.segments.len() > 1)
            .then(|| t.segments.last().map(|s| s.started_ms))
            .flatten()
    });
    super::handoff::find_recent_handoff_file(folder, active_msgs, summary.updated_ms, min_mtime)
}

fn resolve_handoff_preview(
    summary: &ChatSummary,
    thread: Option<&super::threads::Thread>,
    collected: &super::CollectedMessages,
    active_msgs: &[super::model::Message],
    window: u64,
) -> (String, Option<super::handoff::DetectedHandoffFile>) {
    if let Some(file) = detect_chat_handoff_file(summary, thread, active_msgs) {
        let text = super::handoff::render_handoff_from_file(
            &file,
            super::handoff::handoff_file_budget_chars(window),
        );
        return (text, Some(file));
    }
    let existing = thread.and_then(|t| t.handoff.as_ref());
    let text = super::handoff::render_handoff(
        existing.map(|h| h.text.as_str()),
        &collected.first_request,
        &collected.messages,
        super::handoff::handoff_budget_chars(window),
    );
    (text, None)
}

fn build_handoff_seed(
    app: &AppHandle,
    chats: &ChatsState,
    tool: Tool,
    id: &str,
    thread: &super::threads::Thread,
    window: u64,
) -> String {
    let collected = chats
        .collect_thread_messages(tool, id)
        .unwrap_or(super::CollectedMessages {
            messages: Vec::new(),
            first_request: String::new(),
            total_chars: 0,
            incomplete: true,
        });
    if let Some(summary) = chats.summary(tool, id) {
        let active_msgs = active_segment_messages(chats, tool, id, Some(thread), &collected);
        if let Some(file) = detect_chat_handoff_file(&summary, Some(thread), &active_msgs) {
            return super::handoff::render_handoff_from_file(
                &file,
                super::handoff::handoff_file_budget_chars(window),
            );
        }
    } else if let Some(file) = super::handoff::find_recent_handoff_file(
        thread.folder.as_deref(),
        &collected.messages,
        // No chat summary to give a last-activity time: only files written in the last few
        // minutes (or explicitly mentioned within a day) count.
        crate::usage::now_ms(),
        None,
    ) {
        return super::handoff::render_handoff_from_file(
            &file,
            super::handoff::handoff_file_budget_chars(window),
        );
    }
    let covered_chars = thread.handoff.as_ref().map_or(0, |h| h.covers_chars);
    let covered_count = thread.handoff.as_ref().map_or(0, |h| h.covers_count);
    let delta_turns = super::handoff::delta_turn_count(&collected.messages, covered_count);
    if super::handoff::should_refresh_handoff(collected.total_chars, covered_chars, delta_turns) {
        let _ = chats.handoffs.run_and_wait(
            app.clone(),
            tool,
            id.to_string(),
            Some(thread.id.clone()),
            false,
            super::handoff::SWITCH_WAIT_TIMEOUT,
        );
    }
    let fresh_thread = chats.threads.get(&thread.id);
    let summary = fresh_thread
        .as_ref()
        .and_then(|t| t.handoff.as_ref())
        .or(thread.handoff.as_ref())
        .map(|h| h.text.as_str());
    let budget = super::handoff::handoff_budget_chars(window);
    super::handoff::render_handoff(
        summary,
        &collected.first_request,
        &collected.messages,
        budget,
    )
}

#[allow(clippy::too_many_arguments)]
fn build_resume_switch_cmd(
    app: &AppHandle,
    chats: &ChatsState,
    tool: Tool,
    session_id: &str,
    model: &str,
    source: Option<&str>,
    effort: Option<Effort>,
    folder: Option<&str>,
    prompt: &str,
    mode: PermissionMode,
) -> Result<(CliCommand, LineParser, BackendUpdate), String> {
    let folder_buf = folder.map(PathBuf::from).filter(|p| p.is_dir());
    // A chat whose folder was deleted must not fall back to the home folder like a chat that
    // never had one: Codex refuses it here as `plan_run` does for a plain reply.
    if tool == Tool::Codex && folder.is_some() && folder_buf.is_none() {
        return Err(
            "This chat's folder is gone, and Codex can only continue a chat from its own folder."
                .into(),
        );
    }
    match tool {
        Tool::ClaudeCode => {
            let cwd = folder_buf
                .or_else(|| Some(chats.roots.home.clone()).filter(|p| p.is_dir()))
                .ok_or("This chat's folder is gone, and Claude Code can only continue a chat from its own folder.")?;
            let exe = find_claude(&chats.roots.home).ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            // Continue the session's task list so resumed TaskUpdate ids line up (T-048).
            let board =
                crate::providers::tasks::find_claude_session(&chats.roots.home, &cwd, session_id)
                    .map(|p| crate::providers::tasks::TaskBoard::from_session(&p))
                    .unwrap_or_default();
            let mut cmd = claude_cli::command(exe, session_id, cwd, prompt, mode);
            claude_cli::add_chat_tools(&mut cmd);
            cmd.args.extend(["--model".into(), model.into()]);
            let update = if let Some(src) = source {
                let b_enum = Backend::from_source(src)
                    .filter(|_| valid_model(model))
                    .ok_or("This chat's model settings can't be read.")?;
                claude_backend::apply(&mut cmd, b_enum, &WindowsCredentialStore, Some(model))?;
                if src == "anthropic" {
                    add_budget(app, &mut cmd, tool, session_id);
                }
                BackendUpdate::Set(ChatBackend {
                    source: src.to_string(),
                    model: model.to_string(),
                })
            } else {
                if let Some(e) = effort {
                    cmd.args.extend(["--effort".into(), e.word().into()]);
                }
                claude_cli::apply_fast_mode(&mut cmd);
                BackendUpdate::Remove
            };
            let mut parser = claude_cli::Parser::with_tasks(board);
            Ok((cmd, Box::new(move |l: &str| parser.line(l)), update))
        }
        Tool::Antigravity => {
            let exe = chats.roots.agy_exe();
            if !exe.is_file() {
                return Err(
                    "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                );
            }
            let cwd = folder_buf.unwrap_or_else(|| chats.roots.home.clone());
            // The segment's model and level, else the one the conversation last ran on:
            // `session/resume` alone would take the default model (T-110).
            let picked = agy_models(&chats.roots, &app.state::<ChatRuns>(), false)
                .ok()
                .and_then(|m| m.into_iter().find(|f| f.id == model))
                .and_then(|f| f.model_id(effort));
            let model_id = picked.or_else(|| {
                super::agy_conversation_file(&chats.roots, session_id)
                    .and_then(|p| antigravity_acp::last_model(&p))
            });
            let mut parser = antigravity_acp::Parser::new(
                antigravity_acp::Open::Resume {
                    session_id: session_id.to_string(),
                },
                &cwd,
                model_id,
                mode,
                prompt,
            )
            .with_conversations(chats.roots.agy_cli_conversations());
            // The browser tools reach `agy` through the folder's workspace config for this reply (T-067).
            let browser_guard = crate::browser::agy::guard(&cwd);
            Ok((
                antigravity_acp::command(exe, cwd, mode),
                Box::new(move |l: &str| {
                    let _ = &browser_guard;
                    parser.line(l)
                }),
                BackendUpdate::Keep,
            ))
        }
        Tool::Codex => {
            // The model and level of this reply go on the command; the sandbox follows `mode`.
            // A chat with no folder resumes read-only in the home folder, as `plan_run` does.
            let cwd = match folder_buf {
                Some(f) => f,
                None if matches!(mode, PermissionMode::Ask | PermissionMode::Plan) => {
                    chats.roots.home.clone()
                }
                None => {
                    return Err(
                        "This Codex chat has no folder, so it can only continue in Ask or Plan mode."
                            .into(),
                    );
                }
            };
            if !valid_model(model) {
                return Err("Pick a Codex model from the list.".into());
            }
            codex_resume_switch(
                &chats.roots,
                &WindowsCredentialStore,
                cwd,
                prompt,
                session_id,
                model,
                source,
                effort,
                mode,
            )
        }
        _ => Err("Resuming this tool isn't supported.".into()),
    }
}

/// The Codex half of `build_resume_switch_cmd`: resumes `session_id` on `model`, through the API
/// router when `source` names it (T-193), and says which backend the chat then has.
#[allow(clippy::too_many_arguments)]
fn codex_resume_switch(
    roots: &Roots,
    store: &dyn CredentialStore,
    cwd: PathBuf,
    prompt: &str,
    session_id: &str,
    model: &str,
    source: Option<&str>,
    effort: Option<Effort>,
    mode: PermissionMode,
) -> Result<(CliCommand, LineParser, BackendUpdate), String> {
    let router = match source {
        None => None,
        Some(crate::routing::SOURCE) => Some(model),
        Some(_) => return Err("Only Central API models can run on Codex.".into()),
    };
    // The thread's running total so far is taken off what the turn ends with. Without the file
    // there is no total, and Codex couldn't resume it.
    let baseline = super::codex::find_file(&super::codex_sessions(roots), session_id)
        .map(|p| super::codex::resume_state(&p).1)
        .ok_or("This Codex chat's saved history can't be found, so it can't be continued.")?;
    let (cmd, parser) = codex_run(
        roots,
        store,
        cwd,
        prompt,
        Some(model),
        effort,
        mode,
        Some((session_id, baseline)),
        router,
    )?;
    let update = match router {
        Some(m) => BackendUpdate::Set(ChatBackend {
            source: crate::routing::SOURCE.into(),
            model: m.to_string(),
        }),
        None => BackendUpdate::Remove,
    };
    Ok((cmd, parser, update))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::codex_app_server::ROUTER_TOKEN_ENV;
    use crate::providers::credentials::MemoryCredentialStore;

    fn running(tool: Tool, chat_id: &str) -> Run {
        Run {
            tool,
            chat_id: chat_id.into(),
            ollama_model: None,
            cancel: None,
            cancel_requested: false,
        }
    }

    #[test]
    fn a_browser_call_belongs_to_its_runs_chat() {
        let runs = ChatRuns::default();
        runs.runs
            .lock()
            .unwrap()
            .insert("run-1".into(), running(Tool::ClaudeCode, "abc"));
        runs.runs
            .lock()
            .unwrap()
            .insert("run-2".into(), running(Tool::ClaudeCode, ""));
        // The key is the panel's chat key, `<tool>:<chat id>`.
        assert_eq!(
            runs.browser_owner(Some("run-1")).as_deref(),
            Some("claudeCode:abc")
        );
        // A new chat with no id yet, or an unknown run, is no chat.
        assert_eq!(runs.browser_owner(Some("run-2")), None);
        assert_eq!(runs.browser_owner(Some("run-9")), None);
        // A reply that ended but still runs background tasks keeps its chat.
        runs.track_background(
            "run-3",
            Tool::ClaudeCode,
            "def",
            Arc::new(Control::new(None)),
        );
        assert_eq!(
            runs.browser_owner(Some("run-3")).as_deref(),
            Some("claudeCode:def")
        );
        // Antigravity names no run: tied to a chat only while exactly one Antigravity reply runs.
        assert_eq!(runs.browser_owner(None), None);
        runs.runs
            .lock()
            .unwrap()
            .insert("run-4".into(), running(Tool::Antigravity, "g1"));
        assert_eq!(runs.browser_owner(None).as_deref(), Some("antigravity:g1"));
        runs.runs
            .lock()
            .unwrap()
            .insert("run-5".into(), running(Tool::Antigravity, "g2"));
        assert_eq!(runs.browser_owner(None), None);
    }

    /// `plan_run` for a chat with no Local · API model (shadows the glob import).
    fn plan_run(
        roots: &Roots,
        claude_exe: Option<PathBuf>,
        chat: &ChatSummary,
        prompt: &str,
        mode: PermissionMode,
    ) -> Result<(CliCommand, LineParser), String> {
        super::plan_run(
            roots,
            claude_exe,
            chat,
            prompt,
            mode,
            None,
            &MemoryCredentialStore::new(),
        )
    }

    fn ollama_source() -> LocalSource {
        LocalSource {
            id: "ollama".into(),
            label: "Ollama".into(),
            hint: "local".into(),
            models: vec![ModelFamily {
                id: "qwen38-27b-64k:latest".into(),
                label: "qwen38-27b-64k:latest".into(),
                efforts: Vec::new(),
                group: None,
            }],
            note: None,
            engines: vec![Engine::ClaudeCode, Engine::Plain],
            tools_note: None,
            model_details: Default::default(),
        }
    }

    #[test]
    fn local_chats_check_source_model_and_engine() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let exe = Some(PathBuf::from("claude.exe"));
        let store = MemoryCredentialStore::new();
        let sources = vec![ollama_source()];
        let plan = |source: &str, model: &str, engine| {
            plan_new_local(
                &roots,
                exe.clone(),
                &sources,
                source,
                model,
                engine,
                None,
                "hi",
                PermissionMode::AcceptEdits,
                &store,
            )
        };
        let err =
            |r: Result<(CliCommand, LineParser, ChatBackend), String>| r.err().unwrap_or_default();
        assert!(err(plan("openai", "gpt-5.2", Engine::ClaudeCode)).contains("Pick a model"));
        assert!(
            err(plan(
                "ollama",
                "--dangerously-skip-permissions",
                Engine::ClaudeCode
            ))
            .contains("doesn't list")
        );
        assert!(err(plan("ollama", "qwen38-27b-64k:latest", Engine::Plain)).contains("Plain chat"));
        let (cmd, _, backend) =
            plan("ollama", "qwen38-27b-64k:latest", Engine::ClaudeCode).unwrap();
        assert_eq!(backend.model, "qwen38-27b-64k:latest");
        assert!(
            cmd.args
                .windows(2)
                .any(|w| w[0] == "--model" && w[1] == "qwen38-27b-64k:latest")
        );
        // Through the hub's shaping relay (T-040), not straight to Ollama's port.
        assert!(cmd.env.iter().any(|(k, v)| k == "ANTHROPIC_BASE_URL"
            && v.starts_with("http://127.0.0.1:")
            && !v.contains("11434")));
        assert!(cmd.env_remove.contains(&"ANTHROPIC_API_KEY"));
        // A source that's down says why.
        let mut down = ollama_source();
        down.models.clear();
        down.note = Some("Ollama isn't running.".into());
        let r = plan_new_local(
            &roots,
            exe.clone(),
            &[down],
            "ollama",
            "qwen38-27b-64k:latest",
            Engine::ClaudeCode,
            None,
            "hi",
            PermissionMode::AcceptEdits,
            &store,
        );
        assert_eq!(err(r), "Ollama: Ollama isn't running.");
    }

    #[test]
    fn a_local_chat_resumes_on_the_same_model() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let c = chat(Tool::ClaudeCode, Some(home.path()));
        let b = ChatBackend {
            source: "ollama".into(),
            model: "qwen38-27b-64k:latest".into(),
        };
        let store = MemoryCredentialStore::new();
        let run = |b: Option<&ChatBackend>| {
            super::plan_run(
                &roots,
                Some(PathBuf::from("claude.exe")),
                &c,
                "hi",
                PermissionMode::AcceptEdits,
                b,
                &store,
            )
            .map(|(cmd, _)| cmd)
        };
        let cmd = run(Some(&b)).unwrap();
        assert!(cmd.args.iter().any(|a| a == "--resume"));
        assert!(
            cmd.args
                .windows(2)
                .any(|w| w[0] == "--model" && w[1] == "qwen38-27b-64k:latest")
        );
        assert!(
            cmd.env
                .iter()
                .any(|(k, _)| k == "ANTHROPIC_SMALL_FAST_MODEL")
        );
        let plain = run(None).unwrap();
        assert!(plain.env.is_empty() && !plain.args.iter().any(|a| a == "--model"));
        let bad = ChatBackend {
            source: "ollama".into(),
            model: "-p".into(),
        };
        assert!(
            run(Some(&bad)).is_err(),
            "a model that looks like a flag is refused"
        );
    }

    const CODEX_ID: &str = "01a27714-6d11-72b2-a874-f5765c5ebdd6";

    /// Saves a session file for the Codex chat `CODEX_ID`, so it can be continued. False when
    /// `CODEX_HOME` points at a real Codex home, which a test never writes.
    fn codex_session(roots: &Roots) -> bool {
        if std::env::var_os("CODEX_HOME").is_some() {
            return false;
        }
        let dir = crate::chats::codex_sessions(roots)
            .join("2026")
            .join("12")
            .join("27");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(format!("rollout-2026-12-27T10-00-00-{CODEX_ID}.jsonl")),
            "{}",
        )
        .unwrap();
        true
    }

    /// Checks that a Codex run carries a live relay token nowhere in its arguments, and that
    /// the lease `process::start` takes from its environment revokes it.
    fn take_router_token(cmd: &CliCommand) {
        let (_, token) = cmd
            .env
            .iter()
            .find(|(k, _)| k == ROUTER_TOKEN_ENV)
            .expect("the relay's token");
        assert!(!cmd.args.iter().any(|a| a.to_string_lossy().contains(token)));
        drop(crate::routing::lease_for_env(&cmd.env).expect("a live token"));
        assert!(crate::routing::lease_for_env(&cmd.env).is_none(), "revoked");
    }

    fn keyed_store() -> MemoryCredentialStore {
        let store = MemoryCredentialStore::new();
        crate::providers::credentials::save_provider_key(&store, "openai", "sk-test-0000000000")
            .unwrap();
        store
    }

    #[test]
    fn the_router_offers_codex_only_when_it_is_installed() {
        assert_eq!(
            router_source(&[], true).engines,
            [Engine::ClaudeCode, Engine::Plain, Engine::Codex]
        );
        assert_eq!(
            router_source(&[], false).engines,
            [Engine::ClaudeCode, Engine::Plain]
        );
    }

    #[test]
    fn a_new_router_chat_runs_on_codex_without_a_sign_in() {
        crate::routing::init_for_test();
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let mut source = ollama_source();
        source.id = "router".into();
        source.models[0].id = "groq/llama".into();
        source.engines.push(Engine::Codex);
        let mut ollama = ollama_source();
        ollama.engines.push(Engine::Codex);
        let sources = [source, ollama];
        let plan = |source: &str, model: &str, folder: Option<&str>| {
            plan_new_local(
                &roots,
                None,
                &sources,
                source,
                model,
                Engine::Codex,
                folder,
                "hi",
                PermissionMode::AcceptEdits,
                &MemoryCredentialStore::new(),
            )
        };
        // No Claude Code, Codex sign-in or saved key is needed.
        let (cmd, _, backend) = plan("router", "groq/llama", None).unwrap();
        assert_eq!(backend.source, "router");
        assert_eq!(backend.model, "groq/llama");
        assert_eq!(cmd.cwd, home.path());
        take_router_token(&cmd);
        assert!(plan("router", "groq/llama", Some("relative")).is_err());
        assert!(plan("router", "-p", None).is_err());
        assert!(plan("ollama", "qwen38-27b-64k:latest", None).is_err());
    }

    #[test]
    fn a_codex_chat_replies_on_its_backend_and_without_one_as_before() {
        crate::routing::init_for_test();
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        if !codex_session(&roots) {
            return;
        }
        let mut c = chat(Tool::Codex, Some(home.path()));
        c.id = CODEX_ID.into();
        let store = keyed_store();
        let run = |b: Option<&ChatBackend>| {
            super::plan_run(
                &roots,
                None,
                &c,
                "hi",
                PermissionMode::AcceptEdits,
                b,
                &store,
            )
        };
        let backend = |source: &str| ChatBackend {
            source: source.into(),
            model: "groq/llama".into(),
        };
        let (cmd, mut parser) = run(Some(&backend("router"))).unwrap();
        // The thread resumes right after `initialize`: there is no sign-in step.
        let written: Vec<String> = parser(r#"{"id":1,"result":{}}"#)
            .into_iter()
            .filter_map(|e| match e {
                ProviderEvent::Write { line } => Some(line),
                _ => None,
            })
            .collect();
        let resume = &written[1];
        assert!(resume.contains("thread/resume"));
        assert!(resume.contains(r#""model":"groq/llama""#));
        assert!(resume.contains(r#""modelProvider":"central""#));
        take_router_token(&cmd);
        // Without a backend: the owner's own Codex, as before.
        let (cmd, _) = run(None).unwrap();
        assert!(cmd.env.is_empty() && cmd.env_remove.is_empty());
        assert!(
            !cmd.args
                .iter()
                .any(|a| a.to_string_lossy().contains("model_provider"))
        );
        assert!(run(Some(&backend("ollama"))).is_err());
    }

    #[test]
    fn switching_a_codex_chat_sets_or_removes_its_backend() {
        crate::routing::init_for_test();
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        if !codex_session(&roots) {
            return;
        }
        let store = keyed_store();
        let resume = |model: &str, source: Option<&str>| {
            codex_resume_switch(
                &roots,
                &store,
                home.path().to_path_buf(),
                "hi",
                CODEX_ID,
                model,
                source,
                None,
                PermissionMode::AcceptEdits,
            )
        };
        let (cmd, _, update) = resume("groq/llama", Some("router")).unwrap();
        assert_eq!(
            update.backend().map(|b| b.model).as_deref(),
            Some("groq/llama")
        );
        take_router_token(&cmd);
        let (cmd, _, update) = resume("gpt-6-luna", None).unwrap();
        assert!(matches!(update, BackendUpdate::Remove));
        assert!(cmd.env.is_empty());
        assert!(resume("m", Some("ollama")).is_err());
    }

    #[test]
    fn a_codex_thread_never_changes_provider_in_place() {
        use crate::store::model::SwitchCarry::{Full, Handoff};
        let codex = |carry, on, to| resumes_in_place(carry, Tool::Codex, Tool::Codex, on, to);
        assert!(codex(Full, true, true) && codex(Full, false, false));
        assert!(!codex(Full, true, false) && !codex(Full, false, true));
        assert!(!codex(Handoff, true, true));
        // Claude Code resumes in place across sources, as before.
        let claude = Tool::ClaudeCode;
        assert!(resumes_in_place(Full, claude, claude, false, true));

        for (tool, engine) in [(Tool::Codex, None), (Tool::ClaudeCode, Some(Engine::Codex))] {
            let target = SwitchTarget {
                tool,
                model: "groq/llama".into(),
                effort: None,
                source: Some("router".into()),
                engine,
            };
            assert_eq!(resolve_target_preview(&target).unwrap().0, Tool::Codex);
        }
    }

    #[test]
    fn a_router_run_on_codex_is_the_routers_quota() {
        let meter = chat_meter(Tool::Codex, Some("router"), "groq/llama".into());
        assert_eq!(meter.billing(), crate::usage::BillingKind::Quota);
        let meter = chat_meter(Tool::Codex, None, "gpt-6-luna".into());
        assert_eq!(meter.billing(), crate::usage::BillingKind::Plan);
    }

    #[test]
    fn an_antigravity_model_is_named_as_in_the_picker() {
        let runs = ChatRuns::default();
        // No list read yet: the name comes from the id.
        assert_eq!(
            agy_model_named(&runs, "gemini-4-neon-low"),
            (
                "gemini-4-neon".to_string(),
                Some(Effort::Low),
                "Gemini 4 Neon (Low)".to_string()
            )
        );
        assert_eq!(
            agy_model_named(&runs, "claude-opus-5-5-xhigh").1,
            Some(Effort::Xhigh)
        );
        assert_eq!(
            agy_model_named(&runs, "gemini-pro-orchestrator"),
            (
                "gemini-pro-orchestrator".to_string(),
                None,
                "Gemini Pro Orchestrator".to_string()
            )
        );
        assert_eq!(
            agy_model_named(&runs, "claude-sonnet-4-6").2,
            "Claude Sonnet 4.6"
        );
        assert_eq!(
            agy_model_named(&runs, "gemini-4-neon-xhigh").2,
            "Gemini 4 Neon (XHigh)",
            "as agy writes it"
        );
        assert_eq!(
            agy_model_named(&runs, "claude-sonnet-4-20250514").2,
            "Claude Sonnet 4 20250514",
            "a date isn't a version"
        );
        assert_eq!(
            agy_model_named(&runs, "claude-opus-5-5-high").2,
            "Claude Opus 5.5 (High)"
        );
        // With the list, its own labels win.
        *runs.agy_models.lock().unwrap() = Some((
            std::time::Instant::now(),
            vec![
                ModelFamily {
                    id: "gemini-4-neon".into(),
                    label: "Gemini 4 Neon".into(),
                    efforts: vec![Effort::Low, Effort::High],
                    group: None,
                },
                ModelFamily {
                    id: "gemini-pro-orchestrator".into(),
                    label: "Orchestrator (Carbon)".into(),
                    efforts: Vec::new(),
                    group: None,
                },
            ],
        ));
        assert_eq!(
            agy_model_named(&runs, "gemini-4-neon-high"),
            (
                "gemini-4-neon".to_string(),
                Some(Effort::High),
                "Gemini 4 Neon (High)".to_string()
            )
        );
        assert_eq!(
            agy_model_named(&runs, "gemini-pro-orchestrator").2,
            "Orchestrator (Carbon)"
        );
        assert_eq!(
            agy_model_named(&runs, "gemini-4-neon"),
            (
                "gemini-4-neon".to_string(),
                None,
                "Gemini 4 Neon".to_string()
            )
        );
    }

    #[test]
    fn new_chats_check_folder_and_model() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let dir = home.path().display().to_string();
        let exe = Some(PathBuf::from("claude.exe"));
        let mode = PermissionMode::default();
        let agy = vec![ModelFamily {
            id: "gemini-4-neon".into(),
            label: "Gemini 4 Neon".into(),
            efforts: vec![Effort::Low, Effort::High],
            group: None,
        }];
        let plan = |tool, model: &str, effort, folder: Option<&str>| {
            plan_new(
                &roots,
                exe.clone(),
                &agy,
                tool,
                model,
                effort,
                folder,
                "hi",
                mode,
            )
            .map(|(c, _)| c)
        };
        let err = |r: Result<CliCommand, String>| r.err().unwrap_or_default();
        assert!(err(plan(Tool::ClaudeCode, "opus", None, Some("relative"))).contains("folder"));
        let gone = format!("{dir}\\gone");
        assert!(err(plan(Tool::ClaudeCode, "opus", None, Some(&gone))).contains("folder"));
        assert!(
            err(plan(
                Tool::ClaudeCode,
                "--dangerously-skip-permissions",
                None,
                Some(&dir)
            ))
            .contains("model")
        );
        let c = plan(Tool::ClaudeCode, "sonnet", Some(Effort::Max), Some(&dir)).unwrap();
        assert_eq!(c.cwd, home.path());
        assert!(c.args.iter().any(|a| a == "sonnet") && c.args.iter().any(|a| a == "max"));
        let c_no_folder = plan(Tool::ClaudeCode, "sonnet", None, None).unwrap();
        assert_eq!(c_no_folder.cwd, home.path());
        assert!(
            err(plan(
                Tool::Antigravity,
                "gemini-4-neon",
                Some(Effort::Max),
                Some(&dir)
            ))
            .contains("thinking level")
        );
        assert!(
            err(plan(
                Tool::Antigravity,
                "gemini-9",
                Some(Effort::Low),
                Some(&dir)
            ))
            .contains("model")
        );
        let a = plan(
            Tool::Antigravity,
            "gemini-4-neon",
            Some(Effort::High),
            Some(&dir),
        )
        .unwrap();
        // `agy acp` (T-110): the model goes in as `session/set_model` (antigravity_acp tests).
        assert_eq!(a.args, vec!["acp"]);
        let a_no_folder =
            plan(Tool::Antigravity, "gemini-4-neon", Some(Effort::Low), None).unwrap();
        assert_eq!(a_no_folder.cwd, home.path());
        assert!(plan(Tool::Codex, "x", None, Some(&dir)).is_err());
    }

    #[test]
    fn local_sources_list_running_servers_and_keyed_apis_only() {
        use crate::providers::{ProviderKind, ProviderStatus};
        let status =
            |id: &str, available: bool, configured: bool, models: &[&str]| ProviderStatus {
                id: id.into(),
                label: id.into(),
                kind: ProviderKind::Local,
                available,
                configured,
                masked_key: None,
                detail: None,
                models: models.iter().map(|m| m.to_string()).collect(),
            };
        let statuses = vec![
            status("ollama", true, true, &["qwen38-27b-64k", "llama3.1:8b"]),
            status("strata", false, true, &[]),
            status("freellm", true, true, &[]),
            status("anthropic", true, true, &[]),
            status("openai", false, false, &[]),
        ];
        let s = local_sources(&statuses);
        let ids: Vec<&str> = s.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["ollama", "strata", "freellm", "anthropic", "openai"]);
        assert_eq!(s[0].models.len(), 2);
        assert!(s[0].note.is_none() && s[0].models[0].efforts.is_empty());
        assert_eq!(
            s[1].note.as_deref(),
            Some("Strata isn't serving a model. Start one in Strata.")
        );
        assert_eq!(s[2].note.as_deref(), Some("FreeLLMAPI has no models yet."));
        assert_eq!(s[3].models.len(), ANTHROPIC_API_MODELS.len());
        let mut live = statuses.clone();
        live[3].models = vec!["claude-next-9".into()];
        assert_eq!(local_sources(&live)[3].models[0].id, "claude-next-9");
        assert!(s[4].models.is_empty() && s[4].note.as_deref().unwrap().contains("No key"));
        assert_eq!(
            s[4].engines,
            [Engine::Plain],
            "OpenAI can't run Claude Code"
        );
        assert_eq!(
            s[0].engines,
            [Engine::ClaudeCode, Engine::Plain],
            "Ollama runs Claude Code through the T-040 relay"
        );
        assert!(s[0].tools_note.is_none() && s[4].tools_note.is_some());
        assert_eq!(s[1].engines, [Engine::ClaudeCode, Engine::Plain]);
        assert!(s[1].tools_note.is_none());
        // No status at all (the probe failed) reads as not installed / not running.
        let mut refused = statuses.clone();
        refused[2] = status("freellm", false, false, &[]);
        refused[2].detail = Some(crate::providers::freellm::NEEDS_TOKEN.into());
        assert!(
            local_sources(&refused)[2]
                .note
                .as_deref()
                .unwrap()
                .contains("access token")
        );
        let none = local_sources(&[]);
        assert_eq!(none[0].note.as_deref(), Some("Ollama isn't running."));
        assert_eq!(none[1].note.as_deref(), Some("Strata isn't installed."));
    }

    fn chat(tool: Tool, folder: Option<&Path>) -> ChatSummary {
        ChatSummary {
            tool,
            id: "0b5a-11".into(),
            title: "t".into(),
            folder: folder.map(|f| f.display().to_string()),
            updated_ms: 0,
            thread: None,
            group_tool: None,
        }
    }

    #[test]
    fn ids_that_could_be_flags_are_refused() {
        assert!(valid_id("514b165e-f40b-4605-974b-fb5e9f033001"));
        for bad in [
            "",
            "-p",
            "--resume",
            "a b",
            "a;b",
            "a\"b",
            "..\\x",
            &"a".repeat(101),
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    fn stored(role: StoredRole, text: &str) -> StoredMessage {
        StoredMessage::new(role, text)
    }

    #[test]
    fn history_keeps_the_newest_turns_within_the_budget() {
        let chat = [
            stored(StoredRole::User, "aaaa"),
            stored(StoredRole::Assistant, "bbbb"),
            stored(StoredRole::User, "cccc"),
            stored(StoredRole::Assistant, "dddd"),
        ];
        let texts = |h: Vec<ChatTurn>| -> Vec<String> { h.into_iter().map(|t| t.text).collect() };
        assert_eq!(
            texts(trim_history(&chat, 100)),
            ["aaaa", "bbbb", "cccc", "dddd"]
        );
        // 12 characters fit the newest three; the leading assistant turn is then dropped.
        assert_eq!(texts(trim_history(&chat, 12)), ["cccc", "dddd"]);
        // Only "dddd" fits in 7, and it is an assistant turn, so nothing is sent.
        assert_eq!(texts(trim_history(&chat, 7)), Vec::<String>::new());
        assert_eq!(trim_history(&chat, 0), Vec::new());
        assert_eq!(trim_history(&chat[2..], 8)[0].role, TurnRole::User);
    }

    #[test]
    fn a_long_last_turn_keeps_its_end_and_failed_replies_fold_into_the_prompt() {
        let long = "x".repeat(50) + "END";
        let chat = [
            stored(StoredRole::User, "question"),
            stored(StoredRole::Assistant, &long),
        ];
        // The newest turn alone is over the budget: its end is kept, not nothing.
        let h = trim_history(&[stored(StoredRole::User, &long)], 10);
        assert_eq!(h.len(), 1);
        assert!(h[0].text.ends_with("END") && h[0].text.chars().count() == 10);
        assert_eq!(
            trim_history(&chat, 10),
            Vec::new(),
            "a lone assistant end is dropped"
        );
        // A reply that failed leaves two owner turns in a row: they're joined, and the
        // unanswered one goes into the new prompt so turns alternate.
        let failed = [
            stored(StoredRole::User, "one"),
            stored(StoredRole::Assistant, "ok"),
            stored(StoredRole::User, "two"),
            stored(StoredRole::User, "three"),
        ];
        let h = trim_history(&failed, 1000);
        assert_eq!(h.len(), 3);
        assert_eq!(h[2].text, "two\n\nthree");
        let req = hub_request(h, "four".into(), "m".into());
        assert_eq!(req.history.len(), 2);
        assert_eq!(req.prompt, "two\n\nthree\n\nfour");
        assert!(!req.prompt.contains("<hub-note>"));
        assert_eq!(req.history.last().unwrap().role, TurnRole::Assistant);
        let on = plain_system_prompt(true);
        assert!(on.contains("language is `question`") && on.contains(next_prompt::INSTRUCTION));
        let off = plain_system_prompt(false);
        assert!(off.contains("language is `question`") && !off.contains("<next-prompt>"));
    }

    #[test]
    fn plain_chats_check_source_model_engine_and_folder() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let mut tools_only = ollama_source();
        tools_only.id = "strata".into();
        tools_only.engines = vec![Engine::ClaudeCode];
        let sources = vec![ollama_source(), tools_only];
        let plan = |source: &str, model: &str, folder: Option<&str>| {
            plan_new_plain(&roots, &sources, source, model, folder)
        };
        let m = "qwen38-27b-64k:latest";
        assert!(
            plan("openai", m, None)
                .unwrap_err()
                .contains("Pick a model")
        );
        assert!(
            plan("ollama", "--bad", None)
                .unwrap_err()
                .contains("doesn't list")
        );
        assert!(
            plan("strata", m, None)
                .unwrap_err()
                .contains("can't run this engine")
        );
        assert_eq!(plan("ollama", m, None).unwrap(), None);
        assert_eq!(plan("ollama", m, Some("  ")).unwrap(), None);
        assert!(
            plan("ollama", m, Some("C:\\no\\such\\folder"))
                .unwrap_err()
                .contains("folder")
        );
        let dir = home.path().to_string_lossy().into_owned();
        assert_eq!(plan("ollama", m, Some(&dir)).unwrap(), Some(dir));
    }

    #[test]
    fn each_source_gets_its_own_plain_provider() {
        let store = || -> Arc<dyn CredentialStore> { Arc::new(MemoryCredentialStore::new()) };
        for (source, name) in [
            ("ollama", "ollama"),
            ("anthropic", "anthropic"),
            ("openai", "openai"),
        ] {
            let p = plain_provider(source, store()).unwrap();
            assert!(
                p.name().to_ascii_lowercase().contains(name),
                "{source} -> {}",
                p.name()
            );
        }
        assert!(plain_provider("nope", store()).is_err());
        assert_eq!(
            plain_provider("freellm", store()).is_ok(),
            crate::providers::freellm::ENABLED
        );
    }

    #[test]
    fn claude_needs_its_folder_and_program() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let gone = home.path().join("gone");
        let exe = Some(PathBuf::from("claude.exe"));
        let mode = PermissionMode::default();
        let err = |r: Result<(CliCommand, LineParser), String>| r.err().unwrap_or_default();
        assert!(
            err(plan_run(
                &roots,
                exe.clone(),
                &chat(Tool::ClaudeCode, Some(&gone)),
                "hi",
                mode
            ))
            .contains("folder is gone")
        );
        assert!(
            err(plan_run(
                &roots,
                None,
                &chat(Tool::ClaudeCode, Some(home.path())),
                "hi",
                mode
            ))
            .contains("isn't installed")
        );
        let (cmd, _) = plan_run(
            &roots,
            exe,
            &chat(Tool::ClaudeCode, Some(home.path())),
            "hi",
            mode,
        )
        .unwrap();
        assert_eq!(cmd.cwd, home.path());
        assert!(cmd.args.iter().any(|a| a == "acceptEdits"));
    }

    #[test]
    fn antigravity_runs_in_home_when_it_has_no_folder() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let none = chat(Tool::Antigravity, None);
        assert!(
            plan_run(&roots, None, &none, "hi", PermissionMode::Plan).is_err(),
            "no agy.exe yet"
        );
        std::fs::create_dir_all(roots.agy_exe().parent().unwrap()).unwrap();
        std::fs::write(roots.agy_exe(), b"").unwrap();
        let err = plan_run(&roots, None, &none, "hi", PermissionMode::Plan).err();
        assert_eq!(
            err.as_deref(),
            Some(APP_CHAT),
            "an app chat has no CLI transcript"
        );
        let cli = roots.agy_cli_conversation(&none.id);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, b"").unwrap();
        let (cmd, _) = plan_run(&roots, None, &none, "hi", PermissionMode::Plan).unwrap();
        assert_eq!(cmd.cwd, home.path());
        assert_eq!(cmd.program, roots.agy_exe());
        assert!(
            plan_run(
                &roots,
                None,
                &chat(Tool::Codex, None),
                "hi",
                PermissionMode::Plan
            )
            .is_err()
        );
    }

    /// Real CLIs on throwaway chats only. Set HUB_SMOKE_TOOL (claudeCode|antigravity),
    /// HUB_SMOKE_ID and HUB_SMOKE_CWD. Prints event kinds and counts, never chat text.
    /// `cargo test real_cli_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_cli_smoke() {
        use std::time::{Duration, Instant};
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let tool = match var("HUB_SMOKE_TOOL").as_str() {
            "antigravity" => Tool::Antigravity,
            _ => Tool::ClaudeCode,
        };
        let roots = Roots::from_env().unwrap();
        let chat = ChatSummary {
            tool,
            id: var("HUB_SMOKE_ID"),
            title: String::new(),
            folder: Some(var("HUB_SMOKE_CWD")),
            updated_ms: 0,
            thread: None,
            group_tool: None,
        };
        let claude = find_claude(&roots.home);
        let kinds = |events: &[ProviderEvent]| {
            let mut out: Vec<String> = Vec::new();
            for e in events {
                let k = serde_json::to_value(e).unwrap()["kind"]
                    .as_str()
                    .unwrap()
                    .to_string();
                if out.last() != Some(&k) {
                    out.push(k);
                }
            }
            out.join(" ")
        };

        let (cmd, parser) = plan_run(
            &roots,
            claude.clone(),
            &chat,
            "Reply with the single word PONG.",
            PermissionMode::Plan,
        )
        .unwrap();
        let t0 = Instant::now();
        let task = process::start(cmd, parser, Limits::default()).unwrap();
        let events: Vec<_> = task.events.iter().collect();
        println!("reply: {} in {:?}", kinds(&events), t0.elapsed());
        assert!(
            matches!(events.last(), Some(ProviderEvent::Done { .. })),
            "{}",
            kinds(&events)
        );

        let (cmd, parser) = plan_run(
            &roots,
            claude,
            &chat,
            "Write a 600-word story about a lighthouse.",
            PermissionMode::Plan,
        )
        .unwrap();
        let task = process::start(cmd, parser, Limits::default()).unwrap();
        let mut seen = Vec::new();
        while let Ok(e) = task.events.recv_timeout(Duration::from_secs(120)) {
            let text = matches!(e, ProviderEvent::TextDelta { .. });
            seen.push(e);
            if text {
                break;
            }
        }
        let t1 = Instant::now();
        task.cancel();
        seen.extend(task.events.iter());
        println!(
            "cancel: {} closed {:?} after Stop",
            kinds(&seen),
            t1.elapsed()
        );
        assert_eq!(seen.last(), Some(&ProviderEvent::Cancelled));
        assert!(t1.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn quota_errors_are_detected_case_insensitively() {
        for err in [
            "You hit your usage limit",
            "RATE LIMIT exceeded",
            "HTTP 429 too many requests",
            "RESOURCE_EXHAUSTED from upstream",
            "Your quota is depleted",
            "5-hour limit reached",
        ] {
            assert!(is_quota_error(err), "expected quota error: {err}");
        }
        assert!(!is_quota_error("Syntax error on line 42"));
        assert!(!is_quota_error("Connection refused"));
    }

    #[test]
    fn switch_back_candidate_and_delta_exclude_stacked_handoffs() {
        use crate::chats::{handoff, threads};
        let h = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let roots = Roots::new(h.path().to_path_buf());
        let dir = h.path().join(".claude").join("projects").join("p");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("c1.jsonl"),
            [
                serde_json::json!({"type":"user","cwd":h.path(),"message":{"role":"user","content":"Start"}}).to_string(),
                serde_json::json!({"type":"assistant","cwd":h.path(),"message":{"model":"claude-opus-5-5","role":"assistant","content":[{"type":"text","text":"Reply 1"}]}}).to_string(),
            ]
            .join("\n")
                + "\n",
        )
        .unwrap();

        let state = ChatsState::new(roots, data.path());
        let seeded_q = handoff::wrap_seeded_prompt("OLD HANDOFF BRIEF", "Hub question");
        let hub1 = state
            .hub
            .create(
                Some(h.path().to_string_lossy().into_owned()),
                "ollama",
                "qwen3:8b",
                &seeded_q,
            )
            .unwrap();
        state
            .hub
            .append(&hub1.id, StoredRole::Assistant, "Hub reply")
            .unwrap();

        let thread = state
            .threads
            .ensure_thread(
                &ChatSummary {
                    tool: Tool::ClaudeCode,
                    id: "c1".into(),
                    title: "Start".into(),
                    folder: None,
                    updated_ms: 10,
                    thread: None,
                    group_tool: None,
                },
                threads::Segment {
                    tool: Tool::ClaudeCode,
                    chat_id: "c1".into(),
                    model: "opus".into(),
                    model_label: "Opus 5.5".into(),
                    source: None,
                    engine: None,
                    effort: None,
                    carry: None,
                    handoff_text: None,
                    handoff_tokens: None,
                    is_switch_back: false,
                    is_reset: false,
                    started_ms: 10,
                    start_index: 0,
                    left_at_count: None,
                },
            )
            .unwrap();
        let thread = state
            .threads
            .commit_switch(
                &thread.id,
                2,
                threads::Segment {
                    tool: Tool::Hub,
                    chat_id: hub1.id.clone(),
                    model: "qwen3:8b".into(),
                    model_label: "qwen3:8b via Ollama".into(),
                    source: Some("ollama".into()),
                    engine: Some(Engine::Plain),
                    effort: None,
                    carry: Some(crate::store::model::SwitchCarry::Handoff),
                    handoff_text: Some("OLD HANDOFF BRIEF".into()),
                    handoff_tokens: Some(4),
                    is_switch_back: false,
                    is_reset: false,
                    started_ms: 20,
                    start_index: 0,
                    left_at_count: None,
                },
            )
            .unwrap();

        let sb = find_switch_back_candidate(&state, &thread, Tool::ClaudeCode, "opus", None, None)
            .expect("should match earlier Claude Code opus segment");
        assert_eq!(sb.chat_id, "c1");
        assert!(
            find_switch_back_candidate(&state, &thread, Tool::ClaudeCode, "sonnet", None, None)
                .is_none()
        );

        let delta = collect_switch_back_delta(&state, &thread, Tool::ClaudeCode, &sb.chat_id);
        let rendered = handoff::render_switch_back(&delta, 4_000);
        assert!(rendered.starts_with("Since you were last here:"));
        assert!(rendered.contains("Hub question"));
        assert!(rendered.contains("Hub reply"));
        assert!(!rendered.contains("OLD HANDOFF BRIEF"));
    }

    // ---- background tasks of a run (T-055)

    /// A control over a real child that reads stdin, so `send_line` has somewhere to write.
    /// `kill` stands in for the process dying: it removes the run, as the forwarding thread
    /// does when the event stream closes.
    fn live_control(runs: &Arc<ChatRuns>, run_id: &str) -> (Arc<Control>, std::process::Child) {
        use std::process::{Command, Stdio};
        let mut child = Command::new("cmd")
            .args(["/c", "more"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let control = Arc::new(Control::new(child.stdin.take()));
        let (runs, run_id) = (Arc::clone(runs), run_id.to_string());
        control.set_kill(Box::new(move || runs.untrack_background(&run_id)));
        (control, child)
    }

    #[cfg(windows)]
    #[test]
    fn only_a_running_claude_code_reply_takes_a_steer() {
        let runs = Arc::new(ChatRuns::default());
        let (control, mut child) = live_control(&runs, "run-1");
        runs.track_background("run-1", Tool::ClaudeCode, "chat-a", control);
        // The process is up but its reply has ended (no entry in `runs`): refused.
        assert_eq!(
            runs.steer("run-1", "skip the tests").unwrap_err(),
            NOT_STEERABLE
        );
        let mark_replying = |id: &str, tool: Tool| {
            runs.runs.lock().unwrap().insert(
                id.to_string(),
                Run {
                    tool,
                    chat_id: "chat-a".into(),
                    ollama_model: None,
                    cancel: None,
                    cancel_requested: false,
                },
            );
        };
        mark_replying("run-1", Tool::ClaudeCode);
        let id = runs.steer("run-1", "skip the tests").unwrap();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4", "a version-4 UUID: {id}");
        assert_ne!(
            runs.steer("run-1", "again").unwrap(),
            id,
            "every message gets its own id"
        );
        assert!(
            runs.steer("run-1", "   ")
                .unwrap_err()
                .contains("Type a message")
        );
        assert!(
            runs.steer("run-1", &"x".repeat(MAX_PROMPT + 1))
                .unwrap_err()
                .contains("too long")
        );
        // A run that isn't Claude Code, or isn't known, can't take one.
        mark_replying("run-2", Tool::Hub);
        assert_eq!(runs.steer("run-2", "hi").unwrap_err(), NOT_STEERABLE);
        assert_eq!(runs.steer("run-9", "hi").unwrap_err(), NOT_STEERABLE);
        // Once the input is closed, the message is refused rather than lost.
        runs.background.lock().unwrap()["run-1"]
            .control
            .close_stdin();
        assert_eq!(runs.steer("run-1", "late").unwrap_err(), NOT_STEERABLE);
        let _ = child.kill();
    }

    /// T-126: Stop on a run the hub no longer holds says so, so the chat can end the reply
    /// itself; a replying run or one still waiting on background tasks is stopped.
    #[cfg(windows)]
    #[test]
    fn cancel_says_whether_the_run_was_still_live() {
        let runs = Arc::new(ChatRuns::default());
        assert!(!cancel_run(&runs, "run-9"), "an unknown run is not live");
        runs.runs.lock().unwrap().insert(
            "run-1".into(),
            Run {
                tool: Tool::ClaudeCode,
                chat_id: "chat-a".into(),
                ollama_model: None,
                cancel: None,
                cancel_requested: false,
            },
        );
        assert!(cancel_run(&runs, "run-1"));
        assert!(runs.runs.lock().unwrap()["run-1"].cancel_requested);
        let (control, mut child) = live_control(&runs, "run-2");
        runs.track_background("run-2", Tool::ClaudeCode, "chat-a", control);
        assert!(
            cancel_run(&runs, "run-2"),
            "a run waiting on its tasks is live"
        );
        // Its kill forgets it, so a second Stop finds nothing.
        assert!(!cancel_run(&runs, "run-2"));
        let _ = child.kill();
    }

    #[cfg(windows)]
    #[test]
    fn only_a_task_the_run_listed_can_be_stopped() {
        let runs = Arc::new(ChatRuns::default());
        let (control, mut child) = live_control(&runs, "run-1");
        runs.track_background("run-1", Tool::ClaudeCode, "chat-a", control);

        assert!(
            runs.stop_background_task("run-9", "t1")
                .unwrap_err()
                .contains("no background")
        );
        // Nothing listed yet: a made-up id is refused before anything reaches the CLI.
        assert!(
            runs.stop_background_task("run-1", "t1")
                .unwrap_err()
                .contains("isn't running")
        );

        runs.set_background_tasks("run-1", vec!["t1".into()]);
        assert!(runs.stop_background_task("run-1", "t1").is_ok());
        assert!(runs.stop_background_task("run-1", "t2").is_err());

        // Once the list is empty again (the task ended), the old id is refused.
        runs.set_background_tasks("run-1", Vec::new());
        assert!(runs.stop_background_task("run-1", "t1").is_err());
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn the_reported_window_and_parts_are_kept_per_chat() {
        let runs = ChatRuns::default();
        let part = |name: &str, tokens| ContextCategory {
            name: name.into(),
            tokens,
        };
        // Nothing is known before the first answer: no window to guess.
        assert_eq!(runs.reported_window("chat-a"), None);
        assert_eq!(runs.reported_categories("chat-a"), None);

        runs.record_context("chat-a", &[part("Messages", 900)], Some(1_000_000));
        runs.record_context("chat-b", &[part("Messages", 5)], Some(200_000));
        assert_eq!(runs.reported_window("chat-a"), Some(1_000_000));
        assert_eq!(runs.reported_window("chat-b"), Some(200_000));
        assert_eq!(
            runs.reported_categories("chat-a"),
            Some(vec![part("Messages", 900)])
        );

        // A later answer without a window or without parts keeps what was known.
        runs.record_context("chat-a", &[], None);
        assert_eq!(runs.reported_window("chat-a"), Some(1_000_000));
        assert_eq!(runs.reported_categories("chat-a").unwrap().len(), 1);
        runs.record_context("chat-a", &[part("Messages", 1_200)], None);
        assert_eq!(runs.reported_window("chat-a"), Some(1_000_000));
        assert_eq!(
            runs.reported_categories("chat-a"),
            Some(vec![part("Messages", 1_200)])
        );

        // A chat with no id yet stores nothing.
        runs.record_context("", &[part("Messages", 1)], Some(1));
        assert_eq!(runs.reported_window(""), None);
    }

    #[cfg(windows)]
    #[test]
    fn only_a_listed_connector_can_be_reconnected() {
        let runs = Arc::new(ChatRuns::default());
        let (control, mut child) = live_control(&runs, "run-1");
        runs.track_background("run-1", Tool::ClaudeCode, "chat-a", control);

        assert!(runs.reconnect_mcp("run-9", "mail").is_err());
        // Nothing listed yet: a made-up name never reaches the CLI.
        assert!(
            runs.reconnect_mcp("run-1", "mail")
                .unwrap_err()
                .contains("isn't in this chat")
        );
        runs.set_background_mcp("run-1", vec!["mail".into()]);
        assert!(runs.reconnect_mcp("run-1", "mail").is_ok());
        assert!(runs.reconnect_mcp("run-1", "other").is_err());
        let _ = child.kill();
        let _ = child.wait();
    }

    #[cfg(windows)]
    #[test]
    fn a_new_reply_ends_only_its_own_chats_waiting_runs() {
        let runs = Arc::new(ChatRuns::default());
        let (a, mut child_a) = live_control(&runs, "run-a");
        let (b, mut child_b) = live_control(&runs, "run-b");
        let (c, mut child_c) = live_control(&runs, "run-c");
        runs.track_background("run-a", Tool::ClaudeCode, "chat-a", a);
        runs.track_background("run-b", Tool::ClaudeCode, "chat-b", b);
        runs.track_background("run-c", Tool::Antigravity, "chat-a", c);

        runs.stop_background_of(Tool::ClaudeCode, "chat-a");
        let left: Vec<String> = {
            let map = runs.background.lock().unwrap();
            let mut ids: Vec<String> = map.keys().cloned().collect();
            ids.sort();
            ids
        };
        // Same id on another tool, and another chat, are untouched.
        assert_eq!(left, vec!["run-b".to_string(), "run-c".to_string()]);

        // A chat that is not known yet (a new chat before `Started`) is never matched.
        runs.track_background("run-d", Tool::ClaudeCode, "", Arc::new(Control::new(None)));
        runs.stop_background_of(Tool::ClaudeCode, "");
        assert!(runs.background.lock().unwrap().contains_key("run-d"));

        for child in [&mut child_a, &mut child_b, &mut child_c] {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    #[test]
    fn a_run_waiting_on_tasks_counts_as_active_work_until_it_has_none() {
        let runs = ChatRuns::default();
        assert_eq!(runs.active_run_count(), 0);
        runs.track_background(
            "run-1",
            Tool::ClaudeCode,
            "chat-a",
            Arc::new(Control::new(None)),
        );
        // Tracked, but nothing to wait for: not counted.
        assert_eq!(runs.active_run_count(), 0);
        runs.set_background_tasks("run-1", vec!["t1".into()]);
        assert_eq!(runs.active_run_count(), 1);
        runs.untrack_background("run-1");
        assert_eq!(runs.active_run_count(), 0);
    }

    #[test]
    fn active_segment_positions_skip_thinking_messages() {
        use super::super::model::{Message, Role};
        // Two turns, each with a thinking block: 4 counted messages, 6 raw.
        let raw = vec![
            Message::new(Role::User, "q1"),
            Message::new(Role::Thinking, "t1"),
            Message::new(Role::Assistant, "a1"),
            Message::new(Role::User, "q2"),
            Message::new(Role::Thinking, "t2"),
            Message::new(Role::Assistant, "a2"),
        ];
        let seg = |start: usize, left_at: Option<usize>| super::super::threads::Segment {
            tool: Tool::ClaudeCode,
            chat_id: "c1".into(),
            model: "opus".into(),
            model_label: "Opus 5.5".into(),
            source: None,
            engine: None,
            effort: None,
            carry: None,
            handoff_text: None,
            handoff_tokens: None,
            is_switch_back: false,
            is_reset: false,
            started_ms: 0,
            start_index: start,
            left_at_count: left_at,
        };
        let texts = |m: Vec<Message>| m.into_iter().map(|m| m.text).collect::<Vec<_>>();
        assert_eq!(
            texts(active_messages_from_raw(&raw, &seg(0, Some(4)))),
            ["q1", "a1", "q2", "a2"]
        );
        assert_eq!(
            texts(active_messages_from_raw(&raw, &seg(2, None))),
            ["q2", "a2"]
        );
    }

    #[test]
    fn live_ledger_coalesces_stream_and_retains_background_runs_until_removed() {
        let runs = ChatRuns::default();
        assert!(runs.active_snapshots().is_empty());

        let started = runs.start_live(
            "run-1",
            Tool::ClaudeCode,
            "",
            RunMeta {
                prompt: "explain sync".into(),
                mode: PermissionMode::AcceptEdits,
                from: None,
            },
        );
        assert_eq!(started.seq, Some(1));
        assert!(matches!(
            started.event,
            ProviderEvent::RunStarted {
                tool: Tool::ClaudeCode,
                ref chat_id,
                ref prompt,
                ..
            } if chat_id.is_empty() && prompt == "explain sync"
        ));

        // Adopting a new chat updates chat_id in the snapshot.
        assert_eq!(
            runs.record_event(
                "run-1",
                &ProviderEvent::Started {
                    model: "claude-opus".into(),
                    session_id: "sess-1".into(),
                }
            ),
            Some(2)
        );
        // Adjacent thinking and text deltas coalesce into one entry each.
        assert_eq!(
            runs.record_event("run-1", &ProviderEvent::ThinkingStarted),
            Some(3)
        );
        assert_eq!(
            runs.record_event(
                "run-1",
                &ProviderEvent::ThinkingDelta {
                    text: "step ".into()
                }
            ),
            Some(4)
        );
        assert_eq!(
            runs.record_event(
                "run-1",
                &ProviderEvent::ThinkingDelta { text: "one".into() }
            ),
            Some(5)
        );
        assert_eq!(
            runs.record_event("run-1", &ProviderEvent::TextDelta { text: "hi ".into() }),
            Some(6)
        );
        assert_eq!(
            runs.record_event(
                "run-1",
                &ProviderEvent::TextDelta {
                    text: "there".into()
                }
            ),
            Some(7)
        );
        // Steer is unsequenced so it never races with the forwarder's monotonic seq.
        runs.record_unsequenced(
            "run-1",
            &ProviderEvent::Steered {
                id: "st-1".into(),
                text: "be brief".into(),
                at_ms: 100,
            },
        );
        // Background tasks snapshot replaces previous snapshots.
        assert_eq!(
            runs.record_event(
                "run-1",
                &ProviderEvent::BackgroundTasks {
                    tasks: vec![crate::providers::BackgroundTask {
                        id: "bg-1".into(),
                        kind: "local_bash".into(),
                        description: "cargo test".into(),
                        status: "running".into(),
                        started_ms: 100,
                        output_file: None,
                    }],
                }
            ),
            Some(8)
        );

        let snaps = runs.active_snapshots();
        assert_eq!(snaps.len(), 1);
        assert_eq!(snaps[0].chat_id, "sess-1");
        assert_eq!(snaps[0].seq, 8);
        assert!(snaps[0].active);
        assert!(snaps[0].events.iter().any(|e| matches!(
            e,
            ProviderEvent::ThinkingDelta { text } if text == "step one"
        )));
        assert!(snaps[0].events.iter().any(|e| matches!(
            e,
            ProviderEvent::TextDelta { text } if text == "hi there"
        )));

        // Done flips active=false, trims finished turn text, and keeps background tasks + unread steer.
        assert_eq!(
            runs.record_event(
                "run-1",
                &ProviderEvent::Done {
                    response: "hi there".into()
                }
            ),
            Some(9)
        );
        let after_done = runs.active_snapshots();
        assert_eq!(after_done.len(), 1);
        assert!(!after_done[0].active);
        assert!(
            !after_done[0]
                .events
                .iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { .. }))
        );
        assert!(
            after_done[0]
                .events
                .iter()
                .any(|e| matches!(e, ProviderEvent::Steered { id, .. } if id == "st-1"))
        );

        // Reading that steer reactivates the run (CLI's next turn).
        assert_eq!(
            runs.record_event("run-1", &ProviderEvent::SteerRead { id: "st-1".into() }),
            Some(10)
        );
        assert!(runs.active_snapshots()[0].active);

        // Clearing background tasks + Done drops it from active_snapshots, and remove_live frees it.
        runs.record_event(
            "run-1",
            &ProviderEvent::BackgroundTasks { tasks: Vec::new() },
        );
        runs.record_event(
            "run-1",
            &ProviderEvent::Done {
                response: "ok".into(),
            },
        );
        assert!(runs.active_snapshots().is_empty());
        runs.remove_live("run-1");
    }
}
