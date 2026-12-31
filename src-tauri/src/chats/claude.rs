//! Claude Code history scanner (T-009). Sessions are `~/.claude/projects/<enc>/<id>.jsonl`.
//! Called by `ChatsState::list` and `ChatsState::transcript`.
//!
//! The index never reads whole files (the owner's 477 files total ~880 MB): it reads the
//! head until it has the first `cwd` and first real prompt (capped), and the last 64 KB for
//! the newest `custom-title`/`ai-title`, which Claude Code re-appends as the chat goes on.
//! Results are cached by (length, mtime), so a rescan only reads changed files.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::Value;

use super::model::{ChatSummary, Message, Role, Tool};
use crate::providers::Effort;

/// How far into a file the head read may go.
pub const HEAD_CAP: u64 = 1024 * 1024;
/// How much of the end of a file the title read looks at.
pub const TAIL_BYTES: u64 = 64 * 1024;
/// Newest transcript messages kept when a chat is opened.
pub const TRANSCRIPT_KEEP: usize = 300;
/// Fallback titles are cut to this many characters.
const TITLE_CHARS: usize = 60;
/// Lines longer than this are skipped in the head read without being buffered, so a scan
/// never holds a big line (pasted files, snapshots) in memory.
pub const LINE_CAP: usize = 256 * 1024;
/// Text a Claude Code wrapper line starts with; such user lines are not typed prompts.
/// The lines Claude Code writes as a user message when a turn is interrupted (T-127). Newer CLIs
/// also flag them `interruptedByCancel`; 2.1.334 writes only the text (with `rowSource: harness`),
/// so `prompt_text` matches the exact text too.
const INTERRUPT_MARKERS: [&str; 2] = [
    "[Request interrupted by user]",
    "[Request interrupted by user for tool use]",
];

const WRAPPERS: [&str; 9] = [
    "<command-",
    "<local-command",
    "<system-reminder",
    "<user-prompt-submit-hook",
    "<bash-",
    "<task-notification",
    "<side-sessions-event",
    "<ci-monitor-event",
    "<wake ",
];

/// The few fields the scanner looks at; serde skips everything else.
#[derive(Deserialize, Default)]
struct Line {
    #[serde(rename = "type")]
    kind: Option<String>,
    cwd: Option<String>,
    #[serde(rename = "isMeta", default)]
    is_meta: bool,
    #[serde(rename = "isSidechain", default)]
    is_sidechain: bool,
    /// Set on the CLI's own "This session is being continued..." summary after a compaction.
    #[serde(rename = "isCompactSummary", default)]
    is_compact_summary: bool,
    /// Set on the "[Request interrupted by user]" line the CLI writes when a turn is
    /// interrupted (T-127: Stop during an answer given while background tasks run).
    #[serde(rename = "interruptedByCancel", default)]
    interrupted_by_cancel: bool,
    message: Option<Value>,
    #[serde(rename = "customTitle")]
    custom_title: Option<String>,
    #[serde(rename = "aiTitle")]
    ai_title: Option<String>,
    /// The thinking level a reply line ran at (T-215).
    effort: Option<Value>,
    /// What Claude Code adds to a turn beside the messages; only `queued_command` is read (T-216).
    attachment: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq)]
struct Entry {
    cwd: Option<String>,
    title: Option<String>,
    prompt: Option<String>,
    updated_ms: u64,
}

struct Cached {
    len: u64,
    mtime: SystemTime,
    entry: Entry,
}

/// Scanner with a per-file cache; one lives in `ChatsState`.
#[derive(Default)]
pub struct ClaudeScanner {
    cache: HashMap<PathBuf, Cached>,
    /// Cached archived session IDs keyed by Claude Desktop metadata file `(len, mtime)`.
    archived_cache: HashMap<PathBuf, (u64, SystemTime, Vec<String>)>,
    /// Session id to file, from the last scan; used to open a transcript.
    by_id: HashMap<String, PathBuf>,
    /// Files actually read in the last scan (tests check the cache with it).
    pub last_reads: usize,
}

impl ClaudeScanner {
    /// Lists every top-level session file under `projects`. Subagent files (one level
    /// deeper) are not chats and are skipped. Unreadable files are skipped silently.
    pub fn scan(&mut self, projects: &Path) -> Vec<ChatSummary> {
        self.scan_excluding(projects, &HashSet::new())
    }

    /// Like `scan`, skipping any session ID in `excluded_ids` before reading `.jsonl` files.
    pub fn scan_excluding(
        &mut self,
        projects: &Path,
        excluded_ids: &HashSet<String>,
    ) -> Vec<ChatSummary> {
        self.scan_filtered(projects, None, excluded_ids, true)
    }

