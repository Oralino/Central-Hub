//! Central's own API router (T-193): the owner's provider keys, Auto routing, and one local
//! relay that chats, the tool loop, Claude Code and Codex talk to. Design: the T-193 ticket.

pub mod answers;
pub mod catalog;
pub mod commands;
pub mod compress;
pub mod health;
pub mod quota;
pub mod relay;
pub mod route;
pub mod score;
pub mod signatures;
pub mod store;
pub mod translate;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use health::{ModelInfo, State};

use crate::providers::credentials::{CredentialStore, WindowsCredentialStore};

/// The chat source and roster provider of the router.
pub const SOURCE: &str = "router";
pub const LABEL: &str = "Central API";
/// The model that moves on to the next provider when one is out.
pub const AUTO: &str = "auto";
/// What the owner sees for `auto` (T-195).
pub const NAME: &str = "Central API";
/// Sent to the UI after any change, a key's state included.
pub const CHANGED_EVENT: &str = "api-providers-changed";

type Changed = Arc<dyn Fn() + Send + Sync>;

/// Everything the router knows: the catalog, what the owner added, the state of each key and
/// where the keys are kept. Shared by the commands, the relay and the model picker.
pub struct Router {
    pub(crate) store: store::Store,
    pub(crate) health: health::Health,
    pub(crate) quota: Arc<quota::Quota>,
    pub(crate) scores: Arc<score::Scores>,
    /// Set by `init`: public scores are only read in the running app, never in a test.
    live: std::sync::atomic::AtomicBool,
    pub(crate) signatures: signatures::Signatures,
    pub(crate) secrets: Arc<dyn CredentialStore>,
    catalog: Vec<catalog::Provider>,
    on_change: Mutex<Option<Changed>>,
}

/// One model the picker and `/v1/models` offer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerModel {
    /// `auto` or `<entry>/<model>`.
    pub id: String,
    /// The provider's own name for it.
    pub label: String,
    /// Empty for Auto.
    pub entry_id: String,
    pub entry_name: String,
    pub context_window: Option<u64>,
}

impl Router {
    pub fn new(
        data_dir: &Path,
        secrets: Arc<dyn CredentialStore>,
        catalog: Vec<catalog::Provider>,
    ) -> Arc<Router> {
        Arc::new(Router {
            store: store::Store::load(data_dir),
            health: health::Health::load(data_dir),
            quota: quota::Quota::load(data_dir),
            scores: score::Scores::load(data_dir),
            live: Default::default(),
            signatures: signatures::Signatures::default(),
            secrets,
            catalog,
            on_change: Mutex::new(None),
        })
    }

    pub fn set_on_change(&self, f: Changed) {
        *self.on_change.lock().unwrap_or_else(|e| e.into_inner()) = Some(f);
    }

    /// Tells the UI something changed.
    pub(crate) fn changed(&self) {
        let f = self
            .on_change
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(f) = f {
            f();
        }
    }

    /// Adds one answered request to the compression totals. A failed save only loses the count.
    fn count_compression(&self, saved: usize, sent: usize) {
        let _ = self.store.update(|d| {
            let c = &mut d.compression;
            c.saved_chars = c.saved_chars.saturating_add(saved as u64);
            c.sent_chars = c.sent_chars.saturating_add(sent as u64);
            Ok(())
        });
    }

    pub(crate) fn catalog(&self) -> &[catalog::Provider] {
        &self.catalog
    }

    pub(crate) fn provider(&self, id: &str) -> Option<&catalog::Provider> {
        self.catalog.iter().find(|p| p.id == id)
    }

    /// Switched on, known to the catalog, and keyless or with a switched-on key that wasn't
    /// refused (a resting one comes back by itself).
    fn usable(&self, entry: &store::Entry) -> bool {
        entry.enabled
            && self.provider(&entry.id).is_some_and(|p| {
                route::key_slots(entry, p)
                    .iter()
                    .any(|(key, _)| self.health.status(&entry.id, key).state != State::Failed)
            })
    }

    pub fn any_usable(&self) -> bool {
        self.store.read().entries.iter().any(|e| self.usable(e))
    }

