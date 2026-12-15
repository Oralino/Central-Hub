//! Optional limit guard for runaway jobs (T-015).
//! Defaults to no limits per owner 2026-12-10 decision.

use super::model::{JobUsageTotals, LimitConfig, LimitStatus};

const NEAR_LIMIT_PCT: f64 = 80.0;

/// Checks `job_usage` against optional `config` limits.
/// Returns `Exceeded` at >= 100%, `NearLimit` at >= 80%, or `Ok` otherwise.
pub fn check_limits(job_usage: &JobUsageTotals, config: &LimitConfig) -> LimitStatus {
    let mut worst_exceeded: Option<(f64, String)> = None;
    let mut worst_near: Option<(f64, String)> = None;

    if let Some(max_tokens) = config.max_tokens {
        let used = job_usage.tokens.total_tokens;
        let pct = if max_tokens == 0 {
            if used > 0 { 100.0 } else { 0.0 }
        } else {
            (used as f64 / max_tokens as f64) * 100.0
        };
        if pct >= 100.0 || (max_tokens == 0 && used > 0) {
            let msg = format!("Token limit reached ({used} / {max_tokens} tokens)");
            pick_max(&mut worst_exceeded, pct, msg);
        } else if pct >= NEAR_LIMIT_PCT {
            let msg = format!("Approaching token limit ({used} / {max_tokens} tokens, {pct:.0}%)");
            pick_max(&mut worst_near, pct, msg);
        }
    }

    if let Some(max_cost) = config.max_cost_usd {
        let used = job_usage.api_cost_usd;
        // Fail closed: a cost that can't be compared stops the job rather than passing.
        if !used.is_finite() || !max_cost.is_finite() {
            return LimitStatus::Exceeded {
                reason: "API cost could not be checked (invalid value); job stopped".into(),
                percent_used: 100.0,
            };
        }
        let pct = if max_cost <= 0.0 {
            if used > 0.0 { 100.0 } else { 0.0 }
        } else {
            (used / max_cost) * 100.0
        };
        if pct >= 100.0 || (max_cost <= 0.0 && used > 0.0) {
            let msg = format!("API cost limit reached (${used:.2} of ${max_cost:.2})");
            pick_max(&mut worst_exceeded, pct, msg);
        } else if pct >= NEAR_LIMIT_PCT {
            let msg =
                format!("Approaching API cost limit (${used:.2} of ${max_cost:.2}, {pct:.0}%)");
            pick_max(&mut worst_near, pct, msg);
        }
    }

    if let Some((percent_used, reason)) = worst_exceeded {
        LimitStatus::Exceeded {
            reason,
            percent_used,
        }
    } else if let Some((percent_used, reason)) = worst_near {
        LimitStatus::NearLimit {
            reason,
            percent_used,
        }
    } else {
        LimitStatus::Ok
    }
}

fn pick_max(slot: &mut Option<(f64, String)>, pct: f64, msg: String) {
    match slot {
        Some((prev, _)) if *prev >= pct => {}
        _ => *slot = Some((pct, msg)),
    }
}
