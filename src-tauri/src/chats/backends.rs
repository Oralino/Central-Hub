//! Which model each Claude Code chat started on a Local · API source runs on (T-034).
//! Claude Code saves the chat itself, but on resume it would fall back to the owner's plan
//! model, so `runs::plan_run` looks the chat up here and points the child at the same
//! source and model again. Written by `runs::launch` when a new chat's id arrives; the
//! sidebar's "· model via source" tag comes from here too. No secrets: ids and names only.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

/// The source and model one chat runs on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatBackend {
    /// A `LocalSource` id: `ollama`, `strata`, `freellm` or `anthropic`.
    pub source: String,
    pub model: String,
}

impl ChatBackend {
    /// The sidebar tag, such as "qwen38-27b-64k via Ollama".
    pub fn label(&self) -> String {
        let source = match self.source.as_str() {
            "ollama" => "Ollama",
            "strata" => "Strata",
            "freellm" => "FreeLLMAPI",
            "anthropic" => "Anthropic API",
            "openai" => "OpenAI API",
            other => other,
        };
        let model = self.model.strip_suffix(":latest").unwrap_or(&self.model);
        format!("{model} via {source}")
    }
}

/// The map, kept in `<app data>/chat-backends.json`, keyed by Claude Code session id.
pub struct Backends {
    path: PathBuf,
    map: Mutex<HashMap<String, ChatBackend>>,
}

impl Backends {
    /// Loads the file; a missing one starts empty. A corrupt one is moved aside to
    /// `chat-backends.json.bad` first, so the next save can't overwrite what could be recovered.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("chat-backends.json");
        let map = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("central-hub: chat-backends.json is unreadable ({e}); kept as .bad");
                let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                HashMap::new()
            }),
            Err(_) => HashMap::new(),
        };
        Self {
            path,
            map: Mutex::new(map),
        }
    }

    pub fn get(&self, id: &str) -> Option<ChatBackend> {
        self.lock().get(id).cloned()
    }

    /// Every chat's sidebar tag, for `ChatIndex::via`.
    pub fn labels(&self) -> HashMap<String, String> {
        self.lock()
            .iter()
            .map(|(id, b)| (id.clone(), b.label()))
            .collect()
    }

    /// Records a chat and saves the file: written to a temporary file, then renamed over the
    /// old one, so a crash mid-write can't leave half a file. Tried twice, since a virus
    /// scanner or indexer can hold the file for a moment on Windows.
    pub fn set(&self, id: &str, backend: ChatBackend) -> Result<(), String> {
        let mut map = self.lock();
        map.insert(id.to_string(), backend);
        self.save_map(&map)
    }

    /// Removes a chat's Local · API backend entry when switching back to the owner's Claude
    /// plan on the same session id (T-046). Called by `runs::switch_chat_model`.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut map = self.lock();
        if map.remove(id).is_none() {
            return Ok(());
        }
        self.save_map(&map)
    }

    fn save_map(&self, map: &HashMap<String, ChatBackend>) -> Result<(), String> {
        let bytes = serde_json::to_vec_pretty(map).map_err(|e| e.to_string())?;
        let save = || -> Result<(), String> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let tmp = self.path.with_extension("json.tmp");
            std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
        };
        save().or_else(|_| {
            std::thread::sleep(std::time::Duration::from_millis(200));
            save()
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, ChatBackend>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_labels() {
        let dir = tempfile::tempdir().unwrap();
        let b = Backends::load(dir.path());
        assert!(b.get("s1").is_none());
        let ollama = ChatBackend {
            source: "ollama".into(),
            model: "qwen38-27b-64k:latest".into(),
        };
        b.set("s1", ollama.clone()).unwrap();
        let again = Backends::load(dir.path());
        assert_eq!(again.get("s1"), Some(ollama));
        assert_eq!(again.labels()["s1"], "qwen38-27b-64k via Ollama");
        again.remove("s1").unwrap();
        assert!(Backends::load(dir.path()).get("s1").is_none());
        assert!(!dir.path().join("chat-backends.json.tmp").exists());
    }

    #[test]
    fn a_corrupt_file_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("chat-backends.json"), b"{not json").unwrap();
        assert!(Backends::load(dir.path()).labels().is_empty());
        assert!(
            dir.path().join("chat-backends.json.bad").exists(),
            "kept, not overwritten"
        );
    }
}
