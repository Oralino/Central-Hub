//! Ephemeral per-job localhost Streamable HTTP MCP server (T-020).
//! Exposes the seven hub orchestration tools to a Claude Code CLI orchestrator via
//! `--mcp-config` + `--strict-mcp-config`, protected by a per-job 32-byte random
//! bearer token (never logged) and automatically torn down on drop or cancellation.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::engine::OrchestratorState;
use super::tools::{execute_hub_tool, hub_tool_definitions};
use crate::harness::cancel::{CancelGuard, CancelToken};

const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const MAX_ACTIVE_CONNECTIONS: usize = 32;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a finished connection waits for its client to stop sending and close.
const CLOSE_WAIT: Duration = Duration::from_secs(1);
/// How often a streamed reply sends a comment while it waits (see `serve_json_rpc_streaming`).
const STREAM_PING: Duration = Duration::from_secs(15);

/// Running localhost MCP server bound to `127.0.0.1:<port>` with an ephemeral
/// `orch-mcp-<job_id>.json` config file deleted automatically on drop.
pub struct HubMcpServer {
    config_path: PathBuf,
    agy_config_path: Option<PathBuf>,
    port: u16,
    token: String,
    shutdown: Arc<AtomicBool>,
    _cancel_guard: CancelGuard,
    thread: Option<JoinHandle<()>>,
}

impl HubMcpServer {
    /// Starts the localhost MCP server, writes `runtime_dir/orch-mcp-<job_id>.json`,
    /// and begins accepting authenticated `POST /mcp` JSON-RPC 2.0 requests.
    pub fn start(
        engine: OrchestratorState,
        job_id: String,
        runtime_dir: &Path,
        cancel: CancelToken,
    ) -> Result<Self, String> {
        let token = generate_hex_token()?;
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("failed to bind hub MCP listener: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("failed to read hub MCP port: {e}"))?
            .port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("failed to configure nonblocking MCP listener: {e}"))?;

        std::fs::create_dir_all(runtime_dir)
            .map_err(|e| format!("failed to create runtime directory: {e}"))?;
        let config_path = runtime_dir.join(format!("orch-mcp-{job_id}.json"));
        let config_json = json!({
            "mcpServers": {
                "central-hub": {
                    "type": "http",
                    "url": format!("http://127.0.0.1:{port}/mcp"),
                    "headers": {
                        "Authorization": format!("Bearer {token}")
                    }
                }
            }
        });
        write_mcp_json(&config_path, &config_json)?;

        let shutdown = Arc::new(AtomicBool::new(false));
        let cancel_guard = {
            let shutdown = Arc::clone(&shutdown);
            cancel.register_scoped(Box::new(move || {
                shutdown.store(true, Ordering::SeqCst);
            }))
        };

        let loop_shutdown = Arc::clone(&shutdown);
        let loop_cancel = cancel.clone();
        let loop_token = token.clone();
        let handle = thread::Builder::new()
            .name(format!("hub-mcp-{job_id}"))
            .spawn(move || {
                accept_loop(
                    listener,
                    engine,
                    job_id,
                    loop_token,
                    loop_shutdown,
                    loop_cancel,
                );
            })
            .map_err(|e| {
                let _ = std::fs::remove_file(&config_path);
                format!("failed to spawn hub MCP thread: {e}")
            })?;

        Ok(Self {
            config_path,
            agy_config_path: None,
            port,
            token,
            shutdown,
            _cancel_guard: cancel_guard,
            thread: Some(handle),
        })
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    /// Writes an Antigravity workspace `.agents/mcp_config.json` inside `dir` pointing at this
    /// ephemeral server and tracks it so `Drop` deletes the config when the job finishes.
    pub fn write_agy_workspace_config(&mut self, dir: &Path) -> Result<PathBuf, String> {
        let agy_dir = dir.join(".agents");
        std::fs::create_dir_all(&agy_dir)
            .map_err(|e| format!("failed to create Antigravity MCP directory: {e}"))?;
        let path = agy_dir.join("mcp_config.json");
        let cfg = json!({
            "mcpServers": {
                "central-hub": {
                    "url": format!("http://127.0.0.1:{}/mcp", self.port),
                    "headers": {
                        "Authorization": format!("Bearer {}", self.token)
                    }
                }
            }
        });
        write_mcp_json(&path, &cfg)?;
        self.agy_config_path = Some(path.clone());
        Ok(path)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    #[cfg(test)]
    pub(crate) fn token(&self) -> &str {
        &self.token
    }
}

impl Drop for HubMcpServer {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
        let _ = std::fs::remove_file(&self.config_path);
        if let Some(agy_cfg) = self.agy_config_path.take() {
            let _ = std::fs::remove_file(&agy_cfg);
            if let Some(parent) = agy_cfg.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
    }
}

fn write_mcp_json(path: &Path, value: &Value) -> Result<(), String> {
    let bytes = serde_json::to_vec(value)
        .map_err(|e| format!("failed to serialize hub MCP config: {e}"))?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| format!("failed to write hub MCP config: {e}"))?;
    file.write_all(&bytes)
        .map_err(|e| format!("failed to write hub MCP config: {e}"))
}

fn accept_loop(
    listener: TcpListener,
    engine: OrchestratorState,
    job_id: String,
    token: String,
    shutdown: Arc<AtomicBool>,
    cancel: CancelToken,
) {
    let active = Arc::new(AtomicUsize::new(0));
    while !shutdown.load(Ordering::SeqCst) && !cancel.is_cancelled() {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if active.fetch_add(1, Ordering::SeqCst) >= MAX_ACTIVE_CONNECTIONS {
                    active.fetch_sub(1, Ordering::SeqCst);
                    let _ = write_http_response(
                        &mut stream,
                        503,
                        "Service Unavailable",
                        "text/plain",
                        b"",
                    );
                    continue;
                }
                let engine = engine.clone();
                let job_id = job_id.clone();
                let token = token.clone();
                let active = Arc::clone(&active);
                thread::spawn(move || {
                    struct Guard(Arc<AtomicUsize>);
                    impl Drop for Guard {
                        fn drop(&mut self) {
                            self.0.fetch_sub(1, Ordering::SeqCst);
                        }
                    }
                    let _guard = Guard(active);
                    handle_connection(stream, &engine, &job_id, &token);
                });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(15));
            }
            Err(_) => break,
        }
    }
}

