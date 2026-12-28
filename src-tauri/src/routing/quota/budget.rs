//! The tokens left with all providers together, for the Quota tab (T-195). Per model the best
//! number known: the limit the provider told, else the one on its own page (`published.json`),
//! else the requests left times what the owner uses per request. With a limit on both, the one
//! that ends first counts. Cloudflare's daily neurons become tokens by its price per model. Only
//! shown: what Central API skips is decided by told and own limits alone (`Data::blocked`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{Count, DAY_MS, Data, FREE_MODELS, Limit, OwnLimit, Period, Quota, Unit};
use super::{in_scope, sum, window};

/// Tokens a request is taken to need where the owner hasn't sent enough to tell: a short chat.
/// Low on purpose, so an untouched provider doesn't promise what a long agent chat elsewhere used.
const SHORT_CHAT: f64 = 1000.0;
/// This many requests, and tokens each, tell what the owner uses; a check's "Hi" doesn't.
const TELLING: (u64, f64) = (5, 100.0);
/// A full month, in days.
const MONTH_DAYS: u64 = 30;
/// How much of a chat's tokens is written by the model, for prices that differ by direction.
const OUTPUT_SHARE: f64 = 0.25;

/// A free key's limits, as its provider's page gives them. Checked by hand; `checked` in the file
/// says when.
#[derive(Debug, Deserialize)]
struct Published {
    provider: String,
    /// Where it stands, for the next check.
    #[allow(dead_code)]
    source: String,
    /// None: all models of the key together.
    #[serde(default)]
    model: Option<String>,
    #[serde(default = "a_day")]
    period: Period,
    #[serde(default)]
    requests: Option<u64>,
    #[serde(default)]
    tokens: Option<u64>,
}

fn a_day() -> Period {
    Period::Day
}

/// Cloudflare's free amount: compute units a day for the whole account.
#[derive(Debug, Deserialize)]
struct Neurons {
    provider: String,
    #[allow(dead_code)]
    source: String,
    daily: u64,
    /// Units per million tokens in and out. Models that need a paid plan are left out.
    models: BTreeMap<String, (f64, f64)>,
}

impl Neurons {
    /// Units per token of a chat with this model.
    fn rate(&self, model: &str) -> Option<f64> {
        let (input, output) = self.models.get(model)?;
        Some((input * (1.0 - OUTPUT_SHARE) + output * OUTPUT_SHARE) / 1e6)
    }
}

#[derive(Debug, Deserialize)]
struct PublishedList {
    checked: String,
    limits: Vec<Published>,
    neurons: Neurons,
}

fn published() -> &'static PublishedList {
    static LIST: OnceLock<PublishedList> = OnceLock::new();
    LIST.get_or_init(|| {
        serde_json::from_str(include_str!("published.json")).expect("published.json is valid")
    })
}

/// Where a number comes from, the surest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Basis {
    Provider,
    Owner,
    Published,
    Estimate,
}

/// Tokens used and left in a day or a month.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Share {
    pub used: u64,
    pub left: u64,
}

impl Share {
    fn plus(self, other: Share) -> Share {
        Share {
            used: self.used.saturating_add(other.used),
            left: self.left.saturating_add(other.left),
        }
    }
}

/// What a limit covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Covers {
    Model(String),
    /// Free models that share one limit: OpenRouter's, Cloudflare's.
    FreeModels,
    /// Every model of the key.
    Key,
}

/// One limit with its tokens, added up over the provider's keys.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetRow {
    pub entry_id: String,
    pub entry_name: String,
    pub covers: Covers,
    pub today: Share,
    pub month: Share,
    /// What a whole month gives, used or not.
    pub full_month: u64,
    pub basis: Basis,
    /// Requests left and their limit, when that is known.
    pub requests: Option<Share>,
    /// Used up until then.
    pub back_at: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Unknown {
    pub entry_id: String,
    pub entry_name: String,
    pub models: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    /// Most tokens left first.
    pub rows: Vec<BudgetRow>,
    /// Switched-on models without a known limit.
    pub unknown: usize,
    /// The providers of those models.
    pub unknown_by: Vec<Unknown>,
    pub not_in_plan: usize,
    /// When the published limits were checked, as a date.
    pub checked: String,
}

