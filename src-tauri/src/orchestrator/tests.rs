use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;
use tempfile::TempDir;

use super::driver::{OrchestratorBackend, OrchestratorContext, OrchestratorLauncher};
use super::engine::{EventSink, OrchestratorState, WorkerContext, WorkerLauncher};
use super::model::{AgentStatus, JobEvent, JobStatus, StartJobRequest, TaskStatus, WorkerSpec};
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
                    },
                    WorkerSpec {
                        id: "worker-b".into(),
                        role: "Frontend".into(),
                        provider: "mock-wt".into(),
                        model: "mock-2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                    },
                ],
                auto_run: Some(false),
                chat_id: None,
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
                    },
                    WorkerSpec {
                        id: "w2".into(),
                        role: "Reviewer".into(),
                        provider: "mock".into(),
                        model: "mock-2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                    },
                ],
                auto_run: Some(true),
                chat_id: None,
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
                }],
                auto_run: Some(false),
                chat_id: None,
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
                    },
                    WorkerSpec {
                        id: "p2".into(),
                        role: "Worker Two".into(),
                        provider: "proc".into(),
                        model: "proc-2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                    },
                ],
                auto_run: Some(false),
                chat_id: None,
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
            .all(|t| t.status == TaskStatus::Failed)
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
                    },
                    WorkerSpec {
                        id: "w2".into(),
                        role: "Second".into(),
                        provider: "slow-mock".into(),
                        model: "m2".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                    },
                ],
                auto_run: Some(false),
                chat_id: None,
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

    assert_eq!(task1.status, TaskStatus::Failed);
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
                }],
                auto_run: Some(false),
                chat_id: None,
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
                }],
                auto_run: Some(false),
                chat_id: None,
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
                }],
                auto_run: Some(false),
                chat_id: None,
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
        assert_eq!(tools.len(), 6);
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
                }],
                auto_run: Some(true),
                chat_id: Some("chat-42".into()),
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
                }],
                auto_run: Some(true),
                chat_id: None,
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
                }],
                auto_run: Some(true),
                chat_id: None,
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
                }],
                auto_run: Some(true),
                chat_id: None,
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