pub(crate) struct ParsedRequest {
    pub(crate) method: String,
    pub(crate) path: String,
    pub(crate) body: Vec<u8>,
    /// The `X-Hub-Run` header: the chat run a browser tool call came from (T-125).
    pub(crate) hub_run: Option<String>,
}

pub(crate) enum ReadError {
    Empty,
    BadRequest(&'static str),
    Unauthorized,
    PayloadTooLarge,
    NotFound,
    MethodNotAllowed,
}

fn handle_connection(
    stream: TcpStream,
    engine: &OrchestratorState,
    job_id: &str,
    expected_token: &str,
) {
    serve_json_rpc(
        stream,
        &mut |header| is_authorized(header, expected_token),
        &mut |id, method, params| dispatch_json_rpc(engine, job_id, id, method, params),
    );
}

/// Answers one HTTP request on `stream`: checks the `Authorization` header with `authorize`
/// before the body is read, parses the JSON-RPC 2.0 message and passes `(id, method, params)`
/// to `dispatch`, whose reply is written back. Notifications get 202 with no body. Shared by
/// the per-job hub tools and the approval server (`crate::approvals::server`, T-065).
pub(crate) fn serve_json_rpc(
    stream: TcpStream,
    authorize: &mut dyn FnMut(Option<&str>) -> bool,
    dispatch: &mut dyn FnMut(Value, &str, Value) -> Value,
) {
    serve_json_rpc_streaming(
        stream,
        authorize,
        &mut |_, _| None,
        &mut |_, _| false,
        dispatch,
    );
}

/// `serve_json_rpc`, except that a request `stream_reply(method, params)` picks is answered as
/// an event stream: the headers go out before `dispatch` runs, then a comment every
/// `STREAM_PING` until the reply. For calls that block longer than the client waits for
/// headers (Claude Code 2.1.90 gives up after 60 s, whatever `MCP_TOOL_TIMEOUT` says). A POST to
/// another path than `/mcp` goes to `other(path, body)`, plain JSON in and out; `None` is a 404.
pub(crate) fn serve_json_rpc_streaming(
    mut stream: TcpStream,
    authorize: &mut dyn FnMut(Option<&str>) -> bool,
    other: &mut dyn FnMut(&str, &Value) -> Option<Value>,
    stream_reply: &mut dyn FnMut(&str, &Value) -> bool,
    dispatch: &mut dyn FnMut(Value, &str, Value) -> Value,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(SOCKET_TIMEOUT));
    let _ = stream.set_write_timeout(Some(SOCKET_TIMEOUT));

