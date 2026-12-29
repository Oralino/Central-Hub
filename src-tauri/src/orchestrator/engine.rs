//! Job lifecycle engine, worker dispatch, cancellation, and managed Tauri state (T-013).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::blocked::{
    BlockBook, Changes, finish_refusal, has_live_work, not_finished_error, running_refusal,
    unmerged_refusal,
};
use super::driver::{OrchestratorContext, OrchestratorLauncher, run_orchestrator_driver};
use super::history::JobHistory;
use super::mcp::WorkerMcpGuard;
use super::model::{
    AgentState, AgentStatus, BlockKind, Delivery, Job, JobEvent, JobStatus, PrStatus,
    StartJobRequest, Task, TaskStatus, WorkerSpec, now_secs,
};
use super::review::{
    CommandQaRunner, GateStep, LauncherReviewer, QaRunner, ReviewControl, Reviewer,
    SKIPPED_SEND_BACK, finish_blocker, initial_state, is_gate_refusal, review_gate,
};
use super::routing::{RouteRequest, RoutingConfig, resolve_route};
use super::tools::{AssignTaskInput, FinishJobInput, MergeTaskInput, ReviewResultInput};
use crate::chats::claude::shorten;
use crate::chats::handoff::redact_secrets;
use crate::extensions::roots::Roots;
use crate::harness::cancel::CancelToken;
use crate::providers::mock::MockProvider;
use crate::providers::{PermissionMode, Provider, ProviderEvent, RunningTask, TaskRequest, Usage};
use crate::store::RoleKind;
use crate::usage::{LimitStatus, MeterDelta, RunMeter, pricing};
use crate::workspace::{DEFAULT_MAX_DIFF_BYTES, JobWorkspace, KeptWork, MergeOutcome};

/// Event callback used to stream `JobEvent`s to the Tauri frontend or test collectors.
pub type EventSink = Arc<dyn Fn(JobEvent) + Send + Sync>;

/// Called with the job's snapshot and its new status each time a `JobUpdated` event is sent,
/// so the notification layer can tell the owner (T-090). Installed by lib.rs; none in tests
/// by default.
pub type StatusHook = Arc<dyn Fn(&Job, JobStatus) + Send + Sync>;

/// Context provided when dispatching one worker run inside an isolated worktree.
#[derive(Clone)]
pub struct WorkerContext {
    pub job_id: String,
    pub task_id: String,
    pub agent_id: String,
    pub role: String,
    pub provider: String,
    pub model: String,
    /// Thinking level from the roster (`low`..`max`), if any.
    pub effort: Option<String>,
    /// Roster harness (`claudeCode`, `hubToolLoop`, `agyCli`), if any.
    pub harness: Option<String>,
    pub prompt: String,
    pub worktree_path: PathBuf,
    /// Temporary per-worker MCP config file created via `worker_mcp_config`, if any.
    pub mcp_config_path: Option<PathBuf>,
    /// Per-worker cancellation token linked to the parent job's cancellation token.
    pub cancel: CancelToken,
    /// What the job has spent through API keys when this worker starts, so a Claude Code
    /// worker gets only the rest of the cost limit as its own budget (T-073).
    pub job_api_cost_usd: f64,
    /// One-shot full access for this run only ("Allow and retry" on a permission block). The
    /// saved worker setting is never changed by it. False for every other run.
    pub full_access: bool,
    /// Reviewer and QA workers never get write access, whatever the saved permission or the
    /// one-shot full access says. Each launcher removes its edit tools or sandboxes writes.
    pub read_only: bool,
    /// Set (to the limit in minutes) by the launcher's max-runtime watchdog just before it
    /// cancels `cancel`, so the engine can tell that stop from the owner's cancel. Zero while
    /// the limit has not been reached.
    pub runtime_limit_hit: Arc<AtomicU64>,
}

/// Launches one worker run and returns its streaming `RunningTask`.
pub trait WorkerLauncher: Send + Sync {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String>;
}

/// Adapts any `crate::providers::Provider` into a `WorkerLauncher`.
pub struct ProviderLauncher {
    provider: Arc<dyn Provider>,
}

impl ProviderLauncher {
    pub fn new(provider: Arc<dyn Provider>) -> Self {
        Self { provider }
    }
}

impl WorkerLauncher for ProviderLauncher {
    fn launch(&self, ctx: WorkerContext) -> Result<RunningTask, String> {
        let task = self.provider.start(TaskRequest {
            prompt: ctx.prompt,
            model: ctx.model,
            history: Vec::new(),
        });
        Ok(task)
    }
}

/// Registry of provider launchers keyed by normalized provider name.
pub struct ProviderRegistry {
    launchers: HashMap<String, Arc<dyn WorkerLauncher>>,
}

impl Default for ProviderRegistry {
    fn default() -> Self {
        let mut reg = Self {
            launchers: HashMap::new(),
        };
        reg.register_provider("mock", Arc::new(MockProvider::default()));
        reg
    }
}

impl ProviderRegistry {
    pub fn register_provider(&mut self, name: impl Into<String>, provider: Arc<dyn Provider>) {
        let key = normalize_provider_key(&name.into());
        self.launchers
            .insert(key, Arc::new(ProviderLauncher::new(provider)));
    }

    pub fn register_launcher(
        &mut self,
        name: impl Into<String>,
        launcher: Arc<dyn WorkerLauncher>,
    ) {
        let key = normalize_provider_key(&name.into());
        self.launchers.insert(key, launcher);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn WorkerLauncher>> {
        let key = normalize_provider_key(name);
        self.launchers.get(&key).cloned()
    }
}

fn normalize_provider_key(raw: &str) -> String {
    raw.trim().to_ascii_lowercase()
}

struct ActiveWorker {
    task_id: String,
    cancel: CancelToken,
}

pub(super) struct JobHandle {
    pub(super) job: Mutex<Job>,
    pub(super) specs: HashMap<String, WorkerSpec>,
    pub(super) workspace: Mutex<Option<JobWorkspace>>,
    runtime_dir: PathBuf,
    active_agents: Mutex<HashMap<String, ActiveWorker>>,
    /// The process group of each running worker that runs as a process, by task id (T-094):
    /// what `take_over` holds. Filled after launch, removed when the worker's collector ends.
    /// Locked after `job`, never the other way round.
    task_procs: Mutex<HashMap<String, Arc<crate::providers::process::Job>>>,
    active_count: Mutex<usize>,
    active_cv: Condvar,
    pub(super) job_cancel: CancelToken,
    next_task: AtomicU64,
    /// Set once a usage limit has stopped this job, so the stop runs only once.
    limit_tripped: std::sync::atomic::AtomicBool,
    /// Set once the 80% warning was sent for this job.
    limit_warned: std::sync::atomic::AtomicBool,
    /// Why `stop_job` is cancelling the job ("Cancelled by user", "Stopped: cost limit ..."),
    /// set before the cancel so the workers it ends record it on their tasks.
    stop_reason: Mutex<Option<String>>,
    sink: EventSink,
    history: Arc<JobHistory>,
    /// Held while a snapshot is taken and written, so saves land in order (T-043).
    save_lock: Mutex<()>,
    /// Held while the job's state is read and reported, so reports land in order (T-171).
    /// Locked before `job`, never while it is held.
    report_lock: Mutex<()>,
    /// What the job needs from the owner and where it goes back to (T-090). Locked only while
    /// `job` is held.
    block: Mutex<BlockBook>,
    /// The running review round's cancel token and why it was cancelled (T-092).
    pub(super) review_ctl: Mutex<ReviewControl>,
    status_hook: Option<StatusHook>,
}

/// Told to the lead when it wants to merge, or calls stuck, a task that waits for review or QA:
/// only the owner moves that on.
const OWNER_ONLY_GATE: &str = "Only the owner can do this in Central, and the owner has been asked. The task is not stuck and its files are safe: do not call report_blocked or retry it. Stop now, unless other tasks are left to assign.";

/// The reason `cancel_job` gives `stop_job`; it is the plain owner cancel.
const OWNER_CANCEL: &str = "Cancelled by user";

impl JobHandle {
    /// What a cancelled task's summary says: the usage limit that stopped the job, or that the
    /// owner cancelled it.
    fn cancel_summary(&self) -> String {
        self.stop_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .unwrap_or_else(|| "Cancelled by the owner".into())
    }

    /// Sends one event to the UI and saves the job when it changed. Called everywhere with no
    /// job lock held. A `JobUpdated` goes through `report_job` instead of being sent as given.
    pub(super) fn emit(&self, event: JobEvent) {
        if matches!(event, JobEvent::JobUpdated { .. }) {
            return self.report_job();
        }
        let changed = matches!(
            event,
            JobEvent::TaskUpdated { .. }
                | JobEvent::AgentUpdated { .. }
                | JobEvent::ReviewUpdated { .. }
        );
        (self.sink)(event);
        if changed {
            self.save();
        }
    }

    /// Tells the UI and the status hook (notifications) the job's state as it is now, one report
    /// at a time (T-171). Events are sent after the job lock is released, so one thread's could
    /// land after a newer change of another and bring back a prompt the owner had already dealt
    /// with. Two quick changes may be reported as one. Called by `emit`; the sink and the hook must
    /// not send job events themselves.
    fn report_job(&self) {
        let _turn = self.report_lock.lock().unwrap_or_else(|e| e.into_inner());
        let now = self.job.lock().unwrap_or_else(|e| e.into_inner()).clone();
        (self.sink)(job_updated(&now));
        self.save();
        if let Some(hook) = &self.status_hook {
            hook(&now, now.status);
        }
    }

    /// Runs one change of the job's blocked state under the job lock, then sends what
    /// changed: the task, then the job.
    fn change_block(
        &self,
        change: impl FnOnce(&mut Job, &mut BlockBook, u64) -> Result<Changes, String>,
    ) -> Result<(), String> {
        let (job_id, changes, job_event) = {
            let mut job = self.job.lock().unwrap_or_else(|e| e.into_inner());
            let mut book = self.block.lock().unwrap_or_else(|e| e.into_inner());
            let now = now_secs();
            let mut changes = change(&mut job, &mut book, now)?;
            // Whatever changed, the review and QA gate may now need (or no longer need) the owner.
            changes.job |= book.sync_gate(&mut job, now);
            let event = changes.job.then(|| job_updated(&job));
            (job.id.clone(), changes, event)
        };
        if let Some(task) = changes.task {
            self.emit(JobEvent::TaskUpdated { job_id, task });
        }
        if let Some(event) = job_event {
            self.emit(event);
        }
        Ok(())
    }

    /// After a task's status was set directly: drops a stale block and re-evaluates the job.
    /// Returns the `JobUpdated` event to send once the job lock is released, if it changed.
    fn settle_job(&self, job: &mut Job) -> Option<JobEvent> {
        let mut book = self.block.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_secs();
        let settled = book.settle(job, now);
        (book.sync_gate(job, now) || settled).then(|| job_updated(job))
    }

    /// Re-evaluates the review and QA gate of `job` (call it with the job locked after any
    /// change that can matter): sets or lifts the job's `ReviewPending` / `QaPending` block.
    /// Returns the `JobUpdated` event to send once the lock is released, if the job changed.
    pub(super) fn sync_gate(&self, job: &mut Job) -> Option<JobEvent> {
        let mut book = self.block.lock().unwrap_or_else(|e| e.into_inner());
        book.sync_gate(job, now_secs()).then(|| job_updated(job))
    }

    /// Notes whether the job's lead works. When it ends, the job may turn out to wait only for the
    /// owner's Finish (T-162). Called around the driver thread in `start_job`.
    fn set_lead_live(&self, live: bool) {
        let event = {
            let mut job = self.job.lock().unwrap_or_else(|e| e.into_inner());
            {
                let mut book = self.block.lock().unwrap_or_else(|e| e.into_inner());
                book.lead_live = live;
            }
            self.sync_gate(&mut job)
        };
        if let Some(event) = event {
            self.emit(event);
        }
    }

    /// After a worker run's task was marked `Review` or `Failed`: blocks it as `Permission`
    /// when `block` holds a reason (the previous status is kept, so Dismiss puts it back), and
    /// re-evaluates the job. Returns the `JobUpdated` event to send once the lock is released.
    fn settle_after_run(
        &self,
        job: &mut Job,
        task_id: &str,
        block: Option<&str>,
    ) -> Option<JobEvent> {
        let mut book = self.block.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_secs();
        let blocked = match block {
            Some(reason) => book
                .set_after_run(job, task_id, BlockKind::Permission, reason, now)
                .map(|c| c.job)
                .unwrap_or(false),
            None => false,
        };
        let settled = book.settle(job, now);
        // The worker is done: a task that waits in Review with the gate open needs the owner.
        let gate = book.sync_gate(job, now);
        (settled || blocked || gate).then(|| job_updated(job))
    }

