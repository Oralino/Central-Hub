//! Subagents on any model (T-130). A chat's agent (Claude Code, Codex or Antigravity) gets the
//! hub agents tools (`parent.rs`, armed from `chats::runs::cli_start`) and can start another
//! model as a read-only subagent through them (`server.rs`). The hub runs each subagent with the
//! chat adapters it already has, in the chat's folder, in its own process tree; shows it in the
//! parent chat's Subagents row (`ProviderEvent::Subagent` with `hub` set) and in its own tab
//! (`subagent-event`, `get_subagent_log`); and applies the owner's Settings › Subagents: which
//! models, how many at once, the token budget. Subagents never get the tools themselves, so
//! they can't start subagents. Writers (coder, writer) come in a later change.

pub mod catalog;
pub mod parent;
pub mod server;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::chats::model::Tool;
use crate::providers::process::{CliCommand, LineParser};
use crate::providers::{
    HubSubagentInfo, PermissionMode, ProviderEvent, RunningTask, Subagent, now_ms,
};
use crate::store::model::{SubagentAccess, SubagentSettings};
use catalog::SubagentModel;

/// Events kept per subagent for its tab; text deltas are merged, so this is plenty.
const MAX_LOG_EVENTS: usize = 3000;
/// The longest answer handed back to the parent; the whole of it stays in the tab.
const MAX_ANSWER_CHARS: usize = 16_000;
const MAX_TASK_CHARS: usize = 60_000;
const MAX_TITLE_CHARS: usize = 80;
const DEFAULT_WAIT_SECS: u64 = 90;
const MAX_WAIT_SECS: u64 = 300;
/// Subagents one parent run may start in all, a stop for a looping agent.
const MAX_SUBS_PER_PARENT: usize = 40;
/// Saved subagent logs kept on disk (newest).
const MAX_SAVED_LOGS: usize = 200;

/// Payload of the `subagent-event` Tauri event: one event of a subagent's own run. `seq` counts
/// that subagent's events from 1, so the tab can join a snapshot (`SubagentLog::seq`) and the
/// live stream without losing or doubling one.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentEvent {
    pub subagent_id: String,
    pub seq: u64,
    pub event: ProviderEvent,
}

/// `get_subagent_log`'s answer: the row, its events so far, and the `seq` they reach.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubagentLog {
    pub subagent: Subagent,
    /// Events as the UI reads them (`ProviderEvent` JSON), so saved logs pass through as they are.
    pub events: Vec<Value>,
    pub seq: u64,
}

type SettingsFn = Box<dyn Fn() -> SubagentSettings + Send + Sync>;
type CatalogFn = Box<dyn Fn() -> Vec<SubagentModel> + Send + Sync>;
/// Starts one subagent: its model, its folder, the full prompt, and whether it may edit.
type LaunchFn =
    Box<dyn Fn(&SubagentModel, &Path, &str, bool) -> Result<Launched, String> + Send + Sync>;
/// Makes a worktree for a second writer from the chat's folder: (path, branch, start commit).
type WorktreeFn =
    Box<dyn Fn(&Path, &str) -> Result<(PathBuf, String, String), String> + Send + Sync>;
/// Removes a worktree made for a writer that then couldn't start.
type DiscardFn = Box<dyn Fn(&Path) + Send + Sync>;
/// "Merge into chat": applies a writer's worktree (path, start commit) to the chat's folder.
type MergeFn = Box<dyn Fn(&str, &Path, &str) -> Result<String, String> + Send + Sync>;
/// Sends an event to the UI (`chat-event` or `subagent-event`); a no-op in tests.
type EmitFn = Box<dyn Fn(&str, Value) + Send + Sync>;
/// Records a subagent's usage step (ledger, Usage screen); a no-op in tests.
type UsageFn = Box<dyn Fn(&str, &crate::usage::MeterDelta) + Send + Sync>;

/// A started subagent run and what meters it.
pub struct Launched {
    pub task: RunningTask,
    pub meter: crate::usage::RunMeter,
    /// Keeps a Strata model from its idle stop while the subagent runs.
    pub hold: Option<Box<dyn Send>>,
}

/// The hub's subagents, shared by the server, the chat runs and the commands.
#[derive(Clone)]
pub struct Subagents {
    inner: Arc<Inner>,
}

struct Inner {
    /// `<app data>/subagents`: saved logs and the Claude Code config file.
    dir: PathBuf,
    state: Mutex<State>,
    /// Signalled whenever a subagent ends (for `hub_wait_subagent`).
    changed: Condvar,
    server: Mutex<Option<server::AgentsServer>>,
    settings: SettingsFn,
    catalog: CatalogFn,
    launch: LaunchFn,
    emit: EmitFn,
    usage: UsageFn,
    worktree: WorktreeFn,
    merge: MergeFn,
    discard: DiscardFn,
    /// Held by the one auto-merge pass at a time, so automatic merges never overlap.
    auto_lock: Mutex<()>,
    /// Serializes background log saves and tracks the highest saved `seq` per subagent id so
    /// a later merge update never races with or loses to `finish_locked`'s write.
    save_lock: Mutex<HashMap<String, u64>>,
}

/// Why a merge into the chat's folder must wait (auto-merge retries on these).
const BUSY_WRITER: &str =
    "Another writer is still editing the chat's folder. Merge once it has finished.";
const BUSY_MERGE: &str =
    "Another merge into the chat's folder is running. Merge once it has finished.";
const ALREADY_MERGED: &str = "Its changes were already merged.";
const ALREADY_MERGING: &str = "A merge of these changes is already running.";

/// Normalizes a folder path so writers and merges from different chats or replies on the same
/// working tree still see each other (case- and separator-insensitive on Windows).
fn folder_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let trimmed = s.trim_end_matches('/');
    if cfg!(windows) {
        trimmed.to_ascii_lowercase()
    } else {
        trimmed.to_string()
    }
}

/// Whether `folder` currently has a writer editing it, or another writer (not `except`) being
/// merged into it. Used by `start`, `merge_once` and `auto_merge`.
fn folder_busy(st: &State, folder: &Path, except: &str) -> Option<&'static str> {
    let key = folder_key(folder);
    for (id, s) in &st.subs {
        if folder_key(&s.chat_folder) != key {
            continue;
        }
        if s.write && s.worktree_start.is_none() && !s.ended {
            return Some(BUSY_WRITER);
        }
        if id != except && s.info.hub.as_deref().is_some_and(|h| h.merge == "merging") {
            return Some(BUSY_MERGE);
        }
    }
    None
}

#[derive(Default)]
struct State {
    /// Parent runs by token.
    parents: HashMap<String, Parent>,
    /// Token by parent run id.
    by_run: HashMap<String, String>,
    subs: HashMap<String, Sub>,
    /// Subagents waiting for a free slot, oldest first.
    queue: VecDeque<String>,
}

struct Parent {
    run_id: String,
    cwd: PathBuf,
    tool: Tool,
    mode: PermissionMode,
    /// Tokens all its subagents used.
    tokens: u64,
    started: usize,
}