    let req = match read_http_request(&mut stream, authorize) {
        Ok(req) => req,
        Err(why) => return refuse(&mut stream, why),
    };

    if req.path != "/mcp" {
        let answer = req
            .method
            .eq_ignore_ascii_case("POST")
            .then(|| serde_json::from_slice(&req.body).ok())
            .flatten()
            .and_then(|body| other(&req.path, &body));
        if let Some(answer) = answer {
            let bytes = serde_json::to_vec(&answer).unwrap_or_default();
            let _ = write_http_response(&mut stream, 200, "OK", "application/json", &bytes);
            return;
        }
        let _ = write_http_response(&mut stream, 404, "Not Found", "text/plain", b"not found");
        return;
    }
    if !req.method.eq_ignore_ascii_case("POST") {
        let _ = write_http_response(
            &mut stream,
            405,
            "Method Not Allowed",
            "text/plain",
            b"method not allowed",
        );
        return;
    }

    let payload: Value = match serde_json::from_slice(&req.body) {
        Ok(v) => v,
        Err(_) => {
            let err = json_rpc_error(Value::Null, -32700, "Parse error");
            let bytes = serde_json::to_vec(&err).unwrap_or_default();
            let _ =
                write_http_response(&mut stream, 400, "Bad Request", "application/json", &bytes);
            return;
        }
    };

    let Some(obj) = payload.as_object() else {
        let err = json_rpc_error(Value::Null, -32600, "Invalid Request");
        let bytes = serde_json::to_vec(&err).unwrap_or_default();
        let _ = write_http_response(&mut stream, 400, "Bad Request", "application/json", &bytes);
        return;
    };

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        let id = obj.get("id").cloned().unwrap_or(Value::Null);
        let err = json_rpc_error(id, -32600, "Invalid Request: missing method");
        let bytes = serde_json::to_vec(&err).unwrap_or_default();
        let _ = write_http_response(&mut stream, 400, "Bad Request", "application/json", &bytes);
        return;
    };

    // Notifications (no `id` member) return 202 Accepted with an empty body.
    let Some(id) = obj.get("id").cloned() else {
        let _ = write_http_response(&mut stream, 202, "Accepted", "application/json", b"");
        return;
    };

    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    if stream_reply(method, &params) {
        let _ = write_event_stream(&mut stream, STREAM_PING, || dispatch(id, method, params));
        return;
    }
    let response = dispatch(id, method, params);
    let bytes = serde_json::to_vec(&response).unwrap_or_default();
    let _ = write_http_response(&mut stream, 200, "OK", "application/json", &bytes);
}

