//! Sidebar chat import (T-009): project folders and chats found in Claude Code and
//! Antigravity history, merged by folder. Read-only, apart from `copy_app_chat` (T-024),
//! which writes a copy into the `agy` CLI's folder on the owner's explicit click.
//! The Tauri commands below are called by `src/chats/api.ts`.

pub mod agy_history;
pub mod antigravity;
pub mod backends;
pub mod claude;
pub mod hub;
pub mod model;
pub mod runs;

use std::collections::HashMap;
use std::sync::Mutex;

use crate::extensions::roots::Roots;
use model::{ChatIndex, ChatSummary, ChatToolStatus, Folder, Tool, ToolGroup, Transcript};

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
}

impl ChatsState {
    pub fn new(roots: Roots, data_dir: &std::path::Path) -> Self {
        Self {
            roots,
            claude: Mutex::new(claude::ClaudeScanner::default()),
            last: Mutex::new(Vec::new()),
            backends: backends::Backends::load(data_dir),
            hub: hub::HubStore::new(data_dir),
        }
    }

    /// Scans every tool and builds the sidebar index.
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

    /// One chat's history, read only now that the owner opened it.
    pub fn transcript(&self, tool: Tool, id: &str) -> Result<Transcript, String> {
        let summary = self
            .summary(tool, id)
            .ok_or("This chat is no longer in the list. Refresh and try again.")?;
        let mut transcript = Transcript {
            tool,
            id: id.to_string(),
            title: summary.title,
            folder: summary.folder,
            history_available: false,
            messages: Vec::new(),
            truncated: false,
            can_continue: can_continue(&self.roots, tool, id),
        };
        if tool == Tool::Hub {
            let chat = self.hub.load(id)?;
            let (messages, truncated) = chat.transcript_messages();
            transcript.history_available = true;
            transcript.messages = messages;
            transcript.truncated = truncated;
        } else if tool == Tool::ClaudeCode {
            let path = self
                .claude
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .path_of(id)
                .cloned()
                .ok_or("This chat's file is gone. Refresh and try again.")?;
            let (messages, truncated) = claude::read_transcript(&path)
                .map_err(|e| format!("Couldn't read this chat's history: {e}."))?;
            transcript.history_available = true;
            transcript.messages = messages;
            transcript.truncated = truncated;
        } else if tool == Tool::Antigravity
            && let Some(path) = agy_conversation_file(&self.roots, id)
        {
            // Unreadable history keeps the "stays in Antigravity" note rather than failing.
            if let Ok((messages, truncated)) = agy_history::read_transcript(&path) {
                transcript.history_available = true;
                transcript.messages = messages;
                transcript.truncated = truncated;
            }
        }
        Ok(transcript)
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
