//! Grok Build over `grok agent stdio` (T-230): the Agent Client Protocol, JSON-RPC 2.0 over
//! stdio, one message per line. Chats, subagents and build-job workers all run it this way.
//!
//! A run is one process for one prompt: the hub writes `initialize`, and the parser answers each
//! response with the next request (`authenticate`, `session/new` or `session/resume`, the model,
//! level and mode, then `session/prompt`). Found by probe (grok 2.0.31, 2027-01-01):
//! - A message sent while a reply runs waits for its end, where Antigravity's takes over.
//! - A denied step ends the turn (`cancelled`), so `acp::deny` sends the reason as the next prompt.
//! - `--disallowed-tools` does nothing here; `--deny` rules hold, also in every mode.
//! - A subagent's own updates come on the same stream under its session id.
//! - Project rule files aren't loaded, only the ones in the home folder (`rules::Loads::Grok`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::acp::{STEER_PREFIX, SteerState, request, write, write_line};
use super::credentials::SecretString;
use super::process::CliCommand;
use super::{Effort, PermissionMode, ProviderEvent, Subagent, Usage, now_ms, shorten, tool_detail};

const INITIALIZE: u64 = 1;
const AUTHENTICATE: u64 = 2;
const OPEN: u64 = 3;
/// The owner's prompt; the handshake requests take the ids between `OPEN` and this.
const PROMPT: u64 = 100;
/// The variable Grok reads an API key from; set only in the run's own environment.
pub(super) const KEY_ENV: &str = "XAI_API_KEY";
/// What Grok is told when it asks or plans: both reach the owner as part of the reply.
const SHOWN: &str = "Central has shown this to the user. End your turn now: the answer comes as the user's next message.";

/// What the run opens: a new conversation, or the conversation with this id.
#[derive(Debug, Clone, PartialEq)]
pub enum Open {
    New,
    Resume { session_id: String },
}

/// What a run may do.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Access {
    Mode(PermissionMode),
    /// A reviewer: every edit, command and outside tool is denied by rule, whatever the model
    /// tries. Central's own tools are denied with the rest.
    ReadOnly,
}

/// The `grok agent stdio` command for one run. `key` signs in a run on a PC where the owner isn't
/// signed in to Grok. stdin starts with `initialize`; the rest follows from the parser. Called by
/// `chats::runs`, `subagents` and the build-job launcher.
pub fn command(
    program: PathBuf,
    cwd: PathBuf,
    access: Access,
    key: Option<&SecretString>,
) -> CliCommand {
    let mut args: Vec<std::ffi::OsString> = vec!["--no-auto-update".into()];
    let rules: (&str, &[&str]) = match access {
        Access::ReadOnly => ("--deny", &["Edit", "Write", "Bash", "MCPTool"]),
        Access::Mode(PermissionMode::AcceptEdits) => ("--allow", &["Edit", "Write"]),
        Access::Mode(_) => ("", &[]),
    };
    for rule in rules.1 {
        args.extend([rules.0.into(), (*rule).into()]);
    }
    args.extend(["agent".into(), "stdio".into()]);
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
        // A key in Windows' environment is the owner's for other programs: a run uses the
        // sign-in, or the key saved in Central.
        env_remove: if key.is_none() {
            vec![KEY_ENV]
        } else {
            Vec::new()
        },
        env: key
            .map(|k| vec![(KEY_ENV.to_string(), k.expose().to_string())])
            .unwrap_or_default(),
    }
}

/// A step's name as the chat shows it, the same live and in a saved chat: Grok's own ids
/// (`run_terminal_command`) and the names its history keeps (`Shell`) both become the names the
/// other agents' steps have. Called by the parser, `approvals::acp` and `chats::grok`.
pub fn step_name(raw: &str) -> String {
    match raw {
        "read_file" => "Read",
        "search_replace" | "StrReplace" | "EditNotebook" => "Edit",
        "write" => "Write",
        "delete" => "Delete",
        "run_terminal_command" | "run_terminal_cmd" | "Shell" => "Bash",
        "grep" => "Grep",
        "glob" | "list_dir" => "Glob",
        "todo_write" => "TodoWrite",
        "create_plan" => "CreatePlan",
        "ask_user_question" => "AskQuestion",
        "web_search" => "WebSearch",
        "web_fetch" => "WebFetch",
        "spawn_subagent" | "task" => "Task",
        "search_tool" | "GetDynamicTools" => "ToolSearch",
        other => other,
    }
    .to_string()
}

/// A tool call's name and arguments, from an update or a permission request. A call to an MCP
/// server's tool is named `mcp__server__tool` and has that tool's own arguments, as in Claude
/// Code. Called by the parser and `approvals::acp`.
pub fn call(c: &Value) -> Option<(String, Value)> {
    let raw = c["_meta"]["x.ai/tool"]["name"]
        .as_str()
        .or_else(|| (c["rawInput"]["variant"] == "MCPTool").then_some("use_tool"))?;
    let input = &c["rawInput"];
    if raw == "use_tool" {
        let name = input["tool_name"].as_str().unwrap_or("tool");
        return Some((format!("mcp__{name}"), input["tool_input"].clone()));
    }
    let mut args = input.as_object().cloned().unwrap_or_default();
    args.remove("variant");
    // Reads name their file differently from edits; the chat and the cards look for this one.
    if let Some(path) = args.remove("target_file") {
        args.entry("file_path").or_insert(path);
    }
    Some((step_name(raw), Value::Object(args)))
}

