//! The hub's own chats (T-035): Plain chats on a Local · API model, text only. No other tool
//! owns these chats, so the hub keeps each one as `<app data>/hub-chats/<id>.json` and lists
//! them in the sidebar's "Hub" group. Written by `runs` as a chat is started, answered and
//! stopped; read by `ChatsState::list` and `transcript`. The files hold the owner's own
//! messages and the model's replies, never a key or token.

use crate::store::io::write_atomic_verified;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use super::claude::shorten;
use super::model::{ChatSummary, Message, Role, Tool};
use crate::usage::now_ms;

/// Most messages the chat view gets; older ones stay in the file (as the other readers do).
pub const TRANSCRIPT_KEEP: usize = 400;

/// Longest title, in characters.
const TITLE_CHARS: usize = 60;

/// Who wrote a stored message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StoredRole {
    User,
    Assistant,
}

/// One stored message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredMessage {
    pub role: StoredRole,
    pub text: String,
    /// What the model thought before this reply (T-062). Kept beside the reply, not as a
    /// message of its own, so it is never sent back to a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
    #[serde(
        default,
        rename = "thoughtSeconds",
        skip_serializing_if = "Option::is_none"
    )]
    pub thought_seconds: Option<u64>,
    /// When the owner sent it, ms since the Unix epoch, so its reply's time finds it (T-217).
    /// Missing on replies and in chats saved before.
    #[serde(default, rename = "atMs", skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
}

impl StoredMessage {
    pub fn new(role: StoredRole, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            thinking: None,
            thought_seconds: None,
            at_ms: None,
        }
    }

    /// The same message, sent now when it is the owner's.
    fn sent(mut self) -> Self {
        self.at_ms = (self.role == StoredRole::User).then(now_ms);
        self
    }

    /// The thinking (if any) and then the message itself, as the chat view shows them.
    fn shown(&self) -> impl Iterator<Item = Message> {
        let thought = self
            .thinking
            .as_deref()
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                let mut m = Message::new(Role::Thinking, t.trim());
                m.thought_seconds = self.thought_seconds;
                m
            });
        let role = match self.role {
            StoredRole::User => Role::User,
            StoredRole::Assistant => Role::Assistant,
        };
        let mut said = Message::new(role, self.text.clone());
        said.at_ms = self.at_ms;
        thought.into_iter().chain(std::iter::once(said))
    }
}

/// One saved chat, exactly as it sits in its file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HubChat {
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    /// A `LocalSource` id: `ollama`, `strata`, `freellm`, `anthropic` or `openai`.
    pub source: String,
    pub model: String,
    pub created_ms: u64,
    pub updated_ms: u64,
    pub messages: Vec<StoredMessage>,
}

impl HubChat {
    /// The sidebar row for this chat.
    pub fn summary(&self) -> ChatSummary {
        ChatSummary {
            tool: Tool::Hub,
            id: self.id.clone(),
            title: self.title.clone(),
            folder: self.folder.clone(),
            updated_ms: self.updated_ms,
            thread: None,
            group_tool: None,
        }
    }

    /// Every stored message mapped to `Message`, without `TRANSCRIPT_KEEP` truncation.
    /// Used by `ChatsState` when slicing segments of a multi-segment thread (T-046).
    pub fn all_messages(&self) -> Vec<Message> {
        self.messages
            .iter()
            .flat_map(StoredMessage::shown)
            .collect()
    }

    /// The stored messages from index `from` (the newest `TRANSCRIPT_KEEP` without one) for the
    /// chat view, and how many older ones were left out. Called by `ChatsState::transcript_from`.
    pub fn transcript_messages(&self, from: Option<usize>) -> (Vec<Message>, usize) {
        let newest = self.messages.len().saturating_sub(TRANSCRIPT_KEEP);
        let skip = from.unwrap_or(newest).min(self.messages.len());
        let messages = self.messages[skip..]
            .iter()
            .flat_map(StoredMessage::shown)
            .collect();
        (messages, skip)
    }
}

/// The folder of chat files. One writer at a time, so two replies can't lose each other's
/// message in a read-modify-write.
pub struct HubStore {
    dir: PathBuf,
    counter: AtomicU64,
    write: Mutex<()>,
}

