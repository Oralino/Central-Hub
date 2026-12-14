//! The Blocked state of jobs and tasks (T-090): "this needs the owner". A job or task is
//! blocked while an approval waits, after the orchestrator calls `report_blocked`, or when a
//! caller such as the review-round cap sets it. `BlockBook` holds what the job needs to go back
//! to where it was; the engine keeps one per job and calls it with the job locked.
//!
//! A block never overrides a finished job or task, setting it twice changes nothing, and the
//! job is blocked exactly as long as one of its tasks (or the job itself) is.

use std::collections::HashMap;

use super::engine::OrchestratorState;
use super::model::{BlockKind, Blocked, Job, JobStatus, Task, TaskStatus};
use crate::approvals::{ApprovalRequest, ApprovalSource, BrokerEvent, RequestKind};
use crate::chats::claude::shorten;
use crate::chats::handoff::redact_secrets;

/// Longest reason kept; it is shown on a card and in a notification.
const MAX_REASON: usize = 240;

/// What a call changed, so the engine can emit the matching events.
#[derive(Debug, Default)]
pub(super) struct Changes {
    pub task: Option<Task>,
    pub job: bool,
}

#[derive(Default)]
pub(super) struct BlockBook {
    /// A block on the job itself, not on one task.
    job_level: Option<Blocked>,
    /// The job's status before it was blocked.
    prev_job: Option<JobStatus>,
    /// Each blocked task's status before it was blocked.
    prev_tasks: HashMap<String, TaskStatus>,
    /// Approval requests waiting per task: `(request id, reason)`, oldest first.
    approvals: HashMap<String, Vec<(String, String)>>,
}

/// Start of the text `finish_job` refuses with while the job or one of its tasks is blocked.
pub const BLOCKED_PENDING: &str = "job blocked";

/// Why `finish_job` must not end the job, if so: the job or one of its tasks waits for the
/// owner. Whatever the orchestrator wanted (Completed or Failed), the job stays live until the
/// owner resumes, dismisses or cancels; only cancelling ends it.
pub(super) fn finish_refusal(job: &Job) -> Option<String> {
    let task = job.tasks.iter().find(|t| t.status == TaskStatus::Blocked);
    if task.is_none() && job.status != JobStatus::Blocked {
        return None;
    }
    let what = match task {
        Some(t) => format!("task {}", t.id),
        None => "the job".to_string(),
    };
    let reason = task
        .and_then(|t| t.blocked.as_ref())
        .or(job.blocked.as_ref())
        .map(|b| b.reason.as_str())
        .unwrap_or("no reason given");
    Some(format!(
        "{BLOCKED_PENDING}: {what} is blocked and waits for the owner ({reason}). The owner has to resume or dismiss the block in Central Hub, or cancel the job; the job stays open. Stop now and do not call finish_job again."
    ))
}

/// Whether `message` is the refusal of `finish_job` for a blocked job.
pub fn is_blocked_refusal(message: &str) -> bool {
    message.starts_with(BLOCKED_PENDING)
}

/// One short line without secrets: whitespace collapsed, credentials redacted, length capped.
pub fn clean_reason(reason: &str) -> String {
    let flat = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    let safe = redact_secrets(&flat);
    if safe.chars().count() <= MAX_REASON {
        return safe;
    }
    let mut cut: String = safe.chars().take(MAX_REASON - 1).collect();
    cut.push('…');
    cut
}

/// What a build-job worker's approval request tells the owner: what it wants to do, in one
/// short line. Chats are not jobs and never reach here.
pub fn approval_reason(request: &ApprovalRequest) -> String {
    let target = shorten(&request.target, 100);
    match request.kind {
        RequestKind::Command => format!("Wants to run a command: {target}"),
        RequestKind::File => format!("Wants to change a file: {target}"),
        RequestKind::Plan => "Waiting for you to approve its plan".to_string(),
        RequestKind::Question => "Waiting for your answer to its question".to_string(),
        RequestKind::Other if target.is_empty() => format!("Wants to use {}", request.tool_name),
        RequestKind::Other => format!("Wants to use {}: {target}", request.tool_name),
    }
}

