//! Which model each Claude Code chat started on a Local · API source runs on (T-034).
//! Claude Code saves the chat itself, but on resume it would fall back to the owner's plan
//! model, so `runs::plan_run` looks the chat up here and points the child at the same
//! source and model again. Written by `runs::launch` when a new chat's id arrives; the
//! sidebar's "· model via source" tag comes from here too. No secrets: ids and names only.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::store::io::JsonFile;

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
            "freellm" => crate::providers::central_api::LABEL,
            "anthropic" => "Anthropic API",
            "openai" => "OpenAI API",
            "xai" => "Grok API",
            other => other,
        };
        let model = self.model.strip_suffix(":latest").unwrap_or(&self.model);
        format!("{model} via {source}")
    }
}

/// The map, kept in `<app data>/chat-backends.json`, keyed by Claude Code session id.
pub struct Backends {
    file: JsonFile,
    map: Mutex<HashMap<String, ChatBackend>>,
}

impl Backends {
    /// Loads the file; a missing or corrupt one starts empty (see `JsonFile`).
    pub fn load(data_dir: &Path) -> Self {
        let (file, mut map) =
            JsonFile::open::<HashMap<String, ChatBackend>>(data_dir.join("chat-backends.json"));
        // Chats on the removed own router go on over the connected one, which has other models.
        for b in map.values_mut() {
            crate::providers::central_api::move_over(&mut b.source, &mut b.model);
        }
        Self {
            file,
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

    /// Records a chat and saves the file.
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
        self.file.save(map)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, ChatBackend>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_from_the_removed_router_moves_to_central_api() {
        let dir = tempfile::tempdir().unwrap();
        let old = r#"{"s1":{"source":"router","model":"groq/llama"}}"#;
        std::fs::write(dir.path().join("chat-backends.json"), old).unwrap();
        let b = Backends::load(dir.path()).get("s1").unwrap();
        assert_eq!((b.source.as_str(), b.model.as_str()), ("freellm", "auto"));
        assert_eq!(b.label(), "auto via Central API");
    }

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
        assert_eq!(
            ChatBackend {
                source: "xai".into(),
                model: "grok-4.7".into(),
            }
            .label(),
            "grok-4.7 via Grok API"
        );
        again.remove("s1").unwrap();
        assert!(Backends::load(dir.path()).get("s1").is_none());
        assert!(!dir.path().join("chat-backends.json.tmp").exists());
    }

    #[test]
    fn a_corrupt_file_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("chat-backends.json"), b"{not json").unwrap();
        assert!(Backends::load(dir.path()).labels().is_empty());
        let kept = std::fs::read_dir(dir.path()).unwrap().flatten();
        assert!(
            kept.map(|e| e.file_name().to_string_lossy().into_owned())
                .any(|n| n.ends_with(".bad")),
            "kept, not overwritten"
        );
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        // A folder in its place: it exists, but reading it fails, as with a locked file.
        std::fs::create_dir(dir.path().join("chat-backends.json")).unwrap();
        let b = Backends::load(dir.path());
        let backend = ChatBackend {
            source: "ollama".into(),
            model: "m".into(),
        };
        let why = b.set("s1", backend).unwrap_err();
        assert!(why.contains("Restart the app"), "{why}");
    }
}
