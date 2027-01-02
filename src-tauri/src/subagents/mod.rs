//! Subagents on any model (T-130). A chat's agent (Claude Code, Codex or Antigravity) gets the
//! hub agents tools (`parent.rs`, armed from `chats::runs::cli_start`) and can start another
//! model as a subagent through them (`server.rs`). The hub runs each subagent with the
//! chat adapters it already has, in the chat's folder, in its own process tree; shows it in the
//! parent chat's Team row (`ProviderEvent::Subagent` with `hub` set) and in its own tab
//! (`subagent-event`, `get_subagent_log`); and applies the chat's team from the Roster
//! (`team.rs`): which members, how many at once, the token budget. Near the budget's end members
//! write a handoff and the owner chooses how to go on (`budget_choice`). Subagents never get the
//! tools themselves, so they can't start subagents.

pub mod catalog;
mod context_guard;
pub mod diff;
pub(crate) mod own_agents;
pub mod parent;
pub mod quota;
pub mod server;
pub mod team;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::chats::model::Tool;
use crate::providers::process::{CliCommand, LineParser};
use crate::providers::{
    Effort, HubSubagentInfo, PermissionMode, ProviderEvent, RunningTask, Subagent, Usage, now_ms,
};
use crate::rules::deliver::{Job, arm_subagent};
use crate::store::io::{load_or_default, write_atomic_verified};
use crate::store::model::{BudgetOut, MemberPermissions, RosterPreset, SubagentSettings};
use catalog::SubagentModel;

/// Events kept per subagent for its tab; text deltas are merged, so this is plenty.
const MAX_LOG_EVENTS: usize = 3000;
/// The longest answer handed back to the parent; the whole of it stays in the tab.
const MAX_ANSWER_CHARS: usize = 16_000;
const MAX_TASK_CHARS: usize = 60_000;
const MAX_TITLE_CHARS: usize = 80;
/// Every wait that ends early costs the parent a whole turn that rereads its context, so the
/// default is long; it stays under the 5 minutes a Claude prompt cache lives, so the next turn
/// still reads that context from the cache.
const DEFAULT_WAIT_SECS: u64 = 240;
/// For Antigravity, whose own limit on a tool call isn't known (Claude Code's and Codex's are
/// raised in `parent.rs`).
const ANTIGRAVITY_WAIT_SECS: u64 = 90;
const MAX_WAIT_SECS: u64 = 300;
/// Subagents one parent run may start in all, a stop for a looping agent.
const MAX_SUBS_PER_PARENT: usize = 40;
/// Saved subagent logs kept on disk (newest).
const MAX_SAVED_LOGS: usize = 200;
/// Chats kept in `budgets.json` (newest updated).
const MAX_BUDGET_CHATS: usize = 2000;
/// Recent tool steps retained per subagent for building compact handoffs.
const MAX_HANDOFF_STEPS: usize = 20;
/// Maximum automatic context-limit handoff resets per subagent task (prevents loops).
const MAX_AUTO_CONTEXT_RESETS: u8 = 2;
/// Which chat started which subagent, kept in `chats.json` (newest).
const MAX_CHAT_LINKS: usize = 5000;
/// Why a member was ended by the budget; what `finish_locked` keeps a handoff for the owner on.
const BUDGET_REASON: &str = "The team's token budget for this chat is used up.";
/// Sent into a member's running reply near the end of the budget (`wrap_up`). `split_handoff`
/// reads the marker back, so finished work isn't mistaken for a handoff.
const WRAP_UP_TEXT: &str = "The team's token budget for this chat is almost used up, so stop using \
tools now. If your task is already finished, give your final answer. Otherwise reply with a \
handoff: a first line that says only HANDOFF, then what is done, what is left, which files you \
changed, and anything the next agent must know. Keep it under 300 words.";
/// Maximum folders and merged branches per folder kept in `unchecked_merges`.
const MAX_UNCHECKED_FOLDERS: usize = 64;
const MAX_UNCHECKED_BRANCHES: usize = 20;

/// Why creating a git worktree for a writer failed. `NotGitRepo` lets non-git folders fall back
/// to in-folder editing (one writer at a time) while every git repo always uses isolated worktrees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorktreeError {
    NotGitRepo,
    Other(String),
}

/// Read-only inspection of a failed/stopped writer's worktree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInspection {
    pub has_changes: bool,
    pub summary: String,
}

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

/// A conversation's team as the chat view shows it. Mirrors `ChatTeamStatus` in `src/chats/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTeamStatus {
    /// The roster id it was started with, "none", or null when it follows the default team.
    pub team: Option<String>,
    pub used_tokens: u64,
    pub limit_tokens: u64,
    /// Work the budget cut short, waiting for the owner's `BudgetChoice`.
    pub pending: Vec<team::Pending>,
}

/// How to go on once a chat's team budget ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BudgetChoice {
    /// More tokens for this chat, and the same members go on.
    Add,
    /// The chat's own model finishes.
    Lead,
    /// The members go on after the owner resets the chat with a handoff.
    Fresh,
    /// The owner carries on by themselves.
    Dismiss,
}

/// Whether one team member can work now, for the Roster and the new-chat panel. Mirrors
/// `MemberStatus` in `src/roster/api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberStatus {
    pub agent_id: String,
    /// "ready", "notFound" (its tool doesn't list the model) or "unavailable".
    pub state: &'static str,
    /// Why it can't work.
    pub reason: Option<String>,
    pub in_chats: bool,
    pub paid: bool,
    /// Its plan's tightest window, 0 to 100; null for local and billed models.
    pub quota_left: Option<f64>,
    pub exhausted: bool,
}

/// Finding and suggesting extensions (`extensions::suggest`, T-211), served here because every
/// chat's agent already reaches this server with its own token.
struct ExtensionTools {
    enabled: Box<dyn Fn() -> bool + Send + Sync>,
    call: ExtensionCall,
}
type ExtensionCall = Box<
    dyn Fn(&crate::extensions::suggest::Caller, &str, &Value) -> Result<String, String>
        + Send
        + Sync,
>;

/// Giving a chat its own branch (`chats::moves`, T-228), served here for the same reason.
struct BranchTool {
    offer: BranchOffer,
    call: BranchCall,
}
/// Whether a reply in this folder gets the tool, and if so whether the folder is the chat's own.
type BranchOffer = Box<dyn Fn(&Path) -> Option<bool> + Send + Sync>;
/// Moves the calling chat; returns its new folder and what to tell the agent.
type BranchCall = Box<
    dyn Fn(&crate::extensions::suggest::Caller, &Value) -> Result<(String, String), String>
        + Send
        + Sync,
>;

/// Which of the server's tools a reply has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ToolSets {
    pub team: bool,
    pub extensions: bool,
    pub branch: bool,
    /// With `branch`: the chat has its own folder already, so the rule is another one.
    pub own_folder: bool,
}

type SettingsFn = Box<dyn Fn() -> SubagentSettings + Send + Sync>;
/// The team a chat uses: its own by id, else the default one; `None` for "No team".
type TeamFn = Box<dyn Fn(Option<&str>) -> Option<RosterPreset> + Send + Sync>;
/// Puts a message into a member's running reply: (its CLI session, the text). False when its tool
/// can't take one right now.
type SteerFn = Arc<dyn Fn(&str, &str) -> bool + Send + Sync>;
type CatalogFn = Box<dyn Fn() -> Vec<SubagentModel> + Send + Sync>;
/// Reads current provider quota snapshots (cached; no extra CLI runs unless stale).
type QuotaFn = Box<dyn Fn() -> Vec<crate::usage::model::ProviderQuota> + Send + Sync>;
type LaunchFn = Box<dyn Fn(&LaunchSpec) -> Result<Launched, String> + Send + Sync>;
/// Makes a worktree for a writer from the chat's folder: (path, branch, start commit).
type WorktreeFn =
    Box<dyn Fn(&Path, &str) -> Result<(PathBuf, String, String), WorktreeError> + Send + Sync>;
/// Inspects a worktree (`path`, `start_commit`) for uncommitted or ahead-of-start changes
/// before keeping or auto-cleaning it.
type InspectWorktreeFn = Box<dyn Fn(&Path, &str) -> WorktreeInspection + Send + Sync>;
/// Removes a worktree made for a writer that failed with no changes or couldn't start.
type DiscardFn = Box<dyn Fn(&Path) + Send + Sync>;
/// "Merge into chat": applies a writer's worktree (path, start commit) to the chat's folder.
type MergeFn = Box<dyn Fn(&str, &Path, &str) -> Result<String, String> + Send + Sync>;
/// Whether a merged writer's changes are gone from the chat's folder again: (folder, the
/// worktree's start commit, its branch).
type UndoneFn = Box<dyn Fn(&Path, &str, &str) -> bool + Send + Sync>;
/// Sends an event to the UI (`chat-event` or `subagent-event`); a no-op in tests.
type EmitFn = Box<dyn Fn(&str, Value) + Send + Sync>;
/// Records a subagent's usage step (ledger, Usage screen); a no-op in tests.
type UsageFn = Box<dyn Fn(&str, &crate::usage::MeterDelta) + Send + Sync>;

/// What one subagent run starts with.
pub struct LaunchSpec {
    pub model: SubagentModel,
    pub cwd: PathBuf,
    pub prompt: String,
    pub job: Job,
    /// What it may do without asking (T-209).
    pub mode: PermissionMode,
    /// How hard it should think; the nearest level its model offers is used.
    pub effort: Option<Effort>,
    /// A follow-up (T-135): the session it goes on with, and how many tokens that already holds.
    pub resume: Option<String>,
    pub history: u64,
}

/// A started subagent run and what meters it.
pub struct Launched {
    pub task: RunningTask,
    pub meter: crate::usage::RunMeter,
    /// Keeps a Strata model from its idle stop while the subagent runs.
    pub hold: Option<Box<dyn Send>>,
    /// The rules it was given (T-133), listed in its tab.
    pub rules: Vec<crate::rules::RuleSource>,
    /// Asks it to wrap up when the budget runs low; `None` when its tool can't be reached.
    pub steer: Option<SteerFn>,
}

/// What `Inner::prepare` needs to ready a subagent's model.
pub struct PrepareSpec {
    pub id: String,
    pub model_key: String,
    pub role: String,
    pub title: String,
}

type PrepareFn =
    Box<dyn Fn(&PrepareSpec, &AtomicBool, &dyn Fn(&str)) -> Result<(), String> + Send + Sync>;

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
    /// Readies a local model before its launch; unset in most tests.
    prepare: std::sync::OnceLock<PrepareFn>,
    /// Set by `new`; unset in most tests.
    extensions: std::sync::OnceLock<ExtensionTools>,
    /// Set by `new`; unset in most tests.
    branch: std::sync::OnceLock<BranchTool>,
    settings: SettingsFn,
    team: TeamFn,
    catalog: CatalogFn,
    quotas: QuotaFn,
    launch: LaunchFn,
    emit: EmitFn,
    usage: UsageFn,
    worktree: WorktreeFn,
    inspect_worktree: InspectWorktreeFn,
    merge: MergeFn,
    undone: UndoneFn,
    discard: DiscardFn,
    /// Held by the one auto-merge pass at a time, so automatic merges never overlap.
    auto_lock: Mutex<()>,
    /// Serializes background log saves and tracks the highest saved `seq` per subagent id so
    /// a later merge update never races with or loses to `finish_locked`'s write.
    save_lock: Mutex<HashMap<String, u64>>,
    /// Serializes background writes to `budgets.json` and skips stale snapshots (`gen < saved`).
    budget_save_lock: Mutex<u64>,
    /// The same for `chats.json`.
    links_save_lock: Mutex<u64>,
    /// The same for `chat-teams.json`.
    teams_save_lock: Mutex<u64>,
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
    /// Persisted per-chat subagent token usage by session id (loaded from `budgets.json`).
    budgets: HashMap<String, u64>,
    /// Recency order of chat session ids in `budgets` for bounding file size.
    budget_order: VecDeque<String>,
    /// Monotonic generation for `budgets.json` writes so out-of-order threads never overwrite newer totals.
    budget_gen: u64,
    /// Temporary cooldown per provider pool after a subagent fails with a quota/rate-limit error.
    cooldowns: HashMap<&'static str, Instant>,
    /// Monotonic counter incremented on every successful worktree merge, so a `qa` subagent
    /// only clears merges that had already landed before it launched.
    merge_gen: u64,
    /// Merged writers per normalized `chat_folder` that have not been checked together in the
    /// chat folder yet (bounded by `MAX_UNCHECKED_FOLDERS` / `MAX_UNCHECKED_BRANCHES`).
    unchecked_merges: HashMap<String, Vec<UncheckedMerge>>,
    /// `(subagent id, chat session id)`, oldest first: what a chat's cost includes (T-135).
    chat_links: VecDeque<(String, String)>,
    /// Counts changes to `chat_links`, so an older save never replaces a newer one.
    links_gen: u64,
    /// Each chat's team, added budget and waiting handoffs (`chat-teams.json`, T-144).
    chat_teams: team::ChatTeams,
    /// The team of a new chat's run, until its session has an id.
    run_teams: HashMap<String, String>,
    teams_gen: u64,
}

/// A writer's merge that nobody has tested in the chat's folder yet. It goes when a `qa`
/// subagent finishes after it, and is left out while its changes are undone (`unchecked_branches`).
#[derive(Clone)]
struct UncheckedMerge {
    branch: String,
    /// The worktree's start commit: what the writer's changes are measured from.
    start: String,
    merge_gen: u64,
}

struct Parent {
    run_id: String,
    cwd: PathBuf,
    tool: Tool,
    mode: PermissionMode,
    /// Active chat session id to attribute new subagent tokens to (`None` until `Started` on a new chat).
    budget_chat_id: Option<String>,
    /// All session ids sharing this chat's subagent token budget (since the last context reset).
    budget_ids: Vec<String>,
    /// Tokens spent during a brand-new chat's first reply before `bind_parent_chat` runs.
    unbound_tokens: u64,
    started: usize,
    /// The team picked for this chat; `None` follows the default one.
    team: Option<String>,
    /// The tools this reply got.
    has: ToolSets,
    /// True during a `hub_use_branch` call: a subagent started now would work in the old folder.
    moving: bool,
}

struct Sub {
    info: Subagent,
    parent_token: String,
    parent_run: String,
    model: SubagentModel,
    /// Its roster row: the id, and how many of it may work at once.
    member_id: String,
    member_count: usize,
    cwd: PathBuf,
    /// Original user/parent task text (without role wrapper or handoff prefix).
    original_task: String,
    prompt: String,
    /// Runs on this PC's GPU (Ollama, Strata): one such subagent at a time.
    gpu: bool,
    launched: bool,
    ended: bool,
    events: Vec<ProviderEvent>,
    seq: u64,
    text: String,
    /// Compact list of recent tool steps, used to build a handoff if it stops or resets.
    steps: Vec<String>,
    answer: Option<String>,
    error: Option<String>,
    /// Why it was stopped, when the hub or the agent stopped it.
    stop_reason: Option<String>,
    cancel: Option<Box<dyn Fn() + Send>>,
    steer: Option<SteerFn>,
    /// The chat's team tokens when it was asked to wrap up; `None` until then.
    wrap_up: Option<u64>,
    /// The handoff it wrote itself when asked to.
    written_handoff: Option<String>,
    started_at: Instant,
    /// Steps its CLI refused (read-only mode), named when it ends without an answer.
    refused: usize,
    /// A writer: may edit files.
    write: bool,
    /// What it is started for: its tools and prompt (T-134).
    job: Job,
    mode: PermissionMode,
    effort: Option<Effort>,
    /// The session a follow-up goes on with, until it has been launched.
    resume: Option<String>,
    /// The most tokens one of its model calls held (a follow-up starts from its session's).
    /// Exact for tools that report each call, as Claude Code does for local models.
    context: u64,
    /// For a follow-up: the subagent whose session it goes on with.
    follows: Option<String>,
    /// Its own session in its CLI, for a later follow-up.
    session: Option<String>,
    /// The diff in its task, passed on to a subagent that continues it.
    diff: Option<diff::DiffText>,
    /// The chat's own folder (where a worktree writer's work is merged).
    chat_folder: PathBuf,
    /// For a writer in its own worktree: the worktree's start commit.
    worktree_start: Option<String>,
    /// True when this writer adopted an existing worktree via `continue_from` (may already hold
    /// partial edits on disk, so cancelling while queued or failing to launch must NOT discard it).
    adopted_worktree: bool,
    /// Summary of partial file edits in a failed/stopped writer's worktree.
    worktree_summary: Option<String>,
    /// True when a failed/stopped writer's worktree had zero changes and was auto-removed.
    worktree_cleaned: bool,
    /// Structured handoff built when a subagent fails, is stopped, or resets context.
    handoff: Option<String>,
    /// Set when a continuation subagent (`continue_from`) takes over this subagent's worktree.
    handed_off_to: Option<String>,
    /// True when the subagent failed due to a provider quota or rate-limit error.
    quota_failed: bool,
    /// How many automatic context-limit handoff resets this subagent has performed.
    auto_resets: u8,
    /// Snapshot of `State::merge_gen` taken when a `qa` subagent launches in `pump()`, so
    /// finishing only clears merges that were already in the folder before QA started.
    qa_merge_gen: Option<u64>,
    /// Auto-merge has already tried this writer.
    auto_tried: bool,
}

