//! Hub-side thread records linking model switches into one sidebar chat (T-046).
//! Persisted atomically in `<app data>/chat-threads.json`, following `chats/backends.rs`.
//! Stores ids, titles, folders, segment boundaries and handoff summaries only — never secrets.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::model::{ChatSummary, Tool};
use super::runs::Engine;
use crate::providers::Effort;
use crate::store::model::SwitchCarry;

/// One conversation thread across one or more model segments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    pub segments: Vec<Segment>,
    pub handoff: Option<HandoffRecord>,
}

/// One model's run segment inside a `Thread`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub tool: Tool,
    pub chat_id: String,
    pub model: String,
    pub model_label: String,
    pub source: Option<String>,
    pub engine: Option<Engine>,
    pub effort: Option<Effort>,
    pub carry: Option<SwitchCarry>,
    pub handoff_text: Option<String>,
    pub handoff_tokens: Option<u64>,
    pub is_switch_back: bool,
    /// True when this segment was started via "Reset with handoff" (`reset_context: true`),
    /// starting a fresh context and subagent token budget from this point forward (T-130).
    #[serde(default)]
    pub is_reset: bool,
    pub started_ms: u64,
    pub start_index: usize,
    pub left_at_count: Option<usize>,
}

/// Latest background handoff summary cached on a `Thread`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffRecord {
    pub text: String,
    pub covers_count: usize,
    pub covers_chars: usize,
    pub tokens_est: u64,
    pub updated_ms: u64,
    pub writer: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadsFile {
    #[serde(default)]
    threads: Vec<Thread>,
}

/// Thread-safe persistent store of switched chat threads in `<data_dir>/chat-threads.json`.
pub struct ThreadStore {
    path: PathBuf,
    threads: Mutex<Vec<Thread>>,
    counter: AtomicU64,
    /// Set when the file existed but could not be read: saves refuse so it is never overwritten.
    read_only: AtomicBool,
}

impl ThreadStore {
    /// Loads `chat-threads.json`; missing starts empty, corrupt moves aside to a timestamped
    /// `.bad`, and an unreadable file (after a few retries) makes the store read-only so a later
    /// save cannot overwrite it. Called by `ChatsState::new`.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("chat-threads.json");
        let mut read_only = false;
        let mut attempt = 0;
        let threads = loop {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    break serde_json::from_slice::<ThreadsFile>(&bytes)
                        .map(|f| f.threads)
                        .unwrap_or_else(|e| {
                            eprintln!(
                                "central-hub: chat-threads.json is unreadable ({e}); kept as .bad"
                            );
                            let ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0);
                            // If the corrupt file can't be moved aside, never overwrite it.
                            if std::fs::rename(&path, path.with_extension(format!("{ms}.json.bad")))
                                .is_err()
                            {
                                read_only = true;
                            }
                            Vec::new()
                        });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break Vec::new(),
                Err(e) => {
                    attempt += 1;
                    if attempt >= 4 {
                        eprintln!(
                            "central-hub: chat-threads.json can't be read ({e}); thread saves are disabled this session"
                        );
                        read_only = true;
                        break Vec::new();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
        };
        Self {
            path,
            threads: Mutex::new(threads),
            counter: AtomicU64::new(0),
            read_only: AtomicBool::new(read_only),
        }
    }

    /// Returns a snapshot of all stored threads.
    pub fn all(&self) -> Vec<Thread> {
        self.lock().clone()
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only.load(Ordering::SeqCst)
    }

    /// Looks up a thread by its own id.
    pub fn get(&self, thread_id: &str) -> Option<Thread> {
        self.lock().iter().find(|t| t.id == thread_id).cloned()
    }

    /// Finds the thread owning `(tool, chat_id)`, preferring a thread whose active (last)
    /// segment matches first.
    pub fn find_by_chat(&self, tool: Tool, chat_id: &str) -> Option<Thread> {
        let guard = self.lock();
        find_thread_index(&guard, tool, chat_id).map(|idx| guard[idx].clone())
    }

    /// Returns all unique `(tool, chat_id)` pairs belonging to the thread containing
    /// `(tool, chat_id)`, or just `[(tool, chat_id)]` if the chat is unthreaded.
    pub fn thread_segments(&self, tool: Tool, chat_id: &str) -> Vec<(Tool, String)> {
        let Some(thread) = self.find_by_chat(tool, chat_id) else {
            return vec![(tool, chat_id.to_string())];
        };
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for seg in thread.segments {
            if seen.insert((seg.tool, seg.chat_id.clone())) {
                out.push((seg.tool, seg.chat_id));
            }
        }
        out
    }

