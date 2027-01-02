//! Context handoff rendering, context-window budgeting, and background summary writer (T-046).
//! Keeps a single deduplicated worker thread that updates `ThreadStore::handoff` after replies
//! when a chat has grown > 8,000 chars, and provides pure renderers for handoff, switch-back
//! (never stacking older handoffs), and full-history carryover.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

use super::ChatsState;
use super::backends::ChatBackend;
use super::model::{ChatSummary, Message, Role, Tool};
use super::runs::{find_claude, plain_provider_with_timeout, valid_model};
use super::threads::{HandoffRecord, Segment};
use crate::extensions::roots::Roots;
use crate::providers::claude_backend::{self, Backend};
use crate::providers::credentials::WindowsCredentialStore;
use crate::providers::process::{self, CliCommand, Limits, LineParser};
use crate::providers::{
    Effort, PermissionMode, Provider, ProviderEvent, TaskRequest, Usage, antigravity, claude_cli,
    ollama,
};
use crate::store::StoreState;
use crate::store::model::{AppSettings, HandoffWriter, is_secret_separator, looks_like_secret};
use crate::usage::now_ms;

pub const HANDOFF_START: &str = "<!-- hub-handoff -->";
pub const HANDOFF_END: &str = "<!-- /hub-handoff -->";

/// Minimum new characters since the last saved handoff before a background refresh triggers.
pub const HANDOFF_STALE_CHARS: usize = 1_600;
/// Turn count and character floor that trigger a summary refresh on multi-turn chats even when
/// individual replies are brief.
pub const HANDOFF_MIN_TURNS: usize = 6;
pub const HANDOFF_MIN_TURN_CHARS: usize = 600;

const FIRST_REQUEST_MAX_CHARS: usize = 1_200;
const SUMMARY_RECENT_TURNS: usize = 4;
const SUMMARY_RECENT_MAX_CHARS: usize = 2_400;

/// Maximum wait for a missing or stale handoff during `switch_chat_model`.
pub const SWITCH_WAIT_TIMEOUT: Duration = Duration::from_secs(20);

/// Maximum wait for an explicit `refresh_chat_handoff` click.
pub(crate) const REFRESH_WAIT_TIMEOUT: Duration = Duration::from_secs(65);

/// Maximum time `drain_task_text_and_usage` waits for a single background writer run.
const WRITER_RUN_TIMEOUT: Duration = Duration::from_secs(60);

const WRITER_SYSTEM_PROMPT: &str = "\
You write tight, bullet-point context handoffs so another AI model can continue an ongoing chat immediately.\n\
Use markdown bullets under ONLY the headings that apply (skip empty headings): \
## Goal, ## Decisions, ## State, ## Files, ## Open.\n\
Keep exact passcodes, values, file paths, symbol names, commands, errors, and unresolved items verbatim.\n\
Omit greetings, acknowledgements, tool-call syntax, failed attempts unless unresolved, and repetition.\n\
Aim for under 120 words on short chats and under 350 words on long chats.";

/// Approximate token count (~4 chars per token, rounded up).
pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(4)
}

/// Number of non-empty `User`/`Assistant` turns added since `covered_count`.
pub fn delta_turn_count(messages: &[Message], covered_count: usize) -> usize {
    messages
        .get(covered_count..)
        .unwrap_or(&[])
        .iter()
        .filter(|m| matches!(m.role, Role::User | Role::Assistant) && !m.text.trim().is_empty())
        .count()
}

/// True when enough new text or multi-turn back-and-forth has accumulated to summarize.
pub fn should_refresh_handoff(
    total_chars: usize,
    covered_chars: usize,
    delta_turns: usize,
) -> bool {
    let delta_chars = total_chars.saturating_sub(covered_chars);
    delta_chars > HANDOFF_STALE_CHARS
        || (delta_turns >= HANDOFF_MIN_TURNS && delta_chars >= HANDOFF_MIN_TURN_CHARS)
}

/// Target handoff token budget: `min(window / 8, 4_000)` to keep switches lean.
pub fn handoff_budget_tokens(window: u64) -> u64 {
    (window / 8).min(4_000)
}

/// Target handoff character budget (~4 chars per token).
pub fn handoff_budget_chars(window: u64) -> usize {
    (handoff_budget_tokens(window).saturating_mul(4)) as usize
}

/// Target character budget when replacing a handoff with an on-disk `HANDOFF.md` file.
pub fn handoff_file_budget_chars(window: u64) -> usize {
    (((window / 6).min(6_000)).saturating_mul(4)) as usize
}

/// A recent `HANDOFF.md` file detected inside the chat's project folder (T-046).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DetectedHandoffFile {
    pub path: PathBuf,
    pub display_name: String,
    pub content: String,
    pub modified_ms: u64,
}

fn extract_handoff_rel_paths(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '`' | '"' | '\'' | '(' | ')' | '[' | ']' | '<' | '>' | ','
            )
    }) {
        let mut normalized = raw.replace('\\', "/");
        if let Some(rest) = normalized.strip_prefix("./") {
            normalized = rest
                .trim_matches(|c: char| matches!(c, ':' | ';' | '!' | '?'))
                .trim_end_matches('.')
                .to_string();
        } else {
            normalized = normalized
                .trim_matches(|c: char| matches!(c, '.' | ':' | ';' | '!' | '?'))
                .to_string();
        }
        while let Some(rest) = normalized.strip_prefix("./") {
            normalized = rest.to_string();
        }
        let lower = normalized.to_ascii_lowercase();
        if !normalized.is_empty()
            && (lower == "handoff.md" || lower.ends_with("/handoff.md"))
            && !normalized.starts_with('/')
            && !normalized.contains(':')
            && !out
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&normalized))
        {
            out.push(normalized);
        }
    }
    out
}

