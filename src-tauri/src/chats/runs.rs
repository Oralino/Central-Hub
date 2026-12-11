//! Continuing an imported chat from the hub (T-010). `send_chat_message` resumes a Claude
//! Code or Antigravity chat through its CLI and streams `chat-event`s to the chat view
//! (`src/chats/api.ts`); `cancel_chat_run` stops it. One run per chat at a time. The
//! chat's id and folder come from the hub's own index (`ChatsState`), never from the UI.
//! `start_chat` and `list_models` (T-011) start a new chat in a folder the owner picked.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::ChatsState;
use super::model::{ChatSummary, Tool};
use crate::extensions::roots::Roots;
use crate::providers::antigravity::ModelFamily;
use crate::providers::process::{self, CliCommand, Limits, LineParser};
use crate::providers::{Effort, PermissionMode, ProviderEvent, antigravity, claude_cli};

/// Longest prompt the hub sends (characters); far above anything typed by hand.
const MAX_PROMPT: usize = 200_000;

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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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

/// Builds the CLI run and its parser for one chat. Pure apart from the file checks, so
/// the folder and program rules are testable.
pub fn plan_run(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    chat: &ChatSummary,
    prompt: &str,
    mode: PermissionMode,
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
            let mut parser = claude_cli::Parser::default();
            Ok((
                claude_cli::command(exe, &chat.id, cwd, prompt, mode),
                Box::new(move |l: &str| parser.line(l)),
            ))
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

    let claude = (tool == Tool::ClaudeCode)
        .then(|| find_claude(&chats.roots.home))
        .flatten();
    let (cmd, parser) = plan_run(&chats.roots, claude, &chat, &prompt, mode)?;
    launch(&app, &runs, tool, id, cmd, parser, false)
}

/// Starts a planned run, records it as busy for its chat, and forwards its events as
/// `chat-event`s. For a new chat (`chat_id` empty) the index is rescanned before the final
/// event goes out, so the chat view's history reload and the sidebar both find the chat.
fn launch(
    app: &AppHandle,
    runs: &ChatRuns,
    tool: Tool,
    chat_id: String,
    cmd: CliCommand,
    parser: LineParser,
    new_chat: bool,
) -> Result<String, String> {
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

    let task = match process::start(cmd, parser, Limits::default()) {
        Ok(task) => task,
        Err(e) => {
            runs.runs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&run_id);
            return Err(format!("Couldn't start {}: {e}.", tool.label()));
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
        let free = || {
            app.state::<ChatRuns>()
                .runs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&forward_id);
        };
        let mut created_id: Option<String> = None;
        let mut held_terminal: Option<ProviderEvent> = None;
        for event in events {
            if let ProviderEvent::Started { session_id, .. } = &event
                && new_chat
                && !session_id.is_empty()
            {
                created_id = Some(session_id.clone());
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
            // Free the chat as soon as its reply ends, so a quick follow-up isn't refused
            // while the CLI spends its grace period exiting (that tree is still closed).
            let terminal = event.is_terminal();
            if terminal {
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
    // Short probes of the local servers (500 ms each) and whether API keys are saved;
    // never a paid call.
    let statuses = crate::providers::provider_statuses_with(
        &crate::providers::credentials::WindowsCredentialStore,
        Some(&chats.roots),
        crate::providers::ollama::DEFAULT_BASE_URL,
        crate::providers::strata::find_strata().as_deref(),
        crate::providers::strata::DEFAULT_BASE_URL,
        crate::providers::freellm::DEFAULT_BASE_URL,
    );
    ModelCatalog {
        claude,
        claude_installed: find_claude(&chats.roots.home).is_some(),
        antigravity,
        antigravity_error,
        local: local_sources(&statuses),
    }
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
            engines,
        }
    };
    vec![
        local("ollama", "Ollama", "local", "Ollama isn't running.".into()),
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
    let cwd = match folder.map(str::trim).filter(|s| !s.is_empty()) {
        Some(f) => {
            let p = PathBuf::from(f);
            if !p.is_absolute() || !p.is_dir() {
                return Err("Pick a folder that exists for this chat.".into());
            }
            p
        }
        None => roots.home.clone(),
    };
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
) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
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
    launch(&app, &runs, tool, String::new(), cmd, parser, true)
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
        assert_eq!(s[0].engines, [Engine::ClaudeCode, Engine::Plain]);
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
