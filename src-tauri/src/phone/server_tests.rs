//! The phone server over real connections, with a pretend app behind it (T-188).

use super::*;
use crate::phone::passkey::tests::Phone as Finger;

const HOST: &str = "pc.example.ts.net";
const ORIGIN: &str = "https://pc.example.ts.net";

/// Notes every command that got past the gate.
#[derive(Default)]
struct Fake(Mutex<Vec<String>>, AtomicBool);

impl Core for Fake {
    fn invoke(&self, cmd: &str, args: Value) -> Result<String, Value> {
        if cmd == "get_settings" {
            let full = self.1.load(Ordering::SeqCst);
            let mode = if full { "fullAccess" } else { "acceptEdits" };
            return Ok(json!({ "workerPermissions": mode }).to_string());
        }
        lock(&self.0).push(format!("{cmd} {args}"));
        if cmd == "get_job" {
            return Err(json!({ "code": 7 }));
        }
        Ok(r#"["ok"]"#.into())
    }
    fn asset(&self, path: &str) -> Option<(Vec<u8>, String)> {
        Some((path.as_bytes().to_vec(), "text/html".into()))
    }
    fn changed(&self) {}
}

struct Setup {
    port: u16,
    shared: Arc<Shared>,
    core: Arc<Fake>,
    _dir: tempfile::TempDir,
}

impl Drop for Setup {
    fn drop(&mut self) {
        self.shared.stop(self.port);
    }
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let core = Arc::new(Fake::default());
    let phones = Arc::new(Mutex::new(Phones::load(dir.path())));
    let shared = Arc::new(Shared::new(phones, vec![HOST.into()], core.clone()).unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let serving = Arc::clone(&shared);
    std::thread::spawn(move || serve(&listener, &serving));
    Setup {
        port,
        shared,
        core,
        _dir: dir,
    }
}

impl Setup {
    fn connect(&self, text: &str) -> TcpStream {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(text.as_bytes()).unwrap();
        s
    }

    fn raw(&self, text: &str) -> (u16, String) {
        let mut out = String::new();
        let _ = self.connect(text).read_to_string(&mut out);
        let status = out.split(' ').nth(1).and_then(|s| s.parse().ok());
        (status.unwrap_or(0), out)
    }

