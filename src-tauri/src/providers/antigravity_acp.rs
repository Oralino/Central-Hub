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
use super::{PermissionMode, ProviderEvent, Subagent, Usage, now_ms, shorten, tool_detail};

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
    /// Permission requests waiting for the owner. Antigravity takes no message meanwhile.
    asking: usize,
    /// A message to write once the running turn has ended (`deny`); counted in `outstanding`.
    after_turn: Option<String>,
}

/// Starts the message that tells the agent its step was denied. Central wrote it, not the owner,
/// so `chats::agy_history` leaves it out of the chat.
pub const DENIED_NOTE: &str = "[Central] ";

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
    if s.closed || !s.prompt_sent || s.asking > 0 {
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

/// Counts a permission request of `session_id` that starts or stops waiting for the owner, so
/// `steer` leaves the owner's message for the chat to queue. Called by `approvals::acp`.
pub fn set_asking(session_id: &str, on: bool) {
    if let Some(state) = steers_of(session_id) {
        let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
        s.asking = if on {
            s.asking + 1
        } else {
            s.asking.saturating_sub(1)
        };
    }
}

/// Denies a step (`refuse` writes that answer) and tells the agent why (T-140). Antigravity ends
/// its turn on a denial without a word (probe, 2026-12-23), so `message` goes out as the next
/// prompt when that turn returns, and the reply goes on. Called by `approvals::acp`.
pub fn deny(
    session_id: &str,
    message: &str,
    refuse: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let Some(state) = steers_of(session_id) else {
        return refuse();
    };
    // Held across the write, so the turn can't return before the message is in place.
    let mut s = state.lock().unwrap_or_else(|e| e.into_inner());
    refuse()?;
    // A second step denied in the same turn adds nothing: one message is enough.
    if !s.closed && s.after_turn.is_none() {
        s.after_turn = Some(request(
            format!("{STEER_PREFIX}denied-{}", now_ms()),
            "session/prompt",
            json!({
                "sessionId": session_id,
                "prompt": [{ "type": "text", "text": format!("{DENIED_NOTE}{message}") }]
            }),
        ));
        s.outstanding += 1;
    }
    Ok(())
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
    /// Commands already reported as failed, by call id (T-207).
    failed_tools: HashSet<String>,
    /// "Thinking…" from the prompt's start and after its steps: at a low thinking level
    /// Antigravity often sends no thought at all (probe, 2026-12-15) (T-116).
    quiet: super::QuietThinking,
    tasks: super::tasks::TaskBoard,
    /// Subagents started with `invoke_subagent` in this reply, in launch order (T-129).
    subagents: Vec<AcpSubagent>,
    /// Where `agy` keeps conversation files; the session's `.db` shows when a subagent reports
    /// back. None leaves subagents running until the reply ends.
    conversations: Option<PathBuf>,
    /// The session's last step index before this reply's first subagent: only reports after it
    /// count. Read when the first subagent is seen.
    report_baseline: Option<i64>,
    /// When the conversation file was last read for reports, so a busy stream doesn't re-read it.
    last_check: Option<std::time::Instant>,
    text: String,
    usage: Usage,
    ended: bool,
}

/// A subagent this reply started (T-129) and the sender line its report carries in the
/// conversation file: `Message from <Role> (<TypeName>)`.
#[derive(Debug)]
struct AcpSubagent {
    sub: Subagent,
    sender: String,
    /// The subagent's own id once a report was matched to this row; kept, so a later pass
    /// never gives the row away again.
    agent: Option<String>,
}

/// How long a read of the conversation file waits on agy's lock. It runs on the stdout reader
/// thread, so it stays short: a locked file reads as "no reports yet" and is tried again.
const DB_WAIT: std::time::Duration = std::time::Duration::from_millis(100);

/// The step index the conversation file at `db` ends at: -1 when it has no steps or doesn't
/// exist yet (a new session), None when it exists but can't be read now (locked).
fn last_step(db: &Path) -> Option<i64> {
    if !db.is_file() {
        return Some(-1);
    }
    let conn = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    conn.busy_timeout(DB_WAIT).ok()?;
    conn.query_row("SELECT COALESCE(MAX(idx), -1) FROM steps", [], |r| r.get(0))
        .ok()
}

/// One subagent report in the conversation file: the subagent's own conversation id, and the
/// `<Role> (<TypeName>)` it signed with when it sent a message (none when it went idle).
#[derive(Debug, PartialEq)]
struct Report {
    agent: String,
    sender: Option<String>,
}

/// The subagent reports after step `after`, in order. `agy` writes a step of type 101 when a
/// subagent sends its result (`sender=<id>` ... `Message from <Role> (<TypeName>)`) and when
/// it goes idle (`sender=system` ... `Subagent <id> has gone idle`) (probes, agy acp,
/// 2026-12-20); `agy acp` itself sends no event for either. Empty when the file can't be read.
fn subagent_reports(db: &Path, after: i64) -> Vec<Report> {
    let Ok(conn) = rusqlite::Connection::open_with_flags(
        db,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return Vec::new();
    };
    let _ = conn.busy_timeout(DB_WAIT);
    let Ok(mut stmt) = conn
        .prepare("SELECT step_payload FROM steps WHERE step_type = 101 AND idx > ?1 ORDER BY idx")
    else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([after], |r| r.get::<_, Vec<u8>>(0)) else {
        return Vec::new();
    };
    rows.filter_map(Result::ok)
        .filter_map(|p| report(&p))
        .collect()
}

/// The text after `mark` in `payload`, up to the first byte `stop` matches (at most `max`).
fn field_after(
    payload: &[u8],
    mark: &[u8],
    max: usize,
    stop: impl Fn(u8) -> bool,
) -> Option<String> {
    let at = payload.windows(mark.len()).position(|w| w == mark)? + mark.len();
    let rest = &payload[at..];
    let end = rest
        .iter()
        .take(max)
        .position(|&b| stop(b))
        .unwrap_or(rest.len().min(max));
    // A cut inside a multi-byte character loses only that character.
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// A report from one type-101 step payload; None for other system messages.
fn report(payload: &[u8]) -> Option<Report> {
    let id = |b: u8| !(b.is_ascii_alphanumeric() || b == b'-');
    let sender = field_after(payload, b"sender=", 64, id)?;
    if sender == "system" {
        let agent = field_after(payload, b"content=Subagent ", 64, id)?;
        let rest = field_after(payload, format!("Subagent {agent} ").as_bytes(), 20, |_| {
            false
        })?;
        return (rest.starts_with("has gone idle") && !agent.is_empty()).then(|| Report {
            agent: agent.to_string(),
            sender: None,
        });
    }
    let label = field_after(payload, b"Message from ", 200, |b| b == b')')?;
    Some(Report {
        agent: sender.to_string(),
        sender: Some(format!("{label})")),
    })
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
            failed_tools: HashSet::new(),
            quiet: super::QuietThinking::default(),
            tasks: super::tasks::TaskBoard::default(),
            subagents: Vec::new(),
            conversations: None,
            report_baseline: None,
            last_check: None,
            text: String::new(),
            usage: Usage::default(),
            ended: false,
        }
    }

    /// Reads subagent reports from the session's file in `dir` (T-129). Called by
    /// `chats::runs` with `Roots::agy_cli_conversations`.
    pub fn with_conversations(mut self, dir: PathBuf) -> Self {
        self.conversations = Some(dir);
        self
    }

    /// The session's conversation file, once the session is known.
    fn conversation_db(&self) -> Option<PathBuf> {
        let dir = self.conversations.as_ref()?;
        let valid = !self.session.is_empty()
            && self
                .session
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-');
        valid.then(|| dir.join(format!("{}.db", self.session)))
    }

    /// An `invoke_subagent` call (T-129): listed as spawning when the call comes, running once
    /// the call completes (agy has launched it and it runs on its own), failed if the call fails.
    /// Called by `tool`.
    fn subagent_call(
        &mut self,
        id: &str,
        args: &Value,
        status: Option<&str>,
    ) -> Vec<ProviderEvent> {
        let mut out = Vec::new();
        if !self.subagents.iter().any(|a| a.sub.id == id) {
            if self.report_baseline.is_none() {
                self.report_baseline = match self.conversation_db() {
                    Some(db) => last_step(&db),
                    None => Some(-1),
                };
            }
            let role = args["Role"].as_str().map(str::trim).unwrap_or_default();
            let type_name = args["TypeName"].as_str().map(str::trim).unwrap_or_default();
            let prompt = args["Prompt"].as_str().unwrap_or_default().trim();
            let description = if role.is_empty() {
                prompt
                    .lines()
                    .next()
                    .filter(|l| !l.trim().is_empty())
                    .unwrap_or("Subagent")
            } else {
                role
            };
            let sub = Subagent {
                hub: None,
                id: id.to_string(),
                agent_type: type_name.to_string(),
                description: shorten(description.trim(), 80),
                status: "spawning".into(),
                started_ms: now_ms(),
                activity: String::new(),
                background: false,
            };
            out.push(ProviderEvent::Subagent(sub.clone()));
            self.subagents.push(AcpSubagent {
                sub,
                sender: format!("{role} ({type_name})"),
                agent: None,
            });
        }
        let next = match status {
            Some("completed") => "running",
            Some("failed") => "failed",
            _ => return out,
        };
        if let Some(a) = self.subagents.iter_mut().find(|a| a.sub.id == id)
            && a.sub.status == "spawning"
        {
            a.sub.status = next.into();
            out.push(ProviderEvent::Subagent(a.sub.clone()));
        }
        out
    }

    /// Marks running subagents done once their report is in the conversation file, reading
    /// it at most about once a second unless `force`. Reports are matched to subagents by
    /// sender, in launch order. Called by `line` and `finish` (T-129).
    fn check_subagents(&mut self, force: bool) -> Vec<ProviderEvent> {
        if !self.subagents.iter().any(|a| a.sub.status == "running") {
            return Vec::new();
        }
        let now = std::time::Instant::now();
        if !force
            && self
                .last_check
                .is_some_and(|t| now.duration_since(t) < std::time::Duration::from_millis(900))
        {
            return Vec::new();
        }
        self.last_check = Some(now);
        let Some(db) = self.conversation_db() else {
            return Vec::new();
        };
        // The baseline couldn't be read when the first subagent came (file locked): read it
        // now, or wait, rather than count an earlier reply's reports.
        if self.report_baseline.is_none() {
            self.report_baseline = last_step(&db);
        }
        let Some(baseline) = self.report_baseline else {
            return Vec::new();
        };
        let reports = subagent_reports(&db, baseline);
        // Each report's agent id belongs to one row. A signed message binds its id to the first
        // unbound row with that sender, in launch order. An idle notice names only the id: it
        // ends the row bound to that id, or binds when exactly one row is still unbound, since
        // it can't tell two unbound subagents apart. Failed rows take no report. Bindings from
        // earlier passes are kept, so a finished row never counts as unbound again.
        let mut agents: Vec<Option<String>> =
            self.subagents.iter().map(|a| a.agent.clone()).collect();
        let open = |i: usize, agents: &[Option<String>], subs: &[AcpSubagent]| {
            agents[i].is_none() && subs[i].sub.status != "failed"
        };
        for r in reports.iter().filter(|r| r.sender.is_some()) {
            if agents
                .iter()
                .any(|a| a.as_deref() == Some(r.agent.as_str()))
            {
                continue;
            }
            if let Some(i) = (0..self.subagents.len()).find(|&i| {
                open(i, &agents, &self.subagents)
                    && r.sender.as_deref() == Some(self.subagents[i].sender.as_str())
            }) {
                agents[i] = Some(r.agent.clone());
            }
        }
        for r in reports.iter().filter(|r| r.sender.is_none()) {
            if agents
                .iter()
                .any(|a| a.as_deref() == Some(r.agent.as_str()))
            {
                continue;
            }
            let unbound: Vec<usize> = (0..self.subagents.len())
                .filter(|&i| open(i, &agents, &self.subagents))
                .collect();
            if let [i] = unbound[..] {
                agents[i] = Some(r.agent.clone());
            }
        }
        let mut out = Vec::new();
        for (a, agent) in self.subagents.iter_mut().zip(agents) {
            let reported = agent.is_some();
            a.agent = agent;
            if reported && a.sub.status == "running" {
                a.sub.status = "done".into();
                out.push(ProviderEvent::Subagent(a.sub.clone()));
            }
        }
        out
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
        let mut events = self.quiet.filter(events);
        if !self.ended {
            events.extend(self.check_subagents(false));
        }
        events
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
            PermissionMode::Auto => Some("auto"),
            PermissionMode::AcceptEdits => Some("accept-edits"),
            PermissionMode::Plan => Some("plan"),
            // Ask keeps "default", which asks; the owner answers each on a card (T-140). Full
            // access uses the CLI flag.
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
        if let Some(line) = s.after_turn.take() {
            out.push(write_line(line));
        }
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
        // A subagent that reported back is done; any other ends with the run, since the
        // `agy acp` process exits with the reply (T-129).
        out.extend(self.check_subagents(true));
        for a in self
            .subagents
            .iter_mut()
            .filter(|a| a.sub.status == "spawning" || a.sub.status == "running")
        {
            a.sub.status = "failed".into();
            a.sub.activity = "stopped when the reply ended".into();
            out.push(ProviderEvent::Subagent(a.sub.clone()));
        }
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
        if name == "invoke_subagent" {
            out.extend(self.subagent_call(&id, args, u["status"].as_str()));
        }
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
                    summary: super::step_summary(args),
                },
            );
        }
        // A command that ran and failed ends as `completed`, with its exit code (agy 1.6.2, T-207).
        if let Some(code) = u["rawOutput"]["exit_code"].as_i64().filter(|c| *c != 0)
            && self.failed_tools.insert(id.clone())
        {
            let output = u["rawOutput"]["output"].as_str().unwrap_or_default();
            // Antigravity's own lines come first; the saved history keeps the output without them.
            let output = output
                .split_once("Command output:\n")
                .map_or("", |(_, o)| o);
            out.push(ProviderEvent::ToolFailed {
                tool: name.to_string(),
                detail: tool_detail(args),
                error: super::exit_failure(code, output),
            });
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

    /// The agent asks before a step. A run that may ask the owner has its requests taken before
    /// they get here (`approvals::acp`, T-140); any other (a reviewer) is refused, and the chat
    /// lists the refused step (T-010).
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

    /// As `agy` 1.6.2 reports it: the step completed, its exit code says it failed (T-207).
    #[test]
    fn a_command_that_ends_with_an_exit_code_is_marked_failed_once() {
        let mut p = opened(Open::New, "s-fail", PermissionMode::Ask);
        let line = |code: i32, id: &str| {
            json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s-fail","update":{
                "sessionUpdate":"tool_call_update","toolCallId":id,"name":"run_command","status":"completed",
                "args":{"CommandLine":"npm test"},
                "rawOutput":{"exit_code":code,"output":format!("Command exited with code {code}.\n\nCommand output:\n1 of 43 failed\r\n")}}}})
            .to_string()
        };
        let failed = ProviderEvent::ToolFailed {
            tool: "run_command".into(),
            detail: "npm test".into(),
            error: "Exit code 1\n1 of 43 failed".into(),
        };
        assert!(p.line(&line(1, "c1")).contains(&failed));
        assert!(!p.line(&line(1, "c1")).contains(&failed), "once per call");
        let fine = p.line(&line(0, "c2"));
        assert!(
            !fine
                .iter()
                .any(|e| matches!(e, ProviderEvent::ToolFailed { .. }))
        );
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
    fn a_denied_step_tells_the_agent_after_its_turn_and_the_reply_goes_on() {
        let mut p = opened(Open::New, "s-deny", PermissionMode::AcceptEdits);
        p.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"x"}}}"#);
        // While the owner is asked, a message is left for the chat to queue.
        set_asking("s-deny", true);
        assert!(!steer("s-deny", "u1", "hi", |_| panic!("not written")));
        set_asking("s-deny", false);
        let mut refused = 0;
        for _ in 0..2 {
            deny("s-deny", "Use the file tool.", || {
                refused += 1;
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(refused, 2, "every request gets its answer");
        let ev = p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#);
        assert!(!ev.iter().any(ProviderEvent::is_terminal), "{ev:?}");
        let w = writes(&ev);
        assert_eq!(w.len(), 1, "one message for both");
        assert_eq!(w[0]["method"], "session/prompt");
        assert_eq!(
            w[0]["params"]["prompt"][0]["text"],
            "[Central] Use the file tool."
        );
        let id = w[0]["id"].clone();
        p.line(r#"{"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"agent_message_chunk","content":{"text":"Done another way."}}}}"#);
        let end = p.line(
            &json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "end_turn" } })
                .to_string(),
        );
        assert!(
            matches!(end.last(), Some(ProviderEvent::Done { response }) if response == "Done another way.")
        );
        // Denied once the reply is over: only the answer goes out.
        deny("s-deny", "Late.", || Ok(())).unwrap();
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

    fn subs(events: Vec<ProviderEvent>) -> Vec<Subagent> {
        events
            .into_iter()
            .filter_map(|e| match e {
                ProviderEvent::Subagent(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    /// A conversation file with the given (idx, step_type, payload) steps.
    fn conversation(dir: &Path, session: &str, steps: &[(i64, i64, &[u8])]) {
        let conn = rusqlite::Connection::open(dir.join(format!("{session}.db"))).unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS steps (idx INTEGER, step_type INTEGER, step_payload BLOB)",
        )
        .unwrap();
        for (idx, t, payload) in steps {
            conn.execute(
                "INSERT INTO steps VALUES (?1, ?2, ?3)",
                rusqlite::params![idx, t, payload],
            )
            .unwrap();
        }
    }

    const SUB_CALL: &str = r#"{"sessionUpdate":"tool_call","toolCallId":"call_1","name":"invoke_subagent","args":{"Model":"inherit","Prompt":"List the files\nand count them","Role":"File Counter","TypeName":"self"},"status":"in_progress","kind":"other"}"#;

    fn update(session: &str, u: &str) -> String {
        format!(
            r#"{{"jsonrpc":"2.0","method":"session/update","params":{{"sessionId":"{session}","update":{u}}}}}"#
        )
    }

    /// The lines a real `agy acp` run sent (probe 2026-12-20), and the report step it wrote.
    #[test]
    fn a_subagent_is_listed_launched_and_done_once_it_reports_back() {
        let tmp = tempfile::tempdir().unwrap();
        // A report from an earlier reply must not count.
        conversation(
            tmp.path(),
            "s-sub-1",
            &[(
                0,
                101,
                b"sender=old-1 content=x Message from File Counter (self)R",
            )],
        );
        let mut p = opened(Open::New, "s-sub-1", PermissionMode::FullAccess);
        p.conversations = Some(tmp.path().to_path_buf());
        let s = subs(p.line(&update("s-sub-1", SUB_CALL)));
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].description, "File Counter");
        assert_eq!(s[0].agent_type, "self");
        assert_eq!(s[0].status, "spawning");
        let launched = subs(
            p.line(&update(
                "s-sub-1",
                &SUB_CALL
                    .replace("\"tool_call\"", "\"tool_call_update\"")
                    .replace("in_progress", "completed"),
            )),
        );
        assert_eq!(launched.last().unwrap().status, "running");
        conversation(
            tmp.path(),
            "s-sub-1",
            &[
                (1, 132, b"invoke_subagent"),
                (
                    2,
                    101,
                    b"[Message] sender=new-1 content=2\x01Message from File Counter (self)R",
                ),
            ],
        );
        let end = subs(p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#));
        assert_eq!(end.len(), 1);
        assert_eq!(end[0].status, "done");
    }

    #[test]
    fn a_subagent_that_never_reported_ends_with_the_reply() {
        let tmp = tempfile::tempdir().unwrap();
        conversation(tmp.path(), "s-sub-2", &[]);
        let mut p = opened(Open::New, "s-sub-2", PermissionMode::FullAccess);
        p.conversations = Some(tmp.path().to_path_buf());
        p.line(&update(
            "s-sub-2",
            &SUB_CALL.replace("in_progress", "completed"),
        ));
        let end = subs(p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#));
        assert_eq!(end[0].status, "failed");
        assert_eq!(end[0].activity, "stopped when the reply ended");
    }

    #[test]
    fn reports_are_read_from_messages_and_idle_notices() {
        assert_eq!(
            report(b"\x01[Message] timestamp=x sender=7530-ab priority=HIGH content=2 files.\x02 Message from File Counter (self)R\x02"),
            Some(Report { agent: "7530-ab".into(), sender: Some("File Counter (self)".into()) })
        );
        assert_eq!(
            report(b"[Message] sender=system priority=HIGH content=Subagent 28d2-fb has gone idle. This was"),
            Some(Report { agent: "28d2-fb".into(), sender: None })
        );
        assert_eq!(
            report(b"[Message] sender=system content=Context compacted."),
            None
        );
        assert_eq!(report(b"no report here"), None);
    }

    #[test]
    fn an_idle_subagent_is_done_and_one_agent_never_ends_two_rows() {
        let tmp = tempfile::tempdir().unwrap();
        conversation(tmp.path(), "s-sub-3", &[]);
        let mut p = opened(Open::New, "s-sub-3", PermissionMode::FullAccess);
        p.conversations = Some(tmp.path().to_path_buf());
        let second = SUB_CALL
            .replace("call_1", "call_2")
            .replace("File Counter", "Other");
        p.line(&update(
            "s-sub-3",
            &SUB_CALL.replace("in_progress", "completed"),
        ));
        p.line(&update(
            "s-sub-3",
            &second.replace("in_progress", "completed"),
        ));
        // The first sends a message, then goes idle: only it is done.
        conversation(
            tmp.path(),
            "s-sub-3",
            &[
                (
                    1,
                    101,
                    b"[Message] sender=aa-1 content=x Message from File Counter (self)R",
                ),
                (
                    2,
                    101,
                    b"[Message] sender=system content=Subagent aa-1 has gone idle.",
                ),
            ],
        );
        let end = subs(p.line(r#"{"jsonrpc":"2.0","id":100,"result":{"stopReason":"end_turn"}}"#));
        assert_eq!(end.len(), 2);
        assert_eq!(
            (end[0].id.as_str(), end[0].status.as_str()),
            ("call_1", "done")
        );
        assert_eq!(
            (end[1].id.as_str(), end[1].status.as_str()),
            ("call_2", "failed")
        );
    }

    #[test]
    fn an_idle_notice_never_ends_the_wrong_one_of_two() {
        let tmp = tempfile::tempdir().unwrap();
        conversation(tmp.path(), "s-sub-4", &[]);
        let mut p = opened(Open::New, "s-sub-4", PermissionMode::FullAccess);
        p.conversations = Some(tmp.path().to_path_buf());
        let second = SUB_CALL
            .replace("call_1", "call_2")
            .replace("File Counter", "Other");
        p.line(&update(
            "s-sub-4",
            &SUB_CALL.replace("in_progress", "completed"),
        ));
        p.line(&update(
            "s-sub-4",
            &second.replace("in_progress", "completed"),
        ));
        // B goes idle first: with two unbound rows it can't be told apart, so nothing ends.
        conversation(
            tmp.path(),
            "s-sub-4",
            &[(
                1,
                101,
                b"[Message] sender=system content=Subagent bb-2 has gone idle.",
            )],
        );
        p.last_check = None;
        assert!(subs(p.check_subagents(true)).is_empty());
        // A signs its message: A is done, and B's idle notice now binds to the one left.
        conversation(
            tmp.path(),
            "s-sub-4",
            &[(
                2,
                101,
                b"[Message] sender=aa-1 content=x Message from File Counter (self)R",
            )],
        );
        let done = subs(p.check_subagents(true));
        assert_eq!(done.len(), 2);
        assert!(done.iter().all(|s| s.status == "done"));
    }

    #[test]
    fn a_row_ended_by_an_idle_notice_stays_bound_for_the_next_subagent() {
        let tmp = tempfile::tempdir().unwrap();
        conversation(tmp.path(), "s-sub-5", &[]);
        let mut p = opened(Open::New, "s-sub-5", PermissionMode::FullAccess);
        p.conversations = Some(tmp.path().to_path_buf());
        p.line(&update(
            "s-sub-5",
            &SUB_CALL.replace("in_progress", "completed"),
        ));
        conversation(
            tmp.path(),
            "s-sub-5",
            &[(
                1,
                101,
                b"[Message] sender=system content=Subagent aa-1 has gone idle.",
            )],
        );
        assert_eq!(subs(p.check_subagents(true))[0].status, "done");
        // A second one with the same sender, ended by its own idle notice.
        let second = SUB_CALL.replace("call_1", "call_2");
        p.line(&update(
            "s-sub-5",
            &second.replace("in_progress", "completed"),
        ));
        conversation(
            tmp.path(),
            "s-sub-5",
            &[(
                2,
                101,
                b"[Message] sender=system content=Subagent bb-2 has gone idle.",
            )],
        );
        let done = subs(p.check_subagents(true));
        assert_eq!(
            (done[0].id.as_str(), done[0].status.as_str()),
            ("call_2", "done")
        );
    }
}
