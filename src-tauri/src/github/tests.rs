use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tempfile::TempDir;

use super::*;
use crate::extensions::roots::Roots;
use crate::notify::needs_you_items;
use crate::orchestrator::{FinishJobInput, StartJobRequest, Task, hub_tool_definitions};
use crate::providers::Usage;
use crate::workspace::git::run_git_ok;

fn check(name: &str, state: CheckState) -> CiCheck {
    CiCheck {
        name: name.into(),
        state,
        duration_secs: Some(3),
    }
}

fn green() -> Vec<CiCheck> {
    vec![
        check("Frontend lint", CheckState::Pass),
        check("Rust tests", CheckState::Pass),
    ]
}

struct Rig {
    _tmp: TempDir,
    repo: PathBuf,
    state: OrchestratorState,
    fake: Arc<FakeGitHub>,
    github: GitHub,
    notices: Arc<Mutex<Vec<PrNotice>>>,
    events: Arc<Mutex<Vec<JobEvent>>>,
    accounts: Arc<Mutex<BTreeMap<String, String>>>,
    job_id: String,
}

impl Rig {
    /// A repository with one job that has finished (so its branch is ready to review).
    fn new() -> Self {
        Self::with_status(true)
    }

    fn with_status(finished: bool) -> Self {
        Self::build(finished, false)
    }

    /// A finished job whose review and QA are on and have not happened (T-092).
    fn gated() -> Self {
        Self::build(true, true)
    }

    fn build(finished: bool, gated: bool) -> Self {
        let tmp = TempDir::new().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git_ok(&repo, ["init", "-b", "main"]).unwrap();
        run_git_ok(&repo, ["config", "user.name", "Test Owner"]).unwrap();
        run_git_ok(&repo, ["config", "user.email", "owner@example.com"]).unwrap();
        std::fs::write(repo.join("README.md"), "# Sample\n").unwrap();
        run_git_ok(&repo, ["add", "README.md"]).unwrap();
        run_git_ok(&repo, ["commit", "-m", "initial commit"]).unwrap();

        let home = tmp.path().join("home");
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let state = OrchestratorState::with_worktrees_root(
            Roots::new(home),
            data,
            tmp.path().join("worktrees"),
        );
        let job = state
            .create_job(
                StartJobRequest {
                    title: Some("Add login page".into()),
                    goal: "Build a login page".into(),
                    repo_path: repo.to_string_lossy().into_owned(),
                    auto_run: Some(false),
                    review: Some(gated),
                    qa: Some(gated),
                    ..Default::default()
                },
                Arc::new(|_| {}),
            )
            .unwrap();
        if finished {
            state
                .finish_job(
                    &job.id,
                    FinishJobInput {
                        summary: "Login page with tests.".into(),
                        status: None,
                    },
                )
                .unwrap();
        }

        let fake = FakeGitHub::new();
        let notices = Arc::new(Mutex::new(Vec::new()));
        let events = Arc::new(Mutex::new(Vec::new()));
        let accounts = Arc::new(Mutex::new(BTreeMap::new()));
        let github = GitHub::new(
            fake.clone(),
            state.clone(),
            {
                let accounts = Arc::clone(&accounts);
                Arc::new(move |repo: &str| accounts.lock().unwrap().get(&repo_key(repo)).cloned())
            },
            {
                let events = Arc::clone(&events);
                Arc::new(move |e| events.lock().unwrap().push(e))
            },
            {
                let notices = Arc::clone(&notices);
                Arc::new(move |_job, n| notices.lock().unwrap().push(n.clone()))
            },
        );
        // Unit tests drive `refresh` synchronously; keep the background poller thread off so
        // it cannot race with `rig.events` and `rig.fake.calls` on slow CI runners (T-166).
        github.polling.store(true, Ordering::SeqCst);
        Self {
            _tmp: tmp,
            repo,
            state,
            fake,
            github,
            notices,
            events,
            accounts,
            job_id: job.id,
        }
    }

    fn set_account(&self, account: &str) {
        let job = self.state.get_job(&self.job_id).unwrap();
        self.accounts
            .lock()
            .unwrap()
            .insert(repo_key(&job.repo_path), account.into());
    }

    fn job(&self) -> Job {
        self.state.get_job(&self.job_id).unwrap()
    }

    /// Opens the PR as the owner would.
    fn open_pr(&self) {
        self.set_account("octo");
        self.github
            .create_pr(&self.job_id, "Add login page", "Body")
            .unwrap();
    }

    fn notices(&self) -> Vec<PrNotice> {
        self.notices.lock().unwrap().clone()
    }
}

#[test]
fn create_pr_and_merge_refuse_until_review_and_qa_are_done() {
    let rig = Rig::gated();
    rig.set_account("octo");
    let err = rig
        .github
        .create_pr(&rig.job_id, "Add login page", "Body")
        .unwrap_err();
    assert!(err.starts_with("review pending"), "{err}");
    let err = rig.github.merge(&rig.job_id).unwrap_err();
    assert!(err.starts_with("review pending"), "{err}");
    assert!(rig.fake.calls().is_empty(), "nothing was pushed or merged");

    // An owner override opens the gate, and only then is the PR made.
    rig.state
        .override_verdict(&rig.job_id, "Checked by hand")
        .unwrap();
    rig.github
        .create_pr(&rig.job_id, "Add login page", "Body")
        .unwrap();
    assert!(!rig.fake.calls().is_empty());
}