/// One provider for `Quota::budget`.
pub struct Source<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub keys: Vec<String>,
    /// The switched-on models.
    pub models: Vec<String>,
    pub own: &'a [OwnLimit],
}

impl Source<'_> {
    fn neurons(&self) -> Option<&'static Neurons> {
        let n = &published().neurons;
        (n.provider == self.id).then_some(n)
    }
}

impl Quota {
    /// Called by `Router::quota_view`.
    pub fn budget(&self, sources: &[Source], now: u64) -> Budget {
        let data = self.data();
        let mut out = Budget {
            checked: published().checked.clone(),
            ..Budget::default()
        };
        for source in sources {
            let (mut unknown, mut missing) = (BTreeSet::new(), BTreeSet::new());
            let mut known = BTreeSet::new();
            let mut rows: Vec<BudgetRow> = Vec::new();
            for key in &source.keys {
                let shared = data.shared_scope(source, key, now);
                let mut covers: Vec<Covers> = shared.iter().cloned().collect();
                for model in &source.models {
                    let who = (source.id, key.as_str(), model.as_str());
                    if data.no_quota(who, now) {
                        missing.insert(model);
                    } else if match &shared {
                        Some(Covers::Key) => true,
                        Some(_) => in_scope(Some(FREE_MODELS), model),
                        None => source.neurons().is_some_and(|n| n.rate(model).is_some()),
                    } {
                        known.insert(model);
                    } else {
                        covers.push(Covers::Model(model.clone()));
                    }
                }
                let mut neurons = data.neuron_row(source, key, now);
                let mut push =
                    |row: BudgetRow| match rows.iter_mut().find(|r| r.covers == row.covers) {
                        Some(same) => same.add(row),
                        None => rows.push(row),
                    };
                for c in covers {
                    match data.budget_row(source, key, c.clone(), now) {
                        Some(mut row) => {
                            // A limit on the whole key and the neurons bound the same requests.
                            if !matches!(row.covers, Covers::Model(_))
                                && let Some(n) = neurons.take()
                            {
                                row.cap(n);
                            }
                            push(row);
                        }
                        None => {
                            if let Covers::Model(m) = c {
                                unknown.insert(m);
                            }
                        }
                    }
                }
                if let Some(row) = neurons {
                    push(row);
                }
            }
            let has_row = |m: &str| {
                known.iter().any(|k| *k == m)
                    || rows
                        .iter()
                        .any(|r| matches!(&r.covers, Covers::Model(x) if x == m))
            };
            let without = unknown.iter().filter(|m| !has_row(m)).count();
            out.unknown += without;
            if without > 0 {
                out.unknown_by.push(Unknown {
                    entry_id: source.id.into(),
                    entry_name: source.name.into(),
                    models: without,
                });
            }
            // Known on one key is enough.
            out.not_in_plan += missing
                .iter()
                .filter(|m| !has_row(m) && !unknown.contains(m.as_str()))
                .count();
            out.rows.append(&mut rows);
        }
        out.rows
            .sort_by_key(|r| std::cmp::Reverse((r.today.left, r.today.used)));
        out
    }
}

impl BudgetRow {
    /// Another limit on the same requests: for each time, the one that ends first counts.
    fn cap(&mut self, other: BudgetRow) {
        let tighter = other.today.left < self.today.left
            || other.month.left < self.month.left
            || other.full_month < self.full_month;
        if tighter {
            self.basis = self.basis.max(other.basis);
        }
        self.today.left = self.today.left.min(other.today.left);
        self.month.left = self.month.left.min(other.month.left);
        self.full_month = self.full_month.min(other.full_month);
        self.back_at = self.back_at.max(other.back_at);
    }

    /// Adds the same limit on another key.
    fn add(&mut self, other: BudgetRow) {
        self.today = self.today.plus(other.today);
        self.month = self.month.plus(other.month);
        self.full_month = self.full_month.saturating_add(other.full_month);
        self.basis = self.basis.max(other.basis);
        self.requests = match (self.requests, other.requests) {
            (Some(a), Some(b)) => Some(a.plus(b)),
            _ => None,
        };
        // Used up only when every key is.
        self.back_at = match (self.back_at, other.back_at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            _ => None,
        };
    }
}

