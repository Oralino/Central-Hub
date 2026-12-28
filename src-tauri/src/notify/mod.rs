//! Windows toast notifications and the "Needs you" list (T-090). A toast appears only when a
//! job turns Blocked, Completed or Failed, or a chat starts waiting for an approval, the
//! matching setting is on and the hub window is not the focused one. Clicking a toast brings
//! the window up and sends the UI a `notify-open` event naming what to open.
//!
//! `decide` is the one rule for when to toast; `Notifier` applies it to job status events and
//! broker events and hands the text to a `ToastSender` (the real one is Windows only; tests
//! use a fake). A toast that cannot be shown is logged and never affects the job. Toast text
//! names the thing and one reason line, with credentials redacted.
//!
//! "Needs you" items are derived from live state on each call (`needs_you_items`), never stored:
//! blocked jobs persist, so the list survives a restart.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::approvals::{ApprovalRequest, ApprovalSource, Approvals, BrokerEvent, RequestKind};
use crate::chats::claude::shorten;
use crate::github::{PrNotice, ci_failed_reason, first_failing};
use crate::orchestrator::blocked::clean_reason;
use crate::orchestrator::{
    AgentStatus, BlockKind, CiOverall, Job, JobStatus, OrchestratorState, PrStatus, TaskStatus,
    gate_task,
};
use crate::store::NotificationSettings;

#[cfg(test)]
mod tests;

/// Tauri event sent when a toast is clicked; the payload is a `Target`.
pub const NOTIFY_OPEN_EVENT: &str = "notify-open";

/// Longest title and body line of a toast.
const MAX_TITLE: usize = 70;
const MAX_BODY: usize = 160;

/// What a toast, or a "Needs you" row, opens. Mirrors `NotifyTarget` in `src/needsyou/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Target {
    #[serde(rename_all = "camelCase")]
    Job { job_id: String },
    #[serde(rename_all = "camelCase")]
    Task { job_id: String, task_id: String },
    #[serde(rename_all = "camelCase")]
    Chat {
        #[serde(skip_serializing_if = "Option::is_none")]
        chat_id: Option<String>,
    },
}

/// Which setting a toast belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Blocked,
    Finished,
    Failed,
    /// A pull request's checks are all green (T-091).
    PrReady,
}

/// One notification, ready to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    pub kind: ToastKind,
    pub title: String,
    pub body: String,
    pub target: Target,
    /// The request a yes or no answers, for the buttons on a phone's notification (T-190).
    pub approval: Option<String>,
}

/// Shows a toast. The real one talks to Windows; tests record what they are given.
pub trait ToastSender: Send + Sync {
    fn show(&self, toast: &Toast) -> Result<(), String>;
}

/// Whether to toast for a job moving from `prev` to `next`: only on a change into Blocked,
/// Completed or Failed, only when that kind is on, and never while the hub window is the one
/// the owner is looking at. The same status twice (an event sent again) is not a change.
pub fn decide(
    prev: Option<JobStatus>,
    next: JobStatus,
    settings: NotificationSettings,
    window_focused: bool,
) -> Option<ToastKind> {
    if window_focused || prev == Some(next) {
        return None;
    }
    let (kind, on) = match next {
        JobStatus::Blocked => (ToastKind::Blocked, settings.blocked),
        JobStatus::Completed => (ToastKind::Finished, settings.finished),
        JobStatus::Failed => (ToastKind::Failed, settings.failed),
        JobStatus::Pending | JobStatus::Running | JobStatus::Cancelled => return None,
    };
    on.then_some(kind)
}

pub type SettingsSource = Arc<dyn Fn() -> NotificationSettings + Send + Sync>;
pub type FocusSource = Arc<dyn Fn() -> bool + Send + Sync>;

