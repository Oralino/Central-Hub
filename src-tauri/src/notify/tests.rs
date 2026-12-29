use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::json;

use super::*;
use crate::approvals::{ApprovalResolved, Outcome, RequestKind};
use crate::orchestrator::{AgentState, BlockKind, Blocked, Task};
use crate::providers::Usage;

const ALL_ON: NotificationSettings = NotificationSettings {
    blocked: true,
    finished: true,
    failed: true,
    pr_ready: true,
};

#[derive(Default)]
struct FakeSender {
    sent: Mutex<Vec<Toast>>,
    fail: AtomicBool,
}

impl ToastSender for FakeSender {
    fn show(&self, toast: &Toast) -> Result<(), String> {
        if self.fail.load(Ordering::SeqCst) {
            return Err("no toast support".into());
        }
        self.sent.lock().unwrap().push(toast.clone());
        Ok(())
    }
}

impl FakeSender {
    fn sent(&self) -> Vec<Toast> {
        self.sent.lock().unwrap().clone()
    }
}

struct Rig {
    sender: Arc<FakeSender>,
    notifier: Notifier,
    settings: Arc<Mutex<NotificationSettings>>,
    focused: Arc<AtomicBool>,
}

fn rig() -> Rig {
    let sender = Arc::new(FakeSender::default());
    let settings = Arc::new(Mutex::new(ALL_ON));
    let focused = Arc::new(AtomicBool::new(false));
    let notifier = Notifier::new(
        sender.clone(),
        {
            let s = Arc::clone(&settings);
            Arc::new(move || *s.lock().unwrap())
        },
        {
            let f = Arc::clone(&focused);
            Arc::new(move || f.load(Ordering::SeqCst))
        },
    );
    Rig {
        sender,
        notifier,
        settings,
        focused,
    }
}

fn task(id: &str, status: TaskStatus, blocked: Option<Blocked>) -> Task {
    Task {
        api_cost_usd: 0.0,
        id: id.into(),
        title: format!("Build {id}"),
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
        blocked,
        routed_by: None,
        held: false,
        takeoverable: false,
        ended_at: None,
        created_at: 1,
        updated_at: 1,
    }
}

