//! Data models and UI event stream for build jobs (T-013).
//! Field names serialize as camelCase and `JobEvent` uses a `kind` tag, matching
//! `ProviderEvent` and the rest of the Tauri IPC contract.

use serde::{Deserialize, Serialize};

use super::review::ReviewState;
use super::routing::RouteInfo;
use crate::extensions::model::Tool;
use crate::providers::{ProviderEvent, Usage};
use crate::store::RoleKind;
use crate::store::model::ProviderKind;

/// Lifecycle state of one delegated task on the job's task board.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Queued,
    Running,
    Review,
    Done,
    Failed,
    /// Stopped by the owner (Cancel task, Cancel job) or by a cost or token limit; the
    /// summary says which. Never a task that failed on its own.
    Cancelled,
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
    /// A worker's run had steps refused by the worker permission mode, so the work may be
    /// incomplete; the owner retries the task, allows full access once, or changes the setting.
    Permission,
    /// Review is on and a finished task waits for the owner to run the review or skip it. A job
    /// level block that clears when the review starts, is skipped or overridden.
    ReviewPending,
    /// QA is on, the review step is done and the owner has to run QA or skip it. Also used when
    /// the latest QA run failed (the reason then starts with "QA failed"), so the owner picks
    /// between running it again, sending the failure to the agent and skipping.
    QaPending,
    /// Review and QA are settled and the lead has ended: only the owner's Finish is left (T-162).
    ReadyToFinish,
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
    /// Writer, reviewer or QA (T-092); a missing value is guessed from `role`.
    #[serde(default)]
    pub role_kind: Option<RoleKind>,
}

impl WorkerSpec {
    /// What this worker does in the job: its explicit kind, else a guess from the role text.
    pub fn kind(&self) -> RoleKind {
        RoleKind::resolve(self.role_kind, &self.role)
    }

    /// Resolves the extension-sharing tool identity for this worker, if it maps to one.
    pub fn resolved_tool(&self) -> Option<Tool> {
        if let Some(tool) = self.tool {
            return Some(tool);
        }
        match ProviderKind::from_id(&self.provider)? {
            ProviderKind::ClaudeCode => Some(Tool::ClaudeCode),
            ProviderKind::Antigravity => Some(Tool::Antigravity),
            ProviderKind::Codex => Some(Tool::Codex),
            ProviderKind::Grok => Some(Tool::Grok),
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
    /// Whether a reviewer agent checks the work before it can be merged (T-092). Defaults to on.
    #[serde(default)]
    pub review: Option<bool>,
    /// Whether the QA run must pass before it can be merged (T-092). Defaults to on.
    #[serde(default)]
    pub qa: Option<bool>,
}

/// One unit of work delegated by the orchestrator to a worker in an isolated worktree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// USD this task cost through API keys (T-073); 0 on a plan, quota or local model.
    #[serde(default)]
    pub api_cost_usd: f64,
    /// Set while `status` is `Blocked`; old snapshots don't have it.
    #[serde(default)]
    pub blocked: Option<Blocked>,
    /// How the task got its agent (T-093); old snapshots don't have it.
    #[serde(default)]
    pub routed_by: Option<RouteInfo>,
    /// The owner holds this task's agent (T-094): its processes are suspended and the owner has
    /// a shell in its worktree. Clears when the owner hands back or the task ends.
    #[serde(default)]
    pub held: bool,
    /// The agent runs as a process the hub can hold (T-094). False for agents that run inside the
    /// app (tool loop, API, mock), whose output is read-only.
    #[serde(default)]
    pub takeoverable: bool,
    /// When the agent's run ended (T-175). `updated_at` moves on after that (review note, merge,
    /// finish), so it can't say how long the agent worked. Old snapshots don't have it.
    #[serde(default)]
    pub ended_at: Option<u64>,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Task {
    /// Notes the end of the agent's run, once: a later change of status keeps the first time.
    /// Called wherever a task leaves Queued, Running or Blocked for good.
    pub(super) fn end_run(&mut self, now: u64) {
        self.ended_at.get_or_insert(now);
    }
}

/// Live state of one worker agent participating in a job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentState {
    pub id: String,
    pub role: String,
    pub provider: String,
    pub model: String,
    pub status: AgentStatus,
    pub current_task_id: Option<String>,
    pub usage: Usage,
    #[serde(default)]
    pub api_cost_usd: f64,
}

/// Where a job's pull request stands on GitHub (T-091).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrStatus {
    Open,
    Merged,
    Closed,
}