impl Data {
    /// The plan gives this model nothing.
    fn no_quota(&self, who: (&str, &str, &str), now: u64) -> bool {
        self.limits
            .iter()
            .any(|l| l.limit == 0 && l.covers(who) && !l.old(now))
    }

    /// The limit a key's models share, if it has one: it bounds them all, so they count once.
    fn shared_scope(&self, source: &Source, key: &str, now: u64) -> Option<Covers> {
        let mine = || {
            self.limits
                .iter()
                .filter(|l| l.entry == source.id && l.key == key && !l.old(now) && l.limit > 0)
        };
        let page = || {
            published()
                .limits
                .iter()
                .any(|p| p.provider == source.id && p.model.is_none())
        };
        if mine().any(|l| l.scope.is_none())
            || source.own.iter().any(|o| o.model.is_none())
            || page()
        {
            Some(Covers::Key)
        } else if mine().any(|l| l.scope.as_deref() == Some(FREE_MODELS)) {
            Some(Covers::FreeModels)
        } else {
            None
        }
    }

    /// What is used and left under one limit; None when nothing is known of it.
    fn budget_row(
        &self,
        source: &Source,
        key: &str,
        covers: Covers,
        now: u64,
    ) -> Option<BudgetRow> {
        let who = (source.id, key);
        let (exact, scope) = match &covers {
            Covers::Model(m) => (Some(m.as_str()), Some(m.as_str())),
            Covers::FreeModels => (None, Some(FREE_MODELS)),
            Covers::Key => (None, None),
        };
        let (day_start, day_end) = window(source.id, Period::Day, now);
        let (month_start, month_end) = window(source.id, Period::Month, now);
        let count = |from| self.counted(source.id, key, scope, from);
        let (day, month) = (count(day_start), count(month_start));

        let mut requests = self.limit(who, exact, Unit::Requests, source.own, now);
        let mut tokens = self.limit(who, exact, Unit::Tokens, source.own, now);
        let page = published().limits.iter().find(|p| {
            p.provider == source.id
                && match &covers {
                    Covers::Model(m) => p.model.as_ref().is_some_and(|x| x.eq_ignore_ascii_case(m)),
                    Covers::Key => p.model.is_none(),
                    Covers::FreeModels => false,
                }
        });
        // Another request limit than the page's means another plan: its tokens differ too.
        let page = page.filter(|p| {
            requests.as_ref().is_none_or(|r| {
                r.source != "provider"
                    || r.period != p.period
                    || p.requests.is_none_or(|limit| r.limit == limit)
            })
        });
        // Own or told limits for another period than the page's: both bound.
        let mut also: Vec<(Unit, Limit)> = Vec::new();
        if let Some(p) = page {
            let (so_far, ends) = match p.period {
                Period::Month => (month, month_end),
                _ => (day, day_end),
            };
            // The tighter of the page's and an own limit.
            let mut tighter = |have: Option<Limit>, unit: Unit, limit: Option<u64>| {
                let Some(limit) = limit else { return have };
                match have {
                    Some(l)
                        if l.period == p.period && (l.source == "provider" || l.limit < limit) =>
                    {
                        Some(l)
                    }
                    other => {
                        also.extend(other.filter(|l| l.period != p.period).map(|l| (unit, l)));
                        Some(Limit {
                            used: so_far.of(unit),
                            limit,
                            period: p.period,
                            source: "published",
                            resets_at: Some(ends),
                        })
                    }
                }
            };
            tokens = tighter(tokens, Unit::Tokens, p.tokens);
            requests = tighter(requests, Unit::Requests, p.requests);
        }

        let left = |l: &Limit| l.limit.saturating_sub(l.used);
        let each = self.tokens_per_request(source.id, scope);
        let days_after = month_end.saturating_sub(day_end).div_ceil(DAY_MS);
        // In tokens: left now, left this month, in a full month.
        let worth = |l: &Limit, each: f64| {
            let tokens = |n: u64| (n as f64 * each).round() as u64;
            let (now, limit) = (tokens(left(l)), tokens(l.limit));
            match l.period {
                Period::Month => (now, now, limit),
                _ => (
                    now,
                    now.saturating_add(limit.saturating_mul(days_after)),
                    limit.saturating_mul(MONTH_DAYS),
                ),
            }
        };
        let basis_of = |l: &Limit| match l.source {
            "provider" => Basis::Provider,
            "published" => Basis::Published,
            _ => Basis::Owner,
        };
        let by_tokens = tokens.as_ref().map(|l| worth(l, 1.0));
        let by_requests = requests.as_ref().map(|l| worth(l, each));
        let told = tokens.as_ref().map(basis_of);
        // The limit that ends first counts, for each time by itself.
        let ((mut now_left, mut month_left, mut full_month), mut basis) =
            match (by_tokens, by_requests) {
                (Some(t), Some(r)) => {
                    let least = (t.0.min(r.0), t.1.min(r.1), t.2.min(r.2));
                    let basis = if least == t { told? } else { Basis::Estimate };
                    (least, basis)
                }
                (Some(t), None) => (t, told?),
                (None, Some(r)) => (r, Basis::Estimate),
                (None, None) => return None,
            };
        for (unit, l) in &also {
            let t = worth(l, if *unit == Unit::Tokens { 1.0 } else { each });
            if t.0 < now_left || t.1 < month_left || t.2 < full_month {
                basis = if *unit == Unit::Tokens {
                    basis_of(l)
                } else {
                    Basis::Estimate
                };
            }
            (now_left, month_left, full_month) =
                (now_left.min(t.0), month_left.min(t.1), full_month.min(t.2));
        }
        // Back when the last of the spent ones starts again.
        let back_at = [&requests, &tokens]
            .into_iter()
            .flatten()
            .chain(also.iter().map(|(_, l)| l))
            .filter(|l| left(l) == 0)
            .filter_map(|l| l.resets_at)
            .max();
        Some(BudgetRow {
            entry_id: source.id.into(),
            entry_name: source.name.into(),
            covers,
            today: Share {
                used: day.tokens,
                left: now_left,
            },
            month: Share {
                used: month.tokens,
                left: month_left,
            },
            full_month,
            basis,
            requests: requests.map(|r| Share {
                used: r.used,
                left: left(&r),
            }),
            back_at,
        })
    }

