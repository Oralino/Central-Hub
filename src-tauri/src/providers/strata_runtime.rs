//! Starts and stops Strata models from the hub (T-038). Strata's own code writes the run config
//! (`strata_hub.py`, run with Strata's Python), so the hub follows Strata's updates without
//! copying its rules. Flow per Load: `launch --plan` must report no download, `prepare` writes
//! the hub's profile `launch-hub-<id>`, then `runtime start --die-with-pid <hub pid>` starts it.
//! The hub stops only what it started: on Stop, after the idle time in Settings, and with the
//! hub (Strata's `--die-with-pid` and the job kept by `process::run_keeping_job`). Profiles it
//! started are listed in `<app data>/strata-started.json` and stopped at the next start if a
//! crash left them running. Called by the `strata_*` commands and `chats::runs` (idle touch).

use crate::providers::now_ms;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, State};

use super::process::{self, CliCommand, Job};

/// The Tauri event each run change is sent as.
pub const RUN_EVENT: &str = "strata-run";
/// The helper the hub writes next to its data and runs with Strata's Python.
const HELPER: &str = include_str!("strata_hub.py");
/// The helper's exit code when Strata changed the code it relies on.
const HELPER_CHANGED: i32 = 90;
/// Graphics memory "Leave room for my work" keeps free: what the Strata app's Qwen4 code sends.
const LEAVE_ROOM_ARG: &str = "vram-reserve-mib=2048";
/// How long `runtime start --wait` may take: the 35B model was ready in about 50 s here.
const START_WAIT_SECS: u64 = 600;
const STOP_WAIT_SECS: u64 = 60;
/// Where Strata serves (its default; `strata connect` reports the same on this PC).
const MODELS_URL: &str = "http://127.0.0.1:8080/v1/models";

/// One installed Strata model, from the list Strata's Load form uses. Mirrors `StrataModel`
/// in `src/strata/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataModel {
    pub id: String,
    pub family: String,
    pub family_title: String,
    pub model: String,
    pub need_vram_gb: f64,
    pub need_ram_gb: f64,
    pub fit_gb: f64,
    pub images: bool,
    #[serde(rename = "loop")]
    pub loop_: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
pub enum StrataContext {
    #[serde(rename = "32k")]
    K32,
    #[serde(rename = "64k")]
    K64,
    #[serde(rename = "128k")]
    K128,
    #[serde(rename = "256k")]
    K256,
}

impl StrataContext {
    /// The context window in tokens, for the chat's Context card and handoff budgets.
    pub fn tokens(self) -> u64 {
        match self {
            Self::K32 => 32_768,
            Self::K64 => 65_536,
            Self::K128 => 131_072,
            Self::K256 => 262_144,
        }
    }

    fn arg(self) -> &'static str {
        match self {
            Self::K32 => "32k",
            Self::K64 => "64k",
            Self::K128 => "128k",
            Self::K256 => "256k",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StrataDrafting {
    Auto,
    Mtp,
    Dflash2,
    Dfly,
    Off,
}

impl StrataDrafting {
    fn arg(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Mtp => "mtp",
            Self::Dflash2 => "dflash2",
            Self::Dfly => "dfly",
            Self::Off => "off",
        }
    }
}

/// The Load form's choices. Mirrors `StrataLoadOptions` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataLoadOptions {
    pub id: String,
    pub context: StrataContext,
    pub drafting: StrataDrafting,
    #[serde(rename = "loop")]
    pub loop_: bool,
    pub vision: bool,
    pub leave_room: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    Preparing,
    Starting,
    Ready,
    Stopping,
    Stopped,
    Failed,
}

/// A Strata model that's loading or serving. Mirrors `StrataRun` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataRun {
    pub id: String,
    pub state: RunState,
    pub started_ms: u64,
    pub by_hub: bool,
    pub error: Option<String>,
}

/// A profile the hub started, as kept in `strata-started.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    profile: String,
}

/// A run the hub owns: its profile, Strata's instance id once ready, and the job that holds
/// the service if it didn't break away (dropping it ends the model).
struct HubRun {
    run: StrataRun,
    profile: String,
    instance: Option<String>,
    job: Option<Arc<Job>>,
    /// The start step was reached: a failure from here may have left it serving.
    launched: bool,
    /// Set by Stop while it loads: ends the running Strata step at once (T-046).
    cancel: Arc<AtomicBool>,
}

/// Load settings the owner saved for one model (T-141). `auto` lets a subagent load it
/// without asking; off, they only prefill the Load form. Mirrors `SavedLoad` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedLoad {
    pub auto: bool,
    pub options: StrataLoadOptions,
}

/// A subagent waiting for the owner to load its model: the UI opens the Load form for it.
/// Mirrors `StrataAsk` in `api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StrataAsk {
    /// The subagent's id.
    pub request: String,
    pub id: String,
    pub role: String,
    pub title: String,
    /// Why the hub's own try to load it failed, if it did.
    pub reason: Option<String>,
    #[serde(skip)]
    declined: bool,
}

impl StrataAsk {
    pub fn new(request: &str, id: &str, role: &str, title: &str) -> Self {
        Self {
            request: request.into(),
            id: id.into(),
            role: role.into(),
            title: title.into(),
            reason: None,
            declined: false,
        }
    }
}

/// Sends the whole list of waiting asks whenever it changes.
pub const ASKS_EVENT: &str = "strata-asks";

#[derive(Default)]
struct Inner {
    /// Subagents waiting for the owner, by request id.
    asks: BTreeMap<String, StrataAsk>,
    /// Strata's installed models, from the last read.
    models: Option<Vec<StrataModel>>,
    runs: HashMap<String, HubRun>,
    /// The last chat use of Strata (or the start); the idle time counts from it.
    last_use: Option<Instant>,
    /// Chat runs on Strata in flight: the idle stop waits while any is.
    busy: usize,
    /// The startup cleanup has run; until then a Load could race it.
    cleaned: bool,
}

/// Managed Tauri state: the hub's own Strata runs.
pub struct StrataRuntime {
    data_dir: PathBuf,
    inner: Mutex<Inner>,
    /// Serialises read-modify-write of `strata-started.json`.
    file: Mutex<()>,
    /// Wakes `wait_until_others_stopped` whenever a run transitions, finishes, or rolls back.
    state_changed: Condvar,
}

/// Strata Desktop's CLI pieces: `control\strata.py` and its own `control\python\python.exe`.
struct Paths {
    control: PathBuf,
    python: PathBuf,
}

fn strata_paths() -> Result<Paths, String> {
    let cli = super::strata::find_strata().ok_or("Strata isn't installed.")?;
    // control\bin\strata.cmd -> control
    let control = cli
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .ok_or("The hub can't find Strata's control folder.")?;
    let python = control.join(r"python\python.exe");
    if !python.is_file() || !control.join("strata.py").is_file() {
        return Err(
            "The hub starts models only with Strata Desktop's own CLI, which wasn't found.".into(),
        );
    }
    Ok(Paths { control, python })
}

