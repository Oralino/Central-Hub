//! OpenAI API (Responses & Chat Completions SSE) and Codex CLI (`codex exec --json`)
//! adapters. Maps streaming SSE and Codex JSONL events onto `ProviderEvent`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::credentials::{CredentialStore, load_provider_key};
use super::http::{CancelSlot, SseFeed, StreamOutcome, stream_lines};
use super::process::CliCommand;
use super::tasks::PlanTask;
use super::{
    Effort, PermissionMode, Provider, ProviderEvent, RunningTask, TaskRequest, Usage, shorten,
    tool_detail,
};

pub const DEFAULT_BASE_URL: &str = "https://api.openai.com/v1";
pub const GROK_API_BASE_URL: &str = "https://api.grok.com/v1";

/// Which OpenAI HTTP streaming endpoint to call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OpenAiApiMode {
    #[default]
    Responses,
    ChatCompletions,
}

/// Configuration for `OpenAiProvider` (also usable for OpenAI-compatible servers such as
/// the Grok API or local servers).
#[derive(Debug, Clone)]
pub struct OpenAiConfig {
    pub base_url: String,
    pub api_mode: OpenAiApiMode,
    pub system: Option<String>,
    /// When true, fails immediately if `CentralHub:<credential_id>` is missing from `CredentialStore`.
    pub require_auth: bool,
    pub idle_timeout: Duration,
    /// Credential Manager provider id (`"openai"` by default, `"xai"` for Grok API) and `Provider::name`.
    pub credential_id: String,
    /// Display name used in error texts (`"OpenAI API"` by default, `"Grok API"` for Grok API).
    pub label: String,
}

impl Default for OpenAiConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_BASE_URL.to_string(),
            api_mode: OpenAiApiMode::Responses,
            system: None,
            require_auth: true,
            idle_timeout: Duration::from_secs(30 * 60),
            credential_id: "openai".to_string(),
            label: "OpenAI API".to_string(),
        }
    }
}

impl OpenAiConfig {
    /// Configuration for xAI's Grok API (`https://api.grok.com/v1`, Chat Completions,
    /// `"xai"` credential, `"Grok API"` error texts). Used by `chats::runs` and tests.
    pub fn grok_api() -> Self {
        Self {
            base_url: GROK_API_BASE_URL.to_string(),
            api_mode: OpenAiApiMode::ChatCompletions,
            credential_id: "xai".to_string(),
            label: "Grok API".to_string(),
            ..Self::default()
        }
    }
}

/// OpenAI HTTP streaming adapter implementing `Provider`.
pub struct OpenAiProvider {
    store: Arc<dyn CredentialStore>,
    config: OpenAiConfig,
}

impl OpenAiProvider {
    pub fn new(store: Arc<dyn CredentialStore>) -> Self {
        Self {
            store,
            config: OpenAiConfig::default(),
        }
    }

    pub fn with_config(store: Arc<dyn CredentialStore>, config: OpenAiConfig) -> Self {
        Self { store, config }
    }
}

impl Provider for OpenAiProvider {
    fn name(&self) -> &str {
        &self.config.credential_id
    }

    fn start(&self, request: TaskRequest) -> RunningTask {
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel_slot = Arc::new(CancelSlot::default());

        let api_key = if !self.config.require_auth {
            None
        } else {
            match load_provider_key(self.store.as_ref(), &self.config.credential_id) {
                Ok(Some(k)) => Some(k),
                Ok(None) => {
                    let _ = tx.send(ProviderEvent::Failed {
                        error: format!(
                            "{} key is not configured in Windows Credential Manager.",
                            self.config.label
                        ),
                    });
                    return RunningTask::new(rx, Box::new(|| {}));
                }
                Err(e) => {
                    let _ = tx.send(ProviderEvent::Failed { error: e });
                    return RunningTask::new(rx, Box::new(|| {}));
                }
            }
        };

        let config = self.config.clone();
        let flag = Arc::clone(&cancelled);
        let slot = Arc::clone(&cancel_slot);

        thread::spawn(move || {
            let (endpoint, payload) = match config.api_mode {
                OpenAiApiMode::Responses => {
                    // With history, `input` is a message array; alone, the plain string.
                    let input = if request.history.is_empty() {
                        Value::String(request.prompt.clone())
                    } else {
                        Value::Array(super::history_messages(&request.history, &request.prompt))
                    };
                    let mut body = json!({
                        "model": request.model,
                        "input": input,
                        "stream": true,
                    });
                    if let Some(sys) = config.system.as_deref().filter(|s| !s.trim().is_empty()) {
                        body["instructions"] = Value::String(sys.to_string());
                    }
                    (
                        endpoint_url(&config.base_url, "/responses"),
                        body.to_string().into_bytes(),
                    )
                }
                OpenAiApiMode::ChatCompletions => {
                    let messages = super::chat_messages(
                        config.system.as_deref(),
                        &request.history,
                        &request.prompt,
                    );
                    let body = json!({
                        "model": request.model,
                        "messages": messages,
                        "stream": true,
                        "stream_options": { "include_usage": true },
                    });
                    (
                        endpoint_url(&config.base_url, "/chat/completions"),
                        body.to_string().into_bytes(),
                    )
                }
            };

            let auth_header = api_key.as_ref().map(|k| format!("Bearer {}", k.expose()));
            let mut headers: Vec<(&str, &str)> = vec![
                ("content-type", "application/json"),
                ("accept", "text/event-stream"),
            ];
            if let Some(ref auth) = auth_header {
                headers.push(("authorization", auth.as_str()));
            }

            let mut sse = SseFeed::default();
            let mut parser = OpenAiStreamParser::with_label(config.api_mode, &config.label)
                .uncached_input(config.credential_id == "xai");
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

            drop(auth_header);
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

pub(crate) fn endpoint_url(base_url: &str, suffix: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        format!("{trimmed}{suffix}")
    } else {
        format!("{trimmed}/v1{suffix}")
    }
}

/// Unified OpenAI SSE stream parser covering both Responses and Chat Completions APIs.
#[derive(Debug)]
pub enum OpenAiStreamParser {
    Responses(ResponsesParser),
    ChatCompletions(ChatCompletionsParser),
}

impl OpenAiStreamParser {
    pub fn new(mode: OpenAiApiMode) -> Self {
        match mode {
            OpenAiApiMode::Responses => Self::Responses(ResponsesParser::default()),
            OpenAiApiMode::ChatCompletions => {
                Self::ChatCompletions(ChatCompletionsParser::default())
            }
        }
    }

    /// Creates a stream parser whose fallback error messages name `label` (such as `"Grok API"`).
    /// Called by `OpenAiProvider::start` so OpenAI-compatible providers keep their own errors.
    pub fn with_label(mode: OpenAiApiMode, label: impl Into<String>) -> Self {
        match mode {
            OpenAiApiMode::Responses => Self::Responses(ResponsesParser::with_label(label)),
            OpenAiApiMode::ChatCompletions => {
                Self::ChatCompletions(ChatCompletionsParser::with_label(label))
            }
        }
    }

    /// Has the parser count cached input apart from the rest, as `usage::pricing` expects for Grok.
    fn uncached_input(mut self, on: bool) -> Self {
        if let Self::ChatCompletions(p) = &mut self {
            p.uncached_input = on;
        }
        self
    }

    pub fn feed(&mut self, event_name: &str, data: &str) -> Vec<ProviderEvent> {
        match self {
            Self::Responses(p) => p.feed(event_name, data),
            Self::ChatCompletions(p) => p.feed(data),
        }
    }

    pub fn finish(&mut self) -> Vec<ProviderEvent> {
        match self {
            Self::Responses(p) => p.finish(),
            Self::ChatCompletions(p) => p.finish(),
        }
    }
}

#[derive(Debug, Default)]
struct PendingChatTool {
    name: String,
    arguments: String,
}

/// Pure OpenAI Chat Completions (`/v1/chat/completions`) SSE `data:` parser.
#[derive(Debug, Default)]
pub struct ChatCompletionsParser {
    label: Option<String>,
    /// Report the input without its cached part (the Grok API, T-230).
    uncached_input: bool,
    started: bool,
    response: String,
    usage: Option<Usage>,
    tools: BTreeMap<u64, PendingChatTool>,
    saw_finish_reason: bool,
    ended: bool,
}

impl ChatCompletionsParser {
    /// Creates a parser that uses `label` in fallback error texts (defaults to `"OpenAI API"`).
    pub fn with_label(label: impl Into<String>) -> Self {
        Self {
            label: Some(label.into()),
            ..Self::default()
        }
    }

    fn label(&self) -> &str {
        self.label.as_deref().unwrap_or("OpenAI API")
    }

    pub fn feed(&mut self, data: &str) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        let trimmed = data.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        if trimmed == "[DONE]" {
            return self.complete();
        }
        let Ok(v) = serde_json::from_str::<Value>(trimmed) else {
            return Vec::new();
        };
        if !v["error"].is_null() {
            self.ended = true;
            let fallback = format!("{} error", self.label());
            let msg = v["error"]["message"]
                .as_str()
                .or_else(|| v["error"].as_str())
                .unwrap_or(&fallback);
            return vec![ProviderEvent::Failed {
                error: shorten(msg, 300),
            }];
        }

        let mut out = Vec::new();
        if !self.started {
            let model = v["model"].as_str().unwrap_or_default().to_string();
            let session_id = v["id"].as_str().unwrap_or_default().to_string();
            if !model.is_empty() || !session_id.is_empty() {
                self.started = true;
                out.push(ProviderEvent::Started { model, session_id });
            }
        }

        if let Some(choice) = v["choices"].as_array().and_then(|c| c.first()) {
            let delta = &choice["delta"];
            // Reasoning text, named `reasoning_content` (DeepSeek, vLLM, LM Studio) or
            // `reasoning` (Ollama, OpenRouter) by OpenAI-compatible servers (T-062).
            if let Some(text) = delta["reasoning_content"]
                .as_str()
                .or_else(|| delta["reasoning"].as_str())
                .filter(|t| !t.is_empty())
            {
                out.push(ProviderEvent::ThinkingDelta {
                    text: text.to_string(),
                });
            }
            if let Some(text) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                self.response.push_str(text);
                out.push(ProviderEvent::TextDelta {
                    text: text.to_string(),
                });
            }
            if let Some(calls) = delta["tool_calls"].as_array() {
                for tc in calls {
                    let idx = tc["index"].as_u64().unwrap_or(0);
                    let entry = self.tools.entry(idx).or_default();
                    if let Some(name) = tc["function"]["name"].as_str().filter(|s| !s.is_empty()) {
                        entry.name = name.to_string();
                    }
                    if let Some(args) = tc["function"]["arguments"].as_str() {
                        entry.arguments.push_str(args);
                    }
                }
            }
            if !choice["finish_reason"].is_null() {
                self.saw_finish_reason = true;
                out.extend(self.flush_tools());
            }
        }

        if !v["usage"].is_null() {
            let u = &v["usage"];
            let usage = Usage {
                input_tokens: u["prompt_tokens"]
                    .as_u64()
                    .or_else(|| u["input_tokens"].as_u64())
                    .unwrap_or(0),
                output_tokens: u["completion_tokens"]
                    .as_u64()
                    .or_else(|| u["output_tokens"].as_u64())
                    .unwrap_or(0),
                cache_read_tokens: u["prompt_tokens_details"]["cached_tokens"]
                    .as_u64()
                    .or_else(|| u["input_tokens_details"]["cached_tokens"].as_u64())
                    .unwrap_or(0),
                cache_write_tokens: 0,
            };
            // Grok's usage leaves the cached part out of the input, as from its CLI (T-230).
            let usage = if self.uncached_input {
                Usage {
                    input_tokens: usage.input_tokens.saturating_sub(usage.cache_read_tokens),
                    ..usage
                }
            } else {
                usage
            };
            self.usage = Some(usage);
            out.push(ProviderEvent::Usage(usage));
        }

        out
    }

    pub fn finish(&mut self) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        if self.saw_finish_reason {
            return self.complete();
        }
        self.ended = true;
        vec![ProviderEvent::Failed {
            error: format!("{} stream closed before completing.", self.label()),
        }]
    }

