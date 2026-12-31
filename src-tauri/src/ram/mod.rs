//! RAM of the hub, its agents and the local models (T-063). A background thread samples every
//! `TICK`: the hub app (its own process and the WebView2 processes it started), every chat run
//! and job worker the hub launched (summed over each run's Job Object), Ollama's processes and
//! the Strata models the hub started, plus free RAM. Each sample goes out as a `ram-sample`
//! event, and the last hour is kept for the Usage chart (`ram_overview`). Read-only: nothing
//! here starts, stops or changes a process.

mod probe;
#[cfg(test)]
mod tests;

use crate::providers::now_ms;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::providers::process::Job;
pub use probe::Proc;

/// How often RAM is sampled.
const TICK: Duration = Duration::from_secs(5);
/// One hour of samples.
const HISTORY: usize = 720;
/// How long a finished run stays listed, so its peak can still be read.
const KEEP_ENDED: Duration = Duration::from_secs(60);
/// The release budget for the hub app's idle RAM (CLAUDE.md, owner 2026-12-10).
pub const APP_BUDGET_MB: u64 = 200;
/// Ollama's loaded models are asked for at most this often.
const OLLAMA_MODELS_EVERY: Duration = Duration::from_secs(15);
const MB: u64 = 1024 * 1024;
/// The Tauri event each sample is sent as.
pub const EVENT: &str = "ram-sample";

/// What a tracked process tree is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Owner {
    /// A chat reply; `run_id` is the id `chat-event`s carry.
    #[serde(rename_all = "camelCase")]
    Chat { chat_id: String, run_id: String },
    /// A build-job worker.
    #[serde(rename_all = "camelCase")]
    Agent { job_id: String, agent_id: String },
    /// A local model server the hub started (Strata).
    Local,
}

/// One tracked process tree as the UI sees it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tracked {
    #[serde(flatten)]
    pub owner: Owner,
    /// "Fix the login error", "Backend #1", "Strata · qwen3-35b".
    pub label: String,
    /// Provider key for the colour and logo: `claude`, `antigravity`, `codex`, `strata`, ...
    pub provider: String,
    pub mb: u64,
    pub peak_mb: u64,
    /// False once its processes have ended (kept for `KEEP_ENDED`).
    pub running: bool,
}

/// A local model server found by its process names (Ollama).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalServer {
    pub provider: String,
    /// The models it has loaded, when it says ("qwen3:14b").
    pub models: Vec<String>,
    pub mb: u64,
}

/// One point of the last-hour chart.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub t_ms: u64,
    pub app_mb: u64,
    /// Agents' RAM by provider.
    pub agents_mb: BTreeMap<String, u64>,
    /// Local model servers' RAM by provider.
    pub local_mb: BTreeMap<String, u64>,
    pub free_mb: u64,
}

/// Everything right now: the `ram-sample` event's payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RamNow {
    pub sample: Sample,
    pub app_peak_mb: u64,
    pub app_budget_mb: u64,
    pub tracked: Vec<Tracked>,
    pub local: Vec<LocalServer>,
    pub ram_total_mb: u64,
    /// False where processes can't be read (not Windows): the UI says so.
    pub supported: bool,
}

/// `ram_overview`'s answer: now plus the last hour, oldest first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RamOverview {
    pub now: Option<RamNow>,
    pub history: Vec<Sample>,
}

struct Entry {
    owner: Owner,
    label: String,
    provider: String,
    job: Weak<Job>,
    mb: u64,
    peak_mb: u64,
    ended: Option<Instant>,
}

