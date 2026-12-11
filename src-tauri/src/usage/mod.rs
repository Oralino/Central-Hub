//! Token and cost accounting per job, agent, and chat; provider quotas; and optional
//! limit guard (T-015). Plan/quota usage and API-billed USD cost are kept strictly apart.

pub mod ledger;
pub mod limits;
pub mod model;
pub mod pricing;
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
    /// Why usage is only kept in memory this session, if the file ledger failed.
    degraded: Option<String>,
}

impl UsageState {
    /// Opens `<data_dir>/usage.db` and never fails, so a bad ledger cannot stop the app from
    /// starting (lib.rs setup). A corrupt file is renamed to `usage.db.bad-<ms>` and a fresh
    /// one created; if the file still cannot be opened (locked by another process, no
    /// access), usage is kept in memory for this session only.
    pub fn new(roots: Roots, data_dir: PathBuf) -> Self {
        let db_path = data_dir.join("usage.db");
        let ledger = match UsageLedger::open(&db_path) {
            Ok(l) => Ok(l),
            Err(e) if is_corrupt(&e) => {
                let bad = data_dir.join(format!("usage.db.bad-{}", now_ms()));
                let moved = std::fs::rename(&db_path, &bad).is_ok();
                if moved {
                    for ext in ["-wal", "-shm"] {
                        let side = data_dir.join(format!("usage.db{ext}"));
                        let _ = std::fs::remove_file(side);
                    }
                    eprintln!("usage.db was unreadable and was moved to {}", bad.display());
                }
                UsageLedger::open(&db_path)
            }
            Err(e) => Err(e),
        };
        let (ledger, degraded) = match ledger {
            Ok(l) => (l, None),
            Err(e) => {
                eprintln!("usage ledger unavailable, keeping usage in memory this session: {e}");
                let mem = UsageLedger::open_in_memory().expect("in-memory SQLite always opens");
                let why = format!(
                    "Usage history could not be opened ({}). This session's usage is kept in \
                     memory only: earlier totals are missing and nothing is saved on exit.",
                    crate::providers::shorten(&e, 120)
                );
                (mem, Some(why))
            }
        };
        Self {
            roots,
            db_path,
            ledger: Mutex::new(ledger),
            degraded,
        }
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
            .map(|mut s| {
                s.warning = self.degraded.clone();
                s
            })
    }

    pub fn job_totals(&self, job_id: &str) -> Result<JobUsageTotals, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .job_totals(job_id)
    }
}

/// One usage delta from a build-job worker, as reported by the orchestrator.
pub struct JobUsageReport<'a> {
    pub job_id: &'a str,
    pub agent_id: &'a str,
    pub provider: &'a str,
    pub model: &'a str,
    pub delta: crate::providers::Usage,
}

/// Records `report` in the ledger (with a USD cost for API-billed workers only) and checks
/// the job's totals against the owner's limits from Settings. Returns the reason when a
/// limit is exceeded (`Exceeded`, the orchestrator stops the job) or 80% is reached
/// (`NearLimit`, shown as a warning). Called from the usage hook that lib.rs installs on
/// the orchestrator. Fails closed: if recording or reading the totals fails while a limit
/// is set, the job is stopped, since spend can no longer be tracked.
pub fn record_job_usage(
    usage: &UsageState,
    limits: &LimitConfig,
    report: &JobUsageReport<'_>,
) -> LimitStatus {
    let stop = |reason: String| LimitStatus::Exceeded {
        reason,
        percent_used: 100.0,
    };
    let billing = pricing::billing_for(report.provider);
    let cost = (billing == BillingKind::ApiBilled)
        .then(|| pricing::api_cost_usd(report.model, report.delta));
    let entry = UsageEntry::from_provider_usage(
        now_ms(),
        report.provider,
        report.model,
        billing,
        report.delta,
        cost,
    )
    .with_job(report.job_id)
    .with_agent(report.agent_id);
    let limited = limits.max_tokens.is_some() || limits.max_cost_usd.is_some();
    if let Err(e) = usage.record(&entry)
        && limited
    {
        return stop(format!(
            "Usage could not be recorded ({e}); job stopped to stay within limits."
        ));
    }
    if !limited {
        return LimitStatus::Ok;
    }
    match usage.job_totals(report.job_id) {
        Ok(totals) => check_limits(&totals, limits),
        Err(e) => stop(format!(
            "Usage totals unavailable ({e}); job stopped to stay within limits."
        )),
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

/// Runs a tiny Claude Code request for a fresh 5-hour and weekly reading (Usage tab "Check
/// now"). Spends a few plan tokens; see `quota::check_claude_quota`.
#[tauri::command(async)]
pub fn check_claude_quota(state: State<'_, UsageState>) -> ProviderQuota {
    quota::check_claude_quota(&state.roots.home)
}

/// True when SQLite reports the file itself is damaged (not a lock or access problem).
fn is_corrupt(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("not a database") || e.contains("malformed") || e.contains("corrupt")
}
