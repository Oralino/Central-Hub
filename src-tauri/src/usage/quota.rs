//! Provider quota readers (T-015): runs `agy usage` via `providers::process::start`
//! (Windows Job Object, no window, timeout) and parses 5-hour and weekly remaining %
//! for Gemini and Claude/GPT pools. Claude Code's and Codex's plan quotas are read for free
//! from what their own runs report (T-114: Codex's session files and app-server updates).
//! Grok's comes from `grok usage --json`, throttled and cached like `agy usage` (T-230).

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::chats::runs::find_claude;
use crate::extensions::roots::Roots;
use crate::providers::ProviderEvent;
use crate::providers::claude_cli;
use crate::providers::process::{self, CliCommand, Limits, LineParser};

use super::model::{ProviderQuota, QuotaPool, QuotaStatus};

/// The shortest gap between two `agy usage` (or `grok usage`) runs or two Codex probes, even when a refresh is
/// asked for: a view that asks twice in a row (React effects in dev) starts one, not two.
const REFRESH_MIN_GAP: Duration = Duration::from_secs(5);
/// The shortest gap between two re-reads because a reset time passed, so a reading whose reset
/// time stays in the past (a slow server) doesn't run `agy usage` on every request.
const RESET_RECHECK_GAP: Duration = Duration::from_secs(300);

/// Reads quotas for all supported plan/quota providers (T-124: only when they can have changed).
/// Programs run only for the providers named in `refresh` ("antigravity", "codex", "grok"), for
/// one never read yet (the app's first request, at startup), after an Antigravity or Grok run
/// ended anywhere (`note_agy_used`, `note_grok_used`), and for an Antigravity or Grok reading
/// whose reset time has passed.
/// Everything else is the last reading, so switching chats or a Claude Code reply starts
/// neither `agy` (with its MCP servers) nor `codex app-server`. Claude Code's
/// entry never runs anything: it is the latest reading its runs reported. Missing or
/// unauthenticated CLIs produce a graceful entry rather than an error. Overlapping calls wait
/// for the `agy usage` already running. Called by `get_provider_quotas`.
pub fn read_provider_quotas(roots: &Roots, refresh: &[String]) -> Vec<ProviderQuota> {
    let wants = |p: &str| refresh.iter().any(|r| r == p);
    vec![
        agy_quota(roots, wants("antigravity")),
        read_claude_quota(&roots.home),
        read_codex_quota(roots, wants("codex")),
        grok_quota(roots, wants("grok")),
    ]
}

/// An Antigravity reading: the agy program it came from, when it was taken, and the card.
pub(super) type AgyReading = (std::path::PathBuf, Instant, ProviderQuota);
/// The last `agy usage` reading, reused until `agy_stale` says otherwise.
static AGY_CACHE: Mutex<Option<AgyReading>> = Mutex::new(None);
/// Set when an Antigravity run ended (a chat reply or a job worker), so the next quota request
/// reads `agy usage` again (T-124). Set by `note_agy_used`.
static AGY_USED: AtomicBool = AtomicBool::new(false);
/// How long a reading that isn't `Available` (not signed in, a failed run) is reused, so a
/// sign-in shows up without a visit to the Usage tab.
const AGY_RETRY_GAP: Duration = Duration::from_secs(60);

/// Records that an Antigravity run just ended, so its quota may have changed. Called by the
/// Antigravity parsers (`antigravity_acp`, `antigravity`) as a reply ends; cheap.
pub fn note_agy_used() {
    AGY_USED.store(true, Ordering::SeqCst);
}

/// Whether `cached` must be read again: none for this agy, asked for (`wants`), an Antigravity
/// run ended since (`used`), a failed reading past `AGY_RETRY_GAP`, or a reset time passed
/// (`RESET_RECHECK_GAP`). Asked-for and used re-reads wait `REFRESH_MIN_GAP`, so back-to-back
/// requests start one run. Called by `agy_quota`; pure, so tests pass `used` in.
pub(super) fn agy_stale(
    cached: Option<&AgyReading>,
    exe: &Path,
    wants: bool,
    used: bool,
    now_s: i64,
) -> bool {
    let Some((_, at, quota)) = cached.filter(|c| c.0 == exe) else {
        return true;
    };
    let age = at.elapsed();
    (age >= REFRESH_MIN_GAP && (wants || used))
        || (quota.status != QuotaStatus::Available && age >= AGY_RETRY_GAP)
        || (age >= RESET_RECHECK_GAP && agy_reset_passed(quota, now_s))
}

