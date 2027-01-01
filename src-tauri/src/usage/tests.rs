use tempfile::tempdir;

use crate::extensions::roots::Roots;
use crate::providers::Usage;

use super::ledger::{UsageLedger, period_start_ms};
use super::limits::check_limits;
use super::model::{
    BillingKind, JobUsageTotals, LimitConfig, LimitStatus, ProviderQuota, QuotaPool, QuotaStatus,
    TokenTotals, UsageEntry, UsageGroup, UsageGroupBy, UsagePeriod, UsagePoint, UsageSeries,
};
use super::names::ChatNames;
use super::quota::{
    agy_reset_passed, agy_stale, parse_agy_usage, parse_grok_usage, read_agy_quota,
    read_provider_quotas,
};

const DAY_MS: u64 = 86_400_000;

#[test]
fn ledger_keeps_plan_and_api_cost_strictly_apart() {
    let ledger = UsageLedger::open_in_memory().expect("in-memory ledger");
    let now = 1_700_000_000_000; // aligned-ish test timestamp

    // Plan event: even if a caller passes a bogus cost_usd, ledger must never store or sum it.
    let plan_entry = UsageEntry::from_provider_usage(
        now,
        "claude_code",
        "opus",
        BillingKind::Plan,
        Usage {
            input_tokens: 1_200,
            output_tokens: 300,
            cache_read_tokens: 500,
            cache_write_tokens: 0,
        },
        Some(99.99),
    )
    .with_job("job-1")
    .with_agent("orchestrator");
    ledger.record(&plan_entry).unwrap();

    // Quota event (Antigravity)
    let quota_entry = UsageEntry::from_provider_usage(
        now,
        "antigravity",
        "gemini-4-neon-high",
        BillingKind::Quota,
        Usage {
            input_tokens: 23_000,
            output_tokens: 1_000,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        None,
    )
    .with_job("job-1")
    .with_agent("worker-1");
    ledger.record(&quota_entry).unwrap();

    // Local event (Ollama)
    let local_entry = UsageEntry::from_provider_usage(
        now,
        "ollama",
        "qwen38-27b-64k",
        BillingKind::Local,
        Usage {
            input_tokens: 4_000,
            output_tokens: 500,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        None,
    )
    .with_job("job-1")
    .with_agent("worker-2");
    ledger.record(&local_entry).unwrap();

    // API-billed event (Anthropic API)
    let api_entry = UsageEntry::from_provider_usage(
        now,
        "anthropic_api",
        "claude-opus-4-6",
        BillingKind::ApiBilled,
        Usage {
            input_tokens: 2_000,
            output_tokens: 800,
            cache_read_tokens: 100,
            cache_write_tokens: 0,
        },
        Some(0.042),
    )
    .with_job("job-1")
    .with_agent("worker-3");
    ledger.record(&api_entry).unwrap();

    let summary = ledger.summarize(UsagePeriod::All, now).unwrap();
    assert_eq!(summary.tokens.input_tokens, 30_200);
    assert_eq!(summary.tokens.output_tokens, 2_600);
    assert_eq!(summary.tokens.cache_read_tokens, 600);
    assert_eq!(summary.tokens.total_tokens, 32_800);

    // Only the ApiBilled cost is counted.
    assert!((summary.api_cost_usd - 0.042).abs() < 1e-9);
    assert!((summary.by_billing.api_billed.cost_usd - 0.042).abs() < 1e-9);
    assert_eq!(summary.by_billing.plan.total_tokens, 1_500);
    assert_eq!(summary.by_billing.quota.total_tokens, 24_000);
    assert_eq!(summary.by_billing.local.total_tokens, 4_500);
    assert_eq!(summary.by_billing.api_billed.tokens.total_tokens, 2_800);

    // Provider rows: non-ApiBilled rows have cost_usd = None.
    let claude_row = summary
        .by_provider
        .iter()
        .find(|p| p.provider == "claude_code")
        .unwrap();
    assert_eq!(claude_row.cost_usd, None);
    let api_row = summary
        .by_provider
        .iter()
        .find(|p| p.provider == "anthropic_api")
        .unwrap();
    assert!((api_row.cost_usd.unwrap() - 0.042).abs() < 1e-9);

    // Job totals match ProviderEvent::Usage counts.
    let job = ledger.job_totals("job-1").unwrap();
    assert_eq!(job.tokens.total_tokens, 32_800);
    assert!((job.api_cost_usd - 0.042).abs() < 1e-9);
    assert_eq!(job.by_agent.len(), 4);
}

#[test]
fn period_filtering_today_week_month_all() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("usage.db");
    let ledger = UsageLedger::open(&db_path).unwrap();

    // Pick an exact UTC midnight + 12 hours as `now`.
    let midnight = 20_000 * DAY_MS;
    let now = midnight + 12 * 3_600_000;

    let record_at = |ts: u64, tokens: u64, cost: f64| {
        ledger
            .record(&UsageEntry::from_provider_usage(
                ts,
                "openai",
                "gpt-5",
                BillingKind::ApiBilled,
                Usage {
                    input_tokens: tokens,
                    output_tokens: 0,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                },
                Some(cost),
            ))
            .unwrap();
    };

    record_at(now - 60_000, 100, 0.10); // Today
    record_at(now - 3 * DAY_MS, 200, 0.20); // This week (not today)
    record_at(now - 15 * DAY_MS, 300, 0.30); // This month (not this week)
    record_at(now - 45 * DAY_MS, 400, 0.40); // Older (All only)

    let today = ledger.summarize(UsagePeriod::Today, now).unwrap();
    assert_eq!(today.tokens.total_tokens, 100);
    assert!((today.api_cost_usd - 0.10).abs() < 1e-9);

    let week = ledger.summarize(UsagePeriod::Week, now).unwrap();
    assert_eq!(week.tokens.total_tokens, 300);
    assert!((week.api_cost_usd - 0.30).abs() < 1e-9);

    let month = ledger.summarize(UsagePeriod::Month, now).unwrap();
    assert_eq!(month.tokens.total_tokens, 600);
    assert!((month.api_cost_usd - 0.60).abs() < 1e-9);

    let all = ledger.summarize(UsagePeriod::All, now).unwrap();
    assert_eq!(all.tokens.total_tokens, 1_000);
    assert!((all.api_cost_usd - 1.00).abs() < 1e-9);
}

#[test]
fn chat_totals_aggregate_per_chat() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    let e1 = UsageEntry::from_provider_usage(
        1000,
        "claude_code",
        "sonnet",
        BillingKind::Plan,
        Usage {
            input_tokens: 500,
            output_tokens: 150,
            cache_read_tokens: 200,
            cache_write_tokens: 0,
        },
        None,
    )
    .with_chat("chat-abc");
    let e2 = UsageEntry::from_provider_usage(
        2000,
        "claude_code",
        "sonnet",
        BillingKind::Plan,
        Usage {
            input_tokens: 300,
            output_tokens: 50,
            cache_read_tokens: 100,
            cache_write_tokens: 0,
        },
        None,
    )
    .with_chat("chat-abc");
    let other = UsageEntry::from_provider_usage(
        2000,
        "claude_code",
        "sonnet",
        BillingKind::Plan,
        Usage {
            input_tokens: 999,
            output_tokens: 999,
            cache_read_tokens: 0,
            cache_write_tokens: 0,
        },
        None,
    )
    .with_chat("chat-other");

    ledger.record(&e1).unwrap();
    ledger.record(&e2).unwrap();
    ledger.record(&other).unwrap();

    let totals = ledger.chat_totals("chat-abc").unwrap();
    assert_eq!(totals.input_tokens, 800);
    assert_eq!(totals.output_tokens, 200);
    assert_eq!(totals.cache_read_tokens, 300);
    assert_eq!(totals.total_tokens, 1_000);
}

