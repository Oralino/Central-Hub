//! Tests of the reviewer and QA gates (T-092). No real agent, no `gh`, no network: reviews and
//! QA runs are played by `FakeReviewer` and `FakeQaRunner`, workers by the mock provider.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tempfile::TempDir;

use super::engine::OrchestratorState;
use super::model::{
    AgentState, AgentStatus, BlockKind, CheckState, Delivery, Job, JobStatus, StartJobRequest,
    TaskStatus, WorkerSpec,
};
use super::review::fakes::{BlockingReviewer, FakeQaRunner, FakeReviewer, approved, changes};
use super::review::{
    CommentSide, CommentStatus, GateStep, NewComment, QA_PENDING, REVIEW_PENDING, ReviewConfig,
    ReviewState, ReviewVerdict, SKIPPED_SEND_BACK, Severity, derive_plan, fix_message, gate_block,
    is_gate_refusal, parse_review_output, pick_reviewer, qa_failure_message, review_gate,
};
use super::tools::{AssignTaskInput, FinishJobInput, MergeTaskInput, execute_hub_tool};
use crate::extensions::roots::Roots;
use crate::providers::Usage;
use crate::store::RoleKind;
use crate::workspace::git::run_git_ok;

fn init_repo(tmp: &TempDir) -> PathBuf {
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    run_git_ok(&repo, ["init", "-b", "main"]).unwrap();
    run_git_ok(&repo, ["config", "user.name", "Test Owner"]).unwrap();
    run_git_ok(&repo, ["config", "user.email", "owner@example.com"]).unwrap();
    std::fs::write(repo.join("README.md"), "# Sample\n").unwrap();
    run_git_ok(&repo, ["add", "README.md"]).unwrap();
    run_git_ok(&repo, ["commit", "-m", "initial commit"]).unwrap();
    repo
}

fn spec(id: &str, role: &str, provider: &str, model: &str, kind: Option<RoleKind>) -> WorkerSpec {
    WorkerSpec {
        id: id.into(),
        role: role.into(),
        provider: provider.into(),
        model: model.into(),
        effort: None,
        harness: None,
        tool: None,
        role_kind: kind,
    }
}

struct Rig {
    tmp: TempDir,
    state: OrchestratorState,
    job_id: String,
    reviewer: Arc<FakeReviewer>,
    qa: Arc<FakeQaRunner>,
    statuses: Arc<Mutex<Vec<JobStatus>>>,
}

impl Rig {
    /// Writer `mock`/`m1`, a reviewer on `mock-rev` (found by its legacy role text) and a QA
    /// agent; review and QA on.
    fn new(script: Vec<Result<super::review::ReviewOutput, String>>) -> Self {
        Self::build(
            FakeReviewer::new(script),
            FakeQaRunner::new(&["Frontend format", "Typecheck", "Rust tests"]),
            ("mock-rev", "r1"),
            true,
        )
    }

    fn build(
        reviewer: FakeReviewer,
        qa: FakeQaRunner,
        reviewer_on: (&str, &str),
        gated: bool,
    ) -> Self {
        let tmp = TempDir::new().unwrap();
        let repo = init_repo(&tmp);
        let home = tmp.path().join("home");
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let state =
            OrchestratorState::with_worktrees_root(Roots::new(home), data, tmp.path().join("wt"));
        state.register_provider(
            "mock-rev",
            Arc::new(crate::providers::mock::MockProvider::default()),
        );
        let reviewer = Arc::new(reviewer);
        let qa = Arc::new(qa);
        state.set_reviewer(reviewer.clone());
        state.set_qa_runner(qa.clone());
        let statuses = Arc::new(Mutex::new(Vec::new()));
        {
            let statuses = Arc::clone(&statuses);
            state.set_status_hook(Arc::new(move |_, status| {
                statuses.lock().unwrap().push(status);
            }));
        }
        let job = state
            .create_job(
                StartJobRequest {
                    title: Some("Add login".into()),
                    goal: "Build a login page".into(),
                    repo_path: repo.to_string_lossy().into_owned(),
                    workers: vec![
                        spec("rev", "Code reviewer", reviewer_on.0, reviewer_on.1, None),
                        spec("qa", "QA checker", "mock-rev", "q1", None),
                        spec("writer", "Builder", "mock", "m1", None),
                    ],
                    auto_run: Some(false),
                    review: Some(gated),
                    qa: Some(gated),
                    ..Default::default()
                },
                Arc::new(|_| {}),
            )
            .unwrap();
        Self {
            tmp,
            state,
            job_id: job.id,
            reviewer,
            qa,
            statuses,
        }
    }

    fn job(&self) -> Job {
        self.state.get_job(&self.job_id).unwrap()
    }

    fn review_state(&self) -> ReviewState {
        self.state.get_review_state(&self.job_id).unwrap()
    }

    fn idle(&self) {
        assert!(
            self.state
                .wait_for_job_idle(&self.job_id, Duration::from_secs(30))
                .unwrap(),
            "job did not go idle"
        );
    }

    /// The writer does a task and it waits in Review.
    fn work(&self) -> String {
        let task = self
            .state
            .assign_task(
                &self.job_id,
                AssignTaskInput {
                    title: "Login form".into(),
                    description: "Build the login form".into(),
                    ..AssignTaskInput::default()
                },
            )
            .unwrap();
        let done = self
            .state
            .wait_for_task(&self.job_id, &task.id, Duration::from_secs(30))
            .unwrap();
        assert_eq!(done.status, TaskStatus::Review);
        task.id
    }

    fn review(&self) -> ReviewState {
        self.state.request_review(&self.job_id).unwrap();
        self.idle();
        self.review_state()
    }

    fn qa_run(&self) -> ReviewState {
        self.state.run_qa(&self.job_id).unwrap();
        self.idle();
        self.review_state()
    }

    fn merge(&self, task_id: &str) -> Result<crate::workspace::MergeOutcome, String> {
        self.state.merge_task(
            &self.job_id,
            MergeTaskInput {
                task_id: task_id.into(),
                commit_message: None,
            },
        )
    }

    fn finish(&self) -> Result<Job, String> {
        self.state.finish_job(
            &self.job_id,
            FinishJobInput {
                summary: "Done".into(),
                status: None,
            },
        )
    }
}

fn agent(id: &str, role: &str, provider: &str, model: &str) -> AgentState {
    AgentState {
        api_cost_usd: 0.0,
        id: id.into(),
        role: role.into(),
        provider: provider.into(),
        model: model.into(),
        status: AgentStatus::Idle,
        current_task_id: None,
        usage: Usage::default(),
    }
}

// ---- Model, roles -----------------------------------------------------------------------------

