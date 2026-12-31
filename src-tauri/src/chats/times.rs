//! How long each reply took (T-217). No tool's history says it, so Central keeps it itself and the
//! line under a reply ("Done in 28s") outlives a restart. Written by `runs::RunForwarder::time` as
//! a reply ends; `place` puts the times on the messages a chat view loads.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::model::{Message, Role, Worked};
use crate::store::io::JsonFile;

/// Newest times kept per chat.
const KEEP: usize = 300;

/// One finished reply: when it ended and what its line shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyTime {
    /// When it ended, ms since the Unix epoch.
    pub at_ms: u64,
    #[serde(flatten)]
    pub worked: Worked,
}

/// The times, kept in `<app data>/chat-times.json`, keyed like the archive index.
pub struct ReplyTimes {
    file: JsonFile,
    map: Mutex<HashMap<String, Vec<ReplyTime>>>,
}

impl ReplyTimes {
    /// Loads the file; a missing or corrupt one starts empty (see `JsonFile`).
    pub fn load(data_dir: &Path) -> Self {
        let (file, map) = JsonFile::open(data_dir.join("chat-times.json"));
        Self {
            file,
            map: Mutex::new(map),
        }
    }

    /// A chat's times, oldest first.
    pub fn get(&self, key: &str) -> Vec<ReplyTime> {
        self.lock().get(key).cloned().unwrap_or_default()
    }

    /// Adds a reply's time and saves the file.
    pub fn add(&self, key: &str, time: ReplyTime) -> Result<(), String> {
        let mut map = self.lock();
        let times = map.entry(key.to_string()).or_default();
        times.push(time);
        let old = times.len().saturating_sub(KEEP);
        times.drain(..old);
        self.file.save(&*map)
    }

    /// Forgets deleted chats. Called by `ChatsState::delete_chat`.
    pub fn forget(&self, keys: &[String]) -> Result<(), String> {
        let mut map = self.lock();
        let before = map.len();
        map.retain(|k, _| !keys.contains(k));
        if map.len() == before {
            return Ok(());
        }
        self.file.save(&*map)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Vec<ReplyTime>>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Puts each time on the message its reply answered: the last one sent before the reply ended.
/// `of` are the positions in `messages` that belong to the chat the times are of. A time whose
/// message isn't loaded is left out.
pub fn place(messages: &mut [Message], of: &[usize], times: &[ReplyTime]) {
    for t in times {
        let home = of.iter().rev().find(|&&i| {
            messages[i].role == Role::User && messages[i].at_ms.is_some_and(|sent| sent <= t.at_ms)
        });
        if let Some(&i) = home {
            messages[i].worked = Some(t.worked.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn time(at_ms: u64, seconds: u64) -> ReplyTime {
        ReplyTime {
            at_ms,
            worked: Worked {
                seconds,
                peak_mb: None,
            },
        }
    }

    #[test]
    fn times_survive_a_restart_and_go_with_their_chat() {
        let dir = tempfile::tempdir().unwrap();
        let times = ReplyTimes::load(dir.path());
        for i in 0..KEEP as u64 + 2 {
            times.add("codex:a", time(i, i)).unwrap();
        }
        times.add("codex:b", time(1, 1)).unwrap();
        let again = ReplyTimes::load(dir.path());
        assert_eq!(again.get("codex:a").len(), KEEP);
        assert_eq!(again.get("codex:a")[0], time(2, 2), "the oldest go first");
        again.forget(&["codex:a".to_string()]).unwrap();
        let again = ReplyTimes::load(dir.path());
        assert!(again.get("codex:a").is_empty());
        assert_eq!(again.get("codex:b").len(), 1);
    }

    #[test]
    fn a_time_goes_to_the_message_its_reply_answered() {
        let user = |sent: Option<u64>| {
            let mut m = Message::new(Role::User, "x");
            m.at_ms = sent;
            m
        };
        let mut messages = vec![
            user(Some(1_000)),
            Message::new(Role::Assistant, "a"),
            user(Some(2_000)),
            Message::new(Role::Assistant, "b"),
            // Another chat of the same thread, and one that keeps no send times.
            user(Some(2_500)),
            user(None),
        ];
        // The first is older than what is loaded; the reply sent at 2,000 has no time of its own.
        place(
            &mut messages,
            &[0, 1, 2, 3, 5],
            &[time(900, 7), time(1_900, 28)],
        );
        let got: Vec<Option<u64>> = messages
            .iter()
            .map(|m| m.worked.as_ref().map(|w| w.seconds))
            .collect();
        assert_eq!(got, [Some(28), None, None, None, None, None]);
        place(&mut messages, &[0, 1, 2, 3], &[time(9_000, 6)]);
        assert_eq!(messages[2].worked.as_ref().unwrap().seconds, 6);
        assert!(messages[4].worked.is_none());
    }
}