    /// Reads one provider's model list with its first key that wasn't refused, and notes what
    /// the answer says about that key. Err is why there is no list. `generation` drops the
    /// result when the entry changed meanwhile.
    fn read_list(&self, id: &str, generation: u64) -> Result<(), route::Failure> {
        let data = self.store.read();
        let found = data.entry(id).zip(self.provider(id));
        let Some((entry, provider)) = found else {
            self.health.finish_list(id, generation, None);
            return Ok(());
        };
        let slots = route::key_slots(entry, provider);
        let key_id = slots
            .iter()
            .find(|(k, _)| self.health.status(id, k).state != State::Failed)
            .or_else(|| slots.first())
            .map(|(k, _)| k.clone());
        let key = key_id
            .as_deref()
            .filter(|k| !k.is_empty())
            .and_then(|k| self.secrets.load(&store::key_target(id, k)).ok().flatten());
        let result = provider
            .models_url(&entry.fields)
            .map_err(route::Failure::Unavailable)
            .and_then(|url| route::fetch_models(id, &url, key.as_ref()));
        match result {
            Ok(models) => {
                if self.health.finish_list(id, generation, Some(models)) {
                    self.changed();
                }
                Ok(())
            }
            Err(failure) => {
                self.health.finish_list(id, generation, None);
                // A list that can't be read says nothing against the key, unless it was
                // refused or out of quota.
                if matches!(
                    failure,
                    route::Failure::Refused(_)
                        | route::Failure::Limited(_)
                        | route::Failure::NoCredit
                ) && let Some(key_id) = key_id
                    && self.health.record(id, &key_id, "", &failure)
                {
                    self.changed();
                }
                Err(failure)
            }
        }
    }

    /// What a non-2xx answer to a model's request means. A 429 also teaches `quota` the limit it
    /// names, which can make the rest longer than the provider asked. Called by `relay`.
    pub(crate) fn failed(
        &self,
        c: &route::Candidate,
        status: u16,
        headers: &[(String, String)],
        body: &[u8],
    ) -> route::Failure {
        match route::classify(status, headers, body, c.key.as_ref()) {
            route::Failure::Limited(told) => route::Failure::Limited(self.quota.refused(
                (&c.entry_id, &c.key_id, &c.model),
                headers,
                body,
                told,
                crate::providers::now_ms(),
            )),
            other => other,
        }
    }

    /// Counts an answered request and what its headers say is left; the UI hears of it when that
    /// makes Auto skip the model. Called by `relay` when an answer ended.
    pub(crate) fn answered(&self, c: &route::Candidate, tokens: u64, headers: &[(String, String)]) {
        let who = (c.entry_id.as_str(), c.key_id.as_str(), c.model.as_str());
        if self
            .quota
            .answered(who, tokens, headers, crate::providers::now_ms())
        {
            self.changed();
        }
    }

    /// Reads the public quality scores once a day, on a thread of its own: OpenRouter's model list,
    /// asked without any key. Only when the owner added a provider.
    pub(crate) fn refresh_quality(self: &Arc<Self>) {
        let live = self.live.load(std::sync::atomic::Ordering::SeqCst);
        if !live
            || self.store.read().entries.is_empty()
            || !self.scores.may_read_quality(crate::providers::now_ms())
        {
            return;
        }
        let router = Arc::clone(self);
        std::thread::spawn(move || {
            let sent = route::send(
                "GET",
                "https://openrouter.ai/api/v1/models",
                None,
                None,
                route::CHECK_TIMEOUT,
                &route::Cancel::default(),
            );
            if let Ok(sent) = sent
                && (200..=299).contains(&sent.status)
                && router
                    .scores
                    .learn_quality(&sent.body, crate::providers::now_ms())
            {
                router.changed();
            }
        });
    }

    /// Asks OpenRouter how many free requests are left today, for each of its keys, at most once
    /// a minute and on a thread of its own. The only provider asked: the others tell it in their
    /// answers. Called when the Quota tab or the page loads.
    pub(crate) fn refresh_quota(self: &Arc<Self>) {
        const EVERY: std::time::Duration = std::time::Duration::from_secs(60);
        let id = "openrouter";
        let data = self.store.read();
        let found = data.entry(id).filter(|e| e.enabled).zip(self.provider(id));
        let Some((entry, provider)) = found else {
            return;
        };
        let Ok(base) = provider.base(&entry.fields) else {
            return;
        };
        for (key_id, _) in route::key_slots(entry, provider) {
            if !self
                .quota
                .may_ask(id, &key_id, EVERY, crate::providers::now_ms())
            {
                continue;
            }
            let Ok(Some(key)) = self.secrets.load(&store::key_target(id, &key_id)) else {
                continue;
            };
            let (router, url) = (Arc::clone(self), format!("{base}/key"));
            std::thread::spawn(move || {
                let sent = route::send(
                    "GET",
                    &url,
                    Some(&key),
                    None,
                    route::CHECK_TIMEOUT,
                    &route::Cancel::default(),
                );
                if let Ok(sent) = sent
                    && (200..=299).contains(&sent.status)
                {
                    router.quota.learn_free_models(
                        id,
                        &key_id,
                        &sent.body,
                        crate::providers::now_ms(),
                    );
                }
            });
        }
    }

