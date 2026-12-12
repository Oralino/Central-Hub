//! Sidebar chat import (T-009): project folders and chats found in Claude Code and
//! Antigravity history, merged by folder. Read-only, apart from `copy_app_chat` (T-024),
//! which writes a copy into the `agy` CLI's folder on the owner's explicit click.
//! The Tauri commands below are called by `src/chats/api.ts`.

pub mod agy_history;
pub mod antigravity;
pub mod backends;
pub mod claude;
pub mod handoff;
pub mod hub;
pub mod model;
pub mod runs;
pub mod threads;

use std::collections::HashMap;
use std::sync::Mutex;

use crate::extensions::roots::Roots;
use model::{
    ChatIndex, ChatSummary, ChatToolStatus, Folder, Message, Role, Tool, ToolGroup, Transcript,
};

/// Newest stitched messages kept when a multi-segment thread transcript is opened.
const STITCHED_TRANSCRIPT_KEEP: usize = 400;

/// Order of tool rows inside a folder.
const TOOL_ORDER: [Tool; 4] = [Tool::ClaudeCode, Tool::Antigravity, Tool::Codex, Tool::Hub];

pub struct ChatsState {
    pub roots: Roots,
    claude: Mutex<claude::ClaudeScanner>,
    /// Last index, so opening a chat can find its folder and title without a rescan.
    last: Mutex<Vec<ChatSummary>>,
    /// Chats running on a Local · API model (T-034), kept in the app data folder.
    pub backends: backends::Backends,
    /// The hub's own Plain chats (T-035), saved in the app data folder.
    pub hub: hub::HubStore,
    /// Multi-model chat threads and cached handoffs (T-046), kept in `<app data>/chat-threads.json`.
    pub threads: threads::ThreadStore,
    /// Background worker queue updating chat handoffs (T-046).
    pub handoffs: handoff::HandoffManager,
}

/// Cleaned `User`/`Assistant` messages across a chat or thread, used for handoff rendering
/// and switch-back delta extraction (T-046).
pub struct CollectedMessages {
    pub messages: Vec<Message>,
    pub first_request: String,
    pub total_chars: usize,
    /// True when a segment's session could not be read, so counts no longer line up with the
    /// stored segment boundaries; callers must not save handoffs computed from it.
    pub incomplete: bool,
}

impl CollectedMessages {
    /// Builds the summary fields (`first_request`, `total_chars`) from already cleaned turns.
    /// Used by `collect_thread_messages` and `runs::get_chat_context` (which reuses one parse).
    pub fn from_clean(messages: Vec<Message>, incomplete: bool) -> Self {
        let first_request = messages
            .iter()
            .find(|m| m.role == Role::User)
            .map(|m| m.text.clone())
            .unwrap_or_default();
        let total_chars = messages.iter().map(|m| m.text.chars().count()).sum();
        Self {
            messages,
            first_request,
            total_chars,
            incomplete,
        }
    }
}

impl ChatsState {
    pub fn new(roots: Roots, data_dir: &std::path::Path) -> Self {
        Self {
            roots,
            claude: Mutex::new(claude::ClaudeScanner::default()),
            last: Mutex::new(Vec::new()),
            backends: backends::Backends::load(data_dir),
            hub: hub::HubStore::new(data_dir),
            threads: threads::ThreadStore::load(data_dir),
            handoffs: handoff::HandoffManager::new(),
        }
    }

    /// Scans every tool, folds multi-segment threads into their active row, and builds the sidebar index.
    pub fn list(&self) -> ChatIndex {
        let mut warnings = Vec::new();
        let mut chats = {
            let mut scanner = self.claude.lock().unwrap_or_else(|e| e.into_inner());
            let archived = scanner.archived_session_ids(&self.roots.claude_session_dirs());
            scanner.scan_excluding(&self.roots.claude_projects(), &archived)
        };
        let app_db = self.roots.agy_app_db();
        let cli_db = self.roots.agy_cli_db();
        chats.extend(antigravity::scan(&[&app_db, &cli_db], &mut warnings));
        let hub_chats = self.hub.list(&mut warnings);
        chats.extend(hub_chats.iter().map(hub::HubChat::summary));
        // Fold switched threads BEFORE `build_index` so only each thread's active segment appears.
        let chats = self.threads.fold_summaries(chats);
        // Codex keeps sessions in ~/.codex/sessions/; not installed on this PC yet, so
        // there is no scanner. It would add its chats here.
        let tools = vec![
            status(Tool::ClaudeCode, self.roots.claude_dir().is_dir(), &chats),
            status(
                Tool::Antigravity,
                app_db.is_file() || cli_db.is_file() || self.roots.agy_exe().is_file(),
                &chats,
            ),
            status(Tool::Codex, self.roots.codex_dir().is_dir(), &chats),
        ];
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = chats.clone();
        let mut index = build_index(chats, tools, warnings);
        index.via = self.backends.labels();
        index.via.extend(hub_chats.iter().map(|c| {
            let backend = backends::ChatBackend {
                source: c.source.clone(),
                model: c.model.clone(),
            };
            (c.id.clone(), backend.label())
        }));
        index
    }

