use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::preview::*;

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
