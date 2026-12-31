//! Claude Code CLI adapter (T-010): continues an existing Claude Code session in print
//! mode and maps its `stream-json` output onto `ProviderEvent`s. Started by
//! `chats::runs`; the process itself runs through `process::start`.
//! Format notes: `T-010-stream-formats` (checked with throwaway sessions, 2026-12-10).

use std::path::PathBuf;

use serde_json::Value;

use super::process::CliCommand;
use super::{
    BackgroundTask, ContextCategory, Effort, McpServerStatus, PermissionMode, ProviderEvent,
    Subagent, Usage, now_ms, shorten, tool_detail,
};

/// Tools the hub's chats add to Claude Code's default set (T-048): the task tools, which
/// headless `claude -p` leaves out, and the MCP resource tools, which the probe can't see
/// because it starts no MCP servers. Names Claude Code doesn't know are ignored by it.
const EXTRA_TOOLS: [&str; 6] = [
    "TaskCreate",
    "TaskUpdate",
    "TaskList",
    "ListMcpResourcesTool",
    "ReadMcpResourceTool",
    "ReadMcpResourceDirTool",
];

/// Claude Code's default built-in tools once read, and when the last failed read was (so a
/// failure is retried, but at most once a minute).
static DEFAULT_TOOLS: std::sync::Mutex<(Option<Vec<String>>, Option<std::time::Instant>)> =
    std::sync::Mutex::new((None, None));

/// Reads Claude Code's default built-in tools from the `system/init` line of a throwaway run,
/// then ends its whole process tree, and caches them. Isolated: no settings, hooks, plugins or
/// MCP servers of the owner's are loaded, the run points at a closed local port with a dummy
/// token and no provider switches, keeps no session file, and is stopped right after `init`,
/// so no request leaves the PC. Called on a background thread from `lib.rs`, and again by
/// `chat_tools_arg` if that read failed.
pub fn probe_default_tools(program: PathBuf) {
    let tools = read_default_tools(program);
    let mut cache = DEFAULT_TOOLS.lock().unwrap_or_else(|e| e.into_inner());
    match tools {
        Some(t) => *cache = (Some(t), None),
        None => cache.1 = Some(std::time::Instant::now()),
    }
}

fn read_default_tools(program: PathBuf) -> Option<Vec<String>> {
    use std::sync::mpsc::RecvTimeoutError;
    use std::time::{Duration, Instant};
    let cmd = CliCommand {
        program,
        args: [
            "-p",
            "--no-session-persistence",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--output-format",
            "stream-json",
            "--verbose",
        ]
        .iter()
        .map(Into::into)
        .collect(),
        cwd: std::env::temp_dir(),
        stdin: b"hi".to_vec(),
        env_remove: vec![
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_MODEL",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDE_CODE_USE_BEDROCK",
            "CLAUDE_CODE_USE_VERTEX",
            "CLAUDE_CODE_USE_FOUNDRY",
        ],
        env: vec![
            ("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:9".into()),
            ("ANTHROPIC_AUTH_TOKEN".into(), "hub-tool-probe".into()),
            (
                "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC".into(),
                "1".into(),
            ),
        ],
    };
    let parser: super::process::LineParser = Box::new(|line: &str| {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        if v["type"] != "system" || v["subtype"] != "init" {
            return Vec::new();
        }
        let tools: Vec<String> = v["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t.as_str())
            .filter(|t| {
                !t.starts_with("mcp__")
                    && !t.is_empty()
                    && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            })
            .map(str::to_string)
            .collect();
        vec![ProviderEvent::TextDelta {
            text: tools.join(","),
        }]
    });
    let limits = super::process::Limits {
        idle: Duration::from_secs(30),
        grace: Duration::from_secs(1),
        raw_lines: false,
        stderr_lines: false,
    };
    let task = super::process::start(cmd, parser, limits).ok()?;
    let (events, stop) = task.into_parts();
    let deadline = Instant::now() + Duration::from_secs(30);
    let found = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match events.recv_timeout(left) {
            Ok(ProviderEvent::TextDelta { text }) => break Some(text),
            Ok(ev) if ev.is_terminal() => break None,
            Ok(_) => continue,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => break None,
        }
    };
    stop();
    let tools: Vec<String> = found?.split(',').map(str::to_string).collect();
    // Too short to be the real default set: don't narrow the chats' tools to it.
    (tools.len() >= 8 && tools.iter().any(|t| t == "Read")).then_some(tools)
}

/// `--tools` for a hub chat: the default set plus the task tools, when the probe has run and
/// the default set lacks them; `None` keeps Claude Code's own default. Called by
/// `chats::runs::plan_run` for new and resumed Claude Code chats.
pub fn chat_tools_arg(program: &std::path::Path) -> Option<String> {
    let cached = {
        let cache = DEFAULT_TOOLS.lock().unwrap_or_else(|e| e.into_inner());
        let retry_due = cache
            .1
            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(60));
        match &cache.0 {
            Some(t) => Some(Some(t.clone())),
            None if retry_due => None,
            None => Some(None),
        }
    };
    // Not read yet, or the last read failed a minute or more ago: read now (about half a second).
    let tools = match cached {
        Some(t) => t,
        None => {
            probe_default_tools(program.to_path_buf());
            DEFAULT_TOOLS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .0
                .clone()
        }
    }?;
    let mut all = tools.clone();
    for t in EXTRA_TOOLS {
        if !all.iter().any(|x| x == t) {
            all.push(t.to_string());
        }
    }
    (all.len() > tools.len()).then(|| all.join(","))
}

/// Appended to a hub chat's system prompt with the task tools (T-048), so models that don't
/// reach for them on their own (local ones especially) keep the chat's Tasks box filled. It is
/// part of the instructions, not a message: it shows in no transcript or session file.
const TASK_NUDGE: &str = "When a request takes three or more steps, start by planning it \
with TaskCreate (one task per step), then keep each task's status current with TaskUpdate as \
you work: in_progress when you start it, completed when it is done. Skip this for quick \
questions and one-step changes.";

/// Appended to every hub chat's system prompt (T-126). Models waiting on their own background
/// work sometimes started Monitors that only sleep, many a minute, each a live row in the chat's
/// Subagents list, and stopping them mid-turn is what used to leave a chat "Working". The CLI
/// wakes the agent itself when a task ends, so no timer is needed. Part of the instructions.
const WAIT_NUDGE: &str = "To wait for your own background command, subagent or test run, end \
your turn: you are woken when it finishes. Or read its output once. Never start a Monitor or \
background command that only sleeps (such as `sleep 300; echo done`), and never keep starting \
new ones; a Monitor is for real events, such as a log line or a file change. When you brief a \
subagent, tell it the same.";

