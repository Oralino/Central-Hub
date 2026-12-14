//! One meter per agent run (T-085): turns the run's `ProviderEvent`s into what the usage
//! ledger records and what a cost limit checks. Every run goes through one: chat replies,
//! build-job workers and the job orchestrator.
//!
//! Who pays: the launch decides a first guess (the roster provider, or the chat's model
//! source). For Claude Code on the owner's sign-in or on the saved API key, Claude Code's own
//! `apiKeySource` then settles it, so a key set in Windows' environment is billed as one.
//!
//! What it costs: API-billed tokens are priced as they arrive (`pricing::api_cost_usd`), so a
//! limit can stop a run partway. When the tool reports its own cost (Claude Code's
//! `total_cost_usd`, which also covers subagents, side requests and cache pricing), that
//! figure replaces the estimate: until then the estimate is only "pending" and the ledger
//! holds tokens without a cost, so it never has to take a cost back.

use crate::providers::{ProviderEvent, Usage};

use super::model::BillingKind;
use super::pricing;

/// What a resumed session had already cost when this run started, for tools whose reported
/// total counts it (Claude Code 2.1.277 and later).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SessionBaseline {
    /// A new session: nothing earlier to subtract.
    Fresh,
    /// The session's last reported total, as the ledger kept it.
    Known(f64),
    /// A resumed session the hub never saw a total for (started before T-085 or outside the
    /// hub): its reported total can't be split, so the run's estimate is used instead.
    Unknown,
}

/// One step of a run's usage, ready to record.
#[derive(Debug, Clone, PartialEq)]
pub struct MeterDelta {
    pub provider: String,
    pub model: String,
    pub billing: BillingKind,
    /// New tokens since the last step.
    pub tokens: Usage,
    /// USD for the ledger row; `None` while a reported cost is still to come. Never negative.
    pub ledger_cost: Option<f64>,
    /// How much this run's best-known cost moved; can be negative when the reported cost
    /// comes in under the estimate. Feeds live totals such as a job's cost tile.
    pub cost_change: f64,
    /// This run's estimated cost that the ledger doesn't hold yet; a limit check adds it.
    pub pending_usd: f64,
    /// `(session id, reported session total)` to keep as the next run's baseline.
    pub session_total: Option<(String, f64)>,
}

impl MeterDelta {
    /// True when there is nothing to write to the ledger.
    pub fn is_empty(&self) -> bool {
        self.tokens.is_zero() && self.ledger_cost.is_none() && self.session_total.is_none()
    }
}

#[derive(Debug, Clone)]
pub struct RunMeter {
    provider: String,
    model: String,
    billing: BillingKind,
    /// Claude Code's `apiKeySource` may settle the billing (owner's sign-in or saved key);
    /// never for local gateways, which also hand Claude Code a token.
    billing_from_tool: bool,
    /// The tool reports its own cost, so estimates stay pending (set by `Billing`, which only
    /// Claude Code sends).
    reports_cost: bool,
    seen: Usage,
    pending: f64,
    /// Estimates already written to the ledger since the tool's last report: a tool that
    /// reports its cost without first saying who pays (no `apiKeySource`) had its estimates
    /// recorded as they came, so its report only adds what they missed.
    recorded: f64,
    /// The last total the tool reported in this process.
    last_reported: Option<f64>,
    baseline: SessionBaseline,
    session_id: String,
}