/// Applies `decide` to what happens in the hub and sends the resulting toasts.
pub struct Notifier {
    sender: Arc<dyn ToastSender>,
    settings: SettingsSource,
    focused: FocusSource,
    /// The last status seen per job, so a status sent twice toasts once.
    last: Mutex<HashMap<String, JobStatus>>,
    /// The kind of block each job had when last seen, to tell a new review or QA prompt apart.
    last_block: Mutex<HashMap<String, Option<BlockKind>>>,
}

/// Whether a job blocked as `kind` is a prompt of its own: a job can go from one to the next
/// without leaving Blocked, and each is told once.
fn is_new_prompt(kind: Option<BlockKind>) -> bool {
    is_gate_prompt(kind) || kind == Some(BlockKind::ReadyToFinish)
}

/// Whether `kind` is the review or QA prompt that waits for the owner.
fn is_gate_prompt(kind: Option<BlockKind>) -> bool {
    matches!(kind, Some(BlockKind::ReviewPending | BlockKind::QaPending))
}

impl Notifier {
    pub fn new(
        sender: Arc<dyn ToastSender>,
        settings: SettingsSource,
        focused: FocusSource,
    ) -> Self {
        Self {
            sender,
            settings,
            focused,
            last: Mutex::new(HashMap::new()),
            last_block: Mutex::new(HashMap::new()),
        }
    }

    /// A job's status event was sent; `job` is its state now.
    pub fn job_status(&self, job: &Job, status: JobStatus) {
        let prev = self
            .last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job.id.clone(), status);
        let block = job.blocked.as_ref().map(|b| b.kind);
        let prev_block = self
            .last_block
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job.id.clone(), block)
            .flatten();
        let (settings, focused) = ((self.settings)(), (self.focused)());
        // Review and QA each prompt the owner once: skipping the review moves a blocked job from
        // the review prompt to the QA prompt without leaving Blocked, which is a new prompt.
        let next_prompt = status == JobStatus::Blocked
            && prev == Some(JobStatus::Blocked)
            && block != prev_block
            && is_new_prompt(block);
        let Some(kind) = decide(
            if next_prompt { None } else { prev },
            status,
            settings,
            focused,
        ) else {
            return;
        };
        self.send(job_toast(kind, job));
    }

    /// A pull request's CI result changed (T-091). Each change arrives once (the caller keeps
    /// track), so this only applies the settings and the focus rule. A failing check counts as
    /// "needs you" and uses the Blocked switch; all green has its own switch.
    pub fn pr_notice(&self, job: &Job, notice: &PrNotice) {
        if (self.focused)() {
            return;
        }
        let settings = (self.settings)();
        let name = shorten(job.title.trim(), MAX_TITLE);
        let target = Target::Job {
            job_id: job.id.clone(),
        };
        let toast = match notice {
            PrNotice::CiFailed { check } if settings.blocked => Toast {
                kind: ToastKind::Blocked,
                title: format!("CI failed on '{name}'"),
                body: line(&ci_failed_reason(check), MAX_BODY),
                target,
                approval: None,
            },
            PrNotice::ReadyToMerge if settings.pr_ready => Toast {
                kind: ToastKind::PrReady,
                title: format!("PR ready to merge: '{name}'"),
                body: match &job.pr {
                    Some(pr) => line(&format!("#{}: {}", pr.number, pr.title), MAX_BODY),
                    None => "All checks passed.".to_string(),
                },
                target,
                approval: None,
            },
            _ => return,
        };
        self.send(toast);
    }

    /// An approval broker event. A chat that starts waiting counts as blocked; a build-job
    /// worker's request already blocks its job, which toasts through `job_status`.
    pub fn broker_event(&self, event: &BrokerEvent) {
        let BrokerEvent::Requested(request) = event else {
            return;
        };
        if !matches!(request.source, ApprovalSource::Chat { .. }) {
            return;
        }
        if decide(
            None,
            JobStatus::Blocked,
            (self.settings)(),
            (self.focused)(),
        )
        .is_none()
        {
            return;
        }
        self.send(chat_toast(request));
    }

    fn send(&self, toast: Toast) {
        if let Err(e) = self.sender.show(&toast) {
            eprintln!("[notify] couldn't show a notification: {e}");
        }
    }
}

