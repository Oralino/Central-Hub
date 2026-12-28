//! What the router's keys used, and the limits their providers told (T-193). Limits are learned,
//! never guessed: from the rate-limit headers of an answer, from what a refusal says, or set by
//! the owner. `route::plan` asks `blocked` so Auto moves on before the provider refuses, and the
//! Quota tab shows the rest. Kept in `<app data>/api-usage.json`: counts and names, no secrets.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub mod budget;

use super::route::reset_value;
use crate::store::io::JsonFile;

const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 24 * HOUR_MS;
/// Counts older than this are dropped.
const KEEP_HOURS: u64 = 31 * 24;
/// A limit not told again for this long is forgotten, as plans change.
const LIMIT_AGE_MS: u64 = 7 * DAY_MS;
/// Counts are written at most this often; a crash loses the last few seconds.
const SAVE_DELAY: Duration = Duration::from_secs(3);
/// How long a model rests that answers "too many requests at once".
const BUSY_WAIT: Duration = Duration::from_secs(5);
/// The scope of OpenRouter's daily limit: all its free models together.
const FREE_MODELS: &str = "*:free";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Unit {
    Requests,
    Tokens,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Period {
    /// A minute or an hour: only worth waiting for, never shown or saved.
    Short,
    Day,
    Month,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Count {
    #[serde(rename = "r")]
    requests: u64,
    #[serde(rename = "t")]
    tokens: u64,
}

impl Count {
    fn of(self, unit: Unit) -> u64 {
        match unit {
            Unit::Requests => self.requests,
            Unit::Tokens => self.tokens,
        }
    }
}

/// A key's use of one model in one hour, as saved.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Row {
    entry: String,
    key: String,
    model: String,
    /// Hours since the epoch.
    hour: u64,
    #[serde(flatten)]
    count: Count,
}

/// A daily or monthly limit a provider told.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Told {
    entry: String,
    key: String,
    /// A model, `FREE_MODELS`, or None for the whole key.
    scope: Option<String>,
    unit: Unit,
    period: Period,
    limit: u64,
    seen_at: u64,
    /// What the provider said was left, true until `resets_at`; other apps' use included.
    #[serde(default)]
    remaining: Option<u64>,
    #[serde(default)]
    resets_at: Option<u64>,
}

/// A limit the owner set, per key and provider day. `model: None` is the whole key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OwnLimit {
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub requests: Option<u64>,
    #[serde(default)]
    pub tokens: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    usage: Vec<Row>,
    limits: Vec<Told>,
}

type KeyModel = (String, String, String);

#[derive(Default)]
struct Data {
    usage: HashMap<KeyModel, BTreeMap<u64, Count>>,
    limits: Vec<Told>,
    /// Short limits that are used up, until when. In memory only.
    waits: HashMap<KeyModel, u64>,
    /// When OpenRouter was last asked about a key.
    asked: HashMap<(String, String), u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    pub used: u64,
    pub limit: u64,
    pub period: Period,
    /// `provider` or `owner`.
    pub source: &'static str,
    #[serde(skip)]
    pub resets_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUse {
    pub model: String,
    pub requests: u64,
    pub tokens: u64,
    pub request_limit: Option<Limit>,
    pub token_limit: Option<Limit>,
    pub resets_at: Option<u64>,
    /// Auto skips it until then.
    pub blocked_until: Option<u64>,
}

/// What one key used, and its limits.
#[derive(Debug, Clone, Default)]
pub struct KeyUse {
    pub request_limit: Option<Limit>,
    pub token_limit: Option<Limit>,
    pub models: Vec<ModelUse>,
}

pub struct Quota {
    file: JsonFile,
    data: Mutex<Data>,
    /// A save is waiting to start.
    saving: AtomicBool,
    /// Held while the file is written, so an older state never lands on a newer one.
    writing: Mutex<()>,
}

impl Quota {
    pub fn load(data_dir: &Path) -> Arc<Self> {
        let (file, saved) = JsonFile::open::<Saved>(data_dir.join("api-usage.json"));
        let mut data = Data {
            limits: saved.limits,
            ..Data::default()
        };
        for row in saved.usage {
            data.usage
                .entry((row.entry, row.key, row.model))
                .or_default()
                .insert(row.hour, row.count);
        }
        Arc::new(Self {
            file,
            data: Mutex::new(data),
            saving: AtomicBool::new(false),
            writing: Mutex::default(),
        })
    }

    fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self) {
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        // From here on a change needs a save of its own.
        self.saving.store(false, Ordering::SeqCst);
        let data = self.data();
        let saved = Saved {
            usage: data
                .usage
                .iter()
                .flat_map(|((entry, key, model), hours)| {
                    hours.iter().map(move |(hour, count)| Row {
                        entry: entry.clone(),
                        key: key.clone(),
                        model: model.clone(),
                        hour: *hour,
                        count: *count,
                    })
                })
                .collect(),
            limits: data.limits.clone(),
        };
        drop(data);
        // A failed save only loses counts; the next one writes them all again.
        let _ = self.file.save(&saved);
    }

    /// Writes the file in a moment, once for everything that changes until then.
    fn save_soon(self: &Arc<Self>) {
        if self.saving.swap(true, Ordering::SeqCst) {
            return;
        }
        let this = Arc::clone(self);
        std::thread::spawn(move || {
            std::thread::sleep(SAVE_DELAY);
            this.save();
        });
    }