struct Sub {
    info: Subagent,
    parent_token: String,
    parent_run: String,
    model: SubagentModel,
    cwd: PathBuf,
    prompt: String,
    /// Runs on this PC's GPU (Ollama, Strata): one such subagent at a time.
    gpu: bool,
    launched: bool,
    ended: bool,
    events: Vec<ProviderEvent>,
    seq: u64,
    text: String,
    answer: Option<String>,
    error: Option<String>,
    /// Why it was stopped, when the hub or the agent stopped it.
    stop_reason: Option<String>,
    cancel: Option<Box<dyn Fn() + Send>>,
    started_at: Instant,
    /// Steps its CLI refused (read-only mode), named when it ends without an answer.
    refused: usize,
    /// A coder or writer: may edit files.
    write: bool,
    /// The chat's own folder (where a worktree writer's work is merged).
    chat_folder: PathBuf,
    /// For a writer in its own worktree: the worktree's start commit.
    worktree_start: Option<String>,
    /// Auto-merge has already tried this writer.
    auto_tried: bool,
}

impl Subagents {
    /// The app's subagents: settings, model lists, launching and events go through the app.
    pub fn new(app: AppHandle, data_dir: &Path) -> Self {
        let a1 = app.clone();
        let a2 = app.clone();
        let a3 = app.clone();
        let a4 = app.clone();
        let a5 = app.clone();
        let a6 = app.clone();
        let a7 = app.clone();
        Self::with(
            data_dir.join("subagents"),
            Box::new(move || {
                a1.state::<crate::store::StoreState>()
                    .get_settings()
                    .subagents
            }),
            Box::new(move || {
                let chats = a2.state::<crate::chats::ChatsState>();
                let runs = a2.state::<crate::chats::runs::ChatRuns>();
                catalog::catalog(&chats.roots, &runs)
            }),
            Box::new(move |model, cwd, prompt, write| launch_real(&a3, model, cwd, prompt, write)),
            Box::new(move |name, payload| {
                let _ = app.emit(name, payload);
            }),
            Box::new(move |id, delta| {
                crate::usage::record_chat_usage(
                    &a4.state::<crate::usage::UsageState>(),
                    None,
                    id,
                    &[],
                    delta,
                );
            }),
            Box::new(move |folder, title| make_worktree(&a5, folder, title)),
            Box::new(move |path, folder, start| merge_worktree(&a6, path, folder, start)),
            Box::new(move |path| {
                let chats = a7.state::<crate::chats::ChatsState>();
                if let Err(e) = crate::chats::worktrees::remove(
                    &chats.worktrees,
                    &path.to_string_lossy(),
                    &|_| None,
                ) {
                    eprintln!("central-hub: couldn't remove an unused writer worktree ({e})");
                }
            }),
        )
    }