/// Looks for a `HANDOFF.md` inside `folder` written or referenced during the chat, returning the
/// freshest file (bounded inside canonical `folder`, 1..=262_144 bytes). Both kinds must be no
/// newer than `activity_ms` + 5 min (later files belong to another chat); unmentioned defaults
/// must also be within 5 min before it, mentioned files within 24 h before it.
pub fn find_recent_handoff_file(
    folder: Option<&str>,
    recent_messages: &[Message],
    activity_ms: u64,
    min_mtime_ms: Option<u64>,
) -> Option<DetectedHandoffFile> {
    let folder_str = folder?.trim();
    if folder_str.is_empty() {
        return None;
    }
    let canon_folder = std::fs::canonicalize(Path::new(folder_str)).ok()?;
    if !canon_folder.is_dir() {
        return None;
    }

    let tail: Vec<String> = recent_messages
        .iter()
        .filter(|m| matches!(m.role, Role::User | Role::Assistant))
        .filter_map(|m| {
            let txt = spoken_text(m);
            let txt = txt.trim();
            (!txt.is_empty()).then(|| txt.to_string())
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .take(6)
        .collect();

    let mut rel_candidates: Vec<(String, bool)> = Vec::new();
    for t in &tail {
        for rel in extract_handoff_rel_paths(t) {
            if !rel_candidates
                .iter()
                .any(|(c, _)| c.eq_ignore_ascii_case(&rel))
            {
                rel_candidates.push((rel, true));
            }
        }
    }
    for def in ["brain/work/HANDOFF.md", "HANDOFF.md"] {
        if !rel_candidates
            .iter()
            .any(|(c, _)| c.eq_ignore_ascii_case(def))
        {
            rel_candidates.push((def.to_string(), false));
        }
    }

    const MAX_HANDOFF_BYTES: u64 = 262_144;
    const RECENT_MENTION_WINDOW_MS: u64 = 24 * 3_600 * 1_000;
    const RECENT_WRITE_WINDOW_MS: u64 = 5 * 60 * 1_000;

    let mut seen_paths: Vec<PathBuf> = Vec::new();
    let mut best: Option<DetectedHandoffFile> = None;

    for (rel, explicit) in rel_candidates {
        let joined = canon_folder.join(&rel);
        let Ok(canon_file) = std::fs::canonicalize(&joined) else {
            continue;
        };
        if !canon_file.starts_with(&canon_folder) || seen_paths.contains(&canon_file) {
            continue;
        }
        seen_paths.push(canon_file.clone());

        let Ok(meta) = std::fs::metadata(&canon_file) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_HANDOFF_BYTES {
            continue;
        }
        let mtime_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);

        // Never reuse a file written before the current segment started, even if mentioned again.
        if let Some(min_t) = min_mtime_ms
            && mtime_ms < min_t
        {
            continue;
        }
        // A file newer than this chat's own activity belongs to another chat in the folder.
        if mtime_ms > activity_ms.saturating_add(RECENT_WRITE_WINDOW_MS) {
            continue;
        }
        let fresh_by_mention =
            explicit && mtime_ms >= activity_ms.saturating_sub(RECENT_MENTION_WINDOW_MS);
        let fresh_by_mtime = mtime_ms >= activity_ms.saturating_sub(RECENT_WRITE_WINDOW_MS);
        if !fresh_by_mention && !fresh_by_mtime {
            continue;
        }

        let Ok(content) = std::fs::read_to_string(&canon_file) else {
            continue;
        };
        if content.trim().is_empty() {
            continue;
        }
        let display_name = canon_file
            .strip_prefix(&canon_folder)
            .ok()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or(rel);

        if best.as_ref().is_none_or(|b| mtime_ms > b.modified_ms) {
            best = Some(DetectedHandoffFile {
                path: canon_file,
                display_name,
                content,
                modified_ms: mtime_ms,
            });
        }
    }

    best
}

/// Replaces credential-shaped words (API keys, JWTs, long hex, `Bearer <token>`) with
/// `[redacted]`, keeping all other text and spacing. Used before a summary is saved or a
/// `HANDOFF.md` is seeded; detection is `store::model::looks_like_secret`.
pub fn redact_secrets(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let mut after_bearer = false;
    let flush = |word: &mut String, out: &mut String, after_bearer: &mut bool| {
        if word.is_empty() {
            return;
        }
        if *after_bearer || looks_like_secret(word) {
            out.push_str("[redacted]");
        } else {
            out.push_str(word);
        }
        *after_bearer = word.eq_ignore_ascii_case("bearer");
        word.clear();
    };
    for c in text.chars() {
        if is_secret_separator(c) {
            flush(&mut word, &mut out, &mut after_bearer);
            if !c.is_whitespace() {
                after_bearer = false;
            }
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out, &mut after_bearer);
    out
}

/// Formats an on-disk `HANDOFF.md` file as a handoff seed trimmed to `budget_chars`, with
/// credential-shaped words redacted.
pub fn render_handoff_from_file(file: &DetectedHandoffFile, budget_chars: usize) -> String {
    if budget_chars == 0 {
        return String::new();
    }
    let header = format!("Handoff file ({}):\n", file.display_name);
    let header_len = header.chars().count();
    if budget_chars <= header_len {
        return cap_chars(header.trim_end(), budget_chars);
    }
    let body = cap_chars(
        redact_secrets(file.content.trim()).trim(),
        budget_chars - header_len,
    );
    format!("{header}{body}")
}

/// Full-history carryover token budget: `(window * 3) / 5`, capped at 120,000 for CLI stdin safety.
pub fn full_history_budget_tokens(window: u64) -> u64 {
    ((window.saturating_mul(3)) / 5).min(120_000)
}

/// Full-history carryover character budget (~4 chars per token).
pub fn full_history_budget_chars(window: u64) -> usize {
    (full_history_budget_tokens(window).saturating_mul(4)) as usize
}

/// Resolves the model's context window in tokens for handoff and full-history budgeting.
/// Parses `-64k`/`-128k`/`-32k`/`64k` tags on Ollama/Strata, honours `ollama_ctx`, probes
/// Ollama `/api/show` (short timeout, cached), and falls back to 32,000 for unknown local models.
pub fn context_window_tokens(
    tool: Tool,
    source: Option<&str>,
    model: &str,
    ollama_ctx: Option<u32>,
) -> u64 {
    let lower = model.trim().to_ascii_lowercase();
    match source {
        Some("anthropic") => 200_000,
        Some("openai") => 200_000,
        Some("xai") => {
            if lower.starts_with("grok-4.3") {
                1_000_000
            } else {
                500_000
            }
        }
        Some("freellm") => {
            if lower.contains("claude") {
                200_000
            } else if lower.contains("gemini") {
                1_000_000
            } else {
                parse_context_tag(&lower).unwrap_or(128_000)
            }
        }
        // What Ollama is running it at now if loaded; else the setting a caller passes; else
        // the name tag or the model's declared size.
        Some("ollama") => crate::providers::ollama::running_context_length(
            crate::providers::ollama::DEFAULT_BASE_URL,
            model.trim(),
            Duration::from_millis(300),
        )
        .or_else(|| ollama_ctx.filter(|&n| n > 0).map(u64::from))
        .or_else(|| parse_context_tag(&lower))
        .or_else(|| cached_ollama_context_length(model))
        .unwrap_or(32_000),
        // The size picked in the Load form when the hub loaded it; else a name tag; else 32k.
        Some("strata") => crate::providers::strata_runtime::loaded_context_tokens(model.trim())
            .or_else(|| parse_context_tag(&lower))
            .unwrap_or(32_000),
        _ => match tool {
            // Only a budget for sizing handoffs: the context meter shows the window Claude Code
            // reports (`ChatRuns::context_windows`), never this.
            Tool::ClaudeCode => 200_000,
            Tool::Codex => 200_000,
            Tool::Grok => 256_000,
            Tool::Antigravity => {
                if lower.starts_with("claude-") {
                    200_000
                } else {
                    1_000_000
                }
            }
            _ => 32_000,
        },
    }
}

fn parse_context_tag(lower_model: &str) -> Option<u64> {
    for part in lower_model.split(['-', '_', ':', '/']) {
        if let Some(num) = part.strip_suffix('k')
            && !num.is_empty()
            && num.chars().all(|c| c.is_ascii_digit())
            && let Ok(k) = num.parse::<u64>()
            && (4..=2048).contains(&k)
        {
            return Some(k * 1024);
        }
    }
    None
}

fn cached_ollama_context_length(model: &str) -> Option<u64> {
    if !valid_model(model) {
        return None;
    }
    type ContextCache = HashMap<String, (Instant, Option<u64>)>;
    static CACHE: Mutex<Option<ContextCache>> = Mutex::new(None);
    let now = Instant::now();
    {
        let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let map = guard.get_or_insert_with(HashMap::new);
        if let Some((at, val)) = map.get(model) {
            let ttl = if val.is_some() {
                Duration::from_secs(120)
            } else {
                Duration::from_secs(15)
            };
            if now.duration_since(*at) < ttl {
                return *val;
            }
        }
    }
    let probed =
        ollama::model_context_length(ollama::DEFAULT_BASE_URL, model, Duration::from_millis(250));
    let mut guard = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    map.insert(model.to_string(), (Instant::now(), probed));
    probed
}

/// Wraps a seeded context block and the user's message with `<!-- hub-handoff -->` markers so
/// transcript stitching and switch-back delta extraction can strip the seed cleanly.
pub fn wrap_seeded_prompt(seed: &str, user_prompt: &str) -> String {
    let seed = seed.trim();
    if seed.is_empty() {
        return user_prompt.to_string();
    }
    // Neutralize any accidental closing marker inside the seed so strip_seeded_prompt never stops early.
    let safe_seed = seed.replace(HANDOFF_END, "");
    format!("{HANDOFF_START}\n{safe_seed}\n{HANDOFF_END}\n\n{user_prompt}")
}

/// A message as its writer meant it: the owner's without a handoff wrapper, a reply without the
/// hidden lines written for Central.
pub(super) fn spoken_text(m: &Message) -> std::borrow::Cow<'_, str> {
    if m.role == Role::User {
        strip_seeded_prompt(&m.text).into()
    } else {
        super::next_prompt::strip_reply(&m.text)
    }
}

/// Strips a leading `<!-- hub-handoff -->...<!-- /hub-handoff -->` wrapper if present,
/// returning only the user's typed message. In Plan mode Antigravity saves the message with
/// `/plan ` in front of the wrapper, which goes too (T-191); a message without one is left as is.
pub fn strip_seeded_prompt(text: &str) -> &str {
    let trimmed = text.trim_start();
    let trimmed = trimmed
        .strip_prefix("/plan")
        .map(str::trim_start)
        .filter(|rest| rest.starts_with(HANDOFF_START))
        .unwrap_or(trimmed);
    if let Some(rest) = trimmed.strip_prefix(HANDOFF_START)
        && let Some((_, after)) = rest.split_once(HANDOFF_END)
    {
        return after.trim_start_matches(['\r', '\n']);
    }
    text
}

/// Truncates `s` to at most `max_chars` characters, appending an ellipsis when shortened.
fn cap_chars(s: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let len = s.chars().count();
    if len <= max_chars {
        return s.to_string();
    }
    if max_chars == 1 {
        return "…".into();
    }
    let prefix: String = s.chars().take(max_chars - 1).collect();
    format!("{}…", prefix.trim_end())
}

/// Renders a compact handoff seed within `budget_chars`:
/// - Without a summary, fits the cleaned conversation directly when within budget (no duplicate
///   `Original request:` header), or keeps `first_request` + newest non-duplicate messages.
/// - With a summary, includes `Original request:` (capped), `Summary:`, and up to the last
///   `SUMMARY_RECENT_TURNS` (4) non-duplicate `User`/`Assistant` messages.
pub fn render_handoff(
    summary: Option<&str>,
    first_request: &str,
    recent: &[Message],
    budget_chars: usize,
) -> String {
    if budget_chars == 0 {
        return String::new();
    }

    let first = strip_seeded_prompt(first_request).trim();
    let spoken: Vec<(Role, String)> = recent
        .iter()
        .filter(|m| matches!(m.role, Role::User | Role::Assistant))
        .filter_map(|m| {
            let txt = spoken_text(m);
            let txt = txt.trim();
            (!txt.is_empty()).then(|| (m.role, txt.to_string()))
        })
        .collect();
    let clean_recent: Vec<(Role, &str)> = spoken.iter().map(|(r, t)| (*r, t.as_str())).collect();

    let format_turn = |(role, txt): (Role, &str)| {
        let prefix = match role {
            Role::User => "User: ",
            Role::Assistant => "Assistant: ",
            _ => "",
        };
        format!("{prefix}{txt}")
    };

    let sum = summary.map(str::trim).filter(|s| !s.is_empty());
    if sum.is_none() && !clean_recent.is_empty() {
        let whole = clean_recent
            .iter()
            .copied()
            .map(format_turn)
            .collect::<Vec<_>>()
            .join("\n\n");
        if whole.chars().count() <= budget_chars {
            return whole;
        }
    }

    let mut sections: Vec<String> = Vec::new();
    let mut used = 0usize;
    let mut included_first = false;

    if !first.is_empty() {
        let header = "Original request:\n";
        let header_len = header.chars().count();
        let first_cap = ((budget_chars * 2) / 5).clamp(1, FIRST_REQUEST_MAX_CHARS);
        if budget_chars > header_len {
            let body_cap = first_cap.min(budget_chars - header_len);
            let body = cap_chars(first, body_cap);
            let sec = format!("{header}{body}");
            used += sec.chars().count();
            sections.push(sec);
            included_first = true;
        }
    }

    if let Some(sum) = sum {
        let sep = if sections.is_empty() { 0 } else { 2 };
        let header = "Summary:\n";
        let header_len = header.chars().count();
        let remaining = budget_chars.saturating_sub(used + sep);
        if remaining > header_len {
            let body = cap_chars(sum, remaining - header_len);
            let sec = format!("{header}{body}");
            used += sep + sec.chars().count();
            sections.push(sec);
        }
    }

    let skip_dup_first = included_first
        && clean_recent
            .first()
            .is_some_and(|&(r, t)| r == Role::User && t == first);
    let tail_slice = if skip_dup_first {
        &clean_recent[1..]
    } else {
        &clean_recent[..]
    };
    let tail_limit = if sum.is_some() {
        SUMMARY_RECENT_TURNS
    } else {
        tail_slice.len()
    };
    let tail_start = tail_slice.len().saturating_sub(tail_limit);
    let recent_pool = &tail_slice[tail_start..];

    if !recent_pool.is_empty() {
        let sep = if sections.is_empty() { 0 } else { 2 };
        let header = "Recent messages:\n";
        let header_len = header.chars().count();
        let avail_budget = budget_chars.saturating_sub(used + sep + header_len);
        let avail = if sum.is_some() {
            avail_budget.min(SUMMARY_RECENT_MAX_CHARS)
        } else {
            avail_budget
        };
        if avail > 0 {
            let mut kept = Vec::new();
            let mut msg_used = 0usize;
            for &(role, txt) in recent_pool.iter().rev() {
                let entry = format_turn((role, txt));
                let entry_len = entry.chars().count();
                let between = if kept.is_empty() { 0 } else { 2 };
                if msg_used + between + entry_len <= avail {
                    msg_used += between + entry_len;
                    kept.push(entry);
                } else {
                    if kept.is_empty() && avail > 16 {
                        kept.push(cap_chars(&entry, avail));
                    }
                    break;
                }
            }
            if !kept.is_empty() {
                kept.reverse();
                sections.push(format!("{header}{}", kept.join("\n\n")));
            }
        }
    }

    sections.join("\n\n")
}

/// Renders a switch-back update starting with `"Since you were last here:"` followed by ONLY
/// the `User`/`Assistant` messages since leaving the target segment, budgeted and stripped of
/// any earlier handoff wrappers so handoffs never stack.
pub fn render_switch_back(delta_messages: &[Message], budget_chars: usize) -> String {
    let header = "Since you were last here:";
    let header_len = header.chars().count();
    if budget_chars <= header_len {
        return cap_chars(header, budget_chars);
    }
    let avail = budget_chars - header_len - 1;
    let body = format_turns_newest_first(delta_messages, avail);
    if body.is_empty() {
        format!("{header}\n(No new messages on the other model.)")
    } else {
        format!("{header}\n{body}")
    }
}

/// Renders a cross-tool full-history seed within `budget_chars`, newest turns kept if over budget.
pub fn render_full_history(messages: &[Message], budget_chars: usize) -> String {
    let header = "Conversation history:\n";
    let header_len = header.chars().count();
    if budget_chars <= header_len {
        return cap_chars(header, budget_chars);
    }
    let body = format_turns_newest_first(messages, budget_chars - header_len);
    if body.is_empty() {
        String::new()
    } else {
        format!("{header}{body}")
    }
}

fn format_turns_newest_first(messages: &[Message], budget_chars: usize) -> String {
    let mut kept = Vec::new();
    let mut used = 0usize;
    for m in messages.iter().rev() {
        if !matches!(m.role, Role::User | Role::Assistant) {
            continue;
        }
        let txt = spoken_text(m);
        let txt = txt.trim();
        if txt.is_empty() {
            continue;
        }
        let prefix = match m.role {
            Role::User => "User: ",
            Role::Assistant => "Assistant: ",
            _ => continue,
        };
        let entry = format!("{prefix}{txt}");
        let len = entry.chars().count();
        let sep = if kept.is_empty() { 0 } else { 2 };
        if used + sep + len <= budget_chars {
            used += sep + len;
            kept.push(entry);
        } else {
            if kept.is_empty() && budget_chars > prefix.len() + 8 {
                kept.push(cap_chars(&entry, budget_chars));
            }
            break;
        }
    }
    kept.reverse();
    kept.join("\n\n")
}

/// Single-worker deduplicated background queue for updating chat handoff summaries.
pub struct HandoffManager {
    inner: Arc<HandoffInner>,
}

struct HandoffInner {
    state: Mutex<QueueState>,
    cv: Condvar,
}

#[derive(Default)]
struct QueueState {
    worker_started: bool,
    pending: VecDeque<QueuedJob>,
    active: Option<ActiveJob>,
    last_error: HashMap<String, String>,
    /// Ollama model the writer is using right now, so unload logic can leave it loaded.
    ollama_model: Option<String>,
}

struct ActiveJob {
    key: String,
    tool: Tool,
    chat_id: String,
    thread_id: Option<String>,
}

struct QueuedJob {
    key: String,
    tool: Tool,
    chat_id: String,
    thread_id: Option<String>,
    force: bool,
    app: AppHandle,
}

impl Default for HandoffManager {
    fn default() -> Self {
        Self::new()
    }
}

impl HandoffManager {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(HandoffInner {
                state: Mutex::new(QueueState::default()),
                cv: Condvar::new(),
            }),
        }
    }

    /// Ollama model the background writer is running on right now (None when idle or when the
    /// writer is not an Ollama model). Read by the Ollama unload logic.
    pub fn active_ollama_model(&self) -> Option<String> {
        let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state.ollama_model.clone()
    }

    /// True if an update for this chat or thread is currently queued or running.
    pub fn is_updating(&self, tool: Tool, chat_id: &str, thread_id: Option<&str>) -> bool {
        let state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        is_updating_locked(&state, tool, chat_id, thread_id)
    }

    /// Queues a background handoff update (deduplicated per thread/chat key).
    pub fn enqueue(
        &self,
        app: AppHandle,
        tool: Tool,
        chat_id: String,
        thread_id: Option<String>,
        force: bool,
    ) {
        let key = job_key(tool, &chat_id, thread_id.as_deref());
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = state.pending.iter_mut().find(|j| {
            matches_job(
                &j.key,
                j.tool,
                &j.chat_id,
                j.thread_id.as_deref(),
                &key,
                tool,
                &chat_id,
                thread_id.as_deref(),
            )
        }) {
            if force {
                existing.force = true;
            }
            return;
        }
        if !force
            && state.active.as_ref().is_some_and(|a| {
                matches_job(
                    &a.key,
                    a.tool,
                    &a.chat_id,
                    a.thread_id.as_deref(),
                    &key,
                    tool,
                    &chat_id,
                    thread_id.as_deref(),
                )
            })
        {
            return;
        }
        let chat_key = job_key(tool, &chat_id, None);
        state.last_error.remove(&key);
        state.last_error.remove(&chat_key);
        let chat_id_for_err = chat_id.clone();
        let thread_id_for_err = thread_id.clone();
        state.pending.push_back(QueuedJob {
            key,
            tool,
            chat_id,
            thread_id,
            force,
            app,
        });
        if !state.worker_started {
            state.worker_started = true;
            let inner = Arc::clone(&self.inner);
            if let Err(e) = std::thread::Builder::new()
                .name("hub-handoff-worker".into())
                .spawn(move || worker_loop(inner))
            {
                // No worker will ever run this job: undo, so waiters don't block to timeout.
                state.worker_started = false;
                state.pending.pop_back();
                let msg = format!("Couldn't start the handoff writer: {e}.");
                eprintln!("central-hub: {msg}");
                state.last_error.insert(
                    job_key(tool, &chat_id_for_err, thread_id_for_err.as_deref()),
                    msg.clone(),
                );
                state
                    .last_error
                    .insert(job_key(tool, &chat_id_for_err, None), msg);
            }
        }
        self.inner.cv.notify_all();
    }

    /// Enqueues an update and waits up to `timeout` for it (and any in-flight update for the
    /// same chat/thread) to finish. Used by `refresh_chat_handoff` and `switch_chat_model`.
    pub fn run_and_wait(
        &self,
        app: AppHandle,
        tool: Tool,
        chat_id: String,
        thread_id: Option<String>,
        force: bool,
        timeout: Duration,
    ) -> Result<(), String> {
        let key = job_key(tool, &chat_id, thread_id.as_deref());
        self.enqueue(app, tool, chat_id.clone(), thread_id.clone(), force);
        let deadline = Instant::now() + timeout;
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        while is_updating_locked(&state, tool, &chat_id, thread_id.as_deref()) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("Timed out waiting for the handoff summary.".into());
            }
            let (next, timed) = self
                .inner
                .cv
                .wait_timeout(state, left)
                .unwrap_or_else(|e| e.into_inner());
            state = next;
            if timed.timed_out() && is_updating_locked(&state, tool, &chat_id, thread_id.as_deref())
            {
                return Err("Timed out waiting for the handoff summary.".into());
            }
        }
        let chat_key = job_key(tool, &chat_id, None);
        if let Some(err) = state
            .last_error
            .remove(&key)
            .or_else(|| state.last_error.remove(&chat_key))
        {
            return Err(err);
        }
        Ok(())
    }
}

