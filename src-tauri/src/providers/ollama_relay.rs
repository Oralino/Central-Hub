//! The shaping relay between Claude Code and Ollama (T-040). Claude Code sends its system
//! prompt as several blocks; Ollama makes each one its own system message, and chat templates
//! like Qwen's refuse any system message after the first (Ollama answers 500). The relay takes
//! Claude Code's `POST /v1/messages`, reshapes the body as the owner's Agent Progress Mod does
//! (`shapeForOllama`), forwards it to Ollama and copies Ollama's answer back byte for byte, so
//! the SSE stream arrives token by token and unchanged.
//!
//! One relay per hub, started on first use by `claude_backend::apply` (chats and build-job
//! workers on Ollama). It's a thread of the hub, not a child process, so it ends with the hub and
//! can't be orphaned. It listens on `127.0.0.1` only, on a random port, and serves a request only
//! when it carries a token the hub gave a child (`endpoint`); tokens are never logged.

use std::collections::HashSet;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::orchestrator::hub_mcp::{
    close_cleanly, constant_time_eq, find_header_end, generate_hex_token,
};

const MAX_HEADER_BYTES: usize = 64 * 1024;
/// Claude Code sends the whole conversation with each request; images make it large.
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_ACTIVE_CONNECTIONS: usize = 32;
/// For reading the request; the answer has no timeout, since a big prompt can take minutes on a
/// local model before the first token. A stopped chat closes its socket, which ends the answer.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The text Claude Code's billing block starts with; it changes every request, so it breaks
/// Ollama's prefix cache, and Ollama has no use for it.
const BILLING_PREFIX: &str = "x-anthropic-billing-header:";
/// Fields only Anthropic reads; they carry account and session ids Ollama doesn't need.
const CLAUDE_ONLY_FIELDS: [&str; 5] = [
    "metadata",
    "data_flow",
    "diagnostics",
    "context_management",
    "thread",
];

/// A running relay: its port, the tokens it accepts, and the Ollama it forwards to.
pub struct Relay {
    port: u16,
    tokens: Arc<Mutex<HashSet<String>>>,
    /// Cleared when the accept thread ends, so `endpoint` starts a new relay.
    alive: Arc<AtomicBool>,
}

impl Relay {
    /// Binds `127.0.0.1:0` and starts the accept thread, forwarding to `upstream` (an
    /// `http://host:port` base, as `ollama::normalize_base_url` gives it).
    pub fn start(upstream: &str) -> Result<Relay, String> {
        let upstream = upstream
            .trim_end_matches('/')
            .strip_prefix("http://")
            .ok_or("The relay only forwards to a local http:// Ollama.")?
            .to_string();
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Couldn't start the Ollama relay: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Couldn't start the Ollama relay: {e}"))?
            .port();
        let tokens = Arc::new(Mutex::new(HashSet::new()));
        let alive = Arc::new(AtomicBool::new(true));
        let loop_tokens = Arc::clone(&tokens);
        let loop_alive = Arc::clone(&alive);
        std::thread::Builder::new()
            .name("ollama-relay".into())
            .spawn(move || {
                // Cleared on drop, so an accept loop that ends or panics is noticed.
                struct Alive(Arc<AtomicBool>);
                impl Drop for Alive {
                    fn drop(&mut self) {
                        self.0.store(false, Ordering::SeqCst);
                    }
                }
                let _alive = Alive(loop_alive);
                accept_loop(listener, upstream, loop_tokens);
            })
            .map_err(|e| format!("Couldn't start the Ollama relay: {e}"))?;
        Ok(Relay {
            port,
            tokens,
            alive,
        })
    }

    /// The base URL a Claude Code child gets as `ANTHROPIC_BASE_URL`.
    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// A new random token the relay accepts from now on, for one child.
    pub fn issue_token(&self) -> Result<String, String> {
        let token = generate_hex_token()?;
        self.tokens
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(token.clone());
        Ok(token)
    }
}

/// The hub's one relay, started on first use.
static SHARED: Mutex<Option<Arc<Relay>>> = Mutex::new(None);

