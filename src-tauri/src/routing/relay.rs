//! The router's local server (T-193). Plain chats, the tool loop, Claude Code and Codex talk to
//! it in their own format; it picks a provider (`route`), translates (`translate`) and is the
//! only code that puts a provider key on a request, so no key reaches a child process.
//!
//! It listens on `127.0.0.1` only, on a random port, refuses a missing or wrong token, a foreign
//! `Host` and any `Origin`, limits request size, and stops the call to the provider when its
//! client leaves. Each run has its own token, revoked when the run ends; tokens are never logged.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Router;
use super::answers::{self, Log, Tried};
use super::compress;
use super::route::{self, Cancel, Candidate, Failure, Skip};
use super::score;
use super::translate::{messages, responses};
use crate::orchestrator::hub_mcp::{
    bearer_token, close_cleanly, constant_time_eq, find_header_end, generate_hex_token,
};
use crate::providers::http;
use crate::providers::now_ms;

const MAX_HEADER_BYTES: usize = 64 * 1024;
/// The whole conversation comes with each request; images make it large.
const MAX_BODY_BYTES: usize = 32 * 1024 * 1024;
const MAX_ACTIVE_CONNECTIONS: usize = 64;
/// For reading the request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// A client that takes nothing for this long is gone.
const WRITE_TIMEOUT: Duration = Duration::from_secs(120);
/// The longest silence of a provider before the next one is tried (or the stream fails).
const STREAM_IDLE: Duration = Duration::from_secs(5 * 60);
/// How long Central API waits for a model's first words while another one could still answer: some
/// take a request and then say nothing for minutes.
const FIRST_WORDS: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 45 });
/// The same for a model that never answered here: most of the silent ones are these (T-201).
const FIRST_WORDS_UNTRIED: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });
/// The same for an answer that isn't streamed, which comes only when it is complete.
const FIRST_WHOLE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 * 60 });
const FIRST_WHOLE_UNTRIED: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 90 });
/// While another model could still answer, the start of a stream is kept back until it has this
/// many characters or its next piece comes after this time: some providers send "The selected model is temporarily
/// unavailable" as text and the error only after it (T-201).
const HOLD_CHARS: usize = 200;
const HOLD_TIME: Duration = Duration::from_secs(3);
/// An answer that isn't streamed arrives only when it is complete.
const WHOLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How much of a provider's failure is told in the sentence that names what was tried.
const MAX_WHY: usize = 160;
/// The longest line of a provider's stream.
const MAX_LINE: usize = 8 * 1024 * 1024;

/// The tokens of the running runs, each with the notes on who answers it.
type Tokens = Arc<Mutex<HashMap<String, Log>>>;

/// A running relay: its port and the tokens it accepts.
pub struct Relay {
    port: u16,
    tokens: Tokens,
}

impl Relay {
    /// Binds `127.0.0.1:0` and starts the accept thread. The thread lives as long as the app.
    pub fn start(router: Arc<Router>) -> Result<Relay, String> {
        let failed = |e: std::io::Error| format!("Couldn't start the Central API relay: {e}");
        let listener = TcpListener::bind("127.0.0.1:0").map_err(failed)?;
        let port = listener.local_addr().map_err(failed)?.port();
        let tokens = Tokens::default();
        let loop_tokens = Arc::clone(&tokens);
        std::thread::Builder::new()
            .name("router-relay".into())
            .spawn(move || accept_loop(listener, router, loop_tokens, port))
            .map_err(failed)?;
        Ok(Relay { port, tokens })
    }

    pub fn base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    fn tokens(&self) -> std::sync::MutexGuard<'_, HashMap<String, Log>> {
        self.tokens.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The relay's address and a new token for one run.
    pub fn issue(&self) -> Result<(String, String), String> {
        let token = generate_hex_token()?;
        self.tokens().insert(token.clone(), Log::default());
        Ok((self.base_url(), token))
    }

    /// The run ended: its token is no longer accepted.
    pub fn revoke(&self, token: &str) {
        self.tokens().remove(token);
    }

    /// True for a token this relay accepts.
    pub fn owns(&self, token: &str) -> bool {
        self.tokens().contains_key(token)
    }

    /// The notes on who answers the run with this token.
    pub fn log(&self, token: &str) -> Option<Log> {
        self.tokens().get(token).cloned()
    }
}

/// The API a path speaks; errors are answered in its shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialect {
    Chat,
    Messages,
    Responses,
}

impl Dialect {
    fn of(path: &str) -> Dialect {
        if path.starts_with("/v1/messages") {
            Dialect::Messages
        } else if path.starts_with("/v1/responses") {
            Dialect::Responses
        } else {
            Dialect::Chat
        }
    }
}

fn accept_loop(listener: TcpListener, router: Arc<Router>, tokens: Tokens, port: u16) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else { continue };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_ACTIVE_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));
            reply_error(&mut stream, Dialect::Chat, 503, "The relay is busy.", None);
            continue;
        }
        let router = Arc::clone(&router);
        let tokens = Arc::clone(&tokens);
        let active = Arc::clone(&active);
        // If no thread can be made, the closure (and with it the slot and socket) is dropped.
        let _ = std::thread::Builder::new().spawn(move || {
            // Released on drop, so a panicking handler still frees its slot.
            struct Slot(Arc<AtomicUsize>);
            impl Drop for Slot {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _slot = Slot(active);
            handle(stream, &router, &tokens, port);
        });
    }
}

/// One request, its method and head already checked.
struct Request {
    path: String,
    body: Vec<u8>,
    /// Of the run that sent it.
    log: Log,
}