#[test]
fn the_draft_comes_from_the_job_and_its_task_summaries() {
    let rig = Rig::new();
    rig.set_account("octo");
    let draft = rig.github.draft(&rig.job_id).unwrap();
    assert_eq!(draft.title, "Add login page");
    assert!(draft.body.contains("Login page with tests."));
    assert_eq!(draft.head, rig.job().job_branch);
    assert_eq!(draft.base, "main");
    assert_eq!(draft.account.as_deref(), Some("octo"));

    let mut job = rig.job();
    let task = |id: &str, title: &str, status, summary: Option<&str>| Task {
        api_cost_usd: 0.0,
        id: id.into(),
        title: title.into(),
        description: String::new(),
        assignee_id: "w1".into(),
        assignee_role: "Builder".into(),
        status,
        branch: None,
        worktree_path: None,
        summary: summary.map(str::to_string),
        review_note: None,
        merged_commit: None,
        usage: Usage::default(),
        blocked: None,
        routed_by: None,
        held: false,
        takeoverable: false,
        ended_at: None,
        created_at: 1,
        updated_at: 1,
    };
    job.tasks = vec![
        task(
            "t1",
            "Login form",
            TaskStatus::Done,
            Some("Added the form.\nMore."),
        ),
        task("t2", "Dropped idea", TaskStatus::Failed, Some("Gave up")),
        task("t3", "Styles", TaskStatus::Done, None),
    ];
    let body = build_body(&job);
    assert!(body.contains("- **Login form**: Added the form."), "{body}");
    assert!(
        body.contains("- **Styles**\n") || body.ends_with("- **Styles**"),
        "{body}"
    );
    assert!(
        !body.contains("Dropped idea"),
        "failed tasks stay out: {body}"
    );

    // Without a summary the goal stands in.
    job.summary = None;
    assert!(build_body(&job).contains("Build a login page"));
}

#[test]
fn create_pr_pushes_once_opens_the_pr_and_records_it() {
    let rig = Rig::new();
    rig.open_pr();
    let branch = rig.job().job_branch;
    assert_eq!(
        rig.fake.calls(),
        vec![
            format!("push {branch} as octo"),
            format!("create_pr {branch} -> main 'Add login page' as octo"),
        ]
    );
    let job = rig.job();
    let pr = job.pr.expect("pr recorded");
    assert_eq!(pr.number, 7);
    assert_eq!(pr.state, PrStatus::Open);
    assert_eq!(pr.title, "Add login page");
    assert_eq!(pr.body, "Body");
    assert_eq!(pr.base, "main");
    assert_eq!(pr.head_sha, "sha-1");
    assert!(job.ci.is_none());
    assert!(matches!(
        rig.events.lock().unwrap().last(),
        Some(JobEvent::PrUpdated { pr: Some(_), .. })
    ));

    // A second PR for the same job is refused and pushes nothing more.
    let err = rig.github.create_pr(&rig.job_id, "Again", "").unwrap_err();
    assert!(err.contains("already has an open pull request"), "{err}");
    assert_eq!(rig.fake.calls().len(), 2);
}

