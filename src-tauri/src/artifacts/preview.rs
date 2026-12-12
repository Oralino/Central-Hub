//! Web artifacts (T-066): the browser preview's proxy and the live component's sandbox.
//!
//! **Preview proxy.** A dev server on this PC (`http://localhost:5173`) is shown in an iframe
//! through a loopback proxy, one per dev server, on its own random port. The proxy forwards
//! every request unchanged except for a few headers (Host, Origin and Referer point at the dev
//! server, so its host checks pass; no compression, so pages can be read), and adds one script
//! to HTML pages that reports console messages, errors, requests and the picked element to the
//! hub (`preview_inject.js`). WebSocket upgrades (hot reload) are piped through as they are.
//! The page keeps its own origin (`http://127.0.0.1:<proxy port>`), never the app's, so it
//! can't reach the hub's commands.
//!
//! **Sandbox.** The live component renders in an iframe loaded from a second loopback server,
//! whose page forbids every network request (`connect-src 'none'`) and is framed with
//! `sandbox="allow-scripts"` (no same origin, no storage). The UI posts it the runtime and the
//! component's files.
//!
//! Both servers are threads of the hub, listen on `127.0.0.1` only and forward only to
//! `localhost`, so nothing here is reachable from another machine or reaches one.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::State;

const MAX_HEAD: usize = 64 * 1024;
/// HTML pages are read whole to add the script; anything larger passes through untouched.
const MAX_HTML: usize = 16 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 96;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const HEAD_TIMEOUT: Duration = Duration::from_secs(30);
/// Ports dev servers usually use, checked when the owner opens a preview without a URL.
const DEV_PORTS: [u16; 14] = [
    5173, 5174, 5175, 3000, 3001, 4200, 4321, 8080, 8000, 8888, 5000, 1234, 6006, 4173,
];
/// The hub's own dev server (`tauri dev`), never offered as a preview.
const HUB_DEV_PORTS: [u16; 2] = [1420, 1421];

const INJECT: &str = include_str!("preview_inject.js");

/// The sandbox page: a blank document that waits for the hub to post the runtime.
const SANDBOX_HTML: &str = r#"<!doctype html>
<html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<style>html,body{margin:0;min-height:100%;background:transparent}#root{min-height:100vh;display:grid;place-items:center;padding:24px;box-sizing:border-box}</style>
</head><body><div id="root"></div><script>
(function () {
  var booted = false;
  addEventListener("message", function (e) {
    if (e.source !== parent || booted || !e.data || e.data.type !== "hub-runtime") return;
    booted = true;
    (0, eval)(String(e.data.code));
  });
  parent.postMessage({ type: "hub-sandbox-ready" }, "*");
})();
</script></body></html>"#;

/// What the sandbox page may do: run the posted code and styles, show inline images. No
/// network, no frames, no forms.
const SANDBOX_CSP: &str = "default-src 'none'; script-src 'unsafe-inline' 'unsafe-eval'; \
style-src 'unsafe-inline'; img-src data: blob:; font-src data:; base-uri 'none'; form-action 'none'";

struct Server {
    port: u16,
    alive: Arc<AtomicBool>,
}

#[derive(Default)]
struct Inner {
    sandbox: Option<Server>,
    /// By dev server (`localhost:5173`).
    proxies: HashMap<String, Server>,
}

#[derive(Default)]
pub struct PreviewState {
    inner: Mutex<Inner>,
}

impl PreviewState {
    fn own_ports(&self) -> Vec<u16> {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner
            .proxies
            .values()
            .chain(inner.sandbox.iter())
            .map(|s| s.port)
            .collect()
    }
}

/// A dev server to preview, split from the URL the owner typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// `localhost:5173`, as typed (sent as Host).
    pub authority: String,
    pub host: String,
    pub port: u16,
    /// Path, query and fragment, starting with `/`.
    pub path: String,
}

