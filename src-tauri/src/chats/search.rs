//! Chat search (T-089): the Ctrl+K palette looks for words in chat titles and in the text of
//! the owner's and the agent's messages across every chat. Read-only: it reads the same
//! history the transcript view reads and writes nothing. Capped so a big history stays quick:
//! the newest chats are read first, a chat file over `MAX_FILE_BYTES` is skipped, and the scan
//! stops after `MAX_SCANNED` chats or `BUDGET`, saying so with `partial`.

use std::time::{Duration, Instant};

use serde::Serialize;

use super::ChatsState;
use super::model::{ChatSummary, Role, Tool};

/// Hits returned at most.
pub const MAX_HITS: usize = 30;
/// Chats whose messages are read at most.
const MAX_SCANNED: usize = 250;
/// A Claude Code chat file larger than this is matched by title only.
const MAX_CLAUDE_BYTES: u64 = 20 * 1024 * 1024;
/// The same for a Hub or Antigravity chat.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
/// The longest the scan runs before it returns what it has.
const BUDGET: Duration = Duration::from_millis(2500);
/// Characters of context kept on each side of the first match in a snippet.
const SNIPPET_SIDE: usize = 60;
/// Queries shorter than this find nothing (one letter matches everything).
const MIN_QUERY: usize = 2;

/// One chat that matches.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatHit {
    pub chat: ChatSummary,
    /// "model via source" for a chat on a Local · API model, like `ChatIndex::via`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
    /// The title matches every word.
    pub title_match: bool,
    /// Text around the first message that matches every word; none for a title-only hit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSearch {
    /// Newest chat first.
    pub hits: Vec<ChatHit>,
    /// A cap stopped the scan early, so older chats may hold more matches.
    pub partial: bool,
}

/// The lowercase words of a query; empty when it is too short to search for.
pub fn words(query: &str) -> Vec<Vec<char>> {
    let q = query.trim();
    if q.chars().count() < MIN_QUERY {
        return Vec::new();
    }
    q.split_whitespace().map(lower).collect()
}

fn lower(s: &str) -> Vec<char> {
    s.chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect()
}

fn find(hay: &[char], word: &[char]) -> Option<usize> {
    if word.is_empty() || word.len() > hay.len() {
        return None;
    }
    hay.windows(word.len()).position(|w| w == word)
}

/// Where the first word starts when `text` holds every word, else `None`.
fn first_match(text: &str, words: &[Vec<char>]) -> Option<(Vec<char>, usize)> {
    let hay = lower(text);
    let mut first = None;
    for w in words {
        let at = find(&hay, w)?;
        first.get_or_insert(at);
    }
    first.map(|at| (hay, at))
}

/// True when `text` holds every word.
pub fn title_matches(text: &str, words: &[Vec<char>]) -> bool {
    first_match(text, words).is_some()
}

/// A one-line excerpt of `text` around the first word, with "…" where it is cut, when `text`
/// holds every word.
pub fn snippet(text: &str, words: &[Vec<char>]) -> Option<String> {
    let (_, at) = first_match(text, words)?;
    let chars: Vec<char> = text.chars().collect();
    let start = at.saturating_sub(SNIPPET_SIDE);
    let end = (at + words[0].len() + SNIPPET_SIDE).min(chars.len());
    let body: String = chars[start..end]
        .iter()
        .map(|c| if c.is_whitespace() { ' ' } else { *c })
        .collect();
    let body = body.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        body,
        if end < chars.len() { "…" } else { "" }
    ))
}

/// The (role, text) of a chat's messages.
type Messages = Vec<(Role, String)>;

/// The limits of one scan. A struct so tests can use small ones.
#[derive(Clone, Copy)]
pub(crate) struct Limits {
    pub max_hits: usize,
    pub max_scanned: usize,
    pub budget: Duration,
}

pub(crate) const LIMITS: Limits = Limits {
    max_hits: MAX_HITS,
    max_scanned: MAX_SCANNED,
    budget: BUDGET,
};