#[test]
fn create_pr_is_saved_with_the_job_and_old_snapshots_still_load() {
    let rig = Rig::new();
    rig.open_pr();
    let saved: Job = serde_json::from_slice(
        &std::fs::read(
            rig._tmp
                .path()
                .join("data")
                .join("jobs")
                .join(format!("{}.json", rig.job_id)),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(saved.pr.as_ref().map(|p| p.number), Some(7));

    // A snapshot from before T-091 has neither field.
    let mut value = serde_json::to_value(&saved).unwrap();
    value.as_object_mut().unwrap().remove("pr");
    value.as_object_mut().unwrap().remove("ci");
    let old: Job = serde_json::from_value(value).unwrap();
    assert!(old.pr.is_none() && old.ci.is_none());
}

#[test]
fn create_pr_refuses_without_an_account_a_finished_job_or_a_title() {
    let rig = Rig::new();
    let err = rig.github.create_pr(&rig.job_id, "T", "B").unwrap_err();
    assert!(err.contains("GitHub account"), "{err}");

    rig.set_account("octo");
    let err = rig.github.create_pr(&rig.job_id, "   ", "B").unwrap_err();
    assert!(err.contains("title"), "{err}");

    // A name that could pass for an option is not an account.
    rig.accounts
        .lock()
        .unwrap()
        .insert(repo_key(&rig.job().repo_path), "--hostname".into());
    assert!(rig.github.create_pr(&rig.job_id, "T", "B").is_err());
    assert!(rig.fake.calls().is_empty(), "nothing was pushed");

    let running = Rig::with_status(false);
    running.set_account("octo");
    let err = running
        .github
        .create_pr(&running.job_id, "T", "B")
        .unwrap_err();
    assert!(err.contains("finished"), "{err}");
    assert!(running.fake.calls().is_empty());
    running.state.cancel_job(&running.job_id).unwrap();
}

#[test]
fn a_failed_push_opens_no_pr() {
    let rig = Rig::new();
    rig.set_account("octo");
    rig.fake.fail_push.store(true, Ordering::SeqCst);
    let err = rig.github.create_pr(&rig.job_id, "T", "B").unwrap_err();
    assert!(err.contains("push rejected"));
    assert!(rig.job().pr.is_none());
    assert_eq!(
        rig.fake.calls().len(),
        1,
        "no PR was attempted after the push failed"
    );
}

#[test]
fn ci_turning_red_or_green_is_announced_once_per_change() {
    let rig = Rig::new();
    rig.open_pr();
    let failing = vec![
        check("Frontend lint", CheckState::Pass),
        check("Rust tests", CheckState::Fail),
        check("Deploy", CheckState::NotRun),
    ];

    rig.fake
        .set_checks(vec![check("Frontend lint", CheckState::Running)]);
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(rig.job().ci.unwrap().overall, CiOverall::Running);
    assert!(rig.notices().is_empty());

    rig.fake.set_checks(failing.clone());
    rig.github.refresh(&rig.job_id).unwrap();
    rig.github.refresh(&rig.job_id).unwrap();
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(
        rig.notices(),
        vec![PrNotice::CiFailed {
            check: "Rust tests".into()
        }],
        "three polls of the same failure announce it once"
    );
    let ci = rig.job().ci.unwrap();
    assert_eq!(ci.overall, CiOverall::Failing);
    assert_eq!(ci.checks.len(), 3);

    // Needs you shows it with the reason, and the job itself stays finished.
    let jobs = [rig.job()];
    let items = needs_you_items(&jobs, &[]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].reason, "CI failed: Rust tests");
    assert_eq!(rig.job().status, JobStatus::Completed);

    // A re-run and a second failure is a new change and speaks again.
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Pending)]);
    rig.github.refresh(&rig.job_id).unwrap();
    rig.fake.set_checks(failing);
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(rig.notices().len(), 2);

    // All green: "ready to merge" once, and the Needs you row is gone.
    rig.fake.set_checks(green());
    rig.github.refresh(&rig.job_id).unwrap();
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(rig.notices().len(), 3);
    assert_eq!(rig.notices()[2], PrNotice::ReadyToMerge);
    assert!(needs_you_items(&[rig.job()], &[]).is_empty());
}

#[test]
fn a_new_push_forgets_the_old_checks() {
    let rig = Rig::new();
    rig.open_pr();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();
    *rig.fake.head_sha.lock().unwrap() = "sha-2".into();
    rig.fake.set_checks(Vec::new());
    let job = rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(job.pr.unwrap().head_sha, "sha-2");
    assert_eq!(job.ci.unwrap().overall, CiOverall::None);
}

#[test]
fn apply_checks_decides_the_overall_result() {
    let overall = |checks| apply_checks(None, checks, 1).0.overall;
    assert_eq!(overall(Vec::new()), CiOverall::None);
    assert_eq!(overall(green()), CiOverall::Passing);
    assert_eq!(
        overall(vec![
            check("a", CheckState::Pass),
            check("b", CheckState::Pending)
        ]),
        CiOverall::Running
    );
    assert_eq!(
        overall(vec![
            check("a", CheckState::Running),
            check("b", CheckState::Fail)
        ]),
        CiOverall::Failing
    );
    // A skipped check is not a pass, so it keeps Merge locked.
    assert_eq!(
        overall(vec![
            check("a", CheckState::Pass),
            check("b", CheckState::NotRun)
        ]),
        CiOverall::Running
    );
}

#[test]
fn sending_a_ci_failure_builds_the_message_and_reports_a_finished_job() {
    let rig = Rig::new();
    rig.open_pr();
    *rig.fake.log.lock().unwrap() = "error[E0425]: cannot find value `x`".into();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();

    let sent = rig
        .github
        .send_ci_failure(&rig.job_id, "Rust tests")
        .unwrap();
    let branch = rig.job().job_branch;
    assert!(
        sent.message.contains("\"Rust tests\" failed"),
        "{}",
        sent.message
    );
    assert!(sent.message.contains("cannot find value `x`"));
    assert!(
        sent.message
            .contains(&format!("Fix it on the job branch `{branch}`"))
    );
    assert!(sent.message.contains("run the same checks"));
    assert!(sent.message.contains("push again"));
    // The job is over, so nothing can take it; the text goes back for the owner to use.
    assert!(matches!(sent.delivery, Delivery::NotDelivered { .. }));
    assert!(!rig.job().ci.unwrap().sent_to_agent);
    assert_eq!(needs_you_items(&[rig.job()], &[]).len(), 1);

    // Only a failing check can be sent.
    assert!(rig.github.send_ci_failure(&rig.job_id, "Nope").is_err());
}