impl Subagents {
    /// The app's subagents: settings, model lists, launching and events go through the app.
    pub fn new(app: AppHandle, data_dir: &Path) -> Self {
        let a1 = app.clone();
        let a2 = app.clone();
        let a2b = app.clone();
        let a3 = app.clone();
        let a4 = app.clone();
        let a5 = app.clone();
        let a6 = app.clone();
        let a7 = app.clone();
        let a8 = app.clone();
        let a9 = app.clone();
        let (a10, a11) = (app.clone(), app.clone());
        let (a12, a13) = (app.clone(), app.clone());
        let subs = Self::with(
            data_dir.join("subagents"),
            Box::new(move || {
                a1.state::<crate::store::StoreState>()
                    .get_settings()
                    .subagents
            }),
            Box::new(move |id| {
                if id == Some(team::NO_TEAM) {
                    return None;
                }
                let store = a9.state::<crate::store::StoreState>();
                let default = store.get_settings().default_roster_id;
                let mut teams = store.list_rosters();
                // A deleted team falls back to the default one, and that to the first.
                let at = [id, default.as_deref()]
                    .into_iter()
                    .flatten()
                    .find_map(|id| teams.iter().position(|t| t.id == id))
                    .unwrap_or(0);
                (at < teams.len()).then(|| teams.swap_remove(at))
            }),
            Box::new(move || {
                let chats = a2.state::<crate::chats::ChatsState>();
                let runs = a2.state::<crate::chats::runs::ChatRuns>();
                catalog::catalog(&chats.roots, &runs, &|| installed_local(&a2))
            }),
            Box::new(move || {
                let chats = a2b.state::<crate::chats::ChatsState>();
                crate::usage::quota::read_provider_quotas(&chats.roots, &[])
            }),
            Box::new(move |spec| launch_real(&a3, spec)),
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
            Box::new(inspect_worktree_real),
            Box::new(move |path, folder, start| merge_worktree(&a6, path, folder, start)),
            Box::new(crate::chats::worktrees::merge_undone),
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
        );
        let _ = subs
            .inner
            .prepare
            .set(Box::new(move |spec, cancel, status| {
                prepare_real(&a8, spec, cancel, status)
            }));
        let _ = subs.inner.extensions.set(ExtensionTools {
            enabled: Box::new(move || {
                a10.state::<crate::store::StoreState>()
                    .get_settings()
                    .suggest_extensions
            }),
            call: Box::new(move |who, tool, args| {
                a11.state::<crate::extensions::suggest::Suggestions>()
                    .call(who, tool, args)
            }),
        });
        let _ = subs.inner.branch.set(BranchTool {
            offer: Box::new(move |cwd| crate::chats::moves::offers_tool(&a12, cwd)),
            call: Box::new(move |who, args| crate::chats::moves::use_branch(&a13, who, args)),
        });
        subs
    }

