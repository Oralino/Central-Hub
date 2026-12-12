//! Antigravity history scanner (T-009). Reads the `conversation_summaries` table of the
//! app's and the CLI's SQLite files, read-only. Called by `ChatsState::list`.
//! Transcripts are protobuf blobs in per-conversation files and are not decoded, so only
//! titles, times and workspaces are used. Subagent conversations (`nesting_depth > 0`)
//! and archived conversations are left out.

use std::collections::HashMap;
use std::path::Path;

use rusqlite::{Connection, OpenFlags};

use super::claude::shorten;
use super::model::{ChatSummary, Tool};

/// One summary database: the Antigravity app's or the `agy` CLI's.
/// Returns the chats plus how many rows couldn't be read.
pub fn read_db(path: &Path) -> Result<(Vec<ChatSummary>, usize), String> {
    read_db_mode(path, false)
}

fn read_db_mode(path: &Path, archived_only: bool) -> Result<(Vec<ChatSummary>, usize), String> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| e.to_string())?;
    // Antigravity may be writing; wait a little rather than fail with SQLITE_BUSY.
    conn.busy_timeout(std::time::Duration::from_secs(2))
        .map_err(|e| e.to_string())?;
    // Older DBs or minimal test fixtures may lack conversations_fts or nesting_depth.
    let mut stmt = if archived_only {
        let sql = "SELECT conversation_id, title, preview, last_modified_time, workspace_uris \
                   FROM conversation_summaries \
                   WHERE nesting_depth = 0 \
                     AND conversation_id IN (SELECT conversation_id FROM conversations_fts WHERE archived IN (1, '1'))";
        match conn.prepare(sql) {
            Ok(s) => s,
            Err(_) => return Ok((Vec::new(), 0)),
        }
    } else {
        let sql_active_nested = "SELECT conversation_id, title, preview, last_modified_time, workspace_uris \
             FROM conversation_summaries \
             WHERE nesting_depth = 0 \
               AND conversation_id NOT IN (SELECT conversation_id FROM conversations_fts WHERE archived IN (1, '1'))";
        let sql_nested = "SELECT conversation_id, title, preview, last_modified_time, workspace_uris \
                          FROM conversation_summaries WHERE nesting_depth = 0";
        let sql_all = "SELECT conversation_id, title, preview, last_modified_time, workspace_uris \
                       FROM conversation_summaries";
        conn.prepare(sql_active_nested)
            .or_else(|_| conn.prepare(sql_nested))
            .or_else(|_| conn.prepare(sql_all))
            .map_err(|e| e.to_string())?
    };
    let rows = stmt
        .query_map([], |r| {
            Ok((text(r, 0), text(r, 1), text(r, 2), text(r, 3), text(r, 4)))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut bad = 0;
    for row in rows {
        let Ok((id, title, preview, time, uris)) = row else {
            bad += 1;
            continue;
        };
        if id.is_empty() {
            continue;
        }
        let title = if !title.trim().is_empty() {
            shorten(&title, 120)
        } else if !preview.trim().is_empty() {
            shorten(&preview, 60)
        } else {
            "Untitled chat".into()
        };
        out.push(ChatSummary {
            tool: Tool::Antigravity,
            id,
            title,
            folder: first_workspace(&uris),
            updated_ms: parse_time(&time).unwrap_or(0),
            thread: None,
            group_tool: None,
        });
    }
    Ok((out, bad))
}

/// Any column as text, whatever SQLite type it was stored with (NULL is empty).
fn text(r: &rusqlite::Row, i: usize) -> String {
    use rusqlite::types::ValueRef;
    match r.get_ref(i) {
        Ok(ValueRef::Text(t) | ValueRef::Blob(t)) => String::from_utf8_lossy(t).into_owned(),
        Ok(ValueRef::Integer(n)) => n.to_string(),
        Ok(ValueRef::Real(f)) => f.to_string(),
        Ok(ValueRef::Null) | Err(_) => String::new(),
    }
}

/// Both databases merged by conversation id (the newest row wins). A missing file is
/// skipped; one that can't be read adds a warning.
pub fn scan(dbs: &[&Path], warnings: &mut Vec<String>) -> Vec<ChatSummary> {
    scan_mode(dbs, false, warnings)
}

/// Archived conversations from both databases (`conversations_fts.archived IN (1, '1')`),
/// merged by conversation id.
pub fn scan_archived(dbs: &[&Path], warnings: &mut Vec<String>) -> Vec<ChatSummary> {
    scan_mode(dbs, true, warnings)
}

fn scan_mode(dbs: &[&Path], archived_only: bool, warnings: &mut Vec<String>) -> Vec<ChatSummary> {
    let mut by_id: HashMap<String, ChatSummary> = HashMap::new();
    for db in dbs {
        if !db.is_file() {
            continue;
        }
        match read_db_mode(db, archived_only) {
            Ok((chats, bad)) => {
                if bad > 0 {
                    warnings.push(format!(
                        "{bad} Antigravity chats in {} couldn't be read.",
                        db.display()
                    ));
                }
                for chat in chats {
                    match by_id.get(&chat.id) {
                        Some(old) if old.updated_ms >= chat.updated_ms => {}
                        _ => {
                            by_id.insert(chat.id.clone(), chat);
                        }
                    }
                }
            }
            Err(e) => warnings.push(format!(
                "Couldn't read Antigravity chats from {}: {e}",
                db.display()
            )),
        }
    }
    by_id.into_values().collect()
}

/// Updates the archive flag in Antigravity's `conversations_fts` table when writable,
/// creating a one-time `.bak` snapshot first. Returns `Ok(true)` if any row changed,
/// `Ok(false)` if no DB had that row in `conversations_fts`, or `Err` if a matching DB
/// couldn't be updated (e.g. locked by the Antigravity app).
pub fn set_conversation_archived(dbs: &[&Path], id: &str, archived: bool) -> Result<bool, String> {
    let val = if archived { 1i64 } else { 0i64 };
    let mut updated = false;
    let mut last_err: Option<String> = None;
    for db in dbs {
        if !db.is_file() {
            continue;
        }
        // Check read-only first so we never create a backup or take a write lock unless needed.
        let needs_update = {
            let Ok(ro) = Connection::open_with_flags(
                db,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            ) else {
                continue;
            };
            let _ = ro.busy_timeout(std::time::Duration::from_secs(2));
            let cur: Result<i64, _> = ro.query_row(
                "SELECT CAST(archived AS INTEGER) FROM conversations_fts WHERE conversation_id = ?1 LIMIT 1",
                [id],
                |r| r.get(0),
            );
            match cur {
                Ok(v) if v == val => {
                    updated = true;
                    false
                }
                Ok(_) => true,
                Err(_) => false,
            }
        };
        if !needs_update {
            continue;
        }
        let conn = match Connection::open_with_flags(
            db,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        ) {
            Ok(c) => c,
            Err(e) => {
                last_err = Some(e.to_string());
                continue;
            }
        };
        if let Err(e) = conn.busy_timeout(std::time::Duration::from_secs(2)) {
            last_err = Some(e.to_string());
            continue;
        }
        // Keep a one-time consistent SQLite backup before modifying an external DB.
        let bak = db.with_extension("vscdb.bak");
        if !bak.exists() {
            let _ = conn.execute("VACUUM INTO ?1", [bak.to_string_lossy()]);
        }
        match conn.execute(
            "UPDATE conversations_fts SET archived = ?1 WHERE conversation_id = ?2",
            rusqlite::params![val, id],
        ) {
            Ok(changes) if changes > 0 => updated = true,
            Ok(_) => {}
            Err(e) => last_err = Some(e.to_string()),
        }
    }
    if !updated && let Some(e) = last_err {
        return Err(format!(
            "Antigravity's database is busy or read-only ({e})."
        ));
    }
    Ok(updated)
}

/// First `file:` URI of a JSON list, as a Windows path (`file:///c%3A/x` -> `C:\x`).
pub fn first_workspace(uris: &str) -> Option<String> {
    let list: Vec<String> = serde_json::from_str(uris).ok()?;
    let uri = list.into_iter().next()?;
    let mut path = if let Some(rest) = uri.strip_prefix("file:///") {
        percent_decode(rest).replace('/', "\\")
    } else {
        // UNC share: file://server/share/x -> \\server\share\x
        let rest = uri.strip_prefix("file://")?;
        format!("\\\\{}", percent_decode(rest).replace('/', "\\"))
    };
    // Upper-case the drive letter so the same folder from two tools groups together nicely.
    if path.len() >= 2 && path.as_bytes()[1] == b':' {
        path.replace_range(0..1, &path[0..1].to_ascii_uppercase());
    }
    while path.len() > 3 && path.ends_with('\\') {
        path.pop();
    }
    (!path.is_empty()).then_some(path)
}

/// Decodes `%xx`; a malformed escape is kept as written rather than losing the path.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `2026-11-30 04:17:05.1071503+00:00` (also `T` and `Z` forms) to Unix milliseconds.
pub fn parse_time(s: &str) -> Option<u64> {
    let s = s.trim();
    let num = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
    let (h, mi, sec) = (num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let mut rest = &s[19..];
    let mut millis = 0i64;
    if let Some(frac) = rest.strip_prefix('.') {
        let digits: String = frac.chars().take_while(|c| c.is_ascii_digit()).collect();
        let ms: String = digits.chars().chain("000".chars()).take(3).collect();
        millis = ms.parse().ok()?;
        rest = &frac[digits.len()..];
    }
    let offset_min = match rest.as_bytes().first() {
        None | Some(b'Z') => 0,
        Some(sign @ (b'+' | b'-')) => {
            let oh: i64 = rest.get(1..3)?.parse().ok()?;
            let om: i64 = rest.get(4..6)?.parse().ok()?;
            let m = oh * 60 + om;
            if *sign == b'-' { -m } else { m }
        }
        _ => return None,
    };
    let days = days_from_civil(y, mo, d);
    let secs = days * 86_400 + h * 3600 + mi * 60 + sec - offset_min * 60;
    u64::try_from(secs * 1000 + millis).ok()
}

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's algorithm).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