#[test]
fn parse_agy_usage_sectioned_text() {
    let fixture = "\
Gemini
  5-hour: 92% remaining (resets in 3h 12m)
  Weekly: 78% remaining (resets Dec 15)
Claude / GPT
  5-hour: 100% remaining
  Weekly: 64.5% remaining
";
    let quota = parse_agy_usage(fixture, None);
    assert_eq!(quota.status, QuotaStatus::Available);
    assert_eq!(quota.pools.len(), 2);

    assert_eq!(quota.pools[0].name, "Gemini");
    assert_eq!(quota.pools[0].five_hour_remaining_pct, Some(92.0));
    assert_eq!(quota.pools[0].weekly_remaining_pct, Some(78.0));
    assert_eq!(
        quota.pools[0].five_hour_resets.as_deref(),
        Some("resets in 3h 12m")
    );

    assert_eq!(quota.pools[1].name, "Claude / GPT");
    assert_eq!(quota.pools[1].five_hour_remaining_pct, Some(100.0));
    assert_eq!(quota.pools[1].weekly_remaining_pct, Some(64.5));
}

#[test]
fn parse_agy_usage_table_and_used_percentages() {
    let fixture = "\
Pool          5-hour    Weekly
Gemini        90%       75%
Claude/GPT    15% used  40% used
";
    let quota = parse_agy_usage(fixture, None);
    assert_eq!(quota.status, QuotaStatus::Available);
    assert_eq!(quota.pools.len(), 2);
    assert_eq!(quota.pools[0].five_hour_remaining_pct, Some(90.0));
    assert_eq!(quota.pools[0].weekly_remaining_pct, Some(75.0));
    assert_eq!(quota.pools[1].five_hour_remaining_pct, Some(85.0));
    assert_eq!(quota.pools[1].weekly_remaining_pct, Some(60.0));
}

#[test]
fn parse_agy_usage_json_output() {
    let fixture = r#"{
        "gemini": { "fiveHourRemaining": 88.0, "weeklyRemaining": 71.0 },
        "claudeGpt": { "fiveHourUsed": 20.0, "weeklyUsed": 35.0 }
    }"#;
    let quota = parse_agy_usage(fixture, None);
    assert_eq!(quota.status, QuotaStatus::Available);
    assert_eq!(quota.pools[0].five_hour_remaining_pct, Some(88.0));
    assert_eq!(quota.pools[0].weekly_remaining_pct, Some(71.0));
    assert_eq!(quota.pools[1].five_hour_remaining_pct, Some(80.0));
    assert_eq!(quota.pools[1].weekly_remaining_pct, Some(65.0));
}

#[test]
fn parse_agy_usage_handles_not_signed_in_and_missing_cli() {
    let signed_out = parse_agy_usage("Not signed in. Run `agy login` first.", Some("exit code 1"));
    assert_eq!(signed_out.status, QuotaStatus::NotSignedIn);
    assert!(signed_out.pools.is_empty());

    let dir = tempdir().unwrap();
    let roots = Roots::new(dir.path().to_path_buf());
    let agy = read_agy_quota(&roots.agy_exe(), &roots.home);
    assert_eq!(agy.status, QuotaStatus::NotInstalled);

    let all = read_provider_quotas(&roots, &[]);
    assert_eq!(all.len(), 4);
    assert_eq!(all[0].provider, "antigravity");
    assert_eq!(all[0].status, QuotaStatus::NotInstalled);
    assert_eq!(all[1].provider, "claude_code");
    assert_eq!(all[2].provider, "codex");
    assert_eq!(all[3].provider, "grok");
    assert_eq!(all[3].status, QuotaStatus::NotInstalled);
}

#[test]
fn limit_guard_defaults_to_no_limits_and_checks_thresholds() {
    let default_cfg = LimitConfig::default();
    assert_eq!(default_cfg.max_tokens, None);
    assert_eq!(default_cfg.max_cost_usd, None);

    let mut usage = JobUsageTotals {
        job_id: "job-1".into(),
        tokens: TokenTotals {
            input_tokens: 800,
            output_tokens: 0,
            cache_read_tokens: 0,
            total_tokens: 800,
        },
        api_cost_usd: 0.85,
        ..Default::default()
    };

    // Default config: never triggers even with high usage.
    assert_eq!(check_limits(&usage, &default_cfg), LimitStatus::Ok);

    // 80% token threshold -> NearLimit
    let token_cfg = LimitConfig {
        max_tokens: Some(1_000),
        max_cost_usd: None,
    };
    assert!(matches!(
        check_limits(&usage, &token_cfg),
        LimitStatus::NearLimit { percent_used, .. } if (percent_used - 80.0).abs() < 1e-6
    ));

    // 79% -> Ok
    usage.tokens.total_tokens = 790;
    assert_eq!(check_limits(&usage, &token_cfg), LimitStatus::Ok);

    // 100% -> Exceeded
    usage.tokens.total_tokens = 1_000;
    assert!(matches!(
        check_limits(&usage, &token_cfg),
        LimitStatus::Exceeded { .. }
    ));

    // Cost limit takes precedence if exceeded while tokens are only near limit
    usage.tokens.total_tokens = 850;
    let both_cfg = LimitConfig {
        max_tokens: Some(1_000),
        max_cost_usd: Some(0.80),
    };
    assert!(matches!(
        check_limits(&usage, &both_cfg),
        LimitStatus::Exceeded { .. }
    ));
}