    /// Writes the job's current snapshot to the job history. Never fails the job.
    fn save(&self) {
        let _order = self.save_lock.lock().unwrap_or_else(|e| e.into_inner());
        let snapshot = self.job.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Err(e) = self.history.save(&snapshot) {
            eprintln!("[jobs] couldn't save job {}: {e}", snapshot.id);
        }
    }

    pub(super) fn inc_active(&self) {
        let mut count = self.active_count.lock().unwrap_or_else(|e| e.into_inner());
        *count += 1;
    }

    pub(super) fn dec_active(&self) {
        let mut count = self.active_count.lock().unwrap_or_else(|e| e.into_inner());
        *count = count.saturating_sub(1);
        self.active_cv.notify_all();
    }

    fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut count = self.active_count.lock().unwrap_or_else(|e| e.into_inner());
        while *count > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let (guard, res) = self
                .active_cv
                .wait_timeout(count, left)
                .unwrap_or_else(|e| e.into_inner());
            count = guard;
            if res.timed_out() && *count > 0 {
                return false;
            }
        }
        true
    }
}

struct OrchestratorInner {
    roots: Roots,
    data_dir: PathBuf,
    worktrees_root: PathBuf,
    jobs: Mutex<HashMap<String, Arc<JobHandle>>>,
    order: Mutex<Vec<String>>,
    history: Arc<JobHistory>,
    /// Jobs from earlier sessions, newest first, read from the history at startup (T-043).
    saved: Mutex<Vec<Job>>,

    providers: Mutex<ProviderRegistry>,
    orchestrator_launcher: Mutex<Option<Arc<dyn OrchestratorLauncher>>>,
    next_job: AtomicU64,
    usage_hook: Mutex<Option<UsageHook>>,
    status_hook: Mutex<Option<StatusHook>>,
    /// Runs reviews and QA (T-092); fakes in tests.
    reviewer: Mutex<Arc<dyn Reviewer>>,
    qa_runner: Mutex<Arc<dyn QaRunner>>,
    /// Replaces the jobs' review time limit; set by tests only.
    review_timeout_override: Mutex<Option<Duration>>,
    /// The owner's routing rules, read live at each `assign_task` (T-093). None in tests by
    /// default, which means no rules.
    routing_source: Mutex<Option<RoutingSource>>,
    /// The saved worker permission mode, read when a worker run ends. None in tests by
    /// default, which means the mode is unknown and no permission block is made.
    permission_source: Mutex<Option<PermissionSource>>,
}

/// Returns the owner's current routing rules; installed by lib.rs from the settings.
pub type RoutingSource = Arc<dyn Fn() -> RoutingConfig + Send + Sync>;

/// Returns the saved build-job worker permission mode; installed by lib.rs from the settings.
pub type PermissionSource = Arc<dyn Fn() -> PermissionMode + Send + Sync>;

/// The `JobUpdated` event for the job's current state.
pub(super) fn job_updated(job: &Job) -> JobEvent {
    JobEvent::JobUpdated {
        job_id: job.id.clone(),
        status: job.status,
        job_branch: job.job_branch.clone(),
        summary: job.summary.clone(),
        error: job.error.clone(),
        blocked: job.blocked.clone(),
    }
}

/// One step of a worker's or the orchestrator's usage, handed to the `UsageHook`.
pub struct WorkerUsage<'a> {
    pub job_id: &'a str,
    pub agent_id: &'a str,
    pub delta: &'a MeterDelta,
    /// The job's live API cost after this step, every running worker's estimate included,
    /// so parallel workers are checked against the cap together.
    pub job_api_cost_usd: f64,
}