impl RunMeter {
    /// `billing` is the launch's guess; `billing_from_tool` lets Claude Code's own report
    /// replace it.
    pub fn new(
        provider: impl Into<String>,
        model: impl Into<String>,
        billing: BillingKind,
        billing_from_tool: bool,
    ) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            billing,
            billing_from_tool,
            reports_cost: false,
            seen: Usage::default(),
            pending: 0.0,
            recorded: 0.0,
            last_reported: None,
            baseline: SessionBaseline::Fresh,
            session_id: String::new(),
        }
    }

    /// For a resumed session: what it had cost so far.
    pub fn resuming(mut self, session_id: impl Into<String>, baseline: SessionBaseline) -> Self {
        self.session_id = session_id.into();
        self.baseline = baseline;
        self
    }

    pub fn billing(&self) -> BillingKind {
        self.billing
    }

    /// The run's token totals so far.
    pub fn seen(&self) -> Usage {
        self.seen
    }

    /// This run's cost estimate that isn't in the ledger yet.
    pub fn pending_usd(&self) -> f64 {
        self.pending
    }

    /// Reads one event; returns what to record, if anything.
    pub fn observe(&mut self, event: &ProviderEvent) -> Option<MeterDelta> {
        match event {
            ProviderEvent::Started { model, session_id } => {
                if self.model.is_empty() && !model.is_empty() {
                    self.model = model.clone();
                }
                if !session_id.is_empty() {
                    self.session_id = session_id.clone();
                }
                None
            }
            ProviderEvent::Billing { api_key } => {
                self.reports_cost = true;
                if self.billing_from_tool {
                    self.billing = if *api_key {
                        BillingKind::ApiBilled
                    } else {
                        BillingKind::Plan
                    };
                }
                None
            }
            ProviderEvent::Usage(total) => {
                let tokens = total.since(self.seen);
                self.seen = self.seen.max(*total);
                if tokens.is_zero() {
                    return None;
                }
                let mut ledger_cost = None;
                let mut cost_change = 0.0;
                if self.billing == BillingKind::ApiBilled {
                    let est = pricing::api_cost_usd(&self.model, tokens);
                    cost_change = est;
                    if self.reports_cost {
                        self.pending += est;
                    } else {
                        self.recorded += est;
                        ledger_cost = Some(est);
                    }
                }
                Some(self.delta(tokens, ledger_cost, cost_change, None))
            }
            ProviderEvent::Cost {
                total_usd,
                session_total,
            } => self.reported(*total_usd, *session_total),
            _ => None,
        }
    }

    /// The stream ended: an estimate still pending (the tool never reported its cost, say
    /// because it was stopped or crashed) goes to the ledger as it is.
    pub fn finish(&mut self) -> Option<MeterDelta> {
        let pending = std::mem::take(&mut self.pending);
        (self.billing == BillingKind::ApiBilled && pending > 0.0)
            .then(|| self.delta(Usage::default(), Some(pending), 0.0, None))
    }

    fn reported(&mut self, total: f64, session_total: bool) -> Option<MeterDelta> {
        if !total.is_finite() || total < 0.0 {
            return None;
        }
        let keep = (session_total && !self.session_id.is_empty())
            .then(|| (self.session_id.clone(), total));
        if self.billing != BillingKind::ApiBilled {
            // Plan usage has no dollar cost; the figure is only kept as a baseline.
            self.last_reported = Some(total);
            return keep.map(|k| self.delta(Usage::default(), None, 0.0, Some(k)));
        }
        let before = match (self.last_reported, session_total, self.baseline) {
            (Some(prev), ..) => Some(prev),
            (None, false, _) | (None, true, SessionBaseline::Fresh) => Some(0.0),
            (None, true, SessionBaseline::Known(b)) => Some(b),
            (None, true, SessionBaseline::Unknown) => None,
        };
        self.last_reported = Some(total);
        let pending = std::mem::take(&mut self.pending);
        let recorded = std::mem::take(&mut self.recorded);
        let run_cost = before.map(|b| (total - b).max(0.0));
        let (ledger, change) = match run_cost {
            // A zeroed report after spend (a crashed run reports zeros) can't be right.
            Some(c) if c > 0.0 || pending + recorded == 0.0 => {
                // The ledger already holds `recorded`; a report under it adds nothing there.
                ((c - recorded).max(0.0), c - pending - recorded)
            }
            _ => (pending, 0.0),
        };
        let ledger_cost = (ledger > 0.0).then_some(ledger);
        if ledger_cost.is_none() && keep.is_none() && change == 0.0 {
            return None;
        }
        Some(self.delta(Usage::default(), ledger_cost, change, keep))
    }

    fn delta(
        &self,
        tokens: Usage,
        ledger_cost: Option<f64>,
        cost_change: f64,
        session_total: Option<(String, f64)>,
    ) -> MeterDelta {
        MeterDelta {
            provider: self.provider.clone(),
            model: self.model.clone(),
            billing: self.billing,
            tokens,
            ledger_cost,
            cost_change,
            pending_usd: self.pending,
            session_total,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn usage(input: u64, output: u64) -> ProviderEvent {
        ProviderEvent::Usage(Usage {
            input_tokens: input,
            output_tokens: output,
            ..Usage::default()
        })
    }

    fn cost(total: f64, session_total: bool) -> ProviderEvent {
        ProviderEvent::Cost {
            total_usd: total,
            session_total,
        }
    }

    fn started(session: &str) -> ProviderEvent {
        ProviderEvent::Started {
            model: "claude-opus-5-5".into(),
            session_id: session.into(),
        }
    }

    #[test]
    fn raw_api_runs_record_their_estimate_at_once() {
        let mut m = RunMeter::new(
            "anthropicApi",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            false,
        );
        let d = m.observe(&usage(1_000_000, 0)).unwrap();
        assert_eq!(d.ledger_cost, Some(4.0));
        assert_eq!(d.cost_change, 4.0);
        assert_eq!(d.pending_usd, 0.0);
        // Running totals: only what's new counts.
        let d = m.observe(&usage(1_000_000, 100_000)).unwrap();
        assert_eq!(d.tokens.input_tokens, 0);
        assert!((d.ledger_cost.unwrap() - 2.0).abs() < 1e-9);
        assert!(m.finish().is_none());
    }

    #[test]
    fn an_api_key_in_the_environment_bills_a_plan_chat() {
        // Launched as the owner's subscription, but Claude Code says a key signs it.
        let mut m = RunMeter::new("claudeCode", "", BillingKind::Plan, true);
        m.observe(&started("s1"));
        m.observe(&ProviderEvent::Billing { api_key: true });
        assert_eq!(m.billing(), BillingKind::ApiBilled);
        let d = m.observe(&usage(1_000_000, 0)).unwrap();
        assert_eq!(d.billing, BillingKind::ApiBilled);
        assert_eq!(d.model, "claude-opus-5-5");
        // The estimate waits for Claude Code's own figure.
        assert_eq!(d.ledger_cost, None);
        assert_eq!(d.pending_usd, 4.0);
        let d = m.observe(&cost(3.5, true)).unwrap();
        assert_eq!(d.ledger_cost, Some(3.5));
        assert!((d.cost_change + 0.5).abs() < 1e-9);
        assert_eq!(d.pending_usd, 0.0);
        assert_eq!(d.session_total, Some(("s1".into(), 3.5)));
        assert!(m.finish().is_none());
    }

    #[test]
    fn the_subscription_stays_free() {
        let mut m = RunMeter::new("claudeCode", "", BillingKind::Plan, true);
        m.observe(&started("s1"));
        m.observe(&ProviderEvent::Billing { api_key: false });
        let d = m.observe(&usage(500, 20)).unwrap();
        assert_eq!(
            (d.billing, d.ledger_cost, d.cost_change),
            (BillingKind::Plan, None, 0.0)
        );
        // The reported figure is only kept as the session's baseline.
        let d = m.observe(&cost(0.9, true)).unwrap();
        assert_eq!(d.ledger_cost, None);
        assert!(m.finish().is_none());
    }

    #[test]
    fn local_gateways_ignore_claude_codes_key_report() {
        let mut m = RunMeter::new("ollama", "qwen3", BillingKind::Local, false);
        m.observe(&ProviderEvent::Billing { api_key: true });
        assert_eq!(m.billing(), BillingKind::Local);
    }

    #[test]
    fn each_turn_of_an_interactive_run_adds_only_its_own_cost() {
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        )
        .resuming("s1", SessionBaseline::Known(1.0));
        m.observe(&ProviderEvent::Billing { api_key: true });
        m.observe(&usage(100_000, 0));
        let d = m.observe(&cost(1.4, true)).unwrap();
        assert!((d.ledger_cost.unwrap() - 0.4).abs() < 1e-9);
        // Second turn: running usage grows, the report is the process total.
        m.observe(&usage(200_000, 0));
        assert!(m.pending_usd() > 0.0);
        let d = m.observe(&cost(1.7, true)).unwrap();
        assert!((d.ledger_cost.unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(d.pending_usd, 0.0);
        assert_eq!(d.session_total, Some(("s1".into(), 1.7)));
        assert!(m.finish().is_none());
    }

    #[test]
    fn a_resumed_session_subtracts_what_it_already_cost() {
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        )
        .resuming("s1", SessionBaseline::Known(2.0));
        m.observe(&ProviderEvent::Billing { api_key: true });
        m.observe(&usage(100_000, 0));
        let d = m.observe(&cost(2.3, true)).unwrap();
        assert!((d.ledger_cost.unwrap() - 0.3).abs() < 1e-9);
        assert_eq!(d.session_total, Some(("s1".into(), 2.3)));
    }

    #[test]
    fn an_unknown_baseline_keeps_the_estimate() {
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        )
        .resuming("old", SessionBaseline::Unknown);
        m.observe(&ProviderEvent::Billing { api_key: true });
        m.observe(&usage(100_000, 0));
        // 40 dollars is the whole session's history; this run's estimate is 0.40.
        let d = m.observe(&cost(40.0, true)).unwrap();
        assert!((d.ledger_cost.unwrap() - 0.4).abs() < 1e-9);
        assert_eq!(d.session_total, Some(("old".into(), 40.0)));
    }

    #[test]
    fn older_claude_codes_report_each_run_alone() {
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        )
        .resuming("s1", SessionBaseline::Known(9.0));
        m.observe(&ProviderEvent::Billing { api_key: true });
        m.observe(&usage(100_000, 0));
        let d = m.observe(&cost(0.25, false)).unwrap();
        assert_eq!(d.ledger_cost, Some(0.25));
        assert_eq!(d.session_total, None);
    }

    #[test]
    fn a_zeroed_report_after_spend_keeps_the_estimate() {
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        );
        m.observe(&ProviderEvent::Billing { api_key: true });
        m.observe(&usage(100_000, 0));
        let d = m.observe(&cost(0.0, true)).unwrap();
        assert!((d.ledger_cost.unwrap() - 0.4).abs() < 1e-9);
    }

    #[test]
    fn a_report_without_a_billing_line_is_not_counted_twice() {
        // An init line without `apiKeySource`: estimates go to the ledger as they come.
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        );
        let d = m.observe(&usage(1_000_000, 0)).unwrap();
        assert_eq!(d.ledger_cost, Some(4.0));
        // The report adds only what the estimate missed...
        let d = m.observe(&cost(4.5, false)).unwrap();
        assert!((d.ledger_cost.unwrap() - 0.5).abs() < 1e-9);
        assert!((d.cost_change - 0.5).abs() < 1e-9);
        // ...and a report under it adds nothing to the ledger, only lowers the live figure.
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        );
        m.observe(&usage(1_000_000, 0));
        let d = m.observe(&cost(3.0, false)).unwrap();
        assert_eq!(d.ledger_cost, None);
        assert!((d.cost_change + 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_run_stopped_before_its_report_records_the_estimate() {
        let mut m = RunMeter::new(
            "claudeCode",
            "claude-opus-5-5",
            BillingKind::ApiBilled,
            true,
        );
        m.observe(&ProviderEvent::Billing { api_key: true });
        m.observe(&usage(1_000_000, 0));
        let d = m.finish().unwrap();
        assert_eq!(d.ledger_cost, Some(4.0));
        assert!(d.tokens.is_zero());
        assert!(m.finish().is_none());
    }
}
