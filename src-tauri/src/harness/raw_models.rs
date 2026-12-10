//! Real-API `RawModel` adapters for Harness B: the Anthropic Messages API and any
//! OpenAI-compatible `/v1/chat/completions` endpoint (Ollama, FreeLLMAPI, Strata).
//! Requests are plain non-streaming JSON POSTs over `providers::http`; building and parsing
//! are pure functions so they can be tested with canned JSON. Keys are never logged.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

use super::cancel::CancelToken;
use super::{HarnessMessage, ModelStep, RawModel, ToolCall, ToolDefinition};
use crate::providers::anthropic_api::ANTHROPIC_VERSION;
use crate::providers::credentials::SecretString;
use crate::providers::http::{CancelSlot, StreamOutcome, stream_lines};
use crate::providers::{Usage, shorten};

/// Output cap sent to the Anthropic API per turn.
const ANTHROPIC_MAX_TOKENS: u64 = 16000;
/// Largest response body accepted from a provider.
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
/// Idle timeout while waiting for a (non-streaming) response.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
const EFFORT_LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// POSTs `body` as JSON and returns the parsed JSON response. Called by both adapters;
/// wires a per-request cancel flag and `CancelSlot` to `cancel` so cancelling aborts the
/// blocking HTTP call at once.
fn post_json(
    url: &str,
    headers: &[(&str, &str)],
    body: &Value,
    cancel: &CancelToken,
) -> Result<Value, String> {
    if cancel.is_cancelled() {
        return Err("cancelled".into());
    }
    let flag = Arc::new(AtomicBool::new(false));
    let slot = Arc::new(CancelSlot::default());
    {
        let flag = Arc::clone(&flag);
        let slot = Arc::clone(&slot);
        cancel.register(Box::new(move || {
            flag.store(true, Ordering::SeqCst);
            slot.abort();
        }));
    }

    let payload = body.to_string().into_bytes();
    let mut text = String::new();
    let mut too_large = false;
    let outcome = stream_lines(
        "POST",
        url,
        headers,
        Some(&payload),
        &flag,
        &slot,
        IDLE_TIMEOUT,
        &mut |line| {
            if text.len() + line.len() + 1 > MAX_BODY_BYTES {
                too_large = true;
                return false;
            }
            if !text.is_empty() {
                text.push('\n');
            }
            text.push_str(line);
            true
        },
    );
    match outcome {
        Ok(StreamOutcome::Cancelled) => return Err("cancelled".into()),
        Ok(StreamOutcome::Completed) => {}
        Err(e) => return Err(shorten(&e, 400)),
    }
    if too_large {
        return Err("provider response exceeded 16 MB".into());
    }
    serde_json::from_str(&text).map_err(|e| format!("invalid JSON response: {e}"))
}

/// Maps a `usage` object's token fields; `None` when the object is absent.
fn usage_from(
    usage: Option<&Value>,
    input: &str,
    output: &str,
    cache_read: Option<&str>,
) -> Option<Usage> {
    let u = usage?;
    let get = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0);
    Some(Usage {
        input_tokens: get(input),
        output_tokens: get(output),
        cache_read_tokens: cache_read.map(get).unwrap_or(0),
    })
}

/// Anthropic Messages API backend for the Harness B tool loop (`POST {base}/v1/messages`).
pub struct AnthropicRawModel {
    base_url: String,
    api_key: SecretString,
    model: String,
    effort: Option<String>,
    cancel: CancelToken,
}

impl AnthropicRawModel {
    /// Builds the adapter; `base_url` has no `/v1` suffix (e.g. `https://api.anthropic.com`).
    /// Used by the orchestrator when launching a raw Anthropic worker.
    pub fn new(
        base_url: String,
        api_key: SecretString,
        model: String,
        effort: Option<String>,
        cancel: CancelToken,
    ) -> Self {
        Self {
            base_url,
            api_key,
            model,
            effort,
            cancel,
        }
    }
}

impl RawModel for AnthropicRawModel {
    fn model_name(&self) -> &str {
        &self.model
    }

