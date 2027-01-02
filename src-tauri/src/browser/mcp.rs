//! The browser's MCP server (T-067): one localhost Streamable-HTTP server for the whole app
//! run, started at launch, protected by a random bearer token. Claude Code (and the local
//! models that run through it) reach it with `--mcp-config <file>` on each chat command;
//! `claude_args` gives those flags. The config file holds the token and this run's port,
//! so it sits in the run's own folder (`run_dir`), which a second Central never writes to. Reuses the HTTP and JSON-RPC helpers of the
//! job orchestrator's MCP server.

use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};
use tauri::{AppHandle, Manager};

use crate::orchestrator::hub_mcp::{
    generate_hex_token, json_rpc_error, read_http_request, refuse, write_http_response,
};
use crate::providers::process::LineParser;

/// The MCP server's name; Claude Code prefixes its tools with `mcp__hub-browser__`.
const SERVER: &str = "hub-browser";

static CONFIG: OnceLock<PathBuf> = OnceLock::new();
/// Refusals for a call that can't be tied to a chat (T-125).
const UNKNOWN_RUN: &str = "The browser couldn't tell which chat this call is from: the reply has ended or the chat is still starting. Try again in the chat's next message.";
const UNTIED_CALL: &str = "The browser couldn't tell which chat this call is from: it works for one Antigravity chat at a time, and none or several are replying now.";

/// The variable a chat process carries its run id in; the config sends it as `X-Hub-Run`.
pub const RUN_ENV: &str = "CENTRAL_HUB_RUN";

/// The server's URL and bearer token, for tools that cannot take a config file (Antigravity).
static ENDPOINT: OnceLock<(String, String)> = OnceLock::new();

pub fn endpoint() -> Option<(String, String)> {
    ENDPOINT.get().cloned()
}

#[cfg(test)]
pub(crate) fn set_test_endpoint() {
    let _ = ENDPOINT.set(("http://127.0.0.1:1/mcp".into(), "tok".into()));
}

/// Flags that give a Claude Code chat the browser tools, pre-approved (the panel shows
/// everything the agent does). Empty until the server is up. Called by `add_chat_tools`.
pub fn claude_args() -> Vec<String> {
    match CONFIG.get() {
        Some(p) => vec![
            "--mcp-config".into(),
            p.to_string_lossy().into_owned(),
            "--allowedTools".into(),
            format!("mcp__{SERVER}"),
        ],
        None => Vec::new(),
    }
}

/// Gives a Grok chat the browser tools (T-230), in the request that opens its session, with the
/// run's id as Claude Code's config sends it. Called by `chats::runs::cli_start` after the other
/// servers were added.
pub fn arm_grok(parser: LineParser, run_id: &str) -> LineParser {
    let Some((url, token)) = endpoint() else {
        return parser;
    };
    let run_id = run_id.to_string();
    crate::subagents::parent::rewrite_writes(parser, move |v| {
        crate::providers::acp::add_http_server(
            v,
            SERVER,
            &url,
            &[
                ("Authorization", &format!("Bearer {token}")),
                ("X-Hub-Run", &run_id),
            ],
        );
    })
}

/// Starts the server and writes its config into `dir`, this run's own folder. Errors leave chats without the browser.
pub fn start(app: AppHandle, dir: &Path) -> Result<(), String> {
    let token = generate_hex_token()?;
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("bind: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join("browser-mcp.json");
    let cfg = json!({ "mcpServers": { SERVER: {
        "type": "http",
        "url": format!("http://127.0.0.1:{port}/mcp"),
        // Claude Code fills `${RUN_ENV}` from each chat process's environment, so every call
        // names the run, and so the chat, it came from (T-125). Empty when unset.
        "headers": {
            "Authorization": format!("Bearer {token}"),
            "X-Hub-Run": format!("${{{RUN_ENV}:-}}")
        }
    }}});
    std::fs::write(&path, serde_json::to_vec(&cfg).map_err(|e| e.to_string())?)
        .map_err(|e| format!("write config: {e}"))?;
    let _ = CONFIG.set(path);
    let _ = ENDPOINT.set((format!("http://127.0.0.1:{port}/mcp"), token.clone()));
    super::agy::init(dir);
    thread::Builder::new()
        .name("hub-browser-mcp".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let (app, token) = (app.clone(), token.clone());
                thread::spawn(move || handle(stream, &app, &token));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// One HTTP request: authenticate, parse the JSON-RPC message, answer it.
fn handle(mut stream: TcpStream, app: &AppHandle, token: &str) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(60)));
    let req = match read_http_request(&mut stream, &mut |h| {
        crate::orchestrator::hub_mcp::is_authorized(h, token)
    }) {
        Ok(r) => r,
        Err(why) => return refuse(&mut stream, why),
    };
    if req.path != "/mcp" || !req.method.eq_ignore_ascii_case("POST") {
        let _ = write_http_response(&mut stream, 404, "Not Found", "text/plain", b"not found");
        return;
    }
    let Ok(msg) = serde_json::from_slice::<Value>(&req.body) else {
        let body = json_rpc_error(Value::Null, -32700, "Parse error").to_string();
        let _ = write_http_response(
            &mut stream,
            400,
            "Bad Request",
            "application/json",
            body.as_bytes(),
        );
        return;
    };
    // Notifications carry no id and get an empty 202.
    let Some(id) = msg.get("id").cloned() else {
        let _ = write_http_response(&mut stream, 202, "Accepted", "application/json", b"");
        return;
    };
    let params = msg.get("params").cloned().unwrap_or(Value::Null);
    let reply = respond(
        app,
        id,
        msg["method"].as_str().unwrap_or(""),
        &params,
        req.hub_run.as_deref(),
    );
    let _ = write_http_response(
        &mut stream,
        200,
        "OK",
        "application/json",
        reply.to_string().as_bytes(),
    );
}

fn respond(app: &AppHandle, id: Value, method: &str, params: &Value, run: Option<&str>) -> Value {
    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2025-03-26",
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER, "version": "0.1.0" }
        }),
        "ping" => json!({}),
        "tools/list" => json!({ "tools": super::tool_definitions() }),
        "tools/call" => {
            let Some(name) = params["name"].as_str() else {
                return json_rpc_error(id, -32602, "Invalid params: missing tool name");
            };
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            // A call names its chat run; an Antigravity one names none (its config is per
            // folder), and is tied to a chat only while one Antigravity reply runs (T-125). A
            // call that can't be tied to a chat is refused: guessing is how one chat's agent
            // ended up in another chat's browser.
            let owner = app
                .state::<crate::chats::runs::ChatRuns>()
                .browser_owner(run);
            let result = match (owner, run) {
                (Some(caller), _) => super::agent_call(app, name, &args, &caller),
                (None, Some(_)) => Err(UNKNOWN_RUN.to_string()),
                (None, None) => Err(UNTIED_CALL.to_string()),
            };
            let (content, is_error) = match result {
                Ok(c) => (c, false),
                Err(e) => (vec![json!({ "type": "text", "text": e })], true),
            };
            json!({ "content": content, "isError": is_error })
        }
        _ => return json_rpc_error(id, -32601, "Method not found"),
    };
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}