    // One argument per outside dependency, so tests can stand in for each.
    #[allow(clippy::too_many_arguments)]
    fn with(
        dir: PathBuf,
        settings: SettingsFn,
        catalog: CatalogFn,
        launch: LaunchFn,
        emit: EmitFn,
        usage: UsageFn,
        worktree: WorktreeFn,
        merge: MergeFn,
        discard: DiscardFn,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                dir,
                state: Mutex::new(State::default()),
                changed: Condvar::new(),
                server: Mutex::new(None),
                settings,
                catalog,
                launch,
                emit,
                usage,
                worktree,
                merge,
                discard,
                auto_lock: Mutex::new(()),
                save_lock: Mutex::new(HashMap::new()),
            }),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The server's URL and the Claude Code config file pointing at it, starting the server on
    /// first use (and again if it stopped). The file carries no token: Claude Code fills the
    /// header from the run's `CENTRAL_HUB_AGENTS_TOKEN`.
    fn endpoint(&self) -> Result<(String, PathBuf), String> {
        let mut server = self.inner.server.lock().unwrap_or_else(|e| e.into_inner());
        let port = match server.as_ref().filter(|s| s.is_running()) {
            Some(s) => s.port(),
            None => {
                let s = server::AgentsServer::start(self.clone())?;
                let port = s.port();
                *server = Some(s);
                port
            }
        };
        let url = format!("http://127.0.0.1:{port}/mcp");
        let path = self.inner.dir.join("agents-mcp.json");
        let config = json!({ "mcpServers": { parent::SERVER: {
            "type": "http",
            "url": url,
            "headers": { "Authorization": format!("Bearer ${{{}:-}}", parent::TOKEN_ENV) }
        }}});
        let bytes = serde_json::to_vec(&config).map_err(|e| e.to_string())?;
        if std::fs::read(&path).ok().as_deref() != Some(&bytes[..]) {
            std::fs::create_dir_all(&self.inner.dir).map_err(|e| e.to_string())?;
            std::fs::write(&path, &bytes)
                .map_err(|e| format!("Couldn't write the subagents config: {e}"))?;
        }
        Ok((url, path))
    }

    /// Arms a chat run as a parent when Settings › Subagents is on: registers a fresh token for
    /// `run_id` and wires `cmd` and its parser (`parent::arm`). Off, or when the server can't
    /// start, the run goes ahead without the tools. Called from `chats::runs::cli_start`.
    pub fn arm_parent(
        &self,
        tool: Tool,
        run_id: &str,
        mode: PermissionMode,
        cmd: &mut CliCommand,
        parser: LineParser,
    ) -> LineParser {
        if !matches!(tool, Tool::ClaudeCode | Tool::Codex | Tool::Antigravity)
            || !(self.inner.settings)().enabled
        {
            return parser;
        }
        let (url, config) = match self.endpoint() {
            Ok(e) => e,
            Err(e) => {
                eprintln!("central-hub: subagents unavailable for this reply ({e})");
                return parser;
            }
        };
        let Ok(token) = crate::orchestrator::hub_mcp::generate_hex_token() else {
            return parser;
        };
        self.open_parent(run_id, &token, cmd.cwd.clone(), tool, mode);
        // In "Ask every time", Claude Code asks the owner before each start (its own prompt).
        let ask_to_start = tool == Tool::ClaudeCode && mode == PermissionMode::Ask;
        parent::arm(tool, cmd, parser, token, url, &config, ask_to_start)
    }

    fn open_parent(
        &self,
        run_id: &str,
        token: &str,
        cwd: PathBuf,
        tool: Tool,
        mode: PermissionMode,
    ) {
        let mut st = self.state();
        if let Some(old) = st.by_run.insert(run_id.to_string(), token.to_string()) {
            st.parents.remove(&old);
        }
        st.parents.insert(
            token.to_string(),
            Parent {
                run_id: run_id.to_string(),
                cwd,
                tool,
                mode,
                tokens: 0,
                started: 0,
            },
        );
    }

    /// The parent run's process tree is gone (its event stream closed) or it never started:
    /// its token stops working and every subagent it started is stopped.
    pub fn parent_ended(&self, run_id: &str) {
        let ids: Vec<String> = {
            let mut st = self.state();
            let Some(token) = st.by_run.remove(run_id) else {
                return;
            };
            st.parents.remove(&token);
            st.subs
                .iter()
                .filter(|(_, s)| s.parent_token == token && !s.ended)
                .map(|(id, _)| id.clone())
                .collect()
        };
        for id in ids {
            self.stop(
                &id,
                "The chat's reply ended, so its subagents were stopped.",
            );
        }
    }

    pub fn is_parent(&self, token: &str) -> bool {
        self.state().parents.contains_key(token)
    }

    /// One tool call from a parent; `Err` text goes back as a tool error.
    pub fn call(&self, token: &str, tool: &str, args: &Value) -> Result<String, String> {
        match tool {
            "hub_list_models" => self.list_for_agent(token),
            "hub_start_subagent" => self.start(token, args),
            "hub_wait_subagent" => self.wait(token, args),
            "hub_cancel_subagent" => {
                let id = arg_str(args, "id")?;
                self.owned(token, id)?;
                self.stop(id, "Stopped by the agent that started it.");
                Ok(format!("Subagent {id} was stopped."))
            }
            _ => Err("Unknown tool.".into()),
        }
    }

    fn list_for_agent(&self, token: &str) -> Result<String, String> {
        let settings = enabled_settings(&self.inner.settings)?;
        let used = self
            .state()
            .parents
            .get(token)
            .map(|p| p.tokens)
            .ok_or("This chat's reply has ended.")?;
        let models: Vec<String> = (self.inner.catalog)()
            .iter()
            .filter_map(|m| {
                let access = match catalog::access_for(&settings, m) {
                    SubagentAccess::Off => return None,
                    SubagentAccess::Read => "read only",
                    SubagentAccess::Write => "read and write",
                };
                Some(format!(
                    "- {} : {} ({}, {}) · {access}",
                    m.key, m.label, m.group, m.pays_from
                ))
            })
            .collect();
        if models.is_empty() {
            return Ok("The owner hasn't allowed any model as a subagent.".into());
        }
        Ok(format!(
            "Models you may start with hub_start_subagent (pass the key as `model`):\n{}\n\n\
             Limits for this chat: {} subagents run at once (more wait their turn); \
             {} of {} tokens left. Roles reviewer and qa are read only; coder and writer may edit \
             files and need a model with read and write. The first writer works in this chat's \
             folder; one started while another writer runs gets its own worktree and branch, which \
             the owner merges. Don't edit the same files as a running writer. Subagents can't \
             start subagents.",
            models.join("\n"),
            settings.max_running,
            settings.budget_tokens.saturating_sub(used),
            settings.budget_tokens
        ))
    }

    fn start(&self, token: &str, args: &Value) -> Result<String, String> {
        let settings = enabled_settings(&self.inner.settings)?;
        let key = arg_str(args, "model")?;
        let role = arg_str(args, "role")?;
        let task = arg_str(args, "task")?.trim();
        if !matches!(role, "reviewer" | "qa" | "coder" | "writer") {
            return Err("`role` must be reviewer, qa, coder or writer.".into());
        }
        let write = matches!(role, "coder" | "writer");
        if task.is_empty() {
            return Err("`task` is empty: give the subagent its whole brief.".into());
        }
        if task.chars().count() > MAX_TASK_CHARS {
            return Err(format!(
                "`task` is longer than {MAX_TASK_CHARS} characters."
            ));
        }
        let title: String = args["title"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| task.lines().next().unwrap_or(task))
            .chars()
            .take(MAX_TITLE_CHARS)
            .collect();
        let model = (self.inner.catalog)()
            .into_iter()
            .find(|m| m.key == key)
            .ok_or_else(|| format!("No model `{key}`. Call hub_list_models for the keys."))?;
        let access = catalog::access_for(&settings, &model);
        if access == SubagentAccess::Off {
            return Err(format!(
                "The owner hasn't allowed {} as a subagent. Call hub_list_models for the models you may use.",
                model.label
            ));
        }
        if write {
            if access != SubagentAccess::Write {
                return Err(format!(
                    "The owner allows {} for review only. Start it as reviewer or qa, or pick a model with read and write.",
                    model.label
                ));
            }
            let st = self.state();
            let p = st
                .parents
                .get(token)
                .ok_or("This chat's reply has ended.")?;
            match p.mode {
                PermissionMode::Plan => {
                    return Err(
                        "This chat is in Plan mode (read only), so it can't start writers.".into(),
                    );
                }
                PermissionMode::Ask if p.tool != Tool::ClaudeCode => {
                    return Err("This chat asks the owner before every change, which this tool can't do for a subagent. Ask the owner to switch the chat to Accept edits to use writers.".into());
                }
                _ => {}
            }
        }
        let id = format!(
            "hub-{}",
            &crate::orchestrator::hub_mcp::generate_hex_token()?[..12]
        );
        // The first writer works in the chat's folder; one started while another writer or merge
        // is touching that folder gets its own worktree (made off the lock: it can take a while).
        // Check the parent's own limits first, so no worktree is made for a start that would fail.
        let (chat_folder, need_worktree) = {
            let st = self.state();
            let p = st
                .parents
                .get(token)
                .ok_or("This chat's reply has ended.")?;
            if p.tokens >= settings.budget_tokens {
                return Err("This chat's subagent token budget is used up.".into());
            }
            if p.started >= MAX_SUBS_PER_PARENT {
                return Err(format!(
                    "This reply has already started {MAX_SUBS_PER_PARENT} subagents, the most one reply may."
                ));
            }
            (
                p.cwd.clone(),
                write && folder_busy(&st, &p.cwd, "").is_some(),
            )
        };
        let mut worktree: Option<(PathBuf, String, String)> = None;
        if need_worktree {
            worktree = Some((self.inner.worktree)(&chat_folder, &title).map_err(|e| {
                format!("Another writer is already working in this chat's folder, and a separate worktree couldn't be made: {e} Wait for that writer to finish, then start this one.")
            })?);
        }
        // A worktree made above is removed again if the start still fails below.
        let fail = |e: String| -> Result<String, String> {
            if let Some((path, ..)) = &worktree {
                (self.inner.discard)(path);
            }
            Err(e)
        };
        let queued_behind = {
            let mut st = self.state();
            if write && worktree.is_none() && folder_busy(&st, &chat_folder, "").is_some() {
                return fail("Another writer just started in this chat's folder. Start this writer again: it will get its own worktree.".into());
            }
            let Some(parent) = st.parents.get_mut(token) else {
                drop(st);
                return fail("This chat's reply has ended.".into());
            };
            if parent.tokens >= settings.budget_tokens {
                drop(st);
                return fail("This chat's subagent token budget is used up.".into());
            }
            if parent.started >= MAX_SUBS_PER_PARENT {
                drop(st);
                return fail(format!(
                    "This reply has already started {MAX_SUBS_PER_PARENT} subagents, the most one reply may."
                ));
            }
            parent.started += 1;
            let (parent_run, chat_folder) = (parent.run_id.clone(), parent.cwd.clone());
            let (cwd, branch, worktree_start) = match &worktree {
                Some((path, branch, start)) => {
                    (path.clone(), Some(branch.clone()), Some(start.clone()))
                }
                None => (chat_folder.clone(), None, None),
            };
            let gpu =
                model.key.starts_with("local:ollama:") || model.key.starts_with("local:strata:");
            let info = Subagent {
                id: id.clone(),
                agent_type: model.label.clone(),
                description: title,
                status: "spawning".into(),
                started_ms: now_ms(),
                activity: String::new(),
                background: false,
                hub: Some(Box::new(HubSubagentInfo {
                    model_key: model.key.clone(),
                    model: model.label.clone(),
                    provider: model.provider.clone(),
                    role: role.to_string(),
                    access: if write { "write" } else { "read" }.into(),
                    place: if worktree_start.is_some() {
                        "worktree"
                    } else {
                        "chat"
                    }
                    .into(),
                    tokens: 0,
                    brief: task.to_string(),
                    branch,
                    merge: "none".into(),
                    merge_note: None,
                    merge_failed: false,
                })),
            };
            let prompt = brief(role, task);
            st.subs.insert(
                id.clone(),
                Sub {
                    info,
                    parent_token: token.to_string(),
                    parent_run,
                    model: model.clone(),
                    cwd,
                    prompt,
                    gpu,
                    launched: false,
                    ended: false,
                    events: Vec::new(),
                    seq: 0,
                    text: String::new(),
                    answer: None,
                    error: None,
                    stop_reason: None,
                    cancel: None,
                    started_at: Instant::now(),
                    refused: 0,
                    write,
                    chat_folder,
                    worktree_start,
                    auto_tried: false,
                },
            );
            st.queue.push_back(id.clone());
            self.upsert(&mut st, &id);
            st.queue.len() - 1
        };
        self.pump();
        let launched = self.state().subs.get(&id).is_some_and(|s| s.launched);
        let waits = if launched {
            String::new()
        } else {
            let st = self.state();
            let running = st
                .subs
                .values()
                .filter(|s| s.parent_token == token && s.launched && !s.ended)
                .count();
            let gpu = st.subs.get(&id).is_some_and(|s| s.gpu);
            let why = if gpu && running < usize::from(settings.max_running) {
                "another local model is using this PC's GPU".to_string()
            } else {
                format!("{running} of this chat's subagents are running, the most allowed at once")
            };
            let ahead = match queued_behind {
                0 => String::new(),
                n => format!(", and {n} more queued before it"),
            };
            format!(
                " It is queued and starts by itself when a slot frees up ({why}{ahead}); hub_wait_subagent waits through the queue."
            )
        };
        Ok(format!(
            "Started subagent {id} on {} as {role}{}.{waits} Call hub_wait_subagent with id \"{id}\" to get its answer.",
            model.label,
            match (&worktree, write) {
                (Some((path, branch, _)), _) => format!(
                    ", in its own worktree {} on branch {branch}, made from the last commit (it doesn't see uncommitted edits in this chat's folder, so it may clash with them); the owner merges its changes into this chat",
                    path.display()
                ),
                (None, true) => ", editing in this chat's folder".to_string(),
                (None, false) => String::new(),
            }
        ))
    }

    fn owned(&self, token: &str, id: &str) -> Result<(), String> {
        match self.state().subs.get(id) {
            Some(s) if s.parent_token == token => Ok(()),
            _ => Err(format!("No subagent `{id}` in this chat.")),
        }
    }

    fn wait(&self, token: &str, args: &Value) -> Result<String, String> {
        let id = arg_str(args, "id")?;
        self.owned(token, id)?;
        let secs = args["timeout_seconds"]
            .as_u64()
            .unwrap_or(DEFAULT_WAIT_SECS)
            .clamp(1, MAX_WAIT_SECS);
        let deadline = Instant::now() + Duration::from_secs(secs);
        let mut st = self.state();
        loop {
            let s = st.subs.get(id).ok_or("That subagent is gone.")?;
            if s.ended {
                return Ok(outcome(s));
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                let step = if !s.launched {
                    "it is waiting for a free slot".to_string()
                } else if s.info.activity.is_empty() {
                    "no tool step yet".to_string()
                } else {
                    format!("latest step: {}", s.info.activity)
                };
                return Ok(format!(
                    "Subagent {id} is still running ({} s so far; {step}). Call hub_wait_subagent again to keep waiting.",
                    s.started_at.elapsed().as_secs()
                ));
            }
            st = self
                .inner
                .changed
                .wait_timeout(st, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    /// Stops a subagent: a queued one ends at once, a running one is cancelled and ends when
    /// its process tree has gone.
    fn stop(&self, id: &str, why: &str) {
        let ended_here = {
            let mut st = self.state();
            let queued = st.queue.iter().position(|q| q == id);
            let Some(s) = st.subs.get_mut(id) else {
                return;
            };
            // One that has already answered keeps its answer; its process ends by itself.
            if s.ended || s.answer.is_some() {
                return;
            }
            s.stop_reason.get_or_insert_with(|| why.to_string());
            if let Some(cancel) = &s.cancel {
                cancel();
                return;
            }
            if s.launched {
                // Still starting: `run` cancels it as soon as it has its process.
                return;
            }
            if let Some(i) = queued {
                st.queue.remove(i);
            }
            self.finish_locked(&mut st, id);
            true
        };
        if ended_here {
            self.auto_merge();
        }
    }

    /// Starts queued subagents while their chat has a free slot and, for GPU models, no other
    /// GPU subagent runs.
    fn pump(&self) {
        let max = usize::from((self.inner.settings)().max_running.max(1));
        let ready: Vec<String> = {
            let mut st = self.state();
            let mut ready = Vec::new();
            let mut i = 0;
            while i < st.queue.len() {
                let id = st.queue[i].clone();
                let (parent, gpu) = match st.subs.get(&id) {
                    Some(s) => (s.parent_token.clone(), s.gpu),
                    None => {
                        st.queue.remove(i);
                        continue;
                    }
                };
                let live = |f: &dyn Fn(&Sub) -> bool| {
                    st.subs
                        .values()
                        .filter(|s| s.launched && !s.ended && f(s))
                        .count()
                };
                let busy =
                    live(&|s| s.parent_token == parent) >= max || (gpu && live(&|s| s.gpu) > 0);
                if busy {
                    i += 1;
                    continue;
                }
                st.queue.remove(i);
                if let Some(s) = st.subs.get_mut(&id) {
                    s.launched = true;
                }
                ready.push(id);
            }
            ready
        };
        for id in ready {
            self.run(&id);
        }
    }

    /// Starts one subagent's process and a thread that follows its events to the end.
    fn run(&self, id: &str) {
        let (model, cwd, prompt, write) = {
            let st = self.state();
            let Some(s) = st.subs.get(id) else { return };
            (s.model.clone(), s.cwd.clone(), s.prompt.clone(), s.write)
        };
        let launched = (self.inner.launch)(&model, &cwd, &prompt, write);
        let Launched {
            task,
            mut meter,
            hold,
        } = match launched {
            Ok(l) => l,
            Err(e) => {
                let mut st = self.state();
                if let Some(s) = st.subs.get_mut(id) {
                    s.error = Some(e);
                }
                self.finish_locked(&mut st, id);
                drop(st);
                self.pump();
                self.auto_merge();
                return;
            }
        };
        let (events, cancel) = task.into_parts();
        {
            let mut st = self.state();
            if let Some(s) = st.subs.get_mut(id) {
                if s.stop_reason.is_some() {
                    cancel();
                }
                s.cancel = Some(cancel);
            }
        }
        let this = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            let _hold = hold;
            // Ends the subagent however this thread leaves (a panic included), so a waiter
            // always gets an answer and the queue moves on.
            struct End(Subagents, String);
            impl Drop for End {
                fn drop(&mut self) {
                    {
                        let mut st = self.0.state();
                        self.0.finish_locked(&mut st, &self.1);
                    }
                    self.0.pump();
                    self.0.auto_merge();
                }
            }
            let _end = End(this.clone(), id.clone());
            for event in events.iter() {
                let delta = meter.observe(&event);
                if let Some(d) = &delta {
                    (this.inner.usage)(&id, d);
                }
                this.on_event(&id, event, delta.map(|d| d.tokens.total()).unwrap_or(0));
            }
            if let Some(d) = meter.finish() {
                (this.inner.usage)(&id, &d);
            }
        });
    }

    fn on_event(&self, id: &str, event: ProviderEvent, tokens: u64) {
        let mut over_budget = None;
        {
            let mut st = self.state();
            let Some(s) = st.subs.get_mut(id) else { return };
            let mut row_changed = false;
            match &event {
                // Lines to the CLI and its own subagents aren't part of this conversation.
                ProviderEvent::Write { .. } | ProviderEvent::Subagent(_) => return,
                ProviderEvent::Started { session_id, .. } => {
                    s.info.status = "running".into();
                    row_changed = true;
                    if !session_id.is_empty()
                        && let Some(h) = s.info.hub.as_deref()
                    {
                        label_session(
                            &self.inner.dir,
                            session_id,
                            &format!("subagent · {} · {}", h.role, h.model),
                        );
                    }
                }
                ProviderEvent::ToolUse { tool, detail } => {
                    s.info.activity = format!("{tool} {detail}")
                        .trim()
                        .chars()
                        .take(120)
                        .collect();
                    row_changed = true;
                }
                ProviderEvent::TextDelta { text } if s.text.len() < 400_000 => {
                    s.text.push_str(text);
                }
                ProviderEvent::Done { response } => {
                    let r = if response.trim().is_empty() {
                        s.text.clone()
                    } else {
                        response.clone()
                    };
                    // An empty reply is no answer: the subagent ends as failed, saying so.
                    if !r.trim().is_empty() {
                        s.answer = Some(r);
                    }
                }
                ProviderEvent::Failed { error } => s.error = Some(error.clone()),
                ProviderEvent::Refused { .. } => s.refused += 1,
                _ => {}
            }
            if tokens > 0 {
                if let Some(h) = s.info.hub.as_mut() {
                    h.tokens += tokens;
                }
                row_changed = true;
            }
            s.seq += 1;
            let seq = s.seq;
            push_log(&mut s.events, event.clone());
            let token = s.parent_token.clone();
            (self.inner.emit)(
                "subagent-event",
                json!(SubagentEvent {
                    subagent_id: id.to_string(),
                    seq,
                    event
                }),
            );
            if tokens > 0
                && let Some(p) = st.parents.get_mut(&token)
            {
                p.tokens += tokens;
                if p.tokens >= (self.inner.settings)().budget_tokens {
                    over_budget = Some(token);
                }
            }
            if row_changed {
                self.upsert(&mut st, id);
            }
        }
        if let Some(token) = over_budget {
            let ids: Vec<String> = self
                .state()
                .subs
                .iter()
                .filter(|(_, s)| s.parent_token == token && !s.ended)
                .map(|(id, _)| id.clone())
                .collect();
            for id in ids {
                self.stop(&id, "This chat's subagent token budget is used up.");
            }
        }
    }

    /// Marks a subagent ended (once): its final status, the row, its saved log, and wakes waiters.
    fn finish_locked(&self, st: &mut State, id: &str) {
        let Some(s) = st.subs.get_mut(id) else { return };
        if s.ended {
            return;
        }
        s.ended = true;
        s.cancel = None;
        // An answer counts even if a stop came after it.
        let ok = s.answer.is_some() && s.error.is_none();
        if ok
            && s.worktree_start.is_some()
            && let Some(h) = s.info.hub.as_mut()
        {
            h.merge = "ready".into();
        }
        s.info.status = if ok { "done" } else { "failed" }.into();
        if !ok && s.error.is_none() && s.stop_reason.is_none() {
            s.error = Some(if s.refused > 0 {
                format!(
                    "It ended without an answer; {} of its steps were refused (it runs read only).",
                    s.refused
                )
            } else {
                "It ended without an answer.".into()
            });
        }
        // Its text is in the answer and the log now; the prompt is no longer needed.
        s.text = String::new();
        s.prompt = String::new();
        self.upsert(st, id);
        self.save_log_async(st, id);
        self.inner.changed.notify_all();
        evict_ended(st);
    }

    /// Writes a subagent's current log off the state lock, serialized by `save_lock` and ordered
    /// by `seq` so merge-state updates never race with or lose to `finish_locked`'s write.
    fn save_log_async(&self, st: &State, id: &str) {
        let Some(s) = st.subs.get(id) else { return };
        let log = SubagentLog {
            subagent: s.info.clone(),
            events: events_json(&s.events),
            seq: s.seq,
        };
        let this = self.clone();
        let sid = id.to_string();
        std::thread::spawn(move || {
            let mut saved = this
                .inner
                .save_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if saved.get(&sid).is_some_and(|&prev| log.seq < prev) {
                return;
            }
            save_log(&this.inner.dir, &sid, &log);
            saved.insert(sid, log.seq);
        });
    }

    /// Sends the subagent's row to its parent chat (the Subagents row and the card), and to its
    /// own stream as a numbered event, so its tab follows its status even when the chat it was
    /// opened from has since changed key (a new chat getting its id).
    fn upsert(&self, st: &mut State, id: &str) {
        if let Some(s) = st.subs.get_mut(id) {
            (self.inner.emit)(
                "chat-event",
                json!(crate::chats::runs::ChatEvent {
                    run_id: s.parent_run.clone(),
                    event: ProviderEvent::Subagent(s.info.clone()),
                }),
            );
            s.seq += 1;
            (self.inner.emit)(
                "subagent-event",
                json!(SubagentEvent {
                    subagent_id: id.to_string(),
                    seq: s.seq,
                    event: ProviderEvent::Subagent(s.info.clone()),
                }),
            );
        }
    }

    /// A subagent's row and events: live from memory, else from its saved log.
    pub fn log(&self, id: &str) -> Result<SubagentLog, String> {
        if !valid_sub_id(id) {
            return Err("That isn't a subagent id.".into());
        }
        if let Some(s) = self.state().subs.get(id) {
            return Ok(SubagentLog {
                subagent: s.info.clone(),
                events: events_json(&s.events),
                seq: s.seq,
            });
        }
        let bytes = std::fs::read(self.inner.dir.join(format!("{id}.json")))
            .map_err(|_| "This subagent's log isn't available any more.".to_string())?;
        let v: Value = serde_json::from_slice(&bytes)
            .map_err(|_| "This subagent's log can't be read.".to_string())?;
        saved_log(v).ok_or_else(|| "This subagent's log can't be read.".to_string())
    }

    /// With Settings › Subagents' auto-merge on, merges each finished worktree writer once its
    /// chat's folder is free (called when a subagent ends and after a manual merge). One pass runs
    /// at a time and merges one by one; each writer is tried once, and one that doesn't apply keeps
    /// its "Merge into chat" button and says why on its card.
    fn auto_merge(&self) {
        if !(self.inner.settings)().auto_merge {
            return;
        }
        {
            let st = self.state();
            let any_ready = st.subs.iter().any(|(id, s)| {
                !s.auto_tried
                    && s.info.hub.as_deref().is_some_and(|h| h.merge == "ready")
                    && folder_busy(&st, &s.chat_folder, id).is_none()
            });
            if !any_ready {
                return;
            }
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let _pass = this
                .inner
                .auto_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            loop {
                if !(this.inner.settings)().auto_merge {
                    break;
                }
                let next = {
                    let mut st = this.state();
                    let id = st
                        .subs
                        .iter()
                        .find(|(id, s)| {
                            !s.auto_tried
                                && s.info.hub.as_deref().is_some_and(|h| h.merge == "ready")
                                && folder_busy(&st, &s.chat_folder, id).is_none()
                        })
                        .map(|(id, _)| id.clone());
                    if let Some(s) = id.as_ref().and_then(|id| st.subs.get_mut(id)) {
                        s.auto_tried = true;
                    }
                    id
                };
                let Some(id) = next else { break };
                let result = this.merge_once(&id);
                let mut st = this.state();
                let Some(s) = st.subs.get_mut(&id) else {
                    continue;
                };
                let note = match &result {
                    Ok(msg) => {
                        let text = match msg.find("Its worktree folder couldn't be removed") {
                            Some(i) => format!("Merged automatically. {}", &msg[i..]),
                            None => "Merged automatically.".to_string(),
                        };
                        Some((text, false))
                    }
                    // The folder got busy (a writer started, or the owner is merging another
                    // writer): try again when that ends.
                    Err(e) if e == BUSY_WRITER || e == BUSY_MERGE => {
                        s.auto_tried = false;
                        None
                    }
                    // The owner merged, or is merging, this one by hand: that outcome stands.
                    Err(e)
                        if e == ALREADY_MERGED
                            || e == ALREADY_MERGING
                            || s.info.hub.as_deref().is_some_and(|h| h.merge != "ready") =>
                    {
                        None
                    }
                    Err(e) => Some((format!("Not merged automatically: {e}"), true)),
                };
                if let (Some((text, failed)), Some(h)) = (note, s.info.hub.as_mut()) {
                    h.merge_note = Some(text);
                    h.merge_failed = failed;
                    this.upsert(&mut st, &id);
                    this.save_log_async(&st, &id);
                }
                evict_ended(&mut st);
            }
        });
    }

    /// The card's "Merge into chat" (owner only: `merge_subagent`; the agents' tools can't reach
    /// it). Afterwards auto-merge gets another go, as writers it skipped may now be mergeable.
    pub fn merge_into_chat(&self, id: &str) -> Result<String, String> {
        let result = self.merge_once(id);
        if result.is_ok() {
            evict_ended(&mut self.state());
        }
        self.auto_merge();
        result
    }

    /// Merges a finished worktree writer's changes into its chat's folder, once. Refuses while
    /// the folder is busy (`folder_busy`). Called by `merge_into_chat` and `auto_merge`.
    fn merge_once(&self, id: &str) -> Result<String, String> {
        let (path, folder, start) = {
            let mut st = self.state();
            let s = st.subs.get_mut(id).ok_or(
                "This subagent isn't in this app session any more; its branch keeps its work.",
            )?;
            let merge_state = s.info.hub.as_deref().map(|h| h.merge.clone());
            match merge_state.as_deref() {
                Some("ready") => {}
                Some("merged") => return Err(ALREADY_MERGED.into()),
                Some("merging") => return Err(ALREADY_MERGING.into()),
                _ => return Err("Only a finished writer in its own worktree can be merged.".into()),
            }
            let chat_folder = s.chat_folder.clone();
            // A writer still editing the chat's folder could be half-way through a file, and two
            // merges at once would apply over each other.
            if let Some(why) = folder_busy(&st, &chat_folder, id) {
                return Err(why.into());
            }
            let s = st.subs.get_mut(id).ok_or("This subagent is gone.")?;
            if let Some(h) = s.info.hub.as_mut() {
                h.merge = "merging".into();
            }
            let out = (
                s.cwd.to_string_lossy().into_owned(),
                chat_folder,
                s.worktree_start.clone().unwrap_or_default(),
            );
            self.upsert(&mut st, id);
            out
        };
        // Back to "ready" unless the merge finished: a failure or a panic leaves it mergeable.
        struct Settle<'a> {
            subs: &'a Subagents,
            id: &'a str,
            merged: bool,
        }
        impl Drop for Settle<'_> {
            fn drop(&mut self) {
                let mut st = self.subs.state();
                if let Some(h) = st.subs.get_mut(self.id).and_then(|s| s.info.hub.as_mut()) {
                    h.merge = if self.merged { "merged" } else { "ready" }.into();
                    if self.merged {
                        // An older "Not merged automatically" no longer holds.
                        h.merge_note = None;
                        h.merge_failed = false;
                    }
                }
                self.subs.upsert(&mut st, self.id);
                if self.merged {
                    self.subs.save_log_async(&st, self.id);
                }
            }
        }
        let mut settle = Settle {
            subs: self,
            id,
            merged: false,
        };
        let result = (self.inner.merge)(&path, &folder, &start);
        settle.merged = result.is_ok();
        drop(settle);
        result
    }

    /// The owner's Stop in the subagent's tab.
    pub fn cancel_by_owner(&self, id: &str) -> bool {
        let live = self.state().subs.get(id).is_some_and(|s| !s.ended);
        if live {
            self.stop(id, "Stopped by the owner.");
        }
        live
    }
}