/// The relay's base URL and a fresh token for one Claude Code child, starting the relay the
/// first time (or again, if its accept thread ended). Called by `claude_backend::apply` for
/// `Backend::Ollama`.
pub fn endpoint() -> Result<(String, String), String> {
    let relay = {
        let mut shared = SHARED.lock().unwrap_or_else(|e| e.into_inner());
        match shared.as_ref().filter(|r| r.alive.load(Ordering::SeqCst)) {
            Some(r) => Arc::clone(r),
            None => {
                let r = Arc::new(Relay::start(&super::ollama::normalize_base_url(None))?);
                *shared = Some(Arc::clone(&r));
                r
            }
        }
    };
    Ok((relay.base_url(), relay.issue_token()?))
}

/// Reshapes one Claude Code request body for Ollama, in place, by the same rules as the Agent
/// Progress Mod's `shapeForOllama`: one system string (billing block dropped, system messages
/// from the conversation folded in), no Claude-only fields, no `thinking`, and only tools Ollama
/// can run. Fails only for a web search limited to some domains, which Ollama can't do.
pub fn shape(body: &mut Value) -> Result<(), String> {
    let Some(obj) = body.as_object_mut() else {
        return Err("The request body isn't a JSON object.".into());
    };

    if let Some(Value::Array(blocks)) = obj.get("system") {
        let joined = blocks
            .iter()
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .filter(|t| !t.is_empty() && !t.starts_with(BILLING_PREFIX))
            .collect::<Vec<_>>()
            .join("\n\n");
        obj.insert("system".into(), Value::String(joined));
    }

    if let Some(Value::Array(messages)) = obj.get_mut("messages") {
        let is_system = |m: &Value| m.get("role").and_then(Value::as_str) == Some("system");
        if messages.iter().any(is_system) {
            let extra: Vec<String> = messages
                .iter()
                .filter(|m| is_system(m))
                .map(text_of)
                .filter(|t| !t.is_empty())
                .collect();
            messages.retain(|m| !is_system(m));
            let top = obj
                .get("system")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let all: Vec<String> = std::iter::once(top)
                .chain(extra)
                .filter(|t| !t.is_empty())
                .collect();
            obj.insert("system".into(), Value::String(all.join("\n\n")));
        }
    }

    for key in CLAUDE_ONLY_FIELDS {
        obj.remove(key);
    }
    // Claude Code asks for its own kind of thinking, which local templates can refuse; the
    // effort `claude_backend::apply` pins (medium) stays in `output_config`.
    obj.remove("thinking");

    if let Some(Value::Array(tools)) = obj.get_mut("tools") {
        let mut kept = Vec::with_capacity(tools.len());
        for mut tool in tools.drain(..) {
            let web_search = tool
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|t| t.starts_with("web_search"));
            if web_search {
                if let Some(t) = tool.as_object_mut() {
                    for key in ["allowed_domains", "blocked_domains"] {
                        if t.get(key)
                            .and_then(Value::as_array)
                            .is_some_and(|l| !l.is_empty())
                        {
                            return Err(
                                "Ollama's web search can't be limited to some domains.".into()
                            );
                        }
                        t.remove(key);
                    }
                }
                kept.push(tool);
            } else if tool.get("input_schema").is_some() {
                kept.push(tool);
            }
        }
        *tools = kept;
    }
    Ok(())
}

/// A message's text blocks joined; other blocks left out. Used to fold system messages.
fn text_of(m: &Value) -> String {
    match m.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

fn accept_loop(listener: TcpListener, upstream: String, tokens: Arc<Mutex<HashSet<String>>>) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_ACTIVE_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            let _ = reply_error(
                &mut stream,
                503,
                "Service Unavailable",
                "The relay is busy.",
            );
            continue;
        }
        let upstream = upstream.clone();
        let tokens = Arc::clone(&tokens);
        let active = Arc::clone(&active);
        // If no thread can be made, the closure (and with it the slot and socket) is dropped.
        let _ = std::thread::Builder::new().spawn(move || {
            // Released on drop, so a panicking handler still frees its slot.
            struct Slot(Arc<AtomicUsize>);
            impl Drop for Slot {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _slot = Slot(active);
            handle(stream, &upstream, &tokens);
        });
    }
}

