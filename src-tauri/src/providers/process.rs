//! Runs an agent CLI as a child process inside its own Windows Job Object (T-010).
//! Called by `claude_cli` and `antigravity`; their pure line parsers turn stdout into
//! `ProviderEvent`s. The job has kill-on-close, so Stop, the end of a run, or a hub crash
//! kills the whole process tree (node, MCP servers, shells), never just the top process.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use super::{ProviderEvent, RunningTask};

/// One CLI run: what to start, where, and what to write on its stdin (then closed).
#[derive(Debug, Clone)]
pub struct CliCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub cwd: PathBuf,
    pub stdin: Vec<u8>,
    /// Variables the child must not inherit (e.g. the hub's own dev session markers).
    pub env_remove: Vec<&'static str>,
    /// Variables set only for this child (e.g. `ANTHROPIC_BASE_URL` for a worker routed to
    /// Ollama). Never written to the owner's tool configs or the hub's own environment.
    pub env: Vec<(String, String)>,
}

/// Turns one stdout line into events. Pure per line; may keep state between lines.
pub type LineParser = Box<dyn FnMut(&str) -> Vec<ProviderEvent> + Send>;

/// Guards that stop a run the owner isn't stopping by hand.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// A run with no stdout for this long is stopped and fails.
    pub idle: Duration,
    /// After the reply is done, the CLI gets this long to exit on its own (hooks, flushes).
    pub grace: Duration,
    /// Pass each stdout line as printed (only the line ending removed), blank lines
    /// included. For command output shown to a model (`harness::sandbox`); CLI JSON
    /// streams leave it off and get trimmed, non-blank lines.
    pub raw_lines: bool,
    /// Also send each stderr line as a `TextDelta`, so a tool that reports on stderr (npm,
    /// PowerShell, winget) shows progress live. Only tool setup installers turn it on (T-116);
    /// stderr still feeds the failure text either way.
    /// Lines end at a line feed or a carriage return (progress bars redraw with the latter).
    /// stderr output does not reset the `idle` timer, so a caller with a short `idle`
    /// must not rely on it for progress.
    pub stderr_lines: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(30 * 60),
            grace: Duration::from_secs(10),
            raw_lines: false,
            stderr_lines: false,
        }
    }
}

/// How long a finished interactive reply waits for its context usage answer (T-074).
const CONTEXT_WAIT: Duration = Duration::from_secs(4);
/// How long an interactive run stays up after its last background task ended past the reply,
/// for the CLI's own next turn to start (T-126). That turn first sends the model the task's
/// result, and a slow model on a long chat can take well over the normal `grace` to answer; a
/// CLI with nothing more to do exits by itself long before this. It only bounds the wait for
/// the turn's start: Claude Code opens that turn with a new `system/init` (a `Started` event,
/// see `follow_up_starts`), and from then on only the `idle` limit applies, as in any turn.
#[cfg(not(test))]
const FOLLOW_UP_GRACE: Duration = Duration::from_secs(120);
/// Short in tests, so the fallback and the `init` rule can be shown without a two-minute wait.
#[cfg(test)]
const FOLLOW_UP_GRACE: Duration = Duration::from_secs(2);
/// How long the task list must stay empty after the reply before the run's input is closed
/// (T-126). When a background subagent's own background command ends, Claude Code sends an
/// empty list and, in the same instant, lists the subagent again as it wakes to read the result.
/// Closing the input on that empty moment makes the CLI exit and kills the waking subagent.
#[cfg(not(test))]
const EMPTY_LIST_SETTLE: Duration = Duration::from_secs(3);
#[cfg(test)]
const EMPTY_LIST_SETTLE: Duration = Duration::from_millis(500);
/// After the started process exits, output it wrote is read until the pipe has been quiet this
/// long, or `EXIT_DRAIN_MAX` has passed; then whatever it left behind is ended (T-126).
const EXIT_DRAIN_QUIET: Duration = Duration::from_secs(1);
const EXIT_DRAIN_MAX: Duration = Duration::from_secs(3);

/// Keep this much of stderr for the failure message.
const STDERR_CAP: usize = 4096;

/// A live channel into a run started with `start_interactive` (T-055): the process's stdin,
/// kept open after the first input so the hub can send it control lines later (a `stop_task`
/// request), and whether the run still has background tasks.
pub struct Control {
    stdin: Mutex<Option<ChildStdin>>,
    tasks_active: AtomicBool,
    /// Counts `BackgroundTasks` events, so a delayed close can tell the list changed since.
    tasks_seen: AtomicU64,
    /// A `get_context_usage` request is out and its answer is the last thing the run waits
    /// for before closing its input (T-074).
    context_pending: AtomicBool,
    /// An `interrupt` request is out for the CLI's running turn (T-127): that turn's end is a
    /// stop, and the run keeps its input open while background tasks still run.
    interrupting: AtomicBool,
    /// A turn of the CLI is running (the first reply, or its own next turn, T-100): only then
    /// does an interrupt have something to stop (T-127).
    turn_open: AtomicBool,
    /// Ends the whole process tree, as `RunningTask::cancel` does; set once the run is up.
    kill: std::sync::OnceLock<Box<dyn Fn() + Send + Sync>>,
}

impl Control {
    pub(crate) fn new(stdin: Option<ChildStdin>) -> Self {
        Self {
            stdin: Mutex::new(stdin),
            tasks_active: AtomicBool::new(false),
            tasks_seen: AtomicU64::new(0),
            context_pending: AtomicBool::new(false),
            interrupting: AtomicBool::new(false),
            turn_open: AtomicBool::new(true),
            kill: std::sync::OnceLock::new(),
        }
    }

    /// Sets what `kill` does. Only the first call counts.
    pub(crate) fn set_kill(&self, kill: Box<dyn Fn() + Send + Sync>) {
        let _ = self.kill.set(kill);
    }

    /// Ends the process and everything it started. The stream then ends (with an empty
    /// `BackgroundTasks` first if tasks were listed). Used when the chat's next message
    /// replaces a run that is only waiting on background tasks.
    pub fn kill(&self) {
        if let Some(kill) = self.kill.get() {
            kill();
        }
    }

    fn write_all(&self, bytes: &[u8]) -> io::Result<()> {
        let mut guard = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        let pipe = guard.as_mut().ok_or_else(|| {
            io::Error::new(io::ErrorKind::BrokenPipe, "the process's input is closed")
        })?;
        pipe.write_all(bytes)?;
        pipe.flush()
    }

    /// Writes one line (a newline is added) to the process. Fails once input is closed.
    pub fn send_line(&self, line: &str) -> io::Result<()> {
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        self.write_all(&bytes)
    }

    /// Ends the process's input (EOF), which lets the CLI exit once its work is done.
    pub fn close_stdin(&self) {
        self.stdin.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// Closes the input if no `BackgroundTasks` event came since the empty one counted as
    /// `seen` and no task runs (T-126). Checked while holding the input, so a list that arrives
    /// as the settle ends either keeps the input open or finds it already closed.
    fn close_stdin_if_still_empty(&self, seen: u64) {
        let mut stdin = self.stdin.lock().unwrap_or_else(|e| e.into_inner());
        if self.tasks_seen.load(Ordering::SeqCst) == seen && !self.tasks_active() {
            stdin.take();
        }
    }

    /// True while the input is still open.
    pub fn is_open(&self) -> bool {
        self.stdin
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Ends the wait for the context usage answer, closing the input unless a task still runs
    /// (T-074). Called when the answer arrives, or when it has not come in time.
    fn finish_context_wait(&self) {
        if self.context_pending.swap(false, Ordering::SeqCst) && !self.tasks_active() {
            self.close_stdin();
        }
    }

    /// Interrupts the CLI's running turn but keeps its process and background tasks (T-127).
    /// Fails when the input is closed or an interrupt is already out (a second Stop then ends
    /// the whole tree). Called by `cancel_chat_run`.
    /// Between turns there is nothing to stop: nothing is sent and it returns false.
    pub fn interrupt(&self) -> io::Result<bool> {
        if !self.turn_open.load(Ordering::SeqCst) {
            return Ok(false);
        }
        if self.interrupting.swap(true, Ordering::SeqCst) {
            return Err(io::Error::other("an interrupt is already out"));
        }
        self.send_line(&super::claude_cli::interrupt_request())
            .inspect_err(|_| self.interrupting.store(false, Ordering::SeqCst))?;
        Ok(true)
    }

    /// True while the last `BackgroundTasks` event listed a task.
    pub fn tasks_active(&self) -> bool {
        self.tasks_active.load(Ordering::SeqCst)
    }
}

/// Starts `cmd` in a fresh job and streams parsed events. The stream always ends with
/// exactly one of `Done`, `Failed` or `Cancelled`. `cancel` terminates the whole job.
pub fn start(cmd: CliCommand, parse: LineParser, limits: Limits) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Closed, None)
}

/// Like `start`, for a CLI that takes control lines on stdin while it runs (T-055). `cmd.stdin`
/// is written first and the input then stays open, reachable through `RunningTask::control`.
/// Differences from `start`:
/// - A `BackgroundTasks` event with a task keeps the process alive after `Done`: the grace
///   timer is paused, the event stream stays open, and later `BackgroundTasks` events still
///   arrive (they are the only events forwarded after `Done`).
/// - When the reply is done and no task is left, the input is closed so the CLI exits, which
///   is what a one-shot run does at its start.
/// - If the process ends while tasks were listed, an empty `BackgroundTasks` is sent last.
pub fn start_interactive(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Claude, None)
}

