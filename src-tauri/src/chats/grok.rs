//! Grok Build chat history (T-230). The CLI keeps each chat in its own folder,
//! `~/.grok/agent-host/sessions/<id>/`: `meta.json`, `grok-session-model`, `usage.json` and
//! `session.sqlite`. In the database, table `cursorDiskKV` holds blobs under
//! `agentKv:blob:<sha256>`; the root blob is protobuf whose field 1 lists the message blobs, each
//! a JSON message. Layout probed on grok 2.0.31. Called by `ChatsState` and the chat search.
//! Read-only, apart from `delete_session`.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde_json::Value;

use super::claude::{TRANSCRIPT_KEEP, Window, shorten};
use super::model::{ChatSummary, Message, Role, Tool};
use crate::providers::{clip, exit_failure, step_summary, tool_detail};

/// Largest message or root blob read; a bigger one is left out.
const MAX_BLOB: i64 = 4 * 1024 * 1024;
/// Most messages followed from one root blob.
const MAX_REFS: usize = 100_000;
const MAX_META: u64 = 1024 * 1024;
const MAX_USAGE: u64 = 16 * 1024 * 1024;

/// The folder of the chat `id`, if Grok has it. Called by `ChatsState` (transcript, delete).
pub fn find_dir(sessions: &Path, id: &str) -> Option<PathBuf> {
    if !super::runs::valid_id(id) {
        return None;
    }
    Some(sessions.join(id)).filter(|d| d.join("meta.json").is_file())
}

/// A small text file, `None` when it is missing, unreadable or over `cap` bytes.
fn read_small(path: &Path, cap: u64) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > cap {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn read_meta(dir: &Path) -> Option<Value> {
    serde_json::from_str(&read_small(&dir.join("meta.json"), MAX_META)?).ok()
}

/// The model id Grok saved for the chat, if any.
fn saved_model(dir: &Path) -> Option<String> {
    let text = read_small(&dir.join("grok-session-model"), 200)?;
    Some(text.trim().to_string()).filter(|m| !m.is_empty())
}

/// Summaries by chat folder, kept while the sizes and times of its files are unchanged, so a
/// sidebar refresh reads only the chats that moved.
type SummaryCache = HashMap<PathBuf, ((u64, u64), Option<ChatSummary>)>;
static CACHE: Mutex<Option<SummaryCache>> = Mutex::new(None);

/// Newest change time and total size of the files a summary is read from.
fn stamp(dir: &Path) -> (u64, u64) {
    ["meta.json", "session.sqlite", "session.sqlite-wal"]
        .iter()
        .filter_map(|name| std::fs::metadata(dir.join(name)).ok())
        .fold((0, 0), |(t, len), m| {
            (t.max(modified_ms(&m)), len + m.len())
        })
}

fn modified_ms(m: &std::fs::Metadata) -> u64 {
    m.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

/// All chats in the sessions folder. A chat that can't be read adds to one warning (never its
/// content). Called by `ChatsState::list` and `collect_archived`.
pub fn scan(sessions: &Path, warnings: &mut Vec<String>) -> Vec<ChatSummary> {
    let dirs: Vec<PathBuf> = std::fs::read_dir(sessions)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.join("meta.json").is_file())
                .collect()
        })
        .unwrap_or_default();
    let mut out = Vec::new();
    let mut bad = 0;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    cache.retain(|p, _| p.parent() != Some(sessions) || dirs.contains(p));
    for dir in dirs {
        let now = stamp(&dir);
        if let Some((then, hit)) = cache.get(&dir)
            && *then == now
        {
            out.extend(hit.clone());
            continue;
        }
        match summarize(&dir) {
            Ok(found) => {
                cache.insert(dir, (now, found.clone()));
                out.extend(found);
            }
            Err(()) => bad += 1,
        }
    }
    if bad > 0 {
        warnings.push(format!("{bad} Grok chat(s) couldn't be read."));
    }
    out
}

