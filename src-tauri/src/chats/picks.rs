//! The model and thinking level each Claude Code chat was started with (T-215). The session file
//! names both only once a reply has begun, so a chat stopped or failed before that would go on
//! with Claude Code's defaults. Written by `runs::RunForwarder::adopt` when a new chat's id
//! arrives; read by `ChatsState::effort_of` and `ChatsState::picked_model`, always after the file.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::providers::Effort;
use crate::store::io::JsonFile;

/// What the owner picked for a new chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    pub model: String,
    pub effort: Option<Effort>,
}

/// The map, kept in `<app data>/chat-picks.json`, keyed by Claude Code session id.
pub struct Picks {
    file: JsonFile,
    map: Mutex<HashMap<String, Pick>>,
}

impl Picks {
    /// Loads the file; a missing or corrupt one starts empty (see `JsonFile`).
    pub fn load(data_dir: &Path) -> Self {
        let (file, map) = JsonFile::open(data_dir.join("chat-picks.json"));
        Self {
            file,
            map: Mutex::new(map),
        }
    }

    pub fn get(&self, id: &str) -> Option<Pick> {
        self.lock().get(id).cloned()
    }

    /// Records a chat's pick and saves the file.
    pub fn set(&self, id: &str, pick: Pick) -> Result<(), String> {
        let mut map = self.lock();
        map.insert(id.to_string(), pick);
        self.file.save(&*map)
    }

    /// Forgets a deleted chat. Called by `ChatsState::delete_chat`.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut map = self.lock();
        if map.remove(id).is_none() {
            return Ok(());
        }
        self.file.save(&*map)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Pick>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pick_survives_a_restart_until_its_chat_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let pick = Pick {
            model: "opus".into(),
            effort: Some(Effort::High),
        };
        Picks::load(dir.path()).set("s1", pick.clone()).unwrap();
        let again = Picks::load(dir.path());
        assert_eq!(again.get("s1"), Some(pick));
        again.remove("s1").unwrap();
        assert_eq!(Picks::load(dir.path()).get("s1"), None);
    }
}
