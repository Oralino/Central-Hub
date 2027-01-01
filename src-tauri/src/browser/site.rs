//! Project pages in the built-in browser (T-170): a read-only loopback server for the HTML files
//! of a chat's folder, so a mockup opens with its styles, scripts and pictures while `file:` stays
//! refused. Each folder gets a random host name (`<token>.localhost`), which is both the key to it
//! and its own origin, so one project's page can't read another's. Every request goes through
//! `files::resolve_file`, the file viewer's rules: nothing outside the folder, no secrets. Called
//! by `open_address` for the address bar, the "Open in browser" buttons and the agents.

use std::fs::File;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

use tauri::Url;

use crate::artifacts::preview::{Head, Server, read_head, start_server};
use crate::files::{guard, percent_decode, resolve_file, to_relative};

/// What a project page may load: its own folder, inline code, Google Fonts and the usual script
/// CDNs. It can't call or post to other sites, so a page from a cloned repository can't simply
/// send the project's files away (a page that navigates itself elsewhere still could).
const CSP: &str = "default-src 'self' data: blob:; \
script-src 'self' 'unsafe-inline' 'unsafe-eval' blob: https://cdn.jsdelivr.net https://unpkg.com https://cdnjs.cloudflare.com https://cdn.tailwindcss.com https://esm.sh; \
style-src 'self' 'unsafe-inline' https://fonts.googleapis.com https://cdn.jsdelivr.net https://unpkg.com https://cdnjs.cloudflare.com; \
font-src 'self' data: https://fonts.gstatic.com https://cdn.jsdelivr.net https://unpkg.com https://cdnjs.cloudflare.com; \
connect-src 'self' data: blob:; object-src 'none'; base-uri 'self'; form-action 'self'; frame-ancestors 'self'";

const IO_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Sites {
    server: Option<Server>,
    /// Folder (canonical) and the host token it is served under, for this run of Central.
    open: Vec<(PathBuf, String)>,
}

static SITES: Mutex<Sites> = Mutex::new(Sites {
    server: None,
    open: Vec::new(),
});

/// Trims whitespace and surrounding quotes, backticks or angle brackets pasted from chat or
/// Windows "Copy as path" (T-227).
fn trim_wrapping(raw: &str) -> &str {
    raw.trim()
        .trim_matches(|c| matches!(c, '`' | '"' | '\'' | '<' | '>'))
        .trim()
}

/// Splits `?query` and `#fragment` only when they follow a page extension (`.html`, `.htm`,
/// `.svg`), so `#` inside a file name like `my mockups/a#1.html` stays part of the path.
fn split_page_suffix(s: &str) -> (&str, Option<&str>, Option<&str>) {
    for (i, ch) in s.char_indices() {
        if matches!(ch, '?' | '#') && is_page(&s[..i]) {
            let rest = &s[i..];
            let (query, fragment) = if let Some(q) = rest.strip_prefix('?') {
                match q.split_once('#') {
                    Some((q, f)) => (Some(q), Some(f)),
                    None => (Some(q), None),
                }
            } else {
                (None, rest.strip_prefix('#'))
            };
            return (&s[..i], query, fragment);
        }
    }
    (s, None, None)
}

/// Is this typed text a file rather than a web address? `Some(path)` when it is: a drive path,
/// a `file:` address, `./x`, or a relative path whose first part can't be a host name
/// (`brain/design/a.html`, `index.html`, with optional `?query` / `#fragment` or wrapping quotes).
/// Pure, so the rules are tested without a folder.
pub fn local_path(raw: &str) -> Option<&str> {
    let raw = trim_wrapping(raw);
    let b = raw.as_bytes();
    let drive = b.len() >= 3
        && b[0].is_ascii_alphabetic()
        && b[1] == b':'
        && (b[2] == b'\\' || b[2] == b'/');
    let file_scheme = raw
        .get(..5)
        .is_some_and(|s| s.eq_ignore_ascii_case("file:"));
    if drive || file_scheme || raw.starts_with("\\\\") || raw.starts_with("./") {
        return Some(raw);
    }
    let (path, _, _) = split_page_suffix(raw);
    if path.contains("://") || !is_page(path) {
        return None;
    }
    let first = path.split(['/', '\\']).next().unwrap_or(path);
    let whole = first.len() == path.len();
    let host_like = (first.contains('.') && !first.starts_with('.'))
        || first.contains(':')
        || first.eq_ignore_ascii_case("localhost");
    (whole || !host_like).then_some(raw)
}

