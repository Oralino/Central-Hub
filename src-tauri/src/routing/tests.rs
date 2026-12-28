//! The router against a fake provider on this PC, with keys in memory: never the real
//! Credential Manager, never the internet.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::Router;
use super::catalog::Provider;
use super::health::State;
use super::relay::Relay;
use super::store::{AutoRow, Entry, Key, key_target};
use crate::providers::credentials::{CredentialStore, MemoryCredentialStore};
use crate::providers::freellm::{FreeLlmConfig, FreeLlmProvider};
use crate::providers::http::{read_test_http_request, write_test_http_response};
use crate::providers::{Provider as _, ProviderEvent, TaskRequest};

const GOOD: &str = "sk-good-key-000000000001";
const OTHER: &str = "sk-other-key-00000000002";
const BAD: &str = "sk-bad-key-0000000000003";
const SPENT: &str = "sk-spent-key-00000000004";
const BROKEN: &str = "sk-broken-key-0000000005";

const MODELS: &str = r#"{"data":[{"id":"plain","context_window":8192,"supported_parameters":[]},{"id":"m1","context_window":131072,"supported_parameters":["tools"]}]}"#;

type Handler = dyn Fn(&str, &mut TcpStream) + Send + Sync;

/// A fake provider: every connection's request is kept and handed to `handler`. Its paths are
/// `/<provider>/v1/...`.
struct Fake {
    base: String,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Fake {
    fn new(handler: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let kept = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let (handler, kept) = (Arc::clone(&handler), Arc::clone(&kept));
                std::thread::spawn(move || {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
                    let request = read_test_http_request(&mut stream);
                    kept.lock().unwrap().push(request.clone());
                    handler(&request, &mut stream);
                });
            }
        });
        Fake { base, seen }
    }

    /// The chat requests so far, as `<provider> <key>`.
    fn chats(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|r| r.starts_with("POST "))
            .map(|r| format!("{} {}", provider_of(r), key_of(r)))
            .collect()
    }
}

fn provider_of(request: &str) -> &str {
    request.split('/').nth(1).unwrap_or_default()
}

fn key_of(request: &str) -> &str {
    request
        .lines()
        .find_map(|l| l.strip_prefix("authorization: Bearer "))
        .unwrap_or_default()
}

fn body_of(request: &str) -> Value {
    let body = request.split_once("\r\n\r\n").map_or("", |(_, b)| b);
    serde_json::from_str(body).unwrap_or_default()
}

fn answer(stream: &mut TcpStream, status: u16, extra: &str, body: &str) {
    let reply = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    write_test_http_response(stream, reply.as_bytes());
}

fn chat_answer(who: &str) -> String {
    json!({"id": "c1", "model": who, "choices": [{"index": 0,
        "message": {"role": "assistant", "content": who}, "finish_reason": "stop"}]})
    .to_string()
}

/// How the fake answers each key.
fn by_key(request: &str, stream: &mut TcpStream) {
    if request.starts_with("GET ") {
        return answer(stream, 200, "", MODELS);
    }
    let key = key_of(request);
    match key {
        BAD => answer(
            stream,
            401,
            "",
            &json!({"error": {"message": format!("Incorrect API key {key}")}}).to_string(),
        ),
        SPENT => answer(stream, 429, "Retry-After: 30\r\n", "{}"),
        BROKEN => answer(
            stream,
            500,
            "",
            &json!({"error": {"message": format!("boom for {key}")}}).to_string(),
        ),
        _ => {
            if body_of(request)["stream"] == true {
                let chunk = json!({"id": "c1", "model": provider_of(request),
                    "choices": [{"index": 0, "delta": {"content": "hello"}}]});
                let body = format!(": keep-alive\n\ndata: {chunk}\n\ndata: [DONE]\n\n");
                answer(stream, 200, "", &body)
            } else {
                answer(stream, 200, "", &chat_answer(provider_of(request)))
            }
        }
    }
}

struct Setup {
    router: Arc<Router>,
    secrets: Arc<MemoryCredentialStore>,
    dir: tempfile::TempDir,
}

/// A router whose providers `alpha` and `beta` live on the fake.
fn setup(fake: &Fake) -> Setup {
    let catalog = ["alpha", "beta"]
        .map(|id| {
            serde_json::from_value::<Provider>(json!({
                "id": id,
                "name": id.to_uppercase(),
                "baseUrl": format!("{}/{id}/v1", fake.base),
            }))
            .unwrap()
        })
        .to_vec();
    let secrets = Arc::new(MemoryCredentialStore::new());
    let dir = tempfile::tempdir().unwrap();
    let router = Router::new(dir.path(), secrets.clone(), catalog);
    Setup {
        router,
        secrets,
        dir,
    }
}

impl Setup {
    /// Adds a provider with its keys without checking them.
    fn add(&self, id: &str, keys: &[&str]) {
        for (i, key) in keys.iter().enumerate() {
            self.secrets
                .save(&key_target(id, &format!("k{i}")), key)
                .unwrap();
        }
        self.router
            .store
            .update(|d| {
                d.entries.push(Entry {
                    id: id.into(),
                    enabled: true,
                    keys: (0..keys.len())
                        .map(|i| Key {
                            id: format!("k{i}"),
                            label: format!("Key {}", i + 1),
                            enabled: true,
                        })
                        .collect(),
                    ..Entry::default()
                });
                Ok(())
            })
            .unwrap();
    }

    fn auto(&self, rows: &[(&str, &str)]) {
        let rows = rows
            .iter()
            .map(|(e, m)| AutoRow {
                entry_id: e.to_string(),
                model: m.to_string(),
                enabled: true,
            })
            .collect();
        self.router.set_auto(rows).unwrap();
        self.router.set_routing(super::score::Mode::Order).unwrap();
    }

    fn relay(&self) -> (Arc<Relay>, String) {
        let relay = Arc::new(Relay::start(Arc::clone(&self.router)).unwrap());
        let (_, token) = relay.issue().unwrap();
        (relay, token)
    }
}

fn port(relay: &Relay) -> u16 {
    relay
        .base_url()
        .rsplit(':')
        .next()
        .unwrap()
        .parse()
        .unwrap()
}

fn send(relay: &Relay, request: &str) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port(relay))).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    s.write_all(request.as_bytes()).unwrap();
    s
}

