//! Provider adapters: one per agent kind (Claude Code CLI, Anthropic API, OpenAI/Codex,
//! Ollama, Strata, Antigravity, mock). Every adapter reports into the same `ProviderEvent`
//! stream, so the orchestrator, UI and usage tracking never care which model ran.

pub mod mock;

use serde::Serialize;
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
    Started { model: String },
    TextDelta { text: String },
    ToolUse { tool: String, detail: String },
    Usage(Usage),
    Done { response: String },
    Failed { error: String },
    Cancelled,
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
