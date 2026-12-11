//! Continuing an imported chat from the hub (T-010). `send_chat_message` resumes a Claude
//! Code or Antigravity chat through its CLI and streams `chat-event`s to the chat view
//! (`src/chats/api.ts`); `cancel_chat_run` stops it. One run per chat at a time. The
//! chat's id and folder come from the hub's own index (`ChatsState`), never from the UI.
//! `start_chat` and `list_models` (T-011) start a new chat in a folder the owner picked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::ChatsState;
use super::backends::ChatBackend;
use super::hub::{StoredMessage, StoredRole};
use super::model::{ChatSummary, Tool};
use crate::extensions::roots::Roots;
use crate::providers::antigravity::ModelFamily;
use crate::providers::claude_backend::{self, Backend};
use crate::providers::credentials::{CredentialStore, WindowsCredentialStore};
use crate::providers::process::{self, CliCommand, Limits, LineParser};
use crate::providers::{
    ChatTurn, Effort, PermissionMode, Provider, ProviderEvent, RunningTask, TaskRequest, TurnRole,
    antigravity, claude_cli,
};

/// Longest prompt the hub sends (characters); far above anything typed by hand.
const MAX_PROMPT: usize = 200_000;

/// Most characters of earlier turns a Plain chat sends with each message (T-035). The saved
/// chat keeps everything; only what is sent is trimmed, oldest first.
const HISTORY_BUDGET: usize = 60_000;

/// Why an Antigravity app chat can't be continued from the hub.
pub const APP_CHAT: &str = "This chat was started in the Antigravity app. Continue a copy in the hub first, or continue it in Antigravity.";

/// Claude Code's model aliases (always the newest of each) and how the picker names them.
pub const CLAUDE_MODELS: [(&str, &str); 4] = [
    ("fable", "Fable 5.2"),
    ("opus", "Opus 5.5"),
    ("sonnet", "Sonnet 5.5"),
    ("haiku", "Haiku 5.5"),
];

/// Paid API models the picker offers; the same ids the Roster suggests (`src/roster/api.ts`).
pub const ANTHROPIC_API_MODELS: [&str; 4] = [
    "claude-fable-5-2",
    "claude-opus-5-5",
    "claude-sonnet-5-5",
    "claude-haiku-5-5",
];
pub const OPENAI_API_MODELS: [&str; 3] = ["gpt-5.2", "gpt-5.2-mini", "o4-mini"];

/// How a chat on a Local · API model runs (T-033): Claude Code pointed at the model
/// (T-034), or the hub talking to the model's API itself, text only (T-035).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    ClaudeCode,
    Plain,
}

/// One source in the picker's Local · API group. Mirrors `LocalSource` in `api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalSource {
    /// `ollama`, `strata`, `freellm`, `anthropic` or `openai` (the provider ids).
    pub id: String,
    pub label: String,
    /// How it's paid for, shown beside each model: local, free or per token.
    pub hint: String,
    pub models: Vec<ModelFamily>,
    /// Why `models` is empty: the server isn't running, or no key is saved.
    pub note: Option<String>,
    /// The engines this source can run; Claude Code needs an Anthropic-style endpoint.
    pub engines: Vec<Engine>,
    /// Why "Claude Code tools" isn't offered, when it isn't (shown in the Engine picker).
    pub tools_note: Option<String>,
}

/// Runs in flight, by run id, plus the Antigravity model list once read (T-011).
#[derive(Default)]
pub struct ChatRuns {
    runs: Mutex<HashMap<String, Run>>,
    next: AtomicU64,
    agy_models: Mutex<Option<Vec<ModelFamily>>>,
}

/// What the new-chat model picker offers (T-011). Mirrors `ModelCatalog` in `api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalog {
    pub claude: Vec<ModelFamily>,
    pub claude_installed: bool,
    pub antigravity: Vec<ModelFamily>,
    /// Why Antigravity's list is empty (not installed, or `agy models` failed).
    pub antigravity_error: Option<String>,
    /// Ollama, Strata, FreeLLMAPI and the paid APIs, in that order (T-033).
    pub local: Vec<LocalSource>,
}

struct Run {
    tool: Tool,
    chat_id: String,
    cancel: Option<Box<dyn Fn() + Send>>,
    cancel_requested: bool,
}

/// Payload of the `chat-event` Tauri event.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEvent {
    pub run_id: String,
    pub event: ProviderEvent,
}

/// Ids are the tools' own UUIDs; anything else is refused so an id can never be read
/// as a command-line flag.
pub fn valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len())
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Model ids from a source's own list (Ollama `qwen3:8b`, FreeLLMAPI `org/model`); anything
/// else is refused so a model can never be read as a flag (T-034).
pub fn valid_model(model: &str) -> bool {
    (1..=200).contains(&model.len())
        && !model.starts_with('-')
        && model
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_.:/@+".contains(c))
}

/// Builds the CLI run and its parser for one chat. Pure apart from the file checks, so
/// the folder and program rules are testable. A Claude Code chat with a `backend` (started
/// on a Local · API model, T-034) gets that model and source again on every reply.
pub fn plan_run(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    chat: &ChatSummary,
    prompt: &str,
    mode: PermissionMode,
    backend: Option<&ChatBackend>,
    store: &dyn CredentialStore,
) -> Result<(CliCommand, LineParser), String> {
    let folder = chat
        .folder
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    match chat.tool {
        Tool::ClaudeCode => {
            let cwd = folder.ok_or(
                "This chat's folder is gone, and Claude Code can only continue a chat from its own folder.",
            )?;
            let exe = claude_exe.ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            let mut cmd = claude_cli::command(exe, &chat.id, cwd, prompt, mode);
            if let Some(b) = backend {
                let source = Backend::from_source(&b.source)
                    .filter(|_| valid_model(&b.model))
                    .ok_or("This chat's model settings can't be read. Start a new chat.")?;
                cmd.args.extend(["--model".into(), b.model.clone().into()]);
                claude_backend::apply(&mut cmd, source, store, Some(&b.model))?;
            }
            let mut parser = claude_cli::Parser::default();
            Ok((cmd, Box::new(move |l: &str| parser.line(l))))
        }
        Tool::Antigravity => {
            let exe = roots.agy_exe();
            if !exe.is_file() {
                return Err(
                    "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                );
            }
            if !super::can_continue(roots, Tool::Antigravity, &chat.id) {
                return Err(APP_CHAT.into());
            }
            let cwd = folder.unwrap_or_else(|| roots.home.clone());
            let mut parser = antigravity::Parser::default();
            Ok((
                antigravity::command(exe, &chat.id, cwd, prompt, mode),
                Box::new(move |l: &str| parser.line(l)),
            ))
        }
        other => Err(format!(
            "Continuing {} chats from the hub isn't supported.",
            other.label()
        )),
    }
}

/// `claude.exe` on PATH, else the native installer's `~\.local\bin`. A `claude.cmd`
/// (npm install) is the last resort; std runs it through cmd.exe.
pub fn find_claude(home: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let local = home.join(".local").join("bin");
    ["claude.exe", "claude.cmd"].iter().find_map(|name| {
        dirs.iter()
            .chain(std::iter::once(&local))
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    })
}

/// Async so the PATH scan, spawn and thread snapshot stay off the UI thread.
#[tauri::command(async)]
pub fn send_chat_message(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
    prompt: String,
    mode: PermissionMode,
) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
    }
    if !valid_id(&id) {
        return Err("This chat's id isn't one the hub can continue.".into());
    }
    let chat = chats
        .summary(tool, &id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;
    // A Hub chat is the hub's own: no CLI, and the permission mode doesn't apply (T-035).
    if tool == Tool::Hub {
        return reply_hub(&app, &chats, &runs, &id, prompt);
    }

    let claude = (tool == Tool::ClaudeCode)
        .then(|| find_claude(&chats.roots.home))
        .flatten();
    let backend = (tool == Tool::ClaudeCode)
        .then(|| chats.backends.get(&id))
        .flatten();
    let (mut cmd, parser) = plan_run(
        &chats.roots,
        claude,
        &chat,
        &prompt,
        mode,
        backend.as_ref(),
        &WindowsCredentialStore,
    )?;
    if backend.as_ref().is_some_and(|b| b.source == "anthropic") {
        add_budget(&app, &mut cmd);
    }
    launch(
        &app,
        &runs,
        tool,
        id,
        Launch::Reply,
        cli_start(tool, cmd, parser),
    )
}