#[test]
fn an_old_job_without_review_fields_still_loads() {
    let rig = Rig::new(vec![]);
    let mut value = serde_json::to_value(rig.job()).unwrap();
    assert!(value["review"].is_object());
    value.as_object_mut().unwrap().remove("review");
    let old: Job = serde_json::from_value(value).unwrap();
    assert!(old.review.is_none());
    // A job without review state is not gated.
    assert!(review_gate(&old).is_ok());

    // Requests and workers from before T-092 load too; review and QA then default to on.
    let req: StartJobRequest = serde_json::from_str(r#"{"goal":"g","repoPath":"C:/r"}"#).unwrap();
    assert_eq!((req.review, req.qa), (None, None));
    let worker: WorkerSpec =
        serde_json::from_str(r#"{"id":"w","role":"Builder","provider":"mock","model":"m"}"#)
            .unwrap();
    assert_eq!(worker.role_kind, None);
    let state: ReviewState = serde_json::from_str("{}").unwrap();
    assert!(state.config.review && state.config.qa);
    assert_eq!(state.config.max_rounds, 3);
    let camel = serde_json::to_value(ReviewConfig::default()).unwrap();
    assert_eq!(camel["maxRounds"], 3);
}

#[test]
fn a_new_job_is_gated_by_default_and_the_review_is_saved_with_it() {
    let rig = Rig::new(vec![Ok(approved())]);
    let start = StartJobRequest::default();
    assert_eq!(start.review, None);
    let state = rig.review_state();
    assert!(state.config.review && state.config.qa);
    rig.work();
    rig.review();
    let file = rig
        .tmp
        .path()
        .join("data")
        .join("jobs")
        .join(format!("{}.json", rig.job_id));
    let text = std::fs::read_to_string(file).unwrap();
    assert!(text.contains("\"rounds\""), "{text}");
    assert!(text.contains("\"approved\""), "{text}");
}

#[test]
fn legacy_role_text_maps_to_role_kinds() {
    assert_eq!(RoleKind::resolve(None, "Code reviewer"), RoleKind::Reviewer);
    assert_eq!(RoleKind::resolve(None, "QA checker"), RoleKind::Qa);
    assert_eq!(RoleKind::resolve(None, "Builder"), RoleKind::Writer);
    assert_eq!(RoleKind::resolve(None, "Preview builder"), RoleKind::Writer);
    assert_eq!(RoleKind::resolve(None, "Aqua artist"), RoleKind::Writer);
    assert_eq!(RoleKind::resolve(None, "QA"), RoleKind::Qa);
    assert_eq!(RoleKind::resolve(None, "Reviewers"), RoleKind::Reviewer);
    // An explicit kind wins over the text.
    assert_eq!(
        RoleKind::resolve(Some(RoleKind::Writer), "Code reviewer"),
        RoleKind::Writer
    );
    assert_eq!(
        serde_json::to_string(&RoleKind::Reviewer).unwrap(),
        "\"reviewer\""
    );
}

#[test]
fn reviewer_and_qa_agents_never_take_ordinary_tasks() {
    let rig = Rig::new(vec![]);
    // The reviewer is first in the roster, yet the task goes to the writer.
    for _ in 0..2 {
        let task = rig
            .state
            .assign_task(
                &rig.job_id,
                AssignTaskInput {
                    title: "t".into(),
                    description: "d".into(),
                    ..AssignTaskInput::default()
                },
            )
            .unwrap();
        assert_eq!(task.assignee_id, "writer");
        rig.state
            .wait_for_task(&rig.job_id, &task.id, Duration::from_secs(30))
            .unwrap();
    }
    // Asking for the reviewer by role finds nobody who takes tasks.
    let err = rig
        .state
        .assign_task(
            &rig.job_id,
            AssignTaskInput {
                title: "t".into(),
                description: "d".into(),
                role: Some("Code reviewer".into()),
                ..AssignTaskInput::default()
            },
        )
        .unwrap_err();
    assert!(err.contains("no idle worker"), "{err}");
}

// ---- Choosing the reviewer --------------------------------------------------------------------

#[test]
fn the_reviewer_needs_another_provider_or_another_model() {
    let agents = vec![agent("rev", "Reviewer", "claudeCode", "opus")];
    let specs: HashMap<String, WorkerSpec> = [spec(
        "rev",
        "Reviewer",
        "claudeCode",
        "opus",
        Some(RoleKind::Reviewer),
    )]
    .into_iter()
    .map(|s| (s.id.clone(), s))
    .collect();
    let config = ReviewConfig::default();

    // Same provider and model: refused with a clear message.
    let err = pick_reviewer(&agents, &specs, &config, Some(("claude_code", "Opus"))).unwrap_err();
    assert!(err.contains("different provider"), "{err}");
    // Same provider, other model: fine.
    assert_eq!(
        pick_reviewer(&agents, &specs, &config, Some(("claudeCode", "sonnet")))
            .unwrap()
            .id,
        "rev"
    );
    // Other provider: fine.
    assert!(pick_reviewer(&agents, &specs, &config, Some(("codex", "opus"))).is_ok());
    // No writer known yet: any reviewer will do.
    assert!(pick_reviewer(&agents, &specs, &config, None).is_ok());
    // No reviewer at all.
    let none = pick_reviewer(&[], &HashMap::new(), &config, None).unwrap_err();
    assert!(none.contains("No reviewer agent"), "{none}");
    // The owner's pick narrows it; a pick that matches nobody is an error.
    let picked = ReviewConfig {
        reviewer_role: Some("nobody".into()),
        ..ReviewConfig::default()
    };
    assert!(pick_reviewer(&agents, &specs, &picked, None).is_err());
}

#[test]
fn a_review_with_no_qualifying_reviewer_is_refused_with_a_warning() {
    let rig = Rig::build(
        FakeReviewer::new(vec![Ok(approved())]),
        FakeQaRunner::new(&["Rust tests"]),
        ("mock", "m1"),
        true,
    );
    rig.work();
    let err = rig.state.request_review(&rig.job_id).unwrap_err();
    assert!(err.contains("different provider"), "{err}");
    let state = rig.review_state();
    assert_eq!(state.review_blocker.as_deref(), Some(err.as_str()));
    assert!(state.rounds.is_empty() && !state.reviewing);
    assert!(rig.reviewer.calls.lock().unwrap().is_empty());
}

#[test]
fn the_same_provider_with_another_model_is_accepted() {
    let rig = Rig::build(
        FakeReviewer::new(vec![Ok(approved())]),
        FakeQaRunner::new(&["Rust tests"]),
        ("mock", "m2"),
        true,
    );
    rig.work();
    let state = rig.review();
    assert_eq!(state.rounds.len(), 1);
    assert_eq!(state.writer_provider.as_deref(), Some("mock"));
    assert_eq!(state.writer_model.as_deref(), Some("m1"));
    assert!(state.review_blocker.is_none());
}

// ---- Rounds -----------------------------------------------------------------------------------

#[test]
fn an_approved_review_then_green_qa_opens_the_gate() {
    let rig = Rig::new(vec![Ok(approved())]);
    let task_id = rig.work();

    // Nothing has happened yet: merging is refused and says what is missing.
    let err = rig.merge(&task_id).unwrap_err();
    assert!(err.starts_with(REVIEW_PENDING), "{err}");
    // QA waits for the review.
    assert!(rig.state.run_qa(&rig.job_id).is_err());

    let state = rig.review();
    assert_eq!(state.rounds.len(), 1);
    assert_eq!(state.rounds[0].verdict, ReviewVerdict::Approved);
    assert_eq!(state.rounds[0].reviewer_id, "rev");
    assert_eq!(state.rounds[0].provider, "mock-rev");
    assert!(!state.rounds[0].base_commit.is_empty());
    let err = rig.merge(&task_id).unwrap_err();
    assert!(err.starts_with(QA_PENDING), "{err}");

    let state = rig.qa_run();
    let run = state.qa_runs.last().unwrap();
    assert!(run.passed && run.ended_at.is_some());
    assert!(run.checks.iter().all(|c| c.state == CheckState::Pass));
    assert!(review_gate(&rig.job()).is_ok());
    assert!(rig.merge(&task_id).is_ok());

    let done = rig.state.complete_after_review(&rig.job_id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
}

#[test]
fn complete_after_review_merges_the_waiting_tasks_and_finishes() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    assert!(rig.state.complete_after_review(&rig.job_id).is_err());
    rig.review();
    rig.qa_run();
    let done = rig.state.complete_after_review(&rig.job_id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert!(done.tasks.iter().all(|t| t.status == TaskStatus::Done));
}

#[test]
fn changes_requested_sends_the_must_comments_to_the_worker() {
    let rig = Rig::new(vec![Ok(changes(
        "Two problems.",
        &[("src/a.rs", 7, "handle the empty password")],
    ))]);
    rig.work();
    let state = rig.review();
    assert_eq!(state.rounds[0].verdict, ReviewVerdict::ChangesRequested);
    assert_eq!(state.comments.len(), 1);
    let comment = &state.comments[0];
    assert_eq!((comment.path.as_str(), comment.line), ("src/a.rs", 7));
    assert_eq!(comment.status, CommentStatus::Fixing);
    assert_eq!(comment.severity, Severity::Must);

    // The worker got a new task that carries the comment and the way back to its work.
    let job = rig.job();
    assert_eq!(job.tasks.len(), 2);
    let fix = &job.tasks[1];
    assert!(fix.description.contains("handle the empty password"));
    assert!(fix.description.contains("src/a.rs:7"));
    assert!(fix.description.contains("git merge"));
    assert_eq!(fix.assignee_id, "writer");
    // Not approved: the gate stays shut.
    assert!(review_gate(&job).is_err());
    assert!(is_gate_refusal(&review_gate(&job).unwrap_err()));
}

#[test]
fn round_three_still_asking_for_changes_blocks_the_live_job_and_notifies() {
    let script = (0..3)
        .map(|i| Ok(changes(&format!("still wrong {i}"), &[("a.rs", 1, "bad")])))
        .collect();
    let rig = Rig::new(script);
    rig.work();
    rig.review();
    rig.review();
    // Changed with the review prompt: the fix task is back in Review, so the owner is asked.
    assert_eq!(rig.job().status, JobStatus::Blocked);
    assert_eq!(rig.job().blocked.unwrap().kind, BlockKind::ReviewPending);
    let state = rig.review();
    assert_eq!(state.rounds.len(), 3);

    let job = rig.job();
    assert_eq!(job.status, JobStatus::Blocked);
    let blocked = job.blocked.clone().unwrap();
    assert_eq!(blocked.kind, BlockKind::ReviewCap);
    assert!(
        blocked
            .reason
            .starts_with("Review stuck after 3 rounds: still wrong 2"),
        "{}",
        blocked.reason
    );
    // Only rounds 1 and 2 sent fixes; the stuck round waits for the owner.
    assert_eq!(job.tasks.len(), 3);
    // The status hook (the toast path) saw the job turn Blocked.
    assert!(rig.statuses.lock().unwrap().contains(&JobStatus::Blocked));
    // No fourth round.
    let err = rig.state.request_review(&rig.job_id).unwrap_err();
    assert!(err.contains("3 rounds"), "{err}");

    // The owner overrides: the block lifts and the gate opens for review.
    let state = rig
        .state
        .override_verdict(&rig.job_id, "I read it, fine")
        .unwrap();
    assert_eq!(state.override_.as_ref().unwrap().by, "user");
    let job = rig.job();
    assert_eq!(rig.prompt().1, Some(BlockKind::ReadyToFinish));
    assert!(review_gate(&job).is_ok());
}

#[test]
fn a_finished_job_is_never_blocked_by_the_review_cap() {
    let rig = Rig::build(
        FakeReviewer::new(vec![]),
        FakeQaRunner::new(&[]),
        ("mock-rev", "r1"),
        false,
    );
    rig.finish().unwrap();
    rig.state
        .set_blocked(&rig.job_id, None, BlockKind::ReviewCap, "Review stuck")
        .unwrap();
    let job = rig.job();
    assert_eq!(job.status, JobStatus::Completed);
    assert!(job.blocked.is_none());
}

#[test]
fn an_owner_comment_on_an_approval_reopens_it_and_counts_as_a_round() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.review();
    let comment = rig
        .state
        .add_user_comment(
            &rig.job_id,
            NewComment {
                path: "src/a.rs".into(),
                line: 3,
                side: CommentSide::New,
                severity: Severity::Must,
                text: "rename this".into(),
                reply_to: None,
            },
        )
        .unwrap();
    assert_eq!(comment.status, CommentStatus::Fixing);
    let state = rig.review_state();
    assert_eq!(state.rounds.len(), 2);
    assert_eq!(
        state.latest_verdict(),
        Some(ReviewVerdict::ChangesRequested)
    );
    assert_eq!(state.rounds[1].reviewer_id, "user");
    // The comment went to the worker, and the work is no longer approved.
    rig.idle();
    let job = rig.job();
    assert!(job.tasks[1].description.contains("rename this"));
    assert!(review_gate(&job).is_err());

    // A reply joins the same list; an unknown parent is refused.
    let reply = rig
        .state
        .add_user_comment(
            &rig.job_id,
            NewComment {
                path: "src/a.rs".into(),
                line: 3,
                side: CommentSide::New,
                severity: Severity::Suggestion,
                text: "also this".into(),
                reply_to: Some(comment.id.clone()),
            },
        )
        .unwrap();
    assert_eq!(reply.reply_to.as_deref(), Some(comment.id.as_str()));
    assert!(
        rig.state
            .add_user_comment(
                &rig.job_id,
                NewComment {
                    path: String::new(),
                    line: 0,
                    side: CommentSide::New,
                    severity: Severity::Must,
                    text: "x".into(),
                    reply_to: Some("nope".into()),
                },
            )
            .is_err()
    );
    let state = rig.state.dismiss_comment(&rig.job_id, &reply.id).unwrap();
    assert!(
        state
            .comments
            .iter()
            .any(|c| c.id == reply.id && c.status == CommentStatus::Dismissed)
    );
}

#[test]
fn a_qa_fix_does_not_use_a_review_round() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.review();
    rig.qa.fail("Typecheck");
    let state = rig.qa_run();
    let run = state.qa_runs.last().unwrap();
    assert!(!run.passed);
    let states: Vec<CheckState> = run.checks.iter().map(|c| c.state).collect();
    assert_eq!(
        states,
        [CheckState::Pass, CheckState::Fail, CheckState::NotRun]
    );
    assert_eq!(
        *rig.qa.ran.lock().unwrap(),
        ["Frontend format", "Typecheck"]
    );
    assert!(rig.merge("task-1").unwrap_err().starts_with(QA_PENDING));

    // The failure goes to the worker; the review is not asked again.
    let sent = rig.state.send_qa_failure(&rig.job_id).unwrap();
    assert!(matches!(sent.delivery, Delivery::Assigned { .. }));
    rig.idle();
    assert_eq!(rig.review_state().rounds.len(), 1);
    let state = rig.qa_run();
    assert!(state.qa_runs.last().unwrap().passed);
    assert_eq!(state.qa_runs.len(), 2);
    assert_eq!(state.rounds.len(), 1, "QA fixes use no round");
    assert!(review_gate(&rig.job()).is_ok());
}

#[test]
fn a_new_review_makes_an_earlier_qa_run_stale() {
    let rig = Rig::new(vec![Ok(approved()), Ok(approved())]);
    rig.work();
    rig.review();
    rig.qa_run();
    assert!(review_gate(&rig.job()).is_ok());
    rig.review();
    let err = review_gate(&rig.job()).unwrap_err();
    assert!(err.starts_with(QA_PENDING), "{err}");
}

#[test]
fn the_qa_failure_message_has_the_command_exit_code_and_log() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.review();
    rig.qa.fail("Rust tests");
    rig.qa_run();
    let sent = rig.state.send_qa_failure(&rig.job_id).unwrap();
    assert!(sent.message.contains("Rust tests"), "{}", sent.message);
    assert!(sent.message.contains("run Rust tests"));
    assert!(sent.message.contains("Exit code: 1"));
    assert!(sent.message.contains("error: Rust tests broke"));
    assert!(sent.message.contains("git merge"));
    rig.idle();

    // Nothing failing, nothing to send.
    rig.qa_run();
    assert!(rig.state.send_qa_failure(&rig.job_id).is_err());

    let check = super::review::QaCheck {
        name: "Lint".into(),
        command: "npm run lint".into(),
        state: CheckState::Fail,
        exit_code: None,
        duration_ms: 1,
        log_tail: "boom".into(),
    };
    let message = qa_failure_message(None, &check);
    assert!(message.contains("npm run lint") && message.contains("did not finish"));
}