    fn next_step(
        &self,
        messages: &[HarnessMessage],
        tools: &[ToolDefinition],
    ) -> Result<ModelStep, String> {
        let body = anthropic_request_body(&self.model, self.effort.as_deref(), messages, tools);
        let url = format!("{}/v1/messages", self.base_url.trim_end_matches('/'));
        let headers = [
            ("x-api-key", self.api_key.expose()),
            ("anthropic-version", ANTHROPIC_VERSION),
            ("content-type", "application/json"),
        ];
        let resp = post_json(&url, &headers, &body, &self.cancel)?;
        parse_anthropic_response(&resp)
    }
}

/// Builds the Messages API request body. Tool definitions keep their order and bytes across
/// turns (cache-friendly); assistant turns with `provider_content` are replayed verbatim.
pub fn anthropic_request_body(
    model: &str,
    effort: Option<&str>,
    messages: &[HarnessMessage],
    tools: &[ToolDefinition],
) -> Value {
    let mut system: Vec<&str> = Vec::new();
    let mut out: Vec<Value> = Vec::new();
    let mut pending_results: Vec<Value> = Vec::new();

    fn flush(out: &mut Vec<Value>, pending: &mut Vec<Value>) {
        if !pending.is_empty() {
            out.push(json!({ "role": "user", "content": std::mem::take(pending) }));
        }
    }

    for m in messages {
        if let HarnessMessage::Tool {
            call_id,
            content,
            is_error,
            ..
        } = m
        {
            pending_results.push(json!({
                "type": "tool_result",
                "tool_use_id": call_id,
                "content": content,
                "is_error": is_error,
            }));
            continue;
        }
        flush(&mut out, &mut pending_results);
        match m {
            HarnessMessage::System { content } => system.push(content),
            HarnessMessage::User { content } => {
                out.push(json!({ "role": "user", "content": content }));
            }
            HarnessMessage::Assistant {
                text,
                tool_calls,
                provider_content,
            } => {
                if let Some(content) = provider_content {
                    out.push(json!({ "role": "assistant", "content": content }));
                    continue;
                }
                let mut blocks: Vec<Value> = Vec::new();
                if let Some(t) = text.as_deref().filter(|t| !t.is_empty()) {
                    blocks.push(json!({ "type": "text", "text": t }));
                }
                for c in tool_calls {
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": c.id,
                        "name": c.name,
                        "input": c.arguments,
                    }));
                }
                if !blocks.is_empty() {
                    out.push(json!({ "role": "assistant", "content": blocks }));
                }
            }
            HarnessMessage::Tool { .. } => {}
        }
    }
    flush(&mut out, &mut pending_results);

    let mut body = json!({
        "model": model,
        "max_tokens": ANTHROPIC_MAX_TOKENS,
        "messages": out,
    });
    if !system.is_empty() {
        body["system"] = Value::String(system.join("\n\n"));
    }
    if !tools.is_empty() {
        body["tools"] = Value::Array(
            tools
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": t.input_schema,
                    })
                })
                .collect(),
        );
    }
    if let Some(e) = effort.filter(|e| EFFORT_LEVELS.contains(e)) {
        body["output_config"] = json!({ "effort": e });
    }
    body
}

/// Turns a Messages API response into a `ModelStep`: tool_use -> `ToolCalls` (with the whole
/// content array kept for verbatim replay), refusal and truncation -> `Err`, else `Final`.
pub fn parse_anthropic_response(resp: &Value) -> Result<ModelStep, String> {
    let stop = resp
        .get("stop_reason")
        .and_then(Value::as_str)
        .unwrap_or("");
    let usage = usage_from(
        resp.get("usage"),
        "input_tokens",
        "output_tokens",
        Some("cache_read_input_tokens"),
    );
    if stop == "refusal" {
        let category = resp
            .pointer("/stop_details/category")
            .and_then(Value::as_str)
            .unwrap_or("unspecified");
        return Ok(ModelStep::Failed {
            error: format!("model refused: {category}"),
            usage,
        });
    }
    // A reply cut off at max_tokens may end in a truncated tool call (e.g. half a file for
    // write_file), so it is never run.
    if stop == "max_tokens" {
        return Ok(ModelStep::Failed {
            error: "response stopped at max_tokens before finishing".into(),
            usage,
        });
    }
    let content = resp.get("content").cloned().unwrap_or_else(|| json!([]));
    let mut texts: Vec<&str> = Vec::new();
    let mut calls: Vec<ToolCall> = Vec::new();
    for block in content.as_array().into_iter().flatten() {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                if let Some(t) = block.get("text").and_then(Value::as_str) {
                    texts.push(t);
                }
            }
            Some("tool_use") => calls.push(ToolCall {
                id: block
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                name: block
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                arguments: block.get("input").cloned().unwrap_or_else(|| json!({})),
            }),
            _ => {}
        }
    }
    let text = texts.join("\n");
    if !calls.is_empty() && stop == "tool_use" {
        return Ok(ModelStep::ToolCalls {
            text: (!text.is_empty()).then_some(text),
            calls,
            usage,
            provider_content: Some(content),
        });
    }
    Ok(ModelStep::Final {
        response: text,
        usage,
    })
}