fn request(relay: &Relay, method: &str, path: &str, headers: &str, body: &str) -> String {
    let mut s = send(
        relay,
        &format!(
            "{method} {path} HTTP/1.1\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        ),
    );
    let mut out = String::new();
    let _ = s.read_to_string(&mut out);
    out
}

fn headers(relay: &Relay, token: &str) -> String {
    format!(
        "Host: 127.0.0.1:{}\r\nAuthorization: Bearer {token}\r\n",
        port(relay)
    )
}

fn chat(relay: &Relay, token: &str, body: Value) -> String {
    request(
        relay,
        "POST",
        "/v1/chat/completions",
        &headers(relay, token),
        &body.to_string(),
    )
}

fn hi(model: &str) -> Value {
    json!({"model": model, "messages": [{"role": "user", "content": "hi"}]})
}

fn status_of(reply: &str) -> &str {
    reply.split(' ').nth(1).unwrap_or_default()
}

#[test]
fn connecting_refuses_a_bad_key_and_saves_nothing() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    let err = s
        .router
        .connect("alpha", &BTreeMap::new(), Some(BAD.into()))
        .unwrap_err();
    assert!(err.contains("refused the key"), "{err}");
    assert!(!err.contains(BAD), "{err}");
    assert!(s.router.store.read().entries.is_empty());
    assert!(!s.dir.path().join("api-providers.json").exists());
}

#[test]
fn connecting_saves_the_key_apart_and_puts_a_model_in_auto() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    let view = s
        .router
        .connect("alpha", &BTreeMap::new(), Some(format!(" {GOOD} ")))
        .unwrap();
    assert_eq!(view.state, State::Working);
    assert_eq!((view.model_count, view.models_on), (2, 2));
    assert_eq!(view.keys[0].masked.as_deref(), Some("••••0001"));
    assert!(!serde_json::to_string(&view).unwrap().contains(GOOD));
    let file = std::fs::read_to_string(s.dir.path().join("api-providers.json")).unwrap();
    assert!(!file.contains(GOOD));
    let target = key_target("alpha", &view.keys[0].id);
    assert_eq!(s.secrets.load(&target).unwrap().unwrap().expose(), GOOD);
    // The model that takes tools, though it is listed second.
    let auto = s.router.store.read().auto;
    assert_eq!(auto.len(), 1);
    assert_eq!(auto[0].model, "m1");
    let ids: Vec<String> = s.router.picker_models().into_iter().map(|m| m.id).collect();
    assert_eq!(ids, ["auto", "alpha/plain", "alpha/m1"]);
    assert_eq!(s.router.context_window("alpha/m1"), Some(131072));
    assert_eq!(s.router.context_window("auto"), Some(8192));

    s.router.remove_provider("alpha").unwrap();
    assert!(s.secrets.load(&target).unwrap().is_none());
    assert!(s.router.store.read().auto.is_empty());
}

#[test]
fn a_key_out_of_quota_is_saved_as_limited() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    let view = s
        .router
        .connect("alpha", &BTreeMap::new(), Some(SPENT.into()))
        .unwrap();
    assert_eq!(view.state, State::Limited);
    assert!(view.retry_at.is_some());
}

/// NVIDIA's list begins with a retired model and one that never answers (T-197).
#[test]
fn one_dead_model_does_not_decide_about_a_key() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            let list = ["aaa-silent", "gone", "good"].map(|id| json!({"id": id}));
            return answer(stream, 200, "", &json!({"data": list}).to_string());
        }
        let model = body_of(request)["model"].as_str().unwrap().to_string();
        // As NVIDIA answers a wrong key.
        if key_of(request) == BAD && model != "gone" {
            return answer(stream, 403, "", r#"{"detail":"Authorization failed"}"#);
        }
        match model.as_str() {
            "aaa-silent" => std::thread::sleep(Duration::from_secs(4)),
            "gone" => answer(stream, 410, "", r#"{"detail":"end of life"}"#),
            _ => answer(stream, 200, "", &chat_answer("good")),
        }
    });
    let s = setup(&fake);
    let wrong = s.router.connect("beta", &BTreeMap::new(), Some(BAD.into()));
    assert!(wrong.unwrap_err().contains("refused the key"));
    let began = std::time::Instant::now();
    let view = s
        .router
        .connect("alpha", &BTreeMap::new(), Some(GOOD.into()))
        .unwrap();
    assert_eq!(view.state, State::Working);
    assert!(began.elapsed() < Duration::from_secs(3));
    // With public scores the likeliest is asked first.
    let list = json!({"data": [{"id": "x/good", "benchmarks": {"artificial_analysis": {"intelligence_index": 50}}}]});
    s.router
        .scores
        .learn_quality(list.to_string().as_bytes(), crate::providers::now_ms());
    let before = fake.chats().len();
    assert_eq!(s.router.check("alpha").unwrap().state, State::Working);
    assert_eq!(fake.chats().len(), before + 1);
}

#[test]
fn keys_and_auto_rows_are_tried_in_order_and_resting_ones_are_skipped() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[SPENT, BROKEN]);
    s.add("beta", &[GOOD]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();

    let reply = chat(&relay, &token, hi("auto"));
    assert_eq!(status_of(&reply), "200", "{reply}");
    assert!(reply.contains("\"content\":\"beta\""), "{reply}");
    assert_eq!(
        fake.chats(),
        [
            format!("alpha {SPENT}"),
            format!("alpha {BROKEN}"),
            format!("beta {GOOD}")
        ]
    );
    // Only the model rests; the key itself works.
    let status = |model| s.router.health.model_status("alpha", "k0", model).state;
    assert_eq!(
        (status("m1"), status("plain")),
        (State::Limited, State::Working)
    );

    let reply = chat(&relay, &token, hi("auto"));
    assert_eq!(status_of(&reply), "200", "{reply}");
    assert_eq!(fake.chats().len(), 4, "the resting keys weren't asked");

    let overview = s.router.overview();
    assert!(!overview.auto[0].next && overview.auto[1].next);
}

