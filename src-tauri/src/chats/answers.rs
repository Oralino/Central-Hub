//! Which model answered each reply of a Claude Code or Codex chat on Central API (T-195), kept in
//! `<app data>/chat-answers.json`, as those tools' own files only know the name "auto". A plain
//! chat keeps it in its own file (`hub::StoredMessage`).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::archives::archive_key;
use super::model::{Message, Role};
use crate::extensions::model::Tool;
use crate::routing::answers::AnsweredBy;
use crate::store::io::JsonFile;

/// The newest replies kept per chat, and the chats kept.
const PER_CHAT: usize = 200;
const CHATS: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// When the reply ended, in ms.
    at: u64,
    by: AnsweredBy,
}

pub struct AnswerStore {
    file: JsonFile,
    /// By `archive_key`.
    chats: Mutex<HashMap<String, Vec<Kept>>>,
}

impl AnswerStore {
    pub fn load(data_dir: &Path) -> Self {
        let (file, chats) = JsonFile::open(data_dir.join("chat-answers.json"));
        Self {
            file,
            chats: Mutex::new(chats),
        }
    }

    /// Keeps who answered the reply that ended at `at`. Called by `runs::RunForwarder`.
    pub fn add(&self, tool: Tool, id: &str, by: AnsweredBy, at: u64) -> Result<(), String> {
        let mut chats = self.chats.lock().unwrap_or_else(|e| e.into_inner());
        let list = chats.entry(archive_key(tool, id)).or_default();
        list.push(Kept { at, by });
        let extra = list.len().saturating_sub(PER_CHAT);
        list.drain(..extra);
        while chats.len() > CHATS {
            let newest = |l: &Vec<Kept>| l.last().map_or(0, |k| k.at);
            let oldest = chats.iter().min_by_key(|(_, l)| newest(l));
            let Some(key) = oldest.map(|(k, _)| k.clone()) else {
                break;
            };
            chats.remove(&key);
        }
        self.file.save(&*chats)
    }

    /// Marks the last text of each reply with who answered it: a reply ended after the message it
    /// answers and before the next one. Called when a transcript is read.
    pub fn mark(&self, tool: Tool, id: &str, messages: &mut [Message]) {
        let chats = self.chats.lock().unwrap_or_else(|e| e.into_inner());
        let Some(kept) = chats.get(&archive_key(tool, id)) else {
            return;
        };
        let asked: Vec<(usize, u64)> = messages
            .iter()
            .enumerate()
            .filter(|(_, m)| m.role == Role::User)
            .filter_map(|(i, m)| Some((i, m.at_ms?)))
            .collect();
        for (n, (start, at)) in asked.iter().enumerate() {
            let (end, until) = asked
                .get(n + 1)
                .copied()
                .unwrap_or((messages.len(), u64::MAX));
            let Some(k) = kept.iter().rev().find(|k| k.at >= *at && k.at < until) else {
                continue;
            };
            let last = messages[*start..end]
                .iter_mut()
                .rev()
                .find(|m| m.role == Role::Assistant);
            if let Some(m) = last {
                m.answered = Some(k.by.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reply_gets_the_model_that_ended_it() {
        let dir = tempfile::tempdir().unwrap();
        let by = |model: &str| AnsweredBy {
            model: model.into(),
            ..AnsweredBy::default()
        };
        let store = AnswerStore::load(dir.path());
        store.add(Tool::Codex, "c", by("one"), 150).unwrap();
        store.add(Tool::Codex, "c", by("three"), 350).unwrap();
        let store = AnswerStore::load(dir.path());
        let user = |at| {
            let mut m = Message::new(Role::User, "hi");
            m.at_ms = Some(at);
            m
        };
        let reply = || Message::new(Role::Assistant, "ok");
        let mut messages = vec![
            user(100),
            reply(),
            Message::new(Role::Tool, "Read"),
            reply(),
            user(200),
            reply(),
            user(300),
            reply(),
        ];
        store.mark(Tool::Codex, "c", &mut messages);
        let got: Vec<Option<&str>> = messages
            .iter()
            .map(|m| m.answered.as_ref().map(|a| a.model.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                None,
                None,
                None,
                Some("one"),
                None,
                None,
                None,
                Some("three")
            ]
        );
        store.mark(Tool::ClaudeCode, "c", &mut messages);
    }
}