/// Files the browser opens as a page. Everything else has a viewer of its own in Central.
fn is_page(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".html", ".htm", ".svg"].iter().any(|e| lower.ends_with(e))
}

/// The address that shows the project file `path` (any shape the file viewer takes, plus optional
/// `?query` and `#fragment` after the extension) of the chat folder `root`, starting the server
/// the first time. Errors are in plain words for the toolbar.
pub fn page_url(root: Option<&str>, path: &str) -> Result<Url, String> {
    let root = root
        .filter(|r| !r.trim().is_empty())
        .ok_or("This chat has no project folder, so the browser can't open files.")?;
    let root = guard::checked_root(root)?;
    if holds_home(&root, dirs_home().as_deref()) {
        return Err(
            "This chat runs in your home folder, not a project, so the browser doesn't open files from it."
                .into(),
        );
    }
    let (file_part, query, fragment) = split_page_suffix(trim_wrapping(path));
    // A mistyped path, not a file that went away: say so.
    if let Ok(rel) = to_relative(&root, file_part)
        && !root.join(&rel).exists()
    {
        return Err(format!("There is no {rel} in this chat's folder."));
    }
    let (rel, _) = resolve_file(&root, file_part)?;
    if !is_page(&rel) {
        return Err(format!(
            "The browser opens HTML and SVG files. Open {rel} from Files instead."
        ));
    }
    let mut sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
    let port = match &sites.server {
        Some(s) if s.alive.load(Ordering::SeqCst) => s.port,
        _ => {
            let server = start_server("project-pages", serve)?;
            let port = server.port;
            sites.server = Some(server);
            port
        }
    };
    let token = match sites.open.iter().find(|(r, _)| *r == root) {
        Some((_, t)) => t.clone(),
        None => {
            // 128 bits; a host label holds at most 63 characters.
            let t = crate::orchestrator::hub_mcp::generate_hex_token()?[..32].to_string();
            sites.open.push((root, t.clone()));
            t
        }
    };
    let mut url =
        Url::parse(&format!("http://{token}.localhost:{port}/")).map_err(|e| e.to_string())?;
    url.path_segments_mut()
        .map_err(|()| "That file has no address.")?
        .extend(rel.split('/').filter(|c| !c.is_empty() && *c != "."));
    if let Some(q) = query {
        url.set_query(Some(q));
    }
    if let Some(f) = fragment {
        url.set_fragment(Some(f));
    }
    Ok(url)
}

fn dirs_home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// Is `root` the home folder or a folder above it (a drive)? Serving that would open everything.
fn holds_home(root: &Path, home: Option<&Path>) -> bool {
    root.parent().is_none()
        || home
            .and_then(|h| std::fs::canonicalize(h).ok())
            .is_some_and(|h| h.starts_with(root))
}

/// The folder a request's Host header names. The port is part of the match, and a foreign name
/// that resolves to this PC (DNS rebinding) matches nothing.
fn root_of(host: &str) -> Option<PathBuf> {
    let sites = SITES.lock().unwrap_or_else(|e| e.into_inner());
    let port = sites.server.as_ref()?.port;
    let host = host.to_ascii_lowercase();
    sites
        .open
        .iter()
        .find(|(_, t)| host == format!("{t}.localhost:{port}"))
        .map(|(r, _)| r.clone())
}

/// One request: GET or HEAD of one file.
fn serve(mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
    let Some((head, _)) = read_head(&mut stream) else {
        return;
    };
    let head_only = head.first.starts_with("HEAD ");
    let _ = match find(&head) {
        Ok((file, len, mime)) => {
            respond(&mut stream, "200 OK", mime, len, file.take(len), head_only)
        }
        Err((status, why)) => respond(
            &mut stream,
            status,
            "text/plain; charset=utf-8",
            why.len() as u64,
            why.as_bytes(),
            head_only,
        ),
    };
}

