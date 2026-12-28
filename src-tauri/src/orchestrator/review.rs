//! Reviewer and QA gates (T-092). Flow: a worker finishes a task, a reviewer agent on another
//! provider (or model) reads the diff and answers with a verdict and line comments, the worker
//! fixes what was asked on the job branch, a QA run executes the repo's own checks locally, and
//! only then may the work be merged and a pull request opened.
//!
//! Everything the owner sees lives in `Job::review` (`ReviewState`) and is saved with the job.
//! Agent and owner comments share one list, so they form one thread. The gate (`review_gate`)
//! is enforced in Rust by `merge_task`, `GitHub::create_pr` and `GitHub::merge`, never by a
//! prompt. Nothing here is a hub tool: only the owner's Tauri commands start a review, a QA
//! run, comment or override a verdict.
//!
//! **Keeping the job live.** The worker has to be able to apply fixes, and a finished job
//! cannot take tasks or be blocked. So while review or QA is on and the gate is not satisfied,
//! `finish_job` refuses to complete a job that has work to check (`finish_blocker`): the hub
//! tool and every auto-run end path (`finalize_if_open`, the default driver) get a refusal and
//! leave the job `Running` (or `Blocked`). Once the gate is satisfied (approved and QA passed,
//! or overridden) the owner calls `complete_after_review`, which merges the reviewed tasks and
//! then finishes the job.
//!
//! The reviewer's read-only rule is enforced by comparing the worktree (HEAD, `git status` and
//! a hash of its content) before and after its run; a change discards the verdict and is
//! restored with git. The launchers have no read-only switch, so the prompt asks for read-only
//! work and the check catches the rest.

use super::engine::ActiveGuard;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::blocked::{finish_refusal, has_live_work};
use super::engine::{JobHandle, OrchestratorState, WorkerContext, WorkerLauncher};
use super::model::{
    AgentState, BlockKind, CheckState, Delivery, Job, JobEvent, JobStatus, Task, TaskStatus,
    WorkerSpec, now_secs,
};
use super::routing::RouteInfo;
use super::tools::{FinishJobInput, MergeTaskInput};
use crate::chats::claude::shorten;
use crate::chats::handoff::redact_secrets;
use crate::github::{Sent, tail_excerpt};
use crate::harness::cancel::CancelToken;
use crate::providers::ProviderEvent;
use crate::store::RoleKind;
use crate::workspace::MergeOutcome;
use crate::workspace::git::{GIT_TIMEOUT, normalize_git_path, run_command, run_git_ok};

/// How many review rounds a job gets before it is blocked for the owner.
pub const DEFAULT_MAX_ROUNDS: u8 = 3;
/// How long a review round may run by default (0 = no limit).
pub const DEFAULT_TIMEOUT_MINUTES: u32 = 20;
/// `state.error` of a round whose reviewer did not answer in time.
pub const REVIEW_TIMEOUT_ERROR: &str = "Reviewer did not answer";
/// `state.error` of a round the owner stopped.
pub const REVIEW_STOPPED_ERROR: &str = "Review stopped.";
/// Longest text kept for a summary or comment (agents can be chatty).
const MAX_TEXT: usize = 2_000;
const MAX_PATH: usize = 300;
/// One QA check may run this long before it is killed and counted as failed.
const QA_CHECK_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const QA_LOG_LINES: usize = 40;
const QA_LOG_BYTES: usize = 4_000;

/// Start of the refusal texts of the gate; `is_gate_refusal` tells them apart from other errors.
pub const REVIEW_PENDING: &str = "review pending";
pub const QA_PENDING: &str = "QA pending";
/// Why a send-back is refused for a task whose review the owner skipped.
pub const SKIPPED_SEND_BACK: &str = "The review of this task was skipped, so it cannot be sent back as a review finding. Give the agent a new task instead, or take over.";

// ---- Data model -----------------------------------------------------------------------------

/// What a job asks of review and QA.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReviewConfig {
    pub review: bool,
    pub qa: bool,
    pub max_rounds: u8,
    /// A roster agent (by id or role) the owner wants as reviewer; empty means "pick one".
    pub reviewer_role: Option<String>,
    /// Minutes a review round may run before the reviewer is stopped and the job is blocked;
    /// 0 means no limit.
    pub timeout_minutes: u32,
}

impl Default for ReviewConfig {
    fn default() -> Self {
        Self {
            review: true,
            qa: true,
            max_rounds: DEFAULT_MAX_ROUNDS,
            reviewer_role: None,
            timeout_minutes: DEFAULT_TIMEOUT_MINUTES,
        }
    }
}

/// Per-job handle on the running review round: the reviewer's own cancel token and why it
/// was cancelled. Kept on the `JobHandle`; cancelling it never touches the job's token.
#[derive(Default)]
pub(super) struct ReviewControl {
    cancel: Option<CancelToken>,
    stopped: bool,
    timed_out: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReviewVerdict {
    Approved,
    ChangesRequested,
}

/// One review request and its answer. A round opened by an owner comment on an approved
/// verdict has `reviewer_id` `"user"`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewRound {
    pub n: u32,
    pub reviewer_id: String,
    pub provider: String,
    pub model: String,
    pub verdict: ReviewVerdict,
    pub summary: String,
    pub started_at: u64,
    pub ended_at: u64,
    /// The commit the reviewer read.
    pub base_commit: String,
}

/// Which side of the diff a comment is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommentSide {
    Old,
    New,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    Must,
    Suggestion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CommentStatus {
    Open,
    /// Sent to the worker; waiting for the next review.
    Fixing,
    Fixed,
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CommentAuthor {
    Agent {
        id: String,
        provider: String,
        model: String,
    },
    User,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewComment {
    pub id: String,
    /// The round it belongs to (0 when written before any review).
    pub round: u32,
    pub path: String,
    pub line: u32,
    pub side: CommentSide,
    pub author: CommentAuthor,
    pub severity: Severity,
    pub text: String,
    pub status: CommentStatus,
    pub reply_to: Option<String>,
}

/// One check of a QA run: the state, exit code, time and the end of its output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QaCheck {
    pub name: String,
    pub command: String,
    pub state: CheckState,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub log_tail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QaRun {
    pub n: u32,
    /// How many review rounds existed when it started; a later round makes it stale.
    #[serde(default)]
    pub after_round: u32,
    pub started_at: u64,
    /// `None` while it runs.
    pub ended_at: Option<u64>,
    pub checks: Vec<QaCheck>,
    pub passed: bool,
}

/// The owner accepted the work without an approval or a green QA run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Override {
    pub by: String,
    pub reason: String,
    pub at: u64,
}

/// A step of the gate the owner can skip for one task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GateStep {
    Review,
    Qa,
}

/// The owner skipped a step of the gate for one task: who and when. Counts as the step done for
/// that task only; a later task (a fix, say) has to pass the gate again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StepSkip {
    pub step: GateStep,
    pub task_id: String,
    /// Always `"user"`: nothing but the owner's command skips a step.
    pub by: String,
    /// UNIX seconds.
    pub at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReviewState {
    pub config: ReviewConfig,
    pub rounds: Vec<ReviewRound>,
    /// Agent and owner comments in one list (one thread).
    pub comments: Vec<ReviewComment>,
    pub qa_runs: Vec<QaRun>,
    #[serde(rename = "override")]
    pub override_: Option<Override>,
    /// Steps the owner skipped, per task; old job files have none.
    pub skips: Vec<StepSkip>,
    pub writer_provider: Option<String>,
    pub writer_model: Option<String>,
    /// Why no review can start (shown as a warning), if so.
    pub review_blocker: Option<String>,
    /// A reviewer is running now.
    pub reviewing: bool,
    /// A QA run is running now.
    pub qa_running: bool,
    /// The last thing that went wrong (a reviewer that failed, a message that wasn't delivered).
    pub error: Option<String>,
}

impl Default for ReviewState {
    fn default() -> Self {
        Self::new(ReviewConfig::default())
    }
}

impl ReviewState {
    pub fn new(config: ReviewConfig) -> Self {
        Self {
            config,
            rounds: Vec::new(),
            comments: Vec::new(),
            qa_runs: Vec::new(),
            override_: None,
            skips: Vec::new(),
            writer_provider: None,
            writer_model: None,
            review_blocker: None,
            reviewing: false,
            qa_running: false,
            error: None,
        }
    }

    /// The state of a job from before this feature: nothing is required of it.
    fn legacy() -> Self {
        Self::new(ReviewConfig {
            review: false,
            qa: false,
            ..ReviewConfig::default()
        })
    }

    /// The verdict that counts now: the last round's (an owner comment on an approval adds a
    /// `ChangesRequested` round).
    pub fn latest_verdict(&self) -> Option<ReviewVerdict> {
        self.rounds.last().map(|r| r.verdict)
    }

    /// Whether the owner skipped `step` for `task_id`.
    pub fn skipped(&self, step: GateStep, task_id: Option<&str>) -> bool {
        task_id.is_some_and(|id| self.skips.iter().any(|s| s.step == step && s.task_id == id))
    }

    /// The review step is satisfied for the task `task_id`: off, overridden, skipped or approved.
    fn review_ok(&self, task_id: Option<&str>) -> bool {
        !self.config.review
            || self.override_.is_some()
            || self.skipped(GateStep::Review, task_id)
            || self.latest_verdict() == Some(ReviewVerdict::Approved)
    }

