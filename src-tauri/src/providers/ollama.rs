//! Ollama adapter (local HTTP at `http://127.0.0.1:11434`):
//! - `/api/version` status check
//! - `/api/tags` local model listing
//! - Harness B streaming `/api/chat` NDJSON parser and `Provider` implementation

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::api_stream::{self, ApiRequest, Framing, ReplyParser};
use super::http::{CancelSlot, get_json, post_json, stream_lines};
use super::{Provider, ProviderEvent, RunningTask, TaskRequest, Usage, shorten, tool_detail};

pub const DEFAULT_BASE_URL: &str = "http://127.0.0.1:11434";

/// Health check result from `GET /api/version`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaStatus {
    pub running: bool,
    pub version: Option<String>,
    pub error: Option<String>,
}

/// One installed Ollama model from `GET /api/tags`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OllamaModel {
    pub name: String,
    pub size: Option<u64>,
    pub parameter_size: Option<String>,
    pub quantization: Option<String>,
}

/// Normalizes an Ollama base URL to its root (`http://127.0.0.1:11434`).
pub fn normalize_base_url(base_url: Option<&str>) -> String {
    let raw = base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_BASE_URL);
    let no_slash = raw.trim_end_matches('/');
    no_slash.strip_suffix("/v1").unwrap_or(no_slash).to_string()
}

/// Parses `GET /api/version` JSON into a version string.
pub fn parse_version(body: &str) -> Result<String, String> {
    let v: Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid Ollama /api/version JSON: {e}"))?;
    v["version"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "Ollama /api/version response is missing 'version'.".into())
}