#[test]
fn a_ci_failure_goes_to_a_free_worker_of_a_live_job_and_ends_the_wait() {
    let rig = Rig::with_status(false);
    rig.set_account("octo");
    // A running job cannot open a PR; put one on it the way an earlier session would have.
    rig.state
        .update_pr(&rig.job_id, |j| {
            j.pr = Some(PrState {
                number: 7,
                url: "u".into(),
                head_sha: "sha-1".into(),
                base: "main".into(),
                title: "t".into(),
                body: String::new(),
                state: PrStatus::Open,
                unreadable: None,
                dismissed: false,
            });
        })
        .unwrap();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(needs_you_items(&[rig.job()], &[]).len(), 1);

    let sent = rig
        .github
        .send_ci_failure(&rig.job_id, "Rust tests")
        .unwrap();
    assert!(
        matches!(sent.delivery, Delivery::Assigned { .. }),
        "{:?}",
        sent.delivery
    );
    assert!(rig.job().ci.unwrap().sent_to_agent);
    assert!(needs_you_items(&[rig.job()], &[]).is_empty());
    let task = rig.job().tasks.last().cloned().unwrap();
    assert!(task.description.contains("\"Rust tests\" failed"));

    // The same failure seen again stays handled; a new result starts afresh.
    rig.github.refresh(&rig.job_id).unwrap();
    assert!(rig.job().ci.unwrap().sent_to_agent);
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Running)]);
    rig.github.refresh(&rig.job_id).unwrap();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();
    assert!(!rig.job().ci.unwrap().sent_to_agent);

    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn diff_comments_become_one_message_for_the_agent() {
    let rig = Rig::new();
    let comments = vec![
        DiffComment {
            path: "src/a.rs".into(),
            line: 12,
            side: "new".into(),
            code: "let x = 1;".into(),
            text: "Use a constant".into(),
        },
        DiffComment {
            path: "src/b.rs".into(),
            line: 3,
            side: "old".into(),
            code: String::new(),
            text: "Why was this removed?".into(),
        },
        DiffComment {
            path: "src/c.rs".into(),
            line: 1,
            side: "new".into(),
            code: String::new(),
            text: "  ".into(),
        },
    ];
    let sent = rig
        .github
        .send_diff_comments(&rig.job_id, &comments)
        .unwrap();
    assert!(
        sent.message
            .contains("- src/a.rs:12: Use a constant\n  > let x = 1;")
    );
    assert!(
        sent.message
            .contains("- src/b.rs:3 (removed line): Why was this removed?")
    );
    assert!(!sent.message.contains("src/c.rs"));
    assert!(sent.message.contains("push again"));
    assert!(matches!(sent.delivery, Delivery::NotDelivered { .. }));
    assert!(rig.github.send_diff_comments(&rig.job_id, &[]).is_err());
}

#[test]
fn merge_is_refused_unless_every_check_is_green_and_the_pr_is_open() {
    let rig = Rig::new();
    // No PR yet.
    assert!(rig.github.merge(&rig.job_id).is_err());
    rig.open_pr();

    for (checks, wants) in [
        (Vec::new(), "No checks"),
        (
            vec![check("Rust tests", CheckState::Running)],
            "still running",
        ),
        (
            vec![check("Rust tests", CheckState::Pending)],
            "still running",
        ),
        (
            vec![
                check("Lint", CheckState::Pass),
                check("Rust tests", CheckState::Fail),
            ],
            "Rust tests",
        ),
    ] {
        rig.fake.set_checks(checks);
        let err = rig.github.merge(&rig.job_id).unwrap_err();
        assert!(err.contains(wants), "{err}");
    }
    assert!(
        !rig.fake.calls().iter().any(|c| c.starts_with("merge")),
        "gh was never asked to merge: {:?}",
        rig.fake.calls()
    );

    rig.fake.set_checks(green());
    let job = rig.github.merge(&rig.job_id).unwrap();
    assert_eq!(job.pr.unwrap().state, PrStatus::Merged);
    assert!(rig.fake.calls().contains(&"merge 7 as octo".to_string()));

    // Merged is final: no second merge, and the poller no longer watches it.
    assert!(rig.github.merge(&rig.job_id).is_err());
    assert!(rig.state.jobs_with_open_pr().is_empty());
}

#[test]
fn merge_reads_the_checks_again_instead_of_trusting_what_the_ui_showed() {
    let rig = Rig::new();
    rig.open_pr();
    rig.fake.set_checks(green());
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(rig.job().ci.unwrap().overall, CiOverall::Passing);
    // A check went red after the screen was drawn.
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    assert!(rig.github.merge(&rig.job_id).is_err());
    assert!(!rig.fake.calls().iter().any(|c| c.starts_with("merge")));
}

