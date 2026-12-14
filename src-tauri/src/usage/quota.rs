//! Provider quota readers (T-015): runs `agy usage` via `providers::process::start`
//! (Windows Job Object, no window, timeout) and parses 5-hour and weekly remaining %
//! for Gemini and Claude/GPT pools.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::chats::runs::find_claude;
use crate::extensions::roots::Roots;
use crate::providers::ProviderEvent;
use crate::providers::claude_cli;
use crate::providers::process::{self, CliCommand, Limits, LineParser};

use super::model::{ProviderQuota, QuotaPool, QuotaStatus};

/// How long a quota reading is reused before `agy usage` runs again.
const QUOTA_CACHE: Duration = Duration::from_secs(30);

/// Reads quotas for all supported plan/quota providers.
/// Missing or unauthenticated CLIs produce a graceful unavailable entry rather than an error.
/// The `agy usage` reading is reused for `QUOTA_CACHE`, and calls that overlap wait for the
/// one already running instead of each starting `agy usage` (the Usage tab asks on every
/// visit). Claude Code's entry is never cached: it is the in-memory latest reading, cheap
/// to build, and a fresh one must show at once.
pub fn read_provider_quotas(roots: &Roots) -> Vec<ProviderQuota> {
    type Reading = (std::path::PathBuf, Instant, ProviderQuota);
    static CACHE: Mutex<Option<Reading>> = Mutex::new(None);
    let key = roots.agy_exe();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let agy = match cache.as_ref() {
        Some((for_exe, at, quota)) if *for_exe == key && at.elapsed() < QUOTA_CACHE => {
            quota.clone()
        }
        _ => {
            let quota = read_agy_quota(&key, &roots.home);
            // Only good readings are reused: right after the owner signs in or installs agy,
            // the next visit should try again rather than show a stale "unavailable".
            if quota.status != QuotaStatus::Unavailable {
                *cache = Some((key, Instant::now(), quota.clone()));
            }
            quota
        }
    };
    drop(cache);
    vec![agy, read_claude_quota(&roots.home)]
}

/// The latest Claude Code quota reading: the pool and when it was taken (ms since epoch).
struct ClaudeReading {
    pool: QuotaPool,
    at_ms: u64,
    /// When each window resets (Unix seconds), to show a window that has since reset as full.
    five_resets_s: Option<i64>,
    week_resets_s: Option<i64>,
}

static CLAUDE_READING: Mutex<Option<ClaudeReading>> = Mutex::new(None);

/// When the latest Claude Code reading was taken, if there is one.
fn claude_reading_at() -> Option<u64> {
    let reading = CLAUDE_READING.lock().unwrap_or_else(|e| e.into_inner());
    reading.as_ref().map(|r| r.at_ms)
}

/// Claude Code's quota card: the latest reading from any hub run or probe, or a hint to
/// run the probe. Called by `read_provider_quotas` and `check_claude_quota`.
fn read_claude_quota(home: &Path) -> ProviderQuota {
    if find_claude(home).is_none() {
        return ProviderQuota {
            provider: "claude_code".into(),
            status: QuotaStatus::NotInstalled,
            pools: Vec::new(),
            message: Some("Claude Code CLI isn't installed.".into()),
            as_of_ms: None,
        };
    }
    let reading = CLAUDE_READING.lock().unwrap_or_else(|e| e.into_inner());
    match reading.as_ref() {
        Some(r) => ProviderQuota {
            provider: "claude_code".into(),
            status: QuotaStatus::Available,
            pools: vec![reset_windows(r, (super::now_ms() / 1000) as i64)],
            message: None,
            as_of_ms: Some(r.at_ms),
        },
        None => ProviderQuota {
            provider: "claude_code".into(),
            status: QuotaStatus::Unavailable,
            pools: Vec::new(),
            message: Some("No reading yet. Check now to get one.".into()),
            as_of_ms: None,
        },
    }
}