/// What `launch` starts: a reply in a known chat, or a new chat, with the Local · API
/// model it runs on (T-034) so the chat can be found again with the same model. The Hub
/// kinds (T-035) are Plain chats the hub saves itself.
enum Launch {
    Reply,
    New(Option<ChatBackend>),
    HubNew(HubRun),
    HubReply(HubRun),
}

/// The Hub chat a run belongs to: its saved id and the source and model it runs on.
#[derive(Clone)]
struct HubRun {
    id: String,
    source: String,
    model: String,
}

/// The start step of a CLI run, for `launch`: spawns the process tree.
fn cli_start(
    tool: Tool,
    cmd: CliCommand,
    parser: LineParser,
) -> impl FnOnce() -> Result<RunningTask, String> {
    move || {
        process::start(cmd, parser, Limits::default())
            .map_err(|e| format!("Couldn't start {}: {e}.", tool.label()))
    }
}

/// Real API spend in a chat stops at Settings > Job limits' cost limit, as workers do (T-034).
fn add_budget(app: &AppHandle, cmd: &mut CliCommand) {
    let limit = app
        .state::<crate::store::StoreState>()
        .get_settings()
        .cost_limit_usd;
    if let Some(limit) = limit.filter(|l| *l > 0.0) {
        cmd.args.push("--max-budget-usd".into());
        cmd.args.push(format!("{limit}").into());
    }
}

/// Starts a run through `start`, records it as busy for its chat, and forwards its events as
/// `chat-event`s. `start` runs after the chat is marked busy, so a refused second run has no
/// side effects. For a new chat the index is rescanned before the final event goes out, so
/// the chat view's history reload and the sidebar both find the chat. A Hub run (T-035) also
/// announces its chat with a `Started` event, keeps the reply text, saves it on the run's
/// last event and records its usage.
fn launch(
    app: &AppHandle,
    runs: &ChatRuns,
    tool: Tool,
    chat_id: String,
    kind: Launch,
    start: impl FnOnce() -> Result<RunningTask, String>,
) -> Result<String, String> {
    let (new_chat, backend, hub) = match kind {
        Launch::Reply => (false, None, None),
        Launch::New(b) => (true, b, None),
        Launch::HubNew(h) => (true, None, Some(h)),
        Launch::HubReply(h) => (false, None, Some(h)),
    };
    // A reply on Strata keeps the model the hub started from its idle stop (T-038).
    let on_strata = hub.as_ref().is_some_and(|h| h.source == "strata")
        || backend.as_ref().is_some_and(|b| b.source == "strata")
        || (!new_chat
            && hub.is_none()
            && app
                .state::<ChatsState>()
                .backends
                .get(&chat_id)
                .is_some_and(|b| b.source == "strata"));
    let run_id = {
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if !new_chat && map.values().any(|r| r.tool == tool && r.chat_id == chat_id) {
            return Err("This chat is still replying. Stop it or wait for it to finish.".into());
        }
        let run_id = format!("run-{}", runs.next.fetch_add(1, Ordering::SeqCst) + 1);
        map.insert(
            run_id.clone(),
            Run {
                tool,
                chat_id,
                cancel: None,
                cancel_requested: false,
            },
        );
        run_id
    };

    let task = match start() {
        Ok(task) => task,
        Err(e) => {
            runs.runs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&run_id);
            return Err(e);
        }
    };
    let (events, cancel) = task.into_parts();
    {
        let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = map.get_mut(&run_id) {
            if r.cancel_requested {
                cancel();
            } else {
                r.cancel = Some(cancel);
            }
        }
    }

    let app = app.clone();
    let forward_id = run_id.clone();
    std::thread::spawn(move || {
        // Held for the whole run, so the idle stop never ends a model mid-reply (T-038).
        let _strata_use =
            on_strata.then(|| crate::providers::strata_runtime::StrataUse::new(app.clone()));
        let free = || {
            app.state::<ChatRuns>()
                .runs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&forward_id);
        };
        // A Hub chat is rescanned after every run, new or reply, as its file just changed.
        let mut created_id: Option<String> = hub.as_ref().map(|h| h.id.clone());
        let mut held_terminal: Option<ProviderEvent> = None;
        let mut reply = String::new();
        // The running usage totals a Hub run's provider has reported so far.
        let mut seen = crate::providers::Usage {
            input_tokens: 0,
            output_tokens: 0,
            cache_read_tokens: 0,
        };
        // A Hub run says which chat it is before anything else; the provider's own
        // `Started` (no chat id) is dropped.
        let announce = hub.as_ref().map(|h| ProviderEvent::Started {
            model: h.model.clone(),
            session_id: h.id.clone(),
        });
        let events = announce.into_iter().chain(
            events
                .into_iter()
                .filter(|e| hub.is_none() || !matches!(e, ProviderEvent::Started { .. })),
        );
        for event in events {
            if let ProviderEvent::Started { session_id, .. } = &event
                && new_chat
                && !session_id.is_empty()
            {
                created_id = Some(session_id.clone());
                // Recorded before the chat is listed, so its first sidebar row has the tag.
                if let Some(b) = &backend
                    && let Err(e) = app
                        .state::<ChatsState>()
                        .backends
                        .set(session_id, b.clone())
                {
                    eprintln!("central-hub: couldn't save a chat's model ({e})");
                }
                if let Some(r) = app
                    .state::<ChatRuns>()
                    .runs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get_mut(&forward_id)
                {
                    r.chat_id = session_id.clone();
                }
            }
            if let Some(h) = &hub {
                match &event {
                    ProviderEvent::TextDelta { text } => reply.push_str(text),
                    // Providers report running totals: record only what's new since the last.
                    ProviderEvent::Usage(u) => {
                        let delta = crate::providers::Usage {
                            input_tokens: u.input_tokens.saturating_sub(seen.input_tokens),
                            output_tokens: u.output_tokens.saturating_sub(seen.output_tokens),
                            cache_read_tokens: u
                                .cache_read_tokens
                                .saturating_sub(seen.cache_read_tokens),
                        };
                        seen = *u;
                        if delta.input_tokens + delta.output_tokens + delta.cache_read_tokens > 0 {
                            record_chat_usage(&app, h, delta);
                        }
                    }
                    _ => {}
                }
            }
            // Free the chat as soon as its reply ends, so a quick follow-up isn't refused
            // while the CLI spends its grace period exiting (that tree is still closed).
            let terminal = event.is_terminal();
            if terminal {
                // The reply (or what the owner saw of it) is saved before the chat is listed.
                if let Some(h) = &hub {
                    let text = match &event {
                        ProviderEvent::Done { response } if !response.trim().is_empty() => {
                            response.as_str()
                        }
                        _ => reply.as_str(),
                    };
                    if let Err(e) =
                        app.state::<ChatsState>()
                            .hub
                            .append(&h.id, StoredRole::Assistant, text)
                    {
                        eprintln!("central-hub: couldn't save a Hub chat's reply ({e})");
                    }
                }
                free();
                if let Some(id) = &created_id {
                    let chats = app.state::<ChatsState>();
                    chats.list();
                    if matches!(event, ProviderEvent::Done { .. })
                        && chats.summary(tool, id).is_none()
                    {
                        held_terminal = Some(event);
                        continue;
                    }
                }
            }
            let _ = app.emit(
                "chat-event",
                ChatEvent {
                    run_id: forward_id.clone(),
                    event,
                },
            );
            if terminal && created_id.is_some() {
                let _ = app.emit("chats-changed", ());
            }
        }
        // The stream closed: the process tree is gone (process::start ends the job).
        free();
        if let Some(event) = held_terminal {
            app.state::<ChatsState>().list();
            let _ = app.emit(
                "chat-event",
                ChatEvent {
                    run_id: forward_id.clone(),
                    event,
                },
            );
            let _ = app.emit("chats-changed", ());
        }
    });
    Ok(run_id)
}

