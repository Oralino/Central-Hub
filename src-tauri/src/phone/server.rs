//! The phone's HTTP server (T-188): the app's own page, pairing, one gate for commands and a
//! numbered event stream. Listens on 127.0.0.1; `tailscale serve` is the only way in from a phone.
//! Every request must name a known address, and everything but the page and pairing needs the
//! cookie of a paired phone. `Core` stands for the running app, so tests need no window.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::grants::{Grants, folders_in};
use super::pairing::{Phone, Phones};
use super::passkey::{Challenges, Passkey, Proof, action, decode, encode, point, random};
use super::policy::{self, Rule};
use super::push::{Message, Sender, Subscription};
use crate::orchestrator::hub_mcp::{close_cleanly, find_header_end};

const COOKIE: &str = "central_phone";
const MAX_HEADERS: usize = 32 * 1024;
/// A stranger may only send a pairing code; a paired phone also attachments.
const MAX_BODY: usize = 16 * 1024;
const MAX_PAIRED_BODY: usize = 48 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 64;
/// How many past events a phone can catch up on, and the memory they may take.
const KEEP_EVENTS: usize = 3000;
const KEEP_BYTES: usize = 8 * 1024 * 1024;
const PING: Duration = Duration::from_secs(10);
const CSP: &str = "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// What the server needs from the running app.
pub trait Core: Send + Sync {
    /// Runs a command as the window would. The error is the command's own.
    fn invoke(&self, cmd: &str, args: Args) -> Result<Reply, Value>;
    /// A file of the built web app and its type.
    fn asset(&self, path: &str) -> Option<(Vec<u8>, String)>;
    /// The list of phones changed: the PC's settings should show it.
    fn changed(&self);
}

/// A command's input: JSON arguments, or raw bytes with headers (an attachment).
pub enum Args {
    Json(Value),
    Raw(Vec<u8>, Vec<(String, String)>),
}

/// A command's answer: JSON text, or raw bytes.
pub enum Reply {
    Json(String),
    Raw(Vec<u8>),
}

struct Kept {
    id: u64,
    text: String,
    /// The only phone it is for; None is every phone.
    only: Option<String>,
}

struct Events {
    boot: String,
    last: u64,
    kept: VecDeque<Kept>,
    bytes: usize,
}

/// Everything the connections share. `stop` ends the listener and every open stream.
pub struct Shared {
    pub phones: Arc<Mutex<Phones>>,
    challenges: Mutex<Challenges>,
    grants: Mutex<Grants>,
    events: Mutex<Events>,
    news: Condvar,
    stop: AtomicBool,
    open: AtomicUsize,
    /// The addresses requests may name: the PC's Tailscale one, and this PC itself.
    hosts: Vec<String>,
    core: Arc<dyn Core>,
    push: Sender,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn new(
        phones: Arc<Mutex<Phones>>,
        hosts: Vec<String>,
        core: Arc<dyn Core>,
        push: Sender,
    ) -> Result<Self, String> {
        Ok(Self {
            phones,
            challenges: Mutex::default(),
            grants: Mutex::default(),
            events: Mutex::new(Events {
                boot: encode(&random::<9>()?),
                last: 0,
                kept: VecDeque::new(),
                bytes: 0,
            }),
            news: Condvar::new(),
            stop: AtomicBool::new(false),
            open: AtomicUsize::new(0),
            hosts,
            core,
            push,
        })
    }

    /// Adds a core event for every phone. `payload` is already JSON. Terminal events go only to the
    /// phone that opened the terminal, under the id it chose.
    pub fn publish(&self, name: &str, payload: &str) {
        if !name.starts_with("terminal-") {
            return self.add(name, payload, None);
        }
        let Ok(mut event) = serde_json::from_str::<Value>(payload) else {
            return;
        };
        let owner = lock(&self.grants).terminal_owner(event["id"].as_str().unwrap_or(""));
        if let Some((phone, id)) = owner {
            event["id"] = id.into();
            self.add(name, &event.to_string(), Some(phone));
        }
    }