    /// Counts an answered request and reads what its headers say is left. True when that newly
    /// makes Auto skip the model. Called by `relay` when an answer ended, and by the checks.
    pub fn answered(
        self: &Arc<Self>,
        who: (&str, &str, &str),
        tokens: u64,
        headers: &[(String, String)],
        now: u64,
    ) -> bool {
        let (entry, key, model) = who;
        let mut data = self.data();
        let was = data.blocked(who, &[], now).is_some();
        let hour = now / HOUR_MS;
        let hours = data.usage.entry(owned(who)).or_default();
        let count = hours.entry(hour).or_default();
        count.requests += 1;
        count.tokens = count.tokens.saturating_add(tokens);
        *hours = hours.split_off(&hour.saturating_sub(KEEP_HOURS));
        // An answer although a limit was reached: what was learned is wrong.
        let wrong: Vec<Told> = data
            .limits
            .iter()
            .filter(|l| l.covers(who))
            .filter(|l| data.used(l, now) > l.limit || l.remaining == Some(0) && l.live(now))
            .cloned()
            .collect();
        data.limits.retain(|l| !wrong.contains(l));
        data.waits.remove(&owned(who));
        for seen in read_headers(entry, headers, now) {
            match seen.period {
                Period::Short => {
                    if seen.remaining == Some(0)
                        && let Some(at) = seen.resets_at
                    {
                        data.waits.insert(owned(who), at);
                    }
                }
                _ => data.learn(Told {
                    entry: entry.into(),
                    key: key.into(),
                    scope: Some(model.into()),
                    unit: seen.unit,
                    period: seen.period,
                    limit: seen.limit,
                    seen_at: now,
                    remaining: seen.remaining,
                    resets_at: seen.resets_at,
                }),
            }
        }
        let is = data.blocked(who, &[], now).is_some();
        drop(data);
        self.save_soon();
        is && !was
    }

    /// Learns the limit a 429 names and says how long the model should rest: until the limit
    /// starts again when it is a daily one, else what the provider asked for (`told`). Called by
    /// `Router::failed`.
    pub fn refused(
        self: &Arc<Self>,
        who: (&str, &str, &str),
        headers: &[(String, String)],
        body: &[u8],
        told: Option<Duration>,
        now: u64,
    ) -> Option<Duration> {
        let (entry, key, model) = who;
        let refusal = read_refusal(entry, model, headers, body, now);
        let told = told.or(refusal.wait);
        let mut until = None;
        let mut data = self.data();
        for (scope, unit, period, limit) in refusal.limits {
            if period == Period::Short {
                continue;
            }
            // Google says "retry in 34 s" for a daily limit too, so its own day counts.
            let resets_at = match told {
                Some(t) if entry != "google" => now.saturating_add(t.as_millis() as u64),
                _ => window(entry, period, now).1,
            };
            until = until.max(Some(resets_at));
            data.learn(Told {
                entry: entry.into(),
                key: key.into(),
                scope: Some(scope),
                unit,
                period,
                limit,
                seen_at: now,
                remaining: Some(0),
                resets_at: Some(resets_at),
            });
        }
        drop(data);
        if until.is_some() {
            self.save_soon();
        }
        until
            .map(|at| Duration::from_millis(at.saturating_sub(now)))
            .or(told)
    }

    /// Why Auto should skip this model on this key now, and until when.
    pub fn blocked(
        &self,
        who: (&str, &str, &str),
        own: &[OwnLimit],
        now: u64,
    ) -> Option<(&'static str, u64)> {
        self.data().blocked(who, own, now)
    }

    /// True when the provider said that the key's plan gives this model no quota at all. Believed
    /// for `LIMIT_AGE_MS`, so a changed plan is noticed. Called by `route::row_status`.
    pub fn not_in_plan(&self, who: (&str, &str, &str), now: u64) -> bool {
        self.data()
            .limits
            .iter()
            .any(|l| l.limit == 0 && l.covers(who) && !l.old(now))
    }

    /// The share left of the limit that is closest to being reached; None without a known one.
    pub fn left(&self, who: (&str, &str, &str), own: &[OwnLimit], now: u64) -> Option<f64> {
        let (entry, key, model) = who;
        let data = self.data();
        let told = data
            .limits
            .iter()
            .filter(|l| l.covers(who) && !l.old(now))
            .map(|l| data.told_limit(l, now));
        let own = own
            .iter()
            .filter(|o| in_scope(o.model.as_deref(), model))
            .flat_map(|o| {
                [Unit::Requests, Unit::Tokens]
                    .into_iter()
                    .filter_map(|unit| data.own_limit((entry, key), o, unit, now))
            });
        told.chain(own)
            .map(|l| {
                if l.limit == 0 {
                    0.0
                } else {
                    1.0 - (l.used as f64 / l.limit as f64).min(1.0)
                }
            })
            .min_by(f64::total_cmp)
    }