/// Records worker usage and reports where the job stands against its limits: `Exceeded`
/// stops the job, `NearLimit` (80%) is shown once as a warning. Installed by lib.rs with
/// `set_usage_hook`; none in tests by default.
pub type UsageHook = Arc<dyn Fn(&WorkerUsage<'_>) -> LimitStatus + Send + Sync>;

/// Managed application state holding all jobs, worktree root, extension roots, and providers.
/// Cloning is cheap (`Arc`-backed) so Tauri can manage `OrchestratorState` directly.
#[derive(Clone)]
pub struct OrchestratorState {
    inner: Arc<OrchestratorInner>,
}

impl OrchestratorState {
    /// Creates an `OrchestratorState` storing hub-managed worktrees under `<data_dir>/worktrees`.
    pub fn new(roots: Roots, data_dir: PathBuf) -> Self {
        let worktrees_root = data_dir.join("worktrees");
        Self::with_worktrees_root(roots, data_dir, worktrees_root)
    }

    /// Creates an `OrchestratorState` with an explicit worktrees directory (handy for tests).
    pub fn with_worktrees_root(roots: Roots, data_dir: PathBuf, worktrees_root: PathBuf) -> Self {
        let history = Arc::new(JobHistory::new(data_dir.join("jobs")));
        let loaded = history.load();
        for warning in &loaded.warnings {
            eprintln!("[jobs] {warning}");
        }
        Self {
            inner: Arc::new(OrchestratorInner {
                roots,
                data_dir,
                worktrees_root,
                jobs: Mutex::new(HashMap::new()),
                order: Mutex::new(Vec::new()),
                history,
                saved: Mutex::new(loaded.jobs),
                providers: Mutex::new(ProviderRegistry::default()),
                orchestrator_launcher: Mutex::new(None),
                next_job: AtomicU64::new(1),
                usage_hook: Mutex::new(None),
                status_hook: Mutex::new(None),
                reviewer: Mutex::new(Arc::new(LauncherReviewer)),
                review_timeout_override: Mutex::new(None),
                qa_runner: Mutex::new(Arc::new(CommandQaRunner)),
                routing_source: Mutex::new(None),
                permission_source: Mutex::new(None),
            }),
        }
    }

    /// Installs where the worker permission mode comes from (lib.rs setup; tests).
    pub fn set_permission_source(&self, source: PermissionSource) {
        *self
            .inner
            .permission_source
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(source);
    }

    /// The worker permission mode in force right now; `None` when no source is installed.
    /// Called without any job lock held.
    fn permission_mode(&self) -> Option<PermissionMode> {
        let source = self
            .inner
            .permission_source
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        source.map(|s| s())
    }

    /// Installs where the routing rules come from (lib.rs setup; tests).
    pub fn set_routing_source(&self, source: RoutingSource) {
        *self
            .inner
            .routing_source
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(source);
    }

    /// The rules in force right now. Called without any job lock held.
    pub(super) fn routing_config(&self) -> RoutingConfig {
        let source = self
            .inner
            .routing_source
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        source.map(|s| s()).unwrap_or_default()
    }

    /// Replaces the reviewer (tests).
    pub fn set_reviewer(&self, reviewer: Arc<dyn Reviewer>) {
        *self
            .inner
            .reviewer
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = reviewer;
    }

    /// Replaces the review time limit of every job, so a test can use milliseconds (tests).
    #[cfg(test)]
    pub(crate) fn set_review_timeout_override(&self, limit: Option<Duration>) {
        *self
            .inner
            .review_timeout_override
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = limit;
    }

    pub(super) fn review_timeout_override(&self) -> Option<Duration> {
        *self
            .inner
            .review_timeout_override
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Replaces the QA runner (tests).
    pub fn set_qa_runner(&self, runner: Arc<dyn QaRunner>) {
        *self
            .inner
            .qa_runner
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = runner;
    }

    pub(super) fn reviewer(&self) -> Arc<dyn Reviewer> {
        self.inner
            .reviewer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(super) fn qa_runner(&self) -> Arc<dyn QaRunner> {
        self.inner
            .qa_runner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Installs the hook told about every job status event (lib.rs setup, T-090).
    pub fn set_status_hook(&self, hook: StatusHook) {
        *self
            .inner
            .status_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(hook);
    }

    pub fn set_orchestrator_launcher(&self, launcher: Arc<dyn OrchestratorLauncher>) {
        *self
            .inner
            .orchestrator_launcher
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(launcher);
    }

    pub fn register_provider(&self, name: impl Into<String>, provider: Arc<dyn Provider>) {
        self.inner
            .providers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register_provider(name, provider);
    }

    pub fn register_launcher(&self, name: impl Into<String>, launcher: Arc<dyn WorkerLauncher>) {
        self.inner
            .providers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .register_launcher(name, launcher);
    }

    /// Installs the hook that records usage and enforces limits (lib.rs setup).
    pub fn set_usage_hook(&self, hook: UsageHook) {
        *self
            .inner
            .usage_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(hook);
    }

    fn shares_path(&self) -> PathBuf {
        self.inner.data_dir.join("extensions.json")
    }

    pub(super) fn get_handle(&self, job_id: &str) -> Result<Arc<JobHandle>, String> {
        self.inner
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(job_id)
            .cloned()
            .ok_or_else(|| format!("job '{job_id}' not found"))
    }

    pub(super) fn lookup_launcher(
        &self,
        provider: &str,
    ) -> Result<Arc<dyn WorkerLauncher>, String> {
        self.inner
            .providers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(provider)
            .ok_or_else(|| format!("provider '{provider}' is not registered"))
    }

    /// Starts a new build job: creates the isolated `hub/job-<id>` branch/workspace and
    /// optionally runs the built-in orchestrator driver loop when `auto_run` is not `false`.
    pub fn create_job(&self, request: StartJobRequest, sink: EventSink) -> Result<Job, String> {
        let goal = request.goal.trim().to_string();
        if goal.is_empty() {
            return Err("job goal cannot be empty".into());
        }
        let repo_path = PathBuf::from(request.repo_path.trim());
        if !repo_path.is_dir() {
            return Err(format!(
                "target repository folder does not exist: {}",
                repo_path.display()
            ));
        }

        let workers = if request.workers.is_empty() {
            vec![WorkerSpec {
                id: "worker-1".into(),
                role: "Builder".into(),
                provider: request
                    .orchestrator_provider
                    .clone()
                    .unwrap_or_else(|| "mock".into()),
                model: request
                    .orchestrator_model
                    .clone()
                    .unwrap_or_else(|| "mock-1".into()),
                effort: None,
                harness: None,
                tool: None,
                role_kind: None,
            }]
        } else {
            request.workers.clone()
        };

        // Validate worker specs and confirm every referenced provider is registered.
        let mut specs = HashMap::new();
        for w in &workers {
            if w.id.trim().is_empty() || w.role.trim().is_empty() {
                return Err("each worker must have a non-empty id and role".into());
            }
            if specs.contains_key(&w.id) {
                return Err(format!("duplicate worker id '{}'", w.id));
            }
            let _ = self.lookup_launcher(&w.provider)?;
            specs.insert(w.id.clone(), w.clone());
        }

        let custom_provider = request
            .orchestrator_provider
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("mock"))
            .map(str::to_string);
        let req_orch_model = request
            .orchestrator_model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .map(str::to_string);
        if request.auto_run.unwrap_or(true) && custom_provider.is_some() && req_orch_model.is_none()
        {
            return Err("orchestratorModel is required when orchestratorProvider is set.".into());
        }

        let seq = self.inner.next_job.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("{}-{seq}", now_secs());
        let workspace = JobWorkspace::create(&repo_path, &self.inner.worktrees_root, &job_id)
            .map_err(|e| e.to_string())?;
        let job_branch = workspace.job_branch().to_string();
        let runtime_dir = self.inner.worktrees_root.join("runtime").join(&job_id);

        let now = now_secs();
        let title = request
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| shorten(&goal, 64));
        let orchestrator_model = req_orch_model.unwrap_or_else(|| "mock-orchestrator".into());

        let agents: Vec<AgentState> = workers
            .iter()
            .map(|w| AgentState {
                id: w.id.clone(),
                role: w.role.clone(),
                provider: w.provider.clone(),
                model: w.model.clone(),
                status: AgentStatus::Idle,
                current_task_id: None,
                usage: Usage::default(),
                api_cost_usd: 0.0,
            })
            .collect();

        let mut job = Job {
            id: job_id.clone(),
            title,
            goal: goal.clone(),
            repo_path: workspace.repo_root().to_string_lossy().into_owned(),
            job_branch: job_branch.clone(),
            status: JobStatus::Running,
            roster_name: request.roster_name,
            orchestrator_model,
            tasks: Vec::new(),
            agents,
            total_usage: Usage::default(),
            api_cost_usd: 0.0,
            summary: None,
            error: None,
            chat_id: request.chat_id,
            blocked: None,
            pr: None,
            ci: None,
            review: None,
            created_at: now,
            updated_at: now,
        };
        initial_state(request.review, request.qa, &mut job, &specs);

        let handle = Arc::new(JobHandle {
            job: Mutex::new(job.clone()),
            specs,
            workspace: Mutex::new(Some(workspace)),
            runtime_dir,
            active_agents: Mutex::new(HashMap::new()),
            task_procs: Mutex::new(HashMap::new()),
            active_count: Mutex::new(0),
            active_cv: Condvar::new(),
            job_cancel: CancelToken::new(),
            next_task: AtomicU64::new(1),
            limit_tripped: std::sync::atomic::AtomicBool::new(false),
            limit_warned: std::sync::atomic::AtomicBool::new(false),
            stop_reason: Mutex::new(None),
            sink,
            history: Arc::clone(&self.inner.history),
            save_lock: Mutex::new(()),
            report_lock: Mutex::new(()),
            block: Mutex::new(BlockBook::default()),
            review_ctl: Mutex::new(ReviewControl::default()),
            status_hook: self
                .inner
                .status_hook
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone(),
        });
        {
            let weak_handle = Arc::downgrade(&handle);
            handle.job_cancel.register(Box::new(move || {
                if let Some(h) = weak_handle.upgrade() {
                    let _guard = h.active_count.lock().unwrap_or_else(|e| e.into_inner());
                    h.active_cv.notify_all();
                }
            }));
        }

        self.inner
            .jobs
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(job_id.clone(), Arc::clone(&handle));
        self.inner
            .order
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(job_id.clone());

        handle.emit(JobEvent::JobUpdated {
            job_id: job_id.clone(),
            status: JobStatus::Running,
            job_branch,
            summary: None,
            error: None,
            blocked: None,
        });

        if request.auto_run.unwrap_or(true) {
            let custom_provider = request
                .orchestrator_provider
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("mock"))
                .map(str::to_string);
            let orch_launcher = self
                .inner
                .orchestrator_launcher
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();

            let engine = self.clone();
            let driver_job_id = job_id.clone();
            let driver_workers: Vec<WorkerSpec> = workers;
            let driver_cancel = handle.job_cancel.child();
            handle.inc_active();
            let driver_handle = Arc::clone(&handle);
            let lead_handle = Arc::clone(&handle);
            handle.set_lead_live(true);

            if let (Some(orch_provider), Some(launcher)) = (custom_provider, orch_launcher) {
                let orch_model = job.orchestrator_model.clone();
                let orch_effort = request
                    .orchestrator_effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|e| !e.is_empty())
                    .map(str::to_string);
                let repo_root = PathBuf::from(&job.repo_path);
                let branch = job.job_branch.clone();
                let rt_dir = handle.runtime_dir.clone();
                thread::spawn(move || {
                    let ctx = OrchestratorContext {
                        job_id: driver_job_id,
                        provider: orch_provider,
                        model: orch_model,
                        effort: orch_effort,
                        goal,
                        repo_path: repo_root,
                        job_branch: branch,
                        workers: driver_workers,
                        runtime_dir: rt_dir,
                        cancel: driver_cancel,
                    };
                    let job_id = ctx.job_id.clone();
                    let _active = ActiveGuard(driver_handle);
                    let ran = crate::guard::caught("a build job's orchestrator", || {
                        run_orchestrator_driver(&engine, launcher.as_ref(), ctx);
                    });
                    if ran.is_none() {
                        end_crashed_driver(&engine, &job_id);
                    }
                    lead_handle.set_lead_live(false);
                });
            } else {
                thread::spawn(move || {
                    let _active = ActiveGuard(driver_handle);
                    let ran = crate::guard::caught("a build job's built-in driver", || {
                        run_default_driver(
                            &engine,
                            &driver_job_id,
                            &goal,
                            &driver_workers,
                            &driver_cancel,
                        );
                    });
                    if ran.is_none() {
                        end_crashed_driver(&engine, &driver_job_id);
                    }
                    lead_handle.set_lead_live(false);
                });
            }
        }

        Ok(job)
    }

    pub fn get_job(&self, job_id: &str) -> Result<Job, String> {
        match self.get_handle(job_id) {
            Ok(handle) => Ok(handle.job.lock().unwrap_or_else(|e| e.into_inner()).clone()),
            Err(not_live) => self
                .inner
                .saved
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .find(|j| j.id == job_id)
                .cloned()
                .ok_or(not_live),
        }
    }

    pub fn list_jobs(&self) -> Vec<Job> {
        let ids: Vec<String> = self
            .inner
            .order
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .rev()
            .cloned()
            .collect();
        let mut jobs: Vec<Job> = {
            let map = self.inner.jobs.lock().unwrap_or_else(|e| e.into_inner());
            ids.iter()
                .filter_map(|id| map.get(id))
                .map(|h| h.job.lock().unwrap_or_else(|e| e.into_inner()).clone())
                .collect()
        };
        // Then this PC's earlier jobs, already newest first.
        jobs.extend(
            self.inner
                .saved
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned(),
        );
        jobs
    }

    /// Number of build jobs currently `Running` or `Blocked` (a blocked job's workers are
    /// still alive). Used by `updater::get_active_work_counts` to warn before restarting for
    /// an update (T-054).
    pub fn active_job_count(&self) -> usize {
        let map = self.inner.jobs.lock().unwrap_or_else(|e| e.into_inner());
        map.values()
            .filter(|h| {
                matches!(
                    h.job.lock().unwrap_or_else(|e| e.into_inner()).status,
                    JobStatus::Running | JobStatus::Blocked
                )
            })
            .count()
    }

    /// Marks a task (or the job itself, with `task_id: None`) as waiting for the owner.
    /// The job is blocked too, with the oldest reason of everything it waits for. Setting
    /// the same block again changes nothing; a finished job or task is never blocked.
    /// Used by the approval broker, `report_blocked` and the review-round cap.
    pub fn set_blocked(
        &self,
        job_id: &str,
        task_id: Option<&str>,
        kind: BlockKind,
        reason: &str,
    ) -> Result<(), String> {
        self.get_handle(job_id)?
            .change_block(|job, book, now| book.set(job, task_id, kind, reason, now))
    }

    /// Lifts the block set by `set_blocked` and puts the task and job back to where they were
    /// (a job that was pending or running goes back to running). Does nothing when nothing is
    /// blocked or the job is not live.
    pub fn clear_blocked(&self, job_id: &str, task_id: Option<&str>) -> Result<(), String> {
        let Ok(handle) = self.get_handle(job_id) else {
            return Ok(());
        };
        handle.change_block(|job, book, now| Ok(book.clear(job, task_id, now)))
    }

    /// The task the owner may act on: it exists, is `Blocked`, and its block is not an approval
    /// (those are answered through the approval broker). Returns the live job handle and the
    /// task. A job from an earlier session has no agents, so it can only be cancelled.
    fn owner_blocked_task(
        &self,
        job_id: &str,
        task_id: &str,
    ) -> Result<(Arc<JobHandle>, Task), String> {
        let Ok(handle) = self.get_handle(job_id) else {
            return Err(match self.get_job(job_id) {
                Ok(_) => "This job is from an earlier session and has no running agents. Cancel it instead.".into(),
                Err(e) => e,
            });
        };
        let task = {
            let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            if job.status.is_terminal() {
                return Err(format!("This job is already {:?}.", job.status));
            }
            job.tasks
                .iter()
                .find(|t| t.id == task_id)
                .cloned()
                .ok_or_else(|| format!("Task '{task_id}' was not found."))?
        };
        match task.blocked.as_ref() {
            Some(b) if task.status == TaskStatus::Blocked => {
                if b.kind == BlockKind::Approval {
                    return Err(
                        "This task waits for an approval. Answer it in Needs you instead.".into(),
                    );
                }
            }
            _ => return Err("This task is not blocked.".into()),
        }
        Ok((handle, task))
    }

    /// Owner action: runs a blocked task again with the current settings. A fresh task (new id
    /// and worktree) with the same title, description and agent takes its place; the old one
    /// ends as `Failed` ("Retried as <id>") and its block is lifted. `allow_full_access` runs
    /// the new worker with full access for this one run (valid only for a permission block); it
    /// never changes the saved setting. When the new task cannot be assigned the block stays
    /// and the error is returned. Reached only from the Tauri command, never from a hub tool.
    pub fn retry_blocked_task(
        &self,
        job_id: &str,
        task_id: &str,
        allow_full_access: bool,
    ) -> Result<Task, String> {
        let (handle, old) = self.owner_blocked_task(job_id, task_id)?;
        let kind = old.blocked.as_ref().map(|b| b.kind);
        if allow_full_access && kind != Some(BlockKind::Permission) {
            return Err(
                "Full access can only be allowed for a task blocked on a permission refusal."
                    .into(),
            );
        }
        // A second worker would run next to the live one and the old one would be marked
        // "Retried" while it still works: the owner cancels the task first.
        let live = handle
            .active_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .any(|w| w.task_id == task_id);
        if live {
            return Err(
                "This task's worker is still running. Use Cancel task first, then retry it.".into(),
            );
        }
        let input = AssignTaskInput {
            title: old.title.clone(),
            description: old.description.clone(),
            agent_id: Some(old.assignee_id.clone()),
            ..AssignTaskInput::default()
        };
        // The same agent, whatever the routing rules say.
        let new_task = self.assign_task_inner(job_id, input, false, allow_full_access)?;
        let note = format!("Retried as {}", new_task.id);
        handle.change_block(|job, book, now| {
            let mut changes = book.clear(job, Some(task_id), now);
            if let Some(t) = job.tasks.iter_mut().find(|t| t.id == task_id)
                && t.status != TaskStatus::Done
            {
                t.status = TaskStatus::Failed;
                t.summary = Some(note.clone());
                t.held = false;
                t.takeoverable = false;
                t.updated_at = now;
                t.end_run(now);
                changes.task = Some(t.clone());
            }
            changes.job |= book.settle(job, now);
            Ok(changes)
        })?;
        Ok(new_task)
    }

    /// Owner action: lifts the block on a task without running it again; the task goes back to
    /// the status it had (Review for a permission block). Refuses approval blocks. Reached
    /// only from the Tauri command, never from a hub tool.
    pub fn dismiss_blocked_task(&self, job_id: &str, task_id: &str) -> Result<Task, String> {
        let (handle, _) = self.owner_blocked_task(job_id, task_id)?;
        handle.change_block(|job, book, now| Ok(book.clear(job, Some(task_id), now)))?;
        let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
        job.tasks
            .iter()
            .find(|t| t.id == task_id)
            .cloned()
            .ok_or_else(|| format!("Task '{task_id}' was not found."))
    }

    /// Hub tool `report_blocked`: the orchestrator cannot get past a failure and the owner has
    /// to decide. Blocks the task (kind `Stuck`) and with it the job; the block ends when the
    /// task changes status, the job finishes or the owner cancels it.
    /// A block that already waits for the owner keeps its kind and reason, as the owner's actions
    /// follow the kind (T-163). A task that only waits for review or QA is not stuck: blocking it
    /// would hide Run and Skip (T-138).
    pub fn report_blocked(
        &self,
        job_id: &str,
        task_id: &str,
        reason: &str,
    ) -> Result<Value, String> {
        let reason = reason.trim();
        if reason.is_empty() {
            return Err("report_blocked requires a reason".into());
        }
        let handle = self.get_handle(job_id)?;
        handle.change_block(|job, book, now| {
            if let Some(task) = job.tasks.iter().find(|t| t.id == task_id) {
                if task.status == TaskStatus::Review
                    && let Err(why) = review_gate(job)
                {
                    return Err(format!("{why} {OWNER_ONLY_GATE}"));
                }
                let waits = task
                    .blocked
                    .as_ref()
                    .is_some_and(|b| matches!(b.kind, BlockKind::Permission | BlockKind::Approval));
                if waits && task.status == TaskStatus::Blocked {
                    return Ok(Changes::default());
                }
            }
            book.set(job, Some(task_id), BlockKind::Stuck, reason, now)
        })?;
        handle.emit(JobEvent::HubToolCalled {
            job_id: job_id.to_string(),
            tool: "report_blocked".into(),
            summary: format!("Blocked {task_id}: {}", shorten(reason, 100)),
        });
        let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
        let blocked = job
            .tasks
            .iter()
            .find(|t| t.id == task_id)
            .is_some_and(|t| t.status == TaskStatus::Blocked);
        Ok(json!({
            "taskId": task_id,
            "blocked": blocked,
            "note": "The owner has been told and the task is blocked. Do not retry it or work around the failure; leave it and stop, or carry on with tasks that do not depend on it.",
        }))
    }

    /// The orchestrator ended while workers may still run (nothing resumes it): blocks each
    /// running task for the owner (`Stuck`, so the job shows in Needs you) and leaves the
    /// workers alone. "Keep waiting" is the owner's dismiss. Returns whether any work was still
    /// live, in which case the caller must not finish the job.
    pub fn stall_running_tasks(&self, job_id: &str, reason: &str) -> bool {
        let Ok(handle) = self.get_handle(job_id) else {
            return false;
        };
        // A task still being set up turns `Running` in moments, and a worker that just ended
        // drops its entry a moment after its task: wait for both rather than miss them.
        let settle_by = Instant::now() + Duration::from_secs(3);
        let running = loop {
            let (queued, running): (bool, Vec<String>) = {
                let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
                (
                    job.tasks.iter().any(|t| t.status == TaskStatus::Queued),
                    job.tasks
                        .iter()
                        .filter(|t| t.status == TaskStatus::Running)
                        .map(|t| t.id.clone())
                        .collect(),
                )
            };
            let entries = !handle
                .active_agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();
            if (queued || (running.is_empty() && entries)) && Instant::now() < settle_by {
                thread::sleep(Duration::from_millis(20));
                continue;
            }
            break running;
        };
        for task_id in &running {
            let _ = self.set_blocked(job_id, Some(task_id), BlockKind::Stuck, reason);
        }
        !running.is_empty()
    }

    /// A build-job worker's approval request waits: its task and the job are blocked (T-090).
    pub fn approval_requested(
        &self,
        job_id: &str,
        task_id: &str,
        request_id: &str,
        reason: &str,
    ) -> Result<(), String> {
        self.get_handle(job_id)?.change_block(|job, book, now| {
            book.approval_requested(job, task_id, request_id, reason, now)
        })
    }

    /// A worker's approval request ended (answered, timed out or cancelled).
    pub fn approval_resolved(&self, job_id: &str, task_id: &str, request_id: &str) {
        if let Ok(handle) = self.get_handle(job_id) {
            let _ = handle.change_block(|job, book, now| {
                Ok(book.approval_resolved(job, task_id, request_id, now))
            });
        }
    }

    /// Cancels a job that was blocked when the hub closed (T-090): its agents are gone, so
    /// there is nothing to stop; the record just becomes `Cancelled` and its block is lifted.
    fn cancel_saved_blocked(&self, job_id: &str) -> Option<Job> {
        let mut saved = self.inner.saved.lock().unwrap_or_else(|e| e.into_inner());
        let job = saved.iter_mut().find(|j| j.id == job_id)?;
        if job.status != JobStatus::Blocked {
            return None;
        }
        let now = now_secs();
        for task in &mut job.tasks {
            if task.status == TaskStatus::Blocked {
                task.status = TaskStatus::Cancelled;
                task.summary = Some("Cancelled by the owner".into());
                task.blocked = None;
                task.updated_at = now;
                task.end_run(now);
            }
        }
        job.status = JobStatus::Cancelled;
        job.error = Some(OWNER_CANCEL.into());
        job.blocked = None;
        job.updated_at = now;
        if let Err(e) = self.inner.history.save(job) {
            eprintln!("[jobs] couldn't save job {}: {e}", job.id);
        }
        Some(job.clone())
    }

    /// Changes a job's pull request or CI fields (T-091) and saves the job. Works on live jobs
    /// and on jobs from earlier sessions, since a PR outlives the session that opened it.
    /// Sends no event; the caller sends `PrUpdated`.
    pub fn update_pr<R>(
        &self,
        job_id: &str,
        change: impl FnOnce(&mut Job) -> R,
    ) -> Result<(Job, R), String> {
        if let Ok(handle) = self.get_handle(job_id) {
            let (snapshot, out) = {
                let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
                let out = change(&mut job);
                job.updated_at = now_secs();
                (job.clone(), out)
            };
            handle.save();
            return Ok((snapshot, out));
        }
        let mut saved = self.inner.saved.lock().unwrap_or_else(|e| e.into_inner());
        let job = saved
            .iter_mut()
            .find(|j| j.id == job_id)
            .ok_or_else(|| format!("job '{job_id}' not found"))?;
        let out = change(job);
        job.updated_at = now_secs();
        if let Err(e) = self.inner.history.save(job) {
            eprintln!("[jobs] couldn't save job {}: {e}", job.id);
        }
        Ok((job.clone(), out))
    }

    /// Jobs whose pull request is open, so the CI poller knows what to watch (T-091).
    pub fn jobs_with_open_pr(&self) -> Vec<Job> {
        self.list_jobs()
            .into_iter()
            .filter(|j| j.pr.as_ref().is_some_and(|p| p.state == PrStatus::Open))
            .collect()
    }

    /// Gives a worker a follow-up message as a new task (T-091: CI failures, diff comments).
    /// Workers take one prompt per run and nothing can be typed into a running one, so this
    /// only works while the job is live and a worker is free. A finished job has no worktrees
    /// and takes no tasks (`assign_task` refuses it), so the message is not delivered and the
    /// reason says why; the caller shows the text to the owner instead. Known gap.
    pub fn deliver_to_worker(&self, job_id: &str, title: &str, message: &str) -> Delivery {
        let job = match self.get_job(job_id) {
            Ok(job) => job,
            Err(e) => return Delivery::NotDelivered { reason: e },
        };
        if job.status.is_terminal() || self.get_handle(job_id).is_err() {
            return Delivery::NotDelivered {
                reason: "The job has finished, so no agent is running that can take a message."
                    .into(),
            };
        }
        let input = AssignTaskInput {
            title: title.to_string(),
            description: message.to_string(),
            ..AssignTaskInput::default()
        };
        // A message for "the" writer is not the orchestrator's delegation: no rules.
        match self.assign_task_with(job_id, input, false) {
            Ok(task) => Delivery::Assigned { task_id: task.id },
            Err(reason) => Delivery::NotDelivered { reason },
        }
    }

    pub fn is_job_terminal(&self, job_id: &str) -> bool {
        self.get_handle(job_id)
            .map(|h| {
                h.job
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .status
                    .is_terminal()
            })
            .unwrap_or(true)
    }

    pub fn emit_agent_log(
        &self,
        job_id: &str,
        agent_id: &str,
        task_id: Option<&str>,
        event: ProviderEvent,
    ) {
        if let Ok(handle) = self.get_handle(job_id) {
            handle.emit(JobEvent::AgentLog {
                job_id: job_id.to_string(),
                agent_id: agent_id.to_string(),
                task_id: task_id.map(str::to_string),
                event,
            });
        }
    }

    /// Feeds one orchestrator event to its run's `meter` (T-073), adds what it counted to the
    /// job's totals and records it through the usage hook. Called by the drivers for every
    /// event of the orchestrator's run, and with `None` once its stream ends.
    pub fn observe_orchestrator(
        &self,
        job_id: &str,
        meter: &mut RunMeter,
        event: Option<&ProviderEvent>,
    ) {
        let delta = match event {
            Some(e) => meter.observe(e),
            None => meter.finish(),
        };
        let Some(delta) = delta else {
            return;
        };
        let Ok(handle) = self.get_handle(job_id) else {
            return;
        };
        let (job_total, job_cost) = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            add_usage(&mut job.total_usage, delta.tokens);
            job.api_cost_usd = (job.api_cost_usd + delta.cost_change).max(0.0);
            (job.total_usage, job.api_cost_usd)
        };
        handle.emit(JobEvent::UsageUpdated {
            job_id: job_id.to_string(),
            agent_id: "orchestrator".into(),
            task_id: None,
            usage: meter.seen(),
            job_total,
            job_api_cost_usd: job_cost,
        });
        let usage_hook = self
            .inner
            .usage_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        self.apply_usage_hook(
            &handle,
            usage_hook.as_ref(),
            job_id,
            "orchestrator",
            &delta,
            job_cost,
        );
    }

    fn apply_usage_hook(
        &self,
        handle: &Arc<JobHandle>,
        usage_hook: Option<&UsageHook>,
        job_id: &str,
        agent_id: &str,
        delta: &MeterDelta,
        job_api_cost_usd: f64,
    ) {
        let status = usage_hook.map(|hook| {
            hook(&WorkerUsage {
                job_id,
                agent_id,
                delta,
                job_api_cost_usd,
            })
        });
        if let Some(LimitStatus::NearLimit { reason, .. }) = &status
            && !handle.limit_warned.swap(true, Ordering::SeqCst)
        {
            handle.emit(JobEvent::LimitWarning {
                job_id: job_id.to_string(),
                reason: reason.clone(),
            });
        }
        let stop = match status {
            Some(LimitStatus::Exceeded { reason, .. }) => Some(reason),
            _ => None,
        };
        // A limit stops the whole job. It runs on its own thread: stopping waits for
        // every worker and driver, the caller included.
        if let Some(reason) = stop
            && !handle.limit_tripped.swap(true, Ordering::SeqCst)
        {
            let engine = self.clone();
            let job_id = job_id.to_string();
            thread::spawn(move || {
                let _ = engine.stop_job(&job_id, &format!("Stopped: {reason}"));
            });
        }
    }

    /// Hub tool `assign_task`: allocates a task, creates an isolated git worktree, builds
    /// the ephemeral worker MCP config, and dispatches the worker on a background thread.
    pub fn assign_task(&self, job_id: &str, input: AssignTaskInput) -> Result<Task, String> {
        self.assign_task_with(job_id, input, true)
    }

    /// `assign_task`; `use_rules` is `false` for hub messages that must go to the first idle
    /// writer whatever the owner's routing rules say.
    pub(super) fn assign_task_with(
        &self,
        job_id: &str,
        input: AssignTaskInput,
        use_rules: bool,
    ) -> Result<Task, String> {
        self.assign_task_inner(job_id, input, use_rules, false)
    }

    /// `assign_task_with`; `full_access` runs this one worker with full access whatever the
    /// saved setting says (the owner's "Allow and retry"). Only the owner's commands pass it.
    fn assign_task_inner(
        &self,
        job_id: &str,
        input: AssignTaskInput,
        use_rules: bool,
        full_access: bool,
    ) -> Result<Task, String> {
        let title = input.title.trim().to_string();
        let description = input.description.trim().to_string();
        if title.is_empty() || description.is_empty() {
            return Err("assign_task requires non-empty title and description".into());
        }

        let handle = self.get_handle(job_id)?;
        // Read before the job lock is taken: the rules live behind the settings lock.
        let routing = if use_rules {
            self.routing_config()
        } else {
            RoutingConfig::default()
        };
        // Reserve the worker and create the Queued task in one critical section, so two
        // concurrent calls can never pick the same worker. The reservation (agent Running,
        // `active_agents` entry, active count) is what `cancel_job`, `finish_job` and
        // `cancel_agent` wait on, so they also cover a task that is still being set up.
        let (task_id, worker_spec, queued_task, agent_cancel, gate_event) = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            if handle.job_cancel.is_cancelled() {
                return Err("job has been cancelled".into());
            }
            if job.status.is_terminal() {
                return Err(format!("job '{job_id}' is already {:?}", job.status));
            }
            let route = resolve_route(
                &routing,
                &job.agents,
                &handle.specs,
                &RouteRequest {
                    title: &title,
                    description: &description,
                    kind: input.kind,
                    role: input.role.as_deref(),
                    agent_id: input.agent_id.as_deref(),
                    files: &input.files,
                    use_rules,
                },
            )?;
            let selected_agent_id = route.agent_id;
            let spec = handle
                .specs
                .get(&selected_agent_id)
                .cloned()
                .ok_or_else(|| format!("worker spec missing for '{selected_agent_id}'"))?;

            let task_seq = handle.next_task.fetch_add(1, Ordering::Relaxed);
            let task_id = format!("task-{task_seq}");
            let now = now_secs();
            // Created only once the assignment is accepted: each child adds a hook to
            // `job_cancel` that lives as long as the job.
            let agent_cancel = handle.job_cancel.child();
            let agent = job
                .agents
                .iter_mut()
                .find(|a| a.id == spec.id)
                .ok_or_else(|| format!("agent '{}' not found", spec.id))?;
            agent.status = AgentStatus::Running;
            agent.current_task_id = Some(task_id.clone());

            let task = Task {
                id: task_id.clone(),
                title: title.clone(),
                description: description.clone(),
                assignee_id: spec.id.clone(),
                assignee_role: spec.role.clone(),
                status: TaskStatus::Queued,
                branch: None,
                worktree_path: None,
                summary: None,
                review_note: None,
                merged_commit: None,
                usage: Usage::default(),
                api_cost_usd: 0.0,
                blocked: None,
                routed_by: Some(route.info),
                held: false,
                takeoverable: false,
                ended_at: None,
                created_at: now,
                updated_at: now,
            };
            job.tasks.push(task.clone());
            job.updated_at = now;

            handle
                .active_agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(
                    spec.id.clone(),
                    ActiveWorker {
                        task_id: task_id.clone(),
                        cancel: agent_cancel.clone(),
                    },
                );
            handle.inc_active();
            // A worker runs again (a fix, a retry): the gate no longer waits for the owner.
            let gate_event = handle.sync_gate(&mut job);
            (task_id, spec, task, agent_cancel, gate_event)
        };

        handle.emit(JobEvent::HubToolCalled {
            job_id: job_id.to_string(),
            tool: "assign_task".into(),
            summary: format!("Assigned '{title}' to {}", worker_spec.role),
        });
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task: queued_task,
        });
        if let Some(event) = gate_event {
            handle.emit(event);
        }

        // From here on every failure must release the reservation (see `release_assignment`).
        let fail = |reason: String, remove_worktree: bool| -> String {
            let cancelled = agent_cancel.is_cancelled();
            release_assignment(
                &handle,
                job_id,
                &task_id,
                &worker_spec.id,
                remove_worktree,
                if cancelled {
                    "Cancelled".into()
                } else {
                    reason.clone()
                },
                cancelled,
            );
            if cancelled {
                "task was cancelled before it started".into()
            } else {
                reason
            }
        };

        if agent_cancel.is_cancelled() {
            return Err(fail(String::new(), false));
        }

        // Create isolated worktree without holding the job mutex.
        let worktree = {
            let mut ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
            match ws_guard.as_mut() {
                Some(ws) => ws.create_task_worktree(&task_id).map_err(|e| e.to_string()),
                None => Err("job workspace is not active".to_string()),
            }
        };
        let worktree = worktree.map_err(|e| fail(e, false))?;

        // Build per-worker ephemeral MCP config from shared extensions.
        let mcp_guard = WorkerMcpGuard::prepare(
            &self.inner.roots,
            &self.shares_path(),
            &handle.runtime_dir,
            &task_id,
            worker_spec.resolved_tool(),
        )
        .map_err(|e| fail(e, true))?;

        let launcher = self
            .lookup_launcher(&worker_spec.provider)
            .map_err(|e| fail(e, true))?;

        if agent_cancel.is_cancelled() {
            return Err(fail(String::new(), true));
        }

        // Transition task Queued -> Running (the agent is already reserved as Running).
        let snapshots = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let now = now_secs();
            let task_snap = job.tasks.iter_mut().find(|t| t.id == task_id).map(|task| {
                task.status = TaskStatus::Running;
                task.branch = Some(worktree.branch.clone());
                task.worktree_path = Some(worktree.path.to_string_lossy().into_owned());
                task.updated_at = now;
                task.clone()
            });
            let agent_snap = job.agents.iter().find(|a| a.id == worker_spec.id).cloned();
            job.updated_at = now;
            task_snap.zip(agent_snap)
        };
        let Some((running_task_snapshot, running_agent_snapshot)) = snapshots else {
            return Err(fail(format!("task '{task_id}' disappeared"), true));
        };

        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task: running_task_snapshot.clone(),
        });
        handle.emit(JobEvent::AgentUpdated {
            job_id: job_id.to_string(),
            agent: running_agent_snapshot,
        });

        let runtime_limit_hit = Arc::new(AtomicU64::new(0));
        let ctx = WorkerContext {
            job_id: job_id.to_string(),
            task_id: task_id.clone(),
            agent_id: worker_spec.id.clone(),
            role: worker_spec.role.clone(),
            provider: worker_spec.provider.clone(),
            model: worker_spec.model.clone(),
            effort: worker_spec.effort.clone(),
            harness: worker_spec.harness.clone(),
            prompt: description,
            worktree_path: worktree.path.clone(),
            mcp_config_path: mcp_guard.path().map(PathBuf::from),
            cancel: agent_cancel.clone(),
            job_api_cost_usd: handle
                .job
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .api_cost_usd,
            full_access: full_access && worker_spec.kind() == RoleKind::Writer,
            read_only: worker_spec.kind() != RoleKind::Writer,
            runtime_limit_hit: Arc::clone(&runtime_limit_hit),
        };

        let running = launcher.launch(ctx).map_err(|e| fail(e, true))?;
        let mut running_task_snapshot = running_task_snapshot;
        // The worker's processes' RAM shows on its agent card (T-063).
        if let Some(job) = running.job() {
            crate::ram::track(
                crate::ram::Owner::Agent {
                    job_id: job_id.to_string(),
                    agent_id: worker_spec.id.clone(),
                },
                worker_spec.role.clone(),
                worker_spec.provider.clone(),
                &job,
            );
            // The owner can hold this worker (T-094): keep its processes and say so on the task.
            handle
                .task_procs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(task_id.clone(), job);
            let marked = {
                let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
                job.tasks
                    .iter_mut()
                    .find(|t| t.id == task_id && t.status == TaskStatus::Running)
                    .map(|t| {
                        t.takeoverable = true;
                        t.clone()
                    })
            };
            if let Some(task) = marked {
                running_task_snapshot = task.clone();
                handle.emit(JobEvent::TaskUpdated {
                    job_id: job_id.to_string(),
                    task,
                });
            }
        }

        let (events_rx, provider_cancel) = running.into_parts();
        agent_cancel.register(provider_cancel);

        // Spawn worker stream collector thread. `mcp_guard` is moved in and deleted on drop.
        // The active count was taken at reservation; the thread releases it when done.
        let thread_handle = Arc::clone(&handle);
        let thread_job_id = job_id.to_string();
        let thread_task_id = task_id.clone();
        let thread_agent_id = worker_spec.id.clone();
        let thread_cancel = agent_cancel;
        let thread_provider = worker_spec.provider.clone();
        let thread_model = worker_spec.model.clone();
        let thread_full_access = full_access;
        let usage_hook = self
            .inner
            .usage_hook
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let engine = self.clone();

        let crash_handle = Arc::clone(&handle);
        let (crash_job, crash_task) = (job_id.to_string(), task_id.clone());
        let (crash_agent, crash_cancel) = (worker_spec.id.clone(), thread_cancel.clone());
        thread::spawn(move || {
            let collected = crate::guard::caught("a build job's worker", move || {
                let mcp_guard = mcp_guard;
                let mut meter = RunMeter::new(
                    thread_provider.clone(),
                    thread_model.clone(),
                    pricing::billing_for(&thread_provider),
                    pricing::billing_from_tool(&thread_provider),
                );
                let mut final_outcome: Option<WorkerOutcome> = None;
                // Adds one meter step to the task, agent and job, and records it.
                let count = |meter: &RunMeter, delta: MeterDelta| {
                    let (job_total, job_cost) = apply_usage_delta(
                        &thread_handle,
                        &thread_agent_id,
                        &thread_task_id,
                        &delta,
                    );
                    thread_handle.emit(JobEvent::UsageUpdated {
                        job_id: thread_job_id.clone(),
                        agent_id: thread_agent_id.clone(),
                        task_id: Some(thread_task_id.clone()),
                        usage: meter.seen(),
                        job_total,
                        job_api_cost_usd: job_cost,
                    });
                    engine.apply_usage_hook(
                        &thread_handle,
                        usage_hook.as_ref(),
                        &thread_job_id,
                        &thread_agent_id,
                        &delta,
                        job_cost,
                    );
                };
                let mut refusals = Refusals::default();

                for event in events_rx {
                    thread_handle.emit(JobEvent::AgentLog {
                        job_id: thread_job_id.clone(),
                        agent_id: thread_agent_id.clone(),
                        task_id: Some(thread_task_id.clone()),
                        event: event.clone(),
                    });

                    if let Some(delta) = meter.observe(&event) {
                        count(&meter, delta);
                    }
                    match event {
                        ProviderEvent::Done { response } => {
                            final_outcome = Some(WorkerOutcome::Done(response));
                        }
                        ProviderEvent::Failed { error } => {
                            final_outcome = Some(WorkerOutcome::Failed(error));
                        }
                        ProviderEvent::Cancelled => {
                            final_outcome = Some(WorkerOutcome::Cancelled);
                        }
                        ProviderEvent::Refused { tool, detail } => refusals.add(&tool, &detail),
                        _ => {}
                    }
                }

                // A cost the worker never reported (stopped, crashed) is recorded as estimated.
                if let Some(delta) = meter.finish() {
                    count(&meter, delta);
                }
                // The processes are gone: nothing is left to hold (T-094).
                thread_handle
                    .task_procs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&thread_task_id);

                let outcome = match final_outcome {
                    Some(o) => o,
                    None if thread_cancel.is_cancelled() => WorkerOutcome::Cancelled,
                    None => WorkerOutcome::Failed(
                        "worker stream closed without a terminal event".into(),
                    ),
                };

                // A run that ended (Done or Failed, not Cancelled) after the saved worker mode
                // refused steps may be incomplete: the task is blocked for the owner (T-090).
                // Not for a run that had full access, nor in "Ask every time" where the owner answers.
                let permission_block = match outcome {
                    WorkerOutcome::Done(_) | WorkerOutcome::Failed(_) if !thread_full_access => {
                        permission_block_reason(engine.permission_mode(), &refusals)
                    }
                    _ => None,
                };

                match outcome {
                    WorkerOutcome::Done(response) => {
                        commit_finished_work(&thread_handle, &thread_task_id);
                        mark_task_review(
                            &thread_handle,
                            &thread_job_id,
                            &thread_task_id,
                            &thread_agent_id,
                            response,
                            permission_block.as_deref(),
                        );
                    }
                    WorkerOutcome::Failed(err) => {
                        mark_task_failed(
                            &thread_handle,
                            &thread_job_id,
                            &thread_task_id,
                            &thread_agent_id,
                            err,
                            AgentStatus::Failed,
                            permission_block.as_deref(),
                        );
                    }
                    WorkerOutcome::Cancelled => {
                        let minutes = runtime_limit_hit.load(Ordering::SeqCst);
                        if minutes > 0 {
                            // The max-runtime watchdog stopped it, not the owner: the task failed.
                            mark_task_failed(
                                &thread_handle,
                                &thread_job_id,
                                &thread_task_id,
                                &thread_agent_id,
                                format!("Stopped: ran past the max runtime of {minutes} minutes"),
                                AgentStatus::Failed,
                                None,
                            );
                        } else {
                            mark_task_cancelled(
                                &thread_handle,
                                &thread_job_id,
                                &thread_task_id,
                                &thread_agent_id,
                                thread_handle.cancel_summary(),
                            );
                        }
                    }
                }

                // The task is marked before the active entry goes, so `finish_job` (which waits for
                // `active_agents` to empty) never finishes ahead of this worker's last events.
                thread_handle
                    .active_agents
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&thread_agent_id);

                // Release the agent token: the worker is over, so anything still waiting on it
                // (the optional max-runtime watchdog) stops now instead of at its deadline.
                thread_cancel.cancel();

                // Remove the ephemeral MCP file before signaling worker completion so callers
                // waiting for idle never observe a leftover config file.
                drop(mcp_guard);
                thread_handle.dec_active();
            });
            // Releasing the worker is the last thing it does, so a crash always came before that:
            // the task fails and the job goes on (T-183).
            if collected.is_none() {
                crash_cancel.cancel();
                crash_handle
                    .task_procs
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&crash_task);
                release_crashed_worker(&crash_handle, &crash_job, &crash_task, &crash_agent);
            }
        });

        Ok(running_task_snapshot)
    }

    /// Waits until `task_id` leaves `Queued`/`Running` (reaches `Review`, `Done`, or `Failed`),
    /// or wakes early if the job is cancelled.
    pub fn wait_for_task(
        &self,
        job_id: &str,
        task_id: &str,
        timeout: Duration,
    ) -> Result<Task, String> {
        let handle = self.get_handle(job_id)?;
        let deadline = Instant::now() + timeout;
        loop {
            let done_task = {
                let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
                let task = job
                    .tasks
                    .iter()
                    .find(|t| t.id == task_id)
                    .ok_or_else(|| format!("task '{task_id}' not found"))?;
                // A task held by an approval is still working: the owner's answer lets it go on.
                let waiting = match task.status {
                    TaskStatus::Queued | TaskStatus::Running => true,
                    TaskStatus::Blocked => task
                        .blocked
                        .as_ref()
                        .is_some_and(|b| b.kind == BlockKind::Approval),
                    _ => false,
                };
                if !waiting { Some(task.clone()) } else { None }
            };
            if let Some(task) = done_task {
                handle.emit(JobEvent::HubToolCalled {
                    job_id: job_id.to_string(),
                    tool: "wait_for_task".into(),
                    summary: format!("Task {} reached {:?}", task.id, task.status),
                });
                return Ok(task);
            }
            if handle.job_cancel.is_cancelled() {
                return Err("job has been cancelled".into());
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("timed out waiting for task '{task_id}'"));
            }
            let count = handle
                .active_count
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let _ = handle
                .active_cv
                .wait_timeout(count, left.min(Duration::from_millis(50)))
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Waits until all worker and driver threads for `job_id` have finished.
    pub fn wait_for_job_idle(&self, job_id: &str, timeout: Duration) -> Result<bool, String> {
        let handle = self.get_handle(job_id)?;
        Ok(handle.wait_idle(timeout))
    }

    /// Hub tool `task_status`: returns one task or the complete job board snapshot.
    pub fn task_status(&self, job_id: &str, task_id: Option<&str>) -> Result<Value, String> {
        let handle = self.get_handle(job_id)?;
        let job = handle.job.lock().unwrap_or_else(|e| e.into_inner()).clone();

        if let Some(tid) = task_id {
            let task = job
                .tasks
                .iter()
                .find(|t| t.id == tid)
                .ok_or_else(|| format!("task '{tid}' not found"))?;
            return serde_json::to_value(task).map_err(|e| e.to_string());
        }

        Ok(json!({
            "jobId": job.id,
            "status": job.status,
            "jobBranch": job.job_branch,
            "tasks": job.tasks,
            "agents": job.agents,
            "totalUsage": job.total_usage,
            "apiCostUsd": job.api_cost_usd,
        }))
    }

    /// Hub tool `review_result`: inspects a task's output summary and git diff, and records
    /// optional review notes or rejection.
    pub fn review_result(&self, job_id: &str, input: ReviewResultInput) -> Result<Value, String> {
        let handle = self.get_handle(job_id)?;

        let diff = {
            let ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
            let ws = ws_guard
                .as_ref()
                .ok_or_else(|| "job workspace is no longer active".to_string())?;
            ws.diff_task(&input.task_id, DEFAULT_MAX_DIFF_BYTES)
                .map_err(|e| e.to_string())?
        };

        let (updated_task, job_event) = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let review_skipped = job
                .review
                .as_ref()
                .is_some_and(|s| s.skipped(GateStep::Review, Some(&input.task_id)));
            let task = job
                .tasks
                .iter_mut()
                .find(|t| t.id == input.task_id)
                .ok_or_else(|| format!("task '{}' not found", input.task_id))?;
            // The owner skipped the review of this task: it cannot be sent back or rejected.
            if input.approve == Some(false) && review_skipped {
                return Err(SKIPPED_SEND_BACK.into());
            }
            // Only the owner lifts a permission block: rejecting the task would end it.
            if task.status == TaskStatus::Blocked
                && task
                    .blocked
                    .as_ref()
                    .is_some_and(|b| b.kind == BlockKind::Permission)
            {
                return Err(format!(
                    "task '{}' is blocked on a permission refusal and waits for the owner; leave it and stop",
                    input.task_id
                ));
            }
            // A task whose worker still runs cannot be rejected: that would fail it behind the
            // worker's back. Only the owner stops a worker.
            if input.approve == Some(false)
                && matches!(task.status, TaskStatus::Queued | TaskStatus::Running)
            {
                return Err(format!(
                    "task '{}' is still running and cannot be rejected yet; keep waiting with wait_for_task",
                    input.task_id
                ));
            }
            if let Some(note) = input.note.as_ref() {
                task.review_note = Some(note.clone());
            }
            if input.approve == Some(false) {
                task.status = TaskStatus::Failed;
            }
            task.updated_at = now_secs();
            let snap = task.clone();
            job.updated_at = snap.updated_at;
            // Rejecting a task that was blocked ends its block.
            let job_event = handle.settle_job(&mut job);
            let snap = job
                .tasks
                .iter()
                .find(|t| t.id == input.task_id)
                .cloned()
                .unwrap_or(snap);
            (snap, job_event)
        };

        handle.emit(JobEvent::HubToolCalled {
            job_id: job_id.to_string(),
            tool: "review_result".into(),
            summary: format!(
                "Reviewed {} ({} changed file(s))",
                input.task_id,
                diff.changed_files.len()
            ),
        });
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task: updated_task.clone(),
        });
        if let Some(event) = job_event {
            handle.emit(event);
        }

        Ok(json!({
            "task": updated_task,
            "diff": diff,
        }))
    }

    /// Hub tool `merge_task`: merges a reviewed task branch cleanly into `hub/job-<id>`.
    pub fn merge_task(&self, job_id: &str, input: MergeTaskInput) -> Result<MergeOutcome, String> {
        let handle = self.get_handle(job_id)?;

        // Check task state before attempting merge.
        {
            let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let task = job
                .tasks
                .iter()
                .find(|t| t.id == input.task_id)
                .ok_or_else(|| format!("task '{}' not found", input.task_id))?;
            match task.status {
                // The reviewer and QA gate (T-092), checked before anything is merged.
                TaskStatus::Review => {
                    review_gate(&job).map_err(|why| format!("{why} {OWNER_ONLY_GATE}"))?
                }
                TaskStatus::Done => return Ok(MergeOutcome::NothingToMerge),
                other => {
                    return Err(format!(
                        "task '{}' must be in Review status before merging (currently {:?})",
                        input.task_id, other
                    ));
                }
            }
        }

        let outcome = {
            let mut ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
            let ws = ws_guard
                .as_mut()
                .ok_or_else(|| "job workspace is no longer active".to_string())?;
            let result = ws
                .merge_task(&input.task_id, input.commit_message.as_deref(), true)
                .map_err(|e| e.to_string())?;
            if matches!(
                result,
                MergeOutcome::Merged { .. } | MergeOutcome::NothingToMerge
            ) {
                let _ = ws.remove_task_worktree(&input.task_id);
            }
            result
        };

        let (updated_task, gate_event) = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let task = job
                .tasks
                .iter_mut()
                .find(|t| t.id == input.task_id)
                .ok_or_else(|| format!("task '{}' not found", input.task_id))?;
            match &outcome {
                MergeOutcome::Merged { commit, .. } => {
                    task.status = TaskStatus::Done;
                    task.merged_commit = Some(commit.clone());
                }
                MergeOutcome::NothingToMerge => {
                    task.status = TaskStatus::Done;
                }
                MergeOutcome::Conflict { summary, .. } => {
                    task.review_note = Some(summary.clone());
                }
            }
            task.updated_at = now_secs();
            let snap = task.clone();
            job.updated_at = snap.updated_at;
            // A merged task no longer waits for review or QA.
            let gate_event = handle.sync_gate(&mut job);
            (snap, gate_event)
        };

        handle.emit(JobEvent::HubToolCalled {
            job_id: job_id.to_string(),
            tool: "merge_task".into(),
            summary: match &outcome {
                MergeOutcome::Merged { commit, .. } => {
                    format!("Merged {} ({})", input.task_id, shorten(commit, 10))
                }
                MergeOutcome::NothingToMerge => {
                    format!("{} had no new commits to merge", input.task_id)
                }
                MergeOutcome::Conflict { summary, .. } => {
                    format!("Conflict on {}: {summary}", input.task_id)
                }
            },
        });
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task: updated_task,
        });
        if let Some(event) = gate_event {
            handle.emit(event);
        }

        Ok(outcome)
    }

    /// The tasks waiting in Review whose work is not on the job branch yet. One that changed
    /// nothing (a QA or review task) doesn't count. Called by `finish_job` and the drivers (T-176).
    pub(super) fn unmerged_reviews(&self, job_id: &str) -> Vec<Task> {
        let Ok(handle) = self.get_handle(job_id) else {
            return Vec::new();
        };
        let mut waiting: Vec<Task> = {
            let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            job.tasks
                .iter()
                .filter(|t| t.status == TaskStatus::Review)
                .cloned()
                .collect()
        };
        let ws = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
        waiting.retain(|t| ws.as_ref().is_some_and(|ws| ws.has_unmerged_work(&t.id)));
        waiting
    }

    /// Hub tool `finish_job`: cleans up all worktrees while preserving the reviewable
    /// `hub/job-<id>` branch, and marks the job finished. Refuses while a worker runs (only the
    /// owner stops one), and a Completed request with a cancelled or failed task ends Failed.
    pub fn finish_job(&self, job_id: &str, input: FinishJobInput) -> Result<Job, String> {
        let handle = self.get_handle(job_id)?;
        let mut final_status = match input.status {
            Some(JobStatus::Failed) => JobStatus::Failed,
            _ => JobStatus::Completed,
        };

        // A worker whose task already ended (Review, Failed...) drops its `active_agents` entry
        // a moment later: give it that moment rather than refuse over it.
        let settle_by = Instant::now() + Duration::from_secs(2);
        while Instant::now() < settle_by {
            let ended = {
                let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
                !has_live_work(&job, false)
            };
            let entries = !handle
                .active_agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();
            if !(ended && entries) {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        // Read before the job lock: git is slow, and a task in Review gets no new work.
        let unmerged = self.unmerged_reviews(job_id);

        // Mark the job finished first, under the lock `assign_task` reserves under, so no new
        // task can start while the remaining workers are stopped and worktrees removed.
        {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            if job.status.is_terminal() {
                return Ok(job.clone());
            }
            if handle.job_cancel.is_cancelled() {
                return Err("job is being cancelled".into());
            }
            // A blocked task or job waits for the owner, who resumes it, dismisses the block or
            // cancels the job: the orchestrator may not end the job over it, as Completed or as
            // Failed, or the run would stall with nothing in "Needs you".
            if let Some(why) = finish_refusal(&job) {
                return Err(why);
            }
            // Only the owner stops a worker: finishing the job would cancel it. A task still
            // being set up counts (its `active_agents` entry exists before it is Running).
            let setting_up = !handle
                .active_agents
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty();
            if let Some(why) = running_refusal(&job, setting_up) {
                return Err(why);
            }
            // Keep the job live while review or QA still has to pass (T-092): a finished job
            // cannot take the worker's fixes. See `review.rs` for the approach.
            if final_status == JobStatus::Completed
                && let Some(why) = finish_blocker(&job)
            {
                return Err(why);
            }
            // Nor over finished work that never reached the job branch (T-176).
            if final_status == JobStatus::Completed
                && let Some(why) = unmerged_refusal(&unmerged)
            {
                return Err(why);
            }
            // A job is never Completed over a task that was cancelled or failed and not
            // replaced: it ends Failed, naming the task, with the summary as written.
            let unfinished = if final_status == JobStatus::Completed {
                not_finished_error(&job)
            } else {
                None
            };
            if unfinished.is_some() {
                final_status = JobStatus::Failed;
            }
            job.status = final_status;
            job.blocked = None;
            job.summary = Some(input.summary.clone());
            if final_status == JobStatus::Failed && job.error.is_none() {
                job.error = unfinished.or_else(|| Some(input.summary.clone()));
            }
            job.updated_at = now_secs();
        }

        // Cancel any still-active workers (including tasks still being set up).
        let active_tokens: Vec<CancelToken> = handle
            .active_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|w| w.cancel.clone())
            .collect();
        for tok in active_tokens {
            tok.cancel();
        }
        wait_for_no_active_agents(&handle, Duration::from_secs(5));

        // Clean up hub-managed worktrees while preserving `hub/job-<id>` and unmerged work.
        let kept = {
            let mut ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
            clean_workspace(ws_guard.as_mut())
        };
        let _ = std::fs::remove_dir_all(&handle.runtime_dir);

        // Nothing of this job may run any more; also stops stray child tokens.
        handle.job_cancel.cancel();

        let job_snap = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            job.updated_at = now_secs();
            for agent in &mut job.agents {
                if agent.status == AgentStatus::Idle || agent.status == AgentStatus::Running {
                    agent.status = AgentStatus::Done;
                    agent.current_task_id = None;
                }
            }
            job.clone()
        };
        let job_snap = note_kept_work(&handle, job_id, &kept).unwrap_or(job_snap);

        handle.emit(JobEvent::HubToolCalled {
            job_id: job_id.to_string(),
            tool: "finish_job".into(),
            summary: shorten(&input.summary, 100),
        });
        handle.emit(JobEvent::JobUpdated {
            job_id: job_id.to_string(),
            status: job_snap.status,
            job_branch: job_snap.job_branch.clone(),
            summary: job_snap.summary.clone(),
            error: job_snap.error.clone(),
            blocked: None,
        });

        Ok(job_snap)
    }

    /// Holds a running worker so the owner can work in its worktree (T-094): suspends every
    /// process of its tree and marks the task `held`. The run stays alive; `hand_back` lets it
    /// go on, and cancelling still ends it. The optional max-runtime clock stops while the
    /// worker is held and goes on at Hand back (`launchers::stop_after`).
    pub fn take_over(&self, job_id: &str, task_id: &str) -> Result<Task, String> {
        let handle = self.get_handle(job_id)?;
        let task = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let task = job
                .tasks
                .iter_mut()
                .find(|t| t.id == task_id)
                .ok_or_else(|| format!("Task '{task_id}' was not found."))?;
            if task.status != TaskStatus::Running {
                return Err("This task is not running, so there is nothing to hold.".into());
            }
            let procs = handle
                .task_procs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(task_id)
                .cloned()
                .ok_or_else(|| {
                    "This agent runs inside the app, so there is no separate process to hold. \
                     Its output is shown read-only."
                        .to_string()
                })?;
            if task.held {
                return Err("You already hold this agent.".into());
            }
            procs
                .suspend()
                .map_err(|e| format!("Could not hold the agent: {e}"))?;
            task.held = true;
            task.updated_at = now_secs();
            let snap = task.clone();
            job.updated_at = snap.updated_at;
            snap
        };
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task: task.clone(),
        });
        Ok(task)
    }

    /// Lets a held worker run again. Does nothing when the task is not held, including when it
    /// has already ended.
    pub fn hand_back(&self, job_id: &str, task_id: &str) -> Result<Task, String> {
        let handle = self.get_handle(job_id)?;
        let task = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let task = job
                .tasks
                .iter_mut()
                .find(|t| t.id == task_id)
                .ok_or_else(|| format!("Task '{task_id}' was not found."))?;
            if !task.held {
                return Ok(task.clone());
            }
            let procs = handle
                .task_procs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(task_id)
                .cloned();
            if let Some(procs) = procs {
                procs
                    .resume_all()
                    .map_err(|e| format!("Could not hand the agent back: {e}"))?;
            }
            task.held = false;
            task.updated_at = now_secs();
            let snap = task.clone();
            job.updated_at = snap.updated_at;
            snap
        };
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task: task.clone(),
        });
        Ok(task)
    }

    /// Cancels a single running worker agent, immediately terminating its Windows Job Object.
    pub fn cancel_agent(&self, job_id: &str, agent_id: &str) -> Result<Job, String> {
        let handle = self.get_handle(job_id)?;

        let active = handle
            .active_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent_id)
            .map(|w| (w.task_id.clone(), w.cancel.clone()));

        if let Some((task_id, cancel_tok)) = active {
            cancel_tok.cancel();

            // Wait briefly for the worker collector to exit and release its worktree/MCP file.
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                let still_active = handle
                    .active_agents
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .contains_key(agent_id);
                if !still_active {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }

            let kept = {
                let mut ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
                ws_guard
                    .as_mut()
                    .and_then(|ws| ws.remove_task_worktree(&task_id).ok().flatten())
            };
            note_kept_work(&handle, job_id, kept.as_slice());
        } else {
            // Mark idle agent cancelled if present.
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            let agent = job
                .agents
                .iter_mut()
                .find(|a| a.id == agent_id)
                .ok_or_else(|| format!("agent '{agent_id}' not found in job '{job_id}'"))?;
            agent.status = AgentStatus::Cancelled;
            agent.current_task_id = None;
            let snap = agent.clone();
            drop(job);
            handle.emit(JobEvent::AgentUpdated {
                job_id: job_id.to_string(),
                agent: snap,
            });
        }

        self.get_job(job_id)
    }

    /// Cancels the entire job, immediately killing every running worker's Windows Job Object,
    /// waiting for workers to exit cleanly, and cleaning up all worker worktrees while
    /// preserving `hub/job-<id>`.
    pub fn cancel_job(&self, job_id: &str) -> Result<Job, String> {
        self.stop_job(job_id, OWNER_CANCEL)
    }

    /// Cancels the job like `cancel_job`, recording `reason` as its error (used when a cost
    /// or token limit stops it).
    pub fn stop_job(&self, job_id: &str, reason: &str) -> Result<Job, String> {
        let handle = match self.get_handle(job_id) {
            Ok(handle) => handle,
            // A job that was blocked when the hub closed has no live workers (T-090).
            Err(not_live) => return self.cancel_saved_blocked(job_id).ok_or(not_live),
        };
        {
            let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            if job.status.is_terminal() {
                // Already Completed, Failed or Cancelled: keep that outcome.
                return Ok(job.clone());
            }
        }

        // The workers this cancel ends record why on their tasks, so it is set first.
        if reason != OWNER_CANCEL {
            *handle.stop_reason.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(reason.to_string());
        }
        // Fan out cancellation to the driver and every active worker's Job Object immediately.
        handle.job_cancel.cancel();
        // Barrier: an `assign_task` that checked the token before it was set holds the job
        // lock until its reservation is counted, so `wait_idle` below sees it.
        drop(handle.job.lock().unwrap_or_else(|e| e.into_inner()));

        // Wait for all active workers & driver to wind down with zero orphans.
        let _ = handle.wait_idle(Duration::from_secs(10));

        // Clean up all worktrees while keeping `hub/job-<id>` and unmerged work.
        let kept = {
            let mut ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
            clean_workspace(ws_guard.as_mut())
        };
        let _ = std::fs::remove_dir_all(&handle.runtime_dir);

        let (job_snap, cancelled_tasks, cancelled_agents) = {
            let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
            if job.status.is_terminal() {
                // A `finish_job` that marked it before the cancel landed wins.
                let done = job.clone();
                drop(job);
                return Ok(note_kept_work(&handle, job_id, &kept).unwrap_or(done));
            }
            let now = now_secs();
            let mut tasks_out = Vec::new();
            for task in &mut job.tasks {
                if matches!(
                    task.status,
                    TaskStatus::Queued | TaskStatus::Running | TaskStatus::Blocked
                ) {
                    task.status = TaskStatus::Cancelled;
                    task.summary = Some(handle.cancel_summary());
                    task.blocked = None;
                    task.held = false;
                    task.takeoverable = false;
                    task.updated_at = now;
                    task.end_run(now);
                    tasks_out.push(task.clone());
                }
            }
            let mut agents_out = Vec::new();
            for agent in &mut job.agents {
                if !matches!(agent.status, AgentStatus::Done | AgentStatus::Cancelled) {
                    agent.status = AgentStatus::Cancelled;
                    agent.current_task_id = None;
                    agents_out.push(agent.clone());
                }
            }
            job.status = JobStatus::Cancelled;
            job.blocked = None;
            job.error = Some(reason.to_string());
            job.updated_at = now;
            (job.clone(), tasks_out, agents_out)
        };

        for task in cancelled_tasks {
            handle.emit(JobEvent::TaskUpdated {
                job_id: job_id.to_string(),
                task,
            });
        }
        for agent in cancelled_agents {
            handle.emit(JobEvent::AgentUpdated {
                job_id: job_id.to_string(),
                agent,
            });
        }
        let job_snap = note_kept_work(&handle, job_id, &kept).unwrap_or(job_snap);
        handle.emit(JobEvent::JobUpdated {
            job_id: job_id.to_string(),
            status: JobStatus::Cancelled,
            job_branch: job_snap.job_branch.clone(),
            summary: job_snap.summary.clone(),
            error: job_snap.error.clone(),
            blocked: None,
        });

        Ok(job_snap)
    }
}