#[test]
fn when_every_candidate_is_used_up_the_answer_is_429_and_never_names_a_key() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[SPENT]);
    s.add("beta", &[BROKEN]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();
    let reply = chat(&relay, &token, hi("auto"));
    assert_eq!(status_of(&reply), "429", "{reply}");
    assert!(reply.contains("Retry-After: "), "{reply}");
    assert!(reply.contains("ALPHA m1 (out of quota)"), "{reply}");
    assert!(reply.contains("the first is back in"), "{reply}");
    assert!(!reply.contains(SPENT) && !reply.contains(BROKEN), "{reply}");
    let detail = s
        .router
        .health
        .model_status("beta", "k0", "m1")
        .detail
        .unwrap();
    assert!(!detail.contains(BROKEN), "{detail}");
}

#[test]
fn a_rejected_request_goes_back_for_a_named_model_and_moves_on_in_auto() {
    let fake = Fake::new(|request, stream| {
        if provider_of(request) == "alpha" {
            let body = json!({"error": {"message": format!("too long for {}", key_of(request))}});
            answer(stream, 400, "", &body.to_string());
        } else {
            answer(stream, 200, "", &chat_answer("beta"));
        }
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD, OTHER]);
    s.add("beta", &[GOOD]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();

    let reply = chat(&relay, &token, hi("alpha/m1"));
    assert_eq!(status_of(&reply), "400", "{reply}");
    assert!(reply.contains("too long"), "{reply}");
    assert!(!reply.contains(GOOD), "{reply}");
    assert_eq!(fake.chats().len(), 1);

    let reply = chat(&relay, &token, hi("auto"));
    assert_eq!(status_of(&reply), "200", "{reply}");
    // The row's second key isn't asked the same thing.
    assert_eq!(fake.chats().len(), 3);
    assert_ne!(s.router.health.status("alpha", "k0").state, State::Failed);
}

#[test]
fn auto_skips_a_model_without_tools_when_the_request_has_them() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.add("beta", &[GOOD]);
    s.auto(&[("alpha", "plain"), ("beta", "m1")]);
    s.router.fill_model_lists();
    let (relay, token) = s.relay();
    let mut body = hi("auto");
    body["tools"] = json!([{"type": "function", "function": {"name": "f"}}]);
    chat(&relay, &token, body);
    assert_eq!(fake.chats(), [format!("beta {GOOD}")]);
}

#[test]
fn a_stream_passes_through_and_asks_for_usage() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    let (relay, token) = s.relay();
    let mut body = hi("alpha/org/model:free");
    body["stream"] = true.into();
    let reply = chat(&relay, &token, body);
    assert!(reply.contains("text/event-stream"), "{reply}");
    assert!(reply.contains("hello") && reply.ends_with("data: [DONE]\n\n"));
    let sent = body_of(&fake.seen.lock().unwrap()[0]);
    assert_eq!(sent["model"], "org/model:free");
    assert_eq!(sent["stream_options"]["include_usage"], true);
}

#[test]
fn a_failure_before_the_first_byte_moves_on_and_none_after() {
    let fake = Fake::new(|request, stream| {
        if provider_of(request) == "beta" {
            return by_key(request, stream);
        }
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n";
        // The first key fails in its first chunk; the second after one good chunk, by closing
        // in the middle of the body.
        let data = if key_of(request) == GOOD {
            "data: {\"error\":{\"code\":429,\"message\":\"busy\"}}\n\n".to_string()
        } else {
            let text = "part ".repeat(50);
            format!(
                "data: {}\n\n",
                json!({"choices": [{"delta": {"content": text}}]})
            )
        };
        let reply = format!("{head}{:x}\r\n{data}\r\n", data.len());
        let _ = stream.write_all(reply.as_bytes());
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD, OTHER]);
    s.add("beta", &[GOOD]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();
    let mut body = hi("auto");
    body["stream"] = true.into();
    let reply = chat(&relay, &token, body);
    assert!(reply.contains("part"), "{reply}");
    assert!(reply.contains("\"error\""), "{reply}");
    assert!(!reply.contains("busy"), "{reply}");
    assert_eq!(
        fake.chats(),
        [format!("alpha {GOOD}"), format!("alpha {OTHER}")]
    );
}

#[test]
fn the_relay_refuses_bad_tokens_hosts_origins_and_revoked_runs() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    let (relay, token) = s.relay();
    let body = hi("alpha/m1").to_string();
    let post = |head: &str| request(&relay, "POST", "/v1/chat/completions", head, &body);
    let p = port(&relay);
    let auth = format!("Authorization: Bearer {token}\r\n");

    assert_eq!(status_of(&post(&headers(&relay, "wrong"))), "401");
    assert_eq!(status_of(&post(&headers(&relay, ""))), "401");
    assert_eq!(status_of(&post(&auth)), "403", "no Host");
    let foreign = format!("Host: evil.test:{p}\r\n{auth}");
    assert_eq!(status_of(&post(&foreign)), "403");
    let origin = format!(
        "{}Origin: http://127.0.0.1:{p}\r\n",
        headers(&relay, &token)
    );
    assert_eq!(status_of(&post(&origin)), "403");
    assert!(fake.chats().is_empty());

    let by_key_header = format!("Host: localhost:{p}\r\nx-api-key: {token}\r\n");
    assert_eq!(status_of(&post(&by_key_header)), "200");
    relay.revoke(&token);
    assert_eq!(status_of(&post(&headers(&relay, &token))), "401");

    // Messages clients get their own error shape.
    let reply = request(
        &relay,
        "POST",
        "/v1/messages",
        &headers(&relay, "wrong"),
        "{}",
    );
    assert!(reply.contains("\"type\":\"error\""), "{reply}");
}

#[test]
fn the_relay_lists_models_and_estimates_tokens() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.router.fill_model_lists();
    let (relay, token) = s.relay();
    let head = headers(&relay, &token);
    let reply = request(&relay, "GET", "/v1/models", &head, "");
    assert!(reply.contains("alpha/m1"), "{reply}");
    let body =
        json!({"model": "alpha/m1", "messages": [{"role": "user", "content": "x".repeat(400)}]});
    let reply = request(
        &relay,
        "POST",
        "/v1/messages/count_tokens?beta=true",
        &head,
        &body.to_string(),
    );
    let count: Value = serde_json::from_str(reply.split_once("\r\n\r\n").unwrap().1).unwrap();
    let tokens = count["input_tokens"].as_u64().unwrap();
    assert!((100..130).contains(&tokens), "{tokens}");
}