    /// OpenRouter's daily count of free requests, from its `GET /key`.
    pub fn learn_free_models(self: &Arc<Self>, entry: &str, key: &str, body: &[u8], now: u64) {
        let v: Value = serde_json::from_slice(body).unwrap_or_default();
        let daily = &v["data"]["free_model_daily_requests"];
        let Some(limit) = daily["limit"].as_u64() else {
            return;
        };
        self.data().learn(Told {
            entry: entry.into(),
            key: key.into(),
            scope: Some(FREE_MODELS.into()),
            unit: Unit::Requests,
            period: Period::Day,
            limit,
            seen_at: now,
            remaining: daily["remaining"].as_u64(),
            resets_at: Some(window(entry, Period::Day, now).1),
        });
        self.save_soon();
    }

    /// Claims asking a provider about a key: at most once in `every`.
    pub fn may_ask(&self, entry: &str, key: &str, every: Duration, now: u64) -> bool {
        let mut data = self.data();
        let last = data.asked.entry((entry.into(), key.into())).or_default();
        let may = now.saturating_sub(*last) >= every.as_millis() as u64;
        if may {
            *last = now;
        }
        may
    }

    /// Forgets the learned limits of a provider (it is being checked); the counts stay.
    pub fn forget_limits(self: &Arc<Self>, entry: &str) {
        let mut data = self.data();
        data.limits.retain(|l| l.entry != entry);
        data.waits.retain(|(e, _, _), _| e != entry);
        drop(data);
        self.save_soon();
    }

    /// Drops everything about a removed provider, or with `key` about one removed key.
    pub fn forget(self: &Arc<Self>, entry: &str, key: Option<&str>) {
        let keep = |e: &str, k: &str| e != entry || key.is_some_and(|key| key != k);
        let mut data = self.data();
        data.usage.retain(|(e, k, _), _| keep(e, k));
        data.limits.retain(|l| keep(&l.entry, &l.key));
        data.waits.retain(|(e, k, _), _| keep(e, k));
        drop(data);
        self.save_soon();
    }

    /// One key for the Quota tab: what each model used since `since`, and the limits now.
    pub fn view(&self, entry: &str, key: &str, own: &[OwnLimit], since: u64, now: u64) -> KeyUse {
        let data = self.data();
        let first = since / HOUR_MS;
        let mut counts: BTreeMap<&str, Count> = BTreeMap::new();
        for ((e, k, model), hours) in &data.usage {
            if e == entry && k == key {
                let total = sum(hours, first);
                if total != Count::default() {
                    counts.insert(model, total);
                }
            }
        }
        let limited = data
            .limits
            .iter()
            .filter(|l| l.entry == entry && l.key == key && !l.old(now))
            .filter_map(|l| l.scope.as_deref())
            .chain(own.iter().filter_map(|o| o.model.as_deref()));
        for model in limited.filter(|m| *m != FREE_MODELS) {
            counts.entry(model).or_default();
        }
        let mut models: Vec<ModelUse> = counts
            .into_iter()
            .map(|(model, count)| {
                let limit = |unit| data.limit((entry, key), Some(model), unit, own, now);
                let (request_limit, token_limit) = (limit(Unit::Requests), limit(Unit::Tokens));
                ModelUse {
                    model: model.to_string(),
                    requests: count.requests,
                    tokens: count.tokens,
                    resets_at: resets(&request_limit, &token_limit),
                    request_limit,
                    token_limit,
                    blocked_until: data.blocked((entry, key, model), own, now).map(|b| b.1),
                }
            })
            .collect();
        models.sort_by_key(|m| std::cmp::Reverse((m.requests, m.tokens)));
        KeyUse {
            request_limit: data.limit((entry, key), None, Unit::Requests, own, now),
            token_limit: data.limit((entry, key), None, Unit::Tokens, own, now),
            models,
        }
    }
}

/// When the first of two limits starts again.
pub fn resets(a: &Option<Limit>, b: &Option<Limit>) -> Option<u64> {
    [a, b]
        .into_iter()
        .filter_map(|l| l.as_ref()?.resets_at)
        .min()
}

fn owned((entry, key, model): (&str, &str, &str)) -> KeyModel {
    (entry.into(), key.into(), model.into())
}

fn sum(hours: &BTreeMap<u64, Count>, first: u64) -> Count {
    hours
        .range(first..)
        .fold(Count::default(), |a, (_, c)| Count {
            requests: a.requests.saturating_add(c.requests),
            tokens: a.tokens.saturating_add(c.tokens),
        })
}

fn in_scope(scope: Option<&str>, model: &str) -> bool {
    match scope {
        None => true,
        Some(FREE_MODELS) => model.ends_with(":free"),
        Some(s) => s == model,
    }
}

impl Told {
    fn covers(&self, (entry, key, model): (&str, &str, &str)) -> bool {
        self.entry == entry && self.key == key && in_scope(self.scope.as_deref(), model)
    }

    fn old(&self, now: u64) -> bool {
        now.saturating_sub(self.seen_at) > LIMIT_AGE_MS
    }

    /// `remaining` still says what is left.
    fn live(&self, now: u64) -> bool {
        self.remaining.is_some() && self.resets_at.is_some_and(|at| at > now)
    }
}

impl Data {
    fn learn(&mut self, told: Told) {
        let same = |l: &Told| {
            (&l.entry, &l.key, &l.scope, l.unit, l.period)
                == (&told.entry, &told.key, &told.scope, told.unit, told.period)
        };
        self.limits.retain(|l| !same(l) && !l.old(told.seen_at));
        self.limits.push(told);
    }