/// The reading's pool, with any window whose reset time has passed shown as full (100%,
/// no reset time): usage starts again at zero then. Called by `read_claude_quota`.
fn reset_windows(r: &ClaudeReading, now_s: i64) -> QuotaPool {
    let mut pool = r.pool.clone();
    if r.five_resets_s.is_some_and(|t| t <= now_s) {
        pool.five_hour_remaining_pct = Some(100.0);
        pool.five_hour_resets = None;
    }
    if r.week_resets_s.is_some_and(|t| t <= now_s) {
        pool.weekly_remaining_pct = Some(100.0);
        pool.weekly_resets = None;
    }
    pool
}

/// Records Claude Code's quota from the `rate_limit_info` of a `rate_limit_event` line
/// (`unifiedWindows.five_hour` / `seven_day`, utilization 0..1, `resetsAt` Unix seconds).
/// Called by `claude_cli::Parser::line` for every hub run. Older versions send `{}`: that
/// and any unreadable shape are ignored; a reading needs at least one window.
pub fn note_claude_rate_limit(info: &serde_json::Value) {
    let at_ms = super::now_ms();
    if let Some(reading) = reading_from(info, at_ms) {
        *CLAUDE_READING.lock().unwrap_or_else(|e| e.into_inner()) = Some(reading);
        save_claude_reading(info, at_ms);
    }
}

/// Builds a reading from a `rate_limit_info` value; None when it has no window. Shared by
/// `note_claude_rate_limit` and `load_claude_reading`.
fn reading_from(info: &serde_json::Value, at_ms: u64) -> Option<ClaudeReading> {
    let pool = parse_claude_rate_limit(info)?;
    let resets = |key: &str| info["unifiedWindows"][key]["resetsAt"].as_i64();
    Some(ClaudeReading {
        pool,
        at_ms,
        five_resets_s: resets("five_hour"),
        week_resets_s: resets("seven_day"),
    })
}

/// Where the latest Claude Code reading is kept between launches (set by `load_claude_reading`).
static CLAUDE_READING_FILE: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

/// Loads the reading saved by the last run, so the chat box's usage chip shows right after
/// the app starts instead of waiting for the first Claude Code reply. Called once from
/// `lib.rs` setup. A window that reset since then shows as full (`reset_windows`).
pub fn load_claude_reading(data_dir: &Path) {
    let file = data_dir.join("claude_quota.json");
    if let Ok(text) = std::fs::read_to_string(&file)
        && let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(at_ms) = v["atMs"].as_u64()
        && let Some(reading) = reading_from(&v["info"], at_ms)
    {
        let mut cur = CLAUDE_READING.lock().unwrap_or_else(|e| e.into_inner());
        if cur.is_none() {
            *cur = Some(reading);
        }
    }
    *CLAUDE_READING_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(file);
}

/// Event the window listens for to re-read quotas after a launch-time reading.
pub const CLAUDE_QUOTA_EVENT: &str = "claude-quota-updated";

/// A reading younger than this is reused at launch instead of spending plan tokens on a probe.
const LAUNCH_READING_MAX_AGE_MS: u64 = 5 * 60 * 1000;

/// Takes a Claude Code reading at app start (one tiny probe, a few plan tokens) unless the
/// saved one is under five minutes old. Returns true when a new reading was stored. Called on
/// a background thread from `lib.rs` setup; every later chat reply refreshes the reading free.
pub fn refresh_claude_at_launch(home: &Path) -> bool {
    let fresh = claude_reading_at()
        .is_some_and(|at| super::now_ms().saturating_sub(at) < LAUNCH_READING_MAX_AGE_MS);
    if fresh || find_claude(home).is_none() {
        return false;
    }
    check_claude_quota(home).status == QuotaStatus::Available
}

