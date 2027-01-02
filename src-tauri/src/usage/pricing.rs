//! Billing kind per worker and USD cost of API-billed usage (T-012), used by
//! `record_job_usage` so the job limit guard can stop runaway API spend.

use super::model::BillingKind;
use crate::providers::Usage;
use crate::store::model::ProviderKind;

/// How a roster provider or chat source is paid for, as a run's first guess (T-073: the
/// run's meter may correct it). Only `ApiBilled` usage ever carries a USD cost: Claude Code
/// runs on the owner's plan, Antigravity and FreeLLMAPI on free quotas, and Ollama and
/// Strata locally.
pub fn billing_for(provider: &str) -> BillingKind {
    use ProviderKind::*;
    match ProviderKind::from_id(provider) {
        Some(AnthropicApi | OpenAi | GrokApi) => BillingKind::ApiBilled,
        Some(ClaudeCode | Codex | Grok) => BillingKind::Plan,
        Some(Antigravity | FreeLlmApi) => BillingKind::Quota,
        Some(Ollama | Strata) | None => BillingKind::Local,
    }
}

/// True when Claude Code's own `apiKeySource` report decides who pays for runs on this
/// provider: the owner's Claude Code sign-in, or the saved Anthropic key. Never for local
/// gateways, which hand Claude Code a token of their own.
pub fn billing_from_tool(provider: &str) -> bool {
    matches!(
        ProviderKind::from_id(provider),
        Some(ProviderKind::ClaudeCode | ProviderKind::AnthropicApi)
    )
}

/// $ per million tokens: (input, output, cache read). Anthropic first-party rates as of
/// 2026-12-21. Matched by model-id prefix, most specific first.
const ANTHROPIC_PRICES: &[(&str, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.0, 40.0, 0.20),
    ("claude-mythos-5-2", 8.0, 40.0, 0.20),
    ("claude-fable-5-1", 10.0, 50.0, 1.00),
    ("claude-mythos-5-1", 10.0, 50.0, 1.00),
    ("claude-fable-5", 10.0, 50.0, 1.00),
    ("claude-opus-5-6", 4.0, 20.0, 0.20),
    ("claude-opus-5-5", 4.0, 20.0, 0.20),
    ("claude-opus-5", 5.0, 25.0, 0.50),
    ("claude-opus-4-8", 5.0, 25.0, 0.50),
    ("claude-opus-4-7", 5.0, 25.0, 0.50),
    ("claude-opus-4-6", 5.0, 25.0, 0.50),
    ("claude-opus-4-5", 5.0, 25.0, 0.50),
    // Opus 4 and 4.1 were priced higher.
    ("claude-opus-4", 15.0, 75.0, 1.50),
    ("claude-sonnet-5-6", 2.0, 10.0, 0.10),
    ("claude-sonnet-5-5", 2.0, 10.0, 0.10),
    ("claude-sonnet-5", 2.0, 10.0, 0.20),
    ("claude-sonnet-4-6", 3.0, 15.0, 0.30),
    ("claude-sonnet-4", 3.0, 15.0, 0.30),
    ("claude-haiku-5-5", 0.10, 0.50, 0.01),
    ("claude-haiku-4-5", 1.0, 5.0, 0.10),
    ("claude-haiku-4", 1.0, 5.0, 0.10),
];

/// $ per million tokens for OpenAI models: (input, cached input, output), standard tier, as
/// listed on OpenAI's pricing and model pages on 2026-12-13. Matched by model-id prefix, most
/// specific first, so `gpt-5.4-mini` is not priced as `gpt-5.4`.
const OPENAI_PRICES: &[(&str, f64, f64, f64)] = &[
    ("gpt-6.3", 8.0, 0.40, 40.0),
    ("gpt-6.2", 2.0, 0.10, 10.0),
    ("gpt-6.1", 1.0, 0.05, 5.0),
    ("gpt-6-luna", 0.10, 0.01, 0.50),
    ("gpt-5.5", 5.0, 0.50, 30.0),
    ("gpt-5.4-mini", 0.75, 0.075, 4.50),
    ("gpt-5.4", 2.50, 0.25, 15.0),
    ("gpt-5.2", 1.75, 0.175, 14.0),
    ("gpt-5-mini", 0.25, 0.025, 2.0),
    ("gpt-5", 1.25, 0.125, 10.0),
    ("o4-mini", 1.10, 0.275, 4.40),
];

/// $ per million tokens for xAI Grok models: (input, cached input, output, long-context
/// doubling threshold). At `double_at` prompt tokens or above, all three rates double.
/// Matched by model-id prefix, most specific first.
const GROK_PRICES: &[(&str, f64, f64, f64, u64)] = &[
    ("grok-5-beta", 2.00, 0.20, 6.00, 256_000),
    ("grok-4.7", 2.00, 0.50, 6.00, 200_000),
    ("grok-4.6", 2.00, 0.50, 6.00, 200_000),
    ("grok-4.5", 2.00, 0.30, 6.00, 200_000),
    ("grok-4.3", 1.25, 0.20, 2.50, 200_000),
    ("grok-4.20", 1.25, 0.20, 2.50, 200_000),
];