    /// What a key used in `scope` since `start`.
    fn counted(&self, entry: &str, key: &str, scope: Option<&str>, start: u64) -> Count {
        self.usage
            .iter()
            .filter(|((e, k, m), _)| e == entry && k == key && in_scope(scope, m))
            .map(|(_, hours)| sum(hours, start / HOUR_MS))
            .fold(Count::default(), |a, c| Count {
                requests: a.requests.saturating_add(c.requests),
                tokens: a.tokens.saturating_add(c.tokens),
            })
    }

    /// How much of a told limit is used: by the provider's word while that is live, else counted.
    fn used(&self, l: &Told, now: u64) -> u64 {
        if l.live(now) {
            return l.limit.saturating_sub(l.remaining.unwrap_or(0));
        }
        let start = window(&l.entry, l.period, now).0;
        self.counted(&l.entry, &l.key, l.scope.as_deref(), start)
            .of(l.unit)
    }

    fn told_limit(&self, l: &Told, now: u64) -> Limit {
        Limit {
            used: self.used(l, now),
            limit: l.limit,
            period: l.period,
            source: "provider",
            resets_at: Some(match l.resets_at {
                Some(at) if l.live(now) => at,
                _ => window(&l.entry, l.period, now).1,
            }),
        }
    }

    fn own_limit(
        &self,
        (entry, key): (&str, &str),
        o: &OwnLimit,
        unit: Unit,
        now: u64,
    ) -> Option<Limit> {
        let limit = match unit {
            Unit::Requests => o.requests,
            Unit::Tokens => o.tokens,
        }?;
        let (start, end) = window(entry, Period::Day, now);
        Some(Limit {
            used: self.counted(entry, key, o.model.as_deref(), start).of(unit),
            limit,
            period: Period::Day,
            source: "owner",
            resets_at: Some(end),
        })
    }

    /// The limit that is reached first, of those for exactly `model` (None: for the whole key,
    /// or all its free models).
    fn limit(
        &self,
        who: (&str, &str),
        model: Option<&str>,
        unit: Unit,
        own: &[OwnLimit],
        now: u64,
    ) -> Option<Limit> {
        let exact = |scope: Option<&str>| match model {
            Some(_) => scope == model,
            None => matches!(scope, None | Some(FREE_MODELS)),
        };
        self.limits
            .iter()
            .filter(|l| (l.entry.as_str(), l.key.as_str()) == who && l.unit == unit)
            .filter(|l| exact(l.scope.as_deref()) && !l.old(now))
            .map(|l| self.told_limit(l, now))
            .chain(
                own.iter()
                    .filter(|o| exact(o.model.as_deref()))
                    .filter_map(|o| self.own_limit(who, o, unit, now)),
            )
            .min_by_key(|l| l.limit.saturating_sub(l.used))
    }

    fn blocked(
        &self,
        who: (&str, &str, &str),
        own: &[OwnLimit],
        now: u64,
    ) -> Option<(&'static str, u64)> {
        let (entry, key, model) = who;
        let wait = self
            .waits
            .get(&owned(who))
            .filter(|at| **at > now)
            .map(|at| ("its limit is reached", *at));
        let told = self
            .limits
            .iter()
            .filter(|l| l.covers(who) && !l.old(now))
            .map(|l| ("its limit is reached", self.told_limit(l, now)));
        let own = own
            .iter()
            .filter(|o| in_scope(o.model.as_deref(), model))
            .flat_map(|o| {
                [Unit::Requests, Unit::Tokens]
                    .into_iter()
                    .filter_map(|unit| self.own_limit((entry, key), o, unit, now))
            })
            .map(|l| ("your limit is reached", l));
        told.chain(own)
            .filter(|(_, l)| l.used >= l.limit)
            .filter_map(|(why, l)| Some((why, l.resets_at?)))
            .chain(wait)
            .max_by_key(|(_, at)| *at)
    }
}

/// The start and end of the provider's current day or month: UTC, but Google's quota day starts
/// at midnight Pacific time.
fn window(entry: &str, period: Period, now: u64) -> (u64, u64) {
    let now = now as i64;
    if period == Period::Month {
        let (y, m, _) = civil(now.div_euclid(DAY_MS as i64));
        let next = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
        let at = |(y, m)| (days(y, m, 1) * DAY_MS as i64) as u64;
        return (at((y, m)), at(next));
    }
    let behind = |at: i64| {
        if entry == "google" {
            pacific_behind(at)
        } else {
            0
        }
    };
    let day = (now - behind(now)).div_euclid(DAY_MS as i64);
    // The offset at each midnight itself, for the two days a year it changes.
    let start = |day: i64| {
        let local = day * DAY_MS as i64;
        (local + behind(local + 8 * HOUR_MS as i64)) as u64
    };
    (start(day), start(day + 1))
}

/// How far US Pacific time is behind UTC, in ms: 7 h from the second Sunday of March to the first
/// Sunday of November (both at 2:00), else 8 h.
fn pacific_behind(at: i64) -> i64 {
    let hour = HOUR_MS as i64;
    let (y, _, _) = civil(at.div_euclid(DAY_MS as i64));
    // 1970-01-01 was a Thursday, so day 3 was a Sunday.
    let sunday_from = |day: i64| day + (3 - day).rem_euclid(7);
    let summer = sunday_from(days(y, 3, 8)) * DAY_MS as i64 + 10 * hour;
    let winter = sunday_from(days(y, 11, 1)) * DAY_MS as i64 + 9 * hour;
    if (summer..winter).contains(&at) {
        7 * hour
    } else {
        8 * hour
    }
}

