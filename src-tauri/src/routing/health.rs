//! What the router knows about each key and provider right now (T-193): whether a key works, how
//! long it rests after an error, and the model lists with their cache. Keys and rests are kept in
//! `<app data>/api-health.json`, so a restart forgets neither; the lists are read again. Keys are
//! named by entry and key id, never by value.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::route::{Failure, NO_CREDIT};
use crate::providers::now_ms;
use crate::store::io::JsonFile;

/// First rest after a 429 without `Retry-After`; doubled on each one in a row.
const FIRST_REST: Duration = Duration::from_secs(60);
const LONGEST_REST: Duration = Duration::from_secs(60 * 60);
/// The longest wait a provider's own headers are believed for.
const LONGEST_TOLD: Duration = Duration::from_secs(24 * 60 * 60);
/// Rest after a 5xx, a refused connection or a timeout.
const ERROR_REST: Duration = Duration::from_secs(30);
/// Rest of a model that took a request and said nothing: longer, as each try costs the wait again
/// and an agent sends a request per step.
const SILENT_REST: Duration = Duration::from_secs(10 * 60);
/// How long a model that needs payment isn't asked. Check asks at once.
const NO_CREDIT_REST: Duration = Duration::from_secs(60 * 60);
/// Sentinel model slot for all non-free models of a key on a provider that also lists free ones.
const PAID_MODELS: &str = "*paid";
/// A key's newer check time alone is saved this often.
const TIME_SAVE_MS: u64 = 10 * 60 * 1000;
const LIST_MAX_AGE: Duration = Duration::from_secs(600);
/// A failed read is kept this long, so being offline doesn't ask on every call.
const LIST_FAILED_AGE: Duration = Duration::from_secs(60);
/// Model ids with these in them aren't chat models.
const NOT_CHAT: [&str; 31] = [
    "whisper",
    "embed",
    "rerank",
    "moderation",
    "transcri",
    "guard",
    "tts",
    "dall-e",
    "stable-diffusion",
    "lyria",
    "imagen",
    "-image",
    "veo-",
    "sora-",
    // Google's: speech in and out, pictures, worlds, and agents with an API of their own.
    "-live",
    "native-audio",
    "nano-banana",
    "genie-",
    "computer-use",
    "-streaming-preview",
    "antigravity-",
    "gemini-decision",
    "gemini-robotics",
    "orpheus",
    // NVIDIA's: code completion, classifiers, pictures and translation.
    "starcoder",
    "gliner",
    "nvclip",
    "-detector",
    "riva-",
    "pplx-decider",
    "-decision-",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Working,
    Limited,
    Failed,
    Unchecked,
    Off,
}

/// A key's, entry's or Auto row's state as the UI shows it. Times in ms since the epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub detail: Option<String>,
    pub checked_at: Option<u64>,
    /// When a limited one is tried again.
    pub retry_at: Option<u64>,
}

#[derive(Default)]
struct Slot {
    /// Refused (401 or 403); stays until the key is edited or checked.
    refused: Option<String>,
    worked: bool,
    /// Why the last check couldn't say.
    note: Option<String>,
    checked_at: Option<u64>,
    rest_until: u64,
    rest_why: String,
    /// 429s in a row without a wait time.
    strikes: u32,
}

impl Slot {
    fn status(&self, now: u64) -> Status {
        let (state, detail, retry_at) = if let Some(why) = &self.refused {
            (State::Failed, Some(why.clone()), None)
        } else if self.rest_until > now {
            (
                State::Limited,
                Some(self.rest_why.clone()),
                // Paying brings it back, not waiting.
                (self.rest_why != NO_CREDIT).then_some(self.rest_until),
            )
        } else if self.worked {
            (State::Working, None, None)
        } else {
            (State::Unchecked, self.note.clone(), None)
        };
        Status {
            state,
            detail,
            checked_at: self.checked_at,
            retry_at,
        }
    }

    fn rest(&mut self, now: u64, wait: Duration, why: &str) {
        self.rest_until = now.saturating_add(wait.as_millis() as u64);
        self.rest_why = why.to_string();
    }
}

/// One model as a provider lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelInfo {
    pub id: String,
    pub context_window: Option<u64>,
    /// Whether it takes tools, when the list says.
    pub tools: Option<bool>,
    /// Listed with a price of zero.
    pub free: bool,
}