/// One request read from Claude Code.
struct Request {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// Why a request was refused, as the HTTP status and a message for Claude Code to show.
type Refusal = (u16, &'static str, String);

/// Serves one connection: read, check, shape, forward, copy the answer back.
fn handle(mut client: TcpStream, upstream: &str, tokens: &Mutex<HashSet<String>>) {
    let _ = client.set_write_timeout(Some(REQUEST_TIMEOUT));
    let req = match read_request(&mut client, tokens) {
        Ok(Some(r)) => r,
        Ok(None) => return,
        Err((status, reason, msg)) => {
            // Refused with its body mostly unread.
            if reply_error(&mut client, status, reason, &msg).is_ok() {
                close_cleanly(&mut client);
            }
            return;
        }
    };
    let body = match shape_body(&req) {
        Ok(b) => b,
        Err((status, reason, msg)) => {
            let _ = reply_error(&mut client, status, reason, &msg);
            return;
        }
    };
    // Ollama isn't updated while it answers, nor asked while it is updated (T-132).
    let _tool = match crate::tools::gate::enter_ollama() {
        Ok(t) => t,
        Err(e) => {
            let _ = reply_error(&mut client, 503, "Service Unavailable", &format!("{e}."));
            return;
        }
    };
    let mut up = match connect(upstream) {
        Ok(s) => s,
        Err(e) => {
            let msg = format!("Ollama isn't reachable at http://{upstream} ({e}).");
            let _ = reply_error(&mut client, 502, "Bad Gateway", &msg);
            return;
        }
    };
    let mut head = format!(
        "POST {} HTTP/1.1\r\nHost: {upstream}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        req.path,
        body.len()
    );
    for name in ["anthropic-version", "anthropic-beta", "accept"] {
        if let Some(v) = req.header(name) {
            head.push_str(&format!("{name}: {v}\r\n"));
        }
    }
    head.push_str("\r\n");
    if up
        .write_all(head.as_bytes())
        .and_then(|_| up.write_all(&body))
        .is_err()
    {
        let _ = reply_error(
            &mut client,
            502,
            "Bad Gateway",
            "Ollama closed the connection.",
        );
        return;
    }
    // The answer may take minutes and is streamed, so no timeouts from here on. If Claude Code
    // goes away (a stopped chat), the watcher closes the upstream socket, which makes Ollama
    // stop generating; when the answer ends, closing the client ends the watcher.
    let _ = client.set_read_timeout(None);
    let _ = client.set_write_timeout(None);
    if let (Ok(mut probe), Ok(up_handle)) = (client.try_clone(), up.try_clone()) {
        std::thread::spawn(move || {
            let mut b = [0u8; 256];
            while matches!(probe.read(&mut b), Ok(n) if n > 0) {}
            let _ = up_handle.shutdown(Shutdown::Both);
        });
    }
    let _ = copy_unbuffered(&mut up, &mut client);
    let _ = client.shutdown(Shutdown::Both);
    let _ = up.shutdown(Shutdown::Both);
}

/// Copies every byte as it arrives (each read is written at once), so a streamed answer
/// isn't held back. `std::io::copy` would do the same on sockets, but this keeps it explicit.
fn copy_unbuffered(from: &mut TcpStream, to: &mut TcpStream) -> std::io::Result<()> {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => to.write_all(&buf[..n])?,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
}

fn connect(upstream: &str) -> std::io::Result<TcpStream> {
    let addr = upstream
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| std::io::Error::new(ErrorKind::NotFound, "no address"))?;
    TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
}

/// Checks the token, path and method from the head alone, so nothing of the body is read or
/// kept for a request the relay won't serve. Called by `read_request`.
fn check_head(req: &Request, tokens: &Mutex<HashSet<String>>) -> Result<(), Refusal> {
    let provided = req
        .header("authorization")
        .and_then(|v| {
            let (scheme, rest) = v.split_once(' ')?;
            scheme.eq_ignore_ascii_case("bearer").then_some(rest.trim())
        })
        .or_else(|| req.header("x-api-key").map(str::trim))
        .unwrap_or_default();
    let known = tokens
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|t| constant_time_eq(t.as_bytes(), provided.as_bytes()));
    if !known {
        return Err((
            401,
            "Unauthorized",
            "The relay didn't recognise this session.".into(),
        ));
    }
    if req.path != "/v1/messages" && req.path != "/v1/messages/count_tokens" {
        return Err((
            404,
            "Not Found",
            "The relay only serves /v1/messages.".into(),
        ));
    }
    if req.method != "POST" {
        return Err((
            405,
            "Method Not Allowed",
            "The relay only takes POST.".into(),
        ));
    }
    Ok(())
}

