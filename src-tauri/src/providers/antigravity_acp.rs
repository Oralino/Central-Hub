//! Antigravity chats over `agy acp` (T-110): the Agent Client Protocol, JSON-RPC 2.0 over stdio,
//! one message per line. Unlike print mode (`antigravity.rs`, still used by job workers), a
//! running reply takes a second `session/prompt`, which is how the owner steers it.
//!
//! A run is one `agy acp` process for one prompt. The hub writes `initialize` on stdin; the
//! parser answers each response with the next request (`session/new` or `session/resume`,
//! `session/set_model`, `session/set_mode`, then `session/prompt`) through
//! `ProviderEvent::Write`, which `process::start_interactive_plain` writes to the process.
//! Found by probe (agy 1.5.31, 2026-12-14): a session id is the conversation id the CLI's
//! history uses (`~/.gemini/antigravity-cli/conversations/<id>.db`); `session/resume` reopens
//! print-mode conversations too, but takes the default model, so a reply sets the model again.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::process::CliCommand;
use super::{PermissionMode, ProviderEvent, Usage, shorten, tool_detail};

const INITIALIZE: u64 = 1;
const OPEN: u64 = 2;
/// The owner's prompt; the handshake requests take the ids between `OPEN` and this.
const PROMPT: u64 = 100;
/// Prefix of a steer's request id: `hub-steer-<uuid>`, the uuid being the id the chat shows.
const STEER_PREFIX: &str = "hub-steer-";

/// What the run opens: a new conversation, or the conversation with this id.
#[derive(Debug, Clone, PartialEq)]
pub enum Open {
    New,
    Resume { session_id: String },
}

/// The `agy acp` command for one chat reply. Full access auto-approves through the CLI flag;
/// the other modes are set on the session. stdin starts with `initialize`; the rest follows
/// from the parser. Called by `chats::runs` for new chats, replies and switches.
pub fn command(program: PathBuf, cwd: PathBuf, mode: PermissionMode) -> CliCommand {
    let mut args = vec!["acp".into()];
    if mode == PermissionMode::FullAccess {
        args.push("--dangerously-skip-permissions".into());
    }
    let mut stdin = request(
        INITIALIZE,
        "initialize",
        json!({ "protocolVersion": 1, "clientCapabilities": {} }),
    )
    .into_bytes();
    stdin.push(b'\n');
    CliCommand {
        program,
        args,
        cwd,
        stdin,
        env_remove: Vec::new(),
        env: Vec::new(),
    }
}

/// One JSON-RPC request line (no newline).
fn request(id: impl Into<Value>, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id.into(), "method": method, "params": params }).to_string()
}

/// The model a conversation last ran on, from the newest `executor_metadata` row of its
/// `.db` (field path 10 > 1 > 28, found by probe). `session/resume` doesn't restore it, so a
/// reply sets it again. None when the file or field isn't there. Called by `chats::runs`.
pub fn last_model(db: &Path) -> Option<String> {
    let conn = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let row: Vec<u8> = conn
        .query_row(
            "SELECT data FROM executor_metadata ORDER BY idx DESC LIMIT 1",
            [],
            |r| r.get(0),
        )
        .ok()?;
    crate::chats::agy_history::string_at(&row, &[10, 1, 28])
        .filter(|m| !m.is_empty() && m.len() < 80 && m.bytes().all(|b| b.is_ascii_graphic()))
}

// ---- steering (T-110)

/// Steers sent into one session's running reply that the parser hasn't settled yet. Shared
/// by the run's parser and `steer`, which `chats::runs::ChatRuns::steer` calls.
#[derive(Default)]
struct SteerState {
    /// Steer ids (the uuids the chat shows) not yet taken by Antigravity.
    unread: Vec<String>,
    /// Steer prompts written whose response hasn't come back.
    outstanding: usize,
    /// The reply has ended: nothing more can be steered into it.
    closed: bool,
    /// The owner's prompt is on the process's input, so a steer goes in after it. Set by the
    /// parser on the first line it reads after writing the prompt: the process layer writes a
    /// parser's lines before reading the next one, so the prompt is in the pipe by then.
    prompt_sent: bool,
}

type Registry = HashMap<String, Arc<Mutex<SteerState>>>;
static STEERS: Mutex<Option<Registry>> = Mutex::new(None);

fn steers_of(session_id: &str) -> Option<Arc<Mutex<SteerState>>> {
    STEERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(session_id)
        .cloned()
}

/// Sends the owner's message into the running reply of `session_id` as a second
/// `session/prompt`: Antigravity ends the running prompt and goes on under the new one
/// (probe, 2026-12-14). `write` writes the line to the run's input. Fails when no reply of
/// that session is running here, it has ended, or the write fails; the chat then queues the
/// message. Returns whether the line went out. Called by `chats::runs::ChatRuns::steer`.
pub fn steer(
    session_id: &str,
    id: &str,
    text: &str,
    write: impl FnOnce(&str) -> std::io::Result<()>,
) -> bool {
    let Some(state) = steers_of(session_id) else {
        return false;
    };
    // Held across the write, so the parser can't end the reply between the count and the line.
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    if s.closed || !s.prompt_sent {
        return false;
    }
    let line = request(
        format!("{STEER_PREFIX}{id}"),
        "session/prompt",
        json!({ "sessionId": session_id, "prompt": [{ "type": "text", "text": text }] }),
    );
    if write(&line).is_err() {
        return false;
    }
    s.outstanding += 1;
    s.unread.push(id.to_string());
    true
}