/// Releases a worker whose following thread crashed. Its task fails, unless it had already ended:
/// finished work keeps its result (T-183). Called by `assign_task_inner`.
fn release_crashed_worker(handle: &JobHandle, job_id: &str, task_id: &str, agent_id: &str) {
    let ended = {
        let job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
        job.tasks.iter().any(|t| {
            t.id == task_id
                && !matches!(
                    t.status,
                    TaskStatus::Queued | TaskStatus::Running | TaskStatus::Blocked
                )
        })
    };
    if !ended {
        let why = "Central had a problem while following this worker and stopped it";
        return release_assignment(handle, job_id, task_id, agent_id, false, why.into(), false);
    }
    handle
        .active_agents
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(agent_id);
    handle.dec_active();
}

/// Releases the job's active count when a driver, review or QA thread ends, however it ends.
pub(super) struct ActiveGuard(pub(super) Arc<JobHandle>);

impl Drop for ActiveGuard {
    fn drop(&mut self) {
        self.0.dec_active();
    }
}

/// Ends a job whose driver crashed the way one whose orchestrator failed ends: running tasks wait
/// for the owner, else the job finishes with the reason (T-183). Called by `create_job`.
fn end_crashed_driver(engine: &OrchestratorState, job_id: &str) {
    let why = "Central had a problem while running the orchestrator";
    super::driver::finalize_if_open(engine, job_id, Some(why), None);
}