    fn add(&self, name: &str, payload: &str, only: Option<String>) {
        let mut ev = lock(&self.events);
        ev.last += 1;
        let id = ev.last;
        let payload = if payload.is_empty() { "null" } else { payload };
        let text = format!(
            r#"{{"id":{id},"name":{},"payload":{payload}}}"#,
            json!(name)
        );
        ev.bytes += text.len();
        ev.kept.push_back(Kept { id, text, only });
        while ev.kept.len() > KEEP_EVENTS || ev.bytes > KEEP_BYTES {
            let Some(old) = ev.kept.pop_front() else {
                break;
            };
            ev.bytes -= old.text.len();
        }
        self.news.notify_all();
    }

    /// Ends what a removed phone still has: its open stream and its terminals.
    pub fn forget(&self, phone: &str) {
        let terminals = lock(&self.grants).forget(phone);
        self.close_terminals(terminals);
        self.news.notify_all();
    }

    fn close_terminals(&self, ids: Vec<String>) {
        for id in ids {
            let _ = self
                .core
                .invoke("terminal_close", Args::Json(json!({ "id": id })));
        }
    }

    pub fn stop(&self, port: u16) {
        self.stop.store(true, Ordering::SeqCst);
        let phones = lock(&self.grants).phones_with_terminals();
        for phone in phones {
            self.forget(&phone);
        }
        self.news.notify_all();
        // `accept` only returns for a connection, so make one.
        let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_secs(1));
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }
}

/// Serves until `Shared::stop`. Runs on its own thread, one more thread per connection.
pub fn serve(listener: &TcpListener, shared: &Arc<Shared>) {
    for stream in listener.incoming() {
        if shared.stopped() {
            return;
        }
        let Ok(mut stream) = stream else { continue };
        if shared.open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            shared.open.fetch_sub(1, Ordering::SeqCst);
            let _ = stream.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\n\r\n");
            continue;
        }
        let shared = Arc::clone(shared);
        std::thread::spawn(move || {
            // Frees the slot even if the request panics.
            struct Slot<'a>(&'a AtomicUsize);
            impl Drop for Slot<'_> {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _slot = Slot(&shared.open);
            connection(stream, &shared);
        });
    }
}

struct Request {
    method: String,
    path: String,
    query: HashMap<String, String>,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl Request {
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }

    fn cookie(&self) -> Option<&str> {
        self.header("cookie").split(';').find_map(|c| {
            let (name, value) = c.trim().split_once('=')?;
            (name == COOKIE).then_some(value)
        })
    }
}

/// Reads one request; None when it is malformed, too large or too slow. `paired` tells from the
/// headers whether a paired phone sends it, before a large body is read.
fn read_request(stream: &mut TcpStream, paired: &dyn Fn(&Request) -> bool) -> Option<Request> {
    let mut until = Instant::now() + Duration::from_secs(20);
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut more = |buf: &mut Vec<u8>, until: Instant| -> Option<()> {
        let left = until.checked_duration_since(Instant::now())?;
        stream
            .set_read_timeout(Some(left.max(Duration::from_millis(1))))
            .ok()?;
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => buf.extend_from_slice(&chunk[..n]),
            _ => return None,
        }
        Some(())
    };
    let end = loop {
        if let Some(end) = find_header_end(&buf) {
            break end;
        }
        if buf.len() > MAX_HEADERS {
            return None;
        }
        more(&mut buf, until)?;
    };
    let text = std::str::from_utf8(&buf[..end]).ok()?.to_string();
    let mut lines = text.split("\r\n").filter(|l| !l.is_empty());
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?.to_string(), first.next()?);
    let mut headers = HashMap::new();
    for line in lines {
        let (name, value) = line.split_once(':')?;
        // A header given twice is a way to say two things at once; nothing real does it here.
        let name = name.to_ascii_lowercase();
        if headers
            .insert(name.clone(), value.trim().to_string())
            .is_some()
            && matches!(
                name.as_str(),
                "host" | "content-length" | "origin" | "cookie"
            )
        {
            return None;
        }
    }
    if headers.contains_key("transfer-encoding") {
        return None;
    }
    let length: usize = match headers.get("content-length") {
        Some(l) => l.parse().ok()?,
        None => 0,
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query
        .split('&')
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let mut request = Request {
        method,
        path: path.to_string(),
        query,
        headers,
        body: Vec::new(),
    };
    if length > MAX_BODY {
        if length > MAX_PAIRED_BODY || !paired(&request) {
            return None;
        }
        // A photo over a phone network takes a while.
        until = Instant::now() + Duration::from_secs(180);
    }
    let start = buf.len().min(end + 4);
    let mut body = buf.split_off(start);
    while body.len() < length {
        more(&mut body, until)?;
    }
    body.truncate(length);
    request.body = body;
    Some(request)
}