/// Parses `GET /api/tags` JSON into installed `OllamaModel` entries.
pub fn parse_tags(body: &str) -> Result<Vec<OllamaModel>, String> {
    let v: Value =
        serde_json::from_str(body).map_err(|e| format!("Invalid Ollama /api/tags JSON: {e}"))?;
    let models = v["models"]
        .as_array()
        .ok_or_else(|| "Ollama /api/tags response is missing 'models' array.".to_string())?;
    let mut out = Vec::with_capacity(models.len());
    for item in models {
        let Some(name) = item["name"]
            .as_str()
            .or_else(|| item["model"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let details = &item["details"];
        out.push(OllamaModel {
            name: name.to_string(),
            size: item["size"].as_u64(),
            parameter_size: details["parameter_size"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            quantization: details["quantization_level"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        });
    }
    Ok(out)
}

/// Queries `GET /api/version` against `base_url`.
pub fn check_status(base_url: &str, timeout: Duration) -> OllamaStatus {
    let url = format!("{}/api/version", normalize_base_url(Some(base_url)));
    match get_json(&url, &[], timeout) {
        Ok((200..=299, bytes)) => {
            let text = String::from_utf8_lossy(&bytes);
            match parse_version(&text) {
                Ok(version) => OllamaStatus {
                    running: true,
                    version: Some(version),
                    error: None,
                },
                Err(e) => OllamaStatus {
                    running: false,
                    version: None,
                    error: Some(e),
                },
            }
        }
        Ok((status, _)) => OllamaStatus {
            running: false,
            version: None,
            error: Some(format!("Ollama returned HTTP {status}")),
        },
        Err(e) => OllamaStatus {
            running: false,
            version: None,
            error: Some(e),
        },
    }
}

/// Parses Ollama `POST /api/show` JSON for the model's context length (`parameters`
/// `num_ctx`, else `model_info.*.context_length`). Called by `model_context_length`.
pub fn parse_show_context_length(body: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    if let Some(params) = v["parameters"].as_str() {
        for line in params.lines() {
            let mut parts = line.split_whitespace();
            if parts.next() == Some("num_ctx")
                && let Some(n) = parts.next().and_then(|s| s.parse::<u64>().ok())
                && n > 0
            {
                return Some(n);
            }
        }
    }
    if let Some(info) = v["model_info"].as_object() {
        for (k, val) in info {
            if (k == "context_length" || k.ends_with(".context_length"))
                && let Some(n) = val.as_u64()
                && n > 0
            {
                return Some(n);
            }
        }
    }
    v["context_length"].as_u64().filter(|&n| n > 0)
}

/// Queries `POST /api/show` with a short timeout to read `model`'s `context_length`.
/// Called by `chats::handoff::context_window_tokens` (which caches the result).
pub fn model_context_length(base_url: &str, model: &str, timeout: Duration) -> Option<u64> {
    let url = format!("{}/api/show", normalize_base_url(Some(base_url)));
    let body = json!({ "model": model }).to_string().into_bytes();
    let (status, bytes) = post_json(
        &url,
        &[("content-type", "application/json")],
        &body,
        timeout,
    )
    .ok()?;
    if !(200..=299).contains(&status) {
        return None;
    }
    parse_show_context_length(&String::from_utf8_lossy(&bytes))
}

/// Queries `GET /api/tags` against `base_url`.
pub fn list_models(base_url: &str, timeout: Duration) -> Result<Vec<OllamaModel>, String> {
    let url = format!("{}/api/tags", normalize_base_url(Some(base_url)));
    let (status, bytes) = get_json(&url, &[], timeout)?;
    if !(200..=299).contains(&status) {
        return Err(format!("Ollama /api/tags returned HTTP {status}"));
    }
    let text = String::from_utf8_lossy(&bytes);
    parse_tags(&text)
}

/// Ollama Harness B client (`POST /api/chat`, streaming NDJSON).
#[derive(Debug, Clone)]
pub struct OllamaProvider {
    pub base_url: String,
    pub system: Option<String>,
    /// `options.num_ctx` for the chat (T-089); `None` keeps the model's own window.
    pub num_ctx: Option<u64>,
    /// `keep_alive` for the chat (T-089): "5m", "30m", "1h" or "-1" (never); `None` keeps Ollama's own.
    pub keep_alive: Option<String>,
}

impl Default for OllamaProvider {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_string(),
            system: None,
            num_ctx: None,
            keep_alive: None,
        }
    }
}

/// The owner's Ollama run options from the model menu (T-089), read when a text-only chat
/// starts. Set by `chats::model_options::set_model_options`.
static RUN_OPTIONS: std::sync::Mutex<(Option<u64>, Option<String>)> =
    std::sync::Mutex::new((None, None));

pub fn set_run_options(num_ctx: Option<u64>, keep_alive: Option<String>) {
    *RUN_OPTIONS.lock().unwrap_or_else(|e| e.into_inner()) = (num_ctx, keep_alive);
}

pub fn run_options() -> (Option<u64>, Option<String>) {
    RUN_OPTIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// The `/api/chat` request body, with the run options when set.
pub fn chat_body(
    model: &str,
    messages: &Value,
    num_ctx: Option<u64>,
    keep_alive: Option<&str>,
) -> Value {
    let mut body = json!({ "model": model, "messages": messages, "stream": true });
    if let Some(n) = num_ctx {
        body["options"] = json!({ "num_ctx": n });
    }
    if let Some(k) = keep_alive {
        // Ollama takes a duration string ("30m") or a number of seconds; -1 keeps it loaded.
        body["keep_alive"] = if k == "-1" { json!(-1) } else { json!(k) };
    }
    body
}

/// The `/api/generate` body that only changes how long a loaded model stays in memory.
pub fn keep_alive_body(model: &str, keep_alive: &str) -> Value {
    let k = if keep_alive == "-1" {
        json!(-1)
    } else {
        json!(keep_alive)
    };
    json!({ "model": model, "keep_alive": k, "stream": false })
}

/// Sets `keep_alive` for `model` through `POST /api/generate` (no prompt, so nothing is
/// generated). Called by `chats::model_options::ollama_apply_keep_alive`.
pub fn set_keep_alive(
    base_url: &str,
    model: &str,
    keep_alive: &str,
    timeout: Duration,
) -> Result<(), String> {
    generate(base_url, &keep_alive_body(model, keep_alive), timeout)
}

impl OllamaProvider {
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: normalize_base_url(Some(&base_url.into())),
            ..Self::default()
        }
    }
}

impl Provider for OllamaProvider {
    fn name(&self) -> &str {
        "ollama"
    }

    fn start(&self, request: TaskRequest) -> RunningTask {
        let base_url = normalize_base_url(Some(&self.base_url));
        let messages =
            super::chat_messages(self.system.as_deref(), &request.history, &request.prompt);
        api_stream::start(
            ApiRequest {
                url: format!("{base_url}/api/chat"),
                headers: Vec::new(),
                body: chat_body(
                    &request.model,
                    &json!(messages),
                    self.num_ctx,
                    self.keep_alive.as_deref(),
                ),
                framing: Framing::JsonLines,
            },
            OllamaChatParser::default(),
        )
    }
}

/// True when `name` from Ollama's lists is `model` as the hub shows it: the sidebar and the
/// picker drop ":latest" (`ChatBackend::label`), so both forms match symmetrically.
pub fn same_model(name: &str, model: &str) -> bool {
    fn norm(s: &str) -> &str {
        s.strip_suffix(":latest").unwrap_or(s)
    }
    norm(name) == norm(model)
}

/// The names of the models Ollama has in memory, from `GET /api/ps` (T-041).
pub fn parse_ps(body: &str) -> Result<Vec<String>, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "Ollama's loaded-model list couldn't be read.".to_string())?;
    Ok(v.get("models")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|m| m.get("name").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}

