//! A chat's running totals for the live context panel (T-072): tokens, cost, busy time and
//! tokens per turn, with one row per model the chat used. Claude Code sessions are read from
//! their JSONL file (one usage per API message, de-duplicated by message id); Hub chats from
//! the usage ledger, where their runs are recorded with the chat id. Antigravity reports no
//! usage, so its segments only count as a model row.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use serde::Serialize;
use serde_json::Value;
use tauri::State;

use super::ChatsState;
use super::model::Tool;
use crate::providers::Usage;
use crate::usage::UsageState;
use crate::usage::model::{ChatUsageEvent, SpendTotals};
use crate::usage::pricing;

/// Lines longer than this are skipped unread (pasted images and large tool results).
const MAX_LINE: usize = 1024 * 1024;
/// At most this many turns are returned for the per-turn chart; totals count every turn.
const MAX_TURNS: usize = 60;

/// One reply: tokens it used (input, cache writes and output; cache reads are counted apart)
/// and how long the agent worked on it.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStat {
    pub tokens: u64,
    pub started_ms: u64,
    pub busy_ms: u64,
}

/// Totals for one model the chat ran on.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelStat {
    pub tool: Tool,
    /// The Local · API source (`anthropicApi`, `ollama`, ...); `None` for the tool's own sign-in.
    pub source: Option<String>,
    pub model: String,
    pub turns: u32,
    pub tokens: u64,
    /// Set only when this model was billed per token.
    pub cost_usd: Option<f64>,
    /// `plan`, `api`, `quota` or `local`.
    pub billing: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatStats {
    pub turns: Vec<TurnStat>,
    pub turn_count: u32,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    /// Set when any part of the chat was billed per token.
    pub cost_usd: Option<f64>,
    pub busy_ms: u64,
    pub models: Vec<ModelStat>,
    /// False when part of the chat ran on a tool that reports no usage (Antigravity, Codex,
    /// Claude) or its session file couldn't be read.
    pub complete: bool,
    /// The tools behind `complete: false`, by display name, for the panel's note.
    pub unreported: Vec<String>,
}

/// One assistant API message of a Claude Code session: its model, when it arrived, its usage,
/// and whether it was that model's first message in its turn (for the per-model turn count).
#[derive(Debug, Clone, PartialEq)]
pub struct MessageUsage {
    pub model: String,
    pub ms: u64,
    pub usage: Usage,
    pub first_in_turn: bool,
}

/// A Claude Code session's usage, per turn and per message, read from its JSONL file.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SessionTotals {
    pub turns: Vec<TurnStat>,
    pub messages: Vec<MessageUsage>,
    pub usage: Usage,
}

/// Reading state of one session file, kept between calls so a growing file is read only from
/// where the last call stopped (the panel asks every 10 s while a reply runs).
#[derive(Debug, Clone, Default)]
struct SessionParser {
    out: SessionTotals,
    seen: HashSet<String>,
    turn_models: HashSet<String>,
    last_ms: u64,
    /// Bytes read so far: always the end of a complete line.
    offset: u64,
}

/// Parsers of the session files read lately, by path. Small: one per chat opened this session.
static PARSERS: LazyLock<Mutex<HashMap<PathBuf, SessionParser>>> = LazyLock::new(Mutex::default);
/// Past this many cached files the cache starts over.
const MAX_CACHED: usize = 32;

/// Reads one line of at most `MAX_LINE` bytes into `buf`. Returns the bytes consumed and whether
/// the line is usable: a longer line is skipped to its end without being kept in memory, and a
/// last line without its newline (still being written) is left for the next call (0 consumed).
fn read_line_capped<R: BufRead>(reader: &mut R, buf: &mut Vec<u8>) -> (u64, bool) {
    buf.clear();
    let limit = (MAX_LINE + 1) as u64;
    let n = match Read::take(&mut *reader, limit).read_until(b'\n', buf) {
        Ok(n) => n as u64,
        Err(_) => return (0, false),
    };
    if n == 0 {
        return (0, false);
    }
    if buf.last() == Some(&b'\n') {
        return (n, true);
    }
    if buf.len() > MAX_LINE {
        // Too long to parse: skip the rest of it.
        let rest = reader.skip_until(b'\n').unwrap_or(0) as u64;
        return (n + rest, false);
    }
    (0, false)
}

