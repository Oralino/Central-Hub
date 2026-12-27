//! Token and cost accounting per job, agent, and chat; provider quotas; and optional
//! limit guard (T-015). Plan/quota usage and API-billed USD cost are kept strictly apart.

pub mod ledger;
pub mod limits;
pub mod meter;
pub mod model;
pub mod names;
pub mod pricing;
pub mod quota;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{Manager, State};

use crate::extensions::roots::Roots;

pub use ledger::{UsageLedger, now_ms, period_start_ms};
pub use limits::check_limits;
pub use meter::{MeterDelta, RunMeter, SessionBaseline};
pub use model::{
    AgentUsageTotals, ApiBilledTotals, BillingBreakdown, BillingKind, JobUsageTotals, LimitConfig,
    LimitStatus, ProviderQuota, ProviderUsageSummary, QuotaPool, QuotaStatus, TokenTotals,
    UsageEntry, UsageGroup, UsageGroupBy, UsagePeriod, UsagePoint, UsageSeries, UsageSummary,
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

    /// Token totals per `SERIES_BUCKET_MS` bucket for the period, split by `by`, for the Usage
    /// charts (T-157). Called by `get_usage_series`; releases the ledger lock before returning.
    pub fn series(
        &self,
        period: UsagePeriod,
        local_day_start_ms: Option<u64>,
        by: UsageGroupBy,
    ) -> Result<UsageSeries, String> {
        let since = period_start_ms(period, now_ms(), local_day_start_ms);
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .series(since, SERIES_BUCKET_MS, by)
    }

    pub fn chat_events(&self, chat_id: &str) -> Result<Vec<model::ChatUsageEvent>, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .chat_events(chat_id)
    }

    pub fn job_totals(&self, job_id: &str) -> Result<JobUsageTotals, String> {
        self.ledger
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .job_totals(job_id)
    }

    /// USD a chat has spent through API keys so far, over all its `chat_ids` (the sessions of
    /// one conversation across model switches, T-073).
    pub fn chat_api_cost(&self, chat_ids: &[String]) -> Result<f64, String> {
        let ledger = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        chat_ids
            .iter()
            .filter(|id| !id.is_empty())
            .try_fold(0.0, |sum, id| Ok(sum + ledger.chat_api_cost(id)?))
    }

    /// Tokens and API cost over all `chat_ids`, for `chats::stats::get_chat_spend` (T-135).
    pub fn chat_totals(&self, chat_ids: &[String]) -> Result<model::SpendTotals, String> {
        let ledger = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        let mut sum = model::SpendTotals::default();
        for id in chat_ids.iter().filter(|id| !id.is_empty()) {
            let t = ledger.chat_totals(id)?;
            sum.input_tokens = sum.input_tokens.saturating_add(t.input_tokens);
            sum.output_tokens = sum.output_tokens.saturating_add(t.output_tokens);
            sum.cached_tokens = sum.cached_tokens.saturating_add(t.cache_read_tokens);
            sum.cost_usd += ledger.chat_api_cost(id)?;
        }
        Ok(sum)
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
            Ok(None) => SessionBaseline::Unknown,
            Err(e) => {
                // The run then records its own estimate, which is safe for a limit.
                eprintln!("central-hub: couldn't read a session's cost ({e}); using the estimate");
                SessionBaseline::Unknown
            }
        }
    }

    /// Writes one meter step to the ledger, tagged with its job, agent or chat, and keeps the
    /// session's reported total for the next run. The one place every run's usage is recorded.
    pub fn record_delta(&self, delta: &MeterDelta, tags: UsageTags<'_>) -> Result<(), String> {
        let ledger = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        // A baseline that can't be saved only makes the session's next run use its estimate;
        // it never costs this step's usage row.
        if let Some((session, total)) = &delta.session_total
            && let Err(e) = ledger.set_session_cost(session, *total)
        {
            eprintln!("central-hub: couldn't save a session's cost ({e})");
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
/// orchestrator stops the job) or 80% is reached (`NearLimit`, shown as a warning). The cost
/// checked is the larger of the ledger's total plus this run's pending estimate and
/// `live_job_cost_usd`, the job's live figure that holds every parallel run's estimate (a
/// Claude Code cost still to be reported), so workers running side by side can't each stay
/// under the cap. Called from the usage hook that lib.rs installs on the orchestrator. Fails closed:
/// if recording or reading the totals fails while a limit is set, the job is stopped, since
/// spend can no longer be tracked.
pub fn record_job_usage(
    usage: &UsageState,
    limits: &LimitConfig,
    job_id: &str,
    agent_id: &str,
    delta: &MeterDelta,
    live_job_cost_usd: f64,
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
            let live = if live_job_cost_usd.is_finite() {
                live_job_cost_usd
            } else {
                f64::INFINITY
            };
            totals.api_cost_usd = (totals.api_cost_usd + delta.pending_usd).max(live);
            check_limits(&totals, limits)
        }
        Err(e) => stop(format!(
            "Usage totals unavailable ({e}); job stopped to stay within limits."
        )),
    }
}

