//! Claude Code CLI adapter (T-010): continues an existing Claude Code session in print
//! mode and maps its `stream-json` output onto `ProviderEvent`s. Started by
//! `chats::runs`; the process itself runs through `process::start`.
//! Format notes: `T-010-stream-formats` (checked with throwaway sessions, 2026-12-10).

use std::path::PathBuf;

use serde_json::Value;

use super::process::CliCommand;
use super::{Effort, PermissionMode, ProviderEvent, Usage, shorten, tool_detail};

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

/// Adds `chat_tools_arg` and the task nudge to a hub chat's Claude Code command. Called by
/// `chats::runs` for every chat session it starts or resumes; build-job workers keep Claude
/// Code's default. Without the task tools (the tool probe failed) neither is added.
pub fn add_chat_tools(cmd: &mut CliCommand) {
    // The browser panel's tools (T-067); empty when its MCP server isn't running.
    cmd.args
        .extend(crate::browser::claude_args().into_iter().map(Into::into));
    if let Some(tools) = chat_tools_arg(&cmd.program) {
        cmd.args.extend([
            "--tools".into(),
            tools.into(),
            "--append-system-prompt".into(),
            TASK_NUDGE.into(),
        ]);
    }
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
    build(program, cwd, prompt, mode, &["--resume", session_id])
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
    build(program, cwd, prompt, mode, &extra)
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
    cmd.args.extend([
        "--mcp-config".into(),
        mcp_config.as_os_str().to_owned(),
        "--permission-prompt-tool".into(),
        format!("mcp__{APPROVAL_SERVER}__{APPROVAL_TOOL}").into(),
    ]);
    true
}

fn build(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
    extra: &[&str],
) -> CliCommand {
    let mode = match mode {
        // This CLI has no `default` mode: `manual` asks for every edit and risky command,
        // through the permission prompt tool in headless runs (T-065).
        PermissionMode::Ask => "manual",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::FullAccess => "bypassPermissions",
    };
    let mut args = vec!["-p"];
    args.extend_from_slice(extra);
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
        stdin: prompt.as_bytes().to_vec(),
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
    /// The session's task list so far (T-048); seeded from the session file on a resume.
    tasks: super::tasks::TaskBoard,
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
            return Vec::new();
        }
        match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => {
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
                out
            }
            Some("stream_event") => self.stream_event(&v["event"]),
            Some("assistant") => {
                let mut out = Vec::new();
                let mut tasks_changed = false;
                for b in v["message"]["content"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|b| b["type"] == "tool_use")
                {
                    let tool = b["name"].as_str().unwrap_or("tool");
                    tasks_changed |= self.tasks.apply(tool, &b["input"]);
                    out.push(ProviderEvent::ToolUse {
                        tool: tool.to_string(),
                        detail: tool_detail(&b["input"]),
                    });
                }
                if tasks_changed {
                    out.push(ProviderEvent::Tasks {
                        tasks: self.tasks.tasks(),
                    });
                }
                out
            }
            Some("result") => {
                let mut out = Vec::new();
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
                ProviderEvent::ThinkingDelta { text: "hmm".into() },
                ProviderEvent::ToolUse {
                    tool: "Glob".into(),
                    detail: "**/*".into()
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
                PermissionMode::AcceptEdits => "acceptEdits",
                PermissionMode::Plan => "plan",
                PermissionMode::FullAccess => "bypassPermissions",
            };
            assert_eq!(after("--permission-mode").as_deref(), Some(expected));
        }
    }
}