/// Cleans up a job's worktrees and returns the unmerged work that was kept. Called by
/// `finish_job` and `stop_job`.
fn clean_workspace(ws: Option<&mut JobWorkspace>) -> Vec<KeptWork> {
    let Some(report) = ws.and_then(|ws| ws.cleanup().ok()) else {
        return Vec::new();
    };
    for warning in &report.warnings {
        eprintln!("[jobs] cleanup: {warning}");
    }
    report.kept
}

/// Says on each task where its unmerged work is, and returns the job as it is then (`None` when
/// nothing was kept). Called when worktrees are removed: finish, cancel, limit stop (T-176).
fn note_kept_work(handle: &JobHandle, job_id: &str, kept: &[KeptWork]) -> Option<Job> {
    if kept.is_empty() {
        return None;
    }
    let (tasks, job) = {
        let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
        let mut tasks = Vec::new();
        for work in kept {
            let Some(task) = job.tasks.iter_mut().find(|t| t.id == work.task_id) else {
                continue;
            };
            let note = match (&work.folder, &work.why) {
                (Some(folder), why) => format!(
                    "Not merged. Its files couldn't be saved to a branch ({}), so they stay in {}.",
                    why.as_deref().unwrap_or("unknown reason"),
                    folder.display()
                ),
                (None, _) => format!("Not merged. Its work is kept on branch {}.", work.branch),
            };
            // The task panel shows the review note in place of the summary when there is one.
            let shown = match task.review_note {
                Some(_) => &mut task.review_note,
                None => &mut task.summary,
            };
            let before = shown.take().unwrap_or_default();
            *shown = Some(format!("{}\n\n{note}", before.trim_end()).trim().into());
            task.updated_at = now_secs();
            tasks.push(task.clone());
        }
        (tasks, job.clone())
    };
    for task in tasks {
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task,
        });
    }
    Some(job)
}