    /// Removes the thread owning `(tool, chat_id)` when its chat(s) are deleted (T-050).
    pub fn remove_thread_for(&self, tool: Tool, chat_id: &str) -> Result<bool, String> {
        let mut guard = self.lock();
        let Some(idx) = find_thread_index(&guard, tool, chat_id) else {
            return Ok(false);
        };
        let mut next = guard.clone();
        next.remove(idx);
        self.save_vec(&next)?;
        *guard = next;
        Ok(true)
    }

    /// Lazily creates a `Thread` on first switch or first background handoff save if `(summary.tool,
    /// summary.id)` is not yet in one, returning the thread.
    pub fn ensure_thread(&self, summary: &ChatSummary, initial: Segment) -> Result<Thread, String> {
        let mut guard = self.lock();
        if let Some(idx) = find_thread_index(&guard, summary.tool, &summary.id) {
            return Ok(guard[idx].clone());
        }
        let thread = Thread {
            id: self.new_id(),
            title: summary.title.clone(),
            folder: summary.folder.clone(),
            segments: vec![initial],
            handoff: None,
        };
        let mut next = guard.clone();
        next.push(thread.clone());
        self.save_vec(&next)?;
        *guard = next;
        Ok(thread)
    }

    /// Marks the active segment's `left_at_count` and appends `next_segment` atomically.
    /// Called by `runs::switch_chat_model` / `launch` once the target run is confirmed started.
    pub fn commit_switch(
        &self,
        thread_id: &str,
        left_at_count: usize,
        next_segment: Segment,
    ) -> Result<Thread, String> {
        let mut guard = self.lock();
        let mut next = guard.clone();
        let pos = next
            .iter()
            .position(|t| t.id == thread_id)
            .ok_or("This chat thread could not be found.")?;
        if let Some(last) = next[pos].segments.last_mut() {
            last.left_at_count = Some(left_at_count);
        }
        next[pos].segments.push(next_segment);
        let updated = next[pos].clone();
        self.save_vec(&next)?;
        *guard = next;
        Ok(updated)
    }

    /// Reverts the most recent `commit_switch` if launching the target run fails. Only pops the
    /// last segment when its `started_ms` is `committed_started_ms`, so a segment added by
    /// someone else is never removed. Called by `runs::switch_chat_model`.
    pub fn rollback_last_switch(
        &self,
        thread_id: &str,
        committed_started_ms: u64,
        prev_left_at: Option<usize>,
    ) -> Result<(), String> {
        let mut guard = self.lock();
        let mut next = guard.clone();
        if let Some(pos) = next.iter().position(|t| t.id == thread_id)
            && next[pos].segments.len() > 1
            && next[pos]
                .segments
                .last()
                .is_some_and(|s| s.started_ms == committed_started_ms)
        {
            next[pos].segments.pop();
            if let Some(last) = next[pos].segments.last_mut() {
                last.left_at_count = prev_left_at;
            }
            self.save_vec(&next)?;
            *guard = next;
        }
        Ok(())
    }

    /// Saves a freshly computed `HandoffRecord`, lazily creating the thread if needed.
    /// Ignores stale writes whose `covers_chars` is behind an already saved record unless `force`.
    pub fn save_handoff(
        &self,
        summary: &ChatSummary,
        initial: Segment,
        record: HandoffRecord,
        force: bool,
    ) -> Result<Thread, String> {
        let mut guard = self.lock();
        let mut next = guard.clone();
        let pos = match find_thread_index(&next, summary.tool, &summary.id) {
            Some(i) => i,
            None => {
                next.push(Thread {
                    id: self.new_id(),
                    title: summary.title.clone(),
                    folder: summary.folder.clone(),
                    segments: vec![initial],
                    handoff: None,
                });
                next.len() - 1
            }
        };
        if !force
            && let Some(prev) = &next[pos].handoff
            && prev.covers_chars > record.covers_chars
        {
            return Ok(next[pos].clone());
        }
        next[pos].handoff = Some(record);
        let updated = next[pos].clone();
        self.save_vec(&next)?;
        *guard = next;
        Ok(updated)
    }

