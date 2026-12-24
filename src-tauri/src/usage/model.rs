//! Data types for token/cost accounting, provider quotas, and limit guards (T-015).

use serde::{Deserialize, Serialize};

use crate::providers::Usage;

/// How a provider run is paid for. Plan/quota usage and API-billed USD cost are never
/// summed into one number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BillingKind {
    /// Subscription plan (e.g. Claude Code).
    Plan,
    /// Shared pool quota (e.g. Antigravity).
    Quota,
    /// Pay-per-token API (Anthropic API, OpenAI API).
    ApiBilled,
    /// Local inference (Ollama, Strata).
    Local,
}

impl BillingKind {
    pub fn as_str(self) -> &'static str {
        match self {
            BillingKind::Plan => "plan",
            BillingKind::Quota => "quota",
            BillingKind::ApiBilled => "apiBilled",
            BillingKind::Local => "local",
        }
    }

    pub fn from_db(s: &str) -> Option<Self> {
        match s {
            "plan" => Some(BillingKind::Plan),
            "quota" => Some(BillingKind::Quota),
            "apiBilled" => Some(BillingKind::ApiBilled),
            "local" => Some(BillingKind::Local),
            _ => None,
        }
    }
}

/// Time window for usage summaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsagePeriod {
    Today,
    Week,
    Month,
    All,
}

/// What a group of chats or subagents used (`UsageState::chat_totals`). `input_tokens` is new
/// input; `cached_tokens` was read from the prompt cache. Mirrors `SpendTotals` in `api.ts`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpendTotals {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cached_tokens: u64,
    /// USD through API keys; 0 on a plan or a local model.
    pub cost_usd: f64,
}

/// One row of `UsageLedger::chat_events`.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatUsageEvent {
    pub timestamp_ms: u64,
    pub provider: String,
    pub model: String,
    pub api_billed: bool,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cost_usd: Option<f64>,
}

/// One usage event recorded in the SQLite ledger.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageEntry {
    pub timestamp_ms: u64,
    pub provider: String,
    pub model: String,
    pub billing: BillingKind,
    pub job_id: Option<String>,
    pub agent_id: Option<String>,
    pub chat_id: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    /// USD cost for `ApiBilled` runs; ignored for `Plan`, `Quota`, and `Local`.
    pub cost_usd: Option<f64>,
}

impl UsageEntry {
    /// Builds an entry from a `ProviderEvent::Usage` payload.
    pub fn from_provider_usage(
        timestamp_ms: u64,
        provider: impl Into<String>,
        model: impl Into<String>,
        billing: BillingKind,
        usage: Usage,
        cost_usd: Option<f64>,
    ) -> Self {
        Self {
            timestamp_ms,
            provider: provider.into(),
            model: model.into(),
            billing,
            job_id: None,
            agent_id: None,
            chat_id: None,
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            cost_usd: if billing == BillingKind::ApiBilled {
                cost_usd
            } else {
                None
            },
        }
    }

    pub fn with_job(mut self, job_id: impl Into<String>) -> Self {
        self.job_id = Some(job_id.into());
        self
    }

    pub fn with_agent(mut self, agent_id: impl Into<String>) -> Self {
        self.agent_id = Some(agent_id.into());
        self
    }

    pub fn with_chat(mut self, chat_id: impl Into<String>) -> Self {
        self.chat_id = Some(chat_id.into());
        self
    }
}

/// Token totals matching `ProviderEvent::Usage`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenTotals {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub total_tokens: u64,
}

impl TokenTotals {
    pub fn add(&mut self, input: u64, output: u64, cache_read: u64) {
        self.input_tokens = self.input_tokens.saturating_add(input);
        self.output_tokens = self.output_tokens.saturating_add(output);
        self.cache_read_tokens = self.cache_read_tokens.saturating_add(cache_read);
        self.total_tokens = self.input_tokens.saturating_add(self.output_tokens);
    }

    pub fn merge(&mut self, other: TokenTotals) {
        self.add(
            other.input_tokens,
            other.output_tokens,
            other.cache_read_tokens,
        );
    }
}