// ---- the parser

/// Turns `agy acp`'s stdout into `ProviderEvent`s and drives the handshake. The reply ends
/// when the owner's prompt and every steer prompt written into it have returned.
pub struct Parser {
    open: Open,
    cwd: String,
    /// Model to set, `gemini-4-neon-low` style; None keeps the session's.
    model: Option<String>,
    mode: PermissionMode,
    prompt: String,
    session: String,
    /// Handshake requests still to send after `OPEN`, in order, each after the last's answer.
    queue: VecDeque<(u64, String)>,
    /// The owner's prompt hasn't returned yet.
    prompt_open: bool,
    /// The owner's prompt has been handed to the process layer to write.
    prompt_written: bool,
    /// The handshake request whose answer the parser waits for (initialize, open, set_model,
    /// set_mode); answers with any other id are ignored.
    awaiting: Option<u64>,
    /// The id of the `session/set_mode` request, whose failure isn't fatal.
    mode_request: Option<(u64, &'static str)>,
    /// A prompt ended for a reason other than finishing its turn (`refusal`, `max_tokens`).
    odd_stop: Option<String>,
    steers: Option<Arc<Mutex<SteerState>>>,
    seen_tools: HashSet<String>,
    /// "Thinking…" from the prompt's start and after its steps: at a low thinking level
    /// Antigravity often sends no thought at all (probe, 2026-12-15) (T-116).
    quiet: super::QuietThinking,
    tasks: super::tasks::TaskBoard,
    text: String,
    usage: Usage,
    ended: bool,
}

impl Parser {
    /// A parser for one reply: `open` says which conversation, `model` the model to set (a
    /// new chat must give one), `prompt` the owner's message.
    pub fn new(
        open: Open,
        cwd: &Path,
        model: Option<String>,
        mode: PermissionMode,
        prompt: &str,
    ) -> Self {
        Self {
            open,
            cwd: cwd.to_string_lossy().into_owned(),
            model,
            mode,
            prompt: prompt.to_string(),
            session: String::new(),
            queue: VecDeque::new(),
            prompt_open: false,
            prompt_written: false,
            awaiting: Some(INITIALIZE),
            mode_request: None,
            odd_stop: None,
            steers: None,
            seen_tools: HashSet::new(),
            quiet: super::QuietThinking::default(),
            tasks: super::tasks::TaskBoard::default(),
            text: String::new(),
            usage: Usage::default(),
            ended: false,
        }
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
        if self.prompt_written
            && let Some(state) = &self.steers
        {
            state.lock().unwrap_or_else(|e| e.into_inner()).prompt_sent = true;
        }
        let events = match (v.get("method").and_then(Value::as_str), v.get("id")) {
            (Some("session/update"), None) => self.update(&v["params"]["update"]),
            (Some("session/request_permission"), Some(id)) => self.permission(id, &v["params"]),
            // Another request from the agent (file or terminal access the hub didn't offer):
            // refused, so it never waits on an answer.
            (Some(_), Some(id)) => vec![write(
                json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Not supported by Central" } }),
            )],
            (None, Some(id)) => self.response(id, &v),
            _ => Vec::new(),
        };
        self.quiet.filter(events)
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
                // A steer Antigravity refused: the reply goes on without it.
                let mut out = vec![ProviderEvent::Notice {
                    text: format!(
                        "Antigravity didn't take a message sent into this reply: {}",
                        shorten(msg, 200)
                    ),
                }];
                out.extend(self.prompt_returned(Some(&sid), &Value::Null));
                return out;
            }
            if let Some((mode_id, mode)) = self.mode_request
                && id.as_u64() == Some(mode_id)
                && self.awaiting == Some(mode_id)
            {
                // Not fatal: the reply runs in the default mode, which refuses what needs
                // permission. A wrong model would bill the wrong quota, so that one stays fatal.
                self.awaiting = None;
                let mut out = vec![ProviderEvent::Notice {
                    text: format!(
                        "Antigravity didn't switch to {mode}; this reply runs in its default mode, which refuses steps that need permission."
                    ),
                }];
                out.extend(self.next_request());
                return out;
            }
            if id
                .as_u64()
                .is_some_and(|n| n != PROMPT && Some(n) != self.awaiting)
            {
                return Vec::new();
            }
            return self.fail(format!("Antigravity: {}", shorten(msg, 300)));
        }
        let result = &v["result"];
        if let Some(sid) = steer_id {
            return self.prompt_returned(Some(&sid), result);
        }
        let n = id.as_u64();
        if n == Some(PROMPT) {
            return if self.prompt_open {
                self.prompt_returned(None, result)
            } else {
                Vec::new()
            };
        }
        // Only the answer the handshake waits for moves it on.
        if n.is_none() || n != self.awaiting {
            return Vec::new();
        }
        self.awaiting = None;
        match n {
            Some(INITIALIZE) => {
                let (method, mut params) = match &self.open {
                    Open::New => ("session/new", json!({})),
                    Open::Resume { session_id } => {
                        ("session/resume", json!({ "sessionId": session_id }))
                    }
                };
                params["cwd"] = json!(self.cwd);
                params["mcpServers"] = json!([]);
                // Charts, file paths and questions (T-121) plus next-message suggestion when on
                // (T-101), added to Antigravity's own system prompt (`systemPrompt.append` in its
                // `initialize` capabilities; found by probe, agy 1.5.30).
                params["_meta"] = json!({
                    "antigravity": {
                        "systemPrompt": {
                            "append": Self::system_prompt_append(
                                crate::chats::next_prompt::enabled(),
                            )
                        }
                    }
                });
                self.awaiting = Some(OPEN);
                vec![write_line(request(OPEN, method, params))]
            }
            Some(OPEN) => self.opened(result),
            _ => self.next_request(),
        }
    }

    /// Appended system prompt for the ACP session: the shared chat guide (T-121), plus the
    /// next-message suggestion instruction (T-101) when enabled. Called on `session/new` and
    /// `session/resume`.
    fn system_prompt_append(suggest: bool) -> String {
        crate::chats::next_prompt::append_to_system_when(super::chat_guide::antigravity(), suggest)
    }

    /// The session is open: announce it, then set the model and mode and send the prompt.
    fn opened(&mut self, result: &Value) -> Vec<ProviderEvent> {
        self.session = match &self.open {
            Open::New => result["sessionId"].as_str().unwrap_or_default().to_string(),
            Open::Resume { session_id } => session_id.clone(),
        };
        if self.session.is_empty() {
            return self.fail("Antigravity didn't open a conversation.".into());
        }
        let state = Arc::new(Mutex::new(SteerState::default()));
        STEERS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(HashMap::new)
            .insert(self.session.clone(), Arc::clone(&state));
        self.steers = Some(state);
        let sid = self.session.clone();
        let mut next = 3;
        if let Some(model) = &self.model {
            self.queue.push_back((
                next,
                request(
                    next,
                    "session/set_model",
                    json!({ "sessionId": sid, "modelId": model }),
                ),
            ));
            next += 1;
        }
        let mode = match self.mode {
            PermissionMode::AcceptEdits => Some("accept-edits"),
            PermissionMode::Plan => Some("plan"),
            // Ask keeps "default", which asks; the hub answers each ask with a refusal, as
            // print mode refused without a mode. Full access uses the CLI flag.
            PermissionMode::Ask | PermissionMode::FullAccess => None,
        };
        if let Some(mode) = mode {
            self.mode_request = Some((next, mode));
            self.queue.push_back((
                next,
                request(
                    next,
                    "session/set_mode",
                    json!({ "sessionId": sid, "modeId": mode }),
                ),
            ));
        }
        self.queue.push_back((
            PROMPT,
            request(
                PROMPT,
                "session/prompt",
                json!({ "sessionId": sid, "prompt": [{ "type": "text", "text": self.prompt }] }),
            ),
        ));
        let mut out = vec![ProviderEvent::Started {
            model: self.model.clone().unwrap_or_default(),
            session_id: self.session.clone(),
        }];
        out.extend(self.next_request());
        out
    }

    /// Sends the next handshake request, if any.
    fn next_request(&mut self) -> Vec<ProviderEvent> {
        match self.queue.pop_front() {
            Some((id, line)) => {
                if id == PROMPT {
                    self.prompt_open = true;
                    self.prompt_written = true;
                    // Antigravity works out its first step from here (`QuietThinking`, T-116).
                    return vec![write_line(line), ProviderEvent::ThinkingStarted];
                }
                self.awaiting = Some(id);
                vec![write_line(line)]
            }
            None => Vec::new(),
        }
    }

    /// A prompt (the owner's, or the steer `steer_id`) returned. Its usage adds to the run's;
    /// the reply ends when no prompt is left. While one is, the next steer in order took over:
    /// Antigravity ends the running prompt when a newer one arrives, so only that steer is
    /// marked read; later ones are marked when their own turn comes.
    fn prompt_returned(&mut self, steer_id: Option<&str>, result: &Value) -> Vec<ProviderEvent> {
        let u = &result["usage"];
        let n = |k: &str| u[k].as_u64().unwrap_or(0);
        self.usage.input_tokens += n("inputTokens");
        self.usage.output_tokens += n("outputTokens");
        self.usage.cache_read_tokens += n("cachedReadTokens");
        self.usage.cache_write_tokens += n("cachedWriteTokens");
        let mut out = vec![ProviderEvent::Usage(self.usage)];
        if let Some(reason) = result["stopReason"]
            .as_str()
            .filter(|r| !matches!(*r, "end_turn" | "cancelled"))
        {
            self.odd_stop = Some(reason.to_string());
            out.push(ProviderEvent::Notice {
                text: format!("Antigravity stopped this reply early ({reason})."),
            });
        }
        let Some(state) = self.steers.clone() else {
            return self.finish(out);
        };
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        match steer_id {
            Some(id) => {
                s.outstanding = s.outstanding.saturating_sub(1);
                if let Some(at) = s.unread.iter().position(|u| u == id) {
                    // Its own answer came before anything newer took over: it was read.
                    s.unread.remove(at);
                    out.push(ProviderEvent::SteerRead { id: id.to_string() });
                }
            }
            None => self.prompt_open = false,
        }
        if self.prompt_open || s.outstanding > 0 {
            if !s.unread.is_empty() {
                let id = s.unread.remove(0);
                out.push(ProviderEvent::SteerRead { id });
            }
            return out;
        }
        s.closed = true;
        drop(s);
        self.finish(out)
    }

    /// Ends the reply with `Done`, or `Failed` when it stopped early with no text at all.
    fn finish(&mut self, mut out: Vec<ProviderEvent>) -> Vec<ProviderEvent> {
        // The reply spent Antigravity quota: the next quota request reads it again (T-124).
        crate::usage::quota::note_agy_used();
        self.ended = true;
        self.close();
        let response = self.text.trim().to_string();
        out.push(match &self.odd_stop {
            Some(reason) if response.is_empty() => ProviderEvent::Failed {
                error: format!("Antigravity stopped the reply without an answer ({reason})."),
            },
            _ => ProviderEvent::Done { response },
        });
        out
    }

    fn fail(&mut self, error: String) -> Vec<ProviderEvent> {
        crate::usage::quota::note_agy_used();
        self.ended = true;
        self.close();
        vec![ProviderEvent::Failed { error }]
    }

    /// No more steers into this session's reply.
    fn close(&mut self) {
        if let Some(state) = &self.steers {
            state.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
        }
        if !self.session.is_empty()
            && let Some(map) = STEERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
            && map
                .get(&self.session)
                .is_some_and(|s| self.steers.as_ref().is_some_and(|m| Arc::ptr_eq(s, m)))
        {
            map.remove(&self.session);
        }
    }

    /// One `session/update` notification.
    fn update(&mut self, u: &Value) -> Vec<ProviderEvent> {
        let text = || u["content"]["text"].as_str().filter(|t| !t.is_empty());
        match u["sessionUpdate"].as_str() {
            Some("agent_message_chunk") => text()
                .map(|t| {
                    self.text.push_str(t);
                    vec![ProviderEvent::TextDelta {
                        text: t.to_string(),
                    }]
                })
                .unwrap_or_default(),
            Some("agent_thought_chunk") => text()
                .map(|t| {
                    vec![ProviderEvent::ThinkingDelta {
                        text: t.to_string(),
                    }]
                })
                .unwrap_or_default(),
            Some("tool_call" | "tool_call_update") => self.tool(u),
            _ => Vec::new(),
        }
    }

    /// A tool step: shown once per call; `update_steps` feeds the task list (T-048).
    fn tool(&mut self, u: &Value) -> Vec<ProviderEvent> {
        let id = u["toolCallId"].as_str().unwrap_or_default().to_string();
        let name = u["name"].as_str().unwrap_or("tool");
        let args = if u["args"].is_object() {
            &u["args"]
        } else {
            &u["rawInput"]
        };
        // A question (T-121): `ask_question` waits as a pending call and the turn ends, so the
        // answer is the owner's next message. The chat draws it as a question card from the
        // same block a plain model writes; no step line, like Codex's questions.
        if name == "ask_question" {
            let questions = super::chat_guide::antigravity_questions(args);
            // Wait until the call is whole: it waits as `pending`, or every question has options.
            let whole = matches!(u["status"].as_str(), Some("pending" | "completed"))
                || questions.iter().all(|q| !q.options.is_empty());
            if questions.is_empty() || !whole || !self.seen_tools.insert(id) {
                return Vec::new();
            }
            let block = super::chat_guide::question_block(&questions);
            self.text.push_str(&block);
            return vec![ProviderEvent::TextDelta { text: block }];
        }
        let mut out = Vec::new();
        if name == "update_steps" && self.tasks.apply_steps(&args["steps"]) {
            out.push(ProviderEvent::Tasks {
                tasks: self.tasks.tasks(),
            });
        }
        if self.seen_tools.insert(id.clone()) {
            out.insert(
                0,
                ProviderEvent::ToolUse {
                    tool: name.to_string(),
                    detail: tool_detail(args),
                },
            );
        }
        // The last running step ended: Antigravity works out its next one (T-116).
        match u["status"].as_str() {
            Some("completed" | "failed") => out.extend(self.quiet.step_ended(&id)),
            Some("pending" | "in_progress") => self.quiet.step_started(&id),
            // A new call with no status, or one this version doesn't know, is running too.
            _ if u["sessionUpdate"] == "tool_call" => self.quiet.step_started(&id),
            _ => {}
        }
        out
    }

    /// The agent asks before a step. The hub can't show the question in an Antigravity chat,
    /// so it refuses, as print mode did, and the chat lists the refused step (T-010).
    fn permission(&mut self, id: &Value, p: &Value) -> Vec<ProviderEvent> {
        let options = p["options"].as_array().cloned().unwrap_or_default();
        let reject = options
            .iter()
            .find(|o| o["kind"] == "reject_once")
            .or_else(|| {
                options
                    .iter()
                    .find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with("reject")))
            });
        let answer = match reject {
            Some(o) => json!({ "outcome": { "outcome": "selected", "optionId": o["optionId"] } }),
            None => json!({ "outcome": { "outcome": "cancelled" } }),
        };
        let call = &p["toolCall"];
        let args = if call["args"].is_object() {
            &call["args"]
        } else {
            &call["rawInput"]
        };
        vec![
            write(json!({ "jsonrpc": "2.0", "id": id, "result": answer })),
            ProviderEvent::Refused {
                tool: call["name"].as_str().unwrap_or("action").to_string(),
                detail: shorten(
                    call["title"]
                        .as_str()
                        .map_or_else(|| tool_detail(args), str::to_string)
                        .as_str(),
                    80,
                ),
            },
        ]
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

    fn shown(events: Vec<ProviderEvent>) -> Vec<ProviderEvent> {
        events
            .into_iter()
            .filter(|e| !matches!(e, ProviderEvent::Write { .. }))
            .collect()
    }

    const INIT_OK: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1,"agentInfo":{"name":"Antigravity ACP Server","version":"1.5.31"}}}"#;

    /// Runs a parser through the handshake to the point where the prompt was sent.
    fn opened(open: Open, session: &str, mode: PermissionMode) -> Parser {
        let mut p = Parser::new(
            open,
            Path::new("C:\\w"),
            Some("gemini-4-neon-low".into()),
            mode,
            "hi",
        );
        p.line(INIT_OK);
        p.line(&format!(
            r#"{{"jsonrpc":"2.0","id":2,"result":{{"sessionId":"{session}"}}}}"#
        ));
        p.line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        if matches!(mode, PermissionMode::AcceptEdits | PermissionMode::Plan) {
            p.line(r#"{"jsonrpc":"2.0","id":4,"result":{}}"#);
        }
        // The first line after the prompt went out: steers may follow it now.
        p.line(&format!(r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{session}","update":{{"sessionUpdate":"usage_update","used":0}}}}}}"#));
        p
    }

    #[test]
    fn the_session_gets_the_chat_guide_and_ask_question_becomes_a_question_block() {
        let mut p = Parser::new(
            Open::New,
            Path::new(r"D:\w"),
            None,
            PermissionMode::Ask,
            "hi",
        );
        let w = writes(&p.line(INIT_OK));
        let append = w[0]["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(append.contains("language is `chart`") && append.contains("ask_question"));
        let on = Parser::system_prompt_append(true);
        assert!(on.contains("ask_question") && on.contains(crate::chats::next_prompt::INSTRUCTION));
        let off = Parser::system_prompt_append(false);
        assert!(off.contains("ask_question") && !off.contains("<next-prompt>"));
        let mut p = opened(Open::New, "s", PermissionMode::Ask);
        let call = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c1","name":"ask_question","args":{"questions":[{"is_multi_select":false,"options":["Bar chart","Line chart"],"question":"Which?"}]},"status":"pending"}}}"#;
        let ev = p.line(call);
        assert!(
            matches!(&ev[..], [ProviderEvent::TextDelta { text }] if text.contains("```question") && text.contains("Line chart"))
        );
        // A call still filling in (no options, not yet pending) waits for its whole form.
        let early = r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"tool_call","toolCallId":"c2","name":"ask_question","args":{"questions":[{"question":"Name?"}]},"status":"in_progress"}}}"#;
        assert!(p.line(early).is_empty());
        let whole = early
            .replace("\"in_progress\"", "\"pending\"")
            .replace("tool_call\"", "tool_call_update\"");
        assert!(
            matches!(&p.line(&whole)[..], [ProviderEvent::TextDelta { text }] if text.contains("Name?"))
        );
        // The pending update that follows adds nothing.
        assert!(
            p.line(&call.replace("\"tool_call\"", "\"tool_call_update\""))
                .is_empty()
        );
    }

    #[test]
    fn the_command_starts_with_initialize_and_full_access_uses_the_flag() {
        let c = command("agy".into(), "C:\\w".into(), PermissionMode::FullAccess);
        assert_eq!(c.args, vec!["acp", "--dangerously-skip-permissions"]);
        let first: Value = serde_json::from_slice(c.stdin.trim_ascii()).unwrap();
        assert_eq!(first["method"], "initialize");
        let ask = command("agy".into(), "C:\\w".into(), PermissionMode::Ask);
        assert_eq!(ask.args, vec!["acp"]);
    }

    #[test]
    fn a_new_chat_opens_a_session_sets_model_and_mode_then_prompts() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("gemini-4-neon-low".into()),
            PermissionMode::AcceptEdits,
            "list files",
        );
        let w = writes(&p.line(INIT_OK));
        assert_eq!(w[0]["method"], "session/new");
        assert_eq!(w[0]["params"]["cwd"], "C:\\w");
        let ev = p.line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-new","models":{"currentModelId":"gemini-4-neon-high"}}}"#);
        assert_eq!(
            shown(ev.clone()),
            vec![ProviderEvent::Started {
                model: "gemini-4-neon-low".into(),
                session_id: "s-new".into()
            }]
        );
        let w = writes(&ev);
        assert_eq!(w[0]["method"], "session/set_model");
        assert_eq!(w[0]["params"]["modelId"], "gemini-4-neon-low");
        let w = writes(&p.line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#));
        assert_eq!(w[0]["method"], "session/set_mode");
        assert_eq!(w[0]["params"]["modeId"], "accept-edits");
        let w = writes(&p.line(r#"{"jsonrpc":"2.0","id":4,"result":{}}"#));
        assert_eq!(w[0]["method"], "session/prompt");
        assert_eq!(w[0]["params"]["sessionId"], "s-new");
        assert_eq!(w[0]["params"]["prompt"][0]["text"], "list files");
    }

    #[test]
    fn a_reply_resumes_and_streams_text_thoughts_tools_and_usage() {
        let mut p = Parser::new(
            Open::Resume {
                session_id: "s-old".into(),
            },
            Path::new("C:\\w"),
            None,
            PermissionMode::Ask,
            "hi",
        );
        let w = writes(&p.line(INIT_OK));
        assert_eq!(w[0]["method"], "session/resume");
        assert_eq!(w[0]["params"]["sessionId"], "s-old");
        // No model and Ask mode: straight to the prompt.
        let ev = p.line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-old"}}"#);
        assert_eq!(writes(&ev)[0]["method"], "session/prompt");
        // Antigravity works out its first step once the prompt is on its way (T-116).
        assert!(ev.contains(&ProviderEvent::ThinkingStarted));
        let up = |u: &str| {
            format!(
                r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"s-old","update":{u}}}}}"#
            )
        };
        assert_eq!(
            p.line(&up(r#"{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Planning."}}"#)),
            vec![ProviderEvent::ThinkingDelta { text: "Planning.".into() }]
        );
        let call = r#"{"sessionUpdate":"tool_call","toolCallId":"c1","name":"run_command","args":{"CommandLine":"ping -n 2 127.0.0.1"},"status":"in_progress","kind":"execute","title":"ping -n 2 127.0.0.1"}"#;
        let ev = p.line(&up(call));
        assert!(matches!(&ev[0], ProviderEvent::ToolUse { tool, .. } if tool == "run_command"));
        assert!(
            p.line(&up(&call.replace("tool_call\"", "tool_call_update\"")))
                .is_empty(),
            "shown once"
        );
        // The step ended: "thinking" about the next one, once (T-116).
        let done = call
            .replace("tool_call\"", "tool_call_update\"")
            .replace("in_progress", "completed");
        assert_eq!(p.line(&up(&done)), vec![ProviderEvent::ThinkingStarted]);
        assert_eq!(
            p.line(&up(r#"{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"Next."}}"#)),
            vec![ProviderEvent::ThinkingDelta { text: "Next.".into() }],
            "its text joins the open thought"
        );
        assert_eq!(
            p.line(&up(r#"{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"PELICAN"},"messageId":"step-8"}"#)),
            vec![ProviderEvent::TextDelta { text: "PELICAN".into() }]
        );
        let end = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn","usage":{"inputTokens":21195,"outputTokens":51,"cachedReadTokens":7,"cachedWriteTokens":0,"thoughtTokens":46}}}"#);
        assert_eq!(
            end,
            vec![
                ProviderEvent::Usage(Usage {
                    input_tokens: 21195,
                    output_tokens: 51,
                    cache_read_tokens: 7,
                    cache_write_tokens: 0
                }),
                ProviderEvent::Done {
                    response: "PELICAN".into()
                },
            ]
        );
        assert!(p.line(INIT_OK).is_empty(), "nothing after the end");
    }

    #[test]
    fn a_permission_request_is_refused_and_listed() {
        let mut p = opened(Open::New, "s-perm", PermissionMode::Ask);
        let ev = p.line(r#"{"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{"sessionId":"s-perm","toolCall":{"toolCallId":"c1","name":"run_command","args":{"CommandLine":"Get-ChildItem -Force"},"title":"Get-ChildItem -Force"},"options":[{"optionId":"allow","kind":"allow_once","name":"Allow"},{"optionId":"deny","kind":"reject_once","name":"Deny"}]}}"#);
        let w = writes(&ev);
        assert_eq!(w[0]["id"], 7);
        assert_eq!(w[0]["result"]["outcome"]["optionId"], "deny");
        assert_eq!(
            shown(ev),
            vec![ProviderEvent::Refused {
                tool: "run_command".into(),
                detail: "Get-ChildItem -Force".into()
            }]
        );
    }

    #[test]
    fn an_error_answer_fails_the_reply() {
        let mut p = opened(
            Open::Resume {
                session_id: "s-gone".into(),
            },
            "s-gone",
            PermissionMode::Ask,
        );
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"error":{"code":-32603,"message":"Failed to read session s-gone"}}"#);
        assert!(
            matches!(&ev[0], ProviderEvent::Failed { error } if error.contains("Failed to read session"))
        );
        // The steer target is gone with the reply.
        assert!(!steer("s-gone", "u1", "x", |_| Ok(())));
    }

    #[test]
    fn a_steer_takes_over_the_running_prompt_and_the_reply_ends_with_the_last() {
        let mut p = opened(Open::New, "s-steer", PermissionMode::FullAccess);
        let mut sent = Vec::new();
        assert!(steer("s-steer", "u-1", "stop at three", |l| {
            sent.push(l.to_string());
            Ok(())
        }));
        let line: Value = serde_json::from_str(&sent[0]).unwrap();
        assert_eq!(line["id"], "hub-steer-u-1");
        assert_eq!(line["method"], "session/prompt");
        assert_eq!(line["params"]["sessionId"], "s-steer");
        // The owner's prompt returns because the steer arrived: not the end, the steer is read.
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn","usage":{"inputTokens":20191,"outputTokens":171,"cachedReadTokens":0,"cachedWriteTokens":0}}}"#);
        assert_eq!(
            ev,
            vec![
                ProviderEvent::Usage(Usage {
                    input_tokens: 20191,
                    output_tokens: 171,
                    ..Usage::default()
                }),
                ProviderEvent::SteerRead { id: "u-1".into() },
            ]
        );
        p.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-steer","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"one two three ACPSTEER"}}}}"#);
        let ev = p.line(r#"{"jsonrpc":"2.0","id":"hub-steer-u-1","result":{"stopReason":"end_turn","usage":{"inputTokens":2832,"outputTokens":126,"cachedReadTokens":17971,"cachedWriteTokens":0}}}"#);
        assert_eq!(
            ev,
            vec![
                ProviderEvent::Usage(Usage {
                    input_tokens: 23023,
                    output_tokens: 297,
                    cache_read_tokens: 17971,
                    cache_write_tokens: 0
                }),
                ProviderEvent::Done {
                    response: "one two three ACPSTEER".into()
                },
            ]
        );
        // Ended: a late steer is refused, so the chat queues it.
        assert!(!steer("s-steer", "u-2", "late", |_| Ok(())));
    }

    #[test]
    fn a_steer_after_the_prompt_finished_on_its_own_is_answered_before_the_end() {
        let mut p = opened(Open::New, "s-late", PermissionMode::FullAccess);
        assert!(steer("s-late", "u-9", "one more thing", |_| Ok(())));
        // The prompt had finished anyway; the steer is still outstanding, so no Done yet.
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#);
        assert!(!ev.iter().any(|e| matches!(e, ProviderEvent::Done { .. })));
        let ev =
            p.line(r#"{"jsonrpc":"2.0","id":"hub-steer-u-9","result":{"stopReason":"end_turn"}}"#);
        assert!(matches!(ev.last(), Some(ProviderEvent::Done { .. })));
    }

    #[test]
    fn a_refused_steer_notes_it_and_a_failed_write_is_not_counted() {
        let mut p = opened(Open::New, "s-ref", PermissionMode::FullAccess);
        assert!(
            !steer("s-ref", "u-x", "x", |_| Err(std::io::Error::other(
                "closed"
            ))),
            "a write that fails is refused"
        );
        assert!(steer("s-ref", "u-y", "y", |_| Ok(())));
        let ev = p.line(
            r#"{"jsonrpc":"2.0","id":"hub-steer-u-y","error":{"code":-32603,"message":"busy"}}"#,
        );
        assert!(matches!(&ev[0], ProviderEvent::Notice { .. }));
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#);
        assert!(matches!(ev.last(), Some(ProviderEvent::Done { .. })));
    }

    /// A length-delimited protobuf field.
    fn field(num: u8, body: &[u8]) -> Vec<u8> {
        let mut key = vec![];
        let mut k = (u32::from(num) << 3) | 2;
        while k >= 0x80 {
            key.push((k as u8 & 0x7f) | 0x80);
            k >>= 7;
        }
        key.push(k as u8);
        key.push(u8::try_from(body.len()).unwrap());
        key.extend_from_slice(body);
        key
    }

    #[test]
    fn the_last_model_comes_from_the_newest_executor_row() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("c.db");
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.execute(
            "CREATE TABLE executor_metadata (idx integer, data blob)",
            [],
        )
        .unwrap();
        let row = |model: &str| field(10, &field(1, &field(28, model.as_bytes())));
        conn.execute(
            "INSERT INTO executor_metadata VALUES (0, ?1), (1, ?2)",
            rusqlite::params![row("gemini-4-neon-high"), row("gemini-4-neon-low")],
        )
        .unwrap();
        drop(conn);
        assert_eq!(last_model(&db).as_deref(), Some("gemini-4-neon-low"));
        assert_eq!(last_model(&dir.path().join("missing.db")), None);
    }

    #[test]
    fn a_steer_waits_until_the_owners_prompt_is_on_its_way() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("gemini-4-neon-low".into()),
            PermissionMode::Plan,
            "hi",
        );
        p.line(INIT_OK);
        p.line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-early"}}"#);
        // Started, but set_model and set_mode are still out: a steer now would go first.
        assert!(!steer("s-early", "u", "x", |_| Ok(())));
        p.line(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#);
        let ev = p.line(r#"{"jsonrpc":"2.0","id":4,"result":{}}"#);
        assert_eq!(writes(&ev)[0]["method"], "session/prompt");
        // The prompt line is handed over but not yet known to be in the pipe.
        assert!(!steer("s-early", "u", "x", |_| Ok(())));
        p.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-early","update":{"sessionUpdate":"usage_update","used":0}}}"#);
        assert!(steer("s-early", "u", "x", |_| Ok(())));
    }

    #[test]
    fn with_two_steers_only_the_one_that_took_over_is_read() {
        let mut p = opened(Open::New, "s-two", PermissionMode::FullAccess);
        assert!(steer("s-two", "a", "first", |_| Ok(())));
        assert!(steer("s-two", "b", "second", |_| Ok(())));
        let reads = |ev: &[ProviderEvent]| -> Vec<String> {
            ev.iter()
                .filter_map(|e| match e {
                    ProviderEvent::SteerRead { id } => Some(id.clone()),
                    _ => None,
                })
                .collect()
        };
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#);
        assert_eq!(reads(&ev), ["a"]);
        let ev =
            p.line(r#"{"jsonrpc":"2.0","id":"hub-steer-a","result":{"stopReason":"end_turn"}}"#);
        assert_eq!(reads(&ev), ["b"]);
        let ev =
            p.line(r#"{"jsonrpc":"2.0","id":"hub-steer-b","result":{"stopReason":"end_turn"}}"#);
        assert!(reads(&ev).is_empty());
        assert!(matches!(ev.last(), Some(ProviderEvent::Done { .. })));
    }

    #[test]
    fn a_mode_that_fails_is_noted_and_the_prompt_still_goes() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            None,
            PermissionMode::AcceptEdits,
            "hi",
        );
        p.line(INIT_OK);
        let ev = p.line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-mode"}}"#);
        assert_eq!(writes(&ev)[0]["method"], "session/set_mode");
        let ev = p.line(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"Unknown mode: accept-edits"}}"#);
        assert!(matches!(&ev[0], ProviderEvent::Notice { text } if text.contains("accept-edits")));
        assert_eq!(writes(&ev)[0]["method"], "session/prompt");
        // A model that fails stays fatal.
        let mut q = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            Some("nope".into()),
            PermissionMode::Ask,
            "hi",
        );
        q.line(INIT_OK);
        q.line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-model"}}"#);
        let ev = q.line(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32602,"message":"Unknown model ID: nope"}}"#);
        assert!(matches!(&ev[0], ProviderEvent::Failed { .. }));
    }

    #[test]
    fn answers_with_other_ids_dont_move_the_handshake() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:\\w"),
            None,
            PermissionMode::Ask,
            "hi",
        );
        assert!(
            p.line(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"s-stray"}}"#)
                .is_empty()
        );
        assert!(
            p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#)
                .is_empty()
        );
        assert_eq!(writes(&p.line(INIT_OK))[0]["method"], "session/new");
    }

    #[test]
    fn a_reply_stopped_early_says_why() {
        let mut p = opened(Open::New, "s-max", PermissionMode::FullAccess);
        p.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-max","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"partial"}}}}"#);
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"max_tokens"}}"#);
        assert!(
            ev.iter().any(
                |e| matches!(e, ProviderEvent::Notice { text } if text.contains("max_tokens"))
            )
        );
        assert!(
            matches!(ev.last(), Some(ProviderEvent::Done { response }) if response == "partial")
        );
        let mut q = opened(Open::New, "s-refuse", PermissionMode::FullAccess);
        let ev = q.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"refusal"}}"#);
        assert!(
            matches!(ev.last(), Some(ProviderEvent::Failed { error }) if error.contains("refusal"))
        );
    }

    #[test]
    fn dropping_a_parser_removes_its_steer_target() {
        let p = opened(Open::New, "s-drop", PermissionMode::FullAccess);
        assert!(steer("s-drop", "u", "x", |_| Ok(())));
        drop(p);
        assert!(!steer("s-drop", "u2", "x", |_| Ok(())));
    }
}