fn job_key(tool: Tool, chat_id: &str, thread_id: Option<&str>) -> String {
    match thread_id {
        Some(tid) => format!("thread:{tid}"),
        None => format!("{}:{chat_id}", tool.key()),
    }
}

#[allow(clippy::too_many_arguments)]
fn matches_job(
    a_key: &str,
    a_tool: Tool,
    a_chat: &str,
    a_tid: Option<&str>,
    b_key: &str,
    b_tool: Tool,
    b_chat: &str,
    b_tid: Option<&str>,
) -> bool {
    a_key == b_key || (a_tool == b_tool && a_chat == b_chat) || (a_tid.is_some() && a_tid == b_tid)
}

fn is_updating_locked(
    state: &QueueState,
    tool: Tool,
    chat_id: &str,
    thread_id: Option<&str>,
) -> bool {
    let key = job_key(tool, chat_id, thread_id);
    if state.active.as_ref().is_some_and(|a| {
        matches_job(
            &a.key,
            a.tool,
            &a.chat_id,
            a.thread_id.as_deref(),
            &key,
            tool,
            chat_id,
            thread_id,
        )
    }) {
        return true;
    }
    state.pending.iter().any(|j| {
        matches_job(
            &j.key,
            j.tool,
            &j.chat_id,
            j.thread_id.as_deref(),
            &key,
            tool,
            chat_id,
            thread_id,
        )
    })
}