/// Saves the reading (best effort; holds only percentages and reset times, no secrets).
fn save_claude_reading(info: &serde_json::Value, at_ms: u64) {
    let file = CLAUDE_READING_FILE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(file) = file {
        let _ = std::fs::write(
            file,
            serde_json::json!({ "atMs": at_ms, "info": info }).to_string(),
        );
    }
}

/// Pure part of `note_claude_rate_limit`: the pool, or None when no window is present.
pub fn parse_claude_rate_limit(info: &serde_json::Value) -> Option<QuotaPool> {
    let windows = &info["unifiedWindows"];
    let window = |key: &str| {
        let w = &windows[key];
        let remaining = w["utilization"]
            .as_f64()
            .filter(|u| u.is_finite())
            .map(|u| ((1.0 - u) * 100.0).round().clamp(0.0, 100.0))?;
        Some((remaining, w["resetsAt"].as_i64().map(rfc3339_utc)))
    };
    let five = window("five_hour");
    let week = window("seven_day");
    if five.is_none() && week.is_none() {
        return None;
    }
    let (five_pct, five_resets) = five.unzip();
    let (week_pct, week_resets) = week.unzip();
    Some(QuotaPool {
        name: "Claude".into(),
        five_hour_remaining_pct: five_pct,
        weekly_remaining_pct: week_pct,
        five_hour_resets: five_resets.flatten(),
        weekly_resets: week_resets.flatten(),
    })
}

/// Unix seconds as an RFC 3339 UTC string ("2026-12-11T20:10:00Z"); the Usage tab shows it
/// in local time. Hand-rolled (days to civil date) to avoid a date crate for one format.
fn rfc3339_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