    /// A chat from the last scan; how T-010 finds a chat's folder without trusting the UI.
    pub fn summary(&self, tool: Tool, id: &str) -> Option<ChatSummary> {
        self.last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|c| c.tool == tool && c.id == id)
            .cloned()
    }

    /// Returns the JSONL file path for a Claude Code session id, scanning once if not cached yet.
    pub fn claude_path(&self, id: &str) -> Option<std::path::PathBuf> {
        if let Some(p) = self
            .claude
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .path_of(id)
            .cloned()
        {
            return Some(p);
        }
        let mut scanner = self.claude.lock().unwrap_or_else(|e| e.into_inner());
        let archived = scanner.archived_session_ids(&self.roots.claude_session_dirs());
        scanner.scan_excluding(&self.roots.claude_projects(), &archived);
        scanner.path_of(id).cloned()
    }

    /// Reads every raw message (no `TRANSCRIPT_KEEP` cap) for one segment, plus Claude's last
    /// `message.model` when available.
    pub fn read_raw_messages(
        &self,
        tool: Tool,
        id: &str,
    ) -> Result<(Vec<Message>, Option<String>), String> {
        match tool {
            Tool::Hub => {
                let chat = self.hub.load(id)?;
                Ok((chat.all_messages(), Some(chat.model)))
            }
            Tool::ClaudeCode => {
                let path = self
                    .claude_path(id)
                    .ok_or("This chat's file is gone. Refresh and try again.")?;
                claude::read_transcript_full(&path)
                    .map_err(|e| format!("Couldn't read this chat's history: {e}."))
            }
            Tool::Antigravity => {
                let path = agy_conversation_file(&self.roots, id)
                    .ok_or("Antigravity history is not available for this chat.")?;
                let msgs = agy_history::read_transcript_full(&path)?;
                Ok((msgs, None))
            }
            _ => Err("History is not available for this tool.".into()),
        }
    }

    /// Raw message count of one underlying session (`start_index` / `left_at_count` coordinate).
    pub fn raw_message_len(&self, tool: Tool, id: &str) -> usize {
        match tool {
            Tool::Hub => self.hub.load(id).map(|c| c.messages.len()).unwrap_or(0),
            _ => self
                .read_raw_messages(tool, id)
                .map(|(m, _)| m.len())
                .unwrap_or(0),
        }
    }

    /// Collects all `User` and `Assistant` messages across `tool:id` (or its entire `Thread`
    /// if threaded), stripping any `<!-- hub-handoff -->` wrappers so handoffs never stack.
    /// An unreadable segment is skipped and flagged via `incomplete` (handoff writer refuses it).
    pub fn collect_thread_messages(
        &self,
        tool: Tool,
        id: &str,
    ) -> Result<CollectedMessages, String> {
        let mut messages = Vec::new();
        let mut incomplete = false;
        if let Some(thread) = self.threads.find_by_chat(tool, id) {
            let mut cache: HashMap<(Tool, String), Vec<Message>> = HashMap::new();
            for seg in &thread.segments {
                let key = (seg.tool, seg.chat_id.clone());
                if !cache.contains_key(&key) {
                    let raw = match self.read_raw_messages(seg.tool, &seg.chat_id) {
                        Ok((m, _)) => m,
                        Err(_) => {
                            incomplete = true;
                            Vec::new()
                        }
                    };
                    cache.insert(key.clone(), raw);
                }
                let raw = &cache[&key];
                let start = seg.start_index.min(raw.len());
                let end = seg.left_at_count.unwrap_or(raw.len()).min(raw.len());
                if start < end {
                    push_clean_user_assistant(&raw[start..end], &mut messages);
                }
            }
        } else {
            let (raw, _) = self.read_raw_messages(tool, id)?;
            push_clean_user_assistant(&raw, &mut messages);
        }
        Ok(CollectedMessages::from_clean(messages, incomplete))
    }

    /// One chat's history, read only now that the owner opened it. Multi-segment threads are
    /// stitched in segment order with `Role::Switch` dividers and assistant `model_label` tags.
    pub fn transcript(&self, tool: Tool, id: &str) -> Result<Transcript, String> {
        let summary = self
            .summary(tool, id)
            .ok_or("This chat is no longer in the list. Refresh and try again.")?;
        let thread = self.threads.find_by_chat(tool, id);
        if let Some(t) = thread.as_ref().filter(|t| t.segments.len() > 1) {
            return self.stitched_transcript(&summary, t);
        }

        let mut transcript = Transcript {
            tool,
            id: id.to_string(),
            title: summary.title,
            folder: summary.folder,
            history_available: false,
            messages: Vec::new(),
            truncated: false,
            can_continue: can_continue(&self.roots, tool, id),
            model: None,
            model_label: None,
            source: None,
            engine: None,
            effort: None,
            thread: thread.as_ref().map(|t| t.id.clone()),
            tasks: Vec::new(),
        };
        if tool == Tool::Hub {
            let chat = self.hub.load(id)?;
            let (messages, truncated) = chat.transcript_messages();
            let backend = backends::ChatBackend {
                source: chat.source.clone(),
                model: chat.model.clone(),
            };
            transcript.history_available = true;
            transcript.messages = messages;
            transcript.truncated = truncated;
            transcript.model = Some(chat.model);
            transcript.source = Some(chat.source);
            transcript.engine = Some(runs::Engine::Plain);
            transcript.model_label = Some(backend.label());
        } else if tool == Tool::ClaudeCode {
            let path = self
                .claude
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .path_of(id)
                .cloned()
                .ok_or("This chat's file is gone. Refresh and try again.")?;
            let (messages, truncated, raw_model) = claude::read_transcript_with_model(&path)
                .map_err(|e| format!("Couldn't read this chat's history: {e}."))?;
            transcript.history_available = true;
            transcript.messages = messages;
            transcript.truncated = truncated;
            transcript.tasks = crate::providers::tasks::TaskBoard::from_session(&path).tasks();
            if let Some(b) = self.backends.get(id) {
                transcript.model_label = Some(b.label());
                transcript.model = Some(b.model);
                transcript.source = Some(b.source);
                transcript.engine = Some(runs::Engine::ClaudeCode);
            } else if let Some(m) = raw_model {
                let (alias, label) = runs::normalize_claude_model(&m);
                transcript.model = Some(alias);
                transcript.model_label = Some(label);
            }
        } else if tool == Tool::Antigravity
            && let Some(path) = agy_conversation_file(&self.roots, id)
        {
            // Unreadable history keeps the "stays in Antigravity" note rather than failing.
            if let Ok((messages, truncated)) = agy_history::read_transcript(&path) {
                transcript.history_available = true;
                transcript.messages = messages;
                transcript.truncated = truncated;
            }
            transcript.tasks = agy_tasks(&self.roots, id);
        }
        if let Some(seg) = thread.as_ref().and_then(|t| t.segments.last()) {
            if transcript.model.is_none() && !seg.model.is_empty() {
                transcript.model = Some(seg.model.clone());
            }
            if transcript.model_label.is_none() && !seg.model_label.is_empty() {
                transcript.model_label = Some(seg.model_label.clone());
            }
            if transcript.source.is_none() {
                transcript.source = seg.source.clone();
            }
            if transcript.engine.is_none() {
                transcript.engine = seg.engine;
            }
            if transcript.effort.is_none() {
                transcript.effort = seg.effort;
            }
        }
        Ok(transcript)
    }

    fn stitched_transcript(
        &self,
        summary: &ChatSummary,
        thread: &threads::Thread,
    ) -> Result<Transcript, String> {
        let mut cache: HashMap<(Tool, String), Option<Vec<Message>>> = HashMap::new();
        let mut messages = Vec::new();
        let mut history_available = false;

        for (seg_idx, seg) in thread.segments.iter().enumerate() {
            if seg_idx > 0 {
                let prev = &thread.segments[seg_idx - 1];
                let carry_word = if seg.is_switch_back {
                    "Switch back"
                } else if seg.carry == Some(crate::store::model::SwitchCarry::Full) {
                    "Full history"
                } else {
                    "Handoff"
                };
                let tokens = seg.handoff_tokens.unwrap_or(0);
                let text = if prev.model_label == seg.model_label && !seg.is_switch_back {
                    format!("Context reset · {carry_word}, {tokens} tokens")
                } else {
                    format!(
                        "{} → {} · {carry_word}, {tokens} tokens",
                        prev.model_label, seg.model_label
                    )
                };
                messages.push(Message {
                    role: Role::Switch,
                    text,
                    model_label: None,
                    handoff_text: seg.handoff_text.clone(),
                    handoff_tokens: seg.handoff_tokens,
                });
            }

            let key = (seg.tool, seg.chat_id.clone());
            if !cache.contains_key(&key) {
                let loaded = self
                    .read_raw_messages(seg.tool, &seg.chat_id)
                    .ok()
                    .map(|(m, _)| m);
                cache.insert(key.clone(), loaded);
            }
            let Some(raw) = cache[&key].as_ref() else {
                continue;
            };
            history_available = true;
            let start = seg.start_index.min(raw.len());
            let end = seg.left_at_count.unwrap_or(raw.len()).min(raw.len());
            if start >= end {
                continue;
            }
            let mut stripped_first_user = seg_idx == 0;
            for raw_msg in &raw[start..end] {
                let mut msg = raw_msg.clone();
                if !stripped_first_user && msg.role == Role::User {
                    msg.text = handoff::strip_seeded_prompt(&msg.text).to_string();
                    stripped_first_user = true;
                }
                if msg.role == Role::Assistant {
                    msg.model_label = Some(seg.model_label.clone());
                }
                messages.push(msg);
            }
        }

        let mut truncated = false;
        if messages.len() > STITCHED_TRANSCRIPT_KEEP {
            let drop_n = messages.len() - STITCHED_TRANSCRIPT_KEEP;
            messages.drain(..drop_n);
            truncated = true;
        }

        let active = thread.segments.last().expect("multi-segment thread");
        Ok(Transcript {
            tool: active.tool,
            id: active.chat_id.clone(),
            title: thread.title.clone(),
            folder: summary.folder.clone().or_else(|| thread.folder.clone()),
            history_available,
            messages,
            truncated,
            can_continue: can_continue(&self.roots, active.tool, &active.chat_id),
            model: (!active.model.is_empty()).then(|| active.model.clone()),
            model_label: Some(active.model_label.clone()),
            source: active.source.clone(),
            engine: active.engine,
            effort: active.effort,
            thread: Some(thread.id.clone()),
            tasks: if active.tool == Tool::Antigravity {
                agy_tasks(&self.roots, &active.chat_id)
            } else if active.tool == Tool::ClaudeCode {
                self.claude
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .path_of(&active.chat_id)
                    .map(|p| crate::providers::tasks::TaskBoard::from_session(p).tasks())
                    .unwrap_or_default()
            } else {
                Vec::new()
            },
        })
    }
}

