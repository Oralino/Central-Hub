//! The adapter for the FreeLLMAPI connected as Central API (`central_api`, T-205):
//! - Status & model discovery via `GET /v1/models`
//! - Optional gateway bearer token from `CredentialStore` (`CentralHub:freellm`)
//! - Harness A worker-only env builder (`ANTHROPIC_BASE_URL=http://127.0.0.1:31415`)
//!
//! Its chats run through `openai::OpenAiProvider` (`OpenAiConfig::central_api`).

use std::time::Duration;

use serde::Serialize;
use serde_json::Value;

use super::credentials::{CredentialStore, SecretString, load_provider_key};
use super::http::get_json;
use super::openai::endpoint_url;

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:31415";

/// Why the router is unusable when it answers 401 or 403; shown in Settings and the picker.
pub const NEEDS_TOKEN: &str =
    "FreeLLMAPI is running but refused the key. Enter it again in Settings > Providers.";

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
    let v: Value =
        serde_json::from_str(body).map_err(|e| format!("its model list can't be read: {e}"))?;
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
    Err("its model list is missing".into())
}

/// Queries `GET /v1/models` against `base_url` with an optional bearer token from `store`.
pub fn check_status(
    base_url: &str,
    store: Option<&dyn CredentialStore>,
    timeout: Duration,
) -> FreeLlmStatus {
    if base_url.trim().is_empty() {
        return FreeLlmStatus {
            running: false,
            models: Vec::new(),
            error: Some(super::central_api::NOT_CONNECTED.into()),
        };
    }
    let token: Option<SecretString> = store
        .and_then(|s| load_provider_key(s, "freellm").ok())
        .flatten();
    probe(base_url, token.as_ref(), timeout)
}

/// Asks the router for its models with this key. Called by `check_status` and `central_api`.
pub fn probe(base_url: &str, token: Option<&SecretString>, timeout: Duration) -> FreeLlmStatus {
    let url = endpoint_url(&normalize_base_url(Some(base_url)), "/models");
    let auth = token.map(|t| format!("Bearer {}", t.expose()));
    let mut headers = Vec::new();
    if let Some(ref value) = auth {
        headers.push(("authorization", value.as_str()));
    }
    let res = get_json(&url, &headers, timeout);
    drop(auth);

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
            error: Some(format!("HTTP {status}")),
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
    let (connected, token) = match base_url {
        Some(_) => (None, load_provider_key(store, "freellm")?),
        None => {
            let (c, key) =
                super::central_api::access(store).ok_or(super::central_api::NOT_CONNECTED)?;
            (Some(c.address), key)
        }
    };
    let base_url = base_url.or(connected.as_deref());
    // Always a token: without one Claude Code would use the owner's own sign-in on the router.
    Ok(harness_a_env(
        base_url,
        Some(token.as_ref().map_or("no-key", SecretString::expose)),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::{MemoryCredentialStore, save_provider_key};
    use crate::providers::openai::{OpenAiConfig, OpenAiProvider};
    use crate::providers::{Provider, ProviderEvent, TaskRequest, Usage};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::thread;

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

        let provider = OpenAiProvider::with_config(
            store,
            OpenAiConfig {
                base_url: base,
                ..OpenAiConfig::central_api()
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
