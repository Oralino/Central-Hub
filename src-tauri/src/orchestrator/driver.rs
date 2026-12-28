//! LLM orchestrator driver (T-020): runs either a `RawModel` tool loop or a
//! Claude Code CLI process wired to `HubMcpServer`, forwarding logs/usage and
//! ensuring the job never hangs in `Running` if the model exits early.

use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

use crate::harness::cancel::CancelToken;
use crate::harness::{HarnessMessage, ModelStep, RawModel, ToolDefinition};
use crate::providers::process::{self, CliCommand, Limits, LineParser};
use crate::providers::{ProviderEvent, Usage, antigravity, claude_cli, tool_detail_line};
use crate::rules::deliver::with_rules;
use crate::rules::{Audience, Loads};

use super::blocked::{clean_reason, finish_refusal, name_tasks, not_finished_error};
use super::engine::OrchestratorState;
use super::hub_mcp::HubMcpServer;
use super::model::{JobStatus, TaskStatus, WorkerSpec};
use super::tools::{FinishJobInput, execute_hub_tool, hub_tool_definitions};

pub const ORCHESTRATOR_ALLOWED_TOOLS: &str = "mcp__central-hub__assign_task,mcp__central-hub__wait_for_task,mcp__central-hub__task_status,mcp__central-hub__review_result,mcp__central-hub__merge_task,mcp__central-hub__report_blocked,mcp__central-hub__finish_job,Read,Glob,Grep";
pub const ORCHESTRATOR_DISALLOWED_TOOLS: &str = "Edit,Write,NotebookEdit,Bash,Agent,Task";
/// Claude Code's subagent tool (`Agent`, formerly `Task`), blocked for job workers too (T-115).
pub const SUBAGENT_TOOLS: &str = "Agent,Task";

/// Inputs handed to `OrchestratorLauncher::build` when a job starts.
#[derive(Clone)]
pub struct OrchestratorContext {
    pub job_id: String,
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
    pub goal: String,
    pub repo_path: PathBuf,
    pub job_branch: String,
    pub workers: Vec<WorkerSpec>,
    pub runtime_dir: PathBuf,
    pub cancel: CancelToken,
}

/// Concrete orchestrator runtime selected by `OrchestratorLauncher::build`.
pub enum OrchestratorBackend {
    RawModel(Arc<dyn RawModel>),
    ClaudeCli(CliCommand),
    AgyCli(CliCommand),
}

/// Builds the orchestrator backend (`RawModel`, `ClaudeCli`, or `AgyCli`) for a job.
pub trait OrchestratorLauncher: Send + Sync {
    fn build(&self, ctx: &OrchestratorContext) -> Result<OrchestratorBackend, String>;
}

/// Entry point spawned by `OrchestratorState::create_job` for non-mock orchestrators.
pub fn run_orchestrator_driver(
    engine: &OrchestratorState,
    launcher: &dyn OrchestratorLauncher,
    ctx: OrchestratorContext,
) {
    match launcher.build(&ctx) {
        Ok(OrchestratorBackend::RawModel(model)) => {
            run_raw_model_orchestrator(engine, model, &ctx);
        }
        Ok(OrchestratorBackend::ClaudeCli(cmd)) => {
            run_claude_cli_orchestrator(engine, cmd, &ctx);
        }
        Ok(OrchestratorBackend::AgyCli(cmd)) => {
            run_agy_cli_orchestrator(engine, cmd, &ctx);
        }
        Err(err) => {
            engine.emit_agent_log(
                &ctx.job_id,
                "orchestrator",
                None,
                ProviderEvent::Failed { error: err.clone() },
            );
            // `finish_job` refuses while the job or a task is blocked, leaving it live.
            if !ctx.cancel.is_cancelled() && !engine.is_job_terminal(&ctx.job_id) {
                let _ = engine.finish_job(
                    &ctx.job_id,
                    FinishJobInput {
                        summary: err,
                        status: Some(JobStatus::Failed),
                    },
                );
            }
        }
    }
}