/// Accepts only `http://` URLs on this PC: `localhost`, `127.0.0.1` or `[::1]`, any port. A
/// bare `localhost:3000` or `:3000` gets `http://` added.
pub fn parse_target(url: &str) -> Result<Target, String> {
    let t = url.trim();
    let rest = if let Some(r) = t.strip_prefix("http://") {
        r
    } else if t.starts_with("https://") {
        return Err("The preview opens http:// dev servers only. Start it without HTTPS.".into());
    } else if t.contains("://") {
        return Err("The preview opens http:// pages on this PC only.".into());
    } else if let Some(r) = t.strip_prefix(':') {
        return parse_target(&format!("http://localhost:{r}"));
    } else {
        t
    };
    let (authority, path) = match rest.find(['/', '?', '#']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    if authority.contains('@') {
        return Err("The preview URL can't carry a user name or password.".into());
    }
    let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
        let (h, p) = v6
            .split_once(']')
            .ok_or("That address isn't a valid URL.")?;
        (format!("[{h}]"), p.strip_prefix(':').unwrap_or(""))
    } else {
        match authority.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p),
            None => (authority.to_string(), ""),
        }
    };
    let host = host.to_ascii_lowercase();
    if !matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]") {
        return Err(
            "The preview opens pages served on this PC only (localhost or 127.0.0.1).".into(),
        );
    }
    let port: u16 = if port.is_empty() {
        80
    } else {
        port.parse()
            .map_err(|_| "That port isn't a number from 1 to 65535.")?
    };
    if port == 0 {
        return Err("That port isn't a number from 1 to 65535.".into());
    }
    let path = if path.is_empty() || !path.starts_with('/') {
        format!("/{path}")
    } else {
        path.to_string()
    };
    Ok(Target {
        authority: format!("{host}:{port}"),
        host,
        port,
        path,
    })
}

fn target_addrs(host: &str, port: u16) -> Vec<SocketAddr> {
    let name = if host == "[::1]" { "::1" } else { host };
    // `localhost` can be ::1 only (Node 17+) or 127.0.0.1 only: try each address it has.
    let mut addrs: Vec<SocketAddr> = (name, port)
        .to_socket_addrs()
        .map(|a| a.filter(|a| a.ip().is_loopback()).collect())
        .unwrap_or_default();
    if addrs.is_empty() && host == "localhost" {
        addrs.push(SocketAddr::from(([127, 0, 0, 1], port)));
    }
    addrs
}

fn connect(host: &str, port: u16, timeout: Duration) -> Option<TcpStream> {
    target_addrs(host, port)
        .into_iter()
        .find_map(|a| TcpStream::connect_timeout(&a, timeout).ok())
}

/// The dev-server ports answering on this PC now, among the usual ones.
pub fn listening_ports(skip: &[u16]) -> Vec<u16> {
    let handles: Vec<_> = DEV_PORTS
        .iter()
        .copied()
        .filter(|p| !skip.contains(p) && !HUB_DEV_PORTS.contains(p))
        .map(|p| {
            std::thread::spawn(move || {
                connect("localhost", p, Duration::from_millis(250)).map(|_| p)
            })
        })
        .collect();
    handles
        .into_iter()
        .filter_map(|h| h.join().ok().flatten())
        .collect()
}

fn start_server(
    name: &str,
    handler: impl Fn(TcpStream) + Send + Sync + 'static,
) -> Result<Server, String> {
    let listener =
        TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Couldn't start the {name}: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Couldn't start the {name}: {e}"))?
        .port();
    let alive = Arc::new(AtomicBool::new(true));
    let loop_alive = Arc::clone(&alive);
    let handler = Arc::new(handler);
    std::thread::Builder::new()
        .name(format!("artifact-{name}"))
        .spawn(move || {
            struct Alive(Arc<AtomicBool>);
            impl Drop for Alive {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::SeqCst);
                }
            }
            let _alive = Alive(loop_alive);
            let active = Arc::new(AtomicUsize::new(0));
            for conn in listener.incoming() {
                let Ok(conn) = conn else { continue };
                if active.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    let _ = conn.shutdown(Shutdown::Both);
                    continue;
                }
                active.fetch_add(1, Ordering::SeqCst);
                let count = Arc::clone(&active);
                let handler = Arc::clone(&handler);
                let spawned = std::thread::Builder::new()
                    .name("artifact-conn".into())
                    .spawn(move || {
                        handler(conn);
                        count.fetch_sub(1, Ordering::SeqCst);
                    });
                if spawned.is_err() {
                    // The thread never ran, so neither did its decrement.
                    active.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })
        .map_err(|e| format!("Couldn't start the {name}: {e}"))?;
    Ok(Server { port, alive })
}

