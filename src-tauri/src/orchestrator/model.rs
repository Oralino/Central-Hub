//! Data models and UI event stream for build jobs (T-013).
//! Field names serialize as camelCase and `JobEvent` uses a `kind` tag, matching
//! `ProviderEvent` and the rest of the Tauri IPC contract.

use serde::{Deserialize, Serialize};

use crate::extensions::model::Tool;
use crate::providers::{ProviderEvent, Usage};

/// Lifecycle state of one delegated task on the job's task board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Queued,
    Running,
    Review,
    Done,
    Failed,
    /// Waiting for the owner (T-090); see `Task::blocked` for why.
    Blocked,
}

/// Lifecycle state of a build job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Pending,
    Running,
    /// Waiting for the owner (T-090); not terminal. See `Job::blocked` for why.
    Blocked,
    Completed,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

/// Why a job or task needs the owner (T-090).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockKind {
    /// An "Ask every time" request waits for an answer (T-065).
    Approval,
    /// The orchestrator reported a failure it cannot get past (`report_blocked`).
    Stuck,
    /// A task used up its review rounds and the owner has to decide.
    ReviewCap,
    Other,
}

/// What a blocked job or task waits for, shown with the Blocked badge and in "Needs you".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocked {
    pub kind: BlockKind,
    /// One short line for the owner; never holds a secret.
    pub reason: String,
    /// UNIX seconds when it became blocked.
    pub since: u64,
}

/// Runtime state of one worker agent inside a build job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentStatus {
    Idle,
    Running,
    Done,
    Failed,
    Cancelled,
}

/// Worker configuration supplied when starting a build job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerSpec {
    pub id: String,
    pub role: String,
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub harness: Option<String>,
    #[serde(default)]
    pub tool: Option<Tool>,
}

impl WorkerSpec {
    /// Resolves the extension-sharing tool identity for this worker, if it maps to one.
    pub fn resolved_tool(&self) -> Option<Tool> {
        if let Some(tool) = self.tool {
            return Some(tool);
        }
        match self.provider.trim().to_ascii_lowercase().as_str() {
            "claudecode" | "claude_code" | "claude-code" => Some(Tool::ClaudeCode),
            "antigravity" | "agy" => Some(Tool::Antigravity),
            "codex" => Some(Tool::Codex),
            _ => None,
        }
    }
}

/// Parameters accepted by `start_job`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartJobRequest {
    #[serde(default)]
    pub title: Option<String>,
    pub goal: String,
    pub repo_path: String,
    #[serde(default)]
    pub roster_name: Option<String>,
    #[serde(default)]
    pub orchestrator_provider: Option<String>,
    #[serde(default)]
    pub orchestrator_model: Option<String>,
    #[serde(default)]
    pub orchestrator_effort: Option<String>,
    #[serde(default)]
    pub workers: Vec<WorkerSpec>,
    /// When `false`, creates the job workspace and leaves it ready for external tool calls
    /// (`assign_task`, `wait_for_task`, `review_result`, `merge_task`, `finish_job`). Defaults to `true`.
    #[serde(default)]
    pub auto_run: Option<bool>,
    #[serde(default)]
    pub chat_id: Option<String>,
}

/// One unit of work delegated by the orchestrator to a worker in an isolated worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    pub description: String,
    pub assignee_id: String,
    pub assignee_role: String,
    pub status: TaskStatus,
    pub branch: Option<String>,
    pub worktree_path: Option<String>,
    pub summary: Option<String>,
    pub review_note: Option<String>,
    pub merged_commit: Option<String>,
    pub usage: Usage,
    /// Set while `status` is `Blocked`; old snapshots don't have it.
    #[serde(default)]
    pub blocked: Option<Blocked>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Live state of one worker agent participating in a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentState {
    pub id: String,
    pub role: String,
    pub provider: String,
    pub model: String,
    pub status: AgentStatus,
    pub current_task_id: Option<String>,
    pub usage: Usage,
}

/// Full snapshot of a build job returned by `start_job`, `get_job`, `list_jobs`, and cancel commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub id: String,
    pub title: String,
    pub goal: String,
    pub repo_path: String,
    pub job_branch: String,
    pub status: JobStatus,
    pub roster_name: Option<String>,
    pub orchestrator_model: String,
    pub tasks: Vec<Task>,
    pub agents: Vec<AgentState>,
    pub total_usage: Usage,
    pub summary: Option<String>,
    pub error: Option<String>,
    pub chat_id: Option<String>,
    /// Set while `status` is `Blocked`: the oldest thing the job waits for. Old snapshots
    /// don't have it.
    #[serde(default)]
    pub blocked: Option<Blocked>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Stream of live events emitted as `job-event` to the UI while a job runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum JobEvent {
    JobUpdated {
        #[serde(rename = "jobId")]
        job_id: String,
        status: JobStatus,
        #[serde(rename = "jobBranch")]
        job_branch: String,
        summary: Option<String>,
        error: Option<String>,
        blocked: Option<Blocked>,
    },
    TaskUpdated {
        #[serde(rename = "jobId")]
        job_id: String,
        task: Task,
    },
    AgentUpdated {
        #[serde(rename = "jobId")]
        job_id: String,
        agent: AgentState,
    },
    AgentLog {
        #[serde(rename = "jobId")]
        job_id: String,
        #[serde(rename = "agentId")]
        agent_id: String,
        #[serde(rename = "taskId")]
        task_id: Option<String>,
        event: ProviderEvent,
    },
    HubToolCalled {
        #[serde(rename = "jobId")]
        job_id: String,
        tool: String,
        summary: String,
    },
    /// A cost or token limit is 80% used (sent once per job).
    LimitWarning {
        #[serde(rename = "jobId")]
        job_id: String,
        reason: String,
    },
    UsageUpdated {
        #[serde(rename = "jobId")]
        job_id: String,
        #[serde(rename = "agentId")]
        agent_id: String,
        #[serde(rename = "taskId")]
        task_id: Option<String>,
        usage: Usage,
        #[serde(rename = "jobTotal")]
        job_total: Usage,
    },
}

/// Current UNIX timestamp in seconds.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