#[test]
fn no_agent_tool_can_open_or_merge_a_pull_request() {
    let tools = hub_tool_definitions();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "assign_task",
            "wait_for_task",
            "task_status",
            "review_result",
            "merge_task",
            "report_blocked",
            "finish_job"
        ]
    );
    // Nor can one override a review verdict or approve (T-092).
    for tool in &tools {
        let all = format!("{} {}", tool.name, tool.description).to_lowercase();
        for banned in ["override", "verdict", "approve_review", "start_review"] {
            assert!(
                !all.contains(banned),
                "tool '{}' mentions '{banned}'",
                tool.name
            );
        }
    }
    for tool in &tools {
        let all = format!("{} {}", tool.name, tool.description).to_lowercase();
        for banned in [
            "github",
            "pull request",
            "merge_pr",
            "create_pr",
            "push",
            "gh ",
        ] {
            assert!(
                !all.contains(banned),
                "tool '{}' mentions '{banned}'",
                tool.name
            );
        }
    }
    // The MCP server lists the same definitions and executes only these names.
    let rig = Rig::with_status(false);
    for name in [
        "merge_pr",
        "create_pr",
        "push_branch",
        "build_pr_draft",
        "override_review_verdict",
        "start_review",
        "stop_review",
        "start_qa",
        "skip_review",
        "skip_qa",
    ] {
        let err = crate::orchestrator::execute_hub_tool(
            &rig.state,
            &rig.job_id,
            name,
            serde_json::json!({ "jobId": rig.job_id }),
        )
        .unwrap_err();
        assert!(err.contains("unknown hub tool"), "{name}: {err}");
    }
    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn the_job_diff_is_the_branch_against_the_base() {
    let rig = Rig::new();
    let empty = rig.github.job_diff(&rig.job_id).unwrap();
    assert!(empty.diff.is_empty());
    assert_eq!(empty.base_label, "main");

    let branch = rig.job().job_branch;
    let wt = rig._tmp.path().join("review-wt");
    run_git_ok(
        &rig.repo,
        ["worktree", "add", wt.to_str().unwrap(), &branch],
    )
    .unwrap();
    std::fs::write(wt.join("login.txt"), "hello\n").unwrap();
    run_git_ok(&wt, ["add", "login.txt"]).unwrap();
    run_git_ok(&wt, ["commit", "-m", "add login"]).unwrap();
    run_git_ok(
        &rig.repo,
        ["worktree", "remove", "--force", wt.to_str().unwrap()],
    )
    .unwrap();

    let diff = rig.github.job_diff(&rig.job_id).unwrap();
    assert!(diff.diff.contains("+++ b/login.txt"), "{}", diff.diff);
    assert!(diff.base_commit.is_some());
}

#[test]
fn log_excerpts_are_the_last_lines_capped_and_redacted() {
    let log: String = (1..=200).map(|n| format!("line {n}\n")).collect();
    let excerpt = tail_excerpt(&log, 60, 8 * 1024);
    assert_eq!(excerpt.lines().count(), 60);
    assert!(excerpt.starts_with("line 141") && excerpt.ends_with("line 200"));

    let long = "é".repeat(5000);
    let cut = tail_excerpt(&long, 60, 100);
    assert!(cut.len() <= 100 + '…'.len_utf8());
    assert!(cut.starts_with('…'));

    let secret = tail_excerpt(
        "token ghp_abcdefghijklmnopqrstuvwxyz0123456789 end",
        5,
        1000,
    );
    assert!(
        !secret.contains("ghp_abcdefghijklmnopqrstuvwxyz0123456789"),
        "{secret}"
    );
}

#[test]
fn accounts_are_plain_login_names() {
    for ok in ["octo", "Octo-Cat", "a1", "x"] {
        assert!(valid_account(ok), "{ok}");
    }
    for bad in ["", "-x", "a b", "a/b", "--hostname", "a_b", &"a".repeat(40)] {
        assert!(!valid_account(bad), "{bad}");
    }
    assert_eq!(repo_key("C:\\Repos\\App\\"), "c:/repos/app");
    assert_eq!(repo_key("c:/repos/app"), "c:/repos/app");
}

#[test]
fn gh_output_maps_to_the_five_check_states() {
    assert_eq!(check_state("pass", "SUCCESS"), CheckState::Pass);
    assert_eq!(check_state("fail", "FAILURE"), CheckState::Fail);
    assert_eq!(check_state("cancel", "CANCELLED"), CheckState::Fail);
    assert_eq!(check_state("skipping", "SKIPPED"), CheckState::NotRun);
    assert_eq!(check_state("pending", "IN_PROGRESS"), CheckState::Running);
    assert_eq!(check_state("pending", "QUEUED"), CheckState::Pending);
    assert_eq!(
        secs_between("2026-12-12T10:00:05Z", "2026-12-12T10:02:10Z"),
        Some(125)
    );
    assert_eq!(
        secs_between("2026-12-31T23:59:59Z", "2027-01-01T00:00:01Z"),
        Some(2)
    );
    let pr = parse_pr(
        r#"{"number":4,"url":"u","headRefOid":"abc","baseRefName":"main","state":"MERGED"}"#,
    )
    .unwrap();
    assert_eq!((pr.number, pr.state), (4, PrStatus::Merged));
}