/// One parsed HTTP head (request or response).
#[derive(Debug, Clone)]
pub struct Head {
    pub first: String,
    pub headers: Vec<(String, String)>,
}

impl Head {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    fn set(&mut self, name: &str, value: String) {
        self.remove(name);
        self.headers.push((name.to_string(), value));
    }
    fn remove(&mut self, name: &str) {
        self.headers.retain(|(k, _)| !k.eq_ignore_ascii_case(name));
    }
    fn render(&self) -> Vec<u8> {
        let mut out = format!("{}\r\n", self.first);
        for (k, v) in &self.headers {
            out.push_str(&format!("{k}: {v}\r\n"));
        }
        out.push_str("\r\n");
        out.into_bytes()
    }
}

/// Reads up to the end of the head. Returns the head and any bytes read past it.
fn read_head(stream: &mut TcpStream) -> Option<(Head, Vec<u8>)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    loop {
        if let Some(end) = find_head_end(&buf) {
            let head = parse_head(&buf[..end])?;
            return Some((head, buf[end + 4..].to_vec()));
        }
        if buf.len() > MAX_HEAD {
            return None;
        }
        match stream.read(&mut chunk) {
            Ok(0) => return None,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

pub fn parse_head(raw: &[u8]) -> Option<Head> {
    let text = std::str::from_utf8(raw).ok()?;
    let mut lines = text.split("\r\n");
    let first = lines.next()?.to_string();
    let headers = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    Some(Head { first, headers })
}

/// Changes a request for the dev server: its own Host, Origin and Referer (so host and
/// WebSocket origin checks pass), no compression, and one request per connection.
pub fn rewrite_request(head: &mut Head, target: &Target, proxy_origin: &str, upgrade: bool) {
    let target_origin = format!("http://{}", target.authority);
    head.set("Host", target.authority.clone());
    if head.get("Origin").is_some() {
        head.set("Origin", target_origin.clone());
    }
    if let Some(r) = head.get("Referer").map(str::to_string) {
        head.set("Referer", r.replacen(proxy_origin, &target_origin, 1));
    }
    head.set("Accept-Encoding", "identity".into());
    if !upgrade {
        head.set("Connection", "close".into());
        head.remove("Keep-Alive");
    }
}

/// Changes a response for the iframe: redirects to the dev server come back through the proxy,
/// and the dev server's own framing and script rules are dropped (it is shown framed, with one
/// added script).
pub fn rewrite_response(head: &mut Head, target: &Target, proxy_origin: &str) {
    if let Some(loc) = head.get("Location").map(str::to_string) {
        for origin in [
            format!("http://{}", target.authority),
            format!("http://localhost:{}", target.port),
            format!("http://127.0.0.1:{}", target.port),
        ] {
            if let Some(rest) = loc.strip_prefix(&origin) {
                head.set("Location", format!("{proxy_origin}{rest}"));
                break;
            }
        }
    }
    head.remove("Content-Security-Policy");
    head.remove("Content-Security-Policy-Report-Only");
    head.remove("X-Frame-Options");
}

/// Adds the reporting script right after `<head>` (or `<html>`, or at the very start).
pub fn inject(html: &str) -> String {
    let script = format!("<script data-hub-preview>{INJECT}</script>");
    let lower = html.to_ascii_lowercase();
    let at = ["<head", "<html"]
        .iter()
        .find_map(|tag| {
            let i = lower.find(tag)?;
            lower[i..].find('>').map(|j| i + j + 1)
        })
        .unwrap_or_else(|| {
            // After a doctype, so the page stays in standards mode.
            if lower.trim_start().starts_with("<!doctype") {
                lower.find('>').map_or(0, |i| i + 1)
            } else {
                0
            }
        });
    format!("{}{script}{}", &html[..at], &html[at..])
}

/// Decodes a chunked body. `None` when it is cut short or malformed.
pub fn dechunk(mut raw: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = raw.windows(2).position(|w| w == b"\r\n")?;
        let size_str = std::str::from_utf8(&raw[..line_end]).ok()?;
        let size = usize::from_str_radix(size_str.split(';').next()?.trim(), 16).ok()?;
        raw = &raw[line_end + 2..];
        if size == 0 {
            return Some(out);
        }
        if raw.len() < size + 2 {
            return None;
        }
        out.extend_from_slice(&raw[..size]);
        raw = &raw[size + 2..];
    }
}

fn copy_until_eof(mut from: TcpStream, mut to: TcpStream) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if to.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let _ = to.shutdown(Shutdown::Write);
}