#[test]
fn corrupt_usage_db_is_moved_aside_and_the_app_still_starts() {
    let dir = tempdir().unwrap();
    std::fs::write(
        dir.path().join("usage.db"),
        b"this is not a sqlite file at all, just junk bytes padding padding",
    )
    .unwrap();
    let state = super::UsageState::new(
        Roots::new(dir.path().to_path_buf()),
        dir.path().to_path_buf(),
    );
    assert!(state.summarize(UsagePeriod::All).is_ok());
    let moved = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .any(|e| e.file_name().to_string_lossy().starts_with("usage.db.bad-"));
    assert!(moved, "the damaged file is kept for inspection");
}

#[test]
fn job_usage_is_recorded_with_cost_only_for_api_workers_and_limits_stop_it() {
    let dir = tempdir().unwrap();
    let state = super::UsageState::new(
        Roots::new(dir.path().to_path_buf()),
        dir.path().to_path_buf(),
    );
    let delta = Usage {
        input_tokens: 1_000_000,
        ..Usage::default()
    };
    // One step of a run on `provider`, as its meter reports it.
    let report = |provider: &str| {
        let mut meter = super::RunMeter::new(
            provider,
            "claude-opus-5-5",
            super::pricing::billing_for(provider),
            false,
        );
        meter
            .observe(&crate::providers::ProviderEvent::Usage(delta))
            .unwrap()
    };
    let none = super::LimitConfig {
        max_tokens: None,
        max_cost_usd: None,
    };
    assert!(matches!(
        super::record_job_usage(&state, &none, "job-1", "a", &report("claudeCode"), 0.0),
        LimitStatus::Ok
    ));
    let totals = state.job_totals("job-1").unwrap();
    assert_eq!(
        totals.api_cost_usd, 0.0,
        "plan usage carries no dollar cost"
    );

    let cap = super::LimitConfig {
        max_tokens: None,
        max_cost_usd: Some(3.0),
    };
    let stop = super::record_job_usage(&state, &cap, "job-1", "b", &report("anthropicApi"), 0.0);
    assert!(
        matches!(stop, LimitStatus::Exceeded { .. }),
        "$4 of Opus 5.5 input passes a $3 cap"
    );
    assert!((state.job_totals("job-1").unwrap().api_cost_usd - 4.0).abs() < 1e-9);
}

#[test]
fn invalid_costs_are_refused_and_limits_fail_closed() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    for bad in [f64::NAN, f64::INFINITY, -1.0] {
        let e = UsageEntry::from_provider_usage(
            1,
            "anthropicApi",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            Usage::default(),
            Some(bad),
        );
        assert!(ledger.record(&e).is_err(), "{bad}");
    }
    let mut totals = ledger.job_totals("none").unwrap();
    totals.api_cost_usd = f64::NAN;
    let cfg = LimitConfig {
        max_tokens: None,
        max_cost_usd: Some(5.0),
    };
    assert!(matches!(
        check_limits(&totals, &cfg),
        LimitStatus::Exceeded { .. }
    ));
}

const CLAUDE_LINE: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed","resetsAt":1796979000,"rateLimitType":"five_hour","overageStatus":"rejected","isUsingOverage":false,"unifiedWindows":{"five_hour":{"utilization":0.11,"resetsAt":1796979000,"status":"allowed"},"seven_day":{"utilization":0.42,"resetsAt":1797303600,"status":"allowed"}}},"uuid":"u","session_id":"s"}"#;

fn claude_info(line: &str) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(line).unwrap()["rate_limit_info"].clone()
}

#[test]
fn claude_rate_limit_line_gives_remaining_percentages_and_resets() {
    let pool = super::quota::parse_claude_rate_limit(&claude_info(CLAUDE_LINE)).unwrap();
    assert_eq!(pool.name, "Claude");
    assert_eq!(pool.five_hour_remaining_pct, Some(89.0));
    assert_eq!(pool.weekly_remaining_pct, Some(58.0));
    assert_eq!(
        pool.five_hour_resets.as_deref(),
        Some("2026-12-11T08:50:00Z")
    );
    assert_eq!(pool.weekly_resets.as_deref(), Some("2026-12-15T03:00:00Z"));
}

#[test]
fn claude_rate_limit_empty_info_is_ignored() {
    assert!(super::quota::parse_claude_rate_limit(&serde_json::json!({})).is_none());
    assert!(super::quota::parse_claude_rate_limit(&serde_json::Value::Null).is_none());
    // Must not panic or store anything.
    super::quota::note_claude_rate_limit(&serde_json::json!({}));
}

#[test]
fn claude_rate_limit_one_window_only() {
    let info = serde_json::json!({"unifiedWindows":{"seven_day":{"utilization":0.5,"resetsAt":1797303600}}});
    let pool = super::quota::parse_claude_rate_limit(&info).unwrap();
    assert_eq!(pool.five_hour_remaining_pct, None);
    assert_eq!(pool.five_hour_resets, None);
    assert_eq!(pool.weekly_remaining_pct, Some(50.0));
}

#[test]
fn claude_rate_limit_utilization_is_clamped() {
    let info = serde_json::json!({"unifiedWindows":{
        "five_hour":{"utilization":1.7},"seven_day":{"utilization":-0.3}}});
    let pool = super::quota::parse_claude_rate_limit(&info).unwrap();
    assert_eq!(pool.five_hour_remaining_pct, Some(0.0));
    assert_eq!(pool.weekly_remaining_pct, Some(100.0));
    assert_eq!(pool.five_hour_resets, None);
}

