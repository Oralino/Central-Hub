//! Which provider and key answer a request, what a failed one means, and the calls to the
//! providers themselves (T-193). Keys leave this PC only in the `Authorization` header to their
//! own provider (redirects are never followed), and no error text keeps one.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use super::Router;
use super::catalog::Provider;
use super::health::{ModelInfo, State, Status, parse_models};
use super::score::{Choice, Mode, Score};
use super::store::{Data, Entry, key_target};
use crate::providers::credentials::SecretString;
use crate::providers::http::{self, CancelSlot, StreamOutcome};
use crate::providers::{now_ms, shorten};

/// Longest answer read in one piece (not streamed).
const MAX_BODY: usize = 16 * 1024 * 1024;
/// The longest provider error text shown.
const MAX_ERROR: usize = 200;
/// What the owner reads about a model or key that needs payment.
pub const NO_CREDIT: &str = "Needs credit or a paid plan.";
/// For a model list or a test message.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(20);

/// Why a request to a provider didn't give an answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// 429, with the wait the provider asked for.
    Limited(Option<Duration>),
    /// 402: the provider wants credit or a paid plan first.
    NoCredit,
    /// 401 or 403.
    Refused(String),
    /// 5xx, a refused connection, a timeout or an answer that can't be read.
    Unavailable(String),
    /// It took the request and said nothing for this long, while another model could answer.
    Silent(Duration),
    /// The request itself was turned down (400, 404, 413, 422 and other 4xx).
    Rejected(u16, String),
}

impl Failure {
    /// One sentence for the owner.
    pub fn text(&self) -> String {
        match self {
            Failure::Limited(_) => "It's out of quota.".into(),
            Failure::NoCredit => NO_CREDIT.into(),
            Failure::Silent(waited) => format!("It said nothing for {} seconds.", waited.as_secs()),
            Failure::Refused(why) | Failure::Unavailable(why) | Failure::Rejected(_, why) => {
                why.clone()
            }
        }
    }
}

/// Lets the relay stop the call in flight, and every later one, when its client leaves.
#[derive(Default)]
pub struct Cancel {
    flag: Arc<AtomicBool>,
    slot: Mutex<Arc<CancelSlot>>,
}

impl Cancel {
    /// The flag and slot for one request; None once cancelled.
    pub fn begin(&self) -> Option<(Arc<AtomicBool>, Arc<CancelSlot>)> {
        let mut slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        if self.is_cancelled() {
            return None;
        }
        *slot = Arc::default();
        Some((Arc::clone(&self.flag), Arc::clone(&slot)))
    }