/// Keeps the jobs' blocked state in step with the approval broker (T-090): a build-job
/// worker's request blocks its task and job while it waits, and the block ends with the
/// request (answered, timed out or cancelled). Requests from chats are left to the UI.
pub fn sync_with_approval(state: &OrchestratorState, event: &BrokerEvent) {
    match event {
        BrokerEvent::Requested(request) => {
            if let ApprovalSource::Job {
                job_id, task_id, ..
            } = &request.source
                && let Err(e) = state.approval_requested(
                    job_id,
                    task_id,
                    &request.id,
                    &approval_reason(request),
                )
            {
                eprintln!("[jobs] couldn't mark job {job_id} blocked: {e}");
            }
        }
        BrokerEvent::Resolved(resolved) => {
            if let ApprovalSource::Job {
                job_id, task_id, ..
            } = &resolved.request.source
            {
                state.approval_resolved(job_id, task_id, &resolved.request.id);
            }
        }
    }
}

impl BlockBook {
    /// Blocks `task_id` (or the job itself when `None`). A task that is `Done` or `Failed`
    /// and a finished job are left alone.
    pub(super) fn set(
        &mut self,
        job: &mut Job,
        task_id: Option<&str>,
        kind: BlockKind,
        reason: &str,
        now: u64,
    ) -> Result<Changes, String> {
        self.set_with(job, task_id, kind, reason, now, false)
    }

    /// Like `set`, for a worker run that just ended: a task that `Failed` can be blocked too,
    /// and goes back to `Failed` when the block is dismissed. A `Done` task is still left alone.
    pub(super) fn set_after_run(
        &mut self,
        job: &mut Job,
        task_id: &str,
        kind: BlockKind,
        reason: &str,
        now: u64,
    ) -> Result<Changes, String> {
        self.set_with(job, Some(task_id), kind, reason, now, true)
    }

    fn set_with(
        &mut self,
        job: &mut Job,
        task_id: Option<&str>,
        kind: BlockKind,
        reason: &str,
        now: u64,
        ended_run: bool,
    ) -> Result<Changes, String> {
        let reason = clean_reason(reason);
        if job.status.is_terminal() {
            return Ok(Changes::default());
        }
        let mut changes = Changes::default();
        match task_id {
            Some(id) => {
                let task = job
                    .tasks
                    .iter_mut()
                    .find(|t| t.id == id)
                    .ok_or_else(|| format!("task '{id}' not found"))?;
                let finished = match task.status {
                    TaskStatus::Done => true,
                    TaskStatus::Failed => !ended_run,
                    _ => false,
                };
                if finished {
                    return Ok(changes);
                }
                let was_blocked = task.status == TaskStatus::Blocked;
                let since = match &task.blocked {
                    Some(b) if was_blocked && b.kind == kind => b.since,
                    _ => now,
                };
                let next = Blocked {
                    kind,
                    reason,
                    since,
                };
                if task.blocked.as_ref() != Some(&next) || !was_blocked {
                    if !was_blocked {
                        self.prev_tasks.insert(task.id.clone(), task.status);
                        task.status = TaskStatus::Blocked;
                    }
                    task.blocked = Some(next);
                    task.updated_at = now;
                    changes.task = Some(task.clone());
                }
            }
            None => {
                let since = match &self.job_level {
                    Some(b) if b.kind == kind => b.since,
                    _ => now,
                };
                self.job_level = Some(Blocked {
                    kind,
                    reason,
                    since,
                });
            }
        }
        changes.job = self.settle(job, now);
        Ok(changes)
    }

    /// Lifts the block on `task_id` (or the job itself) and puts it back to what it was.
    pub(super) fn clear(&mut self, job: &mut Job, task_id: Option<&str>, now: u64) -> Changes {
        let mut changes = Changes::default();
        match task_id {
            Some(id) => {
                self.approvals.remove(id);
                if let Some(task) = job.tasks.iter_mut().find(|t| t.id == id)
                    && task.status == TaskStatus::Blocked
                {
                    task.status = self.prev_tasks.remove(id).unwrap_or(TaskStatus::Running);
                    task.blocked = None;
                    task.updated_at = now;
                    changes.task = Some(task.clone());
                }
            }
            None => self.job_level = None,
        }
        changes.job = self.settle(job, now);
        changes
    }

