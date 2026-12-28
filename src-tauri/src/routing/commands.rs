//! The API providers page's commands (T-193): add and remove providers and keys, check them,
//! switch models and set the Auto order. A key comes in once, is checked, and goes to Credential
//! Manager; only its last 4 characters ever go back to the UI.

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde::Serialize;

use super::Router;
use super::catalog::Provider;
use super::compress::Level;
use super::health::{ModelInfo, State, Status};
use super::quota::{self, Limit, ModelUse, OwnLimit};
use super::route::{self, Failure};
use super::score::{Mode, Scores};
use super::store::{self, AutoRow, Compression, Data, Entry, Key, key_target};
use crate::providers::credentials::{SecretString, mask_key};

const MAX_LABEL: usize = 60;
const MAX_KEY: usize = 2000;
/// How many models a check tries before it gives up on getting an answer.
const PROBES: usize = 5;
/// How long the first of them has before the others are asked too.
const FIRST_PROBE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 8 });

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyView {
    pub id: String,
    pub label: String,
    pub masked: Option<String>,
    pub enabled: bool,
    pub state: State,
    pub detail: Option<String>,
    pub checked_at: Option<u64>,
    pub retry_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryView {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub fields: BTreeMap<String, String>,
    pub keyless: bool,
    pub keys: Vec<KeyView>,
    pub state: State,
    pub detail: Option<String>,
    pub model_count: usize,
    pub models_on: usize,
    pub checked_at: Option<u64>,
    pub retry_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoView {
    pub entry_id: String,
    pub model: String,
    pub enabled: bool,
    pub state: State,
    pub detail: Option<String>,
    /// The one Auto would use now.
    pub next: bool,
    pub retry_at: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub catalog: Vec<Provider>,
    pub entries: Vec<EntryView>,
    pub auto: Vec<AutoView>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelView {
    pub id: String,
    pub context_window: Option<u64>,
    pub tools: Option<bool>,
    /// The provider marks it free, by price, plan or name.
    pub free: bool,
    pub enabled: bool,
}

/// One model of the Central API tab. Shares are 0 to 1, None when not known or not measured.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RankedView {
    pub entry_id: String,
    pub entry_name: String,
    pub model: String,
    pub quality: Option<f64>,
    pub reliability: Option<f64>,
    pub speed: Option<f64>,
    pub quota_left: Option<f64>,
    pub score: f64,
    pub state: State,
    pub detail: Option<String>,
    pub retry_at: Option<u64>,
    pub next: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RankingView {
    pub mode: Mode,
    pub rows: Vec<RankedView>,
    /// When the public quality scores were read.
    pub quality_at: Option<u64>,
}

/// One key of the Quota tab.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaKey {
    pub id: String,
    pub label: String,
    pub masked: Option<String>,
    pub request_limit: Option<Limit>,
    pub token_limit: Option<Limit>,
    pub models: Vec<ModelUse>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaEntry {
    pub id: String,
    pub name: String,
    pub requests: u64,
    pub tokens: u64,
    pub request_limit: Option<Limit>,
    pub token_limit: Option<Limit>,
    /// Limits exist, but only per model.
    pub per_model: bool,
    pub resets_at: Option<u64>,
    pub keys: Vec<QuotaKey>,
    pub own_limits: Vec<OwnLimit>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaView {
    pub entries: Vec<QuotaEntry>,
    pub budget: quota::budget::Budget,
}

/// What a check found out about a key that wasn't refused.
enum Checked {
    /// With the model that answered the test message.
    Working(String),
    /// Out of quota or credit as a whole.
    Limited(Failure),
    /// The key is good, but the models that were asked have no quota or credit.
    Known,
    /// Not refused, but no test message went through.
    Unsure(String),
}

/// The models a check met a limit of, each with the answer that told it.
type Limits = Vec<(String, route::Refusal)>;

struct Verified {
    checked: Checked,
    limits: Limits,
    models: Option<Vec<ModelInfo>>,
}

/// The key as it will be stored, or why it can't be one.
fn clean_key(key: &str) -> Result<SecretString, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste the API key first.".into());
    }
    if key.len() > MAX_KEY || key.chars().any(|c| c.is_control() || c == ' ') {
        return Err("This doesn't look like an API key: it has spaces or is too long.".into());
    }
    Ok(SecretString::new(key))
}

fn clean_label(
    label: Option<String>,
    key: Option<&SecretString>,
) -> Result<Option<String>, String> {
    let label = label
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty());
    if let Some(l) = &label {
        if l.chars().count() > MAX_LABEL || l.chars().any(char::is_control) {
            return Err("Use a shorter name for the key.".into());
        }
        // The label is written to the file, which holds no secrets.
        if key.is_some_and(|k| l.contains(k.expose())) {
            return Err("Don't put the key in its name.".into());
        }
    }
    Ok(label)
}

fn new_id() -> Result<String, String> {
    let mut id = crate::orchestrator::hub_mcp::generate_hex_token()?;
    id.truncate(12);
    Ok(id)
}

/// The models worth a test message, the likeliest to answer first: switched-on ones, those listed
/// with tools and free, then by public quality, as a list in the alphabet's order can begin with
/// retired and special ones (NVIDIA's does).
fn probe_order(
    scores: &Scores,
    switched: &BTreeMap<String, bool>,
    models: &[ModelInfo],
) -> Vec<String> {
    let mut on: Vec<(&ModelInfo, f64)> = models
        .iter()
        .zip(store::models_on(switched, models))
        .filter(|(_, on)| *on)
        .map(|(m, _)| (m, scores.public_quality(&m.id)))
        .collect();
    // Stable: free models come before paid ones, then tool-capable models, then quality.
    on.sort_by(|(a, qa), (b, qb)| {
        let group = |m: &ModelInfo| (!m.free, m.tools != Some(true));
        group(a).cmp(&group(b)).then(qb.total_cmp(qa))
    });
    on.into_iter().map(|(m, _)| m.id.clone()).collect()
}

/// Sends a test message to up to `PROBES` of `models`: the first alone, as it mostly answers, then
/// the others at once, so one that is gone, silent or overloaded doesn't decide about the key.
/// What a 429 says goes to `limits`, by model. `some_free`: the
/// provider lists models without a price. Err when the key is refused.
fn test_message(
    base: &str,
    key: Option<&SecretString>,
    models: &[String],
    some_free: bool,
    limits: &mut Limits,
) -> Result<Checked, String> {
    let all = models.len();
    let (tx, rx) = mpsc::channel();
    let ask = |model: &String, timeout| {
        let (tx, base, key, model) = (
            tx.clone(),
            base.to_string(),
            key.cloned(),
            model.to_string(),
        );
        // Not waited for once another one answered; its timeout ends it.
        std::thread::spawn(move || {
            let said = route::probe(&base, key.as_ref(), &model, timeout);
            let _ = tx.send((model, said));
        });
    };
    let mut refused = None;
    let mut refusals = 0;
    let mut unsure = None;
    let mut gone = None;
    let mut limited = None;
    let mut spent = 0;
    let mut unpaid = false;
    let mut models = models.iter().take(PROBES);
    let mut waiting = 0;
    if let Some(first) = models.next() {
        ask(first, FIRST_PROBE);
        waiting = 1;
    }
    let mut others = Some(models);
    while waiting > 0 {
        // Longer than any of them takes: only a crashed one is still missing then.
        let Ok((model, said)) = rx.recv_timeout(route::CHECK_TIMEOUT * 2) else {
            break;
        };
        waiting -= 1;
        match said {
            Ok(()) => return Ok(Checked::Working(model)),
            // Limits are mostly per model: another one may answer.
            Err((f @ Failure::Limited(_), said)) => {
                limited = Some(f);
                limits.extend(said.map(|s| (model, s)));
                spent += 1;
            }
            Err((Failure::NoCredit, _)) => unpaid = true,
            // 401 is the key; a 403 can be about one model, so the others are asked too.
            Err((Failure::Refused(why), _)) if why.starts_with("HTTP 401") => return Err(why),
            Err((Failure::Refused(why), _)) => {
                refused = Some(why);
                refusals += 1;
            }
            // The model is gone, which says nothing about the key.
            Err((Failure::Rejected(404 | 410, why), _)) => gone = Some(why),
            Err((f, _)) => unsure = Some(format!("{model} didn't answer the test: {}", f.text())),
        }
        for model in others.take().into_iter().flatten() {
            ask(model, route::CHECK_TIMEOUT);
            waiting += 1;
        }
    }
    if let Some(f) = limited {
        // Others may still have quota: the best models are often not in a free plan.
        return Ok(if spent < all {
            Checked::Known
        } else {
            Checked::Limited(f)
        });
    }
    if unpaid {
        // Its free models still answer; a paid one rests when it is used.
        return Ok(if some_free {
            Checked::Known
        } else {
            Checked::Limited(Failure::NoCredit)
        });
    }
    // Twice is the key, whatever else happened: one 403 can be a model the plan doesn't have.
    if refusals > 1 {
        return Err(refused.unwrap_or_default());
    }
    match (unsure.or(gone.filter(|_| refused.is_none())), refused) {
        (None, Some(why)) => Err(why),
        (Some(why), _) => Ok(Checked::Unsure(why)),
        (None, None) => Ok(Checked::Unsure("It lists no chat models.".into())),
    }
}

/// Checks a key before it is saved: reads the model list, then sends one tiny message. A refused
/// key, or a provider that can't be asked at all, is an error and nothing is saved.
fn verify(
    scores: &Scores,
    provider: &Provider,
    fields: &BTreeMap<String, String>,
    key: Option<&SecretString>,
    switched: &BTreeMap<String, bool>,
) -> Result<Verified, String> {
    let name = &provider.name;
    let refused = |why: String| format!("{name} refused the key. {why}");
    let url = provider.models_url(fields)?;
    let models = match route::fetch_models(&provider.id, &url, key) {
        Ok(m) => m,
        Err(f @ (Failure::Limited(_) | Failure::NoCredit)) => {
            return Ok(Verified {
                checked: Checked::Limited(f),
                limits: Limits::new(),
                models: None,
            });
        }
        Err(Failure::Refused(why)) => return Err(refused(why)),
        Err(f) => return Err(format!("Couldn't check with {name}. {}", f.text())),
    };
    let mut limits = Limits::new();
    let checked = test_message(
        &provider.base(fields)?,
        key,
        &probe_order(scores, switched, &models),
        models.iter().any(|m| m.free),
        &mut limits,
    )
    .map_err(refused)?;
    Ok(Verified {
        checked,
        limits,
        models: Some(models),
    })
}

impl Router {
    fn catalog_entry(&self, id: &str) -> Result<&Provider, String> {
        self.provider(id)
            .ok_or_else(|| "The router doesn't know this provider.".to_string())
    }

    fn added(&self, data: &Data, id: &str) -> Result<Entry, String> {
        data.entry(id)
            .cloned()
            .ok_or_else(|| "This provider isn't added.".to_string())
    }

    fn view_of(&self, id: &str) -> Result<EntryView, String> {
        let data = self.store.read();
        let entry = self.added(&data, id)?;
        Ok(self.entry_view(&entry, self.catalog_entry(id)?))
    }

    fn key_view(&self, entry: &str, key: &Key) -> KeyView {
        let stored = self
            .secrets
            .load(&key_target(entry, &key.id))
            .ok()
            .flatten();
        let mut status = self.health.status(entry, &key.id);
        if stored.is_none() {
            status.state = State::Failed;
            status.detail = Some("The saved key is missing. Remove it and add it again.".into());
        } else if !key.enabled {
            status.state = State::Off;
        }
        KeyView {
            id: key.id.clone(),
            label: key.label.clone(),
            masked: stored.and_then(|k| mask_key(k.expose())),
            enabled: key.enabled,
            state: status.state,
            detail: status.detail,
            checked_at: status.checked_at,
            retry_at: status.retry_at,
        }
    }

    /// An entry's state from its switched-on keys: the best of them.
    fn entry_status(&self, entry: &Entry, provider: &Provider) -> Status {
        self.best_status(entry, provider, |key| self.health.status(&entry.id, key))
    }

    /// The best state of an entry's switched-on keys, each as `of` sees it.
    fn best_status(
        &self,
        entry: &Entry,
        provider: &Provider,
        of: impl Fn(&str) -> Status,
    ) -> Status {
        let off = |why: Option<&str>| Status {
            state: State::Off,
            detail: why.map(str::to_string),
            checked_at: None,
            retry_at: None,
        };
        if !entry.enabled {
            return off(None);
        }
        let all: Vec<Status> = route::key_slots(entry, provider)
            .iter()
            .map(|(key, _)| of(key))
            .collect();
        let checked_at = all.iter().filter_map(|s| s.checked_at).max();
        [
            State::Working,
            State::Unchecked,
            State::Limited,
            State::Failed,
        ]
        .iter()
        .find_map(|state| {
            // For limited keys, the one that is back first.
            all.iter()
                .filter(|s| s.state == *state)
                .min_by_key(|s| s.retry_at.unwrap_or(u64::MAX))
        })
        .map_or_else(
            || off(Some("No key is switched on.")),
            |s| Status {
                checked_at,
                ..s.clone()
            },
        )
    }

    fn entry_view(&self, entry: &Entry, provider: &Provider) -> EntryView {
        let list = self.health.models(&entry.id).unwrap_or_default();
        let status = self.entry_status(entry, provider);
        EntryView {
            id: entry.id.clone(),
            name: provider.name.clone(),
            enabled: entry.enabled,
            fields: entry.fields.clone(),
            keyless: provider.keyless,
            keys: entry
                .keys
                .iter()
                .map(|k| self.key_view(&entry.id, k))
                .collect(),
            state: status.state,
            detail: status.detail,
            model_count: list.len(),
            models_on: store::models_on(&entry.models, &list)
                .iter()
                .filter(|on| **on)
                .count(),
            checked_at: status
                .checked_at
                .or_else(|| self.health.listed_at(&entry.id)),
            retry_at: status.retry_at,
        }
    }

    /// Everything the page shows. Never waits on a provider: stale lists are read in the
    /// background.
    pub fn overview(self: &Arc<Self>) -> Overview {
        self.refresh_stale();
        self.refresh_quota();
        self.refresh_quality();
        let data = self.store.read();
        let next = route::next_auto_row(self, &data);
        let entries = data
            .entries
            .iter()
            .filter_map(|e| Some(self.entry_view(e, self.provider(&e.id)?)))
            .collect();
        let auto = data
            .auto
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let found = data.entry(&row.entry_id).zip(self.provider(&row.entry_id));
                let status = found.filter(|_| row.enabled).map(|(e, p)| {
                    self.best_status(e, p, |key| route::row_status(self, e, key, &row.model))
                });
                let (state, detail, retry_at) = status.map_or((State::Off, None, None), |s| {
                    (s.state, s.detail, s.retry_at)
                });
                AutoView {
                    entry_id: row.entry_id.clone(),
                    model: row.model.clone(),
                    enabled: row.enabled,
                    state,
                    detail,
                    next: next == Some(i),
                    retry_at,
                }
            })
            .collect();
        Overview {
            catalog: self.catalog().to_vec(),
            entries,
            auto,
        }
    }

    /// The Quota tab: what each added provider used since `since`, and its limits.
    pub fn quota_view(self: &Arc<Self>, since: u64) -> QuotaView {
        self.refresh_quota();
        let now = crate::providers::now_ms();
        let data = self.store.read();
        let entries = data
            .entries
            .iter()
            .filter_map(|e| Some(self.quota_entry(e, self.provider(&e.id)?, since, now)))
            .collect();
        let models = route::choices(self, &data);
        let sources: Vec<_> = data
            .entries
            .iter()
            .filter(|e| self.usable(e))
            .filter_map(|e| {
                let provider = self.provider(&e.id)?;
                // Nothing is left where the provider wants payment first.
                if self.entry_status(e, provider).detail.as_deref() == Some(route::NO_CREDIT) {
                    return None;
                }
                Some(quota::budget::Source {
                    id: &e.id,
                    name: &provider.name,
                    keys: route::key_slots(e, provider)
                        .into_iter()
                        .map(|(id, _)| id)
                        .collect(),
                    models: models
                        .iter()
                        .filter(|(id, _)| *id == e.id)
                        .map(|(_, m)| m.id.clone())
                        .collect(),
                    own: &e.limits,
                })
            })
            .collect();
        let budget = self.quota.budget(&sources, now);
        QuotaView { entries, budget }
    }

    fn quota_entry(&self, entry: &Entry, provider: &Provider, since: u64, now: u64) -> QuotaEntry {
        let mut slots: Vec<(String, String)> = entry
            .keys
            .iter()
            .map(|k| (k.id.clone(), k.label.clone()))
            .collect();
        if slots.is_empty() {
            slots.push(Default::default());
        }
        let keys: Vec<QuotaKey> = slots
            .into_iter()
            .map(|(id, label)| {
                let used = self.quota.view(&entry.id, &id, &entry.limits, since, now);
                let stored = self.secrets.load(&key_target(&entry.id, &id));
                QuotaKey {
                    masked: stored.ok().flatten().and_then(|k| mask_key(k.expose())),
                    id,
                    label,
                    request_limit: used.request_limit,
                    token_limit: used.token_limit,
                    models: used.models,
                }
            })
            .collect();
        let models = || keys.iter().flat_map(|k| &k.models);
        // A limit of the whole key stands for the provider, added up over its keys. So does the
        // only model's; limits of several models can't be added to one that means something.
        let whole = |of_key: fn(&QuotaKey) -> &Option<Limit>,
                     of_model: fn(&ModelUse) -> &Option<Limit>| {
            let limits: Vec<&Limit> = keys.iter().filter_map(|k| of_key(k).as_ref()).collect();
            let limits = match (limits.is_empty(), models().count()) {
                (true, 1) => models().filter_map(|m| of_model(m).as_ref()).collect(),
                _ => limits,
            };
            let first = (*limits.first()?).clone();
            Some(Limit {
                // A provider may give a huge number for "no limit".
                used: limits.iter().fold(0, |a: u64, l| a.saturating_add(l.used)),
                limit: limits.iter().fold(0, |a: u64, l| a.saturating_add(l.limit)),
                resets_at: limits.iter().filter_map(|l| l.resets_at).min(),
                ..first
            })
        };
        let request_limit = whole(|k| &k.request_limit, |m| &m.request_limit);
        let token_limit = whole(|k| &k.token_limit, |m| &m.token_limit);
        let per_model = request_limit.is_none()
            && token_limit.is_none()
            && models().any(|m| m.request_limit.is_some() || m.token_limit.is_some());
        QuotaEntry {
            id: entry.id.clone(),
            name: provider.name.clone(),
            requests: models().fold(0, |a: u64, m| a.saturating_add(m.requests)),
            tokens: models().fold(0, |a: u64, m| a.saturating_add(m.tokens)),
            resets_at: quota::resets(&request_limit, &token_limit),
            request_limit,
            token_limit,
            per_model,
            own_limits: entry.limits.clone(),
            keys,
        }
    }

    /// The Central API tab: every model that takes part with its score, those that can answer now
    /// first. No rows in the owner's order, which `overview` holds.
    pub fn ranking(self: &Arc<Self>) -> RankingView {
        self.refresh_stale();
        self.refresh_quality();
        let data = self.store.read();
        let ranked = if data.routing == Mode::Order {
            Vec::new()
        } else {
            route::ranked(self, &data, &route::Need::default())
        };
        let mut rows: Vec<RankedView> = ranked
            .into_iter()
            .filter_map(|r| {
                let entry = data.entry(&r.entry_id)?;
                let provider = self.provider(&r.entry_id)?;
                let status = self.best_status(entry, provider, |key| {
                    route::row_status(self, entry, key, &r.model)
                });
                Some(RankedView {
                    entry_name: provider.name.clone(),
                    entry_id: r.entry_id,
                    model: r.model,
                    quality: r.score.quality,
                    reliability: r.score.reliability,
                    speed: r.score.speed,
                    quota_left: r.quota_left,
                    score: r.score.total,
                    state: status.state,
                    detail: status.detail,
                    retry_at: status.retry_at,
                    next: false,
                })
            })
            .collect();
        let out = |r: &RankedView| matches!(r.state, State::Failed | State::Limited | State::Off);
        rows.sort_by_key(out);
        if let Some(first) = rows.first_mut()
            && !out(first)
        {
            first.next = true;
        }
        RankingView {
            mode: data.routing,
            rows,
            quality_at: self.scores.quality_at(),
        }
    }

    pub fn set_routing(self: &Arc<Self>, mode: Mode) -> Result<RankingView, String> {
        self.store.update(|data| {
            data.routing = mode;
            Ok(())
        })?;
        self.changed();
        Ok(self.ranking())
    }

    /// Sets the owner's daily limits of one provider: one per model (or for the whole key), each
    /// with at least one number.
    pub fn set_limits(&self, id: &str, limits: Vec<OwnLimit>) -> Result<(), String> {
        let mut seen = std::collections::HashSet::new();
        for l in &limits {
            if l.requests.is_none() && l.tokens.is_none() {
                return Err("Enter a number of requests or tokens.".into());
            }
            if l.requests == Some(0) || l.tokens == Some(0) {
                return Err("A limit has to be above 0.".into());
            }
            if l.model
                .as_deref()
                .is_some_and(|m| !crate::chats::runs::valid_model(m))
            {
                return Err("That model name isn't valid.".into());
            }
            if !seen.insert(&l.model) {
                return Err("There is already a limit for that model.".into());
            }
        }
        self.store.update(|data| {
            data.entry_mut(id)
                .ok_or("This provider isn't added.")?
                .limits = limits.clone();
            Ok(())
        })?;
        self.changed();
        Ok(())
    }

    /// Notes what a check found about one key.
    fn note(&self, entry: &str, key: &str, checked: &Checked, limits: &Limits) {
        match checked {
            Checked::Working(model) => {
                // The test message counts towards the day too.
                self.quota
                    .answered((entry, key, model), 2, &[], crate::providers::now_ms());
                self.health.worked(entry, key)
            }
            Checked::Limited(f) => self.health.record(entry, key, "", f),
            Checked::Known => self.health.worked(entry, key),
            Checked::Unsure(why) => self.health.unsure(entry, key, why),
        };
        // Only the models that were asked rest, as with any request.
        let now = crate::providers::now_ms();
        for (model, said) in limits {
            let told = route::retry_after(&said.headers, now);
            let wait =
                self.quota
                    .refused((entry, key, model), &said.headers, &said.body, told, now);
            self.health
                .record(entry, key, model, &Failure::Limited(wait));
        }
    }

    fn keep_list(&self, entry: &str, models: Option<Vec<ModelInfo>>) {
        self.health.invalidate(entry);
        if models.is_some() {
            let generation = self.health.list_generation(entry);
            self.health.finish_list(entry, generation, models);
        }
    }

    /// Checks a provider's address and key, saves both, and puts one of its models at the end of
    /// Auto.
    pub fn connect(
        &self,
        id: &str,
        fields: &BTreeMap<String, String>,
        key: Option<String>,
    ) -> Result<EntryView, String> {
        let provider = self.catalog_entry(id)?.clone();
        let already = format!("{} is already added.", provider.name);
        if self.store.read().entry(id).is_some() {
            return Err(already);
        }
        let fields = provider.check_fields(fields)?;
        let key = key.filter(|k| !k.trim().is_empty());
        let key = match key {
            Some(k) => Some(clean_key(&k)?),
            None if provider.keyless => None,
            None => return Err("Paste the API key first.".into()),
        };
        let found = verify(
            &self.scores,
            &provider,
            &fields,
            key.as_ref(),
            &BTreeMap::new(),
        )?;

        let key_id = match &key {
            Some(_) => new_id()?,
            None => String::new(),
        };
        if let Some(k) = &key {
            self.secrets.save(&key_target(id, &key_id), k.expose())?;
        }
        let models = found.models.as_deref().unwrap_or_default();
        let first = probe_order(&self.scores, &BTreeMap::new(), models)
            .into_iter()
            .next();
        let saved = self.store.update(|data| {
            if data.entry(id).is_some() {
                return Err(already.clone());
            }
            data.entries.push(Entry {
                id: id.to_string(),
                enabled: true,
                fields: fields.clone(),
                keys: key
                    .iter()
                    .map(|_| Key {
                        id: key_id.clone(),
                        label: "Key 1".into(),
                        enabled: true,
                    })
                    .collect(),
                models: BTreeMap::new(),
                limits: Vec::new(),
            });
            data.auto.retain(|r| r.entry_id != id);
            data.auto.extend(first.map(|model| AutoRow {
                entry_id: id.to_string(),
                model,
                enabled: true,
            }));
            Ok(())
        });
        if let Err(e) = saved {
            if key.is_some() {
                let _ = self.secrets.delete(&key_target(id, &key_id));
            }
            return Err(e);
        }
        self.health.forget(id);
        self.note(id, &key_id, &found.checked, &found.limits);
        self.keep_list(id, found.models);
        self.changed();
        self.view_of(id)
    }

    pub fn set_provider_enabled(&self, id: &str, enabled: bool) -> Result<EntryView, String> {
        self.store.update(|data| {
            data.entry_mut(id)
                .ok_or("This provider isn't added.")?
                .enabled = enabled;
            Ok(())
        })?;
        self.changed();
        self.view_of(id)
    }

    /// Takes a provider out, with its keys and Auto rows.
    pub fn remove_provider(&self, id: &str) -> Result<(), String> {
        let entry = self.added(&self.store.read(), id)?;
        for key in &entry.keys {
            self.secrets.delete(&key_target(id, &key.id))?;
        }
        self.store.update(|data| {
            data.entries.retain(|e| e.id != id);
            data.auto.retain(|r| r.entry_id != id);
            Ok(())
        })?;
        self.health.forget(id);
        self.quota.forget(id, None);
        self.scores.forget(id);
        self.changed();
        Ok(())
    }

    pub fn add_key(&self, id: &str, label: Option<String>, key: &str) -> Result<EntryView, String> {
        let provider = self.catalog_entry(id)?.clone();
        let entry = self.added(&self.store.read(), id)?;
        let key = clean_key(key)?;
        let label = clean_label(label, Some(&key))?
            .unwrap_or_else(|| format!("Key {}", entry.keys.len() + 1));
        let found = verify(
            &self.scores,
            &provider,
            &entry.fields,
            Some(&key),
            &entry.models,
        )?;

        let key_id = new_id()?;
        self.secrets.save(&key_target(id, &key_id), key.expose())?;
        let saved = self.store.update(|data| {
            data.entry_mut(id)
                .ok_or("This provider isn't added.")?
                .keys
                .push(Key {
                    id: key_id.clone(),
                    label,
                    enabled: true,
                });
            Ok(())
        });
        if let Err(e) = saved {
            let _ = self.secrets.delete(&key_target(id, &key_id));
            return Err(e);
        }
        self.note(id, &key_id, &found.checked, &found.limits);
        self.keep_list(id, found.models);
        self.changed();
        self.view_of(id)
    }

    /// Renames or switches a key. It counts as edited, so a refused key is tried again.
    pub fn update_key(
        &self,
        id: &str,
        key_id: &str,
        label: Option<String>,
        enabled: Option<bool>,
    ) -> Result<EntryView, String> {
        let stored = self.secrets.load(&key_target(id, key_id)).ok().flatten();
        let label = clean_label(label, stored.as_ref())?;
        self.store.update(|data| {
            let key = data
                .entry_mut(id)
                .and_then(|e| e.keys.iter_mut().find(|k| k.id == key_id))
                .ok_or("This key isn't there any more.")?;
            if let Some(label) = label {
                key.label = label;
            }
            if let Some(enabled) = enabled {
                key.enabled = enabled;
            }
            Ok(())
        })?;
        self.health.reset(id, key_id);
        self.health.invalidate(id);
        self.changed();
        self.view_of(id)
    }

    pub fn remove_key(&self, id: &str, key_id: &str) -> Result<EntryView, String> {
        let entry = self.added(&self.store.read(), id)?;
        if !entry.keys.iter().any(|k| k.id == key_id) {
            return Err("This key isn't there any more.".into());
        }
        self.secrets.delete(&key_target(id, key_id))?;
        self.store.update(|data| {
            if let Some(e) = data.entry_mut(id) {
                e.keys.retain(|k| k.id != key_id);
            }
            Ok(())
        })?;
        self.quota.forget(id, Some(key_id));
        self.health.reset(id, key_id);
        self.health.invalidate(id);
        self.changed();
        self.view_of(id)
    }

    /// Puts the keys in the order given; any not named keep theirs, after them.
    pub fn order_keys(&self, id: &str, key_ids: &[String]) -> Result<EntryView, String> {
        self.store.update(|data| {
            let entry = data.entry_mut(id).ok_or("This provider isn't added.")?;
            entry.keys.sort_by_key(|k| {
                key_ids
                    .iter()
                    .position(|i| *i == k.id)
                    .unwrap_or(key_ids.len())
            });
            Ok(())
        })?;
        self.changed();
        self.view_of(id)
    }

    /// Reads the model list again, then sends one tiny message with every switched-on key.
    pub fn check(&self, id: &str) -> Result<EntryView, String> {
        let provider = self.catalog_entry(id)?.clone();
        let entry = self.added(&self.store.read(), id)?;
        let slots = route::key_slots(&entry, &provider);
        // A check starts over: the plan may have changed.
        self.quota.forget_limits(id);
        for (key_id, _) in &slots {
            self.health.reset(id, key_id);
        }
        let base = provider.base(&entry.fields)?;
        let url = provider.models_url(&entry.fields)?;
        self.health.invalidate(id);
        let generation = self.health.list_generation(id);
        let mut list = self.health.models(id);
        let mut read = false;
        for (key_id, _) in &slots {
            let key = if key_id.is_empty() {
                None
            } else {
                match self.secrets.load(&key_target(id, key_id))? {
                    Some(k) => Some(k),
                    None => continue,
                }
            };
            if !read {
                match route::fetch_models(id, &url, key.as_ref()) {
                    Ok(models) => {
                        list = Some(models.clone());
                        self.health.finish_list(id, generation, Some(models));
                        read = true;
                    }
                    Err(f @ (Failure::Refused(_) | Failure::Limited(_) | Failure::NoCredit)) => {
                        self.health.record(id, key_id, "", &f);
                        continue;
                    }
                    Err(f) => {
                        self.health.unsure(id, key_id, &f.text());
                        continue;
                    }
                }
            }
            let models = list.as_deref().unwrap_or_default();
            let mut limits = Limits::new();
            match test_message(
                &base,
                key.as_ref(),
                &probe_order(&self.scores, &entry.models, models),
                models.iter().any(|m| m.free),
                &mut limits,
            ) {
                Ok(checked) => self.note(id, key_id, &checked, &limits),
                Err(why) => {
                    self.health.record(id, key_id, "", &Failure::Refused(why));
                }
            }
        }
        if !read {
            self.health.finish_list(id, generation, None);
        }
        self.changed();
        self.view_of(id)
    }

    /// The provider's models and whether each is on. Reads the list first if it never was.
    pub fn provider_models(self: &Arc<Self>, id: &str) -> Result<Vec<ModelView>, String> {
        let entry = self.added(&self.store.read(), id)?;
        match self.health.models(id) {
            Some(_) => self.refresh_in_background(id),
            None => {
                let generation = self.health.list_generation(id);
                self.read_list(id, generation).map_err(|f| f.text())?;
            }
        }
        let list = self.health.models(id).unwrap_or_default();
        let on = store::models_on(&entry.models, &list);
        Ok(list
            .into_iter()
            .zip(on)
            .map(|(m, enabled)| ModelView {
                id: m.id,
                context_window: m.context_window,
                tools: m.tools,
                free: m.free,
                enabled,
            })
            .collect())
    }

    pub fn set_models(
        &self,
        id: &str,
        models: &[String],
        enabled: bool,
    ) -> Result<EntryView, String> {
        self.store.update(|data| {
            let entry = data.entry_mut(id).ok_or("This provider isn't added.")?;
            for model in models {
                if !crate::chats::runs::valid_model(model) {
                    return Err("That model name isn't valid.".into());
                }
                entry.models.insert(model.clone(), enabled);
            }
            Ok(())
        })?;
        self.changed();
        self.view_of(id)
    }

    /// Replaces the Auto order.
    pub fn set_auto(&self, items: Vec<AutoRow>) -> Result<(), String> {
        self.store.update(|data| {
            let mut seen = std::collections::HashSet::new();
            for row in &items {
                if data.entry(&row.entry_id).is_none()
                    || !crate::chats::runs::valid_model(&row.model)
                {
                    return Err("Central API can only use models of added providers.".into());
                }
                if !seen.insert((&row.entry_id, &row.model)) {
                    return Err("A model is in the list twice.".into());
                }
            }
            data.auto = items.clone();
            Ok(())
        })?;
        self.changed();
        Ok(())
    }
}