impl SessionParser {
    /// Reads every complete line from the reader's position on.
    fn feed(&mut self, reader: &mut impl BufRead) {
        let mut buf = Vec::new();
        loop {
            let (consumed, usable) = read_line_capped(reader, &mut buf);
            if consumed == 0 {
                break;
            }
            self.offset += consumed;
            if usable {
                self.line(&buf);
            }
        }
    }

    fn line(&mut self, buf: &[u8]) {
        let is_user = contains(buf, b"\"type\":\"user\"");
        let is_assistant = contains(buf, b"\"type\":\"assistant\"");
        if !is_user && !is_assistant {
            return;
        }
        let Ok(line) = serde_json::from_slice::<Value>(buf) else {
            return;
        };
        let ms = line["timestamp"]
            .as_str()
            .and_then(super::antigravity::parse_time)
            .unwrap_or(self.last_ms);
        match line["type"].as_str() {
            Some("user") => {
                if line["isMeta"] == true
                    || line["isSidechain"] == true
                    || line["isCompactSummary"] == true
                {
                    return;
                }
                if typed_prompt(&line["message"]["content"]) {
                    close_turn(&mut self.out.turns, self.last_ms);
                    self.out.turns.push(TurnStat {
                        started_ms: ms,
                        ..TurnStat::default()
                    });
                    self.turn_models.clear();
                }
            }
            Some("assistant") => {
                let msg = &line["message"];
                let id = msg["id"].as_str().unwrap_or_default();
                if !id.is_empty() && !self.seen.insert(id.to_string()) {
                    self.last_ms = self.last_ms.max(ms);
                    return;
                }
                let u = &msg["usage"];
                let n = |k: &str| u[k].as_u64().unwrap_or(0);
                let usage = Usage {
                    input_tokens: n("input_tokens") + n("cache_creation_input_tokens"),
                    output_tokens: n("output_tokens"),
                    cache_read_tokens: n("cache_read_input_tokens"),
                    cache_write_tokens: n("cache_creation_input_tokens"),
                };
                if usage.input_tokens + usage.output_tokens + usage.cache_read_tokens == 0 {
                    return;
                }
                self.last_ms = self.last_ms.max(ms);
                if self.out.turns.is_empty() {
                    self.out.turns.push(TurnStat {
                        started_ms: ms,
                        ..TurnStat::default()
                    });
                }
                if let Some(t) = self.out.turns.last_mut() {
                    t.tokens += usage.input_tokens + usage.output_tokens;
                }
                add(&mut self.out.usage, usage);
                let model = msg["model"].as_str().unwrap_or("unknown").to_string();
                // `<synthetic>` marks Claude Code's own placeholder replies, not a model.
                if model == "<synthetic>" {
                    return;
                }
                let first_in_turn = self.turn_models.insert(model.clone());
                self.out.messages.push(MessageUsage {
                    model,
                    ms,
                    usage,
                    first_in_turn,
                });
            }
            _ => {}
        }
    }

    fn totals(&self) -> SessionTotals {
        let mut out = self.out.clone();
        close_turn(&mut out.turns, self.last_ms);
        out
    }
}

/// Reads a Claude Code session: a typed user prompt starts a turn; each assistant API message
/// (one id, possibly spread over several lines) adds its usage once. Sidechain (subagent)
/// lines count toward the turn that started them. Only the bytes added since the last call for
/// the same file are parsed.
pub fn read_claude_session(path: &Path) -> Option<SessionTotals> {
    let file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let mut cache = PARSERS.lock().unwrap_or_else(|e| e.into_inner());
    let mut parser = match cache.remove(path) {
        // A file that shrank was rewritten: start over.
        Some(p) if p.offset <= len => p,
        _ => SessionParser::default(),
    };
    let mut reader = BufReader::new(file);
    if reader.seek(SeekFrom::Start(parser.offset)).is_err() {
        parser = SessionParser::default();
        reader.seek(SeekFrom::Start(0)).ok()?;
    }
    parser.feed(&mut reader);
    let totals = parser.totals();
    if cache.len() >= MAX_CACHED {
        cache.clear();
    }
    cache.insert(path.to_path_buf(), parser);
    Some(totals)
}

fn close_turn(turns: &mut [TurnStat], last_ms: u64) {
    if let Some(t) = turns.last_mut()
        && t.busy_ms == 0
    {
        t.busy_ms = last_ms.saturating_sub(t.started_ms);
    }
}