/// API-billed totals keep token counts and USD cost together, separate from plan/quota.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiBilledTotals {
    pub tokens: TokenTotals,
    pub cost_usd: f64,
}

/// Separate token/cost breakdowns per billing kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BillingBreakdown {
    pub plan: TokenTotals,
    pub quota: TokenTotals,
    pub local: TokenTotals,
    pub api_billed: ApiBilledTotals,
}

/// Usage summary for one provider (grouped by provider and billing kind).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderUsageSummary {
    pub provider: String,
    pub billing: BillingKind,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub total_tokens: u64,
    /// Present only when `billing == BillingKind::ApiBilled`.
    pub cost_usd: Option<f64>,
}

/// How the Usage chart splits its series into groups (T-157).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum UsageGroupBy {
    Provider,
    Model,
    Chat,
}

/// One named series in a `UsageSeries` (T-157): one provider and billing kind, plus a
/// group key (`""` for Provider, model id for Model, chat/thread/`job:<id>` for Chat).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageGroup {
    pub provider: String,
    pub billing: BillingKind,
    pub key: String,
    pub title: Option<String>,
    /// Present only when `billing == BillingKind::ApiBilled`.
    pub cost_usd: Option<f64>,
}

/// Token totals for one group in one time bucket of a `UsageSeries` (T-157).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePoint {
    /// Bucket start, ms since the epoch (UTC).
    pub start_ms: u64,
    /// Index into `UsageSeries::groups`.
    pub group: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// Split usage time series for the Usage charts, with points ordered oldest first (T-157).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSeries {
    pub groups: Vec<UsageGroup>,
    pub points: Vec<UsagePoint>,
}

/// Aggregated usage summary for a time period.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageSummary {
    pub period: UsagePeriod,
    pub tokens: TokenTotals,
    /// Total USD cost across `ApiBilled` runs only.
    pub api_cost_usd: f64,
    pub by_billing: BillingBreakdown,
    pub by_provider: Vec<ProviderUsageSummary>,
    /// Set when the ledger could not be opened from disk and usage is only kept in memory
    /// this session (totals miss earlier history and are lost on restart).
    pub warning: Option<String>,
}

/// Per-agent totals within a job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentUsageTotals {
    pub agent_id: String,
    pub provider: String,
    pub billing: BillingKind,
    pub tokens: TokenTotals,
    pub cost_usd: Option<f64>,
}

/// Aggregated usage for one job, matching `ProviderEvent::Usage` counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JobUsageTotals {
    pub job_id: String,
    pub tokens: TokenTotals,
    /// USD cost from `ApiBilled` events in this job only.
    pub api_cost_usd: f64,
    pub by_billing: BillingBreakdown,
    pub by_agent: Vec<AgentUsageTotals>,
}

/// 5-hour and weekly remaining quota percentages for a single model pool.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaPool {
    pub name: String,
    pub five_hour_remaining_pct: Option<f64>,
    pub weekly_remaining_pct: Option<f64>,
    pub five_hour_resets: Option<String>,
    pub weekly_resets: Option<String>,
    /// What the long window is called when it is not a week: `Some("monthly")` for Codex's
    /// free plan (one 30-day window). None means weekly. The `weekly_*` fields hold it either way.
    #[serde(default)]
    pub long_window: Option<String>,
}

/// Availability of quota information for a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaStatus {
    Available,
    NotInstalled,
    NotSignedIn,
    Unavailable,
}

/// Quota report for one provider (e.g. Antigravity, Claude Code).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderQuota {
    pub provider: String,
    pub status: QuotaStatus,
    pub pools: Vec<QuotaPool>,
    pub message: Option<String>,
    /// When the reading was taken (ms since epoch). Only Claude Code's is a stored reading;
    /// Antigravity's is read live, so None.
    pub as_of_ms: Option<u64>,
}

/// Optional per-job cost/token limits. Defaults to no limits (owner decision 2026-12-10).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LimitConfig {
    pub max_tokens: Option<u64>,
    pub max_cost_usd: Option<f64>,
}

/// Result of checking a job's usage against `LimitConfig`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum LimitStatus {
    Ok,
    NearLimit { reason: String, percent_used: f64 },
    Exceeded { reason: String, percent_used: f64 },
}