enum WorkerOutcome {
    Done(String),
    Failed(String),
    Cancelled,
}

/// The steps a worker run had refused by its permission mode: how many, and a few examples.
#[derive(Debug, Default)]
pub(super) struct Refusals {
    count: usize,
    samples: Vec<String>,
}

impl Refusals {
    /// Examples named in the owner's reason; the rest are only counted.
    const MAX_SAMPLES: usize = 3;
    /// Longest command text kept per example.
    const MAX_DETAIL: usize = 40;

    pub(super) fn add(&mut self, tool: &str, detail: &str) {
        self.count += 1;
        if self.samples.len() < Self::MAX_SAMPLES {
            // Credentials are removed before the text is cut, so a cut cannot leave half a key.
            let detail = shorten(&redact_secrets(detail), Self::MAX_DETAIL);
            self.samples.push(if detail.is_empty() {
                tool.to_string()
            } else {
                format!("{tool} {detail}")
            });
        }
    }
}

/// Why the owner has to look at a task whose run was refused steps: names the saved mode as
/// Settings does and says where to change it. `None` when nothing was refused, when the mode is
/// unknown, or when the owner decides (Ask every time) or already allowed everything (Full
/// access).
pub(super) fn permission_block_reason(
    mode: Option<PermissionMode>,
    refusals: &Refusals,
) -> Option<String> {
    if refusals.count == 0 {
        return None;
    }
    let label = match mode? {
        PermissionMode::Ask | PermissionMode::FullAccess => return None,
        PermissionMode::Auto | PermissionMode::AcceptEdits => "File edits",
        PermissionMode::Plan => "Plan (read only)",
    };
    let steps = if refusals.count == 1 {
        "1 step".to_string()
    } else {
        format!("{} steps", refusals.count)
    };
    Some(format!(
        "{steps} refused in \"{label}\" mode. Change the mode in Settings > Build-job workers, or allow full access for this task only. Refused: {}",
        refusals.samples.join("; ")
    ))
}

