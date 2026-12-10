//! Provider adapters: one per agent kind (Claude Code CLI, Anthropic API, OpenAI/Codex,
//! Ollama, Strata, Antigravity, mock). Every adapter reports into the same `ProviderEvent`
//! stream, so the orchestrator, UI and usage tracking never care which model ran.

pub mod antigravity;
pub mod claude_cli;
pub mod mock;
pub mod process;

use serde::{Deserialize, Serialize};
use std::sync::mpsc::Receiver;

/// Token counts as reported by a provider. Plan-based and billed usage are kept apart
/// by the usage module; this struct only carries the raw numbers.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
}

impl Usage {
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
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
    ToolUse {
        tool: String,
        detail: String,
    },
    /// A step the agent wanted but its permission mode refused (T-010).
    Refused {
        tool: String,
        detail: String,
    },
    Usage(Usage),
    Done {
        response: String,
    },
    Failed {
        error: String,
    },
    Cancelled,
}

impl ProviderEvent {
    /// `Done`, `Failed` and `Cancelled` end a run; nothing follows them.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            ProviderEvent::Done { .. } | ProviderEvent::Failed { .. } | ProviderEvent::Cancelled
        )
    }
}

pub use crate::chats::claude::shorten;

/// What a continued chat's agent may do without asking (T-010). The owner picks it per
/// chat; each adapter maps it to its CLI's flag. Default: accept edits (owner, 2026-12-10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionMode {
    /// Edits and commands are refused and listed.
    Ask,
    /// File edits yes, risky commands refused.
    #[default]
    AcceptEdits,
    /// Reads and plans, changes nothing.
    Plan,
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
            return shorten(v.as_str().unwrap_or(""), 80);
        }
    }
    String::new()
}

/// What a worker is asked to do.
#[derive(Debug, Clone)]
pub struct TaskRequest {
    pub prompt: String,
    pub model: String,
}

/// A running task: its event stream plus a way to stop it.
pub struct RunningTask {
    pub events: Receiver<ProviderEvent>,
    cancel: Box<dyn Fn() + Send>,
}

impl RunningTask {
    pub fn new(events: Receiver<ProviderEvent>, cancel: Box<dyn Fn() + Send>) -> Self {
        Self { events, cancel }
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