/// One chat's row. A subagent's session has no title and no saved model, so it gives `None`, as
/// does a chat with nothing typed yet. Called by `scan`.
fn summarize(dir: &Path) -> Result<Option<ChatSummary>, ()> {
    let meta = read_meta(dir).ok_or(())?;
    let Some(id) = dir
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| super::runs::valid_id(n))
    else {
        return Ok(None);
    };
    let mut title = shorten(meta["title"].as_str().unwrap_or_default().trim(), 120);
    if title.is_empty() {
        if saved_model(dir).is_none() {
            return Ok(None);
        }
        let (messages, _) = read_transcript_full(dir).map_err(|_| ())?;
        let Some(first) = messages.iter().find(|m| m.role == Role::User) else {
            return Ok(None);
        };
        title = shorten(first.text.trim(), 120);
    }
    let folder = meta["workspacePaths"][0]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let updated_ms = meta["updatedAtMs"]
        .as_u64()
        .unwrap_or_else(|| std::fs::metadata(dir.join("meta.json")).map_or(0, |m| modified_ms(&m)));
    Ok(Some(ChatSummary {
        tool: Tool::Grok,
        id: id.to_string(),
        title,
        folder,
        updated_ms,
        thread: None,
        group_tool: None,
    }))
}

/// Every message of a chat, no `TRANSCRIPT_KEEP` cut, plus its model. Called by
/// `ChatsState::read_raw_messages` and the search.
pub fn read_transcript_full(dir: &Path) -> std::io::Result<(Vec<Message>, Option<String>)> {
    read_inner(dir, None).map(|(messages, _)| (messages, last_model(dir)))
}

/// The messages from index `from`, how many older ones were left out, and the model (T-185).
pub fn read_transcript_from(
    dir: &Path,
    from: Option<usize>,
) -> std::io::Result<(Vec<Message>, usize, Option<String>)> {
    read_inner(dir, Some(Window::new(from, TRANSCRIPT_KEEP)))
        .map(|(messages, hidden)| (messages, hidden, last_model(dir)))
}

/// The model the chat runs on, as Grok saved it.
pub fn last_model(dir: &Path) -> Option<String> {
    saved_model(dir)
}

/// A blob's bytes by its hex hash; `None` when it is missing, unreadable or over `MAX_BLOB`.
fn blob(conn: &Connection, hash: &str) -> Option<Vec<u8>> {
    conn.query_row(
        "SELECT value FROM cursorDiskKV WHERE key = ?1 AND length(CAST(value AS BLOB)) <= ?2",
        rusqlite::params![format!("agentKv:blob:{hash}"), MAX_BLOB],
        |r| Ok(r.get_ref(0)?.as_bytes().ok().map(<[u8]>::to_vec)),
    )
    .optional()
    .ok()
    .flatten()
    .flatten()
}

/// The hashes in the root blob's repeated field 1, in order. A payload that stops making sense
/// ends the list there. Called by `read_inner`.
fn message_hashes(root: &[u8]) -> Vec<String> {
    use super::agy_history::varint;
    let mut out = Vec::new();
    let mut at = 0;
    while at < root.len() && out.len() < MAX_REFS {
        let Some(key) = varint(root, &mut at) else {
            break;
        };
        let skip = match key & 7 {
            0 => varint(root, &mut at).map(|_| 0),
            1 => Some(8),
            5 => Some(4),
            2 => varint(root, &mut at).and_then(|n| usize::try_from(n).ok()),
            _ => None,
        };
        let Some(end) = skip.and_then(|n| at.checked_add(n)) else {
            break;
        };
        if key == 0x0a
            && let Some(hash) = root.get(at..end).filter(|h| h.len() == 32)
        {
            out.push(hash.iter().map(|b| format!("{b:02x}")).collect());
        }
        at = end;
    }
    out
}