    fn flush_tools(&mut self) -> Vec<ProviderEvent> {
        let mut out = Vec::new();
        let tools = std::mem::take(&mut self.tools);
        for (_, tc) in tools {
            if tc.name.is_empty() {
                continue;
            }
            let args: Value = serde_json::from_str(&tc.arguments).unwrap_or(Value::Null);
            out.push(ProviderEvent::ToolUse {
                tool: tc.name,
                detail: tool_detail(&args),
                summary: None,
            });
        }
        out
    }

    fn complete(&mut self) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        let mut out = self.flush_tools();
        self.ended = true;
        out.push(ProviderEvent::Done {
            response: self.response.clone(),
        });
        out
    }
}

/// Pure OpenAI Responses (`/v1/responses`) SSE parser.
#[derive(Debug, Default)]
pub struct ResponsesParser {
    label: Option<String>,
    started: bool,
    response: String,
    tool_names: HashMap<String, String>,
    tool_args: HashMap<String, String>,
    seen_tools: HashSet<String>,
    ended: bool,
}

impl ResponsesParser {
    /// Creates a parser that uses `label` in fallback error texts (defaults to `"OpenAI API"`).
    pub fn with_label(label: impl Into<String>) -> Self {
        Self {
            label: Some(label.into()),
            ..Self::default()
        }
    }

    fn label(&self) -> &str {
        self.label.as_deref().unwrap_or("OpenAI API")
    }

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
            "response.created" => {
                if self.started {
                    return Vec::new();
                }
                self.started = true;
                let resp = &v["response"];
                vec![ProviderEvent::Started {
                    model: resp["model"].as_str().unwrap_or_default().to_string(),
                    session_id: resp["id"].as_str().unwrap_or_default().to_string(),
                }]
            }
            "response.output_text.delta" => match v["delta"].as_str() {
                Some(t) if !t.is_empty() => {
                    self.response.push_str(t);
                    vec![ProviderEvent::TextDelta {
                        text: t.to_string(),
                    }]
                }
                _ => Vec::new(),
            },
            // Reasoning (T-116): Strata's local models stream it as text, OpenAI as a summary.
            "response.reasoning_summary_text.delta" | "response.reasoning_text.delta" => {
                match v["delta"].as_str() {
                    Some(t) if !t.is_empty() => vec![ProviderEvent::ThinkingDelta {
                        text: t.to_string(),
                    }],
                    _ => Vec::new(),
                }
            }
            // A reasoning item says "Thinking…" before any of its text (T-116).
            "response.output_item.added" if v["item"]["type"] == "reasoning" => {
                vec![ProviderEvent::ThinkingStarted]
            }
            "response.output_item.added" => {
                let item = &v["item"];
                if item["type"] == "function_call"
                    && let Some(id) = item["id"].as_str()
                {
                    let name = item["name"].as_str().unwrap_or("tool").to_string();
                    self.tool_names.insert(id.to_string(), name);
                    self.tool_args.entry(id.to_string()).or_default();
                }
                Vec::new()
            }
            "response.function_call_arguments.delta" => {
                if let Some(id) = v["item_id"].as_str()
                    && let Some(delta) = v["delta"].as_str()
                {
                    self.tool_args
                        .entry(id.to_string())
                        .or_default()
                        .push_str(delta);
                }
                Vec::new()
            }
            "response.output_item.done" => {
                let item = &v["item"];
                if item["type"] != "function_call" {
                    return Vec::new();
                }
                let id = item["id"].as_str().unwrap_or_default().to_string();
                if !id.is_empty() && !self.seen_tools.insert(id.clone()) {
                    return Vec::new();
                }
                let name = item["name"]
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| self.tool_names.remove(&id))
                    .unwrap_or_else(|| "tool".into());
                let buf = self.tool_args.remove(&id).unwrap_or_default();
                let args_str = item["arguments"].as_str().unwrap_or(&buf);
                let args_val: Value = serde_json::from_str(args_str).unwrap_or(Value::Null);
                vec![ProviderEvent::ToolUse {
                    tool: name,
                    detail: tool_detail(&args_val),
                    summary: None,
                }]
            }
            "response.completed" => {
                let resp = &v["response"];
                let u = &resp["usage"];
                let usage = Usage {
                    input_tokens: u["input_tokens"].as_u64().unwrap_or(0),
                    output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
                    cache_read_tokens: u["input_tokens_details"]["cached_tokens"]
                        .as_u64()
                        .unwrap_or(0),
                    cache_write_tokens: 0,
                };
                if self.response.is_empty() {
                    self.response = extract_responses_text(resp);
                }
                self.ended = true;
                vec![
                    ProviderEvent::Usage(usage),
                    ProviderEvent::Done {
                        response: self.response.clone(),
                    },
                ]
            }
            "response.failed" => {
                self.ended = true;
                let fallback = format!("{} response failed", self.label());
                let msg = v["response"]["error"]["message"]
                    .as_str()
                    .unwrap_or(&fallback);
                vec![ProviderEvent::Failed {
                    error: shorten(msg, 300),
                }]
            }
            "error" => {
                self.ended = true;
                let fallback = format!("{} error", self.label());
                let msg = v["error"]["message"]
                    .as_str()
                    .or_else(|| v["message"].as_str())
                    .unwrap_or(&fallback);
                vec![ProviderEvent::Failed {
                    error: shorten(msg, 300),
                }]
            }
            _ => Vec::new(),
        }
    }

    pub fn finish(&mut self) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        self.ended = true;
        vec![ProviderEvent::Failed {
            error: format!(
                "{} Responses stream closed before response.completed.",
                self.label()
            ),
        }]
    }
}

fn extract_responses_text(resp: &Value) -> String {
    let mut out = String::new();
    for item in resp["output"].as_array().into_iter().flatten() {
        for part in item["content"].as_array().into_iter().flatten() {
            if let Some(text) = part["text"].as_str() {
                out.push_str(text);
            }
        }
    }
    out
}