/// Drives an API or local `RawModel` orchestrator across the 6 hub tools with no turn cap.
pub fn run_raw_model_orchestrator(
    engine: &OrchestratorState,
    model: Arc<dyn RawModel>,
    ctx: &OrchestratorContext,
) {
    let tools: Vec<ToolDefinition> = hub_tool_definitions()
        .into_iter()
        .map(|t| ToolDefinition {
            name: t.name,
            description: t.description,
            input_schema: t.input_schema,
        })
        .collect();

    let (system_prompt, user_prompt) = build_raw_model_prompts(ctx);
    let mut messages = vec![
        HarnessMessage::System {
            content: system_prompt,
        },
        HarnessMessage::User {
            content: user_prompt,
        },
    ];

    engine.emit_agent_log(
        &ctx.job_id,
        "orchestrator",
        None,
        ProviderEvent::Started {
            model: model.model_name().to_string(),
            session_id: String::new(),
        },
    );

    let mut cumulative_usage = Usage::default();
    let mut meter = orchestrator_meter(ctx);

    loop {
        if engine.is_job_terminal(&ctx.job_id) {
            return;
        }
        if ctx.cancel.is_cancelled() {
            engine.emit_agent_log(&ctx.job_id, "orchestrator", None, ProviderEvent::Cancelled);
            return;
        }

        let step = match model.next_step(&messages, &tools) {
            Ok(s) => s,
            Err(err) => {
                if ctx.cancel.is_cancelled() {
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::Cancelled,
                    );
                } else {
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::Failed { error: err.clone() },
                    );
                    finalize_if_open(engine, &ctx.job_id, Some(&err), None);
                }
                return;
            }
        };

        if engine.is_job_terminal(&ctx.job_id) {
            return;
        }
        if ctx.cancel.is_cancelled() {
            engine.emit_agent_log(&ctx.job_id, "orchestrator", None, ProviderEvent::Cancelled);
            return;
        }

        match step {
            ModelStep::ToolCalls {
                text,
                calls,
                usage,
                provider_content,
            } => {
                if let Some(u) = usage {
                    add_usage(&mut cumulative_usage, u);
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::Usage(cumulative_usage),
                    );
                    engine.observe_orchestrator(
                        &ctx.job_id,
                        &mut meter,
                        Some(&ProviderEvent::Usage(cumulative_usage)),
                    );
                }
                if let Some(t) = &text
                    && !t.is_empty()
                {
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::TextDelta { text: t.clone() },
                    );
                }
                if calls.is_empty() {
                    let response = text.unwrap_or_default();
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::Done {
                            response: response.clone(),
                        },
                    );
                    finalize_if_open(engine, &ctx.job_id, None, Some(&response));
                    return;
                }

                messages.push(HarnessMessage::Assistant {
                    text,
                    tool_calls: calls.clone(),
                    provider_content,
                });

                for call in calls {
                    if engine.is_job_terminal(&ctx.job_id) {
                        return;
                    }
                    if ctx.cancel.is_cancelled() {
                        engine.emit_agent_log(
                            &ctx.job_id,
                            "orchestrator",
                            None,
                            ProviderEvent::Cancelled,
                        );
                        return;
                    }

                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::ToolUse {
                            tool: call.name.clone(),
                            detail: tool_detail_line(&call.arguments),
                            summary: None,
                        },
                    );

                    let (content, is_error) =
                        match execute_hub_tool(engine, &ctx.job_id, &call.name, call.arguments) {
                            Ok(val) => (serde_json::to_string(&val).unwrap_or_default(), false),
                            Err(err) => (err, true),
                        };

                    messages.push(HarnessMessage::Tool {
                        call_id: call.id,
                        name: call.name,
                        content,
                        is_error,
                    });

                    if let Ok(job) = engine.get_job(&ctx.job_id)
                        && job.status.is_terminal()
                    {
                        let event = match job.status {
                            JobStatus::Cancelled => ProviderEvent::Cancelled,
                            JobStatus::Failed => ProviderEvent::Failed {
                                error: job
                                    .error
                                    .or(job.summary)
                                    .unwrap_or_else(|| "Job failed".into()),
                            },
                            _ => ProviderEvent::Done {
                                response: job.summary.unwrap_or_default(),
                            },
                        };
                        engine.emit_agent_log(&ctx.job_id, "orchestrator", None, event);
                        return;
                    }
                }
            }
            ModelStep::Final { response, usage } => {
                if let Some(u) = usage {
                    add_usage(&mut cumulative_usage, u);
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::Usage(cumulative_usage),
                    );
                    engine.observe_orchestrator(
                        &ctx.job_id,
                        &mut meter,
                        Some(&ProviderEvent::Usage(cumulative_usage)),
                    );
                }
                if !response.is_empty() {
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::TextDelta {
                            text: response.clone(),
                        },
                    );
                }
                engine.emit_agent_log(
                    &ctx.job_id,
                    "orchestrator",
                    None,
                    ProviderEvent::Done {
                        response: response.clone(),
                    },
                );
                finalize_if_open(engine, &ctx.job_id, None, Some(&response));
                return;
            }
            ModelStep::Failed { error, usage } => {
                if let Some(u) = usage {
                    add_usage(&mut cumulative_usage, u);
                    engine.emit_agent_log(
                        &ctx.job_id,
                        "orchestrator",
                        None,
                        ProviderEvent::Usage(cumulative_usage),
                    );
                    engine.observe_orchestrator(
                        &ctx.job_id,
                        &mut meter,
                        Some(&ProviderEvent::Usage(cumulative_usage)),
                    );
                }
                engine.emit_agent_log(
                    &ctx.job_id,
                    "orchestrator",
                    None,
                    ProviderEvent::Failed {
                        error: error.clone(),
                    },
                );
                finalize_if_open(engine, &ctx.job_id, Some(&error), None);
                return;
            }
        }
    }
}