    /// Scans only the session IDs in `included_ids` (used for the sidebar's Archived view).
    /// Reuses `self.cache` without replacing active `by_id` or evicting active cache entries.
    pub fn scan_archived(
        &mut self,
        projects: &Path,
        included_ids: &HashSet<String>,
    ) -> Vec<ChatSummary> {
        if included_ids.is_empty() {
            return Vec::new();
        }
        self.scan_filtered(projects, Some(included_ids), &HashSet::new(), false)
    }

    fn scan_filtered(
        &mut self,
        projects: &Path,
        included_ids: Option<&HashSet<String>>,
        excluded_ids: &HashSet<String>,
        update_index: bool,
    ) -> Vec<ChatSummary> {
        let mut out = Vec::new();
        let mut seen: HashMap<String, (PathBuf, u64)> = HashMap::new();
        if update_index {
            self.last_reads = 0;
        }
        let Ok(dirs) = std::fs::read_dir(projects) else {
            if update_index {
                self.cache.clear();
                self.by_id.clear();
            }
            return out;
        };
        for dir in dirs.flatten() {
            let Ok(files) = std::fs::read_dir(dir.path()) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if path.extension().is_none_or(|e| e != "jsonl") {
                    continue;
                }
                let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                if excluded_ids.contains(id) || included_ids.is_some_and(|inc| !inc.contains(id)) {
                    continue;
                }
                let Ok(meta) = file.metadata() else { continue };
                if !meta.is_file() {
                    continue;
                }
                let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
                let len = meta.len();
                let entry = match self.cache.get(&path) {
                    Some(c) if c.len == len && c.mtime == mtime => c.entry.clone(),
                    _ => {
                        let Ok(entry) = read_entry(&path, len, mtime) else {
                            continue;
                        };
                        if update_index {
                            self.last_reads += 1;
                        }
                        self.cache.insert(
                            path.clone(),
                            Cached {
                                len,
                                mtime,
                                entry: entry.clone(),
                            },
                        );
                        entry
                    }
                };
                // The same session id in two project folders (a moved or copied file):
                // keep the newest one only, so ids stay unique.
                if let Some((_, old_ms)) = seen.get(id)
                    && *old_ms >= entry.updated_ms
                {
                    continue;
                }
                if seen
                    .insert(id.to_string(), (path.clone(), entry.updated_ms))
                    .is_some()
                {
                    out.retain(|c: &ChatSummary| c.id != id);
                }
                out.push(ChatSummary {
                    tool: Tool::ClaudeCode,
                    id: id.to_string(),
                    title: entry
                        .title
                        .clone()
                        .or_else(|| entry.prompt.clone())
                        .unwrap_or_else(|| "Untitled chat".into()),
                    folder: entry.cwd.clone(),
                    updated_ms: entry.updated_ms,
                    thread: None,
                    group_tool: None,
                });
            }
        }
        if update_index {
            let live: std::collections::HashSet<&PathBuf> = seen.values().map(|(p, _)| p).collect();
            self.cache.retain(|p, _| live.contains(p));
            self.by_id = seen.into_iter().map(|(id, (p, _))| (id, p)).collect();
        }
        out
    }

    /// Drops cached state for a deleted session file.
    pub fn forget(&mut self, id: &str, path: &Path) {
        self.by_id.remove(id);
        self.cache.remove(path);
    }

    /// Clears the Claude Desktop archived metadata cache so the next scan reads fresh flags.
    pub fn clear_archived_cache(&mut self) {
        self.archived_cache.clear();
    }

    /// The file for a session id seen in the last scan.
    pub fn path_of(&self, id: &str) -> Option<&PathBuf> {
        self.by_id.get(id)
    }

    /// Returns Claude Code session IDs marked `isArchived: true` in Claude Desktop's
    /// `local_*.json` session metadata files, cached by `(len, mtime)`. Called by `ChatsState::list`.
    pub fn archived_session_ids(&mut self, session_dirs: &[PathBuf]) -> HashSet<String> {
        let mut archived = HashSet::new();
        let mut live = HashSet::new();
        for dir in session_dirs {
            self.walk_session_dir(dir, 0, &mut live, &mut archived);
        }
        self.archived_cache.retain(|p, _| live.contains(p));
        archived
    }

    fn walk_session_dir(
        &mut self,
        dir: &Path,
        depth: usize,
        live: &mut HashSet<PathBuf>,
        archived: &mut HashSet<String>,
    ) {
        if depth > 4 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if ft.is_dir() {
                self.walk_session_dir(&path, depth + 1, live, archived);
                continue;
            }
            if !ft.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.starts_with("local_") || !name.ends_with(".json") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
            let len = meta.len();
            live.insert(path.clone());
            if let Some((c_len, c_mtime, ids)) = self.archived_cache.get(&path)
                && *c_len == len
                && *c_mtime == mtime
            {
                archived.extend(ids.iter().cloned());
                continue;
            }
            let ids = read_archived_meta_ids(&path);
            archived.extend(ids.iter().cloned());
            self.archived_cache.insert(path, (len, mtime, ids));
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct LocalSessionMeta {
    is_archived: Option<bool>,
    cli_session_id: Option<String>,
    prior_cli_session_ids: Option<Vec<String>>,
}

fn read_archived_meta_ids(path: &Path) -> Vec<String> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let Ok(meta) = serde_json::from_slice::<LocalSessionMeta>(&bytes) else {
        return Vec::new();
    };
    if meta.is_archived != Some(true) {
        return Vec::new();
    }
    let mut ids = Vec::new();
    if let Some(id) = meta.cli_session_id.filter(|s| !s.is_empty()) {
        ids.push(id);
    }
    if let Some(prior) = meta.prior_cli_session_ids {
        ids.extend(prior.into_iter().filter(|s| !s.is_empty()));
    }
    ids
}