fn dispatch_json_rpc(
    engine: &OrchestratorState,
    job_id: &str,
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
                "serverInfo": {
                    "name": "central-hub",
                    "version": "0.1.0"
                }
            }
        }),
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "tools/list" => {
            let tools: Vec<Value> = hub_tool_definitions()
                .into_iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema,
                    })
                })
                .collect();
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            })
        }
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return json_rpc_error(id, -32602, "Invalid params: missing tool name");
            };
            let arguments = match params.get("arguments") {
                Some(Value::Null) | None => json!({}),
                Some(v) => v.clone(),
            };
            let result = match execute_hub_tool(engine, job_id, name, arguments) {
                Ok(val) => {
                    let text = serde_json::to_string(&val).unwrap_or_default();
                    json!({
                        "content": [{ "type": "text", "text": text }],
                        "isError": false
                    })
                }
                Err(err) => json!({
                    "content": [{ "type": "text", "text": err }],
                    "isError": true
                }),
            };
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": result
            })
        }
        other => json_rpc_error(id, -32601, &format!("Method not found: {other}")),
    }
}

pub(crate) fn json_rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

pub(crate) fn read_http_request(
    stream: &mut TcpStream,
    authorize: &mut dyn FnMut(Option<&str>) -> bool,
) -> Result<ParsedRequest, ReadError> {
    let mut buf = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(ReadError::BadRequest("headers too large"));
        }
        match stream.read(&mut chunk) {
            Ok(0) => {
                return if buf.is_empty() {
                    Err(ReadError::Empty)
                } else {
                    Err(ReadError::BadRequest("unexpected EOF in headers"))
                };
            }
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return Err(ReadError::Empty),
        }
    };

    let header_str = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| ReadError::BadRequest("invalid UTF-8 in headers"))?;
    let mut lines = header_str.split("\r\n");
    let request_line = lines
        .next()
        .ok_or(ReadError::BadRequest("missing request line"))?;
    let mut parts = request_line.split(' ');
    let method = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or(ReadError::BadRequest("malformed request line"))?;
    let target = parts
        .next()
        .filter(|s| !s.is_empty())
        .ok_or(ReadError::BadRequest("malformed request line"))?;
    let version = parts
        .next()
        .filter(|s| s.starts_with("HTTP/1."))
        .ok_or(ReadError::BadRequest("unsupported HTTP version"))?;
    let _ = version;
    if parts.next().is_some() {
        return Err(ReadError::BadRequest("malformed request line"));
    }

    let path = target.split('?').next().unwrap_or(target);

    let mut auth_header: Option<&str> = None;
    let mut hub_run: Option<&str> = None;
    let mut content_length: Option<usize> = None;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(ReadError::BadRequest("malformed header"));
        };
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            return Err(ReadError::BadRequest("malformed header name"));
        }
        let val = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            if val.to_ascii_lowercase().contains("chunked") {
                return Err(ReadError::BadRequest("chunked encoding is not supported"));
            }
            return Err(ReadError::BadRequest("unsupported transfer-encoding"));
        }
        if name.eq_ignore_ascii_case("content-length") {
            let len = val
                .parse::<usize>()
                .map_err(|_| ReadError::BadRequest("invalid content-length"))?;
            if let Some(prev) = content_length
                && prev != len
            {
                return Err(ReadError::BadRequest("conflicting content-length headers"));
            }
            content_length = Some(len);
        }
        if name.eq_ignore_ascii_case("authorization") {
            auth_header = Some(val);
        }
        if name.eq_ignore_ascii_case("x-hub-run") && !val.is_empty() {
            hub_run = Some(val);
        }
    }

    if !authorize(auth_header) {
        return Err(ReadError::Unauthorized);
    }

    let body_len = content_length.unwrap_or(0);
    if body_len > MAX_BODY_BYTES {
        return Err(ReadError::PayloadTooLarge);
    }

    // Hooks are for `serve_json_rpc_streaming`'s `other`; every caller checks `path` itself.
    if path != "/mcp" && !path.starts_with("/hooks/") {
        return Err(ReadError::NotFound);
    }
    if !method.eq_ignore_ascii_case("POST") {
        return Err(ReadError::MethodNotAllowed);
    }

    let body_start = header_end + 4;
    let already_read = &buf[body_start..];
    if already_read.len() > MAX_BODY_BYTES {
        return Err(ReadError::PayloadTooLarge);
    }

    let mut body = Vec::with_capacity(body_len);
    let take = already_read.len().min(body_len);
    body.extend_from_slice(&already_read[..take]);
    if body.len() < body_len {
        let remaining = body_len - body.len();
        let old_len = body.len();
        body.resize(old_len + remaining, 0);
        stream
            .read_exact(&mut body[old_len..])
            .map_err(|_| ReadError::BadRequest("incomplete request body"))?;
    }

    Ok(ParsedRequest {
        method: method.to_string(),
        path: path.to_string(),
        body,
        hub_run: hub_run.map(str::to_string),
    })
}