struct WorkerGuard(Arc<HandoffInner>);

impl Drop for WorkerGuard {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active = None;
        state.worker_started = false;
        self.0.cv.notify_all();
    }
}

/// Marks an Ollama model as the writer's current one until dropped (also on error or panic).
/// When constructed via `new_and_unload` (because the writer loaded the model itself), dropping
/// unloads it once nothing else in the hub is using it (T-061).
struct OllamaWriterGuard {
    inner: Arc<HandoffInner>,
    unload: Option<(AppHandle, String)>,
}

impl OllamaWriterGuard {
    fn new(inner: &Arc<HandoffInner>, model: &str) -> Self {
        let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state.ollama_model = Some(model.to_string());
        Self {
            inner: Arc::clone(inner),
            unload: None,
        }
    }

    fn new_and_unload(inner: &Arc<HandoffInner>, app: &AppHandle, model: &str) -> Self {
        let mut guard = Self::new(inner, model);
        guard.unload = Some((app.clone(), model.to_string()));
        guard
    }
}

/// True when the local handoff writer should unload `chosen` on finish: only if it was not
/// already loaded beforehand and no chat run or build job is using it now. Called by
/// `OllamaWriterGuard::drop`.
fn should_unload_writer_model(was_loaded: bool, chosen: &str, in_use: &[String]) -> bool {
    !was_loaded && !in_use.iter().any(|m| ollama::same_model(m, chosen))
}

impl Drop for OllamaWriterGuard {
    fn drop(&mut self) {
        {
            let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            state.ollama_model = None;
        }
        if let Some((app, model)) = self.unload.take() {
            let in_use = crate::system::ollama_models_in_use(&app);
            if should_unload_writer_model(false, &model, &in_use) {
                let _ = ollama::set_loaded(
                    ollama::DEFAULT_BASE_URL,
                    &model,
                    false,
                    Duration::from_secs(5),
                );
            }
        }
    }
}

fn worker_loop(inner: Arc<HandoffInner>) {
    let _guard = WorkerGuard(Arc::clone(&inner));
    loop {
        let job = {
            let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(j) = state.pending.pop_front() {
                    state.active = Some(ActiveJob {
                        key: j.key.clone(),
                        tool: j.tool,
                        chat_id: j.chat_id.clone(),
                        thread_id: j.thread_id.clone(),
                    });
                    break j;
                }
                state = inner.cv.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        };

        let result = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute_job(&job, &inner)
        })) {
            Ok(res) => res,
            Err(_) => Err("Handoff writer stopped unexpectedly.".into()),
        };

        let chat_key = job_key(job.tool, &job.chat_id, None);
        let mut state = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        state.active = None;
        match result {
            Ok(()) => {
                state.last_error.remove(&job.key);
                state.last_error.remove(&chat_key);
            }
            Err(e) => {
                state.last_error.insert(job.key.clone(), e.clone());
                state.last_error.insert(chat_key, e);
            }
        }
        inner.cv.notify_all();
    }
}