/// Strata's ids and names as command-line values: never a flag, nothing a shell could read.
fn safe_value(v: &str) -> bool {
    (1..=200).contains(&v.len())
        && !v.starts_with('-')
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// The preset the hub saves for a model; Strata names its profile `launch-<preset>`.
pub fn hub_preset(id: &str) -> String {
    format!("hub-{}", id.to_ascii_lowercase())
}

/// `strata launch` flags for the Load form's choices; `plan` previews instead of preparing.
/// Loop and Read pictures are sent only for models that offer them.
pub fn launch_args(model: &StrataModel, o: &StrataLoadOptions, plan: bool) -> Vec<String> {
    let on = |b: bool| if b { "on" } else { "off" }.to_string();
    let mut a: Vec<String> = vec![
        "launch".into(),
        "--family".into(),
        model.family.clone(),
        "--model".into(),
        model.model.clone(),
        "--context".into(),
        o.context.arg().into(),
        "--drafting".into(),
        o.drafting.arg().into(),
        "--vision".into(),
        on(o.vision && model.images),
    ];
    if model.loop_ {
        a.extend(["--loop".into(), on(o.loop_)]);
    }
    if o.leave_room {
        a.extend(["--set".into(), LEAVE_ROOM_ARG.into()]);
    }
    a.extend(["--tune", "skip", "--access", "local"].map(String::from));
    if plan {
        a.extend(["--plan", "--output", "json"].map(String::from));
    } else {
        a.extend([
            "--save-preset".into(),
            hub_preset(&model.id),
            "--no-tui".into(),
            "--yes".into(),
            "--output".into(),
            "json".into(),
        ]);
    }
    a
}

/// The last JSON object Strata printed (its `--output json` result).
fn last_json(raw: &str) -> Option<Value> {
    raw.lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .find(Value::is_object)
        .or_else(|| {
            serde_json::from_str::<Value>(raw.trim())
                .ok()
                .filter(Value::is_object)
        })
}

/// Strata's own words for a failed result, when it gave some.
fn strata_words(v: &Value) -> Option<String> {
    ["error", "message", "detail", "text"]
        .iter()
        .find_map(|k| match v.get(k) {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Some(Value::Object(o)) => o
                .get("message")
                .and_then(Value::as_str)
                .map(|s| s.trim().to_string()),
            _ => None,
        })
}

/// Checks `launch --plan` reports nothing to download and a usable engine. Anything else is
/// refused with Strata's own text: the hub never installs, updates or downloads.
pub fn check_plan(raw: &str) -> Result<(), String> {
    let v = last_json(raw).ok_or("Strata's plan couldn't be read.")?;
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(strata_words(&v).unwrap_or_else(|| "Strata refused this setup.".into()));
    }
    let d = v
        .pointer("/plan/download")
        .ok_or("Strata's plan doesn't say what it would download.")?;
    let gb = d.get("gb").and_then(Value::as_f64).unwrap_or(f64::MAX);
    let missing = d.get("engine_missing").and_then(Value::as_bool) != Some(false);
    let usable = d.get("engine_usable").and_then(Value::as_bool) == Some(true);
    // Only the picture reader is missing: say the one-click way out (T-041).
    let parts = d.get("parts").and_then(Value::as_array);
    if !missing
        && usable
        && gb > 0.0
        && parts.is_some_and(|p| {
            !p.is_empty()
                && p.iter()
                    .all(|x| x.get("kind").and_then(Value::as_str) == Some("mmproj"))
        })
    {
        return Err(format!(
            "Read pictures needs the picture reader ({gb:.1} GB), which isn't downloaded. Turn off Read pictures, or get it in Strata first."
        ));
    }
    if gb > 0.0 || missing || !usable {
        let text = d.get("text").and_then(Value::as_str).unwrap_or("");
        return Err(format!(
            "This needs a download or an engine update first, which the hub never does. Open Strata to get it.{}{}",
            if text.is_empty() {
                ""
            } else {
                " Strata says: "
            },
            text
        ));
    }
    Ok(())
}

/// The profile Strata wrote, from the prepare step's result.
pub fn parse_prepare(raw: &str) -> Result<String, String> {
    let v = last_json(raw).ok_or("Strata's setup result couldn't be read.")?;
    if v.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(strata_words(&v).unwrap_or_else(|| "Strata couldn't set up this model.".into()));
    }
    v.get("profile")
        .and_then(Value::as_str)
        .filter(|p| p.starts_with("launch-hub-") && safe_value(p))
        .map(str::to_string)
        .ok_or_else(|| "Strata didn't name the profile it wrote.".into())
}

/// Strata's instance id once `runtime start` reports the model ready.
pub fn parse_start(raw: &str) -> Result<Option<String>, String> {
    let v = last_json(raw).ok_or("Strata's start result couldn't be read.")?;
    if v.get("ok").and_then(Value::as_bool) != Some(true)
        || v.get("state").and_then(Value::as_str) != Some("ready")
    {
        return Err(strata_words(&v).unwrap_or_else(|| "Strata couldn't start the model.".into()));
    }
    Ok(v.get("instance_id")
        .and_then(Value::as_str)
        .filter(|i| safe_value(i))
        .map(str::to_string))
}

/// A failure from `run_collect`, in words: the helper's "Strata changed" code, or Strata's
/// own JSON text when the message carries it.
fn failure_words(error: &str) -> String {
    if error.contains(&format!("exit code {HELPER_CHANGED}")) {
        return "Strata changed how it sets up models. Update the hub to start models from here."
            .into();
    }
    last_json(error)
        .and_then(|v| strata_words(&v))
        .unwrap_or_else(|| error.lines().next().unwrap_or(error).to_string())
}

