//! The tokens left with all providers together, for the Quota tab (T-195). Per model the best
//! number known: the limit the provider told, else the one on its own page (`published.json`),
//! else the requests left times what the owner uses per request. Only shown: what Central API
//! skips is decided by told and own limits alone (`Data::blocked`).

use std::collections::BTreeSet;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use super::{Count, DAY_MS, Data, FREE_MODELS, Limit, OwnLimit, Period, Quota, Unit};
use super::{in_scope, sum, window};

/// A free key's daily limits of one model, as its provider's page gives them. Checked by hand;
/// `checked` in the file says when.
#[derive(Debug, Deserialize)]
struct Published {
    provider: String,
    /// Where it stands, for the next check.
    #[allow(dead_code)]
    source: String,
    model: String,
    requests: u64,
    tokens: u64,
}

#[derive(Debug, Deserialize)]
struct PublishedList {
    checked: String,
    limits: Vec<Published>,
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
    /// OpenRouter's free models, which share one limit.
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
    pub basis: Basis,
    /// Requests left and their limit, when that is known.
    pub requests: Option<Share>,
    /// Used up until then.
    pub back_at: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Budget {
    /// Most tokens left first.
    pub rows: Vec<BudgetRow>,
    /// Switched-on models without a known limit.
    pub unknown: usize,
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
                        None => false,
                    } {
                        known.insert(model);
                    } else {
                        covers.push(Covers::Model(model.clone()));
                    }
                }
                for c in covers {
                    match data.budget_row(source, key, c.clone(), now) {
                        Some(row) => {
                            if let Some(same) = rows.iter_mut().find(|r| r.covers == row.covers) {
                                same.add(row);
                            } else {
                                rows.push(row);
                            }
                        }
                        None => {
                            if let Covers::Model(m) = c {
                                unknown.insert(m);
                            }
                        }
                    }
                }
            }
            let has_row = |m: &str| {
                known.iter().any(|k| *k == m)
                    || rows
                        .iter()
                        .any(|r| matches!(&r.covers, Covers::Model(x) if x == m))
            };
            out.unknown += unknown.iter().filter(|m| !has_row(m)).count();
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
    /// Adds the same limit on another key.
    fn add(&mut self, other: BudgetRow) {
        self.today = self.today.plus(other.today);
        self.month = self.month.plus(other.month);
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
        if mine().any(|l| l.scope.is_none()) || source.own.iter().any(|o| o.model.is_none()) {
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
        let page = exact.and_then(|m| {
            published()
                .limits
                .iter()
                .find(|p| p.provider == source.id && p.model.eq_ignore_ascii_case(m))
        });
        // Another request limit than the page's means another plan: its tokens differ too.
        let page = page.filter(|p| {
            requests
                .as_ref()
                .is_none_or(|r| r.source != "provider" || r.limit == p.requests)
        });
        if let Some(p) = page {
            let of_page = |used, limit| Limit {
                used,
                limit,
                period: Period::Day,
                source: "published",
                resets_at: Some(day_end),
            };
            // The tighter of the page's and an own limit.
            let tighter = |have: Option<Limit>, page: Limit| match have {
                Some(l) if l.source == "provider" || l.limit < page.limit => l,
                _ => page,
            };
            tokens = Some(tighter(tokens, of_page(day.tokens, p.tokens)));
            requests = Some(tighter(requests, of_page(day.requests, p.requests)));
        }

        let left = |l: &Limit| l.limit.saturating_sub(l.used);
        let spent: Vec<&Limit> = [&requests, &tokens]
            .into_iter()
            .flatten()
            .filter(|l| left(l) == 0)
            .collect();
        // Back when the last of them starts again.
        let used_up = spent.iter().filter_map(|l| l.resets_at).max();
        let month_spent = spent.iter().any(|l| l.period == Period::Month);
        // (left now, a full period's worth, the period, the basis)
        let (now_left, full, period, basis) = if let Some(t) = &tokens {
            let basis = match t.source {
                "provider" => Basis::Provider,
                "published" => Basis::Published,
                _ => Basis::Owner,
            };
            (left(t), t.limit, t.period, basis)
        } else {
            let r = requests.as_ref()?;
            let each = self.tokens_per_request(source.id, scope)?;
            let worth = |n: u64| (n as f64 * each).round() as u64;
            (worth(left(r)), worth(r.limit), r.period, Basis::Estimate)
        };
        let of_month = now_left;
        let now_left = if spent.is_empty() { now_left } else { 0 };
        let days_after = month_end.saturating_sub(day_end).div_ceil(DAY_MS);
        let month_left = match period {
            _ if month_spent => 0,
            // A daily limit that is spent holds it back only until tomorrow.
            Period::Month => of_month,
            _ => now_left.saturating_add(full.saturating_mul(days_after)),
        };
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
            basis,
            requests: requests.map(|r| Share {
                used: r.used,
                left: left(&r),
            }),
            back_at: used_up,
        })
    }

    /// What the owner's requests under this limit take on average, else those to the provider,
    /// else all of them. None before the first one.
    fn tokens_per_request(&self, entry: &str, scope: Option<&str>) -> Option<f64> {
        let average = |of: &dyn Fn(&str, &str) -> bool| {
            let total = self
                .usage
                .iter()
                .filter(|((e, _, m), _)| of(e, m))
                .map(|(_, hours)| sum(hours, 0))
                .fold(Count::default(), |a, c| Count {
                    requests: a.requests.saturating_add(c.requests),
                    tokens: a.tokens.saturating_add(c.tokens),
                });
            (total.requests > 0 && total.tokens > 0)
                .then_some(total.tokens as f64 / total.requests as f64)
        };
        average(&|e, m| e == entry && in_scope(scope, m))
            .or_else(|| average(&|e, _| e == entry))
            .or_else(|| average(&|_, _| true))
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
        q.answered(("groq", "k", "openai/gpt-oss-20b"), 15_000, &[], NOW);
        let groq = [source("groq", &["openai/gpt-oss-20b", "new"], &[])];
        let b = q.budget(&groq, NOW);
        let share = |used, left| Share { used, left };
        assert_eq!((b.rows.len(), b.unknown), (1, 1));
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
        assert_eq!(b.rows[0].today.left, 990 * 15_000);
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
            assert!(p.source.starts_with("https://") && p.requests > 0 && p.tokens > 0);
        }
    }
}