#[test]
fn overriding_needs_a_reason() {
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    assert!(rig.state.override_verdict(&rig.job_id, "   ").is_err());
    assert!(rig.review_state().override_.is_none());
    assert!(rig.merge(&task_id).is_err());
    let state = rig
        .state
        .override_verdict(&rig.job_id, "The owner read the diff")
        .unwrap();
    let over = state.override_.unwrap();
    assert_eq!(over.reason, "The owner read the diff");
    assert!(over.at > 0);
    // Review and QA are both waived.
    assert!(review_gate(&rig.job()).is_ok());
    assert!(rig.merge(&task_id).is_ok());
}

// ---- Gate, finish, config ---------------------------------------------------------------------

#[test]
fn finish_job_is_deferred_while_the_gate_is_open_and_the_job_stays_live() {
    let rig = Rig::new(vec![]);
    rig.work();
    let err = rig.finish().unwrap_err();
    assert!(err.starts_with(REVIEW_PENDING), "{err}");
    assert!(err.contains("approve + QA required"), "{err}");
    // The hub tool path says the same.
    let err = execute_hub_tool(
        &rig.state,
        &rig.job_id,
        "finish_job",
        serde_json::json!({ "summary": "Done", "status": "completed" }),
    )
    .unwrap_err();
    assert!(err.starts_with(REVIEW_PENDING), "{err}");
    let job = rig.job();
    // Changed with the review prompt: the job waits for the owner, still live.
    assert_eq!(job.status, JobStatus::Blocked);
    assert_eq!(job.blocked.unwrap().kind, BlockKind::ReviewPending);

    // It can still take the worker's fixes.
    assert!(
        rig.state
            .deliver_to_worker(&rig.job_id, "t", "fix it")
            .eq(&Delivery::Assigned {
                task_id: "task-2".into()
            })
    );
    rig.idle();

    // A failed job is not held back, and turning review and QA off opens the way.
    let state = rig
        .state
        .set_review_config(&rig.job_id, false, false)
        .unwrap();
    assert!(!state.config.review && !state.config.qa);
    assert!(state.review_blocker.is_none());
    assert_eq!(rig.finish().unwrap().status, JobStatus::Completed);
    // Once finished the setting is fixed.
    assert!(
        rig.state
            .set_review_config(&rig.job_id, true, true)
            .is_err()
    );
}