/// Records one usage delta of a Hub run in the ledger so Usage shows chat spend (T-035). The
/// cost is set only for API-billed sources, as for workers; there's no job id.
fn record_chat_usage(app: &AppHandle, hub: &HubRun, delta: crate::providers::Usage) {
    use crate::usage::{UsageEntry, now_ms, pricing};
    let billing = pricing::billing_for(&hub.source);
    let cost = (billing == crate::usage::model::BillingKind::ApiBilled)
        .then(|| pricing::api_cost_usd(&hub.model, delta));
    let entry =
        UsageEntry::from_provider_usage(now_ms(), &hub.source, &hub.model, billing, delta, cost);
    if let Err(e) = app.state::<crate::usage::UsageState>().record(&entry) {
        eprintln!("central-hub: couldn't record a chat's usage ({e})");
    }
}

/// The provider that answers a Plain chat on `source` (T-035). The sources are the picker's;
/// keys are read by the providers from `store` at send time. Strata's address comes from
/// `strata connect`, falling back to its default. Called by `start_chat` and `reply_hub`.
fn plain_provider(
    source: &str,
    store: Arc<dyn CredentialStore>,
) -> Result<Box<dyn Provider>, String> {
    use crate::providers::openai::{OpenAiApiMode, OpenAiConfig, OpenAiProvider};
    use crate::providers::{anthropic_api, freellm, ollama, strata};
    Ok(match source {
        "ollama" => Box::new(ollama::OllamaProvider::default()),
        "freellm" => Box::new(freellm::FreeLlmProvider::new(store)),
        "strata" => {
            let base = strata::find_strata()
                .and_then(|bin| {
                    strata::read_connect(
                        &bin,
                        strata::StrataHarness::ClaudeCode,
                        std::time::Duration::from_secs(15),
                    )
                    .ok()
                })
                .map(|c| c.base_url)
                .unwrap_or_else(|| strata::DEFAULT_BASE_URL.to_string());
            Box::new(strata::StrataProvider::new(
                format!("{}/v1", base.trim_end_matches('/')),
                OpenAiApiMode::ChatCompletions,
            ))
        }
        "anthropic" => Box::new(anthropic_api::AnthropicApiProvider::new(store)),
        "openai" => Box::new(OpenAiProvider::with_config(
            store,
            OpenAiConfig {
                api_mode: OpenAiApiMode::ChatCompletions,
                ..OpenAiConfig::default()
            },
        )),
        _ => return Err("Pick a model from the list.".into()),
    })
}

/// The newest turns of a saved chat whose texts add up to at most `budget` characters, oldest
/// dropped first (T-035). The newest turn is always kept (its end, if it alone is over the
/// budget), so one long answer never wipes the whole context. Turns of the same role in a
/// row (a reply that failed) are joined, and a leading assistant turn is dropped, as some
/// APIs need turns to alternate starting with the owner. Called by `reply_hub`; the stored
/// chat is never trimmed.
fn trim_history(messages: &[StoredMessage], budget: usize) -> Vec<ChatTurn> {
    let role = |r: StoredRole| match r {
        StoredRole::User => TurnRole::User,
        StoredRole::Assistant => TurnRole::Assistant,
    };
    let mut used = 0;
    let mut kept: Vec<ChatTurn> = Vec::new();
    for m in messages.iter().rev() {
        let len = m.text.chars().count();
        if used + len > budget {
            if kept.is_empty() {
                let skip = len - budget;
                kept.push(ChatTurn {
                    role: role(m.role),
                    text: m.text.chars().skip(skip).collect(),
                });
            }
            break;
        }
        used += len;
        kept.push(ChatTurn {
            role: role(m.role),
            text: m.text.clone(),
        });
    }
    kept.reverse();
    let mut joined: Vec<ChatTurn> = Vec::with_capacity(kept.len());
    for t in kept {
        match joined.last_mut() {
            Some(prev) if prev.role == t.role => {
                prev.text.push_str("\n\n");
                prev.text.push_str(&t.text);
            }
            _ => joined.push(t),
        }
    }
    if joined
        .first()
        .is_some_and(|t| t.role == TurnRole::Assistant)
    {
        joined.remove(0);
    }
    joined
}

/// The request for a Hub reply: an unanswered owner turn left by a failed reply is folded
/// into this prompt, so the model sees one owner message, as the APIs expect. Called by
/// `reply_hub`.
fn hub_request(mut history: Vec<ChatTurn>, prompt: String, model: String) -> TaskRequest {
    let prompt = match history.last() {
        Some(t) if t.role == TurnRole::User => {
            let earlier = history.pop().map(|t| t.text).unwrap_or_default();
            format!("{earlier}\n\n{prompt}")
        }
        _ => prompt,
    };
    TaskRequest {
        prompt,
        model,
        history,
    }
}