/// Reviewer and QA agents never take ordinary tasks unless named by id (T-092).
fn takes_tasks(specs: &HashMap<String, WorkerSpec>, agent: &AgentState) -> bool {
    !specs
        .get(&agent.id)
        .is_some_and(|s| s.kind() != RoleKind::Writer)
}

/// The idle worker for an explicit id, an explicit role, or (neither) the first idle writer.
pub(super) fn select_worker(
    agents: &[AgentState],
    specs: &HashMap<String, WorkerSpec>,
    agent_id: Option<&str>,
    role: Option<&str>,
) -> Result<String, String> {
    if let Some(id) = agent_id {
        let agent = agents
            .iter()
            .find(|a| a.id == id)
            .ok_or_else(|| format!("worker '{id}' not found"))?;
        return match agent.status {
            AgentStatus::Idle | AgentStatus::Failed => Ok(agent.id.clone()),
            AgentStatus::Running => Err(format!("worker '{id}' is currently busy")),
            other => Err(format!(
                "worker '{id}' is {other:?} and takes no more tasks"
            )),
        };
    }
    if let Some(r) = role {
        if let Some(agent) = agents.iter().find(|a| {
            a.role.eq_ignore_ascii_case(r) && a.status == AgentStatus::Idle && takes_tasks(specs, a)
        }) {
            return Ok(agent.id.clone());
        }
        return Err(format!(
            "no idle worker matches role '{r}' (a failed worker can be retried by agentId)"
        ));
    }
    agents
        .iter()
        .find(|a| a.status == AgentStatus::Idle && takes_tasks(specs, a))
        .map(|a| a.id.clone())
        .ok_or_else(|| {
            "no idle worker available (a failed worker can be retried by agentId)".into()
        })
}

