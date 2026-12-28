use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;

use super::driver::{OrchestratorBackend, OrchestratorContext, OrchestratorLauncher};
use super::engine::{EventSink, OrchestratorState, WorkerContext, WorkerLauncher};
use super::model::{
    AgentStatus, BlockKind, JobEvent, JobStatus, StartJobRequest, TaskStatus, WorkerSpec,
};
use super::tools::{execute_hub_tool, hub_tool_definitions};
use crate::extensions::model::Tool;
use crate::extensions::roots::Roots;
use crate::harness::{HarnessMessage, ModelStep, RawModel, ToolCall, ToolDefinition};
use crate::providers::mock::MockProvider;
use crate::providers::process::{self, CliCommand, Limits};
use crate::providers::{Provider, ProviderEvent, RunningTask, TaskRequest, Usage};
use crate::workspace::git::run_git_ok;

fn init_temp_repo() -> (TempDir, PathBuf) {
    let tmp = TempDir::new().unwrap();
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    run_git_ok(&repo, ["init", "-b", "main"]).unwrap();
    run_git_ok(&repo, ["config", "user.name", "Test Owner"]).unwrap();
    run_git_ok(&repo, ["config", "user.email", "owner@example.com"]).unwrap();
    std::fs::write(repo.join("README.md"), "# Sample\n").unwrap();
    run_git_ok(&repo, ["add", "README.md"]).unwrap();
    run_git_ok(&repo, ["commit", "-m", "initial commit"]).unwrap();
    (tmp, repo)
}

fn make_state(tmp: &TempDir) -> OrchestratorState {
    let home = tmp.path().join("home");
    let data_dir = tmp.path().join("data");
    let worktrees_root = tmp.path().join("worktrees");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data_dir).unwrap();
    OrchestratorState::with_worktrees_root(Roots::new(home), data_dir, worktrees_root)
}

fn collect_sink() -> (EventSink, Arc<Mutex<Vec<JobEvent>>>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let log_ref = Arc::clone(&log);
    let sink: EventSink = Arc::new(move |ev| {
        log_ref.lock().unwrap().push(ev);
    });
    (sink, log)
}

/// Wraps `MockProvider` and also writes a deterministic file inside the worker's assigned
/// git worktree so end-to-end tests verify real commits merged into `hub/job-<id>`.
struct WorktreeMockLauncher {
    mock: MockProvider,
}

impl WorkerLauncher for WorktreeMockLauncher {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let file = ctx.worktree_path.join(format!("{}.txt", ctx.agent_id));
        std::fs::write(
            &file,
            format!("completed {} by {}\n", ctx.task_id, ctx.role),
        )
        .map_err(|e| e.to_string())?;
        Ok(self.mock.start(TaskRequest {
            prompt: ctx.prompt,
            model: ctx.model,
            history: Vec::new(),
        }))
    }
}

/// Spawns a real OS process + sleeping grandchild inside a Windows Job Object via
/// `crate::providers::process::start`, verifying cancellation kills the entire process tree.
struct LongRunningProcessLauncher;

impl WorkerLauncher for LongRunningProcessLauncher {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let python = find_python().ok_or_else(|| "python not found on PATH".to_string())?;
        let script = "import subprocess, sys, time; \
            subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)']); \
            print('ready', flush=True); \
            time.sleep(30)";
        let cmd = CliCommand {
            program: python,
            args: vec!["-c".into(), script.into()],
            cwd: ctx.worktree_path,
            stdin: Vec::new(),
            env_remove: vec!["CLAUDECODE"],
            env: Vec::new(),
        };
        let parser: process::LineParser = Box::new(|line| {
            if line == "ready" {
                vec![
                    ProviderEvent::Started {
                        model: "proc-worker".into(),
                        session_id: String::new(),
                    },
                    ProviderEvent::TextDelta {
                        text: "ready".into(),
                    },
                ]
            } else {
                Vec::new()
            }
        });
        process::start(cmd, parser, Limits::default()).map_err(|e| e.to_string())
    }
}

fn find_python() -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in ["python.exe", "python3.exe", "python"] {
            let p = dir.join(name);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

#[test]
fn e2e_mock_provider_two_workers_produces_reviewable_job_branch() {
    let (tmp, repo) = init_temp_repo();
    // Owner has dirty uncommitted edits on `main` that must never be touched.
    std::fs::write(repo.join("README.md"), "# Owner WIP\n").unwrap();
    let owner_head = run_git_ok(&repo, ["rev-parse", "HEAD"]).unwrap();

    let state = make_state(&tmp);
    state.register_launcher(
        "mock-wt",
        Arc::new(WorktreeMockLauncher {
            mock: MockProvider {
                step_delay: Duration::from_millis(5),
            },
        }),
    );

    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Build sample feature".into()),
                goal: "Implement modules A and B".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: Some("Default team".into()),
                orchestrator_provider: Some("mock".into()),
                orchestrator_model: Some("mock-orch".into()),
                orchestrator_effort: None,
                workers: vec![
                    WorkerSpec {
                        id: "worker-a".into(),
                        role: "Backend".into(),
                        provider: "mock-wt".into(),
                        model: "mock-1".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                    WorkerSpec {
                        id: "worker-b".into(),
                        role: "Frontend".into(),
                        provider: "mock-wt".into(),
                        model: "mock-2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                ],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    assert_eq!(job.status, JobStatus::Running);
    assert!(job.job_branch.starts_with("hub/job-"));

    // Drive all 5 hub tools through the JSON tool dispatcher.
    let t1_val = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({
            "title": "Add backend file",
            "description": "Create backend artifact",
            "agentId": "worker-a"
        }),
    )
    .unwrap();
    let t1_id = t1_val["id"].as_str().unwrap().to_string();

    let t2_val = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({
            "title": "Add frontend file",
            "description": "Create frontend artifact",
            "role": "Frontend"
        }),
    )
    .unwrap();
    let t2_id = t2_val["id"].as_str().unwrap().to_string();

    let done1 = state
        .wait_for_task(&job.id, &t1_id, Duration::from_secs(10))
        .unwrap();
    let done2 = state
        .wait_for_task(&job.id, &t2_id, Duration::from_secs(10))
        .unwrap();
    assert_eq!(done1.status, TaskStatus::Review);
    assert_eq!(done2.status, TaskStatus::Review);

    // Check task_status + review_result + merge_task for both tasks.
    let board = execute_hub_tool(&state, &job.id, "task_status", json!({})).unwrap();
    assert_eq!(board["tasks"].as_array().unwrap().len(), 2);

    let rev1 = execute_hub_tool(
        &state,
        &job.id,
        "review_result",
        json!({ "taskId": t1_id, "approve": true, "note": "looks good" }),
    )
    .unwrap();
    assert!(
        rev1["diff"]["changedFiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("worker-a.txt"))
    );

    let m1 = execute_hub_tool(&state, &job.id, "merge_task", json!({ "taskId": t1_id })).unwrap();
    assert_eq!(m1["status"], "merged");

    let rev2 = execute_hub_tool(
        &state,
        &job.id,
        "review_result",
        json!({ "taskId": t2_id, "approve": true }),
    )
    .unwrap();
    assert!(
        rev2["diff"]["changedFiles"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("worker-b.txt"))
    );

    let m2 = execute_hub_tool(&state, &job.id, "merge_task", json!({ "taskId": t2_id })).unwrap();
    assert_eq!(m2["status"], "merged");

    let _finished = execute_hub_tool(
        &state,
        &job.id,
        "finish_job",
        json!({ "summary": "Both workers merged cleanly." }),
    )
    .unwrap();

    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(5))
            .unwrap()
    );

    let final_job = state.get_job(&job.id).unwrap();
    assert_eq!(final_job.status, JobStatus::Completed);
    assert!(final_job.tasks.iter().all(|t| t.status == TaskStatus::Done));
    // Each run's end was noted when the worker stopped (T-175).
    assert!(final_job.tasks.iter().all(|t| {
        t.ended_at
            .is_some_and(|e| e >= t.created_at && e <= t.updated_at)
    }));
    assert_eq!(
        final_job.total_usage.total(),
        final_job.tasks.iter().map(|t| t.usage.total()).sum::<u64>()
    );
    assert!(final_job.total_usage.total() > 0);

    // Reviewable job branch contains both merged files; worker worktrees are gone.
    let show_a = run_git_ok(&repo, ["show", &format!("{}:worker-a.txt", job.job_branch)]).unwrap();
    let show_b = run_git_ok(&repo, ["show", &format!("{}:worker-b.txt", job.job_branch)]).unwrap();
    assert!(show_a.contains("Backend"));
    assert!(show_b.contains("Frontend"));

    let wt_list = run_git_ok(&repo, ["worktree", "list", "--porcelain"]).unwrap();
    assert!(!wt_list.contains(&job.id));

    // Owner's checked-out branch & dirty working tree are untouched.
    assert_eq!(
        run_git_ok(&repo, ["rev-parse", "HEAD"]).unwrap(),
        owner_head
    );
    assert_eq!(
        run_git_ok(&repo, ["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "main"
    );
    assert_eq!(
        std::fs::read_to_string(repo.join("README.md")).unwrap(),
        "# Owner WIP\n"
    );

    // Stream emitted all key event kinds.
    let emitted = events.lock().unwrap();
    assert!(
        emitted
            .iter()
            .any(|e| matches!(e, JobEvent::JobUpdated { .. }))
    );
    assert!(
        emitted
            .iter()
            .any(|e| matches!(e, JobEvent::TaskUpdated { .. }))
    );
    assert!(
        emitted
            .iter()
            .any(|e| matches!(e, JobEvent::AgentLog { .. }))
    );
    assert!(
        emitted
            .iter()
            .any(|e| matches!(e, JobEvent::HubToolCalled { .. }))
    );
    assert!(
        emitted
            .iter()
            .any(|e| matches!(e, JobEvent::UsageUpdated { .. }))
    );
}

#[test]
fn e2e_auto_run_with_built_in_mock_provider_completes() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_provider(
        "mock",
        Arc::new(MockProvider {
            step_delay: Duration::ZERO,
        }),
    );

    let (sink, _events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: None,
                goal: "Smoke test mock job".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: Some("mock".into()),
                orchestrator_model: Some("mock-1".into()),
                orchestrator_effort: None,
                workers: vec![
                    WorkerSpec {
                        id: "w1".into(),
                        role: "Coder".into(),
                        provider: "mock".into(),
                        model: "mock-1".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                    WorkerSpec {
                        id: "w2".into(),
                        role: "Reviewer".into(),
                        provider: "mock".into(),
                        model: "mock-2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                ],
                auto_run: Some(true),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(10))
            .unwrap()
    );
    let done = state.get_job(&job.id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert_eq!(done.tasks.len(), 2);
    assert!(done.tasks.iter().all(|t| t.status == TaskStatus::Done));
    assert!(done.total_usage.total() > 0);
    assert_eq!(state.list_jobs().len(), 1);

    // T-043: a restart (a new state on the same app data) lists the finished job unchanged.
    drop(state);
    let reopened = make_state(&tmp);
    assert_eq!(reopened.list_jobs(), vec![done.clone()]);
    assert_eq!(reopened.get_job(&job.id).unwrap(), done);
}

#[test]
fn a_job_running_when_the_hub_closed_comes_back_failed() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_provider(
        "mock",
        Arc::new(MockProvider {
            step_delay: Duration::ZERO,
        }),
    );
    let (sink, _events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Left running".into()),
                goal: "Left running".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "Builder".into(),
                    provider: "mock".into(),
                    model: "m1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();
    assert_eq!(job.status, JobStatus::Running);
    drop(state);

    let reopened = make_state(&tmp);
    let back = reopened.get_job(&job.id).unwrap();
    assert_eq!(back.status, JobStatus::Failed);
    assert_eq!(back.error.as_deref(), Some(super::history::INTERRUPTED));
    assert!(
        back.agents
            .iter()
            .all(|a| a.status == AgentStatus::Cancelled)
    );
    assert_eq!(back.job_branch, job.job_branch);
    // The fix is saved, so the next start reads it as failed too.
    drop(reopened);
    assert_eq!(
        make_state(&tmp).get_job(&job.id).unwrap().status,
        JobStatus::Failed
    );
}

#[cfg(windows)]
#[test]
fn cancel_job_kills_all_running_worker_job_objects_with_no_orphans() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_launcher("proc", Arc::new(LongRunningProcessLauncher));

    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Cancel test".into()),
                goal: "Verify full tree cancellation".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![
                    WorkerSpec {
                        id: "p1".into(),
                        role: "Worker One".into(),
                        provider: "proc".into(),
                        model: "proc-1".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                    WorkerSpec {
                        id: "p2".into(),
                        role: "Worker Two".into(),
                        provider: "proc".into(),
                        model: "proc-2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                ],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    let _ = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "Long task 1", "description": "sleep", "agentId": "p1" }),
    )
    .unwrap();
    let _ = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "Long task 2", "description": "sleep", "agentId": "p2" }),
    )
    .unwrap();

    // Wait until both real Python processes report "ready".
    let wait_ready = Instant::now() + Duration::from_secs(10);
    loop {
        let ready_agents: std::collections::HashSet<String> = events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| match e {
                JobEvent::AgentLog {
                    agent_id,
                    event: ProviderEvent::TextDelta { text },
                    ..
                } if text == "ready" => Some(agent_id.clone()),
                _ => None,
            })
            .collect();
        if ready_agents.len() == 2 {
            break;
        }
        assert!(
            Instant::now() < wait_ready,
            "workers did not become ready in time"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let cancel_started = Instant::now();
    let cancelled = state.cancel_job(&job.id).unwrap();
    let elapsed = cancel_started.elapsed();
    assert!(
        elapsed < Duration::from_secs(5),
        "cancel_job took too long ({elapsed:?}): child processes may have survived"
    );

    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(
        cancelled
            .tasks
            .iter()
            .all(|t| t.status == TaskStatus::Cancelled)
    );
    assert!(
        cancelled
            .agents
            .iter()
            .all(|a| a.status == AgentStatus::Cancelled)
    );
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(2))
            .unwrap()
    );

    // All task worktrees are removed while `hub/job-<id>` stays in git.
    let wt_list = run_git_ok(&repo, ["worktree", "list", "--porcelain"]).unwrap();
    assert!(!wt_list.contains(&job.id));
    let branch_exists = run_git_ok(
        &repo,
        [
            "show-ref",
            "--verify",
            &format!("refs/heads/{}", job.job_branch),
        ],
    );
    assert!(branch_exists.is_ok());
}

#[test]
fn cancel_single_agent_stops_only_that_worker() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_provider(
        "slow-mock",
        Arc::new(MockProvider {
            step_delay: Duration::from_millis(60),
        }),
    );

    let (sink, _events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Single agent cancel".into()),
                goal: "Cancel one worker only".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![
                    WorkerSpec {
                        id: "w1".into(),
                        role: "First".into(),
                        provider: "slow-mock".into(),
                        model: "m1".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                    WorkerSpec {
                        id: "w2".into(),
                        role: "Second".into(),
                        provider: "slow-mock".into(),
                        model: "m2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    },
                ],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    // w2 starts first so it is running while w1 is cancelled. w1 is cancelled straight
    // after its assign returns: assigning creates a git worktree, which can take seconds
    // on CI, long enough for w1's scripted reply to finish if another assign came between.
    let t2 = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "Task 2", "description": "alpha beta", "agentId": "w2" }),
    )
    .unwrap();
    let t1 = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "Task 1", "description": "one two three four five six seven", "agentId": "w1" }),
    )
    .unwrap();
    let _ = state.cancel_agent(&job.id, "w1").unwrap();
    let t1_id = t1["id"].as_str().unwrap().to_string();
    let t2_id = t2["id"].as_str().unwrap().to_string();
    let task1 = state
        .wait_for_task(&job.id, &t1_id, Duration::from_secs(5))
        .unwrap();
    let task2 = state
        .wait_for_task(&job.id, &t2_id, Duration::from_secs(10))
        .unwrap();

    assert_eq!(task1.status, TaskStatus::Cancelled);
    assert_eq!(task2.status, TaskStatus::Review);

    let _ = state.cancel_job(&job.id).unwrap();
}