    fn qa_ok(&self, task_id: Option<&str>) -> bool {
        !self.config.qa
            || self.override_.is_some()
            || self.skipped(GateStep::Qa, task_id)
            || self
                .qa_runs
                .last()
                .is_some_and(|r| r.passed && r.after_round as usize == self.rounds.len())
    }

    fn next_comment_id(&self) -> String {
        format!("c{}", self.comments.len() + 1)
    }
}

/// `Ok` when the work may be merged and opened as a pull request: review is off, or the latest
/// verdict is Approved, or the owner overrode it; and QA is off, or the latest QA run passed
/// after the latest review, or the owner overrode it. The error names the missing step. A job
/// without review state (saved before T-092) is not gated.
pub fn review_gate(job: &Job) -> Result<(), String> {
    let Some(state) = &job.review else {
        return Ok(());
    };
    let task = gate_task(job).map(|t| t.id.as_str());
    if !state.review_ok(task) {
        let why = match state.latest_verdict() {
            None => "no reviewer has looked at the work yet",
            Some(_) => "the latest review asked for changes",
        };
        return Err(format!(
            "{REVIEW_PENDING}: {why}. Run the review and get it approved first, or override the verdict."
        ));
    }
    if !state.qa_ok(task) {
        let why = match state.qa_runs.last() {
            None => "QA has not run yet",
            Some(r) if !r.passed && r.ended_at.is_some() => "the latest QA run failed",
            Some(r) if r.ended_at.is_none() => "QA is still running",
            Some(_) => "QA has not run since the latest review",
        };
        return Err(format!(
            "{QA_PENDING}: {why}. Run QA and get it passing first, or override."
        ));
    }
    Ok(())
}

/// The task the gate is about: the latest one waiting in Review, else the latest task. Review,
/// QA and the owner's skips all refer to it.
pub fn gate_task(job: &Job) -> Option<&Task> {
    job.tasks
        .iter()
        .rev()
        .find(|t| t.status == TaskStatus::Review)
        .or(job.tasks.last())
}

/// The branch of the work that waits in Review: where a fix has to start, because it is not on the job branch yet.
/// `None` once everything is merged. A failed or cancelled try after it does not count.
pub fn waiting_branch(job: &Job) -> Option<String> {
    gate_task(job)
        .filter(|t| t.status == TaskStatus::Review)
        .and_then(|t| t.branch.clone())
}

/// What the owner has to do now, if the job idles on the gate: a finished task waits in Review,
/// nothing runs (no worker, review or QA run, no other blocked task) and the gate is not
/// satisfied. `ReviewPending` while the review step is open, `ReviewCap` when its rounds are
/// used up, `QaPending` once review is done (approved, skipped, overridden or off) and QA is
/// open; a failed QA run is `QaPending` with a reason that starts "QA failed". The reason is
/// one short line. Pure: the engine calls it after every change that can matter (`sync_gate`)
/// and when a saved job is loaded.
pub fn gate_block(job: &Job) -> Option<(BlockKind, String)> {
    let state = job.review.as_ref()?;
    if job.status.is_terminal() || state.reviewing || state.qa_running {
        return None;
    }
    if has_live_work(job, false) || job.tasks.iter().any(|t| t.status == TaskStatus::Blocked) {
        return None;
    }
    let task = job
        .tasks
        .iter()
        .rev()
        .find(|t| t.status == TaskStatus::Review)?;
    let id = Some(task.id.as_str());
    if !state.review_ok(id) {
        if state.latest_verdict() == Some(ReviewVerdict::ChangesRequested)
            && state.rounds.len() >= usize::from(state.config.max_rounds)
        {
            return Some((
                BlockKind::ReviewCap,
                format!(
                    "Review used its {} rounds. Override the verdict or take over.",
                    state.config.max_rounds
                ),
            ));
        }
        let reason = if state.rounds.is_empty() {
            "Ready for review. Run the review or skip it."
        } else {
            "Changed since the last review. Run the review again or skip it."
        };
        return Some((BlockKind::ReviewPending, reason.into()));
    }
    if !state.qa_ok(id) {
        let reason = match state.qa_runs.last() {
            None => "Ready for QA. Run QA or skip it.",
            Some(r) if !r.passed && r.ended_at.is_some() => {
                "QA failed. Run QA again, send the failure to the agent or skip it."
            }
            Some(_) => "QA has not run on the latest version. Run QA or skip it.",
        };
        return Some((BlockKind::QaPending, reason.into()));
    }
    None
}

/// The prompt for a job where only the owner's Finish is left (T-162): review or QA is on and both
/// are settled, a task waits to be merged and nothing runs. Called by `BlockBook::sync_gate` once
/// the lead has ended, as a lead that still works merges and finishes by itself.
pub fn finish_block(job: &Job) -> Option<(BlockKind, String)> {
    let state = job.review.as_ref()?;
    let waits = job.tasks.iter().any(|t| t.status == TaskStatus::Review);
    let busy = state.reviewing
        || state.qa_running
        || has_live_work(job, false)
        || job.tasks.iter().any(|t| t.status == TaskStatus::Blocked);
    if job.status.is_terminal() || !(state.config.review || state.config.qa) || busy || !waits {
        return None;
    }
    review_gate(job).ok()?;
    Some((
        BlockKind::ReadyToFinish,
        "Nothing is left to check. Finish the job to merge the work.".into(),
    ))
}

/// Whether `message` is a refusal from the gate (and not another error).
pub fn is_gate_refusal(message: &str) -> bool {
    message.starts_with(REVIEW_PENDING) || message.starts_with(QA_PENDING)
}

/// Why `finish_job` must not complete the job yet, if so: there is work to check and the gate
/// is not satisfied. A job with no finished task has nothing to review and may end.
pub(super) fn finish_blocker(job: &Job) -> Option<String> {
    let has_work = job
        .tasks
        .iter()
        .any(|t| matches!(t.status, TaskStatus::Review | TaskStatus::Done));
    if !has_work {
        return None;
    }
    review_gate(job).err().map(|why| {
        format!(
            "{REVIEW_PENDING}: approve + QA required first (or override). {why} The job stays open for the owner to review it; stop now and do not call finish_job again."
        )
    })
}

// ---- Choosing the reviewer ------------------------------------------------------------------