/// Ended subagents kept in memory; older ones are read back from their saved logs.
const MAX_ENDED_IN_MEMORY: usize = 30;

/// Drops the oldest ended subagents beyond `MAX_ENDED_IN_MEMORY`, so a long session doesn't
/// keep every subagent's events (the app's idle RAM target). Never evicts a worktree writer
/// whose merge is still pending (`ready`) or running (`merging`).
fn evict_ended(st: &mut State) {
    let mut ended: Vec<(Instant, String)> = st
        .subs
        .iter()
        .filter(|(_, s)| {
            s.ended
                && !s
                    .info
                    .hub
                    .as_deref()
                    .is_some_and(|h| matches!(h.merge.as_str(), "ready" | "merging"))
        })
        .map(|(id, s)| (s.started_at, id.clone()))
        .collect();
    if ended.len() > MAX_ENDED_IN_MEMORY {
        ended.sort();
        for (_, id) in &ended[..ended.len() - MAX_ENDED_IN_MEMORY] {
            st.subs.remove(id);
        }
    }
}

/// What the parent gets back once a subagent has ended.
fn outcome(s: &Sub) -> String {
    let name = &s.model.label;
    if s.info.status == "done" {
        let answer = s.answer.as_deref().unwrap_or_default();
        let count = answer.chars().count();
        let body: String = answer.chars().take(MAX_ANSWER_CHARS).collect();
        let cut = if count > MAX_ANSWER_CHARS {
            format!("\n\n[Answer cut at {MAX_ANSWER_CHARS} of {count} characters.]")
        } else {
            String::new()
        };
        format!("Subagent {} ({name}) finished.\n\n{body}{cut}", s.info.id)
    } else {
        let why = s
            .stop_reason
            .as_deref()
            .or(s.error.as_deref())
            .unwrap_or("It failed.");
        format!("Subagent {} ({name}) didn't finish: {why}", s.info.id)
    }
}