/// Records one step of a chat reply, tagged with `chat_id`, and checks the chat's API spend
/// against the cost limit (T-073): the same cap as a job, counted over `cap_ids`, every
/// session of the conversation. Plan, quota and local usage cost nothing, so only API-key
/// replies are checked. Fails closed like `record_job_usage`.
pub fn record_chat_usage(
    usage: &UsageState,
    max_cost_usd: Option<f64>,
    chat_id: &str,
    cap_ids: &[String],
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
    chat_limit_status(usage, max, cap_ids, delta.pending_usd)
}

/// Where a chat stands against the cost limit over `cap_ids`, counting `pending_usd` not yet
/// recorded.
pub fn chat_limit_status(
    usage: &UsageState,
    max_cost_usd: f64,
    cap_ids: &[String],
    pending_usd: f64,
) -> LimitStatus {
    if cap_ids.iter().all(|id| id.is_empty()) {
        return LimitStatus::Ok;
    }
    match usage.chat_api_cost(cap_ids) {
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
#[tauri::command]
pub fn get_usage_summary(
    state: State<'_, UsageState>,
    period: UsagePeriod,
    today_start_ms: Option<u64>,
) -> Result<UsageSummary, String> {
    state.summarize_local(period, today_start_ms)
}

/// Returns input and output tokens per 15-minute bucket for the period, split by `by`
/// (T-042, T-157). For `UsageGroupBy::Chat`, resolves chat, thread, subagent and job titles
/// from managed state after the ledger lock has been dropped.
#[tauri::command]
pub fn get_usage_series(
    app: tauri::AppHandle,
    state: State<'_, UsageState>,
    period: UsagePeriod,
    today_start_ms: Option<u64>,
    by: UsageGroupBy,
) -> Result<UsageSeries, String> {
    let series = state.series(period, today_start_ms, by)?;
    if by == UsageGroupBy::Chat && !series.groups.is_empty() {
        return Ok(collect_chat_names(&app).apply(series));
    }
    Ok(series)
}

/// Gathers chat titles, multi-segment threads, job titles and subagent parent links from Tauri
/// managed state without holding the usage ledger lock. Called by `get_usage_series` for
/// `UsageGroupBy::Chat`; missing managed states leave their maps empty.
fn collect_chat_names(app: &tauri::AppHandle) -> names::ChatNames {
    let mut out = names::ChatNames::default();
    if let Some(chats) = app.try_state::<crate::chats::ChatsState>() {
        let index = chats.list();
        for folder in index.folders {
            for tool_group in folder.tools {
                for chat in tool_group.chats {
                    if !chat.title.trim().is_empty() {
                        out.titles.insert(chat.id, chat.title);
                    }
                }
            }
        }
        for chat in index.loose {
            if !chat.title.trim().is_empty() {
                out.titles.insert(chat.id, chat.title);
            }
        }
        for chat in chats.list_archived().chats {
            if !chat.title.trim().is_empty() {
                out.titles.entry(chat.id).or_insert(chat.title);
            }
        }
        // Only multi-segment threads collapse into one conversation; a single-segment thread
        // keeps its live chat title so later renames still show.
        for thread in chats.threads.all() {
            if thread.segments.len() >= 2 {
                let title = chats.thread_title(&thread);
                for seg in thread.segments {
                    if !seg.chat_id.is_empty() {
                        out.conversations
                            .insert(seg.chat_id, (thread.id.clone(), title.clone()));
                    }
                }
            }
        }
    }
    if let Some(orchestrator) = app.try_state::<crate::orchestrator::OrchestratorState>() {
        for job in orchestrator.list_jobs() {
            if !job.title.trim().is_empty() {
                out.jobs.insert(job.id, job.title);
            }
        }
    }
    if let Some(subs) = app.try_state::<crate::subagents::Subagents>() {
        out.parents = subs.chat_parents();
    }
    out
}

/// Reads remaining 5-hour and weekly quotas for installed plan/quota providers. `refresh` names
/// the providers to ask afresh ("antigravity", "codex"); the rest are the last readings (T-124).
#[tauri::command]
pub fn get_provider_quotas(
    state: State<'_, UsageState>,
    refresh: Option<Vec<String>>,
) -> Vec<ProviderQuota> {
    read_provider_quotas(&state.roots, &refresh.unwrap_or_default())
}

/// Runs a tiny Claude Code request for a fresh 5-hour and weekly reading (Usage tab "Check
/// now"). Spends a few plan tokens; see `quota::check_claude_quota`.
#[tauri::command]
pub fn check_claude_quota(state: State<'_, UsageState>) -> ProviderQuota {
    quota::check_claude_quota(&state.roots.home)
}

/// True when SQLite reports the file itself is damaged (not a lock or access problem).
fn is_corrupt(err: &str) -> bool {
    let e = err.to_ascii_lowercase();
    e.contains("not a database") || e.contains("malformed") || e.contains("corrupt")
}