/// Finds a Claude Code `.jsonl` session file directly under `projects/*/<id>.jsonl`,
/// including archived sessions omitted from `ClaudeScanner::by_id` (T-050).
pub fn find_session_path(projects: &Path, id: &str) -> Option<PathBuf> {
    if !super::runs::valid_id(id) {
        return None;
    }
    let dirs = std::fs::read_dir(projects).ok()?;
    let target = format!("{id}.jsonl");
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for dir in dirs.flatten() {
        let candidate = dir.path().join(&target);
        let Ok(meta) = std::fs::metadata(&candidate) else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mtime = meta.modified().unwrap_or(UNIX_EPOCH);
        if best.as_ref().is_none_or(|(old, _)| mtime > *old) {
            best = Some((mtime, candidate));
        }
    }
    best.map(|(_, p)| p)
}

/// Safely deletes one Claude Code `.jsonl` session file inside `<projects_root>/<enc>/<id>.jsonl`.
/// Rejects symlinks and refuses anything outside a direct project subfolder.
pub fn delete_session_file(path: &Path, projects_root: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|_| "This chat's file is gone. Refresh and try again.".to_string())?;
    if meta.file_type().is_symlink() {
        return Err("Refused: session file is a symlink.".into());
    }
    if let Some(parent) = path.parent()
        && std::fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err("Refused: session folder is a symlink.".into());
    }
    let canon_root = std::fs::canonicalize(projects_root)
        .map_err(|e| format!("Claude projects folder is missing ({e})."))?;
    let canon_file = std::fs::canonicalize(path)
        .map_err(|_| "This chat's file is gone. Refresh and try again.".to_string())?;
    if canon_file.extension().is_none_or(|e| e != "jsonl") {
        return Err("Refused: target is not a Claude session file.".into());
    }
    if !canon_file.starts_with(&canon_root)
        || canon_file.parent().and_then(|p| p.parent()) != Some(canon_root.as_path())
    {
        return Err("Refused: session file is outside the Claude projects folder.".into());
    }
    std::fs::remove_file(&canon_file).map_err(|e| format!("Couldn't delete this chat's file: {e}."))
}

/// Marks matching Claude Desktop `local_*.json` session metadata files as archived or active
/// with a `.bak` backup and atomic `.tmp` + rename write. Returns `Ok(true)` if any matching
/// file existed and was updated, or `Ok(false)` for CLI-only sessions with no metadata file.
pub fn set_session_archived(
    session_dirs: &[PathBuf],
    session_id: &str,
    archived: bool,
) -> Result<bool, String> {
    let mut files = Vec::new();
    for dir in session_dirs {
        collect_session_meta_files(dir, 0, &mut files);
    }
    let mut updated = false;
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(mut val) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let matches = val["cliSessionId"].as_str() == Some(session_id)
            || val["priorCliSessionIds"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|x| x.as_str() == Some(session_id)));
        if !matches {
            continue;
        }
        if val["isArchived"].as_bool() == Some(archived) {
            updated = true;
            continue;
        }
        let Some(obj) = val.as_object_mut() else {
            continue;
        };
        obj.insert("isArchived".into(), Value::Bool(archived));
        let out = serde_json::to_vec_pretty(&val).map_err(|e| e.to_string())?;
        // Keep the initial pre-hub backup intact across later archive/unarchive toggles.
        let bak = path.with_extension("json.bak");
        if !bak.exists() {
            std::fs::write(&bak, &bytes)
                .map_err(|e| format!("Couldn't back up Claude metadata: {e}."))?;
        }
        crate::store::io::write_atomic_verified(&path, &out)
            .map_err(|e| format!("Couldn't update Claude Desktop metadata: {e}"))?;
        updated = true;
    }
    Ok(updated)
}