/// Antigravity's card for `read_provider_quotas`, through `cached_cli_quota`.
fn agy_quota(roots: &Roots, wants: bool) -> ProviderQuota {
    static RUN: Mutex<()> = Mutex::new(());
    let exe = roots.agy_exe();
    cached_cli_quota(&AGY_CACHE, &RUN, &AGY_USED, exe, wants, |exe| {
        read_agy_quota(exe, &roots.home)
    })
}

/// The last `grok usage` reading, the same shape as Antigravity's.
static GROK_CACHE: Mutex<Option<AgyReading>> = Mutex::new(None);
/// Set when a Grok run ended, so the next quota request reads `grok usage` again.
static GROK_USED: AtomicBool = AtomicBool::new(false);

/// Records that a Grok run just ended, so its plan use may have changed. For the Grok parsers to
/// call as a reply ends, like `note_agy_used`; cheap.
pub fn note_grok_used() {
    GROK_USED.store(true, Ordering::SeqCst);
}

/// Grok's card for `read_provider_quotas`, through `cached_cli_quota` (T-230).
fn grok_quota(roots: &Roots, wants: bool) -> ProviderQuota {
    static RUN: Mutex<()> = Mutex::new(());
    let exe = roots.grok_exe();
    cached_cli_quota(&GROK_CACHE, &RUN, &GROK_USED, exe, wants, |exe| {
        read_grok_quota(exe, &roots.home)
    })
}

/// One CLI's cached quota card, read again with `read` when `agy_stale` says so. The cache lock is
/// held only to decide, so a request that needs no run answers at once while the CLI runs for
/// another; `run` lets only one run go at a time, and a caller that waited on it reuses that run's
/// reading. Called by `agy_quota` and `grok_quota`.
fn cached_cli_quota(
    cache: &Mutex<Option<AgyReading>>,
    run: &Mutex<()>,
    used: &AtomicBool,
    exe: std::path::PathBuf,
    wants: bool,
    read: impl FnOnce(&Path) -> ProviderQuota,
) -> ProviderQuota {
    let now_s = (super::now_ms() / 1000) as i64;
    {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = cache.as_ref()
            && !agy_stale(Some(c), &exe, wants, used.load(Ordering::SeqCst), now_s)
        {
            return c.2.clone();
        }
    }
    let _run = run.lock().unwrap_or_else(|e| e.into_inner());
    // Another caller may have read it while this one waited for `run`.
    {
        let cache = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((for_exe, at, quota)) = cache.as_ref()
            && *for_exe == exe
            && at.elapsed() < REFRESH_MIN_GAP
        {
            return quota.clone();
        }
    }
    // Cleared before the run, so a run that ends while this one reads still counts next time.
    used.store(false, Ordering::SeqCst);
    let quota = read(&exe);
    *cache.lock().unwrap_or_else(|e| e.into_inner()) = Some((exe, Instant::now(), quota.clone()));
    quota
}

/// Whether a window of an Antigravity reading has reset since it was taken (its reset time,
/// RFC 3339, is past), so the reading is stale. Called by `agy_stale`.
pub(super) fn agy_reset_passed(quota: &ProviderQuota, now_s: i64) -> bool {
    quota.pools.iter().any(|p| {
        [&p.five_hour_resets, &p.weekly_resets]
            .into_iter()
            .flatten()
            .filter_map(|t| parse_rfc3339_utc(t))
            .any(|t| t <= now_s)
    })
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
    apply_resets(&r.pool, r.five_resets_s, r.week_resets_s, now_s)
}

/// `reset_windows` for any pool: a window whose reset time (Unix seconds) has passed shows as
/// full. Shared by Claude Code's and Codex's cards.
pub(super) fn apply_resets(
    pool: &QuotaPool,
    five_resets_s: Option<i64>,
    week_resets_s: Option<i64>,
    now_s: i64,
) -> QuotaPool {
    let mut pool = pool.clone();
    if five_resets_s.is_some_and(|t| t <= now_s) {
        pool.five_hour_remaining_pct = Some(100.0);
        pool.five_hour_resets = None;
    }
    if week_resets_s.is_some_and(|t| t <= now_s) {
        pool.weekly_remaining_pct = Some(100.0);
        pool.weekly_resets = None;
    }
    pool
}

/// A Codex plan reading: the pool, when it was taken (ms since epoch) and each window's reset
/// time (Unix seconds), to show a window that has since reset as full.
#[derive(Debug, Clone)]
pub(super) struct CodexReading {
    pub(super) pool: QuotaPool,
    pub(super) at_ms: u64,
    pub(super) five_resets_s: Option<i64>,
    pub(super) week_resets_s: Option<i64>,
}

