//! Codex chat history (T-108). Codex saves each chat as one JSONL file,
//! `<codex home>/sessions/YYYY/MM/DD/rollout-<time>-<id>.jsonl`. This module lists those files
//! as chats and reads one into messages; both are read-only and called by `ChatsState`
//! (`list`, `transcript`) and by the chat search. Layout checked against codex 0.177.4: the
//! first line is `session_meta` (id, folder), people's messages are `event_msg` lines whose
//! `payload.item.type` is `UserMessage` or `AgentMessage`, and tool calls are `response_item`
//! lines of type `custom_tool_call` or `function_call`. Everything else (the model's
//! instructions, reasoning, token counts) is left out.

use std::collections::HashMap;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;

use super::claude::{TRANSCRIPT_KEEP, Window, shorten};
use super::model::{ChatSummary, Message, Role, Tool};
use crate::providers::Effort;

/// Longest line read; Codex writes its whole instruction set into a few lines, never this much.
const MAX_LINE: usize = 4 * 1024 * 1024;

/// How many lines to read from the top of a file to find a chat's first message (title).
const TITLE_SCAN_LINES: usize = 80;

const NEWLINE: u8 = b'\n';

/// Reads the next line into `buf` (cleared first), never holding more than `MAX_LINE` bytes: a
/// longer line is read through to its end and reported as `Ok(Some(false))` so the caller skips
/// it. `Ok(None)` at the end of the file. One odd file can't use unbounded memory.
fn next_line<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> std::io::Result<Option<bool>> {
    buf.clear();
    let n = reader
        .by_ref()
        .take(MAX_LINE as u64 + 1)
        .read_until(NEWLINE, buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE && buf.last() != Some(&NEWLINE) {
        let mut scratch = Vec::new();
        loop {
            scratch.clear();
            let m = reader
                .by_ref()
                .take(MAX_LINE as u64)
                .read_until(NEWLINE, &mut scratch)?;
            if m == 0 || scratch.last() == Some(&NEWLINE) {
                break;
            }
        }
        buf.clear();
        return Ok(Some(false));
    }
    Ok(Some(true))
}

/// Summaries by file, kept while the file's size and time are unchanged, so a sidebar refresh
/// reads only the chats that moved. Never holds message text beyond the title.
type SummaryCache = HashMap<PathBuf, (u64, u64, Option<ChatSummary>)>;
static CACHE: Mutex<Option<SummaryCache>> = Mutex::new(None);

/// Every session file under `<sessions>/YYYY/MM/DD/`, newest folders first. Missing folders
/// give an empty list.
pub(crate) fn session_files(sessions: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for year in sub_dirs(sessions) {
        for month in sub_dirs(&year) {
            for day in sub_dirs(&month) {
                let Ok(rd) = std::fs::read_dir(&day) else {
                    continue;
                };
                for e in rd.flatten() {
                    let p = e.path();
                    let name = e.file_name().to_string_lossy().into_owned();
                    if name.starts_with("rollout-") && name.ends_with(".jsonl") && p.is_file() {
                        out.push(p);
                    }
                }
            }
        }
    }
    out
}

fn sub_dirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default()
}

/// The chat id a session file belongs to: the 36-character UUID that ends the file name
/// (`rollout-<time>-<uuid>.jsonl`), taken whole so a part of an id never matches.
fn file_id(p: &Path) -> Option<String> {
    let stem = p.file_stem()?.to_string_lossy();
    (stem.len() > 37 && stem.is_char_boundary(stem.len() - 36))
        .then(|| stem[stem.len() - 36..].to_string())
}

/// The file of one chat, found by its id. Walks the sessions folder; callers that look up
/// many chats use `files_by_id` instead.
pub fn find_file(sessions: &Path, id: &str) -> Option<PathBuf> {
    session_files(sessions)
        .into_iter()
        .find(|p| file_id(p).as_deref() == Some(id))
}

/// Every session file by its chat id, from one walk of the sessions folder. Called by the
/// Ctrl+K search, which would otherwise walk the folder once per Codex chat.
pub fn files_by_id(sessions: &Path) -> HashMap<String, PathBuf> {
    session_files(sessions)
        .into_iter()
        .filter_map(|p| Some((file_id(&p)?, p)))
        .collect()
}

/// All chats in the sessions folder. A file that can't be read adds one warning (never
/// its content); sub-agent sessions are left out, as the sidebar shows people's chats.
pub fn scan(sessions: &Path, warnings: &mut Vec<String>) -> Vec<ChatSummary> {
    let mut out = Vec::new();
    let mut bad = 0;
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = cache.get_or_insert_with(HashMap::new);
    let files = session_files(sessions);
    cache.retain(|p, _| files.contains(p));
    for path in files {
        let stamp = std::fs::metadata(&path).ok().map(|m| {
            let t = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            (t, m.len())
        });
        if let (Some((t, len)), Some((ct, cl, hit))) = (stamp, cache.get(&path))
            && (t, len) == (*ct, *cl)
        {
            out.extend(hit.clone());
            continue;
        }
        match summarize(&path) {
            Ok(found) => {
                if let Some((t, len)) = stamp {
                    cache.insert(path, (t, len, found.clone()));
                }
                out.extend(found);
            }
            Err(_) => bad += 1,
        }
    }
    if bad > 0 {
        warnings.push(format!("{bad} Codex chat file(s) couldn't be read."));
    }
    out
}