/// `start_interactive` for a CLI that speaks JSON-RPC on stdin (T-110, `agy acp`): the input
/// stays open while the reply runs, the parser's `ProviderEvent::Write` lines are written to
/// it, and it closes when the reply ends so the CLI exits. Nothing Claude Code specific (no
/// context usage request). Called by `chats::runs` for Antigravity chats.
pub fn start_interactive_plain(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Plain, None)
}

/// For a Claude Code subagent (T-144): its input stays open while it replies, so a message can
/// reach it, but its run ends with the reply as a one-shot run's does. A background command it
/// left behind doesn't keep it up, since nobody waits for that. Called by `subagents::launch_real`.
pub fn start_steerable(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Steerable, None)
}

/// How a run's stdin is used.
#[derive(Clone, Copy, PartialEq)]
enum Input {
    /// Written once, then closed: the CLI reads the whole prompt and starts.
    Closed,
    /// Kept open for Claude Code's control lines (T-055); asks for context usage at the end.
    Claude,
    /// Kept open for a JSON-RPC client (T-110); closed when the reply ends.
    Plain,
    /// Kept open for messages into the reply; closed when it ends, background tasks or not.
    Steerable,
}

/// `start`, where the idle limit doesn't count while `hold` is above zero: the CLI is waiting
/// on the owner's answer to an approval request (T-065), not stuck. Used by
/// `approvals::ApprovalSession::start`.
pub fn start_with_hold(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Closed, hold)
}

/// `start_interactive` with the same `hold` as `start_with_hold`.
pub fn start_interactive_with_hold(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Claude, hold)
}

/// `start_steerable` with the same `hold` as `start_with_hold` (T-209).
pub fn start_steerable_with_hold(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Steerable, hold)
}

/// `start_interactive_plain` with the same `hold` as `start_with_hold` (T-140).
pub fn start_plain_with_hold(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
) -> io::Result<RunningTask> {
    start_inner(cmd, parse, limits, Input::Plain, hold)
}

fn start_inner(
    cmd: CliCommand,
    parse: LineParser,
    limits: Limits,
    input_kind: Input,
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
) -> io::Result<RunningTask> {
    let interactive = input_kind != Input::Closed;
    let (job, mut child) = spawn_in_job(&cmd)?;
    let job = Arc::new(job);

    let stdin = child.stdin.take();
    let input = cmd.stdin;
    let control = if interactive {
        let control = Arc::new(Control::new(stdin));
        let writer = Arc::clone(&control);
        thread::spawn(move || {
            let _ = writer.write_all(&input); // the input stays open
        });
        Some(control)
    } else {
        let mut stdin = stdin;
        thread::spawn(move || {
            if let Some(pipe) = stdin.as_mut() {
                let _ = pipe.write_all(&input);
            }
            drop(stdin); // EOF: the CLI reads the whole prompt, then starts
        });
        None
    };

    let (tx, rx) = mpsc::channel();
    let stderr_tail = Arc::new(Mutex::new(Vec::new()));
    let stderr_thread = child.stderr.take().map(|mut pipe| {
        let tail = Arc::clone(&stderr_tail);
        // Only held when `limits.stderr_lines` is on; dropping it at thread end lets the
        // channel close once the stdout reader is done too.
        let lines_tx = limits.stderr_lines.then(|| tx.clone());
        thread::spawn(move || {
            let mut buf = [0u8; 1024];
            let mut pending: Vec<u8> = Vec::new();
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                {
                    let mut t = tail.lock().unwrap_or_else(|e| e.into_inner());
                    t.extend_from_slice(&buf[..n]);
                    if t.len() > STDERR_CAP {
                        let cut = t.len() - STDERR_CAP;
                        t.drain(..cut);
                    }
                }
                if let Some(lines_tx) = &lines_tx {
                    pending.extend_from_slice(&buf[..n]);
                    while let Some(nl) = pending.iter().position(|b| matches!(*b, b'\n' | b'\r')) {
                        let line: Vec<u8> = pending.drain(..=nl).collect();
                        let text = String::from_utf8_lossy(&line);
                        let text = text.trim();
                        if !text.is_empty() {
                            let _ = lines_tx.send(ProviderEvent::TextDelta {
                                text: text.to_string(),
                            });
                        }
                    }
                    if pending.len() > MAX_STDERR_LINE {
                        pending.clear(); // a runaway line without a newline
                    }
                }
            }
            if let Some(lines_tx) = &lines_tx {
                let text = String::from_utf8_lossy(&pending);
                if !text.trim().is_empty() {
                    let _ = lines_tx.send(ProviderEvent::TextDelta {
                        text: text.trim().to_string(),
                    });
                }
            }
        })
    });

    let watch = Arc::new(Watch {
        cancelled: AtomicBool::new(false),
        timed_out: AtomicBool::new(false),
        exited: AtomicBool::new(false),
        last_output: Mutex::new(Instant::now()),
        finished_at: Mutex::new(None),
        follow_up: AtomicBool::new(false),
        child_exited_at: Mutex::new(None),
        hold,
    });
    if let Some(control) = &control {
        let (kill_watch, kill_job) = (Arc::clone(&watch), Arc::clone(&job));
        control.set_kill(Box::new(move || {
            kill_watch.cancelled.store(true, Ordering::SeqCst);
            kill_job.terminate();
        }));
    }
    spawn_watchdog(
        Arc::clone(&watch),
        Arc::clone(&job),
        control.clone(),
        limits,
    );

    let stdout = child.stdout.take();
    // The process is waited on by its own thread, so its exit is seen even while something it
    // left behind still holds its output pipe open (T-126); the watchdog then ends the run.
    let (exit_tx, exit_rx) = mpsc::channel();
    let exit_watch = Arc::clone(&watch);
    thread::spawn(move || {
        let status = child.wait();
        *exit_watch
            .child_exited_at
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
        let _ = exit_tx.send(status);
    });
    let program = cmd
        .program
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "The tool".into());
    let run_job = Arc::clone(&job);
    let run_watch = Arc::clone(&watch);
    let run_control = control.clone();
    let mut parse = parse;
    thread::spawn(move || {
        let job = run_job;
        let watch = run_watch;
        let ctl = run_control;
        let mut ended = false;
        // The last reply ended with `Done` (not a failure or a stop), so the CLI may still
        // start its own next turn (T-100).
        let mut reply_done = false;
        let mut had_tasks = false;
        // The CLI's own next turn was started by its `init` alone, with nothing of the turn shown
        // yet (T-126). If the CLI then ends without one, the chat never saw a turn: no end event.
        let mut init_only = false;
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out);
            while let Ok(Some(bytes)) = read_capped_line(&mut reader, MAX_LINE, limits.raw_lines) {
                *watch.last_output.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                if ended && ctl.is_none() {
                    continue; // keep draining so the CLI never blocks on a full pipe
                }
                let text = String::from_utf8_lossy(&bytes);
                let text = if limits.raw_lines {
                    text.trim_end_matches(['\r', '\n'])
                } else {
                    let t = text.trim();
                    if t.is_empty() {
                        continue;
                    }
                    t
                };
                // A parser bug must not end the reader without a terminal event.
                let events = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse(text)))
                    .unwrap_or_else(|_| {
                        job.terminate();
                        vec![ProviderEvent::Failed {
                            error: format!("The hub couldn't read {program}'s output"),
                        }]
                    });
                for event in events {
                    // A line the parser wants written (a JSON-RPC client's next request or
                    // answer, T-110): written, never forwarded.
                    if let ProviderEvent::Write { line } = &event {
                        if let Some(ctl) = &ctl {
                            let _ = ctl.send_line(line);
                        }
                        continue;
                    }
                    if ended
                        && ctl.is_some()
                        && reply_done
                        && (starts_turn(&event) || follow_up_starts(&watch, &event))
                    {
                        init_only = !starts_turn(&event);
                        // The CLI's own next turn after the reply (T-100): a background
                        // subagent or command ended and the agent answers its result. It is a
                        // reply like the first: forwarded, and the grace timer waits for its end.
                        ended = false;
                        watch.follow_up.store(false, Ordering::SeqCst);
                        *watch.finished_at.lock().unwrap_or_else(|e| e.into_inner()) = None;
                        if let Some(ctl) = &ctl {
                            // A new turn: an interrupt meant for an earlier one is stale (T-127).
                            ctl.interrupting.store(false, Ordering::SeqCst);
                            ctl.turn_open.store(true, Ordering::SeqCst);
                        }
                    }
                    if starts_turn(&event) {
                        init_only = false;
                    }
                    if ended
                        && !matches!(
                            event,
                            ProviderEvent::BackgroundTasks { .. }
                                | ProviderEvent::Subagent(_)
                                | ProviderEvent::McpServers { .. }
                                | ProviderEvent::ContextUsage { .. }
                                | ProviderEvent::SteerRead { .. }
                        )
                    {
                        continue; // between turns, an interactive run only reports its tasks,
                        // its connectors and the context usage it was asked for
                    }
                    if let (Some(ctl), ProviderEvent::ContextUsage { .. }) = (&ctl, &event) {
                        ctl.finish_context_wait();
                    }
                    // The end of a turn the hub interrupted (T-127): a stop, not a failure.
                    let interrupted = event.is_terminal()
                        && ctl
                            .as_ref()
                            .is_some_and(|c| c.interrupting.swap(false, Ordering::SeqCst));
                    let event = if interrupted
                        && matches!(&event, ProviderEvent::Failed { error }
                            if super::claude_cli::is_interrupted_result(error))
                    {
                        ProviderEvent::Cancelled
                    } else {
                        event
                    };
                    let terminal = event.is_terminal();
                    let done = matches!(event, ProviderEvent::Done { .. });
                    if let (Some(ctl), ProviderEvent::BackgroundTasks { tasks }) = (&ctl, &event) {
                        let active = !tasks.is_empty() && input_kind != Input::Steerable;
                        had_tasks = active;
                        ctl.tasks_active.store(active, Ordering::SeqCst);
                        let seen = ctl.tasks_seen.fetch_add(1, Ordering::SeqCst) + 1;
                        if ended && !active && input_kind != Input::Steerable {
                            // The last task ended after the reply: let the CLI exit once the
                            // list has stayed empty for `EMPTY_LIST_SETTLE` (a waking subagent
                            // is listed again at once), and start its grace period now.
                            let settle = Arc::clone(ctl);
                            thread::spawn(move || {
                                thread::sleep(EMPTY_LIST_SETTLE);
                                settle.close_stdin_if_still_empty(seen);
                            });
                            // Only a reply that ended well gets the CLI's own next turn (T-100).
                            watch.follow_up.store(reply_done, Ordering::SeqCst);
                            *watch.finished_at.lock().unwrap_or_else(|e| e.into_inner()) =
                                Some(Instant::now());
                        }
                    }
                    if tx.send(event).is_err() {
                        job.terminate(); // nobody is listening any more
                    }
                    if terminal {
                        ended = true;
                        // An interrupted turn leaves the CLI waiting as a finished reply does,
                        // so its next turn (a task's answer, a steer) is followed too (T-127).
                        reply_done = done || interrupted;
                        watch.follow_up.store(false, Ordering::SeqCst);
                        *watch.finished_at.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(Instant::now());
                        if let Some(ctl) = &ctl {
                            ctl.turn_open.store(false, Ordering::SeqCst);
                            // A reply that finished with tasks still listed keeps the process
                            // up for them. Any other end closes its input so the CLI exits,
                            // as a one-shot run's does.
                            // Before the input closes, a finished reply asks for its context
                            // usage (T-074) and waits a moment for the answer.
                            let asked = done
                                && input_kind == Input::Claude
                                && ctl.send_line(&super::claude_cli::context_request()).is_ok();
                            if !((done || interrupted) && ctl.tasks_active()) {
                                ctl.tasks_active.store(false, Ordering::SeqCst);
                                if asked {
                                    ctl.context_pending.store(true, Ordering::SeqCst);
                                    let waiter = Arc::clone(ctl);
                                    thread::spawn(move || {
                                        thread::sleep(CONTEXT_WAIT);
                                        waiter.finish_context_wait();
                                    });
                                } else {
                                    ctl.close_stdin();
                                }
                            }
                        }
                        break;
                    }
                }
            }
        }
        let status = exit_rx
            .recv()
            .unwrap_or_else(|_| Err(io::Error::other("the process wait ended")));
        watch.exited.store(true, Ordering::SeqCst);
        job.terminate(); // anything the run started and left behind
        if let Some(ctl) = &ctl {
            ctl.tasks_active.store(false, Ordering::SeqCst);
            ctl.close_stdin();
            if had_tasks {
                // The process is gone, and so are its tasks: clear them from the screen.
                let _ = tx.send(ProviderEvent::BackgroundTasks { tasks: Vec::new() });
            }
        }
        if let Some(t) = stderr_thread {
            let _ = t.join();
        }
        if !ended && !init_only {
            let event = if watch.cancelled.load(Ordering::SeqCst) {
                ProviderEvent::Cancelled
            } else if watch.timed_out.load(Ordering::SeqCst) {
                ProviderEvent::Failed {
                    error: format!(
                        "{program} sent nothing for {} minutes, so the hub stopped it. Send the message again to retry.",
                        limits.idle.as_secs().div_ceil(60)
                    ),
                }
            } else {
                let tail = stderr_tail.lock().unwrap_or_else(|e| e.into_inner());
                ProviderEvent::Failed {
                    error: exit_message(&program, status.ok(), &tail),
                }
            };
            let _ = tx.send(event);
        }
    });

    let held = Arc::clone(&job);
    let cancel: Box<dyn Fn() + Send> = Box::new(move || {
        watch.cancelled.store(true, Ordering::SeqCst);
        job.terminate();
    });
    let task = match control {
        Some(control) => RunningTask::with_control(rx, cancel, control),
        None => RunningTask::new(rx, cancel),
    };
    Ok(task.with_job(held))
}