#[test]
fn worker_mcp_config_is_created_for_shared_server_and_deleted_on_finish() {
    let (tmp, repo) = init_temp_repo();
    let home = tmp.path().join("home");
    let data_dir = tmp.path().join("data");
    let wt_root = tmp.path().join("worktrees");

    // Seed an Antigravity MCP server and share it with Claude Code workers.
    let agy_cfg_dir = home.join(".gemini").join("config");
    std::fs::create_dir_all(&agy_cfg_dir).unwrap();
    std::fs::write(
        agy_cfg_dir.join("mcp_config.json"),
        serde_json::to_vec(&json!({
            "mcpServers": {
                "docs": {
                    "command": "node",
                    "args": ["server.js"],
                    "env": { "TOKEN": "fixture-only" }
                }
            }
        }))
        .unwrap(),
    )
    .unwrap();

    std::fs::create_dir_all(&data_dir).unwrap();
    std::fs::write(
        data_dir.join("extensions.json"),
        serde_json::to_vec(&json!({
            "shared": {
                "antigravity:mcp:docs": ["claudeCode"]
            }
        }))
        .unwrap(),
    )
    .unwrap();

    let seen_mcp: Arc<Mutex<Option<(PathBuf, bool)>>> = Arc::new(Mutex::new(None));
    let seen_ref = Arc::clone(&seen_mcp);

    struct McpInspectLauncher {
        seen: Arc<Mutex<Option<(PathBuf, bool)>>>,
    }
    impl WorkerLauncher for McpInspectLauncher {
        fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
            if let Some(path) = ctx.mcp_config_path {
                let raw = std::fs::read_to_string(&path).unwrap_or_default();
                let has_docs = raw.contains("\"docs\"");
                *self.seen.lock().unwrap() = Some((path, has_docs));
            }
            let mock = MockProvider {
                step_delay: Duration::ZERO,
            };
            Ok(mock.start(TaskRequest {
                prompt: ctx.prompt,
                model: ctx.model,
                history: Vec::new(),
            }))
        }
    }

    let state = OrchestratorState::with_worktrees_root(Roots::new(home), data_dir, wt_root);
    state.register_launcher(
        "claudeCode",
        Arc::new(McpInspectLauncher { seen: seen_ref }),
    );

    let (sink, _events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("MCP share test".into()),
                goal: "Check ephemeral MCP file".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "cc-1".into(),
                    role: "Claude Worker".into(),
                    provider: "claudeCode".into(),
                    model: "sonnet".into(),
                    effort: None,
                    harness: None,
                    tool: Some(Tool::ClaudeCode),
                    role_kind: None,
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    let t = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "Use MCP", "description": "check docs", "agentId": "cc-1" }),
    )
    .unwrap();
    let tid = t["id"].as_str().unwrap();
    let _ = state
        .wait_for_task(&job.id, tid, Duration::from_secs(5))
        .unwrap();
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(5))
            .unwrap()
    );

    let (mcp_path, has_docs) = seen_mcp
        .lock()
        .unwrap()
        .clone()
        .expect("worker should have received an ephemeral MCP config path");
    assert!(
        has_docs,
        "ephemeral MCP config should contain shared server"
    );
    assert!(
        !mcp_path.exists(),
        "ephemeral MCP config file must be deleted after worker ends"
    );

    let _ = state.cancel_job(&job.id).unwrap();
}

#[test]
fn hub_tool_definitions_and_event_serialization_contract() {
    let names: Vec<String> = hub_tool_definitions().into_iter().map(|d| d.name).collect();
    assert_eq!(
        names,
        vec![
            "assign_task",
            "wait_for_task",
            "task_status",
            "review_result",
            "merge_task",
            "report_blocked",
            "finish_job"
        ]
    );

    let ev = JobEvent::HubToolCalled {
        job_id: "j1".into(),
        tool: "assign_task".into(),
        summary: "ok".into(),
    };
    let json = serde_json::to_string(&ev).unwrap();
    assert!(json.contains(r#""kind":"hub_tool_called""#));
    assert!(json.contains(r#""jobId":"j1""#));
}

fn one_worker_job(state: &OrchestratorState, repo: &std::path::Path, provider: &str) -> String {
    let (sink, _events) = collect_sink();
    state
        .create_job(
            StartJobRequest {
                title: Some("Race".into()),
                goal: "Race".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "Builder".into(),
                    provider: provider.into(),
                    model: "m1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap()
        .id
}

#[test]
fn concurrent_assignments_never_share_a_worker() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_provider(
        "slow-mock",
        Arc::new(MockProvider {
            step_delay: Duration::from_millis(80),
        }),
    );
    let job_id = one_worker_job(&state, &repo, "slow-mock");

    let threads: Vec<_> = (0..8)
        .map(|i| {
            let state = state.clone();
            let job_id = job_id.clone();
            std::thread::spawn(move || {
                execute_hub_tool(
                    &state,
                    &job_id,
                    "assign_task",
                    json!({ "title": format!("T{i}"), "description": "one two three", "agentId": "w1" }),
                )
                .is_ok()
            })
        })
        .collect();
    let wins = threads
        .into_iter()
        .map(|t| t.join().unwrap())
        .filter(|ok| *ok)
        .count();
    assert_eq!(wins, 1, "exactly one assignment may reserve the worker");

    let job = state.cancel_job(&job_id).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(
        state
            .wait_for_job_idle(&job_id, Duration::from_secs(5))
            .unwrap()
    );
}

#[test]
fn failed_launch_releases_the_worker_and_stopped_workers_get_no_new_tasks() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    struct FailingLauncher;
    impl WorkerLauncher for FailingLauncher {
        fn launch(&self, _ctx: WorkerContext) -> Result<RunningTask, String> {
            Err("could not start the worker".into())
        }
    }
    state.register_launcher("failing", Arc::new(FailingLauncher));
    let job_id = one_worker_job(&state, &repo, "failing");

    let err = execute_hub_tool(
        &state,
        &job_id,
        "assign_task",
        json!({ "title": "T", "description": "d", "agentId": "w1" }),
    );
    assert!(err.is_err());
    let job = state.get_job(&job_id).unwrap();
    assert_eq!(
        job.tasks[0].status,
        TaskStatus::Failed,
        "task is not left Queued"
    );
    assert_eq!(job.agents[0].status, AgentStatus::Idle);
    let task_dir = tmp
        .path()
        .join("worktrees")
        .join("hub")
        .join(format!("job-{job_id}"))
        .join(&job.tasks[0].id);
    assert!(
        !task_dir.exists(),
        "task worktree is removed: {}",
        task_dir.display()
    );
    assert!(
        state
            .wait_for_job_idle(&job_id, Duration::from_millis(500))
            .unwrap()
    );

    // A worker the owner stopped is not picked again, by role or by id.
    let _ = state.cancel_agent(&job_id, "w1").unwrap();
    for args in [
        json!({ "title": "T2", "description": "d", "role": "Builder" }),
        json!({ "title": "T3", "description": "d", "agentId": "w1" }),
    ] {
        assert!(execute_hub_tool(&state, &job_id, "assign_task", args).is_err());
    }
}

#[test]
fn cancel_after_finish_keeps_the_finished_status() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    let job_id = one_worker_job(&state, &repo, "mock");
    let done = execute_hub_tool(
        &state,
        &job_id,
        "finish_job",
        json!({ "summary": "all good" }),
    );
    assert!(done.is_ok(), "{done:?}");
    let job = state.cancel_job(&job_id).unwrap();
    assert_eq!(job.status, JobStatus::Completed);
    assert!(
        execute_hub_tool(
            &state,
            &job_id,
            "assign_task",
            json!({ "title": "late", "description": "d" }),
        )
        .is_err()
    );
}

#[test]
fn a_reached_usage_limit_stops_the_whole_job() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_provider(
        "slow-mock",
        Arc::new(MockProvider {
            step_delay: Duration::from_millis(60),
        }),
    );
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let seen_ref = Arc::clone(&seen);
    state.set_usage_hook(Arc::new(move |u| {
        seen_ref
            .lock()
            .unwrap()
            .push((u.delta.provider.clone(), u.delta.model.clone()));
        crate::usage::LimitStatus::Exceeded {
            reason: "Token limit reached (10 / 5 tokens)".into(),
            percent_used: 200.0,
        }
    }));
    let job_id = one_worker_job(&state, &repo, "slow-mock");
    execute_hub_tool(
        &state,
        &job_id,
        "assign_task",
        json!({ "title": "T", "description": "one two three four five six", "agentId": "w1" }),
    )
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(15);
    let job = loop {
        let job = state.get_job(&job_id).unwrap();
        if job.status == JobStatus::Cancelled || Instant::now() > deadline {
            break job;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(
        job.error
            .as_deref()
            .unwrap_or("")
            .contains("Token limit reached"),
        "{:?}",
        job.error
    );
    // The task the limit cut off is cancelled, with the limit as its reason, and no task failed.
    assert_eq!(job.tasks[0].status, TaskStatus::Cancelled);
    assert!(
        job.tasks[0]
            .summary
            .as_deref()
            .unwrap_or("")
            .starts_with("Stopped: Token limit reached"),
        "{:?}",
        job.tasks[0].summary
    );
    assert!(job.tasks.iter().all(|t| t.status != TaskStatus::Failed));
    assert_eq!(seen.lock().unwrap()[0], ("slow-mock".into(), "m1".into()));
}

#[test]
fn the_80_percent_warning_is_sent_once() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.set_usage_hook(Arc::new(|_| crate::usage::LimitStatus::NearLimit {
        reason: "Approaching token limit (85%)".into(),
        percent_used: 85.0,
    }));
    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Warn".into()),
                goal: "Warn".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "Builder".into(),
                    provider: "mock".into(),
                    model: "m1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();
    let t = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "T", "description": "one two three four five", "agentId": "w1" }),
    )
    .unwrap();
    state
        .wait_for_task(&job.id, t["id"].as_str().unwrap(), Duration::from_secs(10))
        .unwrap();
    let warnings = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, JobEvent::LimitWarning { .. }))
        .count();
    assert_eq!(warnings, 1);
    let _ = state.cancel_job(&job.id);
}