/// The latest reading from a live `account/rateLimits/updated` notification (source B).
static CODEX_LIVE: Mutex<Option<CodexReading>> = Mutex::new(None);

/// How many of the newest Codex session files are searched for a reading.
const CODEX_SESSION_FILES: usize = 5;

/// How much of the end of a session file is read (the newest `token_count` is near the end).
const CODEX_TAIL_BYTES: u64 = 512 * 1024;

/// Records Codex's quota from an app-server `account/rateLimits/updated` notification's
/// `rateLimits` value. Called by `codex_app_server::Parser::notification`; unreadable shapes
/// are ignored. Free: the app-server sends it during a chat anyway.
pub fn note_codex_rate_limits(rate_limits: &serde_json::Value) {
    let at_ms = super::now_ms();
    if let Some((pool, five, week)) = parse_codex_rate_limits(rate_limits, (at_ms / 1000) as i64) {
        *CODEX_LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(CodexReading {
            pool,
            at_ms,
            five_resets_s: five,
            week_resets_s: week,
        });
    }
}

/// Codex's quota card: the newer of the live reading and the last one in the session files,
/// or a hint to send a chat message. Asks Codex itself only when `refresh` is set or it never
/// has (T-124). Called by `read_provider_quotas`. Never errors.
fn read_codex_quota(roots: &Roots, refresh: bool) -> ProviderQuota {
    let codex_dir = roots.codex_dir();
    if crate::providers::openai::find_codex().is_none() && !codex_dir.exists() {
        return ProviderQuota {
            provider: "codex".into(),
            status: QuotaStatus::NotInstalled,
            pools: Vec::new(),
            message: Some("Codex CLI isn't installed.".into()),
            as_of_ms: None,
        };
    }
    probe_codex_live(refresh);
    let live = CODEX_LIVE.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let from_files = read_codex_session_quota(&codex_dir.join("sessions"));
    let newest = match (live, from_files) {
        (Some(a), Some(b)) => Some(if a.at_ms >= b.at_ms { a } else { b }),
        (a, b) => a.or(b),
    };
    match newest {
        Some(r) => ProviderQuota {
            provider: "codex".into(),
            status: QuotaStatus::Available,
            pools: vec![apply_resets(
                &r.pool,
                r.five_resets_s,
                r.week_resets_s,
                (super::now_ms() / 1000) as i64,
            )],
            message: None,
            as_of_ms: Some(r.at_ms),
        },
        None => ProviderQuota {
            provider: "codex".into(),
            status: QuotaStatus::Unavailable,
            pools: Vec::new(),
            message: Some("No reading yet. Send a Codex chat message to get one.".into()),
            as_of_ms: None,
        },
    }
}

/// Asks Codex for its current plan quota (`account/rateLimits/read` on a short-lived
/// `codex app-server`) and stores it like a live notification, so the card matches the Codex
/// app instead of the last chat's session file (T-119). Called by `read_codex_quota`. Free: no
/// model request. Runs only when `refresh` is set or no probe ran yet (T-124: a Codex chat
/// reports its quota as it goes), at most once per `REFRESH_MIN_GAP`; overlapping calls wait
/// for the running one. Any failure (no Codex, not signed in, timeout) is ignored: the session-file
/// reading is the fallback. The process tree is ended through `RunningTask::cancel`.
fn probe_codex_live(refresh: bool) {
    // Tests must not start the real Codex or write the global reading.
    if cfg!(test) {
        return;
    }
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_some_and(|t| !refresh || t.elapsed() < REFRESH_MIN_GAP) {
        return;
    }
    *last = Some(Instant::now());
    let Some(codex) = crate::providers::openai::find_codex_program() else {
        return;
    };
    let mut args = codex.prefix;
    args.push("app-server".into());
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"central-hub","version":"quota"}}}"#,
        r#"{"jsonrpc":"2.0","method":"initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"account/rateLimits/read"}"#,
    ];
    let cmd = CliCommand {
        program: codex.program,
        args,
        cwd: std::env::temp_dir(),
        stdin: format!("{}\n", lines.join("\n")).into_bytes(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    // Set on any reply to request 2 (result or error), so a signed-out account doesn't wait
    // out the whole deadline.
    let answered = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let answered_by_parser = answered.clone();
    let parse: LineParser = Box::new(move |line: &str| {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(line)
            && v["id"] == 2
        {
            note_codex_rate_limits(&v["result"]["rateLimits"]);
            answered_by_parser.store(true, Ordering::SeqCst);
        }
        Vec::new()
    });
    let limits = Limits {
        idle: Duration::from_secs(10),
        grace: Duration::from_secs(2),
        raw_lines: false,
        stderr_lines: false,
    };
    let Ok(task) = process::start_interactive_plain(cmd, parse, limits) else {
        return;
    };
    let started = super::now_ms();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        let at = CODEX_LIVE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|r| r.at_ms);
        if at.is_some_and(|t| t >= started) || answered.load(Ordering::SeqCst) {
            break;
        }
        if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) =
            task.events.recv_timeout(Duration::from_millis(100))
        {
            break;
        }
    }
    task.cancel();
}