fn collect_session_meta_files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() {
            collect_session_meta_files(&path, depth + 1, out);
        } else if ft.is_file()
            && let Some(name) = path.file_name().and_then(|n| n.to_str())
            && name.starts_with("local_")
            && name.ends_with(".json")
        {
            out.push(path);
        }
    }
}

fn millis(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn read_entry(path: &Path, len: u64, mtime: SystemTime) -> std::io::Result<Entry> {
    let mut file = File::open(path)?;
    let mut entry = Entry {
        updated_ms: millis(mtime),
        ..Entry::default()
    };
    read_head(&mut file, &mut entry)?;
    entry.title = read_tail_title(&mut file, len)?;
    Ok(entry)
}

/// Reads lines from the start until both the first `cwd` and the first real user prompt
/// are known, or `HEAD_CAP` bytes have been read. A line cut by the cap fails to parse and
/// is ignored.
fn read_head(file: &mut File, entry: &mut Entry) -> std::io::Result<()> {
    file.seek(SeekFrom::Start(0))?;
    let mut reader = BufReader::new(Read::by_ref(file).take(HEAD_CAP));
    let mut buf = Vec::new();
    loop {
        match read_line_capped(&mut reader, &mut buf, LINE_CAP)? {
            LineRead::End => break,
            LineRead::TooLong => continue,
            LineRead::Line => {}
        }
        let Ok(line) = serde_json::from_slice::<Line>(&buf) else {
            continue;
        };
        if entry.cwd.is_none() {
            entry.cwd = line.cwd.clone().filter(|c| !c.is_empty());
        }
        if entry.prompt.is_none() {
            // A message of only files has nothing left once the file list is cut: no prompt then.
            entry.prompt = prompt_text(&line)
                .map(|t| {
                    shorten(
                        super::composer::strip_attachment_list(
                            super::handoff::strip_seeded_prompt(&t),
                        ),
                        TITLE_CHARS,
                    )
                })
                .filter(|t| !t.is_empty());
        }
        if entry.cwd.is_some() && entry.prompt.is_some() {
            break;
        }
    }
    Ok(())
}

enum LineRead {
    Line,
    TooLong,
    End,
}

/// Reads one line into `buf` (cleared first). A line longer than `cap` is consumed without
/// being kept and reported as `TooLong`, so memory stays bounded whatever the file holds.
fn read_line_capped<R: BufRead>(
    r: &mut R,
    buf: &mut Vec<u8>,
    cap: usize,
) -> std::io::Result<LineRead> {
    buf.clear();
    let mut too_long = false;
    let mut any = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            break;
        }
        any = true;
        let (take, done) = match chunk.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (chunk.len(), false),
        };
        if !too_long {
            if buf.len() + take > cap {
                too_long = true;
                buf.clear();
                buf.shrink_to(cap);
            } else {
                buf.extend_from_slice(&chunk[..take]);
            }
        }
        r.consume(take);
        if done {
            break;
        }
    }
    Ok(match (any, too_long) {
        (false, _) => LineRead::End,
        (true, true) => LineRead::TooLong,
        (true, false) => LineRead::Line,
    })
}