/// Real probe: spends a few plan tokens. Run by hand with `cargo test probe -- --ignored --nocapture`.
#[test]
#[ignore]
fn claude_probe_gets_a_real_reading() {
    let home = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
    let start = std::time::Instant::now();
    let q = super::quota::check_claude_quota(&home);
    println!("probe took {:?}: {q:?}", start.elapsed());
    assert_eq!(q.status, QuotaStatus::Available);
}

/// Real `agy usage` output from agy 1.5.27 (2026-12-11): tab-separated, "Five Hour" spelled
/// out, reset as a bare RFC 3339 column, and one row with no reset.
#[test]
fn parse_agy_usage_tab_rows_with_spelled_out_five_hour() {
    let text = "Gemini Models\tWeekly Limit Remaining\t56%\t2026-12-17T00:15:41Z\n\
Gemini Models\tFive Hour Limit Remaining\t100%\t2026-12-11T10:02:42Z\n\
Claude and GPT models\tWeekly Limit Remaining\t50%\t2026-12-17T07:43:48Z\n\
Claude and GPT models\tFive Hour Limit Remaining\t100%\n";
    let q = parse_agy_usage(text, None);
    assert_eq!(q.status, QuotaStatus::Available);
    let gemini = &q.pools[0];
    assert_eq!(gemini.five_hour_remaining_pct, Some(100.0));
    assert_eq!(gemini.weekly_remaining_pct, Some(56.0));
    assert_eq!(
        gemini.five_hour_resets.as_deref(),
        Some("2026-12-11T10:02:42Z")
    );
    assert_eq!(
        gemini.weekly_resets.as_deref(),
        Some("2026-12-17T00:15:41Z")
    );
    let other = &q.pools[1];
    assert_eq!(other.five_hour_remaining_pct, Some(100.0));
    assert_eq!(other.weekly_remaining_pct, Some(50.0));
    assert_eq!(other.five_hour_resets, None);
}

fn record_tokens(ledger: &UsageLedger, at_ms: u64, input: u64, output: u64) {
    ledger
        .record(&UsageEntry::from_provider_usage(
            at_ms,
            "claude_code",
            "opus",
            BillingKind::Plan,
            Usage {
                input_tokens: input,
                output_tokens: output,
                cache_read_tokens: 7,
                cache_write_tokens: 0,
            },
            None,
        ))
        .unwrap();
}

#[test]
fn series_sums_tokens_per_bucket_oldest_first() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    let quarter = 15 * 60 * 1000;
    let base = 1_700_000_100 * 1000 / quarter * quarter; // a bucket boundary
    record_tokens(&ledger, base + 5 * quarter + 1_000, 30, 3);
    record_tokens(&ledger, base + 1_000, 10, 1);
    record_tokens(&ledger, base + quarter - 1, 20, 2); // same bucket as the one above
    record_tokens(&ledger, base - 1, 999, 999); // before `since`, left out

    let series = ledger
        .series(base, quarter, UsageGroupBy::Provider)
        .unwrap();
    assert_eq!(
        series,
        UsageSeries {
            groups: vec![UsageGroup {
                provider: "claude_code".into(),
                billing: BillingKind::Plan,
                key: String::new(),
                title: None,
                cost_usd: None,
            }],
            points: vec![
                UsagePoint {
                    start_ms: base,
                    group: 0,
                    input_tokens: 30,
                    output_tokens: 3,
                },
                UsagePoint {
                    start_ms: base + 5 * quarter,
                    group: 0,
                    input_tokens: 30,
                    output_tokens: 3,
                },
            ],
        }
    );
    let empty = ledger
        .series(base + 6 * quarter, quarter, UsageGroupBy::Provider)
        .unwrap();
    assert!(empty.groups.is_empty() && empty.points.is_empty());
}

#[test]
fn series_splits_by_provider_and_billing_with_cost_only_on_api_billed() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    let quarter = 15 * 60 * 1000;
    let base = 1_700_000_100 * 1000 / quarter * quarter;
    let usage = |i, o| Usage {
        input_tokens: i,
        output_tokens: o,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    };

    ledger
        .record(&UsageEntry::from_provider_usage(
            base + 100,
            "claudeCode",
            "opus",
            BillingKind::Plan,
            usage(100, 10),
            Some(9.0),
        ))
        .unwrap();
    ledger
        .record(&UsageEntry::from_provider_usage(
            base + 200,
            "claudeCode",
            "opus",
            BillingKind::ApiBilled,
            usage(200, 20),
            Some(0.25),
        ))
        .unwrap();
    ledger
        .record(&UsageEntry::from_provider_usage(
            base + quarter + 100,
            "claudeCode",
            "sonnet",
            BillingKind::ApiBilled,
            usage(300, 30),
            Some(0.75),
        ))
        .unwrap();

    let series = ledger
        .series(base, quarter, UsageGroupBy::Provider)
        .unwrap();
    assert_eq!(series.groups.len(), 2);
    let api_idx = series
        .groups
        .iter()
        .position(|g| g.billing == BillingKind::ApiBilled)
        .unwrap();
    let plan_idx = series
        .groups
        .iter()
        .position(|g| g.billing == BillingKind::Plan)
        .unwrap();
    assert_eq!(series.groups[api_idx].key, "");
    assert_eq!(series.groups[api_idx].title, None);
    assert!((series.groups[api_idx].cost_usd.unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(series.groups[plan_idx].cost_usd, None);
    assert_eq!(series.points.len(), 3);
    assert!(
        series
            .points
            .windows(2)
            .all(|w| w[0].start_ms <= w[1].start_ms)
    );
    let api_tokens: u64 = series
        .points
        .iter()
        .filter(|p| p.group == api_idx)
        .map(|p| p.input_tokens)
        .sum();
    assert_eq!(api_tokens, 500);
}

#[test]
fn series_splits_by_model() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    let quarter = 15 * 60 * 1000;
    let base = 1_700_000_100 * 1000 / quarter * quarter;
    let usage = |i, o| Usage {
        input_tokens: i,
        output_tokens: o,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    };

    ledger
        .record(&UsageEntry::from_provider_usage(
            base + 10,
            "anthropicApi",
            "claude-opus",
            BillingKind::ApiBilled,
            usage(400, 40),
            Some(1.5),
        ))
        .unwrap();
    ledger
        .record(&UsageEntry::from_provider_usage(
            base + 20,
            "anthropicApi",
            "claude-sonnet",
            BillingKind::ApiBilled,
            usage(150, 15),
            Some(0.2),
        ))
        .unwrap();

    let series = ledger.series(base, quarter, UsageGroupBy::Model).unwrap();
    assert_eq!(series.groups.len(), 2);
    let opus = series
        .groups
        .iter()
        .find(|g| g.key == "claude-opus")
        .unwrap();
    let sonnet = series
        .groups
        .iter()
        .find(|g| g.key == "claude-sonnet")
        .unwrap();
    assert!((opus.cost_usd.unwrap() - 1.5).abs() < 1e-9);
    assert!((sonnet.cost_usd.unwrap() - 0.2).abs() < 1e-9);
    assert_eq!(series.points.len(), 2);
}