/// Runs a Claude Code CLI orchestrator connected to an ephemeral `HubMcpServer`.
pub fn run_claude_cli_orchestrator(
    engine: &OrchestratorState,
    mut cmd: CliCommand,
    ctx: &OrchestratorContext,
) {
    let mcp_cancel = CancelToken::new();
    let mcp_server = match HubMcpServer::start(
        engine.clone(),
        ctx.job_id.clone(),
        &ctx.runtime_dir,
        mcp_cancel.clone(),
    ) {
        Ok(s) => s,
        Err(err) => {
            fail_orchestrator_start(engine, &ctx.job_id, &err);
            return;
        }
    };

    if cmd.stdin.is_empty() {
        cmd.stdin = build_claude_cli_prompt(ctx).into_bytes();
    }
    cmd.args.push("--mcp-config".into());
    cmd.args
        .push(mcp_server.config_path().as_os_str().to_os_string());
    cmd.args.push("--strict-mcp-config".into());
    if !cmd.args.iter().any(|a| a == "--allowedTools") {
        cmd.args
            .extend(["--allowedTools".into(), ORCHESTRATOR_ALLOWED_TOOLS.into()]);
    }
    if !cmd.args.iter().any(|a| a == "--disallowedTools") {
        cmd.args.extend([
            "--disallowedTools".into(),
            ORCHESTRATOR_DISALLOWED_TOOLS.into(),
        ]);
    }

    let mut parser = claude_cli::Parser::default();
    run_mcp_cli_orchestrator(
        engine,
        ctx,
        cmd,
        mcp_server,
        mcp_cancel,
        "Claude Code",
        Box::new(move |line| parser.line(line)),
    );
}

/// Runs an Antigravity CLI (`agy.exe`) orchestrator connected to an ephemeral `HubMcpServer`
/// discovered from `.agents/mcp_config.json` inside `ctx.runtime_dir`.
pub fn run_agy_cli_orchestrator(
    engine: &OrchestratorState,
    mut cmd: CliCommand,
    ctx: &OrchestratorContext,
) {
    let mcp_cancel = CancelToken::new();
    let mut mcp_server = match HubMcpServer::start(
        engine.clone(),
        ctx.job_id.clone(),
        &ctx.runtime_dir,
        mcp_cancel.clone(),
    ) {
        Ok(s) => s,
        Err(err) => {
            fail_orchestrator_start(engine, &ctx.job_id, &err);
            return;
        }
    };

    if let Err(err) = mcp_server.write_agy_workspace_config(&ctx.runtime_dir) {
        drop(mcp_server);
        fail_orchestrator_start(engine, &ctx.job_id, &err);
        return;
    }

    if cmd.stdin.is_empty() {
        cmd.stdin = antigravity::user_turn_stdin(&build_agy_cli_prompt(ctx));
    }

    let mut parser = antigravity::Parser::default();
    run_mcp_cli_orchestrator(
        engine,
        ctx,
        cmd,
        mcp_server,
        mcp_cancel,
        "Antigravity",
        Box::new(move |line| parser.line(line)),
    );
}

fn fail_orchestrator_start(engine: &OrchestratorState, job_id: &str, msg: &str) {
    engine.emit_agent_log(
        job_id,
        "orchestrator",
        None,
        ProviderEvent::Failed {
            error: msg.to_string(),
        },
    );
    finalize_if_open(engine, job_id, Some(msg), None);
}

