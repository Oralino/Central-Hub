//! Which local models are in memory, for the side panel rail's model button, its pop-up and the
//! Team list (T-232). Puts Ollama's loaded list and Strata's runs together with who is using
//! them: chats, subagents, build jobs and the handoff writer. The UI polls `local_models` while
//! the rail is on screen, so nothing here runs in the background.

use std::collections::HashSet;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::providers::ollama::{self, LoadedModel, Phase, same_model};
use crate::providers::strata_runtime::{RunState, StrataAsk, StrataRun, StrataRuntime};
use crate::providers::{now_ms, strata};

/// Ollama can be slow to answer while it loads; until this long after its last answer, that
/// answer stands, so the button doesn't flicker to "No model".
const KEEP_READING: Duration = Duration::from_secs(10);
/// Ollama writes "never unload" as a date centuries away.
const FAR_MS: u64 = 365 * 24 * 3600 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LocalState {
    /// A subagent needs it and the owner has to start the load.
    Waiting,
    Failed,
    Loading,
    Unloading,
    InUse,
    Loaded,
}

/// Something working with a local model now. Made by `ChatRuns::local_users`,
/// `Subagents::local_users` and `job_users`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelUser {
    /// The run's, subagent's or job agent's id.
    pub id: String,
    /// "chat", "subagent", "job" or "handoff".
    pub kind: &'static str,
    /// The member's name or the job's title; empty for a chat.
    pub name: String,
    /// The chat as the UI keys it (`<tool>:<id>`), for a chat's own reply.
    pub chat: Option<String>,
    pub since_ms: Option<u64>,
    #[serde(skip)]
    pub source: &'static str,
    #[serde(skip)]
    pub model: String,
    /// False for a job's worker that waits for a task: the model is kept for it, not loading.
    #[serde(skip)]
    pub active: bool,
}

/// One local model. Mirrors `LocalModelStatus` in `src/localmodels/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelStatus {
    pub source: &'static str,
    pub model: String,
    pub state: LocalState,
    /// When the load or unload began, or when it failed.
    pub since_ms: Option<u64>,
    pub memory_gb: Option<f64>,
    pub context_tokens: Option<u64>,
    /// When it unloads by itself if nothing uses it; `None` for never or unknown.
    pub unloads_at_ms: Option<u64>,
    /// False for a model started in the Strata app, which Central never stops.
    pub can_unload: bool,
    pub error: Option<String>,
    pub users: Vec<ModelUser>,
}

/// Mirrors `LocalModels` in `src/localmodels/api.ts`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModels {
    /// Ollama or Strata is installed (or has a model in memory), so the button has a use.
    pub available: bool,
    pub models: Vec<LocalModelStatus>,
}

/// What Strata's side looks like now. Made by `StrataRuntime::view`.
#[derive(Debug, Default)]
pub struct StrataView {
    pub runs: Vec<StrataRun>,
    pub asks: Vec<StrataAsk>,
    /// A chat, subagent or handoff runs on it.
    pub busy: bool,
    /// When the idle stop is due; `None` while in use or set to Never.
    pub unloads_at_ms: Option<u64>,
}

/// A Strata model's memory need in GB and its context in tokens, where known.
pub type Facts = (Option<f64>, Option<u64>);

fn users_of(users: &[ModelUser], source: &str, model: &str) -> Vec<ModelUser> {
    users
        .iter()
        .filter(|u| u.source == source && same_model(&u.model, model))
        .cloned()
        .collect()
}

