//! Codex chats over `codex app-server` (T-110): JSON-RPC 2.0 over stdio, one message per line.
//! Unlike `codex exec` (still used by job workers through `openai::CodexParser`), a running turn
//! takes `turn/steer`, which is how the owner steers it.
//!
//! A run is one `codex app-server` process for one turn. The hub writes `initialize`; the parser
//! answers each response with the next step (`initialized`, then `thread/start` or
//! `thread/resume`, then `turn/start`) through `ProviderEvent::Write`, which
//! `process::start_interactive_plain` writes to the process, and the process exits once the
//! reply ends and its input closes. Found by probe (codex 0.177.4, 2026-12-14): a thread is
//! saved to `~/.codex/sessions` under its id (so the T-108 list and history read it), resuming
//! a `codex exec` thread keeps its context, and model, effort, sandbox and approval policy are
//! request parameters, so no deprecated `-c` flag is needed. The `config` object must carry
//! `shell_environment_policy.ignore_default_excludes = false` on start and resume: without it a
//! variable named like a credential reached the agent's shell (probe). `thread/resume` applies
//! the sandbox it is given (probe: the same thread wrote a file in workspace-write and was
//! blocked in read-only), unlike `codex exec resume` in T-108.
//!
//! Sign-in: app-server ignores `CODEX_API_KEY` (probe: `account/read` reported no account with
//! it set). When the owner isn't signed in to Codex, the run logs in with the saved OpenAI key
//! through `account/login/start` right after `initialize`, with the server started with
//! `cli_auth_credentials_store="ephemeral"` so the key is never written to Codex's
//! `auth.json` (probe: without it the key was saved there). The key goes only over stdin.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::openai::CodexProgram;
use super::process::CliCommand;
use super::tasks::PlanTask;
use super::{Effort, PermissionMode, ProviderEvent, Subagent, Usage, now_ms, shorten, tool_detail};

const INITIALIZE: u64 = 1;
const OPEN: u64 = 2;
const TURN: u64 = 3;
const LOGIN: u64 = 4;
/// The variable the API router's relay token reaches Codex in; `routing::lease_for_env` revokes it
/// when the process ends. Its name holds TOKEN, so the shell policy keeps it from the agent.
pub const ROUTER_TOKEN_ENV: &str = "CENTRAL_ROUTER_TOKEN";
/// The model provider's id in the overrides of `relay_command`.
const ROUTER_PROVIDER: &str = "central";
/// Prefix of a steer's request id: `hub-steer-<uuid>`, the uuid being the id the chat shows.
const STEER_PREFIX: &str = "hub-steer-";

/// What the run opens: a new thread, or the thread with this id.
#[derive(Debug, Clone, PartialEq)]
pub enum Open {
    New,
    Resume { thread_id: String },
}

/// The `codex app-server` command for one chat reply; stdin starts with `initialize` and the
/// rest follows from the parser. With `key_login` (the owner isn't signed in to Codex; the
/// parser logs in with the saved key) credentials stay in memory, so the key is never saved
/// to Codex's `auth.json`; that is the one `-c` a chat still needs. Called by `chats::runs`
/// for new chats, replies and switches.
pub fn command(codex: CodexProgram, cwd: PathBuf, key_login: bool) -> CliCommand {
    let mut args = codex.prefix;
    args.push("app-server".into());
    if key_login {
        args.push("-c".into());
        args.push("cli_auth_credentials_store=\"ephemeral\"".into());
    }
    let mut stdin = request(
        INITIALIZE,
        "initialize",
        json!({ "clientInfo": { "name": "central-hub", "version": env!("CARGO_PKG_VERSION") } }),
    )
    .into_bytes();
    stdin.push(b'\n');
    CliCommand {
        program: codex.program,
        args,
        cwd,
        stdin,
        env_remove: Vec::new(),
        env: Vec::new(),
    }
}

/// `command` for a model of Central's API router (T-193): a model provider on the relay, set on
/// the command line only (`~/.codex/config.toml` is never written) with credentials in memory, so
/// no Codex sign-in or OpenAI key is read or used. The token is only in the child's environment.
/// `relay` and `token` come from `routing::endpoint`. Called by `chats::runs::codex_run`.
pub fn relay_command(codex: CodexProgram, cwd: PathBuf, relay: &str, token: String) -> CliCommand {
    let mut cmd = command(codex, cwd, true);
    let base_url = format!("{relay}/v1");
    let table = format!("model_providers.{ROUTER_PROVIDER}");
    for (key, value) in [
        ("model_provider".to_string(), ROUTER_PROVIDER),
        (format!("{table}.name"), "Central"),
        (format!("{table}.base_url"), base_url.as_str()),
        (format!("{table}.env_key"), ROUTER_TOKEN_ENV),
        (format!("{table}.wire_api"), "responses"),
    ] {
        cmd.args.push("-c".into());
        // A JSON string is also a TOML basic string, quotes and backslashes escaped.
        cmd.args
            .push(format!("{key}={}", Value::from(value)).into());
    }
    cmd.env_remove = vec!["OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_API_KEY"];
    cmd.env = vec![(ROUTER_TOKEN_ENV.into(), token)];
    cmd
}

/// One JSON-RPC request line (no newline).
fn request(id: impl Into<Value>, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id.into(), "method": method, "params": params }).to_string()
}

/// The sandbox a permission mode runs in, as T-108 mapped it: Ask and Plan read-only, Accept
/// edits the workspace, Full access everything.
fn sandbox(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Ask | PermissionMode::Plan => "read-only",
        PermissionMode::AcceptEdits => "workspace-write",
        PermissionMode::FullAccess => "danger-full-access",
    }
}

/// The command Codex ran, without the shell it wraps every command in on Windows
/// (`"C:\\...\\powershell.exe" -Command 'ping -n 4 127.0.0.1'`), so the chat names the command
/// itself (T-116). Only a wrapper at the very start is taken off; other commands pass through.
fn unwrap_shell(cmd: &str) -> String {
    let trimmed = cmd.trim();
    let lower = trimmed.to_ascii_lowercase();
    // The shell program, quoted or not, then its "run this" flag.
    let wrappers: [(&str, &str, bool); 5] = [
        ("powershell.exe", " -command ", true),
        ("pwsh.exe", " -command ", true),
        ("powershell", " -command ", true),
        ("cmd.exe", " /c ", false),
        ("bash", " -lc ", false),
    ];
    for (program, flag, powershell) in wrappers {
        let Some(at) = lower.find(program) else {
            continue;
        };
        let head = &lower[..at];
        // The program comes first: nothing before it but an opening quote and a folder path.
        let head_is_path = head
            .trim_start_matches('"')
            .chars()
            .all(|c| !c.is_whitespace());
        let after = at + program.len();
        let after = if lower[after..].starts_with('"') {
            after + 1
        } else {
            after
        };
        if !head_is_path || !lower[after..].starts_with(flag) {
            continue;
        }
        let inner = trimmed[after + flag.len()..].trim();
        // One quoted string: drop its quotes (a cut command may have lost its closing one).
        let unquoted = ["'", "\""].iter().find_map(|q| {
            let body = inner.strip_prefix(q)?;
            let body = body.strip_suffix(q).unwrap_or(body);
            // A quote of the same kind left inside means more than one string: keep it whole.
            let escaped = if *q == "'" && powershell {
                body.replace("''", "")
            } else {
                body.to_string()
            };
            (!escaped.contains(q)).then_some(body)
        });
        let inner = unquoted.unwrap_or(inner);
        return if powershell {
            inner.replace("''", "'")
        } else {
            inner.to_string()
        };
    }
    trimmed.to_string()
}

/// An item the chat shows as a step (see `Parser::item`): after it Codex decides what to do next.
/// Other items (compaction, review mode, hooks...) say nothing about thinking.
fn is_step(item: &Value) -> bool {
    matches!(
        item["type"].as_str(),
        Some("commandExecution" | "fileChange" | "mcpToolCall" | "webSearch")
    )
}

// ---- steering (T-110)

/// One thread's running turn, shared by its parser and `steer` (which
/// `chats::runs::ChatRuns::steer` calls).
#[derive(Default)]
struct SteerState {
    /// The running turn's id, once `turn/start` answered: `turn/steer` must name it.
    turn: Option<String>,
    /// Steer ids (the uuids the chat shows) not yet seen back as a user message.
    unread: Vec<String>,
    /// The turn has ended: nothing more can be steered into it.
    closed: bool,
}

type Registry = HashMap<String, Arc<Mutex<SteerState>>>;
static STEERS: Mutex<Option<Registry>> = Mutex::new(None);

fn steers_of(thread_id: &str) -> Option<Arc<Mutex<SteerState>>> {
    STEERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(thread_id)
        .cloned()
}