/// A prompt the owner typed: text, not a tool result and not a wrapper such as
/// `<command-name>` or `<system-reminder>`.
fn typed_prompt(content: &Value) -> bool {
    let text = match content {
        Value::String(s) => s.as_str(),
        Value::Array(blocks) => {
            if blocks.iter().any(|b| b["type"] == "tool_result") {
                return false;
            }
            match blocks.iter().find_map(|b| b["text"].as_str()) {
                Some(t) => t,
                None => return false,
            }
        }
        _ => return false,
    };
    let t = text.trim_start();
    // The summary Claude Code writes when a session is compacted or continued is not a prompt.
    if t.starts_with("This session is being continued from a previous conversation") {
        return false;
    }
    !t.is_empty() && !(t.starts_with('<') && t[1..].starts_with(|c: char| c.is_ascii_lowercase()))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

fn add(total: &mut Usage, u: Usage) {
    total.input_tokens += u.input_tokens;
    total.output_tokens += u.output_tokens;
    total.cache_read_tokens += u.cache_read_tokens;
    total.cache_write_tokens += u.cache_write_tokens;
}

/// The billing word for a tool and source, matching `usage::pricing::billing_for`.
fn billing(tool: Tool, source: Option<&str>) -> &'static str {
    let provider = match (tool, source) {
        (_, Some(s)) => s,
        (Tool::ClaudeCode, None) => "claudeCode",
        (Tool::Antigravity, None) => "antigravity",
        (Tool::Codex, None) => "codex",
        (Tool::Grok, None) => "grok",
        (Tool::Hub | Tool::ClaudeAi, None) => "local",
    };
    match pricing::billing_for(provider) {
        crate::usage::model::BillingKind::ApiBilled => "api",
        crate::usage::model::BillingKind::Plan => "plan",
        crate::usage::model::BillingKind::Quota => "quota",
        crate::usage::model::BillingKind::Local => "local",
    }
}

/// One run segment of the chat: the tool session it ran in and what billed it.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub tool: Tool,
    pub chat_id: String,
    pub source: Option<String>,
    pub model: String,
    /// When this segment started; a Claude Code session used by several segments (a switch back
    /// with another source) bills each message by the segment it arrived in.
    pub started_ms: u64,
}

/// Adds up a chat's parts. `claude` reads a Claude Code session by id; `hub` returns a Hub
/// chat's ledger events. Kept apart from the command so it can be tested.
pub fn combine(
    parts: &[Part],
    claude: impl Fn(&str) -> Option<SessionTotals>,
    hub: impl Fn(&str) -> Vec<ChatUsageEvent>,
) -> ChatStats {
    combine_with(parts, claude, |_| None, |_| None, hub)
}