#[derive(Default)]
struct State {
    entries: Vec<Entry>,
    history: VecDeque<Sample>,
    last: Option<RamNow>,
    app_peak_mb: u64,
    ollama_models: Vec<String>,
    ollama_asked: Option<Instant>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(Mutex::default);

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The most RAM a chat reply's processes used, when any was measured. Called as the reply ends.
pub fn chat_peak_mb(run: &str) -> Option<u64> {
    state()
        .entries
        .iter()
        .find(|e| matches!(&e.owner, Owner::Chat { run_id, .. } if run_id == run))
        .map(|e| e.peak_mb)
        .filter(|mb| *mb > 0)
}

/// Starts tracking the processes in `job` (a chat run, a job worker or a Strata model). Only a
/// weak reference is kept, so tracking never keeps a process alive. Called by `chats::runs`,
/// the orchestrator engine and `strata_runtime`.
pub fn track(owner: Owner, label: impl Into<String>, provider: impl Into<String>, job: &Arc<Job>) {
    track_in(&mut state(), owner, label.into(), provider.into(), job);
}

fn track_in(s: &mut State, owner: Owner, label: String, provider: String, job: &Arc<Job>) {
    // Each loaded local model is its own entry; a chat run or worker replaces its earlier one.
    let local = owner == Owner::Local;
    s.entries
        .retain(|e| e.owner != owner || (local && e.label != label));
    s.entries.push(Entry {
        owner,
        label,
        provider,
        job: Arc::downgrade(job),
        mb: 0,
        peak_mb: 0,
        ended: None,
    });
}

/// Who a process belongs to: the hub app's tree, minus the runs it tracks and the local model
/// servers (counted on their own), and any process under those.
pub fn app_pids(own: u32, procs: &[Proc], taken: &HashSet<u32>) -> Vec<u32> {
    let mut children: HashMap<u32, Vec<&Proc>> = HashMap::new();
    for p in procs {
        if p.pid != p.parent {
            children.entry(p.parent).or_default().push(p);
        }
    }
    let mut out = vec![own];
    let mut seen = HashSet::from([own]);
    let mut i = 0;
    while i < out.len() {
        for c in children.get(&out[i]).into_iter().flatten() {
            if !taken.contains(&c.pid) && !is_ollama(&c.name) && seen.insert(c.pid) {
                out.push(c.pid);
            }
        }
        i += 1;
    }
    out
}

/// Ollama's server, its model runners and its tray app.
pub fn is_ollama(name: &str) -> bool {
    name.starts_with("ollama")
}

fn mb(bytes: u64) -> u64 {
    bytes.div_ceil(MB)
}

/// The sum of the processes' private working sets, in MB.
fn sum_mb(pids: &[u32], read: &impl Fn(u32) -> Option<u64>) -> u64 {
    mb(pids.iter().filter_map(|&p| read(p)).sum())
}

/// Takes one sample into `s`: `procs` and `read` are the process list and per-process RAM, `pids_of`
/// a tracked job's processes. Updates every entry, the history and the peak.
#[allow(clippy::too_many_arguments)]
fn sample(
    s: &mut State,
    own: u32,
    procs: &[Proc],
    read: &impl Fn(u32) -> Option<u64>,
    pids_of: &impl Fn(&Job) -> Vec<u32>,
    ram: (u64, u64),
    supported: bool,
    now: Instant,
) -> RamNow {
    // Each tracked run's processes, while its job is still held.
    let mut taken = HashSet::new();
    let mut job_pids: Vec<Option<Vec<u32>>> = Vec::with_capacity(s.entries.len());
    for e in &s.entries {
        let pids = e
            .job
            .upgrade()
            .map(|j| pids_of(&j))
            .filter(|p| !p.is_empty());
        if let Some(p) = &pids {
            taken.extend(p.iter().copied());
        }
        job_pids.push(pids);
    }
    let mut agents_mb = BTreeMap::new();
    let mut local_mb = BTreeMap::new();
    for (e, pids) in s.entries.iter_mut().zip(job_pids) {
        match pids {
            Some(p) => {
                e.mb = sum_mb(&p, read);
                e.peak_mb = e.peak_mb.max(e.mb);
                e.ended = None;
                let bucket = if e.owner == Owner::Local {
                    &mut local_mb
                } else {
                    &mut agents_mb
                };
                *bucket.entry(e.provider.clone()).or_insert(0) += e.mb;
            }
            None => {
                e.mb = 0;
                e.ended.get_or_insert(now);
            }
        }
    }
    s.entries
        .retain(|e| e.ended.is_none_or(|t| now.duration_since(t) < KEEP_ENDED));

    let app_mb = sum_mb(&app_pids(own, procs, &taken), read);
    s.app_peak_mb = s.app_peak_mb.max(app_mb);

    let ollama: Vec<u32> = procs
        .iter()
        .filter(|p| is_ollama(&p.name) && !taken.contains(&p.pid))
        .map(|p| p.pid)
        .collect();
    let mut local = Vec::new();
    if !ollama.is_empty() {
        let ollama_mb = sum_mb(&ollama, read);
        *local_mb.entry("ollama".to_string()).or_insert(0) += ollama_mb;
        local.push(LocalServer {
            provider: "ollama".into(),
            models: s.ollama_models.clone(),
            mb: ollama_mb,
        });
    }

    let sample = Sample {
        t_ms: now_ms(),
        app_mb,
        agents_mb,
        local_mb,
        free_mb: ram.1,
    };
    s.history.push_back(sample.clone());
    while s.history.len() > HISTORY {
        s.history.pop_front();
    }
    let tracked = s
        .entries
        .iter()
        .map(|e| Tracked {
            owner: e.owner.clone(),
            label: e.label.clone(),
            provider: e.provider.clone(),
            mb: e.mb,
            peak_mb: e.peak_mb,
            running: e.ended.is_none(),
        })
        .collect();
    let out = RamNow {
        sample,
        app_peak_mb: s.app_peak_mb,
        app_budget_mb: APP_BUDGET_MB,
        tracked,
        local,
        ram_total_mb: ram.0,
        supported,
    };
    s.last = Some(out.clone());
    out
}

/// Asks Ollama which models it has loaded, at most every `OLLAMA_MODELS_EVERY` and only while
/// its processes run, so a stopped Ollama is never woken.
fn refresh_ollama_models(procs: &[Proc]) {
    let running = procs.iter().any(|p| is_ollama(&p.name));
    {
        let mut s = state();
        if !running {
            s.ollama_models.clear();
            return;
        }
        if s.ollama_asked
            .is_some_and(|t| t.elapsed() < OLLAMA_MODELS_EVERY)
        {
            return;
        }
        s.ollama_asked = Some(Instant::now());
    }
    let models = crate::providers::ollama::loaded_models(
        crate::providers::ollama::DEFAULT_BASE_URL,
        Duration::from_secs(1),
    )
    .unwrap_or_default();
    state().ollama_models = models;
}

/// Starts the sampler thread. Called once from `lib.rs` setup.
pub fn start(app: AppHandle) {
    std::thread::Builder::new()
        .name("ram-sampler".into())
        .spawn(move || {
            let own = std::process::id();
            loop {
                crate::guard::caught("the memory sampler", || {
                    let procs = probe::processes();
                    refresh_ollama_models(&procs);
                    let now = sample(
                        &mut state(),
                        own,
                        &procs,
                        &probe::private_bytes,
                        &|job: &Job| job.pids(),
                        crate::system::read_ram(),
                        cfg!(windows),
                        Instant::now(),
                    );
                    let _ = app.emit(EVENT, &now);
                });
                std::thread::sleep(TICK);
            }
        })
        .ok();
}

/// Tauri command (T-063): the latest sample and the last hour, for the Usage page's Memory
/// section and for views that open between samples.
#[tauri::command]
pub fn ram_overview() -> RamOverview {
    let s = state();
    RamOverview {
        now: s.last.clone(),
        history: s.history.iter().cloned().collect(),
    }
}