/// An event that only a turn of the agent sends: what it thinks, writes or runs. After the
/// reply of an interactive run, one of these means the CLI started its own next turn (T-100).
/// So does the echo of a message sent into the reply that Claude read only after it ended
/// (T-110): Claude answers it as its next turn, so the run must end that turn with a terminal
/// event even if the CLI dies first.
fn starts_turn(event: &ProviderEvent) -> bool {
    matches!(
        event,
        ProviderEvent::TextDelta { .. }
            | ProviderEvent::ThinkingDelta { .. }
            | ProviderEvent::ThinkingStarted
            | ProviderEvent::ToolUse { .. }
            | ProviderEvent::SteerRead { .. }
    )
}

/// During the follow-up wait (the last background task ended after the reply, so only Claude
/// Code), a `Started` event is the CLI's new `system/init`: its own next turn has begun, before
/// the model's first token, which can take long on a slow model (T-126). Only then: other
/// providers send `Started` at other times, and it must not keep their runs up.
fn follow_up_starts(watch: &Watch, event: &ProviderEvent) -> bool {
    watch.follow_up.load(Ordering::SeqCst) && matches!(event, ProviderEvent::Started { .. })
}

struct Watch {
    cancelled: AtomicBool,
    timed_out: AtomicBool,
    exited: AtomicBool,
    last_output: Mutex<Instant>,
    /// When the parser reported the reply done or failed.
    finished_at: Mutex<Option<Instant>>,
    /// The last background task ended after the reply: the CLI may now start its own next turn
    /// to answer it, so the wait before the run is ended is `FOLLOW_UP_GRACE`, not `grace` (T-126).
    follow_up: AtomicBool,
    /// When the started process itself exited. Output may still be in flight, but a process it
    /// left behind holding the pipe must not keep the run open (T-126).
    child_exited_at: Mutex<Option<Instant>>,
    /// Approval requests the run is waiting on; while above zero the run isn't idle.
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

/// Enforces `Limits` until the process exits: no output for `idle`, or still running
/// `grace` after the reply ended, terminates the job.
/// Longest stdout line kept. Room for a CLI's JSON event with a whole file or a screenshot in it:
/// losing one can hide a step or the end of a reply (T-182).
const MAX_LINE: usize = 16 * 1024 * 1024;
/// Longest stderr line passed on, for `Limits::stderr_lines`.
const MAX_STDERR_LINE: usize = 256 * 1024;

/// Reads one line without its `\n`, keeping at most `max` bytes so memory stays bounded; the rest
/// is read and dropped. With `keep_start` a longer line gives its first `max` bytes (command
/// output, where a part is still useful), else nothing (half a JSON event can't be read).
/// `None` at end of stream.
fn read_capped_line<R: BufRead>(
    r: &mut R,
    max: usize,
    keep_start: bool,
) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let mut over = false;
    let mut any = false;
    loop {
        let buf = r.fill_buf()?;
        if buf.is_empty() {
            break;
        }
        any = true;
        let (chunk, found) = match buf.iter().position(|&b| b == b'\n') {
            Some(i) => (&buf[..i], true),
            None => (buf, false),
        };
        if !over {
            if line.len() + chunk.len() > max {
                over = true;
                if keep_start {
                    line.extend_from_slice(&chunk[..max - line.len()]);
                } else {
                    line = Vec::new();
                }
            } else {
                line.extend_from_slice(chunk);
            }
        }
        let used = chunk.len() + usize::from(found);
        r.consume(used);
        if found {
            break;
        }
    }
    Ok(any.then_some(line))
}
fn spawn_watchdog(watch: Arc<Watch>, job: Arc<Job>, control: Option<Arc<Control>>, limits: Limits) {
    let tick = (limits.idle.min(limits.grace) / 4)
        .clamp(Duration::from_millis(20), Duration::from_secs(1));
    thread::spawn(move || {
        while !watch.exited.load(Ordering::SeqCst) {
            thread::sleep(tick);
            let finished = *watch.finished_at.lock().unwrap_or_else(|e| e.into_inner());
            // The grace period is paused while background tasks run (T-055); it starts again
            // when the last one ends.
            let tasks_running = control.as_ref().is_some_and(|c| c.tasks_active());
            let grace = if watch.follow_up.load(Ordering::SeqCst) {
                FOLLOW_UP_GRACE.max(limits.grace)
            } else {
                limits.grace
            };
            if !tasks_running && finished.is_some_and(|t| t.elapsed() >= grace) {
                job.terminate();
                return;
            }
            // The process itself has exited, but its output pipe is still open: something it
            // started holds it (a server, `start /b`). End that once the output has gone quiet,
            // so the run ends with the process and not with its leftovers (T-126).
            let exited_at = *watch
                .child_exited_at
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(at) = exited_at {
                let quiet = watch
                    .last_output
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .elapsed();
                let since = at.elapsed();
                if (since >= EXIT_DRAIN_QUIET && quiet >= EXIT_DRAIN_QUIET)
                    || since >= EXIT_DRAIN_MAX
                {
                    job.terminate();
                    return;
                }
                continue;
            }
            // A run the owner holds (T-094) prints nothing because it cannot run, not because it is stuck.
            if job.is_suspended()
                || watch
                    .hold
                    .as_ref()
                    .is_some_and(|h| h.load(Ordering::SeqCst) > 0)
            {
                // Waiting on the owner counts as activity: the idle clock starts again after.
                *watch.last_output.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                continue;
            }
            let idle = watch
                .last_output
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .elapsed();
            if finished.is_none() && idle >= limits.idle {
                watch.timed_out.store(true, Ordering::SeqCst);
                job.terminate();
                return;
            }
        }
    });
}