/// The subagent's prompt: who it works for, that it is read only, and its task.
fn brief(role: &str, task: &str) -> String {
    // The task comes first: the CLIs title a session by its first line, and these sessions show
    // in the sidebar (owner, 2026-12-20), so the title says what the subagent was asked.
    let rules = if matches!(role, "coder" | "writer") {
        "You may edit, create and delete files in this folder to do the task above, but don't commit, "
            .to_string()
            + "push, switch branches or touch git otherwise, and don't run destructive commands. Other "
            + "agents may be working in the same repo: change only what the task needs. End with a short "
            + "summary of what you changed (files and why)"
    } else {
        "You are read only: read files and run read-only commands, but don't edit, create or delete "
            .to_string()
            + "anything. If a command is refused, read the files directly instead. End with a clear, "
            + "concise final answer"
    };
    format!(
        "{task}\n\n---\nYou are a {role} subagent working for another AI agent through Central. {rules}: it is handed back to the agent that asked, which sees nothing else you write."
    )
}

fn enabled_settings(f: &SettingsFn) -> Result<SubagentSettings, String> {
    let s = f();
    if s.enabled {
        Ok(s)
    } else {
        Err("Subagents are turned off in Central's Settings › Subagents.".into())
    }
}

fn arg_str<'a>(args: &'a Value, name: &str) -> Result<&'a str, String> {
    args[name]
        .as_str()
        .ok_or_else(|| format!("Missing `{name}`."))
}