type Refusal = (&'static str, String);

/// The open file a request asks for, its length and type, or the refusal to send.
fn find(head: &Head) -> Result<(File, u64, &'static str), Refusal> {
    let mut parts = head.first.split(' ');
    if !matches!(parts.next(), Some("GET" | "HEAD")) {
        return Err(("405 Method Not Allowed", "Read only.".into()));
    }
    let missing = |why: String| ("404 Not Found", why);
    let root = head
        .get("host")
        .and_then(root_of)
        .ok_or_else(|| missing("Not found.".into()))?;
    let target = parts.next().unwrap_or("/");
    let path = percent_decode(target.split(['?', '#']).next().unwrap_or("/"));
    let path = path.strip_prefix('/').unwrap_or(&path);
    let path = if path.is_empty() || path.ends_with('/') {
        format!("{path}index.html")
    } else {
        path.to_string()
    };
    let (rel, full) = resolve_file(&root, &path).map_err(missing)?;
    let file = File::open(&full).map_err(|_| missing(format!("{rel} can't be read.")))?;
    let len = file
        .metadata()
        .map_err(|_| missing(format!("{rel} can't be read.")))?
        .len();
    Ok((file, len, mime(&rel)))
}

fn respond(
    out: &mut TcpStream,
    status: &str,
    mime: &str,
    len: u64,
    mut body: impl Read,
    head_only: bool,
) -> io::Result<()> {
    // no-store: Reload always shows the file as it is now. no-referrer: the host name is the key
    // to the folder, so it isn't told to the font and script hosts.
    write!(
        out,
        "HTTP/1.1 {status}\r\nContent-Type: {mime}\r\nContent-Length: {len}\r\n\
         Cache-Control: no-store\r\nContent-Security-Policy: {CSP}\r\n\
         X-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n"
    )?;
    if !head_only {
        io::copy(&mut body, out)?;
    }
    out.flush()
}

fn mime(rel: &str) -> &'static str {
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        "wasm" => "application/wasm",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "ogg" => "audio/ogg",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn get(url: &Url, path: &str, host: Option<&str>, method: &str) -> String {
        let port = url.port().unwrap();
        let own = format!("{}:{port}", url.host_str().unwrap());
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            s,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\n\r\n",
            host.unwrap_or(&own)
        )
        .unwrap();
        let mut out = String::new();
        s.read_to_string(&mut out).unwrap();
        out
    }

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        std::fs::create_dir_all(r.join("my mockups")).unwrap();
        std::fs::create_dir_all(r.join(".git")).unwrap();
        std::fs::write(r.join("my mockups/a#1.html"), "<h1>hello</h1>").unwrap();
        std::fs::write(r.join("index.html"), "home").unwrap();
        std::fs::write(r.join("style.css"), "b{}").unwrap();
        std::fs::write(r.join(".env"), "KEY=topsecret").unwrap();
        std::fs::write(r.join(".git/config"), "topsecret").unwrap();
        dir
    }

    #[test]
    fn files_are_told_from_addresses() {
        for file in [
            "C:\\p\\a.html",
            "c:/p/a.html",
            "file:///C:/p/a.html",
            "FILE:///C:/p/a.html",
            "\\\\host\\share\\a.html",
            "./a.txt",
            "brain/design/mockups/jobs.html",
            "brain/design/mockups/jobs.html?themes",
            "brain/design/mockups/jobs.html?themes#top",
            "brain/design/mockups/jobs.html#top",
            "my mockups/a.HTML",
            "my mockups/a#1.html?v=2#sec",
            "index.html",
            ".superdesign/a.html",
        ] {
            assert_eq!(local_path(file), Some(file), "{file}");
        }
        assert_eq!(local_path("\"C:\\p\\a.html\""), Some("C:\\p\\a.html"));
        assert_eq!(
            local_path("`brain/design/a.html?themes`"),
            Some("brain/design/a.html?themes")
        );
        for web in [
            "example.com/a.html",
            "example.com/a.html?x=1",
            "localhost/a.html",
            "localhost:5173/a.html",
            "https://example.com/a.html",
            "example.com",
            "rust lifetimes",
            "intranet/page",
            "",
        ] {
            assert_eq!(local_path(web), None, "{web}");
        }
    }

    #[test]
    fn a_project_page_is_served_with_its_files_and_nothing_else() {
        let dir = project();
        let root = dir.path().to_str().unwrap();
        let url = page_url(Some(root), "my mockups/a#1.html").unwrap();
        assert_eq!(url.path(), "/my%20mockups/a%231.html");
        assert_eq!(url.query(), None);
        assert_eq!(url.fragment(), None);

        let with_qs = page_url(Some(root), "\"my mockups/a#1.html?themes#top\"").unwrap();
        assert_eq!(with_qs.path(), "/my%20mockups/a%231.html");
        assert_eq!(with_qs.query(), Some("themes"));
        assert_eq!(with_qs.fragment(), Some("top"));

        let with_hash = page_url(Some(root), "`index.html#sec`").unwrap();
        assert_eq!(with_hash.path(), "/index.html");
        assert_eq!(with_hash.query(), None);
        assert_eq!(with_hash.fragment(), Some("sec"));
        let page = get(&url, url.path(), None, "GET");
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.ends_with("<h1>hello</h1>"));
        assert!(page.contains("connect-src 'self'"));
        assert!(page.contains("Referrer-Policy: no-referrer"));
        assert!(get(&url, "/style.css?v=2", None, "GET").contains("text/css"));
        assert!(get(&url, "/", None, "GET").ends_with("home"));
        assert!(!get(&url, "/index.html", None, "HEAD").contains("home"));

        for bad in [
            "/.env",
            "/%2eenv",
            "/.env::$DATA",
            "/.git/config",
            "/../x.html",
            "/%2e%2e/x.html",
            "/..%5cx.html",
            "/C:/Windows/win.ini",
            "/file:///C:/Windows/win.ini",
            "//host/share/x.html",
            "/my%20mockups",
            "/nope.html",
        ] {
            let r = get(&url, bad, None, "GET");
            assert!(r.starts_with("HTTP/1.1 404"), "{bad}: {r}");
            assert!(!r.contains("topsecret"), "{bad}");
        }
        assert!(get(&url, "/index.html", None, "POST").starts_with("HTTP/1.1 405"));
        // Another name for this PC, or a guessed one, opens nothing.
        let port = url.port().unwrap();
        for host in [
            format!("127.0.0.1:{port}"),
            format!("evil.example:{port}"),
            format!("{}.localhost:{port}", "0".repeat(32)),
        ] {
            assert!(get(&url, "/index.html", Some(&host), "GET").starts_with("HTTP/1.1 404"));
        }
    }

    #[test]
    fn each_folder_keeps_its_own_host() {
        let (a, b) = (project(), project());
        let url = |d: &tempfile::TempDir| page_url(d.path().to_str(), "index.html").unwrap();
        assert_eq!(url(&a), url(&a));
        assert_ne!(url(&a).host_str(), url(&b).host_str());
    }

    #[test]
    fn what_cannot_be_opened_says_why() {
        let dir = project();
        let root = dir.path().to_str();
        let err = |root, path| page_url(root, path).unwrap_err();
        assert!(err(None, "index.html").contains("no project folder"));
        assert!(err(root, "nope.html").contains("There is no nope.html"));
        assert!(err(root, "C:\\Windows\\a.html").contains("outside this chat's folder"));
        assert!(err(root, "style.css").contains("HTML and SVG"));
        assert!(err(root, ".env").contains("secret"));
        let home = std::env::var("USERPROFILE").unwrap();
        assert!(err(Some(&home), "index.html").contains("home folder"));
    }

    #[test]
    fn a_folder_that_holds_the_home_folder_is_not_a_project() {
        let home = tempfile::tempdir().unwrap();
        let canon = std::fs::canonicalize(home.path()).unwrap();
        std::fs::create_dir(canon.join("proj")).unwrap();
        assert!(holds_home(&canon, Some(home.path())));
        assert!(holds_home(canon.parent().unwrap(), Some(home.path())));
        assert!(!holds_home(&canon.join("proj"), Some(home.path())));
    }
}