/// A chat's messages in order, windowed by `keep`. A missing or odd message blob is skipped; a
/// missing database or root blob is an error. Called by the two transcript readers.
fn read_inner(dir: &Path, keep: Option<Window>) -> std::io::Result<(Vec<Message>, usize)> {
    use std::io::Error;
    let meta = read_meta(dir).ok_or_else(|| Error::other("meta.json can't be read"))?;
    let root = meta["latestRootBlobIdHex"].as_str().unwrap_or_default();
    if root.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let conn = Connection::open_with_flags(
        dir.join("session.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(Error::other)?;
    // Grok may be writing; wait a little rather than fail with SQLITE_BUSY.
    conn.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(Error::other)?;
    let root = blob(&conn, root).ok_or_else(|| Error::other("the chat's index is missing"))?;

    let mut out: VecDeque<Message> = VecDeque::new();
    let mut hidden = 0;
    for hash in message_hashes(&root) {
        let Some(v) = blob(&conn, &hash).and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        else {
            continue;
        };
        let role = v["role"].as_str().unwrap_or_default();
        let parts = match &v["content"] {
            Value::Array(parts) => parts.clone(),
            Value::String(text) => vec![serde_json::json!({ "type": "text", "text": text })],
            _ => continue,
        };
        for part in &parts {
            let msg = match (role, part["type"].as_str()) {
                ("user", Some("text")) => user_message(part["text"].as_str().unwrap_or_default()),
                ("assistant", Some("text")) => text_message(Role::Assistant, part["text"].as_str()),
                ("assistant", Some("reasoning")) => {
                    text_message(Role::Thinking, part["text"].as_str())
                }
                ("assistant", Some("tool-call")) => tool_call(part),
                ("tool", Some("tool-result")) => {
                    finish_step(&mut out, part, &v["providerOptions"]);
                    None
                }
                _ => None,
            };
            let Some(msg) = msg else {
                continue;
            };
            out.push_back(msg);
            if keep.is_some_and(|w| w.drops(out.len(), hidden)) {
                out.pop_front();
                hidden += 1;
            }
        }
    }
    Ok((out.into(), hidden))
}

fn text_message(role: Role, text: Option<&str>) -> Option<Message> {
    let text = text?.trim();
    (!text.is_empty()).then(|| Message::new(role, text))
}

/// What the person typed: the `<user_query>` of a user part. Parts without one are Grok's own
/// context, and "[Central] " queries were written by Central; both give `None`.
fn user_message(text: &str) -> Option<Message> {
    let (before, rest) = text.split_once("<user_query>")?;
    let query = rest.rsplit_once("</user_query>").map_or(rest, |(q, _)| q);
    let query = super::next_prompt::strip_note(query.trim()).trim();
    if query.is_empty() || query.starts_with("[Central] ") {
        return None;
    }
    let mut m = Message::new(Role::User, query);
    m.at_ms = before
        .split_once("<timestamp>")
        .and_then(|(_, t)| t.split_once("</timestamp>"))
        .and_then(|(t, _)| sent_ms(t));
    Some(m)
}

/// Grok's `Friday, Jan 1, 2027, 5:42 PM (UTC-5)` as milliseconds since the Unix epoch.
fn sent_ms(text: &str) -> Option<u64> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let mut words = text
        .split([' ', ',', '(', ')'])
        .filter(|w| !w.is_empty())
        .skip(1);
    let month = words.next()?;
    let month = MONTHS.iter().position(|m| month.starts_with(m))? + 1;
    let day: u32 = words.next()?.parse().ok()?;
    let year: u32 = words.next()?.parse().ok()?;
    let (hour, minute) = words.next()?.split_once(':')?;
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    let hour = hour % 12 + if words.next()? == "PM" { 12 } else { 0 };
    let offset = words.next()?.strip_prefix("UTC")?;
    let sign = if offset.starts_with('-') { '-' } else { '+' };
    let offset = offset.trim_start_matches(['+', '-']);
    let (oh, om) = offset.split_once(':').unwrap_or((offset, "0"));
    let oh: u32 = if oh.is_empty() { 0 } else { oh.parse().ok()? };
    let om: u32 = om.parse().ok()?;
    super::antigravity::parse_time(&format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:00{sign}{oh:02}:{om:02}"
    ))
}

/// A tool call as a step, or a plan as reply text. Grok reaches some tools through
/// `CallDynamicTool`, which is shown as the tool it calls.
fn tool_call(part: &Value) -> Option<Message> {
    let mut name = part["toolName"].as_str().filter(|n| !n.is_empty())?;
    let mut args = &part["args"];
    if name == "CallDynamicTool"
        && let Some(inner) = args["toolName"].as_str().filter(|n| !n.is_empty())
    {
        name = inner;
        args = &args["arguments"];
    }
    if name == "CreatePlan" {
        return text_message(Role::Assistant, args["plan"].as_str());
    }
    let mut m = Message::tool(
        crate::providers::grok_acp::step_name(name),
        clip(&tool_detail(args)),
    );
    m.summary = step_summary(args);
    m.call_id = part["toolCallId"].as_str().map(str::to_string);
    Some(m)
}