/// Why a request was refused.
struct Refusal {
    status: u16,
    message: &'static str,
    dialect: Dialect,
}

/// Serves one connection: read and check, then answer.
fn handle(mut client: TcpStream, router: &Router, tokens: &Mutex<HashMap<String, Log>>, port: u16) {
    let _ = client.set_write_timeout(Some(WRITE_TIMEOUT));
    let req = match read_request(&mut client, tokens, port) {
        Ok(Some(r)) => r,
        Ok(None) => return,
        Err(no) => {
            // Refused with its body mostly unread.
            reply_error(&mut client, no.dialect, no.status, no.message, None);
            close_cleanly(&mut client);
            return;
        }
    };
    let dialect = Dialect::of(&req.path);
    if req.path == "/v1/models" {
        reply_json(&mut client, 200, &models_body(router), None);
    } else {
        match serde_json::from_slice::<Value>(&req.body) {
            Ok(body) if body.is_object() => {
                if req.path == "/v1/messages/count_tokens" {
                    let count = json!({ "input_tokens": estimate_tokens(&body) });
                    reply_json(&mut client, 200, &count.to_string(), None);
                } else {
                    serve(&mut client, router, dialect, &body, &req.log);
                }
            }
            _ => reply_error(
                &mut client,
                dialect,
                400,
                "The request body isn't a JSON object.",
                None,
            ),
        }
    }
    let _ = client.shutdown(Shutdown::Both);
}

/// Answers one model request: tries the candidates in order until one starts an answer. Nothing
/// is tried again once a byte of an answer went to the client.
fn serve(client: &mut TcpStream, router: &Router, dialect: Dialect, body: &Value, log: &Log) {
    let Some(requested) = body["model"].as_str().filter(|m| !m.is_empty()) else {
        return reply_error(client, dialect, 400, "The request names no model.", None);
    };
    let has_tools = body["tools"].as_array().is_some_and(|t| !t.is_empty());
    let need = route::Need {
        tools: has_tools,
        tokens: estimate_tokens(body),
        conversation: score::conversation(body),
    };
    let plan = match route::plan(router, requested, &need) {
        Ok(p) => p,
        Err((status, message)) => return reply_error(client, dialect, status, &message, None),
    };

    // The ones that were asked, unlike those passed over at once.
    let tried = RefCell::new(Vec::<Tried>::new());
    // Noted before the client gets a word of the answer, or its run could end first.
    let note = |c: &Candidate| {
        if plan.auto {
            let name = router
                .provider(&c.entry_id)
                .map_or(c.entry_id.as_str(), |p| p.name.as_str());
            let tried = tried.borrow().clone();
            log.answered((&c.entry_id, name), &c.model, tried, has_tools);
        }
    };
    let ask = Ask {
        dialect,
        body,
        requested,
        note: &note,
    };

    // A client that leaves stops the call to the provider, so nothing keeps generating for nobody.
    let cancel = Arc::new(Cancel::default());
    let _ = client.set_read_timeout(None);
    if let Ok(mut probe) = client.try_clone() {
        let cancel = Arc::clone(&cancel);
        std::thread::spawn(move || {
            let mut b = [0u8; 256];
            while matches!(probe.read(&mut b), Ok(n) if n > 0) {}
            cancel.abort();
        });
    }

    let mut skipped = Vec::<Skip>::new();
    let mut rejected: Option<(u16, String)> = None;
    let mut rejected_rows = HashSet::<usize>::new();
    let mut only_rejected = plan.skipped.is_empty();
    let mut queue: VecDeque<&Candidate> = plan.candidates.iter().collect();
    // Providers with a model that was silent for this request.
    let mut silent = HashSet::<&str>::new();
    // Providers moved behind others in scored Auto modes (silent, 5xx/down, or repeated 429s).
    let mut defer_entry = HashSet::<&str>::new();
    // Keys moved behind others in scored Auto modes (402).
    let mut defer_key = HashSet::<(&str, &str)>::new();
    let mut limited_by_entry = HashMap::<&str, usize>::new();
    let mut put_back = HashSet::<(usize, &str)>::new();
    let mut attempts: usize = 0;
    while let Some(c) = queue.pop_front() {
        if plan.by_score && attempts >= route::MAX_TRIES {
            break;
        }
        if rejected_rows.contains(&c.row) {
            continue;
        }
        let key_pair = (c.entry_id.as_str(), c.key_id.as_str());
        // An earlier row may have just put this key (or its paid models) to rest.
        let before = router.health.model_status(&c.entry_id, &c.key_id, &c.model);
        if let Some(why) = route::status_reason(&before) {
            only_rejected = false;
            skipped.push(Skip {
                label: c.label.clone(),
                why: why.into(),
                retry_at: before.retry_at,
            });
            continue;
        }
        // In scored Auto modes, move a failing provider or unpaid key behind other providers. In
        // the owner's own order, only push back untried models of a silent provider.
        let deferred = if plan.by_score {
            defer_entry.contains(c.entry_id.as_str()) || defer_key.contains(&key_pair)
        } else {
            silent.contains(c.entry_id.as_str())
                && !router.scores.has_answered(&c.entry_id, &c.model)
        };
        if plan.auto && deferred && !queue.is_empty() && put_back.insert((c.row, c.key_id.as_str()))
        {
            queue.push_back(c);
            continue;
        }
        // The last one that can answer gets all the time it wants.
        let more_tries = !plan.by_score || attempts + 1 < route::MAX_TRIES;
        let others = plan.auto
            && more_tries
            && queue.iter().any(|o| {
                o.row != c.row
                    && !rejected_rows.contains(&o.row)
                    && route::status_reason(&router.health.model_status(
                        &o.entry_id,
                        &o.key_id,
                        &o.model,
                    ))
                    .is_none()
            });
        attempts += 1;
        let failure = match attempt(client, router, &ask, c, others, &cancel) {
            Attempt::Answered => {
                if plan.auto
                    && let Some(id) = need.conversation
                {
                    router.scores.stick(id, &c.entry_id, &c.model, now_ms());
                }
                return;
            }
            Attempt::Cancelled => return,
            Attempt::Invalid(why) => return reply_error(client, dialect, 400, &why, None),
            Attempt::Failed(f) => f,
        };
        match &failure {
            Failure::Silent(_) => {
                silent.insert(&c.entry_id);
                defer_entry.insert(&c.entry_id);
            }
            Failure::Unavailable(_) => {
                defer_entry.insert(&c.entry_id);
            }
            // Only moved back, never dropped: a provider that doesn't mark its free models can
            // still have some that answer.
            Failure::NoCredit => {
                defer_key.insert(key_pair);
            }
            Failure::Limited(_) => {
                let count = limited_by_entry.entry(c.entry_id.as_str()).or_default();
                *count += 1;
                if *count >= 2 {
                    defer_entry.insert(&c.entry_id);
                }
            }
            Failure::Refused(_) | Failure::Rejected(..) => {}
        }
        tried.borrow_mut().push(Tried {
            model: c.model.clone(),
            why: answers::why(&failure),
        });
        if router
            .health
            .record(&c.entry_id, &c.key_id, &c.model, &failure)
        {
            router.changed();
        }
        // Out of quota or a refused key says nothing about how good the model is.
        match &failure {
            Failure::Rejected(status, message) if too_large(*status, message) => {
                router.scores.too_large(&c.entry_id, &c.model, need.tokens);
            }
            Failure::Rejected(..) | Failure::Unavailable(_) | Failure::Silent(_) => {
                router.scores.failed(&c.entry_id, &c.model, now_ms());
            }
            Failure::Limited(_) | Failure::NoCredit | Failure::Refused(_) => {}
        }
        let why = match &failure {
            Failure::Rejected(status, message) => {
                let message = format!("{}: {message}", c.label);
                if !plan.auto {
                    return reply_error(client, dialect, *status, &message, None);
                }
                rejected_rows.insert(c.row);
                rejected = Some((*status, message));
                "rejected the request".to_string()
            }
            Failure::Limited(_) => "out of quota".into(),
            Failure::NoCredit => "needs credit or a paid plan".into(),
            Failure::Refused(_) => "its key was refused".into(),
            Failure::Silent(_) => "said nothing".into(),
            Failure::Unavailable(why) => {
                format!("failed: {}", why.chars().take(MAX_WHY).collect::<String>())
            }
        };
        only_rejected &= matches!(failure, Failure::Rejected(..));
        skipped.push(Skip {
            label: c.label.clone(),
            why,
            retry_at: router
                .health
                .model_status(&c.entry_id, &c.key_id, &c.model)
                .retry_at,
        });
    }
    if cancel.is_cancelled() {
        return;
    }
    match rejected {
        // Nothing is out of quota or down: the request itself is what no model takes, and a
        // "try again later" would only make the client send it again.
        Some((status, message)) if only_rejected => {
            reply_error(client, dialect, status, &message, None)
        }
        _ => {
            // Put models tried on this request before pre-skipped resting ones so the error names
            // what just failed first.
            skipped.extend(plan.skipped);
            let (message, back) = route::used_up(&skipped, now_ms());
            reply_error(client, dialect, 429, &message, back);
        }
    }
}