/// `combine` with readers for Codex and Grok sessions too (T-108, T-230); their parts are read
/// like a Claude Code one but are never billed per token here.
pub fn combine_with(
    parts: &[Part],
    claude: impl Fn(&str) -> Option<SessionTotals>,
    codex: impl Fn(&str) -> Option<SessionTotals>,
    grok: impl Fn(&str) -> Option<SessionTotals>,
    hub: impl Fn(&str) -> Vec<ChatUsageEvent>,
) -> ChatStats {
    let mut stats = ChatStats {
        complete: true,
        ..ChatStats::default()
    };
    let mut done: HashSet<(Tool, String)> = HashSet::new();
    let mut total = Usage::default();
    let mut cost: Option<f64> = None;
    for part in parts {
        if !done.insert((part.tool, part.chat_id.clone())) {
            continue;
        }
        let bill = billing(part.tool, part.source.as_deref());
        match part.tool {
            Tool::ClaudeCode | Tool::Codex | Tool::Grok => {
                let (name, read) = match part.tool {
                    Tool::Codex => ("Codex", codex(&part.chat_id)),
                    Tool::Grok => ("Grok", grok(&part.chat_id)),
                    _ => ("Claude Code", claude(&part.chat_id)),
                };
                let Some(s) = read else {
                    unreported(&mut stats, name);
                    continue;
                };
                add(&mut total, s.usage);
                stats.turns.extend(s.turns);
                // Every segment that ran in this session, oldest first: each message is billed
                // by the one it arrived in.
                let mut segments: Vec<&Part> = parts
                    .iter()
                    .filter(|p| p.tool == part.tool && p.chat_id == part.chat_id)
                    .collect();
                segments.sort_by_key(|p| p.started_ms);
                let mut rows: Vec<(usize, String, u32, Usage)> = Vec::new();
                for m in s.messages {
                    let seg = segments
                        .iter()
                        .rposition(|p| p.started_ms <= m.ms)
                        .unwrap_or(0);
                    match rows.iter_mut().find(|r| r.0 == seg && r.1 == m.model) {
                        Some(r) => {
                            r.2 += u32::from(m.first_in_turn);
                            add(&mut r.3, m.usage);
                        }
                        None => rows.push((seg, m.model, u32::from(m.first_in_turn), m.usage)),
                    }
                }
                for (seg, model, turns, u) in rows {
                    let seg = segments[seg];
                    let bill = billing(seg.tool, seg.source.as_deref());
                    // Claude Code bills per token only when routed to the Anthropic API.
                    let c = (bill == "api").then(|| pricing::api_cost_usd(&model, u));
                    if let Some(c) = c {
                        *cost.get_or_insert(0.0) += c;
                    }
                    push_model(&mut stats.models, seg, model, turns, u, c, bill);
                }
            }
            Tool::Hub => {
                let events = hub(&part.chat_id);
                let mut per: HashMap<String, (u32, Usage, Option<f64>)> = HashMap::new();
                for e in &events {
                    let u = Usage {
                        input_tokens: e.input_tokens,
                        output_tokens: e.output_tokens,
                        cache_read_tokens: e.cache_read_tokens,
                        cache_write_tokens: 0,
                    };
                    add(&mut total, u);
                    // A Plain reply reports its usage once, so each event is one turn.
                    stats.turns.push(TurnStat {
                        tokens: u.input_tokens + u.output_tokens,
                        started_ms: e.timestamp_ms,
                        busy_ms: 0,
                    });
                    let entry = per.entry(e.model.clone()).or_default();
                    entry.0 += 1;
                    add(&mut entry.1, u);
                    if let Some(c) = e.cost_usd.filter(|_| e.api_billed) {
                        *entry.2.get_or_insert(0.0) += c;
                        *cost.get_or_insert(0.0) += c;
                    }
                }
                if events.is_empty() {
                    push_model(
                        &mut stats.models,
                        part,
                        part.model.clone(),
                        0,
                        Usage::default(),
                        None,
                        bill,
                    );
                }
                let mut rows: Vec<_> = per.into_iter().collect();
                rows.sort_by_key(|r| std::cmp::Reverse(r.1.0));
                for (model, (turns, u, c)) in rows {
                    push_model(&mut stats.models, part, model, turns, u, c, bill);
                }
            }
            Tool::Antigravity | Tool::ClaudeAi => {
                unreported(
                    &mut stats,
                    if part.tool == Tool::Antigravity {
                        "Antigravity"
                    } else {
                        "Claude"
                    },
                );
                push_model(
                    &mut stats.models,
                    part,
                    part.model.clone(),
                    0,
                    Usage::default(),
                    None,
                    bill,
                );
            }
        }
    }
    stats.turns.sort_by_key(|t| t.started_ms);
    stats.turn_count = u32::try_from(stats.turns.len()).unwrap_or(u32::MAX);
    stats.busy_ms = stats.turns.iter().map(|t| t.busy_ms).sum();
    if stats.turns.len() > MAX_TURNS {
        stats.turns.drain(..stats.turns.len() - MAX_TURNS);
    }
    stats.input_tokens = total.input_tokens;
    stats.output_tokens = total.output_tokens;
    stats.cache_read_tokens = total.cache_read_tokens;
    stats.cost_usd = cost;
    stats
}

fn unreported(stats: &mut ChatStats, tool: &str) {
    stats.complete = false;
    if !stats.unreported.iter().any(|t| t == tool) {
        stats.unreported.push(tool.to_string());
    }
}

fn push_model(
    models: &mut Vec<ModelStat>,
    part: &Part,
    model: String,
    turns: u32,
    u: Usage,
    cost: Option<f64>,
    bill: &str,
) {
    let tokens = u.input_tokens + u.output_tokens;
    match models
        .iter_mut()
        .find(|m| m.model == model && m.source == part.source && m.tool == part.tool)
    {
        Some(m) => {
            m.turns += turns;
            m.tokens += tokens;
            if let Some(c) = cost {
                *m.cost_usd.get_or_insert(0.0) += c;
            }
        }
        None => models.push(ModelStat {
            tool: part.tool,
            source: part.source.clone(),
            model,
            turns,
            tokens,
            cost_usd: cost,
            billing: bill.to_string(),
        }),
    }
}