/// Ollama's rows. Ollama doesn't say that it is loading, so a model something works with that
/// isn't in memory counts as loading, unless it was seen loaded for that same user before
/// (`seen`): then it was unloaded during a long step. Pure, for tests; called by `read`.
fn ollama_rows(
    loaded: &[LoadedModel],
    phases: &[Phase],
    users: &[ModelUser],
    seen: &mut HashSet<String>,
    now: u64,
) -> Vec<LocalModelStatus> {
    let key = |u: &ModelUser| format!("{} {}", u.id, u.model);
    let mine: Vec<&ModelUser> = users.iter().filter(|u| u.source == "ollama").collect();
    seen.retain(|k| mine.iter().any(|u| &key(u) == k));
    let row = |model: &str, state, since_ms| LocalModelStatus {
        source: "ollama",
        model: model.strip_suffix(":latest").unwrap_or(model).to_string(),
        state,
        since_ms,
        memory_gb: None,
        context_tokens: None,
        unloads_at_ms: None,
        can_unload: true,
        error: None,
        users: users_of(users, "ollama", model),
    };
    let mut out = Vec::new();
    for m in loaded {
        let phase = phases.iter().find(|p| same_model(&p.model, &m.name));
        for u in mine.iter().filter(|u| same_model(&u.model, &m.name)) {
            seen.insert(key(u));
        }
        let mut r = row(&m.name, LocalState::Loaded, None);
        if let Some(p) = phase.filter(|p| !p.loading && p.error.is_none()) {
            (r.state, r.since_ms) = (LocalState::Unloading, Some(p.since_ms));
        } else if !r.users.is_empty() {
            r.state = LocalState::InUse;
        }
        r.memory_gb = m.bytes.map(|b| b as f64 / f64::from(1 << 30));
        r.context_tokens = m.context_tokens;
        r.unloads_at_ms = m
            .expires_ms
            .filter(|&at| r.state == LocalState::Loaded && at < now + FAR_MS);
        out.push(r);
    }
    for p in phases.iter().filter(|p| p.loading) {
        if out.iter().any(|r| same_model(&r.model, &p.model)) {
            continue;
        }
        let state = if p.error.is_some() {
            LocalState::Failed
        } else {
            LocalState::Loading
        };
        let mut r = row(&p.model, state, Some(p.since_ms));
        r.error = p.error.clone();
        out.push(r);
    }
    for u in mine {
        // Cloud models run on Ollama's servers and never load here.
        let cloud = u.model.ends_with("-cloud") || u.model.ends_with(":cloud");
        if !u.active || cloud || seen.contains(&key(u)) {
            continue;
        }
        match out.iter_mut().find(|r| same_model(&r.model, &u.model)) {
            // Something tries again after a failed load (jobs and handoffs don't say since when).
            Some(r)
                if r.state == LocalState::Failed
                    && (u.since_ms.is_none() || u.since_ms > r.since_ms) =>
            {
                (r.state, r.since_ms, r.error) = (LocalState::Loading, u.since_ms, None);
            }
            Some(_) => {}
            None => out.push(row(&u.model, LocalState::Loading, u.since_ms)),
        }
    }
    out
}

/// Strata's rows, from the hub's runs, what else it serves and the subagents waiting for the
/// owner. `facts` gives a model's memory need and context. Pure, for tests; called by `read`.
fn strata_rows(
    view: &StrataView,
    users: &[ModelUser],
    facts: &dyn Fn(&str) -> Facts,
) -> Vec<LocalModelStatus> {
    let mut out: Vec<LocalModelStatus> = view
        .runs
        .iter()
        .map(|run| {
            let (memory_gb, context_tokens) = facts(&run.id);
            let mut users = users_of(users, "strata", &run.id);
            let ready = run.state == RunState::Ready;
            if ready && view.busy && users.is_empty() {
                users.push(ModelUser {
                    id: "handoff".into(),
                    kind: "handoff",
                    name: String::new(),
                    chat: None,
                    since_ms: None,
                    source: "strata",
                    model: run.id.clone(),
                    active: true,
                });
            }
            let state = match run.state {
                RunState::Preparing | RunState::Starting => LocalState::Loading,
                RunState::Stopping => LocalState::Unloading,
                RunState::Failed => LocalState::Failed,
                RunState::Ready | RunState::Stopped if users.is_empty() => LocalState::Loaded,
                RunState::Ready | RunState::Stopped => LocalState::InUse,
            };
            LocalModelStatus {
                source: "strata",
                model: run.id.clone(),
                state,
                since_ms: (run.started_ms > 0 && !ready).then_some(run.started_ms),
                memory_gb,
                context_tokens,
                unloads_at_ms: view
                    .unloads_at_ms
                    .filter(|_| state == LocalState::Loaded && run.by_hub),
                can_unload: run.by_hub,
                error: run.error.clone(),
                users,
            }
        })
        .collect();
    for ask in &view.asks {
        // A load that failed for it is asked about again, so the question comes first.
        out.retain(|r| r.model != ask.id || r.state != LocalState::Failed);
        if out.iter().any(|r| r.model == ask.id) {
            continue;
        }
        let (memory_gb, context_tokens) = facts(&ask.id);
        out.push(LocalModelStatus {
            source: "strata",
            model: ask.id.clone(),
            state: LocalState::Waiting,
            since_ms: None,
            memory_gb,
            context_tokens,
            unloads_at_ms: None,
            can_unload: false,
            error: ask.reason.clone(),
            users: users_of(users, "strata", &ask.id),
        });
    }
    out
}