/// The model ids Strata serves right now (empty when nothing answers).
fn served_ids() -> Vec<String> {
    let Ok((status, body)) = super::http::get_json(MODELS_URL, &[], Duration::from_millis(500))
    else {
        return Vec::new();
    };
    if !(200..=299).contains(&status) {
        return Vec::new();
    }
    serde_json::from_slice::<Value>(&body)
        .ok()
        .and_then(|v| v.get("data").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

/// The hub's runs plus models serving that the hub didn't start (started in the Strata app,
/// never stopped by the hub). Pure, for tests.
pub fn merge_runs(hub: Vec<StrataRun>, served: &[String]) -> Vec<StrataRun> {
    let mut out: Vec<StrataRun> = hub
        .into_iter()
        .filter(|r| r.state != RunState::Stopped)
        .collect();
    for id in served {
        if !out.iter().any(|r| &r.id == id) {
            out.push(StrataRun {
                id: id.clone(),
                state: RunState::Ready,
                started_ms: 0,
                by_hub: false,
                error: None,
            });
        }
    }
    out
}

impl StrataRuntime {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            inner: Mutex::new(Inner::default()),
            file: Mutex::new(()),
            state_changed: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn started_path(&self) -> PathBuf {
        self.data_dir.join("strata-started.json")
    }

    fn read_started(&self) -> Vec<Started> {
        std::fs::read(self.started_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write_started(&self, list: &[Started]) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(bytes) = serde_json::to_vec_pretty(list)
            && let Err(e) = std::fs::write(self.started_path(), bytes)
        {
            eprintln!("central-hub: couldn't save strata-started.json ({e})");
        }
    }

    /// Changes `strata-started.json` under the file lock, so two threads can't lose an entry.
    fn edit_started(&self, change: impl FnOnce(&mut Vec<Started>)) {
        let _guard = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let mut list = self.read_started();
        change(&mut list);
        self.write_started(&list);
    }

    fn remember(&self, profile: &str) {
        self.edit_started(|list| {
            if !list.iter().any(|s| s.profile == profile) {
                list.push(Started {
                    profile: profile.into(),
                });
            }
        });
    }

    fn forget(&self, profile: &str) {
        self.edit_started(|list| list.retain(|s| s.profile != profile));
    }

    /// A chat run on Strata started: the idle stop waits until it ends. Paired with `end_use`
    /// through `StrataUse`, from `chats::runs::launch`.
    fn begin_use(&self) {
        let mut inner = self.lock();
        inner.busy += 1;
        inner.last_use = Some(Instant::now());
    }

    /// Like `begin_use`, but refuses while a hub-started run is `Stopping`, so a reply is never
    /// sent to a server that is shutting down. The check and the count share one lock, and
    /// `stop_inner` checks `busy` under the same lock, so the two cannot interleave.
    fn try_begin_use(&self) -> Result<(), String> {
        let mut inner = self.lock();
        if inner
            .runs
            .values()
            .any(|h| h.run.by_hub && h.run.state == RunState::Stopping)
        {
            return Err("Strata is still stopping a model. Try again in a moment.".into());
        }
        inner.busy += 1;
        inner.last_use = Some(Instant::now());
        Ok(())
    }

    fn end_use(&self) {
        let mut inner = self.lock();
        inner.busy = inner.busy.saturating_sub(1);
        inner.last_use = Some(Instant::now());
    }

    /// Writes the helper next to the hub's data when it's missing or out of date.
    fn helper(&self) -> Result<PathBuf, String> {
        let path = self.data_dir.join("strata_hub.py");
        if std::fs::read_to_string(&path).ok().as_deref() != Some(HELPER) {
            std::fs::create_dir_all(&self.data_dir)
                .and_then(|_| std::fs::write(&path, HELPER))
                .map_err(|e| format!("The hub couldn't write its Strata helper: {e}"))?;
        }
        Ok(path)
    }

    /// Reads Strata's installed models (about 3 s) and keeps them for the next Load.
    fn read_models(&self) -> Result<Vec<StrataModel>, String> {
        let paths = strata_paths()?;
        let helper = self.helper()?;
        let args = python_args(
            &[helper.into_os_string(), paths.control.clone().into()],
            &["models"],
        );
        let raw = process::run_collect(
            &paths.python,
            args,
            Duration::from_secs(60),
            "Strata's model list",
        )
        .map_err(|e| failure_words(&e))?;
        let models: Vec<StrataModel> = serde_json::from_str(raw.trim())
            .map_err(|_| "Strata's model list couldn't be read.".to_string())?;
        let models: Vec<StrataModel> = models
            .into_iter()
            .filter(|m| safe_value(&m.id) && safe_value(&m.family) && safe_value(&m.model))
            .collect();
        self.lock().models = Some(models.clone());
        Ok(models)
    }

    /// The models from the last read, or a fresh read when there's none yet.
    fn models(&self) -> Result<Vec<StrataModel>, String> {
        // Bound first: a guard in a `match` scrutinee lives to the end of the match, and
        // `read_models` takes the same lock.
        let cached = self.lock().models.clone();
        match cached {
            Some(m) => Ok(m),
            None => self.read_models(),
        }
    }

    /// Moves a run from one of `from` to `to` in one step under the lock and sends the
    /// change. False when the run had already moved on (Stop was pressed meanwhile).
    fn transition(
        &self,
        app: &AppHandle,
        id: &str,
        from: &[RunState],
        to: RunState,
        error: Option<String>,
    ) -> bool {
        let run = {
            let mut inner = self.lock();
            match inner.runs.get_mut(id) {
                Some(h) if from.contains(&h.run.state) => {
                    h.run.state = to;
                    h.run.error = error;
                    h.run.clone()
                }
                _ => return false,
            }
        };
        self.state_changed.notify_all();
        let _ = app.emit(RUN_EVENT, run);
        true
    }

    /// Sends the end of a run and forgets it.
    fn finish_stopped(&self, app: &AppHandle, id: &str) {
        forget_loaded_context(id);
        let run = self.lock().runs.remove(id).map(|mut h| {
            h.run.state = RunState::Stopped;
            h.run.error = None;
            h.run
        });
        self.state_changed.notify_all();
        if let Some(run) = run {
            let _ = app.emit(RUN_EVENT, run);
        }
    }

    /// Refuses a Load before the startup cleanup ran, a second Load while one runs, and any
    /// Load while Strata serves a model the hub didn't start (they'd share Strata's port);
    /// then records the run as preparing.
    fn begin(&self, id: &str, served: &[String]) -> Result<StrataRun, String> {
        let mut inner = self.lock();
        if !inner.cleaned {
            return Err(
                "The hub is still checking for Strata models left from last time. Try again in a moment."
                    .into(),
            );
        }
        if inner.runs.values().any(|h| {
            matches!(
                h.run.state,
                RunState::Preparing | RunState::Starting | RunState::Ready | RunState::Stopping
            )
        }) {
            return Err("The hub is already running a Strata model. Stop it first.".into());
        }
        if let Some(other) = served.first() {
            return Err(format!(
                "Strata is already serving {other}. Stop it in the Strata app first."
            ));
        }
        let run = StrataRun {
            id: id.into(),
            state: RunState::Preparing,
            started_ms: now_ms(),
            by_hub: true,
            error: None,
        };
        inner.runs.retain(|_, h| h.run.state != RunState::Failed);
        inner.runs.insert(
            id.into(),
            HubRun {
                run: run.clone(),
                profile: format!("launch-{}", hub_preset(id)),
                instance: None,
                job: None,
                launched: false,
                cancel: Arc::new(AtomicBool::new(false)),
            },
        );
        Ok(run)
    }

    /// The load steps, on a worker thread: plan guard, prepare, start. Every state change is
    /// a `transition`, so a Stop pressed at any point is seen by the next step. The job is
    /// stored only in the step that marks the run ready, so Stop never takes a job it won't
    /// stop the profile for.
    fn load_steps(
        &self,
        app: &AppHandle,
        model: &StrataModel,
        o: &StrataLoadOptions,
    ) -> Result<(), String> {
        let paths = strata_paths()?;
        let cancel = self
            .lock()
            .runs
            .get(&o.id)
            .map(|h| Arc::clone(&h.cancel))
            .unwrap_or_default();
        let script: OsString = paths.control.join("strata.py").into();
        let plan_args = python_args(std::slice::from_ref(&script), &launch_args(model, o, true));
        let plan = process::run_collect_cancellable(
            &paths.python,
            plan_args,
            Duration::from_secs(120),
            "strata launch --plan",
            &cancel,
        )
        .map_err(|e| failure_words(&e))?;
        check_plan(&plan)?;

        let helper = self.helper()?;
        let mut prep = vec!["prepare".to_string()];
        prep.extend(launch_args(model, o, false));
        let prep_args = python_args(
            &[helper.into_os_string(), paths.control.clone().into()],
            &prep,
        );
        let raw = process::run_collect_cancellable(
            &paths.python,
            prep_args,
            Duration::from_secs(180),
            "Strata's setup",
            &cancel,
        )
        .map_err(|e| failure_words(&e))?;
        let profile = parse_prepare(&raw)?;
        {
            let mut inner = self.lock();
            match inner.runs.get_mut(&o.id) {
                Some(h) if h.run.state == RunState::Preparing => {
                    h.profile = profile.clone();
                    h.launched = true;
                }
                _ => return Ok(()), // stopped while preparing: nothing runs yet
            }
        }
        // Listed before it starts, so a crash during the start is cleaned up next time.
        self.remember(&profile);
        if !self.transition(app, &o.id, &[RunState::Preparing], RunState::Starting, None) {
            self.forget(&profile);
            return Ok(());
        }

        let start = CliCommand {
            program: paths.python.clone(),
            args: python_args(
                &[script],
                &[
                    "runtime".into(),
                    "start".into(),
                    "--profile".into(),
                    profile.clone(),
                    "--die-with-pid".into(),
                    std::process::id().to_string(),
                    "--wait".into(),
                    START_WAIT_SECS.to_string(),
                    "--json".into(),
                ],
            ),
            cwd: std::env::temp_dir(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };
        let (out, job) = process::run_keeping_job_cancellable(
            start,
            Duration::from_secs(START_WAIT_SECS + 60),
            "strata runtime start",
            &cancel,
        )
        .map_err(|e| failure_words(&e))?;
        // A result the hub can't read still may have started it: the failure path stops it.
        let instance = parse_start(&out)?;
        let run = {
            let mut inner = self.lock();
            match inner.runs.get_mut(&o.id) {
                Some(h) if h.run.state == RunState::Starting => {
                    h.run.state = RunState::Ready;
                    h.instance = instance.clone();
                    // The window chats budget for, recorded only once it serves (T-046).
                    note_loaded_context(&o.id, o.context.tokens());
                    let job = Arc::new(job);
                    // Its RAM shows under local models in Usage (T-063).
                    crate::ram::track(crate::ram::Owner::Local, o.id.clone(), "strata", &job);
                    h.job = Some(job);
                    let run = h.run.clone();
                    inner.last_use = Some(Instant::now());
                    Some(run)
                }
                _ => {
                    drop(inner);
                    // Stop was pressed while it loaded: end it now.
                    let stopped = stop_profile(&profile, instance.as_deref());
                    drop(job);
                    match stopped {
                        Ok(()) => {
                            self.forget(&profile);
                            self.finish_stopped(app, &o.id);
                        }
                        // Kept in strata-started.json: the next start's cleanup tries again.
                        Err(e) => {
                            eprintln!("central-hub: couldn't stop {profile} ({e})");
                            forget_loaded_context(&o.id);
                            self.transition(
                                app,
                                &o.id,
                                &[RunState::Stopping],
                                RunState::Failed,
                                Some(format!("Strata didn't stop it: {e}")),
                            );
                        }
                    }
                    return Ok(());
                }
            }
        };
        if let Some(run) = run {
            let _ = app.emit(RUN_EVENT, run);
        }
        Ok(())
    }

    /// After a failed load: stops the profile if the start step was reached (a start whose
    /// result couldn't be read may still be serving), forgets it only once stopped, and shows
    /// the error. A Stop pressed during the load ends as Stopped, not as an error.
    fn fail(&self, app: &AppHandle, id: &str, error: String) {
        let (profile, launched, stopping) = match self.lock().runs.get(id) {
            Some(h) => (
                h.profile.clone(),
                h.launched,
                h.run.state == RunState::Stopping,
            ),
            None => return,
        };
        let mut cleanup_error = None;
        if launched {
            match stop_profile(&profile, None) {
                Ok(()) => self.forget(&profile),
                Err(e) => {
                    // Kept in strata-started.json: the next start's cleanup tries again.
                    eprintln!("central-hub: couldn't stop {profile} after a failed load ({e})");
                    cleanup_error = Some(e);
                }
            }
        }
        if stopping && let Some(e) = cleanup_error {
            // Stopped mid-load but Strata didn't stop the engine: say so rather than "Stopped",
            // which would hide that it may still hold memory (T-046).
            forget_loaded_context(id);
            self.transition(
                app,
                id,
                &[RunState::Stopping],
                RunState::Failed,
                Some(format!("Strata didn't stop it: {e}")),
            );
        } else if stopping {
            self.finish_stopped(app, id);
        } else {
            self.transition(
                app,
                id,
                &[RunState::Preparing, RunState::Starting],
                RunState::Failed,
                Some(error),
            );
        }
    }

    /// Stops a model the hub started: drains it through Strata, then drops the job. If
    /// Strata doesn't stop it, the run stays Ready with the error and stays listed, so Stop
    /// can be tried again and the next start's cleanup still knows it. A model started in the
    /// Strata app has no entry here, so it can never be stopped by the hub.
    fn stop(&self, app: &AppHandle, id: &str) -> Result<(), String> {
        self.stop_inner(app, id, false).map(|_| ())
    }

    /// Stops a model only while nothing uses it; false when something does. Called by
    /// `local_models::unload` (T-232).
    pub fn stop_if_unused(&self, app: &AppHandle, id: &str) -> Result<bool, String> {
        self.stop_inner(app, id, true)
    }

    /// Strata's runs, waiting subagents and idle stop, for `local_models::read` (T-232).
    pub fn view(&self, app: &AppHandle) -> crate::local_models::StrataView {
        let served = served_ids();
        let minutes = app
            .state::<crate::store::StoreState>()
            .get_settings()
            .strata_idle_minutes
            .0;
        let job = Self::job_on_strata(app);
        let inner = self.lock();
        let busy = inner.busy > 0;
        // What `watch_idle` counts to; it looks every 20 s, so the stop can come a little later.
        let unloads_at_ms = match (minutes, inner.last_use) {
            (Some(m), Some(at)) if !busy && !job => {
                let left = Duration::from_secs(u64::from(m) * 60).saturating_sub(at.elapsed());
                // Whole seconds, so the same moment reads the same on every poll.
                Some((now_ms() + left.as_millis() as u64 + 500) / 1000 * 1000)
            }
            _ => None,
        };
        crate::local_models::StrataView {
            runs: merge_runs(
                inner.runs.values().map(|h| h.run.clone()).collect(),
                &served,
            ),
            asks: inner.asks.values().cloned().collect(),
            busy,
            unloads_at_ms,
        }
    }

    /// A model's memory need in GB, from the last read of Strata's list, and the context it was
    /// loaded with. Never starts Strata's CLI.
    pub fn facts(&self, id: &str) -> crate::local_models::Facts {
        let need = self
            .lock()
            .models
            .iter()
            .flatten()
            .find(|m| m.id == id)
            .map(|m| m.fit_gb);
        (need, loaded_context_tokens(id))
    }

    fn stop_inner(&self, app: &AppHandle, id: &str, require_idle: bool) -> Result<bool, String> {
        if require_idle && Self::job_on_strata(app) {
            return Ok(false);
        }
        let (profile, instance, job) = {
            let mut inner = self.lock();
            if require_idle && inner.busy > 0 {
                return Ok(false);
            }
            let h = inner
                .runs
                .get_mut(id)
                .ok_or("The hub didn't start this model, so it won't stop it.")?;
            match h.run.state {
                RunState::Ready => {
                    h.run.state = RunState::Stopping;
                    h.run.error = None;
                    (h.profile.clone(), h.instance.clone(), h.job.take())
                }
                // Still loading: the load thread sees Stopping at its next step and ends it.
                RunState::Preparing | RunState::Starting => {
                    h.run.state = RunState::Stopping;
                    // End the running Strata step now; `fail` then cleans up and finishes.
                    h.cancel.store(true, Ordering::SeqCst);
                    let run = h.run.clone();
                    drop(inner);
                    let _ = app.emit(RUN_EVENT, run);
                    return Ok(true);
                }
                _ => return Ok(false),
            }
        };
        if let Some(run) = self.snapshot(id) {
            let _ = app.emit(RUN_EVENT, run);
        }
        match stop_profile(&profile, instance.as_deref()) {
            Ok(()) => {
                drop(job);
                self.forget(&profile);
                self.finish_stopped(app, id);
                Ok(true)
            }
            Err(e) => {
                let words = format!("Strata didn't stop it: {e}");
                let run = {
                    let mut inner = self.lock();
                    // The idle stop tries again only after another full idle time.
                    inner.last_use = Some(Instant::now());
                    inner.runs.get_mut(id).map(|h| {
                        h.job = job;
                        h.run.state = RunState::Ready;
                        h.run.error = Some(words.clone());
                        h.run.clone()
                    })
                };
                self.state_changed.notify_all();
                if let Some(run) = run {
                    let _ = app.emit(RUN_EVENT, run);
                }
                Err(words)
            }
        }
    }

    /// The installed models' ids, for the subagent model list; none when Strata isn't
    /// installed or its list can't be read.
    pub fn installed_ids(&self) -> Vec<String> {
        self.models()
            .map(|list| list.into_iter().map(|m| m.id).collect())
            .unwrap_or_default()
    }

    fn saved_path(&self) -> PathBuf {
        self.data_dir.join("strata-saved-loads.json")
    }

    /// The saved load settings by model id. Kept apart from Settings, so saving Settings
    /// can't overwrite what the Load form just remembered.
    pub fn saved_loads(&self) -> BTreeMap<String, SavedLoad> {
        std::fs::read(self.saved_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save_load(&self, saved: SavedLoad) -> Result<(), String> {
        let _one = self.file.lock().unwrap_or_else(|e| e.into_inner());
        if !safe_value(&saved.options.id) {
            return Err("That model id isn't valid.".into());
        }
        let mut all = self.saved_loads();
        all.insert(saved.options.id.clone(), saved);
        let bytes = serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&self.data_dir)
            .and_then(|_| std::fs::write(self.saved_path(), bytes))
            .map_err(|e| format!("Couldn't save the load settings: {e}"))
    }

    fn asks(&self) -> Vec<StrataAsk> {
        self.lock().asks.values().cloned().collect()
    }

    fn set_ask(&self, app: &AppHandle, request: &str, ask: Option<StrataAsk>) {
        let changed = {
            let mut inner = self.lock();
            match ask {
                Some(a) => inner.asks.insert(request.to_string(), a).is_none(),
                None => inner.asks.remove(request).is_some(),
            }
        };
        if changed {
            let _ = app.emit(ASKS_EVENT, self.asks());
        }
    }

    fn snapshot(&self, id: &str) -> Option<StrataRun> {
        self.lock().runs.get(id).map(|h| h.run.clone())
    }

    /// Stops profiles a crash left running (listed in `strata-started.json`), keeping any it
    /// couldn't stop, then allows Loads. Called once at startup, on a background thread.
    pub fn clean_up_leftovers(&self) {
        let list = self.read_started();
        let mut kept = Vec::new();
        for s in list {
            if !(s.profile.starts_with("launch-hub-") && safe_value(&s.profile)) {
                continue; // never the hub's: dropped, never stopped
            }
            if let Err(e) = stop_profile(&s.profile, None) {
                eprintln!("central-hub: couldn't stop leftover {} ({e})", s.profile);
                kept.push(s);
            }
        }
        self.edit_started(|list| *list = kept);
        self.lock().cleaned = true;
    }

    /// True while a build job that isn't finished has a worker on Strata.
    fn job_on_strata(app: &AppHandle) -> bool {
        app.state::<crate::orchestrator::OrchestratorState>()
            .list_jobs()
            .iter()
            .any(|j| {
                !j.status.is_terminal()
                    && j.agents
                        .iter()
                        .any(|a| a.provider.eq_ignore_ascii_case("strata"))
            })
    }

    /// Stops the hub's model once no chat used it for the idle time set in Settings. Waits
    /// while a chat reply or a build job on Strata runs. Every 20 s for the life of the hub,
    /// from `lib.rs`.
    pub fn watch_idle(app: AppHandle) {
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_secs(20));
                crate::guard::caught("the idle model check", || {
                    let minutes = app
                        .state::<crate::store::StoreState>()
                        .get_settings()
                        .strata_idle_minutes
                        .0;
                    let Some(minutes) = minutes else {
                        return;
                    };
                    let rt = app.state::<StrataRuntime>();
                    let due = {
                        let inner = rt.lock();
                        let idle = inner.busy == 0
                            && inner.last_use.is_some_and(|t| {
                                t.elapsed() >= Duration::from_secs(u64::from(minutes) * 60)
                            });
                        inner
                            .runs
                            .values()
                            .find(|h| h.run.state == RunState::Ready && idle)
                            .map(|h| h.run.id.clone())
                    };
                    if let Some(id) = due {
                        if Self::job_on_strata(&app) {
                            rt.lock().last_use = Some(Instant::now());
                            return;
                        }
                        let _ = rt.stop(&app, &id);
                    }
                });
            }
        });
    }

    /// Collects hub-started runs other than `keep_id` eligible to stop when idle (`busy == 0`).
    fn other_hub_run_ids(&self, keep_id: Option<&str>) -> Vec<String> {
        let inner = self.lock();
        if inner.busy > 0 {
            return Vec::new();
        }
        inner
            .runs
            .values()
            .filter(|h| {
                h.run.by_hub
                    && keep_id != Some(h.run.id.as_str())
                    && matches!(
                        h.run.state,
                        RunState::Preparing | RunState::Starting | RunState::Ready
                    )
            })
            .map(|h| h.run.id.clone())
            .collect()
    }

    fn wait_until_others_stopped(&self, keep_id: Option<&str>, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let has_stopping = |inner: &Inner| {
            inner.runs.values().any(|h| {
                h.run.by_hub
                    && keep_id != Some(h.run.id.as_str())
                    && h.run.state == RunState::Stopping
            })
        };
        let mut inner = self.lock();
        while has_stopping(&inner) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let (guard, wait_res) = self
                .state_changed
                .wait_timeout(inner, left)
                .unwrap_or_else(|e| e.into_inner());
            inner = guard;
            if wait_res.timed_out() && has_stopping(&inner) {
                return false;
            }
        }
        true
    }

    /// Stops hub-started Strata models other than `keep_id` (T-046): called when switching
    /// models or loading another local model. Leaves externally started models alone and never
    /// stops while a Strata chat reply (`busy > 0`) or build job is using it. Waits up to 30 s for
    /// every `Stopping` run to finish; returns the ids that really stopped, or an error if one is
    /// still stopping (a run caught mid-load only stops after its current Strata step ends).
    pub fn stop_other_hub_runs(
        &self,
        app: &AppHandle,
        keep_id: Option<&str>,
    ) -> Result<Vec<String>, String> {
        if Self::job_on_strata(app) {
            return Ok(Vec::new());
        }
        let ids = self.other_hub_run_ids(keep_id);
        let mut asked = Vec::new();
        let mut refused = None;
        for id in ids {
            match self.stop_inner(app, &id, true) {
                Ok(true) => asked.push(id),
                Ok(false) => {}
                // Strata refused: the run is Ready again and still holds memory.
                Err(e) => {
                    refused.get_or_insert(e);
                }
            }
        }
        if let Some(e) = refused {
            return Err(e);
        }
        if !self.wait_until_others_stopped(keep_id, Duration::from_secs(30)) {
            return Err(
                "A Strata model is still stopping, so another model wasn't loaded beside it. \
                 Try again in a moment."
                    .into(),
            );
        }
        // `finish_stopped` removes a run's entry; one still listed did not stop.
        let inner = self.lock();
        if let Some(e) = asked
            .iter()
            .filter_map(|id| inner.runs.get(id))
            .find_map(|h| h.run.error.clone())
        {
            return Err(e);
        }
        Ok(asked
            .into_iter()
            .filter(|id| !inner.runs.contains_key(id))
            .collect())
    }
}

