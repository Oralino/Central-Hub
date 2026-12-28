//! FreeLLMAPI local gateway adapter (`http://127.0.0.1:31415`):
//! - Status & model discovery via `GET /v1/models`
//! - Optional gateway bearer token from `CredentialStore` (`CentralHub:freellm`)
//! - Harness A worker-only env builder (`ANTHROPIC_BASE_URL=http://127.0.0.1:31415`)
//! - Harness B `FreeLlmProvider` streaming `/v1/chat/completions` SSE via `ChatCompletionsParser`

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::credentials::{CredentialStore, MemoryCredentialStore, SecretString, load_provider_key};
use super::http::{CancelSlot, SseFeed, StreamOutcome, get_json, stream_lines};
use super::openai::{ChatCompletionsParser, endpoint_url};
use super::process::CliCommand;
use super::{
    Effort, PermissionMode, Provider, ProviderEvent, RunningTask, TaskRequest, claude_cli, shorten,
};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:31415";

/// Whether Central offers the FreeLLMAPI connection. Off (owner, T-193): Central's own API router
/// replaces it. The code, the saved token and old chats stay; `true` brings it back.
pub const ENABLED: bool = false;

/// Err while the connection is off, for old chats and team members still set to it.
pub fn check_enabled() -> Result<(), String> {
    if ENABLED {
        Ok(())
    } else {
        Err("The FreeLLMAPI connection is switched off. Pick another model.".into())
    }
}

/// Why FreeLLMAPI is unusable when it answers 401 or 403; shown in Settings and the picker.
pub const NEEDS_TOKEN: &str =
    "FreeLLMAPI is running but refused the hub. Add its access token in Settings > Providers.";

/// Health and model list result from `GET /v1/models`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FreeLlmStatus {
    pub running: bool,
    pub models: Vec<String>,
    pub error: Option<String>,
}

/// Normalizes a FreeLLMAPI gateway base URL (`http://127.0.0.1:31415`).
pub fn normalize_base_url(base_url: Option<&str>) -> String {
    let raw = base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_BASE_URL);
    let no_slash = raw.trim_end_matches('/');
    no_slash.strip_suffix("/v1").unwrap_or(no_slash).to_string()
}

/// Parses OpenAI-compatible `GET /v1/models` JSON (`{"data":[{"id":"..."}]}`).
pub fn parse_models(body: &str) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|e| format!("Invalid FreeLLMAPI /v1/models JSON: {e}"))?;
    let mut out = Vec::new();
    if let Some(data) = v["data"].as_array() {
        for item in data {
            if let Some(id) = item["id"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
                out.push(id.to_string());
            }
        }
        return Ok(out);
    }
    if let Some(models) = v["models"].as_array() {
        for item in models {
            if let Some(id) = item
                .as_str()
                .or_else(|| item["id"].as_str())
                .or_else(|| item["name"].as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                out.push(id.to_string());
            }
        }
        return Ok(out);
    }
    Err("FreeLLMAPI /v1/models response is missing 'data' array.".into())
}

/// Queries `GET /v1/models` against `base_url` with an optional bearer token from `store`.
pub fn check_status(
    base_url: &str,
    store: Option<&dyn CredentialStore>,
    timeout: Duration,
) -> FreeLlmStatus {
    let token: Option<SecretString> = store
        .and_then(|s| load_provider_key(s, "freellm").ok())
        .flatten();
    let url = endpoint_url(&normalize_base_url(Some(base_url)), "/models");
    let auth = token.as_ref().map(|t| format!("Bearer {}", t.expose()));
    let mut headers = Vec::new();
    if let Some(ref value) = auth {
        headers.push(("authorization", value.as_str()));
    }
    let res = get_json(&url, &headers, timeout);
    drop(auth);
    drop(token);

    match res {
        Ok((200..=299, bytes)) => {
            let text = String::from_utf8_lossy(&bytes);
            match parse_models(&text) {
                Ok(models) => FreeLlmStatus {
                    running: true,
                    models,
                    error: None,
                },
                Err(e) => FreeLlmStatus {
                    running: true,
                    models: Vec::new(),
                    error: Some(e),
                },
            }
        }
        // Up, but refusing the hub: no token saved, or the wrong one (T-033).
        Ok((401 | 403, _)) => FreeLlmStatus {
            running: false,
            models: Vec::new(),
            error: Some(NEEDS_TOKEN.into()),
        },
        Ok((status, _)) => FreeLlmStatus {
            running: false,
            models: Vec::new(),
            error: Some(format!("FreeLLMAPI returned HTTP {status}")),
        },
        Err(e) => FreeLlmStatus {
            running: false,
            models: Vec::new(),
            error: Some(e),
        },
    }
}

