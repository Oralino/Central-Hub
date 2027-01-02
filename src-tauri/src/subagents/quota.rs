//! Quota lookup and error classification for cross-model subagents (T-130).
//! Maps each `SubagentModel` key to its plan pool in `usage::model::ProviderQuota` (matching
//! `src/chats/quotaHelper.ts`), formats remaining quota for `hub_list_models`, tracks short
//! cooldowns when a pool fails with a quota error, and detects context-window failures for
//! automatic subagent handoff resets.

use std::time::{Duration, Instant};

use crate::usage::model::{ProviderQuota, QuotaPool, QuotaStatus};

/// How long a pool stays marked exhausted in memory after a subagent fails with a quota or
/// rate-limit error, so the parent doesn't immediately retry the same dead pool while waiting
/// for the provider's own quota card to refresh.
pub const QUOTA_COOLDOWN: Duration = Duration::from_secs(300);

/// Remaining plan quota for one subagent model's pool.
#[derive(Debug, Clone)]
pub struct ModelQuota {
    pub pool_key: &'static str,
    pub pool_label: &'static str,
    /// Tightest remaining window (0..=100), or `None` when the provider has no reading yet.
    pub remaining_pct: Option<f64>,
    pub window_label: String,
    pub resets: Option<String>,
    /// True when the pool is in a temporary cooldown after a recent quota/rate-limit failure.
    pub cooling: bool,
    /// True when the tightest window is at 0% or the pool recently threw a quota error.
    pub exhausted: bool,
}

/// Maps a subagent model key (`claude:*`, `codex:*`, `grok:*`, `agy:*`) to its `(pool_key, pool_label)`.
/// Local and paid API models have no plan quota and return `None`.
pub fn pool_for_model(key: &str) -> Option<(&'static str, &'static str)> {
    let (kind, rest) = key.split_once(':')?;
    match kind {
        "claude" => Some(("claude", "Claude")),
        "codex" => Some(("codex", "Codex")),
        "grok" => Some(("grok", "Grok")),
        "agy" => {
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("claude") || lower.contains("gpt") {
                Some(("agy:claude_gpt", "Claude / GPT"))
            } else {
                Some(("agy:gemini", "Gemini"))
            }
        }
        _ => None,
    }
}

/// Finds the tightest quota window for `key` from `quotas`, combining it with any active
/// session cooldown from a recent quota failure.
pub fn model_quota(
    key: &str,
    quotas: &[ProviderQuota],
    cooldown_until: Option<Instant>,
) -> Option<ModelQuota> {
    let (pool_key, pool_label) = pool_for_model(key)?;
    let cooling = cooldown_until.is_some_and(|t| t > Instant::now());
    let pool = find_pool(pool_key, quotas);
    let (remaining_pct, window_label, resets) = match pool.and_then(pick_tightest) {
        Some((pct, label, resets)) => (Some(pct), label, resets),
        None => (None, String::new(), None),
    };
    let exhausted = cooling || remaining_pct.is_some_and(|p| p <= 0.0);
    Some(ModelQuota {
        pool_key,
        pool_label,
        remaining_pct,
        window_label,
        resets,
        cooling,
        exhausted,
    })
}

fn find_pool<'a>(pool_key: &str, quotas: &'a [ProviderQuota]) -> Option<&'a QuotaPool> {
    match pool_key {
        "claude" => quotas
            .iter()
            .find(|q| {
                q.status == QuotaStatus::Available
                    && (q.provider == "claude_code" || q.provider == "claudeCode")
            })
            .and_then(|q| {
                q.pools
                    .iter()
                    .find(|p| p.name == "Claude" || p.name == "Claude Code")
                    .or_else(|| q.pools.first())
            }),
        "codex" => quotas
            .iter()
            .find(|q| q.status == QuotaStatus::Available && q.provider == "codex")
            .and_then(|q| {
                q.pools
                    .iter()
                    .find(|p| p.name == "Codex")
                    .or_else(|| q.pools.first())
            }),
        "grok" => quotas
            .iter()
            .find(|q| q.status == QuotaStatus::Available && q.provider == "grok")
            .and_then(|q| q.pools.first()),
        "agy:claude_gpt" => quotas
            .iter()
            .find(|q| q.status == QuotaStatus::Available && q.provider == "antigravity")
            .and_then(|q| {
                q.pools.iter().find(|p| {
                    let n = p.name.to_ascii_lowercase();
                    n == "claude / gpt" || n == "claude/gpt pool" || n.contains("claude")
                })
            }),
        "agy:gemini" => quotas
            .iter()
            .find(|q| q.status == QuotaStatus::Available && q.provider == "antigravity")
            .and_then(|q| {
                q.pools.iter().find(|p| {
                    let n = p.name.to_ascii_lowercase();
                    n == "gemini" || n == "gemini pool" || n.contains("gemini")
                })
            }),
        _ => None,
    }
}

fn pick_tightest(pool: &QuotaPool) -> Option<(f64, String, Option<String>)> {
    let long = pool.long_window.as_deref().unwrap_or("weekly");
    match (pool.five_hour_remaining_pct, pool.weekly_remaining_pct) {
        (Some(h5), Some(wk)) if wk < h5 => Some((wk, long.into(), pool.weekly_resets.clone())),
        (Some(h5), _) => Some((h5, "5-hour".into(), pool.five_hour_resets.clone())),
        (None, Some(wk)) => Some((wk, long.into(), pool.weekly_resets.clone())),
        (None, None) => None,
    }
}