#[derive(Default)]
struct List {
    /// Bumped by `invalidate`, so a read started before it is thrown away.
    generation: u64,
    at: Option<Instant>,
    ok: bool,
    /// The last good list; kept when a later read fails.
    models: Option<Vec<ModelInfo>>,
    loading: bool,
}

impl List {
    fn fresh(&self) -> bool {
        let max = if self.ok {
            LIST_MAX_AGE
        } else {
            LIST_FAILED_AGE
        };
        self.at.is_some_and(|at| at.elapsed() < max)
    }
}

/// By entry, key and model; an empty model is the key itself. A model's slot only rests.
type SlotMap = HashMap<(String, String, String), Slot>;

/// A rest as it is saved: names and a reason, no secrets.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Rest {
    entry: String,
    key: String,
    model: String,
    until: u64,
    why: String,
}

/// What was last known of a key, as it is saved. Provider texts in it have the key taken out
/// (`route::scrub`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Known {
    entry: String,
    key: String,
    worked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refused: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    checked_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    keys: Vec<Known>,
    rests: Vec<Rest>,
}

impl Saved {
    /// Nothing worth writing changed: every answer moves a key's time, so that alone waits.
    fn same(&self, new: &Saved) -> bool {
        self.rests == new.rests
            && self.keys.len() == new.keys.len()
            && self.keys.iter().zip(&new.keys).all(|(a, b)| {
                b.checked_at.saturating_sub(a.checked_at) < TIME_SAVE_MS
                    && Known {
                        checked_at: b.checked_at,
                        ..a.clone()
                    } == *b
            })
    }
}

/// Keyless providers have one slot with an empty key id.
#[derive(Default)]
pub struct Health {
    /// Where keys and rests are kept, with what was last written; None in tests of this file.
    file: Option<(JsonFile, Mutex<Saved>)>,
    slots: Mutex<SlotMap>,
    lists: Mutex<HashMap<String, List>>,
}

impl Health {
    /// Opens what was known before the restart. Called by `Router::new`.
    pub fn load(data_dir: &std::path::Path) -> Self {
        let (file, mut saved) = JsonFile::open::<Saved>(data_dir.join("api-health.json"));
        let now = now_ms();
        let latest = now + LONGEST_TOLD.as_millis() as u64;
        // A time further away than any rest is a clock that was wrong.
        saved.rests.retain(|r| r.until > now && r.until <= latest);
        let mut slots = SlotMap::new();
        for k in &saved.keys {
            let slot = slots
                .entry((k.entry.clone(), k.key.clone(), String::new()))
                .or_default();
            slot.worked = k.worked;
            slot.refused = k.refused.clone();
            slot.note = k.note.clone();
            slot.checked_at = Some(k.checked_at.min(now));
        }
        for r in &saved.rests {
            let slot = slots
                .entry((r.entry.clone(), r.key.clone(), r.model.clone()))
                .or_default();
            slot.rest_until = r.until;
            slot.rest_why = r.why.clone();
        }
        Self {
            slots: Mutex::new(slots),
            lists: Mutex::default(),
            file: Some((file, Mutex::new(saved))),
        }
    }

    /// Writes keys and rests when they changed. Called after every change of a slot; the lock on
    /// what was last written keeps an older state from landing on a newer one.
    fn save(&self) {
        let Some((file, written)) = &self.file else {
            return;
        };
        let mut written = written.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_ms();
        let mut new = Saved::default();
        for ((entry, key, model), s) in self.slots().iter() {
            if model.is_empty()
                && let Some(checked_at) = s.checked_at
            {
                new.keys.push(Known {
                    entry: entry.clone(),
                    key: key.clone(),
                    worked: s.worked,
                    refused: s.refused.clone(),
                    note: s.note.clone(),
                    checked_at,
                });
            }
            if s.rest_until > now {
                new.rests.push(Rest {
                    entry: entry.clone(),
                    key: key.clone(),
                    model: model.clone(),
                    until: s.rest_until,
                    why: s.rest_why.clone(),
                });
            }
        }
        new.keys
            .sort_by(|a, b| (&a.entry, &a.key).cmp(&(&b.entry, &b.key)));
        new.rests
            .sort_by(|a, b| (&a.entry, &a.key, &a.model).cmp(&(&b.entry, &b.key, &b.model)));
        // One that ran out meanwhile is no reason to write.
        written.rests.retain(|r| r.until > now);
        if !written.same(&new) {
            // A failed save only costs a check or one more try of a resting model.
            let _ = file.save(&new);
            *written = new;
        }
    }

