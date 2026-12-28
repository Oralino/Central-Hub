//! Build job orchestrator (T-013): job lifecycle engine, task board, hub tools
//! (`assign_task`, `task_status`, `review_result`, `merge_task`, `report_blocked`, `finish_job`), worker
//! dispatch, Job Object cancellation, and Tauri IPC commands.

pub mod blocked;
pub mod driver;
pub mod engine;
pub mod history;
pub mod hub_mcp;
pub mod launchers;
pub mod mcp;
pub mod model;
pub mod review;
pub mod routing;
pub mod tools;

#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod routing_tests;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager, State};

pub use driver::{OrchestratorBackend, OrchestratorContext, OrchestratorLauncher};
pub use engine::{
    EventSink, OrchestratorState, ProviderLauncher, ProviderRegistry, WorkerContext, WorkerLauncher,
};
pub use hub_mcp::HubMcpServer;
pub use mcp::WorkerMcpGuard;
pub use model::{
    AgentState, AgentStatus, BlockKind, Blocked, CheckState, CiCheck, CiOverall, CiSummary,
    Delivery, Job, JobEvent, JobStatus, PrState, PrStatus, StartJobRequest, Task, TaskStatus,
    WorkerSpec,
};
pub(crate) use review::merge_hint;
pub use review::{
    QaRunner, ReviewComment, ReviewConfig, ReviewState, ReviewVerdict, Reviewer, gate_task,
    review_gate, waiting_branch,
};
pub use routing::{RouteInfo, RouteSource, RoutingConfig, RoutingRule, TaskKind};
pub use tools::{
    AssignTaskInput, FinishJobInput, HubToolDefinition, MergeTaskInput, ReportBlockedInput,
    ReviewResultInput, TaskStatusInput, WaitForTaskInput, execute_hub_tool, hub_tool_definitions,
};

/// Tauri event name emitted for every live `JobEvent`.
pub const JOB_EVENT_NAME: &str = "job-event";

/// Starts a build job in an isolated `hub/job-<id>` branch and streams `job-event` updates.
#[tauri::command]
pub fn start_job(
    app: AppHandle,
    state: State<'_, OrchestratorState>,
    request: StartJobRequest,
) -> Result<Job, String> {
    app.state::<crate::store::StoreState>().check_limits()?;
    let sink: EventSink = Arc::new(move |event| {
        let _ = app.emit(JOB_EVENT_NAME, &event);
    });
    state.create_job(request, sink)
}

/// Returns the current snapshot of one job.
#[tauri::command]
pub fn get_job(state: State<'_, OrchestratorState>, job_id: String) -> Result<Job, String> {
    state.get_job(&job_id)
}

/// Returns all jobs tracked in this session, newest first.
#[tauri::command]
pub fn list_jobs(state: State<'_, OrchestratorState>) -> Vec<Job> {
    state.list_jobs()
}

/// Cancels a job, terminates every running worker's Job Object, and cleans up worktrees
/// while keeping the reviewable `hub/job-<id>` branch.
#[tauri::command]
pub fn cancel_job(state: State<'_, OrchestratorState>, job_id: String) -> Result<Job, String> {
    state.cancel_job(&job_id)
}

/// Owner action: runs a blocked task again with the current settings. `allow_full_access`
/// ("Allow and retry") gives the new worker full access for this one run; it is valid only
/// for a permission block and never changes the saved setting. Not a hub tool.
#[tauri::command]
pub fn retry_blocked_task(
    state: State<'_, OrchestratorState>,
    job_id: String,
    task_id: String,
    allow_full_access: bool,
) -> Result<Task, String> {
    state.retry_blocked_task(&job_id, &task_id, allow_full_access)
}

/// Owner action: lifts a task's block (not an approval) and puts the task back. Not a hub tool.
#[tauri::command]
pub fn dismiss_blocked_task(
    state: State<'_, OrchestratorState>,
    job_id: String,
    task_id: String,
) -> Result<Task, String> {
    state.dismiss_blocked_task(&job_id, &task_id)
}

/// Cancels a single running worker agent inside a job without cancelling the entire job.
#[tauri::command]
pub fn cancel_agent(
    state: State<'_, OrchestratorState>,
    job_id: String,
    agent_id: String,
) -> Result<Job, String> {
    state.cancel_agent(&job_id, &agent_id)
}

/// Holds a running worker's processes and returns its task, so the owner can work in the
/// task's folder (T-094).
#[tauri::command]
pub fn job_take_over(
    state: State<'_, OrchestratorState>,
    job_id: String,
    task_id: String,
) -> Result<Task, String> {
    state.take_over(&job_id, &task_id)
}

/// Lets a held worker run again (T-094). Does nothing when it is not held.
#[tauri::command]
pub fn job_hand_back(
    state: State<'_, OrchestratorState>,
    job_id: String,
    task_id: String,
) -> Result<Task, String> {
    state.hand_back(&job_id, &task_id)
}