fn job(id: &str, status: JobStatus, tasks: Vec<Task>) -> Job {
    Job {
        api_cost_usd: 0.0,
        id: id.into(),
        title: "Add login".into(),
        goal: "g".into(),
        repo_path: "C:/repo".into(),
        job_branch: format!("hub/job-{id}"),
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

fn blocked(kind: BlockKind, reason: &str, since: u64) -> Blocked {
    Blocked {
        kind,
        reason: reason.into(),
        since,
    }
}

fn blocked_job(id: &str) -> Job {
    let why = blocked(BlockKind::Approval, "Bash: git push", 100);
    let mut j = job(
        id,
        JobStatus::Blocked,
        vec![task("task-1", TaskStatus::Blocked, Some(why.clone()))],
    );
    j.blocked = Some(why);
    j
}

fn request(id: &str, source: ApprovalSource) -> ApprovalRequest {
    ApprovalRequest {
        id: id.into(),
        source,
        agent: "Claude Code".into(),
        asker: None,
        cwd: "C:/work".into(),
        tool_name: "Bash".into(),
        input: json!({ "command": "git push" }),
        kind: RequestKind::Command,
        target: "git push".into(),
        rule: None,
        rule_blocked: None,
        can_switch_auto: false,
        created_at_ms: 5_000,
        expires_at_ms: None,
    }
}

fn chat_source(chat_id: Option<&str>) -> ApprovalSource {
    ApprovalSource::Chat {
        chat_id: chat_id.map(str::to_string),
        model: None,
    }
}

fn job_source(job_id: &str, task_id: &str) -> ApprovalSource {
    ApprovalSource::Job {
        job_id: job_id.into(),
        task_id: task_id.into(),
        agent_id: "w1".into(),
        role: "Builder".into(),
        provider: "claudeCode".into(),
        model: "sonnet".into(),
    }
}

#[test]
fn decide_truth_table() {
    use JobStatus::*;
    let on = ALL_ON;
    // Each transition into a toast status, window in the background.
    assert_eq!(
        decide(Some(Running), Blocked, on, false),
        Some(ToastKind::Blocked)
    );
    assert_eq!(
        decide(Some(Running), Completed, on, false),
        Some(ToastKind::Finished)
    );
    assert_eq!(
        decide(Some(Running), Failed, on, false),
        Some(ToastKind::Failed)
    );
    assert_eq!(
        decide(Some(Blocked), Failed, on, false),
        Some(ToastKind::Failed)
    );
    // First status ever seen counts as a change.
    assert_eq!(decide(None, Failed, on, false), Some(ToastKind::Failed));
    // Statuses that never toast.
    for next in [Pending, Running, Cancelled] {
        assert_eq!(decide(Some(Blocked), next, on, false), None, "{next:?}");
    }
    // The window is in front: nothing.
    for next in [Blocked, Completed, Failed] {
        assert_eq!(decide(Some(Running), next, on, true), None, "{next:?}");
    }
    // The same status again: nothing.
    for same in [Blocked, Completed, Failed] {
        assert_eq!(decide(Some(same), same, on, false), None, "{same:?}");
    }
    // Each kind can be switched off on its own.
    let off = |blocked, finished, failed| NotificationSettings {
        blocked,
        finished,
        failed,
        pr_ready: true,
    };
    assert_eq!(
        decide(Some(Running), Blocked, off(false, true, true), false),
        None
    );
    assert_eq!(
        decide(Some(Running), Completed, off(true, false, true), false),
        None
    );
    assert_eq!(
        decide(Some(Running), Failed, off(true, true, false), false),
        None
    );
    assert_eq!(
        decide(Some(Running), Completed, off(false, true, false), false),
        Some(ToastKind::Finished)
    );
}

#[test]
fn a_blocked_job_toasts_once_with_its_reason_and_task() {
    let r = rig();
    let j = blocked_job("1-1");
    r.notifier
        .job_status(&job("1-1", JobStatus::Running, vec![]), JobStatus::Running);
    r.notifier.job_status(&j, JobStatus::Blocked);
    // The same event sent again changes nothing.
    r.notifier.job_status(&j, JobStatus::Blocked);

    let sent = r.sender.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, ToastKind::Blocked);
    assert_eq!(sent[0].title, "Job 'Add login' is blocked");
    assert_eq!(sent[0].body, "Bash: git push");
    assert_eq!(
        sent[0].target,
        Target::Task {
            job_id: "1-1".into(),
            task_id: "task-1".into()
        }
    );

    // Unblocked and blocked again is a new thing to tell the owner.
    r.notifier
        .job_status(&job("1-1", JobStatus::Running, vec![]), JobStatus::Running);
    r.notifier.job_status(&j, JobStatus::Blocked);
    assert_eq!(r.sender.sent().len(), 2);
}

#[test]
fn finished_and_failed_jobs_toast_with_their_text() {
    let r = rig();
    let mut done = job("1-1", JobStatus::Completed, vec![]);
    done.summary = Some("Login works.\nTests pass.".into());
    r.notifier.job_status(&done, JobStatus::Completed);
    let mut bad = job("1-2", JobStatus::Failed, vec![]);
    bad.error = Some("The hub closed while this job was running.".into());
    r.notifier.job_status(&bad, JobStatus::Failed);

    let sent = r.sender.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].title, "Job 'Add login' finished");
    assert_eq!(sent[0].body, "Login works. Tests pass.");
    assert_eq!(
        sent[0].target,
        Target::Job {
            job_id: "1-1".into()
        }
    );
    assert_eq!(sent[1].title, "Job 'Add login' failed");
    assert_eq!(sent[1].body, "The hub closed while this job was running.");
}

#[test]
fn a_focused_window_or_a_switched_off_kind_shows_nothing() {
    let r = rig();
    r.focused.store(true, Ordering::SeqCst);
    r.notifier
        .job_status(&blocked_job("1-1"), JobStatus::Blocked);
    assert!(r.sender.sent().is_empty());

    r.focused.store(false, Ordering::SeqCst);
    r.settings.lock().unwrap().failed = false;
    r.notifier
        .job_status(&job("1-2", JobStatus::Failed, vec![]), JobStatus::Failed);
    assert!(r.sender.sent().is_empty());
    r.notifier.job_status(
        &job("1-3", JobStatus::Completed, vec![]),
        JobStatus::Completed,
    );
    assert_eq!(r.sender.sent().len(), 1);
}