/// Short quota tag appended to a model line in `hub_list_models`.
pub fn format_quota_tag(q: Option<&ModelQuota>) -> String {
    let Some(q) = q else {
        return String::new();
    };
    if q.exhausted {
        if q.cooling && q.remaining_pct.is_none_or(|p| p > 0.0) {
            return ", OUT OF QUOTA (rate-limited recently)".into();
        }
        return match q.resets.as_deref().filter(|r| !r.is_empty()) {
            Some(r) => format!(", OUT OF QUOTA (0% left, resets {r})"),
            None => ", OUT OF QUOTA (rate-limited)".into(),
        };
    }
    match q.remaining_pct {
        Some(pct) => {
            let pct_i = pct.round().clamp(0.0, 100.0) as u64;
            let low_reset = if pct <= 20.0 {
                q.resets
                    .as_deref()
                    .filter(|r| !r.is_empty())
                    .map(|r| format!(", resets {r}"))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            format!(", {pct_i}% {} quota left{low_reset}", q.window_label)
        }
        None => ", quota unknown".into(),
    }
}

/// True when a subagent error indicates it ran out of context window / prompt length and should
/// hand off into a fresh reset subagent session.
pub fn is_context_limit_error(text: &str) -> bool {
    // Too little context to work at all (`context_guard`): a fresh session wouldn't help.
    if text.contains(super::context_guard::TOO_SMALL) {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    [
        "context length",
        "context_length",
        "maximum context",
        "prompt is too long",
        "input is too long",
        "too many tokens",
        "context window",
        "max_tokens_exceeded",
        "exceeds the maximum number of tokens",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pq(provider: &str, pools: Vec<QuotaPool>) -> ProviderQuota {
        ProviderQuota {
            provider: provider.into(),
            status: QuotaStatus::Available,
            pools,
            message: None,
            as_of_ms: None,
        }
    }

    #[test]
    fn maps_model_keys_to_their_pools_and_tightest_window() {
        let quotas = vec![
            pq(
                "claude_code",
                vec![QuotaPool {
                    name: "Claude".into(),
                    five_hour_remaining_pct: Some(72.0),
                    weekly_remaining_pct: Some(15.0),
                    weekly_resets: Some("Mon 9am".into()),
                    ..Default::default()
                }],
            ),
            pq(
                "antigravity",
                vec![
                    QuotaPool {
                        name: "Gemini".into(),
                        five_hour_remaining_pct: Some(0.0),
                        five_hour_resets: Some("2h".into()),
                        ..Default::default()
                    },
                    QuotaPool {
                        name: "Claude / GPT".into(),
                        five_hour_remaining_pct: Some(90.0),
                        ..Default::default()
                    },
                ],
            ),
        ];
        let c = model_quota("claude:sonnet", &quotas, None).unwrap();
        assert_eq!(c.remaining_pct, Some(15.0));
        assert_eq!(c.window_label, "weekly");
        assert!(!c.exhausted);
        assert!(format_quota_tag(Some(&c)).contains("15% weekly quota left, resets Mon 9am"));

        let g = model_quota("agy:gemini-4-neon", &quotas, None).unwrap();
        assert!(g.exhausted);
        assert!(format_quota_tag(Some(&g)).contains("OUT OF QUOTA"));

        let agy_c = model_quota("agy:claude-opus", &quotas, None).unwrap();
        assert!(!agy_c.exhausted);
        assert_eq!(agy_c.remaining_pct, Some(90.0));

        assert!(model_quota("local:ollama:llama3.1:8b", &quotas, None).is_none());
        assert!(model_quota("api:anthropic:claude-sonnet-5-5", &quotas, None).is_none());
    }

    #[test]
    fn active_cooldown_marks_a_pool_exhausted_even_with_positive_cached_quota() {
        let quotas = vec![pq(
            "codex",
            vec![QuotaPool {
                name: "Codex".into(),
                five_hour_remaining_pct: Some(40.0),
                ..Default::default()
            }],
        )];
        let q = model_quota(
            "codex:gpt-6-luna",
            &quotas,
            Some(Instant::now() + Duration::from_secs(60)),
        )
        .unwrap();
        assert!(q.exhausted);
    }

    #[test]
    fn a_grok_member_reads_the_grok_plan_window() {
        let quotas = vec![pq(
            "grok",
            vec![QuotaPool {
                name: "Grok".into(),
                weekly_remaining_pct: Some(76.5),
                long_window: Some("plan".into()),
                ..Default::default()
            }],
        )];
        let q = model_quota("grok:grok-4.7", &quotas, None).unwrap();
        assert_eq!(q.remaining_pct, Some(76.5));
        assert_eq!(q.window_label, "plan");
        assert!(model_quota("api:xai:grok-4.7", &quotas, None).is_none());
    }

    #[test]
    fn context_limit_errors_are_detected() {
        assert!(is_context_limit_error(
            "Error: prompt is too long for this model"
        ));
        assert!(is_context_limit_error("maximum context length exceeded"));
        assert!(!is_context_limit_error("rate limit exceeded (429)"));
    }
}