struct Answer {
    status: u16,
    kind: String,
    body: Vec<u8>,
    cookie: Option<String>,
}

fn answer(status: u16, body: &Value) -> Answer {
    raw(status, body.to_string())
}

fn raw(status: u16, body: String) -> Answer {
    Answer {
        status,
        kind: "application/json".into(),
        body: body.into_bytes(),
        cookie: None,
    }
}

fn error(status: u16, text: &str) -> Answer {
    answer(status, &json!({ "error": text }))
}

fn send(stream: &mut TcpStream, a: &Answer) {
    let cookie = a
        .cookie
        .as_ref()
        .map_or(String::new(), |c| format!("Set-Cookie: {c}\r\n"));
    // Built files carry a hash in their name; everything else is asked for again each time, so the
    // phone always runs the PC's version.
    let cache = if a.kind == "application/json" {
        "no-store"
    } else {
        "no-cache"
    };
    let head = format!(
        "HTTP/1.1 {} -\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: {cache}\r\n{cookie}Content-Security-Policy: {CSP}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        a.status,
        a.kind,
        a.body.len()
    );
    if stream.write_all(head.as_bytes()).is_ok() && stream.write_all(&a.body).is_ok() {
        close_cleanly(stream);
    }
}

fn connection(mut stream: TcpStream, shared: &Shared) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let known = |req: &Request| paired(req, shared).is_some();
    let Some(req) = read_request(&mut stream, &known) else {
        return send(&mut stream, &error(400, "Bad request"));
    };
    // A page elsewhere can point its own name at this address; it can't fake the name it uses.
    let host = req.header("host").to_ascii_lowercase();
    if !shared.hosts.contains(&host) {
        return send(&mut stream, &error(403, "Unknown address"));
    }
    if req.path == "/phone/api/events" && req.method == "GET" {
        return match paired(&req, shared) {
            Some((phone, _)) => stream_events(&mut stream, &req, &phone.id, shared),
            None => send(&mut stream, &error(401, "Not paired")),
        };
    }
    if req.path == "/phone/api/file" && req.method == "GET" {
        return match paired(&req, shared) {
            Some(_) => send_file(&mut stream, &req, shared),
            None => send(&mut stream, &error(401, "Not paired")),
        };
    }
    let reply = route(&req, &host, shared);
    send(&mut stream, &reply);
}

fn paired(req: &Request, shared: &Shared) -> Option<(Phone, bool)> {
    let token = req.cookie()?;
    let mut phones = lock(&shared.phones);
    let phone = phones.find(token)?;
    Some((phone, phones.confirm()))
}

/// The page's own address for `host`: HTTPS through Tailscale, HTTP on this PC.
fn origin(host: &str) -> String {
    let scheme = if host.starts_with("localhost") {
        "http"
    } else {
        "https"
    };
    format!("{scheme}://{host}")
}