    // One argument per outside dependency, so tests can stand in for each.
    #[allow(clippy::too_many_arguments)]
    fn with(
        dir: PathBuf,
        settings: SettingsFn,
        team: TeamFn,
        catalog: CatalogFn,
        quotas: QuotaFn,
        launch: LaunchFn,
        emit: EmitFn,
        usage: UsageFn,
        worktree: WorktreeFn,
        inspect_worktree: InspectWorktreeFn,
        merge: MergeFn,
        undone: UndoneFn,
        discard: DiscardFn,
    ) -> Self {
        let mut st = State::default();
        for (chat_id, tokens) in load_budgets(&dir) {
            if !st.budgets.contains_key(&chat_id) {
                st.budget_order.push_back(chat_id.clone());
            }
            st.budgets.insert(chat_id, tokens);
        }
        st.chat_links = load_chat_links(&dir);
        st.chat_teams = team::load(&dir);
        Self {
            inner: Arc::new(Inner {
                dir,
                state: Mutex::new(st),
                changed: Condvar::new(),
                server: Mutex::new(None),
                prepare: std::sync::OnceLock::new(),
                extensions: std::sync::OnceLock::new(),
                branch: std::sync::OnceLock::new(),
                settings,
                team,
                catalog,
                quotas,
                launch,
                emit,
                usage,
                worktree,
                inspect_worktree,
                merge,
                undone,
                discard,
                auto_lock: Mutex::new(()),
                save_lock: Mutex::new(HashMap::new()),
                budget_save_lock: Mutex::new(0),
                links_save_lock: Mutex::new(0),
                teams_save_lock: Mutex::new(0),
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

    /// Whether the Roster's "Use the team in chats" is on now.
    pub(super) fn enabled(&self) -> bool {
        (self.inner.settings)().enabled
    }

    /// Keeps the team the owner picked for a chat, or for a new chat's run until it has an id.
    /// Called by `arm_parent`, and by `chats::runs` for a run that gets no team tools.
    pub fn remember_team(&self, run_id: &str, chat_id: Option<&str>, team: Option<&str>) {
        match (team, chat_id) {
            (Some(t), Some(chat)) => self.set_chat_team(chat, Some(t)),
            (Some(t), None) => {
                self.state().run_teams.insert(run_id.into(), t.into());
            }
            _ => {}
        }
    }

    /// Arms a chat run as a parent when chats use a team and `team` has a member for them, or when
    /// agents may suggest extensions (T-211), or it works in a shared project folder (T-228): registers a fresh token for `run_id` and wires `cmd`
    /// and its parser (`parent::arm`). Else, or when the server can't start, the run goes ahead
    /// without the tools. Called from `chats::runs::cli_start`.
    #[allow(clippy::too_many_arguments)]
    pub fn arm_parent(
        &self,
        tool: Tool,
        run_id: &str,
        mode: PermissionMode,
        chat_id: Option<String>,
        budget_ids: Vec<String>,
        team: Option<String>,
        cmd: &mut CliCommand,
        parser: LineParser,
    ) -> LineParser {
        // Remembered even when nothing is armed: "No team" is a choice too.
        self.remember_team(run_id, chat_id.as_deref(), team.as_deref());
        let has_team = self.enabled()
            && (self.inner.team)(team.as_deref())
                .is_some_and(|t| !team::chat_members(&t).is_empty());
        // Plan mode changes nothing, and in "Ask every time" only Claude Code can ask first.
        let may_move = mode != PermissionMode::Plan
            && (mode != PermissionMode::Ask || tool == Tool::ClaudeCode);
        let branch = may_move
            .then(|| self.inner.branch.get().and_then(|b| (b.offer)(&cmd.cwd)))
            .flatten();
        let has = ToolSets {
            team: has_team,
            extensions: self.extensions_enabled(),
            branch: branch.is_some(),
            own_folder: branch == Some(true),
        };
        if !matches!(
            tool,
            Tool::ClaudeCode | Tool::Codex | Tool::Antigravity | Tool::Grok
        ) || has == ToolSets::default()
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
        self.open_parent(
            run_id,
            &token,
            cmd.cwd.clone(),
            tool,
            mode,
            chat_id,
            budget_ids,
            team,
        );
        if let Some(p) = self.state().parents.get_mut(&token) {
            p.has = has;
        }
        // In "Ask every time", Claude Code asks the owner before each start (its own prompt).
        let ask_to_start = tool == Tool::ClaudeCode && mode == PermissionMode::Ask;
        parent::arm(tool, cmd, parser, token, url, &config, ask_to_start, has)
    }

    #[allow(clippy::too_many_arguments)]
    fn open_parent(
        &self,
        run_id: &str,
        token: &str,
        cwd: PathBuf,
        tool: Tool,
        mode: PermissionMode,
        chat_id: Option<String>,
        mut budget_ids: Vec<String>,
        team: Option<String>,
    ) {
        if let Some(cid) = chat_id.as_ref().filter(|s| !s.is_empty())
            && !budget_ids.iter().any(|x| x == cid)
        {
            budget_ids.push(cid.clone());
        }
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
                budget_chat_id: chat_id.filter(|s| !s.is_empty()),
                budget_ids,
                unbound_tokens: 0,
                started: 0,
                team,
                has: ToolSets {
                    team: true,
                    ..ToolSets::default()
                },
                moving: false,
            },
        );
    }

    /// The run's chat moved to Auto while it replied (T-209): writers started from here on follow it.
    pub fn switch_to_auto(&self, run_id: &str) {
        let mut st = self.state();
        if let Some(token) = st.by_run.get(run_id).cloned()
            && let Some(p) = st.parents.get_mut(&token)
        {
            p.mode = PermissionMode::Auto;
        }
    }

    /// Binds a brand-new chat's `session_id` once `Started` arrives, flushing any tokens spent
    /// earlier in that reply into the chat's persistent budget. Called from `chats::runs`.
    pub fn bind_parent_chat(&self, run_id: &str, session_id: &str) {
        if session_id.is_empty() {
            return;
        }
        let team = self.state().run_teams.remove(run_id);
        self.set_chat_team(session_id, team.as_deref());
        let snapshot = {
            let mut st = self.state();
            let Some(token) = st.by_run.get(run_id).cloned() else {
                return;
            };
            let Some(p) = st.parents.get_mut(&token) else {
                return;
            };
            p.budget_chat_id = Some(session_id.to_string());
            if !p.budget_ids.iter().any(|x| x == session_id) {
                p.budget_ids.push(session_id.to_string());
            }
            let unbound = std::mem::take(&mut p.unbound_tokens);
            self.link_to_chat(&mut st, &token, session_id);
            if unbound > 0 {
                record_budget_delta(&mut st, session_id, unbound);
                Some((st.budget_gen, budget_snapshot(&st)))
            } else {
                None
            }
        };
        if let Some((gen_id, entries)) = snapshot {
            self.save_budgets_async(gen_id, entries);
        }
    }

    /// Remembers which team a chat uses; `None` leaves it as it was. Called when a run is armed,
    /// or for a new session once it has its id, and by `chats::runs` for a new Plain chat.
    pub fn set_chat_team(&self, chat_id: &str, team: Option<&str>) {
        let Some(team) = team.filter(|_| !chat_id.is_empty()) else {
            return;
        };
        self.edit_chat_team(&mut self.state(), chat_id, |t| {
            t.team = Some(team.to_string());
        });
    }

    /// The team picked for a conversation, by any of its sessions (the newest wins).
    pub fn team_of_chat(&self, chat_ids: &[String]) -> Option<String> {
        team::of(&self.state().chat_teams, chat_ids)
            .filter_map(|t| t.team.clone())
            .last()
    }

    /// Changes what is remembered about a chat's team and saves it off the lock, in order.
    fn edit_chat_team(&self, st: &mut State, chat_id: &str, f: impl FnOnce(&mut team::ChatTeam)) {
        let entry = team::entry(&mut st.chat_teams, chat_id);
        let before = entry.clone();
        f(entry);
        if *entry == before {
            return;
        }
        st.teams_gen += 1;
        let (now, teams) = (st.teams_gen, st.chat_teams.clone());
        let this = self.clone();
        std::thread::spawn(move || {
            let mut saved = this
                .inner
                .teams_save_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if now > *saved {
                team::save(&this.inner.dir, &teams);
                *saved = now;
            }
        });
    }

    /// Notes that `chat_id` started the subagents of the reply `token`, and saves the list when
    /// that is news. Called when a subagent starts and when a new chat gets its id.
    fn link_to_chat(&self, st: &mut State, token: &str, chat_id: &str) {
        let ids: Vec<String> = st
            .subs
            .iter()
            .filter(|(id, s)| {
                s.parent_token == token && !st.chat_links.iter().any(|(sub, _)| sub == *id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in ids {
            st.chat_links.push_back((id, chat_id.to_string()));
        }
        while st.chat_links.len() > MAX_CHAT_LINKS {
            st.chat_links.pop_front();
        }
        st.links_gen += 1;
        let (now, links) = (st.links_gen, st.chat_links.clone());
        let this = self.clone();
        std::thread::spawn(move || {
            let mut saved = this
                .inner
                .links_save_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if now > *saved {
                save_chat_links(&this.inner.dir, &links);
                *saved = now;
            }
        });
    }

    /// The subagents these chat sessions started. Called by `chats::stats::get_chat_spend`.
    pub fn started_by(&self, chat_ids: &[String]) -> Vec<String> {
        self.state()
            .chat_links
            .iter()
            .filter(|(_, chat)| chat_ids.contains(chat))
            .map(|(sub, _)| sub.clone())
            .collect()
    }

    /// Snapshot of subagent-to-parent chat links (`subagent chat id -> parent chat id`).
    /// Called by `usage::get_usage_series` so subagent usage rolls into its parent chat (T-157).
    pub fn chat_parents(&self) -> HashMap<String, String> {
        self.state()
            .chat_links
            .iter()
            .map(|(sub, chat)| (sub.clone(), chat.clone()))
            .collect()
    }

    /// The parent run's process tree is gone (its event stream closed) or it never started:
    /// its token stops working and every subagent it started is stopped.
    pub fn parent_ended(&self, run_id: &str) {
        let ids: Vec<String> = {
            let mut st = self.state();
            st.run_teams.remove(run_id);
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

    /// True for a parent whose waits are answered as an event stream: Claude Code, where older
    /// versions drop a call that sends nothing for 60 s. Codex waits long enough by itself, and
    /// Antigravity isn't tested with one.
    pub fn streams_waits(&self, token: &str) -> bool {
        self.state()
            .parents
            .get(token)
            .is_some_and(|p| p.tool == Tool::ClaudeCode)
    }

    fn extensions_enabled(&self) -> bool {
        self.inner.extensions.get().is_some_and(|e| (e.enabled)())
    }

    /// Which tools the reply `token` has. Called by `server`.
    pub fn tool_sets(&self, token: &str) -> ToolSets {
        self.state()
            .parents
            .get(token)
            .map(|p| p.has)
            .unwrap_or_default()
    }

    /// A call of one of `suggest::TOOLS`. The switch is read again: it may have been turned off
    /// while the reply ran.
    fn call_extensions(&self, token: &str, tool: &str, args: &Value) -> Result<String, String> {
        let who = self.caller(token)?;
        match self.inner.extensions.get() {
            Some(e) if (e.enabled)() => (e.call)(&who, tool, args),
            _ => Err("The user turned extension suggestions off in Central's Settings.".into()),
        }
    }

    fn caller(&self, token: &str) -> Result<crate::extensions::suggest::Caller, String> {
        self.state()
            .parents
            .get(token)
            .map(|p| crate::extensions::suggest::Caller {
                run_id: p.run_id.clone(),
                chat_id: p.budget_chat_id.clone(),
                tool: p.tool,
            })
            .ok_or_else(|| "This chat's reply has ended.".into())
    }

    /// A `hub_use_branch` call (T-228). The reply's subagents follow to the new folder. Refused
    /// while one is working: it would finish into the folder the chat has left.
    fn call_branch(&self, token: &str, args: &Value) -> Result<String, String> {
        let who = self.caller(token)?;
        let tool = self.inner.branch.get().ok_or("Unknown tool.")?;
        {
            let mut st = self.state();
            if st
                .subs
                .values()
                .any(|s| s.parent_token == token && !s.ended)
            {
                return Err("Wait for your subagents to finish first.".into());
            }
            if let Some(p) = st.parents.get_mut(token) {
                p.moving = true;
            }
        }
        let moved = (tool.call)(&who, args);
        if let Some(p) = self.state().parents.get_mut(token) {
            p.moving = false;
            if let Ok((folder, _)) = &moved {
                p.cwd = folder.into();
            }
        }
        moved.map(|(_, text)| text)
    }

    /// One tool call from a parent; `Err` text goes back as a tool error.
    pub fn call(&self, token: &str, tool: &str, args: &Value) -> Result<String, String> {
        if crate::extensions::suggest::TOOLS.contains(&tool) {
            return self.call_extensions(token, tool, args);
        }
        if tool == crate::chats::moves::USE_BRANCH {
            return self.call_branch(token, args);
        }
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

    /// The team of the reply `token`.
    fn team_for(&self, token: &str) -> Result<RosterPreset, String> {
        let id = self
            .state()
            .parents
            .get(token)
            .map(|p| p.team.clone())
            .ok_or("This chat's reply has ended.")?;
        (self.inner.team)(id.as_deref()).ok_or_else(|| "This chat has no team.".into())
    }

    /// Lists the team's members with their live remaining plan quota, marking the ones that can't
    /// work now separately so the parent avoids them.
    fn list_for_agent(&self, token: &str) -> Result<String, String> {
        let settings = enabled_settings(&self.inner.settings)?;
        let team = self.team_for(token)?;
        let folder = self
            .state()
            .parents
            .get(token)
            .map(|p| p.cwd.clone())
            .ok_or("This chat's reply has ended.")?;
        let unchecked_branches = self.unchecked_branches(&folder);
        let (used, limit, cooldowns) = {
            let st = self.state();
            let p = st
                .parents
                .get(token)
                .ok_or("This chat's reply has ended.")?;
            (
                parent_tokens(&st, p),
                chat_limit(&st, p, &settings),
                st.cooldowns.clone(),
            )
        };
        let quotas = (self.inner.quotas)();
        let models = (self.inner.catalog)();
        let mut available = Vec::new();
        let mut away = Vec::new();
        for a in team::chat_members(&team) {
            let role = team::role_of(a);
            let who = format!("- {} : {}, {role}", a.id, a.role);
            let m = match team::find_model(a, &models) {
                Ok(m) => m,
                Err(e) => {
                    away.push(format!("{who} ({})", e.reason()));
                    continue;
                }
            };
            let cd = quota::pool_for_model(&m.key).and_then(|(k, _)| cooldowns.get(k).copied());
            let q = quota::model_quota(&m.key, &quotas, cd);
            let tag = quota::format_quota_tag(q.as_ref());
            let idle = match (m.running, m.provider.as_str()) {
                (true, _) => "",
                (false, "strata") => ", not loaded (starting it may wait for the owner)",
                (false, _) => ", not running (Central starts it)",
            };
            let can = if role == "writer" {
                "edits files"
            } else {
                "read only"
            };
            let count = match a.count {
                0 | 1 => String::new(),
                n => format!(", up to {n} at once"),
            };
            let line = format!(
                "{who} on {} ({}, {}): {can}{count}{tag}{idle}",
                m.label, m.group, m.pays_from
            );
            if q.as_ref().is_some_and(|x| x.exhausted) {
                away.push(line);
            } else {
                available.push(line);
            }
        }
        let mut sections = Vec::new();
        if available.is_empty() {
            sections.push(format!(
                "No member of the team \"{}\" can work right now. Do the work yourself.",
                team.name
            ));
        } else {
            sections.push(format!(
                "Members of the team \"{}\" you may start with hub_start_subagent (pass the id before the colon as `member`):\n{}",
                team.name,
                available.join("\n")
            ));
        }
        if !away.is_empty() {
            sections.push(format!(
                "Can't work right now (do NOT start these):\n{}",
                away.join("\n")
            ));
        }
        let wrap_at = team::wrap_up_at(limit);
        let budget_note = if used >= wrap_at {
            format!(
                "the budget of {limit} tokens for this chat is used up, so no member can start."
            )
        } else {
            format!(
                "{} of {limit} tokens left for this chat (at 90% used, members stop and hand back what they have).",
                limit - used
            )
        };
        let merge_note = if settings.auto_merge {
            "finished writers merge into this chat's folder automatically."
        } else {
            "the owner merges finished writers into this chat's folder."
        };
        sections.push(format!(
            "Limits for this chat: {} members work at once (more wait their turn); {budget_note} \
             Reviewers and QA are read only; writers may edit files. In git repos every writer \
             works in its own isolated worktree and \
             branch; {merge_note} A writer's own test result only proves its isolated checkout — \
             after writers merge, run a fresh check or a QA member in this chat's folder. If a \
             member fails or runs out of quota, pass its subagent id as `continue_from` to hand off its \
             progress and reuse its worktree with another member. Members can't start others.",
            settings.max_running,
        ));
        if !unchecked_branches.is_empty() {
            sections.push(format!(
                "Combined folder needs a fresh check: merged writer branch(es) ({}) have not been \
                 re-tested together in this chat's folder yet. Run tests or a QA member in this \
                 chat's folder before trusting the combined result.",
                unchecked_branches.join(", ")
            ));
        }
        Ok(sections.join("\n\n"))
    }

    /// The merged branches in `folder` still waiting for a fresh check. One whose changes the
    /// owner has undone is left out but kept, as a stash or a branch switch can bring them back.
    /// Runs git, so off the state lock. Called by `list_for_agent`.
    fn unchecked_branches(&self, folder: &Path) -> Vec<String> {
        let pending = self
            .state()
            .unchecked_merges
            .get(&folder_key(folder))
            .cloned()
            .unwrap_or_default();
        pending
            .into_iter()
            .filter(|m| !(self.inner.undone)(folder, &m.start, &m.branch))
            .map(|m| m.branch)
            .collect()
    }

    /// Names the team's members with quota left (optionally leaving out one pool and requiring
    /// write access), for quota-failure errors and fallback hints.
    fn available_alternatives(
        &self,
        team: &RosterPreset,
        exclude_pool: Option<&str>,
        need_write: bool,
    ) -> Vec<String> {
        let cooldowns = self.state().cooldowns.clone();
        let quotas = (self.inner.quotas)();
        let models = (self.inner.catalog)();
        team::chat_members(team)
            .into_iter()
            .filter_map(|a| {
                if need_write && team::role_of(a) != "writer" {
                    return None;
                }
                let m = team::find_model(a, &models).ok()?;
                let pool = quota::pool_for_model(&m.key);
                if exclude_pool.is_some() && pool.map(|(k, _)| k) == exclude_pool {
                    return None;
                }
                let cd = pool.and_then(|(k, _)| cooldowns.get(k).copied());
                let q = quota::model_quota(&m.key, &quotas, cd);
                if q.as_ref().is_some_and(|x| x.exhausted) {
                    return None;
                }
                let tag = quota::format_quota_tag(q.as_ref());
                Some(format!("{} ({}{tag})", a.id, m.label))
            })
            .collect()
    }

    fn start(&self, token: &str, args: &Value) -> Result<String, String> {
        let settings = enabled_settings(&self.inner.settings)?;
        let team = self.team_for(token)?;
        let wanted = arg_str(args, "member")?;
        let task = arg_str(args, "task")?.trim();
        let continue_from = args["continue_from"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let member = team::find_member(&team, wanted).ok_or_else(|| {
            format!(
                "The team has no member `{wanted}` for chats. Call hub_list_models for the ids."
            )
        })?;
        let role = team::role_of(member);
        let write = role == "writer";
        let effort = member.effort.or_else(|| default_effort(role));
        if task.is_empty() {
            return Err("`task` is empty: give the subagent its whole brief.".into());
        }
        if task.chars().count() > MAX_TASK_CHARS {
            return Err(format!(
                "`task` is longer than {MAX_TASK_CHARS} characters."
            ));
        }
        if let Some(prev_id) = continue_from
            && !valid_sub_id(prev_id)
        {
            return Err(format!("`continue_from` `{prev_id}` isn't a subagent id."));
        }
        let title: String = args["title"]
            .as_str()
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| task.lines().next().unwrap_or(task))
            .chars()
            .take(MAX_TITLE_CHARS)
            .collect();
        let model = team::find_model(member, &(self.inner.catalog)())
            .map_err(|e| format!("{} can't work right now: {}", member.role, e.reason()))?;
        let follow_up = match continue_from {
            Some(prev) => self.follow_up(token, prev, &model, write)?,
            None => None,
        };
        if write {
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
        // Check live plan quota / session cooldown off the state lock before doing any git work.
        if let Some((pool_key, _)) = quota::pool_for_model(&model.key) {
            let cd = self.state().cooldowns.get(pool_key).copied();
            let quotas = (self.inner.quotas)();
            if let Some(q) = quota::model_quota(&model.key, &quotas, cd)
                && q.exhausted
            {
                let alts = self.available_alternatives(&team, Some(pool_key), write);
                let alt_hint = if alts.is_empty() {
                    "No other member has quota right now; finish the task yourself or wait for quota to reset.".into()
                } else {
                    format!(
                        "Pick another member with quota left: {} (or finish the task yourself).",
                        alts.join(", ")
                    )
                };
                let reset = q
                    .resets
                    .as_deref()
                    .filter(|r| !r.is_empty())
                    .map(|r| format!(" (resets {r})"))
                    .unwrap_or_default();
                return Err(format!(
                    "{} is out of quota on the {} pool{reset}. {alt_hint}",
                    model.label, q.pool_label
                ));
            }
        }
        // Read before any worktree is made: a bad base or an empty diff starts nothing.
        let diff = match &args["diff"] {
            Value::Object(_) => {
                let folder = self
                    .state()
                    .parents
                    .get(token)
                    .map(|p| p.cwd.clone())
                    .ok_or("This chat's reply has ended.")?;
                Some(diff::read(&folder, &args["diff"])?)
            }
            // A continued review works from the same diff: its handoff holds only the start of it.
            // A follow-up's session already has it.
            Value::Null if follow_up.is_some() => None,
            Value::Null => continue_from
                .and_then(|prev| self.state().subs.get(prev).and_then(|s| s.diff.clone())),
            _ => return Err("`diff` must be an object such as {\"base\": \"main\"}.".into()),
        };
        let job = match (&follow_up, write, role, &diff) {
            // The same tools and prompt as before, so its session's cache still fits.
            (Some(f), ..) => f.job,
            (None, true, ..) => Job::Write,
            (None, false, "reviewer", Some(_)) => Job::ReviewDiff,
            _ => Job::Read,
        };
        let effort = follow_up.as_ref().map_or(effort, |f| f.effort);
        let (shown_task, full_task) = match &diff {
            Some(d) => (
                format!("{task}\n\n[Diff added by Central: {}]", d.summary),
                format!("{task}\n\n{}", diff_for(&model, d)),
            ),
            None => (task.to_string(), task.to_string()),
        };
        let id = format!(
            "hub-{}",
            &crate::orchestrator::hub_mcp::generate_hex_token()?[..12]
        );
        // Check the parent's limits and any `continue_from` target before touching git.
        let (chat_folder, inherited_handoff, adopted_worktree, inherited_wt_summary) = {
            let st = self.state();
            let p = st
                .parents
                .get(token)
                .ok_or("This chat's reply has ended.")?;
            if low_budget(&st, p, &settings) {
                return Err(format!(
                    "{BUDGET_REASON} {}",
                    after_budget(settings.on_budget_out)
                ));
            }
            if p.started >= MAX_SUBS_PER_PARENT {
                return Err(format!(
                    "This reply has already started {MAX_SUBS_PER_PARENT} subagents, the most one reply may."
                ));
            }
            if p.moving {
                return Err(
                    "This chat is moving to another branch. Start it once hub_use_branch is done."
                        .into(),
                );
            }
            let chat_folder = p.cwd.clone();
            let mut handoff = None;
            let mut adopt = None;
            let mut inherited_summary = None;
            if let Some(prev_id) = continue_from
                && follow_up.is_none()
            {
                let prev = continuable(&st, token, prev_id)?;
                handoff = Some(
                    prev.handoff
                        .clone()
                        .unwrap_or_else(|| build_handoff_from_sub(prev)),
                );
                if write
                    && !prev.worktree_cleaned
                    && let Some(start) = &prev.worktree_start
                {
                    let branch = prev
                        .info
                        .hub
                        .as_deref()
                        .and_then(|h| h.branch.clone())
                        .unwrap_or_else(|| "hub/continued".into());
                    adopt = Some((prev.cwd.clone(), branch, start.clone()));
                    inherited_summary = prev.worktree_summary.clone();
                }
            }
            (chat_folder, handoff, adopt, inherited_summary)
        };
        // Every writer in a git repo gets its own isolated worktree (or reuses the failed one
        // when `continue_from` is set). Non-git folders fall back to in-folder editing.
        let adopted_from_prev = adopted_worktree.is_some();
        let is_follow_up = follow_up.is_some();
        let mut created_worktree = false;
        let mut worktree: Option<(PathBuf, String, String)> = adopted_worktree;
        if write && worktree.is_none() {
            match (self.inner.worktree)(&chat_folder, &title) {
                Ok(wt) => {
                    worktree = Some(wt);
                    created_worktree = true;
                }
                Err(WorktreeError::NotGitRepo) => {
                    // Non-git folder: fall back to editing in place, one writer at a time.
                }
                Err(WorktreeError::Other(e)) => {
                    return Err(format!("Couldn't create a worktree for this writer: {e}"));
                }
            }
        }
        // Only a brand-new worktree made above is removed if the start still fails below; an
        // adopted worktree belongs to the failed subagent and stays intact on error.
        let fail = |e: String| -> Result<String, String> {
            if created_worktree && let Some((path, ..)) = &worktree {
                (self.inner.discard)(path);
            }
            Err(e)
        };
        let queued_behind = {
            let mut st = self.state();
            if write && worktree.is_none() && folder_busy(&st, &chat_folder, "").is_some() {
                drop(st);
                return fail("Another writer is already editing this non-git folder. Wait for it to finish, then start this one.".into());
            }
            if let Some(prev_id) = continue_from {
                let still_free = st.subs.get(prev_id).is_some_and(|p| {
                    p.ended
                        && (p.info.status == "done") == follow_up.is_some()
                        && p.handed_off_to.is_none()
                });
                if !still_free {
                    drop(st);
                    return fail(format!(
                        "Subagent `{prev_id}` was already continued by another subagent."
                    ));
                }
            }
            let over_budget = st.parents.get(token).map(|p| low_budget(&st, p, &settings));
            let Some(over_budget) = over_budget else {
                drop(st);
                return fail("This chat's reply has ended.".into());
            };
            if over_budget {
                drop(st);
                return fail(BUDGET_REASON.into());
            }
            let Some(parent) = st.parents.get_mut(token) else {
                drop(st);
                return fail("This chat's reply has ended.".into());
            };
            if parent.started >= MAX_SUBS_PER_PARENT {
                drop(st);
                return fail(format!(
                    "This reply has already started {MAX_SUBS_PER_PARENT} subagents, the most one reply may."
                ));
            }
            parent.started += 1;
            let (parent_run, chat_folder) = (parent.run_id.clone(), parent.cwd.clone());
            // Claim ownership on `prev` when adopting its worktree (or when it has no live
            // worktree to protect). A read-only `continue_from` on a failed writer leaves that
            // writer's worktree free for a later writer to adopt.
            if let Some(prev_id) = continue_from
                && let Some(prev) = st.subs.get_mut(prev_id)
            {
                let prev_has_live_wt = prev.worktree_start.is_some() && !prev.worktree_cleaned;
                if adopted_from_prev || !prev_has_live_wt {
                    prev.handed_off_to = Some(id.clone());
                    if follow_up.is_none()
                        && let Some(h) = prev.info.hub.as_mut()
                    {
                        h.merge_note = Some(format!("Handed off to {}.", model.label));
                        h.merge_failed = false;
                    }
                    self.upsert(&mut st, prev_id);
                    self.save_log_async(&st, prev_id);
                }
            }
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
                    member: member.role.trim().to_string(),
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
                    input_tokens: 0,
                    output_tokens: 0,
                    cached_tokens: 0,
                    steps: 0,
                    brief: shown_task,
                    branch,
                    merge: "none".into(),
                    merge_note: continue_from
                        .filter(|_| follow_up.is_none())
                        .map(|p| format!("Continuing {p}.")),
                    merge_failed: false,
                    rules: Vec::new(),
                })),
            };
            let mode = member_mode(
                write,
                st.parents
                    .get(token)
                    .map_or(PermissionMode::AcceptEdits, |p| p.mode),
                settings.permissions,
            );
            let prompt = match (&follow_up, &inherited_handoff) {
                (Some(_), _) => brief_follow_up(&full_task),
                (None, Some(h)) => brief_with_handoff(role, &full_task, h),
                (None, None) => brief(role, &full_task),
            };
            let context = follow_up.as_ref().map_or(0, |f| f.context);
            let (resume, original_task, diff) = match follow_up {
                // Its session has the diff; one started afresh would not.
                Some(f) => {
                    let mut again = format!("{full_task}\n\n{}", f.earlier);
                    if let (None, Some(d)) = (&diff, &f.diff) {
                        again.push_str(&format!("\n\n{}", diff_for(&model, d)));
                    }
                    (Some(f.session), again, diff.or(f.diff))
                }
                None => (None, full_task, diff),
            };
            let follows = continue_from
                .filter(|_| resume.is_some())
                .map(str::to_string);
            let chat_id = parent_chat_id(&st, token);
            st.subs.insert(
                id.clone(),
                Sub {
                    info,
                    parent_token: token.to_string(),
                    parent_run,
                    model: model.clone(),
                    member_id: member.id.clone(),
                    member_count: usize::from(member.count.max(1)),
                    cwd,
                    original_task,
                    prompt,
                    gpu,
                    job,
                    mode,
                    effort,
                    resume,
                    follows,
                    context,
                    session: None,
                    diff,
                    launched: false,
                    ended: false,
                    events: Vec::new(),
                    seq: 0,
                    text: String::new(),
                    steps: Vec::new(),
                    answer: None,
                    error: None,
                    stop_reason: None,
                    cancel: None,
                    steer: None,
                    wrap_up: None,
                    written_handoff: None,
                    started_at: Instant::now(),
                    refused: 0,
                    write,
                    chat_folder,
                    worktree_start,
                    adopted_worktree: adopted_from_prev,
                    worktree_summary: inherited_wt_summary,
                    worktree_cleaned: false,
                    handoff: None,
                    handed_off_to: None,
                    quota_failed: false,
                    auto_resets: 0,
                    qa_merge_gen: None,
                    auto_tried: false,
                },
            );
            st.queue.push_back(id.clone());
            if let Some(chat) = chat_id {
                self.link_to_chat(&mut st, token, &chat);
            }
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
                format!(
                    "{running} of this chat's members are working, or all of this one's copies are"
                )
            };
            let ahead = match queued_behind {
                0 => String::new(),
                n => format!(", and {n} more queued before it"),
            };
            format!(
                " It is queued and starts by itself when a slot frees up ({why}{ahead}); hub_wait_subagent waits through the queue."
            )
        };
        let place_note = match (&worktree, write, continue_from, created_worktree) {
            (Some((path, branch, _)), _, Some(prev), false) => format!(
                ", continuing {prev} in its existing worktree {} on branch {branch} with its handoff",
                path.display()
            ),
            (Some((path, branch, _)), _, _, _) => {
                let merge = if settings.auto_merge {
                    "changes merge into this chat automatically when it finishes"
                } else {
                    "the owner merges its changes into this chat"
                };
                format!(
                    ", in its own worktree {} on branch {branch}, made from the last commit (it doesn't see uncommitted edits in this chat's folder, so it may clash with them); {merge}",
                    path.display()
                )
            }
            (None, true, Some(prev), _) => {
                format!(", continuing {prev} directly in this non-git folder")
            }
            (None, true, None, _) => {
                ", editing directly in this chat's folder (not a git repository)".to_string()
            }
            (None, false, Some(prev), _) if is_follow_up => {
                format!(", following up on {prev}, which remembers its earlier work")
            }
            (None, false, Some(prev), _) => format!(", continuing {prev} with its handoff"),
            (None, false, None, _) => String::new(),
        };
        Ok(format!(
            "Started {} as subagent {id} on {} ({role}){place_note}.{waits} Call hub_wait_subagent with id \"{id}\" to get its answer.",
            member.role.trim(),
            model.label,
        ))
    }

    /// Whether `continue_from` names a subagent that finished well: then the new one is a
    /// follow-up in the same session (T-135). `None` for one that failed or was stopped, which
    /// is continued with a handoff. Only read-only work: a finished writer's changes are merged
    /// into the chat, and its worktree doesn't follow what happens there after.
    fn follow_up(
        &self,
        token: &str,
        prev_id: &str,
        model: &SubagentModel,
        write: bool,
    ) -> Result<Option<FollowUp>, String> {
        let st = self.state();
        let prev = continuable(&st, token, prev_id)?;
        if prev.info.status != "done" {
            return Ok(None);
        }
        if write || prev.write {
            return Err(format!(
                "Subagent `{prev_id}` already finished, and only reviewers and QA take follow-ups. Start a new one without continue_from."
            ));
        }
        if prev.model.key != model.key {
            return Err(format!(
                "Subagent `{prev_id}` finished on `{}`, and a follow-up stays on its model. Start the same member, or a new one without continue_from.",
                prev.model.key
            ));
        }
        let session = prev.session.clone().ok_or_else(|| {
            format!(
                "Subagent `{prev_id}` has no saved session. Start a new one without continue_from."
            )
        })?;
        let clip = |t: &str, n: usize| t.chars().take(n).collect::<String>();
        Ok(Some(FollowUp {
            session,
            context: prev.context,
            job: prev.job,
            effort: prev.effort,
            diff: prev.diff.clone(),
            earlier: format!(
                "You were asked before:\n{}\n\nand answered:\n{}",
                clip(&prev.original_task, 1_200),
                clip(prev.answer.as_deref().unwrap_or_default(), 4_000)
            ),
        }))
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
        let antigravity = self
            .state()
            .parents
            .get(token)
            .is_some_and(|p| matches!(p.tool, Tool::Antigravity | Tool::Grok));
        let secs = args["timeout_seconds"]
            .as_u64()
            .unwrap_or(if antigravity {
                ANTIGRAVITY_WAIT_SECS
            } else {
                DEFAULT_WAIT_SECS
            })
            .clamp(1, MAX_WAIT_SECS);
        let deadline = Instant::now() + Duration::from_secs(secs);
        let mut st = self.state();
        loop {
            let s = st.subs.get(id).ok_or("That subagent is gone.")?;
            if s.ended {
                let quota_failed = s.quota_failed;
                let model_key = s.model.key.clone();
                let write = s.write;
                if !quota_failed {
                    return Ok(outcome(s, &[], (self.inner.settings)().on_budget_out));
                }
                // Release the state lock before reading quotas for fallback suggestions.
                drop(st);
                let on_out = (self.inner.settings)().on_budget_out;
                let pool = quota::pool_for_model(&model_key).map(|(k, _)| k);
                let alts = match self.team_for(token) {
                    Ok(team) => self.available_alternatives(&team, pool, write),
                    Err(_) => Vec::new(),
                };
                let st = self.state();
                let s = st.subs.get(id).ok_or("That subagent is gone.")?;
                return Ok(outcome(s, &alts, on_out));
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
        let mut discard_wt: Option<PathBuf> = None;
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
            // A queued writer with a freshly made worktree never ran, so its worktree is empty
            // and safe to discard. An adopted worktree (`continue_from`) already holds partial
            // edits from the earlier writer and must stay intact so another model can adopt it.
            let insp = if s.worktree_start.is_some() {
                if s.adopted_worktree {
                    Some(WorktreeInspection {
                        has_changes: true,
                        summary: s
                            .worktree_summary
                            .clone()
                            .unwrap_or_else(|| "(partial edits from earlier writer)".into()),
                    })
                } else {
                    discard_wt = Some(s.cwd.clone());
                    Some(WorktreeInspection {
                        has_changes: false,
                        summary: String::new(),
                    })
                }
            } else {
                None
            };
            if let Some(i) = queued {
                st.queue.remove(i);
            }
            self.finish_locked(&mut st, id, insp);
            true
        };
        if let Some(path) = discard_wt {
            (self.inner.discard)(&path);
        }
        if ended_here {
            self.auto_merge();
        }
    }

    /// Starts queued subagents while their chat has a free slot, GPU models aren't busy, and
    /// `qa` subagents wait for any active or pending auto-merge into their chat folder to finish
    /// first so QA inspects the actual merged files.
    fn pump(&self) {
        let settings = (self.inner.settings)();
        let max = usize::from(settings.max_running.max(1));
        let auto_merge_on = settings.auto_merge;
        let ready: Vec<String> = {
            let mut st = self.state();
            let mut ready = Vec::new();
            let mut i = 0;
            while i < st.queue.len() {
                let id = st.queue[i].clone();
                let (parent, member, copies, gpu, is_qa, chat_folder) = match st.subs.get(&id) {
                    Some(s) => (
                        s.parent_token.clone(),
                        s.member_id.clone(),
                        s.member_count,
                        s.gpu,
                        s.info.hub.as_deref().is_some_and(|h| h.role == "qa"),
                        s.chat_folder.clone(),
                    ),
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
                let qa_waiting_for_merge = is_qa && {
                    let fkey = folder_key(&chat_folder);
                    st.subs.values().any(|s| {
                        folder_key(&s.chat_folder) == fkey
                            && s.info.hub.as_deref().is_some_and(|h| {
                                h.merge == "merging"
                                    || (auto_merge_on && !s.auto_tried && h.merge == "ready")
                            })
                    })
                };
                let busy = live(&|s| s.parent_token == parent) >= max
                    || live(&|s| s.parent_token == parent && s.member_id == member) >= copies
                    || (gpu && live(&|s| s.gpu) > 0)
                    || qa_waiting_for_merge;
                if busy {
                    i += 1;
                    continue;
                }
                st.queue.remove(i);
                let merge_gen = st.merge_gen;
                if let Some(s) = st.subs.get_mut(&id) {
                    s.launched = true;
                    if is_qa {
                        s.qa_merge_gen = Some(merge_gen);
                    }
                }
                ready.push(id);
            }
            ready
        };
        for id in ready {
            self.run(&id);
        }
    }

    /// Readies a local model on the subagent's own thread, then launches it. Stop during the
    /// wait ends it without a launch. Every other model launches at once. Called by `pump`.
    fn run(&self, id: &str) {
        let spec = self
            .state()
            .subs
            .get(id)
            .filter(|s| s.gpu)
            .map(|s| PrepareSpec {
                id: id.to_string(),
                model_key: s.model.key.clone(),
                role: s
                    .info
                    .hub
                    .as_deref()
                    .map(|h| h.role.clone())
                    .unwrap_or_default(),
                title: s.info.description.clone(),
            });
        let (Some(spec), true) = (spec, self.inner.prepare.get().is_some()) else {
            return self.launch(id);
        };
        let cancel = Arc::new(AtomicBool::new(false));
        // Under one lock: a Stop between `pump` and here left only its reason behind.
        let stopped = self.state().subs.get_mut(id).and_then(|s| {
            let flag = cancel.clone();
            s.cancel = Some(Box::new(move || flag.store(true, Ordering::SeqCst)));
            s.stop_reason.clone()
        });
        if let Some(why) = stopped {
            return self.fail_launch(id, why);
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let Some(prepare) = this.inner.prepare.get() else {
                return;
            };
            let status = |text: &str| this.note_activity(&spec.id, text);
            // A panic must not leave it waiting forever, holding the GPU slot.
            let out = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                prepare(&spec, &cancel, &status)
            }))
            .unwrap_or_else(|_| Err("Getting the model ready failed unexpectedly.".into()));
            let out = {
                let mut st = this.state();
                match st.subs.get_mut(&spec.id) {
                    Some(s) if !s.ended => {
                        s.cancel = None;
                        s.info.activity.clear();
                        match &s.stop_reason {
                            Some(why) => Err(why.clone()),
                            None => out,
                        }
                    }
                    _ => return,
                }
            };
            match out {
                Ok(()) => this.launch(&spec.id),
                Err(e) => this.fail_launch(&spec.id, e),
            }
        });
    }

    /// Shows what a not-yet-launched subagent is waiting for on its card and to
    /// `hub_wait_subagent`.
    fn note_activity(&self, id: &str, text: &str) {
        let mut st = self.state();
        match st.subs.get_mut(id) {
            Some(s) if !s.ended && s.info.activity != text => s.info.activity = text.to_string(),
            _ => return,
        }
        self.upsert(&mut st, id);
    }

    /// Ends a subagent that never got a process, discarding a worktree made only for it.
    fn fail_launch(&self, id: &str, error: String) {
        let mut discard_wt = None;
        let mut st = self.state();
        let insp = if let Some(s) = st.subs.get_mut(id) {
            s.error = Some(error);
            if s.worktree_start.is_some() {
                if s.adopted_worktree {
                    Some(WorktreeInspection {
                        has_changes: true,
                        summary: s
                            .worktree_summary
                            .clone()
                            .unwrap_or_else(|| "(partial edits from earlier writer)".into()),
                    })
                } else {
                    discard_wt = Some(s.cwd.clone());
                    Some(WorktreeInspection {
                        has_changes: false,
                        summary: String::new(),
                    })
                }
            } else {
                None
            }
        } else {
            None
        };
        self.finish_locked(&mut st, id, insp);
        drop(st);
        if let Some(path) = discard_wt {
            (self.inner.discard)(&path);
        }
        self.pump();
        self.auto_merge();
    }

    /// Starts one subagent's process and a thread that follows its events to the end.
    /// If the subagent hits a context-window limit while the chat still has token budget left,
    /// Central builds a compact handoff and transparently resets the subagent's session in the
    /// same worktree (up to `MAX_AUTO_CONTEXT_RESETS` times) so it can finish cleanly.
    fn launch(&self, id: &str) {
        let spec = {
            let mut st = self.state();
            let Some(s) = st.subs.get_mut(id) else { return };
            LaunchSpec {
                model: s.model.clone(),
                cwd: s.cwd.clone(),
                prompt: s.prompt.clone(),
                job: s.job,
                mode: s.mode,
                effort: s.effort,
                // Taken: a reset after a full context starts a session of its own.
                resume: s.resume.take(),
                history: s.context,
            }
        };
        let launched = (self.inner.launch)(&spec);
        let initial = match launched {
            Ok(l) => l,
            Err(e) => return self.fail_launch(id, e),
        };
        let (events, cancel) = initial.task.into_parts();
        {
            let mut st = self.state();
            if let Some(s) = st.subs.get_mut(id) {
                s.steer = initial.steer;
                if s.stop_reason.is_some() {
                    cancel();
                }
                s.cancel = Some(cancel);
                if let Some(h) = s.info.hub.as_mut() {
                    h.rules = initial.rules.clone();
                }
            }
        }
        let this = self.clone();
        let id = id.to_string();
        std::thread::spawn(move || {
            // Ends the subagent however this thread leaves (a panic included), inspecting any
            // failed worktree off the lock so empty ones are cleaned and partial edits are
            // summarized into the handoff, then waking waiters and moving the queue on.
            struct End(Subagents, String);
            impl Drop for End {
                fn drop(&mut self) {
                    let wt_to_inspect = {
                        let st = self.0.state();
                        st.subs.get(&self.1).and_then(|s| {
                            let ok = s.answer.is_some() && s.error.is_none();
                            if !s.ended && !ok {
                                s.worktree_start
                                    .as_ref()
                                    .map(|start| (s.cwd.clone(), start.clone()))
                            } else {
                                None
                            }
                        })
                    };
                    let insp = wt_to_inspect.map(|(path, start)| {
                        let res = (self.0.inner.inspect_worktree)(&path, &start);
                        if !res.has_changes {
                            (self.0.inner.discard)(&path);
                        }
                        res
                    });
                    {
                        let mut st = self.0.state();
                        self.0.finish_locked(&mut st, &self.1, insp);
                    }
                    self.0.pump();
                    self.0.auto_merge();
                }
            }
            let _end = End(this.clone(), id.clone());
            let mut cur_events = events;
            let mut cur_meter = initial.meter;
            let mut _cur_hold = initial.hold;
            loop {
                for event in cur_events.iter() {
                    let delta = cur_meter.observe(&event);
                    if let Some(d) = &delta {
                        (this.inner.usage)(&id, d);
                    }
                    this.on_event(&id, event, delta.map(|d| d.tokens).unwrap_or_default());
                }
                if let Some(d) = cur_meter.finish() {
                    (this.inner.usage)(&id, &d);
                }
                // Check if the subagent hit a context-window limit and can auto-reset with a
                // handoff into a fresh session (reusing the same worktree if it is a writer).
                let retry_info = {
                    let st = this.state();
                    st.subs.get(&id).and_then(|s| {
                        let err = s.error.as_deref()?;
                        if s.ended
                            || s.answer.is_some()
                            || s.stop_reason.is_some()
                            || s.auto_resets >= MAX_AUTO_CONTEXT_RESETS
                            || !quota::is_context_limit_error(err)
                        {
                            return None;
                        }
                        let parent = st.parents.get(&s.parent_token)?;
                        if s.wrap_up.is_some() || low_budget(&st, parent, &(this.inner.settings)())
                        {
                            return None;
                        }
                        Some((
                            s.model.clone(),
                            s.cwd.clone(),
                            s.job,
                            s.mode,
                            s.effort,
                            s.worktree_start.clone(),
                        ))
                    })
                };
                let Some((model, retry_cwd, job, mode, effort, wt_start)) = retry_info else {
                    break;
                };
                let wt_summary = if let Some(start) = wt_start.as_deref() {
                    let insp = (this.inner.inspect_worktree)(&retry_cwd, start);
                    insp.has_changes.then_some(insp.summary)
                } else {
                    None
                };
                let next_prompt = {
                    let mut st = this.state();
                    let Some(s) = st.subs.get_mut(&id) else {
                        break;
                    };
                    if s.stop_reason.is_some() {
                        break;
                    }
                    if let Some(sum) = wt_summary {
                        s.worktree_summary = Some(sum);
                    }
                    let handoff = build_handoff_from_sub(s);
                    s.handoff = Some(handoff.clone());
                    s.auto_resets += 1;
                    let attempt = s.auto_resets;
                    s.error = None;
                    s.text.clear();
                    s.steps.clear();
                    s.cancel = None;
                    let role = s
                        .info
                        .hub
                        .as_deref()
                        .map(|h| h.role.clone())
                        .unwrap_or_else(|| "reviewer".into());
                    let task = s.original_task.clone();
                    let notice = ProviderEvent::Notice {
                        text: format!(
                            "Context limit reached — built a handoff and reset this subagent's session ({attempt}/{MAX_AUTO_CONTEXT_RESETS}) to continue."
                        ),
                    };
                    s.seq += 1;
                    let seq = s.seq;
                    push_log(&mut s.events, notice.clone());
                    (this.inner.emit)(
                        "subagent-event",
                        json!(SubagentEvent {
                            subagent_id: id.clone(),
                            seq,
                            event: notice,
                        }),
                    );
                    brief_with_handoff(&role, &task, &handoff)
                };
                match (this.inner.launch)(&LaunchSpec {
                    model,
                    cwd: retry_cwd,
                    prompt: next_prompt,
                    job,
                    mode,
                    effort,
                    resume: None,
                    history: 0,
                }) {
                    Ok(next) => {
                        let (next_events, next_cancel) = next.task.into_parts();
                        {
                            let mut st = this.state();
                            if let Some(s) = st.subs.get_mut(&id) {
                                s.steer = next.steer;
                                if s.stop_reason.is_some() {
                                    next_cancel();
                                }
                                s.cancel = Some(next_cancel);
                            }
                        }
                        cur_events = next_events;
                        cur_meter = next.meter;
                        _cur_hold = next.hold;
                    }
                    Err(e) => {
                        let mut st = this.state();
                        if let Some(s) = st.subs.get_mut(&id) {
                            s.error = Some(e);
                        }
                        break;
                    }
                }
            }
        });
    }

    fn on_event(&self, id: &str, event: ProviderEvent, used: Usage) {
        let tokens = used.total();
        let mut low = None;
        let mut budget_entries = None;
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
                    if !session_id.is_empty() {
                        s.session = Some(session_id.clone());
                    }
                    if !session_id.is_empty()
                        && let Some(h) = s.info.hub.as_deref()
                    {
                        label_session(
                            &self.inner.dir,
                            session_id,
                            &format!("subagent: {}, {}", h.role, h.model),
                        );
                    }
                }
                ProviderEvent::ToolUse { tool, detail, .. } => {
                    let step: String = format!("{tool} {detail}")
                        .trim()
                        .chars()
                        .take(120)
                        .collect();
                    s.info.activity = step.clone();
                    if let Some(h) = s.info.hub.as_mut() {
                        h.steps += 1;
                    }
                    if !step.is_empty() {
                        if s.steps.len() >= MAX_HANDOFF_STEPS {
                            s.steps.remove(0);
                        }
                        s.steps.push(step);
                    }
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
                    // Its suggested next message is for a chat box, not for the parent (T-101).
                    let r = crate::chats::next_prompt::strip_reply(&r).to_string();
                    // It had finished when the request to wrap up reached it: what it says to
                    // that isn't its answer.
                    let late = s.wrap_up.is_some() && s.answer.is_some();
                    if late {
                        // Kept as it is.
                    } else if let Some(h) = split_handoff(&r).filter(|_| s.wrap_up.is_some()) {
                        // Asked to wrap up with work left, it wrote a handoff, not an answer.
                        s.written_handoff = Some(h);
                        s.stop_reason.get_or_insert_with(|| BUDGET_REASON.into());
                    } else if !r.trim().is_empty() {
                        // An empty reply is no answer: the subagent ends as failed, saying so.
                        s.answer = Some(r);
                    }
                }
                ProviderEvent::Failed { error } => s.error = Some(error.clone()),
                ProviderEvent::Refused { .. } => s.refused += 1,
                _ => {}
            }
            if !used.is_zero() {
                s.context = s.context.max(tokens + used.cache_read_tokens);
                if let Some(h) = s.info.hub.as_mut() {
                    h.tokens += tokens;
                    h.input_tokens += used.input_tokens;
                    h.output_tokens += used.output_tokens;
                    h.cached_tokens += used.cache_read_tokens;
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
                && let Some((total, snap)) = add_parent_tokens(&mut st, &token, tokens)
            {
                budget_entries = snap;
                let settings = (self.inner.settings)();
                let limit = st
                    .parents
                    .get(&token)
                    .map_or(u64::MAX, |p| chat_limit(&st, p, &settings));
                if total >= team::wrap_up_at(limit) {
                    low = Some((token, total, limit));
                }
            }
            if row_changed {
                self.upsert(&mut st, id);
            }
        }
        if let Some((gen_id, entries)) = budget_entries {
            self.save_budgets_async(gen_id, entries);
        }
        if let Some((token, total, limit)) = low {
            self.wrap_up(&token, total, limit);
        }
    }

    /// The budget is nearly used up (`team::wrap_up_at`): members still waiting for a turn end
    /// here, and each working one is asked once for its answer or a handoff. That holds even when
    /// one report jumps past the limit (Antigravity counts a whole reply at its end), so a member
    /// is stopped only once it has been asked, the limit is reached and the team has used
    /// `team::handoff_room` since; then Central's own handoff has to do. One that can't be asked stops at
    /// the limit. Called by `on_event` with the team's tokens so far, off the lock.
    fn wrap_up(&self, token: &str, total: u64, limit: u64) {
        let mut stop = Vec::new();
        let mut ask = Vec::new();
        for (id, s) in &mut self.state().subs {
            if s.parent_token != token || s.ended || s.answer.is_some() || s.stop_reason.is_some() {
                continue;
            }
            match (s.wrap_up, &s.steer, &s.session) {
                _ if !s.launched => stop.push(id.clone()),
                (Some(at), ..) if total >= limit.max(at + team::handoff_room(limit)) => {
                    stop.push(id.clone());
                }
                (Some(_), ..) => {}
                (None, Some(steer), Some(session)) => {
                    // Set before the message goes out, so its answer is never read as a plain one.
                    s.wrap_up = Some(total);
                    ask.push((id.clone(), session.clone(), steer.clone()));
                }
                _ if total >= limit => stop.push(id.clone()),
                _ => {}
            }
        }
        for (id, session, steer) in ask {
            if steer(&session, WRAP_UP_TEXT) {
                self.note_activity(&id, "Writing a handoff");
                continue;
            }
            if let Some(s) = self.state().subs.get_mut(&id) {
                s.wrap_up = None;
            }
            if total >= limit {
                stop.push(id);
            }
        }
        for id in stop {
            self.stop(&id, BUDGET_REASON);
        }
    }

    /// What the chat view shows about a conversation's team: `all` its sessions, `budget` those
    /// since the last reset. Called by `get_chat_team`.
    fn chat_team_status(&self, all: &[String], budget: &[String]) -> ChatTeamStatus {
        let team = self.team_of_chat(all);
        let st = self.state();
        ChatTeamStatus {
            team,
            used_tokens: budget
                .iter()
                .map(|id| st.budgets.get(id).copied().unwrap_or(0))
                .sum(),
            limit_tokens: (self.inner.settings)()
                .budget_tokens
                .saturating_add(extra_tokens(&st, budget)),
            pending: team::of(&st.chat_teams, all)
                .flat_map(|t| t.pending.clone())
                .collect(),
        }
    }

    /// The owner's choice once the budget ran out. Returns the message to send in the chat, or
    /// after its reset for `Fresh`; the waiting handoffs are settled either way.
    fn budget_choice(&self, all: &[String], choice: BudgetChoice) -> Result<String, String> {
        let mut st = self.state();
        let pending: Vec<team::Pending> = team::of(&st.chat_teams, all)
            .flat_map(|t| t.pending.clone())
            .collect();
        if pending.is_empty() {
            return Err("The team has nothing waiting in this chat any more.".into());
        }
        // The newest session that left work is the one the chat goes on in.
        let current = st
            .chat_teams
            .iter()
            .rev()
            .find(|(id, t)| all.contains(id) && !t.pending.is_empty())
            .map(|(id, _)| id.clone());
        if let (BudgetChoice::Add, Some(chat)) = (choice, current) {
            self.edit_chat_team(&mut st, &chat, |t| {
                t.extra = t.extra.saturating_add(team::EXTRA_TOKENS);
            });
        }
        for id in all {
            if st.chat_teams.iter().any(|(c, _)| c == id) {
                self.edit_chat_team(&mut st, id, |t| t.pending.clear());
            }
        }
        // `continue_from` keeps the member's branch; it needs the subagent still in memory.
        let live = |id: &str| st.subs.contains_key(id);
        let handoffs = |with_text: bool| {
            pending
                .iter()
                .map(|p| match (p.started, live(&p.id)) {
                    (false, _) => format!("- {} (`{}`) never started.", p.member, p.member_id),
                    (true, true) if !with_text => format!(
                        "- {}: start `{}` with continue_from \"{}\".",
                        p.member, p.member_id, p.id
                    ),
                    (true, true) => format!(
                        "- {} (`{}`, continue_from \"{}\"):\n{}",
                        p.member, p.member_id, p.id, p.handoff
                    ),
                    (true, false) => {
                        format!("- {} (`{}`):\n{}", p.member, p.member_id, p.handoff)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        Ok(match choice {
            BudgetChoice::Dismiss => String::new(),
            BudgetChoice::Add => format!(
                "I added {}k tokens to the team's budget for this chat. Carry on with the team where it stopped:\n{}",
                team::EXTRA_TOKENS / 1000,
                handoffs(false)
            ),
            BudgetChoice::Lead => format!(
                "Finish the rest yourself, without the team. What it left:\n{}",
                handoffs(true)
            ),
            BudgetChoice::Fresh => format!(
                "The team has a new budget. Carry on with it from these handoffs:\n{}",
                handoffs(true)
            ),
        })
    }

    /// Writes `budgets.json` off the state lock, ordered by `gen_id` so out-of-order threads
    /// never overwrite a newer budget total with a stale snapshot.
    fn save_budgets_async(&self, gen_id: u64, entries: BudgetSnapshot) {
        let this = self.clone();
        std::thread::spawn(move || {
            let mut saved = this
                .inner
                .budget_save_lock
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if gen_id < *saved {
                return;
            }
            save_budgets(&this.inner.dir, &entries);
            *saved = gen_id;
        });
    }

    /// Marks a subagent ended (once): its final status, pool cooldowns, handoff & worktree note,
    /// the row, its saved log, and wakes waiters.
    fn finish_locked(&self, st: &mut State, id: &str, inspection: Option<WorktreeInspection>) {
        let (left_by_budget, pool_to_clear, pool_to_cool, qa_cleared) = {
            let Some(s) = st.subs.get_mut(id) else { return };
            if s.ended {
                return;
            }
            s.ended = true;
            s.cancel = None;
            // An answer counts even if a stop came after it.
            let ok = s.answer.is_some() && s.error.is_none();
            let mut pool_to_clear = None;
            let mut pool_to_cool = None;
            let mut qa_cleared = None;
            if ok {
                if let Some((pool_key, _)) = quota::pool_for_model(&s.model.key) {
                    pool_to_clear = Some(pool_key);
                }
                if s.info.hub.as_deref().is_some_and(|h| h.role == "qa")
                    && let Some(upto) = s.qa_merge_gen
                {
                    qa_cleared = Some((folder_key(&s.chat_folder), upto));
                }
                if s.worktree_start.is_some()
                    && let Some(h) = s.info.hub.as_mut()
                {
                    h.merge = "ready".into();
                }
            } else {
                if s.error.is_none() && s.stop_reason.is_none() {
                    s.error = Some(if s.refused > 0 {
                        let writes = s.info.hub.as_deref().is_some_and(|h| h.role == "writer");
                        format!(
                            "It ended without an answer; {} of its steps were refused{}.",
                            s.refused,
                            if writes { "" } else { " (it runs read only)" }
                        )
                    } else {
                        "It ended without an answer.".into()
                    });
                }
                if s.error.as_deref().is_some_and(|e| {
                    crate::chats::runs::is_quota_error(e)
                        && !quota::is_context_limit_error(e)
                        // Its token counts can hold a "429".
                        && !e.contains(context_guard::TOO_SMALL)
                }) {
                    s.quota_failed = true;
                    if let Some((pool_key, _)) = quota::pool_for_model(&s.model.key) {
                        pool_to_cool = Some(pool_key);
                    }
                }
                if let Some(insp) = inspection {
                    if !insp.has_changes {
                        s.worktree_cleaned = true;
                        s.worktree_summary = None;
                        if let Some(h) = s.info.hub.as_mut() {
                            h.merge_note = Some("No files changed; empty worktree removed.".into());
                            h.merge_failed = false;
                        }
                    } else {
                        s.worktree_summary = Some(insp.summary);
                        if let Some(h) = s.info.hub.as_mut() {
                            let branch = h.branch.as_deref().unwrap_or("its worktree");
                            h.merge_note = Some(format!(
                                "Partial edits kept on {branch} — another subagent can continue them."
                            ));
                            h.merge_failed = true;
                        }
                    }
                }
                s.handoff = Some(build_handoff_from_sub(s));
            }
            let left_by_budget =
                (!ok && s.stop_reason.as_deref() == Some(BUDGET_REASON)).then(|| {
                    let pending = team::Pending {
                        id: id.to_string(),
                        member: s
                            .info
                            .hub
                            .as_deref()
                            .map(|h| h.member.clone())
                            .unwrap_or_default(),
                        member_id: s.member_id.clone(),
                        handoff: s.handoff.clone().unwrap_or_default(),
                        started: s.launched,
                    };
                    (s.parent_token.clone(), pending)
                });
            s.steer = None;
            s.info.status = if ok {
                "done"
            } else if s.stop_reason.is_some() {
                "stopped"
            } else {
                "failed"
            }
            .into();
            // Its text is in the answer/handoff and the log now; the prompt is no longer needed.
            s.text = String::new();
            s.prompt = String::new();
            (left_by_budget, pool_to_clear, pool_to_cool, qa_cleared)
        };
        if let Some(pool) = pool_to_clear {
            st.cooldowns.remove(pool);
        }
        if let Some(pool) = pool_to_cool {
            st.cooldowns
                .insert(pool, Instant::now() + quota::QUOTA_COOLDOWN);
        }
        if let Some((folder, upto)) = qa_cleared
            && let Some(list) = st.unchecked_merges.get_mut(&folder)
        {
            list.retain(|m| m.merge_gen > upto);
            if list.is_empty() {
                st.unchecked_merges.remove(&folder);
            }
        }
        // Kept for the owner's choice, unless the chat's model finishes the work by itself.
        if let Some((token, pending)) = left_by_budget
            && (self.inner.settings)().on_budget_out == BudgetOut::Ask
        {
            let chat = parent_chat_id(st, &token).or_else(|| {
                let link = st.chat_links.iter().find(|(sub, _)| sub == id);
                link.map(|(_, chat)| chat.clone())
            });
            if let Some(chat) = chat {
                self.edit_chat_team(st, &chat, |t| t.pending.push(pending));
            }
        }
        // A follow-up that never reached the session leaves it free for another one.
        let unused = st
            .subs
            .get(id)
            .filter(|s| s.session.is_none())
            .and_then(|s| s.follows.clone());
        if let Some(prev) = unused.and_then(|p| st.subs.get_mut(&p)) {
            prev.handed_off_to = None;
        }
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

    /// Sends the subagent's row to its parent chat (the Team row and the card), and to its
    /// own stream as a numbered event, so its tab follows its status even when the chat it was
    /// opened from has since changed key (a new chat getting its id).
    fn upsert(&self, st: &mut State, id: &str) {
        if let Some(s) = st.subs.get_mut(id) {
            (self.inner.emit)(
                "chat-event",
                json!(crate::chats::runs::ChatEvent {
                    run_id: s.parent_run.clone(),
                    seq: None,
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

    /// One subagent's row without its conversation: live, else from its saved log, whose events
    /// are skipped rather than built. Called by `chats::stats::list_chat_subagents`.
    pub fn row(&self, id: &str) -> Option<Subagent> {
        #[derive(serde::Deserialize)]
        struct Row {
            subagent: Value,
        }
        if let Some(s) = self.state().subs.get(id) {
            return Some(s.info.clone());
        }
        let file = std::fs::File::open(self.inner.dir.join(format!("{id}.json"))).ok()?;
        let row: Row = serde_json::from_reader(std::io::BufReader::new(file)).ok()?;
        subagent_from_json(&row.subagent)
    }

    /// With "Merge finished work automatically" on, merges each finished worktree writer once its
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
                            Some(i) => format!(
                                "Merged automatically — combined folder needs a fresh check. {}",
                                &msg[i..]
                            ),
                            None => "Merged automatically — combined folder needs a fresh check."
                                .to_string(),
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
                drop(st);
                // Any `qa` subagent queued behind this merge can now launch against the merged folder.
                this.pump();
            }
        });
    }

    /// The card's "Merge into chat" (owner only: `merge_subagent`; the agents' tools can't reach
    /// it). Afterwards auto-merge gets another go, as writers it skipped may now be mergeable,
    /// and `pump()` wakes any `qa` subagent that was waiting for this merge to finish.
    pub fn merge_into_chat(&self, id: &str) -> Result<String, String> {
        let result = self.merge_once(id);
        if result.is_ok() {
            evict_ended(&mut self.state());
        }
        self.auto_merge();
        self.pump();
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
                let mut merged_record: Option<(String, String, String)> = None;
                if let Some(s) = st.subs.get_mut(self.id) {
                    if self.merged {
                        let label = s
                            .info
                            .hub
                            .as_deref()
                            .and_then(|h| h.branch.clone())
                            .unwrap_or_else(|| self.id.to_string());
                        merged_record = Some((
                            folder_key(&s.chat_folder),
                            label,
                            s.worktree_start.clone().unwrap_or_default(),
                        ));
                    }
                    if let Some(h) = s.info.hub.as_mut() {
                        h.merge = if self.merged { "merged" } else { "ready" }.into();
                        if self.merged {
                            // An older "Not merged automatically" no longer holds.
                            h.merge_note = None;
                            h.merge_failed = false;
                        }
                    }
                }
                if let Some((folder, branch, start)) = merged_record {
                    st.merge_gen = st.merge_gen.saturating_add(1);
                    let mgen = st.merge_gen;
                    if !st.unchecked_merges.contains_key(&folder)
                        && st.unchecked_merges.len() >= MAX_UNCHECKED_FOLDERS
                    {
                        // Evict the folder whose newest merge is oldest to keep memory bounded.
                        if let Some(oldest) = st
                            .unchecked_merges
                            .iter()
                            .min_by_key(|(_, v)| v.last().map(|m| m.merge_gen).unwrap_or(0))
                            .map(|(k, _)| k.clone())
                        {
                            st.unchecked_merges.remove(&oldest);
                        }
                    }
                    let list = st.unchecked_merges.entry(folder).or_default();
                    list.retain(|m| m.branch != branch);
                    list.push(UncheckedMerge {
                        branch,
                        start,
                        merge_gen: mgen,
                    });
                    if list.len() > MAX_UNCHECKED_BRANCHES {
                        let drop_n = list.len() - MAX_UNCHECKED_BRANCHES;
                        list.drain(..drop_n);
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

    /// The subagents that run on a local model or wait for it to load, for `local_models`
    /// (T-232). Those still waiting for a free slot aren't using it yet.
    pub fn local_users(&self) -> Vec<crate::local_models::ModelUser> {
        let st = self.state();
        st.subs
            .iter()
            .filter(|(id, s)| s.gpu && !s.ended && !st.queue.contains(id))
            .filter_map(|(id, s)| {
                let (source, model) = s.model.key.strip_prefix("local:")?.split_once(':')?;
                let source = ["ollama", "strata"].into_iter().find(|k| *k == source)?;
                let member = s.info.hub.as_deref().map(|h| h.member.clone());
                Some(crate::local_models::ModelUser {
                    id: id.clone(),
                    kind: "subagent",
                    name: member
                        .filter(|m| !m.is_empty())
                        .unwrap_or_else(|| s.model.label.clone()),
                    chat: None,
                    since_ms: Some(s.info.started_ms).filter(|ms| *ms > 0),
                    source,
                    model: model.to_string(),
                    active: true,
                })
            })
            .collect()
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
/// whose merge is still pending (`ready` / `merging`) or a failed or stopped worktree writer with unclaimed
/// partial edits that can still be continued via `continue_from`.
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
                && !(s.worktree_start.is_some()
                    && !s.worktree_cleaned
                    && s.handed_off_to.is_none()
                    && matches!(s.info.status.as_str(), "failed" | "stopped"))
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

/// The chat session a reply's subagents belong to, once it has one.
fn parent_chat_id(st: &State, token: &str) -> Option<String> {
    st.parents.get(token)?.budget_chat_id.clone()
}

fn load_chat_links(dir: &Path) -> VecDeque<(String, String)> {
    load_or_default(&dir.join("chats.json"))
}

fn save_chat_links(dir: &Path, links: &VecDeque<(String, String)>) {
    let saved = serde_json::to_vec(links)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            crate::store::io::write_atomic_verified(&dir.join("chats.json"), &bytes)
                .map_err(|e| e.to_string())
        });
    if let Err(e) = saved {
        eprintln!("central-hub: couldn't save which chat started a subagent ({e})");
    }
}

/// Tokens the owner added to a chat's budget, by its sessions since the last reset.
fn extra_tokens(st: &State, budget_ids: &[String]) -> u64 {
    team::of(&st.chat_teams, budget_ids).map(|t| t.extra).sum()
}

/// All the tokens the team may use in the chat owning `p`.
fn chat_limit(st: &State, p: &Parent, settings: &SubagentSettings) -> u64 {
    settings
        .budget_tokens
        .saturating_add(extra_tokens(st, &p.budget_ids))
}

/// Whether only the share kept for handoffs is left, so nothing new may start.
fn low_budget(st: &State, p: &Parent, settings: &SubagentSettings) -> bool {
    parent_tokens(st, p) >= team::wrap_up_at(chat_limit(st, p, settings))
}

/// What the chat's model does about work the budget cut short.
fn after_budget(on_out: BudgetOut) -> &'static str {
    match on_out {
        BudgetOut::Ask => {
            "Don't do the remaining work yourself and don't start other members: end your reply with a short summary of what is done and what is left. Central shows the user the handoffs and asks how to go on."
        }
        BudgetOut::Lead => {
            "The user chose that you finish the remaining work yourself, from the handoffs; no other member can start."
        }
    }
}

/// The handoff in a wrapping-up member's reply: what follows the line that says only HANDOFF. The
/// reply can hold text from before it was asked (Antigravity returns all of it).
fn split_handoff(reply: &str) -> Option<String> {
    let mut rest = reply;
    let mut found = None;
    while let Some((line, after)) = rest.split_once('\n') {
        if line
            .trim_matches(|c: char| !c.is_alphanumeric())
            .eq_ignore_ascii_case("handoff")
        {
            found = Some(after.trim().to_string());
        }
        rest = after;
    }
    found.filter(|h| !h.is_empty())
}

type BudgetSnapshot = Vec<(String, u64)>;

/// Total subagent tokens used so far by the chat owning `p` (across replies and model switches
/// since the last context reset).
fn parent_tokens(st: &State, p: &Parent) -> u64 {
    let saved: u64 = p
        .budget_ids
        .iter()
        .map(|id| st.budgets.get(id).copied().unwrap_or(0))
        .sum();
    saved.saturating_add(p.unbound_tokens)
}

/// Records `delta` tokens under `chat_id` in `st.budgets`, bounding map size to `MAX_BUDGET_CHATS`.
fn record_budget_delta(st: &mut State, chat_id: &str, delta: u64) {
    let entry = st.budgets.entry(chat_id.to_string()).or_insert(0);
    *entry = entry.saturating_add(delta);
    st.budget_gen = st.budget_gen.saturating_add(1);
    if let Some(pos) = st.budget_order.iter().position(|x| x == chat_id) {
        st.budget_order.remove(pos);
    }
    st.budget_order.push_back(chat_id.to_string());
    while st.budget_order.len() > MAX_BUDGET_CHATS {
        if let Some(old) = st.budget_order.pop_front() {
            st.budgets.remove(&old);
        }
    }
}

/// Adds `delta` tokens to the parent's chat budget; returns `(new_total, optional_(gen, snapshot))`.
fn add_parent_tokens(
    st: &mut State,
    token: &str,
    delta: u64,
) -> Option<(u64, Option<(u64, BudgetSnapshot)>)> {
    let cid = st.parents.get(token)?.budget_chat_id.clone();
    let snap = if let Some(cid) = cid {
        record_budget_delta(st, &cid, delta);
        Some((st.budget_gen, budget_snapshot(st)))
    } else {
        if let Some(p) = st.parents.get_mut(token) {
            p.unbound_tokens = p.unbound_tokens.saturating_add(delta);
        }
        None
    };
    let total = st.parents.get(token).map(|p| parent_tokens(st, p))?;
    Some((total, snap))
}

fn budget_snapshot(st: &State) -> Vec<(String, u64)> {
    st.budget_order
        .iter()
        .filter_map(|id| st.budgets.get(id).map(|&t| (id.clone(), t)))
        .collect()
}

fn load_budgets(dir: &Path) -> Vec<(String, u64)> {
    load_or_default(&dir.join("budgets.json"))
}

fn save_budgets(dir: &Path, entries: &[(String, u64)]) {
    let Ok(bytes) = serde_json::to_vec(entries) else {
        return;
    };
    if let Err(e) = write_atomic_verified(&dir.join("budgets.json"), &bytes) {
        eprintln!("central-hub: couldn't save the team budgets ({e})");
    }
}

/// Builds a compact structured handoff of a subagent's progress so another subagent (via
/// `continue_from`), an automatic context reset, or the main agent can pick up seamlessly.
fn build_handoff_from_sub(s: &Sub) -> String {
    let mut parts = Vec::new();
    let task_preview: String = s.original_task.chars().take(1_200).collect();
    parts.push(format!("## Task\n{task_preview}"));
    if let Some(why) = s.stop_reason.as_deref().or(s.error.as_deref()) {
        parts.push(format!("## Stopped because\n{why}"));
    }
    if s.worktree_start.is_some() {
        let branch = s
            .info
            .hub
            .as_deref()
            .and_then(|h| h.branch.as_deref())
            .unwrap_or("unknown");
        if s.worktree_cleaned {
            parts.push(format!(
                "## Worktree\nNo files were changed on branch {branch}; empty worktree was removed."
            ));
        } else if let Some(summary) = &s.worktree_summary {
            parts.push(format!(
                "## Worktree\nPath: {}\nBranch: {branch}\nPartial changes already on disk:\n{summary}",
                s.cwd.display()
            ));
        } else {
            parts.push(format!(
                "## Worktree\nPath: {}\nBranch: {branch}",
                s.cwd.display()
            ));
        }
    }
    if let Some(written) = &s.written_handoff {
        parts.push(format!("## Its own handoff\n{written}"));
        return parts.join("\n\n");
    }
    if !s.steps.is_empty() {
        let list: Vec<String> = s.steps.iter().map(|st| format!("- {st}")).collect();
        parts.push(format!("## Completed steps\n{}", list.join("\n")));
    }
    let partial = crate::chats::next_prompt::strip_reply(&s.text);
    let partial = partial.trim();
    if !partial.is_empty() {
        let tail: String = if partial.chars().count() > 2_000 {
            let skip = partial.chars().count() - 2_000;
            format!("…{}", partial.chars().skip(skip).collect::<String>())
        } else {
            partial.to_string()
        };
        parts.push(format!("## Partial notes / output\n{tail}"));
    }
    parts.join("\n\n")
}

/// What a finished subagent cost, so the agent that leads can judge whether the next one pays.
fn used_line(s: &Sub) -> String {
    match s.info.hub.as_deref() {
        Some(h) if h.input_tokens + h.output_tokens + h.cached_tokens > 0 => format!(
            " Tokens: {} new input, {} from cache, {} output; {} tool steps.",
            h.input_tokens, h.cached_tokens, h.output_tokens, h.steps
        ),
        _ => String::new(),
    }
}

/// What the parent gets back once a subagent has ended.
fn outcome(s: &Sub, alternatives: &[String], on_out: BudgetOut) -> String {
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
        let reset_note = if s.auto_resets > 0 {
            format!(
                " (completed after {} automatic context handoff reset)",
                s.auto_resets
            )
        } else {
            String::new()
        };
        let checkout_note = if s.worktree_start.is_some() {
            let branch = s
                .info
                .hub
                .as_deref()
                .and_then(|h| h.branch.as_deref())
                .unwrap_or("its worktree");
            format!(
                "\n\n[Checkout note: any tests this writer ran only covered its isolated checkout ({branch}). After its patch merges into the chat's folder, the combined code needs a fresh check before trusting it — two clean patches can still break each other.]"
            )
        } else {
            String::new()
        };
        format!(
            "Subagent {} ({name}) finished{reset_note}.{}\n\n{body}{cut}{checkout_note}",
            s.info.id,
            used_line(s),
        )
    } else {
        let why = s
            .stop_reason
            .as_deref()
            .or(s.error.as_deref())
            .unwrap_or("It failed.");
        let mut out = format!("Subagent {} ({name}) didn't finish: {why}", s.info.id);
        if s.quota_failed {
            if alternatives.is_empty() {
                out.push_str(
                    "\n\nQuota/rate limit reached on this provider pool. No other member has quota left right now — finish the remaining work yourself or tell the user.",
                );
            } else {
                out.push_str(&format!(
                    "\n\nQuota/rate limit reached on this provider pool (do not retry it right now). Members with quota left: {}. Pick one of those to continue, or finish the remaining work yourself if little is left.",
                    alternatives.join(", ")
                ));
            }
        }
        if s.stop_reason.as_deref() == Some(BUDGET_REASON) {
            out.push_str("\n\n");
            out.push_str(after_budget(on_out));
        }
        if s.worktree_start.is_some() {
            if s.worktree_cleaned {
                out.push_str(
                    "\n\nWorktree: no files were changed before it stopped, so the empty worktree was removed automatically.",
                );
            } else {
                let branch = s
                    .info
                    .hub
                    .as_deref()
                    .and_then(|h| h.branch.as_deref())
                    .unwrap_or("unknown");
                let changed = s.worktree_summary.as_deref().unwrap_or("(uninspected)");
                out.push_str(&format!(
                    "\n\nWorktree kept at {} (branch {branch}).\nChanged files:\n{changed}\nTo have another subagent finish these edits in the same worktree with its handoff, call hub_start_subagent with continue_from: \"{}\". Or inspect the files there and finish it yourself if little work remains.",
                    s.cwd.display(),
                    s.info.id
                ));
            }
        }
        if let Some(handoff) = s.handoff.as_deref().filter(|h| !h.is_empty()) {
            out.push_str(&format!(
                "\n\n--- Handoff from {} ---\n{handoff}",
                s.info.id
            ));
        }
        out
    }
}

/// The subagent's prompt: who it works for, that it is read only, and its task.
fn brief(role: &str, task: &str) -> String {
    // The task comes first: the CLIs title a session by its first line, and these sessions show
    // in the sidebar (owner, 2026-12-20), so the title says what the subagent was asked.
    let rules = if role == "writer" {
        "You may edit, create and delete files in this folder to do the task above, but don't commit, "
            .to_string()
            + "push, switch branches or touch git otherwise, and don't run destructive commands. Other "
            + "agents may be working in the same repo: change only what the task needs. End with a short "
            + "summary of what you changed (files and why)"
    } else {
        "You are read only: read files and run read-only commands, but don't edit, create or delete "
            .to_string()
            + "anything. If a command is refused, read the files directly instead. End with a clear, "
            + "short final answer (under 500 words unless the task asks for more): the findings or "
            + "facts asked for, not a log of your steps"
    };
    format!(
        "{task}\n\n---\nYou are a {role} subagent working for another AI agent through Central. {rules}: it is handed back to the agent that asked, which sees nothing else you write."
    )
}

/// Prompt for a continuation or context-reset subagent: puts the task first (for sidebar title),
/// then injects the compact handoff of what was already done so it continues without redoing work.
fn brief_with_handoff(role: &str, task: &str, handoff: &str) -> String {
    let combined = format!(
        "{task}\n\n---\nHandoff from the earlier attempt (do NOT redo finished work; inspect any partial edits already on disk and finish what remains):\n{handoff}"
    );
    brief(role, &combined)
}

/// Prompt for a follow-up in a finished subagent's own session, which has its earlier work.
fn brief_follow_up(task: &str) -> String {
    format!(
        "{task}\n\n---\nThis is a follow-up from the agent you worked for. You are still read only. \
         Files may have changed since you read them: read again what you rely on. End with a \
         clear, short final answer: it is handed back to that agent, which sees nothing else you \
         write."
    )
}

/// A diff as `model` gets it: Antigravity's file reader shows no line numbers, so it gets them
/// here.
fn diff_for(model: &SubagentModel, d: &diff::DiffText) -> String {
    if model.key.starts_with("agy:") {
        diff::numbered(&d.text)
    } else {
        d.text.clone()
    }
}

/// How hard a member without an effort of its own thinks (T-135): high for a review, where less
/// misses real problems, and low for running checks. A writer keeps its tool's default.
fn default_effort(role: &str) -> Option<Effort> {
    match role {
        "reviewer" => Some(Effort::High),
        "qa" => Some(Effort::Low),
        _ => None,
    }
}

/// What a follow-up takes over from the finished subagent it goes on with.
struct FollowUp {
    session: String,
    context: u64,
    job: Job,
    effort: Option<Effort>,
    /// The diff it has seen, for the same case and for one that continues the follow-up.
    diff: Option<diff::DiffText>,
    /// What it was asked and answered before, for a fresh session if its context fills up.
    earlier: String,
}

/// The ended subagent `prev_id`, when the reply `token` may go on with it: started by the same
/// reply or in the same folder, and not already taken over.
fn continuable<'a>(st: &'a State, token: &str, prev_id: &str) -> Result<&'a Sub, String> {
    let folder = &st
        .parents
        .get(token)
        .ok_or("This chat's reply has ended.")?
        .cwd;
    let prev = st
        .subs
        .get(prev_id)
        .ok_or_else(|| format!("No subagent `{prev_id}` to continue from."))?;
    if prev.parent_token != token && folder_key(&prev.chat_folder) != folder_key(folder) {
        return Err(format!(
            "Subagent `{prev_id}` belongs to a different folder."
        ));
    }
    if !prev.ended {
        return Err(format!(
            "Subagent `{prev_id}` is still running; wait for it or cancel it first."
        ));
    }
    if let Some(other) = &prev.handed_off_to {
        return Err(format!(
            "Subagent `{prev_id}` was already continued by `{other}`: continue from that one."
        ));
    }
    Ok(prev)
}

fn enabled_settings(f: &SettingsFn) -> Result<SubagentSettings, String> {
    let s = f();
    if s.enabled {
        Ok(s)
    } else {
        Err("The user turned off using the team in chats (Central's Roster).".into())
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
    if let Err(e) = write_atomic_verified(&dir.join(format!("{id}.json")), &bytes) {
        eprintln!("central-hub: couldn't save a subagent's log ({e})");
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
                    member: h("member"),
                    model_key: h("modelKey"),
                    model: h("model"),
                    provider: h("provider"),
                    role: h("role"),
                    access: h("access"),
                    place: h("place"),
                    tokens: hub["tokens"].as_u64().unwrap_or(0),
                    // Logs saved before T-135 have only the total.
                    input_tokens: hub["inputTokens"].as_u64().unwrap_or(0),
                    output_tokens: hub["outputTokens"].as_u64().unwrap_or(0),
                    cached_tokens: hub["cachedTokens"].as_u64().unwrap_or(0),
                    steps: hub["steps"].as_u64().unwrap_or(0),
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
                    // Logs saved before T-133 have none.
                    rules: serde_json::from_value(hub["rules"].clone()).unwrap_or_default(),
                }
            })
        }),
    })
}

/// Subagent sessions by the CLI's own session id, with a label for each
/// ("subagent: reviewer, Haiku 5.5"). The chat lists leave them out (T-142; they showed in the
/// sidebar before). Saved in `<dir>/sessions.json`, loaded at startup by `load_sessions`, read by
/// `chats::without_subagents`.
static SESSIONS: LazyLock<Mutex<VecDeque<(String, String)>>> = LazyLock::new(Default::default);
/// Labels kept; the oldest go first.
const MAX_SESSION_LABELS: usize = 2000;
/// Where `load_sessions` found the labels, so `session_labels` can read what another Central added.
static SESSIONS_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Adds the labels in `<dir>/sessions.json` that `list` doesn't have. A dev app and the installed
/// one share the file, so each must keep what the other wrote (T-168). Called by `label_session`,
/// `load_sessions` and `session_labels`.
fn merge_saved_labels(list: &mut VecDeque<(String, String)>, dir: &Path) {
    let Ok(bytes) = std::fs::read(dir.join("sessions.json")) else {
        return;
    };
    let saved: Vec<(String, String)> = serde_json::from_slice(&bytes).unwrap_or_default();
    let known: HashSet<String> = list.iter().map(|(id, _)| id.clone()).collect();
    list.extend(saved.into_iter().filter(|(id, _)| !known.contains(id)));
}

fn label_session(dir: &Path, session_id: &str, label: &str) {
    let mut list = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    if list.iter().any(|(id, l)| id == session_id && l == label) {
        return;
    }
    merge_saved_labels(&mut list, dir);
    list.retain(|(id, _)| id != session_id);
    list.push_back((session_id.to_string(), label.to_string()));
    while list.len() > MAX_SESSION_LABELS {
        list.pop_front();
    }
    if let Ok(bytes) = serde_json::to_vec(&*list) {
        let _ = write_atomic_verified(&dir.join("sessions.json"), &bytes);
    }
}

/// Reads the subagent session labels (oldest first), then restores lost ones from the saved logs
/// on a thread of its own; called once at startup.
pub fn load_sessions(data_dir: &Path) {
    let dir = data_dir.join("subagents");
    merge_saved_labels(
        &mut SESSIONS.lock().unwrap_or_else(|e| e.into_inner()),
        &dir,
    );
    let _ = SESSIONS_DIR.set(dir.clone());
    std::thread::spawn(move || restore_labels(&dir));
}

/// Labels the sessions named in the saved subagent logs that have no label, because another
/// Central overwrote it before T-168. Called by `load_sessions`.
fn restore_labels(dir: &Path) {
    #[derive(serde::Deserialize)]
    struct Saved {
        subagent: Value,
        events: Vec<Value>,
    }
    let known = session_labels();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let is_log = path.extension().is_some_and(|e| e == "json")
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(valid_sub_id);
        if !is_log {
            continue;
        }
        let Some(log) = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok())
        else {
            continue;
        };
        let hub = &log.subagent["hub"];
        let (Some(role), Some(model)) = (hub["role"].as_str(), hub["model"].as_str()) else {
            continue;
        };
        for id in log
            .events
            .iter()
            .filter(|e| e["kind"] == "started")
            .filter_map(|e| e["session_id"].as_str())
            .filter(|id| !id.is_empty() && !known.contains_key(*id))
        {
            label_session(dir, id, &format!("subagent: {role}, {model}"));
        }
    }
}