/// The scan itself, with the reading of a chat's messages passed in so it can be tested without
/// files. `read` returns the (role, text) of a chat's messages, or `None` when the chat is not
/// worth reading (too big, no history); a title can still match. `cancelled` is asked before every
/// chat, so a newer search stops an older one.
pub(crate) fn scan(
    mut chats: Vec<ChatSummary>,
    words: &[Vec<char>],
    via: &std::collections::HashMap<String, String>,
    limits: Limits,
    cancelled: &dyn Fn() -> bool,
    read: &dyn Fn(&ChatSummary) -> Option<Messages>,
) -> ChatSearch {
    chats.sort_by_key(|c| std::cmp::Reverse(c.updated_ms));
    let started = Instant::now();
    let mut scanned = 0usize;
    let mut partial = false;
    let mut hits = Vec::new();
    for chat in chats {
        if cancelled() {
            partial = true;
            break;
        }
        if hits.len() >= limits.max_hits {
            // Older chats were not looked at, so they may hold more matches.
            partial = true;
            break;
        }
        let title_match = title_matches(&chat.title, words);
        let mut found = None;
        if scanned >= limits.max_scanned || started.elapsed() >= limits.budget {
            partial = true;
        } else if let Some(messages) = read(&chat) {
            scanned += 1;
            found = messages
                .iter()
                .rev()
                .filter(|(role, _)| matches!(role, Role::User | Role::Assistant))
                .find_map(|(role, text)| match role {
                    // Without the hidden lines the model writes for Central (T-101, T-186).
                    Role::Assistant => snippet(&super::next_prompt::strip_reply(text), words),
                    _ => snippet(text, words),
                });
        }
        if title_match || found.is_some() {
            hits.push(ChatHit {
                via: via.get(&chat.id).cloned(),
                chat,
                title_match,
                snippet: found,
            });
        }
    }
    ChatSearch { hits, partial }
}

impl ChatsState {
    /// Searches titles and message text across every chat in the index.
    pub fn search(&self, query: &str, cancelled: &dyn Fn() -> bool) -> ChatSearch {
        let words = words(query);
        if words.is_empty() {
            return ChatSearch {
                hits: Vec::new(),
                partial: false,
            };
        }
        let index = self.list();
        let chats: Vec<ChatSummary> = index
            .folders
            .iter()
            .flat_map(|f| f.tools.iter().flat_map(|t| t.chats.iter().cloned()))
            .chain(index.loose.iter().cloned())
            .collect();
        // Codex files are found by walking the sessions folder, so it is walked once per
        // search, and only when a Codex chat is reached.
        let codex_files = std::cell::OnceCell::new();
        scan(chats, &words, &index.via, LIMITS, cancelled, &|chat| {
            if chat.tool == Tool::Codex {
                let files = codex_files
                    .get_or_init(|| super::codex::files_by_id(&super::codex_sessions(&self.roots)));
                let path = files.get(&chat.id)?;
                if !small_enough(path, MAX_CLAUDE_BYTES) {
                    return None;
                }
                let (messages, _) = super::codex::read_transcript_full(path).ok()?;
                return Some(messages.into_iter().map(|m| (m.role, m.text)).collect());
            }
            if !self.readable(chat) {
                return None;
            }
            let (messages, _) = self.read_raw_messages(chat.tool, &chat.id).ok()?;
            Some(messages.into_iter().map(|m| (m.role, m.text)).collect())
        })
    }

    /// Whether a chat's messages are worth reading for a search: a big chat file (any tool) is
    /// left to its title. Codex chats are checked in `search` itself, from one folder walk.
    fn readable(&self, chat: &ChatSummary) -> bool {
        let path = match chat.tool {
            Tool::ClaudeCode => self.claude_path(&chat.id),
            Tool::Hub => self.hub.file_path(&chat.id),
            Tool::Antigravity => super::agy_conversation_file(&self.roots, &chat.id),
            Tool::Grok => super::grok::find_dir(&self.roots.grok_sessions(), &chat.id)
                .map(|d| d.join("session.sqlite")),
            _ => return false,
        };
        let cap = if chat.tool == Tool::ClaudeCode {
            MAX_CLAUDE_BYTES
        } else {
            MAX_FILE_BYTES
        };
        path.is_some_and(|p| small_enough(&p, cap))
    }
}

/// Whether a chat file exists and is at most `cap` bytes, so a search may read it.
fn small_enough(path: &std::path::Path, cap: u64) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() <= cap)
}