/// A build job's lead. The job keeps only its model's name, not where it runs, so it counts as
/// using a model of that name on either tool, and never as loading one. Called by `job_users`.
fn lead_users(job_id: &str, title: &str, model: &str) -> [ModelUser; 2] {
    ["ollama", "strata"].map(|source| ModelUser {
        id: format!("{job_id}:lead"),
        kind: "job",
        name: title.to_string(),
        chat: None,
        since_ms: None,
        source,
        model: model.to_string(),
        active: false,
    })
}

/// Leads and workers of build jobs that aren't finished.
fn job_users(app: &AppHandle) -> Vec<ModelUser> {
    let jobs = app
        .state::<crate::orchestrator::OrchestratorState>()
        .list_jobs();
    let mut out = Vec::new();
    for job in jobs.into_iter().filter(|j| !j.status.is_terminal()) {
        out.extend(lead_users(&job.id, &job.title, &job.orchestrator_model));
        for agent in job.agents {
            let Some(source) = ["ollama", "strata"]
                .into_iter()
                .find(|s| agent.provider.eq_ignore_ascii_case(s))
            else {
                continue;
            };
            out.push(ModelUser {
                id: format!("{}:{}", job.id, agent.id),
                kind: "job",
                name: job.title.clone(),
                chat: None,
                since_ms: None,
                source,
                model: agent.model,
                active: agent.status == crate::orchestrator::model::AgentStatus::Running,
            });
        }
    }
    out
}

/// Everything working with a local model now. Called by `read` and `unload`.
fn all_users(app: &AppHandle) -> Vec<ModelUser> {
    let mut users = app.state::<crate::chats::runs::ChatRuns>().local_users();
    users.extend(
        app.state::<crate::subagents::Subagents>()
            .inner()
            .local_users(),
    );
    users.extend(job_users(app));
    if let Some(model) = app
        .state::<crate::chats::ChatsState>()
        .handoffs
        .active_ollama_model()
    {
        users.push(ModelUser {
            id: "handoff".into(),
            kind: "handoff",
            name: String::new(),
            chat: None,
            since_ms: None,
            source: "ollama",
            model,
            active: true,
        });
    }
    users
}

/// What `read` remembers between polls.
struct Memory {
    last: Option<(Instant, Vec<LoadedModel>)>,
    seen: Option<HashSet<String>>,
}
static MEMORY: Mutex<Memory> = Mutex::new(Memory {
    last: None,
    seen: None,
});

fn read(app: &AppHandle) -> LocalModels {
    // Before the loaded lists: a user that starts in between shows on the next poll.
    let users = all_users(app);
    let answer = ollama::loaded_details(ollama::DEFAULT_BASE_URL, Duration::from_millis(800));
    let now = now_ms();
    let mut models = {
        let mut memory = MEMORY.lock().unwrap_or_else(|e| e.into_inner());
        let loaded = match answer {
            Ok(list) => {
                memory.last = Some((Instant::now(), list.clone()));
                list
            }
            Err(_) => memory
                .last
                .as_ref()
                .filter(|(at, _)| at.elapsed() < KEEP_READING)
                .map(|(_, list)| list.clone())
                .unwrap_or_default(),
        };
        ollama::forget_failures(&loaded);
        let seen = memory.seen.get_or_insert_with(HashSet::new);
        ollama_rows(&loaded, &ollama::phases(), &users, seen, now)
    };
    let rt = app.state::<StrataRuntime>();
    models.extend(strata_rows(&rt.view(app), &users, &|id| rt.facts(id)));
    LocalModels {
        available: !models.is_empty()
            || crate::tools::find_ollama().is_some()
            || strata::find_strata().is_some(),
        models,
    }
}

/// Unloads a model only while nothing uses it. Strata checks that again under its own lock.
fn unload(app: &AppHandle, source: &str, model: &str) -> Result<(), String> {
    let in_use = || format!("{model} is in use, so it wasn't unloaded.");
    if !users_of(&all_users(app), source, model).is_empty() {
        return Err(in_use());
    }
    match source {
        "ollama" if crate::chats::runs::valid_model(model) => ollama::set_loaded(
            ollama::DEFAULT_BASE_URL,
            model,
            false,
            Duration::from_secs(30),
        ),
        "strata" => match app.state::<StrataRuntime>().stop_if_unused(app, model)? {
            true => Ok(()),
            false => Err(in_use()),
        },
        _ => Err("Central can't unload this model.".into()),
    }
}