/// Sends the owner's message into the running turn of `thread_id` with `turn/steer`: Codex
/// takes it at its next model step, inside the same turn (probe, 2026-12-14). `write` writes
/// the line to the run's input. Fails before the turn's id is known, after the turn ended, or
/// when the write fails; the chat then queues the message. Returns whether the line went out.
/// Called by `chats::runs::ChatRuns::steer`.
pub fn steer(
    thread_id: &str,
    id: &str,
    text: &str,
    write: impl FnOnce(&str) -> std::io::Result<()>,
) -> bool {
    let Some(state) = steers_of(thread_id) else {
        return false;
    };
    // Held across the write, so the parser can't end the turn between the check and the line.
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    let Some(turn) = s.turn.clone().filter(|_| !s.closed) else {
        return false;
    };
    let line = request(
        format!("{STEER_PREFIX}{id}"),
        "turn/steer",
        json!({
            "threadId": thread_id,
            "expectedTurnId": turn,
            "clientUserMessageId": id,
            "input": [{ "type": "text", "text": text }],
        }),
    );
    if write(&line).is_err() {
        return false;
    }
    s.unread.push(id.to_string());
    true
}

// ---- the parser

/// Turns `codex app-server`'s stdout into `ProviderEvent`s and drives the handshake. The reply
/// ends with `turn/completed`.
pub struct Parser {
    open: Open,
    cwd: String,
    /// Model to run, as `codex debug models` lists it; None keeps the thread's.
    model: Option<String>,
    effort: Option<Effort>,
    mode: PermissionMode,
    prompt: String,
    thread: String,
    /// The handshake request whose answer the parser waits for; answers with other ids are
    /// ignored.
    awaiting: Option<u64>,
    /// The thread's running token total before this turn: the session file's last
    /// `total_token_usage` (`chats::codex::resume_state`) or what the server restated on
    /// resume, whichever is larger. The turn's own usage is the final total minus this.
    baseline: (u64, u64, u64),
    /// The newest running total the server reported, and whether the turn had started then.
    total: Option<(u64, u64, u64)>,
    turn_started: bool,
    /// "Thinking…" from the turn's start and after its steps (T-116).
    quiet: super::QuietThinking,
    steers: Option<Arc<Mutex<SteerState>>>,
    seen_tools: HashSet<String>,
    /// `interacted` items that already reopened a subagent: each comes on start and completion.
    reopened: HashSet<String>,
    /// Async question messages (T-121): their streamed text is left out, the card shows them.
    question_items: HashSet<String>,
    /// Async `agentMessage` items whose `questions` haven't arrived yet: buffer deltas until
    /// `item/completed` (or `turn/completed`) so a question isn't shown both as text and as a card.
    pending_async: Vec<(String, String)>,
    tasks: Vec<PlanTask>,
    /// Subagents this turn spawned, in spawn order, keyed by their own thread id (T-129).
    subagents: Vec<Subagent>,
    text: String,
    ended: bool,
    /// The saved OpenAI key to log in with when the owner isn't signed in to Codex; taken
    /// (and so dropped) once the login line is handed over.
    api_key: Option<super::credentials::SecretString>,
    /// The run is on the API router's relay (T-193): the thread names that provider, and nothing
    /// it reports counts as the owner's Codex plan.
    relay: bool,
}

impl Parser {
    /// A parser for one reply: `open` says which thread, `model` and `effort` what to run (a
    /// new chat must give a model), `baseline` the thread's token totals so far (input, cached
    /// input, output; zeros for a new thread), `prompt` the owner's message.
    pub fn new(
        open: Open,
        cwd: &std::path::Path,
        model: Option<String>,
        effort: Option<Effort>,
        mode: PermissionMode,
        baseline: (u64, u64, u64),
        prompt: &str,
    ) -> Self {
        Self {
            open,
            cwd: cwd.to_string_lossy().into_owned(),
            model,
            effort,
            mode,
            prompt: prompt.to_string(),
            thread: String::new(),
            awaiting: Some(INITIALIZE),
            baseline,
            total: None,
            turn_started: false,
            quiet: super::QuietThinking::default(),
            steers: None,
            seen_tools: HashSet::new(),
            reopened: HashSet::new(),
            question_items: HashSet::new(),
            pending_async: Vec::new(),
            tasks: Vec::new(),
            subagents: Vec::new(),
            text: String::new(),
            ended: false,
            api_key: None,
            relay: false,
        }
    }

    /// Marks the run as one on the API router; the command must be `relay_command`. Called by
    /// `chats::runs::codex_run`.
    pub fn through_relay(mut self) -> Self {
        self.relay = true;
        self
    }

    /// Logs the run in with `key` before the thread opens (`account/login/start`), for an
    /// owner not signed in to Codex. The command must be built with `key_login`. Called by
    /// `chats::runs::codex_run`.
    pub fn with_api_key(mut self, key: super::credentials::SecretString) -> Self {
        self.api_key = Some(key);
        self
    }

    /// The request that opens the thread: `thread/start`, or `thread/resume` for a reply.
    fn open_request(&mut self) -> ProviderEvent {
        let (method, params) = match &self.open {
            Open::New => ("thread/start", self.thread_params()),
            Open::Resume { thread_id } => {
                let mut p = self.thread_params();
                p["threadId"] = json!(thread_id);
                // Full-history hydration is deprecated; the hub reads history from the
                // session file itself.
                p["excludeTurns"] = json!(true);
                ("thread/resume", p)
            }
        };
        self.awaiting = Some(OPEN);
        write_line(request(OPEN, method, params))
    }

