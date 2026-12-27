//! Chat names Central keeps itself (T-186): the ones the owner typed and the ones a new chat's
//! model gave itself. Persisted in `<app data>/chat-names.json`, keyed like the archive index.
//! The other tools' chat files are never written, so their own titles stay as they were.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::store::io::JsonFile;

/// Longest name kept, as long as the longest title a tool gives (`codex::scan`). The rename dialog
/// has the same limit (`NAME_CHARS` in `src/chats/api.ts`).
pub const NAME_CHARS: usize = 120;

/// How much a model may say before its title line ("Sure, I'll look.").
const LEAD_CHARS: usize = 200;

const TAG_OPEN: &str = "<chat-title>";
const TAG_CLOSE: &str = "</chat-title>";

/// Told to every chat's model (`providers::chat_guide`). It is always there, not only on the
/// first turn, so the system prompt stays the same and the prompt cache holds. A model that skips
/// it is asked again by `naming`.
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
    /// New chats no model has named yet: `naming` tries again after their next reply.
    #[serde(default)]
    unnamed: HashSet<String>,
}

/// One line of at most `NAME_CHARS` characters, or None when nothing is left.
pub fn clean(name: &str) -> Option<String> {
    let line = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = line.chars().take(NAME_CHARS).collect();
    let cut = cut.trim();
    (!cut.is_empty()).then(|| cut.to_string())
}

/// Where a reply's title line is, and the name in it. It opens the reply, or follows a short
/// lead-in on a line of its own; a tag quoted in a sentence or in code is not one.
/// `findTitle` in `src/chats/nextPrompt.ts` follows the same rule.
fn find_title(reply: &str) -> Option<(std::ops::Range<usize>, &str)> {
    let start = reply.find(TAG_OPEN)?;
    let name_at = start + TAG_OPEN.len();
    let name_end = name_at + reply[name_at..].find(TAG_CLOSE)?;
    let end = name_end + TAG_CLOSE.len();
    let lead = &reply[..start];
    if !lead.trim().is_empty() {
        let own_line = lead.trim_end_matches([' ', '\t']).ends_with('\n')
            && reply[end..]
                .lines()
                .next()
                .is_none_or(|l| l.trim().is_empty());
        if !own_line || lead.chars().count() > LEAD_CHARS || lead.contains("```") {
            return None;
        }
    }
    Some((start..end, &reply[name_at..name_end]))
}

/// The name a model gave its chat in this reply. Called by `RunForwarder::name_chat`.
pub fn name_in_reply(reply: &str) -> Option<String> {
    let (_, name) = find_title(reply)?;
    if name.trim().eq_ignore_ascii_case("name") {
        return None;
    }
    clean(name)
}

/// The name in the answer to `naming`'s request: the title line, or the bare name a small model
/// may give instead. An answer that reads as a sentence or more is none.
pub fn name_in_answer(answer: &str) -> Option<String> {
    // Some local models write their reasoning into the answer.
    let answer = answer
        .rsplit_once("</think>")
        .map_or(answer, |(_, rest)| rest);
    if let (Some(from), true) = (answer.find(TAG_OPEN), answer.contains(TAG_CLOSE)) {
        return name_in_reply(&answer[from..]);
    }
    let mut lines = answer.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines.next()?;
    let marks = |c: char| c.is_whitespace() || "\"'`*#_“”".contains(c);
    let line = line.trim_matches(marks);
    let line = ["title:", "name:", "chat title:", "chat name:"]
        .iter()
        .find_map(|p| {
            line.get(..p.len())
                .filter(|head| head.eq_ignore_ascii_case(p))
                .map(|_| &line[p.len()..])
        })
        .unwrap_or(line)
        .trim_matches(marks)
        .trim_end_matches('.');
    if lines.next().is_some() || line.split_whitespace().count() > 10 || line.contains('<') {
        return None;
    }
    clean(line)
}

/// A reply without its title line. Called by `next_prompt::strip_reply`.
pub fn strip_title(text: &str) -> Cow<'_, str> {
    let Some((at, _)) = find_title(text) else {
        return text.into();
    };
    let (lead, rest) = (text[..at.start].trim(), text[at.end..].trim_start());
    match (lead.is_empty(), rest.is_empty()) {
        (true, _) => rest.into(),
        (_, true) => lead.into(),
        _ => format!("{lead}\n\n{rest}").into(),
    }
}

/// Thread-safe store of chat names. Keys are `archives::archive_key` strings.
pub struct NameStore {
    file: JsonFile,
    names: Mutex<NamesFile>,
}