/// Runs a short read-only command (`strata ... --json`, `nvidia-smi`) to the end in its own
/// job and returns its stdout. `timeout` bounds the whole run, not only silence, and kills the
/// whole tree. `what` names it in errors ("strata connect"). Used by `strata` (T-037, T-038)
/// and `crate::system` (T-039); the job drains output while it runs, so large output can't
/// deadlock a pipe.
pub fn run_collect(
    program: &std::path::Path,
    args: Vec<OsString>,
    timeout: Duration,
    what: &str,
) -> Result<String, String> {
    run_collect_cancellable(program, args, timeout, what, &AtomicBool::new(false))
}

/// `run_collect` that also ends the whole tree as soon as `cancel` is set (checked every
/// 250 ms) and returns "<what> was stopped". Called by `strata_runtime::load_steps`, so Stop on
/// a model still loading doesn't wait for Strata's current step (T-046).
pub fn run_collect_cancellable(
    program: &std::path::Path,
    args: Vec<OsString>,
    timeout: Duration,
    what: &str,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let cmd = CliCommand {
        program: program.to_path_buf(),
        args,
        cwd: std::env::temp_dir(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    collect_cancellable(cmd, timeout, what, cancel)
}

/// `run_collect` for a command that needs input or its own environment. Called by
/// `chats::claude_models` (T-131).
pub fn collect(cmd: CliCommand, timeout: Duration, what: &str) -> Result<String, String> {
    collect_cancellable(cmd, timeout, what, &AtomicBool::new(false))
}

fn collect_cancellable(
    cmd: CliCommand,
    timeout: Duration,
    what: &str,
    cancel: &AtomicBool,
) -> Result<String, String> {
    let program = cmd.program.clone();
    let parser: LineParser = Box::new(|line: &str| {
        vec![ProviderEvent::TextDelta {
            text: line.to_string(),
        }]
    });
    let limits = Limits {
        idle: timeout,
        grace: Duration::from_secs(2),
        raw_lines: true,
        stderr_lines: false,
    };
    let task = start(cmd, parser, limits).map_err(|e| format!("Could not run {what}: {e}"))?;
    let (events, stop) = task.into_parts();
    let deadline = Instant::now() + timeout;
    let mut stop = Some(stop);
    let mut stdout = String::new();
    let mut outcome: Option<String> = None;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        // Checked every pass, so a step that prints often can't hide a Stop or the deadline.
        let cancelled = cancel.load(Ordering::SeqCst);
        if cancelled || left.is_zero() {
            if let Some(stop) = stop.take() {
                stop();
            }
            return Err(if cancelled {
                format!("{what} was stopped")
            } else {
                format!("Timed out waiting for {what}.")
            });
        }
        let event = match events.recv_timeout(left.min(Duration::from_millis(250))) {
            Ok(e) => e,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let cancelled = cancel.load(Ordering::SeqCst);
                let left = deadline.saturating_duration_since(Instant::now());
                if !cancelled && !left.is_zero() {
                    continue;
                }
                if let Some(stop) = stop.take() {
                    stop();
                }
                return Err(if cancelled {
                    format!("{what} was stopped")
                } else {
                    format!("Timed out waiting for {what}.")
                });
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        match event {
            ProviderEvent::TextDelta { text } => {
                stdout.push_str(&text);
                stdout.push('\n');
            }
            ProviderEvent::Failed { error } => outcome = Some(error),
            ProviderEvent::Cancelled => outcome = Some(format!("{what} was stopped")),
            _ => {}
        }
    }
    // These commands never print a hub "result", so a clean exit arrives as exit code 0.
    match outcome {
        Some(e) if is_idle_stop(&e, &program) => Err(format!("Timed out waiting for {what}.")),
        Some(e) if !exited_cleanly(&e) => Err(e),
        _ => Ok(stdout),
    }
}

/// Runs a command that starts a background service and exits (`strata runtime start`, T-038),
/// and keeps its job: the service stays in it if it didn't break away, so it lives while the
/// caller holds the returned `Job` and dies when the job is dropped (Stop, or the hub ending,
/// a crash included). `run_collect` instead ends everything left in the job at exit. Returns
/// stdout once the command exits with code 0; past `timeout` the whole tree is killed. A
/// service that inherited the stdout pipe can't block it: output is taken when the command
/// exits, not at the pipe's end.
pub fn run_keeping_job(
    cmd: CliCommand,
    timeout: Duration,
    what: &str,
) -> Result<(String, Job), String> {
    run_keeping_job_cancellable(cmd, timeout, what, &AtomicBool::new(false))
}

/// `run_keeping_job` that ends the job's whole tree as soon as `cancel` is set (checked every
/// 200 ms) and returns "<what> was stopped". Called by `strata_runtime::load_steps` (T-046).
pub fn run_keeping_job_cancellable(
    cmd: CliCommand,
    timeout: Duration,
    what: &str,
    cancel: &AtomicBool,
) -> Result<(String, Job), String> {
    let (job, mut child) = spawn_in_job(&cmd).map_err(|e| format!("Could not run {what}: {e}"))?;
    drop(child.stdin.take());
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let buf = Arc::new(Mutex::new(Vec::new()));
        let done = Arc::new(AtomicBool::new(false));
        if let Some(mut pipe) = pipe {
            let (buf, done) = (Arc::clone(&buf), Arc::clone(&done));
            thread::spawn(move || {
                let mut chunk = [0u8; 4096];
                while let Ok(n) = pipe.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    let mut b = buf.lock().unwrap_or_else(|e| e.into_inner());
                    if b.len() < 1 << 20 {
                        b.extend_from_slice(&chunk[..n]);
                    }
                }
                done.store(true, Ordering::SeqCst);
            });
        } else {
            done.store(true, Ordering::SeqCst);
        }
        (buf, done)
    };
    let (out, out_done) = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let (err, err_done) = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if cancel.load(Ordering::SeqCst) => {
                job.terminate();
                let _ = child.wait();
                return Err(format!("{what} was stopped"));
            }
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(200)),
            Ok(None) => {
                job.terminate();
                let _ = child.wait();
                return Err(format!("Timed out waiting for {what}."));
            }
            Err(e) => {
                job.terminate();
                return Err(format!("Could not run {what}: {e}"));
            }
        }
    };
    // The pipes close at exit unless the service holds them; then take what arrived.
    let settle = Instant::now() + Duration::from_secs(2);
    while !(out_done.load(Ordering::SeqCst) && err_done.load(Ordering::SeqCst))
        && Instant::now() < settle
    {
        thread::sleep(Duration::from_millis(20));
    }
    let take = |b: &Arc<Mutex<Vec<u8>>>| {
        String::from_utf8_lossy(&b.lock().unwrap_or_else(|e| e.into_inner())).into_owned()
    };
    let stdout = take(&out);
    if status.success() {
        return Ok((stdout, job));
    }
    job.terminate();
    let stderr = take(&err);
    let last = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    // Strata prints its own error as JSON on stdout; the caller reads it from the message.
    let mut message = format!("{what} failed (exit code {})", status.code().unwrap_or(-1));
    if !last.trim().is_empty() {
        message.push_str(": ");
        message.push_str(last.trim());
    }
    if !stdout.trim().is_empty() {
        message.push('\n');
        message.push_str(stdout.trim());
    }
    Err(message)
}

/// True when `msg` is `exit_message` text for exit code 0. Called by `run_collect` and tool
/// setup (T-116). The text is "{program} stopped (exit code N): {last stderr line}" or
/// "... (exit code N) without a reply"; only the part before the first ':' is checked, so a
/// stderr line containing "(exit code 0)" cannot turn a failure into a success. `program` is a
/// file stem, so it has no ':'.
pub fn exited_cleanly(msg: &str) -> bool {
    let head = msg.split(':').next().unwrap_or(msg).trim_end();
    head.strip_suffix(" without a reply")
        .unwrap_or(head)
        .ends_with("(exit code 0)")
}

/// True when `error` is the idle-watchdog stop of the process started from `program`
/// (not a failure whose stderr happens to contain similar words). Used by the sandbox.
pub fn is_idle_stop(error: &str, program: &std::path::Path) -> bool {
    let stem = program
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "The tool".into());
    error.starts_with(&format!("{stem} sent nothing for "))
}

/// The failure line for a run that ended without a result: exit code plus the last
/// line the tool wrote to stderr.
fn exit_message(program: &str, status: Option<ExitStatus>, stderr: &[u8]) -> String {
    let code = status
        .and_then(|s| s.code())
        .map_or("unknown".to_string(), |c| c.to_string());
    let err = String::from_utf8_lossy(stderr);
    let last = err
        .lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty())
        .map(|l| super::shorten(l, 300));
    match last {
        Some(l) => format!("{program} stopped (exit code {code}): {l}"),
        None => format!("{program} stopped (exit code {code}) without a reply"),
    }
}

/// Variables a Claude Code session sets for the programs it starts: its id, the socket and token
/// it uses to talk to them, and the "this is a child session" flags. A hub started from inside such
/// a session (a dev app that an agent launched) inherits them, and every CLI the hub then starts
/// would claim to be a child of that session. The hub's CLIs are never children of another session,
/// so they are dropped from every spawn (T-104).
pub const PARENT_SESSION_ENV: &[&str] = &[
    "CLAUDECODE",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_CHILD_NOTES_DIR",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_AUTO_MODE_SERVER",
    "CLAUDE_PID",
];