#[test]
fn series_splits_by_chat_with_job_and_untagged_keys() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    let quarter = 15 * 60 * 1000;
    let base = 1_700_000_100 * 1000 / quarter * quarter;
    let usage = |i, o| Usage {
        input_tokens: i,
        output_tokens: o,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    };

    // job_id wins over chat_id when both are present.
    ledger
        .record(
            &UsageEntry::from_provider_usage(
                base + 10,
                "claudeCode",
                "opus",
                BillingKind::Plan,
                usage(100, 10),
                None,
            )
            .with_job("j-42")
            .with_chat("c-ignored"),
        )
        .unwrap();
    ledger
        .record(
            &UsageEntry::from_provider_usage(
                base + 20,
                "claudeCode",
                "opus",
                BillingKind::Plan,
                usage(200, 20),
                None,
            )
            .with_chat("c-1"),
        )
        .unwrap();
    ledger
        .record(&UsageEntry::from_provider_usage(
            base + 30,
            "claudeCode",
            "opus",
            BillingKind::Plan,
            usage(50, 5),
            None,
        ))
        .unwrap();

    let series = ledger.series(base, quarter, UsageGroupBy::Chat).unwrap();
    let keys: Vec<&str> = series.groups.iter().map(|g| g.key.as_str()).collect();
    assert_eq!(keys, vec!["", "c-1", "job:j-42"]);
    assert!(series.groups.iter().all(|g| g.title.is_none()));
}

#[test]
fn chat_names_rolls_subagents_into_parent_and_resolves_jobs() {
    let mut names = ChatNames::default();
    names.parents.insert("sub-1".into(), "chat-1".into());
    names
        .parents
        .insert("sub-orphan".into(), "root-gone".into());
    names.titles.insert("chat-1".into(), "Main chat".into());
    names.jobs.insert("j-1".into(), "Nightly build".into());

    let raw = UsageSeries {
        groups: vec![
            UsageGroup {
                provider: "anthropicApi".into(),
                billing: BillingKind::ApiBilled,
                key: "chat-1".into(),
                title: None,
                cost_usd: Some(0.5),
            },
            UsageGroup {
                provider: "anthropicApi".into(),
                billing: BillingKind::ApiBilled,
                key: "sub-1".into(),
                title: None,
                cost_usd: Some(0.25),
            },
            UsageGroup {
                provider: "claudeCode".into(),
                billing: BillingKind::Plan,
                key: "sub-orphan".into(),
                title: None,
                cost_usd: None,
            },
            UsageGroup {
                provider: "claudeCode".into(),
                billing: BillingKind::Plan,
                key: "job:j-1".into(),
                title: None,
                cost_usd: None,
            },
            UsageGroup {
                provider: "claudeCode".into(),
                billing: BillingKind::Plan,
                key: "job:j-missing".into(),
                title: None,
                cost_usd: None,
            },
        ],
        points: vec![
            UsagePoint {
                start_ms: 1000,
                group: 0,
                input_tokens: 100,
                output_tokens: 10,
            },
            UsagePoint {
                start_ms: 1000,
                group: 1,
                input_tokens: 40,
                output_tokens: 4,
            },
            UsagePoint {
                start_ms: 2000,
                group: 2,
                input_tokens: 15,
                output_tokens: 2,
            },
        ],
    };

    let out = names.apply(raw);
    assert_eq!(out.groups.len(), 4);
    assert_eq!(out.groups[0].key, "chat-1");
    assert_eq!(out.groups[0].title.as_deref(), Some("Main chat"));
    assert!((out.groups[0].cost_usd.unwrap() - 0.75).abs() < 1e-9);
    // Orphan subagent falls back to its root key with no title.
    assert_eq!(out.groups[1].key, "root-gone");
    assert_eq!(out.groups[1].title, None);
    // Job keeps its "job:<id>" key and gets its title when known.
    assert_eq!(out.groups[2].key, "job:j-1");
    assert_eq!(out.groups[2].title.as_deref(), Some("Nightly build"));
    assert_eq!(out.groups[3].key, "job:j-missing");
    assert_eq!(out.groups[3].title, None);

    assert_eq!(
        out.points,
        vec![
            UsagePoint {
                start_ms: 1000,
                group: 0,
                input_tokens: 140,
                output_tokens: 14,
            },
            UsagePoint {
                start_ms: 2000,
                group: 1,
                input_tokens: 15,
                output_tokens: 2,
            },
        ]
    );
}

#[test]
fn chat_names_merges_thread_segments_sums_points_and_keeps_oldest_first() {
    let mut names = ChatNames::default();
    names
        .conversations
        .insert("seg-a".into(), ("thr-1".into(), "Switched thread".into()));
    names
        .conversations
        .insert("seg-b".into(), ("thr-1".into(), "Switched thread".into()));

    let raw = UsageSeries {
        groups: vec![
            UsageGroup {
                provider: "openaiApi".into(),
                billing: BillingKind::ApiBilled,
                key: "seg-a".into(),
                title: None,
                cost_usd: Some(0.3),
            },
            UsageGroup {
                provider: "openaiApi".into(),
                billing: BillingKind::ApiBilled,
                key: "seg-b".into(),
                title: None,
                cost_usd: Some(0.7),
            },
        ],
        points: vec![
            UsagePoint {
                start_ms: 1000,
                group: 0,
                input_tokens: 50,
                output_tokens: 5,
            },
            UsagePoint {
                start_ms: 2000,
                group: 0,
                input_tokens: 60,
                output_tokens: 6,
            },
            UsagePoint {
                start_ms: 2000,
                group: 1,
                input_tokens: 40,
                output_tokens: 4,
            },
            UsagePoint {
                start_ms: 3000,
                group: 1,
                input_tokens: 80,
                output_tokens: 8,
            },
        ],
    };

    let out = names.apply(raw);
    assert_eq!(out.groups.len(), 1);
    assert_eq!(out.groups[0].key, "thr-1");
    assert_eq!(out.groups[0].title.as_deref(), Some("Switched thread"));
    assert!((out.groups[0].cost_usd.unwrap() - 1.0).abs() < 1e-9);
    assert_eq!(
        out.points,
        vec![
            UsagePoint {
                start_ms: 1000,
                group: 0,
                input_tokens: 50,
                output_tokens: 5,
            },
            UsagePoint {
                start_ms: 2000,
                group: 0,
                input_tokens: 100,
                output_tokens: 10,
            },
            UsagePoint {
                start_ms: 3000,
                group: 0,
                input_tokens: 80,
                output_tokens: 8,
            },
        ]
    );
}