#[test]
fn a_chat_approval_toasts_but_a_job_workers_approval_does_not() {
    let r = rig();
    r.notifier.broker_event(&BrokerEvent::Requested(request(
        "ap-1",
        chat_source(Some("c1")),
    )));
    r.notifier.broker_event(&BrokerEvent::Requested(request(
        "ap-2",
        job_source("1-1", "task-1"),
    )));
    r.notifier
        .broker_event(&BrokerEvent::Resolved(ApprovalResolved {
            request: request("ap-1", chat_source(Some("c1"))),
            outcome: Outcome::Allowed,
        }));

    let sent = r.sender.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, ToastKind::Blocked);
    assert_eq!(sent[0].title, "A chat is waiting for your approval");
    assert_eq!(sent[0].body, "Bash: git push");
    assert_eq!(
        sent[0].target,
        Target::Chat {
            chat_id: Some("c1".into())
        }
    );

    // Not while the window is in front, and not when "Blocked" is off.
    r.focused.store(true, Ordering::SeqCst);
    r.notifier
        .broker_event(&BrokerEvent::Requested(request("ap-3", chat_source(None))));
    r.focused.store(false, Ordering::SeqCst);
    r.settings.lock().unwrap().blocked = false;
    r.notifier
        .broker_event(&BrokerEvent::Requested(request("ap-4", chat_source(None))));
    assert_eq!(r.sender.sent().len(), 1);
}

#[test]
fn a_toast_that_cannot_be_shown_is_dropped_quietly() {
    let r = rig();
    r.sender.fail.store(true, Ordering::SeqCst);
    r.notifier
        .job_status(&blocked_job("1-1"), JobStatus::Blocked);
    assert!(r.sender.sent().is_empty());
}

#[test]
fn toast_text_never_carries_a_credential() {
    let r = rig();
    let mut bad = job("1-1", JobStatus::Failed, vec![]);
    bad.error =
        Some("push failed with token sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789".into());
    r.notifier.job_status(&bad, JobStatus::Failed);
    let mut req = request("ap-1", chat_source(Some("c1")));
    req.target = "curl -H 'Authorization: Bearer abcdefghijklmnopqrstuvwxyz0123456789' x".into();
    r.notifier.broker_event(&BrokerEvent::Requested(req));
    for toast in r.sender.sent() {
        assert!(!toast.body.contains("abcdefghijklmnop"), "{}", toast.body);
    }
}

#[test]
fn the_open_payload_has_the_shape_the_ui_expects() {
    let job = serde_json::to_value(Target::Job {
        job_id: "1-1".into(),
    })
    .unwrap();
    assert_eq!(job, json!({ "kind": "job", "jobId": "1-1" }));
    let task = serde_json::to_value(Target::Task {
        job_id: "1-1".into(),
        task_id: "task-2".into(),
    })
    .unwrap();
    assert_eq!(
        task,
        json!({ "kind": "task", "jobId": "1-1", "taskId": "task-2" })
    );
    let chat = serde_json::to_value(Target::Chat {
        chat_id: Some("c1".into()),
    })
    .unwrap();
    assert_eq!(chat, json!({ "kind": "chat", "chatId": "c1" }));
    let unknown = serde_json::to_value(Target::Chat { chat_id: None }).unwrap();
    assert_eq!(unknown, json!({ "kind": "chat" }));
}