/// One line for a toast: redacted, flattened and cut.
fn line(text: &str, max: usize) -> String {
    shorten(&clean_reason(text), max)
}

fn job_toast(kind: ToastKind, job: &Job) -> Toast {
    let name = shorten(job.title.trim(), MAX_TITLE);
    let first = |text: Option<&String>, fallback: &str| {
        text.map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .map(|t| line(t, MAX_BODY))
            .unwrap_or_else(|| fallback.to_string())
    };
    match kind {
        ToastKind::Blocked if is_gate_prompt(job.blocked.as_ref().map(|b| b.kind)) => {
            gate_toast(job, &name)
        }
        ToastKind::Blocked => {
            // The oldest blocked task is what the job's reason belongs to.
            let task = job
                .tasks
                .iter()
                .filter(|t| t.status == TaskStatus::Blocked)
                .min_by_key(|t| t.blocked.as_ref().map_or(u64::MAX, |b| b.since));
            let reason = job.blocked.as_ref().map(|b| &b.reason);
            let ready = job
                .blocked
                .as_ref()
                .is_some_and(|b| b.kind == BlockKind::ReadyToFinish);
            Toast {
                kind,
                title: if ready {
                    format!("Job '{name}' is ready to finish")
                } else {
                    format!("Job '{name}' is blocked")
                },
                body: first(reason, "It is waiting for you."),
                target: match task {
                    Some(t) => Target::Task {
                        job_id: job.id.clone(),
                        task_id: t.id.clone(),
                    },
                    None => Target::Job {
                        job_id: job.id.clone(),
                    },
                },
                approval: None,
            }
        }
        // Sent by `Notifier::pr_notice`, never for a status change.
        ToastKind::PrReady => Toast {
            kind,
            title: format!("PR ready to merge: '{name}'"),
            body: "All checks passed.".to_string(),
            target: Target::Job {
                job_id: job.id.clone(),
            },
            approval: None,
        },
        ToastKind::Finished => Toast {
            kind,
            title: format!("Job '{name}' finished"),
            body: first(job.summary.as_ref(), "Its job branch is ready to review."),
            target: Target::Job {
                job_id: job.id.clone(),
            },
            approval: None,
        },
        ToastKind::Failed => Toast {
            kind,
            title: format!("Job '{name}' failed"),
            body: first(
                job.error.as_ref().or(job.summary.as_ref()),
                "Open the job to see what happened.",
            ),
            target: Target::Job {
                job_id: job.id.clone(),
            },
            approval: None,
        },
    }
}

/// The toast of a review or QA prompt: its own title per step, the job and task named in the body.
fn gate_toast(job: &Job, name: &str) -> Toast {
    let why = job.blocked.as_ref();
    let step = if why.is_some_and(|b| b.kind == BlockKind::QaPending) {
        "QA"
    } else {
        "Review"
    };
    let task = gate_task(job).filter(|t| t.status == TaskStatus::Review);
    let reason = why.map(|b| b.reason.as_str()).unwrap_or_default();
    let body = match task {
        Some(t) => format!(
            "Job '{name}', task '{}': {reason}",
            shorten(t.title.trim(), MAX_TITLE)
        ),
        None => format!("Job '{name}': {reason}"),
    };
    Toast {
        kind: ToastKind::Blocked,
        title: format!("{step} is waiting for you"),
        body: line(&body, MAX_BODY),
        target: match task {
            Some(t) => Target::Task {
                job_id: job.id.clone(),
                task_id: t.id.clone(),
            },
            None => Target::Job {
                job_id: job.id.clone(),
            },
        },
        approval: None,
    }
}