/// Shared streaming loop for CLI orchestrators (`ClaudeCli`, `AgyCli`) backed by `HubMcpServer`.
fn run_mcp_cli_orchestrator(
    engine: &OrchestratorState,
    ctx: &OrchestratorContext,
    cmd: CliCommand,
    mcp_server: HubMcpServer,
    mcp_cancel: CancelToken,
    label: &str,
    parser: LineParser,
) {
    let limits = Limits {
        // Must exceed `wait_for_task`'s 1800s max because CLIs emit no stdout while blocked on MCP.
        idle: std::time::Duration::from_secs(35 * 60),
        ..Limits::default()
    };
    let running = match process::start(cmd, parser, limits) {
        Ok(r) => r,
        Err(err) => {
            let msg = format!("Couldn't start {label} orchestrator: {err}.");
            drop(mcp_server);
            fail_orchestrator_start(engine, &ctx.job_id, &msg);
            return;
        }
    };

    let (events_rx, provider_cancel) = running.into_parts();
    // Only terminate the CLI process when the job is being cancelled/stopped, not when
    // `finish_job` itself triggers `job_cancel` after marking the job terminal.
    let _cancel_guard = {
        let engine = engine.clone();
        let job_id = ctx.job_id.clone();
        ctx.cancel.register_scoped(Box::new(move || {
            if !engine.is_job_terminal(&job_id) {
                mcp_cancel.cancel();
                provider_cancel();
            }
        }))
    };

    let mut meter = orchestrator_meter(ctx);
    let mut final_response: Option<String> = None;
    let mut final_error: Option<String> = None;

    for event in events_rx {
        engine.emit_agent_log(&ctx.job_id, "orchestrator", None, event.clone());
        engine.observe_orchestrator(&ctx.job_id, &mut meter, Some(&event));
        match event {
            ProviderEvent::Done { response } => {
                final_response = Some(response);
            }
            ProviderEvent::Failed { error } => {
                final_error = Some(error);
            }
            _ => {}
        }
    }

    engine.observe_orchestrator(&ctx.job_id, &mut meter, None);
    drop(mcp_server);
    if !ctx.cancel.is_cancelled() && !engine.is_job_terminal(&ctx.job_id) {
        finalize_if_open(
            engine,
            &ctx.job_id,
            final_error.as_deref(),
            final_response.as_deref(),
        );
    }
    if engine.is_job_terminal(&ctx.job_id) {
        let _ = std::fs::remove_dir_all(&ctx.runtime_dir);
    }
}

/// What an orchestrator that ended (its turn, its process or with an error) leaves behind: a
/// job with running workers stays live and blocked for the owner; otherwise the job finishes.
pub(super) fn finalize_if_open(
    engine: &OrchestratorState,
    job_id: &str,
    error: Option<&str>,
    response: Option<&str>,
) {
    let Ok(job) = engine.get_job(job_id) else {
        return;
    };
    if job.status.is_terminal() {
        return;
    }
    // Nothing resumes an orchestrator that ended, and finishing the job would kill the workers
    // it left running: block each running task for the owner instead, who keeps waiting for it
    // or cancels it. The workers go on.
    let mut why = String::from(
        "The orchestrator stopped while this task was still running. Keep waiting to let it finish, or cancel it.",
    );
    if let Some(err) = error {
        let _ = write!(why, " Orchestrator error: {}", clean_reason(err));
    }
    engine.stall_running_tasks(job_id, &why);
    let Ok(job) = engine.get_job(job_id) else {
        return;
    };
    // The orchestrator ended its turn while the job or a task waits for the owner: the job
    // stays blocked and live for the owner to resume, and this is no failure.
    if finish_refusal(&job).is_some() {
        return;
    }
    let any_merged = job.tasks.iter().any(|t| t.status == TaskStatus::Done);
    // Cancelled, or failed and not replaced; `finish_job` applies the same rule to Completed.
    let any_failed = not_finished_error(&job).is_some();

    // Finished work the orchestrator never merged (T-176). With review or QA on, the owner's
    // Finish merges it, so the job stays live for that; else the job is not complete.
    let unmerged = engine.unmerged_reviews(job_id);
    let gated = job
        .review
        .as_ref()
        .is_some_and(|r| r.config.review || r.config.qa);
    if !unmerged.is_empty() && gated {
        return;
    }

    let (status, summary) = if !unmerged.is_empty() {
        let mut text = format!(
            "The orchestrator ended without merging {}.",
            name_tasks(&unmerged)
        );
        if let Some(err) = error {
            let _ = write!(text, " Orchestrator error: {}", clean_reason(err));
        }
        (JobStatus::Failed, text)
    } else if let Some(err) = error {
        if any_merged {
            (
                JobStatus::Completed,
                format!("Completed with partial merges; orchestrator ended with: {err}"),
            )
        } else {
            (JobStatus::Failed, err.to_string())
        }
    } else if any_merged || !any_failed {
        let text = response
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Orchestrator finished.");
        (JobStatus::Completed, text.to_string())
    } else {
        let text = response
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Orchestrator exited without merging any tasks.");
        (JobStatus::Failed, text.to_string())
    };

    let _ = engine.finish_job(
        job_id,
        FinishJobInput {
            summary,
            status: Some(status),
        },
    );
}