fn norm_provider(provider: &str) -> String {
    provider
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

/// The agent that reviews: a different provider than the writer, or the same provider with a
/// different model. The owner's `reviewer_role` (an agent id or role) narrows the choice; else
/// the first reviewer in roster order that qualifies is used.
pub(super) fn pick_reviewer(
    agents: &[AgentState],
    specs: &HashMap<String, WorkerSpec>,
    config: &ReviewConfig,
    writer: Option<(&str, &str)>,
) -> Result<WorkerSpec, String> {
    let wanted = config
        .reviewer_role
        .as_deref()
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let candidates: Vec<&WorkerSpec> = agents
        .iter()
        .filter_map(|a| specs.get(&a.id))
        .filter(|w| match wanted {
            Some(r) => w.id == r || w.role.eq_ignore_ascii_case(r),
            None => w.kind() == RoleKind::Reviewer,
        })
        .collect();
    if candidates.is_empty() {
        return Err(match wanted {
            Some(r) => format!(
                "No agent in the roster matches the reviewer '{r}'. Pick another reviewer or turn review off for this job."
            ),
            None => "No reviewer agent in the roster. Add an agent with the Reviewer role, or turn review off for this job.".into(),
        });
    }
    let Some((provider, model)) = writer else {
        return Ok(candidates[0].clone());
    };
    candidates
        .into_iter()
        .find(|c| {
            norm_provider(&c.provider) != norm_provider(provider)
                || !c.model.trim().eq_ignore_ascii_case(model.trim())
        })
        .cloned()
        .ok_or_else(|| {
            format!(
                "The reviewer must run on a different provider than the writer ({provider}), or on the same provider with a different model than {model}. No reviewer in the roster qualifies; add one or turn review off for this job."
            )
        })
}

/// `pick_reviewer` for one task: when the routing rule that routed it names a reviewer (T-093),
/// that agent (id or role) takes the place of the job's `reviewer_role`. The different-provider
/// rule still applies, so a rule can never bypass it; a failure names the rule.
pub(super) fn pick_reviewer_for(
    agents: &[AgentState],
    specs: &HashMap<String, WorkerSpec>,
    config: &ReviewConfig,
    route: Option<&RouteInfo>,
    writer: Option<(&str, &str)>,
) -> Result<WorkerSpec, String> {
    let over = route
        .and_then(|r| r.reviewer.as_deref())
        .map(str::trim)
        .filter(|r| !r.is_empty());
    let Some(over) = over else {
        return pick_reviewer(agents, specs, config, writer);
    };
    let config = ReviewConfig {
        reviewer_role: Some(over.to_string()),
        ..config.clone()
    };
    pick_reviewer(agents, specs, &config, writer).map_err(|why| {
        match route.and_then(|r| r.rule_name.as_deref()) {
            Some(rule) => format!("Routing rule '{rule}' asks for reviewer '{over}'. {why}"),
            None => why,
        }
    })
}

/// The provider and model of whoever wrote the latest task.
fn latest_writer(job: &Job, specs: &HashMap<String, WorkerSpec>) -> Option<(String, String)> {
    let task = job.tasks.last()?;
    let spec = specs.get(&task.assignee_id)?;
    Some((spec.provider.clone(), spec.model.clone()))
}

/// Sets `review_blocker` from the roster and the latest writer.
pub(super) fn refresh_blocker(job: &mut Job, specs: &HashMap<String, WorkerSpec>) {
    let writer = latest_writer(job, specs);
    let Some(state) = job.review.as_mut() else {
        return;
    };
    state.review_blocker = if state.config.review {
        pick_reviewer_for(
            &job.agents,
            specs,
            &state.config,
            job.tasks.last().and_then(|t| t.routed_by.as_ref()),
            writer.as_ref().map(|(p, m)| (p.as_str(), m.as_str())),
        )
        .err()
    } else {
        None
    };
    if let Some((p, m)) = writer {
        state.writer_provider = Some(p);
        state.writer_model = Some(m);
    }
}

/// The state a new job starts with.
pub(super) fn initial_state(
    review: Option<bool>,
    qa: Option<bool>,
    job: &mut Job,
    specs: &HashMap<String, WorkerSpec>,
) {
    job.review = Some(ReviewState::new(ReviewConfig {
        review: review.unwrap_or(true),
        qa: qa.unwrap_or(true),
        ..ReviewConfig::default()
    }));
    refresh_blocker(job, specs);
}

// ---- What the reviewer answers --------------------------------------------------------------

/// One comment as the reviewer wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawComment {
    pub path: String,
    pub line: u32,
    pub side: CommentSide,
    pub severity: Severity,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewOutput {
    pub verdict: ReviewVerdict,
    pub summary: String,
    pub comments: Vec<RawComment>,
}

/// Reads the reviewer's answer: the last JSON object in `text` that has a `verdict`, wherever
/// it sits (after prose or inside a code fence). Rejects a missing or unknown verdict and
/// comments without a path or text, with a message that says what is wrong.
pub fn parse_review_output(text: &str) -> Result<ReviewOutput, String> {
    let mut found: Option<Value> = None;
    let mut at = 0;
    while let Some(rel) = text[at..].find('{') {
        let start = at + rel;
        let mut stream = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>();
        match stream.next() {
            Some(Ok(value)) if value.get("verdict").is_some() => {
                at = start + stream.byte_offset().max(1);
                found = Some(value);
            }
            _ => at = start + 1,
        }
    }
    let value = found.ok_or_else(|| {
        "The reviewer did not end with a JSON object holding a verdict.".to_string()
    })?;

    let verdict_text = value["verdict"].as_str().unwrap_or("");
    let key: String = verdict_text
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    let verdict = match key.as_str() {
        "approved" | "approve" => ReviewVerdict::Approved,
        "changesrequested" | "requestchanges" | "changesrequest" => ReviewVerdict::ChangesRequested,
        _ => {
            return Err(format!(
                "The reviewer's verdict '{verdict_text}' is not 'approved' or 'changes_requested'."
            ));
        }
    };
    let summary = clip(
        &redact_secrets(value["summary"].as_str().unwrap_or("").trim()),
        MAX_TEXT,
    );

    let mut comments = Vec::new();
    match &value["comments"] {
        Value::Null => {}
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                let n = i + 1;
                let path = item["path"].as_str().unwrap_or("").trim();
                if path.is_empty() {
                    return Err(format!("The reviewer's comment {n} has no path."));
                }
                let text = item["text"].as_str().unwrap_or("").trim();
                if text.is_empty() {
                    return Err(format!("The reviewer's comment {n} has no text."));
                }
                let line = match &item["line"] {
                    Value::Number(num) => num.as_u64().unwrap_or(0),
                    Value::String(s) => s.trim().parse().unwrap_or(0),
                    _ => 0,
                };
                let side = match item["side"]
                    .as_str()
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("old" | "left" | "removed") => CommentSide::Old,
                    _ => CommentSide::New,
                };
                let severity = match item["severity"]
                    .as_str()
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("must" | "error" | "blocker" | "major") => Severity::Must,
                    _ => Severity::Suggestion,
                };
                comments.push(RawComment {
                    path: clip(path, MAX_PATH),
                    line: u32::try_from(line).unwrap_or(u32::MAX),
                    side,
                    severity,
                    text: clip(&redact_secrets(text), MAX_TEXT),
                });
            }
        }
        _ => return Err("The reviewer's 'comments' is not a list.".into()),
    }
    if verdict == ReviewVerdict::Approved && comments.iter().any(|c| c.severity == Severity::Must) {
        return Err("The reviewer approved but left a must-fix comment.".into());
    }
    Ok(ReviewOutput {
        verdict,
        summary,
        comments,
    })
}

fn clip(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

// ---- The reviewer and QA runner seams -------------------------------------------------------

/// What a reviewer run is given.
pub struct ReviewRequest {
    pub job_id: String,
    pub round: u32,
    /// The worktree to read.
    pub dir: PathBuf,
    pub task_id: String,
    pub agent: WorkerSpec,
    pub prompt: String,
    pub launcher: Arc<dyn WorkerLauncher>,
    pub cancel: CancelToken,
    /// USD the job has spent through API keys so far, so the reviewer gets only what is left
    /// of the cost limit as its own budget (T-073).
    pub job_api_cost_usd: f64,
}

/// Runs one review and returns its parsed answer. Injectable like the worker launchers; the
/// engine, not the reviewer, enforces that the worktree stays untouched.
pub trait Reviewer: Send + Sync {
    fn review(&self, request: &ReviewRequest) -> Result<ReviewOutput, String>;
}

/// Launches the reviewer agent through the job's worker launchers and parses what it answers.
pub struct LauncherReviewer;

impl Reviewer for LauncherReviewer {
    fn review(&self, request: &ReviewRequest) -> Result<ReviewOutput, String> {
        let agent = &request.agent;
        let running = request.launcher.launch(WorkerContext {
            job_id: request.job_id.clone(),
            task_id: request.task_id.clone(),
            agent_id: agent.id.clone(),
            role: agent.role.clone(),
            provider: agent.provider.clone(),
            model: agent.model.clone(),
            effort: agent.effort.clone(),
            harness: agent.harness.clone(),
            prompt: request.prompt.clone(),
            worktree_path: request.dir.clone(),
            mcp_config_path: None,
            cancel: request.cancel.clone(),
            job_api_cost_usd: request.job_api_cost_usd,
            full_access: false,
            read_only: true,
            runtime_limit_hit: Default::default(),
        })?;
        let (events, cancel_run) = running.into_parts();
        request.cancel.register(cancel_run);
        let mut response = None;
        let mut error = None;
        for event in events {
            match event {
                ProviderEvent::Done { response: r } => response = Some(r),
                ProviderEvent::Failed { error: e } => error = Some(e),
                ProviderEvent::Cancelled => error = Some("The review was cancelled.".into()),
                _ => {}
            }
        }
        if let Some(e) = error {
            return Err(format!("The reviewer failed: {e}"));
        }
        let response = response.ok_or("The reviewer ended without an answer.")?;
        parse_review_output(&response)
    }
}

/// One check QA will run, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaPlanItem {
    pub name: String,
    pub command: String,
    /// Where it runs.
    pub cwd: PathBuf,
}

/// What one check did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QaOutcome {
    /// `None` when it could not start or timed out.
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    pub log: String,
}

/// Plans and runs the QA checks. Injectable; the real one runs the repo's own commands.
pub trait QaRunner: Send + Sync {
    fn plan(&self, dir: &Path) -> Vec<QaPlanItem>;
    fn run(&self, item: &QaPlanItem) -> QaOutcome;
}

/// The checks of the repo's CI, run with `std::process::Command` one after another: the npm
/// scripts the repo defines, then the Rust checks of `src-tauri/` (or the root).
pub struct CommandQaRunner;

/// The checks a repo asks for, from its `package.json` scripts and `Cargo.toml`.
pub fn derive_plan(dir: &Path) -> Vec<QaPlanItem> {
    let mut items = Vec::new();
    if let Ok(text) = std::fs::read_to_string(dir.join("package.json")) {
        let scripts = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| v.get("scripts").cloned())
            .unwrap_or(Value::Null);
        for (name, script) in [
            ("Frontend format", "format:check"),
            ("Frontend lint", "lint"),
            ("Typecheck", "typecheck"),
            ("Build frontend", "build"),
        ] {
            if scripts.get(script).is_some() {
                items.push(QaPlanItem {
                    name: name.into(),
                    command: format!("npm run {script}"),
                    cwd: dir.to_path_buf(),
                });
            }
        }
    }
    let rust_dir = [dir.join("src-tauri"), dir.to_path_buf()]
        .into_iter()
        .find(|d| d.join("Cargo.toml").is_file());
    if let Some(cwd) = rust_dir {
        for (name, command) in [
            ("Rust format", "cargo fmt --check"),
            ("Rust lint", "cargo clippy --all-targets -- -D warnings"),
            ("Rust tests", "cargo test"),
        ] {
            items.push(QaPlanItem {
                name: name.into(),
                command: command.into(),
                cwd: cwd.clone(),
            });
        }
    }
    items
}

impl QaRunner for CommandQaRunner {
    fn plan(&self, dir: &Path) -> Vec<QaPlanItem> {
        derive_plan(dir)
    }

    fn run(&self, item: &QaPlanItem) -> QaOutcome {
        let started = Instant::now();
        #[cfg(windows)]
        let mut cmd = {
            let mut cmd = Command::new("cmd");
            cmd.arg("/C").arg(&item.command);
            cmd
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut cmd = Command::new("sh");
            cmd.arg("-c").arg(&item.command);
            cmd
        };
        cmd.current_dir(&item.cwd);
        let (exit_code, log) = match run_command(cmd, &item.name, QA_CHECK_TIMEOUT) {
            Ok(out) => (out.code, format!("{}\n{}", out.stdout, out.stderr)),
            Err(e) => (None, e),
        };
        QaOutcome {
            exit_code,
            duration_ms: started.elapsed().as_millis() as u64,
            log,
        }
    }
}