struct ScriptedOrchestratorModel {
    turns: std::sync::atomic::AtomicUsize,
}

impl ScriptedOrchestratorModel {
    fn new() -> Self {
        Self {
            turns: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    fn last_tool_json(messages: &[HarnessMessage]) -> Option<serde_json::Value> {
        messages.iter().rev().find_map(|m| match m {
            HarnessMessage::Tool { content, .. } => serde_json::from_str(content).ok(),
            _ => None,
        })
    }
}

impl RawModel for ScriptedOrchestratorModel {
    fn model_name(&self) -> &str {
        "scripted-orch"
    }

    fn next_step(
        &self,
        messages: &[HarnessMessage],
        tools: &[ToolDefinition],
    ) -> Result<ModelStep, String> {
        assert_eq!(tools.len(), 7);
        let step = self.turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let step_usage = Some(Usage {
            input_tokens: 100,
            output_tokens: 40,
            cache_read_tokens: 10,
            cache_write_tokens: 0,
        });
        match step {
            0 => Ok(ModelStep::ToolCalls {
                text: Some("Assigning task to worker.".into()),
                calls: vec![ToolCall {
                    id: "c1".into(),
                    name: "assign_task".into(),
                    arguments: json!({
                        "title": "Create worker-a output",
                        "description": "Write worker-a.txt",
                        "agentId": "worker-a"
                    }),
                }],
                usage: step_usage,
                provider_content: None,
            }),
            1 => {
                let task_id = Self::last_tool_json(messages)
                    .and_then(|v| v["id"].as_str().map(str::to_string))
                    .expect("assign_task result should contain task id");
                Ok(ModelStep::ToolCalls {
                    text: None,
                    calls: vec![ToolCall {
                        id: "c2".into(),
                        name: "wait_for_task".into(),
                        arguments: json!({ "taskId": task_id, "timeoutSeconds": 30 }),
                    }],
                    usage: step_usage,
                    provider_content: None,
                })
            }
            2 => {
                let task_id = Self::last_tool_json(messages)
                    .and_then(|v| v["id"].as_str().map(str::to_string))
                    .expect("wait_for_task result should contain task id");
                Ok(ModelStep::ToolCalls {
                    text: None,
                    calls: vec![ToolCall {
                        id: "c3".into(),
                        name: "review_result".into(),
                        arguments: json!({ "taskId": task_id, "approve": true }),
                    }],
                    usage: step_usage,
                    provider_content: None,
                })
            }
            3 => {
                let task_id = Self::last_tool_json(messages)
                    .and_then(|v| v["task"]["id"].as_str().map(str::to_string))
                    .expect("review_result should contain task.id");
                Ok(ModelStep::ToolCalls {
                    text: None,
                    calls: vec![ToolCall {
                        id: "c4".into(),
                        name: "merge_task".into(),
                        arguments: json!({ "taskId": task_id }),
                    }],
                    usage: step_usage,
                    provider_content: None,
                })
            }
            4 => Ok(ModelStep::ToolCalls {
                text: Some("All merged, finishing job.".into()),
                calls: vec![ToolCall {
                    id: "c5".into(),
                    name: "finish_job".into(),
                    arguments: json!({ "summary": "Scripted orchestrator merged worker-a.txt." }),
                }],
                usage: step_usage,
                provider_content: None,
            }),
            other => Err(format!("unexpected extra turn {other}")),
        }
    }
}

type BackendFactory =
    Box<dyn Fn(&OrchestratorContext) -> Result<OrchestratorBackend, String> + Send + Sync>;

struct ScriptedLauncher {
    factory: BackendFactory,
}

impl OrchestratorLauncher for ScriptedLauncher {
    fn build(&self, ctx: &OrchestratorContext) -> Result<OrchestratorBackend, String> {
        (self.factory)(ctx)
    }
}

/// A worker that leaves its new file uncommitted: the lead sees it in the diff at once (T-138).
#[test]
fn a_finished_workers_uncommitted_files_are_committed_before_the_lead_looks() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_launcher(
        "mock-wt",
        Arc::new(WorktreeMockLauncher {
            mock: MockProvider {
                step_delay: Duration::from_millis(5),
            },
        }),
    );
    let (sink, _events) = collect_sink();
    let request: StartJobRequest = serde_json::from_value(json!({
        "goal": "One file",
        "repoPath": repo.to_string_lossy(),
        "workers": [{ "id": "worker-a", "role": "Backend", "provider": "mock-wt", "model": "m" }],
        "autoRun": false,
        "review": false,
        "qa": false,
    }))
    .unwrap();
    let job = state.create_job(request, sink).unwrap();
    let task = execute_hub_tool(
        &state,
        &job.id,
        "assign_task",
        json!({ "title": "Add a file", "description": "x", "agentId": "worker-a" }),
    )
    .unwrap();
    let id = state.get_job(&job.id).unwrap().tasks[0].id.clone();
    let done = state
        .wait_for_task(&job.id, &id, Duration::from_secs(20))
        .unwrap();
    assert_eq!(done.status, TaskStatus::Review, "{task}");
    let seen = execute_hub_tool(&state, &job.id, "review_result", json!({ "taskId": id })).unwrap();
    let diff = seen["diff"].to_string();
    assert!(
        diff.contains("worker-a.txt") && diff.contains("completed"),
        "{diff}"
    );
    assert!(diff.contains("\"hasUncommitted\":false"), "{diff}");
    state.cancel_job(&job.id).unwrap();
}

#[test]
fn raw_model_orchestrator_runs_full_hub_tool_flow_and_records_usage() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_launcher(
        "mock-wt",
        Arc::new(WorktreeMockLauncher {
            mock: MockProvider {
                step_delay: Duration::from_millis(5),
            },
        }),
    );
    state.set_orchestrator_launcher(Arc::new(ScriptedLauncher {
        factory: Box::new(|_| {
            Ok(OrchestratorBackend::RawModel(Arc::new(
                ScriptedOrchestratorModel::new(),
            )))
        }),
    }));

    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("LLM Orchestrator".into()),
                goal: "Delegate and merge worker-a".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: Some("anthropicApi".into()),
                orchestrator_model: Some("scripted-orch".into()),
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "worker-a".into(),
                    role: "Backend".into(),
                    provider: "mock-wt".into(),
                    model: "mock-1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(true),
                chat_id: Some("chat-42".into()),
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    assert_eq!(job.chat_id.as_deref(), Some("chat-42"));
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(10))
            .unwrap()
    );

    let done = state.get_job(&job.id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert_eq!(done.chat_id.as_deref(), Some("chat-42"));
    assert_eq!(done.tasks.len(), 1);
    assert_eq!(done.tasks[0].status, TaskStatus::Done);
    assert_eq!(
        done.summary.as_deref(),
        Some("Scripted orchestrator merged worker-a.txt.")
    );

    // Merged file is on `hub/job-<id>`.
    let merged = run_git_ok(
        &repo,
        ["show", &format!("{}:worker-a.txt", done.job_branch)],
    )
    .unwrap();
    assert!(merged.contains("Backend"));

    // Orchestrator's 5 turns (5 * 140 = 700 tokens) are included on top of worker usage.
    let worker_total: u64 = done.tasks.iter().map(|t| t.usage.total()).sum();
    assert_eq!(done.total_usage.total(), worker_total + 5 * 140);

    let emitted = events.lock().unwrap();
    assert!(emitted.iter().any(|e| matches!(
        e,
        JobEvent::UsageUpdated { agent_id, task_id: None, .. } if agent_id == "orchestrator"
    )));
    assert!(emitted.iter().any(|e| matches!(
        e,
        JobEvent::AgentLog { agent_id, event: ProviderEvent::Done { .. }, .. } if agent_id == "orchestrator"
    )));
}

#[test]
fn raw_model_orchestrator_stops_cleanly_on_mid_run_cancel() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);

    // Worker stays running until cancelled.
    struct BlockingWorker;
    impl WorkerLauncher for BlockingWorker {
        fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
            let (tx, rx) = std::sync::mpsc::channel();
            let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let f2 = Arc::clone(&flag);
            let cancel = ctx.cancel.clone();
            std::thread::spawn(move || {
                let _ = tx.send(ProviderEvent::Started {
                    model: "block".into(),
                    session_id: String::new(),
                });
                while !f2.load(std::sync::atomic::Ordering::SeqCst) && !cancel.is_cancelled() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                let _ = tx.send(ProviderEvent::Cancelled);
            });
            Ok(RunningTask::new(
                rx,
                Box::new(move || flag.store(true, std::sync::atomic::Ordering::SeqCst)),
            ))
        }
    }
    state.register_launcher("blocking", Arc::new(BlockingWorker));

    struct WaitThenCancelModel {
        step: std::sync::atomic::AtomicUsize,
    }
    impl RawModel for WaitThenCancelModel {
        fn model_name(&self) -> &str {
            "wait-model"
        }
        fn next_step(
            &self,
            _messages: &[HarnessMessage],
            _tools: &[ToolDefinition],
        ) -> Result<ModelStep, String> {
            match self.step.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                0 => Ok(ModelStep::ToolCalls {
                    text: None,
                    calls: vec![ToolCall {
                        id: "c1".into(),
                        name: "assign_task".into(),
                        arguments: json!({
                            "title": "Blocked task",
                            "description": "Wait forever until cancelled",
                            "agentId": "worker-a"
                        }),
                    }],
                    usage: None,
                    provider_content: None,
                }),
                1 => Ok(ModelStep::ToolCalls {
                    text: None,
                    calls: vec![ToolCall {
                        id: "c2".into(),
                        name: "wait_for_task".into(),
                        arguments: json!({ "taskId": "task-1", "timeoutSeconds": 600 }),
                    }],
                    usage: None,
                    provider_content: None,
                }),
                _ => Err("should not reach turn 2 after cancel".into()),
            }
        }
    }

    state.set_orchestrator_launcher(Arc::new(ScriptedLauncher {
        factory: Box::new(|_| {
            Ok(OrchestratorBackend::RawModel(Arc::new(
                WaitThenCancelModel {
                    step: std::sync::atomic::AtomicUsize::new(0),
                },
            )))
        }),
    }));

    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Mid-run cancel".into()),
                goal: "Cancel while orchestrator waits on task".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: Some("anthropicApi".into()),
                orchestrator_model: Some("wait-model".into()),
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "worker-a".into(),
                    role: "Worker".into(),
                    provider: "blocking".into(),
                    model: "block".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(true),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    // Wait until the orchestrator enters wait_for_task (ToolUse for wait_for_task emitted).
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let waiting = events.lock().unwrap().iter().any(|e| {
            matches!(
                e,
                JobEvent::AgentLog {
                    agent_id,
                    event: ProviderEvent::ToolUse { tool, .. },
                    ..
                } if agent_id == "orchestrator" && tool == "wait_for_task"
            )
        });
        if waiting {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "orchestrator never called wait_for_task"
        );
        std::thread::sleep(Duration::from_millis(20));
    }

    let t0 = Instant::now();
    let cancelled = state.cancel_job(&job.id).unwrap();
    assert!(
        t0.elapsed() < Duration::from_secs(5),
        "cancel_job blocked on wait_for_task"
    );
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(2))
            .unwrap()
    );
}