impl HubStore {
    /// Chats live in `<data_dir>/hub-chats/`, created on the first save.
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("hub-chats"),
            counter: AtomicU64::new(0),
            write: Mutex::new(()),
        }
    }

    /// Creates a chat holding the owner's first message and saves it. Called by
    /// `runs::start_chat` once the source and model are checked.
    pub fn create(
        &self,
        folder: Option<String>,
        source: &str,
        model: &str,
        first_message: &str,
    ) -> Result<HubChat, String> {
        let now = now_ms();
        let chat = HubChat {
            id: self.new_id(),
            title: title_of(first_message),
            folder,
            source: source.to_string(),
            model: model.to_string(),
            created_ms: now,
            updated_ms: now,
            messages: vec![StoredMessage::new(StoredRole::User, first_message).sent()],
        };
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        self.save(&chat)?;
        Ok(chat)
    }

    /// Removes a newly created Hub chat file when launching its first run fails.
    pub fn delete_unstarted(&self, id: &str) {
        if super::runs::valid_id(id) {
            let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
            let _ = std::fs::remove_file(self.path(id));
        }
    }

    /// Returns the on-disk path of an existing Hub chat file, or `None` if invalid/missing.
    pub fn file_path(&self, id: &str) -> Option<PathBuf> {
        if !super::runs::valid_id(id) {
            return None;
        }
        let p = self.path(id);
        p.is_file().then_some(p)
    }

    /// Permanently deletes a saved Hub chat file, returning its path on success (T-050).
    pub fn delete(&self, id: &str) -> Result<PathBuf, String> {
        if !super::runs::valid_id(id) {
            return Err("This chat's id isn't valid.".into());
        }
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let p = self.path(id);
        if !p.is_file() {
            return Err("This Hub chat's file is gone. Refresh and try again.".into());
        }
        std::fs::remove_file(&p).map_err(|e| format!("Couldn't delete this Hub chat: {e}."))?;
        Ok(p)
    }

    /// Reads one chat. The id is checked, so it can't point outside the folder.
    pub fn load(&self, id: &str) -> Result<HubChat, String> {
        if !super::runs::valid_id(id) {
            return Err("This chat's id isn't valid.".into());
        }
        let bytes = std::fs::read(self.path(id))
            .map_err(|_| "This Hub chat's file is gone. Refresh and try again.")?;
        read_chat(&bytes).map_err(|_| "This Hub chat's file couldn't be read.".into())
    }

    /// Adds a message to a saved chat and returns the chat as it is now. An empty message is
    /// skipped (a stopped reply with no text), so no blank turn is stored.
    pub fn append(&self, id: &str, role: StoredRole, text: &str) -> Result<HubChat, String> {
        self.append_message(id, StoredMessage::new(role, text).sent())
    }

    /// Adds a message as built (a reply with its thinking, T-062). Skipped when it has no
    /// text, like `append`.
    pub fn append_message(&self, id: &str, message: StoredMessage) -> Result<HubChat, String> {
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let mut chat = self.load(id)?;
        if message.text.trim().is_empty() {
            return Ok(chat);
        }
        chat.messages.push(message);
        chat.updated_ms = now_ms();
        self.save(&chat)?;
        Ok(chat)
    }

    /// Updates a saved Hub chat's source and model atomically (T-046). Called by `runs::switch_chat_model`.
    pub fn set_model(&self, id: &str, source: &str, model: &str) -> Result<(), String> {
        let _one = self.write.lock().unwrap_or_else(|e| e.into_inner());
        let mut chat = self.load(id)?;
        chat.source = source.to_string();
        chat.model = model.to_string();
        chat.updated_ms = now_ms();
        self.save(&chat)
    }

    /// Every saved chat. A file that can't be read is skipped with a warning naming the
    /// file only, never any message text.
    pub fn list(&self, warnings: &mut Vec<String>) -> Vec<HubChat> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let chat = std::fs::read(&path)
                .ok()
                .and_then(|b| read_chat(&b).ok())
                .filter(|c| super::runs::valid_id(&c.id));
            match chat {
                Some(c) => out.push(c),
                None => warnings.push(format!(
                    "A hub chat file couldn't be read: {}",
                    entry.file_name().to_string_lossy()
                )),
            }
        }
        out
    }

    fn path(&self, id: &str) -> PathBuf {
        self.dir.join(format!("{id}.json"))
    }

    /// `hub-` plus hex from the time, process id and a counter: unique, and valid for `valid_id`.
    fn new_id(&self) -> String {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let n = self.counter.fetch_add(1, Ordering::SeqCst);
        format!("hub-{nanos:x}{:x}{n:x}", std::process::id())
    }

    fn save(&self, chat: &HubChat) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(chat).map_err(|e| e.to_string())?;
        write_atomic_verified(&self.path(&chat.id), &bytes)
            .map_err(|e| format!("Couldn't save this Hub chat: {e}"))
    }
}

/// A chat's title: the message's first non-empty line (stripped of any handoff wrapper),
/// whitespace collapsed, cut to 60 characters.
fn title_of(first_message: &str) -> String {
    let clean = super::handoff::strip_seeded_prompt(first_message);
    let line = clean.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let title = shorten(line, TITLE_CHARS);
    if title.is_empty() {
        "New chat".into()
    } else {
        title
    }
}