/// A reply in a Hub chat (T-035): the owner's message is saved to the chat file first, so it
/// survives a crash, then the chat's model answers with the (trimmed) earlier turns.
fn reply_hub(
    app: &AppHandle,
    chats: &ChatsState,
    runs: &ChatRuns,
    id: &str,
    prompt: String,
) -> Result<String, String> {
    let stored = chats.hub.load(id)?;
    if !valid_model(&stored.model) {
        return Err("This chat's model settings can't be read. Start a new chat.".into());
    }
    let provider = plain_provider(&stored.source, Arc::new(WindowsCredentialStore))?;
    let hub = HubRun {
        id: id.to_string(),
        source: stored.source,
        model: stored.model,
    };
    let model = hub.model.clone();
    launch(
        app,
        runs,
        Tool::Hub,
        id.to_string(),
        Launch::HubReply(hub),
        || {
            let chat = chats.hub.append(id, StoredRole::User, &prompt)?;
            let earlier = &chat.messages[..chat.messages.len().saturating_sub(1)];
            Ok(provider.start(hub_request(
                trim_history(earlier, HISTORY_BUDGET),
                prompt,
                model,
            )))
        },
    )
}

/// Reads `agy models` once (about 3 s, it asks Antigravity's servers) and keeps the result.
fn agy_models(roots: &Roots, runs: &ChatRuns) -> Result<Vec<ModelFamily>, String> {
    if let Some(m) = runs
        .agy_models
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
    {
        return Ok(m.clone());
    }
    let exe = roots.agy_exe();
    if !exe.is_file() {
        return Err("The Antigravity CLI isn't installed.".into());
    }
    let cmd = CliCommand {
        program: exe,
        args: vec!["models".into()],
        cwd: roots.home.clone(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    // Each line comes back as a text event; the run ends without a result, which is fine.
    let parser: LineParser = Box::new(|l: &str| {
        vec![ProviderEvent::TextDelta {
            text: l.to_string(),
        }]
    });
    let limits = Limits {
        idle: std::time::Duration::from_secs(60),
        grace: std::time::Duration::from_secs(5),
        raw_lines: false,
    };
    let task = process::start(cmd, parser, limits)
        .map_err(|e| format!("Couldn't run agy models: {e}."))?;
    let mut text = String::new();
    let mut failed: Option<String> = None;
    for e in task.events.iter() {
        match e {
            ProviderEvent::TextDelta { text: t } => {
                text.push_str(&t);
                text.push('\n');
            }
            ProviderEvent::Failed { error } => failed = Some(error),
            _ => {}
        }
    }
    let models = antigravity::parse_models(&text);
    if models.is_empty() {
        if let Some(err) = failed.filter(|e| !e.contains("exit code 0")) {
            return Err(format!("Antigravity couldn't list models: {err}"));
        }
        return Err(
            "Antigravity didn't list any models. Check that you're signed in to it.".into(),
        );
    }
    *runs.agy_models.lock().unwrap_or_else(|e| e.into_inner()) = Some(models.clone());
    Ok(models)
}

/// The models the new-chat picker offers. Antigravity's come from its CLI.
#[tauri::command(async)]
pub fn list_models(chats: State<'_, ChatsState>, runs: State<'_, ChatRuns>) -> ModelCatalog {
    let claude = CLAUDE_MODELS
        .iter()
        .map(|(id, label)| ModelFamily {
            id: id.to_string(),
            label: label.to_string(),
            efforts: Effort::ALL.to_vec(),
        })
        .collect();
    let (antigravity, antigravity_error) = match agy_models(&chats.roots, &runs) {
        Ok(m) => (m, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    ModelCatalog {
        claude,
        claude_installed: find_claude(&chats.roots.home).is_some(),
        antigravity,
        antigravity_error,
        local: current_local_sources(&chats.roots),
    }
}

/// The Local · API sources right now: short probes of the local servers (500 ms each) and
/// whether API keys are saved; never a paid call. Used by `list_models` and `start_chat`.
fn current_local_sources(roots: &Roots) -> Vec<LocalSource> {
    let statuses = crate::providers::provider_statuses_with(
        &WindowsCredentialStore,
        Some(roots),
        crate::providers::ollama::DEFAULT_BASE_URL,
        crate::providers::strata::find_strata().as_deref(),
        crate::providers::strata::DEFAULT_BASE_URL,
        crate::providers::freellm::DEFAULT_BASE_URL,
    );
    local_sources(&statuses)
}

/// Builds the picker's Local · API sources from the provider statuses (T-033). Pure, so the
/// notes and engine rules are testable. Called by `list_models`.
pub fn local_sources(statuses: &[crate::providers::ProviderStatus]) -> Vec<LocalSource> {
    let find = |id: &str| statuses.iter().find(|s| s.id == id);
    let family = |id: &str| ModelFamily {
        id: id.to_string(),
        label: id.to_string(),
        efforts: Vec::new(),
    };
    let both = vec![Engine::ClaudeCode, Engine::Plain];
    let local = |id: &str, label: &str, hint: &str, down: String| {
        let status = find(id);
        let models: Vec<ModelFamily> = status
            .filter(|s| s.available)
            .map(|s| s.models.iter().map(|m| family(m)).collect())
            .unwrap_or_default();
        let note = if !status.is_some_and(|s| s.available) {
            Some(down)
        } else if models.is_empty() {
            Some(format!("{label} has no models yet."))
        } else {
            None
        };
        LocalSource {
            id: id.into(),
            label: label.into(),
            hint: hint.into(),
            models,
            note,
            engines: both.clone(),
            tools_note: None,
        }
    };
    let paid = |id: &str, label: &str, list: &[&str], engines: Vec<Engine>| {
        let keyed = find(id).is_some_and(|s| s.configured);
        LocalSource {
            id: id.into(),
            label: label.into(),
            hint: "per token".into(),
            models: if keyed {
                list.iter().map(|m| family(m)).collect()
            } else {
                Vec::new()
            },
            note: (!keyed).then(|| "No key saved. Add one in Settings > Providers.".into()),
            tools_note: (!engines.contains(&Engine::ClaudeCode))
                .then(|| "Claude Code can't use OpenAI's API.".into()),
            engines,
        }
    };
    // Ollama's chat templates (Qwen's) refuse Claude Code's requests as sent: they need the
    // reshaping relay of T-040 first, so Ollama is Plain chat only until then.
    let mut ollama = local("ollama", "Ollama", "local", "Ollama isn't running.".into());
    ollama.engines = vec![Engine::Plain];
    ollama.tools_note = Some("Coming soon for Ollama models.".into());
    vec![
        ollama,
        local(
            "strata",
            "Strata",
            "local",
            if find("strata").is_some_and(|s| s.configured) {
                "Strata isn't serving a model. Start one in Strata.".into()
            } else {
                "Strata isn't installed.".into()
            },
        ),
        local(
            "freellm",
            "FreeLLMAPI",
            "free",
            // Up but refusing the hub reads as such, not as "not running".
            if find("freellm").and_then(|s| s.detail.as_deref())
                == Some(crate::providers::freellm::NEEDS_TOKEN)
            {
                "It's running but refused the hub. Add its access token in Settings > Providers."
                    .into()
            } else {
                format!(
                    "FreeLLMAPI isn't running at {}.",
                    crate::providers::freellm::DEFAULT_BASE_URL.trim_start_matches("http://")
                )
            },
        ),
        paid(
            "anthropic",
            "Anthropic API",
            &ANTHROPIC_API_MODELS,
            both.clone(),
        ),
        // Claude Code can't speak OpenAI's API, so OpenAI models are plain chat only.
        paid(
            "openai",
            "OpenAI API",
            &OPENAI_API_MODELS,
            vec![Engine::Plain],
        ),
    ]
}

/// Builds the run for a new chat. When a folder is given, it must be an existing absolute
/// directory; when `None`, it runs in the user's home folder for general questions. The model
/// must be one the picker offered, so it can't be read as a flag.
#[allow(clippy::too_many_arguments)]
pub fn plan_new(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    agy: &[ModelFamily],
    tool: Tool,
    model: &str,
    effort: Option<Effort>,
    folder: Option<&str>,
    prompt: &str,
    mode: PermissionMode,
) -> Result<(CliCommand, LineParser), String> {
    let cwd = chat_cwd(roots, folder)?;
    match tool {
        Tool::ClaudeCode => {
            if !CLAUDE_MODELS.iter().any(|(id, _)| *id == model) {
                return Err("Pick a Claude Code model from the list.".into());
            }
            let exe = claude_exe.ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            let mut parser = claude_cli::Parser::default();
            Ok((
                claude_cli::new_command(exe, cwd, prompt, mode, model, effort),
                Box::new(move |l: &str| parser.line(l)),
            ))
        }
        Tool::Antigravity => {
            let family = agy
                .iter()
                .find(|f| f.id == model)
                .ok_or("Pick an Antigravity model from the list.")?;
            let id = family
                .model_id(effort)
                .ok_or("Pick a thinking level this model offers.")?;
            let mut parser = antigravity::Parser::default();
            Ok((
                antigravity::new_command(roots.agy_exe(), &id, cwd, prompt, mode),
                Box::new(move |l: &str| parser.line(l)),
            ))
        }
        other => Err(format!(
            "Starting {} chats from the hub isn't supported yet.",
            other.label()
        )),
    }
}

/// A new chat's folder: an existing absolute directory, or the home folder when none.
fn chat_cwd(roots: &Roots, folder: Option<&str>) -> Result<PathBuf, String> {
    match folder.map(str::trim).filter(|s| !s.is_empty()) {
        Some(f) => {
            let p = PathBuf::from(f);
            if !p.is_absolute() || !p.is_dir() {
                return Err("Pick a folder that exists for this chat.".into());
            }
            Ok(p)
        }
        None => Ok(roots.home.clone()),
    }
}

/// Checks that a new Local · API chat's source, model and engine are ones the picker offers
/// now (`sources` is a fresh `local_sources`), so nothing from the UI is trusted. Called by
/// `plan_new_local` and `plan_new_plain`.
fn check_local(
    sources: &[LocalSource],
    source: &str,
    model: &str,
    engine: Engine,
) -> Result<(), String> {
    let s = sources
        .iter()
        .find(|s| s.id == source)
        .ok_or("Pick a model from the list.")?;
    if !s.models.iter().any(|m| m.id == model) || !valid_model(model) {
        return Err(match &s.note {
            Some(note) => format!("{}: {note}", s.label),
            None => format!(
                "{} doesn't list {model} any more. Pick another model.",
                s.label
            ),
        });
    }
    if !s.engines.contains(&engine) {
        return Err(format!("{} can't run this engine.", s.label));
    }
    Ok(())
}

/// Checks a new Plain chat (T-035) and returns the folder to save with it: the picked
/// folder if it exists, `None` when none was given (the chat is listed as loose). Plain chats
/// run no tools, so the folder is only where the chat is filed.
pub fn plan_new_plain(
    roots: &Roots,
    sources: &[LocalSource],
    source: &str,
    model: &str,
    folder: Option<&str>,
) -> Result<Option<String>, String> {
    check_local(sources, source, model, Engine::Plain)?;
    let has_folder = folder.is_some_and(|f| !f.trim().is_empty());
    let cwd = chat_cwd(roots, folder)?;
    Ok(has_folder.then(|| cwd.to_string_lossy().into_owned()))
}

/// Builds a new chat on a Local · API model (T-034): Claude Code pointed at the source.
/// Plain chats (T-035) go through `plan_new_plain` instead.
#[allow(clippy::too_many_arguments)]
pub fn plan_new_local(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    sources: &[LocalSource],
    source: &str,
    model: &str,
    engine: Engine,
    folder: Option<&str>,
    prompt: &str,
    mode: PermissionMode,
    store: &dyn CredentialStore,
) -> Result<(CliCommand, LineParser, ChatBackend), String> {
    let cwd = chat_cwd(roots, folder)?;
    check_local(sources, source, model, engine)?;
    if engine == Engine::Plain {
        return Err("Plain chat doesn't run through Claude Code.".into());
    }
    let backend = Backend::from_source(source).ok_or("Pick a model from the list.")?;
    let exe = claude_exe
        .ok_or("Claude Code isn't installed where the hub can find it (claude.exe on PATH).")?;
    let mut cmd = claude_cli::new_command(exe, cwd, prompt, mode, model, None);
    claude_backend::apply(&mut cmd, backend, store, Some(model))?;
    let mut parser = claude_cli::Parser::default();
    Ok((
        cmd,
        Box::new(move |l: &str| parser.line(l)),
        ChatBackend {
            source: source.to_string(),
            model: model.to_string(),
        },
    ))
}

/// Starts a new chat in the tool's own CLI (T-011); returns the run id. The chat's id
/// arrives in the run's `started` event.
#[tauri::command(async)]
#[allow(clippy::too_many_arguments)]
pub fn start_chat(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    model: String,
    effort: Option<Effort>,
    folder: Option<String>,
    prompt: String,
    mode: PermissionMode,
    source: Option<String>,
    engine: Option<Engine>,
) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
    }
    // A Local · API model (T-034): checked against what the sources list right now.
    if let Some(source) = source {
        if engine == Some(Engine::Plain) {
            return start_plain_chat(
                &app,
                &chats,
                &runs,
                &source,
                &model,
                folder.as_deref(),
                prompt,
            );
        }
        let (mut cmd, parser, backend) = plan_new_local(
            &chats.roots,
            find_claude(&chats.roots.home),
            &current_local_sources(&chats.roots),
            &source,
            &model,
            engine.unwrap_or(Engine::ClaudeCode),
            folder.as_deref(),
            &prompt,
            mode,
            &WindowsCredentialStore,
        )?;
        if backend.source == "anthropic" {
            add_budget(&app, &mut cmd);
        }
        return launch(
            &app,
            &runs,
            Tool::ClaudeCode,
            String::new(),
            Launch::New(Some(backend)),
            cli_start(Tool::ClaudeCode, cmd, parser),
        );
    }
    let agy = if tool == Tool::Antigravity {
        agy_models(&chats.roots, &runs)?
    } else {
        Vec::new()
    };
    let claude = (tool == Tool::ClaudeCode)
        .then(|| find_claude(&chats.roots.home))
        .flatten();
    let (cmd, parser) = plan_new(
        &chats.roots,
        claude,
        &agy,
        tool,
        &model,
        effort,
        folder.as_deref(),
        &prompt,
        mode,
    )?;
    launch(
        &app,
        &runs,
        tool,
        String::new(),
        Launch::New(None),
        cli_start(tool, cmd, parser),
    )
}

/// Starts a new Plain chat (T-035): checks the source, model and engine against what the
/// sources list now, saves the chat with the owner's first message, and starts the model.
/// The chat's `Started` event carries its Hub id, which the chat view adopts.
fn start_plain_chat(
    app: &AppHandle,
    chats: &ChatsState,
    runs: &ChatRuns,
    source: &str,
    model: &str,
    folder: Option<&str>,
    prompt: String,
) -> Result<String, String> {
    let folder = plan_new_plain(
        &chats.roots,
        &current_local_sources(&chats.roots),
        source,
        model,
        folder,
    )?;
    let provider = plain_provider(source, Arc::new(WindowsCredentialStore))?;
    let chat = chats.hub.create(folder, source, model, &prompt)?;
    let hub = HubRun {
        id: chat.id.clone(),
        source: source.to_string(),
        model: model.to_string(),
    };
    let model = model.to_string();
    launch(app, runs, Tool::Hub, chat.id, Launch::HubNew(hub), || {
        Ok(provider.start(TaskRequest {
            prompt,
            model,
            history: Vec::new(),
        }))
    })
}

/// Stops a run and everything it started. A run that already ended is not an error.
#[tauri::command(async)]
pub fn cancel_chat_run(runs: State<'_, ChatRuns>, run_id: String) {
    let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(run) = map.get_mut(&run_id) {
        if let Some(cancel) = &run.cancel {
            cancel();
        } else {
            run.cancel_requested = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::credentials::MemoryCredentialStore;

    /// `plan_run` for a chat with no Local · API model (shadows the glob import).
    fn plan_run(
        roots: &Roots,
        claude_exe: Option<PathBuf>,
        chat: &ChatSummary,
        prompt: &str,
        mode: PermissionMode,
    ) -> Result<(CliCommand, LineParser), String> {
        super::plan_run(
            roots,
            claude_exe,
            chat,
            prompt,
            mode,
            None,
            &MemoryCredentialStore::new(),
        )
    }

    fn ollama_source() -> LocalSource {
        LocalSource {
            id: "ollama".into(),
            label: "Ollama".into(),
            hint: "local".into(),
            models: vec![ModelFamily {
                id: "qwen38-27b-64k:latest".into(),
                label: "qwen38-27b-64k:latest".into(),
                efforts: Vec::new(),
            }],
            note: None,
            engines: vec![Engine::ClaudeCode, Engine::Plain],
            tools_note: None,
        }
    }

    #[test]
    fn local_chats_check_source_model_and_engine() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let exe = Some(PathBuf::from("claude.exe"));
        let store = MemoryCredentialStore::new();
        let sources = vec![ollama_source()];
        let plan = |source: &str, model: &str, engine| {
            plan_new_local(
                &roots,
                exe.clone(),
                &sources,
                source,
                model,
                engine,
                None,
                "hi",
                PermissionMode::AcceptEdits,
                &store,
            )
        };
        let err =
            |r: Result<(CliCommand, LineParser, ChatBackend), String>| r.err().unwrap_or_default();
        assert!(err(plan("openai", "gpt-5.2", Engine::ClaudeCode)).contains("Pick a model"));
        assert!(
            err(plan(
                "ollama",
                "--dangerously-skip-permissions",
                Engine::ClaudeCode
            ))
            .contains("doesn't list")
        );
        assert!(err(plan("ollama", "qwen38-27b-64k:latest", Engine::Plain)).contains("Plain chat"));
        let (cmd, _, backend) =
            plan("ollama", "qwen38-27b-64k:latest", Engine::ClaudeCode).unwrap();
        assert_eq!(backend.model, "qwen38-27b-64k:latest");
        assert!(
            cmd.args
                .windows(2)
                .any(|w| w[0] == "--model" && w[1] == "qwen38-27b-64k:latest")
        );
        assert!(
            cmd.env
                .iter()
                .any(|(k, v)| k == "ANTHROPIC_BASE_URL" && v.contains("11434"))
        );
        assert!(cmd.env_remove.contains(&"ANTHROPIC_API_KEY"));
        // A source that's down says why.
        let mut down = ollama_source();
        down.models.clear();
        down.note = Some("Ollama isn't running.".into());
        let r = plan_new_local(
            &roots,
            exe.clone(),
            &[down],
            "ollama",
            "qwen38-27b-64k:latest",
            Engine::ClaudeCode,
            None,
            "hi",
            PermissionMode::AcceptEdits,
            &store,
        );
        assert_eq!(err(r), "Ollama: Ollama isn't running.");
    }

    #[test]
    fn a_local_chat_resumes_on_the_same_model() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let c = chat(Tool::ClaudeCode, Some(home.path()));
        let b = ChatBackend {
            source: "ollama".into(),
            model: "qwen38-27b-64k:latest".into(),
        };
        let store = MemoryCredentialStore::new();
        let run = |b: Option<&ChatBackend>| {
            super::plan_run(
                &roots,
                Some(PathBuf::from("claude.exe")),
                &c,
                "hi",
                PermissionMode::AcceptEdits,
                b,
                &store,
            )
            .map(|(cmd, _)| cmd)
        };
        let cmd = run(Some(&b)).unwrap();
        assert!(cmd.args.iter().any(|a| a == "--resume"));
        assert!(
            cmd.args
                .windows(2)
                .any(|w| w[0] == "--model" && w[1] == "qwen38-27b-64k:latest")
        );
        assert!(
            cmd.env
                .iter()
                .any(|(k, _)| k == "ANTHROPIC_SMALL_FAST_MODEL")
        );
        let plain = run(None).unwrap();
        assert!(plain.env.is_empty() && !plain.args.iter().any(|a| a == "--model"));
        let bad = ChatBackend {
            source: "ollama".into(),
            model: "-p".into(),
        };
        assert!(
            run(Some(&bad)).is_err(),
            "a model that looks like a flag is refused"
        );
    }

    #[test]
    fn new_chats_check_folder_and_model() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let dir = home.path().display().to_string();
        let exe = Some(PathBuf::from("claude.exe"));
        let mode = PermissionMode::default();
        let agy = vec![ModelFamily {
            id: "gemini-4-neon".into(),
            label: "Gemini 4 Neon".into(),
            efforts: vec![Effort::Low, Effort::High],
        }];
        let plan = |tool, model: &str, effort, folder: Option<&str>| {
            plan_new(
                &roots,
                exe.clone(),
                &agy,
                tool,
                model,
                effort,
                folder,
                "hi",
                mode,
            )
            .map(|(c, _)| c)
        };
        let err = |r: Result<CliCommand, String>| r.err().unwrap_or_default();
        assert!(err(plan(Tool::ClaudeCode, "opus", None, Some("relative"))).contains("folder"));
        let gone = format!("{dir}\\gone");
        assert!(err(plan(Tool::ClaudeCode, "opus", None, Some(&gone))).contains("folder"));
        assert!(
            err(plan(
                Tool::ClaudeCode,
                "--dangerously-skip-permissions",
                None,
                Some(&dir)
            ))
            .contains("model")
        );
        let c = plan(Tool::ClaudeCode, "sonnet", Some(Effort::Max), Some(&dir)).unwrap();
        assert_eq!(c.cwd, home.path());
        assert!(c.args.iter().any(|a| a == "sonnet") && c.args.iter().any(|a| a == "max"));
        let c_no_folder = plan(Tool::ClaudeCode, "sonnet", None, None).unwrap();
        assert_eq!(c_no_folder.cwd, home.path());
        assert!(
            err(plan(
                Tool::Antigravity,
                "gemini-4-neon",
                Some(Effort::Max),
                Some(&dir)
            ))
            .contains("thinking level")
        );
        assert!(
            err(plan(
                Tool::Antigravity,
                "gemini-9",
                Some(Effort::Low),
                Some(&dir)
            ))
            .contains("model")
        );
        let a = plan(
            Tool::Antigravity,
            "gemini-4-neon",
            Some(Effort::High),
            Some(&dir),
        )
        .unwrap();
        assert_eq!(a.args[0], "--model=gemini-4-neon-high");
        let a_no_folder =
            plan(Tool::Antigravity, "gemini-4-neon", Some(Effort::Low), None).unwrap();
        assert_eq!(a_no_folder.cwd, home.path());
        assert!(plan(Tool::Codex, "x", None, Some(&dir)).is_err());
    }

    #[test]
    fn local_sources_list_running_servers_and_keyed_apis_only() {
        use crate::providers::{ProviderKind, ProviderStatus};
        let status =
            |id: &str, available: bool, configured: bool, models: &[&str]| ProviderStatus {
                id: id.into(),
                label: id.into(),
                kind: ProviderKind::Local,
                available,
                configured,
                masked_key: None,
                detail: None,
                models: models.iter().map(|m| m.to_string()).collect(),
            };
        let statuses = vec![
            status("ollama", true, true, &["qwen38-27b-64k", "llama3.1:8b"]),
            status("strata", false, true, &[]),
            status("freellm", true, true, &[]),
            status("anthropic", true, true, &[]),
            status("openai", false, false, &[]),
        ];
        let s = local_sources(&statuses);
        let ids: Vec<&str> = s.iter().map(|x| x.id.as_str()).collect();
        assert_eq!(ids, ["ollama", "strata", "freellm", "anthropic", "openai"]);
        assert_eq!(s[0].models.len(), 2);
        assert!(s[0].note.is_none() && s[0].models[0].efforts.is_empty());
        assert_eq!(
            s[1].note.as_deref(),
            Some("Strata isn't serving a model. Start one in Strata.")
        );
        assert_eq!(s[2].note.as_deref(), Some("FreeLLMAPI has no models yet."));
        assert_eq!(s[3].models.len(), ANTHROPIC_API_MODELS.len());
        assert!(s[4].models.is_empty() && s[4].note.as_deref().unwrap().contains("No key"));
        assert_eq!(
            s[4].engines,
            [Engine::Plain],
            "OpenAI can't run Claude Code"
        );
        assert_eq!(
            s[0].engines,
            [Engine::Plain],
            "Ollama waits for the T-040 relay"
        );
        assert!(s[0].tools_note.is_some() && s[4].tools_note.is_some());
        assert_eq!(s[1].engines, [Engine::ClaudeCode, Engine::Plain]);
        assert!(s[1].tools_note.is_none());
        // No status at all (the probe failed) reads as not installed / not running.
        let mut refused = statuses.clone();
        refused[2] = status("freellm", false, false, &[]);
        refused[2].detail = Some(crate::providers::freellm::NEEDS_TOKEN.into());
        assert!(
            local_sources(&refused)[2]
                .note
                .as_deref()
                .unwrap()
                .contains("access token")
        );
        let none = local_sources(&[]);
        assert_eq!(none[0].note.as_deref(), Some("Ollama isn't running."));
        assert_eq!(none[1].note.as_deref(), Some("Strata isn't installed."));
    }

    fn chat(tool: Tool, folder: Option<&Path>) -> ChatSummary {
        ChatSummary {
            tool,
            id: "0b5a-11".into(),
            title: "t".into(),
            folder: folder.map(|f| f.display().to_string()),
            updated_ms: 0,
        }
    }

    #[test]
    fn ids_that_could_be_flags_are_refused() {
        assert!(valid_id("514b165e-f40b-4605-974b-fb5e9f033001"));
        for bad in [
            "",
            "-p",
            "--resume",
            "a b",
            "a;b",
            "a\"b",
            "..\\x",
            &"a".repeat(101),
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    fn stored(role: StoredRole, text: &str) -> StoredMessage {
        StoredMessage {
            role,
            text: text.into(),
        }
    }

    #[test]
    fn history_keeps_the_newest_turns_within_the_budget() {
        let chat = [
            stored(StoredRole::User, "aaaa"),
            stored(StoredRole::Assistant, "bbbb"),
            stored(StoredRole::User, "cccc"),
            stored(StoredRole::Assistant, "dddd"),
        ];
        let texts = |h: Vec<ChatTurn>| -> Vec<String> { h.into_iter().map(|t| t.text).collect() };
        assert_eq!(
            texts(trim_history(&chat, 100)),
            ["aaaa", "bbbb", "cccc", "dddd"]
        );
        // 12 characters fit the newest three; the leading assistant turn is then dropped.
        assert_eq!(texts(trim_history(&chat, 12)), ["cccc", "dddd"]);
        // Only "dddd" fits in 7, and it is an assistant turn, so nothing is sent.
        assert_eq!(texts(trim_history(&chat, 7)), Vec::<String>::new());
        assert_eq!(trim_history(&chat, 0), Vec::new());
        assert_eq!(trim_history(&chat[2..], 8)[0].role, TurnRole::User);
    }

    #[test]
    fn a_long_last_turn_keeps_its_end_and_failed_replies_fold_into_the_prompt() {
        let long = "x".repeat(50) + "END";
        let chat = [
            stored(StoredRole::User, "question"),
            stored(StoredRole::Assistant, &long),
        ];
        // The newest turn alone is over the budget: its end is kept, not nothing.
        let h = trim_history(&[stored(StoredRole::User, &long)], 10);
        assert_eq!(h.len(), 1);
        assert!(h[0].text.ends_with("END") && h[0].text.chars().count() == 10);
        assert_eq!(
            trim_history(&chat, 10),
            Vec::new(),
            "a lone assistant end is dropped"
        );
        // A reply that failed leaves two owner turns in a row: they're joined, and the
        // unanswered one goes into the new prompt so turns alternate.
        let failed = [
            stored(StoredRole::User, "one"),
            stored(StoredRole::Assistant, "ok"),
            stored(StoredRole::User, "two"),
            stored(StoredRole::User, "three"),
        ];
        let h = trim_history(&failed, 1000);
        assert_eq!(h.len(), 3);
        assert_eq!(h[2].text, "two\n\nthree");
        let req = hub_request(h, "four".into(), "m".into());
        assert_eq!(req.history.len(), 2);
        assert_eq!(req.prompt, "two\n\nthree\n\nfour");
        assert_eq!(req.history.last().unwrap().role, TurnRole::Assistant);
    }

    #[test]
    fn plain_chats_check_source_model_engine_and_folder() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let mut tools_only = ollama_source();
        tools_only.id = "strata".into();
        tools_only.engines = vec![Engine::ClaudeCode];
        let sources = vec![ollama_source(), tools_only];
        let plan = |source: &str, model: &str, folder: Option<&str>| {
            plan_new_plain(&roots, &sources, source, model, folder)
        };
        let m = "qwen38-27b-64k:latest";
        assert!(
            plan("openai", m, None)
                .unwrap_err()
                .contains("Pick a model")
        );
        assert!(
            plan("ollama", "--bad", None)
                .unwrap_err()
                .contains("doesn't list")
        );
        assert!(
            plan("strata", m, None)
                .unwrap_err()
                .contains("can't run this engine")
        );
        assert_eq!(plan("ollama", m, None).unwrap(), None);
        assert_eq!(plan("ollama", m, Some("  ")).unwrap(), None);
        assert!(
            plan("ollama", m, Some("C:\\no\\such\\folder"))
                .unwrap_err()
                .contains("folder")
        );
        let dir = home.path().to_string_lossy().into_owned();
        assert_eq!(plan("ollama", m, Some(&dir)).unwrap(), Some(dir));
    }

    #[test]
    fn each_source_gets_its_own_plain_provider() {
        let store = || -> Arc<dyn CredentialStore> { Arc::new(MemoryCredentialStore::new()) };
        for (source, name) in [
            ("ollama", "ollama"),
            ("freellm", "freellm"),
            ("anthropic", "anthropic"),
            ("openai", "openai"),
        ] {
            let p = plain_provider(source, store()).unwrap();
            assert!(
                p.name().to_ascii_lowercase().contains(name),
                "{source} -> {}",
                p.name()
            );
        }
        assert!(plain_provider("nope", store()).is_err());
    }

    #[test]
    fn claude_needs_its_folder_and_program() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let gone = home.path().join("gone");
        let exe = Some(PathBuf::from("claude.exe"));
        let mode = PermissionMode::default();
        let err = |r: Result<(CliCommand, LineParser), String>| r.err().unwrap_or_default();
        assert!(
            err(plan_run(
                &roots,
                exe.clone(),
                &chat(Tool::ClaudeCode, Some(&gone)),
                "hi",
                mode
            ))
            .contains("folder is gone")
        );
        assert!(
            err(plan_run(
                &roots,
                None,
                &chat(Tool::ClaudeCode, Some(home.path())),
                "hi",
                mode
            ))
            .contains("isn't installed")
        );
        let (cmd, _) = plan_run(
            &roots,
            exe,
            &chat(Tool::ClaudeCode, Some(home.path())),
            "hi",
            mode,
        )
        .unwrap();
        assert_eq!(cmd.cwd, home.path());
        assert!(cmd.args.iter().any(|a| a == "acceptEdits"));
    }

    #[test]
    fn antigravity_runs_in_home_when_it_has_no_folder() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let none = chat(Tool::Antigravity, None);
        assert!(
            plan_run(&roots, None, &none, "hi", PermissionMode::Plan).is_err(),
            "no agy.exe yet"
        );
        std::fs::create_dir_all(roots.agy_exe().parent().unwrap()).unwrap();
        std::fs::write(roots.agy_exe(), b"").unwrap();
        let err = plan_run(&roots, None, &none, "hi", PermissionMode::Plan).err();
        assert_eq!(
            err.as_deref(),
            Some(APP_CHAT),
            "an app chat has no CLI transcript"
        );
        let cli = roots.agy_cli_conversation(&none.id);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, b"").unwrap();
        let (cmd, _) = plan_run(&roots, None, &none, "hi", PermissionMode::Plan).unwrap();
        assert_eq!(cmd.cwd, home.path());
        assert_eq!(cmd.program, roots.agy_exe());
        assert!(
            plan_run(
                &roots,
                None,
                &chat(Tool::Codex, None),
                "hi",
                PermissionMode::Plan
            )
            .is_err()
        );
    }

    /// Real CLIs on throwaway chats only. Set HUB_SMOKE_TOOL (claudeCode|antigravity),
    /// HUB_SMOKE_ID and HUB_SMOKE_CWD. Prints event kinds and counts, never chat text.
    /// `cargo test real_cli_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_cli_smoke() {
        use std::time::{Duration, Instant};
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let tool = match var("HUB_SMOKE_TOOL").as_str() {
            "antigravity" => Tool::Antigravity,
            _ => Tool::ClaudeCode,
        };
        let roots = Roots::from_env().unwrap();
        let chat = ChatSummary {
            tool,
            id: var("HUB_SMOKE_ID"),
            title: String::new(),
            folder: Some(var("HUB_SMOKE_CWD")),
            updated_ms: 0,
        };
        let claude = find_claude(&roots.home);
        let kinds = |events: &[ProviderEvent]| {
            let mut out: Vec<String> = Vec::new();
            for e in events {
                let k = serde_json::to_value(e).unwrap()["kind"]
                    .as_str()
                    .unwrap()
                    .to_string();
                if out.last() != Some(&k) {
                    out.push(k);
                }
            }
            out.join(" ")
        };

        let (cmd, parser) = plan_run(
            &roots,
            claude.clone(),
            &chat,
            "Reply with the single word PONG.",
            PermissionMode::Plan,
        )
        .unwrap();
        let t0 = Instant::now();
        let task = process::start(cmd, parser, Limits::default()).unwrap();
        let events: Vec<_> = task.events.iter().collect();
        println!("reply: {} in {:?}", kinds(&events), t0.elapsed());
        assert!(
            matches!(events.last(), Some(ProviderEvent::Done { .. })),
            "{}",
            kinds(&events)
        );

        let (cmd, parser) = plan_run(
            &roots,
            claude,
            &chat,
            "Write a 600-word story about a lighthouse.",
            PermissionMode::Plan,
        )
        .unwrap();
        let task = process::start(cmd, parser, Limits::default()).unwrap();
        let mut seen = Vec::new();
        while let Ok(e) = task.events.recv_timeout(Duration::from_secs(120)) {
            let text = matches!(e, ProviderEvent::TextDelta { .. });
            seen.push(e);
            if text {
                break;
            }
        }
        let t1 = Instant::now();
        task.cancel();
        seen.extend(task.events.iter());
        println!(
            "cancel: {} closed {:?} after Stop",
            kinds(&seen),
            t1.elapsed()
        );
        assert_eq!(seen.last(), Some(&ProviderEvent::Cancelled));
        assert!(t1.elapsed() < Duration::from_secs(5));
    }
}