/// Which search is the newest. Each Ctrl+K query takes a number; an older one sees it is no longer
/// the latest and stops, so typing quickly does not stack scans.
static LATEST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Ctrl+K (T-089): chats whose title or message text holds every word of `query`.
#[tauri::command]
pub async fn search_chats(app: tauri::AppHandle, query: String) -> Result<ChatSearch, String> {
    crate::guard::answered(async move {
        use std::sync::atomic::Ordering;
        use tauri::Manager;
        let mine = LATEST.fetch_add(1, Ordering::SeqCst) + 1;
        tauri::async_runtime::spawn_blocking(move || {
            app.state::<ChatsState>()
                .search(&query, &|| LATEST.load(Ordering::SeqCst) != mine)
        })
        .await
        .map_err(|e| format!("The chat search stopped unexpectedly: {e}."))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_or_blank_queries_search_nothing() {
        assert!(words("").is_empty());
        assert!(words("  a ").is_empty());
        assert_eq!(words("Stripe  Signature").len(), 2);
    }

    #[test]
    fn every_word_must_match_in_any_order_ignoring_case() {
        let w = words("signature STRIPE");
        assert!(title_matches("Verify the Stripe signature", &w));
        assert!(!title_matches("Verify the signature", &w));
    }

    #[test]
    fn snippet_is_one_trimmed_line_cut_with_ellipses() {
        let text = format!(
            "{}\nThe Stripe signature check compares the parsed body.\n{}",
            "x".repeat(200),
            "y".repeat(200)
        );
        let s = snippet(&text, &words("stripe signature")).unwrap();
        assert!(s.starts_with('…') && s.ends_with('…'), "{s}");
        assert!(s.contains("Stripe signature check"), "{s}");
        assert!(!s.contains('\n'));
        assert!(s.chars().count() < 200);
        assert_eq!(
            snippet("short Stripe line", &words("stripe")).as_deref(),
            Some("short Stripe line")
        );
        assert_eq!(snippet("nothing here", &words("stripe")), None);
    }

    #[test]
    fn snippet_is_safe_on_non_ascii_text() {
        let text = format!(
            "{}Ärger mit der Signatur {}",
            "é".repeat(90),
            "ü".repeat(90)
        );
        let s = snippet(&text, &words("signatur")).unwrap();
        assert!(s.contains("Signatur"));
    }

    // ---- the scan loop ----

    fn chat(id: &str, title: &str, updated: u64) -> ChatSummary {
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: id.into(),
            title: title.into(),
            folder: None,
            updated_ms: updated,
            thread: None,
            group_tool: None,
        }
    }

    fn run(
        chats: Vec<ChatSummary>,
        limits: Limits,
        cancelled: &dyn Fn() -> bool,
        body: &str,
    ) -> ChatSearch {
        scan(
            chats,
            &words("stripe signature"),
            &Default::default(),
            limits,
            cancelled,
            &|c| {
                if c.id.starts_with("big") {
                    return None;
                }
                Some(vec![
                    (Role::Tool, "stripe signature".into()),
                    (Role::Assistant, body.into()),
                ])
            },
        )
    }

    #[test]
    fn hits_come_newest_first_and_big_chats_match_by_title_only() {
        let chats = vec![
            chat("old", "Old chat", 1),
            chat("new", "New chat", 9),
            chat("big1", "Stripe signature notes", 5),
        ];
        let r = run(chats, LIMITS, &|| false, "check the Stripe signature");
        let ids: Vec<_> = r.hits.iter().map(|h| h.chat.id.as_str()).collect();
        assert_eq!(ids, vec!["new", "big1", "old"]);
        assert!(r.hits[1].snippet.is_none() && r.hits[1].title_match);
        // Tool steps are not searched, only what was said.
        assert!(
            r.hits[0]
                .snippet
                .as_deref()
                .unwrap()
                .contains("Stripe signature")
        );
        assert!(!r.partial);
    }

    #[test]
    fn stopping_at_the_hit_limit_says_older_chats_may_match() {
        let chats: Vec<_> = (0..10).map(|i| chat(&format!("c{i}"), "x", i)).collect();
        let limits = Limits {
            max_hits: 3,
            ..LIMITS
        };
        let r = run(chats, limits, &|| false, "the stripe signature");
        assert_eq!(r.hits.len(), 3);
        assert!(r.partial);
    }

    #[test]
    fn the_scanned_chat_cap_marks_the_rest_partial() {
        let chats: Vec<_> = (0..10).map(|i| chat(&format!("c{i}"), "x", i)).collect();
        let limits = Limits {
            max_scanned: 4,
            ..LIMITS
        };
        let r = run(chats, limits, &|| false, "the stripe signature");
        assert_eq!(r.hits.len(), 4);
        assert!(r.partial);
    }

    #[test]
    fn a_newer_search_stops_an_older_one() {
        let seen = std::cell::Cell::new(0);
        let chats: Vec<_> = (0..50).map(|i| chat(&format!("c{i}"), "x", i)).collect();
        let r = run(
            chats,
            LIMITS,
            &|| {
                seen.set(seen.get() + 1);
                seen.get() > 5
            },
            "the stripe signature",
        );
        assert!(r.hits.len() <= 5);
        assert!(r.partial);
    }

    #[test]
    fn an_empty_budget_reads_no_chat() {
        let chats = vec![chat("a", "x", 1), chat("b", "Stripe signature", 2)];
        let limits = Limits {
            budget: Duration::ZERO,
            ..LIMITS
        };
        let r = run(chats, limits, &|| false, "the stripe signature");
        assert!(r.partial);
        assert_eq!(r.hits.len(), 1);
        assert!(r.hits[0].snippet.is_none());
    }
}
