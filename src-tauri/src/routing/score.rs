//! Which model Central API picks (T-195): a score from public quality tests, how reliably and fast
//! a model answered the owner, and the quota it has left. Also which model a conversation is on,
//! and the request sizes a model refused. Counts are kept in `<app data>/api-scores.json`: model
//! names and numbers, never text. Used by `Router::ranked` and `relay`.

use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::store::io::JsonFile;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// Days of requests that count, each worth half of what it was two days before.
const DAYS: u64 = 7;
const HALF_LIFE_DAYS: f64 = 2.0;
/// An unmeasured model's reliability and speed, and how many requests that guess weighs.
const START_RELIABILITY: f64 = 0.7;
const START_SPEED: f64 = 0.5;
/// Below this reliability the whole score falls with it, so a good public result can't keep a
/// model that mostly fails near the top.
const LOW_RELIABILITY: f64 = 0.6;
const START_WEIGHT: f64 = 3.0;
/// The quality of a model without a public score: below the middle, so a tested one goes first.
const UNKNOWN_QUALITY: f64 = 0.2;
/// Fewer requests than this and a model counts as unmeasured.
const MEASURED: f64 = 3.0;
/// Below this share of quota left the score falls, down to half.
const LOW_QUOTA: f64 = 0.2;
/// A conversation keeps its model this long after its last answer.
const STICKY_MS: u64 = 2 * 60 * 60 * 1000;
const MAX_CONVERSATIONS: usize = 500;
/// One new conversation in this many tries an unmeasured model that scores nearly as well.
const EXPLORE_ONE_IN: u64 = 10;
const EXPLORE_WITHIN: f64 = 0.15;
/// How old the public scores get before they are read again.
const QUALITY_AGE_MS: u64 = DAY_MS;
const SAVE_DELAY: Duration = Duration::from_secs(3);

/// How Central API picks its model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Best,
    Fastest,
    /// The owner's list, from the top.
    Order,
}

impl Mode {
    /// Quality, reliability, speed.
    fn weights(self) -> [f64; 3] {
        match self {
            Mode::Fastest => [0.15, 0.25, 0.6],
            _ => [0.5, 0.3, 0.2],
        }
    }
}

/// One model's requests of a day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Day {
    ok: u32,
    failed: u32,
    /// Time to the first words, summed over `waits` answers.
    wait_ms: u64,
    waits: u32,
    /// Tokens written, and the time that took.
    tokens: u64,
    write_ms: u64,
}

/// Public test results, as shares of the best listed model.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
struct Quality {
    general: Option<f64>,
    coding: Option<f64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Saved {
    /// By `<entry>/<model>`, then days since the epoch.
    stats: BTreeMap<String, BTreeMap<u64, Day>>,
    quality: BTreeMap<String, Quality>,
    quality_at: Option<u64>,
}

struct Conversation {
    model: String,
    at: u64,
}

#[derive(Default)]
struct Data {
    saved: Saved,
    conversations: HashMap<u64, Conversation>,
    /// The smallest request, in estimated tokens, each model said was too large.
    too_large: HashMap<String, u64>,
    /// When the public scores were last asked for, also when that failed.
    quality_asked: u64,
}

/// A model that could answer, for `rank`.
pub struct Choice<'a> {
    pub entry: &'a str,
    pub model: &'a str,
    pub quota_left: Option<f64>,
}

/// A model's score and its parts, each 0 to 1; None where nothing is known or measured.
#[derive(Debug, Clone, PartialEq)]
pub struct Score {
    pub quality: Option<f64>,
    pub reliability: Option<f64>,
    pub speed: Option<f64>,
    pub total: f64,
}

pub struct Scores {
    file: JsonFile,
    data: Mutex<Data>,
    /// A save is waiting to start.
    saving: AtomicBool,
    /// Held while the file is written, so an older state never lands on a newer one.
    writing: Mutex<()>,
}

impl Scores {
    pub fn load(data_dir: &Path) -> Arc<Self> {
        let (file, saved) = JsonFile::open::<Saved>(data_dir.join("api-scores.json"));
        Arc::new(Self {
            file,
            data: Mutex::new(Data {
                saved,
                ..Data::default()
            }),
            saving: AtomicBool::new(false),
            writing: Mutex::default(),
        })
    }