    /// Folds scanned sidebar chats so multi-segment threads show only their active segment.
    /// Called by `ChatsState::list` before `build_index`.
    pub fn fold_summaries(&self, chats: Vec<ChatSummary>) -> Vec<ChatSummary> {
        let guard = self.lock();
        if guard.is_empty() {
            return chats;
        }
        fold_threads(chats, &guard)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Thread>> {
        self.threads.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn new_id(&self) -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let n = self.counter.fetch_add(1, Ordering::SeqCst);
        format!("thr-{nanos:x}{:x}{n:x}", std::process::id())
    }

    /// Atomic `.tmp` (synced) + rename write with a 200ms Windows retry (same pattern as
    /// `backends.rs`); refuses when the existing file could not be read at load.
    fn save_vec(&self, threads: &[Thread]) -> Result<(), String> {
        if self.read_only.load(Ordering::SeqCst) {
            return Err("The saved chat threads couldn't be read, so changes aren't saved. Restart the app.".into());
        }
        let file = ThreadsFile {
            threads: threads.to_vec(),
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
        let save = || -> Result<(), String> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let tmp = self.path.with_extension("json.tmp");
            {
                use std::io::Write;
                let mut f = std::fs::File::create(&tmp).map_err(|e| e.to_string())?;
                f.write_all(&bytes).map_err(|e| e.to_string())?;
                f.sync_all().map_err(|e| e.to_string())?;
            }
            std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
        };
        save().or_else(|_| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            save()
        })
    }
}

fn find_thread_index(threads: &[Thread], tool: Tool, chat_id: &str) -> Option<usize> {
    threads
        .iter()
        .position(|t| {
            t.segments
                .last()
                .is_some_and(|s| s.tool == tool && s.chat_id == chat_id)
        })
        .or_else(|| {
            threads.iter().position(|t| {
                t.segments
                    .iter()
                    .any(|s| s.tool == tool && s.chat_id == chat_id)
            })
        })
}