fn chat_toast(request: &ApprovalRequest) -> Toast {
    let what = if request.target.trim().is_empty() {
        request.tool_name.clone()
    } else {
        format!("{}: {}", request.tool_name, request.target)
    };
    let chat_id = match &request.source {
        ApprovalSource::Chat { chat_id, .. } => chat_id.clone(),
        ApprovalSource::Job { .. } => None,
    };
    Toast {
        kind: ToastKind::Blocked,
        title: match request.asker {
            Some(_) => "A subagent is waiting for your approval".into(),
            None => "A chat is waiting for your approval".into(),
        },
        body: line(&what, MAX_BODY),
        target: Target::Chat { chat_id },
        approval: request_answer(request),
    }
}

/// The id of a request Allow or Deny can answer without reading more: a command or a file, not a
/// plan or a question.
fn request_answer(request: &ApprovalRequest) -> Option<String> {
    matches!(request.kind, RequestKind::Command | RequestKind::File).then(|| request.id.clone())
}

/// Whether the owner is at the hub window: it has the focus and the PC was used in the last two
/// minutes. An owner who walked away with Central in front still gets notifications (T-190).
pub fn owner_watching(app: &AppHandle) -> bool {
    window_focused(app) && idle_ms().is_none_or(|ms| ms < 120_000)
}

/// Milliseconds since the last key press or mouse move on this PC.
#[cfg(windows)]
fn idle_ms() -> Option<u32> {
    use windows_sys::Win32::System::SystemInformation::GetTickCount;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut last = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: `last` is a valid struct with its size set, as the call asks.
    let ok = unsafe { GetLastInputInfo(&mut last) };
    // SAFETY: no arguments and no memory involved.
    (ok != 0).then(|| unsafe { GetTickCount() }.wrapping_sub(last.dwTime))
}

#[cfg(not(windows))]
fn idle_ms() -> Option<u32> {
    None
}

/// Whether the hub window is visible, not minimised and has the focus, also while the built-in
/// browser has a page open in it (T-173).
pub fn window_focused(app: &AppHandle) -> bool {
    let Some(win) = app.get_window("main") else {
        return false;
    };
    win.is_visible().unwrap_or(false)
        && !win.is_minimized().unwrap_or(false)
        && win.is_focused().unwrap_or(false)
}

/// The real sender: a Windows toast whose click shows the window and sends `notify-open`.
#[cfg(windows)]
pub struct WindowsToasts {
    app: AppHandle,
    app_id: String,
}

#[cfg(windows)]
impl WindowsToasts {
    pub fn new(app: AppHandle) -> Self {
        // An unpackaged dev run has no registered app id; PowerShell's lets toasts show.
        let app_id = if tauri::is_dev() {
            tauri_winrt_notification::Toast::POWERSHELL_APP_ID.to_string()
        } else {
            app.config().identifier.clone()
        };
        Self { app, app_id }
    }
}

#[cfg(windows)]
impl ToastSender for WindowsToasts {
    fn show(&self, toast: &Toast) -> Result<(), String> {
        use tauri::Emitter;
        let app = self.app.clone();
        let target = toast.target.clone();
        tauri_winrt_notification::Toast::new(&self.app_id)
            .title(&toast.title)
            .text1(&toast.body)
            .on_activated(move |_| {
                crate::tray::show_main_window(&app);
                let _ = app.emit(NOTIFY_OPEN_EVENT, &target);
                Ok(())
            })
            .show()
            .map_err(|e| e.to_string())
    }
}

/// No toasts on platforms the hub does not ship for.
#[cfg(not(windows))]
pub struct WindowsToasts;

#[cfg(not(windows))]
impl WindowsToasts {
    pub fn new(_app: AppHandle) -> Self {
        Self
    }
}

#[cfg(not(windows))]
impl ToastSender for WindowsToasts {
    fn show(&self, _toast: &Toast) -> Result<(), String> {
        Ok(())
    }
}

/// What a "Needs you" row is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ItemKind {
    /// A job or task is blocked.
    Blocked,
    /// An approval request waits.
    Approval,
}