/// Locates `codex.exe` / `codex.cmd` on PATH (or `%APPDATA%\npm`).
pub fn find_codex() -> Option<PathBuf> {
    if let Some(custom) = crate::tools::override_for(crate::tools::ToolId::Codex) {
        return Some(custom);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(appdata).join("npm"));
    }
    ["codex.exe", "codex.cmd", "codex"]
        .iter()
        .find_map(|name| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()))
}

/// How to start Codex: the program plus any arguments that go before `exec`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodexProgram {
    pub program: PathBuf,
    pub prefix: Vec<std::ffi::OsString>,
}

/// The Codex program to run. npm installs only a `codex.cmd` shim, which `cmd.exe` parses,
/// so it is bypassed when its Node script and a `node.exe` can be found: the run is then
/// `node <dir>\node_modules\@openai\codex\bin\codex.js ...`, with no shell in between.
pub fn find_codex_program() -> Option<CodexProgram> {
    let found = find_codex()?;
    let is_shim = found
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd"));
    if is_shim && let Some(direct) = bypass_shim(&found, find_node) {
        return Some(direct);
    }
    Some(CodexProgram {
        program: found,
        prefix: Vec::new(),
    })
}

fn bypass_shim(shim: &Path, node: impl Fn(&Path) -> Option<PathBuf>) -> Option<CodexProgram> {
    let dir = shim.parent()?;
    let script = dir
        .join("node_modules")
        .join("@openai")
        .join("codex")
        .join("bin")
        .join("codex.js");
    if !script.is_file() {
        return None;
    }
    Some(CodexProgram {
        program: node(dir)?,
        prefix: vec![script.into_os_string()],
    })
}

/// `node.exe` beside the npm shim (as npm's own shim looks for it first), else on PATH.
fn find_node(shim_dir: &Path) -> Option<PathBuf> {
    let local = shim_dir.join("node.exe");
    if local.is_file() {
        return Some(local);
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .map(|d| d.join("node.exe"))
        .find(|p| p.is_file())
}

/// The Codex home: `CODEX_HOME` when set, else `~/.codex` (`default`).
pub fn codex_home(default: &Path) -> PathBuf {
    std::env::var_os("CODEX_HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| default.to_path_buf())
}

/// Whether the owner signed in to the Codex CLI itself (`codex login` writes `auth.json`
/// in the Codex home). One check shared by the provider status and the job launcher.
pub fn codex_logged_in(default_home: &Path) -> bool {
    codex_home(default_home).join("auth.json").is_file()
}

/// Codex's documented reasoning levels stop at `xhigh` (none, minimal, low, medium, high,
/// xhigh), so the hub's `max` is sent as `xhigh` rather than failing the run at start.
pub(crate) fn codex_effort(effort: Effort) -> &'static str {
    match effort {
        Effort::Max => "xhigh",
        other => other.word(),
    }
}

/// Builds a `codex exec --json` command. Reads the prompt from stdin (`-`) so Windows
/// argument quoting and length limits are avoided. Never edits `~/.codex/config.toml`:
/// the reasoning level goes in a one-run `-c` override, and `--ephemeral` keeps the run out
/// of the owner's Codex session history.
pub fn codex_command(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    model: Option<&str>,
    effort: Option<Effort>,
    mode: PermissionMode,
) -> CliCommand {
    codex_exec(program, cwd, prompt, model, effort, mode, ChatRun::Worker)
}

/// How a `codex exec` run relates to the owner's Codex history (T-108).
#[derive(Debug, Clone, Copy)]
enum ChatRun<'a> {
    /// A job worker: `--ephemeral`, so it never appears in the owner's Codex history.
    Worker,
    /// A new chat: saved to Codex's own history so it can be listed, opened and resumed.
    New,
    /// A reply: `codex exec resume <id>`.
    Resume(&'a str),
}

/// Builds a `codex exec --json` command for a new chat (saved in Codex's history) or, with
/// `resume`, a reply in an existing chat (T-108). Called by `chats::runs` (`plan_new_codex`,
/// `plan_run`). Unlike a worker it passes the effort as the model's own level (the picker
/// only offers levels `codex debug models` lists, so `max` stays `max`).
pub fn codex_chat_command(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    model: Option<&str>,
    effort: Option<Effort>,
    mode: PermissionMode,
    resume: Option<&str>,
) -> Result<CliCommand, String> {
    // The id goes into argv: refuse anything that could be read as a flag or isn't a plain id.
    if resume.is_some_and(|id| {
        !(1..=100).contains(&id.len())
            || id.starts_with('-')
            || !id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    }) {
        return Err("This chat's id isn't one the hub can continue.".into());
    }
    let run = resume.map_or(ChatRun::New, ChatRun::Resume);
    Ok(codex_exec(program, cwd, prompt, model, effort, mode, run))
}

/// Shared builder behind `codex_command` (workers) and `codex_chat_command` (chats).
fn codex_exec(
    program: PathBuf,
    cwd: PathBuf,
    prompt: &str,
    model: Option<&str>,
    effort: Option<Effort>,
    mode: PermissionMode,
    run: ChatRun<'_>,
) -> CliCommand {
    let mut args: Vec<std::ffi::OsString> = vec!["exec".into()];
    if let ChatRun::Resume(_) = run {
        args.push("resume".into());
    }
    args.push("--json".into());
    if matches!(run, ChatRun::Worker) {
        args.push("--ephemeral".into());
    }
    args.push("--skip-git-repo-check".into());
    // `--model=<id>` keeps an id from being read as another flag; ids starting with `-`
    // are dropped (Codex then uses its default model).
    if let Some(m) = model
        .map(str::trim)
        .filter(|m| !m.is_empty() && !m.starts_with('-'))
    {
        args.push(format!("--model={m}").into());
    }
    if let Some(e) = effort {
        let word = if matches!(run, ChatRun::Worker) {
            codex_effort(e)
        } else {
            e.word()
        };
        args.push("-c".into());
        args.push(format!("model_reasoning_effort=\"{word}\"").into());
    }
    // Headless: never stop to ask (the owner's config.toml may say on-request). What the run
    // may do is still bounded by the sandbox below.
    args.push("-c".into());
    args.push("approval_policy=\"never\"".into());
    // Keep variables named like credentials (`*KEY*`, `*SECRET*`, `*TOKEN*`, which covers
    // `CODEX_API_KEY`) out of the commands the agent runs, whatever the owner's config says.
    args.push("-c".into());
    args.push("shell_environment_policy.ignore_default_excludes=false".into());
    let sandbox = match mode {
        PermissionMode::Ask | PermissionMode::Plan => "read-only",
        PermissionMode::Auto | PermissionMode::AcceptEdits => "workspace-write",
        PermissionMode::FullAccess => "danger-full-access",
    };
    if let ChatRun::Resume(id) = run {
        // `exec resume` has no `--sandbox` or `-C`, and it keeps the sandbox the chat was
        // saved with: `-c sandbox_mode=...` is silently ignored there (checked against
        // codex 0.177.4), so a chat started with edits allowed would stay writable after
        // the owner switched to Ask. `default_permissions` with a built-in profile does
        // apply on resume. The folder is the process's working directory.
        let profile = match mode {
            PermissionMode::Ask | PermissionMode::Plan => ":read-only",
            PermissionMode::Auto | PermissionMode::AcceptEdits => ":workspace",
            PermissionMode::FullAccess => ":danger-full-access",
        };
        args.push("-c".into());
        args.push(format!("default_permissions=\"{profile}\"").into());
        args.push(id.into());
    } else {
        args.push("--sandbox".into());
        args.push(sandbox.into());
        args.push("-C".into());
        args.push(cwd.as_os_str().to_os_string());
    }
    args.push("-".into());

    CliCommand {
        program,
        args,
        cwd,
        stdin: prompt.as_bytes().to_vec(),
        env_remove: Vec::new(),
        env: Vec::new(),
    }
}

/// The models the new-chat picker offers for Codex, from the JSON `codex debug models`
/// prints (T-108). Only models Codex lists for people (`visibility` = `list`) are kept, in
/// Codex's own order (`priority`, then the printed order). A model's levels are the ones the
/// hub has a name for; Codex's `none`, `minimal` and `ultra` are left out. Pure, so the shape
/// is testable. Called by `list_codex_models`.
pub fn parse_codex_models(json: &str) -> Vec<super::antigravity::ModelFamily> {
    let Ok(root) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut rows: Vec<(i64, super::antigravity::ModelFamily)> = Vec::new();
    for m in root["models"].as_array().into_iter().flatten() {
        let Some(id) = m["slug"].as_str().filter(|s| !s.is_empty()) else {
            continue;
        };
        if m["visibility"].as_str() != Some("list") {
            continue;
        }
        let efforts = m["supported_reasoning_levels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| match l["effort"].as_str()? {
                "low" => Some(Effort::Low),
                "medium" => Some(Effort::Medium),
                "high" => Some(Effort::High),
                "xhigh" => Some(Effort::Xhigh),
                "max" => Some(Effort::Max),
                _ => None,
            })
            .collect();
        rows.push((
            m["priority"].as_i64().unwrap_or(i64::MAX),
            super::antigravity::ModelFamily {
                id: id.to_string(),
                label: m["display_name"].as_str().unwrap_or(id).to_string(),
                efforts,
            },
        ));
    }
    rows.sort_by_key(|(p, _)| *p);
    rows.into_iter().map(|(_, f)| f).collect()
}