/// Seen with Haiku (T-127): after Stop interrupted an answer while a background task ran, the
/// CLI's own next turn (woken by the task's end) carried out the stopped request anyway. The hub
/// cannot add text to a turn the CLI starts itself, so the instructions say it. Part of them.
pub(crate) const INTERRUPT_NUDGE: &str = "A user message reading \"[Request interrupted by user]\" means \
the user stopped the request before it: treat that request as cancelled. In later turns, also \
when a background task or subagent wakes you, do not carry it out or continue it unless the user \
asks for it again; only deal with what woke you.";
/// Fast mode for Claude Code runs (T-089): the owner's switch in the model menu, kept here so
/// every run the hub starts reads it. Sent as the `fastMode` setting in the run's own
/// `--settings` JSON; the CLI decides whether the model and account allow it.
static FAST_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_fast_mode(on: bool) {
    FAST_MODE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Turns on `fastMode` in the command's `--settings` JSON when the owner switched it on.
/// Called for Claude plan models only: a Local · API model has no fast mode.
pub fn apply_fast_mode(cmd: &mut CliCommand) {
    if !FAST_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(i) = cmd.args.iter().position(|a| a == "--settings")
        && let Some(json) = cmd.args.get_mut(i + 1)
        && let Some(text) = json.to_str()
        && let Ok(mut v) = serde_json::from_str::<serde_json::Value>(text)
        && let Some(obj) = v.as_object_mut()
    {
        obj.insert("fastMode".into(), serde_json::Value::Bool(true));
        *json = v.to_string().into();
    }
}

/// Pure helper for `add_chat_tools`: appends browser flags, optional `--tools`, the shared chat
/// guide, waiting/interrupt nudges, and (when on) the next-message instruction without probing
/// the CLI or touching the global `DEFAULT_TOOLS` cache.
fn add_chat_tools_with(cmd: &mut CliCommand, tools: Option<String>) {
    // The browser panel's tools (T-067); empty when its MCP server isn't running.
    cmd.args
        .extend(crate::browser::claude_args().into_iter().map(Into::into));
    // File paths, charts and pictures, the same in every hub chat (T-089, T-121), plus the
    // waiting and interrupt rules for Claude Code's background tasks (T-126, T-127).
    let guide = super::chat_guide::claude_code();
    let mut prompt = format!("{guide}\n\n{WAIT_NUDGE}\n\n{INTERRUPT_NUDGE}");
    if let Some(tools) = tools {
        cmd.args.extend(["--tools".into(), tools.into()]);
        prompt = format!("{TASK_NUDGE}\n\n{prompt}");
    }
    // The next-message suggestion (T-101), written inline by the chat's own model.
    let prompt = crate::chats::next_prompt::append_to_system(prompt);
    cmd.args
        .extend(["--append-system-prompt".into(), prompt.into()]);
}

/// Adds `chat_tools_arg`, the task nudge, the shared chat guide, the waiting and interrupt
/// nudges, and (when on) the next-message instruction to a hub chat's Claude Code command.
/// Called by `chats::runs` for every chat session it starts or resumes; build-job workers keep
/// Claude Code's default. Without the task tools (the tool probe failed) the task nudge is left out.
pub fn add_chat_tools(cmd: &mut CliCommand) {
    let tools = chat_tools_arg(&cmd.program);
    add_chat_tools_with(cmd, tools);
}

/// `claude -p --resume <id> ...` with the prompt on stdin, run in the chat's own folder.
/// The session keeps its own model; `CLAUDECODE` is dropped so a hub started from a
/// Claude Code terminal doesn't make the child think it is nested.
pub fn command(
    program: PathBuf,
    session_id: &str,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
) -> CliCommand {
    build(program, cwd, prompt, mode, &["--resume", session_id], false)
}

/// Like `command`, for `process::start_interactive` (T-055): the CLI reads stream-json on
/// stdin, which stays open, so the hub can send `stop_task` while background tasks run.
/// The first stdin lines are the `initialize` request and the prompt.
pub fn command_interactive(
    program: PathBuf,
    session_id: &str,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
) -> CliCommand {
    build(program, cwd, prompt, mode, &["--resume", session_id], true)
}

/// The stdin of an interactive run: an `initialize` request that declares the hub renders a
/// per-task stop control (so Stop on the turn spares background tasks), then the prompt as a
/// user message. One JSON object per line.
fn interactive_input(prompt: &str) -> Vec<u8> {
    let init = serde_json::json!({
        "type": "control_request",
        "request_id": "hub-init",
        "request": { "subtype": "initialize", "perTaskStopAffordance": true },
    });
    let message = serde_json::json!({
        "type": "user",
        "message": { "role": "user", "content": prompt },
    });
    format!("{init}\n{message}\n").into_bytes()
}

/// Turns a finished one-shot Claude Code command (`command`, `new_command`, plus whatever a
/// caller added, such as `--model` or provider settings) into its streaming-input form, for
/// `process::start_interactive` (T-055). The prompt on stdin becomes the `initialize` request
/// and a user message, and `--input-format stream-json` goes in front of `--output-format`.
/// A command that already is interactive is left alone.
pub fn make_interactive(cmd: &mut CliCommand) {
    if cmd.args.iter().any(|a| a == "--input-format") {
        return;
    }
    // In front of the `--settings` pair when there is one (the direct form builds it that way).
    let before = cmd
        .args
        .iter()
        .position(|a| a == "--settings")
        .or_else(|| cmd.args.iter().position(|a| a == "--output-format"));
    if let Some(at) = before {
        // The CLI echoes each user line back as it reads it, so a message sent while the
        // reply runs (T-110) is known to have reached Claude.
        cmd.args.insert(at, "--replay-user-messages".into());
        cmd.args.insert(at, "stream-json".into());
        cmd.args.insert(at, "--input-format".into());
        let prompt = String::from_utf8_lossy(&cmd.stdin).into_owned();
        cmd.stdin = interactive_input(&prompt);
    }
}

/// The line that sends the owner's message into a running reply (T-110), for
/// `Control::send_line`. `priority: "next"` has Claude read it as soon as the running tool
/// calls finish, in the same turn; if the turn ends first, it starts the next turn. `id` is a
/// UUID; the CLI echoes it back (`--replay-user-messages`) when Claude reads the message.
pub fn steer_line(id: &str, text: &str) -> String {
    serde_json::json!({
        "type": "user",
        "uuid": id,
        "priority": "next",
        "parent_tool_use_id": null,
        "message": { "role": "user", "content": text },
    })
    .to_string()
}

/// The line that stops one background task, for `Control::send_line` (T-055). The CLI answers
/// with a `task_notification` of status "stopped" and a new, shorter task list.
pub fn stop_request(task_id: &str) -> String {
    serde_json::json!({
        "type": "control_request",
        "request_id": format!("hub-stop-{task_id}"),
        "request": { "subtype": "stop_task", "task_id": task_id },
    })
    .to_string()
}

/// The line that interrupts the CLI's running turn without ending its process (T-127), so Stop
/// on an answer given while background tasks run spares those tasks. Sent by `cancel_chat_run`.
pub fn interrupt_request() -> String {
    serde_json::json!({
        "type": "control_request",
        "request_id": "hub-interrupt",
        "request": { "subtype": "interrupt" },
    })
    .to_string()
}

/// Whether a `Failed` error is how the parser reports an interrupted turn: a `result` of
/// subtype `error_during_execution` with no text (see `result`). Only that failure becomes a
/// stop after a hub interrupt (T-127); any other one keeps its message.
pub fn is_interrupted_result(error: &str) -> bool {
    error == "Claude Code ended with error_during_execution"
}

/// Request id of the `get_context_usage` line the hub sends as a reply ends (T-074).
const CONTEXT_REQUEST_ID: &str = "hub-context";
/// Request id of the `mcp_status` line sent after a reconnect (T-074).
const MCP_STATUS_REQUEST_ID: &str = "hub-mcp-status";

/// Asks the CLI what fills the context window (T-074). The answer is a `control_response`
/// the parser turns into `ContextUsage`. Sent by `process::start_interactive` as the reply ends.
pub fn context_request() -> String {
    serde_json::json!({
        "type": "control_request",
        "request_id": CONTEXT_REQUEST_ID,
        "request": { "subtype": "get_context_usage" },
    })
    .to_string()
}

/// The two lines that reconnect one MCP server (T-074): `mcp_reconnect`, then `mcp_status`,
/// whose answer (a `McpServers` event) carries the new state. The CLI handles them in order.
pub fn reconnect_requests(server: &str) -> [String; 2] {
    [
        serde_json::json!({
            "type": "control_request",
            "request_id": format!("hub-mcp-reconnect-{server}"),
            "request": { "subtype": "mcp_reconnect", "serverName": server },
        })
        .to_string(),
        serde_json::json!({
            "type": "control_request",
            "request_id": MCP_STATUS_REQUEST_ID,
            "request": { "subtype": "mcp_status" },
        })
        .to_string(),
    ]
}

/// A new session (T-011): `claude -p --model <alias> [--effort <level>] ...`. The new
/// session id arrives in the first `system/init` line.
pub fn new_command(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
    model: &str,
    effort: Option<Effort>,
) -> CliCommand {
    let mut extra = vec!["--model", model];
    if let Some(e) = effort {
        extra.extend(["--effort", e.word()]);
    }
    build(program, cwd, prompt, mode, &extra, false)
}

/// Gives a resumed chat its own level back, and its model when the session doesn't name one yet
/// (T-215): `--resume` keeps only the model, and takes the owner's default level. Called by
/// `chats::runs::send_chat_message`.
pub fn keep_choice(cmd: &mut CliCommand, model: Option<String>, effort: Option<Effort>) {
    if let Some(m) = model {
        cmd.args.extend(["--model".into(), m.into()]);
    }
    if let Some(e) = effort {
        cmd.args.extend(["--effort".into(), e.word().into()]);
    }
}

/// `new_command` for `process::start_interactive` (T-055); see `command_interactive`.
pub fn new_command_interactive(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
    model: &str,
    effort: Option<Effort>,
) -> CliCommand {
    let mut extra = vec!["--model", model];
    if let Some(e) = effort {
        extra.extend(["--effort", e.word()]);
    }
    build(program, cwd, prompt, mode, &extra, true)
}

/// Keeps a read-only run on Haiku. Claude Code runs the exact alias `haiku` on Sonnet in Plan
/// mode (seen in 2.1.90 and 2.1.354); it matches aliases in any case but makes that switch only
/// for the lowercase one, so `Haiku` stays on whatever Haiku the installed version uses.
pub fn keep_haiku_in_plan(cmd: &mut CliCommand) {
    let after = |flag: &str| cmd.args.iter().position(|a| a == flag).map(|i| i + 1);
    if let (Some(mode), Some(model)) = (after("--permission-mode"), after("--model"))
        && cmd.args.get(mode).is_some_and(|m| m == "plan")
        && let Some(arg) = cmd.args.get_mut(model)
        && arg == "haiku"
    {
        *arg = "Haiku".into();
    }
}

/// Name of the hub's approval MCP server in a run's `--mcp-config` (T-065).
pub const APPROVAL_SERVER: &str = "hub_approval";
/// Its one tool, which Claude Code calls for every permission request.
pub const APPROVAL_TOOL: &str = "approve";

/// True for the modes whose permission requests go to the owner: Ask (every edit and risky
/// command) and Plan (the `ExitPlanMode` plan approval). Other modes never ask.
pub fn asks_owner(mode: PermissionMode) -> bool {
    matches!(mode, PermissionMode::Ask | PermissionMode::Plan)
}

/// Points a run's permission requests at the hub's approval server (T-065): adds
/// `--mcp-config <mcp_config>` and `--permission-prompt-tool mcp__hub_approval__approve` when
/// `mode` asks the owner, and returns whether it did. The config file must already hold the
/// `hub_approval` entry plus any servers the run had (`approvals::Approvals::open` merges
/// them), so the run passes only this one `--mcp-config`.
pub fn add_approval_tool(
    cmd: &mut CliCommand,
    mode: PermissionMode,
    mcp_config: &std::path::Path,
) -> bool {
    if !asks_owner(mode) {
        return false;
    }
    add_question_tool(cmd, mcp_config, true);
    true
}

/// Points a run at the approval server whatever its mode, and lets the agent use the question
/// tool (see `allow_question_tool`). In a mode that never asks the owner the broker refuses
/// everything but questions.
pub fn add_question_tool(cmd: &mut CliCommand, mcp_config: &std::path::Path, with_plan: bool) {
    add_prompt_tool(cmd, mcp_config);
    allow_question_tool(cmd, with_plan);
}

/// Only the permission requests, without the tools that ask the owner a question or for a plan's
/// approval: for a subagent (T-209).
pub fn add_prompt_tool(cmd: &mut CliCommand, mcp_config: &std::path::Path) {
    cmd.args.extend([
        "--mcp-config".into(),
        mcp_config.as_os_str().to_owned(),
        "--permission-prompt-tool".into(),
        format!("mcp__{APPROVAL_SERVER}__{APPROVAL_TOOL}").into(),
    ]);
}

/// The default tool list the hub narrows a chat to has neither `AskUserQuestion` nor
/// `ExitPlanMode`: the CLI offers them only when a permission prompt tool is set. With the approval
/// tool armed, add both to `--tools` so the agent can ask the owner with a question card (T-089)
/// and submit its plan for approval with the plan card (T-065) instead of in plain text.
fn allow_question_tool(cmd: &mut CliCommand, with_plan: bool) {
    let Some(i) = cmd.args.iter().position(|a| a == "--tools") else {
        return;
    };
    let Some(list) = cmd.args.get(i + 1).and_then(|a| a.to_str()) else {
        return;
    };
    let mut list = list.to_string();
    let wanted: &[&str] = if with_plan {
        &["AskUserQuestion", "ExitPlanMode"]
    } else {
        &["AskUserQuestion"]
    };
    for tool in wanted {
        if !list.split(',').any(|t| t == *tool) {
            list = format!("{list},{tool}");
        }
    }
    cmd.args[i + 1] = list.into();
}

fn build(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
    extra: &[&str],
    interactive: bool,
) -> CliCommand {
    let mode = match mode {
        // This CLI has no `default` mode: `manual` asks for every edit and risky command,
        // through the permission prompt tool in headless runs (T-065).
        PermissionMode::Ask => "manual",
        PermissionMode::Auto => "auto",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::FullAccess => "bypassPermissions",
    };
    let mut args = vec!["-p"];
    args.extend_from_slice(extra);
    if interactive {
        // `--replay-user-messages`: see `make_interactive` (T-110).
        args.extend(["--input-format", "stream-json", "--replay-user-messages"]);
    }
    args.extend([
        // Current models stream their thinking with empty text unless summaries are asked
        // for (T-062). Applies to this process only; the owner's settings files are untouched.
        "--settings",
        r#"{"showThinkingSummaries":true}"#,
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--permission-mode",
        mode,
    ]);
    CliCommand {
        program,
        args: args.iter().map(Into::into).collect(),
        cwd,
        stdin: if interactive {
            interactive_input(prompt)
        } else {
            prompt.as_bytes().to_vec()
        },
        env_remove: vec!["CLAUDECODE", "CLAUDE_CODE_ENTRYPOINT"],
        env: Vec::new(),
    }
}

/// Line parser state: output tokens of the finished messages of this reply, so the
/// running count keeps growing across tool turns, plus the input and cache-read tokens of
/// every API call so far (each call's `message_start` carries them). Reporting input as
/// the run goes lets a job's token limit stop a Claude Code worker partway, not only when
/// its final `result` arrives.
#[derive(Debug, Default)]
pub struct Parser {
    output_done: u64,
    output_current: u64,
    input_done: u64,
    cache_done: u64,
    cache_write_done: u64,
    /// The `system/init` line said this Claude Code's `total_cost_usd` counts a resumed
    /// session's earlier spend too (2.1.277 and later, T-073).
    session_cost: bool,
    /// The usage of the earlier `result` lines of this process. An interactive run (stream-json
    /// input) ends each turn with a result that counts only that turn, while every Usage event
    /// this parser sends is a running total for the whole process.
    results_done: Usage,
    /// The input a server estimated when the message opened, until its real count comes.
    estimate: Option<u64>,
    /// The session's task list so far (T-048); seeded from the session file on a resume.
    tasks: super::tasks::TaskBoard,
    /// The background tasks last reported (T-055), so an unchanged list isn't sent again.
    background: Vec<BackgroundTask>,
    /// A resumed session told us a task from the earlier session never finished (T-055). The CLI
    /// answers that notice with an empty `result` (no turns, no usage) before it starts the
    /// prompt's own turn, so that one result is not the end of the reply.
    skip_empty_result: bool,
    /// The first `system/init` line arrived. A `task_notification` before it is the resume notice
    /// (T-122): Claude Code 2.1.334 dropped its `reason: "unfinished_at_resume"` field.
    init_seen: bool,
    /// Subagents spawned through the `Agent` tool, by tool-call id (T-087).
    subagents: std::collections::HashMap<String, Subagent>,
    /// Background subagents seen in a `background_tasks_changed` list; one that later leaves
    /// the list has finished (T-087).
    bg_listed: std::collections::HashSet<String>,
    /// Task ids from `task_started`, by the tool-call id that started the task (T-126). A
    /// subagent's task ends with a `task_notification` naming that call: the exact end signal,
    /// where `bg_listed` has to match on the description.
    task_ids: std::collections::HashMap<String, String>,
    /// Tool and detail of the steps still without a result, by tool-call id (T-207).
    open_steps: std::collections::HashMap<String, (String, String)>,
}

/// The error of a `tool_result` block when a command ran and failed, else None (T-207): its
/// "Exit code 1" line and the end of its output. Claude Code also marks refused steps and wrong
/// tool input as errors; those don't start with an exit code. Called by `Parser` for a live reply
/// and by `chats::claude` for a saved one.
pub fn command_failure(block: &Value) -> Option<String> {
    if block["is_error"] != true {
        return None;
    }
    let text = block["content"]
        .as_str()
        .or_else(|| block["content"][0]["text"].as_str())?;
    let (code, output) = text.split_once('\n').unwrap_or((text, ""));
    let code = code.strip_prefix("Exit code ")?.trim().parse().ok()?;
    Some(super::exit_failure(code, output))
}

impl Parser {
    /// A parser that continues `board`, the task list a resumed session already has, so its
    /// `TaskUpdate` ids line up. Called by `chats::runs::plan_run`.
    pub fn with_tasks(board: super::tasks::TaskBoard) -> Self {
        Self {
            tasks: board,
            ..Self::default()
        }
    }

    /// One stdout line to events. Unknown or malformed lines give none. Lines from
    /// subagents (`parent_tool_use_id` set) are skipped: the chat shows the main agent.
    pub fn line(&mut self, line: &str) -> Vec<ProviderEvent> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        if !v["parent_tool_use_id"].is_null() {
            // A subagent's own line: it only moves that subagent's progress (T-087).
            return match v["parent_tool_use_id"].as_str() {
                Some(parent) => self.subagent_line(parent, &v),
                None => Vec::new(),
            };
        }
        match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => {
                self.init_seen = true;
                self.session_cost = v["claude_code_version"]
                    .as_str()
                    .is_some_and(counts_session_cost);
                let mut out = vec![ProviderEvent::Started {
                    model: v["model"].as_str().unwrap_or_default().to_string(),
                    session_id: v["session_id"].as_str().unwrap_or_default().to_string(),
                }];
                if let Some(source) = v["apiKeySource"].as_str() {
                    out.push(ProviderEvent::Billing {
                        api_key: api_key_billed(source),
                    });
                }
                out.extend(mcp_servers(&v["mcp_servers"]));
                out
            }
            Some("control_response") => match v["response"]["request_id"].as_str() {
                Some(CONTEXT_REQUEST_ID) => context_usage(&v["response"]["response"]),
                Some(MCP_STATUS_REQUEST_ID) => {
                    mcp_servers(&v["response"]["response"]["mcpServers"])
                }
                _ => Vec::new(),
            },
            Some("system") if v["subtype"] == "background_tasks_changed" => {
                self.background_tasks(&v)
            }
            // The resume notice: named by older CLIs, and the only notice that comes before
            // `init` in newer ones, which no longer name it (T-122). A task ending later in the
            // run is reported after `init` and must not hide that run's real end.
            Some("system")
                if v["subtype"] == "task_notification"
                    && (v["reason"] == "unfinished_at_resume" || !self.init_seen) =>
            {
                self.skip_empty_result = true;
                Vec::new()
            }
            Some("system") if v["subtype"] == "task_started" => self.task_started(&v),
            Some("system") if v["subtype"] == "task_updated" => self.task_updated(&v),
            Some("system") if v["subtype"] == "task_notification" => {
                match v["tool_use_id"].as_str() {
                    Some(call) => self.task_ended(call, v["status"].as_str().unwrap_or_default()),
                    None => Vec::new(),
                }
            }
            Some("stream_event") => {
                // The turn has started: a resume notice's empty result can't come any more.
                self.skip_empty_result = false;
                self.stream_event(&v["event"])
            }
            Some("assistant") => {
                self.skip_empty_result = false;
                let mut out = Vec::new();
                let mut tasks_changed = false;
                for b in v["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|b| b["type"] == "tool_use")
                {
                    let tool = b["name"].as_str().unwrap_or("tool");
                    if matches!(tool, "Agent" | "Task")
                        && let Some(id) = b["id"].as_str()
                    {
                        out.extend(self.spawn_subagent(id, &b["input"]));
                    }
                    tasks_changed |= self.tasks.apply(tool, &b["input"]);
                    let detail = tool_detail(&b["input"]);
                    if let Some(id) = b["id"].as_str() {
                        self.open_steps
                            .insert(id.to_string(), (tool.to_string(), detail.clone()));
                    }
                    out.push(ProviderEvent::ToolUse {
                        tool: tool.to_string(),
                        detail,
                        summary: super::step_summary(&b["input"]),
                    });
                }
                if tasks_changed {
                    out.push(ProviderEvent::Tasks {
                        tasks: self.tasks.tasks(),
                    });
                }
                out
            }
            // A user line echoed back as Claude reads it (`--replay-user-messages`): for a
            // message sent while the reply runs (T-110), the hub clears its "Steering" tag.
            // The prompt's own echo carries an id the hub never gave out; the chat ignores it.
            Some("user") if v["isReplay"] == true => v["uuid"]
                .as_str()
                .map(|id| ProviderEvent::SteerRead { id: id.to_string() })
                .into_iter()
                .collect(),
            Some("user") => self.tool_results(&v),
            Some("result") => {
                // The empty result that answers a resume notice isn't the reply (T-055).
                if self.skip_empty_result
                    && v["subtype"] == "success"
                    && v["is_error"] != true
                    && v["num_turns"] == 0
                {
                    self.skip_empty_result = false;
                    return Vec::new();
                }
                // A foreground subagent still open when the reply ends was cut off (T-087).
                let mut out = self.sweep_subagents();
                // A reply that ended normally is done with its team-progress plan (T-048).
                let ok = v["subtype"] == "success" && v["is_error"] != true;
                if ok && self.tasks.finish_progress() {
                    out.push(ProviderEvent::Tasks {
                        tasks: self.tasks.tasks(),
                    });
                }
                let mut tail = result(&v, self.session_cost);
                if let Some(ProviderEvent::Usage(turn)) = tail.first_mut() {
                    let mut total = self.results_done;
                    total.add(*turn);
                    self.results_done = total;
                    *turn = total.max(self.running());
                }
                out.extend(tail);
                out
            }
            Some("rate_limit_event") => {
                // Records Claude Code's quota for the Usage tab; no chat event.
                crate::usage::quota::note_claude_rate_limit(&v["rate_limit_info"]);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// `system/background_tasks_changed` lists every live background task (a shell command or
    /// a subagent) and replaces the previous list. Entries the CLI marks `ambient` (watchers
    /// that are not activity) are left out. Only a changed list is reported (T-055).
    fn background_tasks(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let list: Vec<BackgroundTask> = v["tasks"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|t| t["ambient"] != true)
            .filter_map(|t| {
                Some(BackgroundTask {
                    id: t["task_id"].as_str()?.to_string(),
                    kind: t["task_type"].as_str().unwrap_or_default().to_string(),
                    description: t["description"].as_str().unwrap_or_default().to_string(),
                    status: "running".to_string(),
                    started_ms: t["start_time"].as_u64().unwrap_or(0),
                    output_file: None,
                })
            })
            .collect();
        if list == self.background {
            return Vec::new();
        }
        self.background = list.clone();
        let mut out = self.background_subagents(&list);
        out.push(ProviderEvent::BackgroundTasks { tasks: list });
        out
    }

    /// `system/task_started`: remembers which task a tool call started, and a subagent started
    /// in the background is a background one from now on (T-126).
    fn task_started(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let (Some(task), Some(call)) = (v["task_id"].as_str(), v["tool_use_id"].as_str()) else {
            return Vec::new();
        };
        self.task_ids.insert(call.to_string(), task.to_string());
        if v["is_backgrounded"] == true {
            return self.change_subagent(call, |s| s.background = true);
        }
        Vec::new()
    }

    /// `system/task_updated`: a patch to a started task. A subagent's call moved to the
    /// background keeps it running past its tool result; a final status ends it (T-126).
    fn task_updated(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let Some(task) = v["task_id"].as_str() else {
            return Vec::new();
        };
        let Some(call) = self
            .task_ids
            .iter()
            .find(|(_, t)| t.as_str() == task)
            .map(|(c, _)| c.clone())
        else {
            return Vec::new();
        };
        let patch = &v["patch"];
        let mut out = Vec::new();
        if patch["is_backgrounded"] == true {
            out.extend(self.change_subagent(&call, |s| s.background = true));
        }
        if let Some(status) = patch["status"].as_str() {
            out.extend(self.task_ended(&call, status));
        }
        out
    }

    /// A task started by the tool call `call` ended with `status` (`task_notification`, or a
    /// final status in `task_updated`). For a subagent this is its exact end: done when
    /// completed, failed when it failed or was stopped. Other statuses change nothing (T-126).
    fn task_ended(&mut self, call: &str, status: &str) -> Vec<ProviderEvent> {
        let end = match status {
            "completed" => "done",
            "failed" | "killed" | "stopped" | "cancelled" | "error" => "failed",
            _ => return Vec::new(),
        };
        self.bg_listed.remove(call);
        self.change_subagent(call, |s| s.status = end.into())
    }

    /// Records a new subagent from an `Agent` tool call and reports it as "spawning" (T-087).
    /// Called by `line` for the main agent's `assistant` lines.
    fn spawn_subagent(&mut self, id: &str, input: &Value) -> Vec<ProviderEvent> {
        let text = input["description"]
            .as_str()
            .filter(|d| !d.trim().is_empty())
            .or_else(|| input["prompt"].as_str())
            .unwrap_or("Subagent");
        let sub = Subagent {
            hub: None,
            id: id.to_string(),
            agent_type: input["subagent_type"]
                .as_str()
                .unwrap_or("general-purpose")
                .to_string(),
            description: shorten(text.lines().next().unwrap_or(text).trim(), 80),
            status: "spawning".to_string(),
            started_ms: now_ms(),
            activity: String::new(),
            background: input["run_in_background"] == true,
        };
        self.subagents.insert(id.to_string(), sub.clone());
        vec![ProviderEvent::Subagent(sub)]
    }

    /// Applies `change` to the tracked subagent `id` and reports it if it differs afterwards.
    fn change_subagent(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Subagent),
    ) -> Vec<ProviderEvent> {
        let Some(sub) = self.subagents.get_mut(id) else {
            return Vec::new();
        };
        let before = sub.clone();
        // A subagent that ended stays ended: a repeated result must not reopen or flip it.
        if matches!(sub.status.as_str(), "done" | "failed") {
            return Vec::new();
        }
        change(sub);
        if *sub == before {
            Vec::new()
        } else {
            vec![ProviderEvent::Subagent(sub.clone())]
        }
    }

    /// A line the subagent `parent` wrote: its newest tool call becomes its activity and it is
    /// "running" (T-087). Text and other lines change nothing.
    fn subagent_line(&mut self, parent: &str, v: &Value) -> Vec<ProviderEvent> {
        if v["type"] != "assistant" {
            return Vec::new();
        }
        let last = v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .rfind(|b| b["type"] == "tool_use")
            .map(|b| {
                let d = tool_detail(&b["input"]);
                format!("{} {d}", b["name"].as_str().unwrap_or("tool"))
                    .trim()
                    .to_string()
            });
        self.change_subagent(parent, |s| {
            if s.status == "spawning" {
                s.status = "running".into();
            }
            if let Some(a) = last {
                s.activity = shorten(&a, 80);
            }
        })
    }

    /// A `user` line of the main agent carries tool results. A failed command marks its step
    /// (T-207). An `Agent` call's result ends its
    /// subagent (done, or failed on an error). A background subagent's result only says it
    /// started, so it stays running until it leaves the background list (T-087).
    fn tool_results(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let mut out = Vec::new();
        for b in v["message"]["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|b| b["type"] == "tool_result")
        {
            let Some(id) = b["tool_use_id"].as_str() else {
                continue;
            };
            if let Some((tool, detail)) = self.open_steps.remove(id)
                && let Some(error) = command_failure(b)
            {
                out.push(ProviderEvent::ToolFailed {
                    tool,
                    detail,
                    error,
                });
            }
            let failed = b["is_error"] == true;
            out.extend(self.change_subagent(id, |s| {
                s.status = if failed {
                    "failed"
                } else if s.background {
                    "running"
                } else {
                    "done"
                }
                .into();
            }));
        }
        out
    }

    /// A reply that ended without a result for a foreground subagent (a cut-off run) leaves it
    /// unfinished: mark it failed so the card doesn't keep counting it as live (T-087).
    fn sweep_subagents(&mut self) -> Vec<ProviderEvent> {
        let ids: Vec<String> = self
            .subagents
            .values()
            .filter(|s| !s.background && matches!(s.status.as_str(), "spawning" | "running"))
            .map(|s| s.id.clone())
            .collect();
        ids.iter()
            .flat_map(|id| self.change_subagent(id, |s| s.status = "failed".into()))
            .collect()
    }

    /// Background subagents leave the list when they end: one that was listed and now is not
    /// has finished (T-087). Matched by description, the only thing both lists share. A
    /// subagent started in the foreground that shows up in the list was moved to the
    /// background (the CLI does that to a long call): it is a background one from then on, so
    /// its tool result ("moved to the background") doesn't end it (T-100).
    fn background_subagents(&mut self, list: &[BackgroundTask]) -> Vec<ProviderEvent> {
        let ids: Vec<(String, String)> = self
            .subagents
            .values()
            .filter(|s| s.background || matches!(s.status.as_str(), "spawning" | "running"))
            .map(|s| (s.id.clone(), s.description.clone()))
            .collect();
        let mut out = Vec::new();
        for (id, description) in ids {
            let task = self.task_ids.get(&id);
            let listed = list.iter().any(|t| {
                // By its task id when `task_started` named it (T-126), else by description.
                match task {
                    Some(task) => t.id == *task,
                    None => {
                        t.kind == "local_agent"
                            && shorten(t.description.lines().next().unwrap_or_default().trim(), 80)
                                == description
                    }
                }
            });
            if listed {
                out.extend(self.change_subagent(&id, |s| s.background = true));
                self.bg_listed.insert(id);
            } else if self.bg_listed.remove(&id) {
                out.extend(self.change_subagent(&id, |s| {
                    if s.status == "running" || s.status == "spawning" {
                        s.status = "done".into();
                    }
                }));
            }
        }
        out
    }

    /// The streamed usage of the whole process so far.
    fn running(&self) -> Usage {
        Usage {
            input_tokens: self.input_done,
            output_tokens: self.output_done + self.output_current,
            cache_read_tokens: self.cache_done,
            cache_write_tokens: self.cache_write_done,
        }
    }

    fn running_usage(&self) -> ProviderEvent {
        ProviderEvent::Usage(self.running())
    }

    fn stream_event(&mut self, e: &Value) -> Vec<ProviderEvent> {
        match e["type"].as_str() {
            Some("content_block_delta") if e["delta"]["type"] == "text_delta" => {
                match e["delta"]["text"].as_str() {
                    Some(t) if !t.is_empty() => vec![ProviderEvent::TextDelta {
                        text: t.to_string(),
                    }],
                    _ => Vec::new(),
                }
            }
            // Said at once: the thought's summary can lag by seconds or never come (T-116).
            Some("content_block_start") if e["content_block"]["type"] == "thinking" => {
                vec![ProviderEvent::ThinkingStarted]
            }
            // Readable only with `showThinkingSummaries` (see `build`); empty text otherwise.
            Some("content_block_delta") if e["delta"]["type"] == "thinking_delta" => {
                match e["delta"]["thinking"].as_str() {
                    Some(t) if !t.is_empty() => vec![ProviderEvent::ThinkingDelta {
                        text: t.to_string(),
                    }],
                    _ => Vec::new(),
                }
            }
            Some("message_start") => {
                self.output_current = 0;
                let u = &e["message"]["usage"];
                let n = |k: &str| u[k].as_u64().unwrap_or(0);
                // Ollama opens with an estimate and no word on its cache, and gives the real
                // counts when the message ends: wait for those (T-135).
                self.estimate = (u["cache_read_input_tokens"].is_null()
                    && u["cache_creation_input_tokens"].is_null())
                .then(|| n("input_tokens"))
                .filter(|n| *n > 0);
                if self.estimate.is_some() {
                    return Vec::new();
                }
                let write = n("cache_creation_input_tokens");
                let input = n("input_tokens") + write;
                let cache = n("cache_read_input_tokens");
                if input + cache == 0 {
                    return Vec::new();
                }
                self.input_done += input;
                self.cache_done += cache;
                self.cache_write_done += write;
                vec![self.running_usage()]
            }
            Some("message_delta") => match e["usage"]["output_tokens"].as_u64() {
                Some(n) => {
                    if let Some(estimate) = self.estimate.take() {
                        let u = &e["usage"];
                        self.input_done += u["input_tokens"].as_u64().unwrap_or(estimate);
                        self.cache_done += u["cache_read_input_tokens"].as_u64().unwrap_or(0);
                    }
                    self.output_current = n;
                    vec![self.running_usage()]
                }
                None => Vec::new(),
            },
            Some("message_stop") => {
                self.output_done += self.output_current;
                self.output_current = 0;
                Vec::new()
            }
            _ => Vec::new(),
        }
    }
}

/// True when an `apiKeySource` means a per-token API key pays (T-073). `none` and
/// `claude.ai` are the owner's subscription sign-in; every other source (`ANTHROPIC_API_KEY`,
/// `apiKeyHelper`, a Console login's managed key, ...) is a key billed per token.
fn api_key_billed(source: &str) -> bool {
    !matches!(
        source.trim().to_ascii_lowercase().as_str(),
        "" | "none" | "claude.ai" | "claude_ai" | "oauth"
    )
}

/// True for Claude Code versions whose `total_cost_usd` includes a resumed session's earlier
/// spend: 2.1.277 and later (before that, each run counted only itself).
fn counts_session_cost(version: &str) -> bool {
    let mut parts = version
        .trim()
        .split(|c: char| !c.is_ascii_digit())
        .map(|p| p.parse::<u64>().unwrap_or(0));
    let v = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    v >= (2, 1, 277)
}

/// `[{name, status}, ...]` (the `mcp_servers` of `system/init`, or `mcpServers` of an
/// `mcp_status` answer) as one `McpServers` event; none when the list is missing or empty.
fn mcp_servers(list: &Value) -> Vec<ProviderEvent> {
    let servers: Vec<McpServerStatus> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(McpServerStatus {
                name: s["name"].as_str()?.to_string(),
                status: s["status"].as_str().unwrap_or("pending").to_string(),
            })
        })
        .collect();
    if servers.is_empty() {
        Vec::new()
    } else {
        vec![ProviderEvent::McpServers { servers }]
    }
}

/// The answer to `get_context_usage`: the categories of kind "used" (what the next request
/// carries; the deferred, buffer and free entries are not in the window now), empty ones left out.
fn context_usage(answer: &Value) -> Vec<ProviderEvent> {
    let categories: Vec<ContextCategory> = answer["categories"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["kind"] == "used")
        .filter_map(|c| {
            Some(ContextCategory {
                name: c["name"].as_str()?.to_string(),
                tokens: c["tokens"].as_u64().filter(|t| *t > 0)?,
            })
        })
        .collect();
    let window_tokens = answer["maxTokens"].as_u64().filter(|w| *w > 0);
    if categories.is_empty() && window_tokens.is_none() {
        Vec::new()
    } else {
        vec![ProviderEvent::ContextUsage {
            categories,
            window_tokens,
        }]
    }
}

/// The final `result` line: usage, the run's reported cost, refused steps, then exactly one
/// Done or Failed.
fn result(v: &Value, session_cost: bool) -> Vec<ProviderEvent> {
    let u = &v["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let mut out = vec![ProviderEvent::Usage(Usage {
        input_tokens: n("input_tokens") + n("cache_creation_input_tokens"),
        output_tokens: n("output_tokens"),
        cache_read_tokens: n("cache_read_input_tokens"),
        cache_write_tokens: n("cache_creation_input_tokens"),
    })];
    if let Some(total) = v["total_cost_usd"]
        .as_f64()
        .filter(|c| c.is_finite() && *c >= 0.0)
    {
        out.push(ProviderEvent::Cost {
            total_usd: total,
            session_total: session_cost,
        });
    }
    for d in v["permission_denials"].as_array().into_iter().flatten() {
        out.push(ProviderEvent::Refused {
            tool: d["tool_name"].as_str().unwrap_or("tool").to_string(),
            detail: tool_detail(&d["tool_input"]),
        });
    }
    let text = v["result"].as_str().unwrap_or_default();
    let ok = v["subtype"] == "success" && v["is_error"] != true;
    out.push(if ok {
        ProviderEvent::Done {
            response: text.to_string(),
        }
    } else {
        let error = if !text.trim().is_empty() {
            shorten(text, 300)
        } else {
            match v["subtype"].as_str() {
                Some("error_max_turns") => "Claude Code reached its turn limit".to_string(),
                Some(s) => format!("Claude Code ended with {s}"),
                None => "Claude Code ended with an error".to_string(),
            }
        };
        ProviderEvent::Failed { error }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-126: every hub chat is told to wait for its tasks' end, not to start sleep timers,
    /// whether or not the task tools could be read. Exercises `add_chat_tools_with` directly so
    /// the test never spawns a probe or mutates the process-global `DEFAULT_TOOLS` cache.
    #[test]
    fn every_chat_prompt_says_how_to_wait() {
        let blank_cmd = || CliCommand {
            program: "claude.exe".into(),
            args: Vec::new(),
            cwd: std::env::temp_dir(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };

        let mut without_tools = blank_cmd();
        add_chat_tools_with(&mut without_tools, None);
        assert!(!without_tools.args.iter().any(|a| a == "--tools"));
        let at = without_tools
            .args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .expect("a prompt is appended");
        let prompt = without_tools.args[at + 1].to_string_lossy();
        assert!(prompt.contains(WAIT_NUDGE), "{prompt}");
        assert!(prompt.contains(INTERRUPT_NUDGE));
        assert!(prompt.contains(&crate::providers::chat_guide::claude_code()));
        assert!(!prompt.contains(TASK_NUDGE));

        let mut with_tools = blank_cmd();
        add_chat_tools_with(&mut with_tools, Some("Read,TaskCreate".into()));
        assert!(with_tools.args.iter().any(|a| a == "--tools"));
        let at = with_tools
            .args
            .iter()
            .position(|a| a == "--append-system-prompt")
            .expect("a prompt is appended");
        let prompt = with_tools.args[at + 1].to_string_lossy();
        assert!(prompt.contains(TASK_NUDGE), "{prompt}");
        assert!(prompt.contains(WAIT_NUDGE), "{prompt}");
        assert!(prompt.contains(INTERRUPT_NUDGE));
        assert!(prompt.contains(&crate::providers::chat_guide::claude_code()));
    }

    #[test]
    fn input_tokens_are_reported_as_each_call_starts() {
        let mut p = Parser::default();
        let start = |input: u64, cache: u64| {
            format!(
                r#"{{"type":"stream_event","event":{{"type":"message_start","message":{{"usage":{{"input_tokens":{input},"cache_creation_input_tokens":5,"cache_read_input_tokens":{cache}}}}}}},"parent_tool_use_id":null}}"#
            )
        };
        let first = p.line(&start(100, 1000));
        assert_eq!(
            first,
            vec![ProviderEvent::Usage(Usage {
                input_tokens: 105,
                output_tokens: 0,
                cache_read_tokens: 1000,
                cache_write_tokens: 5,
            })]
        );
        p.line(r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":40}},"parent_tool_use_id":null}"#);
        p.line(
            r#"{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}"#,
        );
        let second = p.line(&start(20, 1100));
        assert_eq!(
            second,
            vec![ProviderEvent::Usage(Usage {
                input_tokens: 130,
                output_tokens: 40,
                cache_read_tokens: 2100,
                cache_write_tokens: 10,
            })]
        );
    }

    /// Shapes copied from a real resumed run (2026-12-10), content replaced.
    const RUN: &str = r#"{"type":"system","subtype":"hook_started","hook_name":"SessionStart"}
{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","cwd":"C:\\x","permissionMode":"acceptEdits","tools":["Read"],"apiKeySource":"ANTHROPIC_API_KEY","claude_code_version":"2.1.346"}
{"type":"stream_event","event":{"type":"message_start","message":{"id":"m1"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"thinking"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"Glob"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"pat"}},"parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Glob","input":{"pattern":"**/*"}}]},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":2,"output_tokens":300}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}
{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1"}]},"parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"C:\\sub\\a.txt"}}]},"parent_tool_use_id":"t9"}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"sub text"}},"parent_tool_use_id":"t9"}
{"type":"stream_event","event":{"type":"message_start","message":{"id":"m2"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"DO"}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"NE"}},"parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"text","text":"DONE"}]},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"message_delta","usage":{"output_tokens":5}},"parent_tool_use_id":null}
{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}
{"type":"rate_limit_event","rate_limit_info":{}}
not json at all
{"type":"result","subtype":"success","is_error":false,"result":"DONE","usage":{"input_tokens":4,"cache_creation_input_tokens":100,"cache_read_input_tokens":7000,"output_tokens":305},"total_cost_usd":0.0123,"permission_denials":[]}"#;

    fn parse_all(text: &str) -> Vec<ProviderEvent> {
        let mut p = Parser::default();
        text.lines().flat_map(|l| p.line(l)).collect()
    }

    #[test]
    fn maps_a_resumed_run() {
        let events = parse_all(RUN);
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "claude-haiku-5-5".into(),
                    session_id: "s1".into()
                },
                ProviderEvent::Billing { api_key: true },
                ProviderEvent::ThinkingStarted,
                ProviderEvent::ThinkingDelta { text: "hmm".into() },
                ProviderEvent::ToolUse {
                    tool: "Glob".into(),
                    detail: "**/*".into(),
                    summary: None
                },
                ProviderEvent::Usage(Usage {
                    output_tokens: 300,
                    ..Usage::default()
                }),
                ProviderEvent::TextDelta { text: "DO".into() },
                ProviderEvent::TextDelta { text: "NE".into() },
                ProviderEvent::Usage(Usage {
                    output_tokens: 305,
                    ..Usage::default()
                }),
                ProviderEvent::Usage(Usage {
                    input_tokens: 104,
                    output_tokens: 305,
                    cache_read_tokens: 7000,
                    cache_write_tokens: 100,
                }),
                ProviderEvent::Cost {
                    total_usd: 0.0123,
                    session_total: true,
                },
                ProviderEvent::Done {
                    response: "DONE".into()
                },
            ]
        );
    }

    #[test]
    fn who_pays_comes_from_the_api_key_source() {
        // Values seen from Claude Code 2.1.346 (2026-12-13) and in its docs.
        for (source, key) in [
            ("none", false),
            ("claude.ai", false),
            ("ANTHROPIC_API_KEY", true),
            ("apiKeyHelper", true),
            ("/login managed key", true),
            ("env", true),
        ] {
            assert_eq!(api_key_billed(source), key, "{source}");
        }
        // No `apiKeySource` at all: nothing is claimed.
        let init = r#"{"type":"system","subtype":"init","model":"m","session_id":"s"}"#;
        assert_eq!(Parser::default().line(init).len(), 1);
    }

    #[test]
    fn a_local_servers_estimate_gives_way_to_its_real_count() {
        let mut p = Parser::default();
        let mut last = None;
        // Ollama 0.40: the second call reads nearly all its input from the cache.
        for (input, cached) in [(2022, 0), (1, 2021)] {
            let start = p.line(r#"{"type":"stream_event","event":{"type":"message_start","message":{"usage":{"input_tokens":1606,"output_tokens":0}}},"parent_tool_use_id":null}"#);
            assert!(start.is_empty());
            last = p.line(&format!(r#"{{"type":"stream_event","event":{{"type":"message_delta","usage":{{"input_tokens":{input},"cache_read_input_tokens":{cached},"output_tokens":3}}}},"parent_tool_use_id":null}}"#)).pop();
            p.line(r#"{"type":"stream_event","event":{"type":"message_stop"},"parent_tool_use_id":null}"#);
        }
        assert_eq!(
            last,
            Some(ProviderEvent::Usage(Usage {
                input_tokens: 2023,
                output_tokens: 6,
                cache_read_tokens: 2021,
                cache_write_tokens: 0,
            }))
        );
    }

    #[test]
    fn an_interactive_run_keeps_usage_and_cost_running_across_turns() {
        // With stream-json input each turn ends with its own result; its usage counts that
        // turn only, its total_cost_usd the whole process.
        let mut p = Parser::default();
        let turn = |input: u64, output: u64, cost: f64| {
            format!(
                r#"{{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"ok","usage":{{"input_tokens":{input},"output_tokens":{output}}},"total_cost_usd":{cost}}}"#
            )
        };
        let usage = |events: Vec<ProviderEvent>| {
            events.into_iter().find_map(|e| match e {
                ProviderEvent::Usage(u) => Some(u),
                _ => None,
            })
        };
        let first = usage(p.line(&turn(100, 10, 0.1))).unwrap();
        assert_eq!((first.input_tokens, first.output_tokens), (100, 10));
        let events = p.line(&turn(40, 5, 0.15));
        assert!(events.contains(&ProviderEvent::Cost {
            total_usd: 0.15,
            session_total: false
        }));
        let second = usage(events).unwrap();
        assert_eq!((second.input_tokens, second.output_tokens), (140, 15));
    }

    #[test]
    fn session_cost_totals_start_at_2_1_277() {
        assert!(counts_session_cost("2.1.277"));
        assert!(counts_session_cost("2.1.346"));
        assert!(counts_session_cost("3.0.0"));
        assert!(!counts_session_cost("2.1.276"));
        assert!(!counts_session_cost("2.0.99"));
        assert!(!counts_session_cost(""));
        // Without a version line, a run's cost counts that run alone.
        let line = r#"{"type":"result","subtype":"success","is_error":false,"result":"ok","usage":{},"total_cost_usd":0.5}"#;
        assert!(Parser::default().line(line).contains(&ProviderEvent::Cost {
            total_usd: 0.5,
            session_total: false
        }));
    }

    #[test]
    fn refusals_come_before_the_end() {
        let line = r#"{"type":"result","subtype":"success","is_error":false,"result":"I couldn't run it.","usage":{},"permission_denials":[{"tool_name":"Bash","tool_use_id":"t1","tool_input":{"command":"npm test"}}]}"#;
        let events = Parser::default().line(line);
        assert_eq!(
            events[1],
            ProviderEvent::Refused {
                tool: "Bash".into(),
                detail: "npm test".into()
            }
        );
        assert!(matches!(events.last(), Some(ProviderEvent::Done { .. })));
    }

    /// T-127: the parser's failure for an interrupted turn is the one the reader turns into a
    /// stop, and an ordinary failure is not.
    #[test]
    fn an_interrupted_turn_is_recognised() {
        let line =
            r#"{"type":"result","subtype":"error_during_execution","is_error":true,"usage":{}}"#;
        let Some(ProviderEvent::Failed { error }) = Parser::default().line(line).pop() else {
            panic!("an interrupted turn fails");
        };
        assert!(is_interrupted_result(&error));
        assert!(!is_interrupted_result("Claude Code reached its turn limit"));
        assert!(!is_interrupted_result("API Error: 529 overloaded"));
    }

    #[test]
    fn error_results_fail() {
        let line = r#"{"type":"result","subtype":"error_max_turns","is_error":true,"usage":{}}"#;
        assert_eq!(
            Parser::default().line(line).last(),
            Some(&ProviderEvent::Failed {
                error: "Claude Code reached its turn limit".into()
            })
        );
        let line = r#"{"type":"result","subtype":"success","is_error":true,"result":"API Error: 529 overloaded","usage":{}}"#;
        assert_eq!(
            Parser::default().line(line).last(),
            Some(&ProviderEvent::Failed {
                error: "API Error: 529 overloaded".into()
            })
        );
    }

    #[test]
    fn command_puts_the_prompt_on_stdin_only() {
        let c = command(
            "claude.exe".into(),
            "s1",
            "C:\\x".into(),
            "fix \"it\" & more",
            PermissionMode::AcceptEdits,
        );
        assert_eq!(c.stdin, b"fix \"it\" & more");
        assert!(!c.args.iter().any(|a| a.to_string_lossy().contains("fix")));
        let joined: Vec<_> = c.args.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            joined.join(" "),
            "-p --resume s1 --settings {\"showThinkingSummaries\":true} --output-format stream-json --verbose --include-partial-messages --permission-mode acceptEdits"
        );
        let ask = command("c".into(), "s1", "C:\\x".into(), "", PermissionMode::Ask);
        assert_eq!(ask.args.last().unwrap(), "manual");
        let new = new_command(
            "c".into(),
            "C:\\x".into(),
            "hi",
            PermissionMode::Plan,
            "opus",
            Some(Effort::High),
        );
        let joined: Vec<_> = new.args.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            joined.join(" "),
            "-p --model opus --effort high --settings {\"showThinkingSummaries\":true} --output-format stream-json --verbose --include-partial-messages --permission-mode plan"
        );
        assert_eq!(new.stdin, b"hi");
    }

    #[test]
    fn a_read_only_haiku_run_avoids_the_alias_claude_code_moves_to_sonnet() {
        let model = |mode, model: &str| {
            let mut c = new_command("c".into(), "C:\\x".into(), "hi", mode, model, None);
            keep_haiku_in_plan(&mut c);
            let at = c.args.iter().position(|a| a == "--model").unwrap();
            c.args[at + 1].to_string_lossy().into_owned()
        };
        assert_eq!(model(PermissionMode::Plan, "haiku"), "Haiku");
        assert_eq!(model(PermissionMode::AcceptEdits, "haiku"), "haiku");
        assert_eq!(model(PermissionMode::Plan, "sonnet"), "sonnet");
    }

    // ---- subagents (T-087)

    fn subagents(events: Vec<ProviderEvent>) -> Vec<Subagent> {
        events
            .into_iter()
            .filter_map(|e| match e {
                ProviderEvent::Subagent(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_failed_command_is_reported_once_with_the_end_of_its_output() {
        let mut p = Parser::default();
        p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"npm test"}}]}}"#);
        let long = format!("Exit code 2\n{}END", "x".repeat(5000));
        let line = serde_json::json!({"type":"user","message":{"content":[
            {"type":"tool_result","tool_use_id":"t1","is_error":true,"content":long}]}})
        .to_string();
        let ev = p.line(&line);
        let [
            ProviderEvent::ToolFailed {
                tool,
                detail,
                error,
            },
        ] = ev.as_slice()
        else {
            panic!("{ev:?}");
        };
        assert_eq!((tool.as_str(), detail.as_str()), ("Bash", "npm test"));
        assert!(error.starts_with("Exit code 2\n…x") && error.ends_with("END"));
        assert!(error.chars().count() < 1100);
        assert!(p.line(&line).is_empty(), "a result counts once");
        // Refused steps and wrong input are errors too, but no command ran.
        let refused =
            serde_json::json!({"is_error": true, "content": "This command requires approval"});
        assert_eq!(command_failure(&refused), None);
    }

    #[test]
    fn a_foreground_subagent_goes_spawning_running_done() {
        let mut p = Parser::default();
        let spawn = subagents(p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Agent","input":{"description":"Map the auth flow","subagent_type":"Explore","prompt":"x"}}]},"parent_tool_use_id":null}"#));
        assert_eq!(spawn.len(), 1);
        assert_eq!(
            (
                spawn[0].status.as_str(),
                spawn[0].agent_type.as_str(),
                spawn[0].description.as_str()
            ),
            ("spawning", "Explore", "Map the auth flow")
        );
        let run = subagents(p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"auth"}}]},"parent_tool_use_id":"tu1"}"#));
        assert_eq!(run[0].status, "running");
        assert!(run[0].activity.starts_with("Grep"));
        // The subagent's own lines never reach the chat.
        assert!(p.line(r#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]},"parent_tool_use_id":"tu1"}"#).is_empty());
        let done = subagents(p.line(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1","content":"ok"}]},"parent_tool_use_id":null}"#));
        assert_eq!(done[0].status, "done");
    }

    #[test]
    fn a_failed_subagent_and_a_background_one() {
        let mut p = Parser::default();
        p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a","name":"Agent","input":{"description":"Breaks"}},{"type":"tool_use","id":"b","name":"Agent","input":{"description":"Long job","run_in_background":true}}]},"parent_tool_use_id":null}"#);
        let r = subagents(p.line(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"a","is_error":true},{"type":"tool_result","tool_use_id":"b","content":"started"}]},"parent_tool_use_id":null}"#));
        let by = |id: &str| r.iter().find(|s| s.id == id).map(|s| s.status.clone());
        assert_eq!(by("a").as_deref(), Some("failed"));
        assert_eq!(by("b").as_deref(), Some("running"));
        // Listed, then gone from the list: finished.
        p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"x","task_type":"local_agent","description":"Long job"}]}"#);
        let end = subagents(
            p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#),
        );
        assert_eq!((end[0].id.as_str(), end[0].status.as_str()), ("b", "done"));
    }

    /// T-126: shapes from a real Claude Code 2.1.341 run (2026-12-17), ids and text replaced.
    /// The list's descriptions differ from the calls' on purpose: the end comes from
    /// `task_notification`, matched by the call id, not from the description.
    #[test]
    fn background_subagents_end_on_their_task_notification() {
        let mut p = Parser::default();
        p.line(r#"{"type":"system","subtype":"init","model":"m","session_id":"s"}"#);
        p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Agent","input":{"description":"probe one","run_in_background":true,"prompt":"x"}}]},"parent_tool_use_id":null}"#);
        p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a1","task_type":"local_agent","description":"Probe the first thing"}]}"#);
        p.line(r#"{"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"tu1","description":"probe one","is_backgrounded":true,"task_type":"local_agent"}"#);
        p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu2","name":"Agent","input":{"description":"probe two","run_in_background":true,"prompt":"y"}}]},"parent_tool_use_id":null}"#);
        p.line(r#"{"type":"system","subtype":"task_started","task_id":"a2","tool_use_id":"tu2","description":"probe two","is_backgrounded":true,"task_type":"local_agent"}"#);
        p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a1","task_type":"local_agent","description":"Probe the first thing"},{"task_id":"a2","task_type":"local_agent","description":"Probe the second thing"}]}"#);
        p.line(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"tu1","content":"Async agent launched"},{"type":"tool_result","tool_use_id":"tu2","content":"Async agent launched"}]},"parent_tool_use_id":null}"#);
        // A shell task a subagent owns ends: its call id is no subagent's, so nothing changes.
        assert!(subagents(p.line(r#"{"type":"system","subtype":"task_notification","task_id":"b9","owned_by_subagent":true,"tool_use_id":"inner","status":"completed"}"#)).is_empty());
        let two = subagents(p.line(r#"{"type":"system","subtype":"task_notification","task_id":"a2","tool_use_id":"tu2","status":"completed","summary":"OK"}"#));
        assert_eq!(
            (two[0].id.as_str(), two[0].status.as_str()),
            ("tu2", "done")
        );
        // Its later list change doesn't report it again.
        assert!(subagents(p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a1","task_type":"local_agent","description":"Probe the first thing"}]}"#)).is_empty());
        let one = subagents(p.line(r#"{"type":"system","subtype":"task_updated","task_id":"a1","patch":{"status":"failed","end_time":1}}"#));
        assert_eq!(
            (one[0].id.as_str(), one[0].status.as_str()),
            ("tu1", "failed")
        );
        // A repeated end (the notification after the patch) changes nothing.
        assert!(subagents(p.line(r#"{"type":"system","subtype":"task_notification","task_id":"a1","tool_use_id":"tu1","status":"completed"}"#)).is_empty());
    }

    /// T-126: a background subagent whose list entry never matched its description still ends
    /// when its task leaves the list, matched by the task id `task_started` gave.
    #[test]
    fn a_background_subagent_leaving_the_list_ends_by_its_task_id() {
        let mut p = Parser::default();
        p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Agent","input":{"description":"short","run_in_background":true}}]},"parent_tool_use_id":null}"#);
        p.line(r#"{"type":"system","subtype":"task_started","task_id":"a1","tool_use_id":"tu1","is_backgrounded":true,"task_type":"local_agent"}"#);
        p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"a1","task_type":"local_agent","description":"A much longer rewrite"}]}"#);
        let gone = subagents(
            p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#),
        );
        assert_eq!(
            (gone[0].id.as_str(), gone[0].status.as_str()),
            ("tu1", "done")
        );
    }

    #[test]
    fn a_foreground_subagent_moved_to_the_background_keeps_running_past_the_reply() {
        let mut p = Parser::default();
        p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"f","name":"Agent","input":{"description":"Audit the repo"}}]},"parent_tool_use_id":null}"#);
        // The CLI moves the long call to the background: the agent is listed, then its call
        // returns and the reply ends while it still works.
        let moved = subagents(p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"x","task_type":"local_agent","description":"Audit the repo"}]}"#));
        assert!(moved[0].background);
        assert!(subagents(p.line(r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"f","content":"moved to the background"}]},"parent_tool_use_id":null}"#)).iter().all(|s| s.status != "done"));
        let end = p.line(r#"{"type":"result","subtype":"success","is_error":false,"result":"Started it.","usage":{}}"#);
        assert!(subagents(end).is_empty(), "not swept as cut off");
        let gone = subagents(
            p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#),
        );
        assert_eq!(
            (gone[0].id.as_str(), gone[0].status.as_str()),
            ("f", "done")
        );
    }

    #[test]
    fn a_subagent_event_serialises_with_its_own_type_field() {
        let mut p = Parser::default();
        let e = p.line(r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"tu1","name":"Agent","input":{"description":"d","subagent_type":"Explore"}}]},"parent_tool_use_id":null}"#);
        let v = serde_json::to_value(
            e.iter()
                .find(|e| matches!(e, ProviderEvent::Subagent(_)))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(v["kind"], "subagent");
        assert_eq!(v["agentType"], "Explore");
        assert_eq!(v["status"], "spawning");
    }

    // ---- background tasks and interactive runs (T-055)

    /// Shapes copied from a real streaming-input run (2026-12-12, Claude Code 2.1.341): a
    /// background `sleep`, then the task stopped with `stop_task`.
    const TASK_RUN: &str = r#"{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","tools":["Bash"]}
{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b5f2gw7ol","run_id":"0mxk7velq-df818adf","task_type":"local_bash","description":"Run sleep 120 in background","start_time":1797067973294}]}
{"type":"system","subtype":"task_started","task_id":"b5f2gw7ol","task_type":"local_bash","is_backgrounded":true}
{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"b5f2gw7ol","run_id":"0mxk7velq-df818adf","task_type":"local_bash","description":"Run sleep 120 in background","start_time":1797067973294}]}
{"type":"result","subtype":"success","is_error":false,"result":"started","usage":{"input_tokens":4,"output_tokens":9},"permission_denials":[]}
{"type":"system","subtype":"task_updated","task_id":"b5f2gw7ol","patch":{"status":"killed"}}
{"type":"system","subtype":"task_notification","task_id":"b5f2gw7ol","status":"stopped"}
{"type":"system","subtype":"background_tasks_changed","tasks":[]}
{"type":"control_response","response":{"subtype":"success","request_id":"hub-stop-b5f2gw7ol","response":{}}}"#;

    #[test]
    fn a_background_task_is_reported_once_and_cleared_when_it_ends() {
        let events = parse_all(TASK_RUN);
        let lists: Vec<&Vec<BackgroundTask>> = events
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::BackgroundTasks { tasks } => Some(tasks),
                _ => None,
            })
            .collect();
        // The repeated list is dropped; the empty one after the stop is kept.
        assert_eq!(lists.len(), 2, "{events:?}");
        assert_eq!(
            lists[0],
            &vec![BackgroundTask {
                id: "b5f2gw7ol".into(),
                kind: "local_bash".into(),
                description: "Run sleep 120 in background".into(),
                status: "running".into(),
                started_ms: 1797067973294,
                output_file: None,
            }]
        );
        assert!(lists[1].is_empty());
        // The reply still ends normally, and the lines around the tasks add nothing else.
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ProviderEvent::Done { response } if response == "started"))
        );
    }

    #[test]
    fn ambient_tasks_and_an_empty_start_are_not_reported() {
        let mut p = Parser::default();
        assert!(
            p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[]}"#)
                .is_empty()
        );
        assert!(p
            .line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"w1","task_type":"monitor","description":"watch","ambient":true}]}"#)
            .is_empty());
        let events = p.line(r#"{"type":"system","subtype":"background_tasks_changed","tasks":[{"task_id":"w1","task_type":"monitor","description":"watch","ambient":true},{"task_id":"a1","task_type":"local_agent","description":"research","subagent_type":"general-purpose"}]}"#);
        match events.as_slice() {
            [ProviderEvent::BackgroundTasks { tasks }] => {
                assert_eq!(tasks.len(), 1);
                assert_eq!(tasks[0].id, "a1");
                assert_eq!(tasks[0].kind, "local_agent");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_interactive_command_streams_json_in_and_keeps_the_prompt_as_a_message() {
        let cmd = command_interactive(
            "c".into(),
            "s1",
            "C:\\x".into(),
            "say \"hi\"\nplease",
            PermissionMode::AcceptEdits,
        );
        let joined: Vec<_> = cmd.args.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            joined.join(" "),
            "-p --resume s1 --input-format stream-json --replay-user-messages --settings {\"showThinkingSummaries\":true} --output-format stream-json --verbose --include-partial-messages --permission-mode acceptEdits"
        );
        let text = String::from_utf8(cmd.stdin).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert_eq!(lines[0]["request"]["subtype"], "initialize");
        assert_eq!(lines[0]["request"]["perTaskStopAffordance"], true);
        assert_eq!(lines[1]["type"], "user");
        assert_eq!(lines[1]["message"]["content"], "say \"hi\"\nplease");

        let new = new_command_interactive(
            "c".into(),
            "C:\\x".into(),
            "hi",
            PermissionMode::Plan,
            "opus",
            Some(Effort::High),
        );
        let joined: Vec<_> = new.args.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            joined.join(" "),
            "-p --model opus --effort high --input-format stream-json --replay-user-messages --settings {\"showThinkingSummaries\":true} --output-format stream-json --verbose --include-partial-messages --permission-mode plan"
        );
    }

    #[test]
    fn a_one_shot_command_converts_to_the_same_interactive_command() {
        let mut cmd = command(
            "c".into(),
            "s1",
            "C:\\x".into(),
            "line one\nline \"two\"",
            PermissionMode::AcceptEdits,
        );
        // What a caller adds after building, such as a model for a Local · API chat.
        cmd.args.extend(["--model".into(), "qwen3".into()]);
        make_interactive(&mut cmd);
        let mut direct = command_interactive(
            "c".into(),
            "s1",
            "C:\\x".into(),
            "line one\nline \"two\"",
            PermissionMode::AcceptEdits,
        );
        direct.args.extend(["--model".into(), "qwen3".into()]);
        assert_eq!(cmd.args, direct.args);
        assert_eq!(cmd.stdin, direct.stdin);
        // Converting again changes nothing.
        let before = (cmd.args.clone(), cmd.stdin.clone());
        make_interactive(&mut cmd);
        assert_eq!((cmd.args, cmd.stdin), before);
    }

    /// Shapes copied from a real resume (2026-12-12): the CLI reports the earlier session's
    /// unfinished task, answers it with an empty result, then runs the prompt's own turn.
    const RESUME_RUN: &str = r#"{"type":"system","subtype":"task_notification","task_id":"b7kqij6o6","status":"stopped","reason":"unfinished_at_resume","summary":"Background shell command didn't finish before the previous session ended"}
{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","tools":["Bash"]}
{"type":"result","subtype":"success","is_error":false,"duration_api_ms":0,"num_turns":0,"stop_reason":null,"result":"","usage":{"input_tokens":0,"output_tokens":0},"permission_denials":[]}
{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","tools":["Bash"]}
{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"two"}},"parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"text","text":"two"}]},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"duration_api_ms":5332,"num_turns":2,"stop_reason":"end_turn","result":"two","usage":{"input_tokens":2,"cache_creation_input_tokens":437,"cache_read_input_tokens":44419,"output_tokens":159},"permission_denials":[]}"#;

    #[test]
    fn the_empty_result_that_answers_a_resume_notice_is_not_the_reply() {
        let events = parse_all(RESUME_RUN);
        let dones: Vec<&ProviderEvent> = events
            .iter()
            .filter(|e| matches!(e, ProviderEvent::Done { .. }))
            .collect();
        // One Done, and it is the real reply, not the empty answer to the notice.
        assert_eq!(
            dones,
            vec![&ProviderEvent::Done {
                response: "two".into()
            }],
            "{events:?}"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ProviderEvent::TextDelta { text } if text == "two"))
        );
    }

    /// Shapes copied from a real resume on Claude Code 2.1.334 (2026-12-16, T-122): two killed
    /// background tasks, each reported before `init` and without a `reason`, then one empty
    /// result, then the prompt's turn.
    const RESUME_RUN_2_1_334: &str = r#"{"type":"system","subtype":"task_notification","task_id":"bqk8ofjey","tool_use_id":"toolu_1","status":"stopped","output_file":"","summary":"Background shell command didn't finish before the previous session ended","session_id":"s1"}
{"type":"system","subtype":"task_notification","task_id":"b4az850w7","tool_use_id":"toolu_2","status":"stopped","output_file":"","summary":"Background shell command didn't finish before the previous session ended","session_id":"s1"}
{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","tools":["Bash"]}
{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"","usage":{"input_tokens":0,"output_tokens":0},"permission_denials":[]}
{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","tools":["Bash"]}
{"type":"user","isReplay":true,"uuid":"u-1","message":{"role":"user","content":"Reply with the single word hello."},"parent_tool_use_id":null}
{"type":"assistant","message":{"content":[{"type":"text","text":"hello"}]},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"num_turns":1,"result":"hello","usage":{"input_tokens":3,"output_tokens":4},"permission_denials":[]}"#;

    #[test]
    fn a_resume_notice_without_a_reason_is_still_recognised() {
        let events = parse_all(RESUME_RUN_2_1_334);
        let dones: Vec<&ProviderEvent> = events
            .iter()
            .filter(|e| matches!(e, ProviderEvent::Done { .. }))
            .collect();
        assert_eq!(
            dones,
            vec![&ProviderEvent::Done {
                response: "hello".into()
            }],
            "{events:?}"
        );
    }

    #[test]
    fn a_resume_notice_with_no_empty_result_does_not_hide_the_end() {
        // If a CLI ever stops answering the notice with an empty result, the skip ends once the
        // turn streams, so the turn's own end (here a zero-turn one) still ends the run.
        let events = parse_all(
            r#"{"type":"system","subtype":"task_notification","task_id":"b1","status":"stopped","summary":"x"}
{"type":"system","subtype":"init","model":"m","session_id":"s1","tools":[]}
{"type":"assistant","message":{"content":[{"type":"text","text":"ok"}]},"parent_tool_use_id":null}
{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"","usage":{},"permission_denials":[]}"#,
        );
        assert!(
            matches!(events.last(), Some(ProviderEvent::Done { .. })),
            "{events:?}"
        );
    }

    #[test]
    fn a_task_ending_after_init_does_not_hide_a_zero_turn_end() {
        // A background task that ends during the run is reported after `init`: it is not the
        // resume notice, so a later zero-turn result (a local slash command) still ends the run.
        let events = parse_all(
            r#"{"type":"system","subtype":"init","model":"m","session_id":"s1","tools":[]}
{"type":"system","subtype":"task_notification","task_id":"b1","status":"completed","summary":"done"}
{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"ok","usage":{},"permission_denials":[]}"#,
        );
        assert!(
            matches!(events.last(), Some(ProviderEvent::Done { response }) if response == "ok"),
            "{events:?}"
        );
    }

    #[test]
    fn a_zero_turn_result_still_ends_a_run_that_had_no_resume_notice() {
        // For example a local slash command: success, no turns, and nothing else is coming.
        let events = parse_all(
            r#"{"type":"result","subtype":"success","is_error":false,"num_turns":0,"result":"ok","usage":{},"permission_denials":[]}"#,
        );
        assert!(
            matches!(events.last(), Some(ProviderEvent::Done { response }) if response == "ok"),
            "{events:?}"
        );
    }

    #[test]
    fn the_stop_request_names_the_task() {
        let v: Value = serde_json::from_str(&stop_request("b5f2gw7ol")).unwrap();
        assert_eq!(v["type"], "control_request");
        assert_eq!(v["request"]["subtype"], "stop_task");
        assert_eq!(v["request"]["task_id"], "b5f2gw7ol");
        assert!(v["request_id"].as_str().unwrap().contains("b5f2gw7ol"));
    }

    /// Shapes recorded from the real CLI (2026-12-12): the `mcp_servers` of `system/init`.
    #[test]
    fn a_steer_line_and_its_echo() {
        let line: Value = serde_json::from_str(&steer_line("u-1", "skip the tests")).unwrap();
        assert_eq!(line["type"], "user");
        assert_eq!(line["uuid"], "u-1");
        assert_eq!(line["priority"], "next");
        assert_eq!(line["message"]["content"], "skip the tests");
        let mut p = Parser::default();
        // Claude reads it: the CLI echoes the line back with the same uuid.
        assert_eq!(
            p.line(r#"{"type":"user","isReplay":true,"uuid":"u-1","message":{"role":"user","content":"skip the tests"}}"#),
            vec![ProviderEvent::SteerRead { id: "u-1".into() }]
        );
        // A tool result is not an echo.
        assert!(
            !p.line(r#"{"type":"user","uuid":"u-2","message":{"content":[{"type":"tool_result","tool_use_id":"t9"}]},"parent_tool_use_id":null}"#)
                .iter()
                .any(|e| matches!(e, ProviderEvent::SteerRead { .. }))
        );
    }

    #[test]
    fn an_interactive_run_echoes_user_lines() {
        let mut cmd = CliCommand {
            program: "claude".into(),
            args: vec!["-p".into(), "--output-format".into(), "stream-json".into()],
            cwd: ".".into(),
            stdin: b"hello".to_vec(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };
        make_interactive(&mut cmd);
        let args: Vec<String> = cmd
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let at = args.iter().position(|a| a == "--input-format").unwrap();
        assert_eq!(args[at + 1], "stream-json");
        assert!(
            args.contains(&"--replay-user-messages".to_string()),
            "{args:?}"
        );
    }

    const INIT_WITH_MCP: &str = r#"{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","mcp_servers":[{"name":"files","status":"connected","source":"user"},{"name":"badone","status":"failed","source":"dynamic"},{"name":"mail","status":"needs-auth","source":"claudeai"},{"name":"slow","status":"pending","source":"user"}]}"#;

    #[test]
    fn init_lists_the_mcp_servers_with_their_state() {
        let events = parse_all(INIT_WITH_MCP);
        let status = |n: &str, s: &str| McpServerStatus {
            name: n.into(),
            status: s.into(),
        };
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "claude-haiku-5-5".into(),
                    session_id: "s1".into()
                },
                ProviderEvent::McpServers {
                    servers: vec![
                        status("files", "connected"),
                        status("badone", "failed"),
                        status("mail", "needs-auth"),
                        status("slow", "pending"),
                    ]
                }
            ]
        );
    }

    #[test]
    fn an_empty_or_missing_server_list_gives_no_event() {
        for init in [
            r#"{"type":"system","subtype":"init","model":"m","session_id":"s1","mcp_servers":[]}"#,
            r#"{"type":"system","subtype":"init","model":"m","session_id":"s1"}"#,
        ] {
            let events = parse_all(init);
            assert!(
                events
                    .iter()
                    .all(|e| !matches!(e, ProviderEvent::McpServers { .. })),
                "{events:?}"
            );
        }
    }

    /// An `mcp_status` answer recorded from the real CLI, trimmed to the fields the hub reads
    /// plus the ones it must ignore (a config can hold a header with a token).
    const MCP_STATUS_ANSWER: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"hub-mcp-status","response":{"mcpServers":[{"name":"flaky","status":"connected","serverInfo":{"name":"flaky","version":"1"},"config":{"type":"http","url":"http://127.0.0.1:1/x","headers":{"Authorization":"Bearer secret"}},"scope":"dynamic","source":"user","tools":[]}]}}}"#;

    #[test]
    fn a_reconnect_is_followed_by_the_status_that_answers_it() {
        let [reconnect, status] = reconnect_requests("flaky");
        let r: Value = serde_json::from_str(&reconnect).unwrap();
        assert_eq!(r["request"]["subtype"], "mcp_reconnect");
        assert_eq!(r["request"]["serverName"], "flaky");
        let s: Value = serde_json::from_str(&status).unwrap();
        assert_eq!(s["request"]["subtype"], "mcp_status");
        let events = parse_all(MCP_STATUS_ANSWER);
        assert_eq!(
            events,
            vec![ProviderEvent::McpServers {
                servers: vec![McpServerStatus {
                    name: "flaky".into(),
                    status: "connected".into()
                }]
            }]
        );
        // The status event carries names and states only, never the config.
        assert!(!format!("{events:?}").contains("secret"));
        // The reconnect's own answer (success or error) says nothing the hub shows.
        assert!(
            parse_all(r#"{"type":"control_response","response":{"subtype":"error","request_id":"hub-mcp-reconnect-flaky","error":"Connection closed"}}"#)
                .is_empty()
        );
    }

    /// A `get_context_usage` answer recorded from the real CLI (2026-12-12), trimmed to the
    /// fields the hub reads; the numbers are from a one-word "say hi" chat, nothing personal.
    const CONTEXT_ANSWER: &str = r#"{"type":"control_response","response":{"subtype":"success","request_id":"hub-context","response":{"categories":[{"id":"system_prompt","name":"System prompt","tokens":3489,"color":"promptBorder","kind":"used"},{"id":"system_tools","name":"System tools","tokens":7966,"color":"inactive","kind":"used"},{"id":"mcp_tools","name":"MCP tools","tokens":264,"color":"cyan_FOR_SUBAGENTS_ONLY","kind":"used"},{"id":"mcp_instructions","name":"MCP server instructions","tokens":2623,"color":"green_FOR_SUBAGENTS_ONLY","kind":"used"},{"id":"mcp_tools_deferred","name":"MCP tools (deferred)","tokens":72151,"color":"inactive","isDeferred":true,"kind":"deferred"},{"id":"system_tools_deferred","name":"System tools (deferred)","tokens":15315,"color":"inactive","isDeferred":true,"kind":"deferred"},{"id":"memory_files","name":"Memory files","tokens":3061,"color":"claude","kind":"used"},{"id":"skills","name":"Skills","tokens":9210,"color":"warning","kind":"used"},{"id":"messages","name":"Messages","tokens":17464,"color":"purple_FOR_SUBAGENTS_ONLY","kind":"used"},{"id":"autocompact_buffer","name":"Autocompact buffer","tokens":33000,"color":"inactive","kind":"buffer"},{"id":"free_space","name":"Free space","tokens":922923,"color":"promptBorder","kind":"free"}],"totalTokens":44077,"maxTokens":1000000,"rawMaxTokens":1000000,"percentage":4}}}"#;

    #[test]
    fn the_context_answer_gives_the_parts_in_the_window() {
        let events = parse_all(CONTEXT_ANSWER);
        let [
            ProviderEvent::ContextUsage {
                categories,
                window_tokens,
            },
        ] = events.as_slice()
        else {
            panic!("{events:?}");
        };
        // The window the CLI runs the model at, as it reports it.
        assert_eq!(*window_tokens, Some(1_000_000));
        let names: Vec<&str> = categories.iter().map(|c| c.name.as_str()).collect();
        // Deferred tools, the autocompact buffer and free space are not in the window.
        assert_eq!(
            names,
            [
                "System prompt",
                "System tools",
                "MCP tools",
                "MCP server instructions",
                "Memory files",
                "Skills",
                "Messages"
            ]
        );
        assert_eq!(categories.iter().map(|c| c.tokens).sum::<u64>(), 44077);
        assert!(context_request().contains("get_context_usage"));
        // An error answer (an older CLI) gives nothing.
        assert!(
            parse_all(r#"{"type":"control_response","response":{"subtype":"error","request_id":"hub-context","error":"Unsupported"}}"#)
                .is_empty()
        );
    }

    // ---- real CLI checks (T-055). They call the installed `claude` with a small Haiku prompt,
    // so they are ignored by default: `cargo test real_cli -- --ignored --nocapture`.

    mod real_cli {
        use super::super::*;
        use crate::providers::RunningTask;
        use crate::providers::process::{self, Limits};
        use std::sync::mpsc::RecvTimeoutError;
        use std::time::{Duration, Instant};

        fn program() -> PathBuf {
            std::env::var_os("CLAUDE_CLI")
                .map(PathBuf::from)
                .unwrap_or_else(|| "claude".into())
        }

        fn work_dir(name: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!("central-hub-real-cli-{name}"));
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn capped(mut cmd: CliCommand) -> CliCommand {
            cmd.args.push("--max-budget-usd".into());
            cmd.args.push("0.30".into());
            cmd
        }

        /// Reads events until `pred` is true for one, printing each. Panics on timeout.
        fn until(
            task: &RunningTask,
            secs: u64,
            what: &str,
            pred: impl Fn(&ProviderEvent) -> bool,
        ) -> ProviderEvent {
            let end = Instant::now() + Duration::from_secs(secs);
            loop {
                let left = end.saturating_duration_since(Instant::now());
                match task.events.recv_timeout(left) {
                    Ok(e) => {
                        let brief = format!("{e:?}");
                        eprintln!("  event: {}", &brief[..brief.len().min(220)]);
                        if pred(&e) {
                            return e;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => panic!("timed out waiting for {what}"),
                    Err(RecvTimeoutError::Disconnected) => panic!("stream ended before {what}"),
                }
            }
        }

        fn has_tasks(e: &ProviderEvent) -> bool {
            matches!(e, ProviderEvent::BackgroundTasks { tasks } if !tasks.is_empty())
        }

        fn no_tasks(e: &ProviderEvent) -> bool {
            matches!(e, ProviderEvent::BackgroundTasks { tasks } if tasks.is_empty())
        }

        /// The stream closes within 20 s. Events before that are fine: since Claude Code
        /// 2.1.341 the CLI's own next turn starts with a new `init` (connectors, billing) (T-126).
        fn ends(task: &RunningTask) {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                match task.events.recv_timeout(left) {
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => panic!("the run should have ended"),
                    Ok(_) => {}
                }
            }
        }

        fn task_ids(e: &ProviderEvent) -> Vec<String> {
            match e {
                ProviderEvent::BackgroundTasks { tasks } => {
                    tasks.iter().map(|t| t.id.clone()).collect()
                }
                _ => Vec::new(),
            }
        }

        #[test]
        #[ignore = "calls the real Claude Code (about $0.01)"]
        fn real_cli_stops_one_background_shell_task() {
            let cmd = capped(new_command_interactive(
                program(),
                work_dir("shell"),
                "Use the Bash tool with run_in_background set to true to run exactly: sleep 120\nThen reply with the single word started. Do not wait for the command.",
                PermissionMode::FullAccess,
                "haiku",
                None,
            ));
            let task = process::start_interactive(
                cmd,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let control = task.control().unwrap();
            let listed = until(&task, 90, "a background task", has_tasks);
            until(&task, 90, "the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            std::thread::sleep(Duration::from_secs(3));
            assert!(
                control.is_open(),
                "the run must outlive its reply while a task runs"
            );
            let id = task_ids(&listed).remove(0);
            control.send_line(&stop_request(&id)).unwrap();
            until(&task, 30, "the task list to clear", no_tasks);
            ends(&task);
        }

        /// T-127: after the reply, a message steered into the process while a background task
        /// runs starts the CLI's next turn; Stop (an interrupt) ends only that turn, as a
        /// `Cancelled`, and the process, its input and the task survive for the next message.
        #[test]
        #[ignore = "calls the real Claude Code (about $0.02)"]
        fn real_cli_steer_and_interrupt_after_the_reply_spare_the_task() {
            let cmd = capped(new_command_interactive(
                program(),
                work_dir("steer-workers"),
                "Use the Bash tool with run_in_background set to true to run exactly: sleep 120\nThen reply with the single word started. Do not wait for the command.",
                PermissionMode::FullAccess,
                "haiku",
                None,
            ));
            let task = process::start_interactive(
                cmd,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let control = task.control().unwrap();
            until(&task, 90, "a background task", has_tasks);
            until(&task, 90, "the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            let long = steer_line(
                "11111111-1111-4111-8111-111111111111",
                "Write a 400-word story about a lighthouse. Do not use tools.",
            );
            control.send_line(&long).unwrap();
            until(&task, 60, "the steered turn to start", |e| {
                matches!(e, ProviderEvent::TextDelta { .. })
            });
            control.interrupt().unwrap();
            until(&task, 30, "the turn to stop", |e| {
                assert!(
                    !matches!(e, ProviderEvent::Failed { .. }),
                    "an interrupt is a stop"
                );
                matches!(e, ProviderEvent::Cancelled)
            });
            std::thread::sleep(Duration::from_secs(2));
            assert!(control.is_open(), "the task's process must keep its input");
            assert!(control.tasks_active(), "the task must still run");
            let short = steer_line(
                "22222222-2222-4222-8222-222222222222",
                "Reply with the single word here.",
            );
            control.send_line(&short).unwrap();
            until(&task, 60, "the next answer", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            control.kill();
        }

        #[test]
        #[ignore = "calls the real Claude Code (about $0.02)"]
        fn real_cli_shows_a_background_subagent() {
            let cmd = capped(new_command_interactive(
                program(),
                work_dir("agent"),
                "Use the Agent tool with run_in_background set to true to start one subagent. Its whole job: run the shell command `sleep 90` with Bash, then report done. After starting it, reply with the single word started and do not wait for it.",
                PermissionMode::FullAccess,
                "haiku",
                None,
            ));
            let task = process::start_interactive(
                cmd,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let control = task.control().unwrap();
            let listed = until(&task, 120, "a background task", has_tasks);
            if let ProviderEvent::BackgroundTasks { tasks } = &listed {
                eprintln!("  TASKS: {tasks:?}");
            }
            let id = task_ids(&listed).remove(0);
            std::thread::sleep(Duration::from_secs(3));
            control.send_line(&stop_request(&id)).unwrap();
            until(&task, 60, "the task list to clear", no_tasks);
            // A stopped subagent may let the model write one more turn; the run still ends.
            control.close_stdin();
            ends(&task);
        }

        /// T-126: a background subagent waits on its own background command and ends its turn.
        /// When that command ends, the CLI sends an empty task list and lists the subagent again
        /// at once; the run must stay up, so the subagent answers and the CLI's own next turn
        /// reports it, and only then does the run end by itself.
        #[test]
        #[ignore = "calls the real Claude Code (about $0.02)"]
        fn real_cli_a_subagent_waiting_on_its_own_command_is_not_cut_off() {
            let cmd = capped(new_command_interactive(
                program(),
                work_dir("agent-waits"),
                "Use the Agent tool with run_in_background set to true and model haiku to launch one subagent with this exact prompt: 'Use the Bash tool with run_in_background set to true to run: sleep 25 && echo finished. Then end your turn immediately without waiting. When you are notified it finished, reply with the single word PINEAPPLE.' After launching it, reply only 'launched' and end your turn.",
                PermissionMode::FullAccess,
                "haiku",
                None,
            ));
            let task = process::start_interactive(
                cmd,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            until(&task, 90, "the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            let kinds = |e: &ProviderEvent| match e {
                ProviderEvent::BackgroundTasks { tasks } => {
                    tasks.iter().map(|t| t.kind.clone()).collect::<Vec<_>>()
                }
                _ => vec!["-".into()],
            };
            // The subagent ends its turn: only its own command is listed.
            until(&task, 90, "the subagent waiting on its command", |e| {
                kinds(e) == ["local_bash"]
            });
            // About 25 s later the command ends: an empty list, then the subagent again, at once.
            // The bug closed the input on that empty list, so the CLI exited here.
            until(&task, 90, "the subagent listed again", |e| {
                kinds(e) == ["local_agent"]
            });
            until(&task, 120, "the CLI's own answer after the subagent", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            ends(&task);
        }

        /// The app's own command: `new_command` / `command`, then the chat tools, then
        /// `make_interactive`, in Accept edits, two replies in a row like a user would send.
        #[test]
        #[ignore = "calls the real Claude Code twice (about $0.03)"]
        fn real_cli_two_task_runs_in_a_row_like_the_app_does_them() {
            let dir = work_dir("two-runs");
            probe_default_tools(program());
            let prompt = "Use the Bash tool with run_in_background set to true to run exactly: sleep 120\nThen reply with the single word started.";
            let run = |cmd: CliCommand| {
                let mut cmd = capped(cmd);
                add_chat_tools(&mut cmd);
                make_interactive(&mut cmd);
                eprintln!("  ARGS: {:?}", cmd.args);
                process::start_interactive(
                    cmd,
                    Box::new({
                        let mut p = Parser::default();
                        move |l| p.line(l)
                    }),
                    Limits::default(),
                )
                .unwrap()
            };
            let task = run(new_command(
                program(),
                dir.clone(),
                prompt,
                PermissionMode::AcceptEdits,
                "haiku",
                None,
            ));
            let control = task.control().unwrap();
            let started = until(
                &task,
                90,
                "the session id",
                |e| matches!(e, ProviderEvent::Started { session_id, .. } if !session_id.is_empty()),
            );
            let session = match started {
                ProviderEvent::Started { session_id, .. } => session_id,
                _ => unreachable!(),
            };
            let listed = until(&task, 90, "run 1: a background task", has_tasks);
            until(&task, 90, "run 1: the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            control
                .send_line(&stop_request(&task_ids(&listed).remove(0)))
                .unwrap();
            until(&task, 30, "run 1: the list to clear", no_tasks);
            ends(&task);
            eprintln!("  ---- run 2 (resume) ----");
            let task = run(command(
                program(),
                &session,
                dir,
                prompt,
                PermissionMode::AcceptEdits,
            ));
            let control = task.control().unwrap();
            let listed = until(&task, 90, "run 2: a background task", has_tasks);
            until(&task, 90, "run 2: the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            control
                .send_line(&stop_request(&task_ids(&listed).remove(0)))
                .unwrap();
            until(&task, 30, "run 2: the list to clear", no_tasks);
            ends(&task);
        }

        #[test]
        #[ignore = "calls the real Claude Code twice (about $0.02)"]
        fn real_cli_resumes_a_session_and_runs_a_task_again() {
            let dir = work_dir("resume");
            // First run: a plain reply, which ends on its own like a one-shot run.
            let first = capped(new_command_interactive(
                program(),
                dir.clone(),
                "Reply with the single word one.",
                PermissionMode::FullAccess,
                "haiku",
                None,
            ));
            let task = process::start_interactive(
                first,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let started = until(
                &task,
                90,
                "the session id",
                |e| matches!(e, ProviderEvent::Started { session_id, .. } if !session_id.is_empty()),
            );
            let session = match started {
                ProviderEvent::Started { session_id, .. } => session_id,
                _ => unreachable!(),
            };
            until(&task, 90, "the first reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            ends(&task);

            // Second run: resume that session and start a background task.
            let second = capped(command_interactive(
                program(),
                &session,
                dir,
                "Use the Bash tool with run_in_background set to true to run exactly: sleep 120\nThen reply with the single word started.",
                PermissionMode::FullAccess,
            ));
            let task = process::start_interactive(
                second,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let control = task.control().unwrap();
            let resumed = until(&task, 90, "the resumed session", |e| {
                matches!(e, ProviderEvent::Started { .. })
            });
            assert!(
                matches!(&resumed, ProviderEvent::Started { session_id, .. } if *session_id == session),
                "{resumed:?}"
            );
            let listed = until(&task, 90, "a background task", has_tasks);
            until(&task, 90, "the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            let id = task_ids(&listed).remove(0);
            control.send_line(&stop_request(&id)).unwrap();
            until(&task, 30, "the task list to clear", no_tasks);
            ends(&task);
        }
        /// Both T-074 features against the installed CLI: the connector list of a run, the
        /// context usage asked for as the reply ends (the process must then exit by itself).
        #[test]
        #[ignore = "calls the real Claude Code (about $0.01)"]
        fn real_cli_reports_connectors_and_context_usage() {
            let cmd = capped(new_command_interactive(
                program(),
                work_dir("ctx"),
                "Reply with the single word hi.",
                PermissionMode::Plan,
                "haiku",
                None,
            ));
            let task = process::start_interactive(
                cmd,
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let servers = until(&task, 90, "the connector list", |e| {
                matches!(e, ProviderEvent::McpServers { .. })
            });
            eprintln!("  SERVERS: {servers:?}");
            until(&task, 90, "the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            let usage = until(&task, 30, "the context usage", |e| {
                matches!(e, ProviderEvent::ContextUsage { .. })
            });
            eprintln!("  CONTEXT: {usage:?}");
            ends(&task);
        }
        /// A connector that fails at start comes back after `mcp_reconnect`: a tiny stdio MCP
        /// server that exits while a `block` file exists, then the file is removed.
        #[test]
        #[ignore = "calls the real Claude Code (about $0.01)"]
        fn real_cli_reconnects_a_failed_connector() {
            const SERVER: &str = r#"const fs=require('fs');
if(fs.existsSync(__dirname+'/block'))process.exit(1);
let b='';process.stdin.on('data',d=>{b+=d;let i;while((i=b.indexOf('\n'))>=0){const l=b.slice(0,i);b=b.slice(i+1);let m;try{m=JSON.parse(l)}catch{continue}
const r=x=>process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:m.id,result:x})+'\n');
if(m.method==='initialize')r({protocolVersion:m.params.protocolVersion,capabilities:{tools:{}},serverInfo:{name:'flaky',version:'1'}});
else if(m.method==='tools/list')r({tools:[]});else if(m.id!==undefined)r({});}});"#;
            let dir = work_dir("reconnect");
            std::fs::write(dir.join("srv.js"), SERVER).unwrap();
            std::fs::write(dir.join("block"), "").unwrap();
            std::fs::write(
                dir.join("mcp.json"),
                r#"{"mcpServers":{"flaky":{"command":"node","args":["srv.js"]}}}"#,
            )
            .unwrap();
            let mut cmd = new_command_interactive(
                program(),
                dir.clone(),
                "Reply with the single word hi.",
                PermissionMode::Plan,
                "haiku",
                None,
            );
            cmd.args.extend([
                "--strict-mcp-config".into(),
                "--mcp-config".into(),
                "mcp.json".into(),
            ]);
            let task = process::start_interactive(
                capped(cmd),
                Box::new({
                    let mut p = Parser::default();
                    move |l| p.line(l)
                }),
                Limits::default(),
            )
            .unwrap();
            let state = |e: &ProviderEvent, want: &str| {
                matches!(e, ProviderEvent::McpServers { servers }
                    if servers.iter().any(|s| s.name == "flaky" && s.status == want))
            };
            until(&task, 90, "flaky to start failed", |e| state(e, "failed"));
            std::fs::remove_file(dir.join("block")).unwrap();
            let control = task.control().unwrap();
            for line in reconnect_requests("flaky") {
                control.send_line(&line).unwrap();
            }
            until(&task, 60, "flaky to connect", |e| state(e, "connected"));
            until(&task, 90, "the reply", |e| {
                matches!(e, ProviderEvent::Done { .. })
            });
            until(&task, 30, "the context usage", |e| {
                matches!(e, ProviderEvent::ContextUsage { .. })
            });
            ends(&task);
        }
    }

    #[test]
    fn ask_and_plan_route_permission_requests_to_the_hub() {
        let cfg = std::path::Path::new("C:\\rt\\approve-s1.json");
        for mode in [
            PermissionMode::Ask,
            PermissionMode::AcceptEdits,
            PermissionMode::Plan,
            PermissionMode::FullAccess,
        ] {
            let mut cmd = new_command("c".into(), "C:\\x".into(), "hi", mode, "haiku", None);
            let added = add_approval_tool(&mut cmd, mode, cfg);
            let args: Vec<String> = cmd
                .args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let after = |flag: &str| {
                args.iter()
                    .position(|a| a == flag)
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            };
            let asks = matches!(mode, PermissionMode::Ask | PermissionMode::Plan);
            assert_eq!(added, asks, "{mode:?}");
            assert_eq!(asks_owner(mode), asks);
            if asks {
                assert_eq!(
                    after("--mcp-config").as_deref(),
                    Some("C:\\rt\\approve-s1.json")
                );
                assert_eq!(
                    after("--permission-prompt-tool").as_deref(),
                    Some("mcp__hub_approval__approve")
                );
            } else {
                assert!(!args.iter().any(|a| a == "--mcp-config"), "{mode:?}");
                assert!(!args.iter().any(|a| a == "--permission-prompt-tool"));
            }
            let expected = match mode {
                PermissionMode::Ask => "manual",
                PermissionMode::Auto => "auto",
                PermissionMode::AcceptEdits => "acceptEdits",
                PermissionMode::Plan => "plan",
                PermissionMode::FullAccess => "bypassPermissions",
            };
            assert_eq!(after("--permission-mode").as_deref(), Some(expected));
        }
    }

    #[test]
    fn question_and_plan_tools_join_the_narrowed_tool_list_by_how_the_run_is_armed() {
        let tools = |arm: &dyn Fn(&mut CliCommand)| {
            let mut cmd = new_command(
                PathBuf::from("claude"),
                PathBuf::from(r"C:\p"),
                "hi",
                PermissionMode::AcceptEdits,
                "sonnet",
                None,
            );
            cmd.args.extend(["--tools".into(), "Read,Bash".into()]);
            arm(&mut cmd);
            let i = cmd.args.iter().position(|a| a == "--tools").unwrap();
            cmd.args[i + 1].to_string_lossy().into_owned()
        };
        let cfg = std::path::Path::new("C:\\rt\\a.json");
        // Ask and Plan (add_approval_tool) and Accept edits (arm_asking): questions and plans.
        for mode in [PermissionMode::Ask, PermissionMode::Plan] {
            assert_eq!(
                tools(&|c| {
                    add_approval_tool(c, mode, cfg);
                }),
                "Read,Bash,AskUserQuestion,ExitPlanMode"
            );
        }
        assert_eq!(
            tools(&|c| add_question_tool(c, cfg, true)),
            "Read,Bash,AskUserQuestion,ExitPlanMode"
        );
        // Full access (questions only): no plan tool, nothing could approve a plan.
        assert_eq!(
            tools(&|c| add_question_tool(c, cfg, false)),
            "Read,Bash,AskUserQuestion"
        );
        // Without the approval tool the list is left alone.
        assert_eq!(
            tools(&|c| {
                add_approval_tool(c, PermissionMode::FullAccess, cfg);
            }),
            "Read,Bash"
        );
    }

    #[test]
    fn fast_mode_is_added_to_the_run_settings_only_when_switched_on() {
        let make = || {
            new_command(
                PathBuf::from("claude"),
                PathBuf::from("."),
                "hi",
                PermissionMode::AcceptEdits,
                "opusplan",
                None,
            )
        };
        let settings = |c: &CliCommand| {
            let i = c.args.iter().position(|a| a == "--settings").unwrap();
            c.args[i + 1].to_str().unwrap().to_string()
        };
        set_fast_mode(false);
        let mut off = make();
        apply_fast_mode(&mut off);
        assert!(!settings(&off).contains("fastMode"));
        set_fast_mode(true);
        let mut on = make();
        apply_fast_mode(&mut on);
        set_fast_mode(false);
        let v: serde_json::Value = serde_json::from_str(&settings(&on)).unwrap();
        assert_eq!(v["fastMode"], true);
        assert_eq!(v["showThinkingSummaries"], true);
        assert!(on.args.iter().any(|a| a == "opusplan"));
    }
}