    fn data(&self) -> MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self) {
        let _writing = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        self.saving.store(false, Ordering::SeqCst);
        let value = serde_json::to_value(&self.data().saved);
        // A failed save only loses the last requests; the next one writes them all again.
        let _ = value.map(|v| self.file.save(&v));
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

    fn note(self: &Arc<Self>, entry: &str, model: &str, now: u64, f: impl FnOnce(&mut Day)) {
        let today = now / DAY_MS;
        let mut data = self.data();
        let days = data
            .saved
            .stats
            .entry(format!("{entry}/{model}"))
            .or_default();
        f(days.entry(today).or_default());
        *days = days.split_off(&today.saturating_sub(DAYS));
        drop(data);
        self.save_soon();
    }

    /// An answer: how long until its first words (None when it came in one piece), what it wrote
    /// and how long the writing took. Called by `relay`.
    pub fn answered(
        self: &Arc<Self>,
        entry: &str,
        model: &str,
        wait: Option<Duration>,
        tokens: u64,
        writing: Duration,
        now: u64,
    ) {
        self.note(entry, model, now, |d| {
            d.ok = d.ok.saturating_add(1);
            if let Some(wait) = wait {
                d.wait_ms = d.wait_ms.saturating_add(wait.as_millis() as u64);
                d.waits = d.waits.saturating_add(1);
            }
            // A few tokens say nothing about speed.
            if tokens >= 20 {
                d.tokens = d.tokens.saturating_add(tokens);
                d.write_ms = d.write_ms.saturating_add(writing.as_millis() as u64);
            }
        });
    }

    /// The model failed or rejected a request. Called by `relay`.
    pub fn failed(self: &Arc<Self>, entry: &str, model: &str, now: u64) {
        self.note(entry, model, now, |d| d.failed = d.failed.saturating_add(1));
    }

    /// True when the model answered in the days that are kept. Called by `route::row_status`.
    pub fn has_answered(&self, entry: &str, model: &str) -> bool {
        self.data()
            .saved
            .stats
            .get(&format!("{entry}/{model}"))
            .is_some_and(|days| days.values().any(|d| d.ok > 0))
    }

    /// The model said a request of about `tokens` is too large.
    pub fn too_large(&self, entry: &str, model: &str, tokens: u64) {
        let mut data = self.data();
        let limit = data
            .too_large
            .entry(format!("{entry}/{model}"))
            .or_insert(tokens);
        *limit = tokens.min(*limit);
    }

    /// False for a request as large as one the model refused.
    pub fn fits(&self, entry: &str, model: &str, tokens: u64) -> bool {
        self.data()
            .too_large
            .get(&format!("{entry}/{model}"))
            .is_none_or(|limit| tokens < *limit)
    }

    /// Keeps a conversation on the model that just answered it.
    pub fn stick(&self, conversation: u64, entry: &str, model: &str, now: u64) {
        let mut data = self.data();
        let all = &mut data.conversations;
        if all.len() >= MAX_CONVERSATIONS {
            all.retain(|_, c| now.saturating_sub(c.at) < STICKY_MS);
            let oldest = all.iter().min_by_key(|(_, c)| c.at).map(|(id, _)| *id);
            if all.len() >= MAX_CONVERSATIONS
                && let Some(id) = oldest
            {
                all.remove(&id);
            }
        }
        let model = format!("{entry}/{model}");
        all.insert(conversation, Conversation { model, at: now });
    }

    /// Drops what is known about a removed provider's models.
    pub fn forget(self: &Arc<Self>, entry: &str) {
        let prefix = format!("{entry}/");
        let mut data = self.data();
        data.saved.stats.retain(|k, _| !k.starts_with(&prefix));
        data.conversations
            .retain(|_, c| !c.model.starts_with(&prefix));
        data.too_large.retain(|k, _| !k.starts_with(&prefix));
        drop(data);
        self.save_soon();
    }

    /// A model's public quality, 0 without one. For which model a check asks first.
    pub fn public_quality(&self, model: &str) -> f64 {
        self.data().quality(model, false).unwrap_or(0.0)
    }

    /// When the public scores were read, in ms since the epoch.
    pub fn quality_at(&self) -> Option<u64> {
        self.data().saved.quality_at
    }

    /// Claims reading the public scores: when they are a day old, an hour after a failed try.
    pub fn may_read_quality(&self, now: u64) -> bool {
        let mut data = self.data();
        let old = data
            .saved
            .quality_at
            .is_none_or(|at| now.saturating_sub(at) >= QUALITY_AGE_MS);
        let may = old && now.saturating_sub(data.quality_asked) >= DAY_MS / 24;
        if may {
            data.quality_asked = now;
        }
        may
    }

    /// Takes the test results out of OpenRouter's public model list. True when there were any.
    pub fn learn_quality(self: &Arc<Self>, body: &[u8], now: u64) -> bool {
        let quality = parse_quality(body);
        if quality.is_empty() {
            return false;
        }
        let mut data = self.data();
        data.saved.quality = quality;
        data.saved.quality_at = Some(now);
        drop(data);
        self.save_soon();
        true
    }

    /// The score of each option, in the order given.
    pub fn scores(&self, mode: Mode, options: &[Choice], tools: bool, now: u64) -> Vec<Score> {
        let data = self.data();
        let [w_quality, w_reliability, w_speed] = mode.weights();
        options
            .iter()
            .map(|o| {
                let quality = data.quality(o.model, tools);
                let (reliability, speed) = data.measured(o.entry, o.model, now);
                let total = w_quality * quality.unwrap_or(UNKNOWN_QUALITY)
                    + w_reliability * reliability.0
                    + w_speed * speed.0;
                let left = o.quota_left.unwrap_or(1.0).clamp(0.0, 1.0);
                let quota = 0.5 + 0.5 * (left / LOW_QUOTA).min(1.0);
                Score {
                    quality,
                    reliability: reliability.1.then_some(reliability.0),
                    speed: speed.1.then_some(speed.0),
                    total: total * quota * (reliability.0 / LOW_RELIABILITY).min(1.0),
                }
            })
            .collect()
    }

    /// The options as indexes, the one to try first in front: the conversation's own model, else
    /// now and then an unmeasured one that scores nearly as well, else the best.
    pub fn order(
        &self,
        options: &[Choice],
        scores: &[Score],
        conversation: Option<u64>,
        now: u64,
    ) -> Vec<usize> {
        let mut order: Vec<usize> = (0..options.len()).collect();
        // Stable: equal scores keep the providers' order.
        order.sort_by(|a, b| scores[*b].total.total_cmp(&scores[*a].total));
        let Some(id) = conversation else {
            return order;
        };
        let data = self.data();
        let own = data
            .conversations
            .get(&id)
            .filter(|c| now.saturating_sub(c.at) < STICKY_MS);
        let first = match own {
            Some(c) => order
                .iter()
                .position(|i| c.model == format!("{}/{}", options[*i].entry, options[*i].model)),
            None if id.is_multiple_of(EXPLORE_ONE_IN) => {
                let best = order.first().map_or(0.0, |i| scores[*i].total);
                order.iter().position(|i| {
                    scores[*i].reliability.is_none() && scores[*i].total >= best - EXPLORE_WITHIN
                })
            }
            None => None,
        };
        if let Some(at) = first {
            let i = order.remove(at);
            order.insert(0, i);
        }
        order
    }
}