#[test]
fn the_default_auto_run_driver_leaves_a_gated_job_live() {
    let tmp = TempDir::new().unwrap();
    let repo = init_repo(&tmp);
    let home = tmp.path().join("home");
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let state =
        OrchestratorState::with_worktrees_root(Roots::new(home), data, tmp.path().join("wt"));
    let job = state
        .create_job(
            StartJobRequest {
                goal: "Build".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                workers: vec![spec("writer", "Builder", "mock", "m1", None)],
                ..Default::default()
            },
            Arc::new(|_| {}),
        )
        .unwrap();
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(30))
            .unwrap()
    );
    let after = state.get_job(&job.id).unwrap();
    // Changed with the review prompt: live and waiting for the owner, not Running.
    assert_eq!(after.status, JobStatus::Blocked, "{:?}", after.error);
    assert_eq!(
        after.blocked.as_ref().unwrap().kind,
        BlockKind::ReviewPending
    );
    assert_eq!(after.tasks[0].status, TaskStatus::Review);
    // Cleanup so no worktree lock outlives the temp dir.
    state.cancel_job(&job.id).unwrap();
}

#[test]
fn a_review_that_edits_files_is_discarded_and_undone() {
    let rig = Rig::build(
        FakeReviewer::new(vec![Ok(approved())]).touching("evil.txt"),
        FakeQaRunner::new(&["Rust tests"]),
        ("mock-rev", "r1"),
        true,
    );
    rig.work();
    rig.state.request_review(&rig.job_id).unwrap();
    rig.idle();
    let state = rig.review_state();
    assert_eq!(state.error.as_deref(), Some("reviewer modified files"));
    assert!(state.rounds.is_empty(), "the verdict is discarded");
    assert!(!state.reviewing);
    let worktree = PathBuf::from(rig.job().tasks[0].worktree_path.clone().unwrap());
    assert!(!worktree.join("evil.txt").exists(), "restored with git");
    assert!(review_gate(&rig.job()).is_err());
}

#[test]
fn qa_that_changes_the_worktree_fails_and_is_undone() {
    let rig = Rig::build(
        FakeReviewer::new(vec![Ok(approved())]),
        FakeQaRunner::new(&["Rust tests"]).touching("qa.txt"),
        ("mock-rev", "r1"),
        true,
    );
    rig.work();
    rig.review();
    let state = rig.qa_run();
    let run = state.qa_runs.last().unwrap();
    assert!(!run.passed);
    assert!(
        run.checks
            .iter()
            .any(|c| c.name == "Worktree unchanged" && c.state == CheckState::Fail)
    );
    let worktree = PathBuf::from(rig.job().tasks[0].worktree_path.clone().unwrap());
    assert!(!worktree.join("qa.txt").exists());
}

#[test]
fn a_reviewer_that_fails_leaves_the_state_open_and_the_error_visible() {
    let rig = Rig::new(vec![
        Err("The reviewer failed: timeout".into()),
        Ok(approved()),
    ]);
    rig.work();
    let state = rig.review();
    assert!(state.rounds.is_empty());
    assert!(state.error.as_deref().unwrap().contains("timeout"));
    // Errors cost no round: the retry is round one.
    let state = rig.review();
    assert_eq!(state.rounds.len(), 1);
    assert!(state.error.is_none());
}

#[test]
fn no_review_starts_before_the_worker_finished_or_with_review_off() {
    let rig = Rig::new(vec![Ok(approved())]);
    assert!(
        rig.state.request_review(&rig.job_id).is_err(),
        "no task yet"
    );
    rig.work();
    rig.state
        .set_review_config(&rig.job_id, false, true)
        .unwrap();
    let err = rig.state.request_review(&rig.job_id).unwrap_err();
    assert!(err.contains("off"), "{err}");
    // QA alone is enough for the gate once it runs.
    rig.qa_run();
    assert!(review_gate(&rig.job()).is_ok());
}

// ---- Parsing and planning ---------------------------------------------------------------------

#[test]
fn the_reviewer_answer_is_read_tolerantly_and_rejected_when_malformed() {
    let text = "I looked at it.\n```json\n{\"verdict\":\"changes_requested\",\"summary\":\"One bug\",\"comments\":[{\"path\":\"a.rs\",\"line\":\"4\",\"side\":\"old\",\"severity\":\"must\",\"text\":\"off by one\"},{\"path\":\"b.rs\",\"line\":2,\"text\":\"nit\"}]}\n```\nThanks.";
    let out = parse_review_output(text).unwrap();
    assert_eq!(out.verdict, ReviewVerdict::ChangesRequested);
    assert_eq!(out.comments.len(), 2);
    assert_eq!(out.comments[0].line, 4);
    assert_eq!(out.comments[0].side, CommentSide::Old);
    assert_eq!(out.comments[1].severity, Severity::Suggestion);
    assert_eq!(out.comments[1].side, CommentSide::New);

    assert_eq!(
        parse_review_output(
            r#"first {"verdict":"approve"} then {"verdict":"Approved","summary":"ok"}"#
        )
        .unwrap()
        .summary,
        "ok"
    );

    for bad in [
        "no json here",
        r#"{"summary":"no verdict"}"#,
        r#"{"verdict":"maybe"}"#,
        r#"{"verdict":"approved","comments":[{"path":"a","text":""}]}"#,
        r#"{"verdict":"approved","comments":[{"text":"no path"}]}"#,
        r#"{"verdict":"approved","comments":"nope"}"#,
        r#"{"verdict":"approved","comments":[{"path":"a","severity":"must","text":"x"}]}"#,
    ] {
        let err = parse_review_output(bad).unwrap_err();
        assert!(!err.is_empty(), "{bad}");
    }
}

#[test]
fn the_qa_plan_follows_the_repo() {
    let tmp = TempDir::new().unwrap();
    assert!(derive_plan(tmp.path()).is_empty());
    std::fs::write(
        tmp.path().join("package.json"),
        r#"{"scripts":{"lint":"x","typecheck":"y","build":"z"}}"#,
    )
    .unwrap();
    std::fs::create_dir_all(tmp.path().join("src-tauri")).unwrap();
    std::fs::write(
        tmp.path().join("src-tauri").join("Cargo.toml"),
        "[package]\n",
    )
    .unwrap();
    let plan = derive_plan(tmp.path());
    let commands: Vec<&str> = plan.iter().map(|p| p.command.as_str()).collect();
    assert_eq!(
        commands,
        [
            "npm run lint",
            "npm run typecheck",
            "npm run build",
            "cargo fmt --check",
            "cargo clippy --all-targets -- -D warnings",
            "cargo test"
        ]
    );
    assert!(plan[3].cwd.ends_with("src-tauri"));
}

#[test]
fn the_fix_message_lists_the_comments_and_the_way_back_to_the_work() {
    let rig = Rig::new(vec![Ok(changes("Bad.", &[("a.rs", 2, "wrong")]))]);
    rig.work();
    let state = rig.review();
    let open: Vec<&super::review::ReviewComment> = state.comments.iter().collect();
    let message = fix_message(1, "Bad.", Some("hub/job-1-task-1"), &open);
    assert!(message.contains("a.rs:2") && message.contains("wrong"));
    assert!(message.contains("git merge hub/job-1-task-1"));
}

// ---- Review timeout and stop ---------------------------------------------------------------

impl Rig {
    /// Swaps in a reviewer that never answers, with `limit` as the review time limit.
    fn hang(&self, limit: Option<Duration>) -> Arc<BlockingReviewer> {
        let blocking = Arc::new(BlockingReviewer::default());
        self.state.set_reviewer(blocking.clone());
        self.state.set_review_timeout_override(limit);
        blocking
    }