/// One chat's row: id and folder from `session_meta`, title from the first message, time from
/// the file. `None` for a session that is not a person's chat.
fn summarize(path: &Path) -> std::io::Result<Option<ChatSummary>> {
    let updated_ms = std::fs::metadata(path)?
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = Vec::new();
    let mut id = String::new();
    let mut folder = None;
    let mut title = String::new();
    for n in 0..TITLE_SCAN_LINES {
        match next_line(&mut reader, &mut line)? {
            None => break,
            Some(false) => continue,
            Some(true) => {}
        }
        let Ok(v) = serde_json::from_slice::<Value>(line.trim_ascii()) else {
            continue;
        };
        if n == 0 || v["type"] == "session_meta" {
            let meta = &v["payload"];
            if meta["id"].is_string() {
                // Sub-agent sessions carry an object `source`, or say so in `thread_source`.
                if meta["source"].is_object() || meta["thread_source"] == "subagent" {
                    return Ok(None);
                }
                id = meta["id"].as_str().unwrap_or_default().to_string();
                folder = meta["cwd"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
            }
        } else if let Some(text) = message_text(&v, "UserMessage") {
            title = shorten(super::next_prompt::strip_note(&text).trim(), 120);
            break;
        }
    }
    if id.is_empty() || !super::runs::valid_id(&id) {
        return Ok(None);
    }
    if title.is_empty() {
        title = "Untitled chat".into();
    }
    Ok(Some(ChatSummary {
        tool: Tool::Codex,
        id,
        title,
        folder,
        updated_ms,
        thread: None,
        group_tool: None,
    }))
}

/// The text of a finished `UserMessage` or `AgentMessage` line, `None` for any other line.
fn message_text(v: &Value, kind: &str) -> Option<String> {
    if v["type"] != "event_msg" || v["payload"]["type"] != "item_completed" {
        return None;
    }
    let item = &v["payload"]["item"];
    if item["type"] != kind {
        return None;
    }
    let text: Vec<&str> = item["content"]
        .as_array()?
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect();
    let text = text.join("\n");
    (!text.trim().is_empty()).then_some(text)
}

/// A finished question asked with `request_user_input_async` (T-121), as the ` ```question `
/// block the chat draws as a card, the same as during the reply; `None` for any other line.
fn question_message(v: &Value) -> Option<String> {
    if v["type"] != "event_msg" || v["payload"]["type"] != "item_completed" {
        return None;
    }
    let item = &v["payload"]["item"];
    if item["type"] != "AgentMessage" || item["delivery"] != "async" {
        return None;
    }
    let block = crate::providers::chat_guide::question_block(
        &crate::providers::chat_guide::codex_questions(item),
    );
    (!block.is_empty()).then_some(block)
}

/// A tool call's name (`exec`, `apply_patch`, ...) from a `response_item` line.
fn tool_name(v: &Value) -> Option<&str> {
    if v["type"] != "response_item" {
        return None;
    }
    let p = &v["payload"];
    matches!(p["type"].as_str()?, "custom_tool_call" | "function_call")
        .then(|| p["name"].as_str())
        .flatten()
        .filter(|n| !n.is_empty())
}

/// What a tool call worked on (T-116): from a function call's JSON `arguments`; a shell command
/// given as a list is joined. Empty when the call doesn't say.
fn tool_call_detail(p: &Value) -> String {
    // Newer Codex runs commands through a script: `exec` with `tools.exec_command({cmd:'...'})`.
    if let Some(script) = p["input"].as_str()
        && let Some(cmd) = script_command(script)
    {
        return cmd;
    }
    let args: Value = p["arguments"]
        .as_str()
        .and_then(|a| serde_json::from_str(a).ok())
        .unwrap_or(Value::Null);
    if let Some(parts) = args["command"].as_array() {
        // ["bash", "-lc", "npm test"]: the last part is the command itself.
        return parts
            .last()
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
    }
    crate::providers::tool_detail(&args)
}

/// A finished step as Codex saves it (T-207): a command, a file change or an MCP call, named as the
/// live reply names it (`codex_app_server::Parser::item`), with a failed command's error. None for
/// any other line. Called by `read_inner`.
fn saved_step(v: &Value) -> Option<Message> {
    use crate::providers::{clip, codex_app_server as live, tool_detail};
    if v["type"] != "event_msg" || v["payload"]["type"] != "item_completed" {
        return None;
    }
    let item = &v["payload"]["item"];
    match item["type"].as_str()? {
        "CommandExecution" => {
            // ["powershell.exe", "-Command", "npm test"]: the last part is the command itself.
            let command = match &item["command"] {
                Value::Array(parts) => parts.last().and_then(Value::as_str).unwrap_or_default(),
                other => other.as_str().unwrap_or_default(),
            };
            let mut m = Message::tool("command", clip(&live::unwrap_shell(command)));
            m.failed = live::command_failure(item, "exit_code", "aggregated_output");
            m.denied = item["status"] == "declined";
            Some(m)
        }
        "FileChange" => {
            let changes = item["changes"].as_object()?;
            let paths: Vec<&str> = changes.keys().map(String::as_str).collect();
            Some(Message::tool("file_change", live::files_detail(&paths)))
        }
        "McpToolCall" => {
            let tool = item["tool"].as_str().or_else(|| item["server"].as_str())?;
            Some(Message::tool(tool, tool_detail(&item["arguments"])))
        }
        _ => None,
    }
}

/// A thought with its summary text, `None` for any other line and for a thought Codex gave no
/// summary of (T-207). Called by `read_inner`.
fn saved_thought(v: &Value) -> Option<Message> {
    let p = &v["payload"];
    if v["type"] != "event_msg" || p["type"] != "item_completed" || p["item"]["type"] != "Reasoning"
    {
        return None;
    }
    let parts = p["item"]["summary_text"].as_array()?;
    let text: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
    let text = text.join("\n\n");
    let mut m = Message::new(Role::Thinking, text.trim());
    m.thought_seconds = p["completed_at_ms"]
        .as_u64()
        .zip(p["started_at_ms"].as_u64())
        .map(|(end, start)| end.saturating_sub(start).div_ceil(1000));
    (!m.text.is_empty()).then_some(m)
}

/// The command a Codex `exec` script runs (`cmd:'...'`, `cmd:"..."` or a backtick string), with
/// its line breaks, or None.
fn script_command(script: &str) -> Option<String> {
    let at = script.find("cmd:")? + 4;
    let rest = script[at..].trim_start();
    let quote = rest
        .chars()
        .next()
        .filter(|c| matches!(c, '\'' | '"' | '`'))?;
    let body = &rest[1..];
    // The end is the first quote of the same kind that isn't escaped.
    let mut end = body.len();
    let mut escaped = false;
    for (i, c) in body.char_indices() {
        match c {
            '\\' if !escaped => escaped = true,
            c if c == quote && !escaped => {
                end = i;
                break;
            }
            _ => escaped = false,
        }
    }
    let cmd = crate::providers::clip(&js_unescape(&body[..end]));
    (!cmd.is_empty()).then_some(cmd)
}

/// A JS string's text in one pass: `\n`, `\t`, `\r`, `\\`, and an escaped quote; other escapes
/// keep their character. So a Windows path's `\\new` stays `\new`, not a line break.
fn js_unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => {}
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// A chat file as messages: the newest `TRANSCRIPT_KEEP` of them, whether older ones were
/// left out, and the model the last turn ran on (from its `turn_context` line). Lines that
/// aren't JSON are skipped. Called by `ChatsState::transcript`.
pub fn read_transcript(path: &Path) -> std::io::Result<(Vec<Message>, bool, Option<String>)> {
    read_inner(path, Some(Window::new(None, TRANSCRIPT_KEEP)))
        .map(|(messages, hidden, model)| (messages, hidden > 0, model))
}

/// The messages from index `from`, and how many older ones were left out (T-185).
pub fn read_transcript_from(
    path: &Path,
    from: Option<usize>,
) -> std::io::Result<(Vec<Message>, usize, Option<String>)> {
    read_inner(path, Some(Window::new(from, TRANSCRIPT_KEEP)))
}

/// Every message of a chat file, no `TRANSCRIPT_KEEP` cut, plus the last model. Segment
/// positions of a switched thread count from the first message, so switching reads this.
/// Called by `ChatsState::read_raw_messages`.
pub fn read_transcript_full(path: &Path) -> std::io::Result<(Vec<Message>, Option<String>)> {
    read_inner(path, None).map(|(m, _, model)| (m, model))
}

/// The last thinking level the chat was given, from its `turn_context` lines (T-215). A turn that was
/// given none has no `effort` there and ran on the model's default, so the one before it is what was
/// picked. Called by `ChatsState::effort_of` and `runs::plan_run`.
pub fn last_effort(path: &Path) -> Option<Effort> {
    super::claude::last_in_lines(path, |raw| {
        if !contains(raw, b"turn_context") {
            return None;
        }
        let v = serde_json::from_slice::<Value>(raw.trim_ascii()).ok()?;
        if v["type"] != "turn_context" {
            return None;
        }
        Effort::from_word(v["payload"]["effort"].as_str()?)
    })
}

fn read_inner(
    path: &Path,
    keep: Option<Window>,
) -> std::io::Result<(Vec<Message>, usize, Option<String>)> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = Vec::new();
    let mut out: VecDeque<Message> = VecDeque::new();
    let mut hidden = 0;
    let mut model = None;
    // The last tool call, until a step it ran takes its place. One call is a script that can run
    // several commands, and a call's name ("exec") says less than they do.
    let mut open_call: Option<String> = None;
    loop {
        match next_line(&mut reader, &mut line) {
            Ok(None) | Err(_) => break,
            Ok(Some(false)) => continue,
            Ok(Some(true)) => {}
        }
        let Ok(v) = serde_json::from_slice::<Value>(line.trim_ascii()) else {
            continue;
        };
        if v["type"] == "turn_context"
            && let Some(m) = v["payload"]["model"].as_str().filter(|m| !m.is_empty())
        {
            model = Some(m.to_string());
            continue;
        }
        let msg = if let Some(t) = message_text(&v, "UserMessage") {
            // A message the hub sent carries the next-message note (T-101); show what was typed.
            let mut m = Message::new(Role::User, super::next_prompt::strip_note(&t).trim());
            m.at_ms = v["timestamp"]
                .as_str()
                .and_then(super::antigravity::parse_time);
            m
        } else if let Some(block) = question_message(&v) {
            Message::new(Role::Assistant, block.trim())
        } else if let Some(t) = message_text(&v, "AgentMessage") {
            Message::new(Role::Assistant, t.trim())
        } else if let Some(name) = tool_name(&v) {
            let mut m = Message::tool(name, tool_call_detail(&v["payload"]));
            m.call_id = v["payload"]["call_id"].as_str().map(str::to_string);
            open_call = m.call_id.clone();
            m
        } else if let Some(mut step) = saved_step(&v) {
            let call = open_call.take().and_then(|id| {
                out.iter_mut()
                    .rev()
                    .find(|m| m.call_id.as_deref() == Some(id.as_str()))
            });
            if let Some(call) = call {
                *call = step;
                continue;
            }
            step.uncounted = true;
            step
        } else if let Some(thought) = saved_thought(&v) {
            thought
        } else {
            continue;
        };
        out.push_back(msg);
        if keep.is_some_and(|w| w.drops(out.len(), hidden)) {
            out.pop_front();
            hidden += 1;
        }
    }
    Ok((out.into(), hidden, model))
}