impl Data {
    fn quality(&self, model: &str, tools: bool) -> Option<f64> {
        let q = names(model)
            .iter()
            .find_map(|n| self.saved.quality.get(n))?;
        if tools {
            q.coding.or(q.general)
        } else {
            q.general.or(q.coding)
        }
    }

    /// Reliability and speed, each with whether it was measured.
    fn measured(&self, entry: &str, model: &str, now: u64) -> ((f64, bool), (f64, bool)) {
        let today = now / DAY_MS;
        let [
            mut ok,
            mut failed,
            mut wait,
            mut waits,
            mut tokens,
            mut writing,
        ] = [0.0; 6];
        let days = self.saved.stats.get(&format!("{entry}/{model}"));
        for (day, d) in days.into_iter().flatten() {
            let age = today.saturating_sub(*day);
            if age > DAYS {
                continue;
            }
            let w = 0.5f64.powf(age as f64 / HALF_LIFE_DAYS);
            ok += w * f64::from(d.ok);
            failed += w * f64::from(d.failed);
            wait += w * d.wait_ms as f64;
            waits += w * f64::from(d.waits);
            tokens += w * d.tokens as f64;
            writing += w * d.write_ms as f64;
        }
        let asked = ok + failed;
        let reliability = (ok + START_RELIABILITY * START_WEIGHT) / (asked + START_WEIGHT);
        // Half marks for first words after 1.5 s, and for 60 tokens a second.
        let start = (waits > 0.0).then_some(1.0 / (1.0 + wait / waits / 1500.0));
        let rate = (writing > 0.0).then(|| {
            let rate = tokens / (writing / 1000.0);
            rate / (rate + 60.0)
        });
        let speed = match (start, rate) {
            (Some(a), Some(b)) => Some(f64::midpoint(a, b)),
            (a, b) => a.or(b),
        };
        // A model that only fails is not a fast one.
        let speed = speed.map(|s| (s * ok + START_SPEED * START_WEIGHT) / (ok + START_WEIGHT));
        (
            (reliability, asked >= MEASURED),
            (
                speed.unwrap_or(START_SPEED),
                speed.is_some() && asked >= MEASURED,
            ),
        )
    }
}

