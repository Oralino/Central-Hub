//! What chats over the Agent Client Protocol share (T-110, T-230): `agy acp` and `grok agent
//! stdio` both take a second `session/prompt` while one runs. Sending the owner's message into a
//! running reply, and telling the agent its step was denied, work the same for both, by session
//! id. The two parsers (`antigravity_acp`, `grok_acp`) own everything their CLI does its own way.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{ProviderEvent, now_ms};

/// Prefix of a steer's request id: `hub-steer-<uuid>`, the uuid being the id the chat shows.
pub(super) const STEER_PREFIX: &str = "hub-steer-";

/// One JSON-RPC request line (no newline).
pub(super) fn request(id: impl Into<Value>, method: &str, params: Value) -> String {
    json!({ "jsonrpc": "2.0", "id": id.into(), "method": method, "params": params }).to_string()
}

/// Steers sent into one session's running reply that the parser hasn't settled yet. Shared
/// by the run's parser and `steer`, which `chats::runs::ChatRuns::steer` calls.
#[derive(Default)]
pub(super) struct SteerState {
    /// Steer ids (the uuids the chat shows) not yet taken by Antigravity.
    pub(super) unread: Vec<String>,
    /// Steer prompts written whose response hasn't come back.
    pub(super) outstanding: usize,
    /// The reply has ended: nothing more can be steered into it.
    pub(super) closed: bool,
    /// The owner's prompt is on the process's input, so a steer goes in after it. Set by the
    /// parser on the first line it reads after writing the prompt: the process layer writes a
    /// parser's lines before reading the next one, so the prompt is in the pipe by then.
    pub(super) prompt_sent: bool,
    /// Permission requests waiting for the owner. Antigravity takes no message meanwhile.
    pub(super) asking: usize,
    /// A message to write once the running turn has ended (`deny`); counted in `outstanding`.
    pub(super) after_turn: Option<String>,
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

/// Where the request that opens a session carries the hub's own instructions: Grok's `rules`, or
/// Antigravity's system prompt append. None for any other request. Called by `rules::deliver` and
/// `subagents::parent`, which add to them.
pub fn instructions_slot(v: &mut Value) -> Option<&mut Value> {
    if !matches!(v["method"].as_str(), Some("session/new" | "session/resume")) {
        return None;
    }
    let meta = &mut v["params"]["_meta"];
    Some(if meta["rules"].is_string() {
        &mut meta["rules"]
    } else {
        &mut meta["antigravity"]["systemPrompt"]["append"]
    })
}

/// Adds an HTTP MCP server to the request that opens a session; any other request is left alone.
/// ACP passes header values as they are, so a token is in the request itself (stdin only).
pub fn add_http_server(v: &mut Value, name: &str, url: &str, headers: &[(&str, &str)]) {
    if !matches!(v["method"].as_str(), Some("session/new" | "session/resume")) {
        return;
    }
    let headers: Vec<Value> = headers
        .iter()
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    let server = json!({ "type": "http", "name": name, "url": url, "headers": headers });
    add_servers(v, &[server]);
}

/// Adds MCP servers in ACP's own form (`servers_of`) to the request that opens a session.
pub fn add_servers(v: &mut Value, servers: &[Value]) {
    if !matches!(v["method"].as_str(), Some("session/new" | "session/resume")) {
        return;
    }
    match v["params"]["mcpServers"].as_array_mut() {
        Some(list) => list.extend_from_slice(servers),
        None => v["params"]["mcpServers"] = json!(servers),
    }
}

/// The servers of a Claude Code style `{"mcpServers": {name: {...}}}` file, in ACP's form: a list,
/// with variables and headers as name and value pairs. Called for a build-job worker.
pub fn servers_of(config: &str) -> Result<Vec<Value>, String> {
    let v: Value = serde_json::from_str(config)
        .map_err(|e| format!("The job's MCP server list is not valid JSON: {e}."))?;
    let pairs = |m: &Value| -> Vec<Value> {
        m.as_object()
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| Some(json!({ "name": k, "value": v.as_str()? })))
            .collect()
    };
    Ok(v["mcpServers"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(name, s)| {
            if let Some(url) = s["url"].as_str() {
                let kind = if s["type"] == "sse" { "sse" } else { "http" };
                return Some(json!({ "type": kind, "name": name, "url": url, "headers": pairs(&s["headers"]) }));
            }
            let args = s["args"].as_array().cloned().unwrap_or_default();
            Some(json!({ "name": name, "command": s["command"].as_str()?, "args": args, "env": pairs(&s["env"]) }))
        })
        .collect())
}

/// Lets `steer` and `deny` reach the reply of `session_id`. Called by a parser once its session
/// is open; undone by `close_steers`.
pub(super) fn open_steers(session_id: &str) -> Arc<Mutex<SteerState>> {
    let state = Arc::new(Mutex::new(SteerState::default()));
    STEERS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(session_id.to_string(), Arc::clone(&state));
    state
}

/// The reply has ended: nothing more goes into it. A newer reply's entry for the same session
/// stays.
pub(super) fn close_steers(session_id: &str, state: &Arc<Mutex<SteerState>>) {
    state.lock().unwrap_or_else(|e| e.into_inner()).closed = true;
    if let Some(map) = STEERS.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
        && map.get(session_id).is_some_and(|s| Arc::ptr_eq(s, state))
    {
        map.remove(session_id);
    }
}

/// A JSON-RPC message for the agent, as the event `process::start_interactive_plain` writes.
pub(super) fn write(v: Value) -> ProviderEvent {
    write_line(v.to_string())
}

pub(super) fn write_line(line: String) -> ProviderEvent {
    ProviderEvent::Write { line }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_servers_file_becomes_acps_list_and_joins_only_the_opening_request() {
        let servers = servers_of(
            r#"{"mcpServers":{"a":{"command":"node","args":["x.js"],"env":{"K":"v"}},"b":{"type":"http","url":"http://u","headers":{"H":"1"}},"c":{}}}"#,
        )
        .unwrap();
        assert_eq!(servers.len(), 2);
        assert_eq!(servers[0]["env"], json!([{ "name": "K", "value": "v" }]));
        assert_eq!(servers[1]["headers"][0]["value"], "1");
        assert!(servers_of("oops").is_err());

        let mut open = json!({ "method": "session/new", "params": { "mcpServers": [] } });
        add_servers(&mut open, &servers);
        add_http_server(
            &mut open,
            "hub",
            "http://h",
            &[("Authorization", "Bearer t")],
        );
        assert_eq!(open["params"]["mcpServers"].as_array().unwrap().len(), 3);
        let mut prompt = json!({ "method": "session/prompt", "params": {} });
        add_http_server(&mut prompt, "hub", "http://h", &[]);
        assert_eq!(prompt["params"], json!({}));
    }

    #[test]
    fn instructions_go_where_each_agent_reads_them() {
        let mut grok = json!({ "method": "session/new", "params": { "_meta": { "rules": "guide", "yoloMode": false } } });
        *instructions_slot(&mut grok).unwrap() = json!("more");
        assert_eq!(grok["params"]["_meta"]["rules"], "more");
        let mut agy = json!({ "method": "session/resume", "params": { "_meta": { "antigravity": { "systemPrompt": { "append": "g" } } } } });
        assert_eq!(instructions_slot(&mut agy).unwrap(), "g");
        assert!(instructions_slot(&mut json!({ "method": "session/prompt" })).is_none());
    }
}