/// OpenAI-compatible chat-completions backend for the Harness B tool loop (Ollama,
/// FreeLLMAPI, Strata). `base_url` is the API root ending in `/v1`.
pub struct OpenAiCompatRawModel {
    base_url: String,
    bearer: Option<SecretString>,
    model: String,
    cancel: CancelToken,
}

impl OpenAiCompatRawModel {
    /// Builds the adapter; the `Authorization` header is sent only when `bearer` is set.
    /// Used by the orchestrator when launching raw Ollama/FreeLLMAPI/Strata workers.
    pub fn new(
        base_url: String,
        bearer: Option<SecretString>,
        model: String,
        cancel: CancelToken,
    ) -> Self {
        Self {
            base_url,
            bearer,
            model,
            cancel,
        }
    }
}

impl RawModel for OpenAiCompatRawModel {
    fn model_name(&self) -> &str {
        &self.model
    }

    fn next_step(
        &self,
        messages: &[HarnessMessage],
        tools: &[ToolDefinition],
    ) -> Result<ModelStep, String> {
        let body = openai_request_body(&self.model, messages, tools);
        let url = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let auth = self
            .bearer
            .as_ref()
            .map(|b| format!("Bearer {}", b.expose()));
        let mut headers: Vec<(&str, &str)> = vec![("content-type", "application/json")];
        if let Some(a) = auth.as_deref() {
            headers.push(("authorization", a));
        }
        let resp = post_json(&url, &headers, &body, &self.cancel)?;
        parse_openai_response(&resp)
    }
}

/// Builds the `/chat/completions` request body (non-streaming, function tools).
pub fn openai_request_body(
    model: &str,
    messages: &[HarnessMessage],
    tools: &[ToolDefinition],
) -> Value {
    let msgs: Vec<Value> = messages
        .iter()
        .map(|m| match m {
            HarnessMessage::System { content } => json!({ "role": "system", "content": content }),
            HarnessMessage::User { content } => json!({ "role": "user", "content": content }),
            HarnessMessage::Assistant {
                text, tool_calls, ..
            } => {
                let mut v = json!({
                    "role": "assistant",
                    "content": text.clone().map(Value::String).unwrap_or(Value::Null),
                });
                if !tool_calls.is_empty() {
                    v["tool_calls"] = Value::Array(
                        tool_calls
                            .iter()
                            .map(|c| {
                                json!({
                                    "id": c.id,
                                    "type": "function",
                                    "function": {
                                        "name": c.name,
                                        "arguments": c.arguments.to_string(),
                                    },
                                })
                            })
                            .collect(),
                    );
                }
                v
            }
            HarnessMessage::Tool {
                call_id, content, ..
            } => json!({ "role": "tool", "tool_call_id": call_id, "content": content }),
        })
        .collect();
    let mut body = json!({ "model": model, "stream": false, "messages": msgs });
    if !tools.is_empty() {
        body["tools"] = Value::Array(
            tools
                .iter()
                .map(|t| {
                    json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": t.input_schema,
                        },
                    })
                })
                .collect(),
        );
    }
    body
}