/// Removes `PARENT_SESSION_ENV` from the hub's own environment, so nothing the hub starts (an agent
/// CLI, `gh`, git, an extension's CLI, a QA command) inherits another session's variables. Called
/// first thing in `run()`, before any thread exists, which is what makes `remove_var` sound (T-104).
pub fn scrub_parent_session_env() {
    for key in PARENT_SESSION_ENV {
        // SAFETY: called from the start of `run()`, before the hub creates any thread, so nothing
        // else can be reading or writing the process environment.
        unsafe { std::env::remove_var(key) };
    }
}

/// Removes `PARENT_SESSION_ENV` from a command's environment. Called by `spawn_in_job` before the
/// command's own `env_remove` and `env`, so a provider can still set one of them on purpose. The startup
/// scrub already empties these for the hub; this keeps an agent CLI clean if something sets one later.
fn drop_parent_session_env(command: &mut Command) {
    for key in PARENT_SESSION_ENV {
        command.env_remove(key);
    }
}

/// Variables every launch of `program` gets, whoever starts it (T-123). Antigravity's `agy`
/// starts its own background updater as a detached process with no console, and the updater
/// runs `agy --version`, which then opens a new console window: a Terminal window flashes on
/// screen. `AGY_CLI_DISABLE_AUTO_UPDATE=true` stops that updater (agy logs "Auto-update
/// disabled via environment variable"; `1` is not accepted). agy still updates itself when the
/// owner runs it outside the hub. Set only on that process, never in the owner's environment.
/// Called by `add_tool_env`.
fn tool_env(program: &Path) -> &'static [(&'static str, &'static str)] {
    let is_agy = program
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("agy"));
    if is_agy {
        &[("AGY_CLI_DISABLE_AUTO_UPDATE", "true")]
    } else {
        &[]
    }
}

/// Puts `tool_env` for `program` on `command` (T-123). The one place both launchers set it, so a
/// test of the command covers what reaches the process. Called by `spawn_in_job` and
/// `extensions::writer::run_cli`.
pub fn add_tool_env(command: &mut Command, program: &Path) {
    for (key, value) in tool_env(program) {
        command.env(key, value);
    }
}

/// Spawns suspended with no console window, puts the process in a new kill-on-close job,
/// then resumes it, so no grandchild can start outside the job.
fn spawn_in_job(cmd: &CliCommand) -> io::Result<(Job, Child)> {
    // Waits while the tool is being updated (T-132).
    let tool = crate::tools::gate::enter(&cmd.program, &cmd.args)?;
    let mut job = Job::new()?;
    job.hold(tool);
    let mut command = Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .current_dir(&cmd.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    drop_parent_session_env(&mut command);
    add_tool_env(&mut command, &cmd.program);
    for key in &cmd.env_remove {
        command.env_remove(key);
    }
    for (key, value) in &cmd.env {
        command.env(key, value);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};
        command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    if let Err(e) = job.assign(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e);
    }
    if let Err(e) = resume(child.id()) {
        job.terminate();
        let _ = child.wait();
        return Err(e);
    }
    Ok((job, child))
}

#[cfg(windows)]
pub(crate) use win::Job;
#[cfg(windows)]
use win::resume;

#[cfg(windows)]
mod win {
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::atomic::{AtomicBool, Ordering};

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_BASIC_PROCESS_ID_LIST, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JobObjectBasicProcessIdList, JobObjectExtendedLimitInformation, QueryInformationJobObject,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, OpenThread, PROCESS_SET_QUOTA, PROCESS_TERMINATE, ResumeThread, SuspendThread,
        THREAD_SUSPEND_RESUME,
    };

    /// A Windows Job Object with kill-on-close: closing the last handle kills every
    /// process in it, including when the hub itself dies. The flag says the owner holds it
    /// (`suspend`, T-094).
    /// Also keeps the tool's `gate::Use` until its processes are gone (T-132).
    pub struct Job(HANDLE, AtomicBool, Option<crate::tools::gate::Use>);

    // The handle is a kernel object id; the Win32 calls used on it are thread-safe.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        pub fn new() -> io::Result<Self> {
            // SAFETY: null attributes and name create an anonymous job.
            let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if handle.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job(handle, AtomicBool::new(false), None);
            // SAFETY: a zeroed limit struct is valid; only the kill-on-close flag is set.
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            // SAFETY: the pointer and size describe `info`, which outlives the call.
            let ok = unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const info).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }

        /// Counts the tool as in use for as long as this job exists.
        pub fn hold(&mut self, tool: Option<crate::tools::gate::Use>) {
            self.2 = tool;
        }

        pub fn assign(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are open for the duration of the call.
            let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        /// Puts a running process, by id, in the job (a terminal's shell, T-076: the pseudo console
        /// starts it, so there is no `Child` to give). Its later children join the job too.
        pub fn assign_pid(&self, pid: u32) -> io::Result<()> {
            // SAFETY: the handle is only used for this call and closed right after.
            let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: both handles are open for the duration of the call.
            let ok = unsafe { AssignProcessToJobObject(self.0, process) };
            let result = if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            };
            // SAFETY: opened above and not used after this.
            unsafe { CloseHandle(process) };
            result
        }

        /// Kills every process in the job. Harmless when the job is already empty.
        pub fn terminate(&self) {
            // SAFETY: the handle stays open until Drop.
            unsafe { TerminateJobObject(self.0, 1) };
        }

        /// Holds every process in the job: all their threads stop until `resume_all`. The run
        /// stays alive, and `terminate` still ends it. Does nothing when already held (T-094).
        pub fn suspend(&self) -> io::Result<()> {
            if self.1.swap(true, Ordering::SeqCst) {
                return Ok(());
            }
            // SAFETY: the handle is a valid thread handle for the call.
            let done = for_threads(&self.pids(), |t| unsafe {
                SuspendThread(t);
            });
            if let Err(e) = done {
                self.1.store(false, Ordering::SeqCst);
                return Err(e);
            }
            Ok(())
        }

        /// Lets a held job run again. Does nothing when it is not held (T-094).
        pub fn resume_all(&self) -> io::Result<()> {
            if !self.1.swap(false, Ordering::SeqCst) {
                return Ok(());
            }
            // SAFETY: the handle is a valid thread handle for the call.
            for_threads(&self.pids(), |t| unsafe {
                ResumeThread(t);
            })
        }

        /// True while `suspend` holds the job.
        pub fn is_suspended(&self) -> bool {
            self.1.load(Ordering::SeqCst)
        }

        /// The ids of the processes in the job now (T-063: their RAM). Read-only; empty when
        /// the list can't be read.
        pub fn pids(&self) -> Vec<u32> {
            let header = std::mem::offset_of!(JOBOBJECT_BASIC_PROCESS_ID_LIST, ProcessIdList);
            let word = size_of::<usize>();
            let mut room = 32usize;
            loop {
                // usize-aligned room for the header and `room` ids.
                let mut buf = vec![0usize; header.div_ceil(word) + room];
                let bytes = (buf.len() * word) as u32;
                // SAFETY: `buf` is `bytes` long, aligned for the struct, and outlives the call.
                let ok = unsafe {
                    QueryInformationJobObject(
                        self.0,
                        JobObjectBasicProcessIdList,
                        buf.as_mut_ptr().cast(),
                        bytes,
                        std::ptr::null_mut(),
                    )
                };
                // SAFETY: the buffer starts with the struct's header, filled or zeroed.
                let list = unsafe { &*buf.as_ptr().cast::<JOBOBJECT_BASIC_PROCESS_ID_LIST>() };
                let (assigned, listed) = (
                    list.NumberOfAssignedProcesses as usize,
                    list.NumberOfProcessIdsInList as usize,
                );
                if ok != 0 && listed >= assigned {
                    let ids = &buf[header.div_ceil(word)..][..listed.min(room)];
                    return ids.iter().map(|&id| id as u32).collect();
                }
                if assigned <= room || room >= 4096 {
                    return Vec::new();
                }
                room = assigned + 8;
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: closed exactly once; kill-on-close ends anything still running.
            unsafe { CloseHandle(self.0) };
        }
    }

    /// Runs `op` on an open handle of every thread that belongs to one of `pids`.
    fn for_threads(pids: &[u32], op: impl Fn(HANDLE)) -> io::Result<()> {
        // SAFETY: plain snapshot call; the handle is closed below.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a zeroed THREADENTRY32 with dwSize set is what Thread32First expects.
        let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        // SAFETY: `snap` is a valid snapshot and `entry` is initialised as required.
        let mut more = unsafe { Thread32First(snap, &mut entry) } != 0;
        while more {
            if pids.contains(&entry.th32OwnerProcessID) {
                // SAFETY: OpenThread returns null on failure, checked before use.
                let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if !thread.is_null() {
                    op(thread);
                    // SAFETY: valid thread handle, closed once.
                    unsafe { CloseHandle(thread) };
                }
            }
            // SAFETY: same snapshot and entry as above.
            more = unsafe { Thread32Next(snap, &mut entry) } != 0;
        }
        // SAFETY: closed exactly once.
        unsafe { CloseHandle(snap) };
        Ok(())
    }

    /// Resumes the threads of a process started with CREATE_SUSPENDED. `std` doesn't
    /// expose the main thread handle, so the threads are found with a Toolhelp snapshot.
    pub fn resume(pid: u32) -> io::Result<()> {
        // SAFETY: plain snapshot call; the handle is closed below.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: a zeroed THREADENTRY32 with dwSize set is what Thread32First expects.
        let mut entry: THREADENTRY32 = unsafe { std::mem::zeroed() };
        entry.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut resumed = 0;
        // SAFETY: `snap` is a valid snapshot and `entry` is initialised as required.
        let mut more = unsafe { Thread32First(snap, &mut entry) } != 0;
        while more {
            if entry.th32OwnerProcessID == pid {
                // SAFETY: OpenThread returns null on failure, checked before use.
                let thread = unsafe { OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID) };
                if !thread.is_null() {
                    // SAFETY: valid thread handle, closed right after.
                    unsafe {
                        ResumeThread(thread);
                        CloseHandle(thread);
                    }
                    resumed += 1;
                }
            }
            // SAFETY: same snapshot and entry as above.
            more = unsafe { Thread32Next(snap, &mut entry) } != 0;
        }
        // SAFETY: closed exactly once.
        unsafe { CloseHandle(snap) };
        if resumed == 0 {
            return Err(io::Error::other("couldn't resume the new process"));
        }
        Ok(())
    }
}