/// Parses and shapes a checked request's body for Ollama.
fn shape_body(req: &Request) -> Result<Vec<u8>, Refusal> {
    let mut body: Value = serde_json::from_slice(&req.body).map_err(|_| {
        (
            400,
            "Bad Request",
            "The request body isn't JSON.".to_string(),
        )
    })?;
    shape(&mut body).map_err(|e| (400, "Bad Request", e))?;
    serde_json::to_vec(&body).map_err(|e| (500, "Internal Server Error", e.to_string()))
}

/// Reads one request within `REQUEST_TIMEOUT` overall; `Ok(None)` when the client closed
/// without sending one. The head is checked (`check_head`) before any of the body is read.
fn read_request(
    stream: &mut TcpStream,
    tokens: &Mutex<HashSet<String>>,
) -> Result<Option<Request>, Refusal> {
    let bad = |m: &str| (400, "Bad Request", m.to_string());
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    // Each read may wait only for what's left of the deadline, so a client trickling bytes
    // can't hold a connection slot for longer than that.
    let read = |stream: &mut TcpStream, chunk: &mut [u8]| -> Result<usize, Refusal> {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err((408, "Request Timeout", "The request took too long.".into()));
        }
        let _ = stream.set_read_timeout(Some(left));
        stream.read(chunk).map_err(|e| match e.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut => {
                (408, "Request Timeout", "The request took too long.".into())
            }
            _ => (400, "Bad Request", "The connection failed.".into()),
        })
    };
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(bad("The request headers are too large."));
        }
        match read(stream, &mut chunk) {
            Ok(0) if buf.is_empty() => return Ok(None),
            Ok(0) => return Err(bad("The request ended early.")),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) if buf.is_empty() => return Ok(None),
            Err(e) => return Err(e),
        }
    };
    let head = std::str::from_utf8(&buf[..header_end]).map_err(|_| bad("Headers aren't UTF-8."))?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let method = first.next().unwrap_or_default().to_string();
    let target = first.next().unwrap_or_default();
    // Claude Code adds `?beta=true`; Ollama doesn't need it.
    let path = target.split('?').next().unwrap_or_default().to_string();
    if method.is_empty() || !path.starts_with('/') {
        return Err(bad("Malformed request line."));
    }
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let find = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    if find("transfer-encoding").is_some() {
        return Err((
            411,
            "Length Required",
            "Send the body with a Content-Length.".into(),
        ));
    }
    let len = match find("content-length") {
        Some(v) => v.parse::<usize>().map_err(|_| bad("Bad Content-Length."))?,
        None => 0,
    };
    if len > MAX_BODY_BYTES {
        return Err((
            413,
            "Payload Too Large",
            "The request is over 32 MiB.".into(),
        ));
    }
    let mut req = Request {
        method,
        path,
        headers,
        body: buf[header_end + 4..].to_vec(),
    };
    check_head(&req, tokens)?;
    if req.body.len() > len {
        return Err(bad("More body than Content-Length."));
    }
    // Grown as bytes arrive, never reserved from the declared length.
    let body = &mut req.body;
    while body.len() < len {
        match read(stream, &mut chunk)? {
            0 => return Err(bad("The request body ended early.")),
            n => {
                if body.len() + n > len {
                    return Err(bad("More body than Content-Length."));
                }
                body.extend_from_slice(&chunk[..n]);
            }
        }
    }
    Ok(Some(req))
}