fn route(req: &Request, host: &str, shared: &Shared) -> Answer {
    let origin = origin(host);
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/phone/api/session") => match paired(req, shared) {
            Some((phone, confirm)) => answer(
                200,
                &json!({
                    "paired": true,
                    "name": phone.name,
                    "confirm": confirm,
                    "passkey": phone.passkey.is_some(),
                    "version": env!("CARGO_PKG_VERSION"),
                }),
            ),
            None => answer(200, &json!({ "paired": false })),
        },
        ("GET", "/phone/api/push") => match (paired(req, shared), shared.push.public_key()) {
            (Some((phone, _)), Ok(key)) => answer(
                200,
                &json!({
                    "key": key,
                    "on": phone.push.is_some(),
                    "progress": phone.push.is_some_and(|p| p.progress),
                }),
            ),
            (None, _) => error(401, "Not paired"),
            (_, Err(e)) => error(400, &e),
        },
        ("GET", path) => page(path, shared),
        ("POST", path) => {
            // Only the app's own page: other sites can't send JSON here or carry the cookie, and
            // this refuses them before anything is read from the body.
            let from = req.header("origin");
            let site = req.header("sec-fetch-site");
            if (!from.is_empty() && from != origin)
                || !matches!(site, "" | "same-origin")
                || !req.header("content-type").starts_with("application/json")
            {
                return error(403, "Only Central's own page can do this");
            }
            let Ok(body) = serde_json::from_slice::<Value>(&req.body) else {
                return error(400, "Bad request");
            };
            if path == "/phone/api/pair" {
                return pair(&body, shared);
            }
            let Some((phone, confirm)) = paired(req, shared) else {
                return error(401, "Not paired");
            };
            match path {
                "/phone/api/invoke" => invoke(&body, &phone, confirm, &origin, shared),
                "/phone/api/passkey/start" => passkey_start(&phone, shared),
                "/phone/api/passkey/finish" => passkey_finish(&body, &phone, &origin, shared),
                "/phone/api/push" => set_push(&body, &phone, shared),
                "/phone/api/push/test" => test_push(&phone, shared),
                "/phone/api/unpair" => {
                    if let Err(e) = lock(&shared.phones).remove(&phone.id) {
                        return error(400, &e);
                    }
                    shared.forget(&phone.id);
                    shared.core.changed();
                    let mut a = answer(200, &json!({}));
                    a.cookie = Some(set_cookie("", 0));
                    a
                }
                _ => error(404, "Not found"),
            }
        }
        _ => error(405, "Not allowed"),
    }
}

/// Browsers cap a cookie's life at 400 days; each new pairing starts it again.
fn set_cookie(value: &str, age: u32) -> String {
    format!("{COOKIE}={value}; Path=/; Max-Age={age}; HttpOnly; Secure; SameSite=Strict")
}

/// The phone app's files and nothing else from the build.
fn page(path: &str, shared: &Shared) -> Answer {
    let path = if path == "/" { "/phone.html" } else { path };
    let known = path == "/phone.html"
        || path == "/phone.webmanifest"
        || path == "/phone-sw.js"
        || ((path.starts_with("/assets/") || path.starts_with("/phone/")) && !path.contains(".."));
    match known.then(|| shared.core.asset(path)).flatten() {
        Some((body, kind)) => Answer {
            status: 200,
            kind,
            body,
            cookie: None,
        },
        None => error(404, "Not found"),
    }
}

fn pair(body: &Value, shared: &Shared) -> Answer {
    let (code, name) = (body["code"].as_str(), body["name"].as_str());
    let result = lock(&shared.phones).pair(code.unwrap_or(""), name.unwrap_or(""));
    shared.core.changed();
    match result {
        Ok(token) => {
            let mut a = answer(200, &json!({}));
            a.cookie = Some(set_cookie(&token, 400 * 24 * 3600));
            a
        }
        Err(e) => error(403, &e),
    }
}

/// Loads a file a viewer was allowed to show (`file_serve`), whole or the part a player asks for.
fn send_file(stream: &mut TcpStream, req: &Request, shared: &Shared) {
    let asked = req.query.get("path").map_or("", String::as_str);
    let path = decode(asked).ok().and_then(|b| String::from_utf8(b).ok());
    let Some(path) = path.filter(|p| lock(&shared.grants).is_served(p)) else {
        return send(stream, &error(404, "Not found"));
    };
    let Ok(mut file) = std::fs::File::open(&path) else {
        return send(stream, &error(404, "Not found"));
    };
    let size = file.metadata().map_or(0, |m| m.len());
    let range = byte_range(req.header("range"), size);
    let (from, to) = range.unwrap_or((0, size.saturating_sub(1)));
    let length = if size == 0 { 0 } else { to - from + 1 };
    let part = range.map_or(String::new(), |_| {
        format!("Content-Range: bytes {from}-{to}/{size}\r\n")
    });
    let head = format!(
        "HTTP/1.1 {} -\r\nContent-Type: {}\r\nContent-Length: {length}\r\nAccept-Ranges: bytes\r\n{part}Cache-Control: private, no-cache\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; sandbox\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        if range.is_some() { 206 } else { 200 },
        media_type(&path),
    );
    use std::io::Seek;
    if file.seek(std::io::SeekFrom::Start(from)).is_ok()
        && stream.write_all(head.as_bytes()).is_ok()
    {
        let _ = std::io::copy(&mut file.take(length), stream);
        close_cleanly(stream);
    }
}

