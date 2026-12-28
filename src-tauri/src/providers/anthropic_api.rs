//! Anthropic Messages API adapter (`POST /v1/messages`, SSE streaming).
//! Loads the API key from `CredentialStore` (`CentralHub:anthropic`) and maps SSE
//! events (`message_start`, `content_block_*`, `message_delta`, `message_stop`, `error`)
//! onto `ProviderEvent`s without ever exposing the key in logs or errors.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::credentials::{CredentialStore, load_provider_key};
use super::http::{CancelSlot, SseFeed, StreamOutcome, stream_lines};
use super::{Provider, ProviderEvent, RunningTask, TaskRequest, Usage, shorten, tool_detail};

pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";
pub const ANTHROPIC_VERSION: &str = "2023-06-01";
pub const DEFAULT_MAX_TOKENS: u64 = 8192;

/// Configuration for the Anthropic Messages API client.
#[derive(Debug, Clone)]
pub struct AnthropicConfig {
    pub base_url: String,
    pub max_tokens: u64,
    pub system: Option<String>,
    pub idle_timeout: Duration,
}

impl Default for AnthropicConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_string(),
            max_tokens: DEFAULT_MAX_TOKENS,
            system: None,
            idle_timeout: Duration::from_secs(30 * 60),
        }
    }
}

/// Anthropic Messages API adapter implementing `Provider`.
pub struct AnthropicApiProvider {
    store: Arc<dyn CredentialStore>,
    config: AnthropicConfig,
}

impl AnthropicApiProvider {
    pub fn new(store: Arc<dyn CredentialStore>) -> Self {
        Self {
            store,
            config: AnthropicConfig::default(),
        }
    }

    pub fn with_config(store: Arc<dyn CredentialStore>, config: AnthropicConfig) -> Self {
        Self { store, config }
    }
}

impl Provider for AnthropicApiProvider {
    fn name(&self) -> &str {
        "anthropic_api"
    }

    fn start(&self, request: TaskRequest) -> RunningTask {
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_slot = Arc::new(CancelSlot::default());

        let api_key = match load_provider_key(self.store.as_ref(), "anthropic") {
            Ok(Some(k)) => k,
            Ok(None) => {
                let _ = tx.send(ProviderEvent::Failed {
                    error: "Anthropic API key is not configured in Windows Credential Manager."
                        .into(),
                });
                return RunningTask::new(rx, Box::new(|| {}));
            }
            Err(e) => {
                let _ = tx.send(ProviderEvent::Failed { error: e });
                return RunningTask::new(rx, Box::new(|| {}));
            }
        };

        let config = self.config.clone();
        let flag = Arc::clone(&cancelled);
        let slot = Arc::clone(&cancel_slot);

        thread::spawn(move || {
            let endpoint = messages_endpoint(&config.base_url);
            let mut body = json!({
                "model": request.model,
                "max_tokens": config.max_tokens,
                "stream": true,
                "messages": super::history_messages(&request.history, &request.prompt),
            });
            if let Some(sys) = config.system.as_deref().filter(|s| !s.trim().is_empty()) {
                body["system"] = Value::String(sys.to_string());
            }
            if thinks_by_default(&request.model) {
                body["thinking"] = json!({"type": "adaptive", "display": "summarized"});
            }
            let payload = body.to_string().into_bytes();

            let mut sse = SseFeed::default();
            let mut parser = AnthropicSseParser::default();
            let mut ended = false;

            let headers = [
                ("x-api-key", api_key.expose()),
                ("anthropic-version", ANTHROPIC_VERSION),
                ("content-type", "application/json"),
                ("accept", "text/event-stream"),
            ];

            let outcome = stream_lines(
                "POST",
                &endpoint,
                &headers,
                Some(&payload),
                &flag,
                &slot,
                config.idle_timeout,
                &mut |line| {
                    if let Some((event_name, data)) = sse.line(line) {
                        for ev in parser.feed(&event_name, &data) {
                            let terminal = ev.is_terminal();
                            if tx.send(ev).is_err() {
                                return false;
                            }
                            if terminal {
                                ended = true;
                                return false;
                            }
                        }
                    }
                    true
                },
            );

            drop(api_key);

            if !ended
                && !matches!(outcome, Ok(StreamOutcome::Cancelled))
                && let Some((event_name, data)) = sse.flush()
            {
                for ev in parser.feed(&event_name, &data) {
                    if ev.is_terminal() {
                        ended = true;
                    }
                    let _ = tx.send(ev);
                }
            }

            if !ended {
                match outcome {
                    Ok(StreamOutcome::Cancelled) => {
                        let _ = tx.send(ProviderEvent::Cancelled);
                    }
                    Ok(StreamOutcome::Completed) => {
                        for ev in parser.finish() {
                            let _ = tx.send(ev);
                        }
                    }
                    Err(err) => {
                        let _ = tx.send(ProviderEvent::Failed {
                            error: shorten(&err, 300),
                        });
                    }
                }
            }
        });

        RunningTask::new(
            rx,
            Box::new(move || {
                cancelled.store(true, Ordering::SeqCst);
                cancel_slot.abort();
            }),
        )
    }
}