/// Runs one queued handoff update: collects the chat, asks the configured writer for a merged
/// summary of the next slice of unsummarised turns, redacts credentials and saves it. Called by
/// `worker_loop`. A slice over the prompt budget is summarised oldest-first and `covers_*` only
/// advance over what was included, so the next run picks up the rest.
fn execute_job(job: &QueuedJob, inner: &Arc<HandoffInner>) -> Result<(), String> {
    let chats = job.app.state::<ChatsState>();
    let settings = job.app.state::<StoreState>().get_settings();
    let ctx = collect_writer_context(&chats, job.tool, &job.chat_id)?;
    if ctx.messages.is_empty() {
        return Ok(());
    }
    if ctx.incomplete {
        return Err(
            "A part of this chat's history couldn't be read, so no summary was saved.".into(),
        );
    }
    let existing = ctx.thread.as_ref().and_then(|t| t.handoff.as_ref());
    let covered_chars = existing.map_or(0, |h| h.covers_chars);
    let covered_count = existing.map_or(0, |h| h.covers_count);
    if !job.force
        && !should_refresh_handoff(
            ctx.total_chars,
            covered_chars,
            delta_turn_count(&ctx.messages, covered_count),
        )
    {
        return Ok(());
    }

    // Nothing new since the saved summary: keep it rather than rebuild a partial one from the start.
    if existing.is_some_and(|prev| prev.covers_count > 0 && prev.covers_count >= ctx.messages.len())
    {
        return Ok(());
    }
    let (prev_summary, base, delta) = match existing {
        Some(prev) if prev.covers_count > 0 && prev.covers_count < ctx.messages.len() => (
            Some(prev.text.as_str()),
            prev.covers_count,
            &ctx.messages[prev.covers_count..],
        ),
        _ => (None, 0, &ctx.messages[..]),
    };
    let (prompt, consumed) = build_incremental_prompt(prev_summary, delta);
    let (text, writer) = match settings.handoff_writer {
        // Owner decision (T-046): "Local model (Ollama), else Haiku". The summary is redacted
        // for credential-shaped words before it is saved, whichever writer produced it.
        HandoffWriter::Local => match run_local_writer(&job.app, &settings, &prompt, inner) {
            Ok(res) => res,
            Err(_) => run_haiku_writer(&chats.roots, &prompt)?,
        },
        HandoffWriter::Haiku => run_haiku_writer(&chats.roots, &prompt)?,
        HandoffWriter::ChatModel => {
            let _ollama = (ctx.active_source.as_deref() == Some("ollama")
                && matches!(ctx.active_tool, Tool::Hub | Tool::ClaudeCode))
            .then(|| OllamaWriterGuard::new(inner, &ctx.active_model));
            run_chat_model_writer(
                &job.app,
                &chats,
                &settings,
                &ctx,
                WRITER_SYSTEM_PROMPT,
                &prompt,
            )?
        }
    };

    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("The handoff writer returned an empty summary.".into());
    }
    let redacted = redact_secrets(trimmed);
    let covers_count = base + consumed;
    let record = HandoffRecord {
        tokens_est: estimate_tokens(&redacted),
        text: redacted,
        covers_count,
        covers_chars: ctx.messages[..covers_count.min(ctx.messages.len())]
            .iter()
            .map(|m| m.text.chars().count())
            .sum(),
        updated_ms: now_ms(),
        writer,
    };
    chats
        .threads
        .save_handoff(&ctx.summary, ctx.initial_segment, record, job.force)?;
    Ok(())
}

#[derive(Clone)]
pub(super) struct WriterContext {
    pub(super) summary: ChatSummary,
    pub(super) thread: Option<super::threads::Thread>,
    pub(super) initial_segment: Segment,
    pub(super) messages: Vec<Message>,
    pub(super) total_chars: usize,
    pub(super) incomplete: bool,
    pub(super) active_tool: Tool,
    pub(super) active_source: Option<String>,
    pub(super) active_model: String,
    pub(super) active_effort: Option<Effort>,
}

pub(super) fn collect_writer_context(
    chats: &ChatsState,
    tool: Tool,
    id: &str,
) -> Result<WriterContext, String> {
    let summary = match chats.own_summary(tool, id) {
        Some(s) => s,
        None => {
            chats.list();
            chats
                .own_summary(tool, id)
                .ok_or("This chat is no longer in the list. Refresh and try again.")?
        }
    };
    let thread = chats.threads.find_by_chat(tool, id);
    let (_, raw_model) = chats.read_raw_messages(tool, id)?;
    let initial_segment = build_initial_segment(chats, &summary, raw_model.as_deref());
    let collected = chats.collect_thread_messages(tool, id)?;
    let (active_tool, active_source, active_model, active_effort) =
        match thread.as_ref().and_then(|t| t.segments.last()) {
            Some(seg) => (seg.tool, seg.source.clone(), seg.model.clone(), seg.effort),
            None => (
                initial_segment.tool,
                initial_segment.source.clone(),
                initial_segment.model.clone(),
                initial_segment.effort,
            ),
        };
    Ok(WriterContext {
        summary,
        thread,
        initial_segment,
        messages: collected.messages,
        total_chars: collected.total_chars,
        incomplete: collected.incomplete,
        active_tool,
        active_source,
        active_model,
        active_effort,
    })
}

/// Builds a `Segment` describing an un-threaded chat on disk so lazy thread creation
/// captures its model, source, engine and label accurately.
pub(crate) fn build_initial_segment(
    chats: &ChatsState,
    summary: &ChatSummary,
    claude_raw_model: Option<&str>,
) -> Segment {
    let (model, model_label, source, engine) = match summary.tool {
        Tool::Hub => match chats.hub.load(&summary.id) {
            Ok(chat) => {
                let label = ChatBackend {
                    source: chat.source.clone(),
                    model: chat.model.clone(),
                }
                .label();
                (
                    chat.model,
                    label,
                    Some(chat.source),
                    Some(super::runs::Engine::Plain),
                )
            }
            Err(_) => (
                String::new(),
                "Hub".into(),
                None,
                Some(super::runs::Engine::Plain),
            ),
        },
        Tool::ClaudeCode => {
            if let Some(b) = chats.backends.get(&summary.id) {
                (
                    b.model.clone(),
                    b.label(),
                    Some(b.source),
                    Some(super::runs::Engine::ClaudeCode),
                )
            } else if let Some(raw) = claude_raw_model {
                let (alias, label) = super::claude_models::normalize(raw);
                (alias, label, None, None)
            } else {
                (String::new(), "Claude Code".into(), None, None)
            }
        }
        Tool::Antigravity => (String::new(), "Antigravity".into(), None, None),
        // Grok's saved model id is also its label.
        Tool::Grok => (
            claude_raw_model.unwrap_or_default().to_string(),
            claude_raw_model.unwrap_or("Grok").to_string(),
            None,
            None,
        ),
        // Codex's own model id (from the session's last turn) is also its label.
        Tool::Codex => (
            claude_raw_model.unwrap_or_default().to_string(),
            claude_raw_model.unwrap_or("Codex").to_string(),
            None,
            None,
        ),
        other => (String::new(), other.label().to_string(), None, None),
    };
    Segment {
        tool: summary.tool,
        chat_id: summary.id.clone(),
        model,
        model_label,
        source,
        engine,
        effort: chats.effort_of(summary.tool, &summary.id),
        carry: None,
        handoff_text: None,
        handoff_tokens: None,
        is_switch_back: false,
        is_reset: false,
        started_ms: summary.updated_ms,
        start_index: 0,
        left_at_count: None,
    }
}

/// Builds the writer prompt from the previous summary plus the oldest turns of `delta` that fit
/// the budget; returns the prompt and how many `delta` messages it covers. Called by `execute_job`.
fn build_incremental_prompt(prev_summary: Option<&str>, delta: &[Message]) -> (String, usize) {
    const DELTA_BUDGET_CHARS: usize = 48_000;
    let (mut delta_text, consumed, omitted) = format_turns_oldest_first(delta, DELTA_BUDGET_CHARS);
    if omitted > 0 {
        delta_text.push_str(&format!(
            "\n\n({omitted} later turns are not included yet; they will be merged next time.)"
        ));
    }
    let prompt = match prev_summary.map(str::trim).filter(|s| !s.is_empty()) {
        Some(prev) => format!(
            "Merge ONLY the new messages into a tight, up-to-date bullet brief (drop obsolete facts and keep exact values/paths).\n\n\
             Existing handoff:\n{prev}\n\n\
             New messages:\n{delta_text}"
        ),
        None => format!(
            "Write a tight, bullet-point handoff brief for the conversation below.\n\n\
             Conversation:\n{delta_text}"
        ),
    };
    (prompt, consumed)
}