/// The newest custom title in the last `TAIL_BYTES`, else the newest AI title.
fn read_tail_title(file: &mut File, len: u64) -> std::io::Result<Option<String>> {
    // Start one byte early: if that byte is the end of a line, the first "partial" line
    // dropped below is empty and no whole line is lost.
    let start = len.saturating_sub(TAIL_BYTES + 1);
    file.seek(SeekFrom::Start(start))?;
    let mut buf = Vec::with_capacity((len - start) as usize);
    file.take(TAIL_BYTES + 1).read_to_end(&mut buf)?;
    let mut lines = buf.split(|b| *b == b'\n');
    if start > 0 {
        lines.next(); // partial line
    }
    let (mut custom, mut ai) = (None, None);
    for raw in lines {
        let is_custom = contains(raw, b"\"custom-title\"");
        if !is_custom && !contains(raw, b"\"ai-title\"") {
            continue;
        }
        let Ok(line) = serde_json::from_slice::<Line>(raw) else {
            continue;
        };
        let clean = |t: Option<String>| t.map(|t| t.trim().to_string()).filter(|t| !t.is_empty());
        match line.kind.as_deref() {
            Some("custom-title") => custom = clean(line.custom_title).or(custom),
            Some("ai-title") => ai = clean(line.ai_title).or(ai),
            _ => {}
        }
    }
    Ok(custom.or(ai).map(|t| shorten(&t, 120)))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// Text of a real user prompt: not meta, not a subagent line, not a tool result, not the
/// CLI's interrupt marker, and not a command or system wrapper (`WRAPPERS`).
fn prompt_text(line: &Line) -> Option<String> {
    if line.kind.as_deref() != Some("user")
        || line.is_meta
        || line.is_sidechain
        || line.is_compact_summary
        || line.interrupted_by_cancel
    {
        return None;
    }
    typed(&user_text(line.message.as_ref()?)?)
}

/// `text` when a person typed it, trimmed; `None` for the CLI's own wrappers and markers.
fn typed(text: &str) -> Option<String> {
    let trimmed = text.trim();
    // Fallback for transcripts (local-model runs) that lack the isCompactSummary flag.
    let wrapper = WRAPPERS.iter().any(|w| trimmed.starts_with(w))
        || trimmed.starts_with("This session is being continued from a previous conversation")
        || INTERRUPT_MARKERS.contains(&trimmed);
    (!trimmed.is_empty() && !wrapper).then(|| trimmed.to_string())
}

/// A message sent into a running reply (T-110). Claude Code saves one it read mid-turn only as a
/// `queued_command` attachment, never as a user line (seen in 2.1.358), so without this it left
/// the chat once the history was loaded (T-216). Called by `read_transcript_inner`.
fn steered_text(line: &Line) -> Option<String> {
    if line.kind.as_deref() != Some("attachment") || line.is_meta || line.is_sidechain {
        return None;
    }
    let a = line.attachment.as_ref()?;
    // The CLI queues its own notices too (`task-notification`), and `origin` marks what no person
    // typed.
    let by_person = a["origin"].is_null() || a["origin"]["kind"] == "human";
    if a["type"] != "queued_command" || a["commandMode"] != "prompt" || !by_person {
        return None;
    }
    typed(&content_text(a.get("prompt")?)?)
}

/// A user message's typed text; `None` when it carries a tool result.
fn user_text(message: &Value) -> Option<String> {
    content_text(message.get("content")?)
}

fn content_text(content: &Value) -> Option<String> {
    match content {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            if parts
                .iter()
                .any(|p| p.get("type") == Some(&"tool_result".into()))
            {
                return None;
            }
            let text: Vec<&str> = parts
                .iter()
                .filter(|p| p.get("type") == Some(&"text".into()))
                .filter_map(|p| p.get("text")?.as_str())
                .collect();
            (!text.is_empty()).then(|| text.join("\n"))
        }
        _ => None,
    }
}