#[test]
fn orchestrator_build_failure_emits_failed_log_and_marks_job_failed() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    super::launchers::register_real_providers(
        &state,
        Roots::new(tmp.path().join("home")),
        Arc::new(crate::providers::credentials::MemoryCredentialStore::new()),
        Arc::new(super::launchers::WorkerSettings::default),
        None,
    );

    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Unsupported orchestrator".into()),
                goal: "Fail cleanly".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: Some("codex".into()),
                orchestrator_model: Some("gpt-5-codex".into()),
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "Builder".into(),
                    provider: "mock".into(),
                    model: "mock-1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(true),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(5))
            .unwrap()
    );
    let failed = state.get_job(&job.id).unwrap();
    assert_eq!(failed.status, JobStatus::Failed);
    assert!(
        failed
            .error
            .as_deref()
            .unwrap_or("")
            .contains("not supported as an orchestrator")
    );
    let emitted = events.lock().unwrap();
    assert!(emitted.iter().any(|e| matches!(
        e,
        JobEvent::AgentLog {
            agent_id,
            event: ProviderEvent::Failed { error },
            ..
        } if agent_id == "orchestrator" && error.contains("not supported as an orchestrator")
    )));
}

#[test]
fn raw_model_orchestrator_returning_final_without_finish_job_still_finalizes() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);

    struct FinalOnlyModel;
    impl RawModel for FinalOnlyModel {
        fn model_name(&self) -> &str {
            "final-only"
        }
        fn next_step(
            &self,
            _messages: &[HarnessMessage],
            _tools: &[ToolDefinition],
        ) -> Result<ModelStep, String> {
            Ok(ModelStep::Final {
                response: "Done without calling finish_job.".into(),
                usage: None,
            })
        }
    }

    state.set_orchestrator_launcher(Arc::new(ScriptedLauncher {
        factory: Box::new(|_| Ok(OrchestratorBackend::RawModel(Arc::new(FinalOnlyModel)))),
    }));

    let (sink, _events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Final only".into()),
                goal: "Check auto-finalize".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: Some("ollama".into()),
                orchestrator_model: Some("final-only".into()),
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "Builder".into(),
                    provider: "mock".into(),
                    model: "mock-1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(true),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();

    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(5))
            .unwrap()
    );
    let done = state.get_job(&job.id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert_eq!(
        done.summary.as_deref(),
        Some("Done without calling finish_job.")
    );
}

#[test]
fn a_crashed_orchestrator_ends_its_job_with_the_reason() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.set_orchestrator_launcher(Arc::new(ScriptedLauncher {
        factory: Box::new(|_| panic!("test: the orchestrator's thread crashes")),
    }));
    let request = StartJobRequest {
        goal: "Crash".into(),
        repo_path: repo.to_string_lossy().into_owned(),
        orchestrator_provider: Some("ollama".into()),
        orchestrator_model: Some("m".into()),
        workers: vec![WorkerSpec {
            id: "w1".into(),
            role: "Builder".into(),
            provider: "mock".into(),
            model: "mock-1".into(),
            effort: None,
            harness: None,
            tool: None,
            role_kind: None,
        }],
        ..Default::default()
    };
    let job = state.create_job(request, collect_sink().0).unwrap();
    assert!(
        state
            .wait_for_job_idle(&job.id, Duration::from_secs(10))
            .unwrap()
    );
    let done = state.get_job(&job.id).unwrap();
    assert_eq!(done.status, JobStatus::Failed);
    assert!(done.error.unwrap().contains("problem"));
}

// ---- Blocked state (T-090) ----

/// A worker that stays alive until the test lets it finish or the job cancels it.
struct HoldLauncher {
    held: Arc<Mutex<Option<std::sync::mpsc::Sender<ProviderEvent>>>>,
}

impl WorkerLauncher for HoldLauncher {
    fn launch(&self, _ctx: WorkerContext) -> Result<RunningTask, String> {
        let (tx, rx) = std::sync::mpsc::channel();
        *self.held.lock().unwrap() = Some(tx);
        let held = Arc::clone(&self.held);
        Ok(RunningTask::new(
            rx,
            Box::new(move || {
                held.lock().unwrap().take();
            }),
        ))
    }
}

struct HeldJob {
    state: OrchestratorState,
    job_id: String,
    task_id: String,
    events: Arc<Mutex<Vec<JobEvent>>>,
    held: Arc<Mutex<Option<std::sync::mpsc::Sender<ProviderEvent>>>>,
}

impl HeldJob {
    fn job(&self) -> super::model::Job {
        self.state.get_job(&self.job_id).unwrap()
    }

    fn task_status(&self) -> TaskStatus {
        self.job().tasks[0].status
    }

    /// How many `JobUpdated` and `TaskUpdated` events were sent so far.
    fn update_events(&self) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    JobEvent::JobUpdated { .. } | JobEvent::TaskUpdated { .. }
                )
            })
            .count()
    }

    /// The saved snapshot of the job, as the next start would read it.
    fn saved(&self, tmp: &TempDir) -> super::model::Job {
        let path = tmp
            .path()
            .join("data")
            .join("jobs")
            .join(format!("{}.json", self.job_id));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }
}

/// A job with one worker whose task is running and stays running.
fn held_job(tmp: &TempDir, repo: &std::path::Path) -> HeldJob {
    held_job_as(tmp, repo, "Builder", None, true)
}

/// `held_job` with the worker's role (and role kind), e.g. a QA worker. Without `assign` the
/// job has no task yet and `task_id` is empty.
fn held_job_as(
    tmp: &TempDir,
    repo: &std::path::Path,
    role: &str,
    role_kind: Option<crate::store::RoleKind>,
    assign: bool,
) -> HeldJob {
    let state = make_state(tmp);
    let held = Arc::new(Mutex::new(None));
    state.register_launcher(
        "hold",
        Arc::new(HoldLauncher {
            held: Arc::clone(&held),
        }),
    );
    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Held".into()),
                goal: "Hold a worker".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: role.into(),
                    provider: "hold".into(),
                    model: "m1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind,
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();
    let task_id = if assign {
        let task = execute_hub_tool(
            &state,
            &job.id,
            "assign_task",
            json!({ "title": "Task", "description": "Do it", "agentId": "w1" }),
        )
        .unwrap();
        task["id"].as_str().unwrap().to_string()
    } else {
        String::new()
    };
    HeldJob {
        state,
        job_id: job.id,
        task_id,
        events,
        held,
    }
}

#[test]
fn set_and_clear_blocked_move_the_task_and_job_send_events_and_persist() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    assert_eq!(h.task_status(), TaskStatus::Running);

    h.state
        .set_blocked(
            &h.job_id,
            Some(&h.task_id),
            BlockKind::Stuck,
            "Needs a decision",
        )
        .unwrap();
    let job = h.job();
    assert_eq!(job.status, JobStatus::Blocked);
    assert_eq!(job.tasks[0].status, TaskStatus::Blocked);
    let why = job.blocked.as_ref().unwrap();
    assert_eq!(
        (why.kind, why.reason.as_str()),
        (BlockKind::Stuck, "Needs a decision")
    );
    assert_eq!(job.tasks[0].blocked.as_ref(), Some(why));
    // The events carry the new state, and the snapshot on disk has it.
    let events = h.events.lock().unwrap().clone();
    assert!(events.iter().any(|e| matches!(e,
        JobEvent::TaskUpdated { task, .. } if task.status == TaskStatus::Blocked && task.blocked.is_some())));
    assert!(events.iter().any(|e| matches!(e,
        JobEvent::JobUpdated { status: JobStatus::Blocked, blocked: Some(b), .. } if b.reason == "Needs a decision")));
    assert_eq!(h.saved(&tmp), job);
    assert_eq!(h.state.active_job_count(), 1);

    // Setting the same block again changes nothing and sends nothing.
    let sent = h.update_events();
    h.state
        .set_blocked(
            &h.job_id,
            Some(&h.task_id),
            BlockKind::Stuck,
            "Needs a decision",
        )
        .unwrap();
    assert_eq!(h.update_events(), sent);
    assert_eq!(h.job(), job);

    // Clearing goes back to running, also twice.
    h.state.clear_blocked(&h.job_id, Some(&h.task_id)).unwrap();
    let job = h.job();
    assert_eq!(job.status, JobStatus::Running);
    assert_eq!(job.tasks[0].status, TaskStatus::Running);
    assert!(job.blocked.is_none() && job.tasks[0].blocked.is_none());
    assert_eq!(h.saved(&tmp), job);
    let sent = h.update_events();
    h.state.clear_blocked(&h.job_id, Some(&h.task_id)).unwrap();
    assert_eq!(h.update_events(), sent);

    // A block on the job itself works too, and a task that does not exist is an error.
    h.state
        .set_blocked(
            &h.job_id,
            None,
            BlockKind::ReviewCap,
            "3 review rounds used",
        )
        .unwrap();
    assert_eq!(h.job().status, JobStatus::Blocked);
    assert_eq!(h.task_status(), TaskStatus::Running);
    h.state.clear_blocked(&h.job_id, None).unwrap();
    assert_eq!(h.job().status, JobStatus::Running);
    assert!(
        h.state
            .set_blocked(&h.job_id, Some("task-99"), BlockKind::Other, "x")
            .is_err()
    );

    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn a_finished_job_is_never_blocked_and_cancelling_lifts_a_block() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(&h.job_id, Some(&h.task_id), BlockKind::Other, "Waiting")
        .unwrap();
    let cancelled = h.state.cancel_job(&h.job_id).unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(cancelled.blocked.is_none());
    assert!(
        cancelled
            .tasks
            .iter()
            .all(|t| t.blocked.is_none() && t.status == TaskStatus::Cancelled)
    );

    let sent = h.update_events();
    h.state
        .set_blocked(&h.job_id, Some(&h.task_id), BlockKind::Other, "Too late")
        .unwrap();
    h.state
        .set_blocked(&h.job_id, None, BlockKind::Other, "Too late")
        .unwrap();
    assert_eq!(h.job().status, JobStatus::Cancelled);
    assert!(h.job().blocked.is_none());
    assert_eq!(h.update_events(), sent);
}

