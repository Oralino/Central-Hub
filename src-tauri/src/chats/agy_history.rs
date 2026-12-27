//! Antigravity chat history (T-024). Each conversation is a SQLite file whose `steps` table
//! holds one protobuf `step_payload` per step; the app and the `agy` CLI use the same format.
//! There is no published schema, so this walks the protobuf wire format and reads only the
//! fields mapped on 2026-12-11 (see the T-024 ticket). Called by `ChatsState::transcript`.
//! Read-only: the file is opened with SQLITE_OPEN_READ_ONLY.

use std::collections::{HashSet, VecDeque};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::claude::{TRANSCRIPT_KEEP, Window};
use super::model::{Message, Role};

/// Step types (`steps.step_type`) the hub shows. Others (101 system or subagent messages,
/// 17 errors, 23) are left out.
const USER_INPUT: i64 = 14;
const AGENT_RESPONSE: i64 = 15;
const TOOL_STEP: i64 = 132;

/// Field paths inside `step_payload`.
const USER_TEXT: &[u32] = &[19, 2];
const AGENT_TEXT: &[u32] = &[20, 1];
const TOOL_NAME: &[u32] = &[5, 4, 2];
/// The tool call's arguments as JSON, beside its name (mapped 2026-12-15, T-121).
const TOOL_ARGS: &[u32] = &[5, 4, 3];
/// When the step was written, whole seconds since the Unix epoch (mapped 2026-12-22, T-149).
const STEP_SECONDS: &[u32] = &[5, 1, 1];

/// Tool steps carry the tool's whole output; the name sits in the first few hundred bytes,
/// so only this much of each tool payload is read.
const TOOL_PREFIX_BYTES: i64 = 8192;

/// Reads a conversation file into chat messages (the newest `TRANSCRIPT_KEEP`), and
/// whether older ones were left out. Steps it can't decode are skipped, not fatal.
pub fn read_transcript(path: &Path) -> Result<(Vec<Message>, bool), String> {
    read_transcript_inner(path, Some(Window::new(None, TRANSCRIPT_KEEP)))
        .map(|(messages, hidden)| (messages, hidden > 0))
}

/// The messages from index `from`, and how many older ones were left out (T-185).
pub fn read_transcript_from(
    path: &Path,
    from: Option<usize>,
) -> Result<(Vec<Message>, usize), String> {
    read_transcript_inner(path, Some(Window::new(from, TRANSCRIPT_KEEP)))
}

/// Reads every decoded message in a conversation file without `TRANSCRIPT_KEEP` truncation.
/// Called by `ChatsState::transcript` when slicing segments of a multi-segment thread.
pub fn read_transcript_full(path: &Path) -> Result<Vec<Message>, String> {
    read_transcript_inner(path, None).map(|(msgs, _)| msgs)
}

fn read_transcript_inner(
    path: &Path,
    keep: Option<Window>,
) -> Result<(Vec<Message>, usize), String> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    // Antigravity may be writing; wait a little rather than fail with SQLITE_BUSY.
    conn.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| e.to_string())?;
    let denied = denied_steps(&conn);
    let mut stmt = conn
        .prepare(
            "SELECT step_type, CASE WHEN step_type = ?1 THEN substr(step_payload, 1, ?2) \
             ELSE step_payload END, idx \
             FROM steps WHERE step_type IN (?3, ?4, ?1) AND step_format = 0 ORDER BY idx",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(
            rusqlite::params![TOOL_STEP, TOOL_PREFIX_BYTES, USER_INPUT, AGENT_RESPONSE],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, Option<Vec<u8>>>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            },
        )
        .map_err(|e| e.to_string())?;

    let mut out: VecDeque<Message> = VecDeque::new();
    let mut hidden = 0;
    for row in rows {
        let Ok((kind, Some(payload), idx)) = row else {
            continue;
        };
        let Some(mut message) = step_message(kind, &payload) else {
            continue;
        };
        message.denied = denied.contains(&idx);
        // An agent turn spans several response steps around its tool calls: join text
        // that follows text, as the Claude Code reader does.
        if let (Some(last), Role::Assistant) = (out.back_mut(), message.role)
            && last.role == Role::Assistant
        {
            last.text.push_str("\n\n");
            last.text.push_str(&message.text);
            continue;
        }
        out.push_back(message);
        if let Some(window) = keep
            && window.drops(out.len(), hidden)
        {
            out.pop_front();
            hidden += 1;
        }
    }
    Ok((out.into(), hidden))
}

/// The tool steps that ended because they weren't allowed (T-140): status 7 (failed) with
/// "denied" in the error details, as `agy` 1.6.2 saves a rejected request (read 2026-12-23).
/// Empty for a file without those columns. Called by `read_transcript_inner`.
fn denied_steps(conn: &Connection) -> HashSet<i64> {
    let sql = "SELECT idx FROM steps WHERE step_type = ?1 AND status = 7 \
               AND instr(error_details, CAST('denied' AS BLOB)) > 0";
    let Ok(mut stmt) = conn.prepare(sql) else {
        return HashSet::new();
    };
    stmt.query_map([TOOL_STEP], |r| r.get(0))
        .map(|rows| rows.filter_map(Result::ok).collect())
        .unwrap_or_default()
}