/// Whether `needle` occurs in `hay` (a cheap check before a line is parsed as JSON).
fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

/// A Codex chat's usage for the context panel (T-108): one turn per `task_complete` line, with
/// the tokens its `token_count` lines reported. A stopped turn keeps its own tokens instead of
/// adding them to the next turn: it ends at a `turn_aborted` line, or, when the hub killed
/// Codex and nothing was written, at the next turn's `task_started` or the end of the file.
/// Codex counts cached input inside `input_tokens`, so it is taken out to match Claude's
/// convention (input excludes cache reads). `None` when the file can't be opened. Called by
/// `stats::get_chat_stats`.
pub fn read_session_totals(path: &Path) -> Option<super::stats::SessionTotals> {
    use crate::providers::Usage;
    let mut reader = BufReader::new(File::open(path).ok()?);
    let mut line = Vec::new();
    let mut out = super::stats::SessionTotals::default();
    let mut model = String::new();
    let mut turn = Usage::default();
    let mut prev_total = (0u64, 0u64, 0u64);
    // The open turn's first and latest line times, for a stopped turn whose end line (if
    // any) doesn't say when it started or how long it ran.
    let mut turn_start_ms: Option<u64> = None;
    let mut turn_last_ms: Option<u64> = None;
    loop {
        match next_line(&mut reader, &mut line) {
            Ok(None) | Err(_) => break,
            Ok(Some(false)) => continue,
            Ok(Some(true)) => {}
        }
        // Most lines are instructions and tool output; only these kinds are needed.
        if ![
            "task_started",
            "turn_context",
            "token_count",
            "task_complete",
            "turn_aborted",
        ]
        .iter()
        .any(|k| contains(&line, k.as_bytes()))
        {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line.trim_ascii()) else {
            continue;
        };
        let p = &v["payload"];
        let line_ms = v["timestamp"]
            .as_str()
            .and_then(super::antigravity::parse_time);
        let kind = match (v["type"].as_str(), p["type"].as_str()) {
            (Some("turn_context"), _) => "turn_context",
            (Some("event_msg"), Some(k)) => k,
            _ => continue,
        };
        // A new turn while the last one is still open: the last one was killed.
        if kind == "task_started" {
            close_stopped_turn(&mut out, &mut turn, &model, turn_start_ms, turn_last_ms);
            turn_start_ms = None;
        }
        if matches!(kind, "task_started" | "turn_context" | "token_count") {
            turn_start_ms = turn_start_ms.or(line_ms);
            turn_last_ms = line_ms.or(turn_last_ms);
        }
        match kind {
            "turn_context" => {
                if let Some(m) = p["model"].as_str() {
                    model = m.to_string();
                }
            }
            "token_count" => {
                // The running total's growth is what this event adds, so a repeated event
                // (same total) adds nothing; `last_token_usage` is the fallback.
                let total = &p["info"]["total_token_usage"];
                let get = |u: &Value, k: &str| u[k].as_u64().unwrap_or(0);
                let (inp, cached, outp) = if total.is_object() {
                    let now = (
                        get(total, "input_tokens"),
                        get(total, "cached_input_tokens"),
                        get(total, "output_tokens"),
                    );
                    let d = (
                        now.0.saturating_sub(prev_total.0),
                        now.1.saturating_sub(prev_total.1),
                        now.2.saturating_sub(prev_total.2),
                    );
                    prev_total = now;
                    d
                } else {
                    let u = &p["info"]["last_token_usage"];
                    (
                        get(u, "input_tokens"),
                        get(u, "cached_input_tokens"),
                        get(u, "output_tokens"),
                    )
                };
                turn.input_tokens += inp.saturating_sub(cached);
                turn.output_tokens += outp;
                turn.cache_read_tokens += cached;
            }
            "task_complete" => {
                let started_ms = p["started_at"].as_u64().unwrap_or(0) * 1000;
                let busy_ms = p["duration_ms"].as_u64().unwrap_or(0);
                push_turn(&mut out, &mut turn, &model, started_ms, busy_ms);
                turn_start_ms = None;
            }
            "turn_aborted" => {
                close_stopped_turn(&mut out, &mut turn, &model, turn_start_ms, line_ms);
                turn_start_ms = None;
            }
            _ => {}
        }
    }
    // The last turn may still be running, or was killed as the file ends.
    close_stopped_turn(&mut out, &mut turn, &model, turn_start_ms, turn_last_ms);
    Some(out)
}