#[test]
fn a_worker_that_finishes_while_blocked_ends_the_block() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(&h.job_id, Some(&h.task_id), BlockKind::Stuck, "Stuck")
        .unwrap();
    let tx = h.held.lock().unwrap().take().unwrap();
    tx.send(ProviderEvent::Done {
        response: "done".into(),
    })
    .unwrap();
    drop(tx);
    assert!(
        h.state
            .wait_for_job_idle(&h.job_id, Duration::from_secs(5))
            .unwrap()
    );
    let job = h.job();
    assert_eq!(job.tasks[0].status, TaskStatus::Review);
    assert!(job.tasks[0].blocked.is_none());
    assert_eq!(job.status, JobStatus::Running);
    assert!(job.blocked.is_none());
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn report_blocked_blocks_the_task_as_stuck_and_needs_a_known_task() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    let out = execute_hub_tool(
        &h.state,
        &h.job_id,
        "report_blocked",
        json!({ "taskId": h.task_id, "reason": "The build fails\non a missing key sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789" }),
    )
    .unwrap();
    assert_eq!(out["blocked"], json!(true));
    let job = h.job();
    assert_eq!(job.status, JobStatus::Blocked);
    let why = job.tasks[0].blocked.as_ref().unwrap();
    assert_eq!(why.kind, BlockKind::Stuck);
    assert!(why.reason.starts_with("The build fails on a missing key"));
    assert!(!why.reason.contains("abcdefghijklmnop"));
    assert!(h.events.lock().unwrap().iter().any(|e| matches!(e,
        JobEvent::HubToolCalled { tool, .. } if tool == "report_blocked")));

    for bad in [
        json!({ "taskId": "task-99", "reason": "x" }),
        json!({ "taskId": h.task_id, "reason": "  " }),
        json!({ "taskId": h.task_id }),
    ] {
        assert!(execute_hub_tool(&h.state, &h.job_id, "report_blocked", bad).is_err());
    }
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn a_pending_worker_approval_blocks_the_job_until_it_is_answered() {
    use crate::approvals::{Answer, ApprovalSource, Broker, Timeouts};
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);

    let state = h.state.clone();
    let broker = Broker::new(
        Arc::new(move |event| super::blocked::sync_with_approval(&state, &event)),
        Arc::new(|| Timeouts::from_minutes(Some(10))),
    );
    let session = broker
        .open_session(
            ApprovalSource::Job {
                job_id: h.job_id.clone(),
                task_id: h.task_id.clone(),
                agent_id: "w1".into(),
                role: "Builder".into(),
                provider: "claudeCode".into(),
                model: "sonnet".into(),
            },
            repo.clone(),
        )
        .unwrap();

    let first = broker.request(
        &session.id,
        "Bash",
        json!({ "command": "git push origin main" }),
    );
    let second = broker.request(
        &session.id,
        "Write",
        json!({ "file_path": "src/a.rs", "content": "x" }),
    );
    let job = h.job();
    assert_eq!(job.status, JobStatus::Blocked);
    assert_eq!(job.tasks[0].status, TaskStatus::Blocked);
    let why = job.tasks[0].blocked.as_ref().unwrap();
    assert_eq!(why.kind, BlockKind::Approval);
    assert!(
        why.reason.contains("Wants to change a file"),
        "{}",
        why.reason
    );
    assert_eq!(h.saved(&tmp).status, JobStatus::Blocked);
    // `wait_for_task` keeps waiting for a task held by an approval.
    assert!(
        h.state
            .wait_for_task(&h.job_id, &h.task_id, Duration::from_millis(150))
            .is_err()
    );

    // One answer is not enough while the other request waits.
    let pending = broker.pending();
    assert_eq!(pending.len(), 2);
    broker.answer(&pending[1].id, Answer::AllowOnce).unwrap();
    let job = h.job();
    assert_eq!(job.status, JobStatus::Blocked);
    assert!(
        job.tasks[0]
            .blocked
            .as_ref()
            .unwrap()
            .reason
            .contains("run a command")
    );
    broker
        .answer(&pending[0].id, Answer::Deny { reason: None })
        .unwrap();
    let job = h.job();
    assert_eq!(job.status, JobStatus::Running);
    assert_eq!(job.tasks[0].status, TaskStatus::Running);
    assert!(job.blocked.is_none());

    // A request the run drops (Stop, end of run) lifts the block as well.
    let third = broker.request(&session.id, "Bash", json!({ "command": "ls" }));
    assert_eq!(h.job().status, JobStatus::Blocked);
    broker.cancel_session(&session.id);
    assert_eq!(h.job().status, JobStatus::Running);
    drop((first, second, third));
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn a_chat_approval_blocks_no_job() {
    use crate::approvals::{ApprovalSource, Broker, Timeouts};
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    let state = h.state.clone();
    let broker = Broker::new(
        Arc::new(move |event| super::blocked::sync_with_approval(&state, &event)),
        Arc::new(|| Timeouts::from_minutes(Some(10))),
    );
    let session = broker
        .open_session(
            ApprovalSource::Chat {
                chat_id: Some("c1".into()),
                model: None,
            },
            repo.clone(),
        )
        .unwrap();
    let waiter = broker.request(&session.id, "Bash", json!({ "command": "ls" }));
    assert_eq!(broker.pending().len(), 1);
    assert_eq!(h.job().status, JobStatus::Running);
    drop(waiter);
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn a_blocked_job_comes_back_blocked_after_a_restart_and_can_be_cancelled() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(
            &h.job_id,
            Some(&h.task_id),
            BlockKind::Stuck,
            "Needs a decision",
        )
        .unwrap();
    let job_id = h.job_id.clone();
    // The hub closes: nothing is cancelled. The test keeps the worker's channel open so the
    // old session's worker thread does not rewrite the snapshot behind the new one's back.
    let HeldJob { state, held, .. } = h;
    drop(state);

    let reopened = make_state(&tmp);
    let back = reopened.get_job(&job_id).unwrap();
    assert_eq!(back.status, JobStatus::Blocked);
    let why = back.blocked.as_ref().unwrap();
    assert!(why.reason.starts_with("Needs a decision"));
    assert!(why.reason.ends_with(super::history::BLOCKED_RESTART_NOTE));
    assert_eq!(back.tasks[0].status, TaskStatus::Blocked);
    assert!(
        back.agents
            .iter()
            .all(|a| a.status == AgentStatus::Cancelled)
    );
    assert_eq!(reopened.list_jobs().len(), 1);

    // The owner cancels it: it ends, keeps nothing blocked, and stays that way next start.
    let cancelled = reopened.cancel_job(&job_id).unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(cancelled.blocked.is_none());
    assert_eq!(cancelled.tasks[0].status, TaskStatus::Cancelled);
    drop(reopened);
    let again = make_state(&tmp).get_job(&job_id).unwrap();
    assert_eq!(again.status, JobStatus::Cancelled);
    assert!(again.blocked.is_none());
    drop(held);
}

// ---- Take over and hand back (T-094) ----

/// A worker that is a real process (`ping`, one line a second), so its task can be held.
#[cfg(windows)]
struct PingLauncher;

#[cfg(windows)]
impl WorkerLauncher for PingLauncher {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let cmd = CliCommand {
            program: "cmd.exe".into(),
            args: vec!["/c".into(), "ping -n 60 127.0.0.1".into()],
            cwd: ctx.worktree_path,
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };
        let parser: process::LineParser = Box::new(|line| {
            vec![ProviderEvent::TextDelta {
                text: line.to_string(),
            }]
        });
        process::start(cmd, parser, Limits::default()).map_err(|e| e.to_string())
    }
}

/// A job with one worker on `provider` and one running task; returns the job and task ids.
fn job_with_worker(
    state: &OrchestratorState,
    provider: &str,
    repo: &std::path::Path,
) -> (String, String) {
    let (sink, _events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Take over".into()),
                goal: "Hold a worker".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "Builder".into(),
                    provider: provider.into(),
                    model: "m1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    role_kind: None,
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();
    let task = execute_hub_tool(
        state,
        &job.id,
        "assign_task",
        json!({ "title": "Task", "description": "Do it", "agentId": "w1" }),
    )
    .unwrap();
    (job.id, task["id"].as_str().unwrap().to_string())
}

#[test]
fn an_agent_inside_the_app_cannot_be_held_and_says_why() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    assert_eq!(h.task_status(), TaskStatus::Running);
    assert!(!h.job().tasks[0].takeoverable);

    let err = h.state.take_over(&h.job_id, &h.task_id).unwrap_err();
    assert_eq!(
        err,
        "This agent runs inside the app, so there is no separate process to hold. \
         Its output is shown read-only."
    );
    assert!(!h.job().tasks[0].held);

    // Handing back what was never held is fine, and sends nothing new.
    let task = h.state.hand_back(&h.job_id, &h.task_id).unwrap();
    assert!(!task.held);
    assert!(h.state.hand_back(&h.job_id, "no-such-task").is_err());
    assert!(h.state.take_over(&h.job_id, "no-such-task").is_err());
}

#[test]
fn a_task_that_is_not_running_cannot_be_held() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    // The worker's stream ends without a result: the task fails.
    h.held.lock().unwrap().take();
    let deadline = Instant::now() + Duration::from_secs(10);
    while h.task_status() == TaskStatus::Running {
        assert!(Instant::now() < deadline, "the task never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    let err = h.state.take_over(&h.job_id, &h.task_id).unwrap_err();
    assert_eq!(
        err,
        "This task is not running, so there is nothing to hold."
    );
    assert!(!h.state.hand_back(&h.job_id, &h.task_id).unwrap().held);
}

#[cfg(windows)]
#[test]
fn taking_over_holds_the_process_and_handing_back_lets_it_go_on() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_launcher("ping", Arc::new(PingLauncher));
    let (job_id, task_id) = job_with_worker(&state, "ping", &repo);
    let task = || state.get_job(&job_id).unwrap().tasks[0].clone();
    assert!(task().takeoverable && !task().held);

    let held = state.take_over(&job_id, &task_id).unwrap();
    assert!(held.held && held.takeoverable);
    assert!(task().held);
    assert_eq!(
        state.take_over(&job_id, &task_id).unwrap_err(),
        "You already hold this agent."
    );

    // Handing back twice: the second changes nothing.
    assert!(!state.hand_back(&job_id, &task_id).unwrap().held);
    assert!(!task().held);
    assert!(!state.hand_back(&job_id, &task_id).unwrap().held);

    // Cancelling works while held, and the flag clears when the task ends.
    state.take_over(&job_id, &task_id).unwrap();
    state.cancel_agent(&job_id, "w1").unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while task().status == TaskStatus::Running {
        assert!(Instant::now() < deadline, "the held task never ended");
        std::thread::sleep(Duration::from_millis(20));
    }
    let ended = task();
    assert_eq!(ended.status, TaskStatus::Cancelled);
    assert!(!ended.held && !ended.takeoverable);
    assert!(state.take_over(&job_id, &task_id).is_err());
}

#[cfg(windows)]
#[test]
fn cancelling_the_job_clears_a_held_task() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_launcher("ping", Arc::new(PingLauncher));
    let (job_id, task_id) = job_with_worker(&state, "ping", &repo);
    state.take_over(&job_id, &task_id).unwrap();

    let job = state.cancel_job(&job_id).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert!(!job.tasks[0].held && !job.tasks[0].takeoverable);
}

// ---- A blocked task stalls nothing silently, and the owner can resume it ----

/// A worker whose run is a fixed list of events; it records what it was launched with.
struct ScriptedWorker {
    seen: Arc<Mutex<Vec<WorkerContext>>>,
    script: Arc<Mutex<Vec<ProviderEvent>>>,
}

impl WorkerLauncher for ScriptedWorker {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        self.seen.lock().unwrap().push(ctx);
        let (tx, rx) = std::sync::mpsc::channel();
        for event in self.script.lock().unwrap().iter() {
            tx.send(event.clone()).unwrap();
        }
        Ok(RunningTask::new(rx, Box::new(|| {})))
    }
}

/// What the owner's job looked like: a QA-style worker refused every command.
fn refused_script() -> Vec<ProviderEvent> {
    let refused = |detail: &str| ProviderEvent::Refused {
        tool: "Bash".into(),
        detail: detail.into(),
    };
    vec![
        refused("npm test"),
        refused("cargo build"),
        refused("curl -H sk-ant-api03-abcdefghijklmnopqrstuvwxyz0123456789 x"),
        refused("cargo test --all"),
        ProviderEvent::Done {
            response: "I could not run the checks.".into(),
        },
    ]
}

fn clean_script() -> Vec<ProviderEvent> {
    vec![ProviderEvent::Done {
        response: "All checks pass.".into(),
    }]
}

struct PermRig {
    state: OrchestratorState,
    job_id: String,
    task_id: String,
    seen: Arc<Mutex<Vec<WorkerContext>>>,
    script: Arc<Mutex<Vec<ProviderEvent>>>,
    mode: Arc<Mutex<crate::providers::PermissionMode>>,
    events: Arc<Mutex<Vec<JobEvent>>>,
}

impl PermRig {
    fn job(&self) -> super::model::Job {
        self.state.get_job(&self.job_id).unwrap()
    }

    fn task(&self, id: &str) -> super::model::Task {
        self.job().tasks.into_iter().find(|t| t.id == id).unwrap()
    }

    fn idle(&self) {
        assert!(
            self.state
                .wait_for_job_idle(&self.job_id, Duration::from_secs(10))
                .unwrap(),
            "the worker never ended"
        );
    }

    fn set_script(&self, script: Vec<ProviderEvent>) {
        *self.script.lock().unwrap() = script;
    }
}

/// A job with one QA worker whose first task ran `script` under `mode` (no source when `None`).
fn permission_rig(
    tmp: &TempDir,
    repo: &std::path::Path,
    mode: Option<crate::providers::PermissionMode>,
    script: Vec<ProviderEvent>,
) -> PermRig {
    permission_rig_kind(tmp, repo, mode, script, crate::store::RoleKind::Writer)
}

/// `permission_rig` with the worker's role kind chosen.
fn permission_rig_kind(
    tmp: &TempDir,
    repo: &std::path::Path,
    mode: Option<crate::providers::PermissionMode>,
    script: Vec<ProviderEvent>,
    kind: crate::store::RoleKind,
) -> PermRig {
    use crate::providers::PermissionMode;
    let state = make_state(tmp);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let script = Arc::new(Mutex::new(script));
    state.register_launcher(
        "scripted",
        Arc::new(ScriptedWorker {
            seen: Arc::clone(&seen),
            script: Arc::clone(&script),
        }),
    );
    let mode_cell = Arc::new(Mutex::new(mode.unwrap_or(PermissionMode::AcceptEdits)));
    if mode.is_some() {
        let source = Arc::clone(&mode_cell);
        state.set_permission_source(Arc::new(move || *source.lock().unwrap()));
    }
    let (sink, events) = collect_sink();
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Check the build".into()),
                goal: "Run the checks".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                roster_name: None,
                orchestrator_provider: None,
                orchestrator_model: None,
                orchestrator_effort: None,
                workers: vec![WorkerSpec {
                    id: "w1".into(),
                    role: "QA".into(),
                    provider: "scripted".into(),
                    model: "m1".into(),
                    effort: None,
                    harness: None,
                    tool: None,
                    // The label says QA, but this rig's worker writes: only writers can be
                    // given full access, and reviewer or QA workers are always read-only.
                    role_kind: Some(kind),
                }],
                auto_run: Some(false),
                chat_id: None,
                review: Some(false),
                qa: Some(false),
            },
            sink,
        )
        .unwrap();
    let task = state
        .assign_task(
            &job.id,
            super::tools::AssignTaskInput {
                title: "Run the checks".into(),
                description: "Run npm test and cargo build".into(),
                agent_id: Some("w1".into()),
                ..Default::default()
            },
        )
        .unwrap();
    let rig = PermRig {
        state,
        job_id: job.id,
        task_id: task.id,
        seen,
        script,
        mode: mode_cell,
        events,
    };
    rig.idle();
    rig
}