pub(crate) fn push_clean_user_assistant(raw: &[Message], out: &mut Vec<Message>) {
    for m in raw {
        if !matches!(m.role, Role::User | Role::Assistant) {
            continue;
        }
        let text = if m.role == Role::User {
            handoff::strip_seeded_prompt(&m.text).trim()
        } else {
            m.text.trim()
        };
        if !text.is_empty() {
            out.push(Message::new(m.role, text));
        }
    }
}

/// Whether the hub can reply in a chat. `agy` only continues chats in its own folder
/// (checked 2026-12-10: an app chat fails with "trajectory not found"); an app chat
/// becomes continuable once `copy_app_chat` has put a copy there (T-024).
pub fn can_continue(roots: &Roots, tool: Tool, id: &str) -> bool {
    match tool {
        Tool::ClaudeCode | Tool::Hub => true,
        Tool::Antigravity => runs::valid_id(id) && roots.agy_cli_conversation(id).is_file(),
        _ => false,
    }
}

/// An Antigravity conversation's step list (T-048), from the `agy` CLI's logs or, for a chat
/// the app ran, the app's. Called by `ChatsState::transcript` and `stitched_transcript`.
fn agy_tasks(roots: &Roots, id: &str) -> Vec<crate::providers::tasks::PlanTask> {
    if !runs::valid_id(id) {
        return Vec::new();
    }
    ["antigravity-cli", "antigravity"]
        .into_iter()
        .map(|app| {
            crate::providers::tasks::TaskBoard::from_agy_logs(
                &roots.home.join(".gemini").join(app).join("brain").join(id),
            )
            .tasks()
        })
        .find(|t| !t.is_empty())
        .unwrap_or_default()
}