    /// Reads a stale list on a thread of its own, so nothing waits on a slow provider; the
    /// change event follows.
    pub(crate) fn refresh_in_background(self: &Arc<Self>, id: &str) {
        let Some(generation) = self.health.begin_list(id) else {
            return;
        };
        let router = Arc::clone(self);
        let id = id.to_string();
        std::thread::spawn(move || {
            let _ = router.read_list(&id, generation);
        });
    }

    /// `refresh_in_background` for every switched-on provider.
    pub fn refresh_stale(self: &Arc<Self>) {
        for entry in self.store.read().entries.iter().filter(|e| e.enabled) {
            self.refresh_in_background(&entry.id);
        }
    }

    /// Reads the lists never read yet, side by side, and waits for them. For starting a chat or
    /// a subagent right after the app started; the picker never calls this.
    pub fn fill_model_lists(&self) {
        let data = self.store.read();
        std::thread::scope(|scope| {
            for entry in data.entries.iter().filter(|e| e.enabled) {
                if self.health.models(&entry.id).is_none() && !self.health.list_fresh(&entry.id) {
                    let generation = self.health.list_generation(&entry.id);
                    scope.spawn(move || {
                        let _ = self.read_list(&entry.id, generation);
                    });
                }
            }
        });
    }

    pub(crate) fn model_info(&self, entry: &str, model: &str) -> Option<ModelInfo> {
        self.health
            .models(entry)?
            .into_iter()
            .find(|m| m.id == model)
    }

    /// `auto` first when an Auto row is switched on, then every switched-on model of each usable
    /// provider, from the cached lists.
    pub fn picker_models(&self) -> Vec<PickerModel> {
        let data = self.store.read();
        let mut out = Vec::new();
        let auto = match data.routing {
            score::Mode::Order => data.auto.iter().any(|r| {
                r.enabled
                    && data
                        .entry(&r.entry_id)
                        .is_some_and(|e| e.enabled && self.provider(&e.id).is_some())
            }),
            _ => !route::choices(self, &data).is_empty(),
        };
        if auto {
            out.push(PickerModel {
                id: AUTO.into(),
                label: NAME.into(),
                entry_id: String::new(),
                entry_name: String::new(),
                context_window: None,
            });
        }
        for entry in data.entries.iter().filter(|e| self.usable(e)) {
            let (Some(provider), Some(list)) =
                (self.provider(&entry.id), self.health.models(&entry.id))
            else {
                continue;
            };
            let on = store::models_on(&entry.models, &list);
            for (m, _) in list.iter().zip(on).filter(|(_, on)| *on) {
                let id = format!("{}/{}", entry.id, m.id);
                if crate::chats::runs::valid_model(&id) {
                    out.push(PickerModel {
                        id,
                        label: m.id.clone(),
                        entry_id: entry.id.clone(),
                        entry_name: provider.name.clone(),
                        context_window: m.context_window,
                    });
                }
            }
        }
        out
    }

    /// The provider and model Central API would use for a new chat now.
    fn next_auto(&self) -> Option<(String, String)> {
        let data = self.store.read();
        if data.routing == score::Mode::Order {
            let row = &data.auto[route::next_auto_row(self, &data)?];
            return Some((row.entry_id.clone(), row.model.clone()));
        }
        let ranked = route::ranked(self, &data, &route::Need::default());
        ranked
            .into_iter()
            .find(|r| route::can_answer(self, &data, &r.entry_id, &r.model))
            .map(|r| (r.entry_id, r.model))
    }