/// What a subagent waiting for `id` does next, from what the hub and Strata show right now.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Ready,
    /// A load is under way (or a stop is finishing).
    Wait,
    /// Nothing is loading it: load it, or ask the owner to.
    Load,
}

/// Decides `Step` from the hub's runs and the ids Strata serves. An error means Strata is
/// taken by another model, which the hub never swaps out by itself. Pure, for tests; called
/// by `ensure_loaded`.
fn next_step(id: &str, runs: &[StrataRun], served: &[String]) -> Result<Step, String> {
    match runs.iter().find(|r| r.id == id).map(|r| r.state) {
        Some(RunState::Ready) => return Ok(Step::Ready),
        Some(RunState::Preparing | RunState::Starting | RunState::Stopping) => {
            return Ok(Step::Wait);
        }
        _ => {}
    }
    if served.iter().any(|s| s == id) {
        return Ok(Step::Ready);
    }
    let other = runs
        .iter()
        .find(|r| r.id != id && !matches!(r.state, RunState::Failed | RunState::Stopped))
        .map(|r| r.id.as_str())
        .or_else(|| served.first().map(String::as_str));
    match other {
        Some(o) => Err(format!(
            "Strata is busy with {o}, and Central doesn't swap models by itself. Use that model, or ask the owner to stop it."
        )),
        None => Ok(Step::Load),
    }
}