fn simple_response(stream: &mut TcpStream, status: &str, ctype: &str, extra: &str, body: &str) {
    let _ = stream.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra}\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
}

fn serve_proxy(mut client: TcpStream, target: &Target, proxy_origin: &str) {
    let _ = client.set_read_timeout(Some(HEAD_TIMEOUT));
    let Some((mut head, early)) = read_head(&mut client) else {
        return;
    };
    let _ = client.set_read_timeout(None);
    let upgrade = head
        .get("Upgrade")
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    rewrite_request(&mut head, target, proxy_origin, upgrade);
    let Some(mut upstream) = connect(&target.host, target.port, CONNECT_TIMEOUT) else {
        simple_response(
            &mut client,
            "502 Bad Gateway",
            "text/html; charset=utf-8",
            "",
            &format!(
                "<p style=\"font:14px system-ui;padding:24px\">Nothing answers at http://{} yet. Start the dev server, then reload.</p>",
                target.authority
            ),
        );
        return;
    };
    if upstream.write_all(&head.render()).is_err() || upstream.write_all(&early).is_err() {
        return;
    }
    // The rest of the request body, or WebSocket frames, go up as they come.
    if let (Ok(c), Ok(u)) = (client.try_clone(), upstream.try_clone()) {
        std::thread::spawn(move || copy_until_eof(c, u));
    }
    let Some((mut res, mut body)) = read_head(&mut upstream) else {
        let _ = client.shutdown(Shutdown::Both);
        return;
    };
    rewrite_response(&mut res, target, proxy_origin);
    let status_ok = res
        .first
        .split(' ')
        .nth(1)
        .is_some_and(|s| s.starts_with('2'));
    let is_html = res
        .get("Content-Type")
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("text/html"));
    let encoded = res
        .get("Content-Encoding")
        .is_some_and(|v| !v.eq_ignore_ascii_case("identity"));
    if upgrade || !status_ok || !is_html || encoded || head.first.starts_with("HEAD ") {
        if !upgrade {
            // One response per connection, as asked of the dev server.
            res.set("Connection", "close".into());
        }
        if client.write_all(&res.render()).is_ok()
            && client.write_all(&body).is_ok()
            && let Ok(to) = client.try_clone()
        {
            copy_until_eof(upstream, to);
        }
        if !upgrade {
            let _ = client.shutdown(Shutdown::Both);
        }
        return;
    }
    // An HTML page: read it whole and add the script.
    let chunked = res
        .get("Transfer-Encoding")
        .is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    let length: Option<usize> = res.get("Content-Length").and_then(|v| v.parse().ok());
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if length.is_some_and(|l| body.len() >= l) || body.len() > MAX_HTML {
            break;
        }
        if chunked && body.ends_with(b"0\r\n\r\n") {
            break;
        }
        match upstream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    let decoded = if chunked {
        dechunk(&body)
    } else {
        Some(body.clone())
    };
    let page = decoded
        .filter(|b| b.len() <= MAX_HTML)
        .and_then(|b| String::from_utf8(b).ok());
    let Some(page) = page else {
        // Too large or not UTF-8: pass it on as it came.
        let _ = client.write_all(&res.render());
        let _ = client.write_all(&body);
        return;
    };
    let out = inject(&page);
    res.remove("Transfer-Encoding");
    res.set("Content-Length", out.len().to_string());
    res.set("Connection", "close".into());
    res.set("Cache-Control", "no-store".into());
    let _ = client.write_all(&res.render());
    let _ = client.write_all(out.as_bytes());
    let _ = client.shutdown(Shutdown::Both);
    let _ = upstream.shutdown(Shutdown::Both);
}

