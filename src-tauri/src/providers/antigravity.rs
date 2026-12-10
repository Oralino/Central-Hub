//! Antigravity CLI adapter (T-010): continues an Antigravity conversation with
//! `~/.gemini/bin/agy.exe` in print mode and maps its NDJSON (`event` key: `init`,
//! `step_update`, `result`) onto `ProviderEvent`s. Started by `chats::runs`.
//! The prompt goes on stdin as one stream-json message: `-p` needs a value, and a prompt
//! as an argument has Windows quoting and length limits (found by test, 2026-12-10).

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::process::CliCommand;
use super::{PermissionMode, ProviderEvent, Usage, shorten, tool_detail};

/// `agy --conversation <id> --input-format stream-json --output-format stream-json
/// [--mode <m>] -p=` with one `{"event":"user",...}` line on stdin. "Ask first" passes no
/// `--mode`: agy then refuses steps that need permission, as headless mode can't ask.
pub fn command(
    program: PathBuf,
    conversation_id: &str,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
) -> CliCommand {
    let mut args: Vec<String> = vec![
        format!("--conversation={conversation_id}"),
        "--input-format=stream-json".into(),
        "--output-format=stream-json".into(),
    ];
    match mode {
        PermissionMode::Ask => {}
        PermissionMode::AcceptEdits => args.push("--mode=accept-edits".into()),
        PermissionMode::Plan => args.push("--mode=plan".into()),
    }
    args.push("-p=".into());
    let mut stdin = json!({
        "event": "user",
        "message": { "role": "user", "content": prompt },
    })
    .to_string()
    .into_bytes();
    stdin.push(b'\n');
    CliCommand {
        program,
        args: args.into_iter().map(Into::into).collect(),
        cwd,
        stdin,
        env_remove: Vec::new(),
    }
}

/// Line parser state: which tool steps were already shown, and output tokens so far.
#[derive(Debug, Default)]
pub struct Parser {
    seen_tools: HashSet<u64>,
    output_tokens: u64,
}

impl Parser {
    /// One stdout line to events. Unknown or malformed lines give none.
    pub fn line(&mut self, line: &str) -> Vec<ProviderEvent> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        match v["event"].as_str() {
            // agy doesn't name the model in its stream; the chat keeps its own.
            Some("init") => vec![ProviderEvent::Started {
                model: String::new(),
            }],
            Some("step_update") => self.step(&v["step_update"]),
            Some("result") => result(&v["result"]),
            _ => Vec::new(),
        }
    }

    fn step(&mut self, s: &Value) -> Vec<ProviderEvent> {
        match s["step_type"].as_str() {
            Some("agent_response") => {
                let mut out = Vec::new();
                if let Some(t) = s["text_delta"].as_str().filter(|t| !t.is_empty()) {
                    out.push(ProviderEvent::TextDelta {
                        text: t.to_string(),
                    });
                }
                if s["state"] == "DONE"
                    && let Some(n) = s["usage"]["output_tokens"].as_u64()
                {
                    self.output_tokens += n;
                    out.push(ProviderEvent::Usage(Usage {
                        output_tokens: self.output_tokens,
                        ..Usage::default()
                    }));
                }
                out
            }
            Some("tool") => {
                let index = s["step_index"].as_u64().unwrap_or(u64::MAX);
                if !self.seen_tools.insert(index) {
                    return Vec::new(); // later updates of a step already shown
                }
                let tool = s["tool_name"]
                    .as_str()
                    .or(s["tool_info"]["name"].as_str())
                    .unwrap_or("tool");
                vec![ProviderEvent::ToolUse {
                    tool: tool.to_string(),
                    detail: tool_detail(&s["tool_info"]["parameters"]),
                }]
            }
            // user_input, system_message and anything new: not part of the reply.
            _ => Vec::new(),
        }
    }
}