/// The names a model may have in the public list, the exact one first: without the maker,
/// `:free`, and endings that say how it is served.
fn names(model: &str) -> Vec<String> {
    let last = model.rsplit('/').next().unwrap_or(model);
    let base = last.split(':').next().unwrap_or(last);
    let mut name: String = base.to_ascii_lowercase().replace(['.', '_', ' '], "-");
    let mut out = vec![name.clone()];
    const ENDINGS: [&str; 9] = [
        "-latest",
        "-preview",
        "-instruct",
        "-it",
        "-versatile",
        "-instant",
        "-fast",
        "-fp8",
        "-turbo",
    ];
    loop {
        let shorter = ENDINGS
            .iter()
            .find_map(|e| name.strip_suffix(e))
            .or_else(|| {
                // A date (2024-08-06) or build number.
                if let Some((at, _)) = name.rmatch_indices('-').nth(2)
                    && name[at + 1..].len() == 10
                    && name[at + 1..]
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b == b'-')
                {
                    return Some(&name[..at]);
                }
                let (head, tail) = name.rsplit_once('-')?;
                (tail.len() >= 4 && tail.bytes().all(|b| b.is_ascii_digit())).then_some(head)
            })
            .filter(|n| !n.is_empty())
            .map(str::to_string);
        let Some(shorter) = shorter else {
            return out;
        };
        out.push(shorter.clone());
        name = shorter;
    }
}

/// The public results in OpenRouter's model list, as shares of the best: the Artificial Analysis
/// indexes, and for a model without them its Design Arena rating (votes on what it built), put on
/// the same scale by the models that have both. When a name is listed twice the higher counts.
fn parse_quality(body: &[u8]) -> BTreeMap<String, Quality> {
    struct Row<'a> {
        id: &'a str,
        general: Option<f64>,
        coding: Option<f64>,
        arena: Option<f64>,
    }
    let root: Value = serde_json::from_slice(body).unwrap_or_default();
    let rows: Vec<Row> = root["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let tests = &m["benchmarks"]["artificial_analysis"];
            let number = |k: &str| tests[k].as_f64().filter(|n| n.is_finite() && *n > 0.0);
            Some(Row {
                id: m["id"].as_str()?,
                general: number("intelligence_index"),
                coding: number("coding_agent_index").or_else(|| number("coding_index")),
                arena: arena_rating(&m["benchmarks"]["design_arena"]),
            })
        })
        .collect();
    let best = |of: fn(&Row) -> Option<f64>| rows.iter().filter_map(of).fold(0.0, f64::max);
    let (best_general, best_coding) = (best(|r| r.general), best(|r| r.coding));
    let both: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r.arena?, r.general? / best_general)))
        .collect();
    let line = fit(&both);
    let higher = |a: Option<f64>, b: Option<f64>| a.into_iter().chain(b).reduce(f64::max);
    let mut out: BTreeMap<String, Quality> = BTreeMap::new();
    for r in rows {
        let (mut general, coding) = (
            r.general.map(|n| n / best_general),
            r.coding.map(|n| n / best_coding),
        );
        if general.is_none()
            && coding.is_none()
            && let (Some(arena), Some((slope, start))) = (r.arena, line)
        {
            // Never the top of the scale: it is an estimate.
            general = Some((slope * arena + start).clamp(0.1, 0.9));
        }
        if general.is_some() || coding.is_some() {
            let q = out.entry(names(r.id).swap_remove(0)).or_default();
            q.general = higher(q.general, general);
            q.coding = higher(q.coding, coding);
        }
    }
    out
}