/// Appends to a log, merging text and thinking deltas into the event before them.
fn push_log(log: &mut Vec<ProviderEvent>, event: ProviderEvent) {
    if let (Some(ProviderEvent::TextDelta { text: a }), ProviderEvent::TextDelta { text: b })
    | (
        Some(ProviderEvent::ThinkingDelta { text: a }),
        ProviderEvent::ThinkingDelta { text: b },
    ) = (log.last_mut(), &event)
    {
        a.push_str(b);
    } else if log.len() < MAX_LOG_EVENTS || event.is_terminal() {
        log.push(event);
    }
}

fn events_json(events: &[ProviderEvent]) -> Vec<Value> {
    events
        .iter()
        .filter_map(|e| serde_json::to_value(e).ok())
        .collect()
}

pub fn valid_sub_id(id: &str) -> bool {
    id.strip_prefix("hub-")
        .is_some_and(|h| h.len() == 12 && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Saves an ended subagent's log (`<dir>/<id>.json`) and keeps the newest `MAX_SAVED_LOGS`.
fn save_log(dir: &Path, id: &str, log: &SubagentLog) {
    let Ok(bytes) = serde_json::to_vec(log) else {
        return;
    };
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let tmp = dir.join(format!("{id}.json.tmp"));
    if std::fs::write(&tmp, &bytes).is_ok() {
        let _ = std::fs::rename(&tmp, dir.join(format!("{id}.json")));
    }
    let mut logs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_str()
                .is_some_and(|n| n.starts_with("hub-") && n.ends_with(".json"))
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if logs.len() > MAX_SAVED_LOGS {
        logs.sort();
        for (_, p) in &logs[..logs.len() - MAX_SAVED_LOGS] {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Reads a saved log back. Events are kept as the UI's JSON, so they are passed on as they are.
fn saved_log(v: Value) -> Option<SubagentLog> {
    #[derive(serde::Deserialize)]
    struct Raw {
        subagent: Value,
        events: Vec<Value>,
        seq: u64,
    }
    let raw: Raw = serde_json::from_value(v).ok()?;
    Some(SubagentLog {
        subagent: subagent_from_json(&raw.subagent)?,
        events: raw.events,
        seq: raw.seq,
    })
}

fn subagent_from_json(v: &Value) -> Option<Subagent> {
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let hub = &v["hub"];
    Some(Subagent {
        id: v["id"].as_str()?.to_string(),
        agent_type: s("agentType"),
        description: s("description"),
        status: s("status"),
        started_ms: v["startedMs"].as_u64().unwrap_or(0),
        activity: s("activity"),
        background: false,
        hub: hub.is_object().then(|| {
            Box::new({
                let h = |k: &str| hub[k].as_str().unwrap_or_default().to_string();
                HubSubagentInfo {
                    model_key: h("modelKey"),
                    model: h("model"),
                    provider: h("provider"),
                    role: h("role"),
                    access: h("access"),
                    place: h("place"),
                    tokens: hub["tokens"].as_u64().unwrap_or(0),
                    brief: h("brief"),
                    branch: hub["branch"].as_str().map(str::to_string),
                    // A saved log can't be merged: only a live subagent knows its worktree.
                    merge: if h("merge") == "merged" {
                        "merged".into()
                    } else {
                        "none".into()
                    },
                    merge_note: hub["mergeNote"].as_str().map(str::to_string),
                    merge_failed: hub["mergeFailed"].as_bool().unwrap_or(false),
                }
            })
        }),
    })
}

/// Subagent sessions by the CLI's own session id, with the sidebar's label for them
/// ("subagent · reviewer · Haiku 5.5"). They are ordinary chats the owner can open and continue
/// (owner, 2026-12-20: subagent chats show in the sidebar). Saved in `<dir>/sessions.json`,
/// loaded at startup by `load_sessions`, read by `chats::ChatsState::list` for `via`.
static SESSIONS: LazyLock<Mutex<VecDeque<(String, String)>>> = LazyLock::new(Default::default);
/// Labels kept; the oldest go first.
const MAX_SESSION_LABELS: usize = 2000;

fn label_session(dir: &Path, session_id: &str, label: &str) {
    let mut list = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    if list.iter().any(|(id, l)| id == session_id && l == label) {
        return;
    }
    list.retain(|(id, _)| id != session_id);
    list.push_back((session_id.to_string(), label.to_string()));
    while list.len() > MAX_SESSION_LABELS {
        list.pop_front();
    }
    if let Ok(bytes) = serde_json::to_vec(&*list) {
        let _ = std::fs::create_dir_all(dir);
        let tmp = dir.join("sessions.json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, dir.join("sessions.json"));
        }
    }
}

/// Reads the subagent session labels (oldest first); called once at startup.
pub fn load_sessions(data_dir: &Path) {
    let path = data_dir.join("subagents").join("sessions.json");
    if let Ok(bytes) = std::fs::read(path)
        && let Ok(list) = serde_json::from_slice::<Vec<(String, String)>>(&bytes)
    {
        SESSIONS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(list);
    }
}

/// The sidebar labels of subagent sessions, by session id.
pub fn session_labels() -> HashMap<String, String> {
    SESSIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .cloned()
        .collect()
}

/// Starts a subagent on the real CLIs through the same builders as a new chat
/// (`chats::runs::plan_new*`), in `cwd`: read only (Plan mode / read-only sandbox), or for a
/// writer Accept edits (workspace-write for Codex). Its session is saved like any chat's.
fn launch_real(
    app: &AppHandle,
    model: &SubagentModel,
    cwd: &Path,
    prompt: &str,
    write: bool,
) -> Result<Launched, String> {
    use crate::chats::runs;
    use crate::providers::credentials::WindowsCredentialStore;
    use crate::providers::process::{self, Limits};

    let chats = app.state::<crate::chats::ChatsState>();
    let chat_runs = app.state::<runs::ChatRuns>();
    let roots = &chats.roots;
    let folder = cwd
        .to_str()
        .ok_or("This chat's folder has a name the hub can't pass on.")?;
    let mode = if write {
        PermissionMode::AcceptEdits
    } else {
        PermissionMode::Plan
    };
    let failed = |e: std::io::Error| format!("Couldn't start {}: {e}.", model.label);
    let (kind, rest) = model
        .key
        .split_once(':')
        .ok_or("That model key isn't valid.")?;
    let (task, tool, source) = match kind {
        "claude" => {
            let (cmd, parser) = runs::plan_new(
                roots,
                runs::find_claude(&roots.home),
                &[],
                Tool::ClaudeCode,
                rest,
                None,
                Some(folder),
                prompt,
                mode,
            )?;
            (
                process::start(cmd, parser, Limits::default()).map_err(failed)?,
                Tool::ClaudeCode,
                None,
            )
        }
        "agy" => {
            let families = runs::agy_models(roots, &chat_runs)?;
            let family = families
                .iter()
                .find(|f| f.id == rest)
                .ok_or("That Antigravity model isn't installed any more.")?;
            let (cmd, parser) = runs::plan_new(
                roots,
                None,
                &families,
                Tool::Antigravity,
                rest,
                catalog::agy_effort(family),
                Some(folder),
                prompt,
                mode,
            )?;
            (
                process::start_interactive_plain(cmd, parser, Limits::default()).map_err(failed)?,
                Tool::Antigravity,
                None,
            )
        }
        "codex" => {
            let (cmd, parser) = runs::plan_new_codex(
                roots,
                &WindowsCredentialStore,
                &runs::codex_models(&chat_runs, false)?,
                rest,
                None,
                Some(folder),
                prompt,
                mode,
            )?;
            (
                process::start_interactive_plain(cmd, parser, Limits::default()).map_err(failed)?,
                Tool::Codex,
                None,
            )
        }
        "local" | "api" => {
            let (source, name) = rest.split_once(':').ok_or("That model key isn't valid.")?;
            let (cmd, parser, backend) = runs::plan_new_local(
                roots,
                runs::find_claude(&roots.home),
                &runs::current_local_sources(roots),
                source,
                name,
                runs::Engine::ClaudeCode,
                Some(folder),
                prompt,
                mode,
                &WindowsCredentialStore,
            )?;
            // The session remembers its local model, so it reopens and continues on it (as a
            // chat started on it would, `chats::runs::launch`).
            let app = app.clone();
            let mut parser = parser;
            let parser: crate::providers::process::LineParser = Box::new(move |line: &str| {
                let events = parser(line);
                for e in &events {
                    if let ProviderEvent::Started { session_id, .. } = e
                        && !session_id.is_empty()
                    {
                        let chats = app.state::<crate::chats::ChatsState>();
                        if let Err(e) = chats.backends.set(session_id, backend.clone()) {
                            eprintln!("central-hub: couldn't save a subagent's model ({e})");
                        }
                    }
                }
                events
            });
            (
                process::start(cmd, parser, Limits::default()).map_err(failed)?,
                Tool::ClaudeCode,
                Some(source.to_string()),
            )
        }
        _ => return Err("That model key isn't valid.".into()),
    };
    let hold: Option<Box<dyn Send>> = if source.as_deref() == Some("strata") {
        Some(Box::new(
            crate::providers::strata_runtime::StrataUse::try_new(app.clone())?,
        ))
    } else {
        None
    };
    Ok(Launched {
        task,
        meter: runs::chat_meter(tool, source.as_deref(), model.label.clone()),
        hold,
    })
}

/// A worktree for a second writer, from the chat's folder on its current branch (T-101's
/// `worktrees::create`: a new `hub/` branch, nothing forced): its path, branch and first commit.
fn make_worktree(
    app: &AppHandle,
    folder: &Path,
    title: &str,
) -> Result<(PathBuf, String, String), String> {
    use crate::workspace::git::run_git_with_timeout;
    let wait = Duration::from_secs(10);
    let branch = run_git_with_timeout(folder, ["branch", "--show-current"], wait)?;
    let base = branch.stdout.trim().to_string();
    if !branch.success() || base.is_empty() {
        return Err("This chat's folder isn't on a branch (or isn't a git repository).".into());
    }
    let chats = app.state::<crate::chats::ChatsState>();
    let folder_str = folder
        .to_str()
        .ok_or("This chat's folder has an odd name.")?;
    let made = crate::chats::worktrees::create(&chats.worktrees, folder_str, &base, title)?;
    let path = PathBuf::from(&made.worktree.path);
    let head = run_git_with_timeout(&path, ["rev-parse", "HEAD"], wait)?;
    let start = head.stdout.trim().to_string();
    if !head.success() || start.len() != 40 {
        return Err("Couldn't read the new worktree's first commit.".into());
    }
    Ok((path, made.worktree.branch, start))
}

/// "Merge into chat": applies a writer's worktree to the chat's folder
/// (`worktrees::apply_to_folder`), then removes the worktree folder; its branch stays as a copy.
fn merge_worktree(
    app: &AppHandle,
    path: &str,
    folder: &Path,
    start: &str,
) -> Result<String, String> {
    let chats = app.state::<crate::chats::ChatsState>();
    let folder_str = folder
        .to_str()
        .ok_or("This chat's folder has an odd name.")?;
    let done = crate::chats::worktrees::apply_to_folder(&chats.worktrees, path, folder_str, start)?;
    match crate::chats::worktrees::remove(&chats.worktrees, path, &|_| None) {
        Ok(_) => Ok(done),
        Err(e) => Ok(format!(
            "{done} Its worktree folder couldn't be removed ({e})."
        )),
    }
}

/// Settings › Subagents' model list (blocking work: it may probe local servers).
#[tauri::command]
pub async fn list_subagent_models(app: AppHandle) -> Result<Vec<SubagentModel>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let chats = app.state::<crate::chats::ChatsState>();
        let runs = app.state::<crate::chats::runs::ChatRuns>();
        catalog::catalog(&chats.roots, &runs)
    })
    .await
    .map_err(|e| e.to_string())
}

/// A subagent's row and conversation for its tab.
#[tauri::command]
pub fn get_subagent_log(
    subs: tauri::State<'_, Subagents>,
    subagent_id: String,
) -> Result<SubagentLog, String> {
    subs.log(&subagent_id)
}

/// The owner's "Merge into chat" on a finished writer that worked in its own worktree.
#[tauri::command]
pub async fn merge_subagent(app: AppHandle, subagent_id: String) -> Result<String, String> {
    if !valid_sub_id(&subagent_id) {
        return Err("That isn't a subagent id.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        app.state::<Subagents>().merge_into_chat(&subagent_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The owner's Stop on a subagent; false when it had already ended.
#[tauri::command]
pub fn cancel_subagent(subs: tauri::State<'_, Subagents>, subagent_id: String) -> bool {
    valid_sub_id(&subagent_id) && subs.cancel_by_owner(&subagent_id)
}

#[cfg(test)]
mod tests;