// ---- Keeping the worktree untouched ---------------------------------------------------------

/// What a worktree looked like: HEAD, `git status --porcelain` and a hash of every file's
/// content (so an edit to an already modified file shows too).
#[derive(Debug, Clone, PartialEq, Eq)]
struct TreeSnapshot {
    head: String,
    status: String,
    tree: String,
}

static TEMP_INDEX: AtomicU64 = AtomicU64::new(0);

/// Hashes the worktree's content (ignored files left out) into a tree object through a
/// throwaway index, so the real index is not touched.
fn content_tree(dir: &Path) -> Result<String, String> {
    let index = std::env::temp_dir().join(format!(
        "hub-review-{}-{}.idx",
        std::process::id(),
        TEMP_INDEX.fetch_add(1, Ordering::Relaxed)
    ));
    let git = |args: &[&str]| {
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(normalize_git_path(dir))
            .args(args)
            .env("GIT_INDEX_FILE", &index)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_OPTIONAL_LOCKS", "0");
        run_command(cmd, "git", GIT_TIMEOUT)
    };
    let result = (|| {
        let add = git(&["add", "-A"])?;
        if !add.success() {
            return Err(add.combined_error());
        }
        let tree = git(&["write-tree"])?;
        if !tree.success() {
            return Err(tree.combined_error());
        }
        Ok(tree.stdout.trim().to_string())
    })();
    let _ = std::fs::remove_file(&index);
    result
}

fn snapshot_tree(dir: &Path) -> Result<TreeSnapshot, String> {
    Ok(TreeSnapshot {
        head: run_git_ok(dir, ["rev-parse", "HEAD"])?,
        status: run_git_ok(dir, ["status", "--porcelain"])?,
        tree: content_tree(dir)?,
    })
}

/// Puts the worktree back to `before`: HEAD, tracked and untracked files as they were.
fn restore_tree(dir: &Path, before: &TreeSnapshot) -> Result<(), String> {
    run_git_ok(dir, ["reset", "--hard", &before.head])?;
    run_git_ok(dir, ["clean", "-fd"])?;
    let head_tree = run_git_ok(dir, ["rev-parse", "HEAD^{tree}"])?;
    if head_tree != before.tree {
        // The worker's own uncommitted work: bring it back, then unstage it again.
        run_git_ok(dir, ["checkout", &before.tree, "--", "."])?;
        run_git_ok(dir, ["reset", "-q"])?;
    }
    Ok(())
}

/// Compares the worktree with `before`; on a difference puts it back and returns what changed.
fn undo_changes(dir: &Path, before: &TreeSnapshot) -> Option<String> {
    let changed = match snapshot_tree(dir) {
        Ok(after) if &after == before => return None,
        Ok(after) => after.status,
        Err(e) => e,
    };
    let restored = match restore_tree(dir, before) {
        Ok(()) => "restored",
        Err(_) => "could not be restored",
    };
    Some(format!("{} ({restored})", shorten(changed.trim(), 200)))
}

// ---- Messages to the worker -----------------------------------------------------------------

pub(crate) fn merge_hint(task_branch: Option<&str>) -> String {
    match task_branch {
        Some(b) => format!(
            "\n\nYour reviewed work is on branch `{b}`. Start by running `git merge {b}` in your worktree so your fixes sit on top of it, then apply the fixes and commit."
        ),
        None => String::new(),
    }
}

fn comment_line(c: &ReviewComment) -> String {
    let who = match &c.author {
        CommentAuthor::Agent { .. } => "reviewer",
        CommentAuthor::User => "owner",
    };
    let place = if c.path.is_empty() {
        "general".to_string()
    } else if c.line > 0 {
        format!("{}:{}", c.path, c.line)
    } else {
        c.path.clone()
    };
    format!("- [{place}] ({who}) {}", c.text)
}

/// The message that asks the worker to fix what review found.
pub fn fix_message(
    round: u32,
    summary: &str,
    task_branch: Option<&str>,
    comments: &[&ReviewComment],
) -> String {
    let mut out = format!("Review round {round} asked for changes.");
    if !summary.trim().is_empty() {
        out.push_str(&format!("\n\n{}", summary.trim()));
    }
    if !comments.is_empty() {
        out.push_str("\n\nFix these:\n");
        out.push_str(
            &comments
                .iter()
                .map(|c| comment_line(c))
                .collect::<Vec<_>>()
                .join("\n"),
        );
    }
    out.push_str(&merge_hint(task_branch));
    out.push_str("\nTouch nothing unrelated; the work is reviewed again afterwards.");
    out
}

/// The message that sends a failing QA check to the worker: the command, its exit code and the
/// end of its output.
pub fn qa_failure_message(task_branch: Option<&str>, check: &QaCheck) -> String {
    let code = check
        .exit_code
        .map_or("none (did not finish)".to_string(), |c| c.to_string());
    let mut out = format!(
        "QA failed on the check '{}'.\n\nCommand: {}\nExit code: {code}\n",
        check.name, check.command
    );
    if !check.log_tail.trim().is_empty() {
        out.push_str(&format!(
            "\nEnd of its output:\n{}\n",
            check.log_tail.trim()
        ));
    }
    out.push_str(&merge_hint(task_branch));
    out.push_str("\nFix the cause, run the command yourself to see it pass, and commit. QA runs again afterwards; no new review is needed.");
    out
}

/// The prompt of a reviewer run.
fn review_prompt(job: &Job, plan: &ReviewPlan, previous_open: &[ReviewComment]) -> String {
    let mut out = format!(
        "You are the code reviewer for a build job. This is review round {} of {}.\n\n\
Job goal: {}\nTask under review: {}\n{}\n\n\
Rules:\n\
- Work READ-ONLY. Do not edit, create, delete or move any file, do not run formatters or fixers, do not commit, do not switch branches. Use read commands only (`git diff`, `git log`, `git show`, reading files). Anything you change is discarded and your review is thrown away.\n\
- Read the change with `git diff {}...HEAD` and `git status` in this worktree (uncommitted edits count).\n\
- Judge correctness, missing tests, security and whether it does what the task asked. Style nits are suggestions, not must-fix.\n",
        plan.round,
        plan.max_rounds,
        shorten(job.goal.trim(), 400),
        shorten(plan.task_title.trim(), 200),
        shorten(plan.task_description.trim(), 1_200),
        job.job_branch,
    );
    if let Some(summary) = &plan.task_summary {
        out.push_str(&format!(
            "\nThe worker said: {}\n",
            shorten(summary.trim(), 800)
        ));
    }
    if !previous_open.is_empty() {
        out.push_str("\nEarlier comments to check again (say in your summary which are fixed):\n");
        for c in previous_open {
            out.push_str(&format!("{}\n", comment_line(c)));
        }
    }
    out.push_str(
        "\nEnd your answer with exactly one JSON object and nothing after it:\n\
{\"verdict\":\"approved\"|\"changes_requested\",\"summary\":\"one short paragraph\",\"comments\":[{\"path\":\"src/a.rs\",\"line\":12,\"side\":\"new\"|\"old\",\"severity\":\"must\"|\"suggestion\",\"text\":\"what is wrong and what to do\"}]}\n\
Use \"approved\" only when nothing must be fixed; an approval has no \"must\" comments.",
    );
    out
}

// ---- Engine side ----------------------------------------------------------------------------

/// What a review round needs, taken under the job lock.
struct ReviewPlan {
    round: u32,
    max_rounds: u8,
    reviewer: WorkerSpec,
    dir: PathBuf,
    task_title: String,
    task_description: String,
    task_summary: Option<String>,
    task_branch: Option<String>,
}

enum Start {
    Go(Box<ReviewPlan>),
    Refused(String),
}

/// What to do once a round's result is stored.
enum Followup {
    None,
    /// Send the open must-fix comments to the worker.
    Deliver {
        round: u32,
        summary: String,
    },
    /// The round cap was reached with changes still requested.
    Cap {
        reason: String,
    },
    /// The reviewer did not answer in time.
    TimedOut {
        reason: String,
    },
}

/// What the owner types into a diff comment.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewComment {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub line: u32,
    #[serde(default = "default_side")]
    pub side: CommentSide,
    #[serde(default = "default_severity")]
    pub severity: Severity,
    pub text: String,
    #[serde(default)]
    pub reply_to: Option<String>,
}

fn default_side() -> CommentSide {
    CommentSide::New
}

fn default_severity() -> Severity {
    Severity::Must
}

fn work_dir(job: &Job, merge_dir: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(task) = job.tasks.last()
        && task.status == TaskStatus::Review
        && let Some(path) = &task.worktree_path
    {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return Ok(path);
        }
    }
    merge_dir
        .filter(|p| p.is_dir())
        .map(Path::to_path_buf)
        .ok_or_else(|| "The job's worktree is gone, so there is nothing to check.".to_string())
}