/// A model's average Design Arena rating over what it built; pictures don't count.
fn arena_rating(list: &Value) -> Option<f64> {
    const PICTURES: [&str; 5] = ["image", "logo", "graphic", "video", "svg"];
    let ratings: Vec<f64> = list
        .as_array()?
        .iter()
        .filter(|r| {
            let category = r["category"].as_str().unwrap_or("image");
            !PICTURES.iter().any(|p| category.contains(p))
        })
        .filter_map(|r| r["elo"].as_f64())
        .collect();
    (!ratings.is_empty()).then(|| ratings.iter().sum::<f64>() / ratings.len() as f64)
}

/// The straight line through points (least squares) as slope and start; None with too few of
/// them, or when a higher rating wouldn't mean a better result.
fn fit(points: &[(f64, f64)]) -> Option<(f64, f64)> {
    const ENOUGH: usize = 5;
    if points.len() < ENOUGH {
        return None;
    }
    let n = points.len() as f64;
    let (mx, my) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), p| (x + p.0 / n, y + p.1 / n));
    let (mut top, mut bottom) = (0.0, 0.0);
    for (x, y) in points {
        top += (x - mx) * (y - my);
        bottom += (x - mx).powi(2);
    }
    let slope = top / bottom;
    (slope.is_finite() && slope > 0.0).then_some((slope, my - slope * mx))
}