/// Tauri command (T-232): the local models in memory or on their way there, and who uses them.
/// Polled by `src/localmodels/store.ts`. Off the main thread: it waits for two local servers.
#[tauri::command]
pub async fn local_models(app: AppHandle) -> Result<LocalModels, String> {
    crate::guard::answered(async move {
        tauri::async_runtime::spawn_blocking(move || read(&app))
            .await
            .map_err(|e| e.to_string())
    })
    .await
}

/// Tauri command (T-232): the pop-up's Unload. Refuses while something uses the model.
#[tauri::command]
pub async fn unload_local_model(
    app: AppHandle,
    source: String,
    model: String,
) -> Result<(), String> {
    crate::guard::answered(async move {
        tauri::async_runtime::spawn_blocking(move || unload(&app, &source, &model))
            .await
            .map_err(|e| e.to_string())?
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;

    fn user(id: &str, source: &'static str, model: &str) -> ModelUser {
        ModelUser {
            id: id.into(),
            kind: "subagent",
            name: "Docs writer".into(),
            chat: None,
            since_ms: Some(NOW - 5000),
            source,
            model: model.into(),
            active: true,
        }
    }

    fn in_memory(name: &str) -> LoadedModel {
        LoadedModel {
            name: name.into(),
            bytes: Some(3 << 30),
            context_tokens: Some(65_536),
            expires_ms: Some(NOW + 60_000),
        }
    }

    fn phase(model: &str, loading: bool, error: Option<&str>) -> Phase {
        Phase {
            model: model.into(),
            loading,
            since_ms: NOW - 1000,
            error: error.map(str::to_string),
        }
    }

    fn run(id: &str, state: RunState) -> StrataRun {
        StrataRun {
            id: id.into(),
            state,
            started_ms: NOW - 9000,
            by_hub: true,
            error: None,
        }
    }

    fn states(rows: &[LocalModelStatus]) -> Vec<LocalState> {
        rows.iter().map(|r| r.state).collect()
    }

    #[test]
    fn an_idle_ollama_model_says_when_it_unloads() {
        let rows = ollama_rows(&[in_memory("a:latest")], &[], &[], &mut HashSet::new(), NOW);
        assert_eq!(rows[0].model, "a");
        assert_eq!(rows[0].state, LocalState::Loaded);
        assert_eq!(rows[0].memory_gb, Some(3.0));
        assert_eq!(rows[0].unloads_at_ms, Some(NOW + 60_000));

        let mut never = in_memory("a");
        never.expires_ms = Some(NOW + 2 * FAR_MS);
        let rows = ollama_rows(&[never], &[], &[], &mut HashSet::new(), NOW);
        assert_eq!(rows[0].unloads_at_ms, None);
    }

    #[test]
    fn a_used_ollama_model_loads_then_is_in_use_and_never_loads_again_by_itself() {
        let users = [user("s1", "ollama", "a")];
        let mut seen = HashSet::new();
        let rows = ollama_rows(&[], &[], &users, &mut seen, NOW);
        assert_eq!(states(&rows), [LocalState::Loading]);
        assert_eq!(rows[0].since_ms, Some(NOW - 5000));
        let rows = ollama_rows(&[in_memory("a:latest")], &[], &users, &mut seen, NOW);
        assert_eq!(states(&rows), [LocalState::InUse]);
        assert_eq!(rows[0].unloads_at_ms, None);
        // Ollama dropped it during a long step: gone, not "Loading".
        assert!(ollama_rows(&[], &[], &users, &mut seen, NOW).is_empty());
        // The next one that uses it starts afresh.
        let next = [user("s2", "ollama", "a")];
        let rows = ollama_rows(&[], &[], &next, &mut seen, NOW);
        assert_eq!(states(&rows), [LocalState::Loading]);
    }

    #[test]
    fn cloud_models_and_waiting_workers_dont_load() {
        let mut idle = user("j", "ollama", "a");
        idle.active = false;
        let users = [user("s", "ollama", "gpt-oss:120b-cloud"), idle];
        assert!(ollama_rows(&[], &[], &users, &mut HashSet::new(), NOW).is_empty());
    }

    #[test]
    fn a_jobs_lead_keeps_its_model_but_never_loads_one() {
        let none = &mut HashSet::new();
        let lead = lead_users("j", "Build it", "a");
        let rows = ollama_rows(&[in_memory("a:latest")], &[], &lead, none, NOW);
        assert_eq!(states(&rows), [LocalState::InUse]);
        assert_eq!(rows[0].users.len(), 1);
        let cloud = lead_users("j", "Build it", "opus");
        assert!(ollama_rows(&[], &[], &cloud, none, NOW).is_empty());
    }

    #[test]
    fn centrals_own_ollama_loads_and_unloads_show() {
        let none = &mut HashSet::new();
        let rows = ollama_rows(&[], &[phase("a", true, None)], &[], none, NOW);
        assert_eq!(states(&rows), [LocalState::Loading]);
        let rows = ollama_rows(
            &[in_memory("a")],
            &[phase("a", false, None)],
            &[],
            none,
            NOW,
        );
        assert_eq!(states(&rows), [LocalState::Unloading]);
        let failed = [phase("a", true, Some("no room"))];
        let rows = ollama_rows(&[], &failed, &[], none, NOW);
        assert_eq!(states(&rows), [LocalState::Failed]);
        assert_eq!(rows[0].error.as_deref(), Some("no room"));
        // It loaded after all.
        let rows = ollama_rows(&[in_memory("a")], &failed, &[], none, NOW);
        assert_eq!(states(&rows), [LocalState::Loaded]);
        // A later user tries again.
        let mut later = user("s", "ollama", "a");
        later.since_ms = Some(NOW);
        let rows = ollama_rows(&[], &failed, &[later], none, NOW);
        assert_eq!(states(&rows), [LocalState::Loading]);
        assert_eq!(rows[0].error, None);
        let mut job = user("j", "ollama", "a");
        job.since_ms = None;
        let rows = ollama_rows(&[], &failed, &[job], none, NOW);
        assert_eq!(states(&rows), [LocalState::Loading]);
    }

    #[test]
    fn strata_runs_map_to_states() {
        let facts = |_: &str| (Some(32.0), None);
        let of = |state, busy, users: &[ModelUser]| {
            let view = StrataView {
                runs: vec![run("q", state)],
                busy,
                unloads_at_ms: Some(NOW + 1),
                ..Default::default()
            };
            strata_rows(&view, users, &facts).remove(0)
        };
        assert_eq!(
            of(RunState::Preparing, false, &[]).state,
            LocalState::Loading
        );
        assert_eq!(
            of(RunState::Starting, false, &[]).since_ms,
            Some(NOW - 9000)
        );
        assert_eq!(
            of(RunState::Stopping, false, &[]).state,
            LocalState::Unloading
        );
        assert_eq!(of(RunState::Failed, false, &[]).state, LocalState::Failed);
        let idle = of(RunState::Ready, false, &[]);
        assert_eq!(
            (idle.state, idle.unloads_at_ms),
            (LocalState::Loaded, Some(NOW + 1))
        );
        let used = of(RunState::Ready, true, &[user("s", "strata", "q")]);
        assert_eq!((used.state, used.users.len()), (LocalState::InUse, 1));
        // Busy with nobody known: the handoff writer.
        let handoff = of(RunState::Ready, true, &[]);
        assert_eq!(handoff.state, LocalState::InUse);
        assert_eq!(handoff.users[0].kind, "handoff");
    }

    #[test]
    fn a_waiting_subagent_comes_before_the_failed_load() {
        let mut failed = run("q", RunState::Failed);
        failed.error = Some("no room".into());
        let view = StrataView {
            runs: vec![failed],
            asks: vec![StrataAsk::new("s", "q", "writer", "Docs")],
            ..Default::default()
        };
        let rows = strata_rows(&view, &[user("s", "strata", "q")], &|_| (None, None));
        assert_eq!(states(&rows), [LocalState::Waiting]);
        assert_eq!(rows[0].users[0].id, "s");
    }

    #[test]
    fn a_model_started_in_strata_cant_be_unloaded_here() {
        let mut outside = run("q", RunState::Ready);
        outside.by_hub = false;
        let view = StrataView {
            runs: vec![outside],
            unloads_at_ms: Some(NOW),
            ..Default::default()
        };
        let row = strata_rows(&view, &[], &|_| (None, None)).remove(0);
        assert!(!row.can_unload);
        assert_eq!(row.unloads_at_ms, None);
    }
}