fn build_raw_model_prompts(ctx: &OrchestratorContext) -> (String, String) {
    let system = "You are the Central build-job orchestrator. Coordinate work by delegating tasks to the roster workers in isolated git worktrees using the hub tools (`assign_task`, `wait_for_task`, `task_status`, `review_result`, `merge_task`, `report_blocked`, `finish_job`). Never assume work is done without waiting for and reviewing each task. Always call `merge_task` for approved tasks and finish by calling `finish_job`, never while a task is still running (keep calling `wait_for_task`; if a worker looks stuck, call `report_blocked`). If a task fails in a way you cannot get past, call `report_blocked` with the task id and a short reason instead of retrying it again and again.".to_string();
    let system = with_rules(&system, &ctx.repo_path, Loads::Nothing, Audience::Main);
    let user = build_job_brief(ctx, false);
    (system, user)
}

fn build_claude_cli_prompt(ctx: &OrchestratorContext) -> String {
    let mut out = String::from(
        "You are the Central build-job orchestrator. Do not edit files directly; delegate all implementation work to the worker roster via the `central-hub` MCP tools (`mcp__central-hub__assign_task`, `mcp__central-hub__wait_for_task`, `mcp__central-hub__task_status`, `mcp__central-hub__review_result`, `mcp__central-hub__merge_task`, `mcp__central-hub__report_blocked`, `mcp__central-hub__finish_job`). You may use `Read`, `Glob`, and `Grep` to inspect the repository before delegating or reviewing. Never call `mcp__central-hub__finish_job` while a task is still running; if a worker looks stuck, call `mcp__central-hub__report_blocked`.\n\n",
    );
    out.push_str(&build_job_brief(ctx, true));
    out
}

fn build_agy_cli_prompt(ctx: &OrchestratorContext) -> String {
    let mut out = format!(
        "You are the Central build-job orchestrator. Do not edit, write, or run shell commands against repository files directly; inspect the repository at `{}` read-only and delegate all implementation work to the worker roster via the `central-hub` MCP tools (`assign_task`, `wait_for_task`, `task_status`, `review_result`, `merge_task`, `report_blocked`, `finish_job`). Never call `finish_job` while a task is still running; if a worker looks stuck, call `report_blocked`.\n\n",
        ctx.repo_path.display()
    );
    out.push_str(&build_job_brief(ctx, false));
    // It runs in the job's own folder, so it loads none of the repository's rule files.
    with_rules(&out, &ctx.repo_path, Loads::Nothing, Audience::Main)
}

fn build_job_brief(ctx: &OrchestratorContext, mcp_prefixed: bool) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Job ID: {}", ctx.job_id);
    let _ = writeln!(out, "Repository: {}", ctx.repo_path.display());
    let _ = writeln!(out, "Job Branch: {}", ctx.job_branch);
    let _ = writeln!(out, "\nGoal:\n{}\n", ctx.goal);
    let _ = writeln!(out, "Available Workers:");
    for w in &ctx.workers {
        let _ = writeln!(
            out,
            "- id: {} | role: {} | provider: {} | model: {}",
            w.id, w.role, w.provider, w.model
        );
    }
    let prefix = if mcp_prefixed {
        "mcp__central-hub__"
    } else {
        ""
    };
    let _ = write!(
        out,
        "\nWorkflow:\n1. Call `{prefix}assign_task` to delegate focused tasks to workers.\n2. Call `{prefix}wait_for_task` on each assigned task id until it finishes.\n3. Call `{prefix}review_result` to inspect the worker's summary and diff.\n4. Call `{prefix}merge_task` to merge approved tasks into `{}`.\n5. Call `{prefix}finish_job` with a concise final summary, never while a task is still running.\nIf a task fails in a way you cannot get past, call `{prefix}report_blocked` with the task id and a short reason for the owner instead of retrying it again and again.",
        ctx.job_branch
    );
    out
}

/// The orchestrator run's usage meter: billed like a worker on the same provider (T-073).
fn orchestrator_meter(ctx: &OrchestratorContext) -> crate::usage::RunMeter {
    use crate::usage::pricing;
    crate::usage::RunMeter::new(
        ctx.provider.clone(),
        ctx.model.clone(),
        pricing::billing_for(&ctx.provider),
        pricing::billing_from_tool(&ctx.provider),
    )
}

fn add_usage(target: &mut Usage, delta: Usage) {
    target.add(delta);
}