/// The last plan reading in the newest Codex session files (source A): the last `token_count`
/// line whose `rate_limits` has a window, from the newest file that has one. Reads only the
/// tail of each file. Called by `read_codex_quota`.
pub(super) fn read_codex_session_quota(sessions: &Path) -> Option<CodexReading> {
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> =
        crate::chats::codex::session_files(sessions)
            .into_iter()
            .filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p)))
            .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files
        .into_iter()
        .take(CODEX_SESSION_FILES)
        .find_map(|(mtime, path)| {
            let mtime_ms = mtime
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64);
            codex_file_reading(&path, mtime_ms)
        })
}

/// The last usable `rate_limits` reading in the final `CODEX_TAIL_BYTES` of one session file.
/// Taken time is the line's timestamp, else `mtime_ms`.
fn codex_file_reading(path: &Path, mtime_ms: u64) -> Option<CodexReading> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(CODEX_TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.take(CODEX_TAIL_BYTES).read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        lines.next(); // starts mid-line
    }
    let lines: Vec<&str> = lines.collect();
    lines.iter().rev().find_map(|line| {
        if !line.contains("\"rate_limits\"") {
            return None;
        }
        let v: serde_json::Value = serde_json::from_str(line).ok()?;
        let payload = &v["payload"];
        if payload["type"].as_str() != Some("token_count") {
            return None;
        }
        let at_ms = v["timestamp"]
            .as_str()
            .and_then(parse_rfc3339_utc)
            .map_or(mtime_ms, |s| (s.max(0) as u64) * 1000);
        let (pool, five, week) =
            parse_codex_rate_limits(&payload["rate_limits"], (at_ms / 1000) as i64)?;
        Some(CodexReading {
            pool,
            at_ms,
            five_resets_s: five,
            week_resets_s: week,
        })
    })
}

/// Pure parser for a Codex `rate_limits` object (session files use snake_case, the app-server
/// camelCase; both are accepted). Returns the pool named "Codex" plus each window's reset time
/// in Unix seconds, or None when no window is readable. Windows go by `window_minutes`
/// (<= 360 five-hour, >= 1440 weekly); with no length, primary is five-hour and secondary
/// weekly. `taken_s` turns an older `resets_in_seconds` into an absolute time. Called by
/// `note_codex_rate_limits` and `codex_file_reading`.
pub(super) fn parse_codex_rate_limits(
    v: &serde_json::Value,
    taken_s: i64,
) -> Option<(QuotaPool, Option<i64>, Option<i64>)> {
    let first_f64 = |w: &serde_json::Value, keys: &[&str]| {
        keys.iter()
            .find_map(|k| w[*k].as_f64())
            .filter(|n| n.is_finite())
    };
    let mut five: Option<(f64, Option<i64>)> = None;
    let mut week: Option<(f64, Option<i64>)> = None;
    let mut week_minutes: Option<f64> = None;
    for (idx, key) in ["primary", "secondary"].iter().enumerate() {
        let w = &v[*key];
        let Some(used) = first_f64(w, &["used_percent", "usedPercent"]) else {
            continue;
        };
        let remaining = (100.0 - used).round().clamp(0.0, 100.0);
        let resets = ["resets_at", "resetsAt"]
            .iter()
            .find_map(|k| w[*k].as_i64())
            .or_else(|| {
                first_f64(w, &["resets_in_seconds", "resetsInSeconds"])
                    .map(|s| taken_s.saturating_add(s as i64))
            });
        let minutes = first_f64(
            w,
            &[
                "window_minutes",
                "windowDurationMins",
                "windowDurationMinutes",
            ],
        );
        let is_five = match minutes {
            Some(m) if m <= 360.0 => true,
            Some(m) if m >= 1440.0 => false,
            _ => idx == 0,
        };
        let slot = if is_five { &mut five } else { &mut week };
        if slot.is_none() {
            *slot = Some((remaining, resets));
            if !is_five {
                week_minutes = minutes;
            }
        }
    }
    if five.is_none() && week.is_none() {
        return None;
    }
    let pool = QuotaPool {
        name: "Codex".into(),
        five_hour_remaining_pct: five.map(|f| f.0),
        weekly_remaining_pct: week.map(|w| w.0),
        five_hour_resets: five.and_then(|f| f.1).map(rfc3339_utc),
        weekly_resets: week.and_then(|w| w.1).map(rfc3339_utc),
        // A long window of two weeks or more (the free plan's 30 days) is monthly.
        long_window: week_minutes
            .filter(|m| *m >= 20160.0)
            .map(|_| "monthly".to_string()),
    };
    Some((pool, five.and_then(|f| f.1), week.and_then(|w| w.1)))
}