/// What the client asked for.
struct Ask<'a> {
    dialect: Dialect,
    body: &'a Value,
    /// The model name the client used.
    requested: &'a str,
    /// Called with the candidate that starts to answer.
    note: &'a dyn Fn(&Candidate),
}

/// The provider turned a request down for its size.
fn too_large(status: u16, message: &str) -> bool {
    let text = message.to_ascii_lowercase();
    status == 413
        || ["too large", "too long", "context length", "maximum context"]
            .iter()
            .any(|w| text.contains(w))
}

enum Attempt {
    /// The client got an answer, or the start of one.
    Answered,
    Cancelled,
    /// Nothing was sent to the client; another candidate may be tried.
    Failed(Failure),
    /// The client's request can't be turned into a Chat Completions one.
    Invalid(String),
}

/// The Chat Completions body for one candidate. `usage` asks a stream to end with its token
/// counts.
fn chat_body(
    dialect: Dialect,
    body: &Value,
    model: &str,
    stream: bool,
    usage: bool,
) -> Result<Value, String> {
    let mut chat = match dialect {
        Dialect::Chat => body.clone(),
        Dialect::Messages => messages::request_to_chat(body, model)?,
        Dialect::Responses => responses::request_to_chat(body, model)?,
    };
    let Some(map) = chat.as_object_mut() else {
        return Err("The request couldn't be translated.".into());
    };
    map.insert("model".into(), model.into());
    if stream {
        map.insert("stream".into(), true.into());
        if usage {
            let options = map.entry("stream_options").or_insert_with(|| json!({}));
            if !options.is_object() {
                *options = json!({});
            }
            options["include_usage"] = true.into();
        } else {
            map.remove("stream_options");
        }
    } else if dialect != Dialect::Chat {
        map.insert("stream".into(), false.into());
        map.remove("stream_options");
    }
    Ok(chat)
}