/// Asks the installed Codex for its model catalog (`codex debug models`, about 0.3 s and no
/// network or quota). Runs without a console window. Called by `chats::runs` for the picker.
pub fn list_codex_models(
    codex: &CodexProgram,
) -> Result<Vec<super::antigravity::ModelFamily>, String> {
    let _tool = crate::tools::gate::enter(&codex.program, &codex.prefix)
        .map_err(|e| format!("Couldn't run codex debug models: {e}."))?;
    let mut cmd = std::process::Command::new(&codex.program);
    cmd.args(&codex.prefix)
        .args(["debug", "models"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't run codex debug models: {e}."))?;
    let pid = child.id();
    // The listing normally takes 0.3 s; a stuck shim must not hold the picker, so it is waited
    // for on another thread and its whole process tree is killed after the limit.
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        let _ = tx.send(child.wait_with_output());
    });
    let out = match rx.recv_timeout(Duration::from_secs(10)) {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => return Err(format!("Couldn't run codex debug models: {e}.")),
        Err(_) => {
            let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
            let mut kill = std::process::Command::new(
                PathBuf::from(system).join("System32").join("taskkill.exe"),
            );
            kill.args(["/PID", &pid.to_string(), "/T", "/F"]);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                kill.creation_flags(0x0800_0000);
            }
            let _ = kill.output();
            return Err("Codex took too long to list its models.".into());
        }
    };
    let models = parse_codex_models(&String::from_utf8_lossy(&out.stdout));
    if models.is_empty() {
        return Err("Codex didn't list any models. Check that it is up to date.".into());
    }
    Ok(models)
}

/// Adds a job's shared MCP servers (`{"mcpServers": {...}}` in Claude Code's format, from
/// `extensions::share::worker_mcp_config`) to a Codex run as one-run `-c mcp_servers.*`
/// overrides. Values that may be secrets (server env values, HTTP header values) never go on
/// the command line: they go into the worker's own environment and Codex is told the
/// variable names (`env_vars`, `env_http_headers`). Returns how many servers were added.
///
/// Codex's `env_vars` forwards a variable under its own name and can't rename it, so a
/// stdio server's variables share one process environment. Two servers that need the same
/// name with different values, or a name the worker itself depends on (`PATH`,
/// `CODEX_HOME`, proxies, ...), are refused with an error rather than letting one server
/// see another's credential or change how Codex runs.
pub fn codex_mcp_overrides(cmd: &mut CliCommand, config: &Value) -> Result<usize, String> {
    let Some(servers) = config["mcpServers"].as_object() else {
        return Ok(0);
    };
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    let mut env: Vec<(String, String)> = Vec::new();
    // Variable name (upper case, as Windows compares them) -> (server, value).
    let mut owners: HashMap<String, (String, String)> = HashMap::new();
    let mut keys: HashSet<String> = HashSet::new();
    let mut added = 0;
    for (index, (raw_name, server)) in servers.iter().enumerate() {
        let base = mcp_key(raw_name);
        if base.is_empty() {
            continue;
        }
        // "my server" and "my_server" sanitize alike: keep each its own entry.
        let mut name = base.clone();
        let mut n = 2;
        while !keys.insert(name.clone()) {
            name = format!("{base}_{n}");
            n += 1;
        }
        let mut set = |key: &str, value: String| {
            args.push("-c".into());
            args.push(format!("mcp_servers.{name}.{key}={value}").into());
        };
        if let Some(command) = server["command"].as_str() {
            set("command", toml_string(command));
            let list: Vec<String> = server["args"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(toml_string))
                .collect();
            set("args", format!("[{}]", list.join(",")));
            let mut names = Vec::new();
            for (k, v) in server["env"].as_object().into_iter().flatten() {
                let Some(v) = v.as_str() else { continue };
                if k.is_empty() || !k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    continue;
                }
                if reserved_env(k) {
                    return Err(format!(
                        "The MCP server \"{raw_name}\" sets {k}, which Codex workers can't pass to a server. Remove it from the server's settings."
                    ));
                }
                match owners.get(&k.to_ascii_uppercase()) {
                    Some((other, value)) if value != v => {
                        return Err(format!(
                            "The MCP servers \"{other}\" and \"{raw_name}\" both set {k} to different values, and Codex can't give each server its own value. Share only one of them with this job."
                        ));
                    }
                    Some(_) => {}
                    None => {
                        owners.insert(k.to_ascii_uppercase(), (raw_name.clone(), v.to_string()));
                        env.push((k.clone(), v.to_string()));
                    }
                }
                names.push(toml_string(k));
            }
            if !names.is_empty() {
                set("env_vars", format!("[{}]", names.join(",")));
            }
        } else if let Some(url) = server["url"].as_str() {
            set("url", toml_string(url));
            let mut headers = Vec::new();
            for (i, (h, v)) in server["headers"]
                .as_object()
                .into_iter()
                .flatten()
                .enumerate()
            {
                let Some(v) = v.as_str() else { continue };
                // Each header value gets its own variable, so servers never collide.
                let var = format!("{MCP_ENV_PREFIX}{index}_H{i}");
                env.push((var.clone(), v.to_string()));
                headers.push(format!("{} = {}", toml_string(h), toml_string(&var)));
            }
            if !headers.is_empty() {
                set("env_http_headers", format!("{{{}}}", headers.join(", ")));
            }
        } else {
            continue;
        }
        added += 1;
    }
    // Overrides go before the trailing `-` (prompt on stdin).
    let tail = cmd.args.pop();
    cmd.args.extend(args);
    cmd.args.extend(tail);
    cmd.env.extend(env);
    Ok(added)
}

/// Prefix of the variables that carry MCP header values into a Codex run.
const MCP_ENV_PREFIX: &str = "CENTRAL_HUB_MCP_";

/// Variables a shared MCP server may not set in a Codex worker's environment: the ones
/// that decide where programs, homes, credentials and network traffic come from.
fn reserved_env(name: &str) -> bool {
    const RESERVED: &[&str] = &[
        "PATH",
        "PATHEXT",
        "COMSPEC",
        "SYSTEMROOT",
        "WINDIR",
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "TEMP",
        "TMP",
        "CODEX_HOME",
        "CODEX_API_KEY",
        "OPENAI_API_KEY",
        "OPENAI_BASE_URL",
        "NODE_OPTIONS",
        "NODE_PATH",
        "NODE_EXTRA_CA_CERTS",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
    ];
    let upper = name.to_ascii_uppercase();
    RESERVED.contains(&upper.as_str())
        || upper.starts_with(MCP_ENV_PREFIX)
        || upper.starts_with("DYLD_")
}