    fn slots(&self) -> MutexGuard<'_, SlotMap> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn lists(&self) -> MutexGuard<'_, HashMap<String, List>> {
        self.lists.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn status(&self, entry: &str, key: &str) -> Status {
        self.slot_status(entry, key, "")
    }

    fn slot_status(&self, entry: &str, key: &str, model: &str) -> Status {
        let now = now_ms();
        self.slots()
            .get(&(entry.to_string(), key.to_string(), model.to_string()))
            .map_or_else(|| Slot::default().status(now), |s| s.status(now))
    }

    /// Whether `entry`'s cached model list marks `model` as free, and whether any model in it is
    /// marked free. Releases `lists` before returning so callers never hold both locks at once.
    fn free_info(&self, entry: &str, model: &str) -> (bool, bool) {
        let lists = self.lists();
        let Some(list) = lists.get(entry).and_then(|l| l.models.as_ref()) else {
            return (false, false);
        };
        let any_free = list.iter().any(|m| m.free);
        let is_free = list.iter().any(|m| m.id == model && m.free);
        (is_free, any_free)
    }

    /// The key's status, or that of one of its models (or its paid models) while that rests.
    pub fn model_status(&self, entry: &str, key: &str, model: &str) -> Status {
        let whole = self.status(entry, key);
        if matches!(whole.state, State::Failed | State::Limited) {
            return whole;
        }
        let one = self.slot_status(entry, key, model);
        if one.state == State::Limited {
            return one;
        }
        if !model.is_empty() {
            let (is_free, any_free) = self.free_info(entry, model);
            if any_free && !is_free {
                let paid = self.slot_status(entry, key, PAID_MODELS);
                if paid.state == State::Limited {
                    return paid;
                }
            }
        }
        whole
    }

    /// Changes one slot; true when what the UI shows of it changed (a new check time alone
    /// doesn't count).
    fn change(&self, entry: &str, key: &str, model: &str, f: impl FnOnce(&mut Slot, u64)) -> bool {
        let now = now_ms();
        let mut slots = self.slots();
        let slot = slots
            .entry((entry.to_string(), key.to_string(), model.to_string()))
            .or_default();
        let before = slot.status(now);
        f(slot, now);
        let after = slot.status(now);
        drop(slots);
        self.save();
        (before.state, before.detail, before.retry_at)
            != (after.state, after.detail, after.retry_at)
    }

    /// The key answered. Called by the checks.
    pub fn worked(&self, entry: &str, key: &str) -> bool {
        self.change(entry, key, "", |s, now| {
            s.worked = true;
            s.refused = None;
            s.note = None;
            s.rest_until = 0;
            s.strikes = 0;
            s.checked_at = Some(now);
        })
    }

    /// A model answered, so its key works too. A non-free answer also clears any paid-tier
    /// `NoCredit` rest on this key. Called by `relay` at an answer's first byte.
    pub fn model_worked(&self, entry: &str, key: &str, model: &str) -> bool {
        let (is_free, _) = self.free_info(entry, model);
        let now = now_ms();
        let mut slots = self.slots();
        let mut rested = slots
            .remove(&(entry.to_string(), key.to_string(), model.to_string()))
            .is_some_and(|s| s.rest_until > now);
        if !model.is_empty() && !is_free {
            rested |= slots
                .remove(&(entry.to_string(), key.to_string(), PAID_MODELS.to_string()))
                .is_some_and(|s| s.rest_until > now);
        }
        drop(slots);
        if rested {
            self.save();
        }
        self.worked(entry, key) || rested
    }

    /// Takes note of a failed request to `model` (empty: to the provider itself): a 429 rests it
    /// (`Retry-After`, else 60 s doubling to 1 h), an unreachable or failing provider 30 s, a silent model 10 minutes. The
    /// key's other models go on: limits and overload are mostly per model. A 401 or 403 refuses
    /// the whole key; a rejected request says nothing. Called by `relay` and the checks.
    pub fn record(&self, entry: &str, key: &str, model: &str, failure: &Failure) -> bool {
        match failure {
            Failure::Limited(told) => {
                // Out of quota also says that the key is a good one.
                let known = !model.is_empty()
                    && self.change(entry, key, "", |s, now| {
                        s.worked = true;
                        s.refused = None;
                        s.checked_at = Some(now);
                    });
                self.change(entry, key, model, |s, now| {
                    let wait = match told {
                        Some(t) => (*t).clamp(Duration::from_secs(1), LONGEST_TOLD),
                        None => {
                            let wait = FIRST_REST * 2u32.pow(s.strikes.min(6));
                            s.strikes += 1;
                            wait.min(LONGEST_REST)
                        }
                    };
                    s.worked = true;
                    s.refused = None;
                    s.checked_at = Some(now);
                    s.rest(now, wait, "Out of quota.");
                }) || known
            }
            Failure::NoCredit => {
                // The key itself was recognised.
                let known = !model.is_empty()
                    && self.change(entry, key, "", |s, now| {
                        s.worked = true;
                        s.refused = None;
                        s.checked_at = Some(now);
                    });
                let model_changed = self.change(entry, key, model, |s, now| {
                    s.worked = true;
                    s.refused = None;
                    s.checked_at = Some(now);
                    s.rest(now, NO_CREDIT_REST, NO_CREDIT);
                });
                // On a mixed provider, one paid model needing credit means all paid models on this
                // key do too, while its free models can still answer.
                let (is_free, any_free) = self.free_info(entry, model);
                let paid_changed = !model.is_empty()
                    && any_free
                    && !is_free
                    && self.change(entry, key, PAID_MODELS, |s, now| {
                        s.worked = true;
                        s.refused = None;
                        s.checked_at = Some(now);
                        s.rest(now, NO_CREDIT_REST, NO_CREDIT);
                    });
                model_changed || paid_changed || known
            }
            Failure::Refused(why) => self.change(entry, key, "", |s, now| {
                s.refused = Some(format!("The key was refused: {why}"));
                s.worked = false;
                s.checked_at = Some(now);
            }),
            Failure::Unavailable(why) => self.change(entry, key, model, |s, now| {
                s.rest(now, ERROR_REST, &format!("The provider failed: {why}"));
            }),
            Failure::Silent(_) => self.change(entry, key, model, |s, now| {
                s.rest(now, SILENT_REST, &failure.text());
            }),
            Failure::Rejected(..) => false,
        }
    }

    /// A check that neither passed nor failed: the key stays unchecked, with the reason.
    pub fn unsure(&self, entry: &str, key: &str, why: &str) -> bool {
        self.change(entry, key, "", |s, now| {
            s.refused = None;
            s.worked = false;
            s.rest_until = 0;
            s.note = Some(why.to_string());
            s.checked_at = Some(now);
        })
    }

    /// Back to unchecked: the key was edited or is being checked.
    pub fn reset(&self, entry: &str, key: &str) {
        self.slots().retain(|(e, k, _), _| e != entry || k != key);
        self.save();
    }

    /// Drops everything about a removed provider.
    pub fn forget(&self, entry: &str) {
        self.slots().retain(|(e, _, _), _| e != entry);
        self.save();
        self.invalidate(entry);
        if let Some(list) = self.lists().get_mut(entry) {
            list.models = None;
        }
    }

    /// The last good model list, however old.
    pub fn models(&self, entry: &str) -> Option<Vec<ModelInfo>> {
        self.lists().get(entry).and_then(|l| l.models.clone())
    }

    /// True when the list was read (or failed to be) recently enough not to ask again.
    pub fn list_fresh(&self, entry: &str) -> bool {
        self.lists().get(entry).is_some_and(List::fresh)
    }

    /// When the list was last read well, as ms since the epoch.
    pub fn listed_at(&self, entry: &str) -> Option<u64> {
        let lists = self.lists();
        let list = lists.get(entry).filter(|l| l.ok)?;
        Some(now_ms().saturating_sub(list.at?.elapsed().as_millis() as u64))
    }

    /// Claims the background read of a stale list: the generation to finish with, or None when
    /// it is fresh or already being read.
    pub fn begin_list(&self, entry: &str) -> Option<u64> {
        let mut lists = self.lists();
        let list = lists.entry(entry.to_string()).or_default();
        if list.loading || list.fresh() {
            return None;
        }
        list.loading = true;
        Some(list.generation)
    }

    pub fn list_generation(&self, entry: &str) -> u64 {
        self.lists()
            .entry(entry.to_string())
            .or_default()
            .generation
    }

    /// Stores what a read gave (None: it failed). True when the list changed.
    pub fn finish_list(
        &self,
        entry: &str,
        generation: u64,
        models: Option<Vec<ModelInfo>>,
    ) -> bool {
        let mut lists = self.lists();
        let list = lists.entry(entry.to_string()).or_default();
        if list.generation != generation {
            return false;
        }
        list.loading = false;
        list.at = Some(Instant::now());
        list.ok = models.is_some();
        let Some(models) = models else {
            return false;
        };
        let changed = list.models.as_ref() != Some(&models);
        list.models = Some(models);
        changed
    }

    /// Makes the next use read the list again (a key or field changed).
    pub fn invalidate(&self, entry: &str) {
        let mut lists = self.lists();
        let list = lists.entry(entry.to_string()).or_default();
        list.generation += 1;
        list.loading = false;
        list.at = None;
    }
}

/// Reads a model list: OpenAI's `{data: [...]}`, a bare array, Cloudflare's `{result: [...]}`, or
/// Zylo's `{text: [...], image: [...]}`.
/// Ids a chat can't use are left out: not text chat, or refused by `valid_model` once joined
/// to the provider's id. None when the reply isn't a list. Called by `route::fetch_models`.
pub fn parse_models(entry: &str, body: &[u8]) -> Option<Vec<ModelInfo>> {
    let root: Value = serde_json::from_slice(body).ok()?;
    let rows = ["data", "result", "models", "text"]
        .iter()
        .find_map(|k| root[*k].as_array())
        .or_else(|| root.as_array())?;
    let mut seen = std::collections::HashSet::new();
    Some(
        rows.iter()
            .filter_map(|m| model_info(entry, m))
            .filter(|m| seen.insert(m.id.clone()))
            .collect(),
    )
}

fn model_info(entry: &str, m: &Value) -> Option<ModelInfo> {
    // Cloudflare names the model in `name` and says what it does in `task`.
    let task = m["task"]["name"].as_str();
    let id = match task {
        Some("Text Generation") => m["name"].as_str(),
        Some(_) => None,
        None => m["id"].as_str().or_else(|| m["name"].as_str()),
    }?;
    // Google lists `models/<name>` and takes either.
    let id = id.strip_prefix("models/").unwrap_or(id);
    let lower = id.to_ascii_lowercase();
    let capabilities = &m["capabilities"];
    let not_chat = NOT_CHAT.iter().any(|w| lower.contains(w))
        || lower == "aqa"
        // Google's agent; Perplexity's `sonar-deep-research` does chat.
        || lower.starts_with("deep-research")
        || m["active"] == false
        || capabilities["completion_chat"] == false
        || matches!(
            m["type"].as_str(),
            Some("embedding" | "image" | "audio" | "rerank" | "moderation" | "transcribe")
        )
        || m["architecture"]["output_modalities"]
            .as_array()
            .is_some_and(|o| !o.iter().any(|v| v == "text"));
    if not_chat || !crate::chats::runs::valid_model(&format!("{entry}/{id}")) {
        return None;
    }
    let property = |name: &str| {
        m["properties"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|p| p["property_id"] == name)
            .map(|p| &p["value"])
    };
    let context_window = [
        "context_window",
        "context_length",
        "max_context_length",
        "max_input_tokens",
    ]
    .iter()
    .find_map(|k| number(&m[*k]))
    .or_else(|| property("context_window").and_then(number))
    .map(|n| n as u64)
    .filter(|n| *n > 0);
    let tools = m["supported_parameters"]
        .as_array()
        .map(|l| l.iter().any(|v| v == "tools"))
        .or_else(|| capabilities["function_calling"].as_bool())
        .or_else(|| m["supports_tools"].as_bool())
        .or_else(|| m["supports_tool_calling"].as_bool())
        .or_else(|| property("function_calling").map(|v| v == "true" || v == true))
        // Zylo lists what a model can do by name.
        .or_else(|| {
            capabilities
                .as_array()
                .filter(|_| entry == "zylo")
                .map(|l| l.iter().any(|v| v == "tool-use"))
        });
    let price = |k: &str| number(&m["pricing"][k]);
    let zero_pair = |a: Option<f64>, b: Option<f64>| a == Some(0.0) && b == Some(0.0);
    // Pricing shapes: OpenRouter/BazaarLink/Zylo (`pricing.{prompt|input, completion|output}`),
    // Requesty (top-level or array `input_price`/`output_price`), Meldport
    // (`pricing.{input,output}_per_million_usd`), Routeway (`pricing.{input,output}.price_per_million_t`).
    let zero_priced = zero_pair(
        price("prompt").or_else(|| price("input")),
        price("completion").or_else(|| price("output")),
    ) || zero_pair(number(&m["input_price"]), number(&m["output_price"]))
        || m["pricing"].as_array().is_some_and(|tiers| {
            !tiers.is_empty()
                && tiers
                    .iter()
                    .all(|t| zero_pair(number(&t["input_price"]), number(&t["output_price"])))
        })
        || zero_pair(
            price("input_per_million_usd"),
            price("output_per_million_usd"),
        )
        || zero_pair(
            number(&m["pricing"]["input"]["price_per_million_t"]),
            number(&m["pricing"]["output"]["price_per_million_t"]),
        );
    // xKiro says which plan a model is in; Kilo sets `isFree`; Routeway and Meldport also mark
    // free ones with `:free`.
    let free = match m["access_tier"].as_str() {
        Some(tier) => tier == "free",
        None => match m["isFree"].as_bool() {
            Some(free) => free,
            None => lower.ends_with(":free") || zero_priced,
        },
    };
    Some(ModelInfo {
        id: id.to_string(),
        context_window,
        tools,
        free,
    })
}

/// A number, or a string holding one.
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.trim().parse().ok()))
        .filter(|n| n.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rest_of(h: &Health) -> u64 {
        h.status("e", "k")
            .retry_at
            .unwrap()
            .saturating_sub(now_ms())
    }

    #[test]
    fn a_limited_key_rests_as_told_or_doubling_to_an_hour() {
        let h = Health::default();
        assert!(h.record(
            "e",
            "k",
            "",
            &Failure::Limited(Some(Duration::from_secs(42)))
        ));
        assert!((40_000..=42_000).contains(&rest_of(&h)));
        assert!(matches!(
            h.status("e", "k").state,
            State::Limited | State::Failed
        ));
        assert_eq!(h.status("e", "k").state, State::Limited);
        h.worked("e", "k");
        assert!(h.status("e", "k").state != State::Limited);
        for wait in [60, 120, 240, 480, 960, 1920, 3600, 3600, 3600] {
            h.record("e", "k", "", &Failure::Limited(None));
            let got = rest_of(&h);
            assert!(
                got <= wait * 1000 && got > (wait - 2) * 1000,
                "{wait}: {got}"
            );
        }
        h.worked("e", "k");
        h.record("e", "k", "", &Failure::Limited(None));
        assert!(rest_of(&h) <= 60_000);
    }

    #[test]
    fn rests_outlive_a_restart_and_end_with_an_answer() {
        let dir = tempfile::tempdir().unwrap();
        let h = Health::load(dir.path());
        h.record("e", "k", "m", &Failure::Silent(Duration::from_secs(45)));
        h.record("e", "k", "n", &Failure::Limited(None));
        let again = Health::load(dir.path());
        let status = again.model_status("e", "k", "m");
        assert_eq!(status.state, State::Limited);
        assert_eq!(status.retry_at, h.model_status("e", "k", "m").retry_at);
        assert!(status.detail.unwrap().contains("said nothing"));
        assert_eq!(again.status("e", "k").state, State::Working);
        again.model_worked("e", "k", "m");
        let third = Health::load(dir.path());
        assert_ne!(third.model_status("e", "k", "m").state, State::Limited);
        assert_eq!(third.model_status("e", "k", "n").state, State::Limited);
        third.forget("e");
        let last = Health::load(dir.path());
        assert_ne!(last.model_status("e", "k", "n").state, State::Limited);
    }

    #[test]
    fn what_a_check_found_outlives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let h = Health::load(dir.path());
        h.worked("a", "k");
        h.record("b", "k", "", &Failure::Refused("HTTP 401".into()));
        h.unsure("c", "k", "It didn't answer in time.");
        h.record("d", "k", "", &Failure::NoCredit);
        h.worked("gone", "k");
        h.reset("gone", "k");
        let again = Health::load(dir.path());
        for id in ["a", "b", "c", "d"] {
            assert_eq!(again.status(id, "k"), h.status(id, "k"), "{id}");
            assert!(again.status(id, "k").checked_at.is_some());
        }
        assert_eq!(again.status("a", "k").state, State::Working);
        assert_eq!(again.status("b", "k").state, State::Failed);
        assert_eq!(again.status("gone", "k").checked_at, None);

        // Answers in a row don't write the file each time.
        let path = dir.path().join("api-health.json");
        let before = std::fs::read(&path).unwrap();
        std::thread::sleep(Duration::from_millis(5));
        again.model_worked("a", "k", "m");
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn a_refused_key_stays_failed_until_reset_and_an_error_rests_30_seconds() {
        let h = Health::default();
        h.record("e", "k", "", &Failure::Refused("bad".into()));
        assert_eq!(h.status("e", "k").state, State::Failed);
        assert!(matches!(
            h.status("e", "k").state,
            State::Limited | State::Failed
        ));
        h.reset("e", "k");
        assert_eq!(h.status("e", "k").state, State::Unchecked);
        h.record("e", "k", "", &Failure::Unavailable("HTTP 500".into()));
        assert!((28_000..=30_000).contains(&rest_of(&h)));
        assert!(!h.record("e", "k", "", &Failure::Rejected(400, "no".into())));
    }

    #[test]
    fn model_lists_are_read_from_every_shape() {
        let body = br#"{"data":[
            {"id":"llama-3.3","context_window":131072,"active":true},
            {"id":"whisper-large"},
            {"id":"old","active":false},
            {"id":"models/gemini-3.5-flash"},
            {"id":"or/free","context_length":8000,"supported_parameters":["tools"],
             "pricing":{"prompt":"0","completion":"0"}},
            {"id":"sonar-deep-research"},
            {"id":"mistral-s","max_context_length":32000,
             "capabilities":{"completion_chat":true,"function_calling":false}},
            {"id":"models/gemini-3.8-live"},
            {"id":"models/gemini-2.5-flash-native-audio-latest"},
            {"id":"models/nano-banana-pro-preview"},
            {"id":"models/gemini-decision-2"},
            {"id":"models/aqa"},
            {"id":"models/deep-research-preview-04-2026"},
            {"id":"bad id"},
            {"id":"llama-3.3"}]}"#;
        let got = parse_models("e", body).unwrap();
        let ids: Vec<&str> = got.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "llama-3.3",
                "gemini-3.5-flash",
                "or/free",
                "sonar-deep-research",
                "mistral-s"
            ]
        );
        assert_eq!(got[0].context_window, Some(131072));
        assert!(got[2].free && got[2].tools == Some(true));
        assert_eq!(got[4].tools, Some(false));
        let zylo = br#"{"text":[{"id":"free","capabilities":["chat","tool-use"],
            "pricing":{"prompt":"0","completion":"0"}},{"id":"plain","capabilities":["chat"]}],
            "image":[{"id":"picture"}]}"#;
        let got = parse_models("zylo", zylo).unwrap();
        assert_eq!(got.len(), 2);
        assert!(got[0].free && got[0].tools == Some(true));
        assert_eq!(got[1].tools, Some(false));
        let named = br#"{"data":[{"id":"a:free"},{"id":"b"},
            {"id":"c","access_tier":"paid","pricing":{"input":0,"output":0}}]}"#;
        let got = parse_models("e", named).unwrap();
        assert!(got[0].free && !got[1].free && !got[2].free);
        let cloudflare = br#"{"result":[
            {"id":"uuid","name":"@cf/meta/llama","task":{"name":"Text Generation"},
             "properties":[{"property_id":"context_window","value":"24000"},
                           {"property_id":"function_calling","value":"true"}]},
            {"id":"u2","name":"@cf/x","task":{"name":"Text-to-Image"}}]}"#;
        let got = parse_models("cloudflare", cloudflare).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].id, "@cf/meta/llama");
        assert_eq!(got[0].context_window, Some(24000));
        assert_eq!(got[0].tools, Some(true));
        // Requesty top-level and array prices, plus supports_tool_calling.
        let requesty = br#"{"data":[
            {"id":"anthropic/claude-opus-5-6","input_price":0.000004,"output_price":0.00002,"supports_tool_calling":true},
            {"id":"typesafe/partial","input_price":0.000001,"output_price":0,"supports_tool_calling":false},
            {"id":"google/gemma-4-31b-it","input_price":0,"output_price":0,"supports_tool_calling":true},
            {"id":"nvidia/array-free","pricing":[{"input_price":0,"output_price":0}]},
            {"id":"nvidia/tiered-paid","pricing":[{"input_price":0,"output_price":0},{"input_price":0.00001,"output_price":0.00002}]}]}"#;
        let got = parse_models("requesty", requesty).unwrap();
        assert!(!got[0].free && got[0].tools == Some(true));
        assert!(!got[1].free && got[1].tools == Some(false));
        assert!(got[2].free && got[2].tools == Some(true));
        assert!(got[3].free);
        assert!(!got[4].free);
        // Kilo `isFree`, Meldport per-million strings, Routeway nested prices.
        let others = br#"{"data":[
            {"id":"kilo-free","isFree":true,"pricing":{"prompt":"1","completion":"1"}},
            {"id":"kilo-paid:free","isFree":false,"pricing":{"prompt":"0","completion":"0"}},
            {"id":"meld-free","pricing":{"input_per_million_usd":"0","output_per_million_usd":"0"}},
            {"id":"meld-paid","pricing":{"input_per_million_usd":"0.5","output_per_million_usd":"1.0"}},
            {"id":"route-free","pricing":{"input":{"price_per_million_t":0.0},"output":{"price_per_million_t":0.0}}},
            {"id":"route-paid","pricing":{"input":{"price_per_million_t":0.8},"output":{"price_per_million_t":3.1}}}]}"#;
        let got = parse_models("e", others).unwrap();
        assert_eq!(
            got.iter().map(|m| m.free).collect::<Vec<_>>(),
            [true, false, true, false, true, false]
        );
        assert!(parse_models("e", b"{}").is_none());
    }

    #[test]
    fn paid_no_credit_rests_all_paid_models_without_blocking_free_ones() {
        let dir = tempfile::tempdir().unwrap();
        let h = Health::load(dir.path());
        let list = vec![
            ModelInfo {
                id: "paid-a".into(),
                context_window: None,
                tools: Some(true),
                free: false,
            },
            ModelInfo {
                id: "paid-b".into(),
                context_window: None,
                tools: Some(true),
                free: false,
            },
            ModelInfo {
                id: "free-a".into(),
                context_window: None,
                tools: Some(true),
                free: true,
            },
        ];
        let g = h.list_generation("req");
        h.finish_list("req", g, Some(list.clone()));
        assert!(h.record("req", "k", "paid-a", &Failure::NoCredit));
        assert_eq!(h.model_status("req", "k", "paid-a").state, State::Limited);
        assert_eq!(
            h.model_status("req", "k", "paid-b").detail.as_deref(),
            Some(NO_CREDIT)
        );
        assert_eq!(h.model_status("req", "k", "free-a").state, State::Working);

        // Reloading preserves the paid-tier rest once the list is back.
        let again = Health::load(dir.path());
        let g = again.list_generation("req");
        again.finish_list("req", g, Some(list));
        assert_eq!(
            again.model_status("req", "k", "paid-b").detail.as_deref(),
            Some(NO_CREDIT)
        );
        // A free model answering does not wake paid models; a paid model answering does.
        again.model_worked("req", "k", "free-a");
        assert_eq!(
            again.model_status("req", "k", "paid-b").state,
            State::Limited
        );
        again.model_worked("req", "k", "paid-a");
        assert_eq!(
            again.model_status("req", "k", "paid-b").state,
            State::Working
        );
    }

    #[test]
    fn a_read_from_before_a_change_is_thrown_away() {
        let h = Health::default();
        let generation = h.begin_list("e").unwrap();
        assert!(h.begin_list("e").is_none(), "one read at a time");
        h.invalidate("e");
        assert!(!h.finish_list("e", generation, Some(Vec::new())));
        assert!(h.models("e").is_none());
        let generation = h.begin_list("e").unwrap();
        assert!(h.finish_list("e", generation, Some(Vec::new())));
        assert!(h.begin_list("e").is_none(), "fresh");
        h.invalidate("e");
        let generation = h.begin_list("e").unwrap();
        h.finish_list("e", generation, None);
        assert!(h.models("e").is_some(), "the last good list stays");
    }
}
