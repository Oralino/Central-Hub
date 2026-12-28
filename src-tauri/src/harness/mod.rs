//! Raw-model tool loop (Harness B) strictly scoped to one worker worktree (T-013).
//! Exposes `read_file`, `write_file`, `list_dir`, and `run_command` with canonical
//! path-escape rejection, an explicit command allowlist, output caps, and Windows Job
//! Object cancellation.

pub mod cancel;
pub mod raw_models;
pub mod sandbox;

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::thread;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use cancel::CancelToken;
use sandbox::{SandboxConfig, SandboxError, WorktreeSandbox};

use crate::providers::{ProviderEvent, RunningTask, Usage, tool_detail_line};

/// Default tool-loop turn cap: 0 means none, like Claude Code and Antigravity. A run is
/// bounded by the owner's job limits, cancel, and the provider's own errors instead.
pub const DEFAULT_MAX_TURNS: usize = 0;

/// JSON schema descriptor for one Harness B tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

/// Returns the four worktree-scoped tool definitions for Harness B.
pub fn harness_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition {
            name: "read_file".into(),
            description: "Read a file inside the assigned worktree.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path inside the worktree." },
                    "start_line": { "type": "integer", "minimum": 1 },
                    "max_lines": { "type": "integer", "minimum": 1 }
                },
                "required": ["path"]
            }),
        },
        ToolDefinition {
            name: "write_file".into(),
            description: "Create or overwrite a file inside the assigned worktree.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative path inside the worktree." },
                    "content": { "type": "string", "description": "Full UTF-8 file contents." }
                },
                "required": ["path", "content"]
            }),
        },
        ToolDefinition {
            name: "list_dir".into(),
            description: "List files and folders inside a directory in the assigned worktree."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative directory path (defaults to '.')." }
                }
            }),
        },
        ToolDefinition {
            name: "run_command".into(),
            description: "Run an allowlisted build/test command inside the assigned worktree."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "program": { "type": "string", "description": "Bare allowlisted program name (e.g. cargo, npm, pytest)." },
                    "args": { "type": "array", "items": { "type": "string" } }
                },
                "required": ["program"]
            }),
        },
    ]
}

/// A tool invocation requested by a raw model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Value,
}

/// Conversation message tracked by the Harness B tool loop.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "camelCase")]
pub enum HarnessMessage {
    System {
        content: String,
    },
    User {
        content: String,
    },
    Assistant {
        text: Option<String>,
        tool_calls: Vec<ToolCall>,
        /// Provider-native response content (e.g. Anthropic content blocks incl. thinking)
        /// replayed verbatim on the next request.
        #[serde(default)]
        provider_content: Option<Value>,
    },
    Tool {
        call_id: String,
        name: String,
        content: String,
        is_error: bool,
    },
}

/// One step returned by a raw model backend inside Harness B.
#[derive(Debug, Clone)]
pub enum ModelStep {
    ToolCalls {
        text: Option<String>,
        calls: Vec<ToolCall>,
        usage: Option<Usage>,
        provider_content: Option<Value>,
    },
    Final {
        response: String,
        usage: Option<Usage>,
    },
    /// The model stopped without a usable reply (refusal, cut off at the output limit).
    /// Its tokens were still billed, so `usage` is counted before the run fails.
    Failed { error: String, usage: Option<Usage> },
}

/// Contract implemented by raw-model adapters (Ollama, Strata, API models) to drive Harness B.
pub trait RawModel: Send + Sync {
    fn model_name(&self) -> &str;
    fn next_step(
        &self,
        messages: &[HarnessMessage],
        tools: &[ToolDefinition],
    ) -> Result<ModelStep, String>;
}

/// Settings for a Harness B tool loop run.
#[derive(Debug, Clone)]
pub struct HarnessConfig {
    pub sandbox: SandboxConfig,
    pub max_turns: usize,
    pub system_prompt: Option<String>,
    /// Reviewer and QA workers: `write_file` is not offered and is refused if called anyway.
    pub read_only: bool,
}

impl Default for HarnessConfig {
    fn default() -> Self {
        Self {
            sandbox: SandboxConfig::default(),
            max_turns: DEFAULT_MAX_TURNS,
            system_prompt: None,
            read_only: false,
        }
    }
}

/// Result of executing one sandboxed tool call.
#[derive(Debug, Clone)]
pub struct ExecutedTool {
    pub content: String,
    pub is_error: bool,
    pub refused: Option<String>,
    pub cancelled: bool,
}