/// Turns a chat-completions response into a `ModelStep`. Unparseable tool `arguments` become
/// `{"_raw": "<string>"}` so the loop reports a tool error instead of failing the run.
pub fn parse_openai_response(resp: &Value) -> Result<ModelStep, String> {
    let message = resp
        .pointer("/choices/0/message")
        .ok_or("response has no choices[0].message")?;
    let usage = usage_from(
        resp.get("usage"),
        "prompt_tokens",
        "completion_tokens",
        None,
    );
    if resp
        .pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        == Some("length")
    {
        return Ok(ModelStep::Failed {
            error: "response stopped at the model's output limit before finishing".into(),
            usage,
        });
    }
    let text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let calls: Vec<ToolCall> = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, c)| {
            let raw = c.pointer("/function/arguments");
            let arguments = match raw {
                Some(Value::String(s)) if s.trim().is_empty() => json!({}),
                Some(Value::String(s)) => {
                    serde_json::from_str(s).unwrap_or_else(|_| json!({ "_raw": s }))
                }
                Some(v @ Value::Object(_)) => v.clone(),
                _ => json!({}),
            };
            ToolCall {
                id: c
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("call_{i}")),
                name: c
                    .pointer("/function/name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                arguments,
            }
        })
        .collect();
    if calls.is_empty() {
        return Ok(ModelStep::Final {
            response: text,
            usage,
        });
    }
    Ok(ModelStep::ToolCalls {
        text: (!text.is_empty()).then_some(text),
        calls,
        usage,
        provider_content: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::harness::harness_tool_definitions;
    use crate::providers::http::{read_test_http_request, write_test_http_response};
    use std::net::TcpListener;
    use std::thread;

    fn tool_call(id: &str) -> ToolCall {
        ToolCall {
            id: id.into(),
            name: "read_file".into(),
            arguments: json!({ "path": "a.txt" }),
        }
    }

    fn tool_msg(id: &str, err: bool) -> HarnessMessage {
        HarnessMessage::Tool {
            call_id: id.into(),
            name: "read_file".into(),
            content: format!("result {id}"),
            is_error: err,
        }
    }

    /// Serves one canned JSON response on localhost; returns the base URL and a handle that
    /// yields the raw request text.
    fn serve_once(body: Value) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req = read_test_http_request(&mut stream);
            let payload = body.to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                payload.len(),
                payload
            );
            write_test_http_response(&mut stream, resp.as_bytes());
            req
        });
        (format!("http://{addr}"), handle)
    }

    fn thinking_content() -> Value {
        json!([
            { "type": "thinking", "thinking": "hmm", "signature": "sig123" },
            { "type": "text", "text": "Reading." },
            { "type": "tool_use", "id": "toolu_1", "name": "read_file", "input": { "path": "a.txt" } }
        ])
    }

    #[test]
    fn anthropic_body_replays_provider_content_and_merges_tool_results() {
        let content = thinking_content();
        let messages = vec![
            HarnessMessage::System {
                content: "sys".into(),
            },
            HarnessMessage::User {
                content: "go".into(),
            },
            HarnessMessage::Assistant {
                text: Some("Reading.".into()),
                tool_calls: vec![tool_call("toolu_1"), tool_call("toolu_2")],
                provider_content: Some(content.clone()),
            },
            tool_msg("toolu_1", false),
            tool_msg("toolu_2", true),
        ];
        let tools = harness_tool_definitions();
        let body = anthropic_request_body("claude-x", Some("high"), &messages, &tools);
        assert_eq!(body["model"], "claude-x");
        assert_eq!(body["max_tokens"], 16000);
        assert_eq!(body["system"], "sys");
        assert_eq!(body["output_config"], json!({ "effort": "high" }));
        assert!(body.get("tool_choice").is_none());
        assert!(body.get("thinking").is_none());
        assert!(body.get("temperature").is_none());
        assert_eq!(body["tools"][0]["name"], "read_file");
        assert_eq!(body["tools"][0]["input_schema"], tools[0].input_schema);
        let msgs = body["messages"].as_array().unwrap();
        assert_eq!(msgs.len(), 3);
        assert_eq!(msgs[1]["content"], content);
        assert_eq!(msgs[2]["role"], "user");
        let results = msgs[2]["content"].as_array().unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0]["tool_use_id"], "toolu_1");
        assert_eq!(results[0]["is_error"], false);
        assert_eq!(results[1]["tool_use_id"], "toolu_2");
        assert_eq!(results[1]["is_error"], true);
    }

    #[test]
    fn anthropic_body_rebuilds_assistant_without_provider_content_and_drops_bad_effort() {
        let messages = vec![HarnessMessage::Assistant {
            text: Some("hi".into()),
            tool_calls: vec![tool_call("t1")],
            provider_content: None,
        }];
        let body = anthropic_request_body("m", Some("turbo"), &messages, &[]);
        assert!(body.get("output_config").is_none());
        assert!(body.get("system").is_none());
        assert!(body.get("tools").is_none());
        let blocks = body["messages"][0]["content"].as_array().unwrap();
        assert_eq!(blocks[0], json!({ "type": "text", "text": "hi" }));
        assert_eq!(blocks[1]["type"], "tool_use");
        assert_eq!(blocks[1]["input"], json!({ "path": "a.txt" }));
    }

    #[test]
    fn anthropic_parse_tool_use_keeps_whole_content_and_usage() {
        let resp = json!({
            "stop_reason": "tool_use",
            "content": thinking_content(),
            "usage": { "input_tokens": 10, "output_tokens": 5, "cache_read_input_tokens": 3 }
        });
        match parse_anthropic_response(&resp).unwrap() {
            ModelStep::ToolCalls {
                text,
                calls,
                usage,
                provider_content,
            } => {
                assert_eq!(text.as_deref(), Some("Reading."));
                assert_eq!(calls.len(), 1);
                assert_eq!(calls[0].id, "toolu_1");
                assert_eq!(calls[0].arguments, json!({ "path": "a.txt" }));
                assert_eq!(provider_content, Some(thinking_content()));
                assert_eq!(
                    usage,
                    Some(Usage {
                        input_tokens: 10,
                        output_tokens: 5,
                        cache_read_tokens: 3
                    })
                );
            }
            other => panic!("expected ToolCalls, got {other:?}"),
        }
    }

    #[test]
    fn anthropic_parse_final_refusal_and_max_tokens() {
        let fin = json!({
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "a" }, { "type": "text", "text": "b" }],
        });
        match parse_anthropic_response(&fin).unwrap() {
            ModelStep::Final { response, usage } => {
                assert_eq!(response, "a\nb");
                assert!(usage.is_none());
            }
            other => panic!("expected Final, got {other:?}"),
        }
        let refusal = json!({
            "stop_reason": "refusal",
            "stop_details": { "category": "cyber" },
            "content": [],
            "usage": { "input_tokens": 7, "output_tokens": 2 }
        });
        match parse_anthropic_response(&refusal).unwrap() {
            ModelStep::Failed { error, usage } => {
                assert_eq!(error, "model refused: cyber");
                assert_eq!(usage.unwrap().input_tokens, 7, "billed tokens still count");
            }
            other => panic!("expected Failed, got {other:?}"),
        }
        // Cut off mid tool call: never run the (possibly truncated) call.
        let cut = json!({
            "stop_reason": "max_tokens",
            "content": [{ "type": "tool_use", "id": "t1", "name": "write_file", "input": { "path": "a" } }]
        });
        assert!(matches!(
            parse_anthropic_response(&cut).unwrap(),
            ModelStep::Failed { ref error, .. } if error.contains("max_tokens")
        ));
        let length = json!({
            "choices": [{ "finish_reason": "length", "message": { "content": "half" } }],
            "usage": { "prompt_tokens": 5, "completion_tokens": 9 }
        });
        assert!(matches!(
            parse_openai_response(&length).unwrap(),
            ModelStep::Failed { usage: Some(_), .. }
        ));
    }

    #[test]
    fn openai_body_maps_messages_and_tools() {
        let messages = vec![
            HarnessMessage::System {
                content: "sys".into(),
            },
            HarnessMessage::User {
                content: "go".into(),
            },
            HarnessMessage::Assistant {
                text: None,
                tool_calls: vec![tool_call("c1")],
                provider_content: None,
            },
            tool_msg("c1", false),
        ];
        let body = openai_request_body("llama", &messages, &harness_tool_definitions());
        assert_eq!(body["stream"], false);
        assert_eq!(body["tools"][0]["type"], "function");
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        assert!(body["tools"][0]["function"]["parameters"].is_object());
        let m = body["messages"].as_array().unwrap();
        assert_eq!(m[0]["role"], "system");
        assert!(m[2]["content"].is_null());
        let args = m[2]["tool_calls"][0]["function"]["arguments"]
            .as_str()
            .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(args).unwrap(),
            json!({ "path": "a.txt" })
        );
        assert_eq!(m[3]["role"], "tool");
        assert_eq!(m[3]["tool_call_id"], "c1");
    }

    #[test]
    fn openai_parse_tool_calls_final_and_invalid_arguments() {
        let resp = json!({
            "choices": [{ "message": { "content": null, "tool_calls": [
                { "id": "c1", "type": "function",
                  "function": { "name": "read_file", "arguments": "{\"path\":\"a.txt\"}" } },
                { "id": "c2", "type": "function",
                  "function": { "name": "write_file", "arguments": "{oops" } }
            ] } }],
            "usage": { "prompt_tokens": 7, "completion_tokens": 2 }
        });
        match parse_openai_response(&resp).unwrap() {
            ModelStep::ToolCalls {
                text,
                calls,
                usage,
                provider_content,
            } => {
                assert!(text.is_none());
                assert!(provider_content.is_none());
                assert_eq!(calls[0].arguments, json!({ "path": "a.txt" }));
                assert_eq!(calls[1].arguments, json!({ "_raw": "{oops" }));
                assert_eq!(
                    usage,
                    Some(Usage {
                        input_tokens: 7,
                        output_tokens: 2,
                        cache_read_tokens: 0
                    })
                );
            }
            other => panic!("expected ToolCalls, got {other:?}"),
        }
        let fin = json!({ "choices": [{ "message": { "content": "done", "tool_calls": [] } }] });
        match parse_openai_response(&fin).unwrap() {
            ModelStep::Final { response, .. } => assert_eq!(response, "done"),
            other => panic!("expected Final, got {other:?}"),
        }
        assert!(parse_openai_response(&json!({})).is_err());
    }

    #[test]
    fn anthropic_adapter_posts_to_local_server() {
        let (base, server) = serve_once(json!({
            "stop_reason": "tool_use",
            "content": thinking_content(),
            "usage": { "input_tokens": 1, "output_tokens": 2 }
        }));
        let model = AnthropicRawModel::new(
            base,
            SecretString::new("test-key"),
            "claude-x".into(),
            None,
            CancelToken::new(),
        );
        let step = model
            .next_step(
                &[HarnessMessage::User {
                    content: "go".into(),
                }],
                &harness_tool_definitions(),
            )
            .unwrap();
        let req = server.join().unwrap().to_ascii_lowercase();
        assert!(req.starts_with("post /v1/messages "));
        assert!(req.contains("x-api-key: test-key"));
        assert!(req.contains(&format!("anthropic-version: {ANTHROPIC_VERSION}")));
        assert!(req.contains("\"model\":\"claude-x\""));
        assert!(matches!(step, ModelStep::ToolCalls { .. }));
    }

    #[test]
    fn openai_adapter_posts_to_local_server_with_and_without_bearer() {
        for bearer in [Some("test-key"), None] {
            let (base, server) = serve_once(json!({
                "choices": [{ "message": { "content": "hello" } }],
                "usage": { "prompt_tokens": 4, "completion_tokens": 1 }
            }));
            let model = OpenAiCompatRawModel::new(
                format!("{base}/v1"),
                bearer.map(SecretString::new),
                "llama".into(),
                CancelToken::new(),
            );
            let step = model
                .next_step(
                    &[HarnessMessage::User {
                        content: "hi".into(),
                    }],
                    &[],
                )
                .unwrap();
            let req = server.join().unwrap().to_ascii_lowercase();
            assert!(req.starts_with("post /v1/chat/completions "));
            assert!(req.contains("\"stream\":false"));
            assert_eq!(
                req.contains("authorization: bearer test-key"),
                bearer.is_some()
            );
            match step {
                ModelStep::Final { response, usage } => {
                    assert_eq!(response, "hello");
                    assert_eq!(usage.unwrap().input_tokens, 4);
                }
                other => panic!("expected Final, got {other:?}"),
            }
        }
    }

    #[test]
    fn cancelled_token_fails_without_a_request() {
        let cancel = CancelToken::new();
        cancel.cancel();
        let model =
            OpenAiCompatRawModel::new("http://127.0.0.1:9/v1".into(), None, "m".into(), cancel);
        let err = model.next_step(&[], &[]).unwrap_err();
        assert_eq!(err, "cancelled");
    }
}