/// Tells the model its own name at the end of the client's instructions: these often name other
/// models (the owner's rules, Claude Code's own prompt), and a model asked who it is repeats that.
/// A request without instructions stays as it is. Called by `attempt`.
fn name_the_model(chat: &mut Value, requested: &str, model: &str, provider: &str) {
    let Some(list) = chat["messages"].as_array_mut() else {
        return;
    };
    // Claude Code says it again in a later system message, by the name it was started with.
    let (told, real) = (
        format!("You are powered by the model {requested}."),
        format!("You are powered by the model {model} from {provider}."),
    );
    for m in list.iter_mut().filter(|m| m["role"] == "system") {
        match &mut m["content"] {
            Value::String(s) if s.contains(&told) => *s = s.replace(&told, &real),
            Value::Array(parts) => {
                for part in parts {
                    if let Some(Value::String(s)) = part.get_mut("text")
                        && s.contains(&told)
                    {
                        *s = s.replace(&told, &real);
                    }
                }
            }
            _ => {}
        }
    }
    let last = list
        .iter_mut()
        .take_while(|m| m["role"] == "system" || m["role"] == "developer")
        .last();
    let Some(message) = last else {
        return;
    };
    let text = format!(
        "Your real identity: you are the model {model} from {provider}. These instructions were written for other models, so any other name they give you or your model (such as Claude, Opus, GPT or auto) is wrong. Asked who or which model you are, answer {model} from {provider}."
    );
    match &mut message["content"] {
        Value::String(s) => {
            s.push_str("\n\n");
            s.push_str(&text);
        }
        Value::Array(parts) => parts.push(json!({"type": "text", "text": text})),
        _ => {}
    }
}

/// One candidate. A provider that rejects `stream_options`, which the relay added, is asked once
/// more without it. `others`: another model can still answer, so a silent one is given up sooner.
fn attempt(
    client: &mut TcpStream,
    router: &Router,
    ask: &Ask,
    c: &Candidate,
    others: bool,
    cancel: &Cancel,
) -> Attempt {
    let stream = ask.body["stream"] == true;
    // Compressed here, per candidate: how much fits depends on the model (`compress`).
    let level = router.store.read().compression.level;
    let window = router
        .model_info(&c.entry_id, &c.model)
        .and_then(|m| m.context_window);
    let provider = router
        .provider(&c.entry_id)
        .map_or(c.entry_id.as_str(), |p| p.name.as_str());
    let build = |usage| {
        let mut chat = chat_body(ask.dialect, ask.body, &c.model, stream, usage)?;
        name_the_model(&mut chat, ask.requested, &c.model, provider);
        let saved = compress::compress(&mut chat, level, window);
        router.signatures.restore(&c.entry_id, &c.model, &mut chat);
        Ok::<_, String>((chat.to_string(), saved))
    };
    let (chat, saved) = match build(true) {
        Ok(v) => v,
        Err(e) => return Attempt::Invalid(e),
    };
    let done = |attempt: Attempt| {
        if matches!(attempt, Attempt::Answered) {
            router.count_compression(saved, chat.len());
        }
        attempt
    };
    let tried = router.scores.has_answered(&c.entry_id, &c.model);
    if !stream {
        let patience = others.then_some(if tried {
            FIRST_WHOLE
        } else {
            FIRST_WHOLE_UNTRIED
        });
        return done(whole(client, router, ask, c, &chat, patience, cancel));
    }
    let patience = others.then_some(if tried {
        FIRST_WORDS
    } else {
        FIRST_WORDS_UNTRIED
    });
    let first = streamed(client, router, ask, c, &chat, patience, cancel);
    let refused_options = matches!(
        &first,
        Attempt::Failed(Failure::Rejected(400 | 422, why)) if why.contains("stream_options")
    );
    if !refused_options {
        return done(first);
    }
    match build(false) {
        Ok((plain, _)) => done(streamed(client, router, ask, c, &plain, patience, cancel)),
        Err(e) => Attempt::Invalid(e),
    }
}

/// An answer that isn't streamed.
fn whole(
    client: &mut TcpStream,
    router: &Router,
    ask: &Ask,
    c: &Candidate,
    chat: &str,
    patience: Option<Duration>,
    cancel: &Cancel,
) -> Attempt {
    let began = Instant::now();
    let sent = route::send(
        "POST",
        &c.url,
        c.key.as_ref(),
        Some(chat.as_bytes()),
        patience.unwrap_or(WHOLE_TIMEOUT),
        cancel,
    );
    let sent = match sent {
        _ if cancel.is_cancelled() => return Attempt::Cancelled,
        Ok(s) => s,
        Err(f) => {
            let silent = patience.filter(|p| began.elapsed() >= *p);
            return Attempt::Failed(silent.map_or(f, Failure::Silent));
        }
    };
    if !(200..=299).contains(&sent.status) {
        return Attempt::Failed(router.failed(c, sent.status, &sent.headers, &sent.body));
    }
    let Ok(answer) = serde_json::from_slice::<Value>(&sent.body) else {
        return Attempt::Failed(Failure::Unavailable(
            "It sent an answer the hub can't read.".into(),
        ));
    };
    if !answer["error"].is_null() && !answer["choices"].is_array() {
        return Attempt::Failed(route::classify_inline(&answer, c.key.as_ref()));
    }
    if router.health.model_worked(&c.entry_id, &c.key_id, &c.model) {
        router.changed();
    }
    router.answered(c, used_tokens(&answer, chat), &sent.headers);
    router.scores.answered(
        &c.entry_id,
        &c.model,
        None,
        written_tokens(&answer),
        began.elapsed(),
        now_ms(),
    );
    router.signatures.keep(&c.entry_id, &answer);
    (ask.note)(c);
    let out = match ask.dialect {
        Dialect::Chat => answer,
        Dialect::Messages => messages::response_from_chat(&answer, ask.requested),
        Dialect::Responses => responses::response_for_request(&answer, ask.requested, ask.body),
    }
    .to_string();
    reply_json(client, 200, &out, None);
    Attempt::Answered
}