/// Executes one Harness B tool call against `sandbox`.
pub fn execute_tool_call(
    sandbox: &WorktreeSandbox,
    call: &ToolCall,
    cancel: &CancelToken,
) -> ExecutedTool {
    let result: Result<Value, SandboxError> = match call.name.as_str() {
        "read_file" => {
            let path = call
                .arguments
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("");
            let start_line = call
                .arguments
                .get("start_line")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            let max_lines = call
                .arguments
                .get("max_lines")
                .and_then(Value::as_u64)
                .map(|v| v as usize);
            sandbox
                .read_file(path, start_line, max_lines)
                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
        }
        "write_file" => {
            let path = call
                .arguments
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("");
            let content = call
                .arguments
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| SandboxError::InvalidArgument("missing 'content' string".into()));
            content.and_then(|c| {
                sandbox
                    .write_file(path, c)
                    .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
            })
        }
        "list_dir" => {
            let path = call.arguments.get("path").and_then(Value::as_str);
            sandbox
                .list_dir(path)
                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
        }
        "run_command" => {
            let program = call
                .arguments
                .get("program")
                .and_then(Value::as_str)
                .unwrap_or("");
            let args: Vec<String> = call
                .arguments
                .get("args")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            sandbox
                .run_command(program, &args, cancel)
                .map(|r| serde_json::to_value(r).unwrap_or(Value::Null))
        }
        other => Err(SandboxError::CommandNotAllowed(format!(
            "unknown tool '{other}'"
        ))),
    };

    match result {
        Ok(val) => ExecutedTool {
            content: serde_json::to_string(&val).unwrap_or_default(),
            is_error: false,
            refused: None,
            cancelled: false,
        },
        Err(SandboxError::Cancelled) => ExecutedTool {
            content: "cancelled".into(),
            is_error: true,
            refused: None,
            cancelled: true,
        },
        Err(err) => {
            let msg = err.to_string();
            let refused = if err.is_refusal() {
                Some(msg.clone())
            } else {
                None
            };
            ExecutedTool {
                content: msg,
                is_error: true,
                refused,
                cancelled: false,
            }
        }
    }
}

/// Runs the Harness B tool loop on a background thread and returns a standard `RunningTask`.
/// Cancelling the returned `RunningTask` (or `cancel`) terminates any running command's
/// Windows Job Object immediately and ends the stream with `ProviderEvent::Cancelled`.
pub fn run_tool_loop(
    worktree: PathBuf,
    model: Arc<dyn RawModel>,
    prompt: String,
    config: HarnessConfig,
    cancel: CancelToken,
) -> RunningTask {
    let (tx, rx) = mpsc::channel();
    let loop_cancel = cancel.child();
    let stop_token = loop_cancel.clone();

    thread::spawn(move || {
        let sandbox = match WorktreeSandbox::new(&worktree, config.sandbox.clone()) {
            Ok(sb) => sb,
            Err(e) => {
                let _ = tx.send(ProviderEvent::Failed {
                    error: e.to_string(),
                });
                return;
            }
        };

        if tx
            .send(ProviderEvent::Started {
                model: model.model_name().to_string(),
                session_id: String::new(),
            })
            .is_err()
        {
            return;
        }

        let mut tools = harness_tool_definitions();
        if config.read_only {
            tools.retain(|t| t.name != "write_file");
        }
        let mut messages = Vec::new();
        if let Some(sys) = config.system_prompt {
            messages.push(HarnessMessage::System { content: sys });
        }
        messages.push(HarnessMessage::User { content: prompt });

        let mut total_usage = Usage::default();

        let turns: Box<dyn Iterator<Item = usize>> = if config.max_turns == 0 {
            Box::new(0..)
        } else {
            Box::new(0..config.max_turns)
        };
        for _turn in turns {
            if loop_cancel.is_cancelled() {
                let _ = tx.send(ProviderEvent::Cancelled);
                return;
            }

            let step = match model.next_step(&messages, &tools) {
                Ok(s) => s,
                Err(error) => {
                    let _ = tx.send(ProviderEvent::Failed { error });
                    return;
                }
            };

            if loop_cancel.is_cancelled() {
                let _ = tx.send(ProviderEvent::Cancelled);
                return;
            }

            match step {
                ModelStep::Failed { error, usage } => {
                    if let Some(u) = usage {
                        add_usage(&mut total_usage, u);
                        let _ = tx.send(ProviderEvent::Usage(total_usage));
                    }
                    let _ = tx.send(ProviderEvent::Failed { error });
                    return;
                }
                ModelStep::Final { response, usage } => {
                    if let Some(u) = usage {
                        add_usage(&mut total_usage, u);
                        let _ = tx.send(ProviderEvent::Usage(total_usage));
                    }
                    if !response.is_empty() {
                        let _ = tx.send(ProviderEvent::TextDelta {
                            text: response.clone(),
                        });
                    }
                    let _ = tx.send(ProviderEvent::Done { response });
                    return;
                }
                ModelStep::ToolCalls {
                    text,
                    calls,
                    usage,
                    provider_content,
                } => {
                    if let Some(u) = usage {
                        add_usage(&mut total_usage, u);
                        let _ = tx.send(ProviderEvent::Usage(total_usage));
                    }
                    if let Some(t) = &text
                        && !t.is_empty()
                    {
                        let _ = tx.send(ProviderEvent::TextDelta { text: t.clone() });
                    }
                    messages.push(HarnessMessage::Assistant {
                        text,
                        tool_calls: calls.clone(),
                        provider_content,
                    });

                    for call in calls {
                        if loop_cancel.is_cancelled() {
                            let _ = tx.send(ProviderEvent::Cancelled);
                            return;
                        }
                        let detail = tool_detail_line(&call.arguments);
                        let _ = tx.send(ProviderEvent::ToolUse {
                            tool: call.name.clone(),
                            detail: detail.clone(),
                            summary: None,
                        });

                        let outcome = if config.read_only && call.name == "write_file" {
                            ExecutedTool {
                                content: "write_file is not available: this worker is read-only"
                                    .into(),
                                is_error: true,
                                refused: Some("read-only worker cannot write files".into()),
                                cancelled: false,
                            }
                        } else {
                            execute_tool_call(&sandbox, &call, &loop_cancel)
                        };
                        if outcome.cancelled || loop_cancel.is_cancelled() {
                            let _ = tx.send(ProviderEvent::Cancelled);
                            return;
                        }
                        if let Some(reason) = outcome.refused {
                            let _ = tx.send(ProviderEvent::Refused {
                                tool: call.name.clone(),
                                detail: reason,
                            });
                        }
                        messages.push(HarnessMessage::Tool {
                            call_id: call.id,
                            name: call.name,
                            content: outcome.content,
                            is_error: outcome.is_error,
                        });
                    }
                }
            }
        }

        let _ = tx.send(ProviderEvent::Failed {
            error: format!(
                "tool loop reached maximum of {} turns without finishing",
                config.max_turns
            ),
        });
    });

    RunningTask::new(rx, Box::new(move || stop_token.cancel()))
}