/// The labels of subagent sessions, by session id, with those another running Central added.
pub fn session_labels() -> HashMap<String, String> {
    let mut list = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(dir) = SESSIONS_DIR.get() {
        merge_saved_labels(&mut list, dir);
    }
    list.iter().cloned().collect()
}

/// The mode a member runs in: read only unless it writes, else what the Roster says, which follows
/// the chat by default (T-209). A chat that asks every time gives its writers Accept edits: starting
/// them was the owner's yes. Called by `Subagents::start`.
fn member_mode(write: bool, chat: PermissionMode, setting: MemberPermissions) -> PermissionMode {
    match (write, setting, chat) {
        (false, ..) => PermissionMode::Plan,
        (true, MemberPermissions::Auto, _) => PermissionMode::Auto,
        (true, MemberPermissions::AcceptEdits, _) => PermissionMode::AcceptEdits,
        (true, MemberPermissions::Chat, PermissionMode::Auto | PermissionMode::FullAccess) => chat,
        (true, MemberPermissions::Chat, _) => PermissionMode::AcceptEdits,
    }
}

/// Opens the approval cards of a Claude Code writer on Auto and starts it (T-209): what Claude Code's
/// checker leaves open, or on a local model what isn't on Central's list, asks the owner.
fn start_asking_claude(
    app: &AppHandle,
    mut cmd: CliCommand,
    parser: LineParser,
    label: &str,
    resume: Option<&str>,
    local: bool,
) -> Result<std::io::Result<RunningTask>, String> {
    let approvals = app.state::<crate::approvals::Approvals>();
    let source = crate::approvals::ApprovalSource::Chat {
        chat_id: resume.map(str::to_string),
        model: Some(label.to_string()),
    };
    let session = approvals.open(source, &cmd.cwd.clone(), None)?;
    session.name_asker("Claude Code", &format!("Subagent ({label})"));
    session.arm_commands(&mut cmd);
    if local {
        session.use_safe_list();
    }
    Ok(session.start_steerable(cmd, parser, crate::providers::process::Limits::default()))
}