impl OrchestratorState {
    fn merge_dir(&self, handle: &JobHandle) -> Option<PathBuf> {
        handle
            .workspace
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|ws| ws.merge_worktree().to_path_buf())
    }

    /// Runs `change` on the job's review state under the job lock (live jobs) or on the saved
    /// record (jobs of earlier sessions), then saves it and announces it. A job without review
    /// state gets one that asks nothing. `change` should fail before it changes anything.
    fn change_review<R>(
        &self,
        job_id: &str,
        change: impl FnOnce(
            &mut Job,
            &mut ReviewState,
            Option<&HashMap<String, WorkerSpec>>,
        ) -> Result<R, String>,
    ) -> Result<R, String> {
        self.change_review_if(job_id, change, |_| true)
    }

    /// `change_review` that re-evaluates the gate block afterwards (`sync_gate`) only when
    /// `sync` says so for the change's result. A caller that is about to hand the work back to
    /// the worker (fixes follow) says no, so no prompt flashes up in between, and calls
    /// `sync_gate` itself once the worker's task exists.
    fn change_review_if<R>(
        &self,
        job_id: &str,
        change: impl FnOnce(
            &mut Job,
            &mut ReviewState,
            Option<&HashMap<String, WorkerSpec>>,
        ) -> Result<R, String>,
        sync: impl FnOnce(&R) -> bool,
    ) -> Result<R, String> {
        if let Ok(handle) = self.get_handle(job_id) {
            let (out, snapshot, gate_event) = {
                let mut guard = handle.job.lock().unwrap_or_else(|e| e.into_inner());
                let job: &mut Job = &mut guard;
                let had = job.review.is_some();
                let mut state = job.review.take().unwrap_or_else(ReviewState::legacy);
                let out = change(job, &mut state, Some(&handle.specs));
                let snapshot = state.clone();
                if out.is_ok() || had {
                    job.review = Some(state);
                }
                if out.is_ok() {
                    job.updated_at = now_secs();
                }
                let gate_event = match &out {
                    Ok(result) if sync(result) => handle.sync_gate(job),
                    _ => None,
                };
                (out, snapshot, gate_event)
            };
            let out = out?;
            handle.emit(JobEvent::ReviewUpdated {
                job_id: job_id.to_string(),
                review: snapshot,
            });
            if let Some(event) = gate_event {
                handle.emit(event);
            }
            return Ok(out);
        }
        let (_, out) = self.update_pr(job_id, |job| {
            let had = job.review.is_some();
            let mut state = job.review.take().unwrap_or_else(ReviewState::legacy);
            let out = change(job, &mut state, None);
            if out.is_ok() || had {
                job.review = Some(state);
            }
            out
        })?;
        out
    }

    /// The job's review state; a job from before T-092 asks nothing.
    pub fn get_review_state(&self, job_id: &str) -> Result<ReviewState, String> {
        if let Ok(handle) = self.get_handle(job_id) {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner()).clone();
            refresh_blocker(&mut job, &handle.specs);
            return Ok(job.review.unwrap_or_else(ReviewState::legacy));
        }
        Ok(self
            .get_job(job_id)?
            .review
            .unwrap_or_else(ReviewState::legacy))
    }

    /// Turns review and QA on or off for a job that is still live.
    pub fn set_review_config(
        &self,
        job_id: &str,
        review: bool,
        qa: bool,
    ) -> Result<ReviewState, String> {
        self.change_review(job_id, |job, state, specs| {
            if job.status.is_terminal() {
                return Err("The job has finished; review and QA can no longer be changed.".into());
            }
            if state.reviewing || state.qa_running {
                return Err("Wait for the running review or QA to finish first.".into());
            }
            state.config.review = review;
            state.config.qa = qa;
            if let Some(specs) = specs {
                job.review = Some(std::mem::take(state));
                refresh_blocker(job, specs);
                if let Some(updated) = job.review.take() {
                    *state = updated;
                }
            }
            Ok(state.clone())
        })
    }

    /// Starts review round n+1 on a background thread. Only while review is on, the job is
    /// live, no reviewer qualifies-problem exists (`review_blocker`), the latest task is in
    /// Review or Done and no review is running. When it asks for changes the open must-fix
    /// comments go to the worker; when round `max_rounds` still asks for changes the job is
    /// blocked for the owner.
    pub fn request_review(&self, job_id: &str) -> Result<ReviewState, String> {
        let handle = self.get_handle(job_id)?;
        let merge_dir = self.merge_dir(&handle);
        let start = self.change_review(job_id, |job, state, specs| {
            let specs = specs.ok_or("The job is not running.")?;
            if job.status.is_terminal() {
                return Err(
                    "The job has finished, so its work cannot be reviewed any more.".into(),
                );
            }
            if !state.config.review {
                return Err("Review is off for this job.".into());
            }
            if state.reviewing {
                return Err("A review is already running.".into());
            }
            if state.qa_running {
                return Err("QA is running; wait for it to finish.".into());
            }
            if state.override_.is_some() {
                return Err("The owner already overrode the verdict.".into());
            }
            if state.skipped(GateStep::Review, gate_task(job).map(|t| t.id.as_str())) {
                return Err("The review was skipped for this task.".into());
            }
            if state.rounds.len() >= state.config.max_rounds as usize {
                return Err(format!(
                    "The review used its {} rounds. Override the verdict or take over.",
                    state.config.max_rounds
                ));
            }
            let task = job
                .tasks
                .last()
                .ok_or("No task has been assigned yet, so there is nothing to review.")?;
            if !matches!(task.status, TaskStatus::Review | TaskStatus::Done) {
                return Err(format!(
                    "The latest task is {:?}; the review starts when the worker has finished it.",
                    task.status
                ));
            }
            let dir = work_dir(job, merge_dir.as_deref())?;
            let task = job.tasks.last().ok_or("No task")?.clone();
            let writer = specs
                .get(&task.assignee_id)
                .map(|w| (w.provider.clone(), w.model.clone()));
            let picked = pick_reviewer_for(
                &job.agents,
                specs,
                &state.config,
                task.routed_by.as_ref(),
                writer.as_ref().map(|(p, m)| (p.as_str(), m.as_str())),
            );
            let reviewer = match picked {
                Ok(r) => r,
                Err(why) => {
                    state.review_blocker = Some(why.clone());
                    return Ok(Start::Refused(why));
                }
            };
            state.review_blocker = None;
            state.error = None;
            state.reviewing = true;
            *handle.review_ctl.lock().unwrap_or_else(|e| e.into_inner()) = ReviewControl::default();
            if let Some((p, m)) = writer {
                state.writer_provider = Some(p);
                state.writer_model = Some(m);
            }
            Ok(Start::Go(Box::new(ReviewPlan {
                round: state.rounds.len() as u32 + 1,
                max_rounds: state.config.max_rounds,
                reviewer,
                dir,
                task_title: task.title,
                task_description: task.description,
                task_summary: task.summary,
                task_branch: task.branch,
            })))
        })?;
        let plan = match start {
            Start::Go(plan) => *plan,
            Start::Refused(why) => return Err(why),
        };

        handle.inc_active();
        let engine = self.clone();
        let thread_handle = Arc::clone(&handle);
        let id = job_id.to_string();
        std::thread::spawn(move || {
            let _active = ActiveGuard(Arc::clone(&thread_handle));
            let ran = crate::guard::caught("a review round", || {
                engine.run_review_round(&thread_handle, &id, plan);
            });
            if ran.is_none() {
                let _ = engine.change_review(&id, |_, state, _| {
                    state.reviewing = false;
                    state.error = Some("Central had a problem during the review".into());
                    Ok(())
                });
            }
        });
        self.get_review_state(job_id)
    }

    /// One round, on its own thread: run the reviewer, check it left the worktree alone, store
    /// the round and comments, then send the fixes to the worker or block the job.
    fn run_review_round(&self, handle: &Arc<JobHandle>, job_id: &str, plan: ReviewPlan) {
        let started_at = now_secs();
        let base_commit = run_git_ok(&plan.dir, ["rev-parse", "HEAD"]).unwrap_or_default();
        let outcome = self.review_once(handle, job_id, &plan);
        // The gate is re-evaluated here (an approval opens the QA prompt, a failed or stopped
        // round the review prompt) except when something else sets the next state right away:
        // fixes go to the worker, the cap and a timeout set their own block.
        let stored = self.change_review_if(job_id, |job, state, _| {
            state.reviewing = false;
            let output = match outcome {
                Ok(output) => output,
                Err(e) if e == REVIEW_TIMEOUT_ERROR => {
                    state.error = Some(e);
                    return Ok(Followup::TimedOut {
                        reason: format!(
                            "Reviewer did not answer within {} min; the review round was stopped",
                            state.config.timeout_minutes
                        ),
                    });
                }
                Err(e) => {
                    state.error = Some(e);
                    return Ok(Followup::None);
                }
            };
            let n = state.rounds.len() as u32 + 1;
            // What went to the worker last time is now the worker's to have fixed.
            for c in &mut state.comments {
                if c.status == CommentStatus::Fixing {
                    c.status = CommentStatus::Fixed;
                }
            }
            state.rounds.push(ReviewRound {
                n,
                reviewer_id: plan.reviewer.id.clone(),
                provider: plan.reviewer.provider.clone(),
                model: plan.reviewer.model.clone(),
                verdict: output.verdict,
                summary: output.summary.clone(),
                started_at,
                ended_at: now_secs(),
                base_commit: base_commit.clone(),
            });
            for raw in output.comments {
                let id = state.next_comment_id();
                state.comments.push(ReviewComment {
                    id,
                    round: n,
                    path: raw.path,
                    line: raw.line,
                    side: raw.side,
                    author: CommentAuthor::Agent {
                        id: plan.reviewer.id.clone(),
                        provider: plan.reviewer.provider.clone(),
                        model: plan.reviewer.model.clone(),
                    },
                    severity: raw.severity,
                    text: raw.text,
                    status: CommentStatus::Open,
                    reply_to: None,
                });
            }
            let _ = job;
            Ok(match output.verdict {
                ReviewVerdict::Approved => Followup::None,
                ReviewVerdict::ChangesRequested if n >= u32::from(state.config.max_rounds) => {
                    Followup::Cap {
                        reason: format!(
                            "Review stuck after {} rounds: {}",
                            state.config.max_rounds,
                            if output.summary.is_empty() {
                                "changes are still requested"
                            } else {
                                &output.summary
                            }
                        ),
                    }
                }
                ReviewVerdict::ChangesRequested => Followup::Deliver {
                    round: n,
                    summary: output.summary,
                },
            })
        }, |followup| matches!(followup, Followup::None));
        match stored {
            Ok(Followup::None) | Err(_) => {}
            Ok(Followup::Cap { reason }) => {
                if let Err(e) = self.set_blocked(job_id, None, BlockKind::ReviewCap, &reason) {
                    eprintln!("[review] couldn't block job {job_id}: {e}");
                }
            }
            Ok(Followup::TimedOut { reason }) => {
                if let Err(e) = self.set_blocked(job_id, None, BlockKind::Other, &reason) {
                    eprintln!("[review] couldn't block job {job_id}: {e}");
                }
            }
            Ok(Followup::Deliver { round, summary }) => {
                self.deliver_fixes(job_id, round, &summary, plan.task_branch.as_deref());
            }
        }
    }

    /// How long a round may run: the job's setting in minutes, or the test override. `None`
    /// means no limit.
    fn review_limit(&self, handle: &Arc<JobHandle>) -> Option<Duration> {
        if let Some(limit) = self.review_timeout_override() {
            return Some(limit);
        }
        let minutes = handle
            .job
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .review
            .as_ref()
            .map_or(DEFAULT_TIMEOUT_MINUTES, |r| r.config.timeout_minutes);
        (minutes > 0).then(|| Duration::from_secs(u64::from(minutes) * 60))
    }

    /// Owner action: cancels the reviewer of the running round. The round ends without a
    /// verdict and with `error` "Review stopped."; the job stays live and reviewable.
    pub fn stop_review(&self, job_id: &str) -> Result<ReviewState, String> {
        let handle = self.get_handle(job_id)?;
        if !self.get_review_state(job_id)?.reviewing {
            return Err("No review is running.".into());
        }
        let token = {
            let mut ctl = handle.review_ctl.lock().unwrap_or_else(|e| e.into_inner());
            // Set even when the reviewer has no token yet; `review_once` honours it.
            ctl.stopped = true;
            ctl.cancel.clone()
        };
        if let Some(token) = token {
            token.cancel();
        }
        self.get_review_state(job_id)
    }

    /// Runs the reviewer once and makes sure it left the worktree as it found it.
    fn review_once(
        &self,
        handle: &Arc<JobHandle>,
        job_id: &str,
        plan: &ReviewPlan,
    ) -> Result<ReviewOutput, String> {
        let launcher = self.lookup_launcher(&plan.reviewer.provider)?;
        let before = snapshot_tree(&plan.dir)?;
        let (job, previous) = {
            let job = handle.job.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let previous: Vec<ReviewComment> = job
                .review
                .as_ref()
                .map(|s| {
                    s.comments
                        .iter()
                        .filter(|c| {
                            matches!(c.status, CommentStatus::Open | CommentStatus::Fixing)
                                && c.severity == Severity::Must
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            (job, previous)
        };
        // The reviewer's own token: stopping or timing out cancels only this child.
        let cancel = handle.job_cancel.child();
        let already_stopped = {
            let mut ctl = handle.review_ctl.lock().unwrap_or_else(|e| e.into_inner());
            ctl.cancel = Some(cancel.clone());
            ctl.stopped
        };
        if already_stopped {
            cancel.cancel();
        }
        let request = ReviewRequest {
            job_id: job_id.to_string(),
            round: plan.round,
            dir: plan.dir.clone(),
            task_id: format!("review-{}", plan.round),
            agent: plan.reviewer.clone(),
            prompt: review_prompt(&job, plan, &previous),
            launcher,
            cancel: cancel.clone(),
            job_api_cost_usd: job.api_cost_usd,
        };
        // The watchdog sleeps on a channel; dropping `done` ends it as soon as the round does.
        let (done, wake) = mpsc::channel::<()>();
        let watchdog = self.review_limit(handle).map(|limit| {
            let handle = Arc::clone(handle);
            let cancel = cancel.clone();
            std::thread::spawn(move || {
                if wake.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
                    handle
                        .review_ctl
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .timed_out = true;
                    cancel.cancel();
                }
            })
        });
        let result = self.reviewer().review(&request);
        drop(done);
        if let Some(watchdog) = watchdog {
            let _ = watchdog.join();
        }
        let (stopped, timed_out) = {
            let ctl = handle.review_ctl.lock().unwrap_or_else(|e| e.into_inner());
            (ctl.stopped, ctl.timed_out)
        };
        let changed = undo_changes(&plan.dir, &before);
        if result.is_err() {
            if timed_out {
                return Err(REVIEW_TIMEOUT_ERROR.into());
            }
            if stopped {
                return Err(REVIEW_STOPPED_ERROR.into());
            }
        }
        if let Some(changed) = changed {
            eprintln!("[review] reviewer changed the worktree of job {job_id}: {changed}");
            return Err("reviewer modified files".into());
        }
        result
    }

    /// Sends every open must-fix comment (agent and owner) to the worker and marks them
    /// `Fixing`; if no worker can take them the reason is kept in `error` and they stay open.
    fn deliver_fixes(&self, job_id: &str, round: u32, summary: &str, task_branch: Option<&str>) {
        let Ok(state) = self.get_review_state(job_id) else {
            return;
        };
        let open: Vec<&ReviewComment> = state
            .comments
            .iter()
            .filter(|c| c.status == CommentStatus::Open && c.severity == Severity::Must)
            .collect();
        let ids: Vec<String> = open.iter().map(|c| c.id.clone()).collect();
        let message = fix_message(round, summary, task_branch, &open);
        let delivery = self.deliver_to_worker(
            job_id,
            &format!("Fix review findings (round {round})"),
            &message,
        );
        let _ = self.change_review(job_id, |_, state, _| {
            match delivery {
                Delivery::Assigned { .. } => {
                    for c in &mut state.comments {
                        if ids.contains(&c.id) {
                            c.status = CommentStatus::Fixing;
                        }
                    }
                }
                Delivery::NotDelivered { reason } => {
                    state.error = Some(format!("The fixes were not sent to the worker: {reason}"));
                }
            }
            Ok(())
        });
    }

    /// Adds an owner comment to the thread. On an approved verdict it re-opens the review: the
    /// verdict becomes "changes requested" in a new round that counts against the cap, and the
    /// comment (with the other open must-fix ones) goes to the worker.
    pub fn add_user_comment(
        &self,
        job_id: &str,
        comment: NewComment,
    ) -> Result<ReviewComment, String> {
        let text = clip(&redact_secrets(comment.text.trim()), MAX_TEXT);
        if text.is_empty() {
            return Err("A comment needs some text.".into());
        }
        let path = clip(comment.path.trim(), MAX_PATH);
        let task_branch = waiting_branch(&self.get_job(job_id)?);
        let (added, followup) = self.change_review_if(
            job_id,
            |job, state, _| {
                // Sending the work back is a review's job: the owner skipped it for this task.
                if comment.severity == Severity::Must
                    && state.skipped(GateStep::Review, gate_task(job).map(|t| t.id.as_str()))
                {
                    return Err(SKIPPED_SEND_BACK.into());
                }
                if let Some(parent) = &comment.reply_to
                    && !state.comments.iter().any(|c| &c.id == parent)
                {
                    return Err(format!("The comment '{parent}' does not exist."));
                }
                let id = state.next_comment_id();
                let added = ReviewComment {
                    id,
                    round: state.rounds.len() as u32,
                    path,
                    line: comment.line,
                    side: comment.side,
                    author: CommentAuthor::User,
                    severity: comment.severity,
                    text,
                    status: CommentStatus::Open,
                    reply_to: comment.reply_to,
                };
                state.comments.push(added.clone());
                let reopens = state.override_.is_none()
                    && state.latest_verdict() == Some(ReviewVerdict::Approved);
                if !reopens {
                    return Ok((added, Followup::None));
                }
                let n = state.rounds.len() as u32 + 1;
                let now = now_secs();
                let summary = "The owner commented on an approved review, which opens it again.";
                state.rounds.push(ReviewRound {
                    n,
                    reviewer_id: "user".into(),
                    provider: "user".into(),
                    model: String::new(),
                    verdict: ReviewVerdict::ChangesRequested,
                    summary: summary.into(),
                    started_at: now,
                    ended_at: now,
                    base_commit: String::new(),
                });
                let followup = if n >= u32::from(state.config.max_rounds) {
                    Followup::Cap {
                        reason: format!(
                            "Review stuck after {} rounds: the owner's comment re-opened it",
                            state.config.max_rounds
                        ),
                    }
                } else {
                    Followup::Deliver {
                        round: n,
                        summary: summary.into(),
                    }
                };
                Ok((added, followup))
            },
            |(_, followup)| matches!(followup, Followup::None),
        )?;
        match followup {
            Followup::None | Followup::TimedOut { .. } => {}
            Followup::Cap { reason } => {
                let _ = self.set_blocked(job_id, None, BlockKind::ReviewCap, &reason);
            }
            Followup::Deliver { round, summary } => {
                self.deliver_fixes(job_id, round, &summary, task_branch.as_deref());
            }
        }
        Ok(self
            .get_review_state(job_id)?
            .comments
            .into_iter()
            .find(|c| c.id == added.id)
            .unwrap_or(added))
    }

    /// Marks one comment as dismissed by the owner.
    pub fn dismiss_comment(&self, job_id: &str, comment_id: &str) -> Result<ReviewState, String> {
        self.change_review(job_id, |_, state, _| {
            let comment = state
                .comments
                .iter_mut()
                .find(|c| c.id == comment_id)
                .ok_or_else(|| format!("The comment '{comment_id}' does not exist."))?;
            comment.status = CommentStatus::Dismissed;
            Ok(state.clone())
        })
    }

    /// The owner accepts the work as it is. Needs a reason; lifts a block that came from the
    /// review cap.
    pub fn override_verdict(&self, job_id: &str, reason: &str) -> Result<ReviewState, String> {
        let reason = clip(&redact_secrets(reason.trim()), 500);
        if reason.is_empty() {
            return Err("Overriding the verdict needs a reason.".into());
        }
        let state = self.change_review(job_id, |_, state, _| {
            state.override_ = Some(Override {
                by: "user".into(),
                reason,
                at: now_secs(),
            });
            Ok(state.clone())
        })?;
        let blocked_by_review = self.get_job(job_id).is_ok_and(|j| {
            j.status == JobStatus::Blocked
                && j.blocked
                    .as_ref()
                    .is_some_and(|b| b.kind == BlockKind::ReviewCap)
        });
        if blocked_by_review {
            self.clear_blocked(job_id, None)?;
        }
        Ok(state)
    }

    /// Owner action: skips the review of `task_id` (the task the gate waits on). Recorded with
    /// who and when; the review step then counts as done for that task and the job moves on to
    /// QA (or is ready to finish). Refused when review is off, the job is over, a review or QA
    /// run is going or the task is not the one waiting. Never a hub tool.
    pub fn skip_review(&self, job_id: &str, task_id: &str) -> Result<ReviewState, String> {
        self.skip_step(job_id, task_id, GateStep::Review)
    }

    /// Owner action: skips QA of `task_id`; only after the review is approved, skipped or off.
    pub fn skip_qa(&self, job_id: &str, task_id: &str) -> Result<ReviewState, String> {
        self.skip_step(job_id, task_id, GateStep::Qa)
    }

    fn skip_step(
        &self,
        job_id: &str,
        task_id: &str,
        step: GateStep,
    ) -> Result<ReviewState, String> {
        let name = match step {
            GateStep::Review => "Review",
            GateStep::Qa => "QA",
        };
        self.change_review(job_id, |job, state, specs| {
            specs.ok_or("The job is not running.")?;
            if job.status.is_terminal() {
                return Err(format!(
                    "The job has finished, so {name} can no longer be skipped."
                ));
            }
            let on = match step {
                GateStep::Review => state.config.review,
                GateStep::Qa => state.config.qa,
            };
            if !on {
                return Err(format!("{name} is off for this job."));
            }
            if state.reviewing || state.qa_running {
                return Err("A review or QA run is going; wait for it to end or stop it.".into());
            }
            let waiting =
                gate_task(job).is_some_and(|t| t.id == task_id && t.status == TaskStatus::Review);
            if !waiting {
                return Err(format!(
                    "Task '{task_id}' is not waiting for {name}, so there is nothing to skip."
                ));
            }
            if step == GateStep::Qa && !state.review_ok(Some(task_id)) {
                return Err(format!(
                    "{REVIEW_PENDING}: QA can be skipped once the review is approved or skipped."
                ));
            }
            if !state.skipped(step, Some(task_id)) {
                state.skips.push(StepSkip {
                    step,
                    task_id: task_id.to_string(),
                    by: "user".into(),
                    at: now_secs(),
                });
            }
            Ok(state.clone())
        })
    }

    /// Starts a QA run on a background thread: only once the review is approved (or off or
    /// overridden), while the job is live and no review or QA run is going.
    pub fn run_qa(&self, job_id: &str) -> Result<ReviewState, String> {
        let handle = self.get_handle(job_id)?;
        let merge_dir = self.merge_dir(&handle);
        let runner = self.qa_runner();
        let dir = self.change_review(job_id, |job, state, specs| {
            specs.ok_or("The job is not running.")?;
            if job.status.is_terminal() {
                return Err("The job has finished, so QA cannot run on it any more.".into());
            }
            if !state.config.qa {
                return Err("QA is off for this job.".into());
            }
            if state.reviewing || state.qa_running {
                return Err("A review or QA run is already going.".into());
            }
            let task_id = gate_task(job).map(|t| t.id.clone());
            if !state.review_ok(task_id.as_deref()) {
                return Err(format!(
                    "{REVIEW_PENDING}: QA runs after the review is approved."
                ));
            }
            if state.skipped(GateStep::Qa, task_id.as_deref()) {
                return Err("QA was skipped for this task.".into());
            }
            let dir = work_dir(job, merge_dir.as_deref())?;
            let plan = runner.plan(&dir);
            state.qa_running = true;
            state.error = None;
            state.qa_runs.push(QaRun {
                n: state.qa_runs.len() as u32 + 1,
                after_round: state.rounds.len() as u32,
                started_at: now_secs(),
                ended_at: None,
                checks: plan
                    .iter()
                    .map(|p| QaCheck {
                        name: p.name.clone(),
                        command: p.command.clone(),
                        state: CheckState::Pending,
                        exit_code: None,
                        duration_ms: 0,
                        log_tail: String::new(),
                    })
                    .collect(),
                passed: false,
            });
            Ok((dir, plan))
        })?;

        handle.inc_active();
        let engine = self.clone();
        let thread_handle = Arc::clone(&handle);
        let id = job_id.to_string();
        std::thread::spawn(move || {
            let _active = ActiveGuard(Arc::clone(&thread_handle));
            let ran = crate::guard::caught("a QA run", || {
                engine.run_qa_checks(&thread_handle, &id, runner, dir.0, dir.1);
            });
            if ran.is_none() {
                let _ = engine.change_review(&id, |_, state, _| {
                    state.qa_running = false;
                    state.error = Some("Central had a problem during QA".into());
                    if let Some(run) = state.qa_runs.last_mut().filter(|r| r.ended_at.is_none()) {
                        run.ended_at = Some(now_secs());
                        run.passed = false;
                        for check in &mut run.checks {
                            if check.state == CheckState::Running {
                                check.state = CheckState::Fail;
                            }
                        }
                    }
                    Ok(())
                });
            }
        });
        self.get_review_state(job_id)
    }

    /// Updates the check `index` of the run in progress and announces it.
    fn set_qa_check(&self, job_id: &str, index: usize, update: impl FnOnce(&mut QaCheck)) {
        let _ = self.change_review(job_id, |_, state, _| {
            if let Some(check) = state
                .qa_runs
                .last_mut()
                .and_then(|run| run.checks.get_mut(index))
            {
                update(check);
            }
            Ok(())
        });
    }

    fn run_qa_checks(
        &self,
        handle: &Arc<JobHandle>,
        job_id: &str,
        runner: Arc<dyn QaRunner>,
        dir: PathBuf,
        plan: Vec<QaPlanItem>,
    ) {
        let before = snapshot_tree(&dir).ok();
        let mut failed = false;
        for (i, item) in plan.iter().enumerate() {
            if failed || handle.job_cancel.is_cancelled() {
                failed = true;
                self.set_qa_check(job_id, i, |c| c.state = CheckState::NotRun);
                continue;
            }
            self.set_qa_check(job_id, i, |c| c.state = CheckState::Running);
            let out = runner.run(item);
            let pass = out.exit_code == Some(0);
            self.set_qa_check(job_id, i, |c| {
                c.state = if pass {
                    CheckState::Pass
                } else {
                    CheckState::Fail
                };
                c.exit_code = out.exit_code;
                c.duration_ms = out.duration_ms;
                c.log_tail = tail_excerpt(&out.log, QA_LOG_LINES, QA_LOG_BYTES);
            });
            failed = !pass;
        }
        // QA has no edit tools; if the checks changed the worktree anyway, put it back and fail.
        let touched = before.as_ref().and_then(|b| undo_changes(&dir, b));
        let _ = self.change_review(job_id, |_, state, _| {
            state.qa_running = false;
            if let Some(run) = state.qa_runs.last_mut() {
                if let Some(changed) = touched {
                    failed = true;
                    run.checks.push(QaCheck {
                        name: "Worktree unchanged".into(),
                        command: "git status --porcelain".into(),
                        state: CheckState::Fail,
                        exit_code: None,
                        duration_ms: 0,
                        log_tail: format!("QA changed files in the worktree: {changed}"),
                    });
                }
                run.ended_at = Some(now_secs());
                run.passed = !failed;
            }
            Ok(())
        });
    }

    /// Sends the failing check of the latest QA run to the worker. Only QA runs again after the
    /// fix; it does not use a review round.
    pub fn send_qa_failure(&self, job_id: &str) -> Result<Sent, String> {
        let state = self.get_review_state(job_id)?;
        let run = state.qa_runs.last().ok_or("QA has not run yet.")?;
        let check = run
            .checks
            .iter()
            .find(|c| c.state == CheckState::Fail)
            .ok_or("The latest QA run has no failing check.")?;
        let branch = waiting_branch(&self.get_job(job_id)?);
        let message = qa_failure_message(branch.as_deref(), check);
        let delivery = self.deliver_to_worker(
            job_id,
            &format!("Fix QA: {}", shorten(&check.name, 60)),
            &message,
        );
        Ok(Sent { message, delivery })
    }

    /// Finishes a job whose gate is satisfied: merges the tasks still waiting in Review into
    /// the job branch (the gate allows it now), then completes the job so the pull request
    /// can be opened. Refuses while the gate is open.
    pub fn complete_after_review(&self, job_id: &str) -> Result<Job, String> {
        let job = self.get_job(job_id)?;
        if job.status.is_terminal() {
            return Ok(job);
        }
        // A blocked job (or a task) has to be resumed or dismissed first; a job from an earlier
        // session that was blocked can only be cancelled.
        if let Some(why) = finish_refusal(&job) {
            return Err(why);
        }
        review_gate(&job)?;
        for task in job.tasks.iter().filter(|t| t.status == TaskStatus::Review) {
            let outcome = self.merge_task(
                job_id,
                MergeTaskInput {
                    task_id: task.id.clone(),
                    commit_message: None,
                },
            )?;
            if let MergeOutcome::Conflict { summary, .. } = outcome {
                return Err(format!(
                    "Task {} conflicts with the job branch: {summary}",
                    task.id
                ));
            }
        }
        let summary = job
            .summary
            .clone()
            .unwrap_or_else(|| "Reviewed and checked; finished by the owner.".into());
        self.finish_job(
            job_id,
            FinishJobInput {
                summary,
                status: Some(JobStatus::Completed),
            },
        )
    }
}

// ---- Tauri commands -------------------------------------------------------------------------

use tauri::State;

#[tauri::command]
pub fn get_review_state(
    state: State<'_, OrchestratorState>,
    job_id: String,
) -> Result<ReviewState, String> {
    state.get_review_state(&job_id)
}

#[tauri::command]
pub fn set_review_config(
    state: State<'_, OrchestratorState>,
    job_id: String,
    review: bool,
    qa: bool,
) -> Result<ReviewState, String> {
    state.set_review_config(&job_id, review, qa)
}

/// Starts the next review round (the answer arrives as `review_updated` events).
#[tauri::command]
pub fn start_review(
    state: State<'_, OrchestratorState>,
    job_id: String,
) -> Result<ReviewState, String> {
    state.request_review(&job_id)
}

/// Owner only: stops the running review round without a verdict. Not a hub tool.
#[tauri::command]
pub fn stop_review(
    state: State<'_, OrchestratorState>,
    job_id: String,
) -> Result<ReviewState, String> {
    state.stop_review(&job_id)
}

#[tauri::command]
pub fn add_review_comment(
    state: State<'_, OrchestratorState>,
    job_id: String,
    comment: NewComment,
) -> Result<ReviewComment, String> {
    state.add_user_comment(&job_id, comment)
}

#[tauri::command]
pub fn dismiss_review_comment(
    state: State<'_, OrchestratorState>,
    job_id: String,
    comment_id: String,
) -> Result<ReviewState, String> {
    state.dismiss_comment(&job_id, &comment_id)
}

/// Owner only: accepts the work without an approval or a green QA run. Not a hub tool.
#[tauri::command]
pub fn override_review_verdict(
    state: State<'_, OrchestratorState>,
    job_id: String,
    reason: String,
) -> Result<ReviewState, String> {
    state.override_verdict(&job_id, &reason)
}

/// Starts a QA run (the result arrives as `review_updated` events).
#[tauri::command]
pub fn start_qa(
    state: State<'_, OrchestratorState>,
    job_id: String,
) -> Result<ReviewState, String> {
    state.run_qa(&job_id)
}

/// Owner only: skips the review of a task that waits for it. Not a hub tool.
#[tauri::command]
pub fn skip_review(
    state: State<'_, OrchestratorState>,
    job_id: String,
    task_id: String,
) -> Result<ReviewState, String> {
    state.skip_review(&job_id, &task_id)
}

/// Owner only: skips QA of a task whose review is done. Not a hub tool.
#[tauri::command]
pub fn skip_qa(
    state: State<'_, OrchestratorState>,
    job_id: String,
    task_id: String,
) -> Result<ReviewState, String> {
    state.skip_qa(&job_id, &task_id)
}

#[tauri::command]
pub fn send_qa_failure_to_worker(
    state: State<'_, OrchestratorState>,
    job_id: String,
) -> Result<Sent, String> {
    state.send_qa_failure(&job_id)
}

/// Finishes the job once review and QA are done (or overridden), so the PR can be opened.
#[tauri::command]
pub fn complete_job_after_review(
    state: State<'_, OrchestratorState>,
    job_id: String,
) -> Result<Job, String> {
    state.complete_after_review(&job_id)
}

// ---- Fakes for tests ------------------------------------------------------------------------

#[cfg(test)]
pub mod fakes {
    use std::collections::{HashSet, VecDeque};
    use std::sync::Mutex;

    use super::*;

    pub fn approved() -> ReviewOutput {
        ReviewOutput {
            verdict: ReviewVerdict::Approved,
            summary: "Looks good.".into(),
            comments: Vec::new(),
        }
    }

    pub fn changes(summary: &str, comments: &[(&str, u32, &str)]) -> ReviewOutput {
        ReviewOutput {
            verdict: ReviewVerdict::ChangesRequested,
            summary: summary.into(),
            comments: comments
                .iter()
                .map(|(path, line, text)| RawComment {
                    path: (*path).into(),
                    line: *line,
                    side: CommentSide::New,
                    severity: Severity::Must,
                    text: (*text).into(),
                })
                .collect(),
        }
    }

    /// Answers from a script, one entry per review; can edit a file to break the read-only rule.
    pub struct FakeReviewer {
        script: Mutex<VecDeque<Result<ReviewOutput, String>>>,
        touch: Option<String>,
        /// `(round, agent id, provider, model)` of every run.
        pub calls: Mutex<Vec<(u32, String, String, String)>>,
    }

    impl FakeReviewer {
        pub fn new(script: Vec<Result<ReviewOutput, String>>) -> Self {
            Self {
                script: Mutex::new(script.into()),
                touch: None,
                calls: Mutex::new(Vec::new()),
            }
        }

        /// Writes `file` into the worktree during each run.
        pub fn touching(mut self, file: &str) -> Self {
            self.touch = Some(file.into());
            self
        }
    }

    impl Reviewer for FakeReviewer {
        fn review(&self, request: &ReviewRequest) -> Result<ReviewOutput, String> {
            self.calls.lock().unwrap().push((
                request.round,
                request.agent.id.clone(),
                request.agent.provider.clone(),
                request.agent.model.clone(),
            ));
            if let Some(file) = &self.touch {
                std::fs::write(request.dir.join(file), "edited by the reviewer\n").unwrap();
            }
            self.script
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or_else(|| Err("no scripted answer".into()))
        }
    }

    /// Never answers: blocks until its request is cancelled (safety cap 10 s) and then fails
    /// like the real reviewer does.
    #[derive(Default)]
    pub struct BlockingReviewer {
        /// Runs started.
        pub started: std::sync::atomic::AtomicUsize,
    }

    impl Reviewer for BlockingReviewer {
        fn review(&self, request: &ReviewRequest) -> Result<ReviewOutput, String> {
            self.started.fetch_add(1, Ordering::SeqCst);
            let start = Instant::now();
            while !request.cancel.is_cancelled() {
                if start.elapsed() > Duration::from_secs(10) {
                    return Err("The blocking reviewer was never cancelled.".into());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err("The review was cancelled.".into())
        }
    }

    /// Plays QA checks: every check passes unless it was named in `fail`, which fails it once.
    pub struct FakeQaRunner {
        pub names: Vec<String>,
        failing: Mutex<HashSet<String>>,
        touch: Option<String>,
        /// Names of the checks that ran, in order.
        pub ran: Mutex<Vec<String>>,
    }

    impl FakeQaRunner {
        pub fn new(names: &[&str]) -> Self {
            Self {
                names: names.iter().map(|n| (*n).to_string()).collect(),
                failing: Mutex::new(HashSet::new()),
                touch: None,
                ran: Mutex::new(Vec::new()),
            }
        }

        /// The next run of `name` fails (exit code 1).
        pub fn fail(&self, name: &str) {
            self.failing.lock().unwrap().insert(name.into());
        }

        /// Writes `file` into the worktree during a check (QA must not edit).
        pub fn touching(mut self, file: &str) -> Self {
            self.touch = Some(file.into());
            self
        }
    }

    impl QaRunner for FakeQaRunner {
        fn plan(&self, dir: &Path) -> Vec<QaPlanItem> {
            self.names
                .iter()
                .map(|n| QaPlanItem {
                    name: n.clone(),
                    command: format!("run {n}"),
                    cwd: dir.to_path_buf(),
                })
                .collect()
        }

        fn run(&self, item: &QaPlanItem) -> QaOutcome {
            self.ran.lock().unwrap().push(item.name.clone());
            if let Some(file) = &self.touch {
                std::fs::write(item.cwd.join(file), "written by qa\n").unwrap();
            }
            let fails = self.failing.lock().unwrap().remove(&item.name);
            QaOutcome {
                exit_code: Some(i32::from(fails)),
                duration_ms: 5,
                log: if fails {
                    format!("compiling...\nerror: {} broke\n", item.name)
                } else {
                    "ok\n".into()
                },
            }
        }
    }
}