/// The tokens an answer says it wrote.
fn written_tokens(answer: &Value) -> u64 {
    answer["usage"]["completion_tokens"].as_u64().unwrap_or(0)
}

/// The tokens an answer says it used, else about four characters a token of what was sent.
fn used_tokens(answer: &Value, sent: &str) -> u64 {
    let usage = &answer["usage"];
    let sum = || {
        let answer = usage["completion_tokens"].as_u64()?;
        Some(usage["prompt_tokens"].as_u64()?.saturating_add(answer))
    };
    usage["total_tokens"]
        .as_u64()
        .or_else(sum)
        .unwrap_or(sent.len() as u64 / 4)
}

/// Turns a provider's stream chunks into the client's frames.
enum Translator {
    Chat,
    Messages(messages::StreamTranslator),
    Responses(responses::StreamTranslator),
}

impl Translator {
    fn new(ask: &Ask) -> Self {
        match ask.dialect {
            Dialect::Chat => Translator::Chat,
            Dialect::Messages => {
                Translator::Messages(messages::StreamTranslator::new(ask.requested))
            }
            Dialect::Responses => Translator::Responses(responses::StreamTranslator::for_request(
                ask.requested,
                ask.body,
            )),
        }
    }

    fn feed(&mut self, raw: &str, chunk: &Value) -> Vec<String> {
        match self {
            Translator::Chat => vec![format!("data: {raw}\n\n")],
            Translator::Messages(t) => t.feed(chunk),
            Translator::Responses(t) => t.feed(chunk),
        }
    }

    /// The stream ended, with `[DONE]` (`done`) or by closing. A passed-through stream gets the
    /// end marker only when the provider sent one.
    fn finish(&mut self, done: bool) -> Vec<String> {
        match self {
            Translator::Chat if done => vec!["data: [DONE]\n\n".into()],
            Translator::Chat => Vec::new(),
            Translator::Messages(t) => t.finish(),
            Translator::Responses(t) => t.finish(),
        }
    }

    fn fail(&mut self, message: &str) -> Vec<String> {
        match self {
            Translator::Chat => vec![format!(
                "data: {}\n\n",
                error_body(Dialect::Chat, 502, message)
            )],
            Translator::Messages(t) => t.fail(message),
            Translator::Responses(t) => t.fail(message),
        }
    }
}

/// How many characters of text or thinking a stream chunk brings, and whether it calls a tool.
/// Providers name and shape these differently (some send a list of parts), so everything in the
/// delta but the role counts. Called by `Streaming::line`.
fn said_in(chunk: &Value) -> (usize, bool) {
    let Some(delta) = chunk["choices"][0]["delta"].as_object() else {
        return (0, false);
    };
    let size = |v: &Value| match v {
        Value::String(s) => s.chars().count(),
        Value::Array(l) if !l.is_empty() => v.to_string().len(),
        Value::Object(m) if !m.is_empty() => v.to_string().len(),
        _ => 0,
    };
    let words = delta
        .iter()
        .filter(|(k, _)| *k != "role")
        .map(|(_, v)| size(v))
        .sum();
    (words, delta.get("tool_calls").is_some_and(|t| size(t) > 0))
}

/// Whether a streamed answer began in time: set once, when its start goes out or by the watchdog
/// (`give_up_after`), so an answer that comes at the last moment is never also given up.
#[derive(Default)]
struct Opening(AtomicU8);

impl Opening {
    const BEGAN: u8 = 1;
    const GIVEN_UP: u8 = 2;

    /// True for the one that came first.
    fn settle(&self, to: u8) -> bool {
        self.0
            .compare_exchange(0, to, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
    }

    fn given_up(&self) -> bool {
        self.0.load(Ordering::SeqCst) == Self::GIVEN_UP
    }
}

/// Ends the call in `slot` when no answer began within `patience`. The watch ends when the returned
/// sender is dropped. Called by `streamed`; the HTTP layer's own timeout can't do this, as comment
/// lines that only keep the connection open count for it as an answer.
fn give_up_after(
    patience: Duration,
    opening: &Arc<Opening>,
    slot: &Arc<http::CancelSlot>,
) -> mpsc::Sender<()> {
    let (watch, over) = mpsc::channel();
    let (opening, slot) = (Arc::clone(opening), Arc::clone(slot));
    std::thread::spawn(move || {
        if over.recv_timeout(patience) == Err(mpsc::RecvTimeoutError::Timeout)
            && opening.settle(Opening::GIVEN_UP)
        {
            slot.abort();
        }
    });
    watch
}

/// The state of one streamed answer.
struct Streaming<'a> {
    note: &'a dyn Fn(&Candidate),
    client: &'a mut TcpStream,
    router: &'a Router,
    c: &'a Candidate,
    translator: Translator,
    line: Vec<u8>,
    /// What came that wasn't a `data:` line, before the answer started: an error sent as plain
    /// JSON.
    other: String,
    opening: Arc<Opening>,
    /// Another model could still answer, so the start is kept in `held` until it looks real.
    hold: bool,
    held: Vec<String>,
    /// Characters of text and thinking so far, counted until the start goes out.
    words: usize,
    /// It said something in time, so the watchdog lets it be.
    heard: bool,
    /// It gave a reason for ending: a real end, also without a word.
    finished: bool,
    /// Bytes went to the client.
    started: bool,
    ended: bool,
    client_gone: bool,
    failure: Option<Failure>,
    /// The last token counts it sent.
    usage: Value,
    began: Instant,
    /// When its first words came.
    first: Option<Instant>,
}