/// Folds `chats` against `threads` so each thread appears once in the sidebar, under its
/// active (last) segment with the thread's title, folder (if missing), `thread` id,
/// `group_tool` (the first segment's sidebar tool) and newest `updated_ms` across its segments.
/// Pure helper so folding is directly testable.
pub fn fold_threads(chats: Vec<ChatSummary>, threads: &[Thread]) -> Vec<ChatSummary> {
    if threads.is_empty() {
        return chats;
    }

    let present: HashSet<(Tool, &str)> = chats.iter().map(|c| (c.tool, c.id.as_str())).collect();

    // Map each segment `(tool, chat_id)` to its thread index.
    let mut seg_to_thread: HashMap<(Tool, &str), usize> = HashMap::new();
    let mut keep_key: Vec<Option<(Tool, &str)>> = Vec::with_capacity(threads.len());
    let mut max_updated: Vec<u64> = vec![0; threads.len()];

    for (idx, t) in threads.iter().enumerate() {
        for seg in &t.segments {
            seg_to_thread.insert((seg.tool, seg.chat_id.as_str()), idx);
        }
        // Prefer the active (last) segment; fall back to the newest present segment only if
        // the active segment is not yet in `chats` (e.g. mid-flush after Started).
        let active = t
            .segments
            .last()
            .filter(|s| present.contains(&(s.tool, s.chat_id.as_str())))
            .or_else(|| {
                t.segments
                    .iter()
                    .rev()
                    .find(|s| present.contains(&(s.tool, s.chat_id.as_str())))
            });
        keep_key.push(active.map(|s| (s.tool, s.chat_id.as_str())));
    }

    for c in &chats {
        if let Some(&idx) = seg_to_thread.get(&(c.tool, c.id.as_str())) {
            max_updated[idx] = max_updated[idx].max(c.updated_ms);
        }
    }

    let mut seen_threads = HashSet::new();
    let mut out = Vec::with_capacity(chats.len());
    for mut c in chats {
        let Some(&idx) = seg_to_thread.get(&(c.tool, c.id.as_str())) else {
            out.push(c);
            continue;
        };
        let Some(keep) = keep_key[idx] else {
            continue;
        };
        if (c.tool, c.id.as_str()) != keep || !seen_threads.insert(idx) {
            continue;
        }
        let t = &threads[idx];
        c.thread = Some(t.id.clone());
        // Keep the thread under the tool it started in, not the active model's tool.
        // Local/API chats started via Claude Code belong under Hub (T-058).
        c.group_tool = t
            .segments
            .first()
            .map(|s| {
                if s.source.is_some() {
                    Tool::Hub
                } else {
                    s.tool
                }
            })
            .filter(|&first| first != c.tool);
        // Single-segment threads (made lazily by a background handoff save) keep the live title
        // so later renames show.
        if t.segments.len() > 1 {
            c.title = t.title.clone();
        }
        if c.folder.is_none() {
            c.folder = t.folder.clone();
        }
        c.updated_ms = max_updated[idx];
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(tool: Tool, chat_id: &str, model: &str, start_index: usize) -> Segment {
        Segment {
            tool,
            chat_id: chat_id.into(),
            model: model.into(),
            model_label: model.into(),
            source: None,
            engine: None,
            effort: None,
            carry: None,
            handoff_text: None,
            handoff_tokens: None,
            is_switch_back: false,
            is_reset: false,
            started_ms: 100,
            start_index,
            left_at_count: None,
        }
    }

    fn summary(tool: Tool, id: &str, title: &str, folder: Option<&str>, ms: u64) -> ChatSummary {
        ChatSummary {
            tool,
            id: id.into(),
            title: title.into(),
            folder: folder.map(str::to_string),
            updated_ms: ms,
            thread: None,
            group_tool: None,
        }
    }

    #[test]
    fn round_trip_ensure_commit_and_handoff() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThreadStore::load(dir.path());
        assert!(store.all().is_empty());

        let s0 = summary(Tool::ClaudeCode, "c1", "Fix bug", Some("C:\\App"), 1_000);
        let t = store
            .ensure_thread(&s0, seg(Tool::ClaudeCode, "c1", "opus", 0))
            .unwrap();
        // Calling ensure_thread again returns the same thread without duplicating.
        let t_again = store
            .ensure_thread(&s0, seg(Tool::ClaudeCode, "c1", "sonnet", 0))
            .unwrap();
        assert_eq!(t.id, t_again.id);
        assert_eq!(t_again.segments.len(), 1);

        let rec = HandoffRecord {
            text: "Goal: fix bug".into(),
            covers_count: 4,
            covers_chars: 9_000,
            tokens_est: 4,
            updated_ms: 1_500,
            writer: "Haiku".into(),
        };
        let with_ho = store
            .save_handoff(
                &s0,
                seg(Tool::ClaudeCode, "c1", "opus", 0),
                rec.clone(),
                false,
            )
            .unwrap();
        assert_eq!(with_ho.handoff.as_ref(), Some(&rec));

        let next_seg = Segment {
            carry: Some(SwitchCarry::Handoff),
            handoff_text: Some("seed".into()),
            handoff_tokens: Some(120),
            ..seg(Tool::Antigravity, "a1", "gemini-4-neon", 0)
        };
        let switched = store.commit_switch(&t.id, 6, next_seg).unwrap();
        assert_eq!(switched.segments[0].left_at_count, Some(6));
        assert_eq!(switched.segments.len(), 2);

        // Reload from disk and verify round-trip + no leftover .tmp.
        let reloaded = ThreadStore::load(dir.path());
        assert_eq!(reloaded.get(&t.id), Some(switched));
        assert_eq!(
            reloaded.find_by_chat(Tool::Antigravity, "a1").unwrap().id,
            t.id
        );
        assert_eq!(
            reloaded.find_by_chat(Tool::ClaudeCode, "c1").unwrap().id,
            t.id
        );
        assert!(!dir.path().join("chat-threads.json.tmp").exists());
    }

    #[test]
    fn corrupt_threads_file_is_quarantined_to_bad() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("chat-threads.json");
        std::fs::write(&path, b"{ not valid json").unwrap();
        let store = ThreadStore::load(dir.path());
        assert!(store.all().is_empty());
        let quarantined = std::fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".json.bad"));
        assert!(quarantined);
    }

    #[test]
    fn unreadable_threads_file_makes_store_read_only() {
        let dir = tempfile::tempdir().unwrap();
        // A directory at the file path cannot be read as a file (error is not NotFound).
        std::fs::create_dir(dir.path().join("chat-threads.json")).unwrap();
        let store = ThreadStore::load(dir.path());
        let s0 = summary(Tool::ClaudeCode, "c1", "Fix", None, 1);
        assert!(
            store
                .ensure_thread(&s0, seg(Tool::ClaudeCode, "c1", "opus", 0))
                .is_err()
        );
    }

    #[test]
    fn rollback_only_pops_the_committed_segment() {
        let dir = tempfile::tempdir().unwrap();
        let store = ThreadStore::load(dir.path());
        let s0 = summary(Tool::ClaudeCode, "c1", "Fix", None, 1);
        let t = store
            .ensure_thread(&s0, seg(Tool::ClaudeCode, "c1", "opus", 0))
            .unwrap();
        let next = Segment {
            started_ms: 777,
            ..seg(Tool::Antigravity, "a1", "gemini", 0)
        };
        store.commit_switch(&t.id, 3, next).unwrap();
        store.rollback_last_switch(&t.id, 999, None).unwrap();
        assert_eq!(store.get(&t.id).unwrap().segments.len(), 2);
        store.rollback_last_switch(&t.id, 777, None).unwrap();
        assert_eq!(store.get(&t.id).unwrap().segments.len(), 1);
    }

    #[test]
    fn fold_keeps_live_title_for_single_segment_threads() {
        let threads = vec![Thread {
            id: "thr-1".into(),
            title: "Stale".into(),
            folder: None,
            segments: vec![seg(Tool::ClaudeCode, "c1", "opus", 0)],
            handoff: None,
        }];
        let chats = vec![summary(Tool::ClaudeCode, "c1", "Renamed", None, 5)];
        let folded = fold_threads(chats, &threads);
        assert_eq!(folded[0].title, "Renamed");
    }

    #[test]
    fn fold_hides_inactive_segments_and_handles_switch_back() {
        let threads = vec![Thread {
            id: "thr-1".into(),
            title: "Original title".into(),
            folder: Some("C:\\Work".into()),
            segments: vec![
                seg(Tool::ClaudeCode, "c1", "opus", 0),
                seg(Tool::Antigravity, "a1", "gemini", 0),
                seg(Tool::ClaudeCode, "c1", "opus", 4),
            ],
            handoff: None,
        }];
        let chats = vec![
            summary(Tool::ClaudeCode, "c1", "c1 title", Some("C:\\Work"), 100),
            summary(
                Tool::Antigravity,
                "a1",
                "<!-- hub-handoff -->...",
                None,
                500,
            ),
            summary(Tool::Hub, "h-other", "Other", None, 200),
        ];
        let folded = fold_threads(chats, &threads);
        assert_eq!(folded.len(), 2);
        assert_eq!(folded[0].id, "c1");
        assert_eq!(folded[0].thread.as_deref(), Some("thr-1"));
        assert_eq!(folded[0].title, "Original title");
        assert_eq!(folded[0].updated_ms, 500);
        assert_eq!(folded[1].id, "h-other");
        assert_eq!(folded[1].thread, None);
        // Switched back to the starting tool: no override needed.
        assert_eq!(folded[0].group_tool, None);
    }

    #[test]
    fn fold_keeps_thread_under_the_tool_it_started_in() {
        let threads = vec![Thread {
            id: "thr-1".into(),
            title: "Local chat".into(),
            folder: Some("C:\\Work".into()),
            segments: vec![
                seg(Tool::Hub, "h1", "qwen", 0),
                seg(Tool::Antigravity, "a1", "gemini", 2),
            ],
            handoff: None,
        }];
        let chats = vec![
            summary(Tool::Hub, "h1", "Local chat", Some("C:\\Work"), 100),
            summary(Tool::Antigravity, "a1", "x", Some("C:\\Work"), 500),
        ];
        let folded = fold_threads(chats, &threads);
        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].tool, Tool::Antigravity);
        assert_eq!(folded[0].id, "a1");
        assert_eq!(folded[0].group_tool, Some(Tool::Hub));
        assert_eq!(folded[0].group(), Tool::Hub);
    }

    #[test]
    fn fold_keeps_local_claude_started_thread_under_hub() {
        let mut first = seg(Tool::ClaudeCode, "c1", "llama3.1:8b", 0);
        first.source = Some("ollama".into());
        let threads = vec![Thread {
            id: "thr-2".into(),
            title: "Local tools chat".into(),
            folder: Some("C:\\Work".into()),
            segments: vec![first, seg(Tool::Antigravity, "a1", "gemini", 2)],
            handoff: None,
        }];
        let chats = vec![
            summary(
                Tool::ClaudeCode,
                "c1",
                "Local tools chat",
                Some("C:\\Work"),
                100,
            ),
            summary(Tool::Antigravity, "a1", "x", Some("C:\\Work"), 500),
        ];
        let folded = fold_threads(chats, &threads);
        assert_eq!(folded.len(), 1);
        assert_eq!(folded[0].tool, Tool::Antigravity);
        assert_eq!(folded[0].group_tool, Some(Tool::Hub));
        assert_eq!(folded[0].group(), Tool::Hub);
    }
}
