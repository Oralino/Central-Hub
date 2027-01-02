//! Sidebar chat import (T-009): project folders and chats found in Claude Code and
//! Antigravity history, merged by folder. Read-only, apart from `copy_app_chat` (T-024),
//! which writes a copy into the `agy` CLI's folder on the owner's explicit click.
//! The Tauri commands below are called by `src/chats/api.ts`.

pub mod agy_history;
pub mod antigravity;
pub mod archives;
pub mod backends;
pub mod branches;
pub mod claude;
pub mod claude_models;
pub mod codex;
pub mod composer;
pub mod grok;
pub mod handoff;
pub mod hub;
pub mod model;
pub mod model_options;
pub mod moves;
pub mod names;
mod naming;
pub mod next_prompt;
pub mod picks;
pub mod runs;
pub mod search;
pub mod stats;
pub mod task_output;
pub mod threads;
pub mod times;
pub mod workspace_info;
pub mod worktrees;

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use crate::extensions::roots::Roots;
use crate::providers::Effort;
use model::{
    ArchiveResult, ArchivedChats, ChatIndex, ChatSummary, ChatToolStatus, DeletePreview, Folder,
    Message, Role, Tool, ToolGroup, Transcript,
};

/// Newest stitched messages kept when a multi-segment thread transcript is opened.
const STITCHED_TRANSCRIPT_KEEP: usize = 400;

/// Order of tool rows inside a folder.
const TOOL_ORDER: [Tool; 5] = [
    Tool::ClaudeCode,
    Tool::Antigravity,
    Tool::Codex,
    Tool::Grok,
    Tool::Hub,
];