    /// How Central API picks its model, for the picker's hint. Not the model it would use now: that
    /// read as a fixed choice. Called by `chats::runs::current_local_sources`.
    pub fn auto_hint(&self) -> &'static str {
        match self.store.read().routing {
            score::Mode::Best => "Auto: best model",
            score::Mode::Fastest => "Auto: fastest model",
            score::Mode::Order => "Auto: my order",
        }
    }

    /// The listed window of a chat's model. For `auto` that of the model it would use now, as one
    /// too small for a conversation is passed over; in the owner's order the smallest.
    pub fn context_window(&self, model: &str) -> Option<u64> {
        if model == AUTO && self.store.read().routing != score::Mode::Order {
            let (entry, model) = self.next_auto()?;
            return self.model_info(&entry, &model)?.context_window;
        }
        if model == AUTO {
            return self
                .store
                .read()
                .auto
                .iter()
                .filter(|r| r.enabled)
                .filter_map(|r| self.model_info(&r.entry_id, &r.model)?.context_window)
                .min();
        }
        let (entry, model) = model.split_once('/')?;
        self.model_info(entry, model)?.context_window
    }
}

/// The app's router; set once by `init`.
static SHARED: OnceLock<Arc<Router>> = OnceLock::new();
/// The app's relay, started on first use.
static RELAY: Mutex<Option<Arc<relay::Relay>>> = Mutex::new(None);

/// Loads the router with the built-in catalog and the owner's keys, and reads the model lists in
/// the background. Called once from `lib.rs` setup.
pub fn init(data_dir: &Path, on_change: Changed) {
    let router = SHARED.get_or_init(|| {
        Router::new(
            data_dir,
            Arc::new(WindowsCredentialStore),
            catalog::builtin().to_vec(),
        )
    });
    router.set_on_change(on_change);
    router.live.store(true, std::sync::atomic::Ordering::SeqCst);
    router.refresh_quality();
    router.refresh_stale();
}

/// A router for tests that go through the globals: empty, with keys in memory.
#[cfg(test)]
pub(crate) fn init_for_test() -> Arc<Router> {
    static DIR: OnceLock<tempfile::TempDir> = OnceLock::new();
    let dir = DIR.get_or_init(|| tempfile::tempdir().expect("temp dir"));
    Arc::clone(SHARED.get_or_init(|| {
        Router::new(
            dir.path(),
            Arc::new(crate::providers::credentials::MemoryCredentialStore::new()),
            catalog::builtin().to_vec(),
        )
    }))
}

pub fn shared() -> Option<Arc<Router>> {
    SHARED.get().cloned()
}

fn shared_relay() -> Result<Arc<relay::Relay>, String> {
    let mut slot = RELAY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(relay) = slot.as_ref() {
        return Ok(Arc::clone(relay));
    }
    let router = shared().ok_or("Central API isn't ready yet.")?;
    let relay = Arc::new(relay::Relay::start(router)?);
    *slot = Some(Arc::clone(&relay));
    Ok(relay)
}

/// The relay's address and a new token for one run. For a child process, whose token
/// `process::start` revokes when it exits (`lease_for_env`).
pub fn endpoint() -> Result<(String, String), String> {
    shared_relay()?.issue()
}

/// A token that is revoked when dropped, for the hub's own callers.
pub struct Lease {
    relay: Arc<relay::Relay>,
    pub base_url: String,
    pub token: String,
}

impl Lease {
    /// The relay's notes on who answers this run.
    pub fn log(&self) -> Option<answers::Log> {
        self.relay.log(&self.token)
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        self.relay.revoke(&self.token);
    }
}

/// `endpoint` as a `Lease`. Used by plain chats and the tool loop.
pub fn issue() -> Result<Lease, String> {
    let relay = shared_relay()?;
    let (base_url, token) = relay.issue()?;
    Ok(Lease {
        relay,
        base_url,
        token,
    })
}

/// The token a child's environment carries, as a lease that revokes it, when it is one of the
/// relay's. Called by `providers::process`, so every run's token ends with its process.
pub(crate) fn lease_for_env(env: &[(String, String)]) -> Option<Lease> {
    use crate::providers::codex_app_server::ROUTER_TOKEN_ENV;
    let relay = RELAY.lock().unwrap_or_else(|e| e.into_inner()).clone()?;
    // Claude Code's variable or Codex's.
    let token = env
        .iter()
        .filter(|(k, _)| k == "ANTHROPIC_AUTH_TOKEN" || k == ROUTER_TOKEN_ENV)
        .map(|(_, v)| v)
        .find(|v| relay.owns(v))?
        .clone();
    Some(Lease {
        base_url: relay.base_url(),
        token,
        relay,
    })
}
