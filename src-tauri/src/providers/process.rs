//! Runs an agent CLI as a child process inside its own Windows Job Object (T-010).
//! Called by `claude_cli` and `antigravity`; their pure line parsers turn stdout into
//! `ProviderEvent`s. The job has kill-on-close, so Stop, the end of a run, or a hub crash
//! kills the whole process tree (node, MCP servers, shells), never just the top process.

use std::ffi::OsString;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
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
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(30 * 60),
            grace: Duration::from_secs(10),
            raw_lines: false,
        }
    }
}

/// Keep this much of stderr for the failure message.
const STDERR_CAP: usize = 4096;

/// Starts `cmd` in a fresh job and streams parsed events. The stream always ends with
/// exactly one of `Done`, `Failed` or `Cancelled`. `cancel` terminates the whole job.
pub fn start(cmd: CliCommand, parse: LineParser, limits: Limits) -> io::Result<RunningTask> {
    start_with_hold(cmd, parse, limits, None)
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
    let (job, mut child) = spawn_in_job(&cmd)?;
    let job = Arc::new(job);

    let mut stdin = child.stdin.take();
    let input = cmd.stdin;
    thread::spawn(move || {
        if let Some(pipe) = stdin.as_mut() {
            let _ = pipe.write_all(&input);
        }
        drop(stdin); // EOF: the CLI reads the whole prompt, then starts
    });

    let stderr_tail = Arc::new(Mutex::new(Vec::new()));
    let stderr_thread = child.stderr.take().map(|mut pipe| {
        let tail = Arc::clone(&stderr_tail);
        thread::spawn(move || {
            let mut buf = [0u8; 1024];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 {
                    break;
                }
                let mut t = tail.lock().unwrap_or_else(|e| e.into_inner());
                t.extend_from_slice(&buf[..n]);
                if t.len() > STDERR_CAP {
                    let cut = t.len() - STDERR_CAP;
                    t.drain(..cut);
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
        hold,
    });
    spawn_watchdog(Arc::clone(&watch), Arc::clone(&job), limits);

    let (tx, rx) = mpsc::channel();
    let stdout = child.stdout.take();
    let program = cmd
        .program
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "The tool".into());
    let run_job = Arc::clone(&job);
    let run_watch = Arc::clone(&watch);
    let mut parse = parse;
    thread::spawn(move || {
        let job = run_job;
        let watch = run_watch;
        let mut ended = false;
        if let Some(out) = stdout {
            let mut reader = BufReader::new(out);
            while let Ok(Some(bytes)) = read_capped_line(&mut reader, MAX_LINE) {
                *watch.last_output.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
                if ended {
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
                    let terminal = event.is_terminal();
                    if tx.send(event).is_err() {
                        job.terminate(); // nobody is listening any more
                    }
                    if terminal {
                        ended = true;
                        *watch.finished_at.lock().unwrap_or_else(|e| e.into_inner()) =
                            Some(Instant::now());
                        break;
                    }
                }
            }
        }
        let status = child.wait();
        watch.exited.store(true, Ordering::SeqCst);
        job.terminate(); // anything the run started and left behind
        if let Some(t) = stderr_thread {
            let _ = t.join();
        }
        if !ended {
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
    Ok(RunningTask::new(
        rx,
        Box::new(move || {
            watch.cancelled.store(true, Ordering::SeqCst);
            job.terminate();
        }),
    )
    .with_job(held))
}

struct Watch {
    cancelled: AtomicBool,
    timed_out: AtomicBool,
    exited: AtomicBool,
    last_output: Mutex<Instant>,
    /// When the parser reported the reply done or failed.
    finished_at: Mutex<Option<Instant>>,
    /// Approval requests the run is waiting on; while above zero the run isn't idle.
    hold: Option<Arc<std::sync::atomic::AtomicUsize>>,
}

/// Enforces `Limits` until the process exits: no output for `idle`, or still running
/// `grace` after the reply ended, terminates the job.
/// Longest stdout line kept; a longer one is drained to its newline and dropped.
const MAX_LINE: usize = 256 * 1024;

/// Reads one line without its `\n`. Lines over `max` bytes are discarded (returned empty)
/// after draining to the newline, so memory stays bounded. `None` at end of stream.
fn read_capped_line<R: BufRead>(r: &mut R, max: usize) -> io::Result<Option<Vec<u8>>> {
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
                line = Vec::new();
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
fn spawn_watchdog(watch: Arc<Watch>, job: Arc<Job>, limits: Limits) {
    let tick = (limits.idle.min(limits.grace) / 4)
        .clamp(Duration::from_millis(20), Duration::from_secs(1));
    thread::spawn(move || {
        while !watch.exited.load(Ordering::SeqCst) {
            thread::sleep(tick);
            let finished = *watch.finished_at.lock().unwrap_or_else(|e| e.into_inner());
            if finished.is_some_and(|t| t.elapsed() >= limits.grace) {
                job.terminate();
                return;
            }
            if watch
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
    let parser: LineParser = Box::new(|line: &str| {
        vec![ProviderEvent::TextDelta {
            text: line.to_string(),
        }]
    });
    let limits = Limits {
        idle: timeout,
        grace: Duration::from_secs(2),
        raw_lines: true,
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
        Some(e) if is_idle_stop(&e, program) => Err(format!("Timed out waiting for {what}.")),
        Some(e) if !e.contains("(exit code 0)") => Err(e),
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

/// Spawns suspended with no console window, puts the process in a new kill-on-close job,
/// then resumes it, so no grandchild can start outside the job.
fn spawn_in_job(cmd: &CliCommand) -> io::Result<(Job, Child)> {
    let job = Job::new()?;
    let mut command = Command::new(&cmd.program);
    command
        .args(&cmd.args)
        .current_dir(&cmd.cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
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
    use windows_sys::Win32::System::Threading::{OpenThread, ResumeThread, THREAD_SUSPEND_RESUME};

    /// A Windows Job Object with kill-on-close: closing the last handle kills every
    /// process in it, including when the hub itself dies.
    pub struct Job(HANDLE);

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
            let job = Job(handle);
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

        pub fn assign(&self, child: &Child) -> io::Result<()> {
            // SAFETY: both handles are open for the duration of the call.
            let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }

        /// Kills every process in the job. Harmless when the job is already empty.
        pub fn terminate(&self) {
            // SAFETY: the handle stays open until Drop.
            unsafe { TerminateJobObject(self.0, 1) };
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

    pub struct Job;
    impl Job {
        pub fn new() -> io::Result<Self> {
            Ok(Job)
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
        assert_eq!(read_capped_line(&mut r, 100).unwrap(), Some(vec![]));
        assert_eq!(read_capped_line(&mut r, 100).unwrap(), Some(b"ok".to_vec()));
        assert_eq!(
            read_capped_line(&mut r, 100).unwrap(),
            Some(b"last".to_vec())
        );
        assert_eq!(read_capped_line(&mut r, 100).unwrap(), None);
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
}