/// One step as a message, or None for steps with no text to show.
pub fn step_message(kind: i64, payload: &[u8]) -> Option<Message> {
    let (role, path) = match kind {
        USER_INPUT => (Role::User, USER_TEXT),
        AGENT_RESPONSE => (Role::Assistant, AGENT_TEXT),
        TOOL_STEP => (Role::Tool, TOOL_NAME),
        _ => return None,
    };
    let text = string_at(payload, path)?;
    // A message the hub sent carries the next-message note (T-101); show what the owner typed.
    let text = match role {
        Role::User => super::next_prompt::strip_note(&text).trim(),
        _ => text.trim(),
    };
    // A question asked with `ask_question` (T-121) reads back as the ` ```question ` block the
    // chat draws as a card, as it showed during the reply, instead of a tool line.
    // What Central told the agent after a denied step (T-140) isn't the owner's message.
    if role == Role::User && text.starts_with(crate::providers::antigravity_acp::DENIED_NOTE) {
        return None;
    }
    if role == Role::Tool && text == "ask_question" {
        let args = string_at(payload, TOOL_ARGS)
            .and_then(|a| serde_json::from_str::<serde_json::Value>(&a).ok())?;
        let block = crate::providers::chat_guide::question_block(
            &crate::providers::chat_guide::antigravity_questions(&args),
        );
        return (!block.is_empty()).then(|| Message::new(Role::Assistant, block.trim()));
    }
    (!text.is_empty()).then(|| {
        let mut m = Message::new(role, text);
        if role == Role::User {
            m.at_ms = number_at(payload, STEP_SECONDS).map(|s| s.saturating_mul(1000));
        }
        m
    })
}

/// The number (varint) at a field path, or None. Called by `step_message`.
fn number_at(buf: &[u8], path: &[u32]) -> Option<u64> {
    let (&last, parents) = path.split_last()?;
    let mut cur = buf;
    for &want in parents {
        cur = field(cur, want)?;
    }
    let mut at = 0;
    while at < cur.len() {
        let key = varint(cur, &mut at)?;
        match key & 7 {
            0 => {
                let value = varint(cur, &mut at)?;
                if key >> 3 == u64::from(last) {
                    return Some(value);
                }
            }
            1 => at = at.checked_add(8)?,
            2 => {
                let len = usize::try_from(varint(cur, &mut at)?).ok()?;
                at = at.checked_add(len)?;
            }
            5 => at = at.checked_add(4)?,
            _ => return None,
        }
    }
    None
}

/// The first string at a field path (`[19, 2]` = field 2 inside field 19), or None.
/// A length that runs past the buffer is clamped, so a payload cut short by
/// `TOOL_PREFIX_BYTES` still yields the fields that fit.
pub fn string_at(buf: &[u8], path: &[u32]) -> Option<String> {
    let mut cur = buf;
    for &want in path {
        cur = field(cur, want)?;
    }
    std::str::from_utf8(cur).ok().map(str::to_string)
}

/// The bytes of the first length-delimited field `want` at this level, or None.
fn field(buf: &[u8], want: u32) -> Option<&[u8]> {
    let mut i = 0;
    while i < buf.len() {
        let key = varint(buf, &mut i)?;
        let (num, wire) = (key >> 3, key & 7);
        match wire {
            0 => {
                varint(buf, &mut i)?;
            }
            1 => i = i.checked_add(8)?,
            5 => i = i.checked_add(4)?,
            2 => {
                let len = usize::try_from(varint(buf, &mut i)?).ok()?;
                let end = i.saturating_add(len).min(buf.len());
                if num == u64::from(want) {
                    return Some(&buf[i..end]);
                }
                i = end;
            }
            // Groups (3, 4) are not used by this format; anything else means it isn't protobuf.
            _ => return None,
        }
    }
    None
}

/// Reads a base-128 varint at `*i` and moves past it.
fn varint(buf: &[u8], i: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *buf.get(*i)?;
        *i += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod send_time_tests {
    use super::*;

    #[test]
    fn a_user_step_keeps_when_it_was_sent() {
        // Field 5 { 1 { 1: 100 } }, then field 19 { 2: "hi" }.
        let payload = [
            0x2a, 4, 0x0a, 2, 0x08, 100, 0x9a, 0x01, 4, 0x12, 2, b'h', b'i',
        ];
        let m = step_message(USER_INPUT, &payload).unwrap();
        assert_eq!((m.text.as_str(), m.at_ms), ("hi", Some(100_000)));
    }

    /// What Central tells the agent after a denied step isn't shown as the owner's words (T-140).
    #[test]
    fn a_denial_note_is_left_out() {
        let note = format!("{}No.", crate::providers::antigravity_acp::DENIED_NOTE);
        let mut payload = vec![0x9a, 0x01, note.len() as u8 + 2, 0x12, note.len() as u8];
        payload.extend(note.as_bytes());
        assert!(step_message(USER_INPUT, &payload).is_none());
    }

    #[test]
    fn only_a_failed_tool_step_that_was_denied_counts_as_denied() {
        let conn = Connection::open_in_memory().unwrap();
        assert!(denied_steps(&conn).is_empty(), "a file without the table");
        conn.execute_batch(
            "CREATE TABLE steps (idx INTEGER, step_type INTEGER, status INTEGER, error_details BLOB);
             INSERT INTO steps VALUES (1, 132, 7, CAST('permission denied' AS BLOB));
             INSERT INTO steps VALUES (2, 132, 7, CAST('exit code 1' AS BLOB));
             INSERT INTO steps VALUES (3, 132, 9, NULL);",
        )
        .unwrap();
        assert_eq!(denied_steps(&conn), HashSet::from([1]));
    }
}