#[test]
fn refused_steps_block_the_task_as_permission_and_nothing_can_finish_the_job() {
    use crate::providers::PermissionMode;
    let (tmp, repo) = init_temp_repo();
    let rig = permission_rig(
        &tmp,
        &repo,
        Some(PermissionMode::AcceptEdits),
        refused_script(),
    );

    // The same run as the owner's: refused steps, then Done. Blocked, not Review, not Completed.
    let job = rig.job();
    assert_eq!(job.status, JobStatus::Blocked);
    let task = rig.task(&rig.task_id);
    assert_eq!(task.status, TaskStatus::Blocked);
    let why = task.blocked.as_ref().unwrap();
    assert_eq!(why.kind, BlockKind::Permission);
    assert!(why.reason.contains("File edits"), "{}", why.reason);
    assert!(why.reason.contains("Build-job workers"), "{}", why.reason);
    assert!(why.reason.starts_with("4 steps refused"), "{}", why.reason);
    assert!(why.reason.contains("npm test"));
    // Only a few examples are named, and no secret ever is.
    assert!(!why.reason.contains("cargo test --all"));
    assert!(!why.reason.contains("abcdefghijklmnop"), "{}", why.reason);
    assert_eq!(job.blocked.as_ref(), Some(why));
    let events = rig.events.lock().unwrap().clone();
    assert!(events.iter().any(|e| matches!(e,
        JobEvent::TaskUpdated { task, .. }
            if task.status == TaskStatus::Blocked
                && task.blocked.as_ref().is_some_and(|b| b.kind == BlockKind::Permission))));
    assert!(events.iter().any(|e| matches!(e,
        JobEvent::JobUpdated { status: JobStatus::Blocked, blocked: Some(b), .. }
            if b.kind == BlockKind::Permission)));

    // The orchestrator waiting for the task gets it back as blocked, and may not end the job.
    let waited = rig
        .state
        .wait_for_task(&rig.job_id, &rig.task_id, Duration::from_secs(2))
        .unwrap();
    assert_eq!(waited.status, TaskStatus::Blocked);
    for status in [JobStatus::Completed, JobStatus::Failed] {
        let err = rig
            .state
            .finish_job(
                &rig.job_id,
                super::tools::FinishJobInput {
                    summary: "Done".into(),
                    status: Some(status),
                },
            )
            .unwrap_err();
        assert!(super::blocked::is_blocked_refusal(&err), "{err}");
        assert!(err.contains("owner"), "{err}");
        assert_eq!(rig.job().status, JobStatus::Blocked);
    }
    let via_tool = execute_hub_tool(
        &rig.state,
        &rig.job_id,
        "finish_job",
        json!({ "summary": "All done", "status": "failed" }),
    );
    assert!(via_tool.is_err());
    // Rejecting the task through the review tool would end the block too: refused.
    let rejected = execute_hub_tool(
        &rig.state,
        &rig.job_id,
        "review_result",
        json!({ "taskId": rig.task_id, "approve": false }),
    );
    assert!(rejected.unwrap_err().contains("waits for the owner"));
    // report_blocked on it changes nothing about who may lift it.
    assert_eq!(rig.job().status, JobStatus::Blocked);
    assert_eq!(rig.task(&rig.task_id).status, TaskStatus::Blocked);

    // Only the owner's Cancel ends it, and leaves no Blocked task behind.
    let cancelled = rig.state.cancel_job(&rig.job_id).unwrap();
    assert_eq!(cancelled.status, JobStatus::Cancelled);
    assert!(
        cancelled
            .tasks
            .iter()
            .all(|t| t.status != TaskStatus::Blocked && t.blocked.is_none())
    );
}

#[test]
fn the_driver_leaves_a_blocked_job_blocked_when_the_orchestrator_ends_its_turn() {
    use crate::providers::PermissionMode;
    struct FinalOnlyModel;
    impl RawModel for FinalOnlyModel {
        fn model_name(&self) -> &str {
            "final-only"
        }
        fn next_step(
            &self,
            _messages: &[HarnessMessage],
            _tools: &[ToolDefinition],
        ) -> Result<ModelStep, String> {
            Ok(ModelStep::Final {
                response: "The checks were refused; I am stopping.".into(),
                usage: None,
            })
        }
    }
    struct FailingModel;
    impl RawModel for FailingModel {
        fn model_name(&self) -> &str {
            "failing"
        }
        fn next_step(
            &self,
            _messages: &[HarnessMessage],
            _tools: &[ToolDefinition],
        ) -> Result<ModelStep, String> {
            Err("the model went away".into())
        }
    }

    let (tmp, repo) = init_temp_repo();
    let rig = permission_rig(
        &tmp,
        &repo,
        Some(PermissionMode::AcceptEdits),
        refused_script(),
    );
    let ctx = || OrchestratorContext {
        job_id: rig.job_id.clone(),
        provider: "ollama".into(),
        model: "m".into(),
        effort: None,
        goal: "Run the checks".into(),
        repo_path: repo.clone(),
        job_branch: rig.job().job_branch,
        workers: Vec::new(),
        runtime_dir: tmp.path().join("rt"),
        cancel: crate::harness::cancel::CancelToken::new(),
    };
    // Final answer, then a model failure, then a launcher that cannot build: none ends the job.
    for factory in [
        Box::new(|_: &OrchestratorContext| {
            Ok(OrchestratorBackend::RawModel(Arc::new(FinalOnlyModel)))
        }) as BackendFactory,
        Box::new(|_: &OrchestratorContext| {
            Ok(OrchestratorBackend::RawModel(Arc::new(FailingModel)))
        }),
        Box::new(|_: &OrchestratorContext| Err("no such backend".to_string())),
    ] {
        let launcher = ScriptedLauncher { factory };
        super::driver::run_orchestrator_driver(&rig.state, &launcher, ctx());
        let job = rig.job();
        assert_eq!(job.status, JobStatus::Blocked);
        assert!(job.error.is_none() && job.summary.is_none());
        assert_eq!(rig.task(&rig.task_id).status, TaskStatus::Blocked);
    }
    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn complete_after_review_refuses_a_blocked_job() {
    use crate::providers::PermissionMode;
    let (tmp, repo) = init_temp_repo();
    let rig = permission_rig(
        &tmp,
        &repo,
        Some(PermissionMode::AcceptEdits),
        refused_script(),
    );
    let err = rig.state.complete_after_review(&rig.job_id).unwrap_err();
    assert!(super::blocked::is_blocked_refusal(&err), "{err}");
    assert_eq!(rig.job().status, JobStatus::Blocked);
    assert_eq!(rig.task(&rig.task_id).status, TaskStatus::Blocked);

    // Dismissed, the task is in Review again and the gate (off here) lets the owner finish.
    rig.state
        .dismiss_blocked_task(&rig.job_id, &rig.task_id)
        .unwrap();
    assert_eq!(rig.job().status, JobStatus::Running);
    assert_eq!(rig.task(&rig.task_id).status, TaskStatus::Review);
    let done = rig.state.complete_after_review(&rig.job_id).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
}

#[test]
fn a_saved_blocked_job_cannot_be_finished_resumed_or_dismissed_only_cancelled() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(
            &h.job_id,
            Some(&h.task_id),
            BlockKind::Permission,
            "2 steps refused",
        )
        .unwrap();
    let job_id = h.job_id.clone();
    let task_id = h.task_id.clone();
    let HeldJob { state, held, .. } = h;
    drop(state);

    let reopened = make_state(&tmp);
    assert_eq!(
        reopened.get_job(&job_id).unwrap().status,
        JobStatus::Blocked
    );
    assert!(reopened.complete_after_review(&job_id).is_err());
    assert!(
        reopened
            .finish_job(
                &job_id,
                super::tools::FinishJobInput {
                    summary: "x".into(),
                    status: None,
                },
            )
            .is_err()
    );
    let retry = reopened
        .retry_blocked_task(&job_id, &task_id, false)
        .unwrap_err();
    assert!(
        retry.contains("earlier session") && retry.contains("Cancel"),
        "{retry}"
    );
    assert!(reopened.dismiss_blocked_task(&job_id, &task_id).is_err());
    assert!(
        reopened
            .retry_blocked_task("no-such-job", &task_id, false)
            .is_err()
    );
    assert_eq!(
        reopened.get_job(&job_id).unwrap().status,
        JobStatus::Blocked
    );
    assert_eq!(
        reopened.cancel_job(&job_id).unwrap().status,
        JobStatus::Cancelled
    );
    drop(held);
}

#[test]
fn retry_runs_the_task_again_and_lifts_the_block() {
    use crate::providers::PermissionMode;
    let (tmp, repo) = init_temp_repo();
    let rig = permission_rig(
        &tmp,
        &repo,
        Some(PermissionMode::AcceptEdits),
        refused_script(),
    );
    assert_eq!(rig.job().status, JobStatus::Blocked);
    // The owner fixed the setting; the next run refuses nothing.
    rig.set_script(clean_script());

    let fresh = rig
        .state
        .retry_blocked_task(&rig.job_id, &rig.task_id, false)
        .unwrap();
    assert_ne!(fresh.id, rig.task_id);
    assert_eq!(fresh.title, "Run the checks");
    assert_eq!(fresh.description, "Run npm test and cargo build");
    assert_eq!(fresh.assignee_id, "w1");
    assert!(fresh.worktree_path.is_some());
    rig.idle();

    let old = rig.task(&rig.task_id);
    assert_eq!(old.status, TaskStatus::Failed);
    assert_eq!(old.summary, Some(format!("Retried as {}", fresh.id)));
    assert!(old.blocked.is_none());
    let job = rig.job();
    assert_eq!(job.status, JobStatus::Running);
    assert!(job.blocked.is_none());
    assert_eq!(rig.task(&fresh.id).status, TaskStatus::Review);
    // A plain retry runs with the saved setting only.
    let seen = rig.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert!(seen.iter().all(|ctx| !ctx.full_access));
    assert_eq!(seen[1].task_id, fresh.id);

    // What is not blocked cannot be retried or dismissed.
    assert!(
        rig.state
            .retry_blocked_task(&rig.job_id, &fresh.id, false)
            .is_err()
    );
    assert!(
        rig.state
            .dismiss_blocked_task(&rig.job_id, &fresh.id)
            .is_err()
    );
    assert!(
        rig.state
            .retry_blocked_task(&rig.job_id, "task-99", false)
            .is_err()
    );
    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn reviewer_and_qa_workers_are_read_only_even_with_allow_and_retry() {
    use crate::providers::PermissionMode;
    use crate::store::RoleKind;
    for kind in [RoleKind::Reviewer, RoleKind::Qa] {
        let (tmp, repo) = init_temp_repo();
        let rig = permission_rig_kind(
            &tmp,
            &repo,
            Some(PermissionMode::AcceptEdits),
            refused_script(),
            kind,
        );
        rig.state
            .retry_blocked_task(&rig.job_id, &rig.task_id, true)
            .unwrap();
        rig.idle();
        let seen = rig.seen.lock().unwrap().clone();
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|c| c.read_only && !c.full_access));
    }
}