/// The most expensive listed rate, used for unknown API models so a cost limit errs on
/// the side of stopping early rather than never.
const FALLBACK_PRICE: (f64, f64, f64) = (10.0, 50.0, 1.0);
const OPENAI_FALLBACK_PRICE: (f64, f64, f64) = (8.0, 0.40, 40.0);
const GROK_FALLBACK_PRICE: (f64, f64, f64, u64) = (2.00, 0.50, 6.00, 200_000);

/// Anthropic bills a 5-minute cache write at 1.25x the input rate; `input_tokens` already
/// counts the write once at the input rate, so this adds the other quarter.
const CACHE_WRITE_PREMIUM: f64 = 0.25;

/// True for model ids served by OpenAI (`gpt-…`, `o1`/`o3`/`o4…`, `codex-…`).
fn is_openai_model(m: &str) -> bool {
    m.starts_with("gpt-")
        || m.starts_with("codex")
        || (m.len() > 1 && m.starts_with('o') && m.as_bytes()[1].is_ascii_digit())
}

/// True for model ids served by xAI (`grok-…` or `grok`). Called by `api_cost_usd`.
fn is_grok_model(m: &str) -> bool {
    m == "grok" || m.starts_with("grok-")
}

/// Estimated USD cost of `usage` on `model` when billed through an API key. Anthropic's
/// `input_tokens` leave cache reads out and count cache writes (which get their premium
/// here); OpenAI's include the cached tokens, which are billed at the cached rate instead. Grok's
/// leave them out, from its CLI and its API alike, and all its rates double once the whole prompt
/// reaches the long-context threshold. A run of many requests counts as one prompt there, so the
/// estimate can be too high, never too low.
/// Used for every API-billed run whose tool doesn't report its own cost (T-073).
pub fn api_cost_usd(model: &str, usage: Usage) -> f64 {
    let m = model.trim().to_ascii_lowercase();
    let per = |tokens: u64, rate: f64| tokens as f64 / 1_000_000.0 * rate;
    if is_grok_model(&m) {
        let (input, cached, output, double_at) = GROK_PRICES
            .iter()
            .find(|(prefix, ..)| m.starts_with(prefix))
            .map(|&(_, i, c, o, d)| (i, c, o, d))
            .unwrap_or(GROK_FALLBACK_PRICE);
        let prompt = usage.input_tokens.saturating_add(usage.cache_read_tokens);
        let mult = if prompt >= double_at { 2.0 } else { 1.0 };
        return (per(usage.input_tokens, input)
            + per(usage.cache_read_tokens, cached)
            + per(usage.output_tokens, output))
            * mult;
    }
    if is_openai_model(&m) {
        let (input, cached, output) = OPENAI_PRICES
            .iter()
            .find(|(prefix, ..)| m.starts_with(prefix))
            .map(|&(_, i, c, o)| (i, c, o))
            .unwrap_or(OPENAI_FALLBACK_PRICE);
        let uncached = usage.input_tokens.saturating_sub(usage.cache_read_tokens);
        return per(uncached, input)
            + per(usage.cache_read_tokens, cached)
            + per(usage.output_tokens, output);
    }
    let (input, output, cache) = ANTHROPIC_PRICES
        .iter()
        .find(|(prefix, ..)| m.starts_with(prefix))
        .map(|&(_, i, o, c)| (i, o, c))
        .unwrap_or(FALLBACK_PRICE);
    per(usage.input_tokens, input)
        + per(
            usage.cache_write_tokens.min(usage.input_tokens),
            input * CACHE_WRITE_PREMIUM,
        )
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
            cache_write_tokens: 0,
        };
        assert!((api_cost_usd("claude-opus-5-5", u) - 24.2).abs() < 1e-9);
        assert!((api_cost_usd("claude-sonnet-5-5", u) - 12.1).abs() < 1e-9);
        assert!((api_cost_usd("claude-opus-5", u) - 30.5).abs() < 1e-9);
        assert!((api_cost_usd("some-new-model", u) - 61.0).abs() < 1e-9);
        assert!((api_cost_usd("claude-opus-4-1", u) - 91.5).abs() < 1e-9);
        assert!((api_cost_usd("claude-opus-4-6", u) - 30.5).abs() < 1e-9);
    }

    #[test]
    fn cache_writes_cost_a_quarter_more_than_input() {
        // 1M input of which 400k wrote the cache: 1M x $4 + 400k x $1 extra on Opus 5.5.
        let u = Usage {
            input_tokens: 1_000_000,
            cache_write_tokens: 400_000,
            ..Usage::default()
        };
        assert!((api_cost_usd("claude-opus-5-5", u) - 4.4).abs() < 1e-9);
    }

    #[test]
    fn openai_models_use_openai_prices() {
        // OpenAI's input count includes the cached tokens: 600k at $1.75 + 400k at $0.175.
        let u = Usage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            cache_read_tokens: 400_000,
            ..Usage::default()
        };
        let want = 0.6 * 1.75 + 0.4 * 0.175 + 0.1 * 14.0;
        assert!((api_cost_usd("gpt-5.2", u) - want).abs() < 1e-9);
        // The mini model is not priced as its bigger namesake.
        let mini = 0.6 * 0.75 + 0.4 * 0.075 + 0.1 * 4.5;
        assert!((api_cost_usd("gpt-5.4-mini", u) - mini).abs() < 1e-9);
        assert!((api_cost_usd("o4-mini", u) - (0.6 * 1.1 + 0.4 * 0.275 + 0.1 * 4.4)).abs() < 1e-9);
        // An unknown OpenAI model takes the dearest OpenAI rate, not Anthropic's, and an
        // unlisted gpt-6 model isn't priced as the cheapest of its family.
        let dearest = 0.6 * 8.0 + 0.4 * 0.4 + 0.1 * 40.0;
        assert!((api_cost_usd("gpt-9-preview", u) - dearest).abs() < 1e-9);
        assert!((api_cost_usd("gpt-6-pro", u) - dearest).abs() < 1e-9);
    }

    #[test]
    fn grok_models_use_grok_prices_and_double_at_long_context() {
        // Under 200k prompt tokens: 60k uncached + 40k cached + 10k output.
        let short = Usage {
            input_tokens: 60_000,
            output_tokens: 10_000,
            cache_read_tokens: 40_000,
            ..Usage::default()
        };
        let p47 = 0.06 * 2.00 + 0.04 * 0.50 + 0.01 * 6.00;
        assert!((api_cost_usd("grok-4.7", short) - p47).abs() < 1e-9);
        assert!((api_cost_usd("grok-4.6", short) - p47).abs() < 1e-9);
        let p45 = 0.06 * 2.00 + 0.04 * 0.30 + 0.01 * 6.00;
        assert!((api_cost_usd("grok-4.5", short) - p45).abs() < 1e-9);
        let p43 = 0.06 * 1.25 + 0.04 * 0.20 + 0.01 * 2.50;
        assert!((api_cost_usd("grok-4.3", short) - p43).abs() < 1e-9);
        assert!((api_cost_usd("grok-4.20-reasoning", short) - p43).abs() < 1e-9);

        // At 199,999 prompt tokens, rates are still 1x; at 200,000, all three rates double.
        let just_under = Usage {
            input_tokens: 149_999,
            output_tokens: 100_000,
            cache_read_tokens: 50_000,
            ..Usage::default()
        };
        let want_under = (149_999.0 / 1e6) * 2.00 + 0.05 * 0.50 + 0.1 * 6.00;
        assert!((api_cost_usd("grok-4.7", just_under) - want_under).abs() < 1e-9);

        let at_200k = Usage {
            input_tokens: 150_000,
            output_tokens: 100_000,
            cache_read_tokens: 50_000,
            ..Usage::default()
        };
        let want_200k = (0.15 * 2.00 + 0.05 * 0.50 + 0.1 * 6.00) * 2.0;
        assert!((api_cost_usd("grok-4.7", at_200k) - want_200k).abs() < 1e-9);

        // grok-5-beta doubles at 256k+, not 200k.
        let want_5_at_200k = 0.15 * 2.00 + 0.05 * 0.20 + 0.1 * 6.00;
        assert!((api_cost_usd("grok-5-beta", at_200k) - want_5_at_200k).abs() < 1e-9);
        let at_256k = Usage {
            input_tokens: 200_000,
            output_tokens: 100_000,
            cache_read_tokens: 56_000,
            ..Usage::default()
        };
        let want_5_at_256k = (0.20 * 2.00 + 0.056 * 0.20 + 0.1 * 6.00) * 2.0;
        assert!((api_cost_usd("grok-5-beta", at_256k) - want_5_at_256k).abs() < 1e-9);

        // Unknown Grok model takes the dearest listed Grok rate (2.00/0.50/6.00, doubling at 200k).
        assert!((api_cost_usd("grok-9-preview", short) - p47).abs() < 1e-9);
        assert!((api_cost_usd("grok-9-preview", at_200k) - want_200k).abs() < 1e-9);
    }

    #[test]
    fn only_api_providers_are_billed_in_dollars() {
        assert_eq!(billing_for("anthropicApi"), BillingKind::ApiBilled);
        assert_eq!(billing_for("grokApi"), BillingKind::ApiBilled);
        assert_eq!(billing_for("xai"), BillingKind::ApiBilled);
        assert_eq!(billing_for("claudeCode"), BillingKind::Plan);
        assert_eq!(billing_for("grok"), BillingKind::Plan);
        assert_eq!(billing_for("antigravity"), BillingKind::Quota);
        assert_eq!(billing_for("freeLlmApi"), BillingKind::Quota);
        assert_eq!(billing_for("ollama"), BillingKind::Local);
        assert_eq!(billing_for("strata"), BillingKind::Local);
        // The ledger's own ids mean the same as the roster's.
        assert_eq!(billing_for("anthropic_api"), BillingKind::ApiBilled);
        assert_eq!(billing_for("claude_code"), BillingKind::Plan);
        assert_eq!(billing_for("nope"), BillingKind::Local);
    }
}