/// Turns `grok agent stdio`'s stdout into `ProviderEvent`s and drives the handshake. The reply
/// ends when the owner's prompt and every message sent into it have returned.
pub struct Parser {
    open: Open,
    cwd: String,
    /// Model to set; None keeps the session's.
    model: Option<String>,
    effort: Option<Effort>,
    access: Access,
    prompt: String,
    /// The run signs in with the saved API key.
    key_login: bool,
    session: String,
    /// Handshake requests still to send after `OPEN`, in order, each after the last's answer.
    queue: VecDeque<(u64, String)>,
    /// The request the handshake waits for; answers with any other id are ignored.
    awaiting: Option<u64>,
    /// Requests whose failure is only worth a note, and the note.
    optional: HashMap<u64, String>,
    prompt_open: bool,
    prompt_written: bool,
    /// A prompt ended for a reason other than finishing its turn.
    odd_stop: Option<String>,
    steers: Option<Arc<Mutex<SteerState>>>,
    /// Steps shown, by call id, with the name and detail they were shown with.
    steps: HashMap<String, (String, String)>,
    ended_steps: HashSet<String>,
    /// Questions and plans already put into the reply, by call id: Grok asks for each twice.
    shown: HashSet<String>,
    quiet: super::QuietThinking,
    tasks: super::tasks::TaskBoard,
    subagents: Vec<Subagent>,
    text: String,
    usage: Usage,
    ended: bool,
}