#[test]
fn allow_and_retry_runs_one_worker_with_full_access_and_never_changes_the_setting() {
    use crate::providers::PermissionMode;
    let (tmp, repo) = init_temp_repo();
    let rig = permission_rig(
        &tmp,
        &repo,
        Some(PermissionMode::AcceptEdits),
        refused_script(),
    );
    let fresh = rig
        .state
        .retry_blocked_task(&rig.job_id, &rig.task_id, true)
        .unwrap();
    rig.idle();
    let seen = rig.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 2);
    assert!(!seen[0].full_access);
    assert!(
        seen[1].full_access,
        "the one-shot flag reaches the launcher"
    );
    assert_eq!(seen[1].task_id, fresh.id);
    // The saved setting is untouched.
    assert_eq!(*rig.mode.lock().unwrap(), PermissionMode::AcceptEdits);
    // A run that had full access is not blocked again for permission.
    assert_eq!(rig.task(&fresh.id).status, TaskStatus::Review);
    assert_eq!(rig.job().status, JobStatus::Running);

    // The next plain retry (after a new refusal) is back to the saved setting.
    rig.state
        .set_blocked(
            &rig.job_id,
            Some(&fresh.id),
            BlockKind::Permission,
            "refused again",
        )
        .unwrap();
    let again = rig
        .state
        .retry_blocked_task(&rig.job_id, &fresh.id, false)
        .unwrap();
    rig.idle();
    let seen = rig.seen.lock().unwrap().clone();
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[2].task_id, again.id);
    assert!(!seen[2].full_access);
    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn only_a_permission_block_can_be_allowed_and_approvals_are_not_the_owners_to_retry_here() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    let block = |kind: BlockKind| {
        h.state
            .set_blocked(&h.job_id, Some(&h.task_id), kind, "Waiting")
            .unwrap();
    };

    // Allow and retry on a stuck task: refused, the block stays.
    block(BlockKind::Stuck);
    let err = h
        .state
        .retry_blocked_task(&h.job_id, &h.task_id, true)
        .unwrap_err();
    assert!(err.contains("permission"), "{err}");
    assert_eq!(h.job().status, JobStatus::Blocked);
    // A plain retry is refused while this worker still runs: the error comes back and the
    // block stays.
    let err = h
        .state
        .retry_blocked_task(&h.job_id, &h.task_id, false)
        .unwrap_err();
    assert!(err.contains("still running"), "{err}");
    assert_eq!(h.task_status(), TaskStatus::Blocked);
    assert_eq!(h.job().tasks.len(), 1);
    // Dismiss puts a running worker's task back to Running.
    let task = h.state.dismiss_blocked_task(&h.job_id, &h.task_id).unwrap();
    assert_eq!(task.status, TaskStatus::Running);
    assert_eq!(h.job().status, JobStatus::Running);
    // Nothing is blocked now.
    assert!(h.state.dismiss_blocked_task(&h.job_id, &h.task_id).is_err());

    // An approval is answered through the broker: neither action touches it.
    block(BlockKind::Approval);
    for allow in [false, true] {
        let err = h
            .state
            .retry_blocked_task(&h.job_id, &h.task_id, allow)
            .unwrap_err();
        assert!(err.contains("approval"), "{err}");
    }
    let err = h
        .state
        .dismiss_blocked_task(&h.job_id, &h.task_id)
        .unwrap_err();
    assert!(err.contains("approval"), "{err}");
    assert_eq!(h.task_status(), TaskStatus::Blocked);
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn dismiss_puts_the_task_back_to_what_it_was() {
    use crate::providers::PermissionMode;
    let (tmp, repo) = init_temp_repo();

    // A run that ended Done goes back to Review.
    let rig = permission_rig(&tmp, &repo, Some(PermissionMode::Plan), refused_script());
    let why = rig.task(&rig.task_id).blocked.unwrap();
    assert!(why.reason.contains("Plan (read only)"), "{}", why.reason);
    let task = rig
        .state
        .dismiss_blocked_task(&rig.job_id, &rig.task_id)
        .unwrap();
    assert_eq!(task.status, TaskStatus::Review);
    assert!(task.blocked.is_none());
    let job = rig.job();
    assert_eq!(job.status, JobStatus::Running);
    assert!(job.blocked.is_none());
    rig.state.cancel_job(&rig.job_id).unwrap();

    // A run that Failed after refusals is blocked too, and goes back to Failed.
    let (tmp2, repo2) = init_temp_repo();
    let rig = permission_rig(
        &tmp2,
        &repo2,
        Some(PermissionMode::AcceptEdits),
        vec![
            ProviderEvent::Refused {
                tool: "Bash".into(),
                detail: "npm test".into(),
            },
            ProviderEvent::Failed {
                error: "Claude Code ended with error_during_execution".into(),
            },
        ],
    );
    let task = rig.task(&rig.task_id);
    assert_eq!(task.status, TaskStatus::Blocked);
    assert_eq!(task.blocked.as_ref().unwrap().kind, BlockKind::Permission);
    assert!(
        task.blocked
            .as_ref()
            .unwrap()
            .reason
            .starts_with("1 step refused")
    );
    assert_eq!(rig.job().status, JobStatus::Blocked);
    let back = rig
        .state
        .dismiss_blocked_task(&rig.job_id, &rig.task_id)
        .unwrap();
    assert_eq!(back.status, TaskStatus::Failed);
    assert_eq!(rig.job().status, JobStatus::Running);
    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn ask_and_full_access_and_an_unknown_mode_make_no_permission_block() {
    use crate::providers::PermissionMode;
    for mode in [
        Some(PermissionMode::Ask),
        Some(PermissionMode::FullAccess),
        None,
    ] {
        let (tmp, repo) = init_temp_repo();
        let rig = permission_rig(&tmp, &repo, mode, refused_script());
        let job = rig.job();
        assert_eq!(job.status, JobStatus::Running, "{mode:?}");
        assert!(job.blocked.is_none());
        let task = rig.task(&rig.task_id);
        assert_eq!(task.status, TaskStatus::Review, "{mode:?}");
        assert!(task.blocked.is_none());
        rig.state.cancel_job(&rig.job_id).unwrap();
    }

    // A run without refusals is never blocked, whatever the mode.
    let (tmp, repo) = init_temp_repo();
    let rig = permission_rig(
        &tmp,
        &repo,
        Some(PermissionMode::AcceptEdits),
        clean_script(),
    );
    assert_eq!(rig.task(&rig.task_id).status, TaskStatus::Review);
    assert_eq!(rig.job().status, JobStatus::Running);
    rig.state.cancel_job(&rig.job_id).unwrap();
}

#[test]
fn the_permission_reason_names_the_mode_and_where_to_change_it() {
    use super::engine::{Refusals, permission_block_reason};
    use crate::providers::PermissionMode;
    let mut refusals = Refusals::default();
    assert!(permission_block_reason(Some(PermissionMode::AcceptEdits), &refusals).is_none());
    refusals.add("Bash", "npm test");
    let reason = permission_block_reason(Some(PermissionMode::AcceptEdits), &refusals).unwrap();
    assert!(reason.starts_with("1 step refused in \"File edits\" mode."));
    assert!(reason.contains("Settings > Build-job workers"));
    assert!(reason.ends_with("Refused: Bash npm test"));
    let plan = permission_block_reason(Some(PermissionMode::Plan), &refusals).unwrap();
    assert!(plan.contains("\"Plan (read only)\""));
    for mode in [
        Some(PermissionMode::Ask),
        Some(PermissionMode::FullAccess),
        None,
    ] {
        assert!(permission_block_reason(mode, &refusals).is_none());
    }
    // A long command is cut, and a tool without detail is named alone.
    let mut long = Refusals::default();
    long.add("Bash", &"x".repeat(500));
    long.add("Write", "");
    let reason = permission_block_reason(Some(PermissionMode::AcceptEdits), &long).unwrap();
    assert!(reason.len() < 400, "{reason}");
    assert!(reason.contains("; Write"));
}

#[test]
fn no_hub_tool_mcp_tool_or_orchestrator_path_can_unblock_a_task() {
    const OWNER_ONLY: [&str; 6] = [
        "retry_blocked_task",
        "dismiss_blocked_task",
        "unblock",
        "retry",
        "dismiss",
        "allow",
    ];
    let names: Vec<String> = hub_tool_definitions().into_iter().map(|t| t.name).collect();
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
    for name in &names {
        for word in OWNER_ONLY {
            assert!(!name.contains(word), "hub tool '{name}' reaches '{word}'");
        }
    }
    // The dispatcher the hub MCP server and the raw-model loop both use knows nothing else.
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(&h.job_id, Some(&h.task_id), BlockKind::Stuck, "Stuck")
        .unwrap();
    for name in [
        "retry_blocked_task",
        "dismiss_blocked_task",
        "unblock_task",
        "resume_task",
        "allow_full_access",
    ] {
        let err = execute_hub_tool(
            &h.state,
            &h.job_id,
            name,
            json!({ "jobId": h.job_id, "taskId": h.task_id, "allowFullAccess": true }),
        )
        .unwrap_err();
        assert!(err.contains("unknown hub tool"), "{name}: {err}");
    }
    assert_eq!(h.task_status(), TaskStatus::Blocked);
    h.state.cancel_job(&h.job_id).unwrap();

    // No file on the orchestrator's side of the line names the owner's commands.
    for (file, source) in [
        ("tools.rs", include_str!("tools.rs")),
        ("hub_mcp.rs", include_str!("hub_mcp.rs")),
        ("driver.rs", include_str!("driver.rs")),
    ] {
        for needle in ["retry_blocked_task", "dismiss_blocked_task", "full_access"] {
            assert!(!source.contains(needle), "{file} mentions {needle}");
        }
    }
}

// ---- An orchestrator must not end a job while a worker still runs ----

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Lets the held worker end the way `event` says, and waits until the job is idle.
fn end_worker(h: &HeldJob, event: ProviderEvent) {
    let tx = h.held.lock().unwrap().take().unwrap();
    tx.send(event).unwrap();
    drop(tx);
    assert!(
        h.state
            .wait_for_job_idle(&h.job_id, Duration::from_secs(5))
            .unwrap()
    );
}

fn finish(h: &HeldJob, status: Option<JobStatus>) -> Result<super::model::Job, String> {
    h.state.finish_job(
        &h.job_id,
        super::tools::FinishJobInput {
            summary: "All done.".into(),
            status,
        },
    )
}

/// Whether the held worker was left alone: its stream is open, so nobody cancelled it.
fn worker_untouched(h: &HeldJob) -> bool {
    h.held.lock().unwrap().is_some()
}

fn agent_status(h: &HeldJob) -> AgentStatus {
    h.job().agents.iter().find(|a| a.id == "w1").unwrap().status
}

#[test]
fn finish_job_refuses_while_a_qa_worker_runs_and_works_again_once_it_ends() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job_as(
        &tmp,
        &repo,
        "QA checker",
        Some(crate::store::RoleKind::Qa),
        true,
    );
    for status in [Some(JobStatus::Completed), Some(JobStatus::Failed), None] {
        let err = finish(&h, status).unwrap_err();
        assert!(super::blocked::is_running_refusal(&err), "{err}");
    }
    assert_eq!(h.task_status(), TaskStatus::Running);
    assert_eq!(agent_status(&h), AgentStatus::Running);
    assert!(!h.job().status.is_terminal());
    assert!(
        worker_untouched(&h),
        "the refused finish cancelled the worker"
    );
    assert!(h.job().summary.is_none() && h.job().error.is_none());

    end_worker(
        &h,
        ProviderEvent::Done {
            response: "all checks pass".into(),
        },
    );
    assert_eq!(h.task_status(), TaskStatus::Review);
    let done = finish(&h, Some(JobStatus::Completed)).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
}

#[test]
fn the_finish_job_tool_tells_the_orchestrator_to_wait_or_report_blocked() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    let err = execute_hub_tool(
        &h.state,
        &h.job_id,
        "finish_job",
        json!({ "summary": "Wrapping up." }),
    )
    .unwrap_err();
    assert!(err.contains("wait_for_task"), "{err}");
    assert!(err.contains("report_blocked"), "{err}");
    assert!(worker_untouched(&h));

    // The tool's own description says the same, so a model reads it before it tries.
    let description = hub_tool_definitions()
        .into_iter()
        .find(|t| t.name == "finish_job")
        .unwrap()
        .description;
    assert!(description.contains("wait_for_task") && description.contains("report_blocked"));
}

#[test]
fn report_blocked_leaves_the_worker_running_and_finish_is_refused_blocked_or_not() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    execute_hub_tool(
        &h.state,
        &h.job_id,
        "report_blocked",
        json!({ "taskId": h.task_id, "reason": "The worker has not moved for a while" }),
    )
    .unwrap();
    let job = h.job();
    assert_eq!(job.tasks[0].status, TaskStatus::Blocked);
    assert_eq!(
        job.tasks[0].blocked.as_ref().unwrap().kind,
        BlockKind::Stuck
    );
    assert_eq!(agent_status(&h), AgentStatus::Running);
    assert!(worker_untouched(&h));
    let err = finish(&h, Some(JobStatus::Failed)).unwrap_err();
    assert!(super::blocked::is_blocked_refusal(&err), "{err}");

    // Keep waiting (the owner's dismiss): the task runs again and the finish is still refused.
    let task = h.state.dismiss_blocked_task(&h.job_id, &h.task_id).unwrap();
    assert_eq!(task.status, TaskStatus::Running);
    assert!(worker_untouched(&h));
    let err = finish(&h, Some(JobStatus::Completed)).unwrap_err();
    assert!(super::blocked::is_running_refusal(&err), "{err}");
    assert!(!h.job().status.is_terminal());
    h.state.cancel_job(&h.job_id).unwrap();
}