/// What a resumed reply needs from a session file: the model of its last turn (a reply with
/// no `--model` keeps it) and the last running totals Codex wrote (`total_token_usage`:
/// input, cached input, output), since the resumed run's `turn.completed` reports the whole
/// session. Defaults when the file can't be read. Called by `chats::runs` before a resume.
pub fn resume_state(path: &Path) -> (String, (u64, u64, u64)) {
    let mut model = String::new();
    let mut total = (0u64, 0u64, 0u64);
    let Ok(file) = File::open(path) else {
        return (model, total);
    };
    let mut reader = BufReader::new(file);
    let mut line = Vec::new();
    loop {
        match next_line(&mut reader, &mut line) {
            Ok(None) | Err(_) => break,
            Ok(Some(false)) => continue,
            Ok(Some(true)) => {}
        }
        if !contains(&line, b"turn_context") && !contains(&line, b"total_token_usage") {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line.trim_ascii()) else {
            continue;
        };
        let p = &v["payload"];
        if v["type"] == "turn_context" {
            if let Some(m) = p["model"].as_str() {
                model = m.to_string();
            }
        } else if p["type"] == "token_count" {
            let t = &p["info"]["total_token_usage"];
            if t.is_object() {
                let get = |k: &str| t[k].as_u64().unwrap_or(0);
                total = (
                    get("input_tokens"),
                    get("cached_input_tokens"),
                    get("output_tokens"),
                );
            }
        }
    }
    (model, total)
}

