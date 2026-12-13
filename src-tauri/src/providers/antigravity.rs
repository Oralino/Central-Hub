//! Antigravity CLI adapter (T-010): continues an Antigravity conversation with
//! `~/.gemini/bin/agy.exe` in print mode and maps its NDJSON (`event` key: `init`,
//! `step_update`, `result`) onto `ProviderEvent`s. Started by `chats::runs`.
//! The prompt goes on stdin as one stream-json message: `-p` needs a value, and a prompt
//! as an argument has Windows quoting and length limits (found by test, 2026-12-10).

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{Value, json};

use super::process::CliCommand;
use super::{Effort, PermissionMode, ProviderEvent, Usage, shorten, tool_detail};

/// `agy --conversation <id> --input-format stream-json --output-format stream-json
/// [--mode <m>] -p=` with one `{"event":"user",...}` line on stdin. "Ask every time" passes no
/// `--mode`: agy then refuses steps that need permission, as headless mode can't ask.
pub fn command(
    program: PathBuf,
    conversation_id: &str,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
) -> CliCommand {
    build(
        program,
        format!("--conversation={conversation_id}"),
        cwd,
        prompt,
        mode,
    )
}

/// A new conversation (T-011): `agy --model=<id> ...`, run in the chosen folder. The new
/// conversation id arrives in the `init` line.
pub fn new_command(
    program: PathBuf,
    model: &str,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
) -> CliCommand {
    build(program, format!("--model={model}"), cwd, prompt, mode)
}

/// Formats a single user turn as Antigravity stream-json stdin input.
/// Called by `build` for CLI chat/worker commands and by `orchestrator::driver` for orchestrators.
pub fn user_turn_stdin(prompt: &str) -> Vec<u8> {
    let mut stdin = json!({
        "event": "user",
        "message": { "role": "user", "content": prompt },
    })
    .to_string()
    .into_bytes();
    stdin.push(b'\n');
    stdin
}

fn build(
    program: PathBuf,
    first: String,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
) -> CliCommand {
    let mut args: Vec<String> = vec![
        first,
        "--input-format=stream-json".into(),
        "--output-format=stream-json".into(),
    ];
    match mode {
        PermissionMode::Ask => {}
        PermissionMode::AcceptEdits => args.push("--mode=accept-edits".into()),
        PermissionMode::Plan => args.push("--mode=plan".into()),
        PermissionMode::FullAccess => args.push("--dangerously-skip-permissions".into()),
    }
    args.push("-p=".into());
    CliCommand {
        program,
        args: args.into_iter().map(Into::into).collect(),
        cwd,
        stdin: user_turn_stdin(prompt),
        env_remove: Vec::new(),
        env: Vec::new(),
    }
}

/// One model family from `agy models` (T-011): `gemini-4-neon` with its levels, or a
/// model with no level variants (`gemini-pro-orchestrator`).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFamily {
    pub id: String,
    pub label: String,
    /// Thinking levels on offer, low to high; empty when the model has none.
    pub efforts: Vec<Effort>,
}

impl ModelFamily {
    /// The model id to pass to `--model` for a chosen level.
    pub fn model_id(&self, effort: Option<Effort>) -> Option<String> {
        match effort {
            None if self.efforts.is_empty() => Some(self.id.clone()),
            Some(e) if self.efforts.contains(&e) => Some(format!("{}-{}", self.id, e.word())),
            _ => None,
        }
    }
}

/// Parses `agy models` output (`<id>\t<Label>` per line; level variants end in `-low`
/// and ` (Low)` and so on) into families, in the CLI's order.
pub fn parse_models(text: &str) -> Vec<ModelFamily> {
    let mut out: Vec<ModelFamily> = Vec::new();
    for line in text.lines() {
        let Some((id, label)) = line.trim().split_once('\t') else {
            continue;
        };
        let (id, label) = (id.trim(), label.trim());
        if id.is_empty()
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
        {
            continue;
        }
        let level = Effort::ALL.into_iter().find(|e| {
            id.ends_with(&format!("-{}", e.word()))
                && label
                    .to_ascii_lowercase()
                    .ends_with(&format!("({})", e.word()))
        });
        let (fid, flabel) = match level {
            Some(e) => (
                &id[..id.len() - e.word().len() - 1],
                label[..label.rfind('(').unwrap_or(label.len())].trim_end(),
            ),
            None => (id, label),
        };
        match out.iter_mut().find(|f| f.id == fid) {
            Some(f) => f.efforts.extend(level),
            None => out.push(ModelFamily {
                id: fid.to_string(),
                label: flabel.to_string(),
                efforts: level.into_iter().collect(),
            }),
        }
    }
    for f in &mut out {
        f.efforts
            .sort_by_key(|e| Effort::ALL.iter().position(|x| x == e));
        f.efforts.dedup();
    }
    out
}