/// Assigns one task to `w1`, then ends its turn with a final answer: the orchestrator ended
/// while the worker still runs.
struct AssignThenFinal {
    turns: std::sync::atomic::AtomicUsize,
}

impl RawModel for AssignThenFinal {
    fn model_name(&self) -> &str {
        "assign-then-final"
    }

    fn next_step(
        &self,
        _messages: &[HarnessMessage],
        _tools: &[ToolDefinition],
    ) -> Result<ModelStep, String> {
        match self.turns.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
            0 => Ok(ModelStep::ToolCalls {
                text: None,
                calls: vec![ToolCall {
                    id: "c1".into(),
                    name: "assign_task".into(),
                    arguments: json!({
                        "title": "Run QA",
                        "description": "Run the checks",
                        "agentId": "w1"
                    }),
                }],
                usage: None,
                provider_content: None,
            }),
            _ => Ok(ModelStep::Final {
                response: "Take over or tell me to cancel it.".into(),
                usage: None,
            }),
        }
    }
}

fn orchestrator_ctx(h: &HeldJob, tmp: &TempDir, repo: &std::path::Path) -> OrchestratorContext {
    OrchestratorContext {
        job_id: h.job_id.clone(),
        provider: "ollama".into(),
        model: "m".into(),
        effort: None,
        goal: "Run the checks".into(),
        repo_path: repo.to_path_buf(),
        job_branch: h.job().job_branch,
        workers: Vec::new(),
        runtime_dir: tmp.path().join("rt"),
        cancel: crate::harness::cancel::CancelToken::new(),
    }
}

#[test]
fn an_orchestrator_that_ends_its_turn_leaves_a_running_worker_alone_and_blocks_its_task() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job_as(
        &tmp,
        &repo,
        "QA checker",
        Some(crate::store::RoleKind::Qa),
        false,
    );
    let launcher = ScriptedLauncher {
        factory: Box::new(|_| {
            Ok(OrchestratorBackend::RawModel(Arc::new(AssignThenFinal {
                turns: std::sync::atomic::AtomicUsize::new(0),
            })))
        }),
    };
    super::driver::run_orchestrator_driver(&h.state, &launcher, orchestrator_ctx(&h, &tmp, &repo));

    let job = h.job();
    assert_eq!(job.status, JobStatus::Blocked, "{:?}", job.error);
    assert!(job.error.is_none());
    let task = &job.tasks[0];
    assert_eq!(task.status, TaskStatus::Blocked);
    let why = task.blocked.as_ref().unwrap();
    assert_eq!(why.kind, BlockKind::Stuck);
    assert!(
        why.reason
            .starts_with("The orchestrator stopped while this task was still running.")
    );
    assert!(why.reason.contains("Keep waiting"));
    assert_eq!(agent_status(&h), AgentStatus::Running);
    assert!(worker_untouched(&h), "ending the turn cancelled the worker");

    // Keep waiting: the task is running again, the job is live, and the worker can still finish.
    h.state.dismiss_blocked_task(&h.job_id, "task-1").unwrap();
    assert_eq!(h.job().status, JobStatus::Running);
    assert_eq!(h.job().tasks[0].status, TaskStatus::Running);
    end_worker(
        &h,
        ProviderEvent::Done {
            response: "checks pass".into(),
        },
    );
    let job = h.job();
    assert_eq!(job.tasks[0].status, TaskStatus::Review);
    assert!(
        !job.status.is_terminal(),
        "the job stays live for the owner"
    );
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn an_orchestrator_process_that_exits_with_an_error_blocks_the_running_task_and_names_the_error() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    // The path the CLI orchestrators take when their process ends.
    super::driver::finalize_if_open(&h.state, &h.job_id, Some("claude exited with code 1"), None);

    let job = h.job();
    assert_eq!(job.status, JobStatus::Blocked);
    let reason = &job.tasks[0].blocked.as_ref().unwrap().reason;
    assert!(
        reason.contains("Orchestrator error: claude exited with code 1"),
        "{reason}"
    );
    assert!(worker_untouched(&h));
    assert_eq!(h.task_status(), TaskStatus::Blocked);

    // Run twice (the process end and a later cleanup): nothing changes.
    super::driver::finalize_if_open(&h.state, &h.job_id, None, Some("Orchestrator finished."));
    assert_eq!(h.job().status, JobStatus::Blocked);
    assert!(worker_untouched(&h));
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn a_job_with_no_task_still_fails_when_the_orchestrator_cannot_start() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job_as(&tmp, &repo, "Builder", None, false);
    super::driver::finalize_if_open(&h.state, &h.job_id, Some("no such backend"), None);
    let job = h.job();
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(job.error.as_deref(), Some("no such backend"));
}

#[test]
fn cancelling_the_worker_ends_its_task_cancelled_not_failed_and_the_job_cannot_complete() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state.cancel_agent(&h.job_id, "w1").unwrap();
    wait_until("the task ends", || h.task_status() == TaskStatus::Cancelled);
    let job = h.job();
    assert_eq!(
        job.tasks[0].summary.as_deref(),
        Some("Cancelled by the owner")
    );
    assert_eq!(agent_status(&h), AgentStatus::Cancelled);
    assert!(!job.status.is_terminal());
    assert!(job.tasks.iter().all(|t| t.status != TaskStatus::Failed));

    // The orchestrator asks for Completed: the cancelled task makes it Failed, naming the task.
    let done = finish(&h, Some(JobStatus::Completed)).unwrap();
    assert_eq!(done.status, JobStatus::Failed);
    assert_eq!(
        done.error.as_deref(),
        Some("Not finished: task-1 (Task) was cancelled.")
    );
    assert_eq!(done.summary.as_deref(), Some("All done."));
}

#[test]
fn cancelling_the_job_cancels_its_running_tasks_and_it_can_never_show_completed() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    let job = h.state.cancel_job(&h.job_id).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert_eq!(job.error.as_deref(), Some("Cancelled by user"));
    assert_eq!(job.tasks[0].status, TaskStatus::Cancelled);
    assert_eq!(
        job.tasks[0].summary.as_deref(),
        Some("Cancelled by the owner")
    );
    assert!(
        job.tasks
            .iter()
            .all(|t| t.status != TaskStatus::Failed && t.summary.as_deref() != Some("Cancelled"))
    );
    // A finish after the stop is a no-op: the job stays cancelled.
    let after = finish(&h, Some(JobStatus::Completed)).unwrap();
    assert_eq!(after.status, JobStatus::Cancelled);
    assert_eq!(h.job().status, JobStatus::Cancelled);
}

#[test]
fn a_task_that_failed_and_was_not_replaced_ends_the_job_failed_not_completed() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    end_worker(
        &h,
        ProviderEvent::Failed {
            error: "the build broke".into(),
        },
    );
    assert_eq!(h.task_status(), TaskStatus::Failed);
    let done = finish(&h, Some(JobStatus::Completed)).unwrap();
    assert_eq!(done.status, JobStatus::Failed);
    assert_eq!(
        done.error.as_deref(),
        Some("Not finished: task-1 (Task) failed.")
    );
    assert_eq!(done.summary.as_deref(), Some("All done."));
}

#[test]
fn a_failed_task_that_was_assigned_again_and_got_through_still_allows_completed() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    end_worker(
        &h,
        ProviderEvent::Failed {
            error: "the build broke".into(),
        },
    );
    // The orchestrator assigns the same work again; this time the worker finishes.
    execute_hub_tool(
        &h.state,
        &h.job_id,
        "assign_task",
        json!({ "title": "Task", "description": "Do it", "agentId": "w1" }),
    )
    .unwrap();
    end_worker(
        &h,
        ProviderEvent::Done {
            response: "fixed".into(),
        },
    );
    let job = h.job();
    assert_eq!(job.tasks[0].status, TaskStatus::Failed);
    assert_eq!(job.tasks[1].status, TaskStatus::Review);
    let done = finish(&h, Some(JobStatus::Completed)).unwrap();
    assert_eq!(done.status, JobStatus::Completed);
    assert!(done.error.is_none());
}

/// A worker the max-runtime watchdog stops: it records the limit, then cancels the token and
/// closes the stream, as `launchers::stop_after` does.
struct RuntimeLimitLauncher;

impl WorkerLauncher for RuntimeLimitLauncher {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let (tx, rx) = std::sync::mpsc::channel::<ProviderEvent>();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(150));
            ctx.runtime_limit_hit
                .store(7, std::sync::atomic::Ordering::SeqCst);
            ctx.cancel.cancel();
            drop(tx);
        });
        Ok(RunningTask::new(rx, Box::new(|| {})))
    }
}

#[test]
fn a_max_runtime_stop_ends_the_task_failed_with_the_limit_and_the_job_cannot_complete() {
    let (tmp, repo) = init_temp_repo();
    let state = make_state(&tmp);
    state.register_launcher("limit", Arc::new(RuntimeLimitLauncher));
    let job_id = one_worker_job(&state, &repo, "limit");
    execute_hub_tool(
        &state,
        &job_id,
        "assign_task",
        json!({ "title": "Long run", "description": "d", "agentId": "w1" }),
    )
    .unwrap();
    wait_until("the watchdog stops the worker", || {
        state.get_job(&job_id).unwrap().tasks[0].status == TaskStatus::Failed
    });
    let job = state.get_job(&job_id).unwrap();
    assert_eq!(
        job.tasks[0].summary.as_deref(),
        Some("Stopped: ran past the max runtime of 7 minutes")
    );
    assert_eq!(job.agents[0].status, AgentStatus::Failed);
    assert!(!job.status.is_terminal());

    assert!(
        state
            .wait_for_job_idle(&job_id, Duration::from_secs(5))
            .unwrap()
    );
    let done = state
        .finish_job(
            &job_id,
            super::tools::FinishJobInput {
                summary: "All done.".into(),
                status: Some(JobStatus::Completed),
            },
        )
        .unwrap();
    assert_eq!(done.status, JobStatus::Failed);
    assert!(
        done.error
            .unwrap()
            .starts_with("Not finished: task-1 (Long run) failed")
    );
}

#[test]
fn retry_is_refused_for_a_task_whose_worker_still_runs_and_starts_no_second_worker() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(&h.job_id, Some(&h.task_id), BlockKind::Stuck, "Looks stuck")
        .unwrap();
    let err = h
        .state
        .retry_blocked_task(&h.job_id, &h.task_id, false)
        .unwrap_err();
    assert!(err.contains("Cancel task"), "{err}");
    let job = h.job();
    assert_eq!(job.tasks.len(), 1, "no second task was created");
    assert_eq!(job.tasks[0].status, TaskStatus::Blocked);
    assert!(
        job.tasks[0].summary.is_none(),
        "the old task was not marked Retried"
    );
    assert!(worker_untouched(&h));

    // After Cancel task the worker is gone and the retry goes through.
    h.state.cancel_agent(&h.job_id, "w1").unwrap();
    wait_until("the task ends", || h.task_status() == TaskStatus::Cancelled);
    assert!(
        h.state
            .retry_blocked_task(&h.job_id, &h.task_id, false)
            .is_err()
    );
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn a_blocked_task_with_a_live_worker_is_listed_with_that_worker_for_the_owner() {
    let (tmp, repo) = init_temp_repo();
    let h = held_job(&tmp, &repo);
    h.state
        .set_blocked(&h.job_id, Some(&h.task_id), BlockKind::Stuck, "Looks stuck")
        .unwrap();
    let items = crate::notify::needs_you_items(&[h.job()], &[]);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].live_agent_id.as_deref(), Some("w1"));
    h.state.cancel_job(&h.job_id).unwrap();
}

#[test]
fn no_hub_tool_or_mcp_tool_can_cancel_a_worker() {
    // The tools the orchestrator has: none of them stops a worker or the job.
    let names: Vec<String> = hub_tool_definitions().into_iter().map(|t| t.name).collect();
    for name in &names {
        for word in ["cancel", "stop", "kill", "abort"] {
            assert!(!name.contains(word), "hub tool '{name}' can '{word}'");
        }
    }
    // And the files that serve them never call the engine's cancel paths (their own tests do).
    for (file, source) in [
        ("tools.rs", include_str!("tools.rs")),
        ("hub_mcp.rs", include_str!("hub_mcp.rs")),
    ] {
        let source = source.split("#[cfg(test)]").next().unwrap();
        for needle in ["cancel_agent", "cancel_job", "stop_job", "stop_review"] {
            assert!(!source.contains(needle), "{file} mentions {needle}");
        }
    }
}
