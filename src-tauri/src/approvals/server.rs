//! The approval MCP server (T-065): one localhost Streamable HTTP endpoint for the whole app,
//! started on first use, with the `approve` tool Claude Code calls through
//! `--permission-prompt-tool`. Each run's config carries its own random bearer token (never
//! logged); the token is how the server knows which chat or worker asks, so a run can't speak
//! for another. Request parsing and limits are the hub tools' (`orchestrator::hub_mcp`).

use std::cell::RefCell;
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};

use serde_json::{Value, json};

use super::{Broker, Decision};
use crate::orchestrator::hub_mcp::{bearer_token, json_rpc_error, serve_json_rpc};
use crate::providers::claude_cli::APPROVAL_TOOL;

/// Connections served at once; each waiting request holds one.
const MAX_ACTIVE_CONNECTIONS: usize = 64;

/// The running server; dropping it stops the accept loop.
pub struct ApprovalServer {
    port: u16,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ApprovalServer {
    /// Binds `127.0.0.1:<random port>` and serves requests for `broker`'s runs.
    pub fn start(broker: Broker) -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Couldn't start the approval server: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Couldn't start the approval server: {e}"))?
            .port();
        let shutdown = Arc::new(AtomicBool::new(false));
        let loop_shutdown = Arc::clone(&shutdown);
        let thread = thread::Builder::new()
            .name("hub-approvals".into())
            .spawn(move || accept_loop(listener, broker, loop_shutdown))
            .map_err(|e| format!("Couldn't start the approval server: {e}"))?;
        Ok(Self {
            port,
            shutdown,
            thread: Some(thread),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// False once the accept loop has ended (it then gets started again on next use).
    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for ApprovalServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        // Wakes the blocking accept so the loop sees the flag.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn accept_loop(listener: TcpListener, broker: Broker, shutdown: Arc<AtomicBool>) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        let Ok(stream) = stream else { continue };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_ACTIVE_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            continue; // dropping the stream closes it
        }
        let broker = broker.clone();
        let active = Arc::clone(&active);
        thread::spawn(move || {
            struct Release(Arc<AtomicUsize>);
            impl Drop for Release {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _release = Release(active);
            handle(stream, &broker);
        });
    }
}

fn handle(stream: TcpStream, broker: &Broker) {
    let session: RefCell<Option<String>> = RefCell::new(None);
    serve_json_rpc(
        stream,
        &mut |header| {
            let found = bearer_token(header).and_then(|t| broker.session_for_token(t));
            let ok = found.is_some();
            *session.borrow_mut() = found;
            ok
        },
        &mut |id, method, params| {
            let session = session.borrow().clone().unwrap_or_default();
            dispatch(broker, &session, id, method, params)
        },
    );
}

/// One JSON-RPC call from an authorised run. `tools/call approve` blocks until the owner
/// answers, the run ends or the request times out.
pub(crate) fn dispatch(
    broker: &Broker,
    session: &str,
    id: Value,
    method: &str,
    params: Value,
) -> Value {
    match method {
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2025-03-26",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "central-hub-approval", "version": "0.1.0" }
            }
        }),
        "ping" => json!({ "jsonrpc": "2.0", "id": id, "result": {} }),
        "tools/list" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": { "tools": [{
                "name": APPROVAL_TOOL,
                "description": "Asks the Central Hub owner to allow or deny one tool call.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "tool_name": { "type": "string" },
                        "input": { "type": "object" },
                        "tool_use_id": { "type": "string" }
                    },
                    "required": ["tool_name", "input"]
                }
            }] }
        }),
        "tools/call" => {
            if params.get("name").and_then(Value::as_str) != Some(APPROVAL_TOOL) {
                return json_rpc_error(id, -32602, "Invalid params: unknown tool");
            }
            let args = &params["arguments"];
            let Some(tool_name) = args.get("tool_name").and_then(Value::as_str) else {
                return json_rpc_error(id, -32602, "Invalid params: missing tool_name");
            };
            let input = match args.get("input") {
                Some(Value::Null) | None => json!({}),
                Some(v) => v.clone(),
            };
            let decision = broker.request(session, tool_name, input).wait();
            json!({ "jsonrpc": "2.0", "id": id, "result": call_result(&decision) })
        }
        other => json_rpc_error(id, -32601, &format!("Method not found: {other}")),
    }
}

/// The MCP tool result for a decision: one text block holding the permission JSON.
pub(crate) fn call_result(decision: &Decision) -> Value {
    json!({
        "content": [{ "type": "text", "text": decision.to_prompt_json().to_string() }],
        "isError": false
    })
}