    fn wait_until(&self, what: &str, done: impl Fn(&Rig) -> bool) {
        let start = std::time::Instant::now();
        while !done(self) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "timed out: {what}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn worker_cancelled(&self) -> bool {
        self.state
            .get_handle(&self.job_id)
            .unwrap()
            .job_cancel
            .is_cancelled()
    }
}

#[test]
fn a_reviewer_that_does_not_answer_in_time_blocks_the_job() {
    let rig = Rig::new(vec![]);
    rig.work();
    rig.hang(Some(Duration::from_millis(100)));
    rig.state.request_review(&rig.job_id).unwrap();
    rig.wait_until("the review ends", |r| !r.review_state().reviewing);
    rig.idle();

    let state = rig.review_state();
    assert_eq!(state.error.as_deref(), Some("Reviewer did not answer"));
    assert!(state.rounds.is_empty());
    let job = rig.job();
    assert_eq!(job.status, JobStatus::Blocked);
    let blocked = job.blocked.unwrap();
    assert!(
        blocked.reason.contains("Reviewer did not answer"),
        "{}",
        blocked.reason
    );
    assert!(!rig.worker_cancelled());
}

#[test]
fn stopping_a_review_ends_the_round_without_a_verdict_and_it_can_be_run_again() {
    let rig = Rig::new(vec![]);
    rig.work();
    let blocking = rig.hang(None);
    rig.state.request_review(&rig.job_id).unwrap();
    rig.wait_until("the reviewer starts", |_| {
        blocking.started.load(std::sync::atomic::Ordering::SeqCst) == 1
    });
    assert!(rig.review_state().reviewing);

    rig.state.stop_review(&rig.job_id).unwrap();
    rig.wait_until("the review ends", |r| !r.review_state().reviewing);
    rig.idle();

    let state = rig.review_state();
    assert_eq!(state.error.as_deref(), Some("Review stopped."));
    assert!(state.rounds.is_empty());
    let job = rig.job();
    // Changed with the review prompt: the stopped round leaves the review waiting for the owner.
    assert_eq!(job.status, JobStatus::Blocked);
    assert_eq!(job.blocked.as_ref().unwrap().kind, BlockKind::ReviewPending);
    assert!(!rig.worker_cancelled());
    // Stop review ends only the round: no task was cancelled or failed and the job did not end.
    assert!(!job.status.is_terminal());
    assert!(
        job.tasks
            .iter()
            .all(|t| !matches!(t.status, TaskStatus::Cancelled | TaskStatus::Failed))
    );
    // No approval, no override: the merge gate stays closed.
    assert!(review_gate(&job).is_err());

    // The stopped round did not count; a normal review works and is round 1.
    rig.state
        .set_reviewer(Arc::new(FakeReviewer::new(vec![Ok(approved())])));
    let state = rig.review();
    assert_eq!(state.rounds.len(), 1);
    assert_eq!(state.rounds[0].n, 1);
    assert_eq!(state.rounds[0].verdict, ReviewVerdict::Approved);
    assert!(state.error.is_none());
}

#[test]
fn stopping_without_a_running_review_is_an_error() {
    let rig = Rig::new(vec![]);
    rig.work();
    let err = rig.state.stop_review(&rig.job_id).unwrap_err();
    assert_eq!(err, "No review is running.");
}

#[test]
fn a_timeout_of_zero_means_no_limit() {
    let rig = Rig::new(vec![]);
    rig.work();
    let blocking = rig.hang(None);
    // No override: the job's own setting decides, and 0 minutes means no limit.
    rig.state
        .get_handle(&rig.job_id)
        .unwrap()
        .job
        .lock()
        .unwrap()
        .review
        .as_mut()
        .unwrap()
        .config
        .timeout_minutes = 0;
    rig.state.request_review(&rig.job_id).unwrap();
    rig.wait_until("the reviewer starts", |_| {
        blocking.started.load(std::sync::atomic::Ordering::SeqCst) == 1
    });
    std::thread::sleep(Duration::from_millis(300));
    assert!(rig.review_state().reviewing);
    assert!(rig.review_state().error.is_none());
    assert_eq!(rig.job().status, JobStatus::Running);

    rig.state.stop_review(&rig.job_id).unwrap();
    rig.wait_until("the review ends", |r| !r.review_state().reviewing);
    rig.idle();
    assert_eq!(rig.review_state().error.as_deref(), Some("Review stopped."));
}

#[test]
fn an_old_review_config_without_a_timeout_gets_the_default() {
    let config: ReviewConfig =
        serde_json::from_str(r#"{"review":true,"qa":false,"maxRounds":2}"#).unwrap();
    assert_eq!(config.timeout_minutes, 20);
    assert_eq!(config.max_rounds, 2);
    assert!(!config.qa);
    let state: ReviewState = serde_json::from_str("{}").unwrap();
    assert_eq!(state.config.timeout_minutes, 20);
    let camel = serde_json::to_value(ReviewConfig::default()).unwrap();
    assert_eq!(camel["timeoutMinutes"], 20);
    // Jobs saved before the owner could skip a step have no skips.
    assert!(state.skips.is_empty());
}

// ---- "Waiting for you": review and QA prompts, skips -----------------------------------------

impl Rig {
    /// The job's status and the kind of its block.
    fn prompt(&self) -> (JobStatus, Option<BlockKind>) {
        let job = self.job();
        (job.status, job.blocked.map(|b| b.kind))
    }

    /// Waits until the status hook has reported `n` separate Blocked prompts. The report comes
    /// just after the change, from the thread that made it, so an owner step taken before it
    /// lands would rightly replace it (T-171).
    fn prompted(&self, n: usize) {
        self.wait_until("the prompt is reported", |r| {
            let seen = r.status_changes();
            seen.last() == Some(&JobStatus::Blocked)
                && seen.iter().filter(|s| **s == JobStatus::Blocked).count() == n
        });
    }

    /// The statuses the status hook saw, consecutive repeats dropped.
    fn status_changes(&self) -> Vec<JobStatus> {
        let mut seen = self.statuses.lock().unwrap().clone();
        seen.dedup();
        seen
    }
}

#[test]
fn block_kinds_serialize_camel_case_and_a_skip_record_carries_who_and_when() {
    assert_eq!(
        serde_json::to_string(&BlockKind::ReviewPending).unwrap(),
        "\"reviewPending\""
    );
    assert_eq!(
        serde_json::to_string(&BlockKind::QaPending).unwrap(),
        "\"qaPending\""
    );
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    rig.state.skip_review(&rig.job_id, &task_id).unwrap();
    let value = serde_json::to_value(rig.job()).unwrap();
    let skip = &value["review"]["skips"][0];
    assert_eq!(skip["step"], "review");
    assert_eq!(skip["taskId"], task_id);
    assert_eq!(skip["by"], "user");
    assert!(skip["at"].as_u64().unwrap() > 0);
}

#[test]
fn a_task_reaching_review_blocks_the_job_with_the_review_prompt() {
    let rig = Rig::new(vec![]);
    assert_eq!(rig.prompt(), (JobStatus::Running, None));
    rig.work();
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReviewPending))
    );
    let why = rig.job().blocked.unwrap();
    assert!(why.since > 0 && !why.reason.is_empty() && !why.reason.contains('\n'));
    rig.prompted(1);
    // Nothing started by itself.
    assert!(rig.review_state().rounds.is_empty());
    assert!(rig.reviewer.calls.lock().unwrap().is_empty());
}

#[test]
fn running_the_review_clears_the_prompt_and_an_approval_asks_for_qa_without_starting_it() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.prompted(1);
    let blocking = rig.hang(None);
    rig.state.request_review(&rig.job_id).unwrap();
    // While the reviewer runs nothing waits for the owner.
    assert_eq!(rig.prompt(), (JobStatus::Running, None));
    rig.state.stop_review(&rig.job_id).unwrap();
    rig.wait_until("the review ends", |r| !r.review_state().reviewing);
    rig.idle();
    assert_eq!(
        blocking.started.load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    // A stopped round leaves the review open: the prompt is back.
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReviewPending))
    );
    rig.prompted(2);

    rig.state
        .set_reviewer(Arc::new(FakeReviewer::new(vec![Ok(approved())])));
    rig.review();
    // Approved: QA is the next prompt. It does not start by itself.
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::QaPending))
    );
    assert!(rig.review_state().qa_runs.is_empty());
    assert!(rig.qa.ran.lock().unwrap().is_empty());
    let reason = rig.job().blocked.unwrap().reason;
    assert!(reason.contains("QA"), "{reason}");
    rig.prompted(3);

    rig.qa_run();
    // Only the owner's Finish is left (T-162).
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReadyToFinish))
    );
    assert!(review_gate(&rig.job()).is_ok());
    rig.prompted(4);
    // Each step is a prompt of its own, with a run between them.
    rig.wait_until("the last change is reported", |r| {
        r.status_changes().last() == Some(&JobStatus::Blocked)
    });
    let changes = rig.status_changes();
    let blocked = changes.iter().filter(|s| **s == JobStatus::Blocked).count();
    assert_eq!(blocked, 4, "{changes:?}");
}