pub struct ChatsState {
    pub roots: Roots,
    claude: Mutex<claude::ClaudeScanner>,
    /// Last index, so opening a chat can find its folder and title without a rescan.
    last: Mutex<Vec<ChatSummary>>,
    /// Chats running on a Local · API model (T-034), kept in the app data folder.
    pub backends: backends::Backends,
    /// What each new Claude Code chat was started with (T-215), kept in the app data folder.
    pub picks: picks::Picks,
    /// How long each reply took (T-217), kept in the app data folder.
    pub times: times::ReplyTimes,
    /// The hub's own Plain chats (T-035), saved in the app data folder.
    pub hub: hub::HubStore,
    /// Multi-model chat threads and cached handoffs (T-046), kept in `<app data>/chat-threads.json`.
    pub threads: threads::ThreadStore,
    /// Chat worktrees (T-101), kept in `<app data>/chat-worktrees.json`.
    pub worktrees: worktrees::WorktreeStore,
    /// Chats that work in another folder than they started in (T-228), kept in
    /// `<app data>/chat-folders.json`.
    pub(crate) moves: moves::Moves,
    /// Hub-side archived chat keys (T-050), kept in `<app data>/chat-archives.json`.
    pub archives: archives::ArchiveStore,
    pub names: names::NameStore,
    /// Background worker queue updating chat handoffs (T-046).
    pub handoffs: handoff::HandoffManager,
    /// `<app data>/worktrees`: build-job workers run in `hub` (`workspace::JobWorkspace`), an
    /// Antigravity job lead in `runtime` (`orchestrator::driver`).
    worktrees_root: std::path::PathBuf,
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
            picks: picks::Picks::load(data_dir),
            times: times::ReplyTimes::load(data_dir),
            hub: hub::HubStore::new(data_dir),
            threads: threads::ThreadStore::load(data_dir),
            worktrees: worktrees::WorktreeStore::load(data_dir),
            moves: moves::Moves::load(data_dir),
            archives: archives::ArchiveStore::load(data_dir),
            names: names::NameStore::load(data_dir),
            handoffs: handoff::HandoffManager::new(),
            worktrees_root: data_dir.join("worktrees"),
        }
    }

    /// Scans every tool, filters archived chats/threads, folds multi-segment threads into their
    /// active row, and builds the sidebar index.
    pub fn list(&self) -> ChatIndex {
        let mut warnings = Vec::new();
        let hub_archived = self.archives.all();
        let app_db = self.roots.agy_app_db();
        let cli_db = self.roots.agy_cli_db();
        let hub_chats = self.hub.list(&mut warnings);

        let (mut chats, archived_claude, agy_archived_chats) = {
            let mut scanner = self.claude.lock().unwrap_or_else(|e| e.into_inner());
            let archived_claude = scanner.archived_session_ids(&self.roots.claude_session_dirs());
            let mut exclude = archived_claude.clone();
            for k in &hub_archived {
                if let Some(id) = k.strip_prefix("claudeCode:") {
                    exclude.insert(id.to_string());
                }
            }
            let claude_chats = scanner.scan_excluding(&self.roots.claude_projects(), &exclude);
            let mut agy_warn = Vec::new();
            let agy_archived_chats = antigravity::scan_archived(&[&app_db, &cli_db], &mut agy_warn);
            (claude_chats, archived_claude, agy_archived_chats)
        };

        chats.extend(antigravity::scan(&[&app_db, &cli_db], &mut warnings));
        chats.extend(codex::scan(&codex_sessions(&self.roots), &mut warnings));
        chats.extend(grok::scan(&self.roots.grok_sessions(), &mut warnings));
        chats.extend(hub_chats.iter().map(hub::HubChat::summary));

        let mut archived_keys = hub_archived.clone();
        for id in &archived_claude {
            archived_keys.insert(archives::archive_key(Tool::ClaudeCode, id));
        }
        for c in &agy_archived_chats {
            archived_keys.insert(archives::archive_key(Tool::Antigravity, &c.id));
        }

        // Exclude any chat or thread that has an archived segment before folding.
        let archived_threads: HashSet<String> = self
            .threads
            .all()
            .into_iter()
            .filter(|t| {
                t.segments
                    .iter()
                    .any(|s| archived_keys.contains(&archives::archive_key(s.tool, &s.chat_id)))
            })
            .map(|t| t.id)
            .collect();
        let mut raw_archived_ids_in_threads = HashSet::new();
        if !archived_threads.is_empty() {
            for t in self.threads.all() {
                if archived_threads.contains(&t.id) {
                    for s in t.segments {
                        raw_archived_ids_in_threads.insert((s.tool, s.chat_id));
                    }
                }
            }
        }
        chats.retain(|c| {
            !archived_keys.contains(&archives::archive_key(c.tool, &c.id))
                && !raw_archived_ids_in_threads.contains(&(c.tool, c.id.clone()))
        });

        // Fold switched threads BEFORE `build_index` so only each thread's active segment appears.
        let mut chats = self.threads.fold_summaries(chats);
        // Under the lock: a chat moved while this scan ran must not get its old folder back, which
        // the next send reads from here.
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        self.apply_moves(&mut chats);
        // Subagent and job worker sessions stay in `last` (deleting one still works), left out of every
        // list and count below. It keeps the chats' own titles; `summary` puts Central's names over them.
        *last = chats.clone();
        drop(last);
        let renamed = self.apply_names(&mut chats);
        without_subagents(&mut chats, &crate::subagents::session_labels());
        without_job_folders(&mut chats, &self.worktrees_root);
        let tools = vec![
            status(Tool::ClaudeCode, self.roots.claude_dir().is_dir(), &chats),
            status(
                Tool::Antigravity,
                app_db.is_file() || cli_db.is_file() || self.roots.agy_exe().is_file(),
                &chats,
            ),
            status(Tool::Codex, self.roots.codex_dir().is_dir(), &chats),
            status(Tool::Grok, self.roots.grok_dir().is_dir(), &chats),
        ];
        self.worktrees.reconcile();
        let branches = folder_branches(&chats);
        let mut index = build_index_with(chats, tools, warnings, |f| self.worktrees.repo_of(f));
        index.via = self.backends.labels();
        index.via.extend(hub_chats.iter().map(|c| {
            let backend = backends::ChatBackend {
                source: c.source.clone(),
                model: c.model.clone(),
            };
            (c.id.clone(), backend.label())
        }));
        index.renamed = renamed;
        index.branches = branches;
        index.archived_count = self
            .collect_archived(
                &hub_archived,
                &archived_claude,
                agy_archived_chats,
                &hub_chats,
            )
            .chats
            .len();
        index
    }

    /// Puts the folder a chat was moved to over the one its tool reports (T-228).
    fn apply_moves(&self, chats: &mut [ChatSummary]) {
        for c in chats {
            if let Some(folder) = self.moves.get(&archives::archive_key(c.tool, &c.id)) {
                c.folder = Some(folder);
            }
        }
    }

    /// Makes a chat work in `folder` from its next reply on: every model it ran on, the thread a
    /// switch takes its folder from, and the last scan, which the next send reads. Called by
    /// `moves`.
    pub(crate) fn set_folder(&self, tool: Tool, id: &str, folder: &str) -> Result<(), String> {
        let segments = self.threads.thread_segments(tool, id);
        let keys: Vec<String> = segments
            .iter()
            .map(|(t, seg)| archives::archive_key(*t, seg))
            .collect();
        self.moves.set(&keys, folder)?;
        self.threads.set_folder(tool, id, folder)?;
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        for c in last.iter_mut() {
            if segments.iter().any(|(t, seg)| *t == c.tool && *seg == c.id) {
                c.folder = Some(folder.to_string());
            }
        }
        Ok(())
    }

    /// The chats working in `folder`, from the last scan. Called by `moves`.
    pub(crate) fn chats_in(&self, folder: &str) -> Vec<(Tool, String)> {
        let key = branches::same_path_key(folder);
        self.last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|c| c.folder.as_deref().map(branches::same_path_key) == Some(key.clone()))
            .map(|c| (c.tool, c.id.clone()))
            .collect()
    }

    /// Titles of the chats working in `folder`, newest first, from the last scan. For the branch
    /// menu's "Used by" (T-228).
    pub(crate) fn titles_in(&self, folder: &str) -> Vec<String> {
        let key = branches::same_path_key(folder);
        let mut chats: Vec<ChatSummary> = self
            .last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|c| c.folder.as_deref().map(branches::same_path_key) == Some(key.clone()))
            .cloned()
            .collect();
        self.apply_names(&mut chats);
        chats.sort_by_key(|c| std::cmp::Reverse(c.updated_ms));
        chats.into_iter().map(|c| c.title).collect()
    }

    /// The name-store keys of a chat: every segment of its thread, or just itself (T-186).
    fn name_keys(&self, tool: Tool, id: &str) -> Vec<String> {
        self.threads
            .thread_segments(tool, id)
            .iter()
            .map(|(t, seg)| archives::archive_key(*t, seg))
            .collect()
    }

    /// Puts Central's own names over the tools' titles and returns the keys of the rows the
    /// owner named. Called by `list`, `list_archived` and `summary` (T-186).
    fn apply_names(&self, chats: &mut [ChatSummary]) -> Vec<String> {
        let mut renamed = Vec::new();
        for c in chats {
            let keys = self.name_keys(c.tool, &c.id);
            if let Some(name) = self.names.get(&keys) {
                c.title = name;
            }
            if self.names.is_renamed(&keys) {
                renamed.push(archives::archive_key(c.tool, &c.id));
            }
        }
        renamed
    }

    /// Whether a new chat still waits for a name from a model (`naming`).
    fn is_unnamed(&self, tool: Tool, id: &str) -> bool {
        self.names.is_unnamed(&self.name_keys(tool, id))
    }

    /// A chat's title as shown, without a new scan. For an open chat's header (`chat_title`).
    pub fn title(&self, tool: Tool, id: &str) -> Option<String> {
        self.names
            .get(&self.name_keys(tool, id))
            .or_else(|| self.own_summary(tool, id).map(|c| c.title))
    }

    /// The title of a switched chat as shown: Central's name for any of its segments, else the one
    /// it had when it first switched. Called by `stitched_transcript` and the Usage page.
    pub fn thread_title(&self, thread: &threads::Thread) -> String {
        let keys: Vec<String> = thread
            .segments
            .iter()
            .map(|s| archives::archive_key(s.tool, &s.chat_id))
            .collect();
        self.names
            .get(&keys)
            .unwrap_or_else(|| thread.title.clone())
    }

    /// The owner's rename; `None` goes back to the chat's own title (T-186).
    pub fn rename(&self, tool: Tool, id: &str, name: Option<&str>) -> Result<(), String> {
        if !runs::valid_id(id) {
            return Err("This chat's id isn't valid.".into());
        }
        let name = match name {
            Some(n) => Some(names::clean(n).ok_or("Enter a name for the chat.")?),
            None => None,
        };
        self.names
            .rename(&self.name_keys(tool, id), name.as_deref())
    }

    /// Lists archived chats across tools (folded by thread, newest first) for the sidebar's
    /// Archived view (T-050).
    pub fn list_archived(&self) -> ArchivedChats {
        let mut archived = self.scan_archived();
        archived.renamed = self.apply_names(&mut archived.chats);
        archived
    }

    /// `list_archived` with the chats' own titles.
    fn scan_archived(&self) -> ArchivedChats {
        let mut warnings = Vec::new();
        let hub_archived = self.archives.all();
        let app_db = self.roots.agy_app_db();
        let cli_db = self.roots.agy_cli_db();
        let hub_chats = self.hub.list(&mut warnings);
        let archived_claude = self
            .claude
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .archived_session_ids(&self.roots.claude_session_dirs());
        let agy_archived_chats = antigravity::scan_archived(&[&app_db, &cli_db], &mut warnings);
        self.collect_archived(
            &hub_archived,
            &archived_claude,
            agy_archived_chats,
            &hub_chats,
        )
    }

    fn collect_archived(
        &self,
        hub_archived: &HashSet<String>,
        archived_claude: &HashSet<String>,
        agy_archived_chats: Vec<ChatSummary>,
        hub_chats: &[hub::HubChat],
    ) -> ArchivedChats {
        let mut claude_ids: HashSet<String> = archived_claude.clone();
        for k in hub_archived {
            if let Some(id) = k.strip_prefix("claudeCode:") {
                claude_ids.insert(id.to_string());
            }
        }
        let mut archived_keys = hub_archived.clone();
        for id in &claude_ids {
            archived_keys.insert(archives::archive_key(Tool::ClaudeCode, id));
        }
        for c in &agy_archived_chats {
            archived_keys.insert(archives::archive_key(Tool::Antigravity, &c.id));
        }

        // Any thread with an archived segment contributes all its segments so thread folding
        // yields one archived row under the active segment.
        let mut thread_claude_ids = claude_ids.clone();
        // Antigravity's CLI writes its own archive flag back to 0, so go by Central's list too, or
        // the chat is in neither the sidebar nor Archived (T-169).
        let mut thread_agy_ids: HashSet<String> = hub_archived
            .iter()
            .filter_map(|k| k.strip_prefix("antigravity:"))
            .map(str::to_string)
            .collect();
        for t in self.threads.all() {
            if t.segments
                .iter()
                .any(|s| archived_keys.contains(&archives::archive_key(s.tool, &s.chat_id)))
            {
                for s in t.segments {
                    archived_keys.insert(archives::archive_key(s.tool, &s.chat_id));
                    match s.tool {
                        Tool::ClaudeCode => {
                            thread_claude_ids.insert(s.chat_id);
                        }
                        Tool::Antigravity => {
                            thread_agy_ids.insert(s.chat_id);
                        }
                        _ => {}
                    }
                }
            }
        }

        let mut chats = {
            let mut scanner = self.claude.lock().unwrap_or_else(|e| e.into_inner());
            scanner.scan_archived(&self.roots.claude_projects(), &thread_claude_ids)
        };
        chats.extend(agy_archived_chats);
        // Codex chats archived in the hub (T-108): Codex itself has no archive to read.
        chats.extend(
            codex::scan(&codex_sessions(&self.roots), &mut Vec::new())
                .into_iter()
                .filter(|c| archived_keys.contains(&archives::archive_key(Tool::Codex, &c.id))),
        );
        // Grok chats archived in the hub (T-230), the same way.
        chats.extend(
            grok::scan(&self.roots.grok_sessions(), &mut Vec::new())
                .into_iter()
                .filter(|c| archived_keys.contains(&archives::archive_key(Tool::Grok, &c.id))),
        );
        if !thread_agy_ids.is_empty() {
            let app_db = self.roots.agy_app_db();
            let cli_db = self.roots.agy_cli_db();
            let mut w = Vec::new();
            for c in antigravity::scan(&[&app_db, &cli_db], &mut w) {
                if thread_agy_ids.contains(&c.id)
                    && !chats
                        .iter()
                        .any(|x| x.tool == Tool::Antigravity && x.id == c.id)
                {
                    chats.push(c);
                }
            }
        }
        for h in hub_chats {
            if archived_keys.contains(&archives::archive_key(Tool::Hub, &h.id)) {
                chats.push(h.summary());
            }
        }
        let mut chats = self.threads.fold_summaries(chats);
        self.apply_moves(&mut chats);
        chats.retain(is_visible_chat);
        without_subagents(&mut chats, &crate::subagents::session_labels());
        without_job_folders(&mut chats, &self.worktrees_root);
        chats.sort_by(|a, b| {
            b.updated_ms
                .cmp(&a.updated_ms)
                .then_with(|| a.id.cmp(&b.id))
        });

        let mut via = self.backends.labels();
        via.extend(hub_chats.iter().map(|c| {
            let backend = backends::ChatBackend {
                source: c.source.clone(),
                model: c.model.clone(),
            };
            (c.id.clone(), backend.label())
        }));
        ArchivedChats {
            chats,
            via,
            renamed: Vec::new(),
        }
    }

    /// A chat from the last scan (or archived list when acted on from Archived);
    /// how T-010 finds a chat's folder without trusting the UI.
    pub fn summary(&self, tool: Tool, id: &str) -> Option<ChatSummary> {
        let mut found = self.own_summary(tool, id)?;
        self.apply_names(std::slice::from_mut(&mut found));
        Some(found)
    }

    /// `summary` with the chat's own title, not Central's name for it. A thread is made from this
    /// one, so "Use original name" still finds the original after a model switch (T-186).
    pub fn own_summary(&self, tool: Tool, id: &str) -> Option<ChatSummary> {
        if let Some(found) = self
            .last
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .find(|c| c.tool == tool && c.id == id)
            .cloned()
        {
            return Some(found);
        }
        self.scan_archived()
            .chats
            .into_iter()
            .find(|c| c.tool == tool && c.id == id)
    }

    /// The folder of the chat an agent's browser call came from (`owner`: `<tool>:<chat id>`), so
    /// it can open that project's pages (T-170). A chat in its first reply may not be in the last
    /// scan yet, so it scans once more before giving up.
    pub fn browser_folder(&self, owner: &str) -> Option<String> {
        let (tool, id) = owner.split_once(':')?;
        let tool: Tool = serde_json::from_value(serde_json::Value::from(tool)).ok()?;
        let find = || self.summary(tool, id).and_then(|c| c.folder);
        find().or_else(|| {
            self.list();
            find()
        })
    }

    /// Returns the JSONL file path for a Claude Code session id, scanning once if not cached yet,
    /// and falling back to a direct projects walk so archived sessions are found too.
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
        scanner
            .path_of(id)
            .cloned()
            .or_else(|| claude::find_session_path(&self.roots.claude_projects(), id))
    }

    /// Archives or unarchives a chat (and every segment of its thread) in Hub and in source tools
    /// where supported (T-050).
    pub fn set_archived(
        &self,
        tool: Tool,
        id: &str,
        archived: bool,
    ) -> Result<ArchiveResult, String> {
        if !runs::valid_id(id) {
            return Err("This chat's id isn't valid.".into());
        }
        let segments = self.threads.thread_segments(tool, id);
        let keys: Vec<String> = segments
            .iter()
            .map(|(t, seg_id)| archives::archive_key(*t, seg_id))
            .collect();
        if archived {
            self.archives.archive(&keys)?;
        }

        let session_dirs = self.roots.claude_session_dirs();
        let app_db = self.roots.agy_app_db();
        let cli_db = self.roots.agy_cli_db();
        let mut archived_in_source = false;
        let mut notes = Vec::new();
        for (seg_tool, seg_id) in segments {
            match seg_tool {
                Tool::ClaudeCode => {
                    match claude::set_session_archived(&session_dirs, &seg_id, archived) {
                        Ok(true) => archived_in_source = true,
                        Ok(false) => {}
                        Err(e) => {
                            if !archived {
                                return Err(e);
                            }
                            notes.push(e);
                        }
                    }
                }
                Tool::Antigravity => {
                    match antigravity::set_conversation_archived(
                        &[&app_db, &cli_db],
                        &seg_id,
                        archived,
                    ) {
                        Ok(true) => archived_in_source = true,
                        Ok(false) => {}
                        Err(e) => {
                            if !archived {
                                return Err(e);
                            }
                            notes.push(format!("Hidden in Central only ({e})"));
                        }
                    }
                }
                Tool::Hub | Tool::Codex | Tool::Grok | Tool::ClaudeAi => {}
            }
        }
        if !archived {
            self.archives.unarchive(&keys)?;
        }
        self.claude
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear_archived_cache();
        Ok(ArchiveResult {
            archived_in_source,
            note: (!notes.is_empty()).then(|| notes.join(" ")),
        })
    }

    /// Returns the exact on-disk file path(s) that would be removed for a Delete dialog (T-050).
    pub fn preview_delete(&self, tool: Tool, id: &str) -> Result<DeletePreview, String> {
        if !runs::valid_id(id) {
            return Err("This chat's id isn't valid.".into());
        }
        let title = self
            .summary(tool, id)
            .map(|s| s.title)
            .unwrap_or_else(|| id.to_string());
        if !matches!(
            tool,
            Tool::Hub | Tool::ClaudeCode | Tool::Antigravity | Tool::Codex | Tool::Grok
        ) {
            return Ok(DeletePreview {
                title,
                tool,
                can_delete: false,
                files: Vec::new(),
                archived_segments: 0,
                reason: Some("This kind of chat can only be archived from Central.".into()),
            });
        }
        let segments = self.threads.thread_segments(tool, id);
        let mut files = Vec::new();
        let mut archived_segments = 0usize;
        for (seg_tool, seg_id) in segments {
            let paths: Vec<std::path::PathBuf> = match seg_tool {
                Tool::Hub => self.hub.file_path(&seg_id).into_iter().collect(),
                Tool::ClaudeCode => self.claude_path(&seg_id).into_iter().collect(),
                Tool::Antigravity => agy_conversation_files(&self.roots, &seg_id)
                    .into_iter()
                    .map(|(p, _)| p)
                    .collect(),
                Tool::Codex => codex::find_file(&codex_sessions(&self.roots), &seg_id)
                    .into_iter()
                    .collect(),
                Tool::Grok => grok::find_dir(&self.roots.grok_sessions(), &seg_id)
                    .into_iter()
                    .collect(),
                Tool::ClaudeAi => {
                    archived_segments += 1;
                    Vec::new()
                }
            };
            for p in paths {
                let s = p.to_string_lossy().into_owned();
                if !files.contains(&s) {
                    files.push(s);
                }
            }
        }
        Ok(DeletePreview {
            title,
            tool,
            can_delete: true,
            files,
            archived_segments,
            reason: None,
        })
    }

    /// Permanently deletes the session files (Hub, Claude Code, Antigravity, Codex, Grok) for `(tool, id)`
    /// and its thread segments, archiving any non-deletable segments and clearing thread/archive state.
    pub fn delete_chat(&self, tool: Tool, id: &str) -> Result<(), String> {
        if !runs::valid_id(id) {
            return Err("This chat's id isn't valid.".into());
        }
        if !matches!(
            tool,
            Tool::Hub | Tool::ClaudeCode | Tool::Antigravity | Tool::Codex | Tool::Grok
        ) {
            return Err("This kind of chat can't be permanently deleted.".into());
        }
        if self.archives.is_read_only() || self.threads.is_read_only() {
            return Err("Saved chat metadata is read-only right now. Restart the app before deleting chats.".into());
        }
        let segments = self.threads.thread_segments(tool, id);
        let mut archive_cleanup = Vec::new();
        let mut first_error: Option<String> = None;
        let mut seen = HashSet::new();
        for (seg_tool, seg_id) in &segments {
            if !seen.insert((*seg_tool, seg_id.clone())) {
                continue;
            }
            match seg_tool {
                Tool::Hub => {
                    if self.hub.file_path(seg_id).is_some() {
                        self.hub.delete(seg_id)?;
                    }
                    archive_cleanup.push(archives::archive_key(Tool::Hub, seg_id));
                }
                Tool::ClaudeCode => {
                    if let Some(path) = self.claude_path(seg_id) {
                        claude::delete_session_file(&path, &self.roots.claude_projects())?;
                        self.claude
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .forget(seg_id, &path);
                    }
                    let _ = self.backends.remove(seg_id);
                    let _ = self.picks.remove(seg_id);
                    archive_cleanup.push(archives::archive_key(Tool::ClaudeCode, seg_id));
                }
                Tool::Antigravity => {
                    // Keep going after a locked file so the rest is removed; a retry then
                    // finds the leftovers (a missing file counts as deleted).
                    for (path, root) in agy_conversation_files(&self.roots, seg_id) {
                        if let Err(e) = delete_chat_file(&path, &root, &["db", "db-wal", "db-shm"])
                        {
                            first_error.get_or_insert(e);
                        }
                    }
                    archive_cleanup.push(archives::archive_key(Tool::Antigravity, seg_id));
                }
                Tool::Codex => {
                    let sessions = codex_sessions(&self.roots);
                    if let Some(path) = codex::find_file(&sessions, seg_id) {
                        delete_chat_file(&path, &sessions, &["jsonl"])?;
                    }
                    archive_cleanup.push(archives::archive_key(Tool::Codex, seg_id));
                }
                Tool::Grok => {
                    grok::delete_session(&self.roots.grok_sessions(), seg_id)?;
                    archive_cleanup.push(archives::archive_key(Tool::Grok, seg_id));
                }
                Tool::ClaudeAi => {
                    // Claude.ai chats aren't ours to delete; hide them if part of a mixed thread.
                    let key = archives::archive_key(*seg_tool, seg_id);
                    let _ = self.archives.archive(&[key]);
                }
            }
        }
        if let Some(e) = first_error {
            return Err(format!(
                "Some of this chat's files could not be deleted; close the tool and try again. {e}"
            ));
        }
        self.archives.unarchive(&archive_cleanup)?;
        // A leftover name is harmless, so a failed save doesn't fail the delete.
        if let Err(e) = self.names.forget(&archive_cleanup) {
            eprintln!("central-hub: {e}");
        }
        if let Err(e) = self.times.forget(&archive_cleanup) {
            eprintln!("central-hub: {e}");
        }
        if let Err(e) = self.moves.forget(&archive_cleanup) {
            eprintln!("central-hub: {e}");
        }
        self.threads.remove_thread_for(tool, id)?;
        Ok(())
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
            Tool::Codex => {
                let path = codex::find_file(&codex_sessions(&self.roots), id)
                    .ok_or("This chat's file is gone. Refresh and try again.")?;
                codex::read_transcript_full(&path)
                    .map_err(|e| format!("Couldn't read this chat's history: {e}."))
            }
            Tool::Grok => {
                let dir = grok::find_dir(&self.roots.grok_sessions(), id)
                    .ok_or("This chat's file is gone. Refresh and try again.")?;
                grok::read_transcript_full(&dir)
                    .map_err(|e| format!("Couldn't read this chat's history: {e}."))
            }
            _ => Err("History is not available for this tool.".into()),
        }
    }

    /// The thinking level a chat runs at (T-215): the one picked when it switched to its current
    /// session, else the one its last reply ran at, else the one it was started with. `None` for a
    /// Local · API model, which has no levels. Shown on the model button and given to every reply
    /// (`runs::send_chat_message`), so the two always agree.
    pub fn effort_of(&self, tool: Tool, id: &str) -> Option<Effort> {
        if tool == Tool::ClaudeCode && self.backends.get(id).is_some() {
            return None;
        }
        self.threads
            .find_by_chat(tool, id)
            .and_then(|t| t.segments.into_iter().next_back())
            .filter(|s| s.tool == tool && s.chat_id == id)
            .and_then(|s| s.effort)
            .or_else(|| match tool {
                Tool::ClaudeCode => self
                    .claude_path(id)
                    .and_then(|p| claude::last_effort(&p))
                    .or_else(|| self.picks.get(id)?.effort),
                Tool::Codex => codex::find_file(&codex_sessions(&self.roots), id)
                    .and_then(|p| codex::last_effort(&p)),
                _ => None,
            })
    }

    /// The model a Claude Code chat was started with, when its file can't tell because no reply
    /// began (T-215): resuming it would take Claude Code's default model.
    pub fn picked_model(&self, id: &str) -> Option<String> {
        if self.backends.get(id).is_some() {
            return None;
        }
        let pick = self.picks.get(id)?;
        (!claude::has_reply(&self.claude_path(id)?)).then_some(pick.model)
    }

    /// Raw message count of one underlying session (`start_index` / `left_at_count` coordinate).
    pub fn raw_message_len(&self, tool: Tool, id: &str) -> usize {
        match tool {
            Tool::Hub => self.hub.load(id).map(|c| c.messages.len()).unwrap_or(0),
            _ => self
                .read_raw_messages(tool, id)
                .map(|(m, _)| counted_len(&m))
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
                let (start, end) = segment_range(raw, seg.start_index, seg.left_at_count);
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
        self.transcript_from(tool, id, None)
    }

    /// The transcript from message `from` on, or the newest ones without it: what "Load older
    /// messages" moves back (T-185). Called by `load_transcript`.
    pub fn transcript_from(
        &self,
        tool: Tool,
        id: &str,
        from: Option<usize>,
    ) -> Result<Transcript, String> {
        let summary = self.summary(tool, id);
        let thread = self.threads.find_by_chat(tool, id);
        if let Some(t) = thread.as_ref().filter(|t| t.segments.len() > 1) {
            return self.stitched_transcript(summary.as_ref(), t, from);
        }
        let summary =
            summary.ok_or("This chat is no longer in the list. Refresh and try again.")?;

        let mut transcript = Transcript {
            tool,
            id: id.to_string(),
            title: summary.title,
            folder: summary.folder,
            history_available: false,
            messages: Vec::new(),
            truncated: false,
            hidden: 0,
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
            let (messages, hidden) = chat.transcript_messages(from);
            let backend = backends::ChatBackend {
                source: chat.source.clone(),
                model: chat.model.clone(),
            };
            transcript.history_available = true;
            transcript.messages = messages;
            transcript.hidden = hidden;
            transcript.model = Some(chat.model);
            transcript.source = Some(chat.source);
            transcript.engine = Some(runs::Engine::Plain);
            transcript.model_label = Some(backend.label());
        } else if tool == Tool::ClaudeCode {
            let path = self
                .claude_path(id)
                .ok_or("This chat's file is gone. Refresh and try again.")?;
            let (messages, hidden, raw_model) = claude::read_transcript_from(&path, from)
                .map_err(|e| format!("Couldn't read this chat's history: {e}."))?;
            transcript.history_available = true;
            transcript.messages = messages;
            transcript.hidden = hidden;
            transcript.tasks = crate::providers::tasks::TaskBoard::from_session(&path).tasks();
            if let Some(b) = self.backends.get(id) {
                transcript.model_label = Some(b.label());
                transcript.model = Some(b.model);
                transcript.source = Some(b.source);
                transcript.engine = Some(runs::Engine::ClaudeCode);
            } else if let Some(m) = raw_model {
                let (alias, label) = claude_models::normalize(&m);
                transcript.model = Some(alias);
                transcript.model_label = Some(label);
            } else if let Some(pick) = self.picks.get(id) {
                transcript.model_label = Some(claude_models::label(&pick.model));
                transcript.model = Some(pick.model);
            }
        } else if tool == Tool::Codex {
            // Unreadable or missing history keeps the "stays in Codex" note rather than failing.
            if let Some(path) = codex::find_file(&codex_sessions(&self.roots), id)
                && let Ok((messages, hidden, model)) = codex::read_transcript_from(&path, from)
            {
                transcript.history_available = true;
                transcript.messages = messages;
                transcript.hidden = hidden;
                transcript.model_label = model.clone();
                transcript.model = model;
            }
        } else if tool == Tool::Grok {
            // Unreadable or missing history keeps the "stays in Grok" note rather than failing.
            if let Some(dir) = grok::find_dir(&self.roots.grok_sessions(), id)
                && let Ok((messages, hidden, model)) = grok::read_transcript_from(&dir, from)
            {
                transcript.history_available = true;
                transcript.messages = messages;
                transcript.hidden = hidden;
                transcript.model_label = model.clone();
                transcript.model = model;
            }
        } else if tool == Tool::Antigravity
            && let Some(path) = agy_conversation_file(&self.roots, id)
        {
            // Unreadable history keeps the "stays in Antigravity" note rather than failing.
            if let Ok((messages, hidden)) = agy_history::read_transcript_from(&path, from) {
                transcript.history_available = true;
                transcript.messages = messages;
                transcript.hidden = hidden;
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
        }
        transcript.effort = self.effort_of(tool, id);
        let all: Vec<usize> = (0..transcript.messages.len()).collect();
        let times = self.times.get(&archives::archive_key(tool, id));
        times::place(&mut transcript.messages, &all, &times);
        transcript.truncated = transcript.hidden > 0;
        Ok(transcript)
    }

    fn stitched_transcript(
        &self,
        summary: Option<&ChatSummary>,
        thread: &threads::Thread,
        from: Option<usize>,
    ) -> Result<Transcript, String> {
        // Each chat's messages and the model its file last names.
        type Loaded = Option<(Vec<Message>, Option<String>)>;
        let mut cache: HashMap<(Tool, String), Loaded> = HashMap::new();
        let mut messages = Vec::new();
        let mut history_available = false;
        // Which messages came from which chat, for the replies' times (T-217).
        let mut of: HashMap<String, Vec<usize>> = HashMap::new();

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
                    format!("Context reset: {carry_word}, {tokens} tokens")
                } else {
                    format!(
                        "{} → {} ({carry_word}, {tokens} tokens)",
                        prev.model_label, seg.model_label
                    )
                };
                messages.push(Message {
                    role: Role::Switch,
                    text,
                    model_label: None,
                    handoff_text: seg.handoff_text.clone(),
                    handoff_tokens: seg.handoff_tokens,
                    thought_seconds: None,
                    detail: None,
                    summary: None,
                    at_ms: None,
                    denied: false,
                    failed: None,
                    uncounted: false,
                    call_id: None,
                    worked: None,
                });
            }

            let key = (seg.tool, seg.chat_id.clone());
            if !cache.contains_key(&key) {
                let loaded = self.read_raw_messages(seg.tool, &seg.chat_id).ok();
                cache.insert(key.clone(), loaded);
            }
            let Some((raw, _)) = cache[&key].as_ref() else {
                continue;
            };
            history_available = true;
            let (start, end) = segment_range(raw, seg.start_index, seg.left_at_count);
            if start >= end {
                continue;
            }
            of.entry(archives::archive_key(seg.tool, &seg.chat_id))
                .or_default()
                .extend(messages.len()..messages.len() + end - start);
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

        for (key, of) in &of {
            times::place(&mut messages, of, &self.times.get(key));
        }

        let newest = messages.len().saturating_sub(STITCHED_TRANSCRIPT_KEEP);
        let hidden = from.unwrap_or(newest).min(messages.len());
        messages.drain(..hidden);

        let active = thread.segments.last().expect("multi-segment thread");
        // An alias such as `opus` moves to newer models, so once the chat's file shows which one
        // ran, that names the chat, not the name saved when it was picked (T-131).
        let ran = (active.tool == Tool::ClaudeCode && active.source.is_none())
            .then(|| cache.get(&(active.tool, active.chat_id.clone())))
            .flatten()
            .and_then(|loaded| loaded.as_ref()?.1.as_deref())
            .map(claude_models::normalize)
            .filter(|(id, _)| *id == active.model)
            .map(|(_, label)| label);
        Ok(Transcript {
            tool: active.tool,
            id: active.chat_id.clone(),
            title: self.thread_title(thread),
            folder: summary
                .and_then(|s| s.folder.clone())
                .or_else(|| thread.folder.clone()),
            history_available,
            messages,
            truncated: hidden > 0,
            hidden,
            can_continue: can_continue(&self.roots, active.tool, &active.chat_id)
                || summary.is_none(),
            model: (!active.model.is_empty()).then(|| active.model.clone()),
            model_label: Some(ran.unwrap_or_else(|| active.model_label.clone())),
            source: active.source.clone(),
            engine: active.engine,
            effort: self.effort_of(active.tool, &active.chat_id),
            thread: Some(thread.id.clone()),
            tasks: if active.tool == Tool::Antigravity {
                agy_tasks(&self.roots, &active.chat_id)
            } else if active.tool == Tool::ClaudeCode {
                self.claude_path(&active.chat_id)
                    .map(|p| crate::providers::tasks::TaskBoard::from_session(&p).tasks())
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

/// Codex's chat folder: `<codex home>/sessions` (`CODEX_HOME` when set, else `~/.codex`).
pub fn codex_sessions(roots: &Roots) -> std::path::PathBuf {
    crate::providers::openai::codex_home(&roots.codex_dir()).join("sessions")
}

/// Whether the hub can reply in a chat. `agy` only continues chats in its own folder
/// (checked 2026-12-10: an app chat fails with "trajectory not found"); an app chat
/// becomes continuable once `copy_app_chat` has put a copy there (T-024).
pub fn can_continue(roots: &Roots, tool: Tool, id: &str) -> bool {
    match tool {
        Tool::ClaudeCode | Tool::Hub => true,
        Tool::Antigravity => runs::valid_id(id) && roots.agy_cli_conversation(id).is_file(),
        // `codex exec resume` continues any saved Codex chat, including ones started in the CLI (T-108).
        Tool::Codex => runs::valid_id(id),
        Tool::Grok => grok::find_dir(&roots.grok_sessions(), id).is_some(),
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

/// Every on-disk file of one Antigravity chat as `(file, folder it must sit in)`: the CLI's and
/// the app's `.db`, with any SQLite `-wal`/`-shm` files listed before their `.db` so a failed
/// delete never strands a wal. The folder comes from `roots`, not from the file. Called by
/// `preview_delete` and `delete_chat`; empty for a bad id.
fn agy_conversation_files(
    roots: &Roots,
    id: &str,
) -> Vec<(std::path::PathBuf, std::path::PathBuf)> {
    if !runs::valid_id(id) {
        return Vec::new();
    }
    let mut out = Vec::new();
    for db in [
        roots.agy_cli_conversation(id),
        roots.agy_app_conversation(id),
    ] {
        let Some(root) = db.parent().map(|p| p.to_path_buf()) else {
            continue;
        };
        for suffix in ["-wal", "-shm"] {
            let mut side = db.clone().into_os_string();
            side.push(suffix);
            let side = std::path::PathBuf::from(side);
            if std::fs::symlink_metadata(&side).is_ok() {
                out.push((side, root.clone()));
            }
        }
        if db.is_file() {
            out.push((db, root));
        }
    }
    out
}

/// Deletes one chat file owned by another tool (Antigravity `.db`, Codex `.jsonl`). Refuses a
/// symlink, a wrong extension, or anything that resolves outside `root` (same checks as
/// `claude::delete_session_file`). A file that is already gone counts as deleted.
fn delete_chat_file(
    path: &std::path::Path,
    root: &std::path::Path,
    exts: &[&str],
) -> Result<(), String> {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return Ok(());
    };
    if meta.file_type().is_symlink() {
        return Err("Refused: chat file is a symlink.".into());
    }
    if std::fs::symlink_metadata(root).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("Refused: chat folder is a symlink.".into());
    }
    let canon_root =
        std::fs::canonicalize(root).map_err(|e| format!("The chat folder is missing ({e})."))?;
    let canon_file = std::fs::canonicalize(path)
        .map_err(|e| format!("Couldn't resolve this chat's file ({e})."))?;
    if !canon_file.starts_with(&canon_root)
        || canon_file
            .extension()
            .and_then(|e| e.to_str())
            .is_none_or(|e| !exts.contains(&e))
    {
        return Err("Refused: not a chat file inside its tool's folder.".into());
    }
    std::fs::remove_file(&canon_file).map_err(|e| {
        format!("Couldn't delete this chat's file (is the tool still using it?): {e}.")
    })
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

/// True when the owner's own folder is a scratch folder by its name (T-168, owner): `scratchpad`
/// anywhere in the path, or a last folder called `scratch` or `scratch-pad`, or ending in
/// `-scratch` or `-scratchpad` (but not `-from-scratch`, a usual project name). Called by `build_index_with`, which files these chats
/// under Chats, where they stay reachable, instead of listing the folder as a project.
fn is_scratch_named(path: &str) -> bool {
    let last = path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace('_', "-");
    path.split(['/', '\\'])
        .any(|s| s.eq_ignore_ascii_case("scratchpad"))
        || matches!(last.as_str(), "scratch" | "scratch-pad")
        || last.ends_with("-scratchpad")
        || (last.ends_with("-scratch") && !last.ends_with("from-scratch"))
}

/// True when a chat isn't hidden inside an internal scratch/temp folder.
fn is_visible_chat(chat: &ChatSummary) -> bool {
    !(chat
        .folder
        .as_deref()
        .filter(|f| !f.trim().is_empty())
        .is_some_and(is_scratch_folder)
        && chat.group() != Tool::Hub)
}

/// Drops subagent sessions (T-142, owner): they show on their card in the parent chat and in
/// Activity, which read the subagent's own log, never in the sidebar's lists or search.
/// `sessions` holds their ids (`subagents::session_labels`). Called by `ChatsState::list` and
/// `collect_archived`.
fn without_subagents(chats: &mut Vec<ChatSummary>, sessions: &HashMap<String, String>) {
    chats.retain(|c| !sessions.contains_key(&c.id));
}

/// Drops the sessions that ran in a build job's own folders (T-168, owner): every task has one, so
/// each showed as a project of its own. They are read in Jobs. A lead that runs in the owner's
/// project folder stays. Called by `ChatsState::list` and `collect_archived`.
fn without_job_folders(chats: &mut Vec<ChatSummary>, worktrees_root: &std::path::Path) {
    let root = branches::same_path_key(&worktrees_root.to_string_lossy());
    let job_dirs = [format!("{root}/hub/"), format!("{root}/runtime/")];
    chats.retain(|c| {
        !c.folder
            .as_deref()
            .map(branches::same_path_key)
            .is_some_and(|f| job_dirs.iter().any(|d| f.starts_with(d)))
    });
}

/// The branch each chat folder is on (T-228), by the folder as the chats have it. A Hub chat is
/// only filed under its folder, so it has none.
fn folder_branches(chats: &[ChatSummary]) -> HashMap<String, String> {
    let folders: HashSet<&str> = chats
        .iter()
        .filter(|c| c.tool != Tool::Hub)
        .filter_map(|c| c.folder.as_deref())
        .collect();
    folders
        .into_iter()
        .filter_map(|f| Some((f.to_string(), worktrees::live_branch(f.as_ref())?)))
        .collect()
}

/// Merges chats into folders: folders by newest activity, tool rows in `TOOL_ORDER`
/// (by `ChatSummary::group`, so a switched thread stays under the tool it started in),
/// chats newest first. Chats with no folder go to `loose`.
pub fn build_index(
    chats: Vec<ChatSummary>,
    tools: Vec<ChatToolStatus>,
    warnings: Vec<String>,
) -> ChatIndex {
    build_index_with(chats, tools, warnings, |_| None)
}

/// `build_index`, filing a chat whose folder is a hub chat worktree (T-101) under the repo
/// folder `repo_of` returns, so it sits with the other chats of that repo.
pub fn build_index_with(
    chats: Vec<ChatSummary>,
    tools: Vec<ChatToolStatus>,
    warnings: Vec<String>,
    repo_of: impl Fn(&str) -> Option<String>,
) -> ChatIndex {
    let mut folders: HashMap<String, (String, Vec<ChatSummary>)> = HashMap::new();
    let mut loose = Vec::new();
    for chat in chats {
        match chat.folder.as_deref().filter(|f| !f.trim().is_empty()) {
            Some(f) if is_claude_scratch_workspace(f) => loose.push(chat),
            // Hub chats are the hub's own: never hidden, only kept out of Projects.
            Some(f) if is_scratch_folder(f) => {
                if chat.group() == Tool::Hub {
                    loose.push(chat);
                }
            }
            Some(f) => {
                let (key, display) = folder_key(&repo_of(f).unwrap_or_else(|| f.to_string()));
                if is_scratch_named(&display) {
                    loose.push(chat);
                    continue;
                }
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
                display = folder_key(&repo_of(f).unwrap_or_else(|| f.to_string())).1;
            }
            let updated_ms = chats.first().map_or(0, |c| c.updated_ms);
            let tools = TOOL_ORDER
                .iter()
                .filter_map(|t| {
                    let mine: Vec<ChatSummary> =
                        chats.iter().filter(|c| c.group() == *t).cloned().collect();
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
        archived_count: 0,
        renamed: Vec::new(),
        branches: HashMap::new(),
    }
}

// Commands run on a blocking thread: a cold scan reads a few MB from disk.

#[tauri::command]
pub async fn list_chats(app: tauri::AppHandle) -> Result<ChatIndex, String> {
    crate::guard::answered(async move {
        use tauri::Manager;
        tauri::async_runtime::spawn_blocking(move || app.state::<ChatsState>().list())
            .await
            .map_err(|e| format!("The chat scan stopped unexpectedly: {e}."))
    })
    .await
}

#[tauri::command]
pub async fn load_transcript(
    app: tauri::AppHandle,
    tool: Tool,
    id: String,
    from: Option<usize>,
) -> Result<Transcript, String> {
    crate::guard::answered(async move {
        use tauri::Manager;
        tauri::async_runtime::spawn_blocking(move || {
            let chats = app.state::<ChatsState>();
            let mut t = chats.transcript_from(tool, &id, from)?;
            // An Antigravity chat that never switched models has no segment to name its model, so
            // it comes from the conversation file, named as in the model picker (T-112).
            if tool == Tool::Antigravity
                && t.model.is_none()
                && let Some(raw) = agy_conversation_file(&chats.roots, &id)
                    .and_then(|p| crate::providers::antigravity_acp::last_model(&p))
            {
                let (model, effort, label) =
                    runs::agy_model_named(&app.state::<runs::ChatRuns>(), &raw);
                t.model = Some(model);
                // The level in the model's own id is the one that matches it.
                t.effort = effort.or(t.effort);
                t.model_label = Some(label);
            }
            Ok(t)
        })
        .await
        .map_err(|e| format!("Loading the chat stopped unexpectedly: {e}."))?
    })
    .await
}

/// "Continue a copy in the hub" on an Antigravity app chat (T-024): copies it for `agy`,
/// then returns the transcript again, now continuable.
#[tauri::command]
pub async fn copy_antigravity_chat(
    app: tauri::AppHandle,
    id: String,
) -> Result<Transcript, String> {
    crate::guard::answered(async move {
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
    })
    .await
}

#[tauri::command]
pub async fn list_archived_chats(app: tauri::AppHandle) -> Result<ArchivedChats, String> {
    crate::guard::answered(async move {
        use tauri::Manager;
        tauri::async_runtime::spawn_blocking(move || app.state::<ChatsState>().list_archived())
            .await
            .map_err(|e| format!("Loading archived chats stopped unexpectedly: {e}."))
    })
    .await
}

/// The open chat's title now, for its header after `chats-changed`.
#[tauri::command]
pub fn chat_title(chats: tauri::State<'_, ChatsState>, tool: Tool, id: String) -> Option<String> {
    chats.title(tool, &id)
}

#[tauri::command]
pub async fn rename_chat(
    app: tauri::AppHandle,
    tool: Tool,
    id: String,
    name: Option<String>,
) -> Result<(), String> {
    crate::guard::answered(async move {
        use tauri::{Emitter, Manager};
        tauri::async_runtime::spawn_blocking(move || {
            app.state::<ChatsState>()
                .rename(tool, &id, name.as_deref())?;
            let _ = app.emit("chats-changed", ());
            Ok(())
        })
        .await
        .map_err(|e| format!("Renaming the chat stopped unexpectedly: {e}."))?
    })
    .await
}

#[tauri::command]
pub async fn archive_chat(
    app: tauri::AppHandle,
    tool: Tool,
    id: String,
) -> Result<ArchiveResult, String> {
    crate::guard::answered(async move {
        use tauri::{Emitter, Manager};
        let state = app.state::<ChatsState>();
        let runs = app.state::<runs::ChatRuns>();
        for (seg_tool, seg_id) in state.threads.thread_segments(tool, &id) {
            if runs.is_chat_running(seg_tool, &seg_id) {
                return Err("Stop this chat before archiving it.".into());
            }
        }
        let app_for_emit = app.clone();
        let segments = state.threads.thread_segments(tool, &id);
        tauri::async_runtime::spawn_blocking(move || {
            // A reply that ended but left background tasks going keeps its CLI alive: end it first.
            let runs = app.state::<runs::ChatRuns>();
            for (seg_tool, seg_id) in &segments {
                // Checked again here: a message sent since the check above is a live reply, not a leftover.
                if runs.is_chat_running(*seg_tool, seg_id) {
                    return Err("Stop this chat before archiving it.".into());
                }
                runs.stop_background_of(*seg_tool, seg_id);
            }
            let res = app.state::<ChatsState>().set_archived(tool, &id, true)?;
            let _ = app_for_emit.emit("chats-changed", ());
            Ok(res)
        })
        .await
        .map_err(|e| format!("Archiving the chat stopped unexpectedly: {e}."))?
    })
    .await
}

#[tauri::command]
pub async fn unarchive_chat(
    app: tauri::AppHandle,
    tool: Tool,
    id: String,
) -> Result<ArchiveResult, String> {
    crate::guard::answered(async move {
        use tauri::{Emitter, Manager};
        let app_for_emit = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let res = app.state::<ChatsState>().set_archived(tool, &id, false)?;
            let _ = app_for_emit.emit("chats-changed", ());
            Ok(res)
        })
        .await
        .map_err(|e| format!("Unarchiving the chat stopped unexpectedly: {e}."))?
    })
    .await
}

#[tauri::command]
pub async fn preview_delete_chat(
    app: tauri::AppHandle,
    tool: Tool,
    id: String,
) -> Result<DeletePreview, String> {
    crate::guard::answered(async move {
        use tauri::Manager;
        tauri::async_runtime::spawn_blocking(move || {
            app.state::<ChatsState>().preview_delete(tool, &id)
        })
        .await
        .map_err(|e| format!("Inspecting this chat stopped unexpectedly: {e}."))?
    })
    .await
}

#[tauri::command]
pub async fn delete_chat(app: tauri::AppHandle, tool: Tool, id: String) -> Result<(), String> {
    crate::guard::answered(async move {
        use tauri::{Emitter, Manager};
        let state = app.state::<ChatsState>();
        let runs = app.state::<runs::ChatRuns>();
        let segments = state.threads.thread_segments(tool, &id);
        for (seg_tool, seg_id) in &segments {
            if runs.is_chat_running(*seg_tool, seg_id) {
                return Err("Stop this chat before deleting it.".into());
            }
        }
        let app_for_emit = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            // A reply that ended but left background tasks going keeps its CLI alive, and its files
            // open: end it before the chat's files are removed.
            let runs = app.state::<runs::ChatRuns>();
            for (seg_tool, seg_id) in &segments {
                // Checked again here: a message sent since the check above is a live reply, not a leftover.
                if runs.is_chat_running(*seg_tool, seg_id) {
                    return Err("Stop this chat before deleting it.".into());
                }
                runs.stop_background_of(*seg_tool, seg_id);
            }
            app.state::<ChatsState>().delete_chat(tool, &id)?;
            // The chat is gone, so are the "Allow for this chat" rules saved for it (T-065).
            let approvals = app.state::<crate::approvals::Approvals>();
            approvals.broker().forget_chat(&id);
            for (_, seg_id) in &segments {
                approvals.broker().forget_chat(seg_id);
            }
            let _ = app_for_emit.emit("chats-changed", ());
            Ok(())
        })
        .await
        .map_err(|e| format!("Deleting the chat stopped unexpectedly: {e}."))?
    })
    .await
}

/// Segment coordinates (`start_index`, `left_at_count`) leave out `Thinking` messages (T-062) and
/// `uncounted` ones (T-207), which readers show only since later, so threads saved before stay put.
fn is_counted(m: &Message) -> bool {
    m.role != Role::Thinking && !m.uncounted
}

fn counted_len(raw: &[Message]) -> usize {
    raw.iter().filter(|m| is_counted(m)).count()
}

/// The `raw` positions a segment covers. A `Thinking` message goes with the message after it, an
/// uncounted one with the message before it.
fn segment_range(raw: &[Message], start: usize, left_at: Option<usize>) -> (usize, usize) {
    let pos = |k: usize| {
        if k == 0 {
            return 0;
        }
        let mut seen = 0;
        for (i, m) in raw.iter().enumerate() {
            if is_counted(m) {
                seen += 1;
                if seen == k {
                    let after = raw[i + 1..].iter().take_while(|m| !is_counted(m));
                    let extra = after.enumerate().filter(|(_, m)| m.uncounted).last();
                    return i + 1 + extra.map_or(0, |(n, _)| n + 1);
                }
            }
        }
        raw.len()
    };
    let end = left_at.map_or(raw.len(), pos);
    (pos(start).min(end), end)
}

#[cfg(test)]
mod tests;
