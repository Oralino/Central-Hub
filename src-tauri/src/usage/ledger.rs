//! SQLite usage ledger (`<app data>/usage.db`) recording per-job, per-agent, and
//! per-chat usage events (T-015).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};

use super::model::{
    AgentUsageTotals, BillingBreakdown, BillingKind, ChatUsageEvent, JobUsageTotals,
    ProviderUsageSummary, TokenTotals, UsageEntry, UsageGroup, UsageGroupBy, UsagePeriod,
    UsagePoint, UsageSeries, UsageSummary,
};

const MS_PER_DAY: u64 = 86_400_000;

/// Current Unix epoch time in milliseconds.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Persistent SQLite store for usage events.
pub struct UsageLedger {
    conn: Connection,
}

impl UsageLedger {
    /// Opens (or creates) the usage database at `path`.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| format!("create usage dir: {e}"))?;
        }
        let conn = Connection::open(path).map_err(|e| format!("open usage db: {e}"))?;
        conn.busy_timeout(Duration::from_secs(2))
            .map_err(|e| format!("set busy_timeout: {e}"))?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        let ledger = Self { conn };
        ledger.init_schema()?;
        Ok(ledger)
    }

    /// In-memory database for unit tests.
    pub fn open_in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| format!("open memory db: {e}"))?;
        let ledger = Self { conn };
        ledger.init_schema()?;
        Ok(ledger)
    }

    fn init_schema(&self) -> Result<(), String> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS usage_events (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    timestamp_ms INTEGER NOT NULL,
                    provider TEXT NOT NULL,
                    model TEXT NOT NULL,
                    billing_kind TEXT NOT NULL,
                    job_id TEXT,
                    agent_id TEXT,
                    chat_id TEXT,
                    input_tokens INTEGER NOT NULL,
                    output_tokens INTEGER NOT NULL,
                    cache_read_tokens INTEGER NOT NULL,
                    cost_usd REAL
                );
                CREATE INDEX IF NOT EXISTS idx_usage_ts ON usage_events(timestamp_ms);
                CREATE INDEX IF NOT EXISTS idx_usage_job ON usage_events(job_id);
                CREATE INDEX IF NOT EXISTS idx_usage_chat ON usage_events(chat_id);
                CREATE TABLE IF NOT EXISTS session_costs (
                    session_id TEXT PRIMARY KEY,
                    total_usd REAL NOT NULL
                );",
            )
            .map_err(|e| format!("init usage schema: {e}"))
    }

    /// Inserts one usage event and returns its row id.
    /// Non-`ApiBilled` events never store a USD cost. A negative, NaN or infinite cost is
    /// refused (it would corrupt every total and let a cost limit pass); token counts above
    /// what SQLite can hold are clamped instead of wrapping negative.
    pub fn record(&self, entry: &UsageEntry) -> Result<i64, String> {
        let cost = if entry.billing == BillingKind::ApiBilled {
            entry.cost_usd
        } else {
            None
        };
        if let Some(c) = cost
            && (!c.is_finite() || c < 0.0)
        {
            return Err(format!("refusing invalid usage cost {c}"));
        }
        let int = |n: u64| i64::try_from(n).unwrap_or(i64::MAX);
        self.conn
            .execute(
                "INSERT INTO usage_events (
                    timestamp_ms, provider, model, billing_kind,
                    job_id, agent_id, chat_id,
                    input_tokens, output_tokens, cache_read_tokens, cost_usd
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    int(entry.timestamp_ms),
                    entry.provider,
                    entry.model,
                    entry.billing.as_str(),
                    entry.job_id,
                    entry.agent_id,
                    entry.chat_id,
                    int(entry.input_tokens),
                    int(entry.output_tokens),
                    int(entry.cache_read_tokens),
                    cost,
                ],
            )
            .map_err(|e| format!("record usage: {e}"))?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Summarizes usage for the given period ending at `now_ms`.
    pub fn summarize(&self, period: UsagePeriod, now_ms: u64) -> Result<UsageSummary, String> {
        self.summarize_since(period, period_start_ms(period, now_ms, None))
    }

    /// Summarizes usage recorded at or after `since_ms`, labelled with `period`.
    pub fn summarize_since(
        &self,
        period: UsagePeriod,
        since_ms: u64,
    ) -> Result<UsageSummary, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT provider, billing_kind,
                        SUM(input_tokens), SUM(output_tokens), SUM(cache_read_tokens),
                        SUM(CASE WHEN billing_kind = 'apiBilled' THEN COALESCE(cost_usd, 0.0) ELSE 0.0 END)
                 FROM usage_events
                 WHERE timestamp_ms >= ?1
                 GROUP BY provider, billing_kind",
            )
            .map_err(|e| format!("prepare summary: {e}"))?;

        let rows = stmt
            .query_map(params![since_ms as i64], |r| {
                let provider: String = r.get(0)?;
                let billing_str: String = r.get(1)?;
                let input: i64 = r.get(2)?;
                let output: i64 = r.get(3)?;
                let cache_read: i64 = r.get(4)?;
                let cost: f64 = r.get(5)?;
                Ok((
                    provider,
                    billing_str,
                    input.max(0) as u64,
                    output.max(0) as u64,
                    cache_read.max(0) as u64,
                    cost,
                ))
            })
            .map_err(|e| format!("query summary: {e}"))?;

        let mut tokens = TokenTotals::default();
        let mut by_billing = BillingBreakdown::default();
        let mut by_provider = Vec::new();

        for row in rows {
            let (provider, billing_str, input, output, cache_read, cost) =
                row.map_err(|e| format!("read summary row: {e}"))?;
            let Some(billing) = BillingKind::from_db(&billing_str) else {
                continue;
            };
            tokens.add(input, output, cache_read);
            add_to_breakdown(&mut by_billing, billing, input, output, cache_read, cost);
            by_provider.push(ProviderUsageSummary {
                provider,
                billing,
                input_tokens: input,
                output_tokens: output,
                cache_read_tokens: cache_read,
                total_tokens: input + output,
                cost_usd: (billing == BillingKind::ApiBilled).then_some(cost),
            });
        }

        by_provider.sort_by(|a, b| {
            b.total_tokens
                .cmp(&a.total_tokens)
                .then_with(|| a.provider.cmp(&b.provider))
        });

        Ok(UsageSummary {
            period,
            tokens,
            api_cost_usd: by_billing.api_billed.cost_usd,
            by_billing,
            by_provider,
            warning: None,
        })
    }

    /// USD spent by one chat (`ApiBilled` rows tagged with its id), for its cost limit (T-073).
    pub fn chat_api_cost(&self, chat_id: &str) -> Result<f64, String> {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM(cost_usd), 0.0) FROM usage_events
                 WHERE chat_id = ?1 AND billing_kind = 'apiBilled'",
                params![chat_id],
                |r| r.get::<_, f64>(0),
            )
            .map_err(|e| format!("read chat cost: {e}"))
    }

    /// The last cost total a tool reported for `session_id` (Claude Code's resumed-session
    /// figure), so the next run on that session records only what it adds (T-073).
    pub fn session_cost(&self, session_id: &str) -> Result<Option<f64>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT total_usd FROM session_costs WHERE session_id = ?1")
            .map_err(|e| format!("prepare session cost: {e}"))?;
        let mut rows = stmt
            .query(params![session_id])
            .map_err(|e| format!("read session cost: {e}"))?;
        match rows.next().map_err(|e| format!("read session cost: {e}"))? {
            Some(r) => r.get(0).map(Some).map_err(|e| e.to_string()),
            None => Ok(None),
        }
    }

    pub fn set_session_cost(&self, session_id: &str, total_usd: f64) -> Result<(), String> {
        if !total_usd.is_finite() || total_usd < 0.0 {
            return Err(format!("refusing invalid session cost {total_usd}"));
        }
        self.conn
            .execute(
                "INSERT INTO session_costs (session_id, total_usd) VALUES (?1, ?2)
                 ON CONFLICT(session_id) DO UPDATE SET total_usd = excluded.total_usd",
                params![session_id, total_usd],
            )
            .map(|_| ())
            .map_err(|e| format!("save session cost: {e}"))
    }

    /// Returns aggregated token and API-cost totals for a single job.
    /// Every usage event recorded for one chat, oldest first (T-072): time, provider, model,
    /// tokens and the cost of API-billed events. Hub chats record theirs with the chat id.
    pub fn chat_events(&self, chat_id: &str) -> Result<Vec<ChatUsageEvent>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT timestamp_ms, provider, model, billing_kind,
                        input_tokens, output_tokens, cache_read_tokens,
                        CASE WHEN billing_kind = 'apiBilled' THEN cost_usd ELSE NULL END
                 FROM usage_events
                 WHERE chat_id = ?1
                 ORDER BY timestamp_ms, id",
            )
            .map_err(|e| format!("prepare chat usage: {e}"))?;
        let rows = stmt
            .query_map(params![chat_id], |r| {
                let n = |v: i64| v.max(0) as u64;
                Ok(ChatUsageEvent {
                    timestamp_ms: n(r.get(0)?),
                    provider: r.get(1)?,
                    model: r.get(2)?,
                    api_billed: r.get::<_, String>(3)? == BillingKind::ApiBilled.as_str(),
                    input_tokens: n(r.get(4)?),
                    output_tokens: n(r.get(5)?),
                    cache_read_tokens: n(r.get(6)?),
                    cost_usd: r.get(7)?,
                })
            })
            .map_err(|e| format!("query chat usage: {e}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("read chat usage: {e}"))
    }

    pub fn job_totals(&self, job_id: &str) -> Result<JobUsageTotals, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT COALESCE(agent_id, ''), provider, billing_kind,
                        input_tokens, output_tokens, cache_read_tokens,
                        CASE WHEN billing_kind = 'apiBilled' THEN COALESCE(cost_usd, 0.0) ELSE 0.0 END
                 FROM usage_events
                 WHERE job_id = ?1",
            )
            .map_err(|e| format!("prepare job totals: {e}"))?;

        let rows = stmt
            .query_map(params![job_id], |r| {
                let agent_id: String = r.get(0)?;
                let provider: String = r.get(1)?;
                let billing_str: String = r.get(2)?;
                let input: i64 = r.get(3)?;
                let output: i64 = r.get(4)?;
                let cache_read: i64 = r.get(5)?;
                let cost: f64 = r.get(6)?;
                Ok((
                    agent_id,
                    provider,
                    billing_str,
                    input.max(0) as u64,
                    output.max(0) as u64,
                    cache_read.max(0) as u64,
                    cost,
                ))
            })
            .map_err(|e| format!("query job totals: {e}"))?;

        let mut tokens = TokenTotals::default();
        let mut by_billing = BillingBreakdown::default();
        let mut agents: BTreeMap<(String, String, &'static str), (BillingKind, TokenTotals, f64)> =
            BTreeMap::new();

        for row in rows {
            let (agent_id, provider, billing_str, input, output, cache_read, cost) =
                row.map_err(|e| format!("read job row: {e}"))?;
            let Some(billing) = BillingKind::from_db(&billing_str) else {
                continue;
            };
            tokens.add(input, output, cache_read);
            add_to_breakdown(&mut by_billing, billing, input, output, cache_read, cost);

            let key = (agent_id, provider, billing.as_str());
            let entry = agents
                .entry(key)
                .or_insert_with(|| (billing, TokenTotals::default(), 0.0));
            entry.1.add(input, output, cache_read);
            if billing == BillingKind::ApiBilled {
                entry.2 += cost;
            }
        }

        let by_agent = agents
            .into_iter()
            .map(
                |((agent_id, provider, _), (billing, agent_tokens, cost))| AgentUsageTotals {
                    agent_id,
                    provider,
                    billing,
                    tokens: agent_tokens,
                    cost_usd: (billing == BillingKind::ApiBilled).then_some(cost),
                },
            )
            .collect();

        Ok(JobUsageTotals {
            job_id: job_id.to_string(),
            tokens,
            api_cost_usd: by_billing.api_billed.cost_usd,
            by_billing,
            by_agent,
        })
    }

    /// Returns token totals for one chat.
    pub fn chat_totals(&self, chat_id: &str) -> Result<TokenTotals, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT COALESCE(SUM(input_tokens), 0),
                        COALESCE(SUM(output_tokens), 0),
                        COALESCE(SUM(cache_read_tokens), 0)
                 FROM usage_events
                 WHERE chat_id = ?1",
            )
            .map_err(|e| format!("prepare chat totals: {e}"))?;

        stmt.query_row(params![chat_id], |r| {
            let input: i64 = r.get(0)?;
            let output: i64 = r.get(1)?;
            let cache_read: i64 = r.get(2)?;
            let mut totals = TokenTotals::default();
            totals.add(
                input.max(0) as u64,
                output.max(0) as u64,
                cache_read.max(0) as u64,
            );
            Ok(totals)
        })
        .map_err(|e| format!("query chat totals: {e}"))
    }

    /// Token totals per time bucket since `since_ms`, split by `by` and ordered oldest first,
    /// for the Usage charts (T-042, T-157). Called by `UsageState::series`; buckets start at
    /// multiples of `bucket_ms` since the epoch and group keys come only from fixed SQL clauses.
    pub fn series(
        &self,
        since_ms: u64,
        bucket_ms: u64,
        by: UsageGroupBy,
    ) -> Result<UsageSeries, String> {
        let bucket = i64::try_from(bucket_ms.max(1)).unwrap_or(i64::MAX);
        let since = i64::try_from(since_ms).unwrap_or(i64::MAX);
        let key_expr = match by {
            UsageGroupBy::Provider => "''",
            UsageGroupBy::Model => "model",
            UsageGroupBy::Chat => {
                "CASE WHEN job_id IS NOT NULL THEN 'job:' || job_id \
                 WHEN chat_id IS NOT NULL THEN chat_id \
                 ELSE '' END"
            }
        };
        let sql = format!(
            "SELECT (timestamp_ms / ?2) * ?2 AS bucket,
                    provider,
                    billing_kind,
                    {key_expr} AS group_key,
                    SUM(input_tokens),
                    SUM(output_tokens),
                    SUM(CASE WHEN billing_kind = 'apiBilled' THEN COALESCE(cost_usd, 0.0) ELSE 0.0 END)
             FROM usage_events
             WHERE timestamp_ms >= ?1
             GROUP BY bucket, provider, billing_kind, group_key
             ORDER BY bucket, provider, billing_kind, group_key"
        );
        let mut stmt = self
            .conn
            .prepare(&sql)
            .map_err(|e| format!("prepare usage series: {e}"))?;
        let rows = stmt
            .query_map(params![since, bucket], |r| {
                let start: i64 = r.get(0)?;
                let provider: String = r.get(1)?;
                let billing_str: String = r.get(2)?;
                let key: String = r.get(3)?;
                let input: i64 = r.get(4)?;
                let output: i64 = r.get(5)?;
                let cost: f64 = r.get(6)?;
                Ok((
                    start.max(0) as u64,
                    provider,
                    billing_str,
                    key,
                    input.max(0) as u64,
                    output.max(0) as u64,
                    if cost.is_finite() { cost.max(0.0) } else { 0.0 },
                ))
            })
            .map_err(|e| format!("query usage series: {e}"))?;

        let mut groups: Vec<UsageGroup> = Vec::new();
        let mut group_index: HashMap<(String, BillingKind, String), usize> = HashMap::new();
        let mut points: Vec<UsagePoint> = Vec::new();
        let mut point_index: HashMap<(u64, usize), usize> = HashMap::new();

        for row in rows {
            let (start_ms, provider, billing_str, key, input, output, cost) =
                row.map_err(|e| format!("read usage series row: {e}"))?;
            let Some(billing) = BillingKind::from_db(&billing_str) else {
                continue;
            };
            let lookup = (provider.clone(), billing, key.clone());
            let group = match group_index.get(&lookup) {
                Some(&idx) => {
                    if billing == BillingKind::ApiBilled {
                        *groups[idx].cost_usd.get_or_insert(0.0) += cost;
                    }
                    idx
                }
                None => {
                    let idx = groups.len();
                    groups.push(UsageGroup {
                        provider,
                        billing,
                        key,
                        title: None,
                        cost_usd: (billing == BillingKind::ApiBilled).then_some(cost),
                    });
                    group_index.insert(lookup, idx);
                    idx
                }
            };
            if let Some(&p_idx) = point_index.get(&(start_ms, group)) {
                points[p_idx].input_tokens = points[p_idx].input_tokens.saturating_add(input);
                points[p_idx].output_tokens = points[p_idx].output_tokens.saturating_add(output);
            } else {
                let p_idx = points.len();
                point_index.insert((start_ms, group), p_idx);
                points.push(UsagePoint {
                    start_ms,
                    group,
                    input_tokens: input,
                    output_tokens: output,
                });
            }
        }

        Ok(UsageSeries { groups, points })
    }
}