#[test]
fn a_late_job_event_never_reports_an_older_state() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.prompted(1);
    // One thread changed the job to Blocked and is slow to send its event ...
    let late = super::engine::job_updated(&rig.job());
    let _blocking = rig.hang(None);
    // ... and the owner starts the review before it is sent.
    rig.state.request_review(&rig.job_id).unwrap();
    assert_eq!(rig.prompt(), (JobStatus::Running, None));
    rig.state.get_handle(&rig.job_id).unwrap().emit(late);
    assert_eq!(
        rig.statuses.lock().unwrap().last(),
        Some(&JobStatus::Running)
    );
    rig.state.stop_review(&rig.job_id).unwrap();
    rig.idle();
}

#[test]
fn skipping_the_review_is_recorded_satisfies_the_step_and_asks_for_qa() {
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    // QA cannot be skipped before the review step is done.
    let err = rig.state.skip_qa(&rig.job_id, &task_id).unwrap_err();
    assert!(err.starts_with(REVIEW_PENDING), "{err}");
    assert!(rig.review_state().skips.is_empty());

    let before = rig.job().blocked.unwrap().since;
    let state = rig.state.skip_review(&rig.job_id, &task_id).unwrap();
    let skip = &state.skips[0];
    assert_eq!(
        (skip.step, skip.task_id.as_str(), skip.by.as_str()),
        (GateStep::Review, task_id.as_str(), "user")
    );
    assert!(skip.at >= before);
    // The review no longer holds the gate; QA is next, as its own prompt.
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::QaPending))
    );
    let err = review_gate(&rig.job()).unwrap_err();
    assert!(err.starts_with(QA_PENDING), "{err}");
    // Skipping again changes nothing.
    rig.state.skip_review(&rig.job_id, &task_id).unwrap();
    assert_eq!(rig.review_state().skips.len(), 1);

    let state = rig.state.skip_qa(&rig.job_id, &task_id).unwrap();
    assert_eq!(state.skips.len(), 2);
    assert_eq!(state.skips[1].step, GateStep::Qa);
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReadyToFinish))
    );
    assert!(review_gate(&rig.job()).is_ok());
    // The skipped task can be merged and the job finished.
    assert!(rig.merge(&task_id).is_ok());
    assert_eq!(
        rig.state.complete_after_review(&rig.job_id).unwrap().status,
        JobStatus::Completed
    );
}

#[test]
fn a_skip_belongs_to_its_task_and_a_later_task_is_gated_again() {
    let rig = Rig::new(vec![]);
    let first = rig.work();
    rig.state.skip_review(&rig.job_id, &first).unwrap();
    rig.state.skip_qa(&rig.job_id, &first).unwrap();
    assert!(review_gate(&rig.job()).is_ok());
    let second = rig.work();
    assert_ne!(first, second);
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReviewPending))
    );
    assert!(review_gate(&rig.job()).is_err());
    // The old task is not the one waiting.
    assert!(rig.state.skip_review(&rig.job_id, &first).is_err());
}

#[test]
fn review_off_asks_nothing_and_qa_off_ends_the_gate_after_the_approval() {
    // Both off: unchanged, no prompt.
    let rig = Rig::build(
        FakeReviewer::new(vec![]),
        FakeQaRunner::new(&["Rust tests"]),
        ("mock-rev", "r1"),
        false,
    );
    rig.work();
    assert_eq!(rig.prompt(), (JobStatus::Running, None));
    assert!(review_gate(&rig.job()).is_ok());
    assert!(rig.finish().is_ok());

    // QA off: the approval opens the gate straight away.
    let rig = Rig::new(vec![Ok(approved())]);
    rig.state
        .set_review_config(&rig.job_id, true, false)
        .unwrap();
    rig.work();
    assert_eq!(rig.prompt().1, Some(BlockKind::ReviewPending));
    rig.review();
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReadyToFinish))
    );
    assert!(review_gate(&rig.job()).is_ok());
    // Turning review off for a pending prompt lifts it; QA on then asks for QA.
    let rig = Rig::new(vec![]);
    rig.work();
    assert_eq!(rig.prompt().1, Some(BlockKind::ReviewPending));
    rig.state
        .set_review_config(&rig.job_id, false, true)
        .unwrap();
    assert_eq!(rig.prompt().1, Some(BlockKind::QaPending));
    rig.state
        .set_review_config(&rig.job_id, false, false)
        .unwrap();
    assert_eq!(rig.prompt(), (JobStatus::Running, None));
}

#[test]
fn a_failed_qa_run_asks_the_owner_with_a_qa_failed_prompt() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.review();
    rig.qa.fail("Typecheck");
    rig.qa_run();
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::QaPending))
    );
    let reason = rig.job().blocked.unwrap().reason;
    assert!(reason.starts_with("QA failed"), "{reason}");
}

#[test]
fn a_fix_task_that_ends_in_review_asks_again_and_the_fix_loop_shows_no_prompt_meanwhile() {
    let rig = Rig::new(vec![Ok(changes("Fix it.", &[("a.rs", 1, "bad")]))]);
    rig.work();
    rig.prompted(1);
    rig.review();
    // The fix task ran and is back in Review: the owner decides on the next review.
    let job = rig.job();
    assert_eq!(job.tasks.len(), 2);
    assert_eq!(job.tasks[1].status, TaskStatus::Review);
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReviewPending))
    );
    assert!(
        rig.job()
            .blocked
            .unwrap()
            .reason
            .contains("Run the review again")
    );
    rig.prompted(2);
    // Create, first prompt, review running (fixes follow), second prompt: nothing in between.
    assert_eq!(
        rig.status_changes(),
        [
            JobStatus::Running,
            JobStatus::Blocked,
            JobStatus::Running,
            JobStatus::Blocked
        ]
    );
}

#[test]
fn a_blocked_task_that_is_resumed_into_review_gets_the_prompt_back() {
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    rig.state
        .set_blocked(
            &rig.job_id,
            Some(&task_id),
            BlockKind::Permission,
            "2 steps refused",
        )
        .unwrap();
    // The task's own block comes first; no prompt on top of it.
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::Permission))
    );
    rig.state
        .dismiss_blocked_task(&rig.job_id, &task_id)
        .unwrap();
    assert_eq!(rig.job().tasks[0].status, TaskStatus::Review);
    assert_eq!(
        rig.prompt(),
        (JobStatus::Blocked, Some(BlockKind::ReviewPending))
    );
}

/// The lead can't turn "waits for the owner's review" into a stuck task (T-138), and its own report
/// doesn't take Allow and retry away (T-163).
#[test]
fn a_lead_report_never_replaces_what_the_owner_is_asked() {
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    let err = rig.merge(&task_id).unwrap_err();
    assert!(
        err.starts_with(REVIEW_PENDING) && err.contains("not stuck"),
        "{err}"
    );
    let err = rig
        .state
        .report_blocked(&rig.job_id, &task_id, "the diff is empty")
        .unwrap_err();
    assert!(err.starts_with(REVIEW_PENDING), "{err}");
    assert_eq!(rig.job().tasks[0].status, TaskStatus::Review);
    assert_eq!(rig.prompt().1, Some(BlockKind::ReviewPending));

    let why = "2 steps refused. Allow full access for this task only.";
    rig.state
        .set_blocked(&rig.job_id, Some(&task_id), BlockKind::Permission, why)
        .unwrap();
    let out = rig
        .state
        .report_blocked(&rig.job_id, &task_id, "git commit was refused")
        .unwrap();
    assert_eq!(out["blocked"], true);
    let block = rig.job().tasks[0].blocked.clone().unwrap();
    assert_eq!(
        (block.kind, block.reason.as_str()),
        (BlockKind::Permission, why)
    );
}