    /// One stdout line to events. Malformed or unknown lines give none; nothing follows the
    /// reply's end.
    pub fn line(&mut self, line: &str) -> Vec<ProviderEvent> {
        if self.ended {
            return Vec::new();
        }
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return Vec::new();
        };
        let events = match (v.get("method").and_then(Value::as_str), v.get("id")) {
            (Some(method), Some(id)) => self.server_request(method, id, &v["params"]),
            (Some(method), None) => self.notification(method, &v["params"]),
            (None, Some(id)) => self.response(id, &v),
            _ => Vec::new(),
        };
        self.quiet.filter(events)
    }

    /// Developer instructions for the thread: the shared chat guide (T-121), plus the
    /// next-message suggestion instruction (T-101) when enabled. Called by `thread_params`.
    fn developer_instructions(suggest: bool) -> String {
        crate::chats::next_prompt::append_to_system_when(super::chat_guide::codex(), suggest)
    }

    /// The thread's options, the same on start and resume: the sandbox follows the mode, the
    /// hub never stops to ask (as T-108's `approval_policy="never"`), and credential-named
    /// variables stay out of the agent's commands.
    fn thread_params(&self) -> Value {
        let mut p = json!({
            "cwd": self.cwd,
            "sandbox": sandbox(self.mode),
            "approvalPolicy": "never",
            "config": { "shell_environment_policy.ignore_default_excludes": false },
            // Charts, file paths and questions (T-121), plus next-message suggestion when on (T-101).
            "developerInstructions": Self::developer_instructions(
                crate::chats::next_prompt::enabled(),
            ),
        });
        if let Some(m) = &self.model {
            p["model"] = json!(m);
        }
        // Named on the thread too: it outranks a profile in the owner's config and the
        // provider saved with a resumed thread.
        if self.relay {
            p["modelProvider"] = json!(ROUTER_PROVIDER);
        }
        p
    }

    /// The answer to one of the hub's requests.
    fn response(&mut self, id: &Value, v: &Value) -> Vec<ProviderEvent> {
        let steer_id = id
            .as_str()
            .and_then(|s| s.strip_prefix(STEER_PREFIX))
            .map(str::to_string);
        if let Some(err) = v.get("error") {
            let msg = err["message"].as_str().unwrap_or("unknown error");
            if let Some(sid) = steer_id {
                // Codex turned the steer down (a review or compaction turn, or the turn just
                // ended): the chat puts it back in its queue once the reply ends.
                self.forget_steer(&sid);
                return vec![ProviderEvent::Notice {
                    text: format!(
                        "Codex couldn't take a message into this turn ({}); it goes back to the queue when the reply ends.",
                        shorten(msg, 120)
                    ),
                }];
            }
            if id.as_u64() == Some(LOGIN) {
                return self.fail(
                    "Codex couldn't sign in with the saved OpenAI API key. Check it in Settings > Providers, or run `codex login`.".into(),
                );
            }
            if id.as_u64().is_some_and(|n| Some(n) == self.awaiting) || id.as_u64() == Some(TURN) {
                return self.fail(format!("Codex: {}", shorten(msg, 300)));
            }
            return Vec::new();
        }
        if steer_id.is_some() {
            return Vec::new(); // accepted; read once its user message comes back
        }
        let n = id.as_u64();
        if n.is_none() || n != self.awaiting {
            return Vec::new();
        }
        self.awaiting = None;
        let result = &v["result"];
        match n {
            Some(INITIALIZE) => {
                let ready = write(json!({ "jsonrpc": "2.0", "method": "initialized" }));
                if let Some(key) = self.api_key.take() {
                    // Not signed in to Codex: log in with the saved key first (in memory only,
                    // see `command`), then open the thread once that answers.
                    self.awaiting = Some(LOGIN);
                    let login = request(
                        LOGIN,
                        "account/login/start",
                        json!({ "type": "apiKey", "apiKey": key.expose() }),
                    );
                    return vec![ready, write_line(login)];
                }
                vec![ready, self.open_request()]
            }
            Some(LOGIN) => vec![self.open_request()],
            Some(OPEN) => self.opened(result),
            Some(TURN) => {
                // The turn runs; from here a steer can name it.
                let turn = result["turn"]["id"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                if let Some(state) = &self.steers
                    && !turn.is_empty()
                {
                    state.lock().unwrap_or_else(|e| e.into_inner()).turn = Some(turn);
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The thread is open: announce it, become steerable once the turn runs, send the turn.
    fn opened(&mut self, result: &Value) -> Vec<ProviderEvent> {
        self.thread = result["thread"]["id"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        if self.thread.is_empty() {
            return self.fail("Codex didn't open a conversation.".into());
        }
        let model = result["model"]
            .as_str()
            .map(str::to_string)
            .or_else(|| self.model.clone())
            .unwrap_or_default();
        self.model = Some(model.clone());
        let state = Arc::new(Mutex::new(SteerState::default()));
        STEERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.thread.clone(), Arc::clone(&state));
        self.steers = Some(state);
        let mut turn = json!({
            "threadId": self.thread,
            "input": [{ "type": "text", "text": self.prompt }],
        });
        if let Some(m) = &self.model {
            turn["model"] = json!(m);
        }
        if let Some(e) = self.effort {
            turn["effort"] = json!(super::openai::codex_effort(e));
        }
        // Without it Codex sends no reasoning at all unless the owner's config asks for summaries, so
        // the chat could never say "Thinking…" or show a thought (T-116). Costs nothing extra.
        turn["summary"] = json!("auto");
        self.awaiting = Some(TURN);
        vec![
            ProviderEvent::Started {
                model,
                session_id: self.thread.clone(),
            },
            write_line(request(TURN, "turn/start", turn)),
        ]
    }

    /// A request from Codex. Approvals are declined (the hub runs with `approvalPolicy:
    /// "never"`, so one is unexpected) and listed as refused; anything else gets an error, so
    /// Codex never waits on an answer.
    fn server_request(&mut self, method: &str, id: &Value, p: &Value) -> Vec<ProviderEvent> {
        match method {
            "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
                let (tool, detail) = if method.contains("commandExecution") {
                    (
                        "command",
                        shorten(p["command"].as_str().unwrap_or_default(), 80),
                    )
                } else {
                    (
                        "file_change",
                        shorten(p["reason"].as_str().unwrap_or_default(), 80),
                    )
                };
                vec![
                    write(
                        json!({ "jsonrpc": "2.0", "id": id, "result": { "decision": "decline" } }),
                    ),
                    ProviderEvent::Refused {
                        tool: tool.into(),
                        detail,
                    },
                ]
            }
            _ => vec![write(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": "Not supported by Central" },
            }))],
        }
    }

    /// A notification from Codex.
    fn notification(&mut self, method: &str, p: &Value) -> Vec<ProviderEvent> {
        // Only this run's thread (an app-server can host others); a subagent's own thread only
        // updates its row (T-129).
        if let Some(t) = p["threadId"].as_str()
            && !self.thread.is_empty()
            && t != self.thread
        {
            return self.subagent_notification(t, method, p);
        }
        match method {
            // Plan limits (T-114): stored for the Usage tab; no threadId, no chat event.
            "account/rateLimits/updated" => {
                if !self.relay {
                    crate::usage::quota::note_codex_rate_limits(&p["rateLimits"]);
                }
                Vec::new()
            }
            "turn/started" => {
                self.turn_started = true;
                if let (Some(state), Some(turn)) = (&self.steers, p["turn"]["id"].as_str()) {
                    state.lock().unwrap_or_else(|e| e.into_inner()).turn = Some(turn.to_string());
                }
                vec![ProviderEvent::ThinkingStarted]
            }
            "item/agentMessage/delta" => {
                let d = p["delta"].as_str().unwrap_or_default();
                let item_id = p["itemId"].as_str();
                let question = item_id.is_some_and(|i| self.question_items.contains(i));
                if d.is_empty() || question {
                    return Vec::new();
                }
                if let Some(id) = item_id
                    && let Some((_, buf)) = self.pending_async.iter_mut().find(|(pid, _)| pid == id)
                {
                    buf.push_str(d);
                    return Vec::new();
                }
                self.text.push_str(d);
                vec![ProviderEvent::TextDelta { text: d.into() }]
            }
            "item/reasoning/summaryTextDelta" | "item/reasoning/textDelta" => {
                let d = p["delta"].as_str().unwrap_or_default();
                if d.is_empty() {
                    return Vec::new();
                }
                vec![ProviderEvent::ThinkingDelta { text: d.into() }]
            }
            // Its summary text comes later, or not at all for a short thought (T-116).
            "item/started" if p["item"]["type"] == "reasoning" => {
                vec![ProviderEvent::ThinkingStarted]
            }
            "item/started" => {
                if is_step(&p["item"]) {
                    self.quiet
                        .step_started(p["item"]["id"].as_str().unwrap_or_default());
                }
                self.item(&p["item"], false)
            }
            // The last running step ended: Codex works out its next one (`QuietThinking`).
            "item/completed" => {
                let mut out = self.item(&p["item"], true);
                if is_step(&p["item"]) {
                    out.extend(
                        self.quiet
                            .step_ended(p["item"]["id"].as_str().unwrap_or_default()),
                    );
                }
                out
            }
            "turn/plan/updated" => self.plan(&p["plan"]),
            "thread/tokenUsage/updated" => {
                let t = &p["tokenUsage"]["total"];
                let get = |k: &str| t[k].as_u64().unwrap_or(0);
                let now = (
                    get("inputTokens"),
                    get("cachedInputTokens"),
                    get("outputTokens"),
                );
                if !self.turn_started {
                    // Restated on resume before the turn: the thread's total so far.
                    self.baseline = (
                        self.baseline.0.max(now.0),
                        self.baseline.1.max(now.1),
                        self.baseline.2.max(now.2),
                    );
                }
                self.total = Some(now);
                // Reported as it grows, so a turn stopped halfway still counts what it used and
                // a token budget can stop it (T-130).
                if self.turn_started {
                    self.turn_usage().into_iter().collect()
                } else {
                    Vec::new()
                }
            }
            "turn/completed" => self.completed(&p["turn"]),
            _ => Vec::new(),
        }
    }

    /// One item of the turn: a steered message coming back, a tool step, or an async question.
    /// `completed` distinguishes `item/completed` from `item/started` so async messages without
    /// questions flush buffered deltas only once it is clear no question card replaces them.
    fn item(&mut self, item: &Value, completed: bool) -> Vec<ProviderEvent> {
        let id = item["id"].as_str().unwrap_or_default().to_string();
        match item["type"].as_str() {
            Some("userMessage") => {
                // A steer the hub sent comes back with its id: Codex has taken it.
                let Some(client) = item["clientId"].as_str() else {
                    return Vec::new();
                };
                let Some(state) = &self.steers else {
                    return Vec::new();
                };
                let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
                match s.unread.iter().position(|u| u == client) {
                    Some(at) => {
                        s.unread.remove(at);
                        vec![ProviderEvent::SteerRead {
                            id: client.to_string(),
                        }]
                    }
                    None => Vec::new(),
                }
            }
            Some("commandExecution") => {
                let detail =
                    super::clip(&unwrap_shell(item["command"].as_str().unwrap_or_default()));
                if item["status"] == "declined" {
                    return vec![ProviderEvent::Refused {
                        tool: "command".into(),
                        detail,
                    }];
                }
                self.tool_once(id, "command", detail)
            }
            Some("fileChange") => {
                let changes = item["changes"].as_array().map_or(&[][..], |c| c.as_slice());
                let mut detail = shorten(
                    changes
                        .first()
                        .and_then(|c| c["path"].as_str())
                        .unwrap_or_default(),
                    80,
                );
                if changes.len() > 1 {
                    detail.push_str(&format!(" +{} more", changes.len() - 1));
                }
                self.tool_once(id, "file_change", detail)
            }
            Some("mcpToolCall") => {
                let tool = item["tool"]
                    .as_str()
                    .or_else(|| item["server"].as_str())
                    .unwrap_or("mcp")
                    .to_string();
                let detail = tool_detail(&item["arguments"]);
                self.tool_once(id, &tool, detail)
            }
            // A question asked with `request_user_input_async` (T-121): an async agent message
            // whose `questions` the chat draws as a question card, the same block a plain model
            // writes. Its text repeats the question as a list, so only the block is shown; deltas
            // stay buffered until completion in case `questions` arrive on `item/completed`.
            Some("agentMessage") if item["delivery"] == "async" => {
                let buffered = if completed && !id.is_empty() {
                    self.pending_async
                        .iter()
                        .position(|(pid, _)| pid == &id)
                        .map(|idx| self.pending_async.remove(idx).1)
                } else {
                    None
                };
                let questions = super::chat_guide::codex_questions(item);
                if !questions.is_empty() {
                    if !id.is_empty() {
                        self.question_items.insert(id.clone());
                        self.pending_async.retain(|(pid, _)| pid != &id);
                        if !self.seen_tools.insert(id) {
                            return Vec::new();
                        }
                    }
                    let block = super::chat_guide::question_block(&questions);
                    self.text.push_str(&block);
                    return vec![ProviderEvent::TextDelta { text: block }];
                }
                if !completed {
                    if !id.is_empty() && !self.pending_async.iter().any(|(pid, _)| pid == &id) {
                        self.pending_async.push((id, String::new()));
                    }
                    return Vec::new();
                }
                match buffered.filter(|b| !b.is_empty()) {
                    Some(text) => {
                        self.text.push_str(&text);
                        vec![ProviderEvent::TextDelta { text }]
                    }
                    None => Vec::new(),
                }
            }
            Some("agentMessage") if completed && !id.is_empty() => {
                // Flush if `item/completed` omits `delivery: "async"` after `item/started` set it.
                if let Some(idx) = self.pending_async.iter().position(|(pid, _)| pid == &id) {
                    let text = self.pending_async.remove(idx).1;
                    if !text.is_empty() {
                        self.text.push_str(&text);
                        return vec![ProviderEvent::TextDelta { text }];
                    }
                }
                Vec::new()
            }
            Some("webSearch") => {
                let detail = shorten(item["query"].as_str().unwrap_or_default(), 80);
                self.tool_once(id, "web_search", detail)
            }
            Some("subAgentActivity") => self.subagent_activity(item),
            Some("collabAgentToolCall") => self.collab_call(item),
            _ => Vec::new(),
        }
    }

    /// A `subAgentActivity` item (multi-agent v2, probe 2026-12-20): `started` when a subagent
    /// is spawned (its thread, path `/root/<name>` and model), `interacted` when it gets new
    /// input, `completed` or `interrupted` when it ends. Called by `item` (T-129).
    fn subagent_activity(&mut self, item: &Value) -> Vec<ProviderEvent> {
        let Some(thread) = item["agentThreadId"].as_str().filter(|t| !t.is_empty()) else {
            return Vec::new();
        };
        let status = match item["kind"].as_str() {
            Some("started" | "interacted") => "running",
            Some("completed") => "done",
            Some("interrupted") => "failed",
            _ => return Vec::new(),
        };
        let name = item["agentPath"]
            .as_str()
            .and_then(|p| p.rsplit('/').find(|s| !s.is_empty()))
            .unwrap_or("Subagent")
            .replace('_', " ");
        let mut out = self.ensure_subagent(thread, &name, item["model"].as_str());
        // A finished or interrupted subagent that gets new input works again, once per item.
        let item_id = item["id"].as_str().unwrap_or_default().to_string();
        if item["kind"] == "interacted"
            && !self.reopened.contains(&item_id)
            && let Some(s) = self
                .subagents
                .iter_mut()
                .find(|s| s.id == thread && (s.status == "done" || s.status == "failed"))
        {
            self.reopened.insert(item_id);
            s.status = "running".into();
            s.activity.clear();
            out.push(ProviderEvent::Subagent(s.clone()));
            return out;
        }
        out.extend(self.change_subagent(thread, |s| s.status = status.into()));
        out
    }

    /// A `collabAgentToolCall` item (multi-agent v1): `spawnAgent` names the new agents in
    /// `receiverThreadIds` and carries their prompt; every call may report `agentsStates`,
    /// which update the rows. Called by `item` (T-129).
    fn collab_call(&mut self, item: &Value) -> Vec<ProviderEvent> {
        let mut out = Vec::new();
        if item["tool"] == "spawnAgent" {
            let prompt = item["prompt"].as_str().unwrap_or("Subagent").trim();
            let first = prompt.lines().next().unwrap_or(prompt);
            for t in item["receiverThreadIds"].as_array().into_iter().flatten() {
                if let Some(t) = t.as_str().filter(|t| !t.is_empty()) {
                    out.extend(self.ensure_subagent(t, first, item["model"].as_str()));
                }
            }
        }
        for (t, state) in item["agentsStates"].as_object().into_iter().flatten() {
            let status = match state["status"].as_str() {
                // Rows start as spawning; a state never moves one back to it.
                Some("running") => "running",
                Some("completed") => "done",
                Some("interrupted" | "errored" | "shutdown" | "notFound") => "failed",
                _ => continue,
            };
            out.extend(self.change_subagent(t, |s| s.status = status.into()));
        }
        out
    }

    /// Adds the subagent on thread `thread` if it is new and reports it as "spawning"; for one
    /// already listed, only fills in a model it lacked. Called by `subagent_activity` and `collab_call`.
    fn ensure_subagent(
        &mut self,
        thread: &str,
        description: &str,
        model: Option<&str>,
    ) -> Vec<ProviderEvent> {
        if let Some(s) = self.subagents.iter_mut().find(|s| s.id == thread) {
            // A row first seen without a model (a reused agent's `interacted`) takes it later.
            return match model.filter(|m| !m.is_empty() && s.agent_type == "subagent") {
                Some(m) => {
                    s.agent_type = m.to_string();
                    vec![ProviderEvent::Subagent(s.clone())]
                }
                None => Vec::new(),
            };
        }
        let description = if description.trim().is_empty() {
            "Subagent"
        } else {
            description.trim()
        };
        let sub = Subagent {
            hub: None,
            id: thread.to_string(),
            agent_type: model.filter(|m| !m.is_empty()).unwrap_or("subagent").into(),
            description: shorten(description, 80),
            status: "spawning".into(),
            started_ms: now_ms(),
            activity: String::new(),
            background: false,
        };
        self.subagents.push(sub.clone());
        vec![ProviderEvent::Subagent(sub)]
    }

    /// Applies `change` to the subagent on thread `id` and reports it if it changed. One that
    /// ended stays ended, so a late or repeated item can't reopen it.
    fn change_subagent(
        &mut self,
        id: &str,
        change: impl FnOnce(&mut Subagent),
    ) -> Vec<ProviderEvent> {
        let Some(sub) = self.subagents.iter_mut().find(|s| s.id == id) else {
            return Vec::new();
        };
        if matches!(sub.status.as_str(), "done" | "failed") {
            return Vec::new();
        }
        let before = sub.clone();
        change(sub);
        if *sub == before {
            Vec::new()
        } else {
            vec![ProviderEvent::Subagent(sub.clone())]
        }
    }

    /// A notification on another thread: for a subagent this run spawned, its turn starting
    /// makes it "running" and each tool step it starts becomes its activity. Everything else
    /// (its text, other threads) is dropped. Called by `notification` (T-129).
    fn subagent_notification(
        &mut self,
        thread: &str,
        method: &str,
        p: &Value,
    ) -> Vec<ProviderEvent> {
        match method {
            "turn/started" => self.change_subagent(thread, |s| s.status = "running".into()),
            "item/started" => {
                let item = &p["item"];
                let activity = match item["type"].as_str() {
                    Some("commandExecution") => {
                        super::clip(&unwrap_shell(item["command"].as_str().unwrap_or_default()))
                    }
                    Some("fileChange") => item["changes"][0]["path"]
                        .as_str()
                        .map(|p| format!("Edit {}", shorten(p, 70)))
                        .unwrap_or_default(),
                    Some("mcpToolCall") => item["tool"].as_str().unwrap_or("mcp").to_string(),
                    Some("webSearch") => format!(
                        "Search {}",
                        shorten(item["query"].as_str().unwrap_or_default(), 70)
                    ),
                    _ => return Vec::new(),
                };
                if activity.is_empty() {
                    return Vec::new();
                }
                self.change_subagent(thread, |s| {
                    s.status = "running".into();
                    s.activity = activity;
                })
            }
            _ => Vec::new(),
        }
    }

    /// A tool step, shown once though Codex reports it on start and on completion.
    fn tool_once(&mut self, id: String, tool: &str, detail: String) -> Vec<ProviderEvent> {
        if !id.is_empty() && !self.seen_tools.insert(id) {
            return Vec::new();
        }
        vec![ProviderEvent::ToolUse {
            tool: tool.into(),
            detail,
        }]
    }

    /// Codex's plan as the chat's task list, reported only when it changes.
    fn plan(&mut self, plan: &Value) -> Vec<ProviderEvent> {
        let tasks: Vec<PlanTask> = plan
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, s)| PlanTask {
                id: (i + 1).to_string(),
                subject: s["step"].as_str().unwrap_or_default().to_string(),
                status: match s["status"].as_str() {
                    Some("completed") => "completed",
                    Some("inProgress") => "in_progress",
                    _ => "pending",
                }
                .into(),
            })
            .collect();
        if tasks == self.tasks {
            return Vec::new();
        }
        self.tasks = tasks.clone();
        vec![ProviderEvent::Tasks { tasks }]
    }

    /// This turn's usage so far: the running total minus the total before it, with cached input
    /// taken out of input as the ledger counts it (T-109).
    fn turn_usage(&self) -> Option<ProviderEvent> {
        let now = self.total?;
        let input = now.0.saturating_sub(self.baseline.0);
        let cached = now.1.saturating_sub(self.baseline.1);
        Some(ProviderEvent::Usage(Usage {
            input_tokens: input.saturating_sub(cached),
            output_tokens: now.2.saturating_sub(self.baseline.2),
            cache_read_tokens: cached,
            cache_write_tokens: 0,
        }))
    }

    /// The turn ended: its own final usage, then the end event.
    fn completed(&mut self, turn: &Value) -> Vec<ProviderEvent> {
        let mut out = Vec::new();
        // The app-server exits with the turn, so a subagent still running ends with it (T-129).
        for s in self
            .subagents
            .iter_mut()
            .filter(|s| s.status == "spawning" || s.status == "running")
        {
            s.status = "failed".into();
            s.activity = "stopped when the reply ended".into();
            out.push(ProviderEvent::Subagent(s.clone()));
        }
        for (_, text) in std::mem::take(&mut self.pending_async) {
            if !text.is_empty() {
                self.text.push_str(&text);
                out.push(ProviderEvent::TextDelta { text });
            }
        }
        out.extend(self.turn_usage());
        self.ended = true;
        self.close();
        out.push(match turn["status"].as_str() {
            Some("interrupted") => ProviderEvent::Cancelled,
            Some("failed") => ProviderEvent::Failed {
                error: shorten(
                    turn["error"]["message"]
                        .as_str()
                        .unwrap_or("Codex turn failed"),
                    300,
                ),
            },
            _ => ProviderEvent::Done {
                response: self.text.trim().to_string(),
            },
        });
        out
    }

    /// A steer Codex turned down: no longer waiting for it to be read.
    fn forget_steer(&mut self, id: &str) {
        if let Some(state) = &self.steers {
            state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unread
                .retain(|u| u != id);
        }
    }

    fn fail(&mut self, error: String) -> Vec<ProviderEvent> {
        self.ended = true;
        self.close();
        vec![ProviderEvent::Failed { error }]
    }

    /// The reply is over: no more steers, and the registry forgets this thread's entry (only
    /// if it is still this run's, so a newer run's entry for the same thread stays).
    fn close(&mut self) {
        let Some(state) = self.steers.take() else {
            return;
        };
        state.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        let mut reg = STEERS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(map) = reg.as_mut()
            && map
                .get(&self.thread)
                .is_some_and(|s| Arc::ptr_eq(s, &state))
        {
            map.remove(&self.thread);
        }
    }
}