// The hub is Windows-only; this stand-in only keeps the crate building elsewhere.
#[cfg(not(windows))]
pub(crate) use other::Job;
#[cfg(not(windows))]
use other::resume;

#[cfg(not(windows))]
mod other {
    use std::io;
    use std::process::Child;

    use std::sync::atomic::{AtomicBool, Ordering};

    pub struct Job(AtomicBool, Option<crate::tools::gate::Use>);
    impl Job {
        pub fn new() -> io::Result<Self> {
            Ok(Job(AtomicBool::new(false), None))
        }
        pub fn hold(&mut self, tool: Option<crate::tools::gate::Use>) {
            self.1 = tool;
        }
        pub fn suspend(&self) -> io::Result<()> {
            self.0.store(true, Ordering::SeqCst);
            Ok(())
        }
        pub fn resume_all(&self) -> io::Result<()> {
            self.0.store(false, Ordering::SeqCst);
            Ok(())
        }
        pub fn is_suspended(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
        pub fn assign(&self, _child: &Child) -> io::Result<()> {
            Ok(())
        }
        pub fn terminate(&self) {}
        pub fn pids(&self) -> Vec<u32> {
            Vec::new()
        }
    }
    pub fn resume(_pid: u32) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// T-123: every agy the hub starts has its background updater (and its window) turned off;
    /// no other program gets the variable.
    #[test]
    fn only_agy_gets_its_updater_turned_off() {
        let off = [("AGY_CLI_DISABLE_AUTO_UPDATE", "true")];
        assert_eq!(tool_env(Path::new(r"C:\Users\u\.gemini\bin\agy.exe")), &off);
        assert_eq!(tool_env(Path::new("AGY.EXE")), &off);
        assert_eq!(tool_env(Path::new("agy")), &off);
        assert!(tool_env(Path::new(r"C:\Users\u\.local\bin\claude.exe")).is_empty());
        assert!(tool_env(Path::new("agy-helper.exe")).is_empty());
        assert!(tool_env(Path::new("codex.cmd")).is_empty());
    }

    /// T-123: the variable reaches the command the launchers build, for agy only.
    #[test]
    fn launchers_put_the_updater_switch_on_agy_only() {
        let env_of = |c: &Command| -> std::collections::HashMap<String, Option<String>> {
            c.get_envs()
                .map(|(k, v)| {
                    (
                        k.to_string_lossy().into_owned(),
                        v.map(|v| v.to_string_lossy().into_owned()),
                    )
                })
                .collect()
        };
        let agy = Path::new("C:/Users/u/.gemini/bin/agy.exe");
        let mut command = Command::new(agy);
        add_tool_env(&mut command, agy);
        assert_eq!(
            env_of(&command).get("AGY_CLI_DISABLE_AUTO_UPDATE"),
            Some(&Some("true".to_string()))
        );
        let claude = Path::new("claude.exe");
        let mut command = Command::new(claude);
        add_tool_env(&mut command, claude);
        assert!(env_of(&command).is_empty());
    }

    /// T-104: a hub started inside a Claude Code session must not pass that session on to its CLIs.
    #[test]
    fn spawns_drop_the_parent_session_variables() {
        let mut command = Command::new("cli");
        command.env("KEEP_ME", "1");
        drop_parent_session_env(&mut command);
        let envs: std::collections::HashMap<_, _> = command
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().into_owned(),
                    v.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for key in PARENT_SESSION_ENV {
            assert_eq!(envs.get(*key), Some(&None), "{key} must be removed");
        }
        assert_eq!(envs.get("KEEP_ME"), Some(&Some("1".to_string())));
        assert!(PARENT_SESSION_ENV.contains(&"CLAUDE_CODE_MESSAGING_SOCKET"));
    }