#[test]
fn finish_and_cancel_while_a_prompt_waits() {
    let rig = Rig::new(vec![]);
    rig.work();
    assert_eq!(rig.prompt().1, Some(BlockKind::ReviewPending));
    // The orchestrator cannot finish over it, as a job or through the tool.
    let err = rig.finish().unwrap_err();
    assert!(err.starts_with(REVIEW_PENDING), "{err}");
    assert_eq!(rig.job().status, JobStatus::Blocked);
    // The owner's Cancel job still works.
    let cancelled = rig.state.cancel_job(&rig.job_id).unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(cancelled.blocked.is_none());
}

#[test]
fn send_back_is_refused_for_a_task_whose_review_was_skipped() {
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    let comment = || NewComment {
        path: "a.rs".into(),
        line: 1,
        side: CommentSide::New,
        severity: Severity::Must,
        text: "fix this".into(),
        reply_to: None,
    };
    rig.state.skip_review(&rig.job_id, &task_id).unwrap();
    let err = rig
        .state
        .add_user_comment(&rig.job_id, comment())
        .unwrap_err();
    assert_eq!(err, SKIPPED_SEND_BACK);
    // The orchestrator's reject goes the same way.
    let err = execute_hub_tool(
        &rig.state,
        &rig.job_id,
        "review_result",
        serde_json::json!({ "taskId": task_id, "approve": false }),
    )
    .unwrap_err();
    assert_eq!(err, SKIPPED_SEND_BACK);
    assert_eq!(rig.job().tasks[0].status, TaskStatus::Review);
    // The review itself cannot be started on a skipped task either.
    assert!(rig.state.request_review(&rig.job_id).is_err());
}

#[test]
fn skipping_is_refused_when_the_step_is_off_the_job_is_over_or_a_run_is_going() {
    // Review off.
    let rig = Rig::new(vec![]);
    let task_id = rig.work();
    rig.state
        .set_review_config(&rig.job_id, false, true)
        .unwrap();
    let err = rig.state.skip_review(&rig.job_id, &task_id).unwrap_err();
    assert!(err.contains("off"), "{err}");
    // QA off.
    rig.state
        .set_review_config(&rig.job_id, true, false)
        .unwrap();
    let err = rig.state.skip_qa(&rig.job_id, &task_id).unwrap_err();
    assert!(err.contains("off"), "{err}");
    assert!(rig.review_state().skips.is_empty());

    // A review is running.
    rig.state
        .set_review_config(&rig.job_id, true, true)
        .unwrap();
    let blocking = rig.hang(None);
    rig.state.request_review(&rig.job_id).unwrap();
    rig.wait_until("the reviewer starts", |_| {
        blocking.started.load(std::sync::atomic::Ordering::SeqCst) == 1
    });
    let err = rig.state.skip_review(&rig.job_id, &task_id).unwrap_err();
    assert!(err.contains("going"), "{err}");
    rig.state.stop_review(&rig.job_id).unwrap();
    rig.wait_until("the review ends", |r| !r.review_state().reviewing);
    rig.idle();

    // A task that is not the one waiting.
    assert!(rig.state.skip_review(&rig.job_id, "task-99").is_err());

    // The job is over.
    rig.state.cancel_job(&rig.job_id).unwrap();
    let err = rig.state.skip_review(&rig.job_id, &task_id).unwrap_err();
    assert!(err.contains("finished"), "{err}");
    assert!(rig.review_state().skips.is_empty());
}

// ---- The gate prompt as a pure function, and saved jobs from before it ----------------------

/// A saved job as an older version wrote it: running, `task-1` in review, a review state with
/// no rounds, no block and none of the newer fields. Invented data.
fn legacy_job_json(extra_state: &str) -> String {
    format!(
        r#"{{"id":"1700000000-1","title":"Fixture job","goal":"Fixture goal","repoPath":"C:/fixture","jobBranch":"hub/job-1700000000-1","status":"running","rosterName":null,"orchestratorModel":"m","tasks":[{{"id":"task-1","title":"Fixture task","description":"d","assigneeId":"w1","assigneeRole":"Builder","status":"review","branch":null,"worktreePath":null,"summary":null,"reviewNote":null,"mergedCommit":null,"usage":{{}},"createdAt":1,"updatedAt":1}}],"agents":[],"totalUsage":{{}},"summary":null,"error":null,"chatId":null,"blocked":null,"pr":null,"ci":null,"review":{{"config":{{"review":true,"qa":true,"maxRounds":3,"reviewerRole":null,"timeoutMinutes":20}},"rounds":[{extra_state}],"comments":[],"qaRuns":[],"override":null,"writerProvider":null,"writerModel":null,"reviewBlocker":null,"reviewing":false,"qaRunning":false,"error":null}},"createdAt":1,"updatedAt":1}}"#
    )
}

const APPROVED_ROUND: &str = r#"{"n":1,"reviewerId":"rev","provider":"p","model":"m","verdict":"approved","summary":"ok","startedAt":1,"endedAt":2,"baseCommit":"abc"}"#;

/// Loads `json` the way the hub does at startup, from a history folder.
fn load_saved(json: &str) -> Job {
    let tmp = TempDir::new().unwrap();
    std::fs::write(tmp.path().join("1700000000-1.json"), json).unwrap();
    let loaded = super::history::JobHistory::new(tmp.path().to_path_buf()).load();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    loaded.jobs.into_iter().next().unwrap()
}

#[test]
fn a_job_saved_before_the_prompts_loads_blocked_on_the_review() {
    let job: Job = serde_json::from_str(&legacy_job_json("")).unwrap();
    assert_eq!(job.status, JobStatus::Running);
    assert!(job.review.as_ref().unwrap().skips.is_empty());
    let (kind, _) = gate_block(&job).unwrap();
    assert_eq!(kind, BlockKind::ReviewPending);

    let loaded = load_saved(&legacy_job_json(""));
    assert_eq!(loaded.status, JobStatus::Blocked);
    let why = loaded.blocked.unwrap();
    assert_eq!(why.kind, BlockKind::ReviewPending);
    assert!(why.since > 1);
    // The agent that would have run it is gone, and the reason says so (once).
    assert!(why.reason.contains("The hub closed"), "{}", why.reason);
    assert_eq!(loaded.tasks[0].status, TaskStatus::Review);
}

#[test]
fn a_saved_approved_review_with_qa_on_and_no_qa_run_loads_blocked_on_qa() {
    let loaded = load_saved(&legacy_job_json(APPROVED_ROUND));
    assert_eq!(loaded.status, JobStatus::Blocked);
    assert_eq!(loaded.blocked.unwrap().kind, BlockKind::QaPending);
}

#[test]
fn a_saved_job_without_review_state_or_with_a_running_task_loads_failed_as_before() {
    let mut value: serde_json::Value = serde_json::from_str(&legacy_job_json("")).unwrap();
    value.as_object_mut().unwrap().remove("review");
    let ungated = load_saved(&value.to_string());
    assert_eq!(ungated.status, JobStatus::Failed);
    assert!(ungated.blocked.is_none());

    let mut value: serde_json::Value = serde_json::from_str(&legacy_job_json("")).unwrap();
    value["tasks"][0]["status"] = "running".into();
    let running = load_saved(&value.to_string());
    assert_eq!(running.status, JobStatus::Failed);
    assert_eq!(running.tasks[0].status, TaskStatus::Failed);
}

#[test]
fn gate_block_is_the_one_rule_for_every_state() {
    let base: Job = serde_json::from_str(&legacy_job_json("")).unwrap();
    // Review open.
    assert_eq!(gate_block(&base).unwrap().0, BlockKind::ReviewPending);
    // Review off, QA on: QA is asked.
    let mut job = base.clone();
    job.review.as_mut().unwrap().config.review = false;
    assert_eq!(gate_block(&job).unwrap().0, BlockKind::QaPending);
    // Both off, or no review state: nothing.
    job.review.as_mut().unwrap().config.qa = false;
    assert!(gate_block(&job).is_none());
    let mut job = base.clone();
    job.review = None;
    assert!(gate_block(&job).is_none());
    // A running reviewer, a running worker, a finished job or no waiting task: nothing.
    let mut job = base.clone();
    job.review.as_mut().unwrap().reviewing = true;
    assert!(gate_block(&job).is_none());
    let mut job = base.clone();
    job.tasks[0].status = TaskStatus::Running;
    assert!(gate_block(&job).is_none());
    let mut job = base.clone();
    job.tasks[0].status = TaskStatus::Done;
    assert!(gate_block(&job).is_none());
    let mut job = base.clone();
    job.status = JobStatus::Completed;
    assert!(gate_block(&job).is_none());
    // The owner's override satisfies both steps.
    let mut job = base;
    job.review.as_mut().unwrap().override_ = Some(super::review::Override {
        by: "user".into(),
        reason: "read it".into(),
        at: 1,
    });
    assert!(gate_block(&job).is_none());
}