fn serve_sandbox(mut client: TcpStream) {
    let _ = client.set_read_timeout(Some(HEAD_TIMEOUT));
    let Some((head, _)) = read_head(&mut client) else {
        return;
    };
    let path = head.first.split(' ').nth(1).unwrap_or("/");
    if head.first.starts_with("GET ") && (path == "/" || path.starts_with("/?")) {
        simple_response(
            &mut client,
            "200 OK",
            "text/html; charset=utf-8",
            &format!(
                "Content-Security-Policy: {SANDBOX_CSP}\r\nX-Content-Type-Options: nosniff\r\n"
            ),
            SANDBOX_HTML,
        );
    } else {
        simple_response(&mut client, "404 Not Found", "text/plain", "", "");
    }
}

/// Where the iframe loads a preview: the proxy's origin and the path to open.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewTarget {
    /// `http://127.0.0.1:<proxy port>`
    pub proxy: String,
    pub path: String,
    /// `http://localhost:5173`
    pub target: String,
}

#[tauri::command]
pub async fn artifact_preview_open(
    state: State<'_, PreviewState>,
    url: String,
) -> Result<PreviewTarget, String> {
    let target = parse_target(&url)?;
    let mut inner = state.inner.lock().unwrap_or_else(|e| e.into_inner());
    let key = target.authority.clone();
    let live = inner
        .proxies
        .get(&key)
        .filter(|s| s.alive.load(Ordering::SeqCst))
        .map(|s| s.port);
    let port = match live {
        Some(p) => p,
        None => {
            // The proxy's own origin is known only once it listens; share it through a slot.
            let origin = Arc::new(Mutex::new(String::new()));
            let slot = Arc::clone(&origin);
            let t = target.clone();
            let server = start_server("preview proxy", move |conn| {
                let o = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
                serve_proxy(conn, &t, &o);
            })?;
            *origin.lock().unwrap_or_else(|e| e.into_inner()) =
                format!("http://127.0.0.1:{}", server.port);
            let p = server.port;
            inner.proxies.insert(key, server);
            p
        }
    };
    Ok(PreviewTarget {
        proxy: format!("http://127.0.0.1:{port}"),
        path: target.path,
        target: format!("http://{}", target.authority),
    })
}

/// Dev servers answering on this PC, as `http://localhost:<port>` URLs.
#[tauri::command]
pub async fn artifact_preview_ports(state: State<'_, PreviewState>) -> Result<Vec<String>, String> {
    let skip = state.own_ports();
    Ok(
        tauri::async_runtime::spawn_blocking(move || listening_ports(&skip))
            .await
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|p| format!("http://localhost:{p}"))
            .collect(),
    )
}

/// The sandbox page's URL, starting its server the first time.
#[tauri::command]
pub async fn artifact_sandbox_url(state: State<'_, PreviewState>) -> Result<String, String> {
    let mut inner = state.inner.lock().unwrap_or_else(|e| e.into_inner());
    let live = inner
        .sandbox
        .as_ref()
        .filter(|s| s.alive.load(Ordering::SeqCst))
        .map(|s| s.port);
    let port = match live {
        Some(p) => p,
        None => {
            let server = start_server("sandbox", serve_sandbox)?;
            let p = server.port;
            inner.sandbox = Some(server);
            p
        }
    };
    Ok(format!("http://127.0.0.1:{port}/"))
}

#[cfg(test)]
pub(crate) fn test_proxy(target: Target) -> u16 {
    let origin = Arc::new(Mutex::new(String::new()));
    let slot = Arc::clone(&origin);
    let server = start_server("preview proxy", move |conn| {
        let o = slot.lock().unwrap().clone();
        serve_proxy(conn, &target, &o);
    })
    .unwrap();
    *origin.lock().unwrap() = format!("http://127.0.0.1:{}", server.port);
    server.port
}

#[cfg(test)]
pub(crate) fn test_sandbox() -> u16 {
    start_server("sandbox", serve_sandbox).unwrap().port
}