/// An Antigravity chat's conversation file: the CLI's copy when there is one (that is the
/// one the hub continues), otherwise the app's. None for a bad id or no file.
fn agy_conversation_file(roots: &Roots, id: &str) -> Option<std::path::PathBuf> {
    if !runs::valid_id(id) {
        return None;
    }
    [
        roots.agy_cli_conversation(id),
        roots.agy_app_conversation(id),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// Copies an Antigravity app chat into the `agy` CLI's conversations folder so the hub can
/// continue it (T-024; `agy` only resumes chats in its own folder). Called by
/// `copy_antigravity_chat` after the owner confirms. Never touches the app's file and never
/// overwrites a CLI file. `VACUUM INTO` takes a consistent snapshot even while the app has
/// the file open; it is written under a unique temporary name and published with a hard
/// link, which fails if the target exists (a rename would replace it on Windows).
pub fn copy_app_chat(roots: &Roots, id: &str) -> Result<(), String> {
    // One copy at a time, so two clicks can't race each other.
    static COPYING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one_at_a_time = COPYING.lock().unwrap_or_else(|e| e.into_inner());
    if !runs::valid_id(id) {
        return Err("This chat's id isn't valid.".into());
    }
    let target = roots.agy_cli_conversation(id);
    if target.is_file() {
        return Ok(());
    }
    if !roots.agy_exe().is_file() {
        return Err("The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into());
    }
    let source = roots.agy_app_conversation(id);
    if !source.is_file() {
        return Err("This chat's Antigravity file is gone. Refresh and try again.".into());
    }
    let dir = target
        .parent()
        .ok_or("The Antigravity CLI folder couldn't be found.")?;
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("Couldn't create the Antigravity CLI's chats folder: {e}."))?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = dir.join(format!("{id}.db.hub-copy-{}-{nonce}", std::process::id()));
    let result = (|| {
        let conn = rusqlite::Connection::open_with_flags(
            &source,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| e.to_string())?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| e.to_string())?;
        conn.execute("VACUUM INTO ?1", [tmp.to_string_lossy()])
            .map_err(|e| e.to_string())?;
        drop(conn);
        match std::fs::hard_link(&tmp, &target) {
            Ok(()) => Ok(()),
            // Something else (agy, another window) made it meanwhile: keep theirs.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    })();
    let _ = std::fs::remove_file(&tmp);
    result.map_err(|e| format!("Couldn't copy this chat for the Antigravity CLI: {e}."))
}

fn status(tool: Tool, installed: bool, chats: &[ChatSummary]) -> ChatToolStatus {
    ChatToolStatus {
        tool,
        installed,
        chats: chats.iter().filter(|c| c.tool == tool).count(),
    }
}

/// Grouping key and display path for a folder. Claude Code worktrees
/// (`<repo>\.claude\worktrees\<name>`) group under their repo; the chat keeps its own path.
pub fn folder_key(path: &str) -> (String, String) {
    let mut display = path.replace('/', "\\");
    if let Some(i) = display.to_ascii_lowercase().find("\\.claude\\worktrees\\") {
        display.truncate(i);
    }
    while display.len() > 3 && display.ends_with('\\') {
        display.pop();
    }
    if display.len() >= 2 && display.as_bytes()[1] == b':' {
        display.replace_range(0..1, &display[0..1].to_ascii_uppercase());
    }
    (display.to_lowercase(), display)
}

fn has_path_segment(path: &str, patterns: &[&str]) -> bool {
    let norm = path.replace('/', "\\").to_ascii_lowercase();
    patterns.iter().any(|p| {
        norm.find(p).is_some_and(|idx| {
            let rest = &norm[idx + p.len()..];
            rest.is_empty() || rest.starts_with('\\')
        })
    })
}

/// True when `path` is a Claude folderless-chat workspace (`scratch-workspaces\...`).
/// Called by `build_index` so those chats move to `loose` instead of cluttering Projects.
fn is_claude_scratch_workspace(path: &str) -> bool {
    has_path_segment(path, &["\\scratch-workspaces"])
}

/// True when `path` is an internal scratchpad, playground, brain, or temp folder that
/// should stay hidden from the sidebar's Projects tree. Called by `build_index`.
fn is_scratch_folder(path: &str) -> bool {
    const PATTERNS: [&str; 8] = [
        "\\.gemini\\antigravity\\scratch",
        "\\.gemini\\antigravity-cli\\scratch",
        "\\.gemini\\antigravity\\playground",
        "\\.gemini\\antigravity-cli\\playground",
        "\\.gemini\\antigravity\\brain",
        "\\.gemini\\antigravity-cli\\brain",
        "\\.claude\\scratch",
        "\\appdata\\local\\temp",
    ];
    has_path_segment(path, &PATTERNS)
}

/// Merges chats into folders: folders by newest activity, tool rows in `TOOL_ORDER`,
/// chats newest first. Chats with no folder go to `loose`.
pub fn build_index(
    chats: Vec<ChatSummary>,
    tools: Vec<ChatToolStatus>,
    warnings: Vec<String>,
) -> ChatIndex {
    let mut folders: HashMap<String, (String, Vec<ChatSummary>)> = HashMap::new();
    let mut loose = Vec::new();
    for chat in chats {
        match chat.folder.as_deref().filter(|f| !f.trim().is_empty()) {
            Some(f) if is_claude_scratch_workspace(f) => loose.push(chat),
            // Hub chats are the hub's own: never hidden, whatever folder they're filed in.
            Some(f) if is_scratch_folder(f) && chat.tool != Tool::Hub => continue,
            Some(f) => {
                let (key, display) = folder_key(f);
                folders
                    .entry(key)
                    .or_insert_with(|| (display, Vec::new()))
                    .1
                    .push(chat);
            }
            None => loose.push(chat),
        }
    }
    let newest_first = |a: &ChatSummary, b: &ChatSummary| {
        b.updated_ms
            .cmp(&a.updated_ms)
            .then_with(|| a.id.cmp(&b.id))
    };
    let mut out: Vec<Folder> = folders
        .into_iter()
        .map(|(key, (mut display, mut chats))| {
            chats.sort_by(newest_first);
            // Show the path as the newest chat wrote it (case can differ between tools).
            if let Some(f) = chats.first().and_then(|c| c.folder.as_deref()) {
                display = folder_key(f).1;
            }
            let updated_ms = chats.first().map_or(0, |c| c.updated_ms);
            let tools = TOOL_ORDER
                .iter()
                .filter_map(|t| {
                    let mine: Vec<ChatSummary> =
                        chats.iter().filter(|c| c.tool == *t).cloned().collect();
                    (!mine.is_empty()).then_some(ToolGroup {
                        tool: *t,
                        chats: mine,
                    })
                })
                .collect();
            let name = display
                .rsplit('\\')
                .find(|s| !s.is_empty())
                .unwrap_or(&display)
                .to_string();
            Folder {
                key,
                path: display,
                name,
                updated_ms,
                tools,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.updated_ms
            .cmp(&a.updated_ms)
            .then_with(|| a.key.cmp(&b.key))
    });
    loose.sort_by(newest_first);
    ChatIndex {
        folders: out,
        loose,
        tools,
        warnings,
        via: HashMap::new(),
    }
}

// Commands run on a blocking thread: a cold scan reads a few MB from disk.

#[tauri::command]
pub async fn list_chats(app: tauri::AppHandle) -> Result<ChatIndex, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || app.state::<ChatsState>().list())
        .await
        .map_err(|e| format!("The chat scan stopped unexpectedly: {e}."))
}

#[tauri::command]
pub async fn load_transcript(
    app: tauri::AppHandle,
    tool: Tool,
    id: String,
) -> Result<Transcript, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || app.state::<ChatsState>().transcript(tool, &id))
        .await
        .map_err(|e| format!("Loading the chat stopped unexpectedly: {e}."))?
}

/// "Continue a copy in the hub" on an Antigravity app chat (T-024): copies it for `agy`,
/// then returns the transcript again, now continuable.
#[tauri::command]
pub async fn copy_antigravity_chat(
    app: tauri::AppHandle,
    id: String,
) -> Result<Transcript, String> {
    use tauri::Manager;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ChatsState>();
        state
            .summary(Tool::Antigravity, &id)
            .ok_or("This chat is no longer in the list. Refresh and try again.")?;
        copy_app_chat(&state.roots, &id)?;
        state.transcript(Tool::Antigravity, &id)
    })
    .await
    .map_err(|e| format!("Copying the chat stopped unexpectedly: {e}."))?
}

#[cfg(test)]
mod tests;
