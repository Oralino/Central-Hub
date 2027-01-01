//! The hub agents MCP server (T-130): one localhost Streamable HTTP endpoint for the whole app,
//! started on first use. Each parent run's token (from `Subagents::open_parent`) says which chat
//! calls; an unknown token is refused. Request parsing and limits are the hub tools'
//! (`orchestrator::hub_mcp`), as for the approval server.

use std::cell::RefCell;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};

use serde_json::{Value, json};

use super::Subagents;
use super::ToolSets;
use super::own_agents::{self, Asker};
use super::parent::TOOLS;
use crate::chats::moves;
use crate::extensions::suggest;
use crate::orchestrator::hub_mcp::{bearer_token, json_rpc_error, serve_json_rpc_streaming};

/// Connections served at once; each `hub_wait_subagent` holds one while it waits.
const MAX_ACTIVE_CONNECTIONS: usize = 64;

/// The running server; dropping it stops the accept loop.
pub struct AgentsServer {
    port: u16,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl AgentsServer {
    /// Binds `127.0.0.1:<random port>` and serves `subs`' parents.
    pub fn start(subs: Subagents) -> Result<Self, String> {
        let fail = |e: std::io::Error| format!("Couldn't start the subagents server: {e}");
        let listener = TcpListener::bind("127.0.0.1:0").map_err(fail)?;
        let port = listener.local_addr().map_err(fail)?.port();
        let shutdown = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&shutdown);
        let thread = thread::Builder::new()
            .name("hub-agents".into())
            .spawn(move || accept_loop(listener, subs, flag))
            .map_err(fail)?;
        Ok(Self {
            port,
            shutdown,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for AgentsServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn accept_loop(listener: TcpListener, subs: Subagents, shutdown: Arc<AtomicBool>) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_ACTIVE_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let subs = subs.clone();
        let active = Arc::clone(&active);
        thread::spawn(move || {
            struct Release(Arc<AtomicUsize>);
            impl Drop for Release {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _release = Release(active);
            let token: RefCell<Option<String>> = RefCell::new(None);
            serve_json_rpc_streaming(
                stream,
                &mut |header| {
                    let found = bearer_token(header)
                        .filter(|t| subs.is_parent(t))
                        .map(str::to_string);
                    let ok = found.is_some();
                    *token.borrow_mut() = found;
                    ok
                },
                &mut |path, body| {
                    (path == own_agents::HOOK_PATH).then(|| match subs.enabled() {
                        true => own_agents::check(Asker::Claude, body),
                        // Turned off while the chat's process still runs.
                        false => json!({}),
                    })
                },
                &mut |method, params| {
                    let token = token.borrow();
                    method == "tools/call"
                        && params["name"] == "hub_wait_subagent"
                        && token.as_deref().is_some_and(|t| subs.streams_waits(t))
                },
                &mut |id, method, params| {
                    let token = token.borrow().clone().unwrap_or_default();
                    dispatch(&subs, &token, id, method, params)
                },
            );
        });
    }
}

/// One JSON-RPC call from a parent run.
pub(crate) fn dispatch(
    subs: &Subagents,
    token: &str,
    id: Value,
    method: &str,
    params: Value,
) -> Value {
    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": params["protocolVersion"].as_str().unwrap_or("2025-03-26"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "central-hub-agents", "version": "0.1.0" },
                "instructions": instructions(subs.tool_sets(token))
            }
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => {
            json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools_for(subs.tool_sets(token)) } })
        }
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            if !names_for(subs.tool_sets(token)).contains(&name) {
                return json_rpc_error(id, -32602, "Invalid params: unknown tool");
            }
            let (text, is_error) = match subs.call(token, name, &params["arguments"]) {
                Ok(t) => (t, false),
                Err(e) => (e, true),
            };
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "content": [{ "type": "text", "text": text }], "isError": is_error }
            })
        }
        // Notifications and anything else.
        other => json_rpc_error(id, -32601, &format!("Method not found: {other}")),
    }
}

const TEAM_INSTRUCTIONS: &str = "The user's team: other AI models (Claude, Gemini, GPT, local models) they set up in Central's Roster to work for you as writers, reviewers or QA. You lead. Do the work yourself unless a member clearly pays: each one starts without your context and adds its own cost. Good uses: an independent review of finished work, searches or test runs with long output you don't need to see, and separate parts that can be done at the same time. Not for small edits, files you have already read, or steps that depend on this conversation. One member per job is usually enough. What the user or their rules ask for comes first. When they name an agent of another tool, such as code-reviewer or qa-checker, start the nearest member here with that agent's instructions in the task. For a review, prefer a member from another provider than your own. Call hub_list_models first to see who is on the team, what each may do and how much quota each has — never pick one listed as unable to work. In git repos every writer works in its own isolated worktree; if a member fails or runs out of quota, hub_wait_subagent returns its handoff, worktree path, branch, changed files, and which members still have quota left so you can continue the work with continue_from on another member or finish it yourself. If the team's token budget runs out, follow what hub_wait_subagent says about the remaining work.";