/// Runs `f` on the app's router, off the UI thread. Every command below wraps it in
/// `guard::answered`, written out in each so the guard's own test sees it.
async fn on_router<T: Send + 'static>(
    f: impl FnOnce(Arc<Router>) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<T, String> {
        let router = super::shared().ok_or("Central API isn't ready yet.")?;
        f(router)
    })
    .await
    .map_err(|e| format!("The Central API command failed: {e}"))?
}

#[tauri::command]
pub async fn api_providers() -> Result<Overview, String> {
    crate::guard::answered(on_router(|r| Ok(r.overview()))).await
}

#[tauri::command]
pub async fn connect_api_provider(
    id: String,
    fields: Option<BTreeMap<String, String>>,
    key: Option<String>,
) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| {
        r.connect(&id, &fields.unwrap_or_default(), key)
    }))
    .await
}

#[tauri::command]
pub async fn set_api_provider_enabled(id: String, enabled: bool) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| r.set_provider_enabled(&id, enabled))).await
}

#[tauri::command]
pub async fn remove_api_provider(id: String) -> Result<(), String> {
    crate::guard::answered(on_router(move |r| r.remove_provider(&id))).await
}

#[tauri::command]
pub async fn add_api_key(
    id: String,
    label: Option<String>,
    key: String,
) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| r.add_key(&id, label, &key))).await
}