/// Marks the step a result belongs to as refused, or failed with its exit code and output.
fn finish_step(out: &mut VecDeque<Message>, part: &Value, options: &Value) {
    let Some(id) = part["toolCallId"].as_str() else {
        return;
    };
    let Some(step) = out
        .iter_mut()
        .rev()
        .find(|m| m.call_id.as_deref() == Some(id))
    else {
        return;
    };
    let outcome = &options["cursor"]["highLevelToolCallResult"]["outputDigest"];
    let result = part["result"].as_str().unwrap_or_default();
    step.denied = ["rejected", "permissionDenied", "writePermissionDenied"]
        .iter()
        .any(|k| !outcome[*k].is_null())
        || result.starts_with("Rejected:");
    if step.text == "Bash"
        && let Some(rest) = result.strip_prefix("exit: ")
    {
        let (code, output) = rest.split_once('\n').unwrap_or((rest, ""));
        step.failed = code
            .trim()
            .parse::<i64>()
            .ok()
            .filter(|c| *c != 0)
            .map(|c| exit_failure(c, output));
    }
}

/// A Grok chat's usage from `usage.json`, one entry per turn. Grok counts cached input inside
/// `inputTokens`, so it is taken out. It saves no turn start or length. `None` when the file
/// can't be read. Called by `stats::stats_of`.
pub fn read_session_totals(dir: &Path) -> Option<super::stats::SessionTotals> {
    use super::stats::{MessageUsage, SessionTotals, TurnStat};
    use crate::providers::Usage;
    let v: Value = serde_json::from_str(&read_small(&dir.join("usage.json"), MAX_USAGE)?).ok()?;
    let mut out = SessionTotals::default();
    for turn in v["turns"].as_array()? {
        let get = |k: &str| turn[k].as_u64().unwrap_or(0);
        let cached = get("cachedReadTokens");
        let usage = Usage {
            input_tokens: get("inputTokens").saturating_sub(cached),
            output_tokens: get("outputTokens"),
            cache_read_tokens: cached,
            cache_write_tokens: 0,
        };
        let ms = turn["endedAt"]
            .as_str()
            .and_then(super::antigravity::parse_time)
            .unwrap_or(0);
        out.turns.push(TurnStat {
            tokens: usage.input_tokens.saturating_add(usage.output_tokens),
            started_ms: ms,
            busy_ms: 0,
        });
        out.messages.push(MessageUsage {
            model: turn["primaryModelId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            ms,
            usage,
            first_in_turn: true,
        });
        let total = &mut out.usage;
        total.input_tokens = total.input_tokens.saturating_add(usage.input_tokens);
        total.output_tokens = total.output_tokens.saturating_add(usage.output_tokens);
        total.cache_read_tokens = total.cache_read_tokens.saturating_add(cached);
    }
    Some(out)
}

/// Permanently deletes one chat's folder. Only a real folder directly inside `sessions`, with a
/// valid id as its name and a `meta.json` in it; links are refused. `meta.json` goes last, so a
/// delete stopped by a locked file can be retried. Called by `ChatsState::delete_chat`.
pub fn delete_session(sessions: &Path, id: &str) -> Result<(), String> {
    use super::composer::is_link;
    if !super::runs::valid_id(id) {
        return Err("This chat's id isn't valid.".into());
    }
    let dir = sessions.join(id);
    if std::fs::symlink_metadata(&dir).is_err() {
        return Ok(());
    }
    if is_link(&dir) || is_link(sessions) {
        return Err("Refused: chat folder is a link.".into());
    }
    let failed = |e: std::io::Error| {
        format!("Couldn't delete this chat's files (is Grok still using them?): {e}.")
    };
    let root = std::fs::canonicalize(sessions).map_err(failed)?;
    let real = std::fs::canonicalize(&dir).map_err(failed)?;
    let meta = real.join("meta.json");
    if real.parent() != Some(root.as_path()) || is_link(&meta) || !meta.is_file() {
        return Err("Refused: not a chat folder inside Grok's sessions.".into());
    }
    for entry in std::fs::read_dir(&real).map_err(failed)? {
        let entry = entry.map_err(failed)?;
        if entry.file_name() == "meta.json" {
            continue;
        }
        let path = entry.path();
        // A link is removed itself, never followed.
        if entry.file_type().map_err(failed)?.is_dir() {
            std::fs::remove_dir_all(&path).map_err(failed)?;
        } else {
            std::fs::remove_file(&path)
                .or_else(|_| std::fs::remove_dir(&path))
                .map_err(failed)?;
        }
    }
    std::fs::remove_file(&meta).map_err(failed)?;
    std::fs::remove_dir(&real).map_err(failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-2222-3333-4444-555555555555";

    /// A made-up session folder: the messages as blobs, plus a root that lists them in order.
    /// `gap` adds a reference to a blob that doesn't exist.
    fn write(sessions: &Path, id: &str, title: Value, messages: &[Value], gap: bool) -> PathBuf {
        let dir = sessions.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let conn = Connection::open(dir.join("session.sqlite")).unwrap();
        conn.execute_batch("CREATE TABLE cursorDiskKV (key TEXT UNIQUE, value BLOB)")
            .unwrap();
        let put = |n: u8, value: &[u8]| {
            let key = format!("agentKv:blob:{}", format!("{n:02x}").repeat(32));
            conn.execute(
                "INSERT INTO cursorDiskKV VALUES (?1, ?2)",
                rusqlite::params![key, value],
            )
            .unwrap();
        };
        let mut root = Vec::new();
        for (i, m) in messages.iter().enumerate() {
            let n = i as u8 + 1;
            put(n, m.to_string().as_bytes());
            root.extend([0x0a, 32]);
            root.extend([n; 32]);
        }
        if gap {
            root.extend([0x0a, 32]);
            root.extend([200; 32]);
        }
        // Another field after the list is passed over.
        root.extend([0x12, 1, b'x']);
        put(255, &root);
        let meta = serde_json::json!({
            "sessionId": id, "title": title, "updatedAtMs": 1000,
            "workspacePaths": ["C:\\Work\\app"], "latestRootBlobIdHex": "ff".repeat(32),
        });
        std::fs::write(dir.join("meta.json"), meta.to_string()).unwrap();
        dir
    }

    fn messages() -> Vec<Value> {
        use serde_json::json;
        let text = |t: &str| json!([{ "type": "text", "text": t }]);
        vec![
            json!({"role": "system", "content": "instructions"}),
            json!({"role": "user", "content": "<user_info>OS</user_info>"}),
            json!({"role": "user", "content": text(
                "<timestamp>Friday, Jan 1, 2027, 5:42 PM (UTC-5)</timestamp>\n<user_query>\nMake a.txt\n</user_query>")}),
            json!({"role": "assistant", "content": [
                {"type": "reasoning", "text": ""},
                {"type": "text", "text": "On it."},
                {"type": "tool-call", "toolCallId": "a", "toolName": "StrReplace", "args": {"path": "a.txt"}},
                {"type": "tool-call", "toolCallId": "b", "toolName": "Shell", "args": {"command": "exit 3"}},
                {"type": "tool-call", "toolCallId": "c", "toolName": "CallDynamicTool",
                 "args": {"toolName": "Delete", "arguments": {"path": "b.txt"}}},
            ]}),
            json!({"role": "tool", "content": [{"type": "tool-result", "toolCallId": "b", "result": "exit: 3\nboom"}]}),
            json!({"role": "tool", "content": [{"type": "tool-result", "toolCallId": "c", "result": "Rejected: no"}]}),
            json!({"role": "user", "content": text("<user_query>[Central] denied</user_query>")}),
            json!({"role": "assistant", "content": [
                {"type": "tool-call", "toolCallId": "d", "toolName": "CreatePlan", "args": {"plan": "# Plan"}},
            ]}),
        ]
    }

    #[test]
    fn lists_chats_with_title_folder_and_leaves_out_sub_agents() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), ID, "My chat".into(), &messages(), false);
        // No title, but a saved model: titled by the first message.
        let untitled = write(dir.path(), "untitled", Value::Null, &messages(), false);
        std::fs::write(untitled.join("grok-session-model"), "grok-4.7\n").unwrap();
        // No title and no model: a subagent's session.
        write(dir.path(), "sub", Value::Null, &messages(), false);
        let mut warnings = Vec::new();
        let mut chats = scan(dir.path(), &mut warnings);
        chats.sort_by(|a, b| a.id.cmp(&b.id));
        assert!(warnings.is_empty());
        let rows: Vec<_> = chats
            .iter()
            .map(|c| (c.id.as_str(), c.title.as_str()))
            .collect();
        assert_eq!(rows, [(ID, "My chat"), ("untitled", "Make a.txt")]);
        assert_eq!(chats[0].tool, Tool::Grok);
        assert_eq!(chats[0].folder.as_deref(), Some("C:\\Work\\app"));
        assert_eq!(chats[0].updated_ms, 1000);
        assert!(scan(&dir.path().join("missing"), &mut warnings).is_empty());
    }

    #[test]
    fn reads_messages_in_order_without_hidden_text_and_skips_a_missing_blob() {
        let root = tempfile::tempdir().unwrap();
        let dir = write(root.path(), ID, "t".into(), &messages(), true);
        let (all, model) = read_transcript_full(&dir).unwrap();
        assert!(model.is_none());
        let seen: Vec<_> = all.iter().map(|m| (m.role, m.text.as_str())).collect();
        assert_eq!(
            seen,
            [
                (Role::User, "Make a.txt"),
                (Role::Assistant, "On it."),
                (Role::Tool, "Edit"),
                (Role::Tool, "Bash"),
                (Role::Tool, "Delete"),
                (Role::Assistant, "# Plan"),
            ]
        );
        assert_eq!(
            all[0].at_ms,
            sent_ms("Friday, Jan 1, 2027, 10:42 PM (UTC+0)")
        );
        assert!(all[0].at_ms.is_some());
        assert_eq!(all[2].detail.as_deref(), Some("a.txt"));
        assert_eq!(all[3].failed.as_deref(), Some("Exit code 3\nboom"));
        assert!(all[4].denied && !all[3].denied);
        let (tail, hidden, _) = read_transcript_from(&dir, Some(4)).unwrap();
        assert_eq!((tail.len(), hidden), (2, 4));
    }

    #[test]
    fn a_missing_index_is_an_error() {
        let root = tempfile::tempdir().unwrap();
        let dir = write(root.path(), ID, "t".into(), &[], false);
        std::fs::remove_file(dir.join("session.sqlite")).unwrap();
        assert!(read_transcript_full(&dir).is_err());
    }

    #[test]
    fn usage_has_one_turn_each_with_cached_input_taken_out() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read_session_totals(dir.path()).is_none());
        std::fs::write(
            dir.path().join("usage.json"),
            r#"{"turns":[{"endedAt":"2027-01-01T22:42:19.370393100+00:00","inputTokens":100,
            "outputTokens":7,"cachedReadTokens":60,"primaryModelId":"grok-4.7"}]}"#,
        )
        .unwrap();
        let t = read_session_totals(dir.path()).unwrap();
        assert_eq!(t.turns.len(), 1);
        assert_eq!(
            (
                t.usage.input_tokens,
                t.usage.output_tokens,
                t.usage.cache_read_tokens
            ),
            (40, 7, 60)
        );
        assert_eq!(t.messages[0].model, "grok-4.7");
        assert!(t.messages[0].ms > 0);
    }

    #[test]
    fn deletes_only_a_chat_folder_inside_the_sessions_folder() {
        let root = tempfile::tempdir().unwrap();
        let sessions = root.path().join("sessions");
        let dir = write(&sessions, ID, "t".into(), &[], false);
        let outside = write(root.path(), "outside", "t".into(), &[], false);
        assert!(delete_session(&sessions, "../outside").is_err());
        std::fs::create_dir_all(sessions.join("other")).unwrap();
        assert!(delete_session(&sessions, "other").is_err(), "no meta.json");
        // A junction to a folder elsewhere (needs no special right, unlike a symlink).
        #[cfg(windows)]
        {
            let link = sessions.join("linked");
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&outside)
                .output()
                .unwrap();
            assert!(made.status.success());
            assert!(delete_session(&sessions, "linked").is_err());
        }
        assert!(outside.join("meta.json").is_file());
        delete_session(&sessions, ID).unwrap();
        assert!(!dir.exists());
        delete_session(&sessions, ID).unwrap();
    }
}