/// Formats turns oldest-first until `budget_chars` is reached. Returns the text, how many input
/// messages were consumed (index of the first message not included) and how many `User`/
/// `Assistant` turns were left out. Used by `build_incremental_prompt`.
fn format_turns_oldest_first(messages: &[Message], budget_chars: usize) -> (String, usize, usize) {
    let mut kept: Vec<String> = Vec::new();
    let mut used = 0usize;
    let mut consumed = messages.len();
    for (i, m) in messages.iter().enumerate() {
        let prefix = match m.role {
            Role::User => "User: ",
            Role::Assistant => "Assistant: ",
            _ => continue,
        };
        let txt = spoken_text(m);
        let txt = txt.trim();
        if txt.is_empty() {
            continue;
        }
        let entry = format!("{prefix}{txt}");
        let len = entry.chars().count();
        let sep = if kept.is_empty() { 0 } else { 2 };
        if used + sep + len <= budget_chars {
            used += sep + len;
            kept.push(entry);
        } else if kept.is_empty() {
            kept.push(cap_chars(&entry, budget_chars));
            consumed = i + 1;
            // Anything after an oversized first turn is left for the next run.
            let rest = count_turns(&messages[i + 1..]);
            return (kept.join("\n\n"), consumed, rest);
        } else {
            consumed = i;
            let omitted = count_turns(&messages[i..]);
            return (kept.join("\n\n"), consumed, omitted);
        }
    }
    (kept.join("\n\n"), consumed, 0)
}

fn count_turns(messages: &[Message]) -> usize {
    messages
        .iter()
        .filter(|m| matches!(m.role, Role::User | Role::Assistant) && !m.text.trim().is_empty())
        .count()
}

/// Runs the summary on the local Ollama model chosen in settings (`execute_job` falls back to
/// Haiku on error, per the owner's T-046 decision); marks that model as active for
/// `HandoffManager::active_ollama_model` while it runs, and unloads it on finish if this call
/// loaded it and nothing else in the hub is using it (T-061).
fn run_local_writer(
    app: &AppHandle,
    settings: &AppSettings,
    prompt: &str,
    inner: &Arc<HandoffInner>,
) -> Result<(String, String), String> {
    let models = ollama::list_models(ollama::DEFAULT_BASE_URL, Duration::from_millis(500))?;
    if models.is_empty() {
        return Err("Ollama has no installed models.".into());
    }
    let chosen = settings
        .handoff_local_model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|pref| {
            models
                .iter()
                .find(|m| ollama::same_model(&m.name, pref))
                .map(|m| m.name.clone())
        })
        .or_else(|| {
            models
                .iter()
                .find(|m| !m.name.to_ascii_lowercase().contains("embed"))
                .map(|m| m.name.clone())
        })
        .unwrap_or_else(|| models[0].name.clone());

    let was_loaded = ollama::is_loaded(
        ollama::DEFAULT_BASE_URL,
        &chosen,
        Duration::from_millis(500),
    )
    .unwrap_or(false);
    let _active = if was_loaded {
        OllamaWriterGuard::new(inner, &chosen)
    } else {
        OllamaWriterGuard::new_and_unload(inner, app, &chosen)
    };
    let provider = ollama::OllamaProvider {
        system: Some(WRITER_SYSTEM_PROMPT.to_string()),
        idle_timeout: Duration::from_secs(60),
        ..Default::default()
    };
    let task = provider.start(TaskRequest {
        prompt: prompt.to_string(),
        model: chosen.clone(),
        history: Vec::new(),
    });
    let text = drain_task_text(task)?;
    let display = chosen.strip_suffix(":latest").unwrap_or(&chosen);
    Ok((text, format!("Local ({display})")))
}

pub(super) fn handoff_temp_dir() -> Result<PathBuf, String> {
    let cwd = std::env::temp_dir().join("central-hub-handoff");
    std::fs::create_dir_all(&cwd).map_err(|e| format!("Couldn't prepare handoff folder: {e}."))?;
    Ok(cwd)
}

fn run_haiku_writer(roots: &Roots, prompt: &str) -> Result<(String, String), String> {
    let program = find_claude(&roots.home)
        .ok_or("Claude Code isn't installed where the hub can find it (claude.exe on PATH).")?;
    let cwd = handoff_temp_dir()?;
    let args = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--model",
        "haiku",
        "--no-session-persistence",
        "--system-prompt",
        WRITER_SYSTEM_PROMPT,
        "--tools",
        "",
        "--strict-mcp-config",
    ];
    let cmd = CliCommand {
        program,
        args: args.iter().map(Into::into).collect(),
        cwd,
        stdin: prompt.as_bytes().to_vec(),
        env_remove: vec![
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
            "ANTHROPIC_BASE_URL",
        ],
        env: Vec::new(),
    };
    let mut parser = claude_cli::Parser::default();
    let parse: LineParser = Box::new(move |line: &str| parser.line(line));
    let limits = Limits {
        idle: Duration::from_secs(60),
        grace: Duration::from_secs(5),
        raw_lines: false,
        stderr_lines: false,
    };
    let task =
        process::start(cmd, parse, limits).map_err(|e| format!("Couldn't start Haiku: {e}."))?;
    let text = drain_task_text(task)?;
    Ok((text, "Haiku".into()))
}

/// One call outside the chat to its own model, with `system` as the instructions and no tools.
/// Called by `execute_job` for a handoff and by `naming` for a chat's name.
pub(super) fn run_chat_model_writer(
    app: &AppHandle,
    chats: &ChatsState,
    settings: &AppSettings,
    ctx: &WriterContext,
    system: &str,
    prompt: &str,
) -> Result<(String, String), String> {
    match ctx.active_tool {
        Tool::Hub => {
            let src = ctx
                .active_source
                .as_deref()
                .ok_or("Missing source for Hub chat.")?;
            let model = &ctx.active_model;
            if !valid_model(model) {
                return Err("This chat's model name isn't valid.".into());
            }
            let provider = plain_provider_with_timeout(
                src,
                Arc::new(WindowsCredentialStore),
                Some(WRITER_RUN_TIMEOUT),
            )?;
            let _strata_use = (src == "strata")
                .then(|| crate::providers::strata_runtime::StrataUse::new(app.clone()));
            let task = provider.start(TaskRequest {
                prompt: format!("{system}\n\n{prompt}"),
                model: model.clone(),
                history: Vec::new(),
            });
            let meter = crate::usage::RunMeter::new(
                src,
                model.clone(),
                crate::usage::pricing::billing_for(src),
                false,
            );
            let text = drain_metered(app, task, meter)?;
            let label = ChatBackend {
                source: src.to_string(),
                model: model.clone(),
            }
            .label();
            Ok((text, label))
        }
        Tool::ClaudeCode => {
            let program = find_claude(&chats.roots.home).ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            let cwd = handoff_temp_dir()?;
            let model_arg = if ctx.active_model.trim().is_empty() {
                "sonnet".to_string()
            } else {
                ctx.active_model.clone()
            };
            let args = [
                "-p",
                "--output-format",
                "stream-json",
                "--verbose",
                "--model",
                model_arg.as_str(),
                "--no-session-persistence",
                "--system-prompt",
                system,
                "--tools",
                "",
                "--strict-mcp-config",
            ];
            let mut cmd = CliCommand {
                program,
                args: args.iter().map(Into::into).collect(),
                cwd,
                stdin: prompt.as_bytes().to_vec(),
                env_remove: vec![
                    "CLAUDECODE",
                    "CLAUDE_CODE_ENTRYPOINT",
                    "ANTHROPIC_API_KEY",
                    "ANTHROPIC_AUTH_TOKEN",
                    "ANTHROPIC_BASE_URL",
                ],
                env: Vec::new(),
            };
            let label = if let Some(src) = ctx.active_source.as_deref() {
                let backend = Backend::from_source(src)
                    .filter(|_| valid_model(&model_arg))
                    .ok_or("This chat's model settings can't be read.")?;
                claude_backend::apply(
                    &mut cmd,
                    backend,
                    &WindowsCredentialStore,
                    Some(&model_arg),
                )?;
                if src == "anthropic"
                    && let Some(limit) = settings.cost_limit_usd.filter(|l| *l > 0.0)
                {
                    cmd.args.push("--max-budget-usd".into());
                    cmd.args.push(format!("{limit}").into());
                }
                ChatBackend {
                    source: src.to_string(),
                    model: model_arg.clone(),
                }
                .label()
            } else {
                super::claude_models::label(&model_arg)
            };
            let mut parser = claude_cli::Parser::default();
            let parse: LineParser = Box::new(move |line: &str| parser.line(line));
            let limits = Limits {
                idle: Duration::from_secs(60),
                grace: Duration::from_secs(5),
                raw_lines: false,
                stderr_lines: false,
            };
            let task = process::start(cmd, parse, limits)
                .map_err(|e| format!("Couldn't start Claude Code: {e}."))?;
            // On the saved key the summary is API spend too (T-073), so it is recorded.
            let meter = match ctx.active_source.as_deref() {
                Some("anthropic") => crate::usage::RunMeter::new(
                    "claudeCode",
                    model_arg.clone(),
                    crate::usage::BillingKind::ApiBilled,
                    true,
                ),
                Some(src) => crate::usage::RunMeter::new(
                    src,
                    model_arg.clone(),
                    crate::usage::pricing::billing_for(src),
                    false,
                ),
                None => crate::usage::RunMeter::new(
                    "claudeCode",
                    model_arg.clone(),
                    crate::usage::BillingKind::Plan,
                    true,
                ),
            };
            let text = drain_metered(app, task, meter)?;
            Ok((text, label))
        }
        Tool::Antigravity => {
            let exe = chats.roots.agy_exe();
            if !exe.is_file() || ctx.active_model.trim().is_empty() {
                return run_haiku_writer(&chats.roots, prompt);
            }
            let model_id = match ctx.active_effort {
                Some(e) => format!("{}-{}", ctx.active_model, e.word()),
                None => ctx.active_model.clone(),
            };
            let cwd = handoff_temp_dir()?;
            let cmd = antigravity::new_command(
                exe,
                &model_id,
                cwd,
                &format!("{system}\n\n{prompt}"),
                PermissionMode::Plan,
            );
            let mut parser = antigravity::Parser::default();
            let parse: LineParser = Box::new(move |line: &str| parser.line(line));
            let limits = Limits {
                idle: Duration::from_secs(60),
                grace: Duration::from_secs(5),
                raw_lines: false,
                stderr_lines: false,
            };
            let task = process::start(cmd, parse, limits)
                .map_err(|e| format!("Couldn't start Antigravity: {e}."))?;
            let text = drain_task_text(task)?;
            Ok((text, model_id))
        }
        _ => run_haiku_writer(&chats.roots, prompt),
    }
}