#[test]
fn the_notice_hook_uses_the_blocked_and_pr_ready_switches() {
    use crate::notify::{Notifier, Toast, ToastKind, ToastSender};
    use crate::store::NotificationSettings;
    use std::sync::atomic::AtomicBool;

    #[derive(Default)]
    struct Rec(Mutex<Vec<Toast>>);
    impl ToastSender for Rec {
        fn show(&self, toast: &Toast) -> Result<(), String> {
            self.0.lock().unwrap().push(toast.clone());
            Ok(())
        }
    }
    let rig = Rig::new();
    rig.open_pr();
    let job = rig.job();
    let sender = Arc::new(Rec::default());
    let settings = Arc::new(Mutex::new(NotificationSettings::default()));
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
    let failed = PrNotice::CiFailed {
        check: "Rust tests".into(),
    };
    notifier.pr_notice(&job, &failed);
    notifier.pr_notice(&job, &PrNotice::ReadyToMerge);
    let sent = sender.0.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].kind, ToastKind::Blocked);
    assert_eq!(sent[0].body, "CI failed: Rust tests");
    assert_eq!(sent[1].kind, ToastKind::PrReady);
    assert!(sent[1].title.contains("ready to merge"));

    // Switched off, or while the window is in front: nothing.
    *settings.lock().unwrap() = NotificationSettings {
        pr_ready: false,
        blocked: false,
        ..Default::default()
    };
    notifier.pr_notice(&job, &failed);
    notifier.pr_notice(&job, &PrNotice::ReadyToMerge);
    *settings.lock().unwrap() = NotificationSettings::default();
    focused.store(true, Ordering::SeqCst);
    notifier.pr_notice(&job, &failed);
    assert_eq!(sender.0.lock().unwrap().len(), 2);
}

/// The same words as tests/review/messages.test.ts: the window shows this text before it is sent.
#[test]
fn the_agent_is_told_where_the_waiting_work_is() {
    let comment = |path: &str, line, side: &str, code: &str, text: &str| DiffComment {
        path: path.into(),
        line,
        side: side.into(),
        code: code.into(),
        text: text.into(),
    };
    assert_eq!(
        diff_comments_message(
            "hub/job-1",
            Some("hub/job-1-task-2"),
            &[comment("", 0, "new", "", " Return 0 for text. ")]
        ),
        "Return 0 for text.\n\nYour reviewed work is on branch `hub/job-1-task-2`. Start by running `git merge hub/job-1-task-2` in your worktree so your fixes sit on top of it, then apply the fixes and commit.\nTouch nothing unrelated, run the checks, and commit."
    );
    assert_eq!(
        diff_comments_message(
            "hub/job-1",
            None,
            &[
                comment("a.rs", 12, "new", "let x = 1;", "Use a constant"),
                comment("b.rs", 3, "old", "", "Why?"),
                comment("c.rs", 1, "new", "", "  "),
            ]
        ),
        "Review comments on your changes on `hub/job-1`:\n\n- a.rs:12: Use a constant\n  > let x = 1;\n- b.rs:3 (removed line): Why?\n\nAddress this on the job branch `hub/job-1`, run the checks, and push again."
    );
}

#[test]
fn a_github_log_is_readable() {
    let log = "Tests\tRun npm test\t\u{feff}2026-12-24T22:01:50.6405738Z ##[group]Run npm test\n\
Tests\tRun npm test\t2026-12-24T22:01:50.6406551Z \u{1b}[36;1mnpm test\u{1b}[0m\n\
Tests\tRun npm test\t2026-12-24T22:01:50.6406600Z ^[[31mred^[[0m a[0] ^[[x\n\
Tests\tRun npm test\t2026-12-24T22:01:51.1000000Z \n\
Tests\tRun npm test\t2026-12-24T22:01:51.2000000Z ##[error]Process completed with exit code 1.\n\
plain line, 2026-12-24T22:01:51.2000000Z kept";
    assert_eq!(
        readable_log(log),
        "Run npm test\nnpm test\nred a[0] ^[[x\n\nError: Process completed with exit code 1.\nplain line, 2026-12-24T22:01:51.2000000Z kept"
    );
    // Shaped like a time, with a character that is cut in half at the fourth byte.
    let odd = "aa€aaaaaTaaaaaaaaaaZ rest";
    assert_eq!(odd.as_bytes()[10], b'T');
    assert_eq!(readable_log(odd), odd);
}

#[test]
fn valid_pr_url_accepts_only_https_pull_urls_matching_the_number() {
    for ok in [
        "https://github.com/o/r/pull/7",
        "https://github.com/my-org/my.repo_1/pull/7",
        "https://ghe.example.corp/team_1/app-web/pull/7",
    ] {
        assert!(valid_pr_url(ok, 7), "{ok}");
    }
    for bad in [
        "",
        "-R o/r",
        "--hostname=evil",
        "http://github.com/o/r/pull/7",
        "https://github.com/o/r/pull/8",
        "https://github.com/o/r/pull/07",
        "https://github.com/o/r/pull/7/",
        "https://github.com/o/r/pull/7/files",
        "https://github.com/o/r/pull/7?foo=1",
        "https://github.com/o/r/pull/7#discussion",
        "https://github.com/o/r/issues/7",
        "https://user@github.com/o/r/pull/7",
        "https://-bad/o/r/pull/7",
        "https://github.com/-o/r/pull/7",
        "https://github.com/o/../pull/7",
        "https://github.com/o/-r/pull/7",
        "https://github.com/o/r/pull/7 --web",
    ] {
        assert!(!valid_pr_url(bad, 7), "{bad}");
    }
    assert!(!valid_pr_url("https://github.com/o/r/pull/0", 0));
}