impl Parser {
    /// A parser for one reply. A new chat must name a `model`; `effort` must be one it offers.
    pub fn new(
        open: Open,
        cwd: &Path,
        model: Option<String>,
        effort: Option<Effort>,
        access: Access,
        prompt: &str,
        key_login: bool,
    ) -> Self {
        Self {
            open,
            cwd: cwd.to_string_lossy().into_owned(),
            model,
            effort,
            access,
            prompt: prompt.to_string(),
            key_login,
            session: String::new(),
            queue: VecDeque::new(),
            awaiting: Some(INITIALIZE),
            optional: HashMap::new(),
            prompt_open: false,
            prompt_written: false,
            odd_stop: None,
            steers: None,
            steps: HashMap::new(),
            ended_steps: HashSet::new(),
            shown: HashSet::new(),
            quiet: super::QuietThinking::default(),
            tasks: super::tasks::TaskBoard::default(),
            subagents: Vec::new(),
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
        let params = &v["params"];
        let events = match (v["method"].as_str(), v.get("id")) {
            (Some("session/update"), None) => {
                // Until the session is open only its own history could come; none is shown.
                if params["sessionId"] == self.session.as_str() {
                    self.update(&params["update"])
                } else {
                    self.subagent_step(params)
                }
            }
            (Some("_x.ai/session_notification"), None) => self.subagent(&params["update"]),
            (Some("session/request_permission"), Some(id)) => self.permission(id, params),
            (Some("_x.ai/ask_user_question" | "cursor/ask_question"), Some(id)) => {
                self.question(id, params)
            }
            (Some("_x.ai/exit_plan_mode" | "cursor/create_plan"), Some(id)) => {
                self.plan(id, params)
            }
            // Any other request (file or terminal access the hub didn't offer): refused, so Grok
            // never waits on an answer.
            (Some(_), Some(id)) => vec![refuse(id, "Not supported by Central")],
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
        let n = id.as_u64();
        if let Some(err) = v.get("error") {
            // The reason is in `data` when the message is only the code's name.
            let msg = err["data"]
                .as_str()
                .or_else(|| err["message"].as_str())
                .unwrap_or("unknown error");
            if let Some(sid) = steer_id {
                let mut out = vec![ProviderEvent::Notice {
                    text: format!(
                        "Grok didn't take a message sent into this reply: {}",
                        shorten(msg, 200)
                    ),
                }];
                out.extend(self.prompt_returned(Some(&sid), &Value::Null));
                return out;
            }
            if n != Some(PROMPT) && (n.is_none() || n != self.awaiting) {
                return Vec::new();
            }
            if let Some(note) = n.and_then(|n| self.optional.remove(&n)) {
                self.awaiting = None;
                let mut out = vec![ProviderEvent::Notice { text: note }];
                out.extend(self.next_request());
                return out;
            }
            // A short limit on how often the plan may be used, not its allowance (found by test).
            if msg.to_ascii_lowercase().contains("rate limited") {
                return self.fail("Grok is limiting how often you can use it right now (rate limited). Try again in a few minutes, or use another model.".into());
            }
            return self.fail(format!("Grok: {}", shorten(msg, 300)));
        }
        let result = &v["result"];
        if let Some(sid) = steer_id {
            return self.prompt_returned(Some(&sid), result);
        }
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
            Some(INITIALIZE) => self.authenticate(result),
            Some(AUTHENTICATE) => self.open_session(),
            Some(OPEN) => self.opened(result),
            _ => self.next_request(),
        }
    }

    /// Signs the run in with the way it was started for. Grok lists only the ways that work now,
    /// so a missing one means a sign-in that ran out.
    fn authenticate(&mut self, result: &Value) -> Vec<ProviderEvent> {
        let way = if self.key_login {
            "xai.api_key"
        } else {
            "cached_token"
        };
        let offered = result["authMethods"]
            .as_array()
            .is_some_and(|m| m.iter().any(|m| m["id"] == way));
        if !offered {
            return self.fail(if self.key_login {
                "Grok doesn't take an API key here. Sign in to Grok in Settings > Providers.".into()
            } else {
                "Grok isn't signed in any more. Sign in again in Settings > Providers.".into()
            });
        }
        self.awaiting = Some(AUTHENTICATE);
        vec![write_line(request(
            AUTHENTICATE,
            "authenticate",
            json!({ "methodId": way, "_meta": { "headless": true } }),
        ))]
    }

    /// Opens the conversation. Both flags are always sent: a resumed chat would otherwise keep
    /// the mode of its last reply.
    fn open_session(&mut self) -> Vec<ProviderEvent> {
        let (method, mut params) = match &self.open {
            Open::New => ("session/new", json!({})),
            Open::Resume { session_id } => ("session/resume", json!({ "sessionId": session_id })),
        };
        params["cwd"] = json!(self.cwd);
        params["mcpServers"] = json!([]);
        params["_meta"] = json!({
            "yoloMode": self.access == Access::Mode(PermissionMode::FullAccess),
            "autoMode": self.access == Access::Mode(PermissionMode::Auto),
            // The chat guide (T-121) and the next-message suggestion (T-101).
            "rules": crate::chats::next_prompt::append_to_system_when(
                super::chat_guide::grok(),
                crate::chats::next_prompt::enabled(),
            ),
        });
        self.awaiting = Some(OPEN);
        vec![write_line(request(OPEN, method, params))]
    }

    /// The session is open: announce it, then set the model, level and mode and send the prompt.
    fn opened(&mut self, result: &Value) -> Vec<ProviderEvent> {
        self.session = match &self.open {
            Open::New => result["sessionId"].as_str().unwrap_or_default().to_string(),
            Open::Resume { session_id } => session_id.clone(),
        };
        if self.session.is_empty() {
            return self.fail("Grok didn't open a conversation.".into());
        }
        self.steers = Some(super::acp::open_steers(&self.session));
        let sid = self.session.clone();
        let mut next = OPEN + 1;
        let mut push = |queue: &mut VecDeque<(u64, String)>, method: &str, mut params: Value| {
            params["sessionId"] = json!(sid);
            queue.push_back((next, request(next, method, params)));
            next += 1;
            next - 1
        };
        let current = result["models"]["currentModelId"].as_str();
        if let Some(model) = self.model.as_deref().filter(|m| Some(*m) != current) {
            // A wrong model would use the plan up differently, so a failure here ends the run.
            push(
                &mut self.queue,
                "session/set_config_option",
                json!({ "configId": "model", "value": model }),
            );
        }
        if let Some(effort) = self.effort {
            let id = push(
                &mut self.queue,
                "session/set_config_option",
                json!({ "configId": "reasoning_effort", "value": effort.word() }),
            );
            self.optional.insert(
                id,
                "Grok didn't take the thinking level; this reply uses the model's own.".into(),
            );
        }
        let mode = match self.access {
            Access::Mode(PermissionMode::Plan) => "plan",
            Access::ReadOnly => "ask",
            Access::Mode(_) => "default",
        };
        if result["modes"]["currentModeId"] != mode {
            // Fatal for Plan, which promises that nothing changes. A reviewer has its deny rules.
            let id = push(
                &mut self.queue,
                "session/set_mode",
                json!({ "modeId": mode }),
            );
            if mode != "plan" {
                self.optional
                    .insert(id, format!("Grok didn't switch to its {mode} mode."));
            }
        }
        self.queue.push_back((
            PROMPT,
            request(
                PROMPT,
                "session/prompt",
                json!({ "sessionId": self.session, "prompt": [{ "type": "text", "text": self.prompt }] }),
            ),
        ));
        let model = self
            .model
            .clone()
            .or_else(|| current.map(str::to_string))
            .unwrap_or_default();
        let mut out = vec![ProviderEvent::Started {
            model,
            session_id: self.session.clone(),
        }];
        out.extend(self.next_request());
        out
    }

    /// Sends the next handshake request, if any.
    fn next_request(&mut self) -> Vec<ProviderEvent> {
        let Some((id, line)) = self.queue.pop_front() else {
            return Vec::new();
        };
        if id == PROMPT {
            self.prompt_open = true;
            self.prompt_written = true;
            return vec![write_line(line), ProviderEvent::ThinkingStarted];
        }
        self.awaiting = Some(id);
        vec![write_line(line)]
    }

    /// A prompt (the owner's, or the message `steer_id`) returned. Its usage adds to the run's;
    /// the reply ends when none is left. Grok takes waiting messages in order, so the next one is
    /// read now.
    fn prompt_returned(&mut self, steer_id: Option<&str>, result: &Value) -> Vec<ProviderEvent> {
        let meta = &result["_meta"];
        // `usage` also counts the turn's subagents.
        let u = &meta["usage"];
        let n = |k: &str| u[k].as_u64().or_else(|| meta[k].as_u64()).unwrap_or(0);
        let cached = n("cachedReadTokens");
        self.usage.add(Usage {
            input_tokens: n("inputTokens").saturating_sub(cached),
            output_tokens: n("outputTokens"),
            cache_read_tokens: cached,
            cache_write_tokens: n("cacheCreationTokens"),
        });
        let mut out = vec![ProviderEvent::Usage(self.usage)];
        if let Some(reason) = result["stopReason"]
            .as_str()
            .filter(|r| !matches!(*r, "end_turn" | "cancelled"))
        {
            self.odd_stop = Some(reason.to_string());
            out.push(ProviderEvent::Notice {
                text: format!("Grok stopped this reply early ({reason})."),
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
            // The next answer is a message of its own, not the end of this one's last line.
            if !self.text.is_empty() && !self.text.ends_with('\n') {
                out.extend(self.say("\n\n"));
            }
            return out;
        }
        s.closed = true;
        drop(s);
        self.finish(out)
    }

    /// Ends the reply with `Done`, or `Failed` when it stopped early with no text at all.
    fn finish(&mut self, mut out: Vec<ProviderEvent>) -> Vec<ProviderEvent> {
        // The process exits with the reply, and its subagents with it.
        for a in self.subagents.iter_mut().filter(|a| a.status == "running") {
            a.status = "failed".into();
            a.activity = "stopped when the reply ended".into();
            out.push(ProviderEvent::Subagent(a.clone()));
        }
        self.close();
        let response = self.text.trim().to_string();
        out.push(match &self.odd_stop {
            Some(reason) if response.is_empty() => ProviderEvent::Failed {
                error: format!("Grok stopped the reply without an answer ({reason})."),
            },
            _ => ProviderEvent::Done { response },
        });
        out
    }

    fn fail(&mut self, error: String) -> Vec<ProviderEvent> {
        self.close();
        vec![ProviderEvent::Failed { error }]
    }

    /// The reply is over: no more messages go into it, and the plan's use is read again.
    fn close(&mut self) {
        self.ended = true;
        if let Some(state) = self.steers.take() {
            crate::usage::quota::note_grok_used();
            super::acp::close_steers(&self.session, &state);
        }
    }

    fn say(&mut self, text: &str) -> Option<ProviderEvent> {
        (!text.is_empty()).then(|| {
            self.text.push_str(text);
            ProviderEvent::TextDelta {
                text: text.to_string(),
            }
        })
    }

    /// Text of its own in the reply: a question card or a plan.
    fn say_block(&mut self, text: &str) -> Option<ProviderEvent> {
        let gap = if self.text.is_empty() || self.text.ends_with("\n\n") {
            ""
        } else {
            "\n\n"
        };
        self.say(&format!("{gap}{text}"))
    }

    /// One `session/update` of the chat's own session.
    fn update(&mut self, u: &Value) -> Vec<ProviderEvent> {
        let text = u["content"]["text"].as_str().unwrap_or_default();
        match u["sessionUpdate"].as_str() {
            // What `session/resume` might replay comes before the prompt: old text.
            Some("agent_message_chunk") if self.prompt_written => {
                self.say(text).into_iter().collect()
            }
            Some("agent_thought_chunk") if self.prompt_written && !text.is_empty() => {
                vec![ProviderEvent::ThinkingDelta {
                    text: text.to_string(),
                }]
            }
            Some("plan") if self.tasks.apply_steps(&u["entries"]) => {
                vec![ProviderEvent::Tasks {
                    tasks: self.tasks.tasks(),
                }]
            }
            Some("tool_call" | "tool_call_update") if self.prompt_written => self.tool(u),
            _ => Vec::new(),
        }
    }

    /// A tool step: shown once per call, when its arguments are there, and again as failed when
    /// it ends that way. Questions, plans and the to-do list show in their own places.
    fn tool(&mut self, u: &Value) -> Vec<ProviderEvent> {
        let id = u["toolCallId"].as_str().unwrap_or_default().to_string();
        let mut out = Vec::new();
        if !self.steps.contains_key(&id)
            && let Some((name, args)) = call(u).filter(|(_, a)| a.is_object())
            && u["rawInput"].is_object()
        {
            let hidden = matches!(name.as_str(), "AskQuestion" | "TodoWrite" | "CreatePlan");
            let detail = match tool_detail(&args) {
                d if d.is_empty() && name == "Task" => {
                    shorten(args["prompt"].as_str().unwrap_or_default(), 80)
                }
                d => d,
            };
            if !hidden {
                self.steps
                    .insert(id.clone(), (name.clone(), detail.clone()));
                out.push(ProviderEvent::ToolUse {
                    tool: name,
                    detail,
                    summary: super::step_summary(&args),
                });
            }
        }
        match u["status"].as_str() {
            Some("completed" | "failed") => {
                if self.ended_steps.insert(id.clone())
                    && let Some((tool, detail)) = self.steps.get(&id).cloned()
                    && let Some(error) = failure(u)
                {
                    out.push(ProviderEvent::ToolFailed {
                        tool,
                        detail,
                        error,
                    });
                }
                out.extend(self.quiet.step_ended(&id));
            }
            _ if self.ended_steps.contains(&id) => {}
            _ => self.quiet.step_started(&id),
        }
        out
    }

    /// Grok asks the owner something: the question goes into the reply as a question card, and
    /// the answer is the owner's next message, as with the other agents (T-121).
    fn question(&mut self, id: &Value, p: &Value) -> Vec<ProviderEvent> {
        let mut out = vec![refuse(id, SHOWN)];
        let call = p["toolCallId"].as_str().unwrap_or_default().to_string();
        let questions = super::chat_guide::grok_questions(p);
        if !questions.is_empty() && self.shown.insert(call) {
            let block = super::chat_guide::question_block(&questions);
            out.extend(self.say_block(&block));
        }
        out
    }

    /// Plan mode's plan, which Grok would show in its own screen: it goes into the reply.
    fn plan(&mut self, id: &Value, p: &Value) -> Vec<ProviderEvent> {
        let mut out = vec![refuse(id, SHOWN)];
        let call = p["toolCallId"].as_str().unwrap_or_default().to_string();
        let plan = p["plan"]
            .as_str()
            .or_else(|| p["planContent"].as_str())
            .map(|t| without_front_matter(t).trim().to_string())
            .filter(|t| !t.is_empty());
        if let Some(plan) = plan
            && self.shown.insert(call)
        {
            out.extend(self.say_block(&plan));
        }
        out
    }

    /// A run that may ask the owner has its requests taken before they get here
    /// (`approvals::acp`); any other is refused, and the chat lists the refused step.
    fn permission(&mut self, id: &Value, p: &Value) -> Vec<ProviderEvent> {
        let options = p["options"].as_array().cloned().unwrap_or_default();
        let answer = match options.iter().find(|o| o["kind"] == "reject_once") {
            Some(o) => json!({ "outcome": { "outcome": "selected", "optionId": o["optionId"] } }),
            None => json!({ "outcome": { "outcome": "cancelled" } }),
        };
        let (tool, args) = call(&p["toolCall"]).unwrap_or(("action".into(), Value::Null));
        let detail = match tool_detail(&args) {
            d if d.is_empty() => p["toolCall"]["title"].as_str().unwrap_or_default().into(),
            d => d,
        };
        vec![
            write(json!({ "jsonrpc": "2.0", "id": id, "result": answer })),
            ProviderEvent::Refused {
                tool,
                detail: shorten(&detail, 80),
            },
        ]
    }

    /// A subagent of this reply started or ended.
    fn subagent(&mut self, u: &Value) -> Vec<ProviderEvent> {
        let Some(id) = u["subagent_id"].as_str() else {
            return Vec::new();
        };
        match u["sessionUpdate"].as_str() {
            Some("subagent_spawned") if !self.subagents.iter().any(|a| a.id == id) => {
                let sub = Subagent {
                    id: id.to_string(),
                    agent_type: shorten(u["subagent_type"].as_str().unwrap_or_default(), 60),
                    description: shorten(u["description"].as_str().unwrap_or_default(), 160),
                    status: "running".into(),
                    started_ms: now_ms(),
                    activity: String::new(),
                    background: false,
                    hub: None,
                };
                self.subagents.push(sub.clone());
                vec![ProviderEvent::Subagent(sub)]
            }
            Some("subagent_finished") => {
                let Some(a) = self.subagents.iter_mut().find(|a| a.id == id) else {
                    return Vec::new();
                };
                a.status = if u["status"] == "completed" {
                    "done".into()
                } else {
                    "failed".into()
                };
                vec![ProviderEvent::Subagent(a.clone())]
            }
            _ => Vec::new(),
        }
    }

    /// A step inside a subagent's own session: its row says what it is doing. Nothing else of
    /// that session belongs in the chat.
    fn subagent_step(&mut self, params: &Value) -> Vec<ProviderEvent> {
        let u = &params["update"];
        if u["sessionUpdate"] != "tool_call" {
            return Vec::new();
        }
        let Some(a) = self
            .subagents
            .iter_mut()
            .find(|a| params["sessionId"] == a.id.as_str() && a.status == "running")
        else {
            return Vec::new();
        };
        let Some((name, args)) = call(u) else {
            return Vec::new();
        };
        a.activity = shorten(format!("{name} {}", tool_detail(&args)).trim(), 120);
        vec![ProviderEvent::Subagent(a.clone())]
    }
}

impl Drop for Parser {
    /// A run that ends without a reply end (stopped, killed) still leaves no steer target.
    fn drop(&mut self) {
        self.close();
    }
}

fn refuse(id: &Value, message: &str) -> ProviderEvent {
    write(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": message } }))
}

/// Why an ended step failed; None when it didn't. A command that ran and failed is `completed`
/// with its exit code. A step the owner denied isn't a failure: it is listed as refused.
fn failure(u: &Value) -> Option<String> {
    let out = &u["rawOutput"];
    if let Some(code) = out["exit_code"].as_i64().filter(|c| *c != 0) {
        let text = out["output_for_prompt"].as_str().unwrap_or_default();
        return Some(super::exit_failure(code, text));
    }
    if u["status"] != "failed" {
        return None;
    }
    let text = u["content"][0]["content"]["text"].as_str()?.trim();
    (!text.is_empty() && !text.to_ascii_lowercase().contains("user rejected"))
        .then(|| shorten(text, 400))
}

/// A plan file's text without the `---` block of settings at its top.
fn without_front_matter(text: &str) -> &str {
    text.trim_start()
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(text, |(_, body)| body)
}

#[cfg(test)]
mod tests {
    use super::super::acp::{deny, steer};
    use super::*;
    use crate::providers::acp::DENIED_NOTE;

    fn writes(events: &[ProviderEvent]) -> Vec<Value> {
        events
            .iter()
            .filter_map(|e| match e {
                ProviderEvent::Write { line } => Some(serde_json::from_str(line).unwrap()),
                _ => None,
            })
            .collect()
    }

    fn answer(id: u64, result: Value) -> String {
        json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string()
    }

    fn update(session: &str, u: Value) -> String {
        json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": session, "update": u } })
            .to_string()
    }

    const SIGNED_IN: &str = r#"{"jsonrpc":"2.0","id":1,"result":{"authMethods":[{"id":"cached_token"},{"id":"grok.com"}]}}"#;

    /// The session's answer, as Grok 2.0.31 sends it, in `mode`.
    fn session(id: &str, mode: &str) -> Value {
        json!({ "sessionId": id, "modes": { "currentModeId": mode }, "models": { "currentModelId": "grok-4.7" } })
    }

    fn parser(open: Open, access: Access) -> Parser {
        Parser::new(open, Path::new("C:/p"), None, None, access, "Hi", false)
    }

    /// A parser whose prompt is out.
    fn running(id: &str, access: Access) -> Parser {
        let mut p = parser(Open::New, access);
        p.line(SIGNED_IN);
        p.line(&answer(AUTHENTICATE, json!({})));
        let mode = if access == Access::ReadOnly {
            "ask"
        } else {
            "default"
        };
        let out = p.line(&answer(OPEN, session(id, mode)));
        assert_eq!(writes(&out)[0]["method"], "session/prompt");
        p
    }

    const ASK: Access = Access::Mode(PermissionMode::Ask);

    fn done(usage: Value) -> String {
        answer(
            PROMPT,
            json!({ "stopReason": "end_turn", "_meta": { "usage": usage } }),
        )
    }

    #[test]
    fn the_command_carries_the_access_and_a_key_only_in_its_environment() {
        let cmd = |a, k: Option<&SecretString>| command("grok.exe".into(), "C:/p".into(), a, k);
        let args = |c: &CliCommand| {
            c.args
                .iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" ")
        };
        assert_eq!(args(&cmd(ASK, None)), "--no-auto-update agent stdio");
        assert_eq!(
            args(&cmd(Access::ReadOnly, None)),
            "--no-auto-update --deny Edit --deny Write --deny Bash --deny MCPTool agent stdio"
        );
        assert_eq!(
            args(&cmd(Access::Mode(PermissionMode::AcceptEdits), None)),
            "--no-auto-update --allow Edit --allow Write agent stdio"
        );
        assert_eq!(cmd(ASK, None).env_remove, [KEY_ENV]);
        let key = SecretString::new("xai-test-123456");
        let c = cmd(ASK, Some(&key));
        assert_eq!(
            c.env,
            [(KEY_ENV.to_string(), "xai-test-123456".to_string())]
        );
        assert!(!args(&c).contains("xai-test"));
        assert!(!String::from_utf8(c.stdin).unwrap().contains("xai-test"));
    }

    #[test]
    fn a_new_chat_signs_in_opens_sets_what_differs_and_prompts() {
        let mut p = Parser::new(
            Open::New,
            Path::new("C:/p"),
            Some("grok-4.6".into()),
            Some(Effort::Low),
            Access::Mode(PermissionMode::Plan),
            "Hi",
            false,
        );
        let w = writes(&p.line(SIGNED_IN));
        assert_eq!(w[0]["params"]["methodId"], "cached_token");
        let w = writes(&p.line(&answer(AUTHENTICATE, json!({}))));
        assert_eq!(w[0]["method"], "session/new");
        assert_eq!(w[0]["params"]["_meta"]["yoloMode"], false);
        assert_eq!(w[0]["params"]["_meta"]["autoMode"], false);
        let out = p.line(&answer(OPEN, session("g-new", "default")));
        assert!(out.contains(&ProviderEvent::Started {
            model: "grok-4.6".into(),
            session_id: "g-new".into()
        }));
        assert_eq!(writes(&out)[0]["params"]["value"], "grok-4.6");
        let w = writes(&p.line(&answer(4, json!({}))));
        assert_eq!(w[0]["params"]["configId"], "reasoning_effort");
        // The level isn't offered (the free plan): a note, and the reply goes on.
        let out = p.line(r#"{"jsonrpc":"2.0","id":5,"error":{"code":-32602,"message":"Invalid params","data":"unknown config option: reasoning_effort"}}"#);
        assert!(matches!(out[0], ProviderEvent::Notice { .. }));
        assert_eq!(writes(&out)[0]["params"]["modeId"], "plan");
        let w = writes(&p.line(&answer(6, json!({}))));
        assert_eq!(w[0]["params"]["prompt"][0]["text"], "Hi");
    }

    #[test]
    fn plan_mode_that_fails_ends_the_reply_before_anything_runs() {
        let mut p = parser(Open::New, Access::Mode(PermissionMode::Plan));
        p.line(SIGNED_IN);
        p.line(&answer(AUTHENTICATE, json!({})));
        p.line(&answer(OPEN, session("g-plan", "default")));
        let out = p.line(r#"{"jsonrpc":"2.0","id":4,"error":{"code":1,"message":"no"}}"#);
        assert!(matches!(out[..], [ProviderEvent::Failed { .. }]));
    }

    #[test]
    fn a_resumed_chat_leaves_the_mode_of_its_last_reply() {
        let mut p = parser(
            Open::Resume {
                session_id: "g-res".into(),
            },
            Access::Mode(PermissionMode::FullAccess),
        );
        p.line(SIGNED_IN);
        let w = writes(&p.line(&answer(AUTHENTICATE, json!({}))));
        assert_eq!(w[0]["method"], "session/resume");
        assert_eq!(w[0]["params"]["sessionId"], "g-res");
        assert_eq!(w[0]["params"]["_meta"]["yoloMode"], true);
        // Text from before the prompt is old: not part of this reply.
        assert!(
            p.line(&update(
                "g-res",
                json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "old" } })
            ))
            .is_empty()
        );
        // The answer to a resume names no session.
        let out = p.line(&answer(
            OPEN,
            json!({ "modes": { "currentModeId": "plan" } }),
        ));
        assert_eq!(writes(&out)[0]["params"]["modeId"], "default");
    }

    #[test]
    fn a_lost_sign_in_says_what_to_do() {
        let mut p = parser(Open::New, ASK);
        let out =
            p.line(r#"{"jsonrpc":"2.0","id":1,"result":{"authMethods":[{"id":"grok.com"}]}}"#);
        assert!(
            matches!(&out[..], [ProviderEvent::Failed { error }] if error.contains("Sign in again"))
        );
    }

    #[test]
    fn steps_text_and_usage_come_through_and_the_reply_ends() {
        let mut p = running("g-run", ASK);
        let meta = |n: &str| json!({ "x.ai/tool": { "name": n } });
        let out = p.line(&update(
            "g-run",
            json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "read_file",
            "rawInput": { "target_file": "C:\\p\\a.txt" }, "_meta": meta("read_file") }),
        ));
        assert_eq!(
            out,
            [ProviderEvent::ToolUse {
                tool: "Read".into(),
                detail: "C:\\p\\a.txt".into(),
                summary: None
            }]
        );
        // The second line about the same call adds nothing.
        assert!(p.line(&update("g-run", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1",
            "rawInput": { "variant": "ReadFile", "target_file": "C:\\p\\a.txt" }, "_meta": meta("read_file") }))).is_empty());
        p.line(&update("g-run", json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed" })));
        let mcp = p.line(&update("g-run", json!({ "sessionUpdate": "tool_call", "toolCallId": "c2",
            "rawInput": { "tool_name": "central_agents__hub_list_models", "tool_input": {} }, "_meta": meta("use_tool") })));
        assert!(
            matches!(&mcp[0], ProviderEvent::ToolUse { tool, .. } if tool == "mcp__central_agents__hub_list_models")
        );
        p.line(&update(
            "g-run",
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "Done." } }),
        ));
        let out = p.line(&done(
            json!({ "inputTokens": 100, "cachedReadTokens": 70, "outputTokens": 5 }),
        ));
        assert_eq!(
            out,
            [
                ProviderEvent::Usage(Usage {
                    input_tokens: 30,
                    output_tokens: 5,
                    cache_read_tokens: 70,
                    cache_write_tokens: 0
                }),
                ProviderEvent::Done {
                    response: "Done.".into()
                }
            ]
        );
        assert!(p.line(&done(Value::Null)).is_empty());
    }

    #[test]
    fn a_command_that_fails_is_marked_once() {
        let mut p = running("g-exit", ASK);
        let call = |status: &str, out: Value| {
            update(
                "g-exit",
                json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": status,
                "rawInput": { "command": "exit 3", "description": "Exit" }, "rawOutput": out,
                "_meta": { "x.ai/tool": { "name": "run_terminal_command" } } }),
            )
        };
        let out = p.line(&call("in_progress", Value::Null));
        assert!(
            matches!(&out[0], ProviderEvent::ToolUse { tool, summary: Some(s), .. } if tool == "Bash" && s == "Exit")
        );
        let end = call(
            "completed",
            json!({ "exit_code": 3, "output_for_prompt": "oops\n" }),
        );
        let out = p.line(&end);
        assert!(
            matches!(&out[0], ProviderEvent::ToolFailed { error, detail, .. } if error == "Exit code 3\noops" && detail == "exit 3")
        );
        assert!(
            !p.line(&end)
                .iter()
                .any(|e| matches!(e, ProviderEvent::ToolFailed { .. }))
        );
    }

    #[test]
    fn a_question_and_a_plan_are_shown_once_and_end_the_turn() {
        let mut p = running("g-ask", ASK);
        let out = p.line(r#"{"jsonrpc":"2.0","id":2,"method":"_x.ai/ask_user_question","params":{"sessionId":"g-ask","toolCallId":"q1","questions":[{"question":"Tea or coffee?","options":[{"label":"Tea"},{"label":"Coffee"}],"multiSelect":false}]}}"#);
        assert_eq!(writes(&out)[0]["error"]["message"], SHOWN);
        assert!(
            matches!(&out[1], ProviderEvent::TextDelta { text } if text.contains("```question") && text.contains("Coffee"))
        );
        // The same question again, in its other form.
        let out = p.line(r#"{"jsonrpc":"2.0","id":3,"method":"cursor/ask_question","params":{"toolCallId":"q1","questions":[{"prompt":"Tea or coffee?","options":[{"label":"Tea"}]}]}}"#);
        assert_eq!(out.len(), 1);
        let out = p.line(r##"{"jsonrpc":"2.0","id":4,"method":"_x.ai/exit_plan_mode","params":{"toolCallId":"p1","planContent":"---\nname: x\n---\n\n# Plan\n\nDo it.\n"}}"##);
        assert!(
            matches!(&out[1], ProviderEvent::TextDelta { text } if text.trim() == "# Plan\n\nDo it.")
        );
        let out = p.line(r##"{"jsonrpc":"2.0","id":5,"method":"cursor/create_plan","params":{"toolCallId":"p1","plan":"# Plan"}}"##);
        assert_eq!(out.len(), 1);
    }

    #[test]
    fn a_permission_request_nobody_answers_is_refused_and_listed() {
        let mut p = running("g-ro", Access::ReadOnly);
        let out = p.line(r#"{"jsonrpc":"2.0","id":0,"method":"session/request_permission","params":{"sessionId":"g-ro","toolCall":{"toolCallId":"c","title":"Edit `a`","rawInput":{"variant":"SearchReplace","file_path":"a.txt"},"_meta":{"x.ai/tool":{"name":"search_replace"}}},"options":[{"optionId":"allow-once","kind":"allow_once"},{"optionId":"reject-once","kind":"reject_once"}]}}"#);
        assert_eq!(
            writes(&out)[0]["result"]["outcome"]["optionId"],
            "reject-once"
        );
        assert_eq!(
            out[1],
            ProviderEvent::Refused {
                tool: "Edit".into(),
                detail: "a.txt".into()
            }
        );
    }

    #[test]
    fn a_denied_step_tells_grok_after_its_turn_and_the_reply_goes_on() {
        let mut p = running("g-deny", ASK);
        p.line(&update(
            "g-deny",
            json!({ "sessionUpdate": "available_commands_update" }),
        ));
        deny("g-deny", "Use the other file.", || Ok(())).unwrap();
        let out = p.line(&answer(PROMPT, json!({ "stopReason": "cancelled" })));
        let w = writes(&out);
        assert_eq!(
            w[0]["params"]["prompt"][0]["text"],
            format!("{DENIED_NOTE}Use the other file.")
        );
        assert!(!out.iter().any(ProviderEvent::is_terminal));
        let id = w[0]["id"].as_str().unwrap();
        let out = p.line(
            &json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": "end_turn" } })
                .to_string(),
        );
        assert!(out.iter().any(ProviderEvent::is_terminal));
    }

    #[test]
    fn a_message_sent_into_the_reply_is_answered_after_it() {
        let mut p = running("g-steer", ASK);
        assert!(!steer("g-steer", "u0", "early", |_| Ok(())));
        p.line(&update(
            "g-steer",
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "One" } }),
        ));
        assert!(steer("g-steer", "u1", "more", |_| Ok(())));
        let out = p.line(&done(json!({ "inputTokens": 10 })));
        assert!(out.contains(&ProviderEvent::SteerRead { id: "u1".into() }));
        assert!(!out.iter().any(ProviderEvent::is_terminal));
        p.line(&update(
            "g-steer",
            json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "Two" } }),
        ));
        let out = p.line(&json!({ "jsonrpc": "2.0", "id": format!("{STEER_PREFIX}u1"), "result": { "stopReason": "end_turn", "_meta": { "usage": { "inputTokens": 5 } } } }).to_string());
        assert_eq!(
            out.last(),
            Some(&ProviderEvent::Done {
                response: "One\n\nTwo".into()
            })
        );
        assert!(matches!(out[0], ProviderEvent::Usage(u) if u.input_tokens == 15));
        assert!(!steer("g-steer", "u2", "late", |_| Ok(())));
    }

    #[test]
    fn a_subagent_has_its_own_row_and_its_text_stays_out_of_the_reply() {
        let mut p = running("g-sub", ASK);
        let note = |u: Value| {
            json!({ "jsonrpc": "2.0", "method": "_x.ai/session_notification", "params": { "sessionId": "g-sub", "update": u } }).to_string()
        };
        let row = |out: Vec<ProviderEvent>| match &out[..] {
            [ProviderEvent::Subagent(s)] => (s.status.clone(), s.activity.clone()),
            other => panic!("{other:?}"),
        };
        row(p.line(&note(json!({ "sessionUpdate": "subagent_spawned", "subagent_id": "kid", "subagent_type": "general-purpose", "description": "Read it" }))));
        assert!(
            p.line(&update(
                "kid",
                json!({ "sessionUpdate": "agent_message_chunk", "content": { "text": "secret" } })
            ))
            .is_empty()
        );
        let step = update(
            "kid",
            json!({ "sessionUpdate": "tool_call", "toolCallId": "k1", "rawInput": { "target_file": "a.txt" }, "_meta": { "x.ai/tool": { "name": "read_file" } } }),
        );
        assert_eq!(row(p.line(&step)).1, "Read a.txt");
        assert_eq!(row(p.line(&note(json!({ "sessionUpdate": "subagent_finished", "subagent_id": "kid", "status": "completed" })))).0, "done");
        let out = p.line(&done(Value::Null));
        assert_eq!(
            out.last(),
            Some(&ProviderEvent::Done {
                response: String::new()
            })
        );
    }

    #[test]
    fn the_todo_list_is_the_chats_task_list() {
        let mut p = running("g-todo", ASK);
        let out = p.line(&update("g-todo", json!({ "sessionUpdate": "plan", "entries": [
            { "content": "a", "priority": "medium", "status": "in_progress" }, { "content": "b", "status": "pending" }] })));
        assert!(
            matches!(&out[..], [ProviderEvent::Tasks { tasks }] if tasks.len() == 2 && tasks[0].status == "in_progress")
        );
    }

    #[test]
    fn a_reply_cut_short_says_why_and_other_requests_are_refused() {
        let mut p = running("g-odd", ASK);
        let out = p.line(r#"{"jsonrpc":"2.0","id":9,"method":"fs/read_text_file","params":{}}"#);
        assert_eq!(writes(&out)[0]["error"]["code"], -32601);
        let out = p.line(&answer(PROMPT, json!({ "stopReason": "max_tokens" })));
        assert!(
            matches!(out.last(), Some(ProviderEvent::Failed { error }) if error.contains("max_tokens"))
        );
        let mut p = running("g-rate", ASK);
        let out = p
            .line(r#"{"jsonrpc":"2.0","id":100,"error":{"code":-32603,"message":"Rate limited"}}"#);
        assert!(
            matches!(&out[..], [ProviderEvent::Failed { error }] if error.contains("few minutes"))
        );
        // Grok's own error text, such as a used-up plan.
        let mut p = running("g-err", ASK);
        let out = p.line(r#"{"jsonrpc":"2.0","id":100,"error":{"code":-32603,"message":"Internal error","data":"You've reached your usage limit"}}"#);
        assert!(
            matches!(&out[..], [ProviderEvent::Failed { error }] if error.contains("usage limit"))
        );
    }
}