#[test]
fn a_client_that_leaves_stops_the_call_to_the_provider() {
    for first_chunk in [true, false] {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let fake = Fake::new(move |_, stream| {
            if first_chunk {
                let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[]}\n\n");
            }
            let tx = tx.lock().unwrap().clone();
            tx.send("asked").unwrap();
            let mut b = [0u8; 64];
            if matches!(stream.read(&mut b), Ok(0) | Err(_)) {
                tx.send("closed").unwrap();
            }
        });
        let s = setup(&fake);
        s.add("alpha", &[GOOD]);
        let (relay, token) = s.relay();
        let mut body = hi("alpha/m1");
        body["stream"] = true.into();
        let body = body.to_string();
        let mut client = send(
            &relay,
            &format!(
                "POST /v1/chat/completions HTTP/1.1\r\n{}Content-Length: {}\r\n\r\n{body}",
                headers(&relay, &token),
                body.len()
            ),
        );
        let wait = Duration::from_secs(5);
        assert_eq!(rx.recv_timeout(wait).unwrap(), "asked");
        if first_chunk {
            assert!(client.read(&mut [0u8; 64]).unwrap() > 0);
        }
        drop(client);
        // Sooner than the fake's own read timeout.
        assert_eq!(rx.recv_timeout(wait).unwrap(), "closed", "{first_chunk}");
    }
}

#[test]
fn a_plain_chat_answers_through_the_relay_and_its_token_ends_with_it() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    let (relay, token) = s.relay();
    let lease = super::Lease {
        base_url: relay.base_url(),
        token: token.clone(),
        relay: Arc::clone(&relay),
    };
    let provider = FreeLlmProvider::through_relay(lease, FreeLlmConfig::default());
    let task = provider.start(TaskRequest {
        prompt: "hi".into(),
        model: "alpha/m1".into(),
        history: Vec::new(),
    });
    let events: Vec<ProviderEvent> = task.events.iter().collect();
    assert!(
        events.contains(&ProviderEvent::Done {
            response: "hello".into()
        }),
        "{events:?}"
    );
    drop(provider);
    assert!(!relay.owns(&token));
}