/// The first and last byte of a `Range` header that fits the file; None sends all of it.
fn byte_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (from, to) = header.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let (from, to) = if from.is_empty() {
        (size.saturating_sub(to.parse().ok()?), last)
    } else {
        (from.parse().ok()?, to.parse().unwrap_or(last).min(last))
    };
    (from <= to).then_some((from, to))
}

fn media_type(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "avif" => "image/avif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        "flac" => "audio/flac",
        "mp4" | "m4v" | "mov" => "video/mp4",
        "webm" | "mkv" => "video/webm",
        "ogv" => "video/ogg",
        _ => "application/octet-stream",
    }
}

fn desktop_only(why: &str) -> Answer {
    answer(403, &json!({ "error": why, "desktopOnly": true }))
}

/// What a reading command without arguments answers; null when it fails.
fn ask(shared: &Shared, cmd: &str) -> Value {
    match shared.core.invoke(cmd, Args::Json(json!({}))) {
        Ok(Reply::Json(text)) => serde_json::from_str(&text).unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

/// Every folder Central works in now, for `Grants::allows_folder`.
fn known_folders(shared: &Shared) -> Vec<std::path::PathBuf> {
    folders_in(&["list_chats", "list_jobs"].map(|cmd| ask(shared, cmd)))
}

/// Runs one command after the gate: refused, or confirmed on the phone first, or straight away.
fn invoke(body: &Value, phone: &Phone, confirm: bool, origin: &str, shared: &Shared) -> Answer {
    let cmd = body["cmd"].as_str().unwrap_or("");
    let mut args = match &body["args"] {
        Value::Null => json!({}),
        Value::Object(o) => Value::Object(o.clone()),
        _ => return error(400, "Bad request"),
    };
    // A map, so a header given twice in other letters has one value here and in the command.
    let headers: HashMap<String, String> =
        body["headers"].as_object().map_or(HashMap::new(), |h| {
            h.iter()
                .filter_map(|(k, v)| Some((k.to_ascii_lowercase(), v.as_str()?.to_string())))
                .collect()
        });
    // A command reads bytes with headers or arguments, never both. The gate must judge the one it
    // reads, so a request with both is refused.
    if !body["raw"].is_null() && args != json!({}) {
        return error(400, "Bad request");
    }
    let Some(rule) = policy::rule(cmd) else {
        return desktop_only("Phones can't do this.");
    };
    let id = args["id"].as_str().unwrap_or("").to_string();
    // Terminals carry the phone's own id outside, and one no other terminal has inside.
    let inner_id = Grants::terminal_id(&phone.id, &id);
    let risky = match rule {
        Rule::Desktop(why) => return desktop_only(why),
        Rule::Yes => false,
        Rule::Confirm | Rule::OpensTerminal | Rule::OpensPage => true,
        Rule::ConfirmIf(is_risky) => is_risky(&args),
        // Unreadable settings count as Full access.
        Rule::StartsJob => {
            policy::starts_without_a_check(&args)
                || !policy::is_safe_mode(&ask(shared, "get_settings")["workerPermissions"])
        }
        // A run that isn't listed counts as Full access.
        Rule::Steers => {
            let runs = ask(shared, "list_active_chat_runs");
            let run = runs
                .as_array()
                .and_then(|all| all.iter().find(|r| r["runId"] == args["runId"]));
            !run.is_some_and(|r| policy::is_safe_mode(&r["mode"]))
        }
        Rule::InFolder(key) | Rule::InFolderConfirm(key) => {
            let folder = if body["raw"].is_null() {
                args[key].as_str().unwrap_or("").to_string()
            } else {
                headers
                    .get(&format!("x-{key}"))
                    .map(|v| crate::files::percent_decode(v))
                    .unwrap_or_default()
            };
            // Listing the chats can take a moment, so `Grants` keeps the answer for a while.
            let read = || known_folders(shared);
            if !lock(&shared.grants).allows_folder(&folder, &read) {
                return desktop_only(
                    "Phones can only open folders that Central's chats and jobs use.",
                );
            }
            matches!(rule, Rule::InFolderConfirm(_))
        }
        Rule::OwnTerminal => {
            if !lock(&shared.grants).has_terminal(&phone.id, &inner_id) {
                return error(400, "This terminal is closed.");
            }
            false
        }
        Rule::Page => !lock(&shared.grants).has_page(&phone.id, &id),
    };
    if risky
        && confirm
        && let Err(a) = confirmed(body, phone, action(cmd, &args), origin, shared)
    {
        return a;
    }
    if matches!(rule, Rule::OpensTerminal | Rule::OwnTerminal) {
        args["id"] = inner_id.clone().into();
    }
    // Before it runs, so its first output already has an owner.
    if matches!(rule, Rule::OpensTerminal) {
        let extra = lock(&shared.grants).add_terminal(&phone.id, inner_id.clone());
        shared.close_terminals(extra.into_iter().collect());
    }
    if matches!(rule, Rule::Page) {
        lock(&shared.grants).add_page(&phone.id, &id);
    }
    let input = match body["raw"].as_str() {
        Some(raw) => match decode(raw) {
            Ok(bytes) => Args::Raw(bytes, headers.into_iter().collect()),
            Err(e) => return error(400, &e),
        },
        None => Args::Json(args),
    };
    let result = shared.core.invoke(cmd, input);
    if cmd == "terminal_close" || (matches!(rule, Rule::OpensTerminal) && result.is_err()) {
        lock(&shared.grants).close_terminal(&phone.id, &inner_id);
    }
    match result {
        Ok(Reply::Json(text)) => {
            let named = || serde_json::from_str::<String>(&text).ok();
            if cmd == "file_serve"
                && let Some(path) = named()
            {
                lock(&shared.grants).serve(path);
            }
            if matches!(rule, Rule::OpensPage)
                && let Some(page) = named()
            {
                lock(&shared.grants).add_page(&phone.id, &page);
            }
            raw(200, format!(r#"{{"result":{text}}}"#))
        }
        Ok(Reply::Raw(bytes)) => answer(200, &json!({ "raw": encode(&bytes) })),
        Err(e) => answer(400, &json!({ "error": e })),
    }
}

/// Ok when `body.proof` confirms this exact action. Otherwise the answer to send: a new challenge
/// (428), a request to set up a passkey (428), or why the proof was refused.
fn confirmed(
    body: &Value,
    phone: &Phone,
    what: Vec<u8>,
    origin: &str,
    shared: &Shared,
) -> Result<(), Answer> {
    let Some(key) = &phone.passkey else {
        return Err(answer(428, &json!({ "setup": true })));
    };
    let mut open = lock(&shared.challenges);
    if body["proof"].is_null() {
        let challenge = open.issue(&phone.id, what).map_err(|e| error(400, &e))?;
        return Err(answer(
            428,
            &json!({ "confirm": { "challenge": challenge, "credentialId": key.id } }),
        ));
    }
    let proof: Proof =
        serde_json::from_value(body["proof"].clone()).map_err(|_| error(400, "Bad request"))?;
    open.verify(&proof, key, &phone.id, &what, origin)
        .map_err(|e| error(400, &e))
}

/// Turns notifications on (`subscription` from the phone's browser) or off (null).
fn set_push(body: &Value, phone: &Phone, shared: &Shared) -> Answer {
    let push = match &body["subscription"] {
        Value::Null => None,
        given => {
            let sub: Result<Subscription, _> = serde_json::from_value(given.clone());
            match sub.map_err(|_| "Bad request".to_string()).and_then(|s| {
                s.check()?;
                Ok(s)
            }) {
                Ok(s) => Some(s),
                Err(e) => return error(400, &e),
            }
        }
    };
    match lock(&shared.phones).set_push(&phone.id, push) {
        Ok(()) => answer(200, &json!({})),
        Err(e) => error(400, &e),
    }
}

/// Sends one notification to the phone that asks, so the owner sees that they work.
fn test_push(phone: &Phone, shared: &Shared) -> Answer {
    let Some(to) = &phone.push else {
        return error(400, "Turn on notifications first.");
    };
    let message = Message {
        title: "Notifications work".into(),
        body: "Central tells you here when something needs you.".into(),
        tag: "test".into(),
        open: "#/phone".into(),
        ..Default::default()
    };
    match shared.push.send(&phone.id, to, &message) {
        Ok(()) => answer(200, &json!({})),
        Err(e) => error(400, &format!("It couldn't be sent: {e}.")),
    }
}

fn new_passkey() -> Vec<u8> {
    action("passkey", &Value::Null)
}

fn passkey_start(phone: &Phone, shared: &Shared) -> Answer {
    match lock(&shared.challenges).issue(&phone.id, new_passkey()) {
        Ok(challenge) => answer(
            200,
            &json!({
                "challenge": challenge,
                "userId": encode(phone.id.as_bytes()),
                "credentialId": phone.passkey.as_ref().map(|k| &k.id),
            }),
        ),
        Err(e) => error(400, &e),
    }
}

/// Saves the phone's passkey. Replacing one needs the old one, whatever the confirm setting says:
/// otherwise anyone holding the unlocked phone could put in their own.
fn passkey_finish(body: &Value, phone: &Phone, origin: &str, shared: &Shared) -> Answer {
    let key = Passkey {
        id: body["id"].as_str().unwrap_or("").into(),
        public_key: body["publicKey"].as_str().unwrap_or("").into(),
    };
    if key.id.is_empty() || key.id.len() > 1400 {
        return error(400, "Bad request");
    }
    if let Err(e) = point(&key.public_key) {
        return error(400, &e);
    }
    if phone.passkey.is_some() {
        let what = action("passkey/replace", &json!([key.id, key.public_key]));
        if let Err(a) = confirmed(body, phone, what, origin, shared) {
            return a;
        }
    }
    let client = body["clientData"].as_str().unwrap_or("");
    if let Err(e) = lock(&shared.challenges).check_client_data(
        client,
        "webauthn.create",
        &phone.id,
        &new_passkey(),
        origin,
    ) {
        return error(400, &e);
    }
    if let Err(e) = lock(&shared.phones).set_passkey(&phone.id, key) {
        return error(400, &e);
    }
    shared.core.changed();
    answer(200, &json!({}))
}

/// Sends the events after the phone's last one, then each new one, until the phone leaves, is
/// removed, or phone access is turned off.
fn stream_events(stream: &mut TcpStream, req: &Request, phone: &str, shared: &Shared) {
    let head = "HTTP/1.1 200 -\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Accel-Buffering: no\r\nConnection: close\r\n\r\n";
    let since = req.query.get("since").and_then(|s| s.parse::<u64>().ok());
    let boot = req.query.get("boot").map_or("", String::as_str);
    let (mut sent, hello) = {
        let ev = lock(&shared.events);
        let oldest = ev.kept.front().map_or(ev.last + 1, |k| k.id);
        // It can catch up when it was here in this run and nothing it missed was dropped.
        let from = since.filter(|s| boot == ev.boot && *s <= ev.last && s + 1 >= oldest);
        // A first visit has missed nothing: the page loads everything itself.
        let gap = from.is_none() && !boot.is_empty();
        let hello = json!({ "type": "hello", "boot": ev.boot, "lastId": ev.last, "gap": gap });
        (from.unwrap_or(ev.last), hello)
    };
    if stream
        .write_all(format!("{head}data: {hello}\n\n").as_bytes())
        .is_err()
    {
        return;
    }
    let mut pinged = Instant::now();
    loop {
        if shared.stopped() || lock(&shared.phones).get(phone).is_none() {
            return;
        }
        let mut out = String::new();
        {
            let mut ev = lock(&shared.events);
            if ev.last == sent {
                let wait = PING.saturating_sub(pinged.elapsed());
                ev = shared
                    .news
                    .wait_timeout(ev, wait)
                    .unwrap_or_else(|e| e.into_inner())
                    .0;
            }
            // Fell so far behind that events were dropped: end it, and the phone rejoins with a gap.
            if ev.kept.front().is_some_and(|k| k.id > sent + 1) {
                return;
            }
            let first = ev.kept.partition_point(|k| k.id <= sent);
            for event in ev.kept.range(first..) {
                sent = event.id;
                if event.only.as_ref().is_none_or(|only| only == phone) {
                    out.push_str("data: ");
                    out.push_str(&event.text);
                    out.push_str("\n\n");
                }
            }
        }
        if out.is_empty() && pinged.elapsed() >= PING {
            out.push_str("data: {\"type\":\"ping\"}\n\n");
        }
        if !out.is_empty() {
            // The phone may have been removed while this waited: it gets nothing more.
            if lock(&shared.phones).get(phone).is_none() {
                return;
            }
            pinged = Instant::now();
            if stream.write_all(out.as_bytes()).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