/// Builds worker-only environment variables for a Harness A Claude Code worker
/// targeting FreeLLMAPI (`ANTHROPIC_BASE_URL=http://127.0.0.1:31415`).
/// Never writes to `~/.claude/settings.json` or `~/.claude/settings.gateway.json`.
pub fn harness_a_env(base_url: Option<&str>, auth_token: Option<&str>) -> Vec<(String, String)> {
    let mut env = vec![("ANTHROPIC_BASE_URL".into(), normalize_base_url(base_url))];
    if let Some(tok) = auth_token.map(str::trim).filter(|s| !s.is_empty()) {
        env.push(("ANTHROPIC_AUTH_TOKEN".into(), tok.to_string()));
    }
    env
}

/// Loads any optional `CentralHub:freellm` token from `store` and builds Harness A env vars.
pub fn harness_a_env_from_store(
    base_url: Option<&str>,
    store: &dyn CredentialStore,
) -> Result<Vec<(String, String)>, String> {
    let token = load_provider_key(store, "freellm")?;
    Ok(harness_a_env(
        base_url,
        token.as_ref().map(SecretString::expose),
    ))
}

/// Builds a Harness A Claude Code command plus worker-only env vars for FreeLLMAPI.
#[allow(clippy::too_many_arguments)]
pub fn harness_a_command(
    claude_program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    mode: PermissionMode,
    model: &str,
    effort: Option<Effort>,
    base_url: Option<&str>,
    auth_token: Option<&str>,
) -> (CliCommand, Vec<(String, String)>) {
    let cmd = claude_cli::new_command(claude_program, cwd, prompt, mode, model, effort);
    (cmd, harness_a_env(base_url, auth_token))
}

/// Configuration for `FreeLlmProvider`.
#[derive(Debug, Clone)]
pub struct FreeLlmConfig {
    pub base_url: String,
    pub system: Option<String>,
    pub idle_timeout: Duration,
}

impl Default for FreeLlmConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_string(),
            system: None,
            idle_timeout: Duration::from_secs(30 * 60),
        }
    }
}

/// FreeLLMAPI Harness B adapter streaming `/v1/chat/completions` SSE. Also the plain chat of
/// Central's own API router (`through_relay`), which speaks the same.
pub struct FreeLlmProvider {
    store: Arc<dyn CredentialStore>,
    config: FreeLlmConfig,
    /// Set for the router: its relay token, used instead of the gateway's saved one.
    relay: Option<Arc<crate::routing::Lease>>,
}

impl FreeLlmProvider {
    pub fn new(store: Arc<dyn CredentialStore>) -> Self {
        Self {
            store,
            config: FreeLlmConfig::default(),
            relay: None,
        }
    }

    pub fn with_config(store: Arc<dyn CredentialStore>, config: FreeLlmConfig) -> Self {
        Self {
            store,
            config,
            relay: None,
        }
    }