impl NameStore {
    /// Loads `chat-names.json` with `JsonFile`'s rules for a missing, corrupt or locked file.
    /// Called by `ChatsState::new`.
    pub fn load(data_dir: &Path) -> Self {
        let (file, names) = JsonFile::open(data_dir.join("chat-names.json"));
        Self {
            file,
            names: Mutex::new(names),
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

    /// Keeps a model's name for the chat with these keys, under its newest segment.
    pub fn set_auto(&self, keys: &[String], name: &str) -> Result<(), String> {
        self.update(|f| {
            for k in keys {
                f.unnamed.remove(k);
            }
            if let Some(k) = keys.last() {
                f.auto.insert(k.clone(), name.to_string());
            }
        })
    }

    /// Notes that a new chat's first reply ended without a name.
    pub fn set_unnamed(&self, key: &str) -> Result<(), String> {
        self.update(|f| {
            f.unnamed.insert(key.to_string());
        })
    }

    /// Stops asking for a name for this chat.
    pub fn give_up(&self, keys: &[String]) -> Result<(), String> {
        self.update(|f| f.unnamed.retain(|k| !keys.contains(k)))
    }

    /// Whether a chat still waits for a model's name. Chats from before names existed never do.
    pub fn is_unnamed(&self, keys: &[String]) -> bool {
        let names = self.lock();
        keys.iter().any(|k| names.unnamed.contains(k))
            && !keys.iter().any(|k| names.renamed.contains_key(k))
    }

    /// Drops the names of deleted chats.
    pub fn forget(&self, keys: &[String]) -> Result<(), String> {
        self.update(|f| {
            for k in keys {
                f.renamed.remove(k);
                f.auto.remove(k);
                f.unnamed.remove(k);
            }
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, NamesFile> {
        self.names.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Applies `change` to a copy and keeps it only once it is on disk.
    fn update(&self, change: impl FnOnce(&mut NamesFile)) -> Result<(), String> {
        let mut guard = self.lock();
        let mut next = guard.clone();
        change(&mut next);
        self.file.save(&next)?;
        *guard = next;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn owner_name_wins_persists_and_can_be_removed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let keys = vec!["hub:a".to_string(), "claudeCode:b".to_string()];
        let store = NameStore::load(dir);
        store.set_unnamed("hub:a").unwrap();
        assert!(NameStore::load(dir).is_unnamed(&keys));
        store.set_auto(&keys, "From the model").unwrap();
        assert!(!store.is_unnamed(&keys));
        store.rename(&keys, Some("Mine")).unwrap();
        let again = NameStore::load(dir);
        assert_eq!(again.get(&keys).as_deref(), Some("Mine"));
        assert!(again.is_renamed(&keys));
        again.rename(&keys, None).unwrap();
        assert_eq!(again.get(&keys).as_deref(), Some("From the model"));
        again.forget(&keys).unwrap();
        assert_eq!(again.get(&keys), None);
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
        let led = "Sure.\n<chat-title>Pasta tips</chat-title>\n\nBoil it.";
        assert_eq!(name_in_reply(led).as_deref(), Some("Pasta tips"));
        assert_eq!(strip_title(led), "Sure.\n\nBoil it.");
        let code = "Like this:\n```\n<chat-title>x</chat-title>\n```";
        assert_eq!(name_in_reply(code), None);
        assert_eq!(strip_title(code), code);
        assert_eq!(clean("   "), None);
        assert_eq!(clean(&"é".repeat(150)).unwrap().chars().count(), NAME_CHARS);
    }

    #[test]
    fn a_naming_answer_gives_its_name_and_nothing_else_does() {
        for answer in [
            "<chat-title>Fix the login</chat-title>",
            "<think>Title? <chat-title>no</chat-title></think>\n<chat-title>Fix the login</chat-title>",
            "Here it is: <chat-title>Fix the login</chat-title>",
            "\"Fix the login\"",
            "**Title: Fix the login.**",
        ] {
            assert_eq!(
                name_in_answer(answer).as_deref(),
                Some("Fix the login"),
                "{answer}"
            );
        }
        for answer in [
            "",
            "<think>cut off",
            "To fix the login, open the settings page and then check that the token is right",
            "Fix the login\nThen test it",
            "<chat-title></chat-title>",
            "<fix-the-login</fix-the-login>",
        ] {
            assert_eq!(name_in_answer(answer), None, "{answer}");
        }
    }
}