    /// A POST as the phone's page sends it. Returns the status and the JSON body.
    fn post(&self, path: &str, cookie: &str, body: &Value) -> (u16, Value) {
        let body = body.to_string();
        let (status, out) = self.raw(&format!(
            "POST /phone/api/{path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nCookie: a=b; {COOKIE}={cookie}\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        ));
        let json = out.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(json).unwrap_or(Value::Null))
    }

    fn pair(&self) -> String {
        let mut phones = lock(&self.shared.phones);
        let code = phones.open_code().unwrap();
        phones.pair(&code, "Test").unwrap()
    }

    fn ran(&self) -> usize {
        lock(&self.core.0).len()
    }

    fn set_up_finger(&self, cookie: &str, finger: &Finger, proof: Option<Value>) -> (u16, Value) {
        let (_, start) = self.post("passkey/start", cookie, &json!({}));
        let c = start["challenge"].as_str().unwrap();
        let body = json!({
            "id": finger.key.id,
            "publicKey": finger.key.public_key,
            "clientData": Finger::client_data("webauthn.create", c, ORIGIN),
            "proof": proof,
        });
        self.post("passkey/finish", cookie, &body)
    }
}

fn proof(finger: &Finger, challenge: &Value) -> Value {
    let p = finger.sign(challenge.as_str().unwrap(), ORIGIN, 5);
    json!({
        "challenge": p.challenge, "id": p.id, "clientData": p.client_data,
        "authData": p.auth_data, "signature": p.signature,
    })
}

#[test]
fn nothing_runs_without_a_paired_phone() {
    let s = setup();
    for path in ["invoke", "passkey/start", "passkey/finish", "unpair"] {
        for cookie in ["", "wrong"] {
            let (status, _) = s.post(path, cookie, &json!({ "cmd": "list_chats" }));
            assert_eq!(status, 401, "{path}");
        }
    }
    let (status, _) = s.raw(&format!(
        "GET /phone/api/events HTTP/1.1\r\nHost: {HOST}\r\n\r\n"
    ));
    assert_eq!(status, 401);
    assert_eq!(s.ran(), 0);
}

#[test]
fn pairs_over_http_with_a_locked_down_cookie() {
    let s = setup();
    let code = lock(&s.shared.phones).open_code().unwrap();
    let body = json!({ "code": code, "name": "Pixel" }).to_string();
    let (status, out) = s.raw(&format!(
        "POST /phone/api/pair HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    ));
    assert_eq!(status, 200);
    let cookie = out.lines().find(|l| l.starts_with("Set-Cookie")).unwrap();
    for flag in ["HttpOnly", "Secure", "SameSite=Strict"] {
        assert!(cookie.contains(flag), "{flag}");
    }
    let token = cookie.split('=').nth(1).unwrap().split(';').next().unwrap();
    let (status, r) = s.post("invoke", token, &json!({ "cmd": "list_chats" }));
    assert_eq!((status, &r["result"][0]), (200, &json!("ok")));
}

#[test]
fn other_sites_and_addresses_are_refused() {
    let s = setup();
    let cookie = s.pair();
    let send = |extra: &str, host: &str| {
        s.raw(&format!(
            "POST /phone/api/invoke HTTP/1.1\r\nHost: {host}\r\n{extra}Cookie: {COOKIE}={cookie}\r\nContent-Length: 20\r\n\r\n{{\"cmd\":\"list_chats\"}}"
        ))
        .0
    };
    let json = "Content-Type: application/json\r\n";
    assert_eq!(send(json, HOST), 200, "the page itself");
    assert_eq!(send(json, "evil.example"), 403);
    assert_eq!(send("", HOST), 403, "a plain form");
    assert_eq!(
        send(&format!("{json}Origin: https://evil.example\r\n"), HOST),
        403
    );
    assert_eq!(
        send(&format!("{json}Sec-Fetch-Site: cross-site\r\n"), HOST),
        403
    );
    assert_eq!(
        send(&format!("{json}Host: evil.example\r\n"), HOST),
        400,
        "two hosts"
    );
    assert_eq!(s.ran(), 1);
}

#[test]
fn the_gate_refuses_desktop_only_and_unknown_commands() {
    let s = setup();
    let cookie = s.pair();
    for cmd in [
        "terminal_open",
        "phone_set_confirm",
        "plugin:event|emit",
        "nope",
        "",
    ] {
        let (status, r) = s.post("invoke", &cookie, &json!({ "cmd": cmd }));
        assert_eq!((status, &r["desktopOnly"]), (403, &json!(true)), "{cmd}");
    }
    assert_eq!(s.ran(), 0);
    let (status, r) = s.post("invoke", &cookie, &json!({ "cmd": "get_job" }));
    assert_eq!(
        (status, &r["error"]["code"]),
        (400, &json!(7)),
        "the command's own error"
    );
}

#[test]
fn risky_commands_run_only_after_a_confirmation_of_exactly_that() {
    let s = setup();
    let cookie = s.pair();
    let merge = json!({ "cmd": "merge_pr", "args": { "jobId": "1" } });
    let (status, r) = s.post("invoke", &cookie, &merge);
    assert_eq!((status, &r["setup"]), (428, &json!(true)), "no passkey yet");

    let finger = Finger::new();
    assert_eq!(s.set_up_finger(&cookie, &finger, None).0, 200);
    let (status, r) = s.post("invoke", &cookie, &merge);
    assert_eq!(status, 428);
    let good = proof(&finger, &r["confirm"]["challenge"]);

    let other = json!({ "cmd": "merge_pr", "args": { "jobId": "2" }, "proof": good });
    assert_eq!(s.post("invoke", &cookie, &other).0, 400, "another job");
    let used = json!({ "cmd": "merge_pr", "args": { "jobId": "1" }, "proof": good });
    assert_eq!(
        s.post("invoke", &cookie, &used).0,
        400,
        "that try used it up"
    );
    assert_eq!(s.ran(), 0);

    let (_, r) = s.post("invoke", &cookie, &merge);
    let good = proof(&finger, &r["confirm"]["challenge"]);
    let right = json!({ "cmd": "merge_pr", "args": { "jobId": "1" }, "proof": good });
    assert_eq!(s.post("invoke", &cookie, &right).0, 200);
    assert_eq!(s.ran(), 1);

    lock(&s.shared.phones).set_confirm(false).unwrap();
    assert_eq!(
        s.post("invoke", &cookie, &merge).0,
        200,
        "checks turned off"
    );
}

#[test]
fn starting_a_job_is_confirmed_only_while_workers_have_full_access() {
    let s = setup();
    let cookie = s.pair();
    let job = json!({ "cmd": "start_job", "args": { "request": {} } });
    assert_eq!(s.post("invoke", &cookie, &job).0, 200);
    s.core.1.store(true, Ordering::SeqCst);
    assert_eq!(s.post("invoke", &cookie, &job).0, 428);
    assert_eq!(s.ran(), 1);
}

#[test]
fn a_passkey_is_only_replaced_with_the_old_one() {
    let s = setup();
    let cookie = s.pair();
    let (old, new) = (Finger::new(), Finger::new());
    assert_eq!(s.set_up_finger(&cookie, &old, None).0, 200);
    lock(&s.shared.phones).set_confirm(false).unwrap();
    let (status, r) = s.set_up_finger(&cookie, &new, None);
    assert_eq!(status, 428, "even with checks off");
    let c = &r["confirm"]["challenge"];
    assert_eq!(s.set_up_finger(&cookie, &new, Some(proof(&new, c))).0, 400);
    let (_, r) = s.set_up_finger(&cookie, &new, None);
    let c = &r["confirm"]["challenge"];
    assert_eq!(s.set_up_finger(&cookie, &new, Some(proof(&old, c))).0, 200);
}

#[test]
fn serves_only_the_phone_app() {
    let s = setup();
    let get = |path: &str| s.raw(&format!("GET {path} HTTP/1.1\r\nHost: {HOST}\r\n\r\n"));
    let (status, out) = get("/");
    assert!(
        status == 200 && out.ends_with("/phone.html") && out.contains("frame-ancestors 'none'")
    );
    assert_eq!(get("/assets/app.js").0, 200);
    for path in ["/index.html", "/assets/../index.html", "/settings.json"] {
        assert_eq!(get(path).0, 404, "{path}");
    }
}

/// Reads the stream until `want` appears or it ends.
fn read_until(stream: &mut TcpStream, want: &str) -> String {
    let mut all = String::new();
    let mut chunk = [0u8; 4096];
    while !all.contains(want) {
        match stream.read(&mut chunk) {
            Ok(n) if n > 0 => all.push_str(&String::from_utf8_lossy(&chunk[..n])),
            _ => break,
        }
    }
    all
}

#[test]
fn a_phone_catches_up_and_loses_the_stream_when_removed() {
    let s = setup();
    let cookie = s.pair();
    let open = |query: &str| {
        s.connect(&format!(
            "GET /phone/api/events{query} HTTP/1.1\r\nHost: {HOST}\r\nCookie: {COOKIE}={cookie}\r\n\r\n"
        ))
    };
    let mut first = open("");
    let hello = read_until(&mut first, "\n\n");
    let hello = read_until(&mut first, "hello").to_string() + &hello;
    assert!(hello.contains(r#""gap":false"#), "{hello}");
    s.shared.publish("chat-event", r#"{"n":1}"#);
    assert!(read_until(&mut first, r#"{"n":1}"#).contains(r#""name":"chat-event""#));
    drop(first);
    s.shared.publish("chat-event", r#"{"n":2}"#);
    s.shared.publish("chats-changed", "");

    let boot = lock(&s.shared.events).boot.clone();
    let mut back = open(&format!("?boot={boot}&since=1"));
    let got = read_until(&mut back, "chats-changed");
    assert!(
        got.contains(r#"{"n":2}"#) && !got.contains(r#"{"n":1}"#),
        "{got}"
    );
    assert!(got.contains(r#""gap":false"#));
    assert!(read_until(&mut open("?boot=old&since=1"), "lastId").contains(r#""gap":true"#));

    let id = lock(&s.shared.phones).list()[0].id.clone();
    lock(&s.shared.phones).remove(&id).unwrap();
    s.shared.wake();
    s.shared.publish("chat-event", r#"{"secret":1}"#);
    assert!(!read_until(&mut back, "secret").contains("secret"));
}