/// The chat's totals for the context panel. Async: a long Claude Code session takes a moment
/// to read.
#[tauri::command]
pub fn get_chat_stats(
    chats: State<'_, ChatsState>,
    usage: State<'_, UsageState>,
    tool: Tool,
    id: String,
) -> Result<ChatStats, String> {
    let parts = parts_of(&chats, tool, &id)?;
    Ok(stats_of(&chats, &usage, &parts))
}

/// What a whole conversation has used: its own replies and the subagents it started through
/// Central (T-135). Mirrors `ChatSpend` in `api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSpend {
    pub main: SpendTotals,
    pub subagents: SpendTotals,
    pub subagent_count: usize,
}

/// The Context card's "Whole chat" part. The chat's own figures are `get_chat_stats`'s, so the
/// two never disagree; Antigravity's, which that can't read, come from the usage ledger.
#[tauri::command]
pub fn get_chat_spend(
    chats: State<'_, ChatsState>,
    usage: State<'_, UsageState>,
    subs: State<'_, crate::subagents::Subagents>,
    tool: Tool,
    id: String,
) -> Result<ChatSpend, String> {
    let parts = parts_of(&chats, tool, &id)?;
    let stats = stats_of(&chats, &usage, &parts);
    let ids = |keep: &dyn Fn(&Part) -> bool| {
        let mut ids: Vec<String> = parts
            .iter()
            .filter(|p| keep(p))
            .map(|p| p.chat_id.clone())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    };
    let mut main = usage.chat_totals(&ids(&|p| p.tool == Tool::Antigravity))?;
    main.input_tokens += stats.input_tokens;
    main.output_tokens += stats.output_tokens;
    main.cached_tokens += stats.cache_read_tokens;
    main.cost_usd += stats.cost_usd.unwrap_or(0.0);
    let started = subs.started_by(&ids(&|_| true));
    Ok(ChatSpend {
        main,
        subagents: usage.chat_totals(&started)?,
        subagent_count: started.len(),
    })
}

/// Every hub subagent this conversation started, oldest first, from their saved logs, so
/// Activity still lists them after the next message or a restart (T-142: their chats aren't in
/// the sidebar). One whose log was dropped (over the 200 kept) is left out. Called by
/// `SubagentList`.
#[tauri::command]
pub fn list_chat_subagents(
    chats: State<'_, ChatsState>,
    subs: State<'_, crate::subagents::Subagents>,
    tool: Tool,
    id: String,
) -> Result<Vec<crate::providers::Subagent>, String> {
    let ids: Vec<String> = parts_of(&chats, tool, &id)?
        .into_iter()
        .map(|p| p.chat_id)
        .collect();
    Ok(subs
        .started_by(&ids)
        .iter()
        .filter(|sub| crate::subagents::valid_sub_id(sub))
        .filter_map(|sub| subs.row(sub))
        .collect())
}