/// Unix seconds of an RFC 3339 UTC timestamp ("2026-12-15T00:17:48.123Z"); None for any other
/// shape (offsets are not handled). The inverse of `rfc3339_utc`, used by `codex_file_reading` and
/// `ollama::parse_loaded`.
pub(crate) fn parse_rfc3339_utc(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() < 20 || !s.ends_with('Z') || b[10] != b'T' || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (hh, mm, ss) = (num(11..13)?, num(14..16)?, num(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = y - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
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
        long_window: None,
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
        stderr_lines: false,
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
        stderr_lines: false,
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

/// A Grok card with no reading, and why.
fn grok_without(status: QuotaStatus, why: impl Into<String>) -> ProviderQuota {
    ProviderQuota {
        provider: "grok".into(),
        status,
        pools: Vec::new(),
        message: Some(why.into()),
        as_of_ms: None,
    }
}

/// Runs `grok usage --json` with a 15 s idle timeout and parses its output. Called by
/// `grok_quota`.
pub fn read_grok_quota(grok_exe: &Path, cwd: &Path) -> ProviderQuota {
    if !grok_exe.is_file() {
        return grok_without(QuotaStatus::NotInstalled, "Grok CLI isn't installed.");
    }
    let cmd = CliCommand {
        program: grok_exe.to_path_buf(),
        args: vec!["usage".into(), "--json".into()],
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
        stderr_lines: false,
    };
    let task = match process::start(cmd, parser, limits) {
        Ok(t) => t,
        Err(e) => {
            return grok_without(
                QuotaStatus::Unavailable,
                format!("Couldn't run grok usage: {e}."),
            );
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
    parse_grok_usage(&text, failed.as_deref())
}

/// Pure parser for `grok usage --json`: one window, named by `period` ("weekly") or "plan" when
/// it is null, kept in the pool's long window. Anything but status "ok" with a readable
/// `usedPercent` gives a card without numbers, never one that says 0% used.
pub fn parse_grok_usage(text: &str, exit_error: Option<&str>) -> ProviderQuota {
    let value = serde_json::from_str::<serde_json::Value>(text.trim()).ok();
    let ok = value.as_ref().filter(|v| v["status"] == "ok");
    let Some(v) = ok else {
        if looks_unauthenticated(text) || exit_error.is_some_and(looks_unauthenticated) {
            return grok_without(
                QuotaStatus::NotSignedIn,
                "Sign in to Grok to see its plan use.",
            );
        }
        let why = value
            .as_ref()
            .and_then(|v| v["status"].as_str())
            .map(|s| format!("Grok reported its plan use as \"{s}\"."))
            .or_else(|| {
                exit_error
                    .filter(|e| !e.contains("exit code 0"))
                    .map(|e| format!("Grok's plan use couldn't be read: {e}"))
            })
            .unwrap_or_else(|| "Couldn't read Grok's plan use from its output.".into());
        return grok_without(QuotaStatus::Unavailable, why);
    };
    let Some(used) = v["usedPercent"].as_f64().filter(|p| *p >= 0.0) else {
        return grok_without(
            QuotaStatus::Unavailable,
            "Grok didn't report how much of the plan is used.",
        );
    };
    let period = match &v["period"] {
        serde_json::Value::Null => "plan".into(),
        serde_json::Value::String(p)
            if !p.is_empty() && p.chars().all(|c| c.is_ascii_alphabetic()) =>
        {
            p.to_ascii_lowercase()
        }
        _ => {
            return grok_without(
                QuotaStatus::Unavailable,
                "Grok named its plan period in a way Central can't read.",
            );
        }
    };
    ProviderQuota {
        provider: "grok".into(),
        status: QuotaStatus::Available,
        pools: vec![QuotaPool {
            name: "Grok".into(),
            weekly_remaining_pct: Some((100.0 - used).max(0.0)),
            weekly_resets: v["resetsAt"].as_str().map(str::to_string),
            long_window: Some(period),
            ..Default::default()
        }],
        message: None,
        as_of_ms: None,
    }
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