    /// T-126: a command that leaves a process behind holding its output pipe (a server started
    /// with `start /b`) still ends when the command itself exits, not when the leftover does.
    #[cfg(windows)]
    #[test]
    fn a_leftover_process_holding_the_pipe_does_not_hold_the_run() {
        let cmd = CliCommand {
            program: "cmd.exe".into(),
            args: vec![
                "/c".into(),
                "start /b ping -n 30 127.0.0.1 >nul & echo hi".into(),
            ],
            cwd: std::env::temp_dir(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };
        let parser: LineParser = Box::new(|l: &str| {
            vec![ProviderEvent::TextDelta {
                text: l.to_string(),
            }]
        });
        let started = Instant::now();
        let task = start(cmd, parser, Limits::default()).unwrap();
        let mut text = String::new();
        let end = loop {
            match task.events.recv_timeout(Duration::from_secs(15)) {
                Ok(ProviderEvent::TextDelta { text: t }) => text.push_str(&t),
                Ok(e) if e.is_terminal() => break Some(e),
                Ok(_) => {}
                Err(_) => break None,
            }
        };
        assert!(end.is_some(), "the run never ended");
        assert!(text.contains("hi"), "{text:?}");
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "ended only after {:?}",
            started.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn cancelling_ends_a_long_step_at_once() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            flag.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let r = run_collect_cancellable(
            std::path::Path::new("cmd.exe"),
            vec!["/c".into(), "ping -n 30 127.0.0.1 >nul".into()],
            Duration::from_secs(60),
            "a long step",
            &cancel,
        );
        assert_eq!(r.err().as_deref(), Some("a long step was stopped"));
        assert!(started.elapsed() < Duration::from_secs(5));

        let cancel = AtomicBool::new(true);
        let cmd = CliCommand {
            program: "cmd.exe".into(),
            args: vec!["/c".into(), "ping -n 30 127.0.0.1 >nul".into()],
            cwd: std::env::temp_dir(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };
        let started = Instant::now();
        let r = run_keeping_job_cancellable(cmd, Duration::from_secs(60), "a start", &cancel);
        assert_eq!(r.err().as_deref(), Some("a start was stopped"));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn oversized_lines_are_dropped_and_reading_continues() {
        let mut data = vec![b'x'; 1000];
        data.extend_from_slice(b"\nok\nlast");
        let mut r = io::Cursor::new(data);
        assert_eq!(read_capped_line(&mut r, 100, false).unwrap(), Some(vec![]));
        assert_eq!(
            read_capped_line(&mut r, 100, false).unwrap(),
            Some(b"ok".to_vec())
        );
        assert_eq!(
            read_capped_line(&mut r, 100, false).unwrap(),
            Some(b"last".to_vec())
        );
        assert_eq!(read_capped_line(&mut r, 100, false).unwrap(), None);

        // Command output keeps the start of a long line.
        let mut r = io::Cursor::new([vec![b'y'; 1000], b"\nok".to_vec()].concat());
        assert_eq!(
            read_capped_line(&mut r, 100, true).unwrap(),
            Some(vec![b'y'; 100])
        );
        assert_eq!(
            read_capped_line(&mut r, 100, true).unwrap(),
            Some(b"ok".to_vec())
        );
    }

    fn system32(exe: &str) -> PathBuf {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        PathBuf::from(root).join("System32").join(exe)
    }

    /// `cmd /c <words>`; words must not contain spaces (std quotes those for C runtimes).
    fn cmd(words: &[&str]) -> CliCommand {
        let mut args: Vec<OsString> = vec!["/c".into()];
        args.extend(words.iter().map(OsString::from));
        CliCommand {
            program: system32("cmd.exe"),
            args,
            cwd: std::env::temp_dir(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        }
    }

    fn ping() -> String {
        system32("PING.EXE").display().to_string()
    }

    /// Emits the line "ready" as text and "done" as Done; ignores everything else.
    fn parser() -> LineParser {
        Box::new(|line| match line {
            "ready" => vec![ProviderEvent::TextDelta {
                text: "ready".into(),
            }],
            "done" => vec![ProviderEvent::Done {
                response: "done".into(),
            }],
            _ => vec![],
        })
    }

    fn collect(task: &RunningTask, within: Duration) -> Vec<ProviderEvent> {
        let deadline = Instant::now() + within;
        let mut out = Vec::new();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match task.events.recv_timeout(left) {
                Ok(e) => out.push(e),
                Err(mpsc::RecvTimeoutError::Disconnected) => return out,
                Err(mpsc::RecvTimeoutError::Timeout) => panic!("stream still open: {out:?}"),
            }
        }
    }

    #[test]
    fn cancel_kills_the_whole_tree() {
        // ping is a grandchild holding the stdout pipe: the stream can only end quickly
        // if it died too, not just cmd.
        let p = ping();
        let task = start(
            cmd(&["echo", "ready&", &p, "-n", "60", "127.0.0.1"]),
            parser(),
            Limits::default(),
        )
        .unwrap();
        let first = task.events.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(
            first,
            ProviderEvent::TextDelta {
                text: "ready".into()
            }
        );
        task.cancel();
        let rest = collect(&task, Duration::from_secs(5));
        assert_eq!(rest, vec![ProviderEvent::Cancelled]);
    }

    #[test]
    fn dropping_the_job_kills_the_tree() {
        let p = ping();
        let (job, mut child) = spawn_in_job(&cmd(&[&p, "-n", "60", "127.0.0.1"])).unwrap();
        let mut out = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let mut sink = Vec::new();
            let _ = out.read_to_end(&mut sink);
            let _ = tx.send(());
        });
        drop(job);
        rx.recv_timeout(Duration::from_secs(5))
            .expect("pipe still open: a process survived the job");
        let _ = child.wait();
    }

    #[test]
    fn a_suspended_job_stops_running_until_it_is_resumed() {
        // ping prints a line a second; the lines counted stop while the job is held.
        let p = ping();
        let (job, mut child) = spawn_in_job(&cmd(&[&p, "-n", "30", "127.0.0.1"])).unwrap();
        let out = child.stdout.take().unwrap();
        let lines = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&lines);
        thread::spawn(move || {
            for line in BufReader::new(out).lines() {
                if line.is_err() {
                    break;
                }
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        let count = || lines.load(Ordering::SeqCst);
        let wait_for = |what: &str, ok: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while !ok() {
                assert!(Instant::now() < deadline, "timed out waiting for {what}");
                thread::sleep(Duration::from_millis(50));
            }
        };
        wait_for("the first lines", &|| count() >= 2);

        job.suspend().unwrap();
        assert!(job.is_suspended());
        job.suspend().unwrap(); // holding twice changes nothing
        thread::sleep(Duration::from_millis(400)); // a line already on its way may still land
        let held_at = count();
        thread::sleep(Duration::from_millis(2500));
        assert_eq!(count(), held_at, "the job printed while it was held");

        job.resume_all().unwrap();
        assert!(!job.is_suspended());
        job.resume_all().unwrap(); // letting go twice changes nothing
        wait_for("output after resuming", &|| count() > held_at);

        job.terminate();
        let _ = child.wait();
    }

    #[test]
    fn a_held_job_can_still_be_terminated() {
        let p = ping();
        let (job, mut child) = spawn_in_job(&cmd(&[&p, "-n", "30", "127.0.0.1"])).unwrap();
        job.suspend().unwrap();
        job.terminate();
        let deadline = Instant::now() + Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(Instant::now() < deadline, "the held process survived");
            thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn stdin_reaches_the_process() {
        let task = start(
            CliCommand {
                program: system32("sort.exe"),
                args: Vec::new(),
                cwd: std::env::temp_dir(),
                stdin: b"ready\r\ndone\r\n".to_vec(),
                env_remove: Vec::new(),
                env: Vec::new(),
            },
            parser(),
            Limits::default(),
        )
        .unwrap();
        let events = collect(&task, Duration::from_secs(10));
        assert_eq!(
            events,
            vec![ProviderEvent::Done {
                response: "done".into()
            },],
            "sort puts done before ready, and nothing follows the terminal event"
        );
    }

    #[test]
    fn worker_env_reaches_only_the_child() {
        let mut c = cmd(&["if", "\"%HUB_WORKER_TEST%\"==\"yes\"", "echo", "done"]);
        c.env = vec![("HUB_WORKER_TEST".into(), "yes".into())];
        let task = start(c, parser(), Limits::default()).unwrap();
        let events = collect(&task, Duration::from_secs(10));
        assert!(
            matches!(events.as_slice(), [ProviderEvent::Done { .. }]),
            "{events:?}"
        );
        assert!(std::env::var_os("HUB_WORKER_TEST").is_none());
    }

    #[test]
    fn exit_without_a_result_fails_with_code_and_stderr() {
        let task = start(
            cmd(&["echo", "oops", "1>&2&", "exit", "/b", "3"]),
            parser(),
            Limits::default(),
        )
        .unwrap();
        let events = collect(&task, Duration::from_secs(10));
        match events.as_slice() {
            [ProviderEvent::Failed { error }] => {
                assert!(error.contains("exit code 3"), "{error}");
                assert!(error.contains("oops"), "{error}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn idle_runs_are_stopped() {
        let p = ping();
        let task = start(
            cmd(&["echo", "ready&", &p, "-n", "60", "127.0.0.1", ">nul"]),
            parser(),
            Limits {
                idle: Duration::from_millis(800),
                grace: Duration::from_secs(10),
                raw_lines: false,
                stderr_lines: false,
            },
        )
        .unwrap();
        let events = collect(&task, Duration::from_secs(8));
        assert!(matches!(
            events.first(),
            Some(ProviderEvent::TextDelta { .. })
        ));
        assert!(
            matches!(events.last(), Some(ProviderEvent::Failed { error }) if error.contains("sent nothing")),
            "{events:?}"
        );
    }

    #[test]
    fn a_tool_that_lingers_after_its_reply_is_closed() {
        let p = ping();
        let task = start(
            cmd(&["echo", "done&", &p, "-n", "60", "127.0.0.1", ">nul"]),
            parser(),
            Limits {
                idle: Duration::from_secs(60),
                grace: Duration::from_millis(500),
                raw_lines: false,
                stderr_lines: false,
            },
        )
        .unwrap();
        let events = collect(&task, Duration::from_secs(6));
        assert_eq!(
            events,
            vec![ProviderEvent::Done {
                response: "done".into()
            }]
        );
    }

    // ---- interactive runs (T-055): a fake CLI written in Node that speaks the part of the
    // stream-json protocol the hub uses, so no model is called.

    /// Modes: "tasks" lists one task, replies, then waits; a line containing `stop_task`
    /// clears the list. "plain" replies and nothing else. "late" lists a task, replies, then
    /// clears the list at once. "followup" lists a task, replies, then a moment later clears
    /// the list and answers in a turn of its own, as the CLI does when a background subagent
    /// ends (T-100). The script exits when its stdin closes.
    const FAKE_CLI: &str = r#"
const mode = process.argv[2];
const out = (o) => process.stdout.write(JSON.stringify(o) + "\n");
const tasks = (list) => out({ type: "system", subtype: "background_tasks_changed", tasks: list });
let buf = "", first = true;
process.stdin.on("data", (d) => {
  buf += d;
  let i;
  while ((i = buf.indexOf("\n")) >= 0) {
    const line = buf.slice(0, i);
    buf = buf.slice(i + 1);
    if (first) {
      first = false;
      if (mode !== "plain") tasks([{ task_id: "t1", task_type: "local_bash", description: "sleep" }]);
      out({ type: "result", subtype: "success" });
      if (mode === "late") tasks([]);
      // T-126: the next turn opens with init at once, then its first token comes well after
      // FOLLOW_UP_GRACE (2 s in tests), as with a slow model.
      if (mode === "slowfollow")
        setTimeout(() => {
          tasks([]);
          out({ type: "system", subtype: "init" });
          setTimeout(() => {
            out({ type: "text", text: "follow" });
            out({ type: "result", subtype: "success" });
          }, 3500);
        }, 300);
      // T-126: an older CLI without the init: the turn may start within FOLLOW_UP_GRACE...
      if (mode === "noinitfollow")
        setTimeout(() => {
          tasks([]);
          setTimeout(() => {
            out({ type: "text", text: "follow" });
            out({ type: "result", subtype: "success" });
          }, 1000);
        }, 300);
      // T-126: the next turn's init, then the CLI exits without the turn.
      if (mode === "initonly")
        setTimeout(() => {
          tasks([]);
          out({ type: "system", subtype: "init" });
        }, 300);
      // ...and a CLI that never starts it (stuck) is ended after FOLLOW_UP_GRACE.
      if (mode === "stuckfollow") {
        setTimeout(() => tasks([]), 300);
        setInterval(() => {}, 1000); // hung: stays up after its input closes
      }
      if (mode === "followup")
        setTimeout(() => {
          tasks([]);
          out({ type: "text", text: "follow" });
          out({ type: "result", subtype: "success" });
        }, 300);
      // T-126: a background subagent's own command ends: an empty list, the subagent listed
      // again at once as it wakes, its answer a while later, then the CLI's own next turn. Like
      // the real CLI, it exits as soon as its input closes.
      if (mode === "relist") {
        process.stdin.on("end", () => process.exit(0));
        setTimeout(() => {
          tasks([]);
          tasks([{ task_id: "a1", task_type: "local_agent", description: "worker" }]);
          setTimeout(() => {
            tasks([]);
            out({ type: "system", subtype: "init" });
            out({ type: "text", text: "follow" });
            out({ type: "result", subtype: "success" });
          }, 1500);
        }, 300);
      }
    } else if (line.includes("stop_task")) {
      tasks([]);
    }
  }
});
"#;

    fn fake_cli(name: &str, mode: &str) -> (CliCommand, PathBuf) {
        let script = std::env::temp_dir().join(format!(
            "central-hub-fake-cli-{}-{name}.cjs",
            std::process::id()
        ));
        std::fs::write(&script, FAKE_CLI).unwrap();
        let cmd = CliCommand {
            program: "node".into(),
            args: vec![script.clone().into_os_string(), mode.into()],
            cwd: std::env::temp_dir(),
            stdin: b"go\n".to_vec(),
            env_remove: Vec::new(),
            env: Vec::new(),
        };
        (cmd, script)
    }

    fn fake_parser() -> LineParser {
        Box::new(|line| {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            if v["subtype"] == "background_tasks_changed" {
                let tasks = v["tasks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| crate::providers::BackgroundTask {
                        id: t["task_id"].as_str().unwrap().into(),
                        kind: t["task_type"].as_str().unwrap_or_default().into(),
                        description: t["description"].as_str().unwrap_or_default().into(),
                        status: "running".into(),
                        started_ms: 0,
                        output_file: None,
                    })
                    .collect();
                vec![ProviderEvent::BackgroundTasks { tasks }]
            } else if v["subtype"] == "init" {
                vec![ProviderEvent::Started {
                    model: String::new(),
                    session_id: String::new(),
                }]
            } else if v["type"] == "text" {
                vec![ProviderEvent::TextDelta {
                    text: v["text"].as_str().unwrap_or_default().into(),
                }]
            } else if v["type"] == "result" {
                vec![ProviderEvent::Done {
                    response: "ok".into(),
                }]
            } else {
                Vec::new()
            }
        })
    }

    fn fast() -> Limits {
        Limits {
            idle: Duration::from_secs(60),
            grace: Duration::from_millis(400),
            raw_lines: false,
            stderr_lines: false,
        }
    }

    fn recv(task: &RunningTask) -> Result<ProviderEvent, mpsc::RecvTimeoutError> {
        task.events.recv_timeout(Duration::from_secs(15))
    }

    fn one_task() -> ProviderEvent {
        ProviderEvent::BackgroundTasks {
            tasks: vec![crate::providers::BackgroundTask {
                id: "t1".into(),
                kind: "local_bash".into(),
                description: "sleep".into(),
                status: "running".into(),
                started_ms: 0,
                output_file: None,
            }],
        }
    }

    fn no_tasks() -> ProviderEvent {
        ProviderEvent::BackgroundTasks { tasks: Vec::new() }
    }

    fn done() -> ProviderEvent {
        ProviderEvent::Done {
            response: "ok".into(),
        }
    }

    const STOP_T1: &str = r#"{"type":"control_request","request_id":"s1","request":{"subtype":"stop_task","task_id":"t1"}}"#;

    #[cfg(windows)]
    #[test]
    fn an_interactive_run_outlives_its_reply_while_a_task_runs_and_stops_on_request() {
        let (cmd, script) = fake_cli("stop", "tasks");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        let control = task.control().expect("an interactive run has a control");

        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());

        // Well past the 400 ms grace: the run is still there because a task is running.
        thread::sleep(Duration::from_millis(1500));
        assert!(matches!(
            task.events.try_recv(),
            Err(mpsc::TryRecvError::Empty)
        ));
        assert!(control.is_open());
        assert!(control.tasks_active());

        control.send_line(STOP_T1).unwrap();
        assert_eq!(recv(&task).unwrap(), no_tasks());
        // The last task is gone, so the input closes, the CLI exits and the stream ends.
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(!control.is_open());
        assert!(control.send_line(STOP_T1).is_err());
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn a_steerable_run_takes_messages_but_ends_with_its_reply() {
        // The same CLI as above, whose background task keeps an interactive run up.
        let (cmd, script) = fake_cli("steerable", "tasks");
        let task = start_steerable(cmd, fake_parser(), fast()).unwrap();
        let control = task.control().expect("a message can reach it");
        assert!(control.is_open());
        let events = collect(&task, Duration::from_secs(10));
        assert!(events.contains(&done()));
        assert!(!control.is_open());
        let _ = std::fs::remove_file(script);
    }

    /// T-126: after the last background task ends past the reply, the CLI's own next turn opens
    /// with `init` at once, but its first token may come long after (the model reads the task's
    /// result first), here after `FOLLOW_UP_GRACE`. The init counts as the turn's start, so the
    /// run waits for the answer instead of ending the process and losing it.
    #[cfg(windows)]
    #[test]
    fn a_slow_follow_up_turn_after_the_last_task_is_not_cut_off() {
        let (cmd, script) = fake_cli("slowfollow", "slowfollow");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            recv(&task).unwrap(),
            ProviderEvent::Started { .. }
        ));
        assert_eq!(
            recv(&task).unwrap(),
            ProviderEvent::TextDelta {
                text: "follow".into()
            }
        );
        assert_eq!(recv(&task).unwrap(), done());
        // Its input is closed, so the CLI exits by itself once that turn is done.
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_file(script);
    }

    /// T-126: the empty list a waking subagent's CLI sends just before listing it again does not
    /// close the input (the CLI would exit and kill the subagent); the subagent's answer and the
    /// CLI's next turn still come, and the input closes once the list stays empty.
    #[cfg(windows)]
    #[test]
    fn a_subagent_listed_again_at_once_keeps_the_run_up() {
        let (cmd, script) = fake_cli("relist", "relist");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            recv(&task).unwrap(),
            ProviderEvent::BackgroundTasks { tasks } if tasks.len() == 1 && tasks[0].id == "a1"
        ));
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            recv(&task).unwrap(),
            ProviderEvent::Started { .. }
        ));
        assert_eq!(
            recv(&task).unwrap(),
            ProviderEvent::TextDelta {
                text: "follow".into()
            }
        );
        assert_eq!(recv(&task).unwrap(), done());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_file(script);
    }

