//! Token and cost accounting per job, agent, and chat; provider quotas; and optional
//! limit guard (T-015). Plan/quota usage and API-billed USD cost are kept strictly apart.

pub mod ledger;
pub mod limits;
pub mod meter;
pub mod model;
pub mod pricing;
pub mod quota;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::State;

use crate::extensions::roots::Roots;

pub use ledger::{UsageLedger, now_ms, period_start_ms};
pub use limits::check_limits;
pub use meter::{MeterDelta, RunMeter, SessionBaseline};
pub use model::{
    AgentUsageTotals, ApiBilledTotals, BillingBreakdown, BillingKind, JobUsageTotals, LimitConfig,
    LimitStatus, ProviderQuota, ProviderUsageSummary, QuotaPool, QuotaStatus, TokenTotals,
    UsageBucket, UsageEntry, UsagePeriod, UsageSummary,
};
pub use quota::{parse_agy_usage, read_agy_quota, read_provider_quotas};

/// Width of one Usage chart bucket: 15 minutes.
pub const SERIES_BUCKET_MS: u64 = 15 * 60 * 1000;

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
        self.summarize_local(period, None)
    }

    /// Like `summarize`, with "Today" starting at the owner's local midnight when given.
    pub fn summarize_local(
        &self,
        period: UsagePeriod,
        local_day_start_ms: Option<u64>,
    ) -> Result<UsageSummary, String> {
        let since = period_start_ms(period, now_ms(), local_day_start_ms);
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .summarize_since(period, since)
            .map(|mut s| {
                s.warning = self.degraded.clone();
                s
            })
    }

    /// Token totals per `SERIES_BUCKET_MS` bucket for the period, for the Usage charts.
    pub fn series(
        &self,
        period: UsagePeriod,
        local_day_start_ms: Option<u64>,
    ) -> Result<Vec<UsageBucket>, String> {
        let since = period_start_ms(period, now_ms(), local_day_start_ms);
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .series(since, SERIES_BUCKET_MS)
    }

    pub fn job_totals(&self, job_id: &str) -> Result<JobUsageTotals, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .job_totals(job_id)
    }

    /// USD this chat has spent through API keys so far (T-073).
    pub fn chat_api_cost(&self, chat_id: &str) -> Result<f64, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .chat_api_cost(chat_id)
    }

    /// What a resumed session had cost when the hub last saw it, for its run's meter.
    pub fn session_baseline(&self, session_id: &str) -> SessionBaseline {
        let found = self
            .ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .session_cost(session_id);
        match found {
            Ok(Some(total)) => SessionBaseline::Known(total),
            _ => SessionBaseline::Unknown,
        }
    }

    /// Writes one meter step to the ledger, tagged with its job, agent or chat, and keeps the
    /// session's reported total for the next run. The one place every run's usage is recorded.
    pub fn record_delta(&self, delta: &MeterDelta, tags: UsageTags<'_>) -> Result<(), String> {
        let ledger = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((session, total)) = &delta.session_total {
            ledger.set_session_cost(session, *total)?;
        }
        if delta.tokens.is_zero() && delta.ledger_cost.is_none() {
            return Ok(());
        }
        let mut entry = UsageEntry::from_provider_usage(
            now_ms(),
            &delta.provider,
            &delta.model,
            delta.billing,
            delta.tokens,
            delta.ledger_cost,
        );
        entry.job_id = tags.job_id.map(str::to_string);
        entry.agent_id = tags.agent_id.map(str::to_string);
        entry.chat_id = tags.chat_id.filter(|c| !c.is_empty()).map(str::to_string);
        ledger.record(&entry).map(|_| ())
    }
}

/// What a ledger row belongs to.
#[derive(Debug, Clone, Copy, Default)]
pub struct UsageTags<'a> {
    pub job_id: Option<&'a str>,
    pub agent_id: Option<&'a str>,
    pub chat_id: Option<&'a str>,
}

