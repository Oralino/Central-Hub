//! Claude Code CLI adapter (T-010): continues an existing Claude Code session in print
//! mode and maps its `stream-json` output onto `ProviderEvent`s. Started by
//! `chats::runs`; the process itself runs through `process::start`.
//! Format notes: `T-010-stream-formats` (checked with throwaway sessions, 2026-12-10).

use std::path::PathBuf;

use serde_json::Value;

use super::process::CliCommand;
use super::{Effort, PermissionMode, ProviderEvent, Usage, shorten, tool_detail};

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

fn build(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
    extra: &[&str],
) -> CliCommand {
    let mode = match mode {
        PermissionMode::Ask => "default",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::FullAccess => "bypassPermissions",
    };
    let mut args = vec!["-p"];
    args.extend_from_slice(extra);
    args.extend([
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
}

impl Parser {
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
            Some("system") if v["subtype"] == "init" => vec![ProviderEvent::Started {
                model: v["model"].as_str().unwrap_or_default().to_string(),
                session_id: v["session_id"].as_str().unwrap_or_default().to_string(),
            }],
            Some("stream_event") => self.stream_event(&v["event"]),
            Some("assistant") => v["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|b| b["type"] == "tool_use")
                .map(|b| ProviderEvent::ToolUse {
                    tool: b["name"].as_str().unwrap_or("tool").to_string(),
                    detail: tool_detail(&b["input"]),
                })
                .collect(),
            Some("result") => result(&v),
            Some("rate_limit_event") => {
                // Records Claude Code's quota for the Usage tab; no chat event.
                crate::usage::quota::note_claude_rate_limit(&v["rate_limit_info"]);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn running_usage(&self) -> ProviderEvent {
        ProviderEvent::Usage(Usage {
            input_tokens: self.input_done,
            output_tokens: self.output_done + self.output_current,
            cache_read_tokens: self.cache_done,
        })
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
            Some("message_start") => {
                self.output_current = 0;
                let u = &e["message"]["usage"];
                let n = |k: &str| u[k].as_u64().unwrap_or(0);
                let input = n("input_tokens") + n("cache_creation_input_tokens");
                let cache = n("cache_read_input_tokens");
                if input + cache == 0 {
                    return Vec::new();
                }
                self.input_done += input;
                self.cache_done += cache;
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

/// The final `result` line: usage, refused steps, then exactly one Done or Failed.
fn result(v: &Value) -> Vec<ProviderEvent> {
    let u = &v["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let mut out = vec![ProviderEvent::Usage(Usage {
        input_tokens: n("input_tokens") + n("cache_creation_input_tokens"),
        output_tokens: n("output_tokens"),
        cache_read_tokens: n("cache_read_input_tokens"),
    })];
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
                cache_read_tokens: 1000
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
                cache_read_tokens: 2100
            })]
        );
    }

    /// Shapes copied from a real resumed run (2026-12-10), content replaced.
    const RUN: &str = r#"{"type":"system","subtype":"hook_started","hook_name":"SessionStart"}
{"type":"system","subtype":"init","model":"claude-haiku-5-5","session_id":"s1","cwd":"C:\\x","permissionMode":"acceptEdits","tools":["Read"]}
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
{"type":"result","subtype":"success","is_error":false,"result":"DONE","usage":{"input_tokens":4,"cache_creation_input_tokens":100,"cache_read_input_tokens":7000,"output_tokens":305},"permission_denials":[]}"#;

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
                    cache_read_tokens: 7000
                }),
                ProviderEvent::Done {
                    response: "DONE".into()
                },
            ]
        );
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
            "-p --resume s1 --output-format stream-json --verbose --include-partial-messages --permission-mode acceptEdits"
        );
        let ask = command("c".into(), "s1", "C:\\x".into(), "", PermissionMode::Ask);
        assert_eq!(ask.args.last().unwrap(), "default");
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
            "-p --model opus --effort high --output-format stream-json --verbose --include-partial-messages --permission-mode plan"
        );
        assert_eq!(new.stdin, b"hi");
    }
}