/// Days since 1970-01-01 of a date.
pub(super) fn days(year: i64, month: i64, day: i64) -> i64 {
    // Years are counted from March, so the leap day is last.
    let y = if month <= 2 { year - 1 } else { year };
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    y.div_euclid(400) * 146_097 + doe - 719_468
}

/// The date of a day since 1970-01-01.
fn civil(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + z.div_euclid(146_097) * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1)
}

/// One limit as an answer's headers tell it.
#[derive(Debug, PartialEq, Eq)]
struct Seen {
    unit: Unit,
    period: Period,
    limit: u64,
    remaining: Option<u64>,
    resets_at: Option<u64>,
}

/// The `x-ratelimit-{limit,remaining,reset}-<unit>[-<period>]` headers. Without a period it is the
/// day for Groq's requests (its docs) and for a reset over an hour away, else a short one.
fn read_headers(entry: &str, headers: &[(String, String)], now: u64) -> Vec<Seen> {
    /// A unit and the period as written, with its limit, remaining and reset.
    type Group<'a> = ((Unit, Option<Period>), [Option<&'a str>; 3]);
    let mut found: Vec<Group> = Vec::new();
    for (name, value) in headers {
        let Some(rest) = name
            .strip_prefix("x-ratelimit-")
            .or_else(|| name.strip_prefix("ratelimit-"))
        else {
            continue;
        };
        let mut words = rest.split('-');
        let slot = match words.next() {
            Some("limit") => 0,
            Some("remaining") => 1,
            Some("reset") => 2,
            _ => continue,
        };
        let (mut unit, mut period, mut known) = (Unit::Requests, None, true);
        for word in words {
            match word {
                "requests" | "request" | "req" => unit = Unit::Requests,
                "tokens" | "token" => unit = Unit::Tokens,
                "minute" | "hour" | "second" => period = Some(Period::Short),
                "day" => period = Some(Period::Day),
                "month" => period = Some(Period::Month),
                _ => known = false,
            }
        }
        if !known {
            continue;
        }
        let at = found
            .iter()
            .position(|(k, _)| *k == (unit, period))
            .unwrap_or_else(|| {
                found.push(((unit, period), [None; 3]));
                found.len() - 1
            });
        found[at].1[slot] = Some(value.trim());
    }
    let number = |v: Option<&str>| {
        v.and_then(|v| v.replace(',', "").parse::<f64>().ok())
            .filter(|n| n.is_finite() && *n >= 0.0)
            .map(|n| n as u64)
    };
    found
        .into_iter()
        .filter_map(|((unit, period), [limit, remaining, reset])| {
            let wait = reset.and_then(|v| reset_value(v, now));
            let long = wait.is_some_and(|w| w.as_secs() > 3600);
            let period = period.unwrap_or(match (entry, unit) {
                ("groq", Unit::Requests) => Period::Day,
                _ if long => Period::Day,
                _ => Period::Short,
            });
            Some(Seen {
                unit,
                period,
                limit: number(limit).filter(|n| *n > 0)?,
                remaining: number(remaining),
                resets_at: wait.map(|w| now.saturating_add(w.as_millis() as u64)),
            })
        })
        .collect()
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Refusal {
    /// What the body asks to wait, for a provider that sends no header.
    wait: Option<Duration>,
    /// Scope, unit, period and limit of each quota the refusal names.
    limits: Vec<(String, Unit, Period, u64)>,
}

/// The quotas a 429 names: Google's error details, OpenRouter's free-models limit, or the sentence
/// Groq and OpenAI write ("... on tokens per day (TPD): Limit 100000, Used ...").
fn read_refusal(
    entry: &str,
    model: &str,
    headers: &[(String, String)],
    body: &[u8],
    now: u64,
) -> Refusal {
    let mut v: Value = serde_json::from_slice(body).unwrap_or_default();
    // Google wraps its errors in an array.
    if v.is_array() {
        v = v.get_mut(0).map(Value::take).unwrap_or_default();
    }
    let error = &v["error"];
    let text = error["message"].as_str().unwrap_or_default();
    let lower = text.to_ascii_lowercase();
    let no_quota = lower.contains("limit: 0,");
    let mut out = Refusal::default();
    for detail in error["details"].as_array().into_iter().flatten() {
        if let Some(delay) = detail["retryDelay"].as_str() {
            out.wait = reset_value(delay, now);
        }
        for q in detail["violations"].as_array().into_iter().flatten() {
            let Some(id) = q["quotaId"].as_str() else {
                continue;
            };
            let value = &q["quotaValue"];
            let limit = value
                .as_u64()
                .or_else(|| value.as_str().and_then(|s| s.parse().ok()))
                // Google leaves out a limit of 0 (the plan doesn't have the model) and only
                // says it in the sentence.
                .or_else(|| (value.is_null() && no_quota).then_some(0));
            let period = if id.contains("PerDay") {
                Period::Day
            } else {
                Period::Short
            };
            let unit = if id.contains("Token") {
                Unit::Tokens
            } else {
                Unit::Requests
            };
            if let Some(limit) = limit {
                out.limits.push((model.to_string(), unit, period, limit));
            }
        }
    }
    if out.wait.is_none() {
        out.wait = said_wait(&lower, now);
    }
    // Too many at once isn't a spent quota: the next free moment will do.
    if out.wait.is_none() && lower.contains("concurren") {
        out.wait = Some(BUSY_WAIT);
    }
    if entry == "openrouter" && lower.contains("free-models-per-day") {
        let from_body = &error["metadata"]["headers"]["X-RateLimit-Limit"];
        let limit = headers
            .iter()
            .find(|(k, _)| k == "x-ratelimit-limit")
            .map(|(_, v)| v.as_str())
            .or_else(|| from_body.as_str())
            .and_then(|v| v.trim().parse().ok())
            .or_else(|| from_body.as_u64());
        if let Some(limit) = limit {
            out.limits
                .push((FREE_MODELS.into(), Unit::Requests, Period::Day, limit));
        }
    } else if out.limits.is_empty()
        && let Some((unit, period, limit)) = named_limit(&lower)
    {
        out.limits.push((model.to_string(), unit, period, limit));
    }
    out
}