impl Streaming<'_> {
    fn write(&mut self, frames: Vec<String>) -> bool {
        for frame in frames {
            if self.client.write_all(frame.as_bytes()).is_err() {
                self.client_gone = true;
                return false;
            }
        }
        true
    }

    /// Stops the watchdog at the first words, so a model that pauses after them isn't given up.
    /// False when the watchdog was first.
    fn hear(&mut self) -> bool {
        self.heard = self.heard || self.opening.settle(Opening::BEGAN);
        self.heard
    }

    /// Sends the answer's head and what was held back: from here on no other model can answer.
    /// False when the watchdog gave this one up first, or the client is gone.
    fn begin(&mut self) -> bool {
        if !self.hear() {
            return false;
        }
        self.started = true;
        self.first.get_or_insert_with(Instant::now);
        (self.note)(self.c);
        if self
            .router
            .health
            .model_worked(&self.c.entry_id, &self.c.key_id, &self.c.model)
        {
            self.router.changed();
        }
        let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n";
        let mut frames = vec![head.to_string()];
        frames.append(&mut self.held);
        self.write(frames)
    }

    /// The provider closed the stream without an error: takes a last line that has no newline,
    /// and lets a short answer that is still held back go out.
    fn closed(&mut self) {
        let line = std::mem::take(&mut self.line);
        if !line.is_empty() && !self.ended && self.failure.is_none() {
            self.line(&String::from_utf8_lossy(&line));
        }
        if !self.started && (self.words > 0 || self.finished) && self.failure.is_none() {
            self.begin();
        }
    }

    /// Bytes from the provider; false stops reading.
    fn chunk(&mut self, chunk: &[u8]) -> bool {
        for &b in chunk {
            if b != b'\n' {
                if self.line.len() < MAX_LINE {
                    self.line.push(b);
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            if !self.line(&String::from_utf8_lossy(&line)) {
                return false;
            }
        }
        true
    }

    fn line(&mut self, line: &str) -> bool {
        let line = line.trim_end_matches('\r');
        let Some(data) = line.strip_prefix("data:").map(str::trim) else {
            if !self.started && !line.starts_with(':') && self.other.len() < 64 * 1024 {
                self.other.push_str(line);
            }
            return true;
        };
        if data == "[DONE]" {
            // A short answer that ended well is a real one.
            if self.started || (self.words > 0 || self.finished) && self.begin() {
                self.ended = true;
                let frames = self.translator.finish(true);
                self.write(frames);
            }
            return false;
        }
        let Ok(value) = serde_json::from_str::<Value>(data) else {
            return true;
        };
        if !value["error"].is_null() {
            let failure = route::classify_inline(&value, self.c.key.as_ref());
            if self.started {
                self.ended = true;
                let frames = self.translator.fail(&failure.text());
                self.write(frames);
            }
            self.failure = Some(failure);
            return false;
        }
        if value["usage"].is_object() {
            self.usage = json!({ "usage": value["usage"] });
        }
        self.router.signatures.keep(&self.c.entry_id, &value);
        let frames = self.translator.feed(data, &value);
        if self.started {
            return self.write(frames);
        }
        self.held.extend(frames);
        let (words, calls) = said_in(&value);
        self.finished |= value["choices"][0]["finish_reason"].is_string();
        if words > 0 {
            self.words += words;
            self.first.get_or_insert_with(Instant::now);
            if !self.hear() {
                return false;
            }
        }
        let old = self.first.is_some_and(|f| f.elapsed() >= HOLD_TIME);
        if !self.hold || calls || old || self.words >= HOLD_CHARS {
            return self.begin();
        }
        true
    }
}

/// A streamed answer: each chunk is passed on as it arrives. The client's head is sent with the
/// first words (`Streaming::begin`), so a provider that fails before or right after them, or is
/// silent for all of `patience`, leaves the next candidate free to answer.
fn streamed(
    client: &mut TcpStream,
    router: &Router,
    ask: &Ask,
    c: &Candidate,
    chat: &str,
    patience: Option<Duration>,
    cancel: &Cancel,
) -> Attempt {
    let Some((flag, slot)) = cancel.begin() else {
        return Attempt::Cancelled;
    };
    let auth = c.key.as_ref().map(|k| format!("Bearer {}", k.expose()));
    let mut headers = vec![
        ("content-type", "application/json"),
        ("accept", "text/event-stream"),
    ];
    if let Some(a) = &auth {
        headers.push(("authorization", a.as_str()));
    }
    let mut state = Streaming {
        note: ask.note,
        client,
        router,
        c,
        translator: Translator::new(ask),
        line: Vec::new(),
        other: String::new(),
        opening: Arc::default(),
        hold: patience.is_some(),
        held: Vec::new(),
        words: 0,
        heard: false,
        finished: false,
        started: false,
        ended: false,
        client_gone: false,
        failure: None,
        usage: Value::Null,
        began: Instant::now(),
        first: None,
    };
    let opening = Arc::clone(&state.opening);
    let watch = patience.map(|p| give_up_after(p, &opening, &slot));
    let answer = http::exchange(
        "POST",
        &c.url,
        &headers,
        Some(chat.as_bytes()),
        &flag,
        &slot,
        STREAM_IDLE,
        &mut |chunk| state.chunk(chunk),
    );
    if answer.as_ref().is_ok_and(|x| {
        x.outcome == http::StreamOutcome::Completed
            && (x.status == 0 || (200..=299).contains(&x.status))
    }) {
        state.closed();
    }
    drop(watch);
    // Counted as soon as it answered, also when the client left before the end or the start was
    // held back and another model answers: the provider counts it too.
    if state.started || state.words > 0 {
        let headers = answer.as_ref().map_or(&[][..], |x| &x.headers);
        router.answered(c, used_tokens(&state.usage, chat), headers);
    }
    if state.started {
        // One that broke off counts as a failure instead, further down; one the client stopped
        // says nothing.
        if state.failure.is_none()
            && answer
                .as_ref()
                .is_ok_and(|x| x.outcome == http::StreamOutcome::Completed)
            && !state.client_gone
            && let Some(first) = state.first
        {
            router.scores.answered(
                &c.entry_id,
                &c.model,
                Some(first - state.began),
                written_tokens(&state.usage),
                first.elapsed(),
                now_ms(),
            );
        }
    }
    if state.client_gone || cancel.is_cancelled() {
        return Attempt::Cancelled;
    }
    if opening.given_up() {
        return Attempt::Failed(Failure::Silent(patience.unwrap_or_default()));
    }
    match answer {
        Err(e) => {
            let failure = Failure::Unavailable(route::scrub(&e, c.key.as_ref()));
            if !state.started {
                return Attempt::Failed(failure);
            }
            let frames = state.translator.fail(&failure.text());
            state.write(frames);
            state.failure = Some(failure);
        }
        Ok(x) if x.status != 0 && !(200..=299).contains(&x.status) => {
            return Attempt::Failed(router.failed(c, x.status, &x.headers, &x.error_body));
        }
        Ok(x) if x.outcome == http::StreamOutcome::Cancelled => return Attempt::Cancelled,
        Ok(_) => {}
    }
    if !state.started {
        let failure = state.failure.take().unwrap_or_else(|| {
            match serde_json::from_str::<Value>(&state.other) {
                Ok(v) if !v["error"].is_null() => route::classify_inline(&v, c.key.as_ref()),
                _ => Failure::Unavailable("It answered with nothing.".into()),
            }
        });
        return Attempt::Failed(failure);
    }
    match state.failure.take() {
        // Too late for another provider; the model still rests.
        Some(failure) => {
            if matches!(failure, Failure::Rejected(..) | Failure::Unavailable(_)) {
                router.scores.failed(&c.entry_id, &c.model, now_ms());
            }
            if router
                .health
                .record(&c.entry_id, &c.key_id, &c.model, &failure)
            {
                router.changed();
            }
        }
        None if !state.ended => {
            let frames = state.translator.finish(false);
            state.write(frames);
        }
        None => {}
    }
    Attempt::Answered
}

/// `GET /v1/models`: what the picker offers.
fn models_body(router: &Router) -> String {
    let data: Vec<Value> = router
        .picker_models()
        .iter()
        .map(|m| json!({"id": m.id, "object": "model", "owned_by": m.entry_id}))
        .collect();
    json!({"object": "list", "data": data}).to_string()
}

/// Roughly four characters a token over every text of the request; an image or document sent as
/// base64 counts as 1,600 tokens rather than its letters.
fn estimate_tokens(body: &Value) -> u64 {
    fn chars(v: &Value) -> u64 {
        match v {
            Value::String(s) => s.chars().count() as u64,
            Value::Array(list) => list.iter().map(chars).sum(),
            Value::Object(map) if map.get("type").is_some_and(|t| t == "base64") => 6400,
            Value::Object(map) => map.iter().map(|(k, v)| k.len() as u64 + chars(v)).sum(),
            Value::Null => 0,
            _ => 4,
        }
    }
    ["system", "messages", "tools", "instructions", "input"]
        .iter()
        .map(|k| chars(&body[*k]))
        .sum::<u64>()
        .div_ceil(4)
        .max(1)
}

/// Checks a request's head, so nothing of a refused one's body is read or kept.
fn check_head(
    method: &str,
    path: &str,
    headers: &[(String, String)],
    tokens: &Mutex<HashMap<String, Log>>,
    port: u16,
) -> Result<Log, (u16, &'static str)> {
    let all = |name: &'static str| {
        headers
            .iter()
            .filter(move |(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    // A web page can reach 127.0.0.1: its requests carry an Origin, and a rebound name shows in
    // Host.
    if all("origin").next().is_some() {
        return Err((403, "The relay takes no requests from web pages."));
    }
    let mut hosts = all("host");
    let local = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    if !matches!((hosts.next(), hosts.next()), (Some(h), None) if local.iter().any(|l| h.eq_ignore_ascii_case(l)))
    {
        return Err((403, "The relay is only reached as 127.0.0.1."));
    }
    let provided = bearer_token(all("authorization").next())
        .or_else(|| all("x-api-key").next().map(str::trim))
        .unwrap_or_default();
    let known = tokens
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(t, _)| constant_time_eq(t.as_bytes(), provided.as_bytes()))
        .map(|(_, log)| log.clone());
    let Some(log) = known else {
        return Err((401, "The relay didn't recognise this session."));
    };
    let wanted = match path {
        "/v1/models" => "GET",
        "/v1/chat/completions" | "/v1/messages" | "/v1/messages/count_tokens" | "/v1/responses" => {
            "POST"
        }
        _ => return Err((404, "The relay has nothing at this path.")),
    };
    if method != wanted {
        return Err((405, "The relay doesn't take this method here."));
    }
    Ok(log)
}

/// Reads one request within `REQUEST_TIMEOUT` overall; `Ok(None)` when the client closed
/// without sending one. The head is checked before any more of the body is read.
fn read_request(
    stream: &mut TcpStream,
    tokens: &Mutex<HashMap<String, Log>>,
    port: u16,
) -> Result<Option<Request>, Refusal> {
    let mut dialect = Dialect::Chat;
    let no = |status, message, dialect| Refusal {
        status,
        message,
        dialect,
    };
    let bad = |message, dialect| no(400, message, dialect);
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    // Each read may wait only for what's left of the deadline, so a client trickling bytes
    // can't hold a connection slot for longer than that.
    let read = |stream: &mut TcpStream, chunk: &mut [u8]| -> Result<usize, (u16, &'static str)> {
        let slow = (408, "The request took too long.");
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(slow);
        }
        let _ = stream.set_read_timeout(Some(left));
        stream.read(chunk).map_err(|e| match e.kind() {
            ErrorKind::WouldBlock | ErrorKind::TimedOut => slow,
            _ => (400, "The connection failed."),
        })
    };
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 8192];
    let header_end = loop {
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
        if buf.len() >= MAX_HEADER_BYTES {
            return Err(bad("The request headers are too large.", dialect));
        }
        match read(stream, &mut chunk) {
            Ok(0) if buf.is_empty() => return Ok(None),
            Ok(0) => return Err(bad("The request ended early.", dialect)),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) if buf.is_empty() => return Ok(None),
            Err((status, message)) => return Err(no(status, message, dialect)),
        }
    };
    let head = std::str::from_utf8(&buf[..header_end])
        .map_err(|_| bad("Headers aren't UTF-8.", dialect))?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or_default().split(' ');
    let method = first.next().unwrap_or_default().to_string();
    let target = first.next().unwrap_or_default();
    // Claude Code adds `?beta=true`.
    let path = target.split('?').next().unwrap_or_default().to_string();
    if method.is_empty() || !path.starts_with('/') {
        return Err(bad("Malformed request line.", dialect));
    }
    dialect = Dialect::of(&path);
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    let log = check_head(&method, &path, &headers, tokens, port)
        .map_err(|(status, message)| no(status, message, dialect))?;
    let find = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    };
    if find("transfer-encoding").is_some() {
        return Err(no(411, "Send the body with a Content-Length.", dialect));
    }
    let len = match find("content-length") {
        Some(v) => v
            .parse::<usize>()
            .map_err(|_| bad("Bad Content-Length.", dialect))?,
        None => 0,
    };
    if len > MAX_BODY_BYTES {
        return Err(no(413, "The request is over 32 MiB.", dialect));
    }
    let mut body = buf[header_end + 4..].to_vec();
    if body.len() > len {
        return Err(bad("More body than Content-Length.", dialect));
    }
    // Grown as bytes arrive, never reserved from the declared length.
    while body.len() < len {
        match read(stream, &mut chunk).map_err(|(s, m)| no(s, m, dialect))? {
            0 => return Err(bad("The request body ended early.", dialect)),
            n if body.len() + n > len => {
                return Err(bad("More body than Content-Length.", dialect));
            }
            n => body.extend_from_slice(&chunk[..n]),
        }
    }
    Ok(Some(Request { path, body, log }))
}