fn drain_task_text(task: crate::providers::RunningTask) -> Result<String, String> {
    drain_task_text_and_usage(task, |_| {}).map(|(t, _)| t)
}

/// Like `drain_task_text`, recording the writer's usage in the ledger through `meter` (T-073).
pub(super) fn drain_metered(
    app: &AppHandle,
    task: crate::providers::RunningTask,
    mut meter: crate::usage::RunMeter,
) -> Result<String, String> {
    let usage = app.state::<crate::usage::UsageState>();
    let tags = crate::usage::UsageTags::default();
    let out = drain_task_text_and_usage(task, |e| {
        if let Some(d) = meter.observe(e) {
            let _ = usage.record_delta(&d, tags);
        }
    });
    if let Some(d) = meter.finish() {
        let _ = usage.record_delta(&d, tags);
    }
    out.map(|(t, _)| t)
}

fn drain_task_text_and_usage(
    task: crate::providers::RunningTask,
    mut on_event: impl FnMut(&ProviderEvent),
) -> Result<(String, Option<Usage>), String> {
    let mut streamed = String::new();
    let mut final_usage = None;
    let deadline = Instant::now() + WRITER_RUN_TIMEOUT;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            task.cancel();
            return Err("Handoff writer timed out.".into());
        }
        let next = task.events.recv_timeout(left);
        if let Ok(e) = &next {
            on_event(e);
        }
        match next {
            Ok(ProviderEvent::TextDelta { text }) => streamed.push_str(&text),
            Ok(ProviderEvent::Usage(u)) => final_usage = Some(u),
            Ok(ProviderEvent::Done { response }) => {
                let out = if response.trim().is_empty() {
                    streamed
                } else {
                    response
                };
                return Ok((out, final_usage));
            }
            Ok(ProviderEvent::Failed { error }) => {
                task.cancel();
                return Err(error);
            }
            Ok(ProviderEvent::Cancelled) => {
                task.cancel();
                return Err("Handoff summary was cancelled.".into());
            }
            Ok(_) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                task.cancel();
                return Err("Handoff writer timed out.".into());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    if streamed.trim().is_empty() {
        Err("Handoff writer stopped without a reply.".into())
    } else {
        Ok((streamed, final_usage))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimate_tokens_and_budgets() {
        assert_eq!(estimate_tokens(""), 0);
        assert_eq!(estimate_tokens("a"), 1);
        assert_eq!(estimate_tokens("abcd"), 1);
        assert_eq!(estimate_tokens("abcde"), 2);

        assert_eq!(handoff_budget_tokens(200_000), 4_000);
        assert_eq!(handoff_budget_tokens(1_000_000), 4_000);
        assert_eq!(handoff_budget_tokens(32_000), 4_000);
        assert_eq!(handoff_budget_tokens(16_000), 2_000);
        assert_eq!(full_history_budget_tokens(200_000), 120_000);
        assert_eq!(full_history_budget_tokens(1_000_000), 120_000);
        assert_eq!(full_history_budget_tokens(32_000), 19_200);
    }

    #[test]
    fn context_window_resolves_all_providers() {
        assert_eq!(
            context_window_tokens(Tool::ClaudeCode, None, "opus", None),
            200_000
        );
        assert_eq!(
            context_window_tokens(Tool::Antigravity, None, "gemini-4-neon", None),
            1_000_000
        );
        assert_eq!(
            context_window_tokens(Tool::Antigravity, None, "claude-opus-5-5", None),
            200_000
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("ollama"), "qwen38-27b-64k:latest", None),
            65_536
        );
        assert_eq!(
            context_window_tokens(Tool::ClaudeCode, Some("strata"), "model-128k", None),
            131_072
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("ollama"), "llama3.1:8b", Some(16_384)),
            16_384
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("strata"), "unknown", None),
            32_000
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("xai"), "grok-4.7", None),
            500_000
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("xai"), "grok-4.6", None),
            500_000
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("xai"), "grok-4.5", None),
            500_000
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("xai"), "grok-4.3", None),
            1_000_000
        );
        assert_eq!(
            context_window_tokens(Tool::Hub, Some("xai"), "grok-5-beta", None),
            500_000
        );
    }

    #[test]
    fn wrap_and_strip_seeded_prompt_round_trip() {
        let wrapped = wrap_seeded_prompt("Goal: fix bug", "Continue with tests");
        assert!(wrapped.starts_with(HANDOFF_START));
        assert!(wrapped.contains("Goal: fix bug"));
        assert_eq!(strip_seeded_prompt(&wrapped), "Continue with tests");
        assert_eq!(strip_seeded_prompt("plain message"), "plain message");
        // Antigravity in Plan mode (T-191).
        let plan = format!("/plan {wrapped}");
        assert_eq!(strip_seeded_prompt(&plan), "Continue with tests");
        assert_eq!(strip_seeded_prompt("/plan a trip"), "/plan a trip");
        assert_eq!(wrap_seeded_prompt("   ", "plain"), "plain");
    }

    #[test]
    fn render_handoff_keeps_first_request_summary_and_newest_messages_within_budget() {
        let first = "Build an auth module with JWT validation.";
        let summary = "## Goal\n- Implement JWT auth\n## Decisions\n- Use HS256";
        let msgs = vec![
            Message::new(Role::User, first),
            Message::new(Role::Assistant, "old reply zero"),
            Message::new(Role::User, "old message one"),
            Message::new(Role::Tool, "Read"),
            Message::new(Role::Assistant, "old reply one"),
            Message::new(Role::User, "recent question"),
            Message::new(Role::Assistant, "recent answer"),
        ];
        let out = render_handoff(Some(summary), first, &msgs, 1_000);
        assert!(out.contains(first));
        assert_eq!(
            out.matches(first).count(),
            1,
            "first request must not be duplicated"
        );
        assert!(out.contains("Use HS256"));
        assert!(!out.contains("Tool:"), "tool steps must be omitted");
        assert!(
            !out.contains("old reply zero"),
            "older already-summarized turns beyond SUMMARY_RECENT_TURNS should be omitted"
        );
        assert!(out.contains("recent question"));
        assert!(out.contains("recent answer"));
        assert!(out.chars().count() <= 1_000);

        // Short chat without summary omits duplicate Original request header and stays <= full history.
        let short = render_handoff(None, first, &msgs, 16_000);
        assert!(!short.contains("Original request:"));
        assert_eq!(short.matches(first).count(), 1);
        assert!(estimate_tokens(&short) <= estimate_tokens(&render_full_history(&msgs, 16_000)));

        // Huge first request is capped at 40% of budget_chars.
        let huge_first = "x".repeat(500);
        let tight = render_handoff(Some("summary"), &huge_first, &msgs, 200);
        assert!(tight.chars().count() <= 200);
        assert!(tight.contains("summary"));
    }

    #[test]
    fn should_refresh_triggers_on_char_or_turn_delta_ignoring_tool_noise() {
        assert!(!should_refresh_handoff(1_000, 0, 2));
        assert!(should_refresh_handoff(1_700, 0, 2));
        assert!(should_refresh_handoff(700, 0, HANDOFF_MIN_TURNS));
        let msgs = vec![
            Message::new(Role::Tool, "Read"),
            Message::new(Role::Tool, "Write"),
            Message::new(Role::User, "hi"),
            Message::new(Role::Assistant, "ok"),
        ];
        assert_eq!(delta_turn_count(&msgs, 0), 2);
        assert_eq!(delta_turn_count(&msgs, 2), 2);
    }

    #[test]
    fn render_switch_back_never_stacks_earlier_handoffs() {
        let delta = vec![
            Message::new(
                Role::User,
                wrap_seeded_prompt("OLD HANDOFF THAT MUST NOT STACK", "Switch turn question"),
            ),
            Message::new(Role::Tool, "Bash"),
            Message::new(Role::Assistant, "Switch turn answer"),
        ];
        let out = render_switch_back(&delta, 4_000);
        assert!(out.starts_with("Since you were last here:"));
        assert!(out.contains("Switch turn question"));
        assert!(out.contains("Switch turn answer"));
        assert!(!out.contains("OLD HANDOFF THAT MUST NOT STACK"));
        assert!(!out.contains("Bash"));
        assert!(!out.contains(HANDOFF_START));
    }

    #[test]
    fn find_recent_handoff_file_detects_scoped_files_and_blocks_traversal() {
        let dir = std::env::temp_dir().join(format!("hub-handoff-file-{}", now_ms()));
        let brain_work = dir.join("brain").join("work");
        std::fs::create_dir_all(&brain_work).unwrap();
        let nested = brain_work.join("HANDOFF.md");
        std::fs::write(&nested, "# Handoff\n- Keep JWT secret check").unwrap();

        let outside = dir.with_file_name(format!("hub-outside-handoff-{}.md", now_ms()));
        std::fs::write(&outside, "outside secret").unwrap();
        let outside_name = outside.file_name().unwrap().to_string_lossy().to_string();

        let folder_str = dir.to_string_lossy().to_string();
        let now = now_ms();

        // Mentioned ./brain/work/HANDOFF.md within project folder is detected (normalized).
        let msgs = vec![Message::new(
            Role::Assistant,
            format!("Saved ./brain/work/HANDOFF.md and skipped ../{outside_name}"),
        )];
        let found = find_recent_handoff_file(Some(&folder_str), &msgs, now, None).unwrap();
        assert_eq!(found.display_name, "brain/work/HANDOFF.md");
        assert!(found.content.contains("Keep JWT secret check"));

        // Mentioned file older than min_mtime_ms is still rejected so post-reset turns don't reuse pre-reset handoffs.
        assert!(
            find_recent_handoff_file(
                Some(&folder_str),
                &msgs,
                now,
                Some(found.modified_ms + 10_000)
            )
            .is_none()
        );

        // Path traversal outside folder alone is rejected when only that path exists.
        std::fs::remove_file(&nested).unwrap();
        let msgs_escape = vec![Message::new(
            Role::Assistant,
            format!("See ../{outside_name}"),
        )];
        assert!(find_recent_handoff_file(Some(&folder_str), &msgs_escape, now, None).is_none());

        // Root HANDOFF.md detected when written near activity time, and ignored when older than min_mtime_ms without mention.
        let root_file = dir.join("HANDOFF.md");
        std::fs::write(&root_file, "Root handoff body").unwrap();
        let found_root = find_recent_handoff_file(Some(&folder_str), &[], now, None).unwrap();
        assert_eq!(found_root.display_name, "HANDOFF.md");
        assert!(
            find_recent_handoff_file(
                Some(&folder_str),
                &[],
                now,
                Some(found_root.modified_ms + 10_000)
            )
            .is_none()
        );

        let rendered = render_handoff_from_file(&found_root, 36);
        assert!(rendered.starts_with("Handoff file (HANDOFF.md):"));
        assert!(rendered.chars().count() <= 36);

        let _ = std::fs::remove_file(&outside);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handoff_file_must_be_written_around_the_chats_own_activity() {
        let dir = std::env::temp_dir().join(format!("hub-handoff-window-{}", now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("HANDOFF.md"), "Body").unwrap();
        let folder = dir.to_string_lossy().to_string();
        let mtime = find_recent_handoff_file(Some(&folder), &[], now_ms(), None)
            .unwrap()
            .modified_ms;
        // Written near this chat's last activity: accepted.
        assert!(find_recent_handoff_file(Some(&folder), &[], mtime + 60_000, None).is_some());
        // Chat idle for days before the file was written by someone else: rejected, even if
        // the file is mentioned.
        let idle = mtime - 3 * 24 * 3_600_000;
        assert!(find_recent_handoff_file(Some(&folder), &[], idle, None).is_none());
        let msgs = vec![Message::new(Role::Assistant, "wrote HANDOFF.md")];
        assert!(find_recent_handoff_file(Some(&folder), &msgs, idle, None).is_none());
        // Unmentioned file written long before activity: rejected; mentioned within 24h: kept.
        let later = mtime + 3_600_000;
        assert!(find_recent_handoff_file(Some(&folder), &[], later, None).is_none());
        assert!(find_recent_handoff_file(Some(&folder), &msgs, later, None).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn redact_secrets_masks_keys_but_keeps_plain_passcodes() {
        let out = redact_secrets(
            "Passcode: bluefalcon42. key=sk-abcdefghijklmnop1234 and Authorization: Bearer abc.def\nok",
        );
        assert!(out.contains("bluefalcon42"));
        assert!(!out.contains("sk-abcdefghijklmnop1234"));
        assert!(!out.contains("abc.def"));
        assert!(out.contains("key=[redacted]"));
        assert!(out.ends_with("\nok"));
    }

    #[test]
    fn incremental_prompt_covers_only_what_fits_oldest_first() {
        let big = "x".repeat(30_000);
        let msgs = vec![
            Message::new(Role::User, big.clone()),
            Message::new(Role::Assistant, big),
            Message::new(Role::User, "last"),
        ];
        let (prompt, consumed) = build_incremental_prompt(None, &msgs);
        assert_eq!(consumed, 1);
        assert!(prompt.contains("2 later turns are not included"));
        let (_, consumed_all) = build_incremental_prompt(None, &msgs[2..]);
        assert_eq!(consumed_all, 1);
    }

    #[test]
    fn active_ollama_model_is_none_when_idle() {
        assert_eq!(HandoffManager::new().active_ollama_model(), None);
    }

    #[test]
    fn writer_unloads_only_when_it_loaded_model_and_nothing_uses_it() {
        assert!(should_unload_writer_model(
            false,
            "qwen38-27b-64k:latest",
            &[]
        ));
        assert!(should_unload_writer_model(
            false,
            "qwen38-27b-64k:latest",
            &["llama3.1:8b".into()]
        ));
        assert!(!should_unload_writer_model(
            true,
            "qwen38-27b-64k:latest",
            &[]
        ));
        assert!(!should_unload_writer_model(
            false,
            "qwen38-27b-64k:latest",
            &["qwen38-27b-64k".into()]
        ));
    }
}