/// Where a period starts. "Today" starts at the owner's local midnight when the UI sends it
/// (`local_day_start_ms`, at most a day old), else at UTC midnight.
pub fn period_start_ms(period: UsagePeriod, now_ms: u64, local_day_start_ms: Option<u64>) -> u64 {
    match period {
        UsagePeriod::Today => match local_day_start_ms {
            Some(start) if start <= now_ms && now_ms - start < MS_PER_DAY => start,
            _ => now_ms - (now_ms % MS_PER_DAY),
        },
        UsagePeriod::Week => now_ms.saturating_sub(7 * MS_PER_DAY),
        UsagePeriod::Month => now_ms.saturating_sub(30 * MS_PER_DAY),
        UsagePeriod::All => 0,
    }
}

fn add_to_breakdown(
    by_billing: &mut BillingBreakdown,
    billing: BillingKind,
    input: u64,
    output: u64,
    cache_read: u64,
    cost: f64,
) {
    match billing {
        BillingKind::Plan => by_billing.plan.add(input, output, cache_read),
        BillingKind::Quota => by_billing.quota.add(input, output, cache_read),
        BillingKind::Local => by_billing.local.add(input, output, cache_read),
        BillingKind::ApiBilled => {
            by_billing.api_billed.tokens.add(input, output, cache_read);
            by_billing.api_billed.cost_usd += cost;
        }
    }
}