    /// A plain chat on the router (T-193): `config` with the relay's address, and the token
    /// that is revoked once the reply ends. Called by `chats::runs::build_plain_provider`.
    pub fn through_relay(lease: crate::routing::Lease, config: FreeLlmConfig) -> Self {
        Self {
            store: Arc::new(MemoryCredentialStore::new()),
            config: FreeLlmConfig {
                base_url: lease.base_url.clone(),
                ..config
            },
            relay: Some(Arc::new(lease)),
        }
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            store: Arc::new(MemoryCredentialStore::new()),
            config: FreeLlmConfig {
                base_url: normalize_base_url(Some(&base_url.into())),
                ..FreeLlmConfig::default()
            },
            relay: None,
        }
    }
}

impl Default for FreeLlmProvider {
    fn default() -> Self {
        Self::new(Arc::new(MemoryCredentialStore::new()))
    }
}

/// Sends a reply's events. On the router a reply that ends without any text says so: small free
/// models sometimes only think, or ask for a tool a plain chat doesn't have. Err: nobody listens.
struct AnswerSender {
    tx: mpsc::Sender<ProviderEvent>,
    router: bool,
}

impl AnswerSender {
    fn send(&self, event: ProviderEvent) -> Result<(), ()> {
        let empty =
            matches!(&event, ProviderEvent::Done { response, .. } if response.trim().is_empty());
        self.tx
            .send(if self.router && empty {
                ProviderEvent::Failed {
                    error:
                        "The model ended without an answer. Send it again, or pick another model."
                            .into(),
                }
            } else {
                event
            })
            .map_err(drop)
    }
}

impl Provider for FreeLlmProvider {
    fn name(&self) -> &str {
        "freellm"
    }