#[test]
fn chat_names_leaves_unknown_chat_untitled_and_breaks_parent_cycles() {
    let mut names = ChatNames::default();
    names.parents.insert("cyc-a".into(), "cyc-b".into());
    names.parents.insert("cyc-b".into(), "cyc-a".into());

    let raw = UsageSeries {
        groups: vec![
            UsageGroup {
                provider: "claudeCode".into(),
                billing: BillingKind::Plan,
                key: "unknown-chat".into(),
                title: None,
                cost_usd: None,
            },
            UsageGroup {
                provider: "claudeCode".into(),
                billing: BillingKind::Plan,
                key: "cyc-a".into(),
                title: None,
                cost_usd: None,
            },
        ],
        points: vec![
            UsagePoint {
                start_ms: 1000,
                group: 0,
                input_tokens: 10,
                output_tokens: 1,
            },
            UsagePoint {
                start_ms: 1000,
                group: 1,
                input_tokens: 20,
                output_tokens: 2,
            },
        ],
    };

    let out = names.apply(raw);
    assert_eq!(out.groups.len(), 2);
    assert_eq!(out.groups[0].key, "unknown-chat");
    assert_eq!(out.groups[0].title, None);
    assert_eq!(out.groups[1].key, "cyc-a");
    assert_eq!(out.groups[1].title, None);
}

#[test]
fn today_starts_at_local_midnight_when_the_ui_sends_it() {
    let now = 20_000 * DAY_MS + 2 * 3_600_000; // 02:00 UTC
    let utc_midnight = 20_000 * DAY_MS;
    let local_midnight = utc_midnight - 19 * 3_600_000; // 19:00 UTC the day before (UTC-5)
    assert_eq!(period_start_ms(UsagePeriod::Today, now, None), utc_midnight);
    assert_eq!(
        period_start_ms(UsagePeriod::Today, now, Some(local_midnight)),
        local_midnight
    );
    // A start in the future or more than a day old is ignored.
    assert_eq!(
        period_start_ms(UsagePeriod::Today, now, Some(now + 1)),
        utc_midnight
    );
    assert_eq!(
        period_start_ms(UsagePeriod::Today, now, Some(now - DAY_MS)),
        utc_midnight
    );
    // Other periods don't depend on it.
    assert_eq!(
        period_start_ms(UsagePeriod::Week, now, Some(local_midnight)),
        now - 7 * DAY_MS
    );

    let ledger = UsageLedger::open_in_memory().unwrap();
    record_tokens(&ledger, utc_midnight - 3_600_000, 100, 0); // 20:00 local, "today" locally
    let local = ledger
        .summarize_since(UsagePeriod::Today, local_midnight)
        .unwrap();
    assert_eq!(local.tokens.total_tokens, 100);
    assert_eq!(
        ledger
            .summarize(UsagePeriod::Today, now)
            .unwrap()
            .tokens
            .total_tokens,
        0
    );
}

#[test]
fn parallel_workers_are_checked_against_the_cap_together() {
    let dir = tempdir().unwrap();
    let state = super::UsageState::new(
        Roots::new(dir.path().to_path_buf()),
        dir.path().to_path_buf(),
    );
    // A Claude Code worker on the key: its estimate is pending, the ledger holds no cost yet.
    let mut meter = super::RunMeter::new(
        "claudeCode",
        "claude-opus-5-5",
        BillingKind::ApiBilled,
        true,
    );
    meter.observe(&crate::providers::ProviderEvent::Billing { api_key: true });
    let delta = meter
        .observe(&crate::providers::ProviderEvent::Usage(Usage {
            input_tokens: 225_000,
            ..Usage::default()
        }))
        .unwrap();
    assert!((delta.pending_usd - 0.9).abs() < 1e-9);
    let cap = super::LimitConfig {
        max_tokens: None,
        max_cost_usd: Some(1.0),
    };
    // Alone, $0.90 of $1.00 only warns.
    assert!(matches!(
        super::record_job_usage(&state, &cap, "job-p", "w1", &delta, 0.9),
        LimitStatus::NearLimit { .. }
    ));
    // Four such workers at once put the live job cost at $3.60: the cap trips.
    assert!(matches!(
        super::record_job_usage(&state, &cap, "job-p", "w4", &delta, 3.6),
        LimitStatus::Exceeded { .. }
    ));
}

#[test]
fn chat_events_return_one_chats_rows_in_order() {
    let ledger = UsageLedger::open_in_memory().unwrap();
    let usage = Usage {
        input_tokens: 100,
        output_tokens: 10,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
    };
    let row = |ms: u64, chat: Option<&str>, billing: BillingKind, cost: Option<f64>| {
        let mut e = UsageEntry::from_provider_usage(
            ms,
            "anthropicApi",
            "claude-opus-5-5",
            billing,
            usage,
            cost,
        );
        e.chat_id = chat.map(str::to_string);
        ledger.record(&e).unwrap();
    };
    row(20, Some("hub-1"), BillingKind::ApiBilled, Some(0.5));
    row(10, Some("hub-1"), BillingKind::Local, Some(9.0));
    row(15, Some("hub-2"), BillingKind::ApiBilled, Some(1.0));
    row(16, None, BillingKind::ApiBilled, Some(1.0));
    let events = ledger.chat_events("hub-1").unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].timestamp_ms, 10);
    // Only API-billed rows carry a cost.
    assert_eq!(events[0].cost_usd, None);
    assert!(!events[0].api_billed);
    assert_eq!(events[1].cost_usd, Some(0.5));
    assert_eq!(events[1].input_tokens, 100);
}