pub(crate) fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

pub(crate) fn is_authorized(header: Option<&str>, expected_token: &str) -> bool {
    bearer_token(header).is_some_and(|t| constant_time_eq(t.as_bytes(), expected_token.as_bytes()))
}

/// The token of an `Authorization: Bearer <token>` header, if it is one.
pub(crate) fn bearer_token(header: Option<&str>) -> Option<&str> {
    let (scheme, provided) = header?.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("Bearer")
        .then(|| provided.trim())
}

pub(crate) fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Sends the event-stream headers at once, keeps the connection busy while `reply` runs, then
/// sends its result as the stream's one message. The body ends when the connection closes.
fn write_event_stream(
    stream: &mut TcpStream,
    ping: Duration,
    reply: impl FnOnce() -> Value,
) -> std::io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
    )?;
    stream.flush()?;
    let mut pings = stream.try_clone()?;
    let (done, waiting) = std::sync::mpsc::channel::<()>();
    let response = thread::scope(|s| {
        s.spawn(move || {
            while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) = waiting.recv_timeout(ping) {
                if pings.write_all(b": waiting\n\n").is_err() {
                    break;
                }
            }
        });
        let response = reply();
        // Ends the pings, and the scope waits for them, so one can't land inside the reply.
        drop(done);
        response
    });
    // `Value` prints on one line, as an SSE `data:` field needs.
    stream.write_all(format!("event: message\ndata: {response}\n\n").as_bytes())?;
    stream.flush()?;
    close_cleanly(stream);
    Ok(())
}

/// Ends a reply whose client may still be sending, or whose end is the close itself. Windows turns
/// a drop with unread data into a reset, and the client loses the answer (T-164): say that nothing
/// more comes, then throw away what still arrives until the client closes, for `CLOSE_WAIT` at most.
/// Used here and by the Ollama relay.
pub(crate) fn close_cleanly(stream: &mut TcpStream) {
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let until = Instant::now() + CLOSE_WAIT;
    let mut rest = [0u8; 8192];
    loop {
        let left = until.saturating_duration_since(Instant::now());
        // A zero timeout is an error, and an unlimited wait if it were ignored.
        if left.is_zero() || stream.set_read_timeout(Some(left)).is_err() {
            return;
        }
        match stream.read(&mut rest) {
            Ok(n) if n > 0 => {}
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            _ => return,
        }
    }
}

/// Answers a request that `read_http_request` refused, mostly with its body still unread. Used by
/// `serve_json_rpc_streaming` and the browser tools' server.
pub(crate) fn refuse(stream: &mut TcpStream, why: ReadError) {
    let (status, reason, text) = match why {
        ReadError::Empty => return,
        ReadError::BadRequest(msg) => (400, "Bad Request", msg),
        ReadError::Unauthorized => (401, "Unauthorized", "unauthorized"),
        ReadError::PayloadTooLarge => {
            (413, "Payload Too Large", "request body exceeds 1 MiB limit")
        }
        ReadError::NotFound => (404, "Not Found", "not found"),
        ReadError::MethodNotAllowed => (405, "Method Not Allowed", "method not allowed"),
    };
    if write_http_response(stream, status, reason, "text/plain", text.as_bytes()).is_ok() {
        close_cleanly(stream);
    }
}