/// A chat as saved; one on the removed own router moves to Central API (T-205).
fn read_chat(bytes: &[u8]) -> serde_json::Result<HubChat> {
    let mut chat: HubChat = serde_json::from_slice(bytes)?;
    crate::providers::central_api::move_over(&mut chat.source, &mut chat.model);
    Ok(chat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_append_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let store = HubStore::new(dir.path());
        let chat = store
            .create(Some("C:\\work".into()), "ollama", "qwen3:8b", "Hello there")
            .unwrap();
        assert!(chat.id.starts_with("hub-") && super::super::runs::valid_id(&chat.id));
        store
            .append(&chat.id, StoredRole::Assistant, "Hi!")
            .unwrap();
        store.append(&chat.id, StoredRole::User, "Again").unwrap();
        store
            .set_model(&chat.id, "anthropic", "claude-opus-5-5")
            .unwrap();
        // Another store on the same folder (an app restart) sees the same chat.
        let again = HubStore::new(dir.path()).load(&chat.id).unwrap();
        assert_eq!(again.source, "anthropic");
        assert_eq!(again.model, "claude-opus-5-5");
        assert_eq!(again.title, "Hello there");
        assert_eq!(again.folder.as_deref(), Some("C:\\work"));
        assert_eq!(
            again.messages.iter().map(|m| m.role).collect::<Vec<_>>(),
            [StoredRole::User, StoredRole::Assistant, StoredRole::User]
        );
        assert!(again.updated_ms >= again.created_ms);
        let file = std::fs::read_to_string(store.path(&chat.id)).unwrap();
        assert!(file.contains("\"role\": \"assistant\""));
    }

    #[test]
    fn a_replys_thinking_is_kept_beside_it_and_shown_before_it() {
        let dir = tempfile::tempdir().unwrap();
        let store = HubStore::new(dir.path());
        let chat = store.create(None, "ollama", "qwen3", "Why?").unwrap();
        let mut reply = StoredMessage::new(StoredRole::Assistant, "Because.");
        reply.thinking = Some("Let me think.".into());
        reply.thought_seconds = Some(4);
        let chat = store.append_message(&chat.id, reply).unwrap();
        // Still two stored messages: segment coordinates and model history are unchanged.
        assert_eq!(chat.messages.len(), 2);
        let shown: Vec<(Role, String, Option<u64>)> = chat
            .all_messages()
            .into_iter()
            .map(|m| (m.role, m.text, m.thought_seconds))
            .collect();
        assert_eq!(
            shown,
            [
                (Role::User, "Why?".into(), None),
                (Role::Thinking, "Let me think.".into(), Some(4)),
                (Role::Assistant, "Because.".into(), None),
            ]
        );
        // A file from before T-062 (no thinking fields) still reads.
        let old: HubChat = serde_json::from_str(
            r#"{"id":"hub-1","title":"t","folder":null,"source":"ollama","model":"m","createdMs":1,"updatedMs":1,"messages":[{"role":"user","text":"hi"}]}"#,
        )
        .unwrap();
        assert_eq!(old.messages[0].thinking, None);
    }

    #[test]
    fn writes_are_atomic_and_blank_replies_are_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let store = HubStore::new(dir.path());
        let chat = store.create(None, "ollama", "m", "q").unwrap();
        store.append(&chat.id, StoredRole::Assistant, "  ").unwrap();
        assert_eq!(store.load(&chat.id).unwrap().messages.len(), 1);
        let leftovers = std::fs::read_dir(dir.path().join("hub-chats"))
            .unwrap()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "tmp"))
            .count();
        assert_eq!(leftovers, 0, "no temporary file stays behind");
    }

    #[test]
    fn a_corrupt_file_is_skipped_with_a_warning_and_no_message_text() {
        let dir = tempfile::tempdir().unwrap();
        let store = HubStore::new(dir.path());
        let good = store
            .create(None, "ollama", "m", "secret question")
            .unwrap();
        std::fs::write(
            dir.path().join("hub-chats").join("hub-bad.json"),
            b"{ \"messages\": [ secret",
        )
        .unwrap();
        let mut warnings = Vec::new();
        let chats = store.list(&mut warnings);
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].id, good.id);
        assert_eq!(
            warnings,
            ["A hub chat file couldn't be read: hub-bad.json".to_string()]
        );
        assert!(!warnings[0].contains("secret"));
    }

    #[test]
    fn titles_use_the_first_line_collapsed_and_cut() {
        assert_eq!(title_of("\n  Fix   the\tbug  \nsecond line"), "Fix the bug");
        let long = "x".repeat(100);
        let t = title_of(&long);
        assert_eq!(t.chars().count(), TITLE_CHARS);
        assert!(t.ends_with('…'));
        assert_eq!(title_of("   "), "New chat");
    }

    #[test]
    fn ids_are_unique_and_unsafe_ids_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let store = HubStore::new(dir.path());
        assert_ne!(store.new_id(), store.new_id());
        assert!(store.load("..\\evil").is_err());
        assert!(store.load("hub-missing").is_err());
    }

    #[test]
    fn the_chat_view_gets_the_newest_messages() {
        let mut chat = HubChat {
            id: "hub-1".into(),
            title: "t".into(),
            folder: None,
            source: "ollama".into(),
            model: "m".into(),
            created_ms: 1,
            updated_ms: 1,
            messages: Vec::new(),
        };
        for i in 0..(TRANSCRIPT_KEEP + 5) {
            chat.messages
                .push(StoredMessage::new(StoredRole::User, i.to_string()));
        }
        let (messages, hidden) = chat.transcript_messages(None);
        assert_eq!(hidden, 5);
        assert_eq!(messages.len(), TRANSCRIPT_KEEP);
        assert_eq!(messages[0].text, "5");
        assert_eq!(chat.summary().tool, Tool::Hub);
    }
}