/// The final `result`: usage, refused steps, then exactly one Done or Failed.
fn result(r: &Value) -> Vec<ProviderEvent> {
    let u = &r["usage"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    let mut out = vec![ProviderEvent::Usage(Usage {
        input_tokens: n("input_tokens"),
        output_tokens: n("output_tokens"),
        cache_read_tokens: n("cache_read_tokens"),
    })];
    for d in r["denied_actions"].as_array().into_iter().flatten() {
        out.push(ProviderEvent::Refused {
            tool: d["action"].as_str().unwrap_or("action").to_string(),
            detail: shorten(d["display_name"].as_str().unwrap_or_default(), 80),
        });
    }
    out.push(if r["status"] == "SUCCESS" {
        ProviderEvent::Done {
            response: r["response"].as_str().unwrap_or_default().to_string(),
        }
    } else {
        let error = match r["error"].as_str().filter(|e| !e.trim().is_empty()) {
            Some(e) => shorten(e, 300),
            None => format!(
                "Antigravity ended with status {}",
                r["status"].as_str().unwrap_or("unknown")
            ),
        };
        ProviderEvent::Failed { error }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Shapes copied from real resumed runs of a throwaway CLI chat (2026-12-10).
    const RUN: &str = r#"{"event":"init","conversation_id":"c1","init":{"cwd":"C:\\x","tools":[],"permission_mode":"plan"}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":5,"state":"DONE","step_type":"user_input"}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":6,"state":"DONE","step_type":"system_message","duration_seconds":0.1}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":7,"state":"DONE","step_type":"agent_response","usage":{"output_tokens":40}}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":8,"state":"ACTIVE","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"Get-ChildItem -Force"}}}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":8,"state":"ERROR","step_type":"tool","tool_name":"run_command","tool_info":{"name":"run_command","parameters":{"CommandLine":"Get-ChildItem -Force"},"error":{"type":"TOOL_ERROR","message":"denied"}}}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":9,"state":"ACTIVE","step_type":"agent_response","text_delta":"PO"}}
{"event":"step_update","step_update":{"conversation_id":"c1","step_index":9,"state":"DONE","step_type":"agent_response","text_delta":"NG","usage":{"input_tokens":2664,"output_tokens":72,"thinking_tokens":69,"cache_read_tokens":20171,"total_tokens":2736}}}
{"event":"result","result":{"conversation_id":"c1","status":"SUCCESS","response":"PONG","num_turns":1,"usage":{"input_tokens":48660,"output_tokens":115,"thinking_tokens":108,"cache_read_tokens":20171,"total_tokens":48775},"denied_actions":[{"action":"command","display_name":"Get-ChildItem -Force"}]}}"#;

    #[test]
    fn maps_a_resumed_run() {
        let mut p = Parser::default();
        let events: Vec<_> = RUN.lines().flat_map(|l| p.line(l)).collect();
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: String::new()
                },
                ProviderEvent::Usage(Usage {
                    output_tokens: 40,
                    ..Usage::default()
                }),
                ProviderEvent::ToolUse {
                    tool: "run_command".into(),
                    detail: "Get-ChildItem -Force".into()
                },
                ProviderEvent::TextDelta { text: "PO".into() },
                ProviderEvent::TextDelta { text: "NG".into() },
                ProviderEvent::Usage(Usage {
                    output_tokens: 112,
                    ..Usage::default()
                }),
                ProviderEvent::Usage(Usage {
                    input_tokens: 48660,
                    output_tokens: 115,
                    cache_read_tokens: 20171
                }),
                ProviderEvent::Refused {
                    tool: "command".into(),
                    detail: "Get-ChildItem -Force".into()
                },
                ProviderEvent::Done {
                    response: "PONG".into()
                },
            ]
        );
    }

    #[test]
    fn error_results_fail() {
        let line = r#"{"event":"result","result":{"status":"ERROR","response":"","error":"conversation not found","usage":{}}}"#;
        assert_eq!(
            Parser::default().line(line).last(),
            Some(&ProviderEvent::Failed {
                error: "conversation not found".into()
            })
        );
    }

    #[test]
    fn command_sends_the_prompt_as_one_stdin_message() {
        let c = command(
            "agy.exe".into(),
            "c1",
            "C:\\x".into(),
            "say \"hi\"\nthen stop",
            PermissionMode::AcceptEdits,
        );
        let args: Vec<_> = c.args.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            args.join(" "),
            "--conversation=c1 --input-format=stream-json --output-format=stream-json --mode=accept-edits -p="
        );
        let text = String::from_utf8(c.stdin).unwrap();
        assert_eq!(text.lines().count(), 1, "one NDJSON line");
        let v: Value = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(v["event"], "user");
        assert_eq!(v["message"]["content"], "say \"hi\"\nthen stop");
        let ask = command("a".into(), "c1", "C:\\x".into(), "", PermissionMode::Ask);
        assert!(
            !ask.args
                .iter()
                .any(|a| a.to_string_lossy().starts_with("--mode"))
        );
    }
}