/// One row of the "Needs you" list. Mirrors `NeedsYouItem` in `src/needsyou/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeedsYouItem {
    pub id: String,
    pub kind: ItemKind,
    pub title: String,
    pub reason: String,
    /// UNIX seconds since it started waiting.
    pub since: u64,
    pub target: Target,
    /// Why a blocked job or task waits, so the UI offers the right actions; `None` for an
    /// approval request and for a failing pull request.
    pub block_kind: Option<BlockKind>,
    /// The worker that is still running a blocked task (the block leaves it running), so the
    /// UI offers Keep waiting and Cancel task instead of Retry; `None` for everything else.
    pub live_agent_id: Option<String>,
    /// The task a task row, or a review or QA prompt, is about, so the UI can run or skip the
    /// step for it; `None` for the other job rows, approvals and pull requests.
    pub task_id: Option<String>,
    /// That task's title.
    pub task_title: Option<String>,
}

/// Everything waiting for the owner, longest waiting first: blocked tasks (and blocked jobs
/// without a blocked task) and pending approvals. A worker's approval that already blocks its
/// task is shown once, as that task.
pub fn needs_you_items(jobs: &[Job], approvals: &[ApprovalRequest]) -> Vec<NeedsYouItem> {
    let mut items = Vec::new();
    for job in jobs.iter().filter(|j| j.status == JobStatus::Blocked) {
        let name = shorten(job.title.trim(), MAX_TITLE);
        let blocked_tasks: Vec<_> = job
            .tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Blocked)
            .collect();
        for task in &blocked_tasks {
            let Some(why) = &task.blocked else { continue };
            let live_agent_id = job
                .agents
                .iter()
                .find(|a| {
                    a.status == AgentStatus::Running
                        && a.current_task_id.as_deref() == Some(task.id.as_str())
                })
                .map(|a| a.id.clone());
            items.push(NeedsYouItem {
                id: format!("task:{}:{}", job.id, task.id),
                kind: ItemKind::Blocked,
                title: format!(
                    "Task '{}' in job '{name}'",
                    shorten(task.title.trim(), MAX_TITLE)
                ),
                reason: why.reason.clone(),
                since: why.since,
                target: Target::Task {
                    job_id: job.id.clone(),
                    task_id: task.id.clone(),
                },
                block_kind: Some(why.kind),
                live_agent_id,
                task_id: Some(task.id.clone()),
                task_title: Some(task.title.clone()),
            });
        }
        // The job's own block, when no task carries it.
        if blocked_tasks.is_empty() {
            let why = job.blocked.clone();
            let why_kind = why.as_ref().map(|b| b.kind);
            // A review or QA prompt is about the task waiting in Review: one row per step.
            let gate = why_kind
                .filter(|k| is_gate_prompt(Some(*k)))
                .and_then(|k| gate_task(job).map(|t| (k, t)));
            let (id, target, task_id, task_title) = match gate {
                Some((kind, t)) => (
                    format!(
                        "{}:{}:{}",
                        if kind == BlockKind::QaPending {
                            "qa"
                        } else {
                            "review"
                        },
                        job.id,
                        t.id
                    ),
                    Target::Task {
                        job_id: job.id.clone(),
                        task_id: t.id.clone(),
                    },
                    Some(t.id.clone()),
                    Some(t.title.clone()),
                ),
                None => (
                    format!("job:{}", job.id),
                    Target::Job {
                        job_id: job.id.clone(),
                    },
                    None,
                    None,
                ),
            };
            items.push(NeedsYouItem {
                id,
                kind: ItemKind::Blocked,
                title: format!("Job '{name}'"),
                reason: why.as_ref().map(|b| b.reason.clone()).unwrap_or_default(),
                since: why.map_or(job.updated_at, |b| b.since),
                target,
                block_kind: why_kind,
                live_agent_id: None,
                task_id,
                task_title,
            });
        }
    }
    // An open pull request that can't be read, or whose CI failed, waits for the owner until
    // it is dismissed, sent to the agent, green or closed (T-091, T-166). The job stays finished.
    for job in jobs {
        let Some(pr) = job
            .pr
            .as_ref()
            .filter(|p| p.state == PrStatus::Open && !p.dismissed)
        else {
            continue;
        };
        if let Some(reason) = pr.unreadable.as_deref() {
            items.push(NeedsYouItem {
                id: format!("pr-unreadable:{}", job.id),
                kind: ItemKind::Blocked,
                title: format!(
                    "PR #{} of job '{}'",
                    pr.number,
                    shorten(job.title.trim(), MAX_TITLE)
                ),
                reason: format!("Can't read this pull request: {reason}"),
                since: job.updated_at,
                target: Target::Job {
                    job_id: job.id.clone(),
                },
                block_kind: None,
                live_agent_id: None,
                task_id: None,
                task_title: None,
            });
            continue;
        }
        let Some(ci) = job.ci.as_ref().filter(|c| c.overall == CiOverall::Failing) else {
            continue;
        };
        if ci.sent_to_agent {
            continue;
        }
        items.push(NeedsYouItem {
            id: format!("ci:{}", job.id),
            kind: ItemKind::Blocked,
            title: format!(
                "PR #{} of job '{}'",
                pr.number,
                shorten(job.title.trim(), MAX_TITLE)
            ),
            reason: ci_failed_reason(first_failing(ci).map_or("a check", |c| c.name.as_str())),
            since: ci.updated_at,
            target: Target::Job {
                job_id: job.id.clone(),
            },
            block_kind: None,
            live_agent_id: None,
            task_id: None,
            task_title: None,
        });
    }
    for request in approvals {
        let item = match &request.source {
            ApprovalSource::Chat { chat_id, .. } => NeedsYouItem {
                id: format!("approval:{}", request.id),
                kind: ItemKind::Approval,
                title: format!("Chat approval: {}", request.tool_name),
                reason: approval_line(request),
                since: request.created_at_ms / 1000,
                target: Target::Chat {
                    chat_id: chat_id.clone(),
                },
                block_kind: None,
                live_agent_id: None,
                task_id: None,
                task_title: None,
            },
            ApprovalSource::Job {
                job_id, task_id, ..
            } => {
                let shown_as_task = jobs.iter().any(|j| {
                    &j.id == job_id
                        && j.tasks
                            .iter()
                            .any(|t| &t.id == task_id && t.status == TaskStatus::Blocked)
                });
                if shown_as_task {
                    continue;
                }
                let name = jobs
                    .iter()
                    .find(|j| &j.id == job_id)
                    .map_or_else(|| job_id.clone(), |j| shorten(j.title.trim(), MAX_TITLE));
                NeedsYouItem {
                    id: format!("approval:{}", request.id),
                    kind: ItemKind::Approval,
                    title: format!("Approval for job '{name}'"),
                    reason: approval_line(request),
                    since: request.created_at_ms / 1000,
                    target: Target::Task {
                        job_id: job_id.clone(),
                        task_id: task_id.clone(),
                    },
                    block_kind: None,
                    live_agent_id: None,
                    task_id: None,
                    task_title: None,
                }
            }
        };
        items.push(item);
    }
    items.sort_by(|a, b| a.since.cmp(&b.since).then_with(|| a.id.cmp(&b.id)));
    items
}

fn approval_line(request: &ApprovalRequest) -> String {
    if request.target.trim().is_empty() {
        line(&request.tool_name, MAX_BODY)
    } else {
        line(
            &format!("{}: {}", request.tool_name, request.target),
            MAX_BODY,
        )
    }
}

/// Lists what waits for the owner now: blocked jobs and tasks, and pending approvals.
#[tauri::command]
pub fn needs_you_list(
    jobs: State<'_, OrchestratorState>,
    approvals: State<'_, Approvals>,
) -> Vec<NeedsYouItem> {
    needs_you_items(&jobs.list_jobs(), &approvals.broker().pending())
}
