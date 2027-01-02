//! Hub-side archive index for sidebar chats (T-050).
//! Persisted atomically in `<app data>/chat-archives.json`, following `chats/threads.rs`.
//! Stores `"<tool>:<id>"` keys only — never message text or secrets.

use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::model::Tool;
use crate::store::io::JsonFile;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArchivesFile {
    #[serde(default)]
    archived: Vec<String>,
}

/// Canonical archive key `"<tool>:<id>"`, matching `chatKey` in `src/chats/api.ts`.
pub fn archive_key(tool: Tool, id: &str) -> String {
    let prefix = match tool {
        Tool::ClaudeCode => "claudeCode",
        Tool::Antigravity => "antigravity",
        Tool::Codex => "codex",
        Tool::Grok => "grok",
        Tool::Hub => "hub",
        Tool::ClaudeAi => "claudeAi",
    };
    format!("{prefix}:{id}")
}

/// Thread-safe persistent store of archived chat keys in `<data_dir>/chat-archives.json`.
pub struct ArchiveStore {
    file: JsonFile,
    keys: Mutex<HashSet<String>>,
}

impl ArchiveStore {
    /// Loads `chat-archives.json`; missing starts empty, corrupt moves aside to a timestamped
    /// `.bad`, and an unreadable file (after a few retries) makes the store read-only so a later
    /// save cannot overwrite it. Called by `ChatsState::new`.
    pub fn load(data_dir: &Path) -> Self {
        let (file, saved) = JsonFile::open::<ArchivesFile>(data_dir.join("chat-archives.json"));
        Self {
            file,
            keys: Mutex::new(saved.archived.into_iter().collect()),
        }
    }

    pub fn is_archived(&self, tool: Tool, id: &str) -> bool {
        self.lock().contains(&archive_key(tool, id))
    }

    pub fn is_read_only(&self) -> bool {
        self.file.is_read_only()
    }

    pub fn all(&self) -> HashSet<String> {
        self.lock().clone()
    }

    /// Marks every key in `keys` as archived and persists atomically.
    pub fn archive(&self, keys: &[String]) -> Result<(), String> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut guard = self.lock();
        let mut next = guard.clone();
        let mut changed = false;
        for k in keys {
            if next.insert(k.clone()) {
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        self.save_set(&next)?;
        *guard = next;
        Ok(())
    }

    /// Removes every key in `keys` from the archive set and persists atomically.
    pub fn unarchive(&self, keys: &[String]) -> Result<(), String> {
        if keys.is_empty() {
            return Ok(());
        }
        let mut guard = self.lock();
        let mut next = guard.clone();
        let mut changed = false;
        for k in keys {
            if next.remove(k) {
                changed = true;
            }
        }
        if !changed {
            return Ok(());
        }
        self.save_set(&next)?;
        *guard = next;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.keys.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save_set(&self, set: &HashSet<String>) -> Result<(), String> {
        let mut archived: Vec<String> = set.iter().cloned().collect();
        archived.sort();
        self.file.save(&ArchivesFile { archived })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_archive_and_unarchive() {
        let dir = tempfile::tempdir().unwrap();
        let store = ArchiveStore::load(dir.path());
        assert!(store.all().is_empty());

        let k1 = archive_key(Tool::ClaudeCode, "s1");
        let k2 = archive_key(Tool::Hub, "h1");
        store.archive(&[k1.clone(), k2.clone()]).unwrap();
        assert!(store.is_archived(Tool::ClaudeCode, "s1"));
        assert!(store.is_archived(Tool::Hub, "h1"));

        let reloaded = ArchiveStore::load(dir.path());
        assert!(reloaded.is_archived(Tool::ClaudeCode, "s1"));
        assert!(reloaded.is_archived(Tool::Hub, "h1"));

        reloaded.unarchive(&[k1]).unwrap();
        assert!(!reloaded.is_archived(Tool::ClaudeCode, "s1"));
        assert!(reloaded.is_archived(Tool::Hub, "h1"));
        assert!(!dir.path().join("chat-archives.json.tmp").exists());
    }

    #[test]
    fn corrupt_archive_file_is_quarantined() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("chat-archives.json"), b"{bad").unwrap();
        let store = ArchiveStore::load(dir.path());
        assert!(store.all().is_empty());
        let has_bad = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .any(|e| e.file_name().to_string_lossy().ends_with(".bad"));
        assert!(has_bad, "corrupt file should be moved to .bad");
    }
}