/// Returns once Strata serves `ask.id`: loads it with the owner's saved settings, or asks
/// them through the Load form, and waits. `cancel` (the subagent's Stop) ends the wait, and
/// ends a load this call started. `status` shows on the subagent's card. Blocks for as long
/// as it takes, so only a subagent's own thread calls it (`subagents`).
pub fn ensure_loaded(
    app: &AppHandle,
    ask: StrataAsk,
    cancel: &AtomicBool,
    status: &dyn Fn(&str),
) -> Result<(), String> {
    let rt = app.state::<StrataRuntime>();
    let request = ask.request.clone();
    let out = wait_for_model(app, &rt, ask, cancel, status);
    rt.set_ask(app, &request, None);
    out
}

/// `ensure_loaded`'s loop; the caller removes the ask however it ends.
fn wait_for_model(
    app: &AppHandle,
    rt: &StrataRuntime,
    mut ask: StrataAsk,
    cancel: &AtomicBool,
    status: &dyn Fn(&str),
) -> Result<(), String> {
    let id = ask.id.clone();
    // A failed run older than this wait is an earlier load's, not a reason to show.
    let since = now_ms();
    let mut tried_saved = false;
    let mut started_here = false;
    let mut loading = false;
    loop {
        if cancel.load(Ordering::SeqCst) {
            if started_here && rt.snapshot(&id).is_some_and(|r| r.state != RunState::Ready) {
                let _ = rt.stop(app, &id);
            }
            return Err("Stopped while waiting for the model.".into());
        }
        let runs: Vec<StrataRun> = rt.lock().runs.values().map(|h| h.run.clone()).collect();
        let run = runs.iter().find(|r| r.id == id);
        if loading {
            match run {
                None => return Err(format!("Loading {id} was stopped.")),
                Some(r) if r.state == RunState::Failed => {
                    loading = false;
                    started_here = false;
                }
                _ => {}
            }
        }
        if let Some(error) = run
            .filter(|r| r.state == RunState::Failed && r.started_ms >= since)
            .and_then(|r| r.error.clone())
        {
            ask.reason = Some(error);
        }
        match next_step(&id, &runs, &served_ids())? {
            Step::Ready => return Ok(()),
            Step::Wait => {
                loading = true;
                // Whoever started it, a failure goes to the owner, not to a second try.
                tried_saved = true;
                rt.set_ask(app, &ask.request, None);
                status("Loading the model");
            }
            Step::Load => {
                let saved = rt.saved_loads().remove(&id).filter(|s| s.auto);
                if let Some(saved) = saved.filter(|_| !tried_saved) {
                    tried_saved = true;
                    status("Loading the model");
                    match strata_load(app.clone(), saved.options) {
                        Ok(()) => {
                            loading = true;
                            started_here = true;
                            continue;
                        }
                        Err(e) => ask.reason = Some(e),
                    }
                }
                if rt.lock().asks.get(&ask.request).is_some_and(|a| a.declined) {
                    return Err(format!("The owner chose not to load {id}."));
                }
                if !rt.lock().asks.contains_key(&ask.request) {
                    rt.set_ask(app, &ask.request, Some(ask.clone()));
                    status("Waiting for you to load the model");
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

#[tauri::command]
pub fn strata_asks(rt: State<'_, StrataRuntime>) -> Vec<StrataAsk> {
    rt.asks()
}

/// "Don't load" on the Load form.
#[tauri::command]
pub fn strata_ask_decline(rt: State<'_, StrataRuntime>, request: String) {
    if let Some(a) = rt.lock().asks.get_mut(&request) {
        a.declined = true;
    }
}

#[tauri::command]
pub fn strata_saved_loads(rt: State<'_, StrataRuntime>) -> BTreeMap<String, SavedLoad> {
    rt.saved_loads()
}

#[tauri::command]
pub fn strata_save_load(rt: State<'_, StrataRuntime>, saved: SavedLoad) -> Result<(), String> {
    rt.save_load(saved)
}

/// Holds a chat run on Strata as in use: the idle stop waits until it's dropped. Created by
/// `chats::runs::launch` for runs on Strata.
pub struct StrataUse(AppHandle);

impl StrataUse {
    pub fn new(app: AppHandle) -> Self {
        app.state::<StrataRuntime>().begin_use();
        Self(app)
    }

    /// Takes the use only if no hub-started run is stopping. Called by `chats::runs::launch`
    /// before `start()`, so an auto-unload that is already stopping Strata fails the send
    /// cleanly instead of replying from a server that is shutting down.
    pub fn try_new(app: AppHandle) -> Result<Self, String> {
        app.state::<StrataRuntime>().try_begin_use()?;
        Ok(Self(app))
    }
}

impl Drop for StrataUse {
    fn drop(&mut self) {
        self.0.state::<StrataRuntime>().end_use();
    }
}

/// `python -E -s -X utf8 <first...> <rest...>`: Strata's own Python with none of the owner's
/// PYTHON* variables or user site folder, UTF-8 text (what `strata.cmd` sets). Not `-I`: that
/// also drops the script's folder from the import path, and `strata.py` imports from there.
fn python_args(first: &[OsString], rest: &[impl AsRef<str>]) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec!["-E".into(), "-s".into(), "-X".into(), "utf8".into()];
    a.extend(first.iter().cloned());
    a.extend(rest.iter().map(|s| OsString::from(s.as_ref())));
    a
}

/// `strata runtime stop` for a hub profile, only the instance the hub started when known.
/// Ok when Strata reports it stopped, or when it wasn't running: Strata answers that with an
/// error (exit 3 "not managed or is stopped", exit 5 for a profile not saved), so a failed
/// stop is checked with `runtime status`, which says `stopped` in both cases.
fn stop_profile(profile: &str, instance: Option<&str>) -> Result<(), String> {
    let paths = strata_paths()?;
    let stopped = run_stop(&paths, profile, instance);
    if stopped.is_ok() {
        return stopped;
    }
    let args = python_args(
        &[paths.control.join("strata.py").into()],
        &["runtime", "status", "--profile", profile, "--json"],
    );
    match process::run_collect(
        &paths.python,
        args,
        Duration::from_secs(60),
        "strata runtime status",
    ) {
        Ok(raw) if status_is_stopped(&raw) => Ok(()),
        _ => stopped,
    }
}

/// True when `runtime status --json` says the profile isn't running.
pub fn status_is_stopped(raw: &str) -> bool {
    last_json(raw).is_some_and(|v| {
        v.get("ok").and_then(Value::as_bool) == Some(true)
            && v.get("state").and_then(Value::as_str) == Some("stopped")
    })
}

fn run_stop(paths: &Paths, profile: &str, instance: Option<&str>) -> Result<(), String> {
    let mut rest = vec![
        "runtime".to_string(),
        "stop".into(),
        "--profile".into(),
        profile.into(),
        "--wait".into(),
        STOP_WAIT_SECS.to_string(),
        "--json".into(),
    ];
    if let Some(i) = instance {
        rest.extend(["--if-instance-id".into(), i.into()]);
    }
    let args = python_args(&[paths.control.join("strata.py").into()], &rest);
    let raw = process::run_collect(
        &paths.python,
        args,
        Duration::from_secs(STOP_WAIT_SECS + 30),
        "strata runtime stop",
    )
    .map_err(|e| failure_words(&e))?;
    check_stop(&raw)
}

/// Reads `runtime stop --json`: stopped, or Strata's reason it isn't.
pub fn check_stop(raw: &str) -> Result<(), String> {
    let v = last_json(raw).ok_or("Strata's stop result couldn't be read.")?;
    if v.get("ok").and_then(Value::as_bool) == Some(true)
        && v.get("state").and_then(Value::as_str) == Some("stopped")
    {
        return Ok(());
    }
    Err(strata_words(&v).unwrap_or_else(|| "Strata didn't confirm the stop.".into()))
}

/// Reads Strata's installed models again on every call (the picker asks when it opens), so
/// a model added in the Strata app shows up.
#[tauri::command]
pub fn strata_models(rt: State<'_, StrataRuntime>) -> Result<Vec<StrataModel>, String> {
    rt.read_models()
}

#[tauri::command]
pub fn strata_runs(rt: State<'_, StrataRuntime>) -> Vec<StrataRun> {
    let hub: Vec<StrataRun> = rt.lock().runs.values().map(|h| h.run.clone()).collect();
    merge_runs(hub, &served_ids())
}

/// Context windows the hub loaded Strata models with, by model id: the Load form's choice,
/// which the model's name doesn't show. Read by `chats::handoff::context_window_tokens`.
static LOADED_CONTEXT: std::sync::Mutex<Option<HashMap<String, u64>>> = std::sync::Mutex::new(None);

/// The context window the hub last loaded `id` with, if it loaded it this session.
pub fn loaded_context_tokens(id: &str) -> Option<u64> {
    LOADED_CONTEXT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(id).copied())
}

fn forget_loaded_context(id: &str) {
    if let Some(m) = LOADED_CONTEXT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
    {
        m.remove(id);
    }
}

fn note_loaded_context(id: &str, tokens: u64) {
    LOADED_CONTEXT
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(id.to_string(), tokens);
}

/// Returns once the run is recorded; progress arrives as `strata-run` events.
#[tauri::command]
pub fn strata_load(app: AppHandle, options: StrataLoadOptions) -> Result<(), String> {
    let rt = app.state::<StrataRuntime>();
    let model = rt
        .models()?
        .into_iter()
        .find(|m| m.id == options.id)
        .ok_or("This model isn't installed in Strata.")?;
    let run = rt.begin(&model.id, &served_ids())?;
    let _ = app.emit(RUN_EVENT, run);
    // The load answers whoever waits for this model: their card closes at once. A failed load
    // puts the ask back, with the reason.
    let waiting: Vec<String> = rt
        .asks()
        .into_iter()
        .filter(|a| a.id == model.id)
        .map(|a| a.request)
        .collect();
    for request in waiting {
        rt.set_ask(&app, &request, None);
    }
    let app2 = app.clone();
    std::thread::spawn(move || {
        let rt = app2.state::<StrataRuntime>();
        // A panic must not leave the run Preparing forever, which would block every Load.
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rt.load_steps(&app2, &model, &options)
        }))
        .unwrap_or_else(|_| Err("The hub's Strata start failed unexpectedly.".into()));
        match outcome {
            Err(e) => rt.fail(&app2, &model.id, e),
            Ok(()) => {
                // Stopped while preparing: nothing was started.
                if rt
                    .snapshot(&model.id)
                    .is_some_and(|r| r.state == RunState::Stopping)
                {
                    rt.finish_stopped(&app2, &model.id);
                }
            }
        }
    });
    Ok(())
}

