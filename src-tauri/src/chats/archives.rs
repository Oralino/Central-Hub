//! Hub-side archive index for sidebar chats (T-050).
//! Persisted atomically in `<app data>/chat-archives.json`, following `chats/threads.rs`.
//! Stores `"<tool>:<id>"` keys only — never message text or secrets.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use super::model::Tool;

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
        Tool::Hub => "hub",
        Tool::ClaudeAi => "claudeAi",
    };
    format!("{prefix}:{id}")
}

/// Thread-safe persistent store of archived chat keys in `<data_dir>/chat-archives.json`.
pub struct ArchiveStore {
    path: PathBuf,
    keys: Mutex<HashSet<String>>,
    /// Set when the file existed but could not be read: saves refuse so it is never overwritten.
    read_only: AtomicBool,
}

impl ArchiveStore {
    /// Loads `chat-archives.json`; missing starts empty, corrupt moves aside to a timestamped
    /// `.bad`, and an unreadable file (after a few retries) makes the store read-only so a later
    /// save cannot overwrite it. Called by `ChatsState::new`.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("chat-archives.json");
        let mut read_only = false;
        let mut attempt = 0;
        let archived = loop {
            match std::fs::read(&path) {
                Ok(bytes) => {
                    break serde_json::from_slice::<ArchivesFile>(&bytes)
                        .map(|f| f.archived)
                        .unwrap_or_else(|e| {
                            eprintln!(
                                "central-hub: chat-archives.json is unreadable ({e}); kept as .bad"
                            );
                            let ms = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_millis())
                                .unwrap_or(0);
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
                            "central-hub: chat-archives.json can't be read ({e}); archive saves are disabled this session"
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
            keys: Mutex::new(archived.into_iter().collect()),
            read_only: AtomicBool::new(read_only),
        }
    }

    pub fn is_archived(&self, tool: Tool, id: &str) -> bool {
        self.lock().contains(&archive_key(tool, id))
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only.load(Ordering::SeqCst)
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

    /// Atomic `.tmp` (synced) + rename write with a 200ms Windows retry.
    fn save_set(&self, set: &HashSet<String>) -> Result<(), String> {
        if self.read_only.load(Ordering::SeqCst) {
            return Err("The saved archive list couldn't be read, so changes aren't saved. Restart the app.".into());
        }
        let mut archived: Vec<String> = set.iter().cloned().collect();
        archived.sort();
        let bytes =
            serde_json::to_vec_pretty(&ArchivesFile { archived }).map_err(|e| e.to_string())?;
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
            .any(|e| e.file_name().to_string_lossy().ends_with(".json.bad"));
        assert!(has_bad, "corrupt file should be moved to .bad");
    }
}
