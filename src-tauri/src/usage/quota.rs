//! Provider quota readers (T-015): runs `agy usage` via `providers::process::start`
//! (Windows Job Object, no window, timeout) and parses 5-hour and weekly remaining %
//! for Gemini and Claude/GPT pools.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::chats::runs::find_claude;
use crate::extensions::roots::Roots;
use crate::providers::ProviderEvent;
use crate::providers::process::{self, CliCommand, Limits, LineParser};

use super::model::{ProviderQuota, QuotaPool, QuotaStatus};

/// How long a quota reading is reused before `agy usage` runs again.
const QUOTA_CACHE: Duration = Duration::from_secs(30);

/// Reads quotas for all supported plan/quota providers.
/// Missing or unauthenticated CLIs produce a graceful unavailable entry rather than an error.
/// A reading is reused for `QUOTA_CACHE`, and calls that overlap wait for the one already
/// running instead of each starting `agy usage` (the Usage tab asks on every visit).
pub fn read_provider_quotas(roots: &Roots) -> Vec<ProviderQuota> {
    type Reading = (std::path::PathBuf, Instant, Vec<ProviderQuota>);
    static CACHE: Mutex<Option<Reading>> = Mutex::new(None);
    let key = roots.agy_exe();
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((for_exe, at, quotas)) = cache.as_ref()
        && *for_exe == key
        && at.elapsed() < QUOTA_CACHE
    {
        return quotas.clone();
    }
    let quotas = vec![
        read_agy_quota(&roots.agy_exe(), &roots.home),
        read_claude_quota(&roots.home),
    ];
    // Only good readings are reused: right after the owner signs in or installs agy, the
    // next visit should try again rather than show a stale "unavailable".
    // (Claude Code's entry is always "unavailable": it exposes no percentages.)
    if quotas
        .iter()
        .filter(|q| q.provider == "antigravity")
        .all(|q| q.status != QuotaStatus::Unavailable)
    {
        *cache = Some((key, Instant::now(), quotas.clone()));
    }
    quotas
}

fn read_claude_quota(home: &Path) -> ProviderQuota {
    if find_claude(home).is_none() {
        return ProviderQuota {
            provider: "claude_code".into(),
            status: QuotaStatus::NotInstalled,
            pools: Vec::new(),
            message: Some("Claude Code CLI isn't installed.".into()),
        };
    }
    ProviderQuota {
        provider: "claude_code".into(),
        status: QuotaStatus::Unavailable,
        pools: Vec::new(),
        message: Some("Claude Code CLI does not expose quota percentages.".into()),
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
        };
    }

    ProviderQuota {
        provider: "antigravity".into(),
        status: QuotaStatus::Available,
        pools,
        message: None,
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

fn contains_5h_label(lower: &str) -> bool {
    lower.contains("5-hour") || lower.contains("5 hour") || lower.contains("5h")
}

fn contains_weekly_label(lower: &str) -> bool {
    lower.contains("weekly")
        || lower.contains("week")
        || lower.contains("7-day")
        || lower.contains("7d")
}

fn find_5h_pos(lower: &str) -> usize {
    ["5-hour", "5 hour", "5h"]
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

fn extract_reset(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    let idx = lower.find("reset")?;
    let slice = line[idx..].trim_end_matches([')', ' ']);
    (!slice.is_empty()).then(|| slice.to_string())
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