/// The names of the models Ollama has in memory now, from `GET /api/ps`.
pub fn loaded_models(base_url: &str, timeout: Duration) -> Result<Vec<String>, String> {
    let (status, body) = get_json(&format!("{base_url}/api/ps"), &[], timeout)?;
    if !(200..=299).contains(&status) {
        return Err(format!("Ollama answered {status}."));
    }
    parse_ps(&String::from_utf8_lossy(&body))
}

/// A model in Ollama's memory, as `GET /api/ps` lists it (T-232).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedModel {
    pub name: String,
    /// Graphics memory and RAM together.
    pub bytes: Option<u64>,
    pub context_tokens: Option<u64>,
    /// When Ollama unloads it if nothing uses it, ms since the Unix epoch.
    pub expires_ms: Option<u64>,
}

/// Milliseconds since the Unix epoch of a time as Ollama writes it, with a fraction and an
/// offset ("2027-01-02T01:05:09.1234567-08:00").
fn parse_time_ms(s: &str) -> Option<u64> {
    let utc = crate::usage::quota::parse_rfc3339_utc(&format!("{}Z", s.get(..19)?))?;
    let zone = s
        .get(19..)?
        .trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = if zone == "Z" {
        0
    } else {
        let (hours, minutes) = zone.get(1..)?.split_once(':')?;
        let secs = hours.parse::<i64>().ok()? * 3600 + minutes.parse::<i64>().ok()? * 60;
        match zone.as_bytes()[0] {
            b'+' => secs,
            b'-' => -secs,
            _ => return None,
        }
    };
    u64::try_from(utc - offset).ok().map(|secs| secs * 1000)
}

/// The models of an `/api/ps` body with what the rail's pop-up shows. Called by
/// `loaded_details`.
pub fn parse_loaded(body: &str) -> Result<Vec<LoadedModel>, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| "Ollama's loaded-model list couldn't be read.".to_string())?;
    let models = v["models"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    Ok(models
        .iter()
        .filter_map(|m| {
            Some(LoadedModel {
                name: m["name"].as_str()?.to_string(),
                bytes: m["size"].as_u64().filter(|&n| n > 0),
                context_tokens: m["context_length"].as_u64().filter(|&n| n > 0),
                expires_ms: m["expires_at"].as_str().and_then(parse_time_ms),
            })
        })
        .collect())
}

/// The models Ollama has in memory now. Called by `local_models::read` (T-232).
pub fn loaded_details(base_url: &str, timeout: Duration) -> Result<Vec<LoadedModel>, String> {
    let (status, body) = get_json(&format!("{base_url}/api/ps"), &[], timeout)?;
    if !(200..=299).contains(&status) {
        return Err(format!("Ollama answered {status}."));
    }
    parse_loaded(&String::from_utf8_lossy(&body))
}

/// A load or unload Central asked Ollama for: running, or a load that failed (`error`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase {
    pub model: String,
    pub loading: bool,
    pub since_ms: u64,
    pub error: Option<String>,
}
static PHASES: Mutex<Vec<Phase>> = Mutex::new(Vec::new());

/// The changes `set_loaded` is making now, and its failed loads. Ollama itself doesn't say.
pub fn phases() -> Vec<Phase> {
    PHASES.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Drops the failed loads of models that are in memory after all, so an old failure doesn't show
/// again once they unload. Called by `local_models::read`.
pub fn forget_failures(loaded: &[LoadedModel]) {
    PHASES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|p| p.error.is_none() || !loaded.iter().any(|m| same_model(&m.name, &p.model)));
}