pub(crate) fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes())?;
    if !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

pub(crate) fn generate_hex_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    random_bytes(&mut bytes)?;
    let mut out = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    Ok(out)
}

#[cfg(windows)]
fn random_bytes(buf: &mut [u8]) -> Result<(), String> {
    #[link(name = "bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(
            hAlgorithm: *mut std::ffi::c_void,
            pbBuffer: *mut u8,
            cbBuffer: u32,
            dwFlags: u32,
        ) -> i32;
    }
    const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
    // SAFETY: passing null algorithm with BCRYPT_USE_SYSTEM_PREFERRED_RNG fills `buf`
    // using the Windows CSPRNG.
    let status = unsafe {
        BCryptGenRandom(
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            buf.len() as u32,
            BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        )
    };
    if status != 0 {
        return Err(format!("BCryptGenRandom failed with status 0x{status:08x}"));
    }
    Ok(())
}

#[cfg(not(windows))]
fn random_bytes(buf: &mut [u8]) -> Result<(), String> {
    let mut f = std::fs::File::open("/dev/urandom")
        .map_err(|e| format!("failed to open /dev/urandom: {e}"))?;
    f.read_exact(buf)
        .map_err(|e| format!("failed to read random bytes: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::roots::Roots;
    use crate::orchestrator::engine::EventSink;
    use crate::orchestrator::model::{JobStatus, StartJobRequest, WorkerSpec};
    use crate::workspace::git::run_git_ok;
    use tempfile::TempDir;

    #[test]
    fn a_streamed_reply_sends_headers_and_pings_before_the_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (answer, answered) = std::sync::mpsc::channel::<()>();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            write_event_stream(&mut stream, Duration::from_millis(5), || {
                answered.recv().unwrap();
                json!({ "id": 1, "result": "two\nlines" })
            })
            .unwrap();
        });
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        // Everything read here comes before the answer exists.
        let mut got = Vec::new();
        let mut chunk = [0u8; 256];
        while !String::from_utf8_lossy(&got).contains(": waiting\n\n") {
            let n = client.read(&mut chunk).unwrap();
            assert!(n > 0);
            got.extend_from_slice(&chunk[..n]);
        }
        answer.send(()).unwrap();
        client.read_to_end(&mut got).unwrap();
        server.join().unwrap();
        let text = String::from_utf8(got).unwrap();
        assert!(text.starts_with("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n"));
        let (_, data) = text.split_once("event: message\ndata: ").unwrap();
        let line = data.strip_suffix("\n\n").unwrap();
        let sent: Value = serde_json::from_str(line).unwrap();
        assert_eq!(sent["result"], "two\nlines");
    }

    /// A client that still sends its body when the refusal comes: closing with that body unread resets the
    /// connection on Windows, and the answer is lost (T-164).
    #[test]
    fn a_refused_request_gets_its_answer_while_it_still_sends() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            serve_json_rpc(stream, &mut |_| false, &mut |_, _, _| Value::Null);
        });
        let body = vec![b' '; 256 * 1024];
        let mut client = TcpStream::connect(addr).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        write!(
            client,
            "POST /mcp HTTP/1.1\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        // Long enough for the server to have answered.
        thread::sleep(Duration::from_millis(100));
        client.write_all(&body).unwrap();
        let mut out = String::new();
        client.read_to_string(&mut out).unwrap();
        assert!(out.starts_with("HTTP/1.1 401"), "{out}");
        drop(client);
        server.join().unwrap();
    }

    fn init_repo() -> (TempDir, PathBuf) {
        let tmp = TempDir::new().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git_ok(&repo, ["init", "-b", "main"]).unwrap();
        run_git_ok(&repo, ["config", "user.name", "Test Owner"]).unwrap();
        run_git_ok(&repo, ["config", "user.email", "owner@example.com"]).unwrap();
        std::fs::write(repo.join("README.md"), "# Test\n").unwrap();
        run_git_ok(&repo, ["add", "README.md"]).unwrap();
        run_git_ok(&repo, ["commit", "-m", "init"]).unwrap();
        (tmp, repo)
    }

    fn make_engine_and_job(tmp: &TempDir, repo: &Path) -> (OrchestratorState, String) {
        let home = tmp.path().join("home");
        let data = tmp.path().join("data");
        let wt = tmp.path().join("wt");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let state = OrchestratorState::with_worktrees_root(Roots::new(home), data, wt);
        let sink: EventSink = Arc::new(|_| {});
        let job = state
            .create_job(
                StartJobRequest {
                    title: Some("MCP test".into()),
                    goal: "Test MCP server".into(),
                    repo_path: repo.to_string_lossy().into_owned(),
                    roster_name: None,
                    orchestrator_provider: None,
                    orchestrator_model: None,
                    orchestrator_effort: None,
                    workers: vec![WorkerSpec {
                        id: "w1".into(),
                        role: "Builder".into(),
                        provider: "mock".into(),
                        model: "mock-1".into(),
                        effort: None,
                        harness: None,
                        tool: None,
                        role_kind: None,
                    }],
                    auto_run: Some(false),
                    chat_id: None,
                    review: None,
                    qa: None,
                },
                sink,
            )
            .unwrap();
        (state, job.id)
    }

    fn send_raw_http(port: u16, raw: &[u8]) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream.write_all(raw).unwrap();
        stream.flush().unwrap();
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).unwrap();
        let text = String::from_utf8_lossy(&resp).into_owned();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        let status_line = head.lines().next().unwrap();
        let code: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        (code, body.to_string())
    }

    fn post_mcp(port: u16, token: Option<&str>, body: &str) -> (u16, String) {
        let auth = token
            .map(|t| format!("Authorization: Bearer {t}\r\n"))
            .unwrap_or_default();
        let raw = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        send_raw_http(port, raw.as_bytes())
    }

    #[test]
    fn mcp_server_auth_json_rpc_limits_and_cleanup() {
        let (tmp, repo) = init_repo();
        let (engine, job_id) = make_engine_and_job(&tmp, &repo);
        let runtime_dir = tmp.path().join("runtime");
        let cancel = CancelToken::new();

        let server =
            HubMcpServer::start(engine.clone(), job_id.clone(), &runtime_dir, cancel.clone())
                .unwrap();
        let port = server.port();
        let token = server.token().to_string();
        assert_eq!(token.len(), 64);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));

        let cfg_path = server.config_path().to_path_buf();
        assert!(cfg_path.is_file());
        let cfg: Value = serde_json::from_slice(&std::fs::read(&cfg_path).unwrap()).unwrap();
        assert_eq!(
            cfg["mcpServers"]["central-hub"]["url"],
            format!("http://127.0.0.1:{port}/mcp")
        );
        assert_eq!(
            cfg["mcpServers"]["central-hub"]["headers"]["Authorization"],
            format!("Bearer {token}")
        );

        // 401 on missing or wrong bearer token.
        let (code, _) = post_mcp(
            port,
            None,
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
        );
        assert_eq!(code, 401);
        let (code, _) = post_mcp(
            port,
            Some("0000000000000000000000000000000000000000000000000000000000000000"),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize"}"#,
        );
        assert_eq!(code, 401);

        // initialize
        let (code, body) = post_mcp(
            port,
            Some(&token),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        );
        assert_eq!(code, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(v["result"]["serverInfo"]["name"], "central-hub");

        // notifications/initialized -> 202 Accepted empty body
        let (code, body) = post_mcp(
            port,
            Some(&token),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        );
        assert_eq!(code, 202);
        assert!(body.is_empty());

        // tools/list -> 7 tools including wait_for_task
        let (code, body) = post_mcp(
            port,
            Some(&token),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        );
        assert_eq!(code, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        let tools = v["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 7);
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "assign_task",
                "wait_for_task",
                "task_status",
                "review_result",
                "merge_task",
                "report_blocked",
                "finish_job"
            ]
        );

        // tools/call -> task_status
        let (code, body) = post_mcp(
            port,
            Some(&token),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"task_status","arguments":{}}}"#,
        );
        assert_eq!(code, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], false);
        let status_text = v["result"]["content"][0]["text"].as_str().unwrap();
        let board: Value = serde_json::from_str(status_text).unwrap();
        assert_eq!(board["jobId"], job_id);

        // Unknown method -> -32601
        let (code, body) = post_mcp(
            port,
            Some(&token),
            r#"{"jsonrpc":"2.0","id":4,"method":"resources/list"}"#,
        );
        assert_eq!(code, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["error"]["code"], -32601);

        // Oversized body rejection -> 413
        let raw_413 = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            MAX_BODY_BYTES + 1
        );
        let (code, _) = send_raw_http(port, raw_413.as_bytes());
        assert_eq!(code, 413);

        // Chunked and malformed headers -> 400
        let raw_chunked = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nTransfer-Encoding: chunked\r\n\r\n"
        );
        let (code, _) = send_raw_http(port, raw_chunked.as_bytes());
        assert_eq!(code, 400);

        let raw_bad_hdr =
            format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nBadHeaderNoColon\r\n\r\n");
        let (code, _) = send_raw_http(port, raw_bad_hdr.as_bytes());
        assert_eq!(code, 400);

        // tools/call -> finish_job
        let (code, body) = post_mcp(
            port,
            Some(&token),
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"finish_job","arguments":{"summary":"Done via MCP"}}}"#,
        );
        assert_eq!(code, 200);
        let v: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(v["result"]["isError"], false);
        assert_eq!(
            engine.get_job(&job_id).unwrap().status,
            JobStatus::Completed
        );

        // Drop deletes config file and stops listener cleanly.
        drop(server);
        assert!(!cfg_path.exists());
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
    }

    #[test]
    fn mcp_server_stops_accepting_when_cancelled() {
        let (tmp, repo) = init_repo();
        let (engine, job_id) = make_engine_and_job(&tmp, &repo);
        let runtime_dir = tmp.path().join("runtime");
        let cancel = CancelToken::new();

        let server =
            HubMcpServer::start(engine.clone(), job_id.clone(), &runtime_dir, cancel.clone())
                .unwrap();
        let port = server.port();
        cancel.cancel();

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while std::time::Instant::now() < deadline {
            if TcpStream::connect(("127.0.0.1", port)).is_err() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
        drop(server);
        let _ = engine.cancel_job(&job_id);
    }

    #[test]
    fn agy_workspace_config_is_written_with_bearer_header_and_removed_on_drop() {
        let (tmp, repo) = init_repo();
        let (engine, job_id) = make_engine_and_job(&tmp, &repo);
        let runtime_dir = tmp.path().join("runtime");
        let cancel = CancelToken::new();

        let mut server =
            HubMcpServer::start(engine.clone(), job_id.clone(), &runtime_dir, cancel).unwrap();
        let agy_cfg = server.write_agy_workspace_config(&runtime_dir).unwrap();
        assert_eq!(agy_cfg, runtime_dir.join(".agents").join("mcp_config.json"));
        let parsed: Value =
            serde_json::from_str(&std::fs::read_to_string(&agy_cfg).unwrap()).unwrap();
        assert_eq!(
            parsed["mcpServers"]["central-hub"]["url"],
            format!("http://127.0.0.1:{}/mcp", server.port())
        );
        assert_eq!(
            parsed["mcpServers"]["central-hub"]["headers"]["Authorization"],
            format!("Bearer {}", server.token())
        );

        drop(server);
        assert!(!agy_cfg.exists());
        let _ = engine.cancel_job(&job_id);
    }
}