/// Ends a turn that stopped without a `task_complete` line, timed from its line times. A
/// turn that used no tokens adds nothing. Called by `read_session_totals`.
fn close_stopped_turn(
    out: &mut super::stats::SessionTotals,
    turn: &mut crate::providers::Usage,
    model: &str,
    start_ms: Option<u64>,
    end_ms: Option<u64>,
) {
    if turn.input_tokens + turn.output_tokens + turn.cache_read_tokens == 0 {
        return;
    }
    let started_ms = start_ms.or(end_ms).unwrap_or(0);
    let busy_ms = end_ms.unwrap_or(started_ms).saturating_sub(started_ms);
    push_turn(out, turn, model, started_ms, busy_ms);
}

/// Adds one finished turn's tokens to the totals and starts the next turn from zero. Called
/// by `read_session_totals` and `close_stopped_turn`.
fn push_turn(
    out: &mut super::stats::SessionTotals,
    turn: &mut crate::providers::Usage,
    model: &str,
    started_ms: u64,
    busy_ms: u64,
) {
    use super::stats::{MessageUsage, TurnStat};
    out.turns.push(TurnStat {
        tokens: turn.input_tokens + turn.output_tokens,
        started_ms,
        busy_ms,
    });
    out.messages.push(MessageUsage {
        model: model.to_string(),
        ms: started_ms,
        usage: *turn,
        first_in_turn: true,
    });
    out.usage.input_tokens += turn.input_tokens;
    out.usage.output_tokens += turn.output_tokens;
    out.usage.cache_read_tokens += turn.cache_read_tokens;
    *turn = crate::providers::Usage::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trimmed copy of a real codex 0.177.4 session (ids and instructions removed).
    const SESSION: &str = concat!(
        r#"{"type":"session_meta","payload":{"id":"01a27714-6d11-72b2-a874-f5765c5ebdd6","cwd":"C:\\Work\\app","source":"exec","thread_source":"user","base_instructions":{"text":"x"}}}"#,
        "\n",
        r#"{"type":"response_item","payload":{"type":"message","role":"developer","content":[{"type":"input_text","text":"instructions"}]}}"#,
        "\n",
        r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"Create a.txt\n"}]}}}"#,
        "\n",
        r#"{"type":"turn_context","payload":{"model":"gpt-6-luna","cwd":"C:\\Work\\app"}}"#,
        "\n",
        r#"{"type":"response_item","payload":{"type":"custom_tool_call","name":"exec","input":"..."}}"#,
        "\n",
        "not json\n",
        r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Reasoning","summary_text":[]}}}"#,
        "\n",
        r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","content":[{"type":"Text","text":"Done."}],"phase":"final_answer"}}}"#,
        "\n",
    );

    fn write(dir: &Path, id: &str, body: &str) -> PathBuf {
        let day = dir.join("2026").join("12").join("14");
        std::fs::create_dir_all(&day).unwrap();
        let p = day.join(format!("rollout-2026-12-14T19-22-37-{id}.jsonl"));
        std::fs::write(&p, body).unwrap();
        p
    }

    #[test]
    fn lists_a_session_with_its_folder_and_first_message_as_title() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "01a27714-6d11-72b2-a874-f5765c5ebdd6", SESSION);
        let mut warnings = Vec::new();
        let chats = scan(dir.path(), &mut warnings);
        assert!(warnings.is_empty());
        assert_eq!(chats.len(), 1);
        assert_eq!(chats[0].tool, Tool::Codex);
        assert_eq!(chats[0].id, "01a27714-6d11-72b2-a874-f5765c5ebdd6");
        assert_eq!(chats[0].title, "Create a.txt");
        assert_eq!(chats[0].folder.as_deref(), Some("C:\\Work\\app"));
        assert!(chats[0].updated_ms > 0);
    }

    #[test]
    fn leaves_out_sub_agent_sessions_and_finds_a_file_by_id() {
        let dir = tempfile::tempdir().unwrap();
        let sub = SESSION.replace(r#""source":"exec""#, r#""source":{"subagent":"review"}"#);
        write(dir.path(), "01a27714-6d11-72b2-a874-f5765c5ebdd6", &sub);
        let own = SESSION.replace("01a27714-6d11", "01a27714-aaaa");
        write(dir.path(), "01a27714-aaaa-72b2-a874-f5765c5ebdd6", &own);
        let mut w = Vec::new();
        let chats = scan(dir.path(), &mut w);
        assert_eq!(chats.len(), 1, "only the person's chat is listed");
        assert_eq!(chats[0].id, "01a27714-aaaa-72b2-a874-f5765c5ebdd6");
        assert!(find_file(dir.path(), "01a27714-aaaa-72b2-a874-f5765c5ebdd6").is_some());
        assert!(find_file(dir.path(), "nope").is_none());
        assert!(
            find_file(dir.path(), "f5765c5ebdd6").is_none(),
            "part of an id never matches"
        );
        assert!(scan(&dir.path().join("missing"), &mut w).is_empty());
        let by_id = files_by_id(dir.path());
        assert_eq!(
            by_id.len(),
            2,
            "the map lists every file, sub-agents included"
        );
        assert_eq!(
            by_id.get("01a27714-aaaa-72b2-a874-f5765c5ebdd6"),
            find_file(dir.path(), "01a27714-aaaa-72b2-a874-f5765c5ebdd6").as_ref()
        );
    }

    #[test]
    fn usage_is_summed_per_turn_with_cached_input_taken_out() {
        use crate::providers::Usage;
        let dir = tempfile::tempdir().unwrap();
        let body = [
            r#"{"type":"turn_context","payload":{"model":"gpt-6-luna"}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":1000,"cached_input_tokens":800,"output_tokens":50}}}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":200,"cached_input_tokens":0,"output_tokens":10}}}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_complete","started_at":1797294157,"duration_ms":7380}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":100,"cached_input_tokens":100,"output_tokens":5}}}}"#,
            r#"{"type":"event_msg","payload":{"type":"task_complete","started_at":1797294200,"duration_ms":2000}}"#,
        ]
        .join("
");
        let p = dir.path().join("rollout.jsonl");
        std::fs::write(&p, body).unwrap();
        let t = read_session_totals(&p).unwrap();
        assert_eq!(t.turns.len(), 2);
        assert_eq!(t.turns[0].tokens, 460, "input minus cache plus output");
        assert_eq!(t.turns[0].started_ms, 1797294157000);
        assert_eq!(t.turns[0].busy_ms, 7380);
        assert_eq!(t.messages[0].model, "gpt-6-luna");
        assert_eq!(
            t.usage,
            Usage {
                input_tokens: 200 + 200,
                output_tokens: 65,
                cache_read_tokens: 900,
                cache_write_tokens: 0,
            }
        );
        assert!(read_session_totals(&dir.path().join("missing")).is_none());
    }

    #[test]
    fn a_repeated_token_count_event_adds_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let tc = |i: u64, c: u64, o: u64| {
            format!(
                r#"{{"type":"event_msg","payload":{{"type":"token_count","info":{{"total_token_usage":{{"input_tokens":{i},"cached_input_tokens":{c},"output_tokens":{o}}}}}}}}}"#
            )
        };
        let body = [
            tc(1000, 800, 50),
            tc(1000, 800, 50),
            tc(1300, 900, 70),
            r#"{"type":"event_msg","payload":{"type":"task_complete","started_at":10,"duration_ms":1}}"#.to_string(),
        ]
        .join("\n");
        let p = dir.path().join("rollout.jsonl");
        std::fs::write(&p, body).unwrap();
        let t = read_session_totals(&p).unwrap();
        assert_eq!(t.usage.output_tokens, 70);
        assert_eq!(t.usage.cache_read_tokens, 900);
        assert_eq!(t.usage.input_tokens, 400, "1300 in, 900 of it cached");
    }

    #[test]
    fn a_stopped_turn_keeps_its_own_tokens() {
        let dir = tempfile::tempdir().unwrap();
        let body = [
            // Turn 1: Codex wrote that it was stopped.
            r#"{"timestamp":"2026-12-14T10:00:00.000Z","type":"event_msg","payload":{"type":"task_started"}}"#,
            r#"{"timestamp":"2026-12-14T10:00:00.500Z","type":"turn_context","payload":{"model":"gpt-6-luna"}}"#,
            r#"{"timestamp":"2026-12-14T10:00:01.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":500,"cached_input_tokens":100,"output_tokens":20}}}}"#,
            r#"{"timestamp":"2026-12-14T10:00:04.000Z","type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#,
            // Turn 2: the hub killed Codex, so nothing ends it but the next turn.
            r#"{"timestamp":"2026-12-14T10:01:00.000Z","type":"event_msg","payload":{"type":"task_started"}}"#,
            r#"{"timestamp":"2026-12-14T10:01:03.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":700,"cached_input_tokens":100,"output_tokens":25}}}}"#,
            // Turn 3: finished normally.
            r#"{"timestamp":"2026-12-14T10:02:00.000Z","type":"event_msg","payload":{"type":"task_started"}}"#,
            r#"{"timestamp":"2026-12-14T10:02:01.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":100,"output_tokens":35}}}}"#,
            r#"{"timestamp":"2026-12-14T10:02:02.000Z","type":"event_msg","payload":{"type":"task_complete","started_at":1797242520,"duration_ms":2000}}"#,
            // Turn 4: stopped before it used any tokens.
            r#"{"timestamp":"2026-12-14T10:03:00.000Z","type":"event_msg","payload":{"type":"task_started"}}"#,
            r#"{"timestamp":"2026-12-14T10:03:01.000Z","type":"event_msg","payload":{"type":"turn_aborted","reason":"interrupted"}}"#,
            // Turn 5: killed as the file ends.
            r#"{"timestamp":"2026-12-14T10:04:00.000Z","type":"event_msg","payload":{"type":"task_started"}}"#,
            r#"{"timestamp":"2026-12-14T10:04:05.000Z","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1100,"cached_input_tokens":100,"output_tokens":36}}}}"#,
        ]
        .join("\n");
        let path = write(dir.path(), "01a27714-6d11-72b2-a874-f5765c5ebdd6", &body);
        let t = read_session_totals(&path).unwrap();
        let tokens: Vec<u64> = t.turns.iter().map(|x| x.tokens).collect();
        let busy: Vec<u64> = t.turns.iter().map(|x| x.busy_ms).collect();
        assert_eq!(
            tokens,
            [420, 205, 310, 101],
            "the empty stopped turn is left out"
        );
        assert_eq!(busy, [4000, 3000, 2000, 5000]);
        assert_eq!(t.messages[1].model, "gpt-6-luna");
        assert_eq!(t.usage.input_tokens, 1000);
        assert_eq!(t.usage.cache_read_tokens, 100);
        assert_eq!(t.usage.output_tokens, 36);
    }

    #[test]
    fn resume_state_gives_the_last_model_and_running_total() {
        let dir = tempfile::tempdir().unwrap();
        let body = [
            r#"{"type":"turn_context","payload":{"model":"gpt-6-luna"}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":500,"cached_input_tokens":100,"output_tokens":20}}}}"#,
            r#"{"type":"turn_context","payload":{"model":"gpt-5.6-luna"}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":900,"cached_input_tokens":300,"output_tokens":31}}}}"#,
            r#"{"type":"event_msg","payload":{"type":"token_count","info":null}}"#,
        ]
        .join("\n");
        let path = write(dir.path(), "01a27714-6d11-72b2-a874-f5765c5ebdd6", &body);
        assert_eq!(
            resume_state(&path),
            ("gpt-5.6-luna".to_string(), (900, 300, 31))
        );
        assert_eq!(
            resume_state(&dir.path().join("missing.jsonl")),
            (String::new(), (0, 0, 0))
        );
    }

    #[test]
    fn the_full_reader_keeps_every_message() {
        let dir = tempfile::tempdir().unwrap();
        let mut body = String::new();
        for i in 0..(TRANSCRIPT_KEEP + 5) {
            body.push_str(&format!(
                r#"{{"type":"event_msg","payload":{{"type":"item_completed","item":{{"type":"UserMessage","content":[{{"type":"text","text":"m{i}"}}]}}}}}}"#
            ));
            body.push('\n');
        }
        let p = dir.path().join("rollout.jsonl");
        std::fs::write(&p, body).unwrap();
        let (kept, truncated, _) = read_transcript(&p).unwrap();
        assert!(truncated);
        assert_eq!(kept.len(), TRANSCRIPT_KEEP);
        let (all, _) = read_transcript_full(&p).unwrap();
        assert_eq!(all.len(), TRANSCRIPT_KEEP + 5);
        assert_eq!(all[0].text, "m0");
    }

    #[test]
    fn an_over_long_line_is_skipped_without_losing_the_lines_around_it() {
        let mut data = Vec::new();
        data.extend_from_slice(b"first\n");
        data.extend(std::iter::repeat_n(b'x', MAX_LINE + 10));
        data.extend_from_slice(b"\nlast\n");
        let mut reader = std::io::Cursor::new(data);
        let mut buf = Vec::new();
        assert_eq!(next_line(&mut reader, &mut buf).unwrap(), Some(true));
        assert_eq!(buf, b"first\n");
        assert_eq!(next_line(&mut reader, &mut buf).unwrap(), Some(false));
        assert_eq!(next_line(&mut reader, &mut buf).unwrap(), Some(true));
        assert_eq!(buf, b"last\n");
        assert_eq!(next_line(&mut reader, &mut buf).unwrap(), None);
    }

    #[test]
    fn an_async_question_reads_back_as_a_question_block() {
        let dir = tempfile::tempdir().unwrap();
        let path = write(
            dir.path(),
            "019e0000-0000-0000-0000-00000000q001",
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","id":"call_1","content":[{"type":"Text","text":"Which?\n- Bar"}],"delivery":"async","questions":[{"title":"Which?","options":["Bar","Line"]}]}}}"#,
        );
        let (msgs, _, _) = read_transcript(&path).unwrap();
        assert_eq!(msgs.len(), 1);
        assert!(msgs[0].text.starts_with("```question\n"));
        assert!(msgs[0].text.contains("\"options\":[\"Bar\",\"Line\"]"));
    }

    #[test]
    fn reads_messages_and_tool_calls_and_skips_everything_else() {
        let dir = tempfile::tempdir().unwrap();
        let p = write(dir.path(), "01a27714-6d11-72b2-a874-f5765c5ebdd6", SESSION);
        let (msgs, truncated, model) = read_transcript(&p).unwrap();
        assert!(!truncated);
        assert_eq!(model.as_deref(), Some("gpt-6-luna"));
        let got: Vec<(Role, &str)> = msgs.iter().map(|m| (m.role, m.text.as_str())).collect();
        assert_eq!(
            got,
            vec![
                (Role::User, "Create a.txt"),
                (Role::Tool, "exec"),
                (Role::Assistant, "Done."),
            ]
        );
    }

    /// A script's commands show one by one, as the live reply shows them, but count as the one call
    /// they were when older threads were saved (T-207).
    #[test]
    fn the_commands_of_a_call_take_its_place_with_their_errors_and_thoughts() {
        use serde_json::json;
        let dir = tempfile::tempdir().unwrap();
        let item = |i: Value| {
            json!({"type":"event_msg","payload":{"type":"item_completed","item":i,
                "started_at_ms":1000,"completed_at_ms":3500}})
        };
        let call = |id: &str| {
            json!({"type":"response_item","payload":{"type":"custom_tool_call","name":"exec",
                "call_id":id,"input":"Promise.all(...)"}})
        };
        let command = |cmd: &str, code: i64| {
            item(
                json!({"type":"CommandExecution","command":["powershell.exe","-Command",cmd],
                "status": if code == 0 { "completed" } else { "failed" },
                "exit_code":code,"aggregated_output":"boom\n"}),
            )
        };
        let body = [
            item(json!({"type":"UserMessage","content":[{"text":"go"}]})),
            item(json!({"type":"Reasoning","summary_text":["**Checking**"]})),
            item(json!({"type":"Reasoning","summary_text":[]})),
            call("c1"),
            command("npm test", 1),
            command("git status", 0),
            json!({"type":"response_item","payload":{"type":"custom_tool_call_output","call_id":"c1"}}),
            call("c2"),
            item(json!({"type":"FileChange","changes":{"C:\\w\\a.ts":{"type":"add"}}})),
            item(json!({"type":"AgentMessage","content":[{"text":"Done."}]})),
        ]
        .map(|v| v.to_string())
        .join("\n");
        let p = write(dir.path(), "01a27714-6d11-72b2-a874-f5765c5ebdd7", &body);
        let (msgs, _) = read_transcript_full(&p).unwrap();
        let got: Vec<_> = msgs
            .iter()
            .map(|m| {
                (
                    m.text.as_str(),
                    m.detail.as_deref(),
                    m.failed.as_deref(),
                    m.uncounted,
                )
            })
            .collect();
        assert_eq!(
            got,
            [
                ("go", None, None, false),
                ("**Checking**", None, None, false),
                (
                    "command",
                    Some("npm test"),
                    Some("Exit code 1\nboom"),
                    false
                ),
                ("command", Some("git status"), None, true),
                ("file_change", Some("C:\\w\\a.ts"), None, false),
                ("Done.", None, None, false),
            ]
        );
        assert_eq!(msgs[1].role, Role::Thinking);
        assert_eq!(msgs[1].thought_seconds, Some(3));
    }

    #[test]
    fn a_tool_call_keeps_what_it_worked_on() {
        use serde_json::json;
        let call =
            |args: &str| json!({ "type": "function_call", "name": "shell", "arguments": args });
        assert_eq!(
            tool_call_detail(&call(r#"{"command":["bash","-lc","npm test"]}"#)),
            "npm test"
        );
        assert_eq!(
            tool_call_detail(&call(r#"{"path":"src/a.ts"}"#)),
            "src/a.ts"
        );
        assert_eq!(
            tool_call_detail(&json!({ "type": "custom_tool_call", "input": "..." })),
            ""
        );
        // Newer Codex: a script; its whole command is kept, line breaks included.
        let script = r"text((await tools.exec_command({cmd:'ping -n 4 127.0.0.1\nGet-Content README.md'})).output)";
        assert_eq!(
            tool_call_detail(
                &json!({ "type": "custom_tool_call", "name": "exec", "input": script })
            ),
            "ping -n 4 127.0.0.1\nGet-Content README.md"
        );
        // A Windows path's backslashes aren't line breaks.
        let path = r"text(await tools.exec_command({cmd:'cd C:\\new\\tests'}))";
        assert_eq!(
            tool_call_detail(&json!({ "type": "custom_tool_call", "name": "exec", "input": path })),
            r"cd C:\new\tests"
        );
        // A backtick string, as Codex writes long scripts.
        let tick = r"text(await tools.exec_command({cmd:`Get-Item a.md | Select-Object Name\nfunction F($x) { $x }`}))";
        assert_eq!(
            tool_call_detail(&json!({ "type": "custom_tool_call", "name": "exec", "input": tick })),
            "Get-Item a.md | Select-Object Name\nfunction F($x) { $x }"
        );
    }
}
