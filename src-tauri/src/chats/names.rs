//! Chat names Central keeps itself (T-175): the ones the owner typed and the ones a new chat's
//! model gave itself. Persisted in `<app data>/chat-names.json`, keyed like the archive index.
//! The other tools' chat files are never written, so their own titles stay as they were.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// Longest name kept, the same as a Hub chat's own title.
pub const NAME_CHARS: usize = 60;

const TAG_OPEN: &str = "<chat-title>";
const TAG_CLOSE: &str = "</chat-title>";

/// Told to every chat's model (`providers::chat_guide`). It is always there, not only on the
/// first turn, so the system prompt stays the same and the prompt cache holds.
pub const INSTRUCTION: &str = "Begin your first reply of a new conversation, and only that one, \
with one line <chat-title>NAME</chat-title> before anything else, where NAME is a short name for \
the chat, 3 to 6 words, taken from what the user asked. Write it yourself as plain text, never \
with a tool.";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct NamesFile {
    /// Typed by the owner; wins over `auto`.
    #[serde(default)]
    renamed: HashMap<String, String>,
    /// Given by the chat's own model on its first reply.
    #[serde(default)]
    auto: HashMap<String, String>,
}

/// One line of at most `NAME_CHARS` characters, or None when nothing is left.
pub fn clean(name: &str) -> Option<String> {
    let line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(NAME_CHARS).collect();
    let cut = cut.trim();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// The name in a reply that opens with the title line. A reply that quotes the tag further in
/// never renames the chat.
pub fn name_in_reply(reply: &str) -> Option<String> {
    let rest = reply.trim_start().strip_prefix(TAG_OPEN)?;
    let name = &rest[..rest.find(TAG_CLOSE)?];
    if name.trim().eq_ignore_ascii_case("name") {
        return None;
    }
    clean(name)
}

/// A reply without its title line, for text handed to another model.
pub fn strip_title(text: &str) -> &str {
    let trimmed = text.trim_start();
    if !trimmed.starts_with(TAG_OPEN) {
        return text;
    }
    match trimmed.find(TAG_CLOSE) {
        Some(i) => trimmed[i + TAG_CLOSE.len()..].trim_start(),
        None => text,
    }
}

/// Thread-safe store of chat names. Keys are `archives::archive_key` strings.
pub struct NameStore {
    path: PathBuf,
    names: Mutex<NamesFile>,
    /// The file is there but couldn't be read: saves refuse, so it is never overwritten.
    read_only: bool,
}

impl NameStore {
    /// Loads `chat-names.json`; missing starts empty, a corrupt file is moved aside to `.bad`.
    /// Called by `ChatsState::new`.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("chat-names.json");
        let mut read_only = false;
        let names = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("central-hub: chat-names.json is unreadable ({e}); kept as .bad");
                let ms = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis())
                    .unwrap_or(0);
                read_only =
                    std::fs::rename(&path, path.with_extension(format!("{ms}.json.bad"))).is_err();
                NamesFile::default()
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => NamesFile::default(),
            Err(e) => {
                eprintln!("central-hub: chat-names.json can't be read ({e})");
                read_only = true;
                NamesFile::default()
            }
        };
        Self {
            path,
            names: Mutex::new(names),
            read_only,
        }
    }

    /// The owner's name for any of `keys`, else the model's. `keys` are a thread's segments,
    /// so a chat keeps its name across model switches.
    pub fn get(&self, keys: &[String]) -> Option<String> {
        let names = self.lock();
        keys.iter()
            .find_map(|k| names.renamed.get(k))
            .or_else(|| keys.iter().find_map(|k| names.auto.get(k)))
            .cloned()
    }

    /// Whether the owner named any of `keys`.
    pub fn is_renamed(&self, keys: &[String]) -> bool {
        let names = self.lock();
        keys.iter().any(|k| names.renamed.contains_key(k))
    }

    /// Sets the owner's name on every key, or removes it with `None`.
    pub fn rename(&self, keys: &[String], name: Option<&str>) -> Result<(), String> {
        self.update(|f| {
            for k in keys {
                match name {
                    Some(n) => f.renamed.insert(k.clone(), n.to_string()),
                    None => f.renamed.remove(k),
                };
            }
        })
    }

    pub fn set_auto(&self, key: &str, name: &str) -> Result<(), String> {
        self.update(|f| {
            f.auto.insert(key.to_string(), name.to_string());
        })
    }

    /// Drops the names of deleted chats.
    pub fn forget(&self, keys: &[String]) -> Result<(), String> {
        self.update(|f| {
            for k in keys {
                f.renamed.remove(k);
                f.auto.remove(k);
            }
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, NamesFile> {
        self.names.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Applies `change` to a copy and keeps it only once it is on disk.
    fn update(&self, change: impl FnOnce(&mut NamesFile)) -> Result<(), String> {
        if self.read_only {
            return Err("Chat names can't be saved: chat-names.json couldn't be read.".into());
        }
        let mut guard = self.lock();
        let mut next = guard.clone();
        change(&mut next);
        let fail = |e: std::io::Error| format!("Couldn't save the chat's name: {e}.");
        let bytes = serde_json::to_vec_pretty(&next).map_err(|e| fail(e.into()))?;
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(fail)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(fail)?;
        std::fs::rename(&tmp, &self.path).map_err(fail)?;
        *guard = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_name_wins_persists_and_can_be_removed() {
        let dir = std::env::temp_dir().join(format!("central-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let keys = vec!["hub:a".to_string(), "claudeCode:b".to_string()];
        let store = NameStore::load(&dir);
        store.set_auto("claudeCode:b", "From the model").unwrap();
        store.rename(&keys, Some("Mine")).unwrap();
        let again = NameStore::load(&dir);
        assert_eq!(again.get(&keys).as_deref(), Some("Mine"));
        assert!(again.is_renamed(&keys));
        again.rename(&keys, None).unwrap();
        assert_eq!(again.get(&keys).as_deref(), Some("From the model"));
        again.forget(&keys).unwrap();
        assert_eq!(again.get(&keys), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_and_strips_only_the_title_line() {
        let reply = "<chat-title> Fix the\nlogin  bug </chat-title>\nDone.";
        assert_eq!(name_in_reply(reply).as_deref(), Some("Fix the login bug"));
        assert_eq!(strip_title(reply), "Done.");
        assert_eq!(name_in_reply("<chat-title>NAME</chat-title>"), None);
        assert_eq!(name_in_reply("<chat-title>still arriving"), None);
        let quoted = "Use <chat-title>x</chat-title> tags.";
        assert_eq!(name_in_reply(quoted), None);
        assert_eq!(strip_title(quoted), quoted);
        assert_eq!(clean("   "), None);
        assert_eq!(clean(&"é".repeat(80)).unwrap().chars().count(), NAME_CHARS);
    }
}