#[test]
fn needs_you_lists_blocked_tasks_jobs_and_approvals_oldest_first() {
    // A job blocked on a task (since 100), a job blocked on itself (since 50), a running job.
    let with_task = blocked_job("1-1");
    let mut alone = job(
        "1-2",
        JobStatus::Blocked,
        vec![task("task-1", TaskStatus::Review, None)],
    );
    alone.title = "Second".into();
    alone.blocked = Some(blocked(BlockKind::ReviewCap, "3 review rounds used", 50));
    let running = job(
        "1-3",
        JobStatus::Running,
        vec![task("task-1", TaskStatus::Running, None)],
    );
    let approvals = vec![
        // A chat's approval (created 5 s) and a worker's approval already shown as its task.
        request("ap-1", chat_source(Some("c1"))),
        request("ap-2", job_source("1-1", "task-1")),
        // A worker's approval of a job the list does not show as blocked.
        request("ap-3", job_source("1-3", "task-1")),
    ];

    let items = needs_you_items(&[with_task, alone, running], &approvals);
    let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "approval:ap-1",
            "approval:ap-3",
            "job:1-2",
            "task:1-1:task-1"
        ]
    );

    assert_eq!(items[0].kind, ItemKind::Approval);
    assert_eq!(items[0].title, "Chat approval: Bash");
    assert_eq!(items[0].reason, "Bash: git push");
    assert_eq!(items[0].since, 5);
    assert_eq!(
        items[0].target,
        Target::Chat {
            chat_id: Some("c1".into())
        }
    );
    assert_eq!(items[1].title, "Approval for job 'Add login'");
    assert_eq!(
        items[1].target,
        Target::Task {
            job_id: "1-3".into(),
            task_id: "task-1".into()
        }
    );
    assert_eq!(items[2].kind, ItemKind::Blocked);
    assert_eq!(items[2].title, "Job 'Second'");
    assert_eq!(items[2].reason, "3 review rounds used");
    assert_eq!(items[2].since, 50);
    assert_eq!(items[3].title, "Task 'Build task-1' in job 'Add login'");
    assert_eq!(items[3].since, 100);

    assert!(needs_you_items(&[], &[]).is_empty());
}

/// A job that idles on the review or QA gate: `task-1` waits in Review, the job holds a block.
fn gate_job(kind: BlockKind, reason: &str, since: u64) -> Job {
    let mut j = job(
        "1-1",
        JobStatus::Blocked,
        vec![task("task-1", TaskStatus::Review, None)],
    );
    j.blocked = Some(blocked(kind, reason, since));
    j
}

#[test]
fn the_review_and_qa_prompts_toast_once_each_with_their_own_text() {
    let r = rig();
    r.notifier
        .job_status(&job("1-1", JobStatus::Running, vec![]), JobStatus::Running);
    let review = gate_job(
        BlockKind::ReviewPending,
        "Ready for review. Run the review or skip it.",
        10,
    );
    r.notifier.job_status(&review, JobStatus::Blocked);
    // The same prompt announced again is no new prompt.
    r.notifier.job_status(&review, JobStatus::Blocked);
    let sent = r.sender.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].kind, ToastKind::Blocked);
    assert_eq!(sent[0].title, "Review is waiting for you");
    assert!(sent[0].body.contains("Job 'Add login'"), "{}", sent[0].body);
    assert!(
        sent[0].body.contains("task 'Build task-1'"),
        "{}",
        sent[0].body
    );
    assert!(
        sent[0].body.contains("Run the review or skip it"),
        "{}",
        sent[0].body
    );
    assert_eq!(
        sent[0].target,
        Target::Task {
            job_id: "1-1".into(),
            task_id: "task-1".into()
        }
    );

    // The review was skipped: still Blocked, but the QA prompt is a new one and toasts again.
    let qa = gate_job(BlockKind::QaPending, "Ready for QA. Run QA or skip it.", 20);
    r.notifier.job_status(&qa, JobStatus::Blocked);
    r.notifier.job_status(&qa, JobStatus::Blocked);
    let sent = r.sender.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1].title, "QA is waiting for you");
    assert!(
        sent[1].body.contains("Run QA or skip it"),
        "{}",
        sent[1].body
    );

    // Running again and then a QA prompt after an approval: a third toast.
    r.notifier
        .job_status(&job("1-1", JobStatus::Running, vec![]), JobStatus::Running);
    r.notifier.job_status(&qa, JobStatus::Blocked);
    assert_eq!(r.sender.sent().len(), 3);

    // A focused window and the Blocked switch still apply.
    r.focused.store(true, Ordering::SeqCst);
    r.notifier.job_status(&review, JobStatus::Running);
    r.notifier.job_status(&review, JobStatus::Blocked);
    assert_eq!(r.sender.sent().len(), 3);
}

#[test]
fn another_kind_of_block_keeps_the_generic_toast() {
    let r = rig();
    r.notifier
        .job_status(&blocked_job("1-1"), JobStatus::Blocked);
    let sent = r.sender.sent();
    assert_eq!(sent[0].title, "Job 'Add login' is blocked");
}