/// The pull request opened from a job's `hub/job-<id>` branch (T-091).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrState {
    pub number: u64,
    pub url: String,
    pub head_sha: String,
    pub base: String,
    pub title: String,
    pub body: String,
    pub state: PrStatus,
    /// Set when Central can no longer read this pull request on GitHub (T-166): a short reason
    /// shown instead of stale CI checks. Cleared on any successful refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unreadable: Option<String>,
    /// The owner dismissed an unreadable pull request so it leaves Home, Needs you and the
    /// poller (T-166). Cleared by a successful manual refresh.
    #[serde(default)]
    pub dismissed: bool,
}

/// One CI check of a pull request as the UI shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CheckState {
    Pass,
    Fail,
    Running,
    Pending,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CiCheck {
    pub name: String,
    pub state: CheckState,
    /// Seconds the check ran, when GitHub says.
    #[serde(default)]
    pub duration_secs: Option<u64>,
}

/// All checks of a pull request together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CiOverall {
    /// No check reported yet.
    None,
    /// Something is queued or running and nothing failed yet.
    Running,
    Failing,
    Passing,
}

/// The latest CI result of a job's pull request (T-091).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CiSummary {
    pub checks: Vec<CiCheck>,
    pub overall: CiOverall,
    /// UNIX seconds of the last refresh.
    pub updated_at: u64,
    /// The result the owner was last told about, so each change is announced once.
    #[serde(default)]
    pub notified: Option<CiOverall>,
    /// The owner sent the failure to the agent; it is no longer waiting on the owner.
    #[serde(default)]
    pub sent_to_agent: bool,
}

/// Full snapshot of a build job returned by `start_job`, `get_job`, `list_jobs`, and cancel commands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// USD the job spent through API keys, live (estimates until a tool reports its cost).
    #[serde(default)]
    pub api_cost_usd: f64,
    pub summary: Option<String>,
    pub error: Option<String>,
    pub chat_id: Option<String>,
    /// Set while `status` is `Blocked`: the oldest thing the job waits for. Old snapshots
    /// don't have it.
    #[serde(default)]
    pub blocked: Option<Blocked>,
    /// The pull request opened from the job branch (T-091); old snapshots don't have it.
    #[serde(default)]
    pub pr: Option<PrState>,
    /// The pull request's latest CI result (T-091).
    #[serde(default)]
    pub ci: Option<CiSummary>,
    /// Reviewer and QA gates, rounds, comments and runs (T-092). Old snapshots don't have it,
    /// and a job without it is not gated.
    #[serde(default)]
    pub review: Option<ReviewState>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// What happened to a message for a job's agent (T-091).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Delivery {
    /// A worker took it as a new task.
    #[serde(rename_all = "camelCase")]
    Assigned { task_id: String },
    /// No worker could take it; `reason` says why.
    NotDelivered { reason: String },
}

/// Stream of live events emitted as `job-event` to the UI while a job runs.
// Each event is built, serialised to the UI and dropped at once, so a full `Task` inline costs
// nothing that boxing it at every emit would save.
#[allow(clippy::large_enum_variant)]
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
        #[serde(rename = "jobApiCostUsd")]
        job_api_cost_usd: f64,
    },
    /// The job's pull request or its CI result changed (T-091).
    PrUpdated {
        #[serde(rename = "jobId")]
        job_id: String,
        pr: Option<PrState>,
        ci: Option<CiSummary>,
    },
    /// The job's review rounds, comments or QA run changed (T-092).
    ReviewUpdated {
        #[serde(rename = "jobId")]
        job_id: String,
        review: ReviewState,
    },
}

/// Current UNIX timestamp in seconds.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