// ---- Codex plan quota (T-114) ----

mod codex_quota {
    use serde_json::json;

    use super::tempdir;
    use crate::usage::quota::{apply_resets, parse_codex_rate_limits, read_codex_session_quota};

    const T: i64 = 1_800_000_000;

    #[test]
    fn snake_case_session_line() {
        let v = json!({
            "primary": {"used_percent": 12.0, "window_minutes": 300, "resets_at": T + 100},
            "secondary": {"used_percent": 40.0, "window_minutes": 10080, "resets_at": T + 200},
            "plan_type": "plus"
        });
        let (pool, five, week) = parse_codex_rate_limits(&v, T).unwrap();
        assert_eq!(pool.name, "Codex");
        assert_eq!(pool.five_hour_remaining_pct, Some(88.0));
        assert_eq!(pool.weekly_remaining_pct, Some(60.0));
        assert_eq!((five, week), (Some(T + 100), Some(T + 200)));
        assert!(pool.five_hour_resets.is_some() && pool.weekly_resets.is_some());
    }

    #[test]
    fn camel_case_app_server_shape() {
        let v = json!({
            "primary": {"usedPercent": 25, "windowDurationMins": 300, "resetsAt": T + 5},
            "secondary": {"usedPercent": 50, "windowDurationMins": 10080, "resetsAt": T + 9}
        });
        let (pool, five, week) = parse_codex_rate_limits(&v, T).unwrap();
        assert_eq!(pool.five_hour_remaining_pct, Some(75.0));
        assert_eq!(pool.weekly_remaining_pct, Some(50.0));
        assert_eq!((five, week), (Some(T + 5), Some(T + 9)));
    }

    #[test]
    fn resets_in_seconds_is_added_to_taken_time() {
        let v = json!({"primary": {"used_percent": 10.0, "window_minutes": 300, "resets_in_seconds": 600}});
        let (_, five, week) = parse_codex_rate_limits(&v, T).unwrap();
        assert_eq!((five, week), (Some(T + 600), None));
    }

    #[test]
    fn one_window_only() {
        let v = json!({"primary": {"used_percent": 3.0, "window_minutes": 43200, "resets_at": T}, "secondary": null});
        let (pool, _, _) = parse_codex_rate_limits(&v, T).unwrap();
        assert_eq!(pool.five_hour_remaining_pct, None);
        assert_eq!(pool.weekly_remaining_pct, Some(97.0));
        // A 30-day window is monthly; a 7-day one stays weekly (None).
        assert_eq!(pool.long_window.as_deref(), Some("monthly"));
        let w = json!({"primary": {"used_percent": 3.0, "window_minutes": 300}, "secondary": {"used_percent": 4.0, "window_minutes": 10080}});
        assert_eq!(parse_codex_rate_limits(&w, T).unwrap().0.long_window, None);
    }

    #[test]
    fn percent_is_clamped() {
        let v = json!({
            "primary": {"used_percent": 150.0, "window_minutes": 300},
            "secondary": {"used_percent": -20.0, "window_minutes": 10080}
        });
        let (pool, _, _) = parse_codex_rate_limits(&v, T).unwrap();
        assert_eq!(pool.five_hour_remaining_pct, Some(0.0));
        assert_eq!(pool.weekly_remaining_pct, Some(100.0));
    }

    #[test]
    fn empty_and_null_are_ignored() {
        assert!(parse_codex_rate_limits(&json!({}), T).is_none());
        assert!(parse_codex_rate_limits(&json!(null), T).is_none());
        assert!(parse_codex_rate_limits(&json!({"primary": null, "secondary": null}), T).is_none());
    }

    #[test]
    fn windows_go_by_length_not_position() {
        let v = json!({
            "primary": {"used_percent": 40.0, "window_minutes": 10080},
            "secondary": {"used_percent": 12.0, "window_minutes": 300}
        });
        let (pool, _, _) = parse_codex_rate_limits(&v, T).unwrap();
        assert_eq!(pool.five_hour_remaining_pct, Some(88.0));
        assert_eq!(pool.weekly_remaining_pct, Some(60.0));
    }

    #[test]
    fn passed_reset_shows_full() {
        let v = json!({
            "primary": {"used_percent": 90.0, "window_minutes": 300, "resets_at": T - 1},
            "secondary": {"used_percent": 40.0, "window_minutes": 10080, "resets_at": T + 1000}
        });
        let (pool, five, week) = parse_codex_rate_limits(&v, T).unwrap();
        let shown = apply_resets(&pool, five, week, T);
        assert_eq!(shown.five_hour_remaining_pct, Some(100.0));
        assert_eq!(shown.five_hour_resets, None);
        assert_eq!(shown.weekly_remaining_pct, Some(60.0));
        assert!(shown.weekly_resets.is_some());
    }

    fn rollout(root: &std::path::Path, name: &str, body: &str, age_s: u64) {
        let dir = root.join("2026").join("12").join("15");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, body).unwrap();
        let time = std::time::SystemTime::now() - std::time::Duration::from_secs(age_s);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }

    fn token_line(ts: &str, used: f64) -> String {
        format!(
            "{{\"timestamp\":\"{ts}\",\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"info\":null,\"rate_limits\":{{\"primary\":{{\"used_percent\":{used},\"window_minutes\":300,\"resets_at\":4102444800}}}}}}}}\n"
        )
    }

    #[test]
    fn session_files_newest_with_a_reading_wins() {
        let dir = tempdir().unwrap();
        let sessions = dir.path();
        assert!(read_codex_session_quota(sessions).is_none());
        rollout(
            sessions,
            "rollout-a.jsonl",
            &token_line("2026-12-15T01:00:00Z", 10.0),
            300,
        );
        rollout(
            sessions,
            "rollout-b.jsonl",
            &token_line("2026-12-15T02:00:00.500Z", 70.0),
            200,
        );
        // Newest file has no rate limits: skipped.
        rollout(
            sessions,
            "rollout-c.jsonl",
            "{\"type\":\"session_meta\"}\n",
            100,
        );
        let r = read_codex_session_quota(sessions).unwrap();
        assert_eq!(r.pool.five_hour_remaining_pct, Some(30.0));
        assert_eq!(r.at_ms, 1_797_300_000_000); // 2026-12-15T02:00:00Z
        assert_eq!(r.five_resets_s, Some(4_102_444_800));
    }

    #[test]
    fn last_reading_in_a_file_wins() {
        let dir = tempdir().unwrap();
        let body = format!(
            "{}{}{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"token_count\",\"rate_limits\":null}}}}\n",
            token_line("2026-12-15T01:00:00Z", 10.0),
            token_line("2026-12-15T01:05:00Z", 20.0),
        );
        rollout(dir.path(), "rollout-a.jsonl", &body, 10);
        let r = read_codex_session_quota(dir.path()).unwrap();
        assert_eq!(r.pool.five_hour_remaining_pct, Some(80.0));
    }
}

