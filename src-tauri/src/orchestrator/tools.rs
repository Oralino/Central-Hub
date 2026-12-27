//! Hub tool definitions and handlers exposed to the orchestrator agent:
//! `assign_task`, `wait_for_task`, `task_status`, `review_result`, `merge_task`,
//! `report_blocked`, `finish_job`.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::engine::OrchestratorState;
use super::model::JobStatus;
use super::routing::{TaskKind, lenient_kind};

/// JSON schema descriptor for one hub orchestration tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Returns the seven hub tool definitions offered to both MCP-backed and API-backed orchestrators.
pub fn hub_tool_definitions() -> Vec<HubToolDefinition> {
    vec![
        HubToolDefinition {
            name: "assign_task".into(),
            description: "Create an isolated git worktree and assign a task to a worker agent."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Short task title for the board." },
                    "description": { "type": "string", "description": "Detailed task instructions for the worker." },
                    "agentId": { "type": "string", "description": "Optional specific worker agent id. When agentId and role are omitted the hub routes by the owner's rules." },
                    "role": { "type": "string", "description": "Optional worker role to match when agentId is omitted. When agentId and role are omitted the hub routes by the owner's rules." },
                    "kind": {
                        "type": "string",
                        "enum": ["feature", "bugfix", "docs", "test", "refactor", "chore"],
                        "description": "Optional kind of work; the owner's routing rules can match on it."
                    },
                    "files": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "Optional paths the task will touch; the owner's routing rules can match on them."
                    }
                },
                "required": ["title", "description"]
            }),
        },
        HubToolDefinition {
            name: "wait_for_task".into(),
            description: "Wait until an assigned task leaves Queued/Running and reaches Review, Done, or Failed."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string", "description": "The task id to wait for." },
                    "timeoutSeconds": {
                        "type": "integer",
                        "description": "Maximum seconds to wait (default 300, clamped 1..=1800).",
                        "minimum": 1,
                        "maximum": 1800
                    }
                },
                "required": ["taskId"]
            }),
        },
        HubToolDefinition {
            name: "task_status".into(),
            description: "Inspect one task or the full task board and agent statuses for the job."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string", "description": "Optional task id; omit to list all tasks." }
                }
            }),
        },
        HubToolDefinition {
            name: "review_result".into(),
            description: "Inspect a task's output summary and git diff against the job branch, and optionally record a review decision."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" },
                    "approve": { "type": "boolean", "description": "Set false to reject the task back to Failed." },
                    "note": { "type": "string", "description": "Optional review feedback note." }
                },
                "required": ["taskId"]
            }),
        },
        HubToolDefinition {
            name: "merge_task".into(),
            description: "Merge a reviewed task branch into the job branch cleanly; safely aborts on conflict."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" },
                    "commitMessage": { "type": "string", "description": "Optional merge commit message." }
                },
                "required": ["taskId"]
            }),
        },
        HubToolDefinition {
            name: "report_blocked".into(),
            description: "Tell the owner a task is stuck on a failure you cannot get past and they must decide. Marks the task and the job Blocked and notifies the owner. Use it instead of retrying the same thing again and again."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string", "description": "The task that is stuck." },
                    "reason": { "type": "string", "description": "One or two sentences for the owner: what failed and what decision is needed. No secrets." }
                },
                "required": ["taskId", "reason"]
            }),
        },
        HubToolDefinition {
            name: "finish_job".into(),
            description: "Clean up all worker worktrees while keeping the reviewable job branch and finalize the job. Refused while any task is still running: keep waiting with wait_for_task, or call report_blocked if a worker is stuck. Only the owner stops a worker. Also refused as completed while finished work is not merged: merge or reject it first. A job with a cancelled or failed task ends as failed."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "summary": { "type": "string", "description": "Final summary for the owner." },
                    "status": {
                        "type": "string",
                        "enum": ["completed", "failed"],
                        "description": "Final job status (defaults to completed)."
                    }
                },
                "required": ["summary"]
            }),
        },
    ]
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssignTaskInput {
    pub title: String,
    pub description: String,
    #[serde(default, alias = "agent_id")]
    pub agent_id: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    /// Kind of work (T-093); an unknown value is ignored.
    #[serde(default, deserialize_with = "lenient_kind")]
    pub kind: Option<TaskKind>,
    /// Paths the task touches (T-093).
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitForTaskInput {
    #[serde(alias = "task_id")]
    pub task_id: String,
    #[serde(default, alias = "timeout_seconds")]
    pub timeout_seconds: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStatusInput {
    #[serde(default, alias = "task_id")]
    pub task_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewResultInput {
    #[serde(alias = "task_id")]
    pub task_id: String,
    #[serde(default)]
    pub approve: Option<bool>,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeTaskInput {
    #[serde(alias = "task_id")]
    pub task_id: String,
    #[serde(default, alias = "commit_message")]
    pub commit_message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportBlockedInput {
    #[serde(alias = "task_id")]
    pub task_id: String,
    pub reason: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FinishJobInput {
    pub summary: String,
    #[serde(default)]
    pub status: Option<JobStatus>,
}

/// Dispatches one JSON hub tool invocation against `state`.
pub fn execute_hub_tool(
    state: &OrchestratorState,
    job_id: &str,
    tool_name: &str,
    args: Value,
) -> Result<Value, String> {
    match tool_name {
        "assign_task" => {
            let input: AssignTaskInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid assign_task args: {e}"))?;
            let task = state.assign_task(job_id, input)?;
            serde_json::to_value(task).map_err(|e| e.to_string())
        }
        "wait_for_task" => {
            let input: WaitForTaskInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid wait_for_task args: {e}"))?;
            let secs = input.timeout_seconds.unwrap_or(300).clamp(1, 1800);
            let task = state.wait_for_task(job_id, &input.task_id, Duration::from_secs(secs))?;
            serde_json::to_value(task).map_err(|e| e.to_string())
        }
        "task_status" => {
            let input: TaskStatusInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid task_status args: {e}"))?;
            state.task_status(job_id, input.task_id.as_deref())
        }
        "review_result" => {
            let input: ReviewResultInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid review_result args: {e}"))?;
            state.review_result(job_id, input)
        }
        "merge_task" => {
            let input: MergeTaskInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid merge_task args: {e}"))?;
            let outcome = state.merge_task(job_id, input)?;
            serde_json::to_value(outcome).map_err(|e| e.to_string())
        }
        "report_blocked" => {
            let input: ReportBlockedInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid report_blocked args: {e}"))?;
            state.report_blocked(job_id, &input.task_id, &input.reason)
        }
        "finish_job" => {
            let input: FinishJobInput = serde_json::from_value(args)
                .map_err(|e| format!("invalid finish_job args: {e}"))?;
            let job = state.finish_job(job_id, input)?;
            serde_json::to_value(job).map_err(|e| e.to_string())
        }
        other => Err(format!("unknown hub tool '{other}'")),
    }
}