/// An error in the shape of the API the client speaks.
fn error_body(dialect: Dialect, status: u16, message: &str) -> String {
    let kind = match status {
        401 => "authentication_error",
        403 => "permission_error",
        404 => "not_found_error",
        413 => "request_too_large",
        429 => "rate_limit_error",
        503 => "overloaded_error",
        400..=499 => "invalid_request_error",
        _ => "api_error",
    };
    if dialect == Dialect::Messages {
        json!({"type": "error", "error": {"type": kind, "message": message}}).to_string()
    } else {
        json!({"error": {"message": message, "type": kind, "code": status}}).to_string()
    }
}

fn reply_error(
    stream: &mut TcpStream,
    dialect: Dialect,
    status: u16,
    message: &str,
    retry_after: Option<u64>,
) {
    let body = error_body(dialect, status, message);
    reply_json(stream, status, &body, retry_after);
}

fn reply_json(stream: &mut TcpStream, status: u16, body: &str, retry_after: Option<u64>) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        411 => "Length Required",
        413 => "Payload Too Large",
        429 => "Too Many Requests",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let wait = retry_after
        .map(|s| format!("Retry-After: {s}\r\n"))
        .unwrap_or_default();
    let head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{wait}Connection: close\r\n\r\n",
        body.len()
    );
    // A client that is gone needs no answer.
    if stream.write_all(head.as_bytes()).is_ok() && stream.write_all(body.as_bytes()).is_ok() {
        let _ = stream.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn naming_the_model_leaves_other_parts_alone() {
        let image = json!({"type": "image_url", "image_url": {"url": "data:,"}});
        let mut chat = json!({"messages": [{"role": "system", "content": [
            image, {"type": "text", "text": "You are powered by the model auto."}
        ]}]});
        name_the_model(&mut chat, "auto", "m", "P");
        let parts = chat["messages"][0]["content"].as_array().unwrap();
        assert_eq!(parts[0], image);
        assert_eq!(parts[1]["text"], "You are powered by the model m from P.");
        assert_eq!(parts.len(), 3);
        let mut bare = json!({"messages": [{"role": "user", "content": "hi"}]});
        let before = bare.clone();
        name_the_model(&mut bare, "auto", "m", "P");
        assert_eq!(bare, before);
    }
}