#[test]
fn folder_gone_reads_pr_and_checks_by_url_in_temp_dir() {
    let rig = Rig::new();
    rig.open_pr();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(needs_you_items(&[rig.job()], &[]).len(), 1);

    // Delete the repo folder: refresh must fall back to the saved PR URL and still work.
    std::fs::remove_dir_all(&rig.repo).unwrap();
    assert!(!rig.repo.exists());
    let (cwd, target) = pr_read_target(&rig.repo, 7, "https://github.com/o/r/pull/7").unwrap();
    assert_eq!(cwd, std::env::temp_dir());
    assert_eq!(target, "https://github.com/o/r/pull/7");

    rig.fake.calls.lock().unwrap().clear();
    rig.fake.set_checks(green());
    let job = rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(
        rig.fake.calls(),
        vec![
            "get_pr https://github.com/o/r/pull/7",
            "list_checks https://github.com/o/r/pull/7",
        ]
    );
    assert_eq!(job.ci.unwrap().overall, CiOverall::Passing);
    assert!(job.pr.unwrap().unreadable.is_none());
    assert!(needs_you_items(&[rig.job()], &[]).is_empty());

    // Closing the PR on GitHub is also picked up after the folder was deleted.
    *rig.fake.pr_state.lock().unwrap() = Some(PrStatus::Closed);
    let closed = rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(closed.pr.unwrap().state, PrStatus::Closed);
}

#[test]
fn folder_gone_refuses_bad_url_and_marks_pr_unreadable() {
    let rig = Rig::new();
    rig.open_pr();
    rig.state
        .update_pr(&rig.job_id, |j| {
            j.pr.as_mut().unwrap().url = "--hostname=evil".into();
        })
        .unwrap();
    std::fs::remove_dir_all(&rig.repo).unwrap();
    rig.fake.calls.lock().unwrap().clear();
    rig.events.lock().unwrap().clear();

    let err = rig.github.refresh(&rig.job_id).unwrap_err();
    assert!(err.contains("URL is not valid"), "{err}");
    assert!(
        rig.fake.calls().is_empty(),
        "bad URL must never reach gh: {:?}",
        rig.fake.calls()
    );
    let pr = rig.job().pr.unwrap();
    assert!(
        pr.unreadable
            .as_deref()
            .is_some_and(|r| r.contains("URL is not valid")),
        "{:?}",
        pr.unreadable
    );
    assert_eq!(rig.events.lock().unwrap().len(), 1);
}

#[test]
fn transient_errors_keep_last_state_and_emit_no_event() {
    let rig = Rig::new();
    rig.open_pr();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();

    // Test both while the folder exists and after it is gone.
    for remove_folder in [false, true] {
        if remove_folder {
            std::fs::remove_dir_all(&rig.repo).unwrap();
        }
        for err_msg in [
            "error connecting to api.github.com: dial tcp: no such host",
            "gh timed out after 120s",
            "HTTP 429: API rate limit exceeded",
            "HTTP 502: Bad Gateway",
        ] {
            rig.events.lock().unwrap().clear();
            *rig.fake.get_pr_error.lock().unwrap() = Some(err_msg.into());
            assert!(rig.github.refresh(&rig.job_id).is_err());
            let job = rig.job();
            assert!(
                job.pr.as_ref().unwrap().unreadable.is_none(),
                "transient error must not mark unreadable: {err_msg}"
            );
            assert_eq!(job.ci.as_ref().unwrap().overall, CiOverall::Failing);
            assert!(
                rig.events.lock().unwrap().is_empty(),
                "no PrUpdated on transient error: {err_msg}"
            );
        }
    }
}