    /// A worker's approval request is waiting: blocks its task with the newest reason.
    pub(super) fn approval_requested(
        &mut self,
        job: &mut Job,
        task_id: &str,
        request_id: &str,
        reason: &str,
        now: u64,
    ) -> Result<Changes, String> {
        let waiting = self.approvals.entry(task_id.to_string()).or_default();
        waiting.retain(|(id, _)| id != request_id);
        waiting.push((request_id.to_string(), reason.to_string()));
        let changes = self.set(job, Some(task_id), BlockKind::Approval, reason, now);
        if changes.is_err() {
            self.approvals.remove(task_id);
        }
        changes
    }

    /// An approval request ended (answered, expired or cancelled): the task goes on once no
    /// request of it waits any more.
    pub(super) fn approval_resolved(
        &mut self,
        job: &mut Job,
        task_id: &str,
        request_id: &str,
        now: u64,
    ) -> Changes {
        let left = match self.approvals.get_mut(task_id) {
            Some(waiting) => {
                waiting.retain(|(id, _)| id != request_id);
                waiting.last().map(|(_, reason)| reason.clone())
            }
            None => None,
        };
        match left {
            Some(reason) => self
                .set(job, Some(task_id), BlockKind::Approval, &reason, now)
                .unwrap_or_default(),
            None => {
                self.approvals.remove(task_id);
                let approval_block = job.tasks.iter().any(|t| {
                    t.id == task_id
                        && t.status == TaskStatus::Blocked
                        && t.blocked
                            .as_ref()
                            .is_some_and(|b| b.kind == BlockKind::Approval)
                });
                if approval_block {
                    self.clear(job, Some(task_id), now)
                } else {
                    Changes::default()
                }
            }
        }
    }

    /// Recomputes the job from its tasks: blocked while any of them (or the job itself) is,
    /// showing the oldest reason, and back to its earlier status once none is. Returns
    /// whether the job's status or reason changed. Call it after any task status change.
    pub(super) fn settle(&mut self, job: &mut Job, now: u64) -> bool {
        let live: Vec<String> = job
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Blocked)
            .map(|t| t.id.clone())
            .collect();
        self.prev_tasks.retain(|id, _| live.contains(id));
        self.approvals
            .retain(|id, waiting| !waiting.is_empty() && job.tasks.iter().any(|t| &t.id == id));
        for task in &mut job.tasks {
            if task.status != TaskStatus::Blocked {
                task.blocked = None;
            }
        }