#[tauri::command]
pub async fn update_api_key(
    id: String,
    key_id: String,
    label: Option<String>,
    enabled: Option<bool>,
) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| {
        r.update_key(&id, &key_id, label, enabled)
    }))
    .await
}

#[tauri::command]
pub async fn remove_api_key(id: String, key_id: String) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| r.remove_key(&id, &key_id))).await
}

#[tauri::command]
pub async fn order_api_keys(id: String, key_ids: Vec<String>) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| r.order_keys(&id, &key_ids))).await
}

#[tauri::command]
pub async fn check_api_provider(id: String) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| r.check(&id))).await
}

#[tauri::command]
pub async fn api_provider_models(id: String) -> Result<Vec<ModelView>, String> {
    crate::guard::answered(on_router(move |r| r.provider_models(&id))).await
}

#[tauri::command]
pub async fn set_api_models(
    id: String,
    models: Vec<String>,
    enabled: bool,
) -> Result<EntryView, String> {
    crate::guard::answered(on_router(move |r| r.set_models(&id, &models, enabled))).await
}

/// What each provider used since `since_ms`, and what is left.
#[tauri::command]
pub async fn api_quota(since_ms: u64) -> Result<QuotaView, String> {
    crate::guard::answered(on_router(move |r| Ok(r.quota_view(since_ms)))).await
}

/// How Central API picks, and every model's score.
#[tauri::command]
pub async fn api_ranking() -> Result<RankingView, String> {
    crate::guard::answered(on_router(|r| Ok(r.ranking()))).await
}

#[tauri::command]
pub async fn set_api_routing(mode: Mode) -> Result<RankingView, String> {
    crate::guard::answered(on_router(move |r| r.set_routing(mode))).await
}

#[tauri::command]
pub async fn set_api_limits(id: String, limits: Vec<OwnLimit>) -> Result<(), String> {
    crate::guard::answered(on_router(move |r| r.set_limits(&id, limits))).await
}

/// The compression level and what it saved so far.
#[tauri::command]
pub async fn api_compression() -> Result<Compression, String> {
    crate::guard::answered(on_router(|r| Ok(r.store.read().compression))).await
}

#[tauri::command]
pub async fn set_api_compression(level: Level) -> Result<Compression, String> {
    crate::guard::answered(on_router(move |r| {
        r.store.update(|d| {
            d.compression.level = level;
            Ok(d.compression)
        })
    }))
    .await
}

#[tauri::command]
pub async fn set_api_auto(items: Vec<AutoRow>) -> Result<(), String> {
    crate::guard::answered(on_router(move |r| r.set_auto(items))).await
}
