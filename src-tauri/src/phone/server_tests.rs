//! The phone server over real connections, with a pretend app behind it (T-188).

use super::*;
use crate::phone::passkey::tests::Phone as Finger;

const HOST: &str = "pc.example.ts.net";
const ORIGIN: &str = "https://pc.example.ts.net";

/// Notes every command that got past the gate.
#[derive(Default)]
struct Fake(Mutex<Vec<String>>, AtomicBool);

impl Core for Fake {
    fn invoke(&self, cmd: &str, args: Args) -> Result<Reply, Value> {
        let json = |v: Value| Ok(Reply::Json(v.to_string()));
        let args = match args {
            Args::Json(v) => v,
            Args::Raw(b, h) => json!({ "bytes": b.len(), "headers": h }),
        };
        if cmd == "get_settings" {
            let full = self.1.load(Ordering::SeqCst);
            let mode = if full { "fullAccess" } else { "acceptEdits" };
            return json(json!({ "workerPermissions": mode }));
        }
        let here = env!("CARGO_MANIFEST_DIR");
        match cmd {
            "list_chats" if args == json!({}) => {
                let paths = json!([{ "path": here }]);
                lock(&self.0).push("list_chats".into());
                return json(json!({ "0": "ok", "folders": paths }));
            }
            "list_jobs" => return json(json!([])),
            "list_active_chat_runs" => {
                return json(json!([
                    { "runId": "safe", "mode": "acceptEdits" },
                    { "runId": "full", "mode": "fullAccess" },
                ]));
            }
            _ => {}
        }
        lock(&self.0).push(format!("{cmd} {args}"));
        if cmd == "get_job" {
            return Err(json!({ "code": 7 }));
        }
        match cmd {
            "file_serve" => json(json!(format!("{here}\\Cargo.toml"))),
            "browser_phone_open" => json(json!("page-1")),
            "artifact_read_bytes" => Ok(Reply::Raw(vec![1, 2, 255])),
            _ => json(json!(["ok"])),
        }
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
    let store = Arc::new(crate::providers::credentials::MemoryCredentialStore::new());
    let push = Sender::new(Arc::clone(&phones), store);
    let shared = Arc::new(Shared::new(phones, vec![HOST.into()], core.clone(), push).unwrap());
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
    assert_eq!((status, &r["result"]["0"]), (200, &json!("ok")));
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
        "browser_open",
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

/// Extensions from a phone (T-211, T-212): looking and previewing are free, adding needs the
/// fingerprint for exactly that preview, and what happens on the PC's screen stays there.
#[test]
fn a_phone_browses_extensions_freely_and_confirms_adding_one() {
    let s = setup();
    let cookie = s.pair();
    let call = |cmd: &str, args: Value| json!({ "cmd": cmd, "args": args });
    for (cmd, args) in [
        ("browse_extensions", json!({ "query": "x", "offset": 0 })),
        ("search_community_extensions", json!({ "query": "x" })),
        ("read_pasted_extension", json!({ "text": "npx -y x" })),
        ("list_extension_updates", json!({})),
        ("list_extension_suggestions", json!({ "tool": "codex" })),
        ("plan_extension", json!({ "entryId": "mcp:x/y" })),
    ] {
        assert_eq!(s.post("invoke", &cookie, &call(cmd, args)).0, 200, "{cmd}");
    }
    let before = s.ran();
    for cmd in [
        "extension_try",
        "extension_sign_in",
        "extension_sign_in_cancel",
    ] {
        let (status, _) = s.post("invoke", &cookie, &call(cmd, json!({ "tool": "codex" })));
        assert_eq!(status, 403, "{cmd}");
    }
    let finger = Finger::new();
    assert_eq!(s.set_up_finger(&cookie, &finger, None).0, 200);
    let add = call("apply_change", json!({ "planId": "plan-1" }));
    let (status, r) = s.post("invoke", &cookie, &add);
    assert_eq!((status, s.ran()), (428, before));
    let good = proof(&finger, &r["confirm"]["challenge"]);
    let mut other = call("apply_change", json!({ "planId": "plan-2" }));
    other["proof"] = good;
    assert_eq!(s.post("invoke", &cookie, &other).0, 400, "another preview");
    let (_, r) = s.post("invoke", &cookie, &add);
    let mut right = add.clone();
    right["proof"] = proof(&finger, &r["confirm"]["challenge"]);
    assert_eq!(s.post("invoke", &cookie, &right).0, 200);
    assert_eq!(s.ran(), before + 1);
}

#[test]
fn starting_a_job_is_confirmed_with_full_access_or_a_check_off() {
    let s = setup();
    let cookie = s.pair();
    let job = json!({ "cmd": "start_job", "args": { "request": {} } });
    assert_eq!(s.post("invoke", &cookie, &job).0, 200);
    for request in [json!({ "review": false }), json!({ "qa": false })] {
        let unchecked = json!({ "cmd": "start_job", "args": { "request": request } });
        assert_eq!(s.post("invoke", &cookie, &unchecked).0, 428, "{request}");
    }
    s.core.1.store(true, Ordering::SeqCst);
    assert_eq!(s.post("invoke", &cookie, &job).0, 428);
    assert_eq!(s.ran(), 1);
}

#[test]
fn steering_is_confirmed_when_the_reply_has_full_access() {
    let s = setup();
    let cookie = s.pair();
    let steer = |run: &str| {
        let args = json!({ "runId": run, "text": "go on" });
        s.post(
            "invoke",
            &cookie,
            &json!({ "cmd": "steer_chat_run", "args": args }),
        )
        .0
    };
    assert_eq!(steer("safe"), 200);
    assert_eq!(steer("full"), 428);
    assert_eq!(steer("unknown"), 428);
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
    s.shared.forget(&id);
    s.shared.publish("chat-event", r#"{"secret":1}"#);
    assert!(!read_until(&mut back, "secret").contains("secret"));
}

#[test]
fn files_open_only_in_known_folders() {
    let s = setup();
    let cookie = s.pair();
    let here = env!("CARGO_MANIFEST_DIR");
    let read = |root: &str, cmd: &str| {
        s.post(
            "invoke",
            &cookie,
            &json!({ "cmd": cmd, "args": { "root": root, "path": "x" } }),
        )
    };
    assert_eq!(read(here, "artifact_tree").0, 200);
    assert_eq!(read(&format!("{here}\\src"), "artifact_tree").0, 200);
    for root in ["C:\\Windows", "", "..", "src"] {
        assert_eq!(read(root, "artifact_tree").0, 403, "{root}");
    }
    assert_eq!(
        read(here, "artifact_write_file").0,
        428,
        "writing is confirmed"
    );
    let (status, r) = read(here, "artifact_read_bytes");
    assert_eq!((status, r["raw"].as_str()), (200, Some("AQL_")));

    let attach = |folder: &str| {
        let body = json!({ "cmd": "save_chat_attachment", "raw": "AQID", "headers": { "X-Folder": folder } });
        s.post("invoke", &cookie, &body).0
    };
    assert_eq!(attach(&here.replace('\\', "%5C").replace(':', "%3A")), 200);
    assert_eq!(attach("C%3A%5CWindows"), 403);

    // An allowed folder in one place doesn't open another one named elsewhere.
    let ran = s.ran();
    let both = json!({ "cmd": "save_chat_attachment", "args": { "folder": here }, "raw": "AQID", "headers": { "x-folder": "C%3A%5CWindows" } });
    assert_eq!(s.post("invoke", &cookie, &both).0, 400);
    let twice = json!({ "cmd": "save_chat_attachment", "raw": "AQID", "headers": { "X-Folder": here, "x-folder": "C%3A%5CWindows" } });
    assert_eq!(s.post("invoke", &cookie, &twice).0, 403);
    let header = json!({ "cmd": "artifact_tree", "headers": { "x-root": here } });
    assert_eq!(s.post("invoke", &cookie, &header).0, 403);
    assert_eq!(s.ran(), ran);
}

#[test]
fn a_file_loads_only_after_a_viewer_asked_for_it() {
    let s = setup();
    let cookie = s.pair();
    let here = env!("CARGO_MANIFEST_DIR");
    let path = encode(format!("{here}\\Cargo.toml").as_bytes());
    let get = |cookie: &str, range: &str| {
        s.raw(&format!(
            "GET /phone/api/file?path={path} HTTP/1.1\r\nHost: {HOST}\r\n{range}Cookie: {COOKIE}={cookie}\r\n\r\n"
        ))
    };
    assert_eq!(get(&cookie, "").0, 404, "not asked for yet");
    let serve = json!({ "cmd": "file_serve", "args": { "root": here, "path": "Cargo.toml" } });
    assert_eq!(s.post("invoke", &cookie, &serve).0, 200);
    let (status, out) = get(&cookie, "Range: bytes=0-8\r\n");
    assert!(status == 206 && out.ends_with("[package]"), "{out}");
    assert_eq!(get("wrong", "").0, 401);
}

#[test]
fn byte_ranges() {
    assert_eq!(byte_range("bytes=0-4", 10), Some((0, 4)));
    assert_eq!(byte_range("bytes=5-", 10), Some((5, 9)));
    assert_eq!(byte_range("bytes=-3", 10), Some((7, 9)));
    assert_eq!(byte_range("bytes=2-99", 10), Some((2, 9)));
    for bad in ["", "bytes=9-2", "bytes=20-", "items=0-1"] {
        assert_eq!(byte_range(bad, 10), None, "{bad}");
    }
    assert_eq!(byte_range("bytes=0-0", 0), None);
}

#[test]
fn a_terminal_is_confirmed_and_belongs_to_its_phone() {
    let s = setup();
    let (one, two) = (s.pair(), s.pair());
    let open = json!({ "cmd": "terminal_open", "args": { "id": "a1" } });
    assert_eq!(s.post("invoke", &one, &open).0, 428);
    lock(&s.shared.phones).set_confirm(false).unwrap();
    assert_eq!(s.post("invoke", &one, &open).0, 200);
    let ran = lock(&s.core.0).last().unwrap().clone();
    let inner = ran.split('"').nth(3).unwrap().to_string();
    assert!(
        inner.starts_with("phone-") && inner.ends_with("-a1"),
        "{ran}"
    );

    let write = json!({ "cmd": "terminal_write", "args": { "id": "a1", "data": "x" } });
    assert_eq!(s.post("invoke", &one, &write).0, 200);
    assert_eq!(s.post("invoke", &two, &write).0, 400, "another phone");

    let stream = |cookie: &str| {
        let mut c = s.connect(&format!(
            "GET /phone/api/events HTTP/1.1\r\nHost: {HOST}\r\nCookie: {COOKIE}={cookie}\r\n\r\n"
        ));
        read_until(&mut c, "lastId");
        c
    };
    let (mut mine, mut other) = (stream(&one), stream(&two));
    s.shared.publish(
        "terminal-output",
        &json!({ "id": inner, "data": "hi" }).to_string(),
    );
    s.shared
        .publish("terminal-output", r#"{"id":"a1","data":"the PC's own"}"#);
    s.shared.publish("chats-changed", "");
    let got = read_until(&mut mine, "chats-changed");
    assert!(
        got.contains(r#""id":"a1""#) && got.contains("hi") && !got.contains("own"),
        "{got}"
    );
    assert!(!read_until(&mut other, "chats-changed").contains("terminal"));
}

#[test]
fn a_page_is_confirmed_once() {
    let s = setup();
    let cookie = s.pair();
    let finger = Finger::new();
    s.set_up_finger(&cookie, &finger, None);
    let view = json!({ "cmd": "browser_phone_view", "args": { "id": "page-9" } });
    let (status, r) = s.post("invoke", &cookie, &view);
    assert_eq!(status, 428);
    let mut confirmed = view.clone();
    confirmed["proof"] = proof(&finger, &r["confirm"]["challenge"]);
    assert_eq!(s.post("invoke", &cookie, &confirmed).0, 200);
    assert_eq!(s.post("invoke", &cookie, &view).0, 200, "remembered");
    let other = json!({ "cmd": "browser_phone_view", "args": { "id": "page-2" } });
    assert_eq!(s.post("invoke", &cookie, &other).0, 428);
}

#[test]
fn a_phone_turns_notifications_on_and_off() {
    let s = setup();
    let cookie = s.pair();
    let sub = |endpoint: &str| {
        json!({ "subscription": {
        "endpoint": endpoint, "p256dh": encode(&[4; 65]), "auth": encode(&[1; 16]), "progress": true,
    } })
    };
    let on = || lock(&s.shared.phones).list()[0].push.is_some();
    assert_eq!(
        s.post("push", "wrong", &sub("https://web.push.apple.com/a"))
            .0,
        401
    );
    assert_eq!(
        s.post("push", &cookie, &sub("https://evil.example/a")).0,
        400
    );
    assert!(!on());
    assert_eq!(
        s.post("push/test", &cookie, &json!({})).0,
        400,
        "not on yet"
    );
    assert_eq!(
        s.post("push", &cookie, &sub("https://web.push.apple.com/a"))
            .0,
        200
    );
    assert!(on());
    assert_eq!(
        s.post("push", &cookie, &json!({ "subscription": null })).0,
        200
    );
    assert!(!on());
}