#[test]
fn not_found_missing_account_and_folder_gone_failure_set_unreadable_and_success_clears_it() {
    let rig = Rig::new();
    rig.open_pr();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();
    rig.events.lock().unwrap().clear();

    // 1. GitHub says the PR does not exist -> sets unreadable, emits once, replaces "CI failed" in Needs you.
    *rig.fake.get_pr_error.lock().unwrap() =
        Some("GraphQL: Could not resolve to a PullRequest with the number of 7.".into());
    assert!(rig.github.refresh(&rig.job_id).is_err());
    let reason = rig.job().pr.unwrap().unreadable.expect("unreadable set");
    assert!(reason.contains("not found"), "{reason}");
    assert_eq!(rig.events.lock().unwrap().len(), 1);

    let items = needs_you_items(&[rig.job()], &[]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].id, format!("pr-unreadable:{}", rig.job_id));
    assert_eq!(
        items[0].reason,
        format!("Can't read this pull request: {reason}")
    );

    // Repeating the same failure emits no duplicate PrUpdated.
    assert!(rig.github.refresh(&rig.job_id).is_err());
    assert_eq!(rig.events.lock().unwrap().len(), 1);

    // 2. Missing account sets unreadable.
    *rig.fake.get_pr_error.lock().unwrap() = None;
    rig.accounts.lock().unwrap().clear();
    assert!(rig.github.refresh(&rig.job_id).is_err());
    let reason = rig.job().pr.unwrap().unreadable.expect("unreadable set");
    assert!(reason.contains("account"), "{reason}");
    assert_eq!(rig.events.lock().unwrap().len(), 2);

    // 3. Folder gone and non-transient URL failure sets unreadable.
    rig.set_account("octo");
    std::fs::remove_dir_all(&rig.repo).unwrap();
    *rig.fake.get_pr_error.lock().unwrap() =
        Some("HTTP 403: Resource not accessible by token".into());
    assert!(rig.github.refresh(&rig.job_id).is_err());
    let reason = rig.job().pr.unwrap().unreadable.expect("unreadable set");
    assert!(reason.contains("folder is gone"), "{reason}");
    assert_eq!(rig.events.lock().unwrap().len(), 3);

    // 4. A successful refresh clears unreadable and emits PrUpdated once; an identical second
    // refresh emits nothing.
    *rig.fake.get_pr_error.lock().unwrap() = None;
    rig.github.refresh(&rig.job_id).unwrap();
    assert!(rig.job().pr.unwrap().unreadable.is_none());
    assert_eq!(rig.events.lock().unwrap().len(), 4);

    rig.github.refresh(&rig.job_id).unwrap();
    assert_eq!(rig.events.lock().unwrap().len(), 4);
}

#[test]
fn dismiss_unreadable_is_refused_when_readable_and_hides_and_stops_polling_otherwise() {
    let rig = Rig::new();
    rig.open_pr();
    rig.fake
        .set_checks(vec![check("Rust tests", CheckState::Fail)]);
    rig.github.refresh(&rig.job_id).unwrap();

    // Refused while readable.
    let err = rig.github.dismiss_unreadable(&rig.job_id).unwrap_err();
    assert!(err.contains("unreadable"), "{err}");
    assert!(!rig.job().pr.unwrap().dismissed);
    assert_eq!(rig.github.watched_open_prs().len(), 1);

    // Make unreadable, then dismiss.
    *rig.fake.get_pr_error.lock().unwrap() = Some("HTTP 404: Not Found".into());
    assert!(rig.github.refresh(&rig.job_id).is_err());
    assert_eq!(needs_you_items(&[rig.job()], &[]).len(), 1);

    rig.events.lock().unwrap().clear();
    let dismissed = rig.github.dismiss_unreadable(&rig.job_id).unwrap();
    assert!(dismissed.pr.as_ref().unwrap().dismissed);
    assert_eq!(rig.events.lock().unwrap().len(), 1);
    assert!(needs_you_items(&[rig.job()], &[]).is_empty());
    assert!(rig.github.watched_open_prs().is_empty());

    // Dismissing again is a no-op with no extra event.
    rig.github.dismiss_unreadable(&rig.job_id).unwrap();
    assert_eq!(rig.events.lock().unwrap().len(), 1);

    // A successful manual refresh clears both unreadable and dismissed and resumes watching.
    *rig.fake.get_pr_error.lock().unwrap() = None;
    let refreshed = rig.github.refresh(&rig.job_id).unwrap();
    let pr = refreshed.pr.unwrap();
    assert!(pr.unreadable.is_none());
    assert!(!pr.dismissed);
    assert_eq!(rig.github.watched_open_prs().len(), 1);
}

#[test]
fn old_pr_state_json_loads_and_none_unreadable_is_skipped() {
    let rig = Rig::new();
    rig.open_pr();
    let saved = rig.job();
    let mut value = serde_json::to_value(&saved).unwrap();
    // unreadable is skipped when None.
    assert!(value["pr"].get("unreadable").is_none());
    // An older file had neither unreadable nor dismissed.
    value["pr"].as_object_mut().unwrap().remove("dismissed");
    let loaded: Job = serde_json::from_value(value).unwrap();
    let pr = loaded.pr.unwrap();
    assert!(pr.unreadable.is_none());
    assert!(!pr.dismissed);
}

#[test]
fn check_log_falls_back_to_pr_url_when_folder_is_gone() {
    let rig = Rig::new();
    rig.open_pr();
    *rig.fake.log.lock().unwrap() = "test failure line".into();
    std::fs::remove_dir_all(&rig.repo).unwrap();
    rig.fake.calls.lock().unwrap().clear();

    let log = rig.github.check_log(&rig.job_id, "Rust tests").unwrap();
    assert_eq!(log, "test failure line");
    assert_eq!(
        *rig.fake.calls.lock().unwrap(),
        vec!["log https://github.com/o/r/pull/7 Rust tests"]
    );
    assert_eq!(
        pr_repo_slug("https://github.com/octo/app/pull/7", 7).as_deref(),
        Some("github.com/octo/app")
    );
    assert!(pr_repo_slug("https://github.com/octo/app/pull/8", 7).is_none());
}