/// "... try again in 4m18s", "Please retry in 34.07s" (in lower case).
fn said_wait(text: &str, now: u64) -> Option<Duration> {
    ["try again in ", "retry in ", "retry after "]
        .iter()
        .find_map(|words| {
            let said = &text[text.find(words)? + words.len()..];
            let mut parts = said.split_whitespace();
            let first = parts.next()?.trim_end_matches(['.', ',', ')']);
            // "30 seconds" and "2 minutes", else a span such as "4m18s".
            let unit = parts.next().and_then(|u| {
                [("sec", "s"), ("min", "m"), ("hour", "h")]
                    .iter()
                    .find(|(long, _)| u.starts_with(long))
            });
            match unit {
                Some((_, short)) => reset_value(&format!("{first}{short}"), now),
                None => reset_value(first, now),
            }
        })
}

/// "... on requests per day (RPD): limit 1,000, used 1000 ..." (in lower case).
fn named_limit(text: &str) -> Option<(Unit, Period, u64)> {
    let (at, unit) = [
        ("requests per ", Unit::Requests),
        ("tokens per ", Unit::Tokens),
    ]
    .iter()
    .find_map(|(words, unit)| Some((text.find(words)? + words.len(), *unit)))?;
    let rest = &text[at..];
    let period = if rest.starts_with("day") {
        Period::Day
    } else if rest.starts_with("month") {
        Period::Month
    } else {
        Period::Short
    };
    let after = &rest[rest.find("limit")? + "limit".len()..];
    let digits: String = after
        .trim_start_matches([' ', ':'])
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == ',')
        .filter(char::is_ascii_digit)
        .collect();
    Some((unit, period, digits.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const WHO: (&str, &str, &str) = ("groq", "k", "llama");

    fn at(y: i64, m: i64, d: i64, hour: i64) -> u64 {
        (days(y, m, d) * DAY_MS as i64 + hour * HOUR_MS as i64) as u64
    }
    fn quota() -> (tempfile::TempDir, Arc<Quota>) {
        let dir = tempfile::tempdir().unwrap();
        let q = Quota::load(dir.path());
        (dir, q)
    }
    fn headers(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }
    /// A Google 429 as its OpenAI-compatible address sends it.
    fn google(quota_id: &str, value: &str) -> Vec<u8> {
        json!([{"error": {"code": 429, "status": "RESOURCE_EXHAUSTED", "message": "You exceeded your current quota.", "details": [
            {"@type": "type.googleapis.com/google.rpc.QuotaFailure", "violations": [{"quotaMetric": "generate_content_free_tier_requests", "quotaId": quota_id, "quotaValue": value}]},
            {"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "34s"}
        ]}}])
        .to_string()
        .into_bytes()
    }

    #[test]
    fn a_providers_day_is_utc_and_googles_is_pacific() {
        let noon = at(2026, 12, 28, 12);
        assert_eq!(
            window("groq", Period::Day, noon),
            (at(2026, 12, 28, 0), at(2026, 12, 29, 0))
        );
        assert_eq!(
            window("google", Period::Day, noon),
            (at(2026, 12, 28, 8), at(2026, 12, 29, 8))
        );
        assert_eq!(
            window("google", Period::Day, at(2026, 7, 1, 6)),
            (at(2026, 6, 30, 7), at(2026, 7, 1, 7))
        );
        // The clocks change on 2026-03-08 and 2026-11-01: a day of 23 and one of 25 hours.
        assert_eq!(
            window("google", Period::Day, at(2026, 3, 8, 20)),
            (at(2026, 3, 8, 8), at(2026, 3, 9, 7))
        );
        assert_eq!(
            window("google", Period::Day, at(2026, 11, 1, 20)),
            (at(2026, 11, 1, 7), at(2026, 11, 2, 8))
        );
        assert_eq!(
            window("x", Period::Month, at(2026, 12, 28, 1)),
            (at(2026, 12, 1, 0), at(2027, 1, 1, 0))
        );
        for day in [-800, 0, 59, 20_000, 20_800] {
            let (y, m, d) = civil(day);
            assert_eq!(days(y, m, d), day);
        }
    }

    #[test]
    fn a_header_that_says_nothing_is_left_makes_auto_skip_until_the_reset() {
        let (_dir, q) = quota();
        let now = at(2026, 12, 28, 12);
        let left = |n: &str| {
            headers(&[
                ("x-ratelimit-limit-requests", "1000"),
                ("x-ratelimit-remaining-requests", n),
                ("x-ratelimit-reset-requests", "2m"),
                ("x-ratelimit-limit-tokens", "6000"),
                ("x-ratelimit-remaining-tokens", "5900"),
                ("x-ratelimit-reset-tokens", "1s"),
            ])
        };
        assert!(!q.answered(WHO, 50, &left("1"), now));
        let view = q.view("groq", "k", &[], now, now);
        let limit = view.models[0].request_limit.clone().unwrap();
        assert_eq!((limit.used, limit.limit), (999, 1000));
        assert_eq!(
            view.models[0].token_limit, None,
            "a minute's limit isn't shown"
        );
        assert!(q.answered(WHO, 50, &left("0"), now), "newly blocked");
        assert_eq!(
            q.blocked(WHO, &[], now),
            Some(("its limit is reached", now + 120_000))
        );
        assert_eq!(q.blocked(("groq", "k", "other"), &[], now), None);
        assert_eq!(q.blocked(("groq", "k2", "llama"), &[], now), None);
        assert_eq!(q.blocked(WHO, &[], now + 121_000), None);
    }

    #[test]
    fn an_empty_minute_is_waited_for_and_not_saved() {
        let (dir, q) = quota();
        let now = at(2026, 12, 28, 12);
        let h = headers(&[
            ("x-ratelimit-limit-requests-minute", "30"),
            ("x-ratelimit-remaining-requests-minute", "0"),
            ("x-ratelimit-reset-requests-minute", "20"),
        ]);
        assert!(q.answered(("cerebras", "k", "m"), 1, &h, now));
        assert_eq!(
            q.blocked(("cerebras", "k", "m"), &[], now),
            Some(("its limit is reached", now + 20_000))
        );
        q.save();
        let again = Quota::load(dir.path());
        assert_eq!(again.blocked(("cerebras", "k", "m"), &[], now), None);
        assert_eq!(
            again.view("cerebras", "k", &[], now, now).models[0].requests,
            1
        );
    }

    /// Google names a daily limit only when it is reached: the next day it is known in advance.
    #[test]
    fn googles_daily_limit_is_learned_from_one_refusal() {
        let (dir, q) = quota();
        let who = ("google", "k", "gemini-flash");
        let now = at(2026, 12, 28, 20);
        let body = google("GenerateRequestsPerDayPerProjectPerModel-FreeTier", "3");
        let rest = q.refused(who, &[], &body, None, now).unwrap();
        assert_eq!(
            rest,
            Duration::from_secs(12 * 3600),
            "its midnight, not 34 s"
        );
        q.save();
        let q = Quota::load(dir.path());
        let tomorrow = at(2026, 12, 29, 9);
        for used in 0..3 {
            assert_eq!(q.blocked(who, &[], tomorrow), None, "{used}");
            q.answered(who, 10, &[], tomorrow);
        }
        assert_eq!(
            q.blocked(who, &[], tomorrow),
            Some(("its limit is reached", at(2026, 12, 30, 8)))
        );
        // An answer past it proves it wrong, and an old one is forgotten.
        assert!(!q.answered(who, 10, &[], tomorrow));
        assert_eq!(q.blocked(who, &[], tomorrow), None);
        q.refused(who, &[], &body, None, now);
        assert_eq!(q.blocked(who, &[], now + 8 * DAY_MS), None);
    }

    #[test]
    fn a_minutes_refusal_rests_as_long_as_the_provider_asks() {
        let (_dir, q) = quota();
        let body = google("GenerateRequestsPerMinutePerProjectPerModel-FreeTier", "10");
        let who = ("google", "k", "m");
        let now = at(2026, 12, 28, 20);
        assert_eq!(
            q.refused(who, &[], &body, None, now),
            Some(Duration::from_secs(34))
        );
        assert!(q.view("google", "k", &[], now, now).models.is_empty());
    }

    #[test]
    fn a_plan_without_the_model_is_skipped_from_then_on() {
        let (_dir, q) = quota();
        let who = ("google", "k", "pro");
        let now = at(2026, 12, 28, 20);
        let body = google("GenerateRequestsPerDayPerProjectPerModel-FreeTier", "0");
        q.refused(who, &[], &body, None, now);
        assert!(q.blocked(who, &[], now + 2 * DAY_MS).is_some());
        assert!(q.not_in_plan(who, now + 2 * DAY_MS));
        assert!(!q.not_in_plan(who, now + 8 * DAY_MS), "asked again");

        // What Google really sends: the 0 only in the sentence.
        let who = ("google", "k", "neon");
        let body = json!([{"error": {"code": 429,
        "message": "You exceeded your current quota.\n* Quota exceeded for metric: free_tier_requests, limit: 0, model: neon\nPlease retry in 5h4m45.3s.",
        "details": [
            {"@type": "type.googleapis.com/google.rpc.QuotaFailure", "violations": [
                {"quotaId": "GenerateRequestsPerMinutePerProjectPerModel-FreeTier"},
                {"quotaId": "GenerateRequestsPerDayPerProjectPerModel-FreeTier"},
            ]},
            {"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "18285s"},
        ]}}]);
        q.refused(who, &[], body.to_string().as_bytes(), None, now);
        assert!(q.not_in_plan(who, now));
        assert!(q.blocked(who, &[], now + 2 * DAY_MS).is_some());
    }

    #[test]
    fn limits_in_a_sentence_are_read() {
        let groq = "Rate limit reached for model `x` in organization `org_1` on tokens per day (TPD): Limit 100,000, Used 99999, Requested 300. Please try again in 4m18s.";
        let read = |text: &str| named_limit(&text.to_ascii_lowercase());
        assert_eq!(read(groq), Some((Unit::Tokens, Period::Day, 100_000)));
        assert_eq!(
            read("Rate limit reached for gpt on requests per min (RPM): Limit 3, Used 3"),
            Some((Unit::Requests, Period::Short, 3))
        );
        for odd in [
            "",
            "requests per day",
            "tokens per day: limit soon",
            "slow down",
        ] {
            assert_eq!(read(odd), None, "{odd}");
        }
        let (_dir, q) = quota();
        let now = at(2026, 12, 28, 12);
        let body = json!({"error": {"message": groq}}).to_string();
        let told = Some(Duration::from_secs(258));
        assert_eq!(q.refused(WHO, &[], body.as_bytes(), told, now), told);
        let view = q.view("groq", "k", &[], now, now);
        assert_eq!(view.models[0].token_limit.as_ref().unwrap().limit, 100_000);
    }

    #[test]
    fn a_wait_in_the_text_counts_and_too_many_at_once_is_short() {
        let wait = |message: &str| {
            let body = json!({"error": {"message": message}}).to_string();
            read_refusal("x", "m", &[], body.as_bytes(), 0)
                .wait
                .map(|w| w.as_secs())
        };
        assert_eq!(wait("Slow down. Please try again in 4m18s."), Some(258));
        assert_eq!(wait("Please retry in 34.07s."), Some(34));
        assert_eq!(wait("Try again in 2 minutes"), Some(120));
        assert_eq!(wait("Too many concurrent requests"), Some(5));
        assert_eq!(wait("Try again in a while"), None);
        assert_eq!(wait("Limit of 30 reached"), None);
    }

    #[test]
    fn openrouters_free_models_share_one_limit() {
        let (_dir, q) = quota();
        let now = at(2026, 12, 28, 12);
        let body = json!({"data": {"free_model_daily_requests": {"used": 49, "limit": 50, "remaining": 1}}});
        q.learn_free_models("openrouter", "k", body.to_string().as_bytes(), now);
        let (a, b) = (("openrouter", "k", "a:free"), ("openrouter", "k", "b:free"));
        assert_eq!(q.blocked(a, &[], now), None);
        let body = json!({"error": {"message": "Rate limit exceeded: free-models-per-day.", "metadata": {"headers": {"X-RateLimit-Limit": "50"}}}});
        q.refused(a, &[], body.to_string().as_bytes(), None, now);
        assert!(q.blocked(b, &[], now).is_some());
        assert_eq!(q.blocked(("openrouter", "k", "paid"), &[], now), None);
        let view = q.view("openrouter", "k", &[], now, now);
        assert_eq!(view.request_limit.unwrap().used, 50);
        q.learn_free_models("openrouter", "k", b"{}", now);
    }

    #[test]
    fn an_own_limit_counts_a_model_or_the_whole_key() {
        let (_dir, q) = quota();
        let now = at(2026, 12, 28, 12);
        q.answered(WHO, 600, &[], now);
        q.answered(("groq", "k", "other"), 600, &[], now);
        let own = |model: Option<&str>, requests, tokens| {
            [OwnLimit {
                model: model.map(str::to_string),
                requests,
                tokens,
            }]
        };
        assert_eq!(
            q.blocked(WHO, &own(Some("llama"), None, Some(1000)), now),
            None
        );
        assert_eq!(
            q.blocked(WHO, &own(None, None, Some(1000)), now),
            Some(("your limit is reached", at(2026, 12, 29, 0)))
        );
        let limits = own(Some("llama"), Some(1), None);
        assert!(q.blocked(WHO, &limits, now).is_some());
        assert!(q.blocked(("groq", "k", "other"), &limits, now).is_none());
        let view = q.view("groq", "k", &limits, now, now);
        let shown = view.models.iter().find(|m| m.model == "llama").unwrap();
        assert_eq!(shown.request_limit.as_ref().unwrap().source, "owner");
    }

    #[test]
    fn forgetting_a_key_or_a_provider() {
        let (_dir, q) = quota();
        let now = at(2026, 12, 28, 12);
        for key in ["a", "b"] {
            q.answered(("groq", key, "m"), 1, &[], now);
        }
        let seen = |key| q.view("groq", key, &[], 0, now).models.len();
        q.forget("groq", Some("a"));
        assert_eq!((seen("a"), seen("b")), (0, 1));
        q.forget("groq", None);
        assert_eq!(seen("b"), 0);
        assert!(q.may_ask("groq", "b", Duration::from_secs(60), now));
        assert!(!q.may_ask("groq", "b", Duration::from_secs(60), now + 1000));
    }
}