// ---- Unmerged work survives the end of a job (T-176) --------------------------------------------

impl Rig {
    /// `work`, with a real file committed in the task's worktree.
    fn real_work(&self) -> String {
        let id = self.work();
        let folder = PathBuf::from(self.task(&id).worktree_path.unwrap());
        std::fs::write(folder.join("feature.txt"), "real work\n").unwrap();
        run_git_ok(&folder, ["add", "-A"]).unwrap();
        run_git_ok(&folder, ["commit", "-m", "work"]).unwrap();
        id
    }

    fn task(&self, id: &str) -> super::model::Task {
        self.job().tasks.into_iter().find(|t| t.id == id).unwrap()
    }

    fn has_file(&self, branch: &str) -> bool {
        let repo = PathBuf::from(self.job().repo_path);
        run_git_ok(&repo, ["cat-file", "-e", &format!("{branch}:feature.txt")]).is_ok()
    }
}

fn ungated() -> Rig {
    let (reviewer, qa) = (FakeReviewer::new(vec![]), FakeQaRunner::new(&[]));
    Rig::build(reviewer, qa, ("mock-rev", "r1"), false)
}

#[test]
fn a_job_is_not_completed_while_finished_work_is_unmerged() {
    for gated in [false, true] {
        let rig = if gated {
            Rig::new(vec![Ok(approved())])
        } else {
            ungated()
        };
        let id = rig.real_work();
        if gated {
            rig.review();
            rig.qa_run();
        }
        let why = rig.finish().unwrap_err();
        assert!(why.contains("unmerged work") && why.contains(&id), "{why}");
        assert!(!rig.job().status.is_terminal());

        rig.merge(&id).unwrap();
        let done = rig.finish().unwrap();
        assert_eq!(done.status, JobStatus::Completed);
        assert!(rig.has_file(&done.job_branch));
    }
}

#[test]
fn ending_a_job_keeps_unmerged_work_and_says_where_it_is() {
    for how in ["cancel", "limit", "failed"] {
        let rig = ungated();
        let id = rig.real_work();
        let ended = match how {
            "cancel" => rig.state.cancel_job(&rig.job_id),
            "limit" => rig.state.stop_job(&rig.job_id, "Stopped: cost limit"),
            _ => rig.state.finish_job(
                &rig.job_id,
                FinishJobInput {
                    summary: "Gave up".into(),
                    status: Some(JobStatus::Failed),
                },
            ),
        }
        .unwrap();
        let task = rig.task(&id);
        let branch = task.branch.unwrap();
        assert!(rig.has_file(&branch), "{how}: the work is gone");
        let summary = task.summary.unwrap();
        assert!(summary.contains(&branch), "{how}: {summary}");
        assert_eq!(ended.tasks[0].summary.as_deref(), Some(summary.as_str()));
    }
}

#[test]
fn an_orchestrator_that_ends_without_merging_does_not_complete_the_job() {
    // Nobody will merge it: the job fails, naming the task, and the work stays.
    let rig = ungated();
    let id = rig.real_work();
    super::driver::finalize_if_open(&rig.state, &rig.job_id, None, Some("All done"));
    let job = rig.job();
    assert_eq!(job.status, JobStatus::Failed);
    assert!(job.error.unwrap().contains(&id));
    assert!(rig.has_file(&rig.task(&id).branch.unwrap()));

    // With review on, the owner's Finish still merges it, so the job stays live.
    let rig = Rig::new(vec![Ok(approved())]);
    rig.real_work();
    rig.review();
    rig.qa_run();
    super::driver::finalize_if_open(&rig.state, &rig.job_id, None, None);
    assert!(!rig.job().status.is_terminal());
    let done = rig.state.complete_after_review(&rig.job_id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert!(rig.has_file(&done.job_branch));
}

// ---- A crash in a job's thread leaves nothing waiting for it (T-183) -----------------------------

struct CrashingReviewer;

impl super::review::Reviewer for CrashingReviewer {
    fn review(
        &self,
        _: &super::review::ReviewRequest,
    ) -> Result<super::review::ReviewOutput, String> {
        panic!("test: the review crashes");
    }
}

struct CrashingQa;

impl super::review::QaRunner for CrashingQa {
    fn plan(&self, dir: &std::path::Path) -> Vec<super::review::QaPlanItem> {
        vec![super::review::QaPlanItem {
            name: "Check".into(),
            command: "check".into(),
            cwd: dir.to_path_buf(),
        }]
    }

    fn run(&self, _: &super::review::QaPlanItem) -> super::review::QaOutcome {
        panic!("test: QA crashes");
    }
}

#[test]
fn a_crashed_review_or_qa_run_ends_and_can_be_run_again() {
    let rig = Rig::new(vec![Ok(approved())]);
    rig.work();
    rig.state.set_reviewer(Arc::new(CrashingReviewer));
    let state = rig.review();
    assert!(!state.reviewing && state.rounds.is_empty());
    assert!(state.error.unwrap().contains("problem"));

    rig.state.set_reviewer(rig.reviewer.clone());
    assert_eq!(rig.review().latest_verdict(), Some(ReviewVerdict::Approved));
    rig.state.set_qa_runner(Arc::new(CrashingQa));
    let state = rig.qa_run();
    let run = state.qa_runs.last().unwrap();
    assert!(run.ended_at.is_some() && !run.passed);

    rig.state.set_qa_runner(rig.qa.clone());
    assert!(rig.qa_run().qa_runs.last().unwrap().passed);
}

/// A job whose UI events crash the thread that sends them when `crash` says so, with one task run.
fn crashing_job(
    crash: fn(&super::model::JobEvent) -> bool,
) -> (TempDir, OrchestratorState, Job, AssignTaskInput) {
    let tmp = TempDir::new().unwrap();
    let repo = init_repo(&tmp);
    let home = tmp.path().join("home");
    let state = OrchestratorState::with_worktrees_root(
        Roots::new(home),
        tmp.path().join("data"),
        tmp.path().join("wt"),
    );
    let request = StartJobRequest {
        goal: "Build".into(),
        repo_path: repo.to_string_lossy().into_owned(),
        workers: vec![spec("writer", "Builder", "mock", "m1", None)],
        auto_run: Some(false),
        review: Some(false),
        qa: Some(false),
        ..Default::default()
    };
    let sink = Arc::new(move |event| {
        if crash(&event) {
            panic!("test: the worker's thread crashes");
        }
    });
    let job = state.create_job(request, sink).unwrap();
    let input = AssignTaskInput {
        title: "Form".into(),
        description: "Build it".into(),
        agent_id: Some("writer".into()),
        ..AssignTaskInput::default()
    };
    state.assign_task(&job.id, input.clone()).unwrap();
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(10))
            .unwrap()
    );
    let job = state.get_job(&job.id).unwrap();
    (tmp, state, job, input)
}

#[test]
fn a_crashed_worker_thread_fails_its_task_and_frees_the_job() {
    use super::model::JobEvent;
    let (_tmp, state, job, input) = crashing_job(|e| matches!(e, JobEvent::AgentLog { .. }));
    assert_eq!(job.tasks[0].status, TaskStatus::Failed);
    assert!(job.tasks[0].summary.as_deref().unwrap().contains("problem"));
    // The worker is free again, and the job can still end.
    state.assign_task(&job.id, input).unwrap();
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(10))
            .unwrap()
    );
    let ended = state.cancel_job(&job.id).unwrap();
    assert_eq!(ended.status, JobStatus::Cancelled);
}

#[test]
fn a_crash_after_the_work_is_done_keeps_the_result() {
    use super::model::JobEvent;
    let (_tmp, _state, job, _) = crashing_job(
        |e| matches!(e, JobEvent::TaskUpdated { task, .. } if task.status == TaskStatus::Review),
    );
    assert_eq!(job.tasks[0].status, TaskStatus::Review);
}
