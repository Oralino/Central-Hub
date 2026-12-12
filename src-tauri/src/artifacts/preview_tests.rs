use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

use super::preview::*;

#[test]
fn only_http_urls_on_this_pc_are_previewed() {
    let t = parse_target("http://localhost:5173/invoices?x=1").unwrap();
    assert_eq!(t.authority, "localhost:5173");
    assert_eq!(t.path, "/invoices?x=1");
    assert_eq!(parse_target("localhost:3000").unwrap().path, "/");
    assert_eq!(parse_target(":8080").unwrap().authority, "localhost:8080");
    assert_eq!(parse_target("http://127.0.0.1").unwrap().port, 80);
    assert_eq!(parse_target("http://[::1]:4200/").unwrap().host, "[::1]");
    for bad in [
        "https://localhost:5173",
        "http://example.com",
        "http://192.168.1.5:3000",
        "http://localhost.evil.com:3000",
        "http://user:pw@localhost:3000",
        "file:///C:/x.html",
        "http://localhost:99999",
        "http://localhost:0",
    ] {
        assert!(parse_target(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_script_goes_right_after_head() {
    let out = inject("<!doctype html><html><head><title>x</title></head><body></body></html>");
    let at = out.find("<script data-hub-preview>").unwrap();
    assert_eq!(&out[at - 6..at], "<head>");
    let bare = inject("<!DOCTYPE html><p>hi</p>");
    assert!(bare.starts_with("<!DOCTYPE html><script data-hub-preview>"));
    assert!(inject("<p>hi</p>").starts_with("<script data-hub-preview>"));
}

#[test]
fn chunked_bodies_decode() {
    assert_eq!(
        dechunk(b"5\r\nhello\r\n6;x=1\r\n world\r\n0\r\n\r\n").unwrap(),
        b"hello world"
    );
    assert!(dechunk(b"5\r\nhel").is_none());
}

#[test]
fn requests_point_at_the_dev_server() {
    let target = parse_target("http://localhost:5173").unwrap();
    let mut head = parse_head(
        b"GET /a HTTP/1.1\r\nHost: 127.0.0.1:9\r\nOrigin: http://127.0.0.1:9\r\nReferer: http://127.0.0.1:9/x\r\nAccept-Encoding: gzip\r\nConnection: keep-alive",
    )
    .unwrap();
    rewrite_request(&mut head, &target, "http://127.0.0.1:9", false);
    assert_eq!(head.get("Host"), Some("localhost:5173"));
    assert_eq!(head.get("Origin"), Some("http://localhost:5173"));
    assert_eq!(head.get("Referer"), Some("http://localhost:5173/x"));
    assert_eq!(head.get("Accept-Encoding"), Some("identity"));
    assert_eq!(head.get("Connection"), Some("close"));

    let mut res = parse_head(
        b"HTTP/1.1 302 Found\r\nLocation: http://localhost:5173/login\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'",
    )
    .unwrap();
    rewrite_response(&mut res, &target, "http://127.0.0.1:9");
    assert_eq!(res.get("Location"), Some("http://127.0.0.1:9/login"));
    assert!(res.get("X-Frame-Options").is_none());
    assert!(res.get("Content-Security-Policy").is_none());
}

/// A one-request-at-a-time server that answers every request with `reply` and reports
/// the request head it got.
fn fake_dev_server(reply: &'static [u8]) -> (u16, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let mut conn = conn.unwrap();
            let mut buf = Vec::new();
            let mut b = [0u8; 1024];
            while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = conn.read(&mut b).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&b[..n]);
            }
            let _ = tx.send(String::from_utf8_lossy(&buf).into_owned());
            conn.write_all(reply).unwrap();
        }
    });
    (port, rx)
}

fn get(port: u16, path: &str) -> String {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept-Encoding: gzip\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

#[test]
fn html_pages_get_the_script_and_other_files_pass_through() {
    let (dev, seen) = fake_dev_server(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nTransfer-Encoding: chunked\r\nX-Frame-Options: DENY\r\n\r\nd\r\n<head></head>\r\n0\r\n\r\n",
    );
    let proxy = test_proxy(parse_target(&format!("http://127.0.0.1:{dev}")).unwrap());
    let res = get(proxy, "/page");
    assert!(res.contains("<head><script data-hub-preview>"), "{res}");
    assert!(!res.to_ascii_lowercase().contains("x-frame-options"));
    assert!(!res.to_ascii_lowercase().contains("transfer-encoding"));
    let req = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(req.starts_with("GET /page HTTP/1.1"));
    assert!(req.contains(&format!("Host: 127.0.0.1:{dev}")));
    assert!(req.contains("Accept-Encoding: identity"));

    let (dev2, _) = fake_dev_server(
        b"HTTP/1.1 200 OK\r\nContent-Type: text/javascript\r\nContent-Length: 9\r\n\r\nexport {}",
    );
    let proxy2 = test_proxy(parse_target(&format!("http://localhost:{dev2}")).unwrap());
    let res = get(proxy2, "/main.js");
    assert!(res.ends_with("\r\n\r\nexport {}"), "{res}");
    assert!(!res.contains("data-hub-preview"));
}

#[test]
fn a_stopped_dev_server_gets_a_readable_page() {
    // Bind and drop, so nothing listens on the port.
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let proxy = test_proxy(parse_target(&format!("http://127.0.0.1:{port}")).unwrap());
    let res = get(proxy, "/");
    assert!(res.starts_with("HTTP/1.1 502"));
    assert!(res.contains("Start the dev server"));
}

#[test]
fn the_sandbox_page_forbids_the_network() {
    let port = test_sandbox();
    let res = get(port, "/");
    assert!(res.starts_with("HTTP/1.1 200"));
    assert!(res.contains("Content-Security-Policy: default-src 'none'"));
    assert!(!res.contains("connect-src"));
    assert!(res.contains("hub-sandbox-ready"));
    assert!(get(port, "/other").starts_with("HTTP/1.1 404"));
}

#[test]
fn port_probe_finds_nothing_it_is_told_to_skip() {
    // Only checks that it returns and honours the skip list; which ports answer depends on
    // the machine.
    let all = listening_ports(&[]);
    let skipped = listening_ports(&all);
    assert!(skipped.iter().all(|p| !all.contains(p)));
}