/// T-124: an Antigravity reading is stale once a window's reset time has passed, and only then.
#[test]
fn an_agy_reading_is_stale_once_a_reset_time_passes() {
    let reading = |five: Option<&str>, week: Option<&str>| ProviderQuota {
        provider: "antigravity".into(),
        status: QuotaStatus::Available,
        pools: vec![QuotaPool {
            name: "Gemini".into(),
            five_hour_remaining_pct: Some(50.0),
            weekly_remaining_pct: Some(0.0),
            five_hour_resets: five.map(str::to_string),
            weekly_resets: week.map(str::to_string),
            long_window: None,
        }],
        message: None,
        as_of_ms: None,
    };
    // 2026-12-17T00:15:41Z
    let reset = 1_797_466_541;
    let q = reading(None, Some("2026-12-17T00:15:41Z"));
    assert!(!agy_reset_passed(&q, reset - 1));
    assert!(agy_reset_passed(&q, reset));
    // No reset times, or ones that can't be read: never stale on their own.
    assert!(!agy_reset_passed(&reading(None, None), reset));
    assert!(!agy_reset_passed(&reading(Some("disabled"), None), reset));
}

/// T-124: when the cached Antigravity reading is reused and when `agy usage` runs again.
#[test]
fn an_agy_reading_is_reread_only_when_it_can_have_changed() {
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    let exe = PathBuf::from("C:/agy.exe");
    let quota = |status: QuotaStatus| ProviderQuota {
        provider: "antigravity".into(),
        status,
        pools: Vec::new(),
        message: None,
        as_of_ms: None,
    };
    let aged = |secs: u64, status: QuotaStatus| {
        let at = Instant::now()
            .checked_sub(Duration::from_secs(secs))
            .unwrap_or_else(Instant::now);
        (exe.clone(), at, quota(status))
    };
    let now_s = 1_797_466_541;
    let fresh = aged(0, QuotaStatus::Available);
    let older = aged(10, QuotaStatus::Available);
    // Never read, or read for another agy: read.
    assert!(agy_stale(None, &exe, false, false, now_s));
    assert!(agy_stale(
        Some(&older),
        &PathBuf::from("D:/agy.exe"),
        false,
        false,
        now_s
    ));
    // Nothing changed: reuse, however old (no timer).
    assert!(!agy_stale(
        Some(&aged(86_400, QuotaStatus::Available)),
        &exe,
        false,
        false,
        now_s
    ));
    // Asked for, or Antigravity was used: read, but not twice within the minimum gap.
    assert!(agy_stale(Some(&older), &exe, true, false, now_s));
    assert!(agy_stale(Some(&older), &exe, false, true, now_s));
    assert!(!agy_stale(Some(&fresh), &exe, true, true, now_s));
    // A reading that isn't available is retried after a minute.
    assert!(!agy_stale(
        Some(&aged(10, QuotaStatus::NotSignedIn)),
        &exe,
        false,
        false,
        now_s
    ));
    assert!(agy_stale(
        Some(&aged(61, QuotaStatus::NotSignedIn)),
        &exe,
        false,
        false,
        now_s
    ));
}

/// Real `grok usage --json` output on the free plan (T-230), and a period word.
#[test]
fn parse_grok_usage_reads_one_window_named_by_its_period() {
    let text = r#"{"status":"ok","plan":"Free","period":null,"usedPercent":23.5,"resetsAt":"2027-02-01T22:41:07Z","payAsYouGo":{"mode":"disabled"},"partialFailure":null}"#;
    let q = parse_grok_usage(text, None);
    assert_eq!(q.provider, "grok");
    assert_eq!(q.status, QuotaStatus::Available);
    assert_eq!(q.pools.len(), 1);
    assert_eq!(q.pools[0].weekly_remaining_pct, Some(76.5));
    assert_eq!(q.pools[0].five_hour_remaining_pct, None);
    assert_eq!(
        q.pools[0].weekly_resets.as_deref(),
        Some("2027-02-01T22:41:07Z")
    );
    assert_eq!(q.pools[0].long_window.as_deref(), Some("plan"));

    let weekly = parse_grok_usage(
        r#"{"status":"ok","period":"Weekly","usedPercent":120,"resetsAt":null}"#,
        None,
    );
    assert_eq!(weekly.pools[0].long_window.as_deref(), Some("weekly"));
    assert_eq!(weekly.pools[0].weekly_remaining_pct, Some(0.0));
    assert_eq!(weekly.pools[0].weekly_resets, None);
}

/// Anything unreadable is "not available" with a reason, never 0% used.
#[test]
fn parse_grok_usage_never_invents_a_number() {
    for text in [
        "",
        "Usage: grok <command>",
        r#"{"status":"error","usedPercent":0}"#,
        r#"{"status":"ok","period":null}"#,
        r#"{"status":"ok","usedPercent":"23.5"}"#,
        r#"{"status":"ok","usedPercent":-1}"#,
        r#"{"status":"ok","period":7,"usedPercent":10}"#,
    ] {
        let q = parse_grok_usage(text, None);
        assert_eq!(q.status, QuotaStatus::Unavailable, "{text}");
        assert!(q.pools.is_empty(), "{text}");
        assert!(q.message.is_some(), "{text}");
    }
    let signed_out = parse_grok_usage("Not signed in. Run `grok login`.", Some("exit code 1"));
    assert_eq!(signed_out.status, QuotaStatus::NotSignedIn);
}