/// What the agent is told when it connects, for the tool sets its reply has.
fn instructions(has: ToolSets) -> String {
    [
        has.team.then_some(TEAM_INSTRUCTIONS),
        has.extensions.then_some(suggest::INSTRUCTIONS),
        has.branch.then(|| moves::instructions(has.own_folder)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("\n\n")
}

fn names_for(has: ToolSets) -> Vec<&'static str> {
    let mut names = Vec::new();
    if has.team {
        names.extend(TOOLS);
    }
    if has.extensions {
        names.extend(suggest::TOOLS);
    }
    if has.branch {
        names.extend(moves::TOOLS);
    }
    names
}

fn tools_for(has: ToolSets) -> Vec<Value> {
    let mut tools = Vec::new();
    if has.team {
        tools.extend(tool_definitions().as_array().cloned().unwrap_or_default());
    }
    if has.extensions {
        tools.extend(suggest::tool_definitions());
    }
    if has.branch {
        tools.extend(moves::tool_definitions());
    }
    tools
}

/// The team's four tools, described for the agent that calls them.
pub fn tool_definitions() -> Value {
    json!([
        {
            "name": "hub_list_models",
            "description": "Lists the user's team for this chat: each member's id, role, model and remaining plan quota, plus this chat's limits and remaining token budget. Call it before hub_start_subagent and avoid members listed as unable to work.",
            "inputSchema": { "type": "object", "properties": {} },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "hub_start_subagent",
            "description": "Starts a team member on a task as a subagent and returns the subagent's id at once; then call hub_wait_subagent. Worth its cost for an independent review, work with long output you don't need, or parts that can run at the same time; otherwise do it yourself, unless the user or their rules ask for one. The subagent sees only `task` (plus an automatic handoff when `continue_from` is set), the project's and the owner's rules, and the `diff` you ask for, so include everything else it needs: the files, the question and the answer format you want. A member's role decides what it may do: reviewers and QA are read only; writers may edit files and each gets its own git worktree. Pass `continue_from` with a failed/stopped subagent's id to hand off its progress and reuse its worktree with the same or another member, or with a finished reviewer's or qa's id to ask it a follow-up (such as checking your fix): it remembers its earlier work, so that costs less than a new one.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "member": { "type": "string", "description": "A member's id from hub_list_models, e.g. gemini-coder" },
                    "diff": {
                        "type": "object",
                        "description": "For work on changes, such as a review: Central runs git diff in this chat's folder and adds it to the task, without lock files, generated files and files that may hold secrets. Don't paste the diff yourself. Without head: everything since base, uncommitted changes included. With head: what head changed since it left base.",
                        "properties": {
                            "base": { "type": "string", "description": "Branch or commit. Default HEAD." },
                            "head": { "type": "string", "description": "Branch or commit." },
                            "paths": { "type": "array", "items": { "type": "string" }, "description": "Only these files or folders." }
                        }
                    },
                    "task": { "type": "string", "description": "The whole brief for the subagent (or what remains to finish when continuing)." },
                    "title": { "type": "string", "description": "A few words shown to the owner." },
                    "continue_from": { "type": "string", "description": "Optional id (hub-...) of a failed or stopped subagent to continue from (its handoff is added and a writer's worktree reused), or of a finished reviewer or QA for a follow-up with the same member." }
                },
                "required": ["member", "task"]
            }
        },
        {
            "name": "hub_wait_subagent",
            "description": "Waits for a subagent you started. Returns its final answer once it finishes, or says it is still running with its latest step; call again to keep waiting.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "timeout_seconds": { "type": "integer", "minimum": 1, "maximum": 300, "description": "Leave it out unless you must check sooner: each early return costs you a turn." }
                },
                "required": ["id"]
            },
            "annotations": { "readOnlyHint": true }
        },
        {
            "name": "hub_cancel_subagent",
            "description": "Stops a subagent you started.",
            "inputSchema": {
                "type": "object",
                "properties": { "id": { "type": "string" } },
                "required": ["id"]
            }
        }
    ])
}