/// A server name usable as one segment of a `-c` key path: Codex splits the path on dots.
/// A leading `-` is replaced too, so the name can't look like a flag.
fn mcp_key(name: &str) -> String {
    name.chars()
        .enumerate()
        .map(|(i, c)| {
            if c.is_ascii_alphanumeric() || c == '_' || (c == '-' && i > 0) {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A TOML basic string. JSON string escapes are a subset of TOML's.
fn toml_string(s: &str) -> String {
    // TOML basic strings also forbid a raw DEL, which JSON leaves as is.
    Value::String(s.to_string())
        .to_string()
        .replace('\u{7f}', "\\u007F")
}

/// Pure JSONL line parser for `codex exec --json` (`thread.started`, `turn.completed`,
/// `turn.failed`, `item.*`, `error`). Usage follows the ledger's convention: input excludes
/// cached input, which Codex counts inside `input_tokens` (T-109).
#[derive(Debug, Default)]
pub struct CodexParser {
    model: String,
    /// The session's running token totals (input, cached input, output) before this run. A
    /// resumed session's `turn.completed` reports the whole session, so these are taken off
    /// to leave this reply's own usage (T-108).
    baseline: (u64, u64, u64),
    last_message: String,
    seen_tools: HashSet<String>,
    emitted_text_len: HashMap<String, usize>,
    /// The last plan shown from a `todo_list` item, to report only changes.
    tasks: Vec<PlanTask>,
    ended: bool,
}

impl CodexParser {
    pub fn with_model(model: impl Into<String>) -> Self {
        Self {
            model: model.into(),
            ..Self::default()
        }
    }

    /// For a resumed session: `(input, cached input, output)` as the session file's last
    /// `total_token_usage` reported them (`chats::codex::resume_state`). Called by the chat
    /// reply and switch paths in `chats::runs`.
    pub fn with_baseline(mut self, baseline: (u64, u64, u64)) -> Self {
        self.baseline = baseline;
        self
    }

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

        match v["type"].as_str() {
            Some("thread.started") => vec![ProviderEvent::Started {
                model: self.model.clone(),
                session_id: v["thread_id"].as_str().unwrap_or_default().to_string(),
            }],
            Some("turn.started") => Vec::new(),
            Some("item.started" | "item.updated" | "item.completed") => self.on_item(&v["item"]),
            Some("turn.completed") => {
                let u = &v["usage"];
                let get = |k: &str| u[k].as_u64().unwrap_or(0);
                let (b_in, b_cached, b_out) = self.baseline;
                let input = get("input_tokens").saturating_sub(b_in);
                let cached = get("cached_input_tokens").saturating_sub(b_cached);
                let usage = Usage {
                    input_tokens: input.saturating_sub(cached),
                    output_tokens: get("output_tokens").saturating_sub(b_out),
                    cache_read_tokens: cached,
                    cache_write_tokens: 0,
                };
                self.ended = true;
                vec![
                    ProviderEvent::Usage(usage),
                    ProviderEvent::Done {
                        response: self.last_message.clone(),
                    },
                ]
            }
            Some("turn.failed") => {
                self.ended = true;
                let msg = v["error"]["message"]
                    .as_str()
                    .or_else(|| v["error"].as_str())
                    .unwrap_or("Codex turn failed");
                vec![ProviderEvent::Failed {
                    error: shorten(msg, 300),
                }]
            }
            Some("error") => {
                self.ended = true;
                let msg = v["message"]
                    .as_str()
                    .or_else(|| v["error"]["message"].as_str())
                    .unwrap_or("Codex CLI error");
                vec![ProviderEvent::Failed {
                    error: shorten(msg, 300),
                }]
            }
            _ => Vec::new(),
        }
    }

    fn on_item(&mut self, item: &Value) -> Vec<ProviderEvent> {
        let id = item["id"].as_str().unwrap_or_default().to_string();
        match item["type"].as_str() {
            Some("agent_message") => {
                let Some(text) = item["text"].as_str() else {
                    return Vec::new();
                };
                self.last_message = text.to_string();
                self.delta(id, text)
                    .map(|text| vec![ProviderEvent::TextDelta { text }])
                    .unwrap_or_default()
            }
            // Reasoning summaries show as the collapsible "Thought for..." block (T-062).
            Some("reasoning") => {
                let text = item["text"].as_str().unwrap_or_default();
                self.delta(format!("r:{id}"), text)
                    .map(|text| vec![ProviderEvent::ThinkingDelta { text }])
                    .unwrap_or_default()
            }
            Some("todo_list") => {
                let tasks = todo_tasks(&item["items"]);
                if tasks == self.tasks {
                    return Vec::new();
                }
                self.tasks = tasks.clone();
                vec![ProviderEvent::Tasks { tasks }]
            }
            Some("command_execution") => {
                let detail = shorten(item["command"].as_str().unwrap_or_default(), 80);
                // A command the sandbox or policy turned down.
                if item["status"] == "declined" {
                    return vec![ProviderEvent::Refused {
                        tool: "command".into(),
                        detail,
                    }];
                }
                if !id.is_empty() && !self.seen_tools.insert(id) {
                    return Vec::new();
                }
                vec![ProviderEvent::ToolUse {
                    tool: "command".into(),
                    detail,
                    summary: None,
                }]
            }
            Some("file_change") => {
                if !id.is_empty() && !self.seen_tools.insert(id) {
                    return Vec::new();
                }
                let changes = item["changes"].as_array().map_or(&[][..], |c| c.as_slice());
                let path = changes
                    .first()
                    .and_then(|c| c["path"].as_str())
                    .or_else(|| item["path"].as_str())
                    .unwrap_or_default();
                let mut detail = shorten(path, 80);
                if changes.len() > 1 {
                    detail.push_str(&format!(" +{} more", changes.len() - 1));
                }
                vec![ProviderEvent::ToolUse {
                    tool: "file_change".into(),
                    detail,
                    summary: None,
                }]
            }
            Some("mcp_tool_call") => {
                if !id.is_empty() && !self.seen_tools.insert(id) {
                    return Vec::new();
                }
                let tool = item["tool"]
                    .as_str()
                    .or_else(|| item["server"].as_str())
                    .unwrap_or("mcp")
                    .to_string();
                vec![ProviderEvent::ToolUse {
                    tool,
                    detail: tool_detail(&item["arguments"]),
                    summary: None,
                }]
            }
            Some("web_search") => {
                if !id.is_empty() && !self.seen_tools.insert(id) {
                    return Vec::new();
                }
                let query = shorten(item["query"].as_str().unwrap_or_default(), 80);
                vec![ProviderEvent::ToolUse {
                    tool: "web_search".into(),
                    detail: query,
                    summary: None,
                }]
            }
            _ => Vec::new(),
        }
    }
}

impl CodexParser {
    /// The part of an item's text not shown yet; items repeat their whole text on update.
    fn delta(&mut self, key: String, text: &str) -> Option<String> {
        let prev = self.emitted_text_len.get(&key).copied().unwrap_or(0);
        if text.len() <= prev || !text.is_char_boundary(prev) {
            return None;
        }
        self.emitted_text_len.insert(key, text.len());
        Some(text[prev..].to_string())
    }
}

/// A Codex plan (`todo_list` items: `{text, completed}`) as the chat's task list. The first
/// step not done yet shows as in progress.
fn todo_tasks(items: &Value) -> Vec<PlanTask> {
    let mut current = false;
    items
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, t)| {
            let done = t["completed"].as_bool().unwrap_or(false);
            let status = if done {
                "completed"
            } else if !current {
                current = true;
                "in_progress"
            } else {
                "pending"
            };
            PlanTask {
                id: (i + 1).to_string(),
                subject: t["text"].as_str().unwrap_or_default().to_string(),
                status: status.into(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::{MemoryCredentialStore, save_provider_key};
    use std::net::TcpListener;

    const RESPONSES_FIXTURE: &str = "\
event: response.created
data: {\"type\":\"response.created\",\"response\":{\"id\":\"resp_1\",\"model\":\"gpt-5\"}}

event: response.output_item.added
data: {\"type\":\"response.output_item.added\",\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"name\":\"read_file\"}}

event: response.function_call_arguments.delta
data: {\"type\":\"response.function_call_arguments.delta\",\"item_id\":\"fc_1\",\"delta\":\"{\\\"file_path\\\":\\\"Cargo.toml\\\"}\"}

event: response.output_item.done
data: {\"type\":\"response.output_item.done\",\"item\":{\"id\":\"fc_1\",\"type\":\"function_call\",\"name\":\"read_file\",\"arguments\":\"{\\\"file_path\\\":\\\"Cargo.toml\\\"}\"}}

event: response.output_text.delta
data: {\"type\":\"response.output_text.delta\",\"delta\":\"Hello \"}

event: response.output_text.delta
data: {\"type\":\"response.output_text.delta\",\"delta\":\"world\"}

event: response.completed
data: {\"type\":\"response.completed\",\"response\":{\"id\":\"resp_1\",\"usage\":{\"input_tokens\":50,\"output_tokens\":12,\"input_tokens_details\":{\"cached_tokens\":30}}}}
";

    const CHAT_FIXTURE: &str = "\
data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\",\"tool_calls\":[{\"index\":0,\"id\":\"call_1\",\"type\":\"function\",\"function\":{\"name\":\"bash\",\"arguments\":\"{\\\"command\\\":\\\"\"}}]}}]}

data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[{\"index\":0,\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"cargo test\\\"}\"}}]}}]}

data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"tool_calls\"}]}

data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Ran \"}}]}

data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"tests.\"}}]}

data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}

data: {\"id\":\"chatcmpl-1\",\"model\":\"gpt-5-mini\",\"choices\":[],\"usage\":{\"prompt_tokens\":20,\"completion_tokens\":8,\"prompt_tokens_details\":{\"cached_tokens\":4}}}

data: [DONE]
";

    const CODEX_FIXTURE: &str = r#"{"type":"thread.started","thread_id":"th_1"}
{"type":"turn.started"}
{"type":"item.started","item":{"id":"cmd_1","type":"command_execution","command":"cargo test"}}
{"type":"item.completed","item":{"id":"cmd_1","type":"command_execution","command":"cargo test","exit_code":0}}
{"type":"item.updated","item":{"id":"msg_1","type":"agent_message","text":"All "}}
{"type":"item.completed","item":{"id":"msg_1","type":"agent_message","text":"All green."}}
{"type":"turn.completed","usage":{"input_tokens":100,"cached_input_tokens":40,"output_tokens":20,"reasoning_output_tokens":5}}"#;

    fn parse_sse(raw: &str, mode: OpenAiApiMode) -> Vec<ProviderEvent> {
        let mut sse = SseFeed::default();
        let mut parser = OpenAiStreamParser::new(mode);
        let mut out = Vec::new();
        for line in raw.lines() {
            if let Some((ev, data)) = sse.line(line) {
                out.extend(parser.feed(&ev, &data));
            }
        }
        if let Some((ev, data)) = sse.flush() {
            out.extend(parser.feed(&ev, &data));
        }
        out
    }

    #[test]
    fn responses_reasoning_says_thinking_then_streams_its_text() {
        let raw = "event: response.output_item.added\ndata: {\"type\":\"response.output_item.added\",\"item\":{\"type\":\"reasoning\",\"id\":\"rs_1\"}}\n\n\
event: response.reasoning_summary_text.delta\ndata: {\"type\":\"response.reasoning_summary_text.delta\",\"delta\":\"Checking\"}\n\n\
event: response.reasoning_text.delta\ndata: {\"type\":\"response.reasoning_text.delta\",\"delta\":\" the file\"}\n\n";
        assert_eq!(
            parse_sse(raw, OpenAiApiMode::Responses),
            vec![
                ProviderEvent::ThinkingStarted,
                ProviderEvent::ThinkingDelta {
                    text: "Checking".into()
                },
                ProviderEvent::ThinkingDelta {
                    text: " the file".into()
                },
            ]
        );
    }

    #[test]
    fn parses_responses_sse_fixture() {
        let events = parse_sse(RESPONSES_FIXTURE, OpenAiApiMode::Responses);
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "gpt-5".into(),
                    session_id: "resp_1".into(),
                },
                ProviderEvent::ToolUse {
                    tool: "read_file".into(),
                    detail: "Cargo.toml".into(),
                    summary: None
                },
                ProviderEvent::TextDelta {
                    text: "Hello ".into()
                },
                ProviderEvent::TextDelta {
                    text: "world".into()
                },
                ProviderEvent::Usage(Usage {
                    input_tokens: 50,
                    output_tokens: 12,
                    cache_read_tokens: 30,
                    cache_write_tokens: 0,
                }),
                ProviderEvent::Done {
                    response: "Hello world".into(),
                },
            ]
        );
    }

    #[test]
    fn chat_completions_reasoning_is_thinking_not_reply() {
        let mut p = ChatCompletionsParser::default();
        let a =
            p.feed(r#"{"id":"c1","model":"m","choices":[{"delta":{"reasoning_content":"hmm"}}]}"#);
        let b = p.feed(r#"{"id":"c1","model":"m","choices":[{"delta":{"reasoning":"ok"}}]}"#);
        assert_eq!(a[1], ProviderEvent::ThinkingDelta { text: "hmm".into() });
        assert_eq!(b, vec![ProviderEvent::ThinkingDelta { text: "ok".into() }]);
    }

    #[test]
    fn parses_chat_completions_sse_fixture() {
        let events = parse_sse(CHAT_FIXTURE, OpenAiApiMode::ChatCompletions);
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "gpt-5-mini".into(),
                    session_id: "chatcmpl-1".into(),
                },
                ProviderEvent::ToolUse {
                    tool: "bash".into(),
                    detail: "cargo test".into(),
                    summary: None
                },
                ProviderEvent::TextDelta {
                    text: "Ran ".into()
                },
                ProviderEvent::TextDelta {
                    text: "tests.".into()
                },
                ProviderEvent::Usage(Usage {
                    input_tokens: 20,
                    output_tokens: 8,
                    cache_read_tokens: 4,
                    cache_write_tokens: 0,
                }),
                ProviderEvent::Done {
                    response: "Ran tests.".into(),
                },
            ]
        );
    }

    #[test]
    fn parses_codex_exec_jsonl_and_builds_command() {
        let cmd = codex_command(
            "codex.exe".into(),
            "C:\\repo".into(),
            "fix bugs",
            Some("gpt-5-codex"),
            Some(Effort::High),
            PermissionMode::AcceptEdits,
        );
        let args: Vec<_> = cmd.args.iter().map(|a| a.to_string_lossy()).collect();
        assert_eq!(
            args.join(" "),
            "exec --json --ephemeral --skip-git-repo-check --model=gpt-5-codex -c model_reasoning_effort=\"high\" -c approval_policy=\"never\" -c shell_environment_policy.ignore_default_excludes=false --sandbox workspace-write -C C:\\repo -"
        );
        assert_eq!(cmd.stdin, b"fix bugs");

        let mut p = CodexParser::with_model("gpt-5-codex");
        let events: Vec<_> = CODEX_FIXTURE.lines().flat_map(|l| p.line(l)).collect();
        assert_eq!(
            events,
            vec![
                ProviderEvent::Started {
                    model: "gpt-5-codex".into(),
                    session_id: "th_1".into(),
                },
                ProviderEvent::ToolUse {
                    tool: "command".into(),
                    detail: "cargo test".into(),
                    summary: None
                },
                ProviderEvent::TextDelta {
                    text: "All ".into()
                },
                ProviderEvent::TextDelta {
                    text: "green.".into()
                },
                ProviderEvent::Usage(Usage {
                    input_tokens: 60,
                    output_tokens: 20,
                    cache_read_tokens: 40,
                    cache_write_tokens: 0,
                }),
                ProviderEvent::Done {
                    response: "All green.".into(),
                },
            ]
        );

        let mut err_p = CodexParser::default();
        let failed = err_p.line(r#"{"type":"turn.failed","error":{"message":"rate limit"}}"#);
        assert_eq!(
            failed,
            vec![ProviderEvent::Failed {
                error: "rate limit".into()
            }]
        );

        let mut item_p = CodexParser::default();
        let mut items = Vec::new();
        items.extend(item_p.line(r#"{"type":"item.started","item":{"id":"fc1","type":"file_change","changes":[{"path":"src/main.rs"}]}}"#));
        items.extend(item_p.line(r#"{"type":"item.started","item":{"id":"mcp1","type":"mcp_tool_call","server":"docs","tool":"search","arguments":{"query":"tauri"}}}"#));
        items.extend(item_p.line(r#"{"type":"item.started","item":{"id":"ws1","type":"web_search","query":"rust winhttp"}}"#));
        items.extend(item_p.line(r#"{"type":"error","message":"codex fatal"}"#));
        assert_eq!(
            items,
            vec![
                ProviderEvent::ToolUse {
                    tool: "file_change".into(),
                    detail: "src/main.rs".into(),
                    summary: None
                },
                ProviderEvent::ToolUse {
                    tool: "search".into(),
                    detail: "tauri".into(),
                    summary: None
                },
                ProviderEvent::ToolUse {
                    tool: "web_search".into(),
                    detail: "rust winhttp".into(),
                    summary: None
                },
                ProviderEvent::Failed {
                    error: "codex fatal".into(),
                },
            ]
        );
    }

    #[test]
    fn a_resumed_codex_reply_counts_only_its_own_tokens() {
        // The resumed run reports the session's totals; the totals before it are taken off,
        // then cached input is taken out of input.
        let line = r#"{"type":"turn.completed","usage":{"input_tokens":58401,"cached_input_tokens":54950,"output_tokens":917}}"#;
        let mut p = CodexParser::with_model("gpt-6-luna").with_baseline((42634, 39659, 912));
        let usage = p.line(line).into_iter().find_map(|e| match e {
            ProviderEvent::Usage(u) => Some(u),
            _ => None,
        });
        assert_eq!(
            usage,
            Some(Usage {
                input_tokens: 476,
                output_tokens: 5,
                cache_read_tokens: 15291,
                cache_write_tokens: 0,
            })
        );
    }

    #[test]
    fn codex_reasoning_plans_and_declined_commands() {
        let mut p = CodexParser::default();
        let lines = [
            r#"{"type":"item.started","item":{"id":"r1","type":"reasoning","text":"Look"}}"#,
            r#"{"type":"item.completed","item":{"id":"r1","type":"reasoning","text":"Looking at tests"}}"#,
            r#"{"type":"item.started","item":{"id":"t1","type":"todo_list","items":[{"text":"Read","completed":true},{"text":"Fix","completed":false},{"text":"Test","completed":false}]}}"#,
            r#"{"type":"item.updated","item":{"id":"t1","type":"todo_list","items":[{"text":"Read","completed":true},{"text":"Fix","completed":false},{"text":"Test","completed":false}]}}"#,
            r#"{"type":"item.started","item":{"id":"c1","type":"command_execution","command":"curl x","status":"in_progress"}}"#,
            r#"{"type":"item.completed","item":{"id":"c1","type":"command_execution","command":"curl x","status":"declined"}}"#,
            r#"{"type":"item.started","item":{"id":"f1","type":"file_change","changes":[{"path":"a.rs","kind":"update"},{"path":"b.rs","kind":"add"}]}}"#,
        ];
        let events: Vec<_> = lines.iter().flat_map(|l| p.line(l)).collect();
        let task = |id: &str, subject: &str, status: &str| PlanTask {
            id: id.into(),
            subject: subject.into(),
            status: status.into(),
        };
        assert_eq!(
            events,
            vec![
                ProviderEvent::ThinkingDelta {
                    text: "Look".into()
                },
                ProviderEvent::ThinkingDelta {
                    text: "ing at tests".into()
                },
                ProviderEvent::Tasks {
                    tasks: vec![
                        task("1", "Read", "completed"),
                        task("2", "Fix", "in_progress"),
                        task("3", "Test", "pending"),
                    ]
                },
                ProviderEvent::ToolUse {
                    tool: "command".into(),
                    detail: "curl x".into(),
                    summary: None
                },
                ProviderEvent::Refused {
                    tool: "command".into(),
                    detail: "curl x".into()
                },
                ProviderEvent::ToolUse {
                    tool: "file_change".into(),
                    detail: "a.rs +1 more".into(),
                    summary: None
                },
            ]
        );
    }

    #[test]
    fn codex_mcp_servers_keep_secrets_off_the_command_line() {
        let mut cmd = codex_command(
            "codex".into(),
            "C:\\w".into(),
            "",
            None,
            None,
            PermissionMode::AcceptEdits,
        );
        let config = json!({"mcpServers": {
            "docs": {"type": "stdio", "command": "npx", "args": ["-y", "docs-mcp"], "env": {"DOCS_TOKEN": "s3cret"}},
            "my server": {"type": "http", "url": "https://mcp.example.com", "headers": {"Authorization": "Bearer t0ken"}},
            "odd": {"type": "sse"}
        }});
        assert_eq!(codex_mcp_overrides(&mut cmd, &config), Ok(2));
        let args: Vec<String> = cmd
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args.last().map(String::as_str), Some("-"));
        let joined = args.join(" ");
        assert!(!joined.contains("s3cret") && !joined.contains("t0ken"));
        assert!(args.contains(&r#"mcp_servers.docs.command="npx""#.to_string()));
        assert!(args.contains(&r#"mcp_servers.docs.args=["-y","docs-mcp"]"#.to_string()));
        assert!(args.contains(&r#"mcp_servers.docs.env_vars=["DOCS_TOKEN"]"#.to_string()));
        assert!(
            args.contains(&r#"mcp_servers.my_server.url="https://mcp.example.com""#.to_string())
        );
        assert!(args.contains(
            &r#"mcp_servers.my_server.env_http_headers={"Authorization" = "CENTRAL_HUB_MCP_1_H0"}"#
                .to_string()
        ));
        assert!(cmd.env.contains(&("DOCS_TOKEN".into(), "s3cret".into())));
        assert!(
            cmd.env
                .contains(&("CENTRAL_HUB_MCP_1_H0".into(), "Bearer t0ken".into()))
        );
    }

    fn bare_codex() -> CliCommand {
        codex_command(
            "codex".into(),
            "C:\\w".into(),
            "",
            None,
            None,
            PermissionMode::AcceptEdits,
        )
    }

    #[test]
    fn codex_mcp_servers_never_share_or_override_variables() {
        // Same name, different values: one server would read the other's credential.
        let mut cmd = bare_codex();
        let clash = json!({"mcpServers": {
            "a": {"command": "a", "env": {"API_KEY": "one"}},
            "b": {"command": "b", "env": {"api_key": "two"}}
        }});
        let err = codex_mcp_overrides(&mut cmd, &clash).unwrap_err();
        assert!(err.contains("different values"), "{err}");
        assert!(cmd.env.is_empty(), "nothing is applied on error");
        assert_eq!(cmd.args.len(), bare_codex().args.len());

        // Same name and value is fine, and set once.
        let mut cmd = bare_codex();
        let same = json!({"mcpServers": {
            "a": {"command": "a", "env": {"API_KEY": "one"}},
            "b": {"command": "b", "env": {"API_KEY": "one"}}
        }});
        assert_eq!(codex_mcp_overrides(&mut cmd, &same), Ok(2));
        assert_eq!(cmd.env, vec![("API_KEY".into(), "one".into())]);

        for name in [
            "PATH",
            "Path",
            "CODEX_HOME",
            "NODE_OPTIONS",
            "HTTPS_PROXY",
            "CENTRAL_HUB_MCP_0_H0",
        ] {
            let mut cmd = bare_codex();
            let config = json!({"mcpServers": {"x": {"command": "x", "env": {name: "v"}}}});
            let err = codex_mcp_overrides(&mut cmd, &config).unwrap_err();
            assert!(err.contains(name), "{name}: {err}");
        }
    }

    #[test]
    fn codex_mcp_keys_stay_unique_after_sanitizing() {
        let mut cmd = bare_codex();
        let config = json!({"mcpServers": {
            "my server": {"command": "one"},
            "my_server": {"command": "two"},
            "my.server": {"command": "three"},
            "-flag": {"command": "four"}
        }});
        assert_eq!(codex_mcp_overrides(&mut cmd, &config), Ok(4));
        let args: Vec<String> = cmd
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        let commands: HashSet<&str> = args
            .iter()
            .filter(|a| a.ends_with('"') && a.contains(".command="))
            .map(|a| a.split(".command=").next().unwrap())
            .collect();
        assert_eq!(commands.len(), 4, "{commands:?}");
        assert!(args.contains(&r#"mcp_servers._flag.command="four""#.to_string()));
    }

    fn args_of(cmd: &CliCommand) -> Vec<String> {
        cmd.args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn codex_chats_are_saved_and_replies_resume_with_the_modes_own_profile() {
        let new = codex_chat_command(
            "codex".into(),
            r"C:\w".into(),
            "hi",
            Some("gpt-6-luna"),
            Some(Effort::Max),
            PermissionMode::Ask,
            None,
        )
        .unwrap();
        let a = args_of(&new);
        assert!(
            !a.contains(&"--ephemeral".to_string()),
            "a chat is kept in Codex's history"
        );
        assert!(!a.contains(&"resume".to_string()));
        assert!(a.contains(&"--model=gpt-6-luna".to_string()));
        assert!(
            a.contains(&r#"model_reasoning_effort="max""#.to_string()),
            "max stays max for chats"
        );
        let sandbox = a.iter().position(|x| x == "--sandbox").unwrap();
        assert_eq!(a[sandbox + 1], "read-only");
        assert_eq!(a.last().unwrap(), "-");
        assert_eq!(new.stdin, b"hi");

        // Resume has no --sandbox or -C; the profile comes from default_permissions.
        for (mode, profile) in [
            (PermissionMode::Plan, ":read-only"),
            (PermissionMode::AcceptEdits, ":workspace"),
            (PermissionMode::FullAccess, ":danger-full-access"),
        ] {
            let reply = codex_chat_command(
                "codex".into(),
                r"C:\w".into(),
                "next",
                None,
                None,
                mode,
                Some("01a27714-6d11-72b2-a874-f5765c5ebdd6"),
            )
            .unwrap();
            let a = args_of(&reply);
            assert_eq!(&a[..2], ["exec", "resume"]);
            assert!(!a.contains(&"--sandbox".to_string()) && !a.contains(&"-C".to_string()));
            assert!(a.contains(&format!("default_permissions=\"{profile}\"")));
            assert!(a.contains(&r#"approval_policy="never""#.to_string()));
            assert!(
                a.iter().all(|x| !x.contains("sandbox_mode")),
                "sandbox_mode is ignored on resume"
            );
            assert_eq!(
                &a[a.len() - 2..],
                ["01a27714-6d11-72b2-a874-f5765c5ebdd6", "-"]
            );
        }
        // An id that could be read as a flag never reaches argv.
        for bad in ["--last", "-c", "a b", "", "x;y"] {
            let r = codex_chat_command(
                "codex".into(),
                r"C:\w".into(),
                "p",
                None,
                None,
                PermissionMode::Ask,
                Some(bad),
            );
            assert!(r.is_err(), "{bad:?} must be refused");
        }
        // Workers stay ephemeral.
        let worker = codex_command(
            "codex".into(),
            r"C:\w".into(),
            "",
            None,
            None,
            PermissionMode::Ask,
        );
        assert!(args_of(&worker).contains(&"--ephemeral".to_string()));
    }

    #[test]
    fn codex_model_catalog_keeps_listed_models_in_priority_order_with_known_levels() {
        let json = r#"{"models":[
          {"slug":"hidden","display_name":"Hidden","visibility":"hide","priority":0,"supported_reasoning_levels":[{"effort":"low"}]},
          {"slug":"b-model","display_name":"B Model","visibility":"list","priority":5,
           "supported_reasoning_levels":[{"effort":"minimal"},{"effort":"low"},{"effort":"xhigh"},{"effort":"max"},{"effort":"ultra"}]},
          {"slug":"a-model","visibility":"list","priority":1,"supported_reasoning_levels":[]},
          {"slug":"","visibility":"list"}
        ]}"#;
        let models = parse_codex_models(json);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["a-model", "b-model"]);
        assert_eq!(models[0].label, "a-model", "falls back to the id");
        assert_eq!(models[1].label, "B Model");
        assert_eq!(models[1].efforts, [Effort::Low, Effort::Xhigh, Effort::Max]);
        assert!(parse_codex_models("not json").is_empty());
    }

    #[test]
    fn codex_effort_model_and_shim() {
        let cmd = codex_command(
            "codex".into(),
            "C:\\w".into(),
            "",
            Some("--dangerously-bypass-approvals-and-sandbox"),
            Some(Effort::Max),
            PermissionMode::Plan,
        );
        let args: Vec<String> = cmd
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(args.contains(&r#"model_reasoning_effort="xhigh""#.to_string()));
        assert!(!args.iter().any(|a| a.contains("dangerously")));
        assert_eq!(toml_string("a\u{7f}b"), r#""a\u007Fb""#);

        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("codex.cmd");
        std::fs::write(&shim, "@echo off").unwrap();
        let node = |_: &Path| Some(PathBuf::from("node.exe"));
        assert_eq!(
            bypass_shim(&shim, node),
            None,
            "no codex.js next to the shim"
        );
        // One component at a time, so the expected path uses Windows separators like the real one.
        let script = dir
            .path()
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin");
        std::fs::create_dir_all(&script).unwrap();
        std::fs::write(script.join("codex.js"), "").unwrap();
        let direct = bypass_shim(&shim, node).unwrap();
        assert_eq!(direct.program, PathBuf::from("node.exe"));
        assert_eq!(
            direct.prefix,
            vec![script.join("codex.js").into_os_string()]
        );
        assert_eq!(bypass_shim(&shim, |_: &Path| None), None, "no Node.js");
    }

    /// What an OpenAI-style provider sends for one earlier exchange plus a new prompt.
    fn sent_with_history(mode: OpenAiApiMode, history: bool) -> serde_json::Value {
        use crate::providers::{ChatTurn, TurnRole};
        let fixture = match mode {
            OpenAiApiMode::Responses => RESPONSES_FIXTURE,
            OpenAiApiMode::ChatCompletions => CHAT_FIXTURE,
        };
        let (addr, server) =
            crate::providers::http::serve_once_capturing_body("text/event-stream", fixture);
        let provider = OpenAiProvider::with_config(
            Arc::new(MemoryCredentialStore::new()),
            OpenAiConfig {
                base_url: format!("http://{addr}/v1"),
                api_mode: mode,
                require_auth: false,
                ..OpenAiConfig::default()
            },
        );
        let history = if history {
            vec![
                ChatTurn {
                    role: TurnRole::User,
                    text: "one".into(),
                },
                ChatTurn {
                    role: TurnRole::Assistant,
                    text: "two".into(),
                },
            ]
        } else {
            Vec::new()
        };
        let _: Vec<_> = provider
            .start(TaskRequest {
                prompt: "three".into(),
                model: "gpt-5".into(),
                history,
            })
            .events
            .iter()
            .collect();
        server.join().unwrap()
    }

    #[test]
    fn chat_completions_send_the_history_as_messages() {
        let sent = sent_with_history(OpenAiApiMode::ChatCompletions, true);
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
    fn responses_send_an_array_with_history_and_a_string_without() {
        let with = sent_with_history(OpenAiApiMode::Responses, true);
        assert_eq!(
            with["input"],
            json!([
                { "role": "user", "content": "one" },
                { "role": "assistant", "content": "two" },
                { "role": "user", "content": "three" },
            ])
        );
        let without = sent_with_history(OpenAiApiMode::Responses, false);
        assert_eq!(without["input"], json!("three"));
    }

    #[test]
    fn client_streams_responses_over_local_tcp_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let req =
                crate::providers::http::read_test_http_request(&mut stream).to_ascii_lowercase();
            assert!(
                req.contains("authorization: bearer sk-openai-test-1234"),
                "{req}"
            );
            assert!(req.contains("post /v1/responses "), "{req}");

            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                RESPONSES_FIXTURE.len(),
                RESPONSES_FIXTURE
            );
            crate::providers::http::write_test_http_response(&mut stream, resp.as_bytes());
        });

        let store = Arc::new(MemoryCredentialStore::new());
        save_provider_key(store.as_ref(), "openai", "sk-openai-test-1234").unwrap();
        let provider = OpenAiProvider::with_config(
            store,
            OpenAiConfig {
                base_url: format!("http://{addr}/v1"),
                ..OpenAiConfig::default()
            },
        );
        let events: Vec<_> = provider
            .start(TaskRequest {
                prompt: "hi".into(),
                model: "gpt-5".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        server.join().unwrap();
        assert_eq!(
            events.last(),
            Some(&ProviderEvent::Done {
                response: "Hello world".into()
            })
        );
    }

    #[test]
    fn openai_and_grok_api_keys_are_strictly_isolated_with_own_error_labels() {
        // 1. Only an OpenAI key saved: Grok API must fail before connecting, naming Grok API.
        let openai_only = Arc::new(MemoryCredentialStore::new());
        save_provider_key(openai_only.as_ref(), "openai", "sk-openai-only-1111").unwrap();
        let grok = OpenAiProvider::with_config(openai_only, OpenAiConfig::grok_api());
        assert_eq!(grok.name(), "xai");
        let events: Vec<_> = grok
            .start(TaskRequest {
                prompt: "hi".into(),
                model: "grok-4.7".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        match events.last() {
            Some(ProviderEvent::Failed { error }) => {
                assert!(error.contains("Grok API"), "{error}");
                assert!(!error.contains("OpenAI"), "{error}");
                assert!(!error.contains("sk-openai-only-1111"), "{error}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }

        // 2. Only an xAI key saved: OpenAI must fail before connecting, naming OpenAI API.
        let xai_only = Arc::new(MemoryCredentialStore::new());
        save_provider_key(xai_only.as_ref(), "xai", "xai-only-secret-2222").unwrap();
        let openai = OpenAiProvider::new(xai_only);
        assert_eq!(openai.name(), "openai");
        let events: Vec<_> = openai
            .start(TaskRequest {
                prompt: "hi".into(),
                model: "gpt-5.2".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        match events.last() {
            Some(ProviderEvent::Failed { error }) => {
                assert!(error.contains("OpenAI API"), "{error}");
                assert!(!error.contains("Grok"), "{error}");
                assert!(!error.contains("xai-only-secret-2222"), "{error}");
            }
            other => panic!("expected Failed, got {other:?}"),
        }

        // 3. Both keys in one store: each provider sends only its own key to its endpoint.
        let both = Arc::new(MemoryCredentialStore::new());
        save_provider_key(both.as_ref(), "openai", "sk-openai-shared-1111").unwrap();
        save_provider_key(both.as_ref(), "xai", "xai-shared-secret-2222").unwrap();

        let serve_and_capture = |fixture: &'static str| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let server = thread::spawn(move || {
                let (mut stream, _) = listener.accept().unwrap();
                let req = crate::providers::http::read_test_http_request(&mut stream);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    fixture.len(),
                    fixture
                );
                crate::providers::http::write_test_http_response(&mut stream, resp.as_bytes());
                req.to_ascii_lowercase()
            });
            (addr, server)
        };

        let (grok_addr, grok_srv) = serve_and_capture(CHAT_FIXTURE);
        let grok_p = OpenAiProvider::with_config(
            Arc::clone(&both) as Arc<dyn CredentialStore>,
            OpenAiConfig {
                base_url: format!("http://{grok_addr}/v1"),
                ..OpenAiConfig::grok_api()
            },
        );
        let _: Vec<_> = grok_p
            .start(TaskRequest {
                prompt: "hi".into(),
                model: "grok-4.7".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        let grok_req = grok_srv.join().unwrap();
        assert!(
            grok_req.contains("post /v1/chat/completions "),
            "{grok_req}"
        );
        assert!(
            grok_req.contains("authorization: bearer xai-shared-secret-2222"),
            "{grok_req}"
        );
        assert!(
            !grok_req.contains("sk-openai-shared-1111"),
            "OpenAI key leaked to xAI: {grok_req}"
        );

        let (openai_addr, openai_srv) = serve_and_capture(CHAT_FIXTURE);
        let openai_p = OpenAiProvider::with_config(
            both,
            OpenAiConfig {
                base_url: format!("http://{openai_addr}/v1"),
                api_mode: OpenAiApiMode::ChatCompletions,
                ..OpenAiConfig::default()
            },
        );
        let _: Vec<_> = openai_p
            .start(TaskRequest {
                prompt: "hi".into(),
                model: "gpt-5.2".into(),
                history: Vec::new(),
            })
            .events
            .iter()
            .collect();
        let openai_req = openai_srv.join().unwrap();
        assert!(
            openai_req.contains("authorization: bearer sk-openai-shared-1111"),
            "{openai_req}"
        );
        assert!(
            !openai_req.contains("xai-shared-secret-2222"),
            "xAI key leaked to OpenAI: {openai_req}"
        );

        // 4. Stream parser fallback errors carry the provider's label.
        let mut p = OpenAiStreamParser::with_label(OpenAiApiMode::ChatCompletions, "Grok API");
        assert_eq!(
            p.feed("", r#"{"error":{}}"#),
            vec![ProviderEvent::Failed {
                error: "Grok API error".into()
            }]
        );
        // Cached input is counted once: 20 prompt tokens, 4 of them cached.
        let line = r#"{"choices":[],"usage":{"prompt_tokens":20,"completion_tokens":8,"prompt_tokens_details":{"cached_tokens":4}}}"#;
        for (grok, input) in [(true, 16), (false, 20)] {
            let mut p = OpenAiStreamParser::with_label(OpenAiApiMode::ChatCompletions, "x")
                .uncached_input(grok);
            assert!(p.feed("message", line).iter().any(
                |e| matches!(e, ProviderEvent::Usage(u) if u.input_tokens == input && u.cache_read_tokens == 4)
            ));
        }
        let mut p2 = OpenAiStreamParser::with_label(OpenAiApiMode::ChatCompletions, "Grok API");
        assert_eq!(
            p2.finish(),
            vec![ProviderEvent::Failed {
                error: "Grok API stream closed before completing.".into()
            }]
        );
    }
}