fn messages_endpoint(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        format!("{trimmed}/messages")
    } else {
        format!("{trimmed}/v1/messages")
    }
}

#[derive(Debug, Clone)]
struct PendingTool {
    name: String,
    initial_input: Value,
    input_json: String,
}

/// Pure Anthropic Messages SSE parser -> `ProviderEvent`s.
#[derive(Debug, Default)]
pub struct AnthropicSseParser {
    started: bool,
    response: String,
    usage: Usage,
    last_emitted_usage: Option<Usage>,
    tools: HashMap<u64, PendingTool>,
    ended: bool,
}

impl AnthropicSseParser {
    /// Feeds one SSE `(event, data)` pair and returns the resulting `ProviderEvent`s.
    pub fn feed(&mut self, event_name: &str, data: &str) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        let trimmed = data.trim();
        if trimmed.is_empty() || trimmed == "[DONE]" {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            return Vec::new();
        };
        let kind = v["type"].as_str().unwrap_or(event_name);
        match kind {
            "message_start" => self.on_message_start(&v),
            "content_block_start" => self.on_block_start(&v),
            "content_block_delta" => self.on_block_delta(&v),
            "content_block_stop" => self.on_block_stop(&v),
            "message_delta" => self.on_message_delta(&v),
            "message_stop" => self.on_message_stop(),
            "error" => self.on_error(&v),
            _ => Vec::new(),
        }
    }

    /// Completes the stream at EOF if `message_stop` never arrived.
    pub fn finish(&mut self) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        vec![ProviderEvent::Failed {
            error: "Anthropic API stream ended before message_stop.".into(),
        }]
    }

    fn on_message_start(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let msg = &v["message"];
        let u = &msg["usage"];
        let write = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
        self.usage.input_tokens = u["input_tokens"].as_u64().unwrap_or(0) + write;
        self.usage.cache_write_tokens = write;
        self.usage.cache_read_tokens = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
        if let Some(out) = u["output_tokens"].as_u64() {
            self.usage.output_tokens = out;
        }
        if self.started {
            return Vec::new();
        }
        self.started = true;
        vec![ProviderEvent::Started {
            model: msg["model"].as_str().unwrap_or_default().to_string(),
            session_id: msg["id"].as_str().unwrap_or_default().to_string(),
        }]
    }

    fn on_block_start(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let index = v["index"].as_u64().unwrap_or(0);
        let block = &v["content_block"];
        if block["type"] == "tool_use" {
            self.tools.insert(
                index,
                PendingTool {
                    name: block["name"].as_str().unwrap_or("tool").to_string(),
                    initial_input: block["input"].clone(),
                    input_json: String::new(),
                },
            );
        }
        // The summary of a thought arrives seconds after it starts, or not at all (T-116).
        if block["type"] == "thinking" {
            return vec![ProviderEvent::ThinkingStarted];
        }
        Vec::new()
    }

    fn on_block_delta(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let index = v["index"].as_u64().unwrap_or(0);
        let delta = &v["delta"];
        match delta["type"].as_str() {
            Some("text_delta") => match delta["text"].as_str() {
                Some(t) if !t.is_empty() => {
                    self.response.push_str(t);
                    vec![ProviderEvent::TextDelta {
                        text: t.to_string(),
                    }]
                }
                _ => Vec::new(),
            },
            // Shown as the chat's "Thought for…" block (T-062); never part of the reply.
            Some("thinking_delta") => match delta["thinking"].as_str() {
                Some(t) if !t.is_empty() => vec![ProviderEvent::ThinkingDelta {
                    text: t.to_string(),
                }],
                _ => Vec::new(),
            },
            Some("input_json_delta") => {
                if let Some(part) = delta["partial_json"].as_str()
                    && let Some(tool) = self.tools.get_mut(&index)
                {
                    tool.input_json.push_str(part);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn on_block_stop(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let index = v["index"].as_u64().unwrap_or(0);
        let Some(tool) = self.tools.remove(&index) else {
            return Vec::new();
        };
        let input = if !tool.input_json.trim().is_empty() {
            serde_json::from_str::<Value>(&tool.input_json).unwrap_or(tool.initial_input)
        } else {
            tool.initial_input
        };
        vec![ProviderEvent::ToolUse {
            tool: tool.name,
            detail: tool_detail(&input),
            summary: None,
        }]
    }

    fn on_message_delta(&mut self, v: &Value) -> Vec<ProviderEvent> {
        let u = &v["usage"];
        if u.is_null() {
            return Vec::new();
        }
        if let Some(out) = u["output_tokens"].as_u64() {
            self.usage.output_tokens = out;
        }
        if let Some(inp) = u["input_tokens"].as_u64() {
            let write = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
            self.usage.input_tokens = inp + write;
            self.usage.cache_write_tokens = write;
        }
        if let Some(cache) = u["cache_read_input_tokens"].as_u64() {
            self.usage.cache_read_tokens = cache;
        }
        self.last_emitted_usage = Some(self.usage);
        vec![ProviderEvent::Usage(self.usage)]
    }

    fn on_message_stop(&mut self) -> Vec<ProviderEvent> {
        let mut out = Vec::new();
        let mut indices: Vec<u64> = self.tools.keys().copied().collect();
        indices.sort_unstable();
        for index in indices {
            if let Some(tool) = self.tools.remove(&index) {
                let input =
                    serde_json::from_str::<Value>(&tool.input_json).unwrap_or(tool.initial_input);
                out.push(ProviderEvent::ToolUse {
                    tool: tool.name,
                    detail: tool_detail(&input),
                    summary: None,
                });
            }
        }
        if self.last_emitted_usage != Some(self.usage) {
            self.last_emitted_usage = Some(self.usage);
            out.push(ProviderEvent::Usage(self.usage));
        }
        self.ended = true;
        out.push(ProviderEvent::Done {
            response: self.response.clone(),
        });
        out
    }

    fn on_error(&mut self, v: &Value) -> Vec<ProviderEvent> {
        self.ended = true;
        let msg = v["error"]["message"]
            .as_str()
            .or_else(|| v["message"].as_str())
            .unwrap_or("Anthropic API error");
        vec![ProviderEvent::Failed {
            error: shorten(msg, 300),
        }]
    }
}

/// Models that think on every request with the reasoning text hidden by default. Asking
/// for a summary changes only what is returned, not what is billed (T-062). Older models,
/// where thinking is off unless asked for, are left as they are.
fn thinks_by_default(model: &str) -> bool {
    [
        "claude-opus-5",
        "claude-sonnet-5",
        "claude-haiku-5",
        "claude-fable-",
        "claude-mythos-",
    ]
    .iter()
    .any(|p| model.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::{MemoryCredentialStore, save_provider_key};
    use std::io::Write;
    use std::net::TcpListener;

    const FIXTURE_SSE: &str = "\
event: message_start
data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_01\",\"model\":\"claude-sonnet-5-5\",\"usage\":{\"input_tokens\":12,\"cache_creation_input_tokens\":8,\"cache_read_input_tokens\":100,\"output_tokens\":1}}}

event: content_block_start
data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\"}}

event: content_block_delta
data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"secret thought\"}}

event: content_block_stop
data: {\"type\":\"content_block_stop\",\"index\":0}

event: content_block_start
data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"read_file\",\"input\":{}}}

event: content_block_delta
data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"file_path\\\": \\\"src/lib.rs\\\"}\"}}

event: content_block_stop
data: {\"type\":\"content_block_stop\",\"index\":1}

event: content_block_start
data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}

event: content_block_delta
data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"All \"}}

event: content_block_delta
data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"text_delta\",\"text\":\"done.\"}}

event: content_block_stop
data: {\"type\":\"content_block_stop\",\"index\":2}

event: message_delta
data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":15}}

event: message_stop
data: {\"type\":\"message_stop\"}
";

    fn parse_sse_fixture(raw: &str) -> Vec<ProviderEvent> {
        let mut sse = SseFeed::default();
        let mut parser = AnthropicSseParser::default();
        let mut events = Vec::new();
        for line in raw.lines() {
            if let Some((ev, data)) = sse.line(line) {
                events.extend(parser.feed(&ev, &data));
            }
        }
        if let Some((ev, data)) = sse.flush() {
            events.extend(parser.feed(&ev, &data));
        }
        events
    }

    #[test]
    fn only_models_that_always_think_ask_for_a_summary() {
        assert!(thinks_by_default("claude-opus-5-5"));
        assert!(thinks_by_default("claude-sonnet-5"));
        assert!(thinks_by_default("claude-fable-5-2"));
        assert!(!thinks_by_default("claude-opus-4-8"));
        assert!(!thinks_by_default("claude-haiku-4-5"));
    }

    #[test]
    fn parses_messages_sse_fixture() {
        let events = parse_sse_fixture(FIXTURE_SSE);
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "claude-sonnet-5-5".into(),
                    session_id: "msg_01".into(),
                },
                ProviderEvent::ThinkingStarted,
                ProviderEvent::ThinkingDelta {
                    text: "secret thought".into(),
                },
                ProviderEvent::ToolUse {
                    tool: "read_file".into(),
                    detail: "src/lib.rs".into(),
                    summary: None
                },
                ProviderEvent::TextDelta {
                    text: "All ".into(),
                },
                ProviderEvent::TextDelta {
                    text: "done.".into(),
                },
                ProviderEvent::Usage(Usage {
                    input_tokens: 20,
                    output_tokens: 15,
                    cache_read_tokens: 100,
                    cache_write_tokens: 8,
                }),
                ProviderEvent::Done {
                    response: "All done.".into(),
                },
            ]
        );
    }

    #[test]
    fn parses_sse_error_event() {
        let raw = "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}\n\n";
        let events = parse_sse_fixture(raw);
        assert_eq!(
            events,
            vec![ProviderEvent::Failed {
                error: "Overloaded".into(),
            }]
        );
    }

    #[test]
    fn messages_carry_the_history_and_keep_system_apart() {
        use crate::providers::{ChatTurn, TurnRole};
        let (addr, server) =
            crate::providers::http::serve_once_capturing_body("text/event-stream", FIXTURE_SSE);
        let store = Arc::new(MemoryCredentialStore::new());
        save_provider_key(store.as_ref(), "anthropic", "sk-ant-test-9999").unwrap();
        let provider = AnthropicApiProvider::with_config(
            store,
            AnthropicConfig {
                base_url: format!("http://{addr}"),
                system: Some("be brief".into()),
                ..AnthropicConfig::default()
            },
        );
        let _: Vec<_> = provider
            .start(TaskRequest {
                prompt: "three".into(),
                model: "claude-sonnet-5-5".into(),
                history: vec![
                    ChatTurn {
                        role: TurnRole::User,
                        text: "one".into(),
                    },
                    ChatTurn {
                        role: TurnRole::Assistant,
                        text: "two".into(),
                    },
                ],
            })
            .events
            .iter()
            .collect();
        let sent = server.join().unwrap();
        assert_eq!(sent["system"], "be brief");
        assert_eq!(
            sent["messages"],
            json!([
                { "role": "user", "content": "one" },
                { "role": "assistant", "content": "two" },
                { "role": "user", "content": "three" },
            ])
        );
    }

    #[test]
    fn missing_key_fails_immediately_without_network() {
        let store = Arc::new(MemoryCredentialStore::new());
        let provider = AnthropicApiProvider::new(store);
        let task = provider.start(TaskRequest {
            prompt: "hi".into(),
            model: "claude-sonnet-5-5".into(),
            history: Vec::new(),
        });
        let events: Vec<_> = task.events.iter().collect();
        assert_eq!(
            events,
            vec![ProviderEvent::Failed {
                error: "Anthropic API key is not configured in Windows Credential Manager.".into(),
            }]
        );
    }

    #[test]
    fn client_streams_over_local_tcp_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req =
                crate::providers::http::read_test_http_request(&mut stream).to_ascii_lowercase();
            assert!(req.contains("x-api-key: sk-ant-test-9999"), "{req}");
            assert!(req.contains("post /v1/messages "), "{req}");

            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                FIXTURE_SSE.len(),
                FIXTURE_SSE
            );
            crate::providers::http::write_test_http_response(&mut stream, response.as_bytes());
        });

        let store = Arc::new(MemoryCredentialStore::new());
        save_provider_key(store.as_ref(), "anthropic", "sk-ant-test-9999").unwrap();

        let provider = AnthropicApiProvider::with_config(
            store,
            AnthropicConfig {
                base_url: format!("http://{addr}"),
                ..AnthropicConfig::default()
            },
        );
        let task = provider.start(TaskRequest {
            prompt: "hello".into(),
            model: "claude-sonnet-5-5".into(),
            history: Vec::new(),
        });
        let events: Vec<_> = task.events.iter().collect();
        server.join().unwrap();
        assert_eq!(events.len(), 8);
        assert_eq!(
            events.last(),
            Some(&ProviderEvent::Done {
                response: "All done.".into()
            })
        );
    }

    #[test]
    fn chunked_sse_cancel_and_error_never_leak_key() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            // Request 1: chunked SSE stream that pauses after first event until client cancels.
            let (mut s1, _) = listener.accept().unwrap();
            let _ = crate::providers::http::read_test_http_request(&mut s1);
            let chunk1 = "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m_c\",\"model\":\"claude-sonnet-5-5\",\"usage\":{\"input_tokens\":1,\"output_tokens\":1}}}\n\n";
            let hdr = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
            s1.write_all(hdr.as_bytes()).unwrap();
            let frame = format!("{:x}\r\n{}\r\n", chunk1.len(), chunk1);
            s1.write_all(frame.as_bytes()).unwrap();
            let _ = s1.flush();
            thread::sleep(Duration::from_millis(400));

            // Request 2: 401 unauthorized response; verify secret key is never echoed in Failed error.
            let (mut s2, _) = listener.accept().unwrap();
            let _ = crate::providers::http::read_test_http_request(&mut s2);
            let err_body =
                r#"{"error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
            let resp2 = format!(
                "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                err_body.len(),
                err_body
            );
            crate::providers::http::write_test_http_response(&mut s2, resp2.as_bytes());
        });

        let store = Arc::new(MemoryCredentialStore::new());
        let secret = "sk-ant-do-not-leak-this-secret-value";
        save_provider_key(store.as_ref(), "anthropic", secret).unwrap();

        let provider = AnthropicApiProvider::with_config(
            store,
            AnthropicConfig {
                base_url: format!("http://{addr}"),
                ..AnthropicConfig::default()
            },
        );

        let task = provider.start(TaskRequest {
            prompt: "hi".into(),
            model: "claude-sonnet-5-5".into(),
            history: Vec::new(),
        });
        let first = task.events.recv_timeout(Duration::from_secs(3)).unwrap();
        assert!(matches!(first, ProviderEvent::Started { .. }));
        task.cancel();
        let rest: Vec<_> = task.events.iter().collect();
        assert_eq!(rest.last(), Some(&ProviderEvent::Cancelled));

        let err_events: Vec<_> = provider
            .start(TaskRequest {
                prompt: "hi".into(),
                model: "claude-sonnet-5-5".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        server.join().unwrap();
        match err_events.as_slice() {
            [ProviderEvent::Failed { error }] => {
                assert!(error.contains("401"), "{error}");
                assert!(!error.contains(secret));
            }
            other => panic!("unexpected events: {other:?}"),
        }
    }
}