/// One line, whitespace collapsed, cut to `max` characters with an ellipsis.
pub fn shorten(text: &str, max: usize) -> String {
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let max = max.max(1);
    if flat.chars().count() <= max {
        return flat;
    }
    let cut: String = flat.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Reads a whole session file for the chat view: user prompts, assistant text, and tool
/// step names, newest `TRANSCRIPT_KEEP` kept. Lines that aren't user or assistant turns are
/// skipped before parsing. Returns (messages, truncated).
pub fn read_transcript(path: &Path) -> std::io::Result<(Vec<Message>, bool)> {
    let (messages, truncated, _) = read_transcript_with_model(path)?;
    Ok((messages, truncated))
}

/// Like `read_transcript`, also returning the last `message.model` seen in assistant turns.
/// Called by `runs::switch_chat_model` (T-046).
pub fn read_transcript_with_model(
    path: &Path,
) -> std::io::Result<(Vec<Message>, bool, Option<String>)> {
    read_transcript_inner(path, Some(Window::new(None, TRANSCRIPT_KEEP)))
        .map(|(messages, hidden, model)| (messages, hidden > 0, model))
}

/// Which messages a reader keeps: at most `keep`, unless that would leave out more than
/// `max_hidden` of the oldest (T-185).
#[derive(Debug, Clone, Copy)]
pub struct Window {
    keep: usize,
    max_hidden: usize,
}

impl Window {
    /// With `from`, everything from that message on, so what the view already shows never drops
    /// off as new replies arrive; without it, the newest `keep`. A reader still holds one message
    /// back while it reads, for text that joins the one before.
    pub fn new(from: Option<usize>, keep: usize) -> Self {
        match from {
            Some(max_hidden) => Self {
                keep: 1,
                max_hidden,
            },
            None => Self {
                keep,
                max_hidden: usize::MAX,
            },
        }
    }

    /// Whether the oldest held message is to be left out.
    pub fn drops(&self, held: usize, hidden: usize) -> bool {
        held > self.keep && hidden < self.max_hidden
    }
}

/// The messages from index `from` (the newest `TRANSCRIPT_KEEP` without one), and how many older
/// ones were left out, for the chat view (T-185). Called by `ChatsState::transcript_from`.
pub fn read_transcript_from(
    path: &Path,
    from: Option<usize>,
) -> std::io::Result<(Vec<Message>, usize, Option<String>)> {
    read_transcript_inner(path, Some(Window::new(from, TRANSCRIPT_KEEP)))
}

/// Reads every message in a session file without `TRANSCRIPT_KEEP` truncation, plus the last
/// `message.model`. Called when stitching segments or computing switch handoffs (T-046).
pub fn read_transcript_full(path: &Path) -> std::io::Result<(Vec<Message>, Option<String>)> {
    let (messages, _, model) = read_transcript_inner(path, None)?;
    Ok((messages, model))
}

fn read_transcript_inner(
    path: &Path,
    keep: Option<Window>,
) -> std::io::Result<(Vec<Message>, usize, Option<String>)> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut out: VecDeque<Message> = VecDeque::new();
    let mut hidden = 0;
    let mut last_model: Option<String> = None;
    let mut last_time: Option<u64> = None;
    let mut buf = Vec::new();
    let mut push = |out: &mut VecDeque<Message>, msg: Message| {
        // Claude Code logs each assistant content block as its own line: join the text.
        if let (Some(last), Role::Assistant) = (out.back_mut(), msg.role)
            && last.role == Role::Assistant
        {
            last.text.push_str("\n\n");
            last.text.push_str(&msg.text);
            return;
        }
        out.push_back(msg);
        if let Some(window) = keep
            && window.drops(out.len(), hidden)
        {
            out.pop_front();
            hidden += 1;
        }
    };
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        // Its position is where Claude read it. It isn't counted, as threads saved before didn't
        // see it, and its time (when it was sent) isn't used to time a thought.
        if contains(&buf, b"\"queued_command\"") {
            let line = serde_json::from_slice::<Line>(&buf).ok();
            if let Some(text) = line.as_ref().and_then(steered_text) {
                let mut m = Message::new(Role::User, text);
                m.at_ms = line_time(&buf);
                m.uncounted = true;
                push(&mut out, m);
                continue;
            }
        }
        let is_user = contains(&buf, b"\"type\":\"user\"");
        if !is_user && !contains(&buf, b"\"type\":\"assistant\"") {
            continue;
        }
        // When the line before this one was written: a thinking block's line lands once it
        // ends, so the gap is how long the model thought (T-062).
        let now = line_time(&buf);
        let since = last_time;
        last_time = now.or(last_time);
        // Tool results are often huge and only a failed command's is shown (T-207): skip the
        // others before parsing.
        let is_result = is_user && contains(&buf, b"\"tool_result\"");
        if is_result && !contains(&buf, b"\"is_error\":true") {
            continue;
        }
        let Ok(line) = serde_json::from_slice::<Line>(&buf) else {
            continue;
        };
        if line.is_sidechain || line.is_meta {
            continue;
        }
        match line.kind.as_deref() {
            Some("user") if is_result => {
                let parts = line.message.as_ref().and_then(|m| m["content"].as_array());
                for part in parts.into_iter().flatten() {
                    if let Some(id) = part["tool_use_id"].as_str()
                        && let Some(error) = crate::providers::claude_cli::command_failure(part)
                        && let Some(step) = out
                            .iter_mut()
                            .rev()
                            .find(|m| m.call_id.as_deref() == Some(id))
                    {
                        step.failed = Some(error);
                    }
                }
            }
            Some("user") => {
                if let Some(text) = prompt_text(&line) {
                    let mut m = Message::new(Role::User, text);
                    m.at_ms = now;
                    push(&mut out, m);
                }
            }
            Some("assistant") => {
                if let Some(m) = line
                    .message
                    .as_ref()
                    .and_then(|m| m.get("model"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    // `<synthetic>` marks Claude Code's own placeholder replies (such as "No
                    // response requested." after a stopped turn), not the chat's model (T-111).
                    .filter(|s| !s.is_empty() && *s != "<synthetic>")
                {
                    last_model = Some(m.to_string());
                }
                let Some(Value::Array(parts)) =
                    line.message.as_ref().and_then(|m| m.get("content"))
                else {
                    continue;
                };
                for part in parts {
                    match part.get("type").and_then(Value::as_str) {
                        Some("text") => {
                            if let Some(t) = part.get("text").and_then(Value::as_str)
                                && !t.trim().is_empty()
                            {
                                push(&mut out, Message::new(Role::Assistant, t.trim()));
                            }
                        }
                        Some("tool_use") => {
                            let name = part.get("name").and_then(Value::as_str).unwrap_or("tool");
                            let detail = part
                                .get("input")
                                .map(crate::providers::tool_detail)
                                .unwrap_or_default();
                            let mut m = Message::tool(name, detail);
                            m.summary = part.get("input").and_then(crate::providers::step_summary);
                            m.call_id = part.get("id").and_then(Value::as_str).map(str::to_string);
                            push(&mut out, m);
                        }
                        // Empty unless Claude Code ran with thinking summaries on.
                        Some("thinking") => {
                            if let Some(t) = part.get("thinking").and_then(Value::as_str)
                                && !t.trim().is_empty()
                            {
                                let mut m = Message::new(Role::Thinking, t.trim());
                                m.thought_seconds = now
                                    .zip(since)
                                    .map(|(a, b)| a.saturating_sub(b).div_ceil(1000));
                                push(&mut out, m);
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok((out.into(), hidden, last_model))
}

/// How much of a file's end `last_in_lines` reads before it reads the whole file.
const LAST_TAIL: u64 = 512 * 1024;

/// The thinking level the chat's last reply ran at (T-215). A resumed session doesn't keep it, so
/// each new reply has to be given it again. Called by `ChatsState::effort_of`.
pub fn last_effort(path: &Path) -> Option<Effort> {
    last_in_lines(path, |raw| {
        if !contains(raw, b"\"type\":\"assistant\"") || !contains(raw, b"\"effort\"") {
            return None;
        }
        let line = serde_json::from_slice::<Line>(raw).ok()?;
        if line.kind.as_deref() != Some("assistant") || line.is_sidechain {
            return None;
        }
        Effort::from_word(line.effort.as_ref()?.as_str()?)
    })
}

/// Whether any model has replied in this session, Claude Code's own `<synthetic>` lines aside.
/// Called by `ChatsState::picked_model`.
pub fn has_reply(path: &Path) -> bool {
    last_in_lines(path, |raw| {
        if !contains(raw, b"\"type\":\"assistant\"") {
            return None;
        }
        let line = serde_json::from_slice::<Line>(raw).ok()?;
        let model = line.message.as_ref()?["model"].as_str()?.trim();
        let real = line.kind.as_deref() == Some("assistant")
            && !line.is_sidechain
            && !matches!(model, "" | "<synthetic>");
        real.then_some(())
    })
    .is_some()
}

/// The last line `pick` takes something from: looked for in the file's end first, as sessions grow
/// to many megabytes. Also used by `codex::last_effort`.
pub fn last_in_lines<T>(path: &Path, pick: impl Fn(&[u8]) -> Option<T>) -> Option<T> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let tail = len.saturating_sub(LAST_TAIL);
    let mut starts = vec![tail];
    if tail > 0 {
        starts.push(0);
    }
    for start in starts {
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut reader = BufReader::new(&mut file);
        let mut buf = Vec::new();
        if start > 0 {
            reader.read_until(b'\n', &mut buf).ok()?; // partial line
        }
        let mut last = None;
        loop {
            buf.clear();
            if reader.read_until(b'\n', &mut buf).ok()? == 0 {
                break;
            }
            last = pick(&buf).or(last);
        }
        if last.is_some() {
            return last;
        }
    }
    None
}

/// The line's `timestamp` in Unix milliseconds, found without parsing the whole line.
fn line_time(buf: &[u8]) -> Option<u64> {
    const KEY: &[u8] = b"\"timestamp\":\"";
    let start = buf.windows(KEY.len()).position(|w| w == KEY)? + KEY.len();
    let len = buf[start..].iter().position(|&b| b == b'"')?;
    super::antigravity::parse_time(std::str::from_utf8(&buf[start..start + len]).ok()?)
}

/// Last assistant turn's token usage read from a Claude Code JSONL file (T-046).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionUsage {
    pub input_tokens: u64,
    pub cache_creation_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
}

impl SessionUsage {
    /// Total tokens in the model's context window on that turn.
    pub fn total_context(self) -> u64 {
        self.input_tokens + self.cache_creation_tokens + self.cache_read_tokens + self.output_tokens
    }
}

fn parse_assistant_usage(raw: &[u8]) -> Option<SessionUsage> {
    if !contains(raw, b"\"type\":\"assistant\"") {
        return None;
    }
    let line: Line = serde_json::from_slice(raw).ok()?;
    if line.is_meta || line.is_sidechain || line.kind.as_deref() != Some("assistant") {
        return None;
    }
    let u = line.message.as_ref()?.get("usage")?;
    let usage = SessionUsage {
        input_tokens: u["input_tokens"].as_u64().unwrap_or(0),
        cache_creation_tokens: u["cache_creation_input_tokens"].as_u64().unwrap_or(0),
        cache_read_tokens: u["cache_read_input_tokens"].as_u64().unwrap_or(0),
        output_tokens: u["output_tokens"].as_u64().unwrap_or(0),
    };
    (usage.total_context() > 0).then_some(usage)
}

/// Reads the last non-sidechain assistant turn's token usage from a Claude Code session JSONL
/// (tail 256 KB first, falling back to a scan of the last 4 MB that skips lines over 1 MB).
pub fn read_last_turn_usage(path: &Path) -> Option<SessionUsage> {
    const USAGE_TAIL_BYTES: u64 = 256 * 1024;
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(USAGE_TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    Read::by_ref(&mut file)
        .take(USAGE_TAIL_BYTES)
        .read_to_end(&mut buf)
        .ok()?;
    let mut lines = buf.split(|b| *b == b'\n');
    if start > 0 {
        lines.next();
    }
    let mut last = None;
    for raw in lines {
        if let Some(u) = parse_assistant_usage(raw) {
            last = Some(u);
        }
    }
    if last.is_some() || start == 0 {
        return last;
    }

    // Fallback: scan only the last 4 MB, skipping any line over 1 MB (huge tool results).
    const SCAN_BYTES: u64 = 4 * 1024 * 1024;
    const MAX_LINE: u64 = 1024 * 1024;
    let scan_start = len.saturating_sub(SCAN_BYTES);
    file.seek(SeekFrom::Start(scan_start)).ok()?;
    let mut reader = BufReader::new(file);
    let mut line_buf = Vec::new();
    if scan_start > 0 {
        // Drop the partial first line.
        let _ = reader.read_until(b'\n', &mut line_buf);
        line_buf.clear();
    }
    loop {
        line_buf.clear();
        let Ok(n) = Read::by_ref(&mut reader)
            .take(MAX_LINE)
            .read_until(b'\n', &mut line_buf)
        else {
            break;
        };
        if n == 0 {
            break;
        }
        if line_buf.last() != Some(&b'\n') && n as u64 >= MAX_LINE {
            // Over-long line: discard the rest of it without buffering.
            loop {
                let Ok(buf) = reader.fill_buf() else {
                    return last;
                };
                if buf.is_empty() {
                    return last;
                }
                match buf.iter().position(|b| *b == b'\n') {
                    Some(i) => {
                        reader.consume(i + 1);
                        break;
                    }
                    None => {
                        let l = buf.len();
                        reader.consume(l);
                    }
                }
            }
            continue;
        }
        if let Some(u) = parse_assistant_usage(&line_buf) {
            last = Some(u);
        }
    }
    last
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_last_turn_usage_prefers_last_non_sidechain_assistant() {
        let dir = std::env::temp_dir().join(format!(
            "hub-claude-usage-{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess.jsonl");
        let content = concat!(
            r#"{"type":"user","message":{"role":"user","content":"hi"}}"#,
            "\n",
            r#"{"type":"assistant","message":{"role":"assistant","usage":{"input_tokens":100,"cache_creation_input_tokens":50,"cache_read_input_tokens":200,"output_tokens":30}}}"#,
            "\n",
            r#"{"type":"assistant","message":{"role":"assistant","usage":{"input_tokens":120,"cache_creation_input_tokens":10,"cache_read_input_tokens":500,"output_tokens":40}}}"#,
            "\n",
            r#"{"type":"assistant","isSidechain":true,"message":{"role":"assistant","usage":{"input_tokens":999,"output_tokens":999}}}"#,
            "\n"
        );
        std::fs::write(&file, content).unwrap();
        let u = read_last_turn_usage(&file).unwrap();
        assert_eq!(
            u,
            SessionUsage {
                input_tokens: 120,
                cache_creation_tokens: 10,
                cache_read_tokens: 500,
                output_tokens: 40,
            }
        );
        assert_eq!(u.total_context(), 670);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T-127: the line the CLI writes when the hub interrupts a turn is not a typed prompt.
    #[test]
    fn the_interrupt_marker_is_not_a_prompt() {
        let dir = std::env::temp_dir().join(format!(
            "hub-claude-interrupt-{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("sess.jsonl");
        let content = concat!(
            r#"{"type":"user","message":{"role":"user","content":"write a story"}}"#,
            "\n",
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Once"}]}}"#,
            "\n",
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},"rowSource":"harness","interruptedByCancel":true}"#,
            "\n",
            // Claude Code 2.1.334 writes the marker without the flag.
            r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]},"rowSource":"harness"}"#,
            "\n",
            r#"{"type":"user","message":{"role":"user","content":"[Request interrupted by user for tool use]"}}"#,
            "\n",
            r#"{"type":"user","message":{"role":"user","content":"is it done?"}}"#,
            "\n"
        );
        std::fs::write(&file, content).unwrap();
        let (messages, _) = read_transcript(&file).unwrap();
        let users: Vec<&str> = messages
            .iter()
            .filter(|m| m.role == Role::User)
            .map(|m| m.text.as_str())
            .collect();
        assert_eq!(users, ["write a story", "is it done?"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