impl Drop for Parser {
    /// A run that ends without a reply end (stopped, killed) still leaves no steer target.
    fn drop(&mut self) {
        self.close();
    }
}

fn write(v: Value) -> ProviderEvent {
    write_line(v.to_string())
}

fn write_line(line: String) -> ProviderEvent {
    ProviderEvent::Write { line }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// The lines the parser asked to write, as JSON.
    fn writes(events: &[ProviderEvent]) -> Vec<Value> {
        events
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::Write { line } => serde_json::from_str(line).ok(),
                _ => None,
            })
            .collect()
    }

    /// The events the chat sees (no writes).
    fn shown(events: Vec<ProviderEvent>) -> Vec<ProviderEvent> {
        events
            .into_iter()
            .filter(|e| !matches!(e, ProviderEvent::Write { .. }))
            .collect()
    }

    const INIT_OK: &str =
        r#"{"id":1,"result":{"userAgent":"central-hub/0.177.4","codexHome":"C:\\h\\.codex"}}"#;

    /// A parser past the handshake, with `thread` open and turn `turn` running.
    fn running(open: Open, thread: &str, turn: &str, mode: PermissionMode) -> Parser {
        let mut p = Parser::new(
            open,
            Path::new("C:\\w"),
            Some("gpt-6-luna".into()),
            Some(Effort::Low),
            mode,
            (0, 0, 0),
            "hi",
        );
        p.line(INIT_OK);
        p.line(&format!(
            r#"{{"id":2,"result":{{"thread":{{"id":"{thread}"}},"model":"gpt-6-luna","sandbox":{{"type":"readOnly"}}}}}}"#
        ));
        p.line(&format!(
            r#"{{"id":3,"result":{{"turn":{{"id":"{turn}","status":"inProgress"}}}}}}"#
        ));
        p
    }

    #[test]
    fn the_command_runs_app_server_and_starts_with_initialize() {
        let cmd = command(
            CodexProgram {
                program: "node".into(),
                prefix: vec!["codex.js".into()],
            },
            "C:\\w".into(),
            false,
        );
        assert_eq!(cmd.args, vec!["codex.js", "app-server"]);
        let first: Value = serde_json::from_slice(cmd.stdin.trim_ascii()).unwrap();
        assert_eq!(first["method"], "initialize");
        assert_eq!(first["params"]["clientInfo"]["name"], "central-hub");
    }

    #[test]
    fn without_a_codex_login_the_saved_key_signs_in_first_and_is_kept_in_memory() {
        let cmd = command(
            CodexProgram {
                program: "codex".into(),
                prefix: Vec::new(),
            },
            "C:\\w".into(),
            true,
        );
        assert_eq!(
            cmd.args,
            vec![
                "app-server",
                "-c",
                "cli_auth_credentials_store=\"ephemeral\""
            ]
        );
        assert!(cmd.env.is_empty(), "the key never goes in the environment");
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("m".into()),
            None,
            PermissionMode::Ask,
            (0, 0, 0),
            "hi",
        )
        .with_api_key(crate::providers::credentials::SecretString::new(
            "sk-test-0000",
        ));
        let w = writes(&p.line(INIT_OK));
        assert_eq!(w[0]["method"], "initialized");
        assert_eq!(w[1]["method"], "account/login/start");
        assert_eq!(w[1]["params"]["type"], "apiKey");
        assert_eq!(w[1]["params"]["apiKey"], "sk-test-0000");
        assert_eq!(w.len(), 2, "the thread waits for the login");
        assert!(p.api_key.is_none(), "dropped once handed over");
        // Signed in: the thread opens.
        assert_eq!(
            writes(&p.line(r#"{"id":4,"result":{"type":"apiKey"}}"#))[0]["method"],
            "thread/start"
        );
        // A refused key fails the reply without echoing the key.
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            None,
            None,
            PermissionMode::Ask,
            (0, 0, 0),
            "hi",
        )
        .with_api_key(crate::providers::credentials::SecretString::new(
            "sk-test-0000",
        ));
        p.line(INIT_OK);
        let ev =
            p.line(r#"{"id":4,"error":{"code":-32600,"message":"invalid api key sk-test-0000"}}"#);
        assert!(
            matches!(&ev[..], [ProviderEvent::Failed { error }] if !error.contains("sk-test") && error.contains("Settings > Providers"))
        );
    }

    #[test]
    fn a_new_chat_starts_a_saved_thread_then_runs_the_turn() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("gpt-6-luna".into()),
            Some(Effort::Max),
            PermissionMode::Ask,
            (0, 0, 0),
            "Reply OK.",
        );
        let w = writes(&p.line(INIT_OK));
        assert_eq!(w[0]["method"], "initialized");
        assert!(w[0].get("id").is_none(), "a notification");
        let start = &w[1];
        assert_eq!(start["method"], "thread/start");
        assert_eq!(start["params"]["sandbox"], "read-only");
        assert_eq!(start["params"]["approvalPolicy"], "never");
        assert_eq!(start["params"]["model"], "gpt-6-luna");
        assert_eq!(
            start["params"]["config"]["shell_environment_policy.ignore_default_excludes"],
            false
        );
        assert!(
            start["params"].get("ephemeral").is_none(),
            "saved, so the T-108 list finds it"
        );
        let ev = p.line(r#"{"id":2,"result":{"thread":{"id":"t-new-1","sessionId":"t-new-1"},"model":"gpt-6-luna","reasoningEffort":null}}"#);
        assert_eq!(
            shown(ev.clone()),
            vec![ProviderEvent::Started {
                model: "gpt-6-luna".into(),
                session_id: "t-new-1".into()
            }]
        );
        let turn = &writes(&ev)[0];
        assert_eq!(turn["method"], "turn/start");
        assert_eq!(turn["params"]["threadId"], "t-new-1");
        assert_eq!(turn["params"]["input"][0]["text"], "Reply OK.");
        assert_eq!(turn["params"]["effort"], "xhigh", "max is sent as xhigh");
        assert_eq!(
            turn["params"]["summary"], "auto",
            "asks for reasoning summaries (T-116)"
        );
    }

    fn program() -> CodexProgram {
        CodexProgram {
            program: PathBuf::from("node.exe"),
            prefix: vec!["codex.js".into()],
        }
    }

    #[test]
    fn the_relay_command_sets_the_provider_and_keeps_the_token_out_of_the_args() {
        let cmd = relay_command(
            program(),
            PathBuf::from("C:\\w"),
            "http://127.0.0.1:5000",
            "tok-123".into(),
        );
        let args: Vec<String> = cmd
            .args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            [
                "codex.js",
                "app-server",
                "-c",
                "cli_auth_credentials_store=\"ephemeral\"",
                "-c",
                "model_provider=\"central\"",
                "-c",
                "model_providers.central.name=\"Central\"",
                "-c",
                "model_providers.central.base_url=\"http://127.0.0.1:5000/v1\"",
                "-c",
                "model_providers.central.env_key=\"CENTRAL_ROUTER_TOKEN\"",
                "-c",
                "model_providers.central.wire_api=\"responses\"",
            ]
        );
        assert_eq!(
            cmd.env,
            [(ROUTER_TOKEN_ENV.to_string(), "tok-123".to_string())]
        );
        for k in ["OPENAI_API_KEY", "OPENAI_BASE_URL", "CODEX_API_KEY"] {
            assert!(cmd.env_remove.contains(&k), "{k}");
        }
        assert!(!String::from_utf8_lossy(&cmd.stdin).contains("tok-123"));
        // Codex's default shell excludes drop names holding TOKEN.
        assert!(ROUTER_TOKEN_ENV.contains("TOKEN"));
        // A plain chat's command is as before.
        let plain = command(program(), PathBuf::from("C:\\w"), false);
        assert_eq!(plain.args, ["codex.js", "app-server"]);
        assert!(plain.env.is_empty() && plain.env_remove.is_empty());
    }

    #[test]
    fn only_a_relay_run_names_the_provider_on_its_thread() {
        let parser = |open| {
            Parser::new(
                open,
                Path::new("C:\\w"),
                Some("groq/llama".into()),
                None,
                PermissionMode::Ask,
                (0, 0, 0),
                "hi",
            )
        };
        for open in [
            Open::New,
            Open::Resume {
                thread_id: "t-1".into(),
            },
        ] {
            let w = writes(&parser(open.clone()).through_relay().line(INIT_OK));
            assert_eq!(w.len(), 2, "no sign-in step");
            assert_eq!(w[1]["params"]["modelProvider"], "central");
            assert_eq!(
                w[1]["params"]["config"]["shell_environment_policy.ignore_default_excludes"],
                false
            );
            let w = writes(&parser(open).line(INIT_OK));
            assert!(w[1]["params"].get("modelProvider").is_none());
        }
    }

    #[test]
    fn a_command_is_named_without_the_shell_around_it() {
        assert_eq!(
            unwrap_shell(
                r#""C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe" -Command 'ping -n 4 127.0.0.1'"#
            ),
            "ping -n 4 127.0.0.1"
        );
        assert_eq!(unwrap_shell("bash -lc 'npm test'"), "npm test");
        assert_eq!(unwrap_shell("npm test"), "npm test");
        // A wrapper named inside a command is part of the command.
        assert_eq!(unwrap_shell("echo cmd.exe /c x"), "echo cmd.exe /c x");
        // Two quoted strings stay as they are; PowerShell's '' is a quote.
        assert_eq!(
            unwrap_shell(r#"powershell.exe -Command 'a'; Write-Host 'b'"#),
            "'a'; Write-Host 'b'"
        );
        assert_eq!(unwrap_shell(r#"pwsh.exe -Command 'it''s'"#), "it's");
        // Cut before its closing quote.
        assert_eq!(
            unwrap_shell(r#"powershell.exe -Command 'Get-Item a.md | Sel…"#),
            "Get-Item a.md | Sel…"
        );
    }

    #[test]
    fn a_reply_resumes_streams_and_counts_only_its_own_tokens() {
        let mut p = Parser::new(
            Open::Resume {
                thread_id: "t-res-1".into(),
            },
            Path::new("C:\\w"),
            None,
            None,
            PermissionMode::AcceptEdits,
            (0, 0, 0),
            "again",
        );
        let resume = &writes(&p.line(INIT_OK))[1];
        assert_eq!(resume["method"], "thread/resume");
        assert_eq!(resume["params"]["threadId"], "t-res-1");
        assert_eq!(resume["params"]["sandbox"], "workspace-write");
        assert_eq!(resume["params"]["excludeTurns"], true);
        assert!(
            resume["params"].get("model").is_none(),
            "keeps the thread's model"
        );
        p.line(r#"{"id":2,"result":{"thread":{"id":"t-res-1"},"model":"gpt-6-luna"}}"#);
        // Real lines (codex 0.177.4): on resume the server restates the thread's total first.
        p.line(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t-res-1","turnId":"x","tokenUsage":{"total":{"totalTokens":13248,"inputTokens":13241,"cachedInputTokens":11008,"outputTokens":7,"reasoningOutputTokens":0},"last":{"totalTokens":13248,"inputTokens":13241,"cachedInputTokens":11008,"outputTokens":7,"reasoningOutputTokens":0}}}}"#);
        p.line(r#"{"id":3,"result":{"turn":{"id":"turn-1","status":"inProgress"}}}"#);
        // Codex works out its first step from the turn's start, so the chat says "thinking" (T-116).
        assert_eq!(
            p.line(
                r#"{"method":"turn/started","params":{"threadId":"t-res-1","turn":{"id":"turn-1"}}}"#,
            ),
            vec![ProviderEvent::ThinkingStarted]
        );
        // A reasoning item in the same gap doesn't open a second thought; its end says nothing.
        assert!(p
            .line(r#"{"method":"item/started","params":{"threadId":"t-res-1","item":{"type":"reasoning","id":"r1","summary":[],"content":[]}}}"#)
            .is_empty());
        assert!(p
            .line(r#"{"method":"item/completed","params":{"threadId":"t-res-1","item":{"type":"reasoning","id":"r1","summary":["thinking"],"content":[]}}}"#)
            .is_empty());
        assert_eq!(
            p.line(r#"{"method":"item/reasoning/summaryTextDelta","params":{"threadId":"t-res-1","delta":"thinking"}}"#),
            vec![ProviderEvent::ThinkingDelta {
                text: "thinking".into()
            }]
        );
        assert_eq!(
            p.line(r#"{"method":"item/started","params":{"threadId":"t-res-1","item":{"type":"commandExecution","id":"c1","command":"ping -n 6 127.0.0.1","status":"inProgress"}}}"#),
            vec![ProviderEvent::ToolUse {
                tool: "command".into(),
                detail: "ping -n 6 127.0.0.1".into()
            }]
        );
        assert_eq!(
            p.line(r#"{"method":"item/completed","params":{"threadId":"t-res-1","item":{"type":"commandExecution","id":"c1","command":"ping -n 6 127.0.0.1","status":"completed"}}}"#),
            vec![ProviderEvent::ThinkingStarted],
            "a step shows once; after it Codex thinks about its next one"
        );
        // Two steps at once: "thinking" only once the last one ends; a compaction item says nothing.
        p.line(r#"{"method":"item/started","params":{"threadId":"t-res-1","item":{"type":"commandExecution","id":"c2","command":"a","status":"inProgress"}}}"#);
        p.line(r#"{"method":"item/started","params":{"threadId":"t-res-1","item":{"type":"commandExecution","id":"c3","command":"b","status":"inProgress"}}}"#);
        assert!(p
            .line(r#"{"method":"item/completed","params":{"threadId":"t-res-1","item":{"type":"commandExecution","id":"c2","command":"a","status":"completed"}}}"#)
            .is_empty());
        assert!(p
            .line(r#"{"method":"item/completed","params":{"threadId":"t-res-1","item":{"type":"contextCompaction","id":"x1"}}}"#)
            .is_empty());
        assert_eq!(
            p.line(r#"{"method":"item/completed","params":{"threadId":"t-res-1","item":{"type":"commandExecution","id":"c3","command":"b","status":"completed"}}}"#),
            vec![ProviderEvent::ThinkingStarted]
        );
        // A reasoning item right after doesn't open a second thought.
        assert!(p
            .line(r#"{"method":"item/started","params":{"threadId":"t-res-1","item":{"type":"reasoning","id":"r2","summary":[],"content":[]}}}"#)
            .is_empty());
        assert_eq!(
            p.line(r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-res-1","itemId":"m1","delta":"APPOK"}}"#),
            vec![ProviderEvent::TextDelta {
                text: "APPOK".into()
            }]
        );
        assert!(matches!(
            &p.line(r#"{"method":"turn/plan/updated","params":{"threadId":"t-res-1","plan":[{"step":"a","status":"completed"},{"step":"b","status":"inProgress"}]}}"#)[..],
            [ProviderEvent::Tasks { tasks }] if tasks[1].status == "in_progress"
        ));
        p.line(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t-res-1","turnId":"turn-1","tokenUsage":{"total":{"totalTokens":26876,"inputTokens":26862,"cachedInputTokens":24246,"outputTokens":14,"reasoningOutputTokens":0},"last":{"totalTokens":13628,"inputTokens":13621,"cachedInputTokens":13238,"outputTokens":7,"reasoningOutputTokens":0}}}}"#);
        let end = p.line(r#"{"method":"turn/completed","params":{"threadId":"t-res-1","turn":{"id":"turn-1","status":"completed"}}}"#);
        assert_eq!(
            end,
            vec![
                // 26862 - 13241 = 13621 input, of which 24246 - 11008 = 13238 cached.
                ProviderEvent::Usage(Usage {
                    input_tokens: 383,
                    output_tokens: 7,
                    cache_read_tokens: 13238,
                    cache_write_tokens: 0,
                }),
                ProviderEvent::Done {
                    response: "APPOK".into()
                },
            ]
        );
        assert!(
            p.line(r#"{"method":"item/agentMessage/delta","params":{"delta":"late"}}"#)
                .is_empty()
        );
    }

    #[test]
    fn the_session_file_baseline_counts_when_the_server_restates_nothing() {
        let mut p = Parser::new(
            Open::Resume {
                thread_id: "t-base-1".into(),
            },
            Path::new("C:\\w"),
            None,
            None,
            PermissionMode::Ask,
            (1000, 800, 50),
            "x",
        );
        p.line(INIT_OK);
        p.line(r#"{"id":2,"result":{"thread":{"id":"t-base-1"},"model":"m"}}"#);
        p.line(r#"{"method":"turn/started","params":{"threadId":"t-base-1","turn":{"id":"u"}}}"#);
        // Counted while the turn runs, so one that is stopped before it ends isn't free.
        let live = p.line(r#"{"method":"thread/tokenUsage/updated","params":{"threadId":"t-base-1","tokenUsage":{"total":{"inputTokens":1500,"cachedInputTokens":1200,"outputTokens":60}}}}"#);
        let end = p.line(r#"{"method":"turn/completed","params":{"threadId":"t-base-1","turn":{"id":"u","status":"completed"}}}"#);
        assert_eq!(
            end[0],
            ProviderEvent::Usage(Usage {
                input_tokens: 100,
                output_tokens: 10,
                cache_read_tokens: 400,
                cache_write_tokens: 0
            })
        );
        assert_eq!(live[..], end[..1]);
    }

    #[test]
    fn a_steer_names_the_running_turn_and_is_read_when_its_message_comes_back() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("m".into()),
            None,
            PermissionMode::Ask,
            (0, 0, 0),
            "hi",
        );
        p.line(INIT_OK);
        p.line(r#"{"id":2,"result":{"thread":{"id":"t-steer-1"},"model":"m"}}"#);
        // Before the turn's id is known there is nothing to steer.
        assert!(!steer("t-steer-1", "u-0", "early", |_| Ok(())));
        p.line(r#"{"id":3,"result":{"turn":{"id":"turn-9","status":"inProgress"}}}"#);
        let mut sent = String::new();
        assert!(steer("t-steer-1", "u-1", "skip the tests", |l| {
            sent = l.to_string();
            Ok(())
        }));
        let line: Value = serde_json::from_str(&sent).unwrap();
        assert_eq!(line["method"], "turn/steer");
        assert_eq!(line["id"], "hub-steer-u-1");
        assert_eq!(line["params"]["expectedTurnId"], "turn-9");
        assert_eq!(line["params"]["clientUserMessageId"], "u-1");
        assert_eq!(line["params"]["input"][0]["text"], "skip the tests");
        assert!(
            p.line(r#"{"id":"hub-steer-u-1","result":{"turnId":"turn-9"}}"#)
                .is_empty()
        );
        // The owner's own prompt comes back without a client id: not a steer.
        assert!(p.line(r#"{"method":"item/completed","params":{"threadId":"t-steer-1","item":{"type":"userMessage","id":"x","clientId":null,"content":[]}}}"#).is_empty());
        assert_eq!(
            p.line(r#"{"method":"item/completed","params":{"threadId":"t-steer-1","item":{"type":"userMessage","id":"y","clientId":"u-1","content":[{"type":"text","text":"skip the tests"}]}}}"#),
            vec![ProviderEvent::SteerRead { id: "u-1".into() }]
        );
        // Once the turn has ended, no more steers.
        p.line(r#"{"method":"turn/completed","params":{"threadId":"t-steer-1","turn":{"id":"turn-9","status":"completed"}}}"#);
        assert!(!steer("t-steer-1", "u-2", "late", |_| Ok(())));
    }

    #[test]
    fn a_refused_or_unwritten_steer_is_not_waited_for() {
        let mut p = running(Open::New, "t-steer-2", "turn-1", PermissionMode::Ask);
        assert!(!steer("t-steer-2", "u-w", "x", |_| Err(
            std::io::Error::other("pipe")
        )));
        assert!(steer("t-steer-2", "u-r", "x", |_| Ok(())));
        let ev = p.line(
            r#"{"id":"hub-steer-u-r","error":{"code":-32600,"message":"turn cannot be steered"}}"#,
        );
        assert!(
            matches!(&ev[..], [ProviderEvent::Notice { text }] if text.contains("turn cannot be steered"))
        );
        // It is no longer waited for, so a message with its id isn't read.
        assert!(p.line(r#"{"method":"item/completed","params":{"threadId":"t-steer-2","item":{"type":"userMessage","clientId":"u-r"}}}"#).is_empty());
    }

    #[test]
    fn an_async_question_becomes_one_question_block_without_its_list_text() {
        let mut p = running(Open::New, "t-q-1", "turn-1", PermissionMode::Ask);
        let item = r#"{"type":"agentMessage","id":"call_1","text":"Which?\n- Bar\n- Line","delivery":"async","questions":[{"title":"Which?","options":["Bar","Line"]}]}"#;
        let ev = p.line(&format!(
            r#"{{"method":"item/started","params":{{"threadId":"t-q-1","item":{item}}}}}"#
        ));
        let text: String = ev
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert!(text.contains("```question\n{\"questions\":[{\"question\":\"Which?\",\"options\":[\"Bar\",\"Line\"]}]}\n```"));
        // Its streamed list text and its completion add nothing more.
        assert!(p.line(r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-q-1","itemId":"call_1","delta":"Which?"}}"#).is_empty());
        assert!(
            p.line(&format!(
                r#"{{"method":"item/completed","params":{{"threadId":"t-q-1","item":{item}}}}}"#
            ))
            .iter()
            .all(|e| !matches!(e, ProviderEvent::TextDelta { .. }))
        );
    }

    #[test]
    fn an_async_message_without_questions_keeps_its_streamed_text() {
        let mut p = running(Open::New, "t-q-2", "turn-1", PermissionMode::Ask);
        let item = r#"{"type":"agentMessage","id":"m-2","text":"Heads up","delivery":"async"}"#;
        assert!(
            p.line(&format!(
                r#"{{"method":"item/started","params":{{"threadId":"t-q-2","item":{item}}}}}"#
            ))
            .is_empty()
        );
        // Buffered until item/completed confirms there are no questions.
        assert!(
            p.line(r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-q-2","itemId":"m-2","delta":"Heads up"}}"#)
                .is_empty()
        );
        assert_eq!(
            p.line(&format!(
                r#"{{"method":"item/completed","params":{{"threadId":"t-q-2","item":{item}}}}}"#
            )),
            vec![ProviderEvent::TextDelta {
                text: "Heads up".into()
            }]
        );

        // If item/completed is never sent, turn/completed still flushes the buffered text.
        let mut p2 = running(Open::New, "t-q-3", "turn-1", PermissionMode::Ask);
        let item2 = r#"{"type":"agentMessage","id":"m-3","text":"Note","delivery":"async"}"#;
        assert!(
            p2.line(&format!(
                r#"{{"method":"item/started","params":{{"threadId":"t-q-3","item":{item2}}}}}"#
            ))
            .is_empty()
        );
        assert!(
            p2.line(r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-q-3","itemId":"m-3","delta":"Note"}}"#)
                .is_empty()
        );
        let end = p2.line(r#"{"method":"turn/completed","params":{"threadId":"t-q-3","turn":{"id":"turn-1","status":"completed"}}}"#);
        assert!(end.contains(&ProviderEvent::TextDelta {
            text: "Note".into()
        }));
    }

    #[test]
    fn an_async_question_whose_options_arrive_on_completion_is_not_duplicated() {
        let mut p = running(Open::New, "t-q-4", "turn-1", PermissionMode::Ask);
        let started = r#"{"type":"agentMessage","id":"call_4","text":"","delivery":"async"}"#;
        let completed = r#"{"type":"agentMessage","id":"call_4","text":"Which?\n- Bar\n- Line","delivery":"async","questions":[{"title":"Which?","options":["Bar","Line"]}]}"#;
        assert!(
            p.line(&format!(
                r#"{{"method":"item/started","params":{{"threadId":"t-q-4","item":{started}}}}}"#
            ))
            .is_empty()
        );
        assert!(
            p.line(r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-q-4","itemId":"call_4","delta":"Which?\n- Bar\n- Line"}}"#)
                .is_empty()
        );
        let ev = p.line(&format!(
            r#"{{"method":"item/completed","params":{{"threadId":"t-q-4","item":{completed}}}}}"#
        ));
        let text: String = ev
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::TextDelta { text } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(
            text,
            "\n\n```question\n{\"questions\":[{\"question\":\"Which?\",\"options\":[\"Bar\",\"Line\"]}]}\n```\n"
        );
    }

    #[test]
    fn every_thread_gets_the_chat_guide() {
        let p = running(Open::New, "t-g-1", "turn-1", PermissionMode::Ask);
        let guide = p.thread_params()["developerInstructions"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            guide.contains("language is `chart`") && guide.contains("request_user_input_async")
        );
        let on = Parser::developer_instructions(true);
        assert!(on.contains("request_user_input_async"));
        assert!(on.contains(crate::chats::next_prompt::INSTRUCTION));
        let off = Parser::developer_instructions(false);
        assert!(off.contains("request_user_input_async"));
        assert!(!off.contains("<next-prompt>"));
    }

    #[test]
    fn approval_requests_are_declined_and_other_requests_refused() {
        let mut p = running(Open::New, "t-ask-1", "turn-1", PermissionMode::Ask);
        let ev = p.line(r#"{"id":7,"method":"item/commandExecution/requestApproval","params":{"threadId":"t-ask-1","command":"rm -rf x"}}"#);
        assert_eq!(writes(&ev)[0]["result"]["decision"], "decline");
        assert_eq!(writes(&ev)[0]["id"], 7);
        assert!(shown(ev).contains(&ProviderEvent::Refused {
            tool: "command".into(),
            detail: "rm -rf x".into()
        }));
        let ev = p.line(r#"{"id":"q1","method":"item/tool/requestUserInput","params":{}}"#);
        assert_eq!(writes(&ev)[0]["error"]["code"], -32601);
        assert_eq!(writes(&ev)[0]["id"], "q1");
    }

    #[test]
    fn errors_and_ends_other_than_completed() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("m".into()),
            None,
            PermissionMode::Ask,
            (0, 0, 0),
            "hi",
        );
        p.line(INIT_OK);
        assert_eq!(
            p.line(r#"{"id":2,"error":{"code":-32600,"message":"model not found"}}"#),
            vec![ProviderEvent::Failed {
                error: "Codex: model not found".into()
            }]
        );
        let mut p = running(Open::New, "t-end-1", "turn-1", PermissionMode::FullAccess);
        assert_eq!(
            p.line(r#"{"method":"turn/completed","params":{"threadId":"t-end-1","turn":{"id":"turn-1","status":"failed","error":{"message":"usage limit reached"}}}}"#),
            vec![ProviderEvent::Failed {
                error: "usage limit reached".into()
            }]
        );
        let mut p = running(Open::New, "t-end-2", "turn-1", PermissionMode::Ask);
        assert_eq!(
            p.line(r#"{"method":"turn/completed","params":{"threadId":"t-end-2","turn":{"id":"turn-1","status":"interrupted"}}}"#),
            vec![ProviderEvent::Cancelled]
        );
        // A stray answer doesn't move the handshake on, and another thread's lines are ignored.
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            None,
            None,
            PermissionMode::Ask,
            (0, 0, 0),
            "hi",
        );
        assert!(p.line(r#"{"id":5,"result":{}}"#).is_empty());
        let mut p = running(Open::New, "t-end-3", "turn-1", PermissionMode::Ask);
        assert!(
            p.line(
                r#"{"method":"item/agentMessage/delta","params":{"threadId":"other","delta":"x"}}"#
            )
            .is_empty()
        );
    }

    #[test]
    fn each_mode_picks_its_sandbox() {
        assert_eq!(sandbox(PermissionMode::FullAccess), "danger-full-access");
        assert_eq!(sandbox(PermissionMode::AcceptEdits), "workspace-write");
        assert_eq!(sandbox(PermissionMode::Plan), "read-only");
        assert_eq!(sandbox(PermissionMode::Ask), "read-only");
    }

    #[test]
    fn dropping_a_parser_removes_its_steer_target() {
        let p = running(Open::New, "t-drop-1", "turn-1", PermissionMode::Ask);
        assert!(steers_of("t-drop-1").is_some());
        drop(p);
        assert!(steers_of("t-drop-1").is_none());
        assert!(!steer("t-drop-1", "u", "x", |_| Ok(())));
    }

    fn subs(events: Vec<ProviderEvent>) -> Vec<Subagent> {
        events
            .into_iter()
            .filter_map(|e| match e {
                ProviderEvent::Subagent(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    /// The lines a real multi-agent v2 run sent (probe 2026-12-20), trimmed (T-129).
    #[test]
    fn a_v2_subagent_is_listed_follows_its_steps_and_ends() {
        let mut p = running(Open::New, "t-sub-1", "turn-1", PermissionMode::Ask);
        let act = |kind: &str, model: &str| {
            format!(
                r#"{{"method":"item/started","params":{{"threadId":"t-sub-1","item":{{"type":"subAgentActivity","model":{model},"id":"x-{kind}","kind":"{kind}","agentThreadId":"t-child","agentPath":"/root/pong_reply"}}}}}}"#
            )
        };
        let s = subs(p.line(&act("started", r#""gpt-6-luna""#)));
        assert_eq!(s.len(), 2, "listed as spawning, then running");
        assert_eq!(s[0].status, "spawning");
        assert_eq!(s[1].id, "t-child");
        assert_eq!(s[1].description, "pong reply");
        assert_eq!(s[1].agent_type, "gpt-6-luna");
        assert_eq!(s[1].status, "running");
        // The same item again on item/completed changes nothing.
        assert!(subs(p.line(&act("started", r#""gpt-6-luna""#))).is_empty());
        // Its own thread: a command becomes its activity; its text stays out of the reply.
        let step = subs(p.line(r#"{"method":"item/started","params":{"threadId":"t-child","item":{"type":"commandExecution","id":"c1","command":"git status","status":"inProgress"}}}"#));
        assert_eq!(step[0].activity, "git status");
        assert!(p.line(r#"{"method":"item/agentMessage/delta","params":{"threadId":"t-child","itemId":"m","delta":"PONG"}}"#).is_empty());
        let end = subs(p.line(&act("completed", "null")));
        assert_eq!(end[0].status, "done");
        // Ended stays ended, and the turn's end doesn't touch it.
        assert!(subs(p.line(&act("interrupted", "null"))).is_empty());
        let done = p.line(r#"{"method":"turn/completed","params":{"threadId":"t-sub-1","turn":{"id":"turn-1","status":"completed"}}}"#);
        assert!(subs(done.clone()).is_empty());
        assert!(
            matches!(done.last(), Some(ProviderEvent::Done { response }) if response.is_empty())
        );
    }

    #[test]
    fn a_v1_spawn_call_lists_its_agents_and_states_update_them() {
        let mut p = running(Open::New, "t-sub-2", "turn-1", PermissionMode::Ask);
        let spawn = subs(p.line(r#"{"method":"item/completed","params":{"threadId":"t-sub-2","item":{"type":"collabAgentToolCall","id":"c","tool":"spawnAgent","status":"completed","senderThreadId":"t-sub-2","receiverThreadIds":["a1"],"prompt":"Review the diff\nmore","model":null,"agentsStates":{"a1":{"status":"running","message":null}}}}}"#));
        assert_eq!(spawn.last().unwrap().description, "Review the diff");
        assert_eq!(spawn.last().unwrap().agent_type, "subagent");
        assert_eq!(spawn.last().unwrap().status, "running");
        let wait = subs(p.line(r#"{"method":"item/completed","params":{"threadId":"t-sub-2","item":{"type":"collabAgentToolCall","id":"w","tool":"wait","status":"completed","senderThreadId":"t-sub-2","receiverThreadIds":["a1"],"agentsStates":{"a1":{"status":"errored","message":"boom"}}}}}"#));
        assert_eq!(wait[0].status, "failed");
    }

    #[test]
    fn a_subagent_still_running_when_the_turn_ends_is_stopped() {
        let mut p = running(Open::New, "t-sub-3", "turn-1", PermissionMode::Ask);
        p.line(r#"{"method":"item/started","params":{"threadId":"t-sub-3","item":{"type":"subAgentActivity","id":"x","kind":"started","agentThreadId":"t-c3","agentPath":"/root/a"}}}"#);
        let end = subs(p.line(r#"{"method":"turn/completed","params":{"threadId":"t-sub-3","turn":{"id":"turn-1","status":"interrupted"}}}"#));
        assert_eq!(end[0].status, "failed");
        assert_eq!(end[0].activity, "stopped when the reply ended");
    }

    #[test]
    fn a_finished_subagent_given_new_input_runs_again() {
        let mut p = running(Open::New, "t-sub-4", "turn-1", PermissionMode::Ask);
        let act = |kind: &str| {
            format!(
                r#"{{"method":"item/started","params":{{"threadId":"t-sub-4","item":{{"type":"subAgentActivity","id":"x-{kind}","kind":"{kind}","agentThreadId":"t-c4","agentPath":"/root/a"}}}}}}"#
            )
        };
        p.line(&act("started"));
        assert_eq!(subs(p.line(&act("completed")))[0].status, "done");
        assert_eq!(subs(p.line(&act("interacted")))[0].status, "running");
        assert_eq!(subs(p.line(&act("completed")))[0].status, "done");
        // The same interacted item again (its item/completed) doesn't reopen it.
        assert!(subs(p.line(&act("interacted"))).is_empty());
    }

    #[test]
    fn a_reused_agent_listed_without_a_model_takes_it_later() {
        let mut p = running(Open::New, "t-sub-5", "turn-1", PermissionMode::Ask);
        let act = |kind: &str, model: &str| {
            format!(
                r#"{{"method":"item/started","params":{{"threadId":"t-sub-5","item":{{"type":"subAgentActivity","model":{model},"id":"x-{kind}","kind":"{kind}","agentThreadId":"t-c5","agentPath":"/root/a"}}}}}}"#
            )
        };
        assert_eq!(
            subs(p.line(&act("interacted", "null")))[0].agent_type,
            "subagent"
        );
        assert_eq!(
            subs(p.line(&act("started", r#""gpt-6-luna""#)))[0].agent_type,
            "gpt-6-luna"
        );
        assert!(subs(p.line(&act("started", r#""other""#))).is_empty());
    }
}
