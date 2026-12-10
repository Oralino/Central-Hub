//! Token and cost accounting per job, agent, and chat; provider quotas; and optional
//! limit guard (T-015). Plan/quota usage and API-billed USD cost are kept strictly apart.

pub mod ledger;
pub mod limits;
pub mod model;
pub mod quota;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::State;

use crate::extensions::roots::Roots;

pub use ledger::{UsageLedger, now_ms};
pub use limits::check_limits;
pub use model::{
    AgentUsageTotals, ApiBilledTotals, BillingBreakdown, BillingKind, JobUsageTotals, LimitConfig,
    LimitStatus, ProviderQuota, ProviderUsageSummary, QuotaPool, QuotaStatus, TokenTotals,
    UsageEntry, UsagePeriod, UsageSummary,
};
pub use quota::{parse_agy_usage, read_agy_quota, read_provider_quotas};

/// Tauri-managed state for usage tracking and quota queries.
pub struct UsageState {
    pub roots: Roots,
    pub db_path: PathBuf,
    ledger: Mutex<UsageLedger>,
}

impl UsageState {
    /// Opens `<data_dir>/usage.db` and prepares the ledger.
    pub fn new(roots: Roots, data_dir: PathBuf) -> Result<Self, String> {
        let db_path = data_dir.join("usage.db");
        let ledger = UsageLedger::open(&db_path)?;
        Ok(Self {
            roots,
            db_path,
            ledger: Mutex::new(ledger),
        })
    }

    pub fn record(&self, entry: &UsageEntry) -> Result<i64, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record(entry)
    }

    pub fn summarize(&self, period: UsagePeriod) -> Result<UsageSummary, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .summarize(period, now_ms())
    }

    pub fn job_totals(&self, job_id: &str) -> Result<JobUsageTotals, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .job_totals(job_id)
    }
}

/// Returns token and API-cost totals for the requested period.
#[tauri::command(async)]
pub fn get_usage_summary(
    state: State<'_, UsageState>,
    period: UsagePeriod,
) -> Result<UsageSummary, String> {
    state.summarize(period)
}

/// Reads remaining 5-hour and weekly quotas for installed plan/quota providers.
#[tauri::command(async)]
pub fn get_provider_quotas(state: State<'_, UsageState>) -> Vec<ProviderQuota> {
    read_provider_quotas(&state.roots)
}