/// Starts a subagent on the real CLIs through the same builders as a new chat
/// (`chats::runs::plan_new*`), in `cwd`: read only (Plan mode / read-only sandbox), or for a
/// writer what `member_mode` says, then cut down to its rules and the tools
/// its job needs (`rules::deliver::arm_subagent`). Its session is saved like any chat's, and a
/// follow-up continues it as a chat's next message would (`chats::runs::plan_run`).
fn launch_real(app: &AppHandle, spec: &LaunchSpec) -> Result<Launched, String> {
    use crate::chats::runs;
    use crate::providers::credentials::WindowsCredentialStore;
    use crate::providers::process::{self, Limits};
    use crate::providers::{claude_cli, grok, grok_acp, ollama};

    let LaunchSpec {
        model,
        cwd,
        prompt,
        job,
        mode,
        effort,
        resume,
        history,
    } = spec;
    let (job, resume) = (*job, resume.as_deref());
    let chats = app.state::<crate::chats::ChatsState>();
    let chat_runs = app.state::<runs::ChatRuns>();
    let roots = &chats.roots;
    let folder = cwd
        .to_str()
        .ok_or("This chat's folder has a name the hub can't pass on.")?;
    let mode = *mode;
    let failed = |e: std::io::Error| format!("Couldn't start {}: {e}.", model.label);
    let (kind, rest) = model
        .key
        .split_once(':')
        .ok_or("That model key isn't valid.")?;
    let mut rules = Vec::new();
    // Trims the chat's command to a subagent's and notes the rules it was given.
    let mut arm = |tool, cmd: &mut _, parser, local| -> Result<_, String> {
        let (parser, given) = arm_subagent(tool, job, cmd, parser, local, resume)?;
        rules = given;
        Ok(parser)
    };
    let go_on = |tool, session: &str, backend: Option<&crate::chats::backends::ChatBackend>| {
        // Subagent sessions are chats the owner can open and write in too.
        if chat_runs.is_chat_running(tool, session) {
            return Err("The owner is using that subagent's chat right now. Try again later, or start a new subagent without continue_from.".into());
        }
        runs::plan_run(
            roots,
            runs::find_claude(&roots.home),
            &crate::chats::model::ChatSummary {
                tool,
                id: session.to_string(),
                title: String::new(),
                folder: Some(folder.to_string()),
                updated_ms: 0,
                thread: None,
                group_tool: None,
            },
            prompt,
            mode,
            backend,
            &WindowsCredentialStore,
        )
    };
    let (task, tool, source) = match kind {
        "claude" => {
            let effort = crate::chats::claude_models::offered()
                .iter()
                .find(|m| m.id == rest)
                .and_then(|m| catalog::nearest_effort(*effort, &m.efforts));
            let (mut cmd, parser) = match resume {
                Some(session) => {
                    let (mut cmd, parser) = go_on(Tool::ClaudeCode, session, None)?;
                    cmd.args.extend(["--model".into(), rest.into()]);
                    if let Some(e) = effort {
                        cmd.args.extend(["--effort".into(), e.word().into()]);
                    }
                    (cmd, parser)
                }
                None => runs::plan_new(
                    roots,
                    runs::find_claude(&roots.home),
                    &[],
                    Tool::ClaudeCode,
                    rest,
                    effort,
                    Some(folder),
                    prompt,
                    mode,
                )?,
            };
            claude_cli::keep_haiku_in_plan(&mut cmd);
            let parser = arm(Tool::ClaudeCode, &mut cmd, parser, None)?;
            // Its input stays open while it works, so it can be asked to wrap up (T-144).
            claude_cli::make_interactive(&mut cmd);
            let task = if mode == PermissionMode::Auto {
                start_asking_claude(app, cmd, parser, &model.label, resume, false)?
            } else {
                process::start_steerable(cmd, parser, Limits::default())
            };
            (task.map_err(failed)?, Tool::ClaudeCode, None)
        }
        "agy" => {
            let families = runs::agy_models(roots, &chat_runs, false)?;
            let family = families
                .iter()
                .find(|f| f.id == rest)
                .ok_or("That Antigravity model isn't installed any more.")?;
            let (mut cmd, parser) = match resume {
                Some(session) => go_on(Tool::Antigravity, session, None)?,
                None => runs::plan_new(
                    roots,
                    None,
                    &families,
                    Tool::Antigravity,
                    rest,
                    catalog::agy_effort(family, *effort),
                    Some(folder),
                    prompt,
                    mode,
                )?,
            };
            let parser = arm(Tool::Antigravity, &mut cmd, parser, None)?;
            // A writer asks the owner what its mode doesn't allow, on a card (T-140); reviewers
            // and QA are read only, so what they ask is refused.
            let task = if job == Job::Write && mode != PermissionMode::FullAccess {
                let source = crate::approvals::ApprovalSource::Chat {
                    chat_id: resume.map(str::to_string),
                    model: Some(model.label.clone()),
                };
                let asker = Some(format!("Subagent ({})", model.label));
                let session = app.state::<crate::approvals::Approvals>().open_acp(
                    Tool::Antigravity.label(),
                    source,
                    &cmd.cwd.clone(),
                    asker,
                )?;
                if mode == PermissionMode::AcceptEdits {
                    session.offer_auto();
                }
                session.start_acp(cmd, parser, Limits::default())
            } else {
                process::start_interactive_plain(cmd, parser, Limits::default())
            };
            (task.map_err(failed)?, Tool::Antigravity, None)
        }
        "grok" => {
            let families = runs::grok_models(roots, &chat_runs, false)?;
            let family = families
                .iter()
                .find(|f| f.id == rest)
                .ok_or("That Grok model isn't offered any more.")?;
            let open = match resume {
                Some(session) => {
                    if chat_runs.is_chat_running(Tool::Grok, session) {
                        return Err("The owner is using that subagent's chat right now. Try again later, or start a new subagent without continue_from.".into());
                    }
                    grok_acp::Open::Resume {
                        session_id: session.to_string(),
                    }
                }
                None => grok_acp::Open::New,
            };
            let (mut cmd, parser) = grok::run(
                roots,
                &WindowsCredentialStore,
                grok::Start {
                    open,
                    cwd: cwd.clone(),
                    model: Some(family.id.clone()),
                    effort: catalog::nearest_effort(*effort, &family.efforts),
                    // Plan mode alone still lets commands be asked for: a reader gets Grok's deny
                    // rules, which hold whatever the model tries.
                    access: if job == Job::Write {
                        grok_acp::Access::Mode(mode)
                    } else {
                        grok_acp::Access::ReadOnly
                    },
                    prompt,
                },
            )?;
            let parser = arm(Tool::Grok, &mut cmd, parser, None)?;
            let task = if job == Job::Write && mode != PermissionMode::FullAccess {
                let source = crate::approvals::ApprovalSource::Chat {
                    chat_id: resume.map(str::to_string),
                    model: Some(model.label.clone()),
                };
                let session = app.state::<crate::approvals::Approvals>().open_acp(
                    Tool::Grok.label(),
                    source,
                    &cmd.cwd.clone(),
                    Some(format!("Subagent ({})", model.label)),
                )?;
                if mode == PermissionMode::AcceptEdits {
                    session.offer_auto();
                }
                session.start_acp(cmd, parser, Limits::default())
            } else {
                process::start_interactive_plain(cmd, parser, Limits::default())
            };
            (task.map_err(failed)?, Tool::Grok, None)
        }
        "codex" => {
            let (mut cmd, parser) = match resume {
                Some(session) => go_on(Tool::Codex, session, None)?,
                None => {
                    let models = runs::codex_models(&chat_runs, false)?;
                    let effort = models
                        .iter()
                        .find(|m| m.id == rest)
                        .and_then(|m| catalog::nearest_effort(*effort, &m.efforts));
                    runs::plan_new_codex(
                        roots,
                        &WindowsCredentialStore,
                        &models,
                        rest,
                        effort,
                        Some(folder),
                        prompt,
                        mode,
                    )?
                }
            };
            let parser = arm(Tool::Codex, &mut cmd, parser, None)?;
            (
                process::start_interactive_plain(cmd, parser, Limits::default()).map_err(failed)?,
                Tool::Codex,
                None,
            )
        }
        "local" | "api" => {
            let (source, name) = rest.split_once(':').ok_or("That model key isn't valid.")?;
            let (mut cmd, parser, backend) = match resume {
                Some(session) => {
                    let backend = crate::chats::backends::ChatBackend {
                        source: source.to_string(),
                        model: name.to_string(),
                    };
                    let (cmd, parser) = go_on(Tool::ClaudeCode, session, Some(&backend))?;
                    (cmd, parser, backend)
                }
                None => runs::plan_new_local(
                    roots,
                    runs::find_claude(&roots.home),
                    &runs::current_local_sources(roots, Some(source)),
                    source,
                    name,
                    runs::Engine::ClaudeCode,
                    Some(folder),
                    prompt,
                    mode,
                    &WindowsCredentialStore,
                )?,
            };
            // The session remembers its local model, so it reopens and continues on it (as a
            // chat started on it would, `chats::runs::launch`).
            let handle = app.clone();
            let app = app.clone();
            let mut parser = arm(Tool::ClaudeCode, &mut cmd, parser, Some((source, name)))?;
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
            claude_cli::make_interactive(&mut cmd);
            let task = if mode == PermissionMode::Auto {
                start_asking_claude(&handle, cmd, parser, &model.label, resume, true)?
            } else {
                process::start_steerable(cmd, parser, Limits::default())
            };
            (
                task.map_err(failed)?,
                Tool::ClaudeCode,
                Some(source.to_string()),
            )
        }
        _ => return Err("That model key isn't valid.".into()),
    };
    let steer = task.control().map(|control| steer_for(tool, control));
    let task = if source.as_deref() == Some("ollama") {
        let name = rest.split_once(':').map_or(rest, |(_, n)| n).to_string();
        let url = ollama::normalize_base_url(None);
        let sent = crate::chats::handoff::estimate_tokens(prompt)
            + history
            + rules
                .iter()
                .filter(|r| r.state == "sent")
                .map(|r| r.tokens)
                .sum::<u64>();
        let need = context_guard::needed(sent);
        context_guard::watch(task, model.label.clone(), need, move || {
            ollama::running_context_length(&url, &name, Duration::from_millis(300))
        })
    } else {
        task
    };
    let hold: Option<Box<dyn Send>> = if source.as_deref() == Some("strata") {
        Some(Box::new(
            crate::providers::strata_runtime::StrataUse::try_new(app.clone())?,
        ))
    } else {
        None
    };
    let mut meter = runs::chat_meter(tool, source.as_deref(), model.label.clone());
    if let Some(session) = resume {
        // What the session cost before isn't this run's.
        let usage = app.state::<crate::usage::UsageState>();
        meter = meter.resuming(session, usage.session_baseline(session));
    }
    Ok(Launched {
        task,
        meter,
        hold,
        rules,
        steer,
    })
}