        let before = (job.status, job.blocked.clone());
        if job.status.is_terminal() {
            job.blocked = None;
            self.job_level = None;
        } else {
            let oldest = self
                .job_level
                .iter()
                .chain(
                    job.tasks
                        .iter()
                        .filter(|t| t.status == TaskStatus::Blocked)
                        .filter_map(|t| t.blocked.as_ref()),
                )
                .min_by_key(|b| b.since)
                .cloned();
            match oldest {
                Some(b) => {
                    if job.status != JobStatus::Blocked {
                        self.prev_job = Some(job.status);
                        job.status = JobStatus::Blocked;
                    }
                    job.blocked = Some(b);
                }
                None => {
                    if job.status == JobStatus::Blocked {
                        job.status = match self.prev_job.take() {
                            Some(JobStatus::Pending) | None => JobStatus::Running,
                            Some(s) if s.is_terminal() || s == JobStatus::Blocked => {
                                JobStatus::Running
                            }
                            Some(s) => s,
                        };
                    }
                    job.blocked = None;
                }
            }
        }
        let changed = before != (job.status, job.blocked.clone());
        if changed {
            job.updated_at = now;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestrator::model::AgentState;
    use crate::providers::Usage;

    fn task(id: &str, status: TaskStatus) -> Task {
        Task {
            api_cost_usd: 0.0,
            id: id.into(),
            title: id.into(),
            description: String::new(),
            assignee_id: "w1".into(),
            assignee_role: "Builder".into(),
            status,
            branch: None,
            worktree_path: None,
            summary: None,
            review_note: None,
            merged_commit: None,
            usage: Usage::default(),
            blocked: None,
            routed_by: None,
            held: false,
            takeoverable: false,
            created_at: 1,
            updated_at: 1,
        }
    }

    fn job(status: JobStatus, tasks: Vec<Task>) -> Job {
        Job {
            api_cost_usd: 0.0,
            id: "1-1".into(),
            title: "t".into(),
            goal: "g".into(),
            repo_path: "C:/repo".into(),
            job_branch: "hub/job-1-1".into(),
            status,
            roster_name: None,
            orchestrator_model: "m".into(),
            tasks,
            agents: Vec::<AgentState>::new(),
            total_usage: Usage::default(),
            summary: None,
            error: None,
            chat_id: None,
            blocked: None,
            pr: None,
            ci: None,
            review: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    #[test]
    fn set_and_clear_restore_the_earlier_states() {
        let mut book = BlockBook::default();
        let mut j = job(
            JobStatus::Running,
            vec![
                task("task-1", TaskStatus::Review),
                task("task-2", TaskStatus::Running),
            ],
        );
        let c = book
            .set(
                &mut j,
                Some("task-1"),
                BlockKind::ReviewCap,
                "3 review rounds used",
                10,
            )
            .unwrap();
        assert!(c.job);
        assert_eq!(c.task.unwrap().status, TaskStatus::Blocked);
        assert_eq!(j.status, JobStatus::Blocked);
        assert_eq!(j.blocked.as_ref().unwrap().since, 10);

        // Same call again: nothing changes, `since` stays.
        let c = book
            .set(
                &mut j,
                Some("task-1"),
                BlockKind::ReviewCap,
                "3 review rounds used",
                20,
            )
            .unwrap();
        assert!(c.task.is_none() && !c.job);

        // A second blocked task keeps the job blocked until both are cleared.
        book.set(&mut j, Some("task-2"), BlockKind::Stuck, "no way on", 30)
            .unwrap();
        assert_eq!(j.blocked.as_ref().unwrap().reason, "3 review rounds used");
        let c = book.clear(&mut j, Some("task-1"), 40);
        assert_eq!(c.task.unwrap().status, TaskStatus::Review);
        assert!(c.job);
        assert_eq!(j.status, JobStatus::Blocked);
        assert_eq!(j.blocked.as_ref().unwrap().reason, "no way on");
        let c = book.clear(&mut j, Some("task-2"), 50);
        assert_eq!(c.task.unwrap().status, TaskStatus::Running);
        assert_eq!(j.status, JobStatus::Running);
        assert!(j.blocked.is_none());

        // Clearing what isn't blocked changes nothing.
        let c = book.clear(&mut j, Some("task-2"), 60);
        assert!(c.task.is_none() && !c.job);
    }

    #[test]
    fn a_finished_job_or_task_is_never_blocked() {
        let mut book = BlockBook::default();
        let mut done = job(JobStatus::Completed, vec![task("task-1", TaskStatus::Done)]);
        let c = book
            .set(&mut done, Some("task-1"), BlockKind::Other, "x", 5)
            .unwrap();
        assert!(c.task.is_none() && !c.job);
        assert_eq!(done.status, JobStatus::Completed);

        let mut running = job(
            JobStatus::Running,
            vec![
                task("task-1", TaskStatus::Done),
                task("task-2", TaskStatus::Failed),
            ],
        );
        let c = book
            .set(&mut running, Some("task-1"), BlockKind::Other, "x", 5)
            .unwrap();
        assert!(c.task.is_none() && !c.job);
        assert_eq!(running.status, JobStatus::Running);
        assert!(
            book.set(&mut running, Some("nope"), BlockKind::Other, "x", 5)
                .is_err()
        );
    }

    #[test]
    fn a_block_on_the_job_itself_works_without_a_task() {
        let mut book = BlockBook::default();
        let mut j = job(JobStatus::Pending, Vec::new());
        book.set(&mut j, None, BlockKind::Other, "Choose a repo", 5)
            .unwrap();
        assert_eq!(j.status, JobStatus::Blocked);
        book.clear(&mut j, None, 6);
        assert_eq!(j.status, JobStatus::Running);
        assert!(j.blocked.is_none());
    }

    #[test]
    fn approvals_hold_the_task_until_the_last_one_ends() {
        let mut book = BlockBook::default();
        let mut j = job(
            JobStatus::Running,
            vec![task("task-1", TaskStatus::Running)],
        );
        book.approval_requested(&mut j, "task-1", "ap-1", "Run `git push`", 5)
            .unwrap();
        book.approval_requested(&mut j, "task-1", "ap-2", "Edit src/a.rs", 6)
            .unwrap();
        assert_eq!(j.tasks[0].blocked.as_ref().unwrap().since, 5);
        book.approval_resolved(&mut j, "task-1", "ap-2", 7);
        assert_eq!(j.status, JobStatus::Blocked);
        assert_eq!(j.blocked.as_ref().unwrap().reason, "Run `git push`");
        book.approval_resolved(&mut j, "task-1", "ap-1", 8);
        assert_eq!(j.status, JobStatus::Running);
        assert_eq!(j.tasks[0].status, TaskStatus::Running);
        // An end that arrives twice is harmless.
        let c = book.approval_resolved(&mut j, "task-1", "ap-1", 9);
        assert!(c.task.is_none() && !c.job);
    }

    #[test]
    fn an_ended_run_can_be_blocked_and_dismissed_back_to_failed_and_nothing_finishes_over_it() {
        let mut book = BlockBook::default();
        let mut j = job(
            JobStatus::Running,
            vec![
                task("task-1", TaskStatus::Failed),
                task("task-2", TaskStatus::Done),
            ],
        );
        assert!(finish_refusal(&j).is_none());
        // A plain `set` leaves a failed task alone; `set_after_run` blocks it, but never a done one.
        let c = book
            .set(&mut j, Some("task-1"), BlockKind::Permission, "x", 5)
            .unwrap();
        assert!(c.task.is_none() && !c.job);
        let c = book
            .set_after_run(&mut j, "task-2", BlockKind::Permission, "x", 5)
            .unwrap();
        assert!(c.task.is_none() && !c.job);
        let c = book
            .set_after_run(
                &mut j,
                "task-1",
                BlockKind::Permission,
                "2 steps refused",
                6,
            )
            .unwrap();
        assert!(c.job);
        assert_eq!(j.tasks[0].status, TaskStatus::Blocked);
        assert_eq!(j.status, JobStatus::Blocked);

        // Whatever the orchestrator wanted, the job is not finished over it.
        let why = finish_refusal(&j).unwrap();
        assert!(
            is_blocked_refusal(&why) && why.contains("2 steps refused"),
            "{why}"
        );
        let mut job_level = job(JobStatus::Running, Vec::new());
        BlockBook::default()
            .set(&mut job_level, None, BlockKind::Other, "Choose a repo", 5)
            .unwrap();
        assert!(finish_refusal(&job_level).unwrap().contains("the job"));

        let c = book.clear(&mut j, Some("task-1"), 7);
        assert_eq!(c.task.unwrap().status, TaskStatus::Failed);
        assert_eq!(j.status, JobStatus::Running);
        assert!(finish_refusal(&j).is_none());
    }

    #[test]
    fn reasons_are_one_short_line_without_secrets() {
        let r =
            clean_reason("line one\n  line two sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789");
        assert!(!r.contains('\n'));
        assert!(!r.contains("abcdefghijklmnop"));
        assert!(r.starts_with("line one line two"));
        assert!(clean_reason(&"x".repeat(1000)).chars().count() <= MAX_REASON);
    }
}