    /// Cloudflare's neurons as tokens: by the price of the models the owner uses there, else of the
    /// middle one that is switched on. None for other providers, or without a free model.
    fn neuron_row(&self, source: &Source, key: &str, now: u64) -> Option<BudgetRow> {
        let neurons = source.neurons()?;
        let (day_start, day_end) = window(source.id, Period::Day, now);
        let (month_start, month_end) = window(source.id, Period::Month, now);
        // (tokens, neurons) of the free models since then.
        let spent = |from: u64| {
            self.usage
                .iter()
                .filter(|((e, k, _), _)| e == source.id && k == key)
                .filter_map(|((_, _, m), hours)| {
                    let tokens = sum(hours, from / super::HOUR_MS).tokens;
                    Some((tokens, tokens as f64 * neurons.rate(m)?))
                })
                .fold((0u64, 0.0), |a, b| (a.0.saturating_add(b.0), a.1 + b.1))
        };
        let mut rates: Vec<f64> = source
            .models
            .iter()
            .filter_map(|m| neurons.rate(m))
            .collect();
        rates.sort_by(f64::total_cmp);
        let middle = *rates.get(rates.len() / 2)?;
        let (all_tokens, all_neurons) = spent(0);
        let enough = TELLING.0 as f64 * SHORT_CHAT;
        let rate = if all_tokens as f64 >= enough {
            all_neurons / all_tokens as f64
        } else {
            middle
        };
        let (today, neurons_today) = spent(day_start);
        let (month, _) = spent(month_start);
        let daily = neurons.daily as f64;
        let left = ((daily - neurons_today).max(0.0) / rate) as u64;
        let a_day = (daily / rate) as u64;
        let days_after = month_end.saturating_sub(day_end).div_ceil(DAY_MS);
        Some(BudgetRow {
            entry_id: source.id.into(),
            entry_name: source.name.into(),
            covers: Covers::FreeModels,
            today: Share { used: today, left },
            month: Share {
                used: month,
                left: left.saturating_add(a_day.saturating_mul(days_after)),
            },
            full_month: a_day.saturating_mul(MONTH_DAYS),
            basis: Basis::Estimate,
            requests: None,
            back_at: (left == 0).then_some(day_end),
        })
    }