/// How a message reaches a running subagent, as `ChatRuns::steer` does for a chat's reply.
fn steer_for(tool: Tool, control: Arc<crate::providers::process::Control>) -> SteerFn {
    use crate::providers::{acp, claude_cli, codex_app_server};
    Arc::new(move |session, text| {
        let id = crate::chats::runs::new_uuid();
        let write = |line: &str| control.send_line(line);
        match tool {
            Tool::Antigravity | Tool::Grok => acp::steer(session, &id, text, write),
            Tool::Codex => codex_app_server::steer(session, &id, text, write),
            _ => write(&claude_cli::steer_line(&id, text)).is_ok(),
        }
    })
}

/// Creates an isolated worktree for a writer from the chat's folder on its current branch
/// (T-101's `worktrees::create`: a new `hub/` branch, nothing forced): returns path, branch and
/// start commit, or `WorktreeError::NotGitRepo` when the folder isn't inside a git repository.
fn make_worktree(
    app: &AppHandle,
    folder: &Path,
    title: &str,
) -> Result<(PathBuf, String, String), WorktreeError> {
    use crate::workspace::git::run_git_with_timeout;
    let wait = Duration::from_secs(10);
    let inside = run_git_with_timeout(folder, ["rev-parse", "--is-inside-work-tree"], wait)
        .map_err(WorktreeError::Other)?;
    if !inside.success() {
        let err = inside.combined_error();
        if err.to_ascii_lowercase().contains("not a git repository") {
            return Err(WorktreeError::NotGitRepo);
        }
        return Err(WorktreeError::Other(err.trim().to_string()));
    }
    if inside.stdout.trim() != "true" {
        return Err(WorktreeError::NotGitRepo);
    }
    let branch = run_git_with_timeout(folder, ["branch", "--show-current"], wait)
        .map_err(WorktreeError::Other)?;
    let base = branch.stdout.trim().to_string();
    if !branch.success() || base.is_empty() {
        return Err(WorktreeError::Other(
            "This chat's folder is on a detached HEAD; check out a branch so writers can use worktrees.".into(),
        ));
    }
    let chats = app.state::<crate::chats::ChatsState>();
    let folder_str = folder
        .to_str()
        .ok_or_else(|| WorktreeError::Other("This chat's folder has an odd name.".into()))?;
    let made = crate::chats::worktrees::create(&chats.worktrees, folder_str, &base, title)
        .map_err(WorktreeError::Other)?;
    let path = PathBuf::from(&made.worktree.path);
    let head =
        run_git_with_timeout(&path, ["rev-parse", "HEAD"], wait).map_err(WorktreeError::Other)?;
    let start = head.stdout.trim().to_string();
    if !head.success() || start.len() != 40 {
        return Err(WorktreeError::Other(
            "Couldn't read the new worktree's first commit.".into(),
        ));
    }
    Ok((path, made.worktree.branch, start))
}