/// Line parser state: which tool steps were already shown, and output tokens so far.
#[derive(Debug, Default)]
pub struct Parser {
    seen_tools: HashSet<u64>,
    output_tokens: u64,
    /// The conversation's step list from `update_steps` (T-048).
    tasks: super::tasks::TaskBoard,
}

impl Parser {
    /// One stdout line to events. Unknown or malformed lines give none.
    pub fn line(&mut self, line: &str) -> Vec<ProviderEvent> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        match v["event"].as_str() {
            // agy names the model only for a new conversation; a resumed one keeps its own.
            Some("init") => vec![ProviderEvent::Started {
                model: v["init"]["model"].as_str().unwrap_or_default().to_string(),
                session_id: v["conversation_id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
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
                let tool = s["tool_name"]
                    .as_str()
                    .or(s["tool_info"]["name"].as_str())
                    .unwrap_or("tool");
                let mut out = Vec::new();
                // Every update of an update_steps step is read: its parameters may come late.
                if tool == "update_steps"
                    && self
                        .tasks
                        .apply_steps(&s["tool_info"]["parameters"]["steps"])
                {
                    out.push(ProviderEvent::Tasks {
                        tasks: self.tasks.tasks(),
                    });
                }
                if self.seen_tools.insert(index) {
                    out.insert(
                        0,
                        ProviderEvent::ToolUse {
                            tool: tool.to_string(),
                            detail: tool_detail(&s["tool_info"]["parameters"]),
                        },
                    );
                }
                out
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
        cache_write_tokens: 0,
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
    fn update_steps_reports_the_task_list_once_per_change() {
        let mut p = Parser::default();
        let active = r#"{"event":"step_update","step_update":{"step_index":3,"state":"ACTIVE","step_type":"tool","tool_name":"update_steps","tool_info":{"name":"update_steps","parameters":{"steps":"[{\"status\":\"in_progress\",\"title\":\"Build\"}]"}}}}"#;
        let done = active.replace("ACTIVE", "DONE");
        let first = p.line(active);
        assert!(matches!(&first[0], ProviderEvent::ToolUse { tool, .. } if tool == "update_steps"));
        assert!(
            matches!(&first[1], ProviderEvent::Tasks { tasks } if tasks.len() == 1 && tasks[0].status == "in_progress")
        );
        // The same step again changes nothing and isn't shown twice.
        assert!(p.line(&done).is_empty());
    }

    #[test]
    fn maps_a_resumed_run() {
        let mut p = Parser::default();
        let events: Vec<_> = RUN.lines().flat_map(|l| p.line(l)).collect();
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: String::new(),
                    session_id: "c1".into()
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
                    cache_read_tokens: 20171,
                    cache_write_tokens: 0,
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
    fn new_conversation_reports_its_id_and_model() {
        let line = r#"{"event":"init","conversation_id":"c9","init":{"cwd":"C:\\x","model":"gemini-4-neon-low","tools":[]}}"#;
        assert_eq!(
            Parser::default().line(line),
            vec![ProviderEvent::Started {
                model: "gemini-4-neon-low".into(),
                session_id: "c9".into()
            }]
        );
        let c = new_command(
            "a".into(),
            "gemini-4-neon-low",
            "C:\\x".into(),
            "hi",
            PermissionMode::Plan,
        );
        assert_eq!(c.args[0], "--model=gemini-4-neon-low");
    }

    #[test]
    fn models_group_by_level() {
        let text = "Fetching available models...\ngemini-4-neon-high\tGemini 4 Neon (High)\ngemini-4-neon-low\tGemini 4 Neon (Low)\ngemini-pro-orchestrator\tOrchestrator (Carbon)\nclaude-opus-5-5-medium\tClaude Opus 5.5 (Medium)\nbad id\tx\n";
        let m = parse_models(text);
        assert_eq!(m.len(), 3);
        assert_eq!(m[0].id, "gemini-4-neon");
        assert_eq!(m[0].label, "Gemini 4 Neon");
        assert_eq!(m[0].efforts, vec![Effort::Low, Effort::High]);
        assert_eq!(m[1].label, "Orchestrator (Carbon)");
        assert!(m[1].efforts.is_empty());
        assert_eq!(m[2].id, "claude-opus-5-5");
        assert_eq!(
            m[0].model_id(Some(Effort::Low)).as_deref(),
            Some("gemini-4-neon-low")
        );
        assert_eq!(m[0].model_id(Some(Effort::Max)), None);
        assert_eq!(
            m[1].model_id(None).as_deref(),
            Some("gemini-pro-orchestrator")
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