#[test]
fn the_review_and_qa_prompts_are_rows_of_needs_you_with_what_the_ui_needs() {
    let review = gate_job(
        BlockKind::ReviewPending,
        "Ready for review. Run the review or skip it.",
        10,
    );
    let items = needs_you_items(&[review], &[]);
    assert_eq!(items.len(), 1);
    let row = &items[0];
    assert_eq!(row.id, "review:1-1:task-1");
    assert_eq!(row.kind, ItemKind::Blocked);
    assert_eq!(row.block_kind, Some(BlockKind::ReviewPending));
    assert_eq!(row.task_id.as_deref(), Some("task-1"));
    assert_eq!(row.task_title.as_deref(), Some("Build task-1"));
    assert_eq!(row.reason, "Ready for review. Run the review or skip it.");
    assert_eq!(row.since, 10);
    assert_eq!(
        row.target,
        Target::Task {
            job_id: "1-1".into(),
            task_id: "task-1".into()
        }
    );

    let qa = gate_job(
        BlockKind::QaPending,
        "QA failed. Run QA again, send the failure to the agent or skip it.",
        20,
    );
    let items = needs_you_items(&[qa], &[]);
    assert_eq!(items[0].id, "qa:1-1:task-1");
    assert_eq!(items[0].block_kind, Some(BlockKind::QaPending));
    let wire = serde_json::to_value(&items[0]).unwrap();
    assert_eq!(wire["blockKind"], "qaPending");
    assert_eq!(wire["taskId"], "task-1");
    assert_eq!(wire["taskTitle"], "Build task-1");
    // Rows that are not about a task carry none.
    let plain = needs_you_items(&[blocked_job("1-2")], &[request("a", chat_source(None))]);
    assert!(plain.iter().any(|i| i.task_id.is_none()));
}

#[test]
fn needs_you_wire_format() {
    let items = needs_you_items(&[blocked_job("1-1")], &[]);
    let wire = serde_json::to_value(&items[0]).unwrap();
    assert_eq!(
        wire,
        json!({
            "id": "task:1-1:task-1",
            "kind": "blocked",
            "title": "Task 'Build task-1' in job 'Add login'",
            "reason": "Bash: git push",
            "since": 100,
            "target": { "kind": "task", "jobId": "1-1", "taskId": "task-1" },
            "blockKind": "approval",
            "liveAgentId": null,
            "taskId": "task-1",
            "taskTitle": "Build task-1"
        })
    );
}

#[test]
fn needs_you_rows_carry_the_block_kind_for_the_right_actions() {
    let why = blocked(
        BlockKind::Permission,
        "2 steps refused in \"Accept edits\" mode.",
        10,
    );
    let mut permission = job(
        "1-1",
        JobStatus::Blocked,
        vec![task("task-1", TaskStatus::Blocked, Some(why.clone()))],
    );
    permission.blocked = Some(why);
    let mut capped = job(
        "1-2",
        JobStatus::Blocked,
        vec![task("task-1", TaskStatus::Review, None)],
    );
    capped.blocked = Some(blocked(BlockKind::ReviewCap, "3 review rounds used", 20));
    let running = job(
        "1-3",
        JobStatus::Running,
        vec![task("task-1", TaskStatus::Running, None)],
    );
    let approvals = vec![
        request("ap-1", chat_source(Some("c1"))),
        request("ap-3", job_source("1-3", "task-1")),
    ];
    let items = needs_you_items(&[permission, capped, running], &approvals);
    let kind_of = |id: &str| items.iter().find(|i| i.id == id).unwrap().block_kind;
    assert_eq!(kind_of("task:1-1:task-1"), Some(BlockKind::Permission));
    assert_eq!(kind_of("job:1-2"), Some(BlockKind::ReviewCap));
    // Approval requests carry none: they are answered through the approval broker.
    assert_eq!(kind_of("approval:ap-1"), None);
    assert_eq!(kind_of("approval:ap-3"), None);
    let wire =
        serde_json::to_value(items.iter().find(|i| i.id == "task:1-1:task-1").unwrap()).unwrap();
    assert_eq!(wire["blockKind"], json!("permission"));
}
