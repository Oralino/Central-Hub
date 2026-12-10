//! Billing kind per worker and USD cost of API-billed usage (T-012), used by
//! `record_job_usage` so the job limit guard can stop runaway API spend.

use super::model::BillingKind;
use crate::providers::Usage;

/// How a roster provider is paid for. Only `ApiBilled` usage ever carries a USD cost:
/// Claude Code runs on the owner's plan, Antigravity and FreeLLMAPI on free quotas, and
/// Ollama and Strata locally. Called by `record_job_usage`.
pub fn billing_for(provider: &str) -> BillingKind {
    match provider.trim().to_ascii_lowercase().as_str() {
        "anthropicapi" | "anthropic" | "openai" => BillingKind::ApiBilled,
        "claudecode" | "claude_code" | "claude-code" | "codex" => BillingKind::Plan,
        "antigravity" | "agy" | "freellmapi" | "freellm" => BillingKind::Quota,
        _ => BillingKind::Local,
    }
}

/// $ per million tokens: (input, output, cache read). Anthropic first-party rates as of
/// 2026-11. Matched by model-id prefix, most specific first.
const ANTHROPIC_PRICES: &[(&str, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.0, 40.0, 0.20),
    ("claude-mythos-5-2", 8.0, 40.0, 0.20),
    ("claude-fable-5-1", 10.0, 50.0, 1.00),
    ("claude-mythos-5-1", 10.0, 50.0, 1.00),
    ("claude-fable-5", 10.0, 50.0, 1.00),
    ("claude-opus-5-5", 4.0, 20.0, 0.20),
    ("claude-opus-5", 5.0, 25.0, 0.50),
    ("claude-opus-4-8", 5.0, 25.0, 0.50),
    ("claude-opus-4-7", 5.0, 25.0, 0.50),
    ("claude-opus-4-6", 5.0, 25.0, 0.50),
    ("claude-opus-4-5", 5.0, 25.0, 0.50),
    // Opus 4 and 4.1 were priced higher.
    ("claude-opus-4", 15.0, 75.0, 1.50),
    ("claude-sonnet-5-5", 2.0, 10.0, 0.10),
    ("claude-sonnet-5", 2.0, 10.0, 0.20),
    ("claude-sonnet-4-6", 3.0, 15.0, 0.30),
    ("claude-sonnet-4", 3.0, 15.0, 0.30),
    ("claude-haiku-5-5", 0.10, 0.50, 0.01),
    ("claude-haiku-4-5", 1.0, 5.0, 0.10),
    ("claude-haiku-4", 1.0, 5.0, 0.10),
];

/// The most expensive listed rate, used for unknown API models so a cost limit errs on
/// the side of stopping early rather than never.
const FALLBACK_PRICE: (f64, f64, f64) = (10.0, 50.0, 1.0);

/// USD cost of `usage` on `model` when billed through an API key. Called by
/// `record_job_usage` for `ApiBilled` workers only.
pub fn api_cost_usd(model: &str, usage: Usage) -> f64 {
    let m = model.trim().to_ascii_lowercase();
    let (input, output, cache) = ANTHROPIC_PRICES
        .iter()
        .find(|(prefix, ..)| m.starts_with(prefix))
        .map(|&(_, i, o, c)| (i, o, c))
        .unwrap_or(FALLBACK_PRICE);
    let per = |tokens: u64, rate: f64| tokens as f64 / 1_000_000.0 * rate;
    per(usage.input_tokens, input)
        + per(usage.output_tokens, output)
        + per(usage.cache_read_tokens, cache)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_match_the_model_family() {
        let u = Usage {
            input_tokens: 1_000_000,
            output_tokens: 1_000_000,
            cache_read_tokens: 1_000_000,
        };
        assert!((api_cost_usd("claude-opus-5-5", u) - 24.2).abs() < 1e-9);
        assert!((api_cost_usd("claude-sonnet-5-5", u) - 12.1).abs() < 1e-9);
        assert!((api_cost_usd("claude-opus-5", u) - 30.5).abs() < 1e-9);
        assert!((api_cost_usd("some-new-model", u) - 61.0).abs() < 1e-9);
        assert!((api_cost_usd("claude-opus-4-1", u) - 91.5).abs() < 1e-9);
        assert!((api_cost_usd("claude-opus-4-6", u) - 30.5).abs() < 1e-9);
    }

    #[test]
    fn only_api_providers_are_billed_in_dollars() {
        assert_eq!(billing_for("anthropicApi"), BillingKind::ApiBilled);
        assert_eq!(billing_for("claudeCode"), BillingKind::Plan);
        assert_eq!(billing_for("antigravity"), BillingKind::Quota);
        assert_eq!(billing_for("freeLlmApi"), BillingKind::Quota);
        assert_eq!(billing_for("ollama"), BillingKind::Local);
        assert_eq!(billing_for("strata"), BillingKind::Local);
    }
}
