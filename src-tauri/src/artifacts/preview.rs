//! Web artifacts (T-066): dev-server discovery for the browser tab and the live component's
//! sandbox.
//!
//! **Ports.** `artifact_preview_ports` lists the dev servers answering on this PC among the
//! usual ports, for the browser tab's start page. The page itself loads in the hub's native
//! browser webview (`browser/`), not through a proxy.
//!
//! **Sandbox.** The live component renders in an iframe loaded from a loopback server, whose
//! page forbids every network request (`connect-src 'none'`) and is framed with
//! `sandbox="allow-scripts"` (no same origin, no storage). The UI posts it the runtime and the
//! component's files. The server listens on `127.0.0.1` only.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::State;

const MAX_HEAD: usize = 64 * 1024;
const MAX_CONNECTIONS: usize = 96;
const HEAD_TIMEOUT: Duration = Duration::from_secs(30);
/// Ports dev servers usually use, checked when the owner opens a preview without a URL.
const DEV_PORTS: [u16; 14] = [
    5173, 5174, 5175, 3000, 3001, 4200, 4321, 8080, 8000, 8888, 5000, 1234, 6006, 4173,
];
/// The hub's own dev server (`tauri dev`), never offered as a preview.
const HUB_DEV_PORTS: [u16; 2] = [1420, 1421];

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

/// A loopback server; also used by the browser's project pages (`browser/site.rs`).
pub(crate) struct Server {
    pub(crate) port: u16,
    pub(crate) alive: Arc<AtomicBool>,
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

pub(crate) fn start_server(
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
}

/// Reads up to the end of the head. Returns the head and any bytes read past it.
pub(crate) fn read_head(stream: &mut TcpStream) -> Option<(Head, Vec<u8>)> {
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

fn simple_response(stream: &mut TcpStream, status: &str, ctype: &str, extra: &str, body: &str) {
    let _ = stream.write_all(
        format!(
            "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{extra}\r\n{body}",
            body.len()
        )
        .as_bytes(),
    );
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

/// Dev servers answering on this PC, as `http://localhost:<port>` URLs.
#[tauri::command]
pub async fn artifact_preview_ports(state: State<'_, PreviewState>) -> Result<Vec<String>, String> {
    crate::guard::answered(async move {
        let skip = state.own_ports();
        Ok(
            tauri::async_runtime::spawn_blocking(move || listening_ports(&skip))
                .await
                .map_err(|e| e.to_string())?
                .into_iter()
                .map(|p| format!("http://localhost:{p}"))
                .collect(),
        )
    })
    .await
}

/// The sandbox page's URL, starting its server the first time.
#[tauri::command]
pub fn artifact_sandbox_url(state: State<'_, PreviewState>) -> Result<String, String> {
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
pub(crate) fn test_sandbox() -> u16 {
    start_server("sandbox", serve_sandbox).unwrap().port
}