/// Claude Code's side of the relay: its format is translated both ways, and long command output is
/// compressed before it reaches the provider and counted.
#[test]
fn claude_code_requests_are_translated_and_compressed() {
    let fake = Fake::new(by_key);
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    let (relay, token) = s.relay();
    let output = format!("{}test bad ... FAILED\n", "test x ... ok\n".repeat(100));
    let mut body = json!({
        "model": "alpha/m1", "max_tokens": 64, "system": "Be brief.",
        "messages": [
            {"role": "user", "content": "run the tests"},
            {"role": "assistant", "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "cargo test"}}]},
            {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": output}]}
        ]
    });
    let post = |body: &Value| {
        request(
            &relay,
            "POST",
            "/v1/messages",
            &headers(&relay, &token),
            &body.to_string(),
        )
    };
    let reply = post(&body);
    assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
    assert_eq!(body_of(&reply)["type"], "message", "{reply}");
    let sent = body_of(fake.seen.lock().unwrap().last().unwrap());
    let system = sent["messages"][0]["content"].as_str().unwrap();
    assert!(
        system.starts_with("Be brief.") && system.contains("you are the model m1 from ALPHA"),
        "the model learns its own name: {system}"
    );
    let mut told = body.clone();
    told["messages"] = json!([
        {"role": "user", "content": "hi"},
        {"role": "system", "content": "Rules.\n\nYou are powered by the model alpha/m1. More."}
    ]);
    post(&told);
    let later = body_of(fake.seen.lock().unwrap().last().unwrap());
    assert_eq!(
        later["messages"][2]["content"],
        "Rules.\n\nYou are powered by the model m1 from ALPHA. More."
    );
    let tool = sent["messages"][3]["content"].as_str().unwrap().to_string();
    assert!(tool.contains("FAILED") && tool.len() < 200, "{tool}");
    let totals = s.router.store.read().compression;
    assert!(totals.saved_chars > 1000 && totals.sent_chars > 0);

    body["stream"] = true.into();
    let reply = post(&body);
    for part in [
        "event: message_start",
        "text_delta",
        "hello",
        "event: message_stop",
    ] {
        assert!(reply.contains(part), "{part}: {reply}");
    }
    s.router
        .store
        .update(|d| {
            d.compression.level = super::compress::Level::Off;
            Ok(())
        })
        .unwrap();
    body["stream"] = false.into();
    post(&body);
    let sent = body_of(fake.seen.lock().unwrap().last().unwrap());
    assert_eq!(sent["messages"][3]["content"], output);
}

#[test]
fn a_plain_chat_that_only_thinks_says_so() {
    let fake = Fake::new(|_, stream| {
        let chunk = json!({"choices": [{"index": 0, "delta": {"reasoning": "hm"}, "finish_reason": "stop"}]});
        answer(
            stream,
            200,
            "",
            &format!("data: {chunk}\n\ndata: [DONE]\n\n"),
        );
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    let (relay, token) = s.relay();
    let lease = super::Lease {
        base_url: relay.base_url(),
        token,
        relay,
    };
    let task = FreeLlmProvider::through_relay(lease, FreeLlmConfig::default()).start(TaskRequest {
        prompt: "hi".into(),
        model: "alpha/m1".into(),
        history: Vec::new(),
    });
    let last = task.events.iter().last();
    assert!(
        matches!(&last, Some(ProviderEvent::Failed { error }) if error.contains("without an answer")),
        "{last:?}"
    );
}

/// A daily limit is learned from one refusal; Auto then moves on by itself, and a model picked by
/// name is still asked once its rest is over.
#[test]
fn auto_learns_a_daily_limit_and_the_quota_tab_shows_it() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            return answer(stream, 200, "", MODELS);
        }
        if body_of(request)["model"] == "m1" {
            let message = "Rate limit reached for m1 on requests per day (RPD): Limit 2, Used 2.";
            let body = json!({"error": {"message": message}}).to_string();
            return answer(stream, 429, "Retry-After: 600\r\n", &body);
        }
        let mut reply: Value = serde_json::from_str(&chat_answer("plain")).unwrap();
        reply["usage"] = json!({"prompt_tokens": 30, "completion_tokens": 5, "total_tokens": 35});
        answer(stream, 200, "", &reply.to_string());
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.auto(&[("alpha", "m1"), ("alpha", "plain")]);
    let (relay, token) = s.relay();
    for asked in [2, 3] {
        let reply = chat(&relay, &token, hi("auto"));
        assert_eq!(status_of(&reply), "200", "{reply}");
        assert_eq!(fake.chats().len(), asked, "m1 is asked only the first time");
    }
    let now = crate::providers::now_ms();
    let entry = &s.router.quota_view(now).entries[0];
    assert_eq!(
        (entry.requests, entry.tokens, entry.per_model),
        (2, 70, true)
    );
    let m1 = entry.keys[0]
        .models
        .iter()
        .find(|m| m.model == "m1")
        .unwrap();
    assert_eq!(
        m1.request_limit.as_ref().map(|l| (l.used, l.limit)),
        Some((2, 2))
    );
    assert!(m1.blocked_until > Some(now));
    assert!(!format!("{:?}", entry).contains(GOOD));
    let overview = s.router.overview();
    assert_eq!(overview.auto[0].state, State::Limited);
    assert!(overview.auto[1].next);

    // An own limit is heeded by Auto only.
    let own = |requests| super::quota::OwnLimit {
        model: Some("plain".into()),
        requests,
        tokens: None,
    };
    s.router.set_limits("alpha", vec![own(Some(2))]).unwrap();
    assert_eq!(status_of(&chat(&relay, &token, hi("auto"))), "429");
    assert_eq!(status_of(&chat(&relay, &token, hi("alpha/plain"))), "200");
    for bad in [
        vec![own(None)],
        vec![own(Some(0))],
        vec![own(Some(1)), own(Some(2))],
    ] {
        assert!(s.router.set_limits("alpha", bad).is_err());
    }
}

/// Best: the model with the higher score answers, a conversation stays on it, a failing one loses
/// its place, and a request too large for a model passes it over the next time.
#[test]
fn central_api_picks_by_score_and_keeps_a_conversation_on_its_model() {
    let broken = Arc::new(Mutex::new(false));
    let is_broken = Arc::clone(&broken);
    let fake = Fake::new(move |request, stream| {
        if request.starts_with("GET ") {
            return answer(stream, 200, "", MODELS);
        }
        let body = body_of(request);
        if body.to_string().len() > 4000 && body["model"] == "m1" {
            let text = r#"{"error":{"message":"Request too large for model m1"}}"#;
            return answer(stream, 413, "", text);
        }
        if body["model"] == "m1" && *is_broken.lock().unwrap() {
            return answer(stream, 500, "", "{}");
        }
        answer(
            stream,
            200,
            "",
            &chat_answer(body["model"].as_str().unwrap()),
        );
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.router.fill_model_lists();
    let tests = |id: &str, n: u32| json!({"id": id, "benchmarks": {"artificial_analysis": {"intelligence_index": n}}});
    let list = json!({"data": [tests("x/m1", 60), tests("x/plain", 40)]});
    s.router
        .scores
        .learn_quality(list.to_string().as_bytes(), crate::providers::now_ms());
    let (relay, token) = s.relay();
    // Text that isn't one of the one in ten conversations that try a new model.
    let say =
        |text: &str| json!({"model": "auto", "messages": [{"role": "user", "content": text}]});
    let texts: Vec<String> = (0..60)
        .map(|i| format!("question {i}"))
        .filter(|t| {
            !super::score::conversation(&say(t))
                .unwrap()
                .is_multiple_of(10)
        })
        .collect();
    let asked = |body: Value| {
        body_of(&chat(&relay, &token, body))["model"]
            .as_str()
            .unwrap_or("none")
            .to_string()
    };
    assert_eq!(asked(say(&texts[0])), "m1");
    let view = s.router.ranking();
    assert_eq!(
        view.rows
            .iter()
            .map(|r| r.model.as_str())
            .collect::<Vec<_>>(),
        ["m1", "plain"]
    );
    assert!(view.rows[0].next && view.rows[0].score > view.rows[1].score);
    assert_eq!(s.router.auto_hint(), "Auto: best model");

    // It fails: the other answers, also once the first is back, as the conversation stays there.
    *broken.lock().unwrap() = true;
    assert_eq!(asked(say(&texts[1])), "plain");
    assert_eq!(s.router.ranking().rows[0].model, "plain", "m1 rests");
    *broken.lock().unwrap() = false;
    s.router.health.reset("alpha", "k0");
    assert_eq!(asked(say(&texts[1])), "plain");
    assert_eq!(asked(say(&texts[2])), "m1");

    let long = "word ".repeat(1500);
    let before = fake.chats().len();
    assert_eq!(asked(say(&format!("{} {long}", texts[3]))), "plain");
    assert_eq!(asked(say(&format!("{} {long}", texts[4]))), "plain");
    assert_eq!(fake.chats().len(), before + 3, "m1 is asked only once");
    // A request with tools never goes to a model without them.
    let mut tools = say(&texts[5]);
    tools["tools"] = json!([{"type": "function", "function": {"name": "f", "parameters": {}}}]);
    assert_eq!(asked(tools), "m1");
    assert!(
        s.router
            .set_routing(super::score::Mode::Order)
            .unwrap()
            .rows
            .is_empty()
    );
}

/// A model that takes the request and then says nothing, or only keeps the connection open, is
/// given up while another can answer; the last one gets its time, as does one picked by name.
#[test]
fn a_silent_model_is_given_up_while_another_can_answer() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            return answer(stream, 200, "", MODELS);
        }
        if provider_of(request) == "alpha" {
            if body_of(request)["stream"] != true {
                return std::thread::sleep(Duration::from_millis(2500));
            }
            let head =
                "HTTP/1.1 200 X\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(head.as_bytes());
            for _ in 0..25 {
                let _ = stream.write_all(b": keep-alive\n\n");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        by_key(request, stream);
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.add("beta", &[OTHER]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();
    let ask = |model: &str| {
        let mut body = hi(model);
        body["stream"] = true.into();
        let began = std::time::Instant::now();
        (chat(&relay, &token, body), began.elapsed())
    };
    let (reply, took) = ask("auto");
    assert!(reply.contains("beta") && reply.contains("hello"), "{reply}");
    assert!(took < Duration::from_secs(2), "{took:?}");
    let by = relay.log(&token).unwrap().take().unwrap();
    assert_eq!((by.entry_name.as_str(), by.model.as_str()), ("BETA", "m1"));
    let status = s.router.health.model_status("alpha", "k0", "m1");
    assert_eq!(status.state, State::Limited);
    assert!(status.detail.unwrap().contains("said nothing"));
    let rest = status.retry_at.unwrap() - crate::providers::now_ms();
    assert!(
        rest > 9 * 60 * 1000,
        "an agent's next steps don't wait again"
    );

    // The same for an answer in one piece.
    s.router.health.reset("alpha", "k0");
    let reply = chat(&relay, &token, hi("auto"));
    assert!(reply.contains("beta"), "{reply}");
    let status = s.router.health.model_status("alpha", "k0", "m1");
    assert!(status.detail.unwrap().contains("said nothing"));

    // Alone in the list, and by name: waited for.
    for model in ["auto", "alpha/m1"] {
        s.router.health.reset("alpha", "k0");
        s.auto(&[("alpha", "m1")]);
        let (_, took) = ask(model);
        assert!(took > Duration::from_secs(2), "{model}: {took:?}");
        assert_eq!(fake.chats().last().unwrap(), &format!("alpha {GOOD}"));
    }
}

/// NVIDIA had five silent models in a row: after the first, another provider gets its turn.
#[test]
fn after_a_silent_model_its_providers_untried_ones_come_last() {
    let fake = Fake::new(|request, stream| {
        if !request.starts_with("GET ") && provider_of(request) == "alpha" {
            return std::thread::sleep(Duration::from_millis(2500));
        }
        by_key(request, stream);
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD, SPENT]);
    s.add("beta", &[OTHER]);
    s.auto(&[("alpha", "m1"), ("alpha", "plain"), ("beta", "m1")]);
    let (relay, token) = s.relay();
    let mut body = hi("auto");
    body["stream"] = true.into();
    assert!(chat(&relay, &token, body).contains("hello"));
    assert_eq!(
        fake.chats(),
        [format!("alpha {GOOD}"), format!("beta {OTHER}")]
    );
}

/// Google's best models aren't in a free plan: they rest, the others go on. A provider that wants
/// money says so, without a time it comes back.
#[test]
fn a_check_rests_only_the_models_it_asked_and_names_a_missing_credit() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            let list: Vec<Value> = (0..7).map(|i| json!({"id": format!("m{i}")})).collect();
            return answer(stream, 200, "", &json!({"data": list}).to_string());
        }
        if provider_of(request) == "beta" {
            return answer(stream, 402, "", r#"{"message":"You need a subscription."}"#);
        }
        let model = body_of(request)["model"].as_str().unwrap().to_string();
        if ["m5", "m6"].contains(&model.as_str()) {
            return answer(stream, 200, "", &chat_answer("alpha"));
        }
        let text = "Quota exceeded for metric: requests, limit: 0, model: x";
        let body = json!({"error": {"message": text, "details": [{"violations": [{"quotaId": "PerDay"}]}]}});
        answer(stream, 429, "", &body.to_string())
    });
    let s = setup(&fake);
    let connect = |id: &str| {
        s.router
            .connect(id, &BTreeMap::new(), Some(GOOD.into()))
            .unwrap()
    };
    assert_eq!(connect("alpha").state, State::Working);
    let rows = s.router.ranking().rows;
    let of = |model: &str| rows.iter().find(|r| r.model == model).unwrap();
    assert_eq!(of("m0").detail.as_deref(), Some("Not in this plan."));
    assert_eq!(of("m6").state, State::Unchecked);

    let unpaid = connect("beta");
    assert_eq!(unpaid.state, State::Limited);
    assert_eq!(unpaid.detail.as_deref(), Some(super::route::NO_CREDIT));
    assert_eq!(unpaid.retry_at, None);
    let (relay, token) = s.relay();
    let reply = chat(&relay, &token, hi("auto"));
    assert!(reply.contains("alpha"), "{reply}");

    // A second key that only waits for its limit is the better of the two.
    s.router
        .store
        .update(|d| {
            let keys = &mut d.entry_mut("beta").unwrap().keys;
            keys.push(Key {
                id: "second".into(),
                ..keys[0].clone()
            });
            Ok(())
        })
        .unwrap();
    let limited = super::route::Failure::Limited(Some(Duration::from_secs(60)));
    s.router.health.record("beta", "second", "", &limited);
    let overview = s.router.overview();
    let beta = overview.entries.iter().find(|e| e.id == "beta").unwrap();
    assert!(beta.retry_at.is_some(), "{:?}", beta.detail);
}

/// OpenRouter without credit: its free models are still there.
#[test]
fn a_provider_with_free_models_is_not_unpaid_as_a_whole() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            let list = json!({"data": [
                {"id": "paid", "supported_parameters": ["tools"], "pricing": {"prompt": "1", "completion": "1"}},
                {"id": "small:free", "pricing": {"prompt": "0", "completion": "0"}}
            ]});
            return answer(stream, 200, "", &list.to_string());
        }
        answer(stream, 402, "", "{}");
    });
    let s = setup(&fake);
    let view = s
        .router
        .connect("alpha", &BTreeMap::new(), Some(GOOD.into()))
        .unwrap();
    assert_eq!(view.state, State::Working);
    // Free model is probed first, before the paid tool-capable one.
    let first_probed = fake
        .seen
        .lock()
        .unwrap()
        .iter()
        .find(|r| r.starts_with("POST "))
        .map(|r| body_of(r)["model"].as_str().unwrap().to_string());
    assert_eq!(first_probed.as_deref(), Some("small:free"));
}