/// Inspects a failed/stopped writer's worktree for BOTH uncommitted changes (`git status`) and
/// commits ahead of `start` (`git rev-parse HEAD` / `git diff --stat <start>`) so untouched
/// worktrees can be cleaned automatically and partial edits are never lost. Conservatively
/// reports `has_changes = true` if git fails.
fn inspect_worktree_real(path: &Path, start: &str) -> WorktreeInspection {
    use crate::workspace::git::run_git_with_timeout;
    let wait = Duration::from_secs(5);
    let Ok(status) =
        run_git_with_timeout(path, ["status", "--short", "--untracked-files=all"], wait)
    else {
        return WorktreeInspection {
            has_changes: true,
            summary: "(couldn't inspect git status; kept worktree to be safe)".into(),
        };
    };
    if !status.success() {
        return WorktreeInspection {
            has_changes: true,
            summary: "(couldn't inspect git status; kept worktree to be safe)".into(),
        };
    }
    let head = run_git_with_timeout(path, ["rev-parse", "HEAD"], wait).ok();
    let ahead = match &head {
        Some(h) if h.success() => {
            let cur = h.stdout.trim();
            !start.is_empty() && cur != start
        }
        // Conservative: if we can't read HEAD, assume changes exist so nothing is discarded.
        _ => true,
    };
    let status_text = status.stdout.trim();
    if status_text.is_empty() && !ahead {
        return WorktreeInspection {
            has_changes: false,
            summary: String::new(),
        };
    }
    let mut parts = Vec::new();
    if !status_text.is_empty() {
        let lines: Vec<&str> = status_text.lines().take(30).collect();
        let extra = status_text.lines().count().saturating_sub(lines.len());
        let mut s = lines.join("\n");
        if extra > 0 {
            s.push_str(&format!("\n... and {extra} more files"));
        }
        parts.push(s);
    }
    let diff_args: Vec<&str> = if start.len() == 40 && start.bytes().all(|b| b.is_ascii_hexdigit())
    {
        vec!["diff", "--stat", start]
    } else {
        vec!["diff", "--stat"]
    };
    if let Ok(diff) = run_git_with_timeout(path, diff_args, wait)
        && diff.success()
        && !diff.stdout.trim().is_empty()
    {
        let stat: String = diff.stdout.trim().chars().take(1_000).collect();
        parts.push(stat);
    }
    if parts.is_empty() && ahead {
        parts.push("(commits made ahead of worktree start)".into());
    }
    WorktreeInspection {
        has_changes: true,
        summary: parts.join("\n"),
    }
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

/// The local models on disk. Called by the catalog.
fn installed_local(app: &AppHandle) -> catalog::Installed {
    catalog::Installed {
        strata: app
            .state::<crate::providers::strata_runtime::StrataRuntime>()
            .installed_ids(),
        ollama: crate::providers::ollama_runtime::installed_models(),
    }
}

/// Makes a local model ready before its subagent launches (T-141): starts Ollama, or
/// loads the Strata model (asking the owner unless they saved settings for it). Set as
/// `Inner::prepare`; blocks, so only a subagent's own thread calls it.
fn prepare_real(
    app: &AppHandle,
    spec: &PrepareSpec,
    cancel: &AtomicBool,
    status: &dyn Fn(&str),
) -> Result<(), String> {
    use crate::providers::{ollama_runtime, strata_runtime};
    if spec.model_key.starts_with("local:ollama:") {
        ollama_runtime::ensure_running(cancel, status)
    } else if let Some(id) = spec.model_key.strip_prefix("local:strata:") {
        let ask = strata_runtime::StrataAsk::new(&spec.id, id, &spec.role, &spec.title);
        strata_runtime::ensure_loaded(app, ask, cancel, status)
    } else {
        Ok(())
    }
}

/// Which of a team's members can work now, saved or still being edited (blocking work: it reads
/// the model lists of the tools the team uses, side by side).
#[tauri::command]
pub async fn check_team(app: AppHandle, team: RosterPreset) -> Result<Vec<MemberStatus>, String> {
    crate::guard::answered(async move {
        tauri::async_runtime::spawn_blocking(move || {
            let chats = app.state::<crate::chats::ChatsState>();
            let runs = app.state::<crate::chats::runs::ChatRuns>();
            let (roots, runs, app) = (&chats.roots, &*runs, &app);
            let models: Vec<SubagentModel> = std::thread::scope(|scope| {
                let reads: Vec<_> = team::groups_of(&team)
                    .into_iter()
                    .map(|g| {
                        scope
                            .spawn(move || catalog::group(roots, runs, g, &|| installed_local(app)))
                    })
                    .collect();
                reads
                    .into_iter()
                    .flat_map(|r| r.join().unwrap_or_default())
                    .collect()
            });
            let quotas = crate::usage::quota::read_provider_quotas(roots, &[]);
            member_statuses(&team, &models, &quotas)
        })
        .await
        .map_err(|e| e.to_string())
    })
    .await
}

/// Every worker of `team` against the models and quotas read now. Called by `check_team`.
fn member_statuses(
    team: &RosterPreset,
    models: &[SubagentModel],
    quotas: &[crate::usage::model::ProviderQuota],
) -> Vec<MemberStatus> {
    use crate::store::model::ProviderKind;
    team.agents
        .iter()
        .filter(|a| !a.is_lead())
        .map(|a| {
            let found = team::find_model(a, models);
            let q = found
                .as_ref()
                .ok()
                .and_then(|m| quota::model_quota(&m.key, quotas, None));
            MemberStatus {
                agent_id: a.id.clone(),
                state: match &found {
                    Ok(_) => "ready",
                    Err(team::Missing::NotListed(_)) => "notFound",
                    Err(team::Missing::Unavailable(_)) => "unavailable",
                },
                reason: found.err().map(|e| e.reason().to_string()),
                in_chats: a.in_chats(),
                paid: matches!(
                    a.provider,
                    ProviderKind::AnthropicApi | ProviderKind::OpenAi | ProviderKind::GrokApi
                ),
                quota_left: q.as_ref().and_then(|q| q.remaining_pct),
                exhausted: q.is_some_and(|q| q.exhausted),
            }
        })
        .collect()
}

/// A chat's team, its tokens and any handoffs waiting for the owner.
#[tauri::command]
pub fn get_chat_team(app: AppHandle, tool: Tool, id: String) -> ChatTeamStatus {
    let (all, budget) = crate::chats::runs::conversation_ids(&app, tool, &id);
    app.state::<Subagents>().chat_team_status(&all, &budget)
}

/// The owner's answer to "the budget ran out"; returns the message to send.
#[tauri::command]
pub fn choose_team_budget(
    app: AppHandle,
    tool: Tool,
    id: String,
    choice: BudgetChoice,
) -> Result<String, String> {
    let (all, _) = crate::chats::runs::conversation_ids(&app, tool, &id);
    app.state::<Subagents>().budget_choice(&all, choice)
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
    crate::guard::answered(async move {
        if !valid_sub_id(&subagent_id) {
            return Err("That isn't a subagent id.".into());
        }
        tauri::async_runtime::spawn_blocking(move || {
            app.state::<Subagents>().merge_into_chat(&subagent_id)
        })
        .await
        .map_err(|e| e.to_string())?
    })
    .await
}

/// The owner's Stop on a subagent; false when it had already ended.
#[tauri::command]
pub fn cancel_subagent(subs: tauri::State<'_, Subagents>, subagent_id: String) -> bool {
    valid_sub_id(&subagent_id) && subs.cancel_by_owner(&subagent_id)
}

#[cfg(test)]
mod tests;