/// The sessions one conversation ran in: one, or one per model switch and context reset.
fn parts_of(chats: &ChatsState, tool: Tool, id: &str) -> Result<Vec<Part>, String> {
    if !super::runs::valid_id(id) {
        return Err("This chat's id isn't valid.".into());
    }
    let summary = chats
        .summary(tool, id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;
    let thread = chats.threads.find_by_chat(tool, id);
    Ok(match thread.as_ref() {
        Some(t) if !t.segments.is_empty() => t
            .segments
            .iter()
            .map(|s| Part {
                tool: s.tool,
                chat_id: s.chat_id.clone(),
                source: s.source.clone(),
                model: s.model.clone(),
                started_ms: s.started_ms,
            })
            .collect(),
        _ => {
            let (t_tool, source, model, _, _) =
                super::runs::current_model_tuple(chats, &summary, None);
            vec![Part {
                tool: t_tool,
                chat_id: id.to_string(),
                source,
                model,
                started_ms: 0,
            }]
        }
    })
}

fn stats_of(chats: &ChatsState, usage: &UsageState, parts: &[Part]) -> ChatStats {
    combine_with(
        parts,
        |cid| chats.claude_path(cid).and_then(|p| read_claude_session(&p)),
        |cid| {
            super::codex::find_file(&super::codex_sessions(&chats.roots), cid)
                .and_then(|p| super::codex::read_session_totals(&p))
        },
        |cid| {
            super::grok::find_dir(&chats.roots.grok_sessions(), cid)
                .and_then(|d| super::grok::read_session_totals(&d))
        },
        |cid| usage.chat_events(cid).unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(lines: &[&str]) -> SessionTotals {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("s.jsonl");
        std::fs::write(&path, lines.join("\n")).unwrap();
        read_claude_session(&path).unwrap()
    }

    #[test]
    fn claude_turns_count_each_message_once() {
        let s = session(&[
            r#"{"type":"user","timestamp":"2026-12-12T10:00:00Z","message":{"role":"user","content":"<command-name>/clear</command-name>"}}"#,
            r#"{"type":"user","timestamp":"2026-12-12T10:00:01Z","message":{"role":"user","content":"Fix the bug"}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-12T10:00:05Z","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":100,"cache_creation_input_tokens":50,"cache_read_input_tokens":1000,"output_tokens":20}}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-12T10:00:06Z","message":{"id":"m1","model":"claude-opus-5-5","usage":{"input_tokens":100,"cache_creation_input_tokens":50,"cache_read_input_tokens":1000,"output_tokens":20}}}"#,
            r#"{"type":"user","timestamp":"2026-12-12T10:00:07Z","message":{"role":"user","content":[{"type":"tool_result","content":"ok"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-12T10:00:31Z","message":{"id":"m2","model":"claude-opus-5-5","usage":{"input_tokens":10,"cache_read_input_tokens":1200,"output_tokens":30}}}"#,
            r#"{"type":"user","timestamp":"2026-12-12T10:05:00Z","message":{"role":"user","content":[{"type":"text","text":"Now add a test"}]}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-12T10:05:10Z","message":{"id":"m3","model":"claude-sonnet-5-5","usage":{"input_tokens":5,"output_tokens":5}}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-12T10:05:11Z","message":{"id":"m4","model":"<synthetic>","usage":{"input_tokens":0,"output_tokens":0}}}"#,
        ]);
        assert_eq!(s.turns.len(), 2);
        assert_eq!(s.turns[0].tokens, 150 + 20 + 10 + 30);
        assert_eq!(s.turns[0].busy_ms, 30_000);
        assert_eq!(s.turns[1].tokens, 10);
        assert_eq!(
            s.usage,
            Usage {
                input_tokens: 165,
                output_tokens: 55,
                cache_read_tokens: 2200,
                cache_write_tokens: 50,
            }
        );
        let models: Vec<(&str, bool)> = s
            .messages
            .iter()
            .map(|m| (m.model.as_str(), m.first_in_turn))
            .collect();
        assert_eq!(
            models,
            [
                ("claude-opus-5-5", true),
                ("claude-opus-5-5", false),
                ("claude-sonnet-5-5", true)
            ]
        );
    }

    #[test]
    fn a_growing_session_is_read_from_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("grow.jsonl");
        let prompt =
            r#"{"type":"user","timestamp":"2026-12-12T10:00:00Z","message":{"content":"Go"}}"#;
        let reply = |id: &str| {
            format!(
                r#"{{"type":"assistant","timestamp":"2026-12-12T10:00:05Z","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":10,"output_tokens":1}}}}}}"#
            )
        };
        // The last line has no newline yet: it is still being written and waits.
        std::fs::write(&path, format!("{prompt}\n{}\n{}", reply("a"), reply("b"))).unwrap();
        let first = read_claude_session(&path).unwrap();
        assert_eq!(first.messages.len(), 1);
        // A pasted image: a line over the limit is skipped without being parsed.
        let huge = format!(
            "{{\"type\":\"user\",\"x\":\"{}\"}}",
            "a".repeat(MAX_LINE + 10)
        );
        std::fs::write(
            &path,
            format!(
                "{prompt}\n{}\n{}\n{huge}\n{}\n",
                reply("a"),
                reply("b"),
                reply("c")
            ),
        )
        .unwrap();
        let second = read_claude_session(&path).unwrap();
        assert_eq!(second.messages.len(), 3);
        assert_eq!(second.usage.input_tokens, 30);
        assert_eq!(second.turns.len(), 1);
    }

    #[test]
    fn a_continued_session_summary_is_not_a_turn() {
        assert!(!typed_prompt(&Value::String(
            "This session is being continued from a previous conversation that ran out of context."
                .into()
        )));
        assert!(typed_prompt(&Value::String("Continue the work".into())));
    }

    #[test]
    fn parts_add_up_with_cost_only_for_per_token_billing() {
        let claude = |id: &str| {
            (id == "c1").then(|| SessionTotals {
                turns: vec![TurnStat {
                    tokens: 1_000_000,
                    started_ms: 1,
                    busy_ms: 5,
                }],
                messages: vec![MessageUsage {
                    model: "claude-opus-5-5".into(),
                    ms: 1,
                    usage: Usage {
                        input_tokens: 1_000_000,
                        output_tokens: 0,
                        cache_read_tokens: 0,
                        cache_write_tokens: 0,
                    },
                    first_in_turn: true,
                }],
                usage: Usage {
                    input_tokens: 1_000_000,
                    output_tokens: 0,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                },
            })
        };
        let hub = |id: &str| {
            if id != "h1" {
                return Vec::new();
            }
            vec![ChatUsageEvent {
                timestamp_ms: 10,
                provider: "ollama".into(),
                model: "qwen".into(),
                api_billed: false,
                input_tokens: 40,
                output_tokens: 2,
                cache_read_tokens: 0,
                cost_usd: None,
            }]
        };
        let part = |tool, chat_id: &str, source: Option<&str>, model: &str| Part {
            tool,
            chat_id: chat_id.into(),
            source: source.map(str::to_string),
            model: model.into(),
            started_ms: 0,
        };
        // Signed-in Claude Code: plan, no cost.
        let plan = combine(&[part(Tool::ClaudeCode, "c1", None, "opus")], claude, hub);
        assert_eq!(plan.cost_usd, None);
        assert_eq!(plan.models[0].billing, "plan");
        // The same session through the Anthropic API costs its tokens; a Hub part adds a turn.
        let mixed = combine(
            &[
                part(Tool::ClaudeCode, "c1", Some("anthropicApi"), "opus"),
                part(Tool::Hub, "h1", Some("ollama"), "qwen"),
                part(Tool::ClaudeCode, "c1", Some("anthropicApi"), "opus"),
                part(Tool::Antigravity, "a1", None, "gemini-4-neon"),
            ],
            claude,
            hub,
        );
        assert_eq!(mixed.turn_count, 2);
        assert_eq!(mixed.input_tokens, 1_000_040);
        assert!(mixed.cost_usd.is_some_and(|c| c > 0.0));
        assert_eq!(mixed.models.len(), 3);
        assert_eq!(mixed.models[1].billing, "local");
        assert_eq!(mixed.models[1].turns, 1);
        assert!(!mixed.complete);
        assert_eq!(mixed.unreported, ["Antigravity"]);
        assert_eq!(mixed.busy_ms, 5);
    }

    #[test]
    fn a_switch_back_bills_each_message_by_its_segment() {
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 0,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        };
        let msg = |ms| MessageUsage {
            model: "claude-opus-5-5".into(),
            ms,
            usage,
            first_in_turn: true,
        };
        let claude = |_: &str| {
            Some(SessionTotals {
                turns: Vec::new(),
                messages: vec![msg(10), msg(30)],
                usage: Usage {
                    input_tokens: 2_000_000,
                    ..Usage::default()
                },
            })
        };
        let part = |source: Option<&str>, started_ms| Part {
            tool: Tool::ClaudeCode,
            chat_id: "c1".into(),
            source: source.map(str::to_string),
            model: "opus".into(),
            started_ms,
        };
        // Started on the plan, continued on the Anthropic API from ms 20.
        let s = combine(
            &[part(None, 0), part(Some("anthropicApi"), 20)],
            claude,
            |_| Vec::new(),
        );
        assert_eq!(s.models.len(), 2);
        assert_eq!(s.models[0].billing, "plan");
        assert_eq!(s.models[0].cost_usd, None);
        assert_eq!(s.models[1].billing, "api");
        let api = s.models[1].cost_usd.unwrap();
        assert!(api > 0.0);
        assert_eq!(s.cost_usd, Some(api));
    }
}