/// Requesty-style provider: one failing/unpaid provider with many high-scoring models must not
/// consume all Auto tries and block other healthy providers (T-201).
#[test]
fn auto_fails_over_to_another_provider_instead_of_hammering_one_unpaid_or_down_provider() {
    let alpha_status = Arc::new(Mutex::new(402u16));
    let status = Arc::clone(&alpha_status);
    let fake = Fake::new(move |request, stream| {
        if request.starts_with("GET ") {
            if provider_of(request) == "alpha" {
                // 10 paid models plus 1 free model in Requesty's pricing shape.
                let mut list: Vec<Value> = (0..10)
                    .map(|i| {
                        json!({
                            "id": format!("paid-{i}"),
                            "input_price": 0.00001,
                            "output_price": 0.00002,
                            "supports_tool_calling": true
                        })
                    })
                    .collect();
                list.push(json!({
                    "id": "free-0",
                    "input_price": 0,
                    "output_price": 0,
                    "supports_tool_calling": true
                }));
                return answer(stream, 200, "", &json!({"data": list}).to_string());
            }
            return answer(stream, 200, "", MODELS);
        }
        if provider_of(request) == "alpha" {
            let code = *status.lock().unwrap();
            let body = body_of(request);
            if code == 402 && body["model"] == "free-0" {
                return answer(stream, 200, "", &chat_answer("alpha-free"));
            }
            return answer(stream, code, "", r#"{"error":{"message":"no"}}"#);
        }
        answer(stream, 200, "", &chat_answer("beta"))
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.add("beta", &[OTHER]);
    s.router.fill_model_lists();
    // Explicitly enable all 10 paid models on alpha, and score them above beta and free-0.
    let mut benchmarks: Vec<Value> = (0..10)
        .map(|i| {
            json!({
                "id": format!("x/paid-{i}"),
                "benchmarks": {"artificial_analysis": {"intelligence_index": 90 - i}}
            })
        })
        .collect();
    benchmarks.push(json!({
        "id": "x/m1",
        "benchmarks": {"artificial_analysis": {"intelligence_index": 50}}
    }));
    benchmarks.push(json!({
        "id": "x/free-0",
        "benchmarks": {"artificial_analysis": {"intelligence_index": 40}}
    }));
    s.router.scores.learn_quality(
        json!({"data": benchmarks}).to_string().as_bytes(),
        crate::providers::now_ms(),
    );
    let (relay, token) = s.relay();

    let prompt = |offset: usize| {
        (offset..)
            .map(|i| json!({"model": "auto", "messages": [{"role": "user", "content": format!("msg {i}")}]}))
            .find(|b| !super::score::conversation(b).unwrap().is_multiple_of(10))
            .unwrap()
    };

    // 402 on alpha's first paid model rests all paid models on alpha and moves straight to beta.
    let reply = chat(&relay, &token, prompt(1));
    assert_eq!(status_of(&reply), "200", "{reply}");
    assert!(reply.contains("\"content\":\"beta\""), "{reply}");
    assert_eq!(
        fake.chats(),
        [format!("alpha {GOOD}"), format!("beta {OTHER}")]
    );
    // All remaining paid models on alpha now report NoCredit; its free model stays usable.
    assert_eq!(
        s.router.health.model_status("alpha", "k0", "paid-9").state,
        State::Limited
    );
    assert_eq!(
        s.router.health.model_status("alpha", "k0", "free-0").state,
        State::Working
    );

    // 503 outage on alpha: first failure defers alpha's remaining models and moves to beta.
    s.router.health.reset("alpha", "k0");
    *alpha_status.lock().unwrap() = 503;
    let before = fake.chats().len();
    let reply = chat(&relay, &token, prompt(100));
    assert_eq!(status_of(&reply), "200", "{reply}");
    assert!(reply.contains("\"content\":\"beta\""), "{reply}");
    assert_eq!(
        &fake.chats()[before..],
        [format!("alpha {GOOD}"), format!("beta {OTHER}")]
    );
}

/// With only one provider enabled, scored Auto still falls through up to MAX_TRIES models.
#[test]
fn single_provider_still_tries_up_to_max_tries_models() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            let list: Vec<Value> = (0..10).map(|i| json!({"id": format!("m{i}")})).collect();
            return answer(stream, 200, "", &json!({"data": list}).to_string());
        }
        let model = body_of(request)["model"].as_str().unwrap().to_string();
        if model == "m7" {
            answer(stream, 200, "", &chat_answer("m7"))
        } else {
            answer(stream, 429, "Retry-After: 60\r\n", "{}")
        }
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.router.fill_model_lists();
    let benchmarks: Vec<Value> = (0..10)
        .map(|i| {
            json!({
                "id": format!("x/m{i}"),
                "benchmarks": {"artificial_analysis": {"intelligence_index": 100 - i}}
            })
        })
        .collect();
    s.router.scores.learn_quality(
        json!({"data": benchmarks}).to_string().as_bytes(),
        crate::providers::now_ms(),
    );
    let (relay, token) = s.relay();
    let reply = chat(&relay, &token, hi("auto"));
    assert_eq!(status_of(&reply), "200", "{reply}");
    assert!(reply.contains("\"content\":\"m7\""), "{reply}");
    assert_eq!(fake.chats().len(), super::route::MAX_TRIES);
}

/// Four rate-limited keys on one provider don't use all 8 tries in Best mode, while Mode::Order
/// keeps the owner's order on a 503.
#[test]
fn multi_key_rate_limits_fail_over_in_best_while_order_stays_in_order() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            return answer(stream, 200, "", MODELS);
        }
        if provider_of(request) == "alpha" {
            let model = body_of(request)["model"].as_str().unwrap().to_string();
            if model == "plain" && key_of(request) == GOOD {
                return answer(stream, 200, "", &chat_answer("alpha-plain"));
            }
            return answer(stream, 429, "Retry-After: 60\r\n", "{}");
        }
        answer(stream, 200, "", &chat_answer("beta"))
    });
    let s = setup(&fake);
    s.add("alpha", &[SPENT, BROKEN, OTHER, BAD]);
    s.add("beta", &[GOOD]);
    s.router.fill_model_lists();
    let benchmarks = json!({"data": [
        {"id": "x/m1", "benchmarks": {"artificial_analysis": {"intelligence_index": 90}}},
        {"id": "x/plain", "benchmarks": {"artificial_analysis": {"intelligence_index": 80}}}
    ]});
    s.router.scores.learn_quality(
        benchmarks.to_string().as_bytes(),
        crate::providers::now_ms(),
    );
    let (relay, token) = s.relay();
    let prompt = (1..)
        .map(|i| json!({"model": "auto", "messages": [{"role": "user", "content": format!("k {i}")}]}))
        .find(|b| !super::score::conversation(b).unwrap().is_multiple_of(10))
        .unwrap();
    let reply = chat(&relay, &token, prompt);
    assert_eq!(status_of(&reply), "200", "{reply}");
    assert!(reply.contains("\"content\":\"beta\""), "{reply}");
    // Two 429s on alpha defer its remaining keys so beta answers on try 3 instead of burning 8.
    assert_eq!(fake.chats().len(), 3);

    // Mode::Order: 503 on alpha/m1 still tries alpha/plain before beta/m1.
    let fake2 = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            return answer(stream, 200, "", MODELS);
        }
        let body = body_of(request);
        if provider_of(request) == "alpha" && body["model"] == "m1" {
            return answer(stream, 503, "", "{}");
        }
        answer(
            stream,
            200,
            "",
            &chat_answer(body["model"].as_str().unwrap()),
        )
    });
    let s2 = setup(&fake2);
    s2.add("alpha", &[GOOD]);
    s2.add("beta", &[OTHER]);
    s2.auto(&[("alpha", "m1"), ("alpha", "plain"), ("beta", "m1")]);
    let (relay2, token2) = s2.relay();
    let reply2 = chat(&relay2, &token2, hi("auto"));
    assert_eq!(status_of(&reply2), "200", "{reply2}");
    assert!(reply2.contains("\"content\":\"plain\""), "{reply2}");
    assert_eq!(
        fake2.chats(),
        [format!("alpha {GOOD}"), format!("alpha {GOOD}")]
    );
}

