//! Sidebar chat import (T-009): project folders and chats found in Claude Code and
//! Antigravity history, merged by folder. Read-only: nothing here writes another tool's
//! files. The Tauri commands below are called by `src/chats/api.ts`.

pub mod antigravity;
pub mod claude;
pub mod model;
pub mod runs;

use std::collections::HashMap;
use std::sync::Mutex;

use crate::extensions::roots::Roots;
use model::{ChatIndex, ChatSummary, ChatToolStatus, Folder, Tool, ToolGroup, Transcript};

/// Order of tool rows inside a folder.
const TOOL_ORDER: [Tool; 3] = [Tool::ClaudeCode, Tool::Antigravity, Tool::Codex];

pub struct ChatsState {
    pub roots: Roots,
    claude: Mutex<claude::ClaudeScanner>,
    /// Last index, so opening a chat can find its folder and title without a rescan.
    last: Mutex<Vec<ChatSummary>>,
}

impl ChatsState {
    pub fn new(roots: Roots) -> Self {
        Self {
            roots,
            claude: Mutex::new(claude::ClaudeScanner::default()),
            last: Mutex::new(Vec::new()),
        }
    }

    /// Scans every tool and builds the sidebar index.
    pub fn list(&self) -> ChatIndex {
        let mut warnings = Vec::new();
        let archived = claude::archived_session_ids(&self.roots.claude_session_dirs());
        let mut chats = self
            .claude
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .scan(&self.roots.claude_projects());
        if !archived.is_empty() {
            chats.retain(|c| !archived.contains(&c.id));
        }
        let app_db = self.roots.agy_app_db();
        let cli_db = self.roots.agy_cli_db();
        chats.extend(antigravity::scan(&[&app_db, &cli_db], &mut warnings));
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
        build_index(chats, tools, warnings)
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
        if tool == Tool::ClaudeCode {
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
        }
        Ok(transcript)
    }
}

/// Whether the hub can reply in a chat. `agy` only continues chats in its own folder
/// (checked 2026-12-10: an app chat fails with "trajectory not found").
pub fn can_continue(roots: &Roots, tool: Tool, id: &str) -> bool {
    match tool {
        Tool::ClaudeCode => true,
        Tool::Antigravity => runs::valid_id(id) && roots.agy_cli_conversation(id).is_file(),
        _ => false,
    }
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
            Some(f) if is_scratch_folder(f) => continue,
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

#[cfg(test)]
mod tests;