fn add_usage(acc: &mut Usage, delta: Usage) {
    acc.add(delta);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use tempfile::TempDir;

    struct ScriptedModel {
        name: String,
        steps: Mutex<VecDeque<ModelStep>>,
    }

    impl ScriptedModel {
        fn new(steps: Vec<ModelStep>) -> Arc<Self> {
            Arc::new(Self {
                name: "scripted-raw".into(),
                steps: Mutex::new(steps.into()),
            })
        }
    }

    impl RawModel for ScriptedModel {
        fn model_name(&self) -> &str {
            &self.name
        }

        fn next_step(
            &self,
            _messages: &[HarnessMessage],
            _tools: &[ToolDefinition],
        ) -> Result<ModelStep, String> {
            self.steps
                .lock()
                .unwrap()
                .pop_front()
                .ok_or_else(|| "no more scripted steps".into())
        }
    }

    #[test]
    fn tool_loop_executes_valid_tools_and_emits_refused_for_escape_and_disallowed_cmd() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("wt");
        std::fs::create_dir_all(&wt).unwrap();

        let model = ScriptedModel::new(vec![
            ModelStep::ToolCalls {
                text: Some("Inspecting and writing.".into()),
                calls: vec![
                    ToolCall {
                        id: "c1".into(),
                        name: "write_file".into(),
                        arguments: json!({ "path": "notes.txt", "content": "hello worktree" }),
                    },
                    ToolCall {
                        id: "c2".into(),
                        name: "read_file".into(),
                        arguments: json!({ "path": "../outside.txt" }),
                    },
                    ToolCall {
                        id: "c3".into(),
                        name: "run_command".into(),
                        arguments: json!({ "program": "powershell", "args": ["-c", "dir"] }),
                    },
                ],
                usage: Some(Usage {
                    input_tokens: 100,
                    output_tokens: 40,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                }),
                provider_content: None,
            },
            ModelStep::Final {
                response: "Created notes.txt".into(),
                usage: Some(Usage {
                    input_tokens: 50,
                    output_tokens: 20,
                    cache_read_tokens: 10,
                    cache_write_tokens: 0,
                }),
            },
        ]);

        let task = run_tool_loop(
            wt.clone(),
            model,
            "write notes.txt".into(),
            HarnessConfig::default(),
            CancelToken::new(),
        );
        let events: Vec<_> = task.events.iter().collect();

        assert_eq!(
            std::fs::read_to_string(wt.join("notes.txt")).unwrap(),
            "hello worktree"
        );
        let refused_tools: Vec<&str> = events
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::Refused { tool, .. } => Some(tool.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(refused_tools, vec!["read_file", "run_command"]);
        assert!(matches!(
            events.last(),
            Some(ProviderEvent::Done { response }) if response == "Created notes.txt"
        ));
        assert!(events.iter().any(|e| matches!(
            e,
            ProviderEvent::Usage(u) if u.input_tokens == 150 && u.output_tokens == 60 && u.cache_read_tokens == 10
        )));
    }
}