/// What tells one conversation from another: a hash of its opening messages up to the first of
/// the owner's. None for a request without any. Called by `relay`.
pub fn conversation(body: &Value) -> Option<u64> {
    let list = body["messages"].as_array().or(body["input"].as_array());
    let mut hash = DefaultHasher::new();
    match list {
        Some(list) => {
            // Codex opens with user messages about the folder: its own prompt is the last of them.
            let start = list.iter().position(|m| m["role"] == "user")?;
            for m in list[start..].iter().take_while(|m| m["role"] == "user") {
                m["content"].to_string().hash(&mut hash);
            }
        }
        None => body["input"].as_str()?.hash(&mut hash),
    }
    Some(hash.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: u64 = 20_000 * DAY_MS;

    fn scores() -> (tempfile::TempDir, Arc<Scores>) {
        let dir = tempfile::tempdir().unwrap();
        let s = Scores::load(dir.path());
        (dir, s)
    }
    fn option(entry: &'static str, model: &'static str) -> Choice<'static> {
        Choice {
            entry,
            model,
            quota_left: None,
        }
    }
    fn list() -> Vec<u8> {
        let m = |id: &str, general: Value, coding: Value| json!({"id": id, "benchmarks": {"artificial_analysis": {"intelligence_index": general, "coding_index": coding}}});
        json!({"data": [
            m("google/gemini-3.5-flash", json!(60), json!(30)),
            m("openai/gpt-oss-120b:free", json!(30), json!(50)),
            m("x/top", json!(75), json!(null)),
            {"id": "x/untested", "benchmarks": {"design_arena": []}}, {"id": "x/odd"}
        ]})
        .to_string()
        .into_bytes()
    }

    #[test]
    fn names_match_across_providers() {
        assert_eq!(names("@cf/openai/gpt-oss-120b")[0], "gpt-oss-120b");
        assert_eq!(names("google/gemini-3.5-flash:free")[0], "gemini-3-5-flash");
        assert!(names("llama-3.3-70b-versatile").contains(&"llama-3-3-70b".to_string()));
        assert!(names("gemini-3-flash-preview-0514").contains(&"gemini-3-flash".to_string()));
        assert_eq!(names("gpt-4o-2024-08-06").last().unwrap(), "gpt-4o");
        assert_eq!(names("-it").last().unwrap(), "-it");
        assert_eq!(names(""), [""]);
    }

    #[test]
    fn quality_comes_from_the_public_tests_and_fits_the_task() {
        let (dir, s) = scores();
        assert!(!s.learn_quality(b"{}", NOW));
        assert!(s.learn_quality(&list(), NOW));
        let of = |model, tools| s.scores(Mode::Best, &[option("e", model)], tools, NOW)[0].quality;
        assert_eq!(of("gemini-3.5-flash", false), Some(0.8));
        assert_eq!(of("gemini-3.5-flash", true), Some(0.6));
        assert_eq!(of("@cf/openai/gpt-oss-120b", true), Some(1.0));
        assert_eq!(
            of("top", true),
            Some(1.0),
            "no coding result: the general one"
        );
        assert_eq!(of("untested", false), None);
        s.save();
        assert_eq!(Scores::load(dir.path()).quality_at(), Some(NOW));
        assert!(!s.may_read_quality(NOW + 1000));
        assert!(s.may_read_quality(NOW + DAY_MS));
        assert!(!s.may_read_quality(NOW + DAY_MS + 1000), "asked just now");
    }

    #[test]
    fn votes_stand_in_for_missing_tests_on_the_same_scale() {
        let m = |id: &str, tested: Value, elo: u32| {
            json!({"id": id, "benchmarks": {"artificial_analysis": {"intelligence_index": tested},
                "design_arena": [{"category": "webapps", "elo": elo}, {"category": "logo", "elo": 9000}]}})
        };
        let mut data: Vec<Value> = (0..6)
            .map(|i| m(&format!("t{i}"), json!(20 + 10 * i), 1000 + 50 * i))
            .collect();
        data.push(m("voted", json!(null), 1100));
        data.push(m("poor", json!(null), 100));
        let read = |data: &[Value]| parse_quality(json!({"data": data}).to_string().as_bytes());
        let q = read(&data);
        assert!((q["voted"].general.unwrap() - 40.0 / 70.0).abs() < 1e-9);
        assert_eq!(q["poor"].general, Some(0.1));
        // Too few models with both to compare them.
        assert!(!read(&data[4..]).contains_key("voted"));
    }

    #[test]
    fn failures_and_waiting_lower_the_score_and_wear_off() {
        let (_dir, s) = scores();
        let both = [option("e", "good"), option("e", "bad")];
        let fresh = s.scores(Mode::Best, &both, false, NOW);
        assert_eq!(fresh[0], fresh[1]);
        assert_eq!(fresh[0].reliability, None);
        for _ in 0..10 {
            s.answered(
                "e",
                "good",
                Some(Duration::from_millis(300)),
                200,
                Duration::from_secs(1),
                NOW,
            );
            s.answered(
                "e",
                "bad",
                Some(Duration::from_secs(9)),
                200,
                Duration::from_secs(20),
                NOW,
            );
            s.failed("e", "bad", NOW);
        }
        let now = s.scores(Mode::Best, &both, false, NOW);
        assert!(now[0].total > fresh[0].total && now[1].total < fresh[1].total);
        assert!(now[0].speed > now[1].speed && now[0].reliability > Some(0.9));
        let later = s.scores(Mode::Best, &both, false, NOW + 6 * DAY_MS);
        assert!(later[1].total > now[1].total);
        let old = s.scores(Mode::Best, &both, false, NOW + 9 * DAY_MS);
        assert_eq!(old[1], fresh[1]);
    }

    /// Eight failures in a row (as `gemini-4-argon` had) outweigh the best public result; one
    /// doesn't.
    #[test]
    fn a_model_that_keeps_failing_falls_below_an_unknown_one() {
        let (_dir, s) = scores();
        s.learn_quality(&list(), NOW);
        let o = [option("x", "top"), option("e", "unknown")];
        s.failed("x", "top", NOW);
        let once = s.scores(Mode::Best, &o, false, NOW);
        assert!(once[0].total > once[1].total);
        for _ in 0..7 {
            s.failed("x", "top", NOW);
        }
        let often = s.scores(Mode::Best, &o, false, NOW);
        assert!(often[0].total < often[1].total / 1.5);
    }

    #[test]
    fn little_quota_left_halves_the_score_at_most() {
        let (_dir, s) = scores();
        let of = |left| {
            let o = [Choice {
                quota_left: left,
                ..option("e", "m")
            }];
            s.scores(Mode::Best, &o, false, NOW)[0].total
        };
        let full = of(None);
        assert_eq!(of(Some(0.2)), full);
        assert!((of(Some(0.1)) - full * 0.75).abs() < 1e-9);
        assert!((of(Some(0.0)) - full * 0.5).abs() < 1e-9);
    }

    #[test]
    fn a_conversation_stays_on_its_model_and_some_new_ones_try_another() {
        let (_dir, s) = scores();
        s.learn_quality(&list(), NOW);
        let options = [
            option("a", "gpt-oss-120b"),
            option("b", "top"),
            option("c", "new"),
        ];
        for _ in 0..5 {
            s.answered("b", "top", None, 100, Duration::from_secs(2), NOW);
        }
        let order = |id, now| {
            let scored = s.scores(Mode::Best, &options, false, NOW);
            s.order(&options, &scored, id, now)
        };
        assert_eq!(order(None, NOW)[0], 1);
        assert_eq!(order(Some(7), NOW)[0], 1);
        s.stick(7, "a", "gpt-oss-120b", NOW);
        assert_eq!(order(Some(7), NOW), [0, 1, 2]);
        assert_eq!(order(Some(7), NOW + STICKY_MS)[0], 1);
        // Nobody unmeasured is close enough here, then somebody is.
        assert_eq!(order(Some(10), NOW)[0], 1);
        let close = [option("b", "top"), option("d", "top")];
        let scored = s.scores(Mode::Best, &close, false, NOW);
        assert_eq!(s.order(&close, &scored, Some(10), NOW)[0], 1);
        assert_eq!(s.order(&close, &scored, Some(11), NOW)[0], 0);
        for id in 0..2 * MAX_CONVERSATIONS as u64 {
            s.stick(id, "a", "m", NOW + id);
        }
        assert!(s.data().conversations.len() <= MAX_CONVERSATIONS);
    }

    #[test]
    fn a_refused_size_is_remembered_and_a_provider_forgotten() {
        let (_dir, s) = scores();
        s.too_large("groq", "m", 9000);
        s.too_large("groq", "m", 12_000);
        assert!(s.fits("groq", "m", 8999) && !s.fits("groq", "m", 9000));
        assert!(s.fits("groq", "other", 99_999));
        s.failed("groq", "m", NOW);
        s.forget("groq");
        assert!(s.fits("groq", "m", 9000));
        assert!(s.data().saved.stats.is_empty());
    }

    #[test]
    fn conversations_are_told_apart_by_how_they_open() {
        let chat = |first: &str, more: Value| {
            let mut m = vec![
                json!({"role": "system", "content": "s"}),
                json!({"role": "user", "content": first}),
            ];
            m.extend(more.as_array().unwrap().clone());
            conversation(&json!({"messages": m}))
        };
        let next = json!([{"role": "assistant", "content": "a"}, {"role": "user", "content": "b"}]);
        assert_eq!(chat("hi", json!([])), chat("hi", next));
        assert_ne!(chat("hi", json!([])), chat("ho", json!([])));
        assert_eq!(conversation(&json!({"messages": []})), None);
        assert!(conversation(&json!({"input": "hi"})).is_some());
        assert_eq!(conversation(&json!({})), None);
    }
}