/// Undoes an `assign_task` reservation when setup or launch fails or is cancelled: removes
/// the task worktree if one was made, drops the `active_agents` entry, marks the task Failed
/// (the agent goes back to Idle) or, if it was stopped, Cancelled (the agent too), and releases
/// the active count.
fn release_assignment(
    handle: &JobHandle,
    job_id: &str,
    task_id: &str,
    agent_id: &str,
    remove_worktree: bool,
    reason: String,
    cancelled: bool,
) {
    if remove_worktree {
        let mut ws_guard = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(ws) = ws_guard.as_mut() {
            let _ = ws.remove_task_worktree(task_id);
        }
    }
    let agent_status = if cancelled {
        AgentStatus::Cancelled
    } else {
        AgentStatus::Idle
    };
    if cancelled {
        mark_task_cancelled(handle, job_id, task_id, agent_id, handle.cancel_summary());
    } else {
        mark_task_failed(
            handle,
            job_id,
            task_id,
            agent_id,
            reason,
            agent_status,
            None,
        );
    }
    handle
        .active_agents
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(agent_id);
    handle.dec_active();
}

/// Commits what a finished worker left uncommitted, onto its own task branch (T-138). A new file
/// is in no diff until then, so the lead saw an empty one and called the task stuck. Called before
/// the task turns `Review`; `merge_task` still commits, so a failure here is only logged.
fn commit_finished_work(handle: &JobHandle, task_id: &str) {
    let ws = handle.workspace.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(ws) = ws.as_ref()
        && let Err(e) =
            ws.commit_task_changes(task_id, &format!("task({task_id}): save worktree changes"))
    {
        eprintln!("[jobs] couldn't commit the work of {task_id}: {e}");
    }
}

fn mark_task_review(
    handle: &JobHandle,
    job_id: &str,
    task_id: &str,
    agent_id: &str,
    response: String,
    permission_block: Option<&str>,
) {
    let (task_snap, agent_snap, job_event) = {
        let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_secs();
        if let Some(t) = job.tasks.iter_mut().find(|t| t.id == task_id) {
            t.status = TaskStatus::Review;
            t.blocked = None;
            t.held = false;
            t.takeoverable = false;
            t.summary = Some(response);
            t.updated_at = now;
            t.end_run(now);
        }
        let agent_snap = job.agents.iter_mut().find(|a| a.id == agent_id).map(|a| {
            a.status = AgentStatus::Idle;
            a.current_task_id = None;
            a.clone()
        });
        job.updated_at = now;
        // The worker is done, so whatever blocked its task is over; a run that ended with
        // refused steps blocks it again, as a permission block, in the same step.
        let job_event = handle.settle_after_run(&mut job, task_id, permission_block);
        let task_snap = job.tasks.iter().find(|t| t.id == task_id).cloned();
        (task_snap, agent_snap, job_event)
    };
    if let Some(task) = task_snap {
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task,
        });
    }
    if let Some(agent) = agent_snap {
        handle.emit(JobEvent::AgentUpdated {
            job_id: job_id.to_string(),
            agent,
        });
    }
    if let Some(event) = job_event {
        handle.emit(event);
    }
}

fn mark_task_failed(
    handle: &JobHandle,
    job_id: &str,
    task_id: &str,
    agent_id: &str,
    reason: String,
    agent_status: AgentStatus,
    permission_block: Option<&str>,
) {
    mark_task_ended(
        handle,
        job_id,
        task_id,
        agent_id,
        TaskStatus::Failed,
        reason,
        agent_status,
        permission_block,
    );
}

/// A worker stopped by the owner or a usage limit: the task and its agent end `Cancelled`.
fn mark_task_cancelled(
    handle: &JobHandle,
    job_id: &str,
    task_id: &str,
    agent_id: &str,
    reason: String,
) {
    mark_task_ended(
        handle,
        job_id,
        task_id,
        agent_id,
        TaskStatus::Cancelled,
        reason,
        AgentStatus::Cancelled,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
fn mark_task_ended(
    handle: &JobHandle,
    job_id: &str,
    task_id: &str,
    agent_id: &str,
    status: TaskStatus,
    reason: String,
    agent_status: AgentStatus,
    permission_block: Option<&str>,
) {
    let (task_snap, agent_snap, job_event) = {
        let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
        let now = now_secs();
        if let Some(t) = job.tasks.iter_mut().find(|t| t.id == task_id) {
            t.status = status;
            t.blocked = None;
            t.held = false;
            t.takeoverable = false;
            t.summary = Some(reason);
            t.updated_at = now;
            t.end_run(now);
        }
        let agent_snap = job.agents.iter_mut().find(|a| a.id == agent_id).map(|a| {
            a.status = agent_status;
            a.current_task_id = None;
            a.clone()
        });
        job.updated_at = now;
        let job_event = handle.settle_after_run(&mut job, task_id, permission_block);
        let task_snap = job.tasks.iter().find(|t| t.id == task_id).cloned();
        (task_snap, agent_snap, job_event)
    };
    if let Some(task) = task_snap {
        handle.emit(JobEvent::TaskUpdated {
            job_id: job_id.to_string(),
            task,
        });
    }
    if let Some(agent) = agent_snap {
        handle.emit(JobEvent::AgentUpdated {
            job_id: job_id.to_string(),
            agent,
        });
    }
    if let Some(event) = job_event {
        handle.emit(event);
    }
}

fn add_usage(target: &mut Usage, delta: Usage) {
    target.add(delta);
}

/// Adds one meter step to the task, its agent and the job; returns the job's new token and
/// API-cost totals.
fn apply_usage_delta(
    handle: &JobHandle,
    agent_id: &str,
    task_id: &str,
    delta: &MeterDelta,
) -> (Usage, f64) {
    let mut job = handle.job.lock().unwrap_or_else(|e| e.into_inner());
    let change = delta.cost_change;
    if let Some(task) = job.tasks.iter_mut().find(|t| t.id == task_id) {
        add_usage(&mut task.usage, delta.tokens);
        task.api_cost_usd = (task.api_cost_usd + change).max(0.0);
    }
    if let Some(agent) = job.agents.iter_mut().find(|a| a.id == agent_id) {
        add_usage(&mut agent.usage, delta.tokens);
        agent.api_cost_usd = (agent.api_cost_usd + change).max(0.0);
    }
    add_usage(&mut job.total_usage, delta.tokens);
    job.api_cost_usd = (job.api_cost_usd + change).max(0.0);
    (job.total_usage, job.api_cost_usd)
}

fn wait_for_no_active_agents(handle: &JobHandle, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let empty = handle
            .active_agents
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        if empty {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
}

/// Default built-in driver used when `auto_run` is enabled (e.g. MockProvider smoke jobs):
/// assigns one task per worker, waits for completion, reviews and merges each task, then
/// finishes the job cleanly.
fn run_default_driver(
    engine: &OrchestratorState,
    job_id: &str,
    goal: &str,
    workers: &[WorkerSpec],
    cancel: &CancelToken,
) {
    let mut assigned = Vec::new();
    for worker in workers {
        if cancel.is_cancelled() {
            return;
        }
        let res = engine.assign_task(
            job_id,
            AssignTaskInput {
                title: format!("{}: {}", worker.role, shorten(goal, 48)),
                description: format!("Goal: {goal}\nRole: {}", worker.role),
                agent_id: Some(worker.id.clone()),
                role: Some(worker.role.clone()),
                ..AssignTaskInput::default()
            },
        );
        if let Ok(task) = res {
            assigned.push(task.id);
        }
    }

    let mut merged_count = 0usize;
    let mut failed_count = 0usize;
    let mut pending_count = 0usize;

    for task_id in assigned {
        if cancel.is_cancelled() {
            return;
        }
        // `finish_job` refuses while a worker runs, so a timeout with the task still going is
        // not a failure: keep waiting until it ends or the job is cancelled.
        let waited = loop {
            let result = engine.wait_for_task(job_id, &task_id, Duration::from_secs(30 * 60));
            let still_running = result.as_ref().is_err_and(|e| e.starts_with("timed out"))
                && !cancel.is_cancelled()
                && engine.get_job(job_id).is_ok_and(|job| {
                    job.tasks.iter().any(|t| {
                        t.id == task_id
                            && matches!(t.status, TaskStatus::Queued | TaskStatus::Running)
                    })
                });
            if !still_running {
                break result;
            }
        };
        match waited {
            Ok(task) if task.status == TaskStatus::Review => {
                if cancel.is_cancelled() {
                    return;
                }
                let _ = engine.review_result(
                    job_id,
                    ReviewResultInput {
                        task_id: task_id.clone(),
                        approve: Some(true),
                        note: None,
                    },
                );
                match engine.merge_task(
                    job_id,
                    MergeTaskInput {
                        task_id: task_id.clone(),
                        commit_message: None,
                    },
                ) {
                    Ok(MergeOutcome::Merged { .. } | MergeOutcome::NothingToMerge) => {
                        merged_count += 1;
                    }
                    // Waiting for review or QA: the task stays in Review and the job stays live.
                    Err(e) if is_gate_refusal(&e) => {
                        pending_count += 1;
                    }
                    _ => {
                        failed_count += 1;
                    }
                }
            }
            _ => {
                failed_count += 1;
            }
        }
    }

    if cancel.is_cancelled() {
        return;
    }
    // Work is waiting for review or QA: leave the job live for the owner (T-092).
    if pending_count > 0 {
        return;
    }

    // A merge that conflicted leaves its task in Review: that job is not complete.
    let unmerged = !engine.unmerged_reviews(job_id).is_empty();
    let status = if failed_count > 0 && (merged_count == 0 || unmerged) {
        Some(JobStatus::Failed)
    } else {
        Some(JobStatus::Completed)
    };
    let _ = engine.finish_job(
        job_id,
        FinishJobInput {
            summary: format!(
                "Finished job with {merged_count} completed task(s) and {failed_count} failed task(s)."
            ),
            status,
        },
    );
}