    pub fn abort(&self) {
        let slot = self.slot.lock().unwrap_or_else(|e| e.into_inner());
        self.flag.store(true, Ordering::SeqCst);
        slot.abort();
    }

    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

/// An answer read in one piece.
pub struct Sent {
    /// 0 when cancelled.
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// One whole request and its answer, whatever the status. Err is a transport failure.
pub fn send(
    method: &str,
    url: &str,
    key: Option<&SecretString>,
    body: Option<&[u8]>,
    timeout: Duration,
    cancel: &Cancel,
) -> Result<Sent, Failure> {
    let Some((flag, slot)) = cancel.begin() else {
        return Ok(Sent {
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
        });
    };
    let auth = key.map(|k| format!("Bearer {}", k.expose()));
    let mut headers = vec![("accept", "application/json")];
    if body.is_some() {
        headers.push(("content-type", "application/json"));
    }
    if let Some(a) = &auth {
        headers.push(("authorization", a.as_str()));
    }
    let mut got = Vec::new();
    let mut too_large = false;
    let answer = http::exchange(
        method,
        url,
        &headers,
        body,
        &flag,
        &slot,
        timeout,
        &mut |chunk| {
            too_large = got.len() + chunk.len() > MAX_BODY;
            if !too_large {
                got.extend_from_slice(chunk);
            }
            !too_large
        },
    )
    .map_err(|e| Failure::Unavailable(scrub(&e, key)))?;
    if too_large {
        return Err(Failure::Unavailable("The answer was over 16 MB.".into()));
    }
    if answer.outcome == StreamOutcome::Cancelled {
        return Ok(Sent {
            status: 0,
            headers: Vec::new(),
            body: Vec::new(),
        });
    }
    let ok = (200..=299).contains(&answer.status);
    Ok(Sent {
        status: answer.status,
        headers: answer.headers,
        body: if ok { got } else { answer.error_body },
    })
}

/// The models `url` lists for `key`.
pub fn fetch_models(
    entry: &str,
    url: &str,
    key: Option<&SecretString>,
) -> Result<Vec<ModelInfo>, Failure> {
    let sent = send("GET", url, key, None, CHECK_TIMEOUT, &Cancel::default())?;
    if !(200..=299).contains(&sent.status) {
        return Err(classify(sent.status, &sent.headers, &sent.body, key));
    }
    parse_models(entry, &sent.body)
        .ok_or_else(|| Failure::Unavailable("It sent a model list the hub can't read.".into()))
}

/// One tiny chat, to see that the key really answers.
pub fn probe(
    base: &str,
    key: Option<&SecretString>,
    model: &str,
    timeout: Duration,
) -> Result<(), (Failure, Option<Refusal>)> {
    let body = json!({
        "model": model,
        "messages": [{"role": "user", "content": "Hi"}],
        "max_tokens": 1,
    })
    .to_string();
    let url = format!("{base}/chat/completions");
    let sent = send(
        "POST",
        &url,
        key,
        Some(body.as_bytes()),
        timeout,
        &Cancel::default(),
    )
    .map_err(|f| (f, None))?;
    if (200..=299).contains(&sent.status) {
        return Ok(());
    }
    let failure = classify(sent.status, &sent.headers, &sent.body, key);
    let (headers, body) = (sent.headers, sent.body);
    Err((failure, Some(Refusal { headers, body })))
}

/// A refused request's answer, for the limits it names (`Quota::refused`).
pub struct Refusal {
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What a non-2xx answer means.
pub fn classify(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
    key: Option<&SecretString>,
) -> Failure {
    let raw = error_message(body);
    let text = scrub(&raw, key);
    let said = if text.is_empty() {
        format!("HTTP {status}")
    } else {
        format!("HTTP {status}: {text}")
    };
    // Google answers 400 to a wrong key.
    let lower = raw.to_ascii_lowercase();
    let bad_key =
        status == 400 && (lower.contains("api key not valid") || lower.contains("api_key_invalid"));
    // Some are about the model or the message (a paid or blocked model, moderation), not the key,
    // and without a key there is none to refuse. The provider's other models still work. One that
    // also speaks of the sign-in itself ("Invalid token for model x") is about the key.
    let not_the_key = matches!(status, 401 | 403)
        && (key.is_none()
            || !["key", "token", "credential", "authentic", "unauthor"]
                .iter()
                .any(|w| lower.contains(w))
                && ["model", "moderation", "flagged"]
                    .iter()
                    .any(|w| lower.contains(w)));
    match status {
        401 | 403 if not_the_key => Failure::Rejected(status, said),
        429 => Failure::Limited(retry_after(headers, now_ms())),
        402 => Failure::NoCredit,
        401 | 403 => Failure::Refused(said),
        400 if bad_key => Failure::Refused(said),
        408 => Failure::Unavailable(said),
        400..=499 => Failure::Rejected(status, said),
        _ => Failure::Unavailable(said),
    }
}

/// An error an answer carries in its body although its status was 200 (a `data:` chunk of a
/// stream, or the whole reply): the failure it stands for, by the code it names.
pub fn classify_inline(v: &Value, key: Option<&SecretString>) -> Failure {
    let code = &v["error"]["code"];
    let status = code
        .as_u64()
        .or_else(|| code.as_str().and_then(|c| c.parse().ok()))
        .filter(|c| (400..600).contains(c))
        .unwrap_or(502) as u16;
    classify(status, &[], v.to_string().as_bytes(), key)
}

/// The message of an error body, in the shapes providers use.
fn error_message(body: &[u8]) -> String {
    let text = String::from_utf8_lossy(body);
    let Ok(mut v) = serde_json::from_str::<Value>(text.trim()) else {
        return text.trim().to_string();
    };
    // Google wraps its errors in an array.
    if v.is_array() {
        v = v.get_mut(0).map(Value::take).unwrap_or_default();
    }
    [
        &v["error"]["message"],
        &v["error"],
        &v["message"],
        &v["detail"],
        &v["errors"][0]["message"],
    ]
    .iter()
    .find_map(|m| m.as_str().filter(|s| !s.trim().is_empty()))
    .map_or_else(|| text.trim().to_string(), str::to_string)
}

/// Provider text made safe to show: the key (and any masked echo of it that starts or ends like
/// it) taken out, then cut short.
pub fn scrub(text: &str, key: Option<&SecretString>) -> String {
    let mut text = text.replace(|c: char| c.is_control(), " ");
    if let Some(key) = key.map(SecretString::expose).filter(|k| !k.is_empty()) {
        text = text.replace(key, "[key]");
        let chars: Vec<char> = key.chars().collect();
        if chars.len() >= 12 {
            let head: String = chars[..6].iter().collect();
            let tail: String = chars[chars.len() - 6..].iter().collect();
            text = text
                .split(' ')
                .map(|word| {
                    if word.contains(&head) || word.contains(&tail) {
                        "[key]"
                    } else {
                        word
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
    }
    shorten(text.trim(), MAX_ERROR)
}

/// How long a limited provider asks to be left alone: `Retry-After`, else its reset header.
pub fn retry_after(headers: &[(String, String)], now: u64) -> Option<Duration> {
    let get = |name: &str| {
        headers
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.trim())
    };
    if let Some(v) = get("retry-after") {
        let told = v
            .parse::<f64>()
            .ok()
            .and_then(|s| Duration::try_from_secs_f64(s).ok())
            .or_else(|| {
                http_date(v).map(|at| Duration::from_millis((at * 1000).saturating_sub(now)))
            });
        if told.is_some() {
            return told;
        }
    }
    if let Some(wait) = ["x-ratelimit-reset", "ratelimit-reset"]
        .iter()
        .find_map(|n| get(n).and_then(|v| reset_value(v, now)))
    {
        return Some(wait);
    }
    // Groq and OpenAI give one reset per budget; the spent one is the one that counts.
    let budgets = ["requests", "tokens"].map(|b| {
        let wait = get(format!("x-ratelimit-reset-{b}").as_str()).and_then(|v| reset_value(v, now));
        let spent = get(format!("x-ratelimit-remaining-{b}").as_str()) == Some("0");
        (wait, spent)
    });
    budgets
        .iter()
        .filter(|(_, spent)| *spent)
        .filter_map(|(w, _)| *w)
        .max()
        .or_else(|| budgets.iter().filter_map(|(w, _)| *w).min())
}

/// A reset header: seconds to wait, an epoch time in s or ms, or a span such as `2m59.5s`.
pub(super) fn reset_value(v: &str, now: u64) -> Option<Duration> {
    if let Ok(n) = v.parse::<f64>() {
        let ms = if n > 1e12 {
            n - now as f64
        } else if n > 1e9 {
            n * 1000.0 - now as f64
        } else {
            n * 1000.0
        };
        return (ms.is_finite() && ms >= 0.0).then(|| Duration::from_millis(ms as u64));
    }
    let mut total = 0.0;
    let mut rest = v;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
        let n: f64 = rest[..digits].parse().ok()?;
        rest = &rest[digits..];
        let (unit, seconds) = [("ms", 0.001), ("h", 3600.0), ("m", 60.0), ("s", 1.0)]
            .into_iter()
            .find(|(u, _)| rest.starts_with(u))?;
        total += n * seconds;
        rest = &rest[unit.len()..];
    }
    Duration::try_from_secs_f64(total).ok()
}

/// Seconds since the epoch of an HTTP date (`Wed, 21 Oct 2015 07:28:00 GMT`).
fn http_date(text: &str) -> Option<u64> {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let [_, day, month, year, time, "GMT"] = parts.as_slice() else {
        return None;
    };
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.iter().position(|m| m == month)? as i64 + 1;
    let day: i64 = day.parse().ok()?;
    let year: i64 = year.parse().ok().filter(|y| (1970..=9999).contains(y))?;
    let mut clock = time.split(':').map(|n| n.parse::<i64>().ok());
    let (h, m, s) = (clock.next()??, clock.next()??, clock.next()??);
    let days = super::quota::days(year, month, day);
    u64::try_from(days * 86_400 + h * 3600 + m * 60 + s).ok()
}

/// One provider, key and model to try.
pub struct Candidate {
    /// Which Auto row it comes from; a rejected request skips the rest of its row.
    pub row: usize,
    pub entry_id: String,
    /// Empty for a keyless provider.
    pub key_id: String,
    pub key: Option<SecretString>,
    /// The provider's `/chat/completions`.
    pub url: String,
    /// The provider's own name for the model.
    pub model: String,
    /// For messages: provider, model and, with several keys, the key's name.
    pub label: String,
}

/// Something that was passed over, and why.
#[derive(Debug, Clone)]
pub struct Skip {
    pub label: String,
    pub why: String,
    pub retry_at: Option<u64>,
}

pub struct Plan {
    pub auto: bool,
    /// True in scored Auto modes (`Best`, `Fastest`); caps actual attempts at `MAX_TRIES`.
    pub by_score: bool,
    pub candidates: Vec<Candidate>,
    pub skipped: Vec<Skip>,
}

/// The keys of an entry to try, in order: the switched-on ones, else for a keyless provider one
/// empty id. Each with its label.
pub fn key_slots(entry: &Entry, provider: &Provider) -> Vec<(String, String)> {
    let keys: Vec<(String, String)> = entry
        .keys
        .iter()
        .filter(|k| k.enabled)
        .map(|k| (k.id.clone(), k.label.clone()))
        .collect();
    if keys.is_empty() && provider.keyless {
        vec![(String::new(), String::new())]
    } else {
        keys
    }
}

/// What a request needs of a model.
#[derive(Debug, Clone, Copy, Default)]
pub struct Need {
    pub tools: bool,
    /// Its size, estimated.
    pub tokens: u64,
    /// `score::conversation`.
    pub conversation: Option<u64>,
}

/// The most models Central API tries for one request in scored Auto modes.
pub const MAX_TRIES: usize = 8;
/// Primary slots per provider in a scored Auto plan, so one failing provider can't take every
/// try and hide the rest. Extra models from the same provider go after other providers' top
/// models, so a single-provider setup still gets all `MAX_TRIES`.
const MAX_PER_PROVIDER: usize = 2;
/// Total candidate rows kept in a scored Auto plan across providers.
const MAX_PLAN_ROWS: usize = 24;

/// Short skip reason for a resting or refused slot, shared by `plan` and `relay::serve`.
pub fn status_reason(status: &Status) -> Option<&'static str> {
    match status.state {
        State::Failed => Some("its key was refused"),
        State::Limited => Some(match status.detail.as_deref() {
            Some("Out of quota.") => "out of quota",
            Some(NO_CREDIT) => "needs credit or a paid plan",
            _ => "resting after an error",
        }),
        _ => None,
    }
}

/// A model that takes part in Central API's choice, with its score.
pub struct Ranked {
    pub entry_id: String,
    pub model: String,
    pub score: Score,
    pub quota_left: Option<f64>,
}

/// Every switched-on model of the switched-on providers, as (entry, model).
pub fn choices(router: &Router, data: &Data) -> Vec<(String, ModelInfo)> {
    let mut out = Vec::new();
    for entry in data.entries.iter().filter(|e| router.usable(e)) {
        let list = router.health.models(&entry.id).unwrap_or_default();
        let on = super::store::models_on(&entry.models, &list);
        let on = list.into_iter().zip(on).filter(|(_, on)| *on);
        out.extend(on.map(|(m, _)| (entry.id.clone(), m)));
    }
    out
}

/// The models that suit a request, the one to try first in front (`Scores::order`).
pub fn ranked(router: &Router, data: &Data, need: &Need) -> Vec<Ranked> {
    let now = now_ms();
    let fitting: Vec<(String, String, Option<f64>)> = choices(router, data)
        .into_iter()
        .filter(|(entry, m)| {
            !(need.tools && m.tools == Some(false))
                && m.context_window.is_none_or(|w| need.tokens < w)
                && router.scores.fits(entry, &m.id, need.tokens)
        })
        .map(|(entry, m)| {
            let left = quota_left(router, data, &entry, &m.id, now);
            (entry, m.id, left)
        })
        .collect();
    let options: Vec<Choice> = fitting
        .iter()
        .map(|(entry, model, left)| Choice {
            entry,
            model,
            quota_left: *left,
        })
        .collect();
    let scores = router
        .scores
        .scores(data.routing, &options, need.tools, now);
    let order = router
        .scores
        .order(&options, &scores, need.conversation, now);
    order
        .into_iter()
        .map(|i| Ranked {
            entry_id: fitting[i].0.clone(),
            model: fitting[i].1.clone(),
            score: scores[i].clone(),
            quota_left: fitting[i].2,
        })
        .collect()
}

/// The share of quota a model has left on the key that has most.
fn quota_left(router: &Router, data: &Data, entry: &str, model: &str, now: u64) -> Option<f64> {
    let entry = data.entry(entry)?;
    let provider = router.provider(&entry.id)?;
    let left: Vec<Option<f64>> = key_slots(entry, provider)
        .iter()
        .map(|(key, _)| {
            router
                .quota
                .left((&entry.id, key, model), &entry.limits, now)
        })
        .collect();
    // A key without a known limit counts as full.
    if left.contains(&None) {
        return None;
    }
    left.into_iter().flatten().max_by(f64::total_cmp)
}

/// True when one of the entry's keys can ask this model now.
pub fn can_answer(router: &Router, data: &Data, entry: &str, model: &str) -> bool {
    data.entry(entry)
        .filter(|e| e.enabled)
        .zip(router.provider(entry))
        .is_some_and(|(entry, provider)| {
            key_slots(entry, provider).iter().any(|(key, _)| {
                !matches!(
                    row_status(router, entry, key, model).state,
                    State::Failed | State::Limited
                )
            })
        })
}

/// The candidates for `requested` (`auto` or `<entry>/<model>`), in the order they are tried.
/// Err is the status and sentence for a model that can't be used at all. Called by `relay`.
pub fn plan(router: &Router, requested: &str, need: &Need) -> Result<Plan, (u16, String)> {
    let data = router.store.read();
    let auto = requested == super::AUTO;
    let by_score = auto && data.routing != Mode::Order;
    let picked = if by_score {
        ranked(router, &data, need)
    } else {
        Vec::new()
    };
    let targets: Vec<(&Entry, &Provider, &str)> = if by_score {
        if picked.is_empty() {
            return Err((
                404,
                "Central API has no switched-on model that fits this request. Check the Central API page."
                    .into(),
            ));
        }
        picked
            .iter()
            .filter_map(|r| {
                let entry = data.entry(&r.entry_id)?;
                Some((entry, router.provider(&r.entry_id)?, r.model.as_str()))
            })
            .collect()
    } else if auto {
        let rows: Vec<_> = data
            .auto
            .iter()
            .filter(|r| r.enabled)
            .filter_map(|r| {
                let entry = data.entry(&r.entry_id).filter(|e| e.enabled)?;
                Some((entry, router.provider(&r.entry_id)?, r.model.as_str()))
            })
            .collect();
        if rows.is_empty() {
            return Err((
                404,
                "Central API has no model switched on. Set its order on the Central API page."
                    .into(),
            ));
        }
        rows
    } else {
        let (id, model) = requested.split_once('/').ok_or((
            404,
            "The router takes auto or <provider>/<model>.".to_string(),
        ))?;
        let provider = router
            .provider(id)
            .ok_or((404, "The router doesn't know this provider.".to_string()))?;
        let entry = data.entry(id).filter(|e| e.enabled).ok_or((
            404,
            format!("{} isn't switched on in Central API.", provider.name),
        ))?;
        if model.is_empty() {
            return Err((404, "Pick a model from the list.".into()));
        }
        vec![(entry, provider, model)]
    };

    let mut plan = Plan {
        auto,
        by_score,
        candidates: Vec::new(),
        skipped: Vec::new(),
    };
    let mut primary = Vec::<Candidate>::new();
    let mut overflow = Vec::<Candidate>::new();
    let mut primary_rows: usize = 0;
    let mut per_provider = HashMap::<String, usize>::new();
    let mut overflow_per_provider = HashMap::<String, usize>::new();
    let mut loaded_keys = HashMap::<(String, String), Option<SecretString>>::new();

    for (row, (entry, provider, model)) in targets.into_iter().enumerate() {
        if by_score && primary_rows >= MAX_PLAN_ROWS {
            break;
        }
        // Once a provider has filled its primary and overflow allowances, skip its remaining
        // ranked models so we reach other providers quickly.
        let primary_count = per_provider.get(&entry.id).copied().unwrap_or(0);
        let overflow_count = overflow_per_provider.get(&entry.id).copied().unwrap_or(0);
        if by_score && primary_count >= MAX_PER_PROVIDER && overflow_count >= MAX_TRIES {
            continue;
        }
        let name = format!("{} {model}", provider.name);
        let skip = |why: &str, retry_at| Skip {
            label: name.clone(),
            why: why.into(),
            retry_at,
        };
        if auto
            && need.tools
            && router.model_info(&entry.id, model).and_then(|m| m.tools) == Some(false)
        {
            plan.skipped.push(skip("takes no tools", None));
            continue;
        }
        let base = match provider.base(&entry.fields) {
            Ok(b) => b,
            Err(e) => {
                plan.skipped.push(skip(&e, None));
                continue;
            }
        };
        let slots = key_slots(entry, provider);
        if slots.is_empty() {
            plan.skipped.push(skip("has no key switched on", None));
        }
        let several = slots.len() > 1;
        let mut row_candidates = Vec::new();
        for (key_id, key_label) in slots {
            let label = if several {
                format!("{name} ({key_label})")
            } else {
                name.clone()
            };
            if auto
                && router
                    .quota
                    .not_in_plan((&entry.id, &key_id, model), now_ms())
            {
                plan.skipped.push(Skip {
                    label,
                    why: "not in this plan".into(),
                    retry_at: None,
                });
                continue;
            }
            let status = router.health.model_status(&entry.id, &key_id, model);
            if let Some(why) = status_reason(&status) {
                plan.skipped.push(Skip {
                    label,
                    why: why.into(),
                    retry_at: status.retry_at,
                });
                continue;
            }
            // Only Auto moves on for a limit that was counted; a model picked by name is asked.
            if auto
                && let Some((why, until)) =
                    router
                        .quota
                        .blocked((&entry.id, &key_id, model), &entry.limits, now_ms())
            {
                plan.skipped.push(Skip {
                    label,
                    why: why.into(),
                    retry_at: Some(until),
                });
                continue;
            }
            let key = if key_id.is_empty() {
                None
            } else {
                let loaded = loaded_keys
                    .entry((entry.id.clone(), key_id.clone()))
                    .or_insert_with(|| {
                        router
                            .secrets
                            .load(&key_target(&entry.id, &key_id))
                            .ok()
                            .flatten()
                    });
                match loaded {
                    Some(k) => Some(k.clone()),
                    None => {
                        plan.skipped.push(Skip {
                            label,
                            why: "its key can't be read".into(),
                            retry_at: None,
                        });
                        continue;
                    }
                }
            };
            row_candidates.push(Candidate {
                row,
                entry_id: entry.id.clone(),
                key_id,
                key,
                url: format!("{base}/chat/completions"),
                model: model.to_string(),
                label,
            });
        }
        if row_candidates.is_empty() {
            continue;
        }
        if !by_score {
            plan.candidates.extend(row_candidates);
        } else if primary_count < MAX_PER_PROVIDER {
            *per_provider.entry(entry.id.clone()).or_default() += 1;
            primary_rows += 1;
            primary.extend(row_candidates);
        } else {
            *overflow_per_provider.entry(entry.id.clone()).or_default() += 1;
            overflow.extend(row_candidates);
        }
    }
    if by_score {
        plan.candidates = primary;
        // Append overflow rows after all providers' primary slots so single-provider setups keep
        // up to MAX_TRIES models while multi-provider setups always have other providers first.
        let mut rows = primary_rows;
        let mut last_row = None;
        for c in overflow {
            if last_row != Some(c.row) {
                if rows >= MAX_PLAN_ROWS {
                    break;
                }
                rows += 1;
                last_row = Some(c.row);
            }
            plan.candidates.push(c);
        }
    }
    Ok(plan)
}

/// A model the provider gives this key no quota for.
pub const NOT_IN_PLAN: &str = "Not in this plan.";

/// The state of an Auto row's model on one key: the key's own, the model's rest, or a limit that
/// is reached.
pub fn row_status(router: &Router, entry: &Entry, key: &str, model: &str) -> Status {
    let mut status = router.health.model_status(&entry.id, key, model);
    if status.state == State::Failed {
        return status;
    }
    if router.quota.not_in_plan((&entry.id, key, model), now_ms()) {
        return Status {
            state: State::Limited,
            detail: Some(NOT_IN_PLAN.into()),
            checked_at: status.checked_at,
            retry_at: None,
        };
    }
    if status.state == State::Limited {
        return status;
    }
    // The key works, which says nothing about a model that hasn't answered yet.
    if status.state == State::Working && !router.scores.has_answered(&entry.id, model) {
        status.state = State::Unchecked;
    }
    match router
        .quota
        .blocked((&entry.id, key, model), &entry.limits, now_ms())
    {
        Some((why, until)) => Status {
            state: State::Limited,
            detail: Some(format!("{}{}.", why[..1].to_uppercase(), &why[1..])),
            checked_at: status.checked_at,
            retry_at: Some(until),
        },
        None => status,
    }
}

/// The row of the owner's order that would answer now: the first switched-on one with a key and
/// model that aren't resting, refused or at a limit.
pub fn next_auto_row(router: &Router, data: &Data) -> Option<usize> {
    data.auto
        .iter()
        .position(|row| row.enabled && can_answer(router, data, &row.entry_id, &row.model))
}

/// The one sentence for a request nobody could answer, and the seconds until the first of them
/// is back, if any is resting.
pub fn used_up(skipped: &[Skip], now: u64) -> (String, Option<u64>) {
    const NAMED: usize = 6;
    let back = skipped
        .iter()
        .filter_map(|s| s.retry_at)
        .min()
        .map(|at| at.saturating_sub(now).div_ceil(1000).max(1));
    let mut tried: Vec<String> = Vec::new();
    for s in skipped {
        let line = format!("{} ({})", s.label, s.why.trim_end_matches('.'));
        if !tried.contains(&line) {
            tried.push(line);
        }
    }
    let more = tried.len().saturating_sub(NAMED);
    tried.truncate(NAMED);
    let mut text = format!("No API provider could answer: {}", tried.join(", "));
    if more > 0 {
        text.push_str(&format!(" and {more} more"));
    }
    if let Some(secs) = back {
        let wait = match secs {
            0..90 => format!("{secs} s"),
            90..5400 => format!("{} min", secs.div_ceil(60)),
            _ => format!("{} h", secs.div_ceil(3600)),
        };
        text.push_str(&format!("; the first is back in {wait}"));
    }
    text.push('.');
    (text, back)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(list: &[(&str, &str)]) -> Vec<(String, String)> {
        list.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn retry_after_reads_seconds_dates_and_reset_headers() {
        let now = 1_700_000_000_000;
        let wait = |h: &[(&str, &str)]| retry_after(&headers(h), now).map(|d| d.as_secs());
        assert_eq!(wait(&[("retry-after", "7")]), Some(7));
        // 2023-11-14 22:13:20 GMT is `now`.
        assert_eq!(
            wait(&[("retry-after", "Tue, 14 Nov 2023 22:14:20 GMT")]),
            Some(60)
        );
        assert_eq!(wait(&[("x-ratelimit-reset", "1700000030000")]), Some(30));
        assert_eq!(wait(&[("x-ratelimit-reset", "1700000045")]), Some(45));
        assert_eq!(wait(&[("ratelimit-reset", "12")]), Some(12));
        let groq = [
            ("x-ratelimit-reset-requests", "2m59.56s"),
            ("x-ratelimit-reset-tokens", "7.66s"),
        ];
        assert_eq!(wait(&groq), Some(7));
        let spent = [groq[0], groq[1], ("x-ratelimit-remaining-requests", "0")];
        assert_eq!(wait(&spent), Some(179));
        assert_eq!(wait(&[("retry-after", "soon")]), None);
        assert_eq!(wait(&[]), None);
    }

    #[test]
    fn errors_are_told_apart() {
        let key = SecretString::new("sk-test-ABCDEF0123456789");
        let c = |status, body: &str| classify(status, &[], body.as_bytes(), Some(&key));
        assert_eq!(c(429, "{}"), Failure::Limited(None));
        assert_eq!(c(402, "{}"), Failure::NoCredit);
        assert!(matches!(c(401, ""), Failure::Refused(_)));
        assert!(matches!(c(403, ""), Failure::Refused(_)));
        assert!(matches!(
            c(
                400,
                r#"[{"error":{"message":"API key not valid. Pass one."}}]"#
            ),
            Failure::Refused(_)
        ));
        assert!(matches!(
            c(403, r#"{"error":{"message":"The model `x` is blocked."}}"#),
            Failure::Rejected(403, _)
        ));
        let paid = r#"{"error":{"message":"You need to sign in to use this model."}}"#;
        assert!(matches!(c(401, paid), Failure::Rejected(401, _)));
        assert!(matches!(
            c(
                401,
                r#"{"error":{"message":"Invalid API key for model x"}}"#
            ),
            Failure::Refused(_)
        ));
        for said in ["Invalid token for model x", "Unauthorized to use model x"] {
            let body = json!({"error": {"message": said}}).to_string();
            assert!(matches!(c(401, &body), Failure::Refused(_)), "{said}");
        }
        // Without a key there is none to refuse.
        assert!(matches!(
            classify(401, &[], b"", None),
            Failure::Rejected(401, _)
        ));
        for status in [400, 404, 413, 422] {
            assert!(matches!(c(status, "{}"), Failure::Rejected(s, _) if s == status));
        }
        for status in [500, 503, 302] {
            assert!(matches!(c(status, ""), Failure::Unavailable(_)));
        }
        let inline = json!({"error": {"code": 429, "message": "slow down"}});
        assert_eq!(classify_inline(&inline, None), Failure::Limited(None));
    }

    #[test]
    fn a_key_never_stays_in_error_text() {
        let key = SecretString::new("sk-test-ABCDEF0123456789");
        for said in [
            "bad key sk-test-ABCDEF0123456789 given",
            "Incorrect key: sk-test****789",
            "ends in ****456789.",
        ] {
            let body = json!({"error": {"message": said}}).to_string();
            let text = classify(401, &[], body.as_bytes(), Some(&key)).text();
            assert!(
                !text.contains("sk-test") && !text.contains("456789"),
                "{text}"
            );
        }
        // Cut only after the key is gone.
        let long = format!("{}{}", "x".repeat(MAX_ERROR - 8), key.expose());
        assert!(!scrub(&long, Some(&key)).contains("sk-te"));
    }

    #[test]
    fn the_used_up_sentence_names_what_was_tried_and_the_first_back() {
        let skip = |label: &str, retry_at| Skip {
            label: label.into(),
            why: "out of quota".into(),
            retry_at,
        };
        let (text, back) = used_up(
            &[
                skip("Groq a", Some(160_000)),
                skip("Mistral b", Some(43_000)),
            ],
            1_000,
        );
        assert_eq!(back, Some(42));
        assert_eq!(
            text,
            "No API provider could answer: Groq a (out of quota), Mistral b (out of quota); the first is back in 42 s."
        );
    }
}