    /// T-126: a CLI without the follow-up `init` still gets its next turn within
    /// `FOLLOW_UP_GRACE`, past the normal `grace`.
    #[cfg(windows)]
    #[test]
    fn a_follow_up_turn_without_init_within_the_follow_up_grace_is_kept() {
        let (cmd, script) = fake_cli("noinitfollow", "noinitfollow");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert_eq!(
            recv(&task).unwrap(),
            ProviderEvent::TextDelta {
                text: "follow".into()
            }
        );
        assert_eq!(recv(&task).unwrap(), done());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_file(script);
    }

    /// T-126: a follow-up `init` with no turn after it, then the CLI exits: the chat saw no turn,
    /// so the run ends without a `Failed` ("stopped without a reply") on a finished chat.
    #[cfg(windows)]
    #[test]
    fn a_follow_up_init_without_a_turn_ends_quietly() {
        let (cmd, script) = fake_cli("initonly", "initonly");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            recv(&task).unwrap(),
            ProviderEvent::Started { .. }
        ));
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_file(script);
    }

    /// T-126: a CLI that never starts its next turn (and never exits) is ended once
    /// `FOLLOW_UP_GRACE` has passed, with no event after the cleared list.
    #[cfg(windows)]
    #[test]
    fn a_follow_up_turn_that_never_starts_is_ended_after_the_follow_up_grace() {
        let (cmd, script) = fake_cli("stuckfollow", "stuckfollow");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        let cleared = Instant::now();
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let waited = cleared.elapsed();
        assert!(
            waited >= Duration::from_millis(1900) && waited < Duration::from_secs(8),
            "ended after {waited:?}"
        );
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn an_interactive_run_without_tasks_ends_like_a_one_shot_run() {
        let (cmd, script) = fake_cli("plain", "plain");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        let control = task.control().unwrap();
        assert_eq!(recv(&task).unwrap(), done());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(!control.is_open());
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn cancelling_while_a_task_runs_ends_the_process_and_clears_the_list() {
        let (cmd, script) = fake_cli("cancel", "tasks");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        let control = task.control().unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());

        task.cancel();
        // The tasks died with the process, so the list is cleared before the stream ends.
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(!control.is_open());
        assert!(!control.tasks_active());
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn a_one_shot_run_still_ignores_everything_after_its_reply() {
        let (cmd, script) = fake_cli("oneshot", "late");
        let task = start(cmd, fake_parser(), fast()).unwrap();
        assert!(task.control().is_none());
        let events = collect(&task, Duration::from_secs(10));
        // The list that came before the reply is kept; the one after it is dropped.
        assert_eq!(events, vec![one_task(), done()]);
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn killing_through_the_control_ends_a_run_that_waits_on_tasks() {
        let (cmd, script) = fake_cli("kill", "tasks");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        let control = task.control().unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());

        // The registry keeps only the control, not the task, once the reply is done.
        control.kill();
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(!control.is_open());
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn the_clis_own_next_turn_after_a_task_ends_is_forwarded() {
        let (cmd, script) = fake_cli("followup", "followup");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        // The subagent ended and the agent answers it: that turn reaches the chat with its end.
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert_eq!(
            recv(&task).unwrap(),
            ProviderEvent::TextDelta {
                text: "follow".into()
            }
        );
        assert_eq!(recv(&task).unwrap(), done());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn a_one_shot_run_drops_a_turn_after_its_reply() {
        let (cmd, script) = fake_cli("oneshot-followup", "followup");
        let task = start(cmd, fake_parser(), fast()).unwrap();
        let events = collect(&task, Duration::from_secs(10));
        assert_eq!(events, vec![one_task(), done()]);
        let _ = std::fs::remove_file(script);
    }

    #[cfg(windows)]
    #[test]
    fn grace_starts_when_the_last_task_ends_after_the_reply() {
        let (cmd, script) = fake_cli("late", "late");
        let task = start_interactive(cmd, fake_parser(), fast()).unwrap();
        assert_eq!(recv(&task).unwrap(), one_task());
        assert_eq!(recv(&task).unwrap(), done());
        // The CLI clears its own list right after replying: the run closes its input and ends.
        assert_eq!(recv(&task).unwrap(), no_tasks());
        assert!(matches!(
            task.events.recv_timeout(Duration::from_secs(10)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        let _ = std::fs::remove_file(script);
    }
}