    fn start(&self, request: TaskRequest) -> RunningTask {
        let (events, rx) = mpsc::channel();
        let tx = AnswerSender {
            tx: events,
            router: self.relay.is_some(),
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_slot = Arc::new(CancelSlot::default());
        let answers = self.relay.as_ref().and_then(|lease| lease.log());

        let token = match &self.relay {
            Some(lease) => Some(SecretString::new(lease.token.clone())),
            None => match load_provider_key(self.store.as_ref(), "freellm") {
                Ok(opt) => opt,
                Err(e) => {
                    let _ = tx.send(ProviderEvent::Failed { error: e });
                    return RunningTask::new(rx, Box::new(|| {}));
                }
            },
        };

        // Held by the reply's thread, so the relay accepts the token until the reply ends.
        let relay = self.relay.clone();
        let config = self.config.clone();
        let flag = Arc::clone(&cancelled);
        let slot = Arc::clone(&cancel_slot);

        thread::spawn(move || {
            let endpoint = endpoint_url(
                &normalize_base_url(Some(&config.base_url)),
                "/chat/completions",
            );
            let messages =
                super::chat_messages(config.system.as_deref(), &request.history, &request.prompt);

            let payload = json!({
                "model": request.model,
                "messages": messages,
                "stream": true,
                "stream_options": { "include_usage": true },
            })
            .to_string()
            .into_bytes();

            let auth_header = token.as_ref().map(|t| format!("Bearer {}", t.expose()));
            let mut headers: Vec<(&str, &str)> = vec![
                ("content-type", "application/json"),
                ("accept", "text/event-stream"),
            ];
            if let Some(ref auth) = auth_header {
                headers.push(("authorization", auth.as_str()));
            }

            let mut sse = SseFeed::default();
            let mut parser = ChatCompletionsParser::default();
            let mut ended = false;

            let outcome = stream_lines(
                "POST",
                &endpoint,
                &headers,
                Some(&payload),
                &flag,
                &slot,
                config.idle_timeout,
                &mut |line| {
                    if let Some((_, data)) = sse.line(line) {
                        for ev in parser.feed(&data) {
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

            drop(auth_header);
            drop(token);
            drop(relay);

            if !ended
                && !matches!(outcome, Ok(StreamOutcome::Cancelled))
                && let Some((_, data)) = sse.flush()
            {
                for ev in parser.feed(&data) {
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
        .with_answers(answers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::Usage;
    use crate::providers::credentials::save_provider_key;
    use std::net::TcpListener;

    #[test]
    fn harness_a_env_is_worker_only_and_normalizes_url() {
        assert_eq!(
            harness_a_env(None, None),
            vec![("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:31415".into())]
        );

        let store = MemoryCredentialStore::new();
        save_provider_key(&store, "freellm", "gw-secret-token-9876").unwrap();
        let env = harness_a_env_from_store(Some("http://127.0.0.1:31415/v1/"), &store).unwrap();
        assert_eq!(
            env,
            vec![
                ("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:31415".into()),
                ("ANTHROPIC_AUTH_TOKEN".into(), "gw-secret-token-9876".into()),
            ]
        );

        let (cmd, cmd_env) = harness_a_command(
            "claude.exe".into(),
            "C:\\repo".into(),
            "check",
            PermissionMode::AcceptEdits,
            "qwen-2.5",
            None,
            None,
            None,
        );
        assert_eq!(cmd.stdin, b"check");
        assert_eq!(
            cmd_env,
            vec![("ANTHROPIC_BASE_URL".into(), "http://127.0.0.1:31415".into())]
        );
    }

    #[test]
    fn parses_v1_models_fixture() {
        let raw = r#"{"object":"list","data":[{"id":"gemini-2.5-flash"},{"id":"llama-3.3-70b"}]}"#;
        assert_eq!(
            parse_models(raw).unwrap(),
            vec!["gemini-2.5-flash", "llama-3.3-70b"]
        );
    }

    #[test]
    fn status_and_chat_completions_sse_over_local_tcp_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let sse_body = "\
data: {\"id\":\"chatcmpl-fw1\",\"model\":\"gemini-2.5-flash\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Free \"}}]}\n\n\
data: {\"id\":\"chatcmpl-fw1\",\"model\":\"gemini-2.5-flash\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"reply\"},\"finish_reason\":\"stop\"}]}\n\n\
data: {\"id\":\"chatcmpl-fw1\",\"model\":\"gemini-2.5-flash\",\"choices\":[],\"usage\":{\"prompt_tokens\":12,\"completion_tokens\":5}}\n\n\
data: [DONE]\n\n";

        let server = thread::spawn(move || {
            for idx in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = crate::providers::http::read_test_http_request(&mut stream)
                    .to_ascii_lowercase();
                assert!(
                    req.contains("authorization: bearer gw-token-12345678"),
                    "{req}"
                );

                let (content_type, body) = if idx == 0 {
                    assert!(req.starts_with("get /v1/models "), "{req}");
                    (
                        "application/json",
                        r#"{"object":"list","data":[{"id":"gemini-2.5-flash"}]}"#.to_string(),
                    )
                } else {
                    assert!(req.starts_with("post /v1/chat/completions "), "{req}");
                    ("text/event-stream", sse_body.to_string())
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                crate::providers::http::write_test_http_response(&mut stream, resp.as_bytes());
            }
        });

        let store = Arc::new(MemoryCredentialStore::new());
        save_provider_key(store.as_ref(), "freellm", "gw-token-12345678").unwrap();
        let base = format!("http://{addr}");

        let status = check_status(&base, Some(store.as_ref()), Duration::from_secs(2));
        assert!(status.running);
        assert_eq!(status.models, vec!["gemini-2.5-flash"]);

        let provider = FreeLlmProvider::with_config(
            store,
            FreeLlmConfig {
                base_url: base,
                ..FreeLlmConfig::default()
            },
        );
        let events: Vec<_> = provider
            .start(TaskRequest {
                prompt: "hello".into(),
                model: "gemini-2.5-flash".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        server.join().unwrap();

        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "gemini-2.5-flash".into(),
                    session_id: "chatcmpl-fw1".into(),
                },
                ProviderEvent::TextDelta {
                    text: "Free ".into(),
                },
                ProviderEvent::TextDelta {
                    text: "reply".into(),
                },
                ProviderEvent::Usage(Usage {
                    input_tokens: 12,
                    output_tokens: 5,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                }),
                ProviderEvent::Done {
                    response: "Free reply".into(),
                },
            ]
        );
    }
}