    /// What the owner's requests under this limit take on average, else those to the provider,
    /// else a short chat.
    fn tokens_per_request(&self, entry: &str, scope: Option<&str>) -> f64 {
        let average = |of: &dyn Fn(&str) -> bool| {
            let total = self
                .usage
                .iter()
                .filter(|((e, _, m), _)| e == entry && of(m))
                .map(|(_, hours)| sum(hours, 0))
                .fold(Count::default(), |a, c| Count {
                    requests: a.requests.saturating_add(c.requests),
                    tokens: a.tokens.saturating_add(c.tokens),
                });
            let each = total.tokens as f64 / total.requests.max(1) as f64;
            (total.requests >= TELLING.0 && each >= TELLING.1).then_some(each)
        };
        average(&|m| in_scope(scope, m))
            .or_else(|| average(&|_| true))
            .unwrap_or(SHORT_CHAT)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{HOUR_MS, Told};
    use super::*;

    /// 2026-12-28 20:00 UTC, four days before the month ends.
    const NOW: u64 = 1_798_488_000_000;

    fn quota() -> (tempfile::TempDir, Arc<Quota>) {
        let dir = tempfile::tempdir().unwrap();
        let q = Quota::load(dir.path());
        (dir, q)
    }

    fn told(entry: &str, scope: Option<&str>, unit: Unit, limit: u64, left: u64) -> Told {
        Told {
            entry: entry.into(),
            key: "k".into(),
            scope: scope.map(str::to_string),
            unit,
            period: Period::Day,
            limit,
            seen_at: NOW,
            remaining: Some(left),
            resets_at: Some(NOW + HOUR_MS),
        }
    }

    fn source<'a>(id: &'a str, models: &[&str], own: &'a [OwnLimit]) -> Source<'a> {
        Source {
            id,
            name: id,
            keys: vec!["k".into()],
            models: models.iter().map(|m| m.to_string()).collect(),
            own,
        }
    }

    #[test]
    fn a_published_limit_counts_unless_the_key_has_another_plan() {
        let (_dir, q) = quota();
        for _ in 0..5 {
            q.answered(("groq", "k", "openai/gpt-oss-20b"), 3000, &[], NOW);
        }
        let groq = [source("groq", &["openai/gpt-oss-20b", "new"], &[])];
        let b = q.budget(&groq, NOW);
        let share = |used, left| Share { used, left };
        assert_eq!((b.rows.len(), b.unknown), (1, 1));
        assert_eq!(
            (b.unknown_by[0].entry_id.as_str(), b.unknown_by[0].models),
            ("groq", 1)
        );
        assert_eq!(b.rows[0].today, share(15_000, 185_000));
        assert_eq!(b.rows[0].month, share(15_000, 185_000 + 3 * 200_000));
        assert_eq!(b.rows[0].basis, Basis::Published);

        let model = Some("openai/gpt-oss-20b");
        q.data().learn(told("groq", model, Unit::Requests, 100, 95));
        let b = q.budget(&groq, NOW);
        assert_eq!(b.rows[0].today.left, 185_000);
        assert_eq!(b.rows[0].requests, Some(share(5, 95)));

        // A paid key: only an estimate from its own request limit is left.
        q.data()
            .learn(told("groq", model, Unit::Requests, 1000, 990));
        let b = q.budget(&groq, NOW);
        assert_eq!(b.rows[0].basis, Basis::Estimate);
        assert_eq!(b.rows[0].today.left, 990 * 3000);
    }

    #[test]
    fn a_shared_limit_counts_once_and_a_missing_plan_not_at_all() {
        let (_dir, q) = quota();
        q.answered(("openrouter", "k", "a:free"), 1000, &[], NOW);
        q.data().learn(told(
            "openrouter",
            Some(FREE_MODELS),
            Unit::Requests,
            50,
            49,
        ));
        q.data()
            .learn(told("google", Some("pro"), Unit::Requests, 0, 0));
        q.data()
            .learn(told("google", Some("flash"), Unit::Requests, 20, 0));
        let b = q.budget(
            &[
                source("openrouter", &["a:free", "b:free", "paid"], &[]),
                source("google", &["pro", "flash", "other"], &[]),
            ],
            NOW,
        );
        assert_eq!((b.rows.len(), b.unknown, b.not_in_plan), (2, 2, 1));
        assert_eq!(b.rows[0].covers, Covers::FreeModels);
        assert_eq!(b.rows[0].today.left, 49_000);
        assert_eq!(b.rows[1].today.left, 0);
        assert_eq!(b.rows[1].back_at, Some(NOW + HOUR_MS));
        assert!(b.rows[1].month.left > 0, "back tomorrow");
    }

    #[test]
    fn a_daily_and_a_monthly_limit_each_hold_for_their_own_time() {
        let monthly = |unit, limit, left| Told {
            period: Period::Month,
            ..told("mistral", Some("m"), unit, limit, left)
        };
        let row = |limits: [Told; 2]| {
            let (_dir, q) = quota();
            q.answered(("mistral", "k", "m"), 1000, &[], NOW);
            limits.into_iter().for_each(|l| q.data().learn(l));
            q.budget(&[source("mistral", &["m"], &[])], NOW).rows[0].clone()
        };
        let day = |left| told("mistral", Some("m"), Unit::Requests, 10, left);
        let spent_today = row([day(0), monthly(Unit::Tokens, 9000, 5000)]);
        assert_eq!((spent_today.today.left, spent_today.month.left), (0, 5000));
        let day_tokens = told("mistral", Some("m"), Unit::Tokens, 2000, 2000);
        let spent_month = row([monthly(Unit::Requests, 10, 0), day_tokens]);
        assert_eq!((spent_month.today.left, spent_month.month.left), (0, 0));
    }

    #[test]
    fn an_own_limit_of_the_key_bounds_all_its_models() {
        let (_dir, q) = quota();
        let own = [OwnLimit {
            model: None,
            requests: None,
            tokens: Some(50_000),
        }];
        let models = ["openai/gpt-oss-20b", "openai/gpt-oss-120b"];
        let b = q.budget(&[source("groq", &models, &own)], NOW);
        assert_eq!((b.rows.len(), b.unknown), (1, 0));
        assert_eq!(b.rows[0].covers, Covers::Key);
        assert_eq!(
            (b.rows[0].today.left, b.rows[0].basis),
            (50_000, Basis::Owner)
        );
    }

    fn answered(q: &Arc<Quota>, entry: &str, model: &str, times: u64, tokens: u64) {
        for _ in 0..times {
            q.answered((entry, "k", model), tokens, &[], NOW);
        }
    }

    #[test]
    fn requests_end_first_where_they_give_less_than_the_tokens() {
        let (_dir, q) = quota();
        let sambanova = [source("sambanova", &["gpt-oss-120b"], &[])];
        // Unused, and a check's "Hi" tells nothing: 20 short chats a day.
        answered(&q, "sambanova", "gpt-oss-120b", 1, 2);
        let row = q.budget(&sambanova, NOW).rows[0].clone();
        assert_eq!((row.today.left, row.basis), (19_000, Basis::Estimate));
        assert_eq!(row.full_month, 30 * 20_000);
        // Long chats: the tokens end first.
        answered(&q, "sambanova", "gpt-oss-120b", 4, 50_000);
        let row = q.budget(&sambanova, NOW).rows[0].clone();
        assert_eq!((row.today.left, row.basis), (0, Basis::Published));
        assert_eq!(row.full_month, 30 * 200_000);
    }

    #[test]
    fn a_monthly_limit_of_the_key_counts_once() {
        let (_dir, q) = quota();
        answered(&q, "cohere", "a", 5, 2000);
        let b = q.budget(&[source("cohere", &["a", "b"], &[])], NOW);
        assert_eq!((b.rows.len(), b.unknown), (1, 0));
        assert_eq!(b.rows[0].covers, Covers::Key);
        assert_eq!(b.rows[0].today.left, 995 * 2000);
        assert_eq!(b.rows[0].month.left, 995 * 2000);
        assert_eq!(b.rows[0].full_month, 1000 * 2000);
        assert_eq!(b.rows[0].basis, Basis::Estimate);
    }

    const SMALL: &str = "@cf/meta/llama-3.2-1b-instruct";
    const MIDDLE: &str = "@cf/openai/gpt-oss-20b";
    const LARGE: &str = "@cf/qwen/qwq-32b";

    /// Tokens a day of the neurons, all spent on this model.
    fn a_day_of(model: &str) -> u64 {
        let n = &published().neurons;
        (n.daily as f64 / n.rate(model).unwrap()) as u64
    }

    #[test]
    fn neurons_count_by_the_middle_price_until_the_mix_is_known() {
        let (_dir, q) = quota();
        let models = [SMALL, MIDDLE, LARGE, "paid"];
        let cloudflare = [source("cloudflare", &models, &[])];
        let b = q.budget(&cloudflare, NOW);
        assert_eq!((b.rows.len(), b.unknown), (1, 1));
        assert_eq!(b.rows[0].covers, Covers::FreeModels);
        assert_eq!(b.rows[0].today.left, a_day_of(MIDDLE));
        assert_eq!(b.rows[0].full_month, 30 * a_day_of(MIDDLE));

        answered(&q, "cloudflare", SMALL, 5, 1000);
        let row = q.budget(&cloudflare, NOW).rows[0].clone();
        assert_eq!(row.today.used, 5000);
        assert!(row.today.left.abs_diff(a_day_of(SMALL) - 5000) <= 1);

        answered(&q, "cloudflare", SMALL, 1, a_day_of(SMALL));
        let row = q.budget(&cloudflare, NOW).rows[0].clone();
        assert_eq!(row.today.left, 0);
        assert!(row.back_at.is_some() && row.month.left > 0);
    }

    #[test]
    fn the_owners_limit_and_the_neurons_never_count_twice() {
        let (_dir, q) = quota();
        let limit = |tokens| {
            [OwnLimit {
                model: None,
                requests: None,
                tokens: Some(tokens),
            }]
        };
        let row = |own: &[OwnLimit]| {
            let b = q.budget(&[source("cloudflare", &[SMALL], own)], NOW);
            assert_eq!(b.rows.len(), 1);
            b.rows[0].clone()
        };
        let own = row(&limit(1000));
        assert_eq!((own.today.left, own.basis), (1000, Basis::Owner));
        let neurons = row(&limit(u64::MAX / 100));
        assert_eq!(neurons.today.left, a_day_of(SMALL));
        assert_eq!(neurons.basis, Basis::Estimate);
    }

    #[test]
    fn an_own_daily_limit_and_a_monthly_one_both_hold() {
        let (_dir, q) = quota();
        let own = [OwnLimit {
            model: None,
            requests: Some(50),
            tokens: None,
        }];
        let cohere = [source("cohere", &["a"], &own)];
        let row = q.budget(&cohere, NOW).rows[0].clone();
        assert_eq!((row.today.left, row.month.left), (50_000, 200_000));
        assert_eq!(row.full_month, 1_000_000);
    }

    #[test]
    fn a_daily_request_limit_of_the_key_is_counted_as_short_chats() {
        for provider in ["requesty", "routeway"] {
            let (_dir, q) = quota();
            let row = q.budget(&[source(provider, &["a", "b"], &[])], NOW).rows[0].clone();
            assert_eq!(row.covers, Covers::Key);
            assert_eq!((row.today.left, row.full_month), (200_000, 6_000_000));
        }
    }

    #[test]
    fn two_keys_add_up() {
        let (_dir, q) = quota();
        let mut cohere = source("cohere", &["a"], &[]);
        cohere.keys.push("k2".into());
        let b = q.budget(&[cohere], NOW);
        assert_eq!(b.rows.len(), 1);
        assert_eq!(b.rows[0].full_month, 2 * 1000 * 1000);
    }

    #[test]
    fn the_published_list_names_known_providers() {
        assert_eq!(published().checked.len(), 10);
        for p in &published().limits {
            assert!(
                super::super::super::catalog::builtin()
                    .iter()
                    .any(|c| c.id == p.provider),
                "{}",
                p.provider
            );
            assert!(p.source.starts_with("https://") && p.requests.or(p.tokens) > Some(0));
        }
    }
}