/// Replaces what `PHASES` says about `model`.
fn note_phase(model: &str, phase: Option<Phase>) {
    let mut all = PHASES.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|p| !same_model(&p.model, model));
    all.extend(phase);
}

/// The context window Ollama is running `model` at now, from `GET /api/ps`
/// (`context_length`); `None` when it isn't loaded or Ollama doesn't say. Called by
/// `chats::handoff::context_window_tokens`, which prefers it to the model's declared size.
pub fn running_context_length(base_url: &str, model: &str, timeout: Duration) -> Option<u64> {
    let (status, body) = get_json(&format!("{base_url}/api/ps"), &[], timeout).ok()?;
    if !(200..=299).contains(&status) {
        return None;
    }
    parse_ps_context(&String::from_utf8_lossy(&body), model)
}

/// `context_length` of `model` in an `/api/ps` body. Called by `running_context_length`.
pub fn parse_ps_context(body: &str, model: &str) -> Option<u64> {
    let v: Value = serde_json::from_str(body).ok()?;
    v["models"]
        .as_array()?
        .iter()
        .find(|m| m["name"].as_str().is_some_and(|n| same_model(n, model)))
        .and_then(|m| m["context_length"].as_u64())
        .filter(|&n| n > 0)
}

/// Whether Ollama has `model` in memory now. Called by `system::ollama_loaded` every 2 s
/// while the This computer card shows.
pub fn is_loaded(base_url: &str, model: &str, timeout: Duration) -> Result<bool, String> {
    Ok(loaded_models(base_url, timeout)?
        .iter()
        .any(|n| same_model(n, model)))
}

/// The `/api/generate` body that loads (`load`) or unloads a model without generating
/// anything. Loading leaves `keep_alive` unset, so Ollama unloads it after its own idle time
/// (5 min by default; owner decision, T-041); unloading sends 0, which frees it at once.
pub fn load_body(model: &str, load: bool) -> Value {
    if load {
        json!({ "model": model, "stream": false })
    } else {
        json!({ "model": model, "keep_alive": 0, "stream": false })
    }
}

/// Loads or unloads `model` through `POST /api/generate` with no prompt and returns when
/// Ollama has done it. Called by `system::ollama_set_loaded` (the card's switch, T-041).
pub fn set_loaded(
    base_url: &str,
    model: &str,
    load: bool,
    timeout: Duration,
) -> Result<(), String> {
    let phase = |error| Phase {
        model: model.into(),
        loading: load,
        since_ms: super::now_ms(),
        error,
    };
    note_phase(model, Some(phase(None)));
    let out = generate(base_url, &load_body(model, load), timeout);
    let failed = out.as_ref().err().filter(|_| load);
    note_phase(model, failed.map(|e| phase(Some(e.clone()))));
    out
}

/// Sends a prompt-less `POST /api/generate`, which changes what Ollama keeps in memory, and
/// waits for it. Called by `set_keep_alive` and `set_loaded`.
fn generate(base_url: &str, body: &Value, timeout: Duration) -> Result<(), String> {
    let body = body.to_string().into_bytes();
    let cancelled = Arc::new(AtomicBool::new(false));
    let slot = Arc::new(CancelSlot::default());
    let mut error: Option<String> = None;
    let outcome = stream_lines(
        "POST",
        &format!("{base_url}/api/generate"),
        &[("content-type", "application/json")],
        Some(&body),
        &cancelled,
        &slot,
        timeout,
        &mut |line| {
            if let Ok(v) = serde_json::from_str::<Value>(line)
                && let Some(e) = v.get("error").and_then(Value::as_str)
            {
                error = Some(e.to_string());
            }
            true
        },
    );
    match (outcome, error) {
        (_, Some(e)) => Err(format!("Ollama: {e}")),
        (Ok(_), None) => Ok(()),
        (Err(e), None) => Err(shorten(&e, 300)),
    }
}

/// Pure NDJSON line parser for Ollama's `/api/chat` stream.
#[derive(Debug, Default)]
pub struct OllamaChatParser {
    started: bool,
    response: String,
    ended: bool,
}