/// Zylo sends "temporarily unavailable" as text and the error after it (T-201): none of that text
/// reaches the client, another model answers. A short answer that ends well does go out, also from
/// a stream that closes without its end marker, and one that only opens counts as nothing said.
#[test]
fn a_false_start_moves_on_and_a_short_answer_goes_out() {
    let mode = Arc::new(Mutex::new("error"));
    let now = Arc::clone(&mode);
    let fake = Fake::new(move |request, stream| {
        if request.starts_with("GET ") || provider_of(request) == "beta" {
            return by_key(request, stream);
        }
        let part = |delta: Value| format!("data: {}\n\n", json!({"choices": [{"delta": delta}]}));
        let role = part(json!({"role": "assistant", "content": ""}));
        let text = part(json!({"content": "The selected model is temporarily unavailable."}));
        let error = "data: {\"error\":{\"code\":502,\"message\":\"Upstream\"}}\n\n";
        let body = match *now.lock().unwrap() {
            "error" => format!("{role}{text}{error}"),
            "done" => format!("{role}{text}data: [DONE]\n\n"),
            "closes" => format!("{role}{text}"),
            // Only the reason it ended, as with a very small token limit.
            "limit" => {
                let end = json!({"choices": [{"delta": {}, "finish_reason": "length"}]});
                format!("{role}data: {end}\n\ndata: [DONE]\n\n")
            }
            "parts" => {
                let part = part(json!({"content": [{"type": "text", "text": "temporarily"}]}));
                format!("{role}{part}data: [DONE]\n\n")
            }
            _ => format!("{role}data: [DONE]\n\n"),
        };
        answer(stream, 200, "", &body);
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.add("beta", &[OTHER]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();
    for (kind, first) in [
        ("error", false),
        ("done", true),
        ("closes", true),
        ("parts", true),
        ("limit", true),
        ("empty", false),
    ] {
        *mode.lock().unwrap() = kind;
        s.router.health.reset("alpha", "k0");
        let mut body = hi("auto");
        body["stream"] = true.into();
        let reply = chat(&relay, &token, body);
        assert_eq!(status_of(&reply), "200", "{kind}: {reply}");
        let text = first && kind != "limit";
        assert_eq!(reply.contains("temporarily"), text, "{kind}: {reply}");
        assert_eq!(reply.contains("hello"), !first, "{kind}: {reply}");
        let by = relay.log(&token).unwrap().take().unwrap();
        let name = if first { "ALPHA" } else { "BETA" };
        assert_eq!(by.entry_name, name, "{kind}");
    }
    // Nobody else to ask: the client gets what came, and the error.
    *mode.lock().unwrap() = "error";
    s.router.health.reset("alpha", "k0");
    s.auto(&[("alpha", "m1")]);
    let mut body = hi("auto");
    body["stream"] = true.into();
    let reply = chat(&relay, &token, body);
    assert!(
        reply.contains("temporarily") && reply.contains("Upstream"),
        "{reply}"
    );
}

/// A provider that doesn't say which models are free: two that need credit don't hide the third.
#[test]
fn models_after_two_unpaid_ones_are_still_asked() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") {
            let list = ["m0", "m1", "m2"].map(|id| json!({"id": id}));
            return answer(stream, 200, "", &json!({"data": list}).to_string());
        }
        if body_of(request)["model"] == "m2" {
            return answer(stream, 200, "", &chat_answer("m2"));
        }
        answer(stream, 402, "", "{}");
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.router.fill_model_lists();
    let (relay, token) = s.relay();
    let reply = chat(&relay, &token, hi("auto"));
    assert!(reply.contains("\"content\":\"m2\""), "best: {reply}");
    s.router.health.reset("alpha", "k0");
    s.auto(&[("alpha", "m0"), ("alpha", "m1"), ("alpha", "m2")]);
    let reply = chat(&relay, &token, hi("auto"));
    assert!(reply.contains("\"content\":\"m2\""), "order: {reply}");
}

/// A model that says a few words and then thinks for longer than the wait keeps its turn (T-201).
#[test]
fn a_pause_after_the_first_words_is_not_silence() {
    let fake = Fake::new(|request, stream| {
        if request.starts_with("GET ") || provider_of(request) == "beta" {
            return by_key(request, stream);
        }
        let part = |text: &str| {
            format!(
                "data: {}\n\n",
                json!({"choices": [{"delta": {"content": text}}]})
            )
        };
        let head = "HTTP/1.1 200 X\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(format!("{head}{}", part("let me look")).as_bytes());
        std::thread::sleep(Duration::from_millis(1600));
        let _ = stream.write_all(format!("{}data: [DONE]\n\n", part("found it")).as_bytes());
    });
    let s = setup(&fake);
    s.add("alpha", &[GOOD]);
    s.add("beta", &[OTHER]);
    s.auto(&[("alpha", "m1"), ("beta", "m1")]);
    let (relay, token) = s.relay();
    let mut body = hi("auto");
    body["stream"] = true.into();
    let reply = chat(&relay, &token, body);
    assert!(
        reply.contains("let me look") && reply.contains("found it"),
        "{reply}"
    );
    assert_eq!(fake.chats(), [format!("alpha {GOOD}")]);
}