/// Records one step of a build-job run and checks the job's totals against the owner's
/// limits from Settings. Returns the reason when a limit is exceeded (`Exceeded`, the
/// orchestrator stops the job) or 80% is reached (`NearLimit`, shown as a warning). The
/// run's pending estimate (a Claude Code cost still to be reported) counts toward the cost
/// limit. Called from the usage hook that lib.rs installs on the orchestrator. Fails closed:
/// if recording or reading the totals fails while a limit is set, the job is stopped, since
/// spend can no longer be tracked.
pub fn record_job_usage(
    usage: &UsageState,
    limits: &LimitConfig,
    job_id: &str,
    agent_id: &str,
    delta: &MeterDelta,
) -> LimitStatus {
    let stop = |reason: String| LimitStatus::Exceeded {
        reason,
        percent_used: 100.0,
    };
    let limited = limits.max_tokens.is_some() || limits.max_cost_usd.is_some();
    let tags = UsageTags {
        job_id: Some(job_id),
        agent_id: Some(agent_id),
        chat_id: None,
    };
    if let Err(e) = usage.record_delta(delta, tags)
        && limited
    {
        return stop(format!(
            "Usage could not be recorded ({e}); job stopped to stay within limits."
        ));
    }
    if !limited {
        return LimitStatus::Ok;
    }
    match usage.job_totals(job_id) {
        Ok(mut totals) => {
            totals.api_cost_usd += delta.pending_usd;
            check_limits(&totals, limits)
        }
        Err(e) => stop(format!(
            "Usage totals unavailable ({e}); job stopped to stay within limits."
        )),
    }
}

/// Records one step of a chat reply and checks the chat's API spend against the cost limit
/// (T-073): the same cap as a job, counted per chat. Plan, quota and local usage cost
/// nothing, so only API-key chats ever reach it. Fails closed like `record_job_usage`.
pub fn record_chat_usage(
    usage: &UsageState,
    max_cost_usd: Option<f64>,
    chat_id: &str,
    delta: &MeterDelta,
) -> LimitStatus {
    let tags = UsageTags {
        chat_id: Some(chat_id),
        ..UsageTags::default()
    };
    let recorded = usage.record_delta(delta, tags);
    let Some(max) = max_cost_usd.filter(|m| *m > 0.0) else {
        return LimitStatus::Ok;
    };
    if delta.billing != BillingKind::ApiBilled {
        return LimitStatus::Ok;
    }
    if let Err(e) = recorded {
        return LimitStatus::Exceeded {
            reason: format!(
                "Usage could not be recorded ({e}); reply stopped to stay within limits."
            ),
            percent_used: 100.0,
        };
    }
    chat_limit_status(usage, max, chat_id, delta.pending_usd)
}

/// Where a chat stands against the cost limit, counting `pending_usd` not yet recorded.
pub fn chat_limit_status(
    usage: &UsageState,
    max_cost_usd: f64,
    chat_id: &str,
    pending_usd: f64,
) -> LimitStatus {
    if chat_id.is_empty() {
        return LimitStatus::Ok;
    }
    match usage.chat_api_cost(chat_id) {
        Ok(spent) => {
            let totals = JobUsageTotals {
                api_cost_usd: spent + pending_usd,
                ..JobUsageTotals::default()
            };
            let limits = LimitConfig {
                max_tokens: None,
                max_cost_usd: Some(max_cost_usd),
            };
            check_limits(&totals, &limits)
        }
        Err(e) => LimitStatus::Exceeded {
            reason: format!("Chat cost unavailable ({e}); stopped to stay within limits."),
            percent_used: 100.0,
        },
    }
}

/// Returns token and API-cost totals for the requested period. `today_start_ms` is the
/// owner's local midnight, so "Today" follows the PC's clock rather than UTC.
#[tauri::command(async)]
pub fn get_usage_summary(
    state: State<'_, UsageState>,
    period: UsagePeriod,
    today_start_ms: Option<u64>,
) -> Result<UsageSummary, String> {
    state.summarize_local(period, today_start_ms)
}

/// Returns input and output tokens per 15-minute bucket for the period (T-042). The UI groups
/// them into local hours and days; 15 minutes keeps half- and quarter-hour time zones exact.
#[tauri::command(async)]
pub fn get_usage_series(
    state: State<'_, UsageState>,
    period: UsagePeriod,
    today_start_ms: Option<u64>,
) -> Result<Vec<UsageBucket>, String> {
    state.series(period, today_start_ms)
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