impl ReplyParser for OllamaChatParser {
    fn event(&mut self, _name: &str, data: &str) -> Vec<ProviderEvent> {
        self.line(data)
    }

    fn closed(&mut self) -> Vec<ProviderEvent> {
        self.finish()
    }
}

impl OllamaChatParser {
    /// Parses one NDJSON line from `/api/chat` into `ProviderEvent`s.
    pub fn line(&mut self, line: &str) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            return Vec::new();
        };

        if let Some(err) = v["error"].as_str().filter(|s| !s.trim().is_empty()) {
            self.ended = true;
            return vec![ProviderEvent::Failed {
                error: shorten(err, 300),
            }];
        }

        let mut out = Vec::new();
        if !self.started
            && let Some(model) = v["model"].as_str().filter(|s| !s.is_empty())
        {
            self.started = true;
            out.push(ProviderEvent::Started {
                model: model.to_string(),
                session_id: String::new(),
            });
        }

        let msg = &v["message"];
        if let Some(calls) = msg["tool_calls"].as_array() {
            for call in calls {
                let func = &call["function"];
                let tool = func["name"].as_str().unwrap_or("tool").to_string();
                let detail = tool_detail(&func["arguments"]);
                out.push(ProviderEvent::ToolUse {
                    tool,
                    detail,
                    summary: None,
                });
            }
        }
        // Thinking models (qwen3, deepseek-r1, gpt-oss) stream their reasoning here (T-062).
        if let Some(text) = msg["thinking"].as_str().filter(|t| !t.is_empty()) {
            out.push(ProviderEvent::ThinkingDelta {
                text: text.to_string(),
            });
        }
        if let Some(text) = msg["content"].as_str().filter(|t| !t.is_empty()) {
            self.response.push_str(text);
            out.push(ProviderEvent::TextDelta {
                text: text.to_string(),
            });
        }

        if v["done"] == true {
            let input_tokens = v["prompt_eval_count"].as_u64().unwrap_or(0);
            let output_tokens = v["eval_count"].as_u64().unwrap_or(0);
            out.push(ProviderEvent::Usage(Usage {
                input_tokens,
                output_tokens,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            }));
            self.ended = true;
            out.push(ProviderEvent::Done {
                response: self.response.clone(),
            });
        }

        out
    }

    /// Completes the stream at EOF if `done: true` was never sent.
    pub fn finish(&mut self) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        vec![ProviderEvent::Failed {
            error: "Ollama stream ended before completion.".into(),
        }]
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn loaded_models_carry_size_context_and_expiry() {
        let body = r#"{"models":[{"name":"a:latest","size":14238508645,"context_length":65536,
            "expires_at":"2027-01-01T16:00:10.1234567-08:00"},
            {"name":"b","expires_at":"2027-01-02T00:00:10Z"},{"size":1}]}"#;
        let list = parse_loaded(body).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].bytes, Some(14_238_508_645));
        assert_eq!(list[0].context_tokens, Some(65_536));
        assert_eq!(list[0].expires_ms, Some(1_798_848_010_000));
        assert_eq!(list[1].expires_ms, list[0].expires_ms);
        assert_eq!(parse_time_ms("soon"), None);
        assert!(parse_loaded("no").is_err());
    }

    #[test]
    fn a_failed_load_is_forgotten_once_the_model_is_in_memory() {
        let failed = |model: &str| Phase {
            model: model.into(),
            loading: true,
            since_ms: 1,
            error: Some("no room".into()),
        };
        // Names of its own: the list is shared with other tests.
        note_phase("t232-a", Some(failed("t232-a")));
        note_phase("t232-b", Some(failed("t232-b")));
        forget_failures(&parse_loaded(r#"{"models":[{"name":"t232-a:latest"}]}"#).unwrap());
        let left: Vec<String> = phases().into_iter().map(|p| p.model).collect();
        assert!(!left.contains(&"t232-a".to_string()) && left.contains(&"t232-b".to_string()));
        note_phase("t232-b", None);
    }

    #[test]
    fn chat_body_carries_the_context_window_and_keep_alive_only_when_set() {
        let msgs = json!([{ "role": "user", "content": "hi" }]);
        let plain = chat_body("m", &msgs, None, None);
        assert!(plain.get("options").is_none() && plain.get("keep_alive").is_none());
        let set = chat_body("m", &msgs, Some(65536), Some("30m"));
        assert_eq!(set["options"]["num_ctx"], 65536);
        assert_eq!(set["keep_alive"], "30m");
        assert_eq!(chat_body("m", &msgs, None, Some("-1"))["keep_alive"], -1);
        assert_eq!(keep_alive_body("m", "1h")["keep_alive"], "1h");
        assert_eq!(keep_alive_body("m", "-1")["keep_alive"], -1);
    }

    use super::*;
    use std::net::TcpListener;
    use std::thread;

    #[test]
    fn thinking_streams_apart_from_the_reply() {
        let mut p = OllamaChatParser::default();
        let think = p.line(r#"{"model":"qwen3","message":{"role":"assistant","content":"","thinking":"Let me see"}}"#);
        assert_eq!(
            think[1],
            ProviderEvent::ThinkingDelta {
                text: "Let me see".into()
            }
        );
        let reply = p.line(r#"{"model":"qwen3","message":{"role":"assistant","content":"Hi"}}"#);
        assert_eq!(reply, vec![ProviderEvent::TextDelta { text: "Hi".into() }]);
    }

    #[test]
    fn reads_loaded_models_and_matches_latest() {
        let body = r#"{"models":[{"name":"qwen38-27b-64k:latest","size_vram":14238508645}]}"#;
        let names = parse_ps(body).unwrap();
        assert_eq!(names, ["qwen38-27b-64k:latest"]);
        assert!(same_model(&names[0], "qwen38-27b-64k"));
        assert!(same_model(&names[0], "qwen38-27b-64k:latest"));
        assert!(!same_model(&names[0], "qwen38-27b"));
        assert_eq!(parse_ps(r#"{"models":[]}"#).unwrap(), Vec::<String>::new());
        assert!(parse_ps("not json").is_err());
    }

    #[test]
    fn load_leaves_ollamas_idle_time_and_unload_frees_at_once() {
        let load = load_body("m", true);
        assert!(load.get("keep_alive").is_none());
        assert_eq!(load["model"], "m");
        assert_eq!(load_body("m", false)["keep_alive"], 0);
        assert!(load.get("prompt").is_none());
    }

    #[test]
    fn parses_version_and_tags_fixtures() {
        assert_eq!(
            parse_version(r#"{"version":"0.40.19"}"#).unwrap(),
            "0.40.19"
        );
        assert!(parse_version(r#"{}"#).is_err());

        let tags = r#"{
            "models": [
                {
                    "name": "qwen38-27b-64k:latest",
                    "size": 17000000000,
                    "details": { "parameter_size": "27B", "quantization_level": "Q4_K_M" }
                }
            ]
        }"#;
        let models = parse_tags(tags).unwrap();
        assert_eq!(
            models,
            vec![OllamaModel {
                name: "qwen38-27b-64k:latest".into(),
                size: Some(17000000000),
                parameter_size: Some("27B".into()),
                quantization: Some("Q4_K_M".into()),
            }]
        );
    }

    #[test]
    fn parses_ndjson_chat_stream() {
        let fixture = "\
{\"model\":\"qwen3:8b\",\"message\":{\"role\":\"assistant\",\"content\":\"\",\"tool_calls\":[{\"function\":{\"name\":\"read_file\",\"arguments\":{\"path\":\"README.md\"}}}]},\"done\":false}
{\"model\":\"qwen3:8b\",\"message\":{\"role\":\"assistant\",\"content\":\"Hi \"},\"done\":false}
{\"model\":\"qwen3:8b\",\"message\":{\"role\":\"assistant\",\"content\":\"there\"},\"done\":false}
{\"model\":\"qwen3:8b\",\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true,\"prompt_eval_count\":42,\"eval_count\":11}
";
        let mut parser = OllamaChatParser::default();
        let events: Vec<_> = fixture.lines().flat_map(|l| parser.line(l)).collect();
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "qwen3:8b".into(),
                    session_id: String::new(),
                },
                ProviderEvent::ToolUse {
                    tool: "read_file".into(),
                    detail: "README.md".into(),
                    summary: None
                },
                ProviderEvent::TextDelta { text: "Hi ".into() },
                ProviderEvent::TextDelta {
                    text: "there".into()
                },
                ProviderEvent::Usage(Usage {
                    input_tokens: 42,
                    output_tokens: 11,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                }),
                ProviderEvent::Done {
                    response: "Hi there".into(),
                },
            ]
        );
    }

    #[test]
    fn chat_sends_the_history_before_the_prompt() {
        let (addr, server) = crate::providers::http::serve_once_capturing_body(
            "application/x-ndjson",
            "{\"message\":{\"role\":\"assistant\",\"content\":\"ok\"},\"done\":true}\n",
        );
        let provider = OllamaProvider::with_base_url(format!("http://{addr}"));
        let _: Vec<_> = provider
            .start(TaskRequest {
                prompt: "three".into(),
                model: "qwen3:8b".into(),
                history: vec![
                    crate::providers::ChatTurn {
                        role: crate::providers::TurnRole::User,
                        text: "one".into(),
                    },
                    crate::providers::ChatTurn {
                        role: crate::providers::TurnRole::Assistant,
                        text: "two".into(),
                    },
                ],
            })
            .events
            .iter()
            .collect();
        let sent = server.join().unwrap();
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
    fn status_tags_and_streaming_over_local_tcp_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            for idx in 0..3 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = crate::providers::http::read_test_http_request(&mut stream);
                let body = match idx {
                    0 => {
                        assert!(req.starts_with("GET /api/version "));
                        r#"{"version":"0.40.19"}"#.to_string()
                    }
                    1 => {
                        assert!(req.starts_with("GET /api/tags "));
                        r#"{"models":[{"name":"qwen3:8b","size":100}]}"#.to_string()
                    }
                    _ => {
                        assert!(req.starts_with("POST /api/chat "));
                        concat!(
                            "{\"model\":\"qwen3:8b\",\"message\":{\"role\":\"assistant\",\"content\":\"OK\"},\"done\":false}\n",
                            "{\"model\":\"qwen3:8b\",\"message\":{\"role\":\"assistant\",\"content\":\"\"},\"done\":true,\"prompt_eval_count\":5,\"eval_count\":2}\n"
                        )
                        .to_string()
                    }
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                crate::providers::http::write_test_http_response(&mut stream, resp.as_bytes());
            }
        });

        let base = format!("http://{addr}");
        let status = check_status(&base, Duration::from_secs(2));
        assert!(status.running);
        assert_eq!(status.version.as_deref(), Some("0.40.19"));

        let models = list_models(&base, Duration::from_secs(2)).unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "qwen3:8b");

        let provider = OllamaProvider::with_base_url(&base);
        let events: Vec<_> = provider
            .start(TaskRequest {
                prompt: "ping".into(),
                model: "qwen3:8b".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        server.join().unwrap();
        assert_eq!(
            events.last(),
            Some(&ProviderEvent::Done {
                response: "OK".into()
            })
        );
    }

    #[test]
    fn reads_the_running_context_from_ps() {
        let body = r#"{"models":[{"name":"qwen38-27b-64k:latest","context_length":65536},{"name":"llama3.1:8b"}]}"#;
        assert_eq!(parse_ps_context(body, "qwen38-27b-64k"), Some(65536));
        assert_eq!(parse_ps_context(body, "llama3.1:8b"), None);
        assert_eq!(parse_ps_context(body, "other"), None);
        assert_eq!(parse_ps_context("not json", "x"), None);
    }

    #[test]
    fn parses_show_context_length_from_num_ctx_or_model_info() {
        let from_info = r#"{"model_info":{"qwen2.context_length":131072,"general.arch":"qwen2"}}"#;
        assert_eq!(parse_show_context_length(from_info), Some(131_072));
        let with_param = r#"{"parameters":"temperature 0.7\nnum_ctx 65536","model_info":{"llama.context_length":131072}}"#;
        assert_eq!(parse_show_context_length(with_param), Some(65_536));
        assert_eq!(parse_show_context_length("{}"), None);
    }

    #[test]
    fn same_model_matches_latest_symmetrically() {
        assert!(same_model("llama3.1:latest", "llama3.1"));
        assert!(same_model("llama3.1", "llama3.1:latest"));
        assert!(same_model("llama3.1:latest", "llama3.1:latest"));
        assert!(!same_model("llama3.1:8b", "llama3.1:latest"));
    }
}