/// An error in the Messages API's own shape, so Claude Code shows the message.
fn reply_error(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    message: &str,
) -> std::io::Result<()> {
    let kind = match status {
        401 => "authentication_error",
        404 => "not_found_error",
        413 => "request_too_large",
        400 | 405 | 408 | 411 => "invalid_request_error",
        _ => "api_error",
    };
    let body = json!({"type": "error", "error": {"type": kind, "message": message}}).to_string();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// Modelled on a real Claude Code 2.x request (structure only, no account data): billing
    /// block first, the system prompt in several cached blocks, a system reminder inside the
    /// conversation, Claude-only fields, thinking, and a server tool without `input_schema`.
    fn claude_code_body() -> Value {
        json!({
            "model": "qwen38-27b-64k",
            "max_tokens": 32000,
            "stream": true,
            "system": [
                {"type": "text", "text": "x-anthropic-billing-header: cc_version=2.1; cch=abc;"},
                {"type": "text", "text": "You are Claude Code.", "cache_control": {"type": "ephemeral"}},
                {"type": "text", "text": ""},
                {"type": "text", "text": "Environment: Windows.", "cache_control": {"type": "ephemeral"}}
            ],
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "Read NOTE.txt"}]},
                {"role": "system", "content": [{"type": "text", "text": "Reminder: be brief."}]},
                {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "NOTE.txt"}}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "LIGHTHOUSE-42"}]}
            ],
            "tools": [
                {"name": "Read", "description": "Read a file", "input_schema": {"type": "object"}},
                {"name": "advisor", "type": "advisor_20260301"},
                {"name": "web_search", "type": "web_search_20250305", "allowed_domains": []}
            ],
            "metadata": {"user_id": "user_x_account_y_session_z"},
            "context_management": {"edits": []},
            "thinking": {"type": "adaptive"},
            "output_config": {"effort": "medium"}
        })
    }

    #[test]
    fn shapes_a_claude_code_request_like_the_mod() {
        let mut body = claude_code_body();
        shape(&mut body).unwrap();
        assert_eq!(
            body["system"],
            "You are Claude Code.\n\nEnvironment: Windows.\n\nReminder: be brief."
        );
        let roles: Vec<&str> = body["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["role"].as_str().unwrap())
            .collect();
        assert_eq!(roles, ["user", "assistant", "user"]);
        for key in ["metadata", "context_management", "thinking"] {
            assert!(body.get(key).is_none(), "{key}");
        }
        let names: Vec<&str> = body["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ["Read", "web_search"]);
        assert!(body["tools"][1].get("allowed_domains").is_none());
        assert_eq!(body["output_config"]["effort"], "medium");
        assert_eq!(body["model"], "qwen38-27b-64k");
        assert_eq!(body["stream"], true);
    }

    #[test]
    fn a_string_system_and_plain_messages_pass_unchanged() {
        let mut body = json!({"model": "m", "system": "Be kind.", "messages": [{"role": "user", "content": "hi"}]});
        let before = body.clone();
        shape(&mut body).unwrap();
        assert_eq!(body, before);
    }

    #[test]
    fn a_system_message_with_no_top_system_becomes_it() {
        let mut body = json!({"messages": [{"role": "system", "content": "Rules."}, {"role": "user", "content": "hi"}]});
        shape(&mut body).unwrap();
        assert_eq!(body["system"], "Rules.");
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_domain_limited_web_search_is_refused() {
        let mut body =
            json!({"tools": [{"type": "web_search_20250305", "allowed_domains": ["a.com"]}]});
        assert!(shape(&mut body).unwrap_err().contains("domains"));
        assert!(shape(&mut json!([1])).is_err());
    }

    /// A fake Ollama: accepts one connection, sends what it read over `seen`, then answers
    /// with `answer` (or holds the connection open when `hold`, reporting when it closes).
    fn fake_ollama(answer: &'static [u8], hold: bool) -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let n = s.read(&mut chunk).unwrap_or(0);
                buf.extend_from_slice(&chunk[..n]);
                if n == 0 || serde_json::from_slice::<Value>(body_of(&buf)).is_ok() {
                    break;
                }
            }
            tx.send(String::from_utf8_lossy(&buf).into_owned()).unwrap();
            s.write_all(answer).unwrap();
            if hold {
                let closed = matches!(s.read(&mut chunk), Ok(0) | Err(_));
                tx.send(format!("closed={closed}")).unwrap();
            }
        });
        (base, rx)
    }

    fn body_of(raw: &[u8]) -> &[u8] {
        find_header_end(raw).map_or(&[], |p| &raw[p + 4..])
    }

    fn send(port: u16, request: &str) -> TcpStream {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        s.write_all(request.as_bytes()).unwrap();
        s
    }

    fn post(path: &str, auth: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: x\r\nAuthorization: {auth}\r\nanthropic-version: 2023-06-01\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    const SSE: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n1d\r\nevent: ping\ndata: {\"a\":1}\n\n\r\n0\r\n\r\n";

    #[test]
    fn forwards_the_shaped_body_and_copies_the_stream_back_unchanged() {
        let (base, seen) = fake_ollama(SSE, false);
        let relay = Relay::start(&base).unwrap();
        let token = relay.issue_token().unwrap();
        let body = claude_code_body().to_string();
        let mut s = send(
            relay.port,
            &post("/v1/messages?beta=true", &format!("Bearer {token}"), &body),
        );
        let mut answer = Vec::new();
        s.read_to_end(&mut answer).unwrap();
        assert_eq!(answer, SSE);

        let got = seen.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(got.starts_with("POST /v1/messages HTTP/1.1\r\n"), "{got}");
        assert!(got.contains("anthropic-version: 2023-06-01\r\n"));
        assert!(
            !got.to_lowercase().contains("authorization"),
            "token not forwarded"
        );
        assert!(!got.contains(&token));
        let sent: Value = serde_json::from_slice(body_of(got.as_bytes())).unwrap();
        assert_eq!(
            sent["system"].as_str().unwrap().matches("Reminder").count(),
            1
        );
        assert!(sent.get("metadata").is_none());
    }

    #[test]
    fn refuses_unknown_tokens_other_paths_and_methods() {
        let relay = Relay::start("http://127.0.0.1:9").unwrap();
        let token = relay.issue_token().unwrap();
        let status = |req: String| {
            let mut s = send(relay.port, &req);
            let mut out = String::new();
            s.read_to_string(&mut out).unwrap();
            out.split(' ').nth(1).unwrap_or_default().to_string()
        };
        assert_eq!(status(post("/v1/messages", "Bearer wrong", "{}")), "401");
        assert_eq!(status(post("/v1/messages", "Bearer ", "{}")), "401");
        assert_eq!(
            status(post("/v1/models", &format!("Bearer {token}"), "{}")),
            "404"
        );
        assert_eq!(
            status(format!(
                "GET /v1/messages HTTP/1.1\r\nAuthorization: Bearer {token}\r\n\r\n"
            )),
            "405"
        );
        assert_eq!(
            status(post("/v1/messages", &format!("Bearer {token}"), "nope")),
            "400"
        );
        // x-api-key works too, as Claude Code sends it with ANTHROPIC_API_KEY.
        let req = format!(
            "POST /v1/messages HTTP/1.1\r\nx-api-key: {token}\r\nContent-Length: 2\r\n\r\n{{}}"
        );
        assert_eq!(status(req), "502", "port 9 has no Ollama");
    }

    #[test]
    fn an_unknown_token_is_refused_before_the_body_is_read() {
        let relay = Relay::start("http://127.0.0.1:9").unwrap();
        // Declares 32 MiB but sends none of it: the 401 must come at once, not after a wait.
        let mut s = send(
            relay.port,
            &format!(
                "POST /v1/messages HTTP/1.1\r\nAuthorization: Bearer nope\r\nContent-Length: {MAX_BODY_BYTES}\r\n\r\n"
            ),
        );
        let started = Instant::now();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// The same, with the body on its way: the client must still get the answer, not a reset (T-164).
    #[test]
    fn a_refused_request_gets_its_answer_while_it_still_sends() {
        let relay = Relay::start("http://127.0.0.1:9").unwrap();
        let body = vec![b' '; 256 * 1024];
        let mut s = send(
            relay.port,
            &format!(
                "POST /v1/messages HTTP/1.1\r\nAuthorization: Bearer nope\r\nContent-Length: {}\r\n\r\n",
                body.len()
            ),
        );
        // Long enough for the relay to have answered.
        std::thread::sleep(Duration::from_millis(100));
        s.write_all(&body).unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
    }

    #[test]
    fn a_closed_client_closes_the_upstream_request() {
        let (base, seen) = fake_ollama(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: ping\n\n",
            true,
        );
        let relay = Relay::start(&base).unwrap();
        let token = relay.issue_token().unwrap();
        let mut s = send(
            relay.port,
            &post("/v1/messages", &format!("Bearer {token}"), "{}"),
        );
        let mut first = [0u8; 64];
        assert!(s.read(&mut first).unwrap() > 0, "the stream started");
        drop(s);
        seen.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(
            seen.recv_timeout(Duration::from_secs(10)).unwrap(),
            "closed=true"
        );
    }

    #[test]
    fn endpoint_reuses_one_relay_and_replaces_a_dead_one() {
        let (a_url, a_token) = endpoint().unwrap();
        let (b_url, b_token) = endpoint().unwrap();
        assert_eq!(a_url, b_url);
        assert_ne!(a_token, b_token);
        assert!(a_url.starts_with("http://127.0.0.1:"));
        assert_eq!(a_token.len(), 64);
        // One test, so no other test swaps the shared relay between these steps.
        if let Some(r) = SHARED.lock().unwrap().as_ref() {
            r.alive.store(false, Ordering::SeqCst);
        }
        let (again, _) = endpoint().unwrap();
        assert_ne!(a_url, again, "a dead relay is replaced");
    }
}