/// Runs a tiny `claude -p` request (haiku, no tools, empty folder, no session saved) to get
/// a fresh reading, through `process::start` like every agent run. Called by the
/// `check_claude_quota` command. One probe at a time: a second caller waits, then gets the
/// reading the first one took. Stops the process as soon as a reading is stored.
pub fn check_claude_quota(home: &Path) -> ProviderQuota {
    static PROBE: Mutex<()> = Mutex::new(());
    let _one_at_a_time = PROBE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(program) = find_claude(home) else {
        return read_claude_quota(home);
    };
    let unavailable = |why: &str| ProviderQuota {
        provider: "claude_code".into(),
        status: QuotaStatus::Unavailable,
        pools: Vec::new(),
        message: Some(why.into()),
        as_of_ms: None,
    };
    let started = super::now_ms();
    let fresh_at = |at: Option<u64>| at.is_some_and(|t| t >= started);

    // An empty folder, so no CLAUDE.md or project settings are loaded into the request.
    let cwd = std::env::temp_dir().join("central-hub-quota-probe");
    if let Err(e) = std::fs::create_dir_all(&cwd) {
        return unavailable(&format!("Couldn't prepare the check: {e}."));
    }
    let args = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--model",
        "haiku",
        "--no-session-persistence",
        "--system-prompt",
        "Reply briefly.",
        "--tools",
        "",
        "--strict-mcp-config",
    ];
    // Same env handling as `claude_cli::build`, plus the API key variables: the probe must
    // measure the owner's plan, never switch to pay-per-token API billing.
    let cmd = CliCommand {
        program,
        args: args.iter().map(Into::into).collect(),
        cwd,
        stdin: b"Reply with the single word ok".to_vec(),
        env_remove: vec![
            "CLAUDECODE",
            "CLAUDE_CODE_ENTRYPOINT",
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_AUTH_TOKEN",
        ],
        env: Vec::new(),
    };
    let mut parser = claude_cli::Parser::default();
    let parse: LineParser = Box::new(move |line: &str| parser.line(line));
    let limits = Limits {
        idle: Duration::from_secs(60),
        grace: Duration::from_secs(5),
        raw_lines: false,
    };
    let task = match process::start(cmd, parse, limits) {
        Ok(t) => t,
        Err(e) => return unavailable(&format!("Couldn't run Claude Code: {e}.")),
    };
    let mut failed: Option<String> = None;
    // The parser stores the reading without emitting an event, so poll for it rather than
    // wait for the next event: the probe stops as soon as the reading is in.
    loop {
        if fresh_at(claude_reading_at()) {
            break;
        }
        match task.events.recv_timeout(Duration::from_millis(200)) {
            Ok(ProviderEvent::Failed { error }) => failed = Some(error),
            Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    task.cancel(); // no-op when it already ended; otherwise closes the whole process tree
    let quota = read_claude_quota(home);
    if fresh_at(quota.as_of_ms) {
        return quota;
    }
    match failed {
        Some(e) => unavailable(&format!("Claude Code check failed: {e}")),
        None => unavailable("Claude Code didn't report quota. Update Claude Code and try again."),
    }
}

/// Runs `agy usage` with a 15 s idle timeout and parses its output.
pub fn read_agy_quota(agy_exe: &Path, cwd: &Path) -> ProviderQuota {
    if !agy_exe.is_file() {
        return ProviderQuota {
            provider: "antigravity".into(),
            status: QuotaStatus::NotInstalled,
            pools: Vec::new(),
            message: Some("Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into()),
            as_of_ms: None,
        };
    }

    let cmd = CliCommand {
        program: agy_exe.to_path_buf(),
        args: vec!["usage".into()],
        cwd: cwd.to_path_buf(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    let parser: LineParser = Box::new(|line: &str| {
        vec![ProviderEvent::TextDelta {
            text: line.to_string(),
        }]
    });
    let limits = Limits {
        idle: Duration::from_secs(15),
        grace: Duration::from_secs(5),
        raw_lines: false,
    };

    let task = match process::start(cmd, parser, limits) {
        Ok(t) => t,
        Err(e) => {
            return ProviderQuota {
                provider: "antigravity".into(),
                status: QuotaStatus::Unavailable,
                pools: Vec::new(),
                message: Some(format!("Couldn't run agy usage: {e}.")),
                as_of_ms: None,
            };
        }
    };

    let mut text = String::new();
    let mut failed: Option<String> = None;
    for event in task.events.iter() {
        match event {
            ProviderEvent::TextDelta { text: line } => {
                text.push_str(&line);
                text.push('\n');
            }
            ProviderEvent::Failed { error } => failed = Some(error),
            _ => {}
        }
    }

    parse_agy_usage(&text, failed.as_deref())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PoolKind {
    Gemini,
    ClaudeGpt,
}

/// Pure parser for `agy usage` stdout/stderr.
/// Extracts 5-hour and weekly remaining % for Gemini and Claude/GPT pools.
pub fn parse_agy_usage(text: &str, exit_error: Option<&str>) -> ProviderQuota {
    if looks_unauthenticated(text) || exit_error.is_some_and(looks_unauthenticated) {
        return ProviderQuota {
            provider: "antigravity".into(),
            status: QuotaStatus::NotSignedIn,
            pools: Vec::new(),
            message: Some("Sign in to Antigravity to view quota.".into()),
            as_of_ms: None,
        };
    }

    let trimmed = text.trim();
    if trimmed.is_empty() {
        let msg = exit_error
            .filter(|e| !e.contains("exit code 0"))
            .map(|e| format!("Antigravity quota unavailable: {e}"))
            .unwrap_or_else(|| "Antigravity didn't report any quota.".into());
        return ProviderQuota {
            provider: "antigravity".into(),
            status: QuotaStatus::Unavailable,
            pools: Vec::new(),
            message: Some(msg),
            as_of_ms: None,
        };
    }

    let mut gemini = QuotaPool {
        name: "Gemini".into(),
        ..Default::default()
    };
    let mut claude_gpt = QuotaPool {
        name: "Claude / GPT".into(),
        ..Default::default()
    };

    if (trimmed.starts_with('{') || trimmed.starts_with('['))
        && let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
    {
        parse_json_pools(&val, &mut gemini, &mut claude_gpt);
    } else {
        parse_text_pools(trimmed, &mut gemini, &mut claude_gpt);
    }

    let mut pools = Vec::new();
    if has_any_pct(&gemini) {
        pools.push(gemini);
    }
    if has_any_pct(&claude_gpt) {
        pools.push(claude_gpt);
    }

    if pools.is_empty() {
        let msg = exit_error
            .filter(|e| !e.contains("exit code 0"))
            .map(|e| format!("Antigravity quota unavailable: {e}"))
            .unwrap_or_else(|| "Couldn't read Antigravity quota from CLI output.".into());
        return ProviderQuota {
            provider: "antigravity".into(),
            status: QuotaStatus::Unavailable,
            pools: Vec::new(),
            message: Some(msg),
            as_of_ms: None,
        };
    }

    ProviderQuota {
        provider: "antigravity".into(),
        status: QuotaStatus::Available,
        pools,
        message: None,
        as_of_ms: None,
    }
}

fn has_any_pct(pool: &QuotaPool) -> bool {
    pool.five_hour_remaining_pct.is_some() || pool.weekly_remaining_pct.is_some()
}

fn looks_unauthenticated(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "not signed in",
        "not logged in",
        "please sign in",
        "please log in",
        "run `agy login`",
        "agy auth",
        "unauthorized",
        "unauthenticated",
        "authentication required",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn detect_pool(lower: &str) -> Option<PoolKind> {
    if lower.contains("claude") || lower.contains("gpt") {
        Some(PoolKind::ClaudeGpt)
    } else if lower.contains("gemini") {
        Some(PoolKind::Gemini)
    } else {
        None
    }
}

fn parse_text_pools(text: &str, gemini: &mut QuotaPool, claude_gpt: &mut QuotaPool) {
    let mut current: Option<PoolKind> = None;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(pool) = detect_pool(&lower) {
            current = Some(pool);
        }
        let Some(target_kind) = current else {
            continue;
        };
        let target = match target_kind {
            PoolKind::Gemini => &mut *gemini,
            PoolKind::ClaudeGpt => &mut *claude_gpt,
        };

        let pcts = extract_percentages(line);
        if pcts.is_empty() {
            continue;
        }

        let has_5h = contains_5h_label(&lower);
        let has_weekly = contains_weekly_label(&lower);

        if has_5h && has_weekly && pcts.len() >= 2 {
            // e.g. "Gemini: 5-hour 92% left, weekly 78% left"
            let first_is_5h = find_5h_pos(&lower) <= find_weekly_pos(&lower);
            let (p5, pw) = if first_is_5h {
                (pcts[0], pcts[1])
            } else {
                (pcts[1], pcts[0])
            };
            target.five_hour_remaining_pct = Some(p5);
            target.weekly_remaining_pct = Some(pw);
        } else if has_5h {
            target.five_hour_remaining_pct = Some(pcts[0]);
            if target.five_hour_resets.is_none() {
                target.five_hour_resets = extract_reset(line);
            }
        } else if has_weekly {
            target.weekly_remaining_pct = Some(pcts[0]);
            if target.weekly_resets.is_none() {
                target.weekly_resets = extract_reset(line);
            }
        } else if detect_pool(&lower).is_some() && pcts.len() >= 2 {
            // Tabular row: "Gemini        92%       78%"
            target.five_hour_remaining_pct = Some(pcts[0]);
            target.weekly_remaining_pct = Some(pcts[1]);
        }
    }
}

/// agy 1.5.27 spells it out ("Five Hour Limit Remaining"); older output used "5-hour".
const FIVE_HOUR_LABELS: [&str; 5] = ["5-hour", "5 hour", "5h", "five hour", "five-hour"];

fn contains_5h_label(lower: &str) -> bool {
    FIVE_HOUR_LABELS.iter().any(|k| lower.contains(k))
}

fn contains_weekly_label(lower: &str) -> bool {
    lower.contains("weekly")
        || lower.contains("week")
        || lower.contains("7-day")
        || lower.contains("7d")
}

fn find_5h_pos(lower: &str) -> usize {
    FIVE_HOUR_LABELS
        .iter()
        .filter_map(|k| lower.find(k))
        .min()
        .unwrap_or(usize::MAX)
}

fn find_weekly_pos(lower: &str) -> usize {
    ["weekly", "week", "7-day", "7d"]
        .iter()
        .filter_map(|k| lower.find(k))
        .min()
        .unwrap_or(usize::MAX)
}

/// Extracts remaining percentage values from a line.
/// If a percentage is followed by "used", converts it to `100.0 - used`.
fn extract_percentages(line: &str) -> Vec<f64> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let mut start = i;
            while start > 0 && (bytes[start - 1].is_ascii_digit() || bytes[start - 1] == b'.') {
                start -= 1;
            }
            if start < i
                && let Ok(val) = line[start..i].parse::<f64>()
            {
                let after = line[i + 1..].trim_start().to_ascii_lowercase();
                let remaining = if after.starts_with("used") {
                    100.0 - val
                } else {
                    val
                };
                out.push(remaining.clamp(0.0, 100.0));
            }
        }
        i += 1;
    }
    out
}

/// The reset time of a quota line: text from "reset" on ("resets in 2h"), or else a bare
/// RFC 3339 UTC column, as agy 1.5.27 prints tab-separated rows
/// ("Gemini Models\tFive Hour Limit Remaining\t100%\t2026-12-11T10:02:42Z").
fn extract_reset(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if let Some(idx) = lower.find("reset") {
        let slice = line[idx..].trim_end_matches([')', ' ']);
        return (!slice.is_empty()).then(|| slice.to_string());
    }
    line.split_whitespace()
        .find(|t| {
            let b = t.as_bytes();
            b.len() >= 20
                && b[..4].iter().all(u8::is_ascii_digit)
                && b[4] == b'-'
                && b[10] == b'T'
                && t.ends_with('Z')
        })
        .map(str::to_string)
}

fn parse_json_pools(val: &serde_json::Value, gemini: &mut QuotaPool, claude_gpt: &mut QuotaPool) {
    match val {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                let lower = k.to_ascii_lowercase();
                match detect_pool(&lower) {
                    Some(PoolKind::Gemini) => fill_pool_from_json(v, gemini),
                    Some(PoolKind::ClaudeGpt) => fill_pool_from_json(v, claude_gpt),
                    None => parse_json_pools(v, gemini, claude_gpt),
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                let name = item
                    .get("pool")
                    .or_else(|| item.get("name"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_ascii_lowercase());
                if let Some(kind) = name.as_deref().and_then(detect_pool) {
                    let target = match kind {
                        PoolKind::Gemini => &mut *gemini,
                        PoolKind::ClaudeGpt => &mut *claude_gpt,
                    };
                    fill_pool_from_json(item, target);
                } else {
                    parse_json_pools(item, gemini, claude_gpt);
                }
            }
        }
        _ => {}
    }
}

fn fill_pool_from_json(val: &serde_json::Value, pool: &mut QuotaPool) {
    let Some(map) = val.as_object() else {
        return;
    };
    for (k, v) in map {
        let lower = k.to_ascii_lowercase();
        let Some(num) = v.as_f64() else {
            continue;
        };
        let remaining = if lower.contains("used") {
            (100.0 - num).clamp(0.0, 100.0)
        } else {
            num.clamp(0.0, 100.0)
        };
        if contains_5h_label(&lower) || lower.contains("five_hour") || lower.contains("fivehour") {
            pool.five_hour_remaining_pct = Some(remaining);
        } else if contains_weekly_label(&lower) {
            pool.weekly_remaining_pct = Some(remaining);
        }
    }
}