#[tauri::command]
pub fn strata_stop(app: AppHandle, id: String) -> Result<(), String> {
    app.state::<StrataRuntime>().stop(&app, &id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qwen() -> StrataModel {
        StrataModel {
            id: "qwen4-35b-a3b-ud-iq4_xs".into(),
            family: "qwen4-35b-a3b".into(),
            family_title: "Qwen Qwen4-35B-A3B".into(),
            model: "UD-IQ4_XS".into(),
            need_vram_gb: 15.9,
            need_ram_gb: 20.1,
            fit_gb: 32.0,
            images: true,
            loop_: true,
        }
    }

    fn opts() -> StrataLoadOptions {
        StrataLoadOptions {
            id: "qwen4-35b-a3b-ud-iq4_xs".into(),
            context: StrataContext::K64,
            drafting: StrataDrafting::Auto,
            loop_: true,
            vision: false,
            leave_room: true,
        }
    }

    #[test]
    fn load_options_read_the_ui_names() {
        let o: StrataLoadOptions = serde_json::from_str(
            r#"{"id":"x","context":"128k","drafting":"dflash2","loop":false,"vision":true,"leaveRoom":false}"#,
        )
        .unwrap();
        assert_eq!(o.context, StrataContext::K128);
        assert_eq!(o.drafting, StrataDrafting::Dflash2);
        assert!(o.vision && !o.loop_ && !o.leave_room);
    }

    #[test]
    fn launch_args_carry_the_form() {
        let a = launch_args(&qwen(), &opts(), false);
        let s = a.join(" ");
        assert!(s.starts_with("launch --family qwen4-35b-a3b --model UD-IQ4_XS --context 64k"));
        assert!(s.contains("--drafting auto --vision off --loop on --set vram-reserve-mib=2048"));
        assert!(
            s.contains("--save-preset hub-qwen4-35b-a3b-ud-iq4_xs --no-tui --yes --output json")
        );
        assert!(!s.contains("--plan"));
        let p = launch_args(&qwen(), &opts(), true).join(" ");
        assert!(p.ends_with("--tune skip --access local --plan --output json"));
        assert!(!p.contains("--save-preset"));
    }

    #[test]
    fn launch_args_skip_what_a_model_lacks() {
        let mut m = qwen();
        m.loop_ = false;
        m.images = false;
        let mut o = opts();
        o.vision = true;
        o.leave_room = false;
        let s = launch_args(&m, &o, false).join(" ");
        assert!(!s.contains("--loop"));
        assert!(s.contains("--vision off"));
        assert!(!s.contains("--set"));
    }

    #[test]
    fn launch_args_never_install_or_download() {
        let s = launch_args(&qwen(), &opts(), false).join(" ");
        for word in ["install", "update", "download", "--write", "app-1"] {
            assert!(!s.contains(word), "{word}");
        }
    }

    const PLAN_OK: &str = r#"{"schema_version": 1, "ok": true, "plan": {"profile": "launch-ud-iq4_xs-64k", "download": {"gb": 0, "parts": [], "engine_missing": false, "engine_usable": true, "own_files": false, "text": "Nothing to download: the model is already on this computer."}}}"#;

    #[test]
    fn plan_guard_passes_when_nothing_downloads() {
        assert_eq!(check_plan(PLAN_OK), Ok(()));
    }

    #[test]
    fn plan_guard_refuses_downloads_and_engine_updates() {
        let dl = PLAN_OK.replace("\"gb\": 0", "\"gb\": 12.5").replace(
            "Nothing to download: the model is already on this computer.",
            "Downloads 12.5 GB.",
        );
        let e = check_plan(&dl).unwrap_err();
        assert!(e.contains("never does") && e.contains("Downloads 12.5 GB."));
        let engine = PLAN_OK.replace("\"engine_missing\": false", "\"engine_missing\": true");
        assert!(check_plan(&engine).is_err());
        let unusable = PLAN_OK.replace("\"engine_usable\": true", "\"engine_usable\": false");
        assert!(check_plan(&unusable).is_err());
        assert!(check_plan(r#"{"ok": true, "plan": {}}"#).is_err());
        assert_eq!(
            check_plan(r#"{"ok": false, "error": "No such model"}"#),
            Err("No such model".into())
        );
    }

    #[test]
    fn missing_picture_reader_says_turn_off_read_pictures() {
        let raw = r#"{"ok": true, "plan": {"download": {"gb": 0.9, "parts": [{"kind": "mmproj", "label": "the picture reader", "gb": 0.9}], "engine_missing": false, "engine_usable": true, "text": "About 0.9 GB to download"}}}"#;
        let e = check_plan(raw).unwrap_err();
        assert!(e.starts_with("Read pictures needs the picture reader (0.9 GB)"));
        assert!(e.contains("Turn off Read pictures"));
        let model = raw.replace("\"kind\": \"mmproj\"", "\"kind\": \"model\"");
        assert!(check_plan(&model).unwrap_err().contains("never does"));
    }

    #[test]
    fn prepare_result_names_the_hub_profile() {
        let raw = "notice line\n{\"schema_version\": 1, \"ok\": true, \"name\": \"hub-q\", \"profile\": \"launch-hub-qwen4-35b-a3b-ud-iq4_xs\", \"urls\": []}";
        assert_eq!(
            parse_prepare(raw),
            Ok("launch-hub-qwen4-35b-a3b-ud-iq4_xs".into())
        );
        // Never a profile outside the hub's own names (Strata's app-1 included).
        assert!(parse_prepare(r#"{"ok": true, "profile": "app-1"}"#).is_err());
        assert!(parse_prepare(r#"{"ok": true, "profile": "launch-hub-x --write"}"#).is_err());
    }

    #[test]
    fn start_result_needs_ready() {
        let ok = r#"{"schema_version": 1, "ok": true, "profile": "launch-hub-q", "state": "ready", "instance_id": "82eea4186f2b472ba9145f583611deef", "api_url": "http://127.0.0.1:8080", "exit_code": 0}"#;
        assert_eq!(
            parse_start(ok),
            Ok(Some("82eea4186f2b472ba9145f583611deef".into()))
        );
        assert!(parse_start(&ok.replace("\"ready\"", "\"starting\"")).is_err());
        assert_eq!(
            parse_start(r#"{"ok": false, "error": "out of memory"}"#),
            Err("out of memory".into())
        );
    }

    #[test]
    fn helper_change_reads_as_update_the_hub() {
        let e = failure_words("python sent an error (exit code 90): ...");
        assert!(e.contains("Update the hub"));
        let e = failure_words(
            "strata launch failed (exit code 2)\n{\"ok\": false, \"error\": \"bad flag\"}",
        );
        assert_eq!(e, "bad flag");
    }

    #[test]
    fn served_models_the_hub_didnt_start_are_not_its_own() {
        let mine = StrataRun {
            id: "a".into(),
            state: RunState::Ready,
            started_ms: 1,
            by_hub: true,
            error: None,
        };
        let gone = StrataRun {
            id: "b".into(),
            state: RunState::Stopped,
            ..mine.clone()
        };
        let runs = merge_runs(vec![mine.clone(), gone], &["a".into(), "c".into()]);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0], mine);
        assert_eq!(runs[1].id, "c");
        assert!(!runs[1].by_hub);
    }

    #[test]
    fn one_load_at_a_time_and_never_over_another_model() {
        let rt = StrataRuntime::new(std::env::temp_dir().join("hub-strata-test-begin"));
        assert!(
            rt.begin("q", &[])
                .unwrap_err()
                .contains("left from last time")
        );
        rt.lock().cleaned = true;
        assert!(
            rt.begin("q", &["other".into()])
                .unwrap_err()
                .contains("already serving other")
        );
        let run = rt.begin("q", &[]).unwrap();
        assert_eq!(run.state, RunState::Preparing);
        assert!(run.by_hub);
        assert!(rt.begin("q", &[]).unwrap_err().contains("Stop it first"));
    }

    #[test]
    fn started_list_round_trips() {
        let dir = std::env::temp_dir().join(format!("hub-strata-test-{}", now_ms()));
        let rt = StrataRuntime::new(dir.clone());
        rt.remember("launch-hub-a");
        rt.remember("launch-hub-a");
        rt.remember("launch-hub-b");
        assert_eq!(rt.read_started().len(), 2);
        rt.forget("launch-hub-a");
        assert_eq!(
            rt.read_started(),
            vec![Started {
                profile: "launch-hub-b".into()
            }]
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn stop_result_must_say_stopped() {
        assert_eq!(
            check_stop(
                r#"{"ok": true, "profile": "launch-hub-q", "state": "stopped", "recovered": true}"#
            ),
            Ok(())
        );
        assert!(check_stop(r#"{"ok": true, "state": "ready"}"#).is_err());
        assert_eq!(
            check_stop(r#"{"ok": false, "state": "stale", "error": "owner_host_lost"}"#),
            Err("owner_host_lost".into())
        );
    }

    #[test]
    fn status_stopped_counts_as_stopped() {
        assert!(status_is_stopped(
            r#"{"schema_version": 1, "ok": true, "profile": "launch-hub-x", "state": "stopped"}"#
        ));
        assert!(!status_is_stopped(r#"{"ok": true, "state": "ready"}"#));
        assert!(!status_is_stopped(
            r#"{"ok": false, "state": "stale", "error": "owner_host_lost"}"#
        ));
    }

    #[test]
    fn hub_preset_is_a_safe_value() {
        let p = hub_preset("qwen4-35b-a3b-ud-iq4_xs");
        assert_eq!(p, "hub-qwen4-35b-a3b-ud-iq4_xs");
        assert!(safe_value(&p));
        assert!(!safe_value("-x"));
        assert!(!safe_value("a b"));
        assert!(!safe_value("a&b"));
    }

    #[test]
    fn other_hub_run_ids_skips_kept_external_and_busy() {
        let rt = StrataRuntime::new(std::env::temp_dir().join("hub-strata-test-other-hub"));
        let make_run = |id: &str, state: RunState, by_hub: bool| HubRun {
            run: StrataRun {
                id: id.into(),
                state,
                started_ms: 0,
                by_hub,
                error: None,
            },
            profile: format!("launch-hub-{id}"),
            instance: None,
            job: None,
            launched: state == RunState::Ready,
            cancel: Arc::default(),
        };
        {
            let mut inner = rt.lock();
            inner
                .runs
                .insert("a".into(), make_run("a", RunState::Ready, true));
            inner
                .runs
                .insert("b".into(), make_run("b", RunState::Preparing, true));
            inner
                .runs
                .insert("c".into(), make_run("c", RunState::Stopped, true));
            inner
                .runs
                .insert("ext".into(), make_run("ext", RunState::Ready, false));
        }
        let mut ids = rt.other_hub_run_ids(Some("a"));
        ids.sort();
        assert_eq!(ids, vec!["b"]);

        let mut all = rt.other_hub_run_ids(None);
        all.sort();
        assert_eq!(all, vec!["a", "b"]);

        rt.lock().busy = 1;
        assert!(rt.other_hub_run_ids(None).is_empty());
    }

    #[test]
    fn wait_until_others_stopped_wakes_on_state_change() {
        let rt = std::sync::Arc::new(StrataRuntime::new(
            std::env::temp_dir().join("hub-strata-test-wait-stop"),
        ));
        rt.lock().runs.insert(
            "a".into(),
            HubRun {
                run: StrataRun {
                    id: "a".into(),
                    state: RunState::Stopping,
                    started_ms: 0,
                    by_hub: true,
                    error: None,
                },
                profile: "launch-hub-a".into(),
                instance: None,
                job: None,
                cancel: Arc::default(),
                launched: true,
            },
        );
        let rt2 = rt.clone();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            rt2.lock().runs.remove("a");
            rt2.state_changed.notify_all();
        });
        assert!(rt.wait_until_others_stopped(None, Duration::from_secs(2)));
        releaser.join().unwrap();
    }

    #[test]
    fn a_waiting_subagent_never_swaps_another_model_out() {
        let run = |id: &str, state| StrataRun {
            id: id.into(),
            state,
            started_ms: 0,
            by_hub: true,
            error: None,
        };
        let served = ["b".to_string()];
        assert_eq!(next_step("a", &[], &[]), Ok(Step::Load));
        assert_eq!(next_step("b", &[], &served), Ok(Step::Ready));
        assert_eq!(
            next_step("a", &[run("a", RunState::Starting)], &[]),
            Ok(Step::Wait)
        );
        assert_eq!(
            next_step("a", &[run("a", RunState::Failed)], &[]),
            Ok(Step::Load)
        );
        assert!(next_step("a", &[run("b", RunState::Preparing)], &[]).is_err());
        assert!(next_step("a", &[], &served).is_err());
    }

    #[test]
    fn saved_loads_are_kept_per_model() {
        let dir = std::env::temp_dir().join(format!("hub-saved-loads-{}", std::process::id()));
        let rt = StrataRuntime::new(dir.clone());
        assert!(rt.saved_loads().is_empty());
        let saved = SavedLoad {
            auto: true,
            options: opts(),
        };
        rt.save_load(saved.clone()).unwrap();
        assert_eq!(rt.saved_loads().get(&saved.options.id), Some(&saved));
        let _ = std::fs::remove_dir_all(dir);
    }
}
