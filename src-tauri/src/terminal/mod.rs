//! The terminal artifact's shells (T-076): one real shell per terminal artifact, on a pseudo
//! console (ConPTY through `portable-pty`), driven only by what the owner types in that artifact.
//!
//! Rules (T-076): nothing starts by itself (a shell exists only after `terminal_open`); shells
//! stay alive while their tab is hidden; closing the artifact kills its shell and everything it started;
//! quitting the app kills all shells (`TerminalState::kill_all`, called on `RunEvent::Exit`).
//! No agent tool reaches this module: the only callers are the commands below, which the page
//! invokes from the owner's keystrokes.

pub(crate) mod procs;
mod utf8;

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use utf8::Utf8Splitter;

/// Output is coalesced for this long (or until `BATCH_MAX` bytes) before it is sent to the page,
/// so a flood of output becomes a few big events instead of thousands of small ones.
const BATCH_WINDOW: Duration = Duration::from_millis(8);
const BATCH_MAX: usize = 64 * 1024;
const READ_CHUNK: usize = 16 * 1024;
/// How often an idle session checks whether its shell has ended.
const EXIT_POLL: Duration = Duration::from_millis(150);
/// The most one `terminal_write` may carry (a big paste), in bytes.
const WRITE_MAX: usize = 4 * 1024 * 1024;
const ID_MAX: usize = 64;

/// What a session reports to the page.
#[derive(Debug, Clone, PartialEq)]
pub enum TermEvent {
    Output(String),
    Exit(i32),
}

type Sink = Arc<dyn Fn(TermEvent) + Send + Sync>;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TerminalInfo {
    /// A friendly name for the panel bar ("PowerShell", "Command Prompt").
    pub shell: String,
    /// The folder the shell was started in (it is not tracked after the owner runs `cd`).
    pub cwd: String,
}

#[derive(Serialize, Clone)]
struct OutputPayload<'a> {
    id: &'a str,
    data: String,
}

#[derive(Serialize, Clone)]
struct ExitPayload<'a> {
    id: &'a str,
    code: i32,
}

/// Which program to start and how it is named in the panel bar.
#[derive(Debug, Clone, PartialEq)]
pub struct ShellSpec {
    pub program: String,
    pub args: Vec<String>,
    pub label: String,
}

/// Session ids come from the page: short, plain and never a path or a command.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= ID_MAX
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn check_id(id: &str) -> Result<(), String> {
    if valid_id(id) {
        Ok(())
    } else {
        Err("Invalid terminal id.".into())
    }
}

fn find_on_path(path_var: &OsStr, file: &str) -> Option<PathBuf> {
    std::env::split_paths(path_var)
        .map(|dir| dir.join(file))
        .find(|p| p.is_file())
}

/// PowerShell 7 (`pwsh`), else Windows PowerShell, else the command prompt.
pub fn pick_shell(path_var: &OsStr, comspec: Option<&OsStr>) -> ShellSpec {
    for exe in ["pwsh.exe", "powershell.exe"] {
        if let Some(p) = find_on_path(path_var, exe) {
            return ShellSpec {
                program: p.to_string_lossy().into_owned(),
                args: vec!["-NoLogo".into()],
                label: "PowerShell".into(),
            };
        }
    }
    ShellSpec {
        program: comspec
            .map(|c| c.to_string_lossy().into_owned())
            .unwrap_or_else(|| "cmd.exe".into()),
        args: Vec::new(),
        label: "Command Prompt".into(),
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
}

/// The folder to start in: the requested one if it is an existing directory, else the home folder.
pub fn resolve_cwd(requested: Option<&str>, home: Option<&Path>) -> PathBuf {
    if let Some(r) = requested.map(str::trim).filter(|r| !r.is_empty()) {
        let p = Path::new(r);
        if p.is_dir() {
            return p.to_path_buf();
        }
    }
    home.map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

pub struct Session {
    master: Mutex<Box<dyn MasterPty + Send>>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    pid: Option<u32>,
    /// The shell and everything it starts live in this job, so closing the tab (or the hub dying
    /// without running `kill_all`) ends them all. `None` if Windows refused the assignment (for
    /// example the hub itself runs in a job that forbids it): `kill` then walks the process tree.
    #[cfg(windows)]
    job: Option<crate::providers::process::Job>,
    closed: Arc<AtomicBool>,
    pub info: TerminalInfo,
}

impl Session {
    /// Starts `spec` in `cwd` on a new pseudo console and begins streaming its output to `sink`.
    pub fn spawn(
        spec: &ShellSpec,
        cwd: &Path,
        cols: u16,
        rows: u16,
        sink: Sink,
    ) -> Result<Session, String> {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: rows.clamp(1, 500),
                cols: cols.clamp(1, 500),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Could not open a terminal: {e}"))?;
        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        cmd.cwd(cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        let child = pair
            .slave
            .spawn_command(cmd)
            .map_err(|e| format!("Could not start {}: {e}", spec.label))?;
        // The slave end is only needed to start the shell.
        drop(pair.slave);
        let pid = child.process_id();
        let reader = pair
            .master
            .try_clone_reader()
            .map_err(|e| format!("Could not read the terminal: {e}"))?;
        let writer = pair
            .master
            .take_writer()
            .map_err(|e| format!("Could not write to the terminal: {e}"))?;
        #[cfg(windows)]
        let job = pid.and_then(|pid| {
            let job = crate::providers::process::Job::new().ok()?;
            job.assign_pid(pid).ok()?;
            Some(job)
        });
        let child = Arc::new(Mutex::new(child));
        let closed = Arc::new(AtomicBool::new(false));

        // The reader only moves bytes; the pump coalesces them and decodes UTF-8. The channel is
        // bounded so a flood slows the reader down instead of piling up in memory.
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(32);
        std::thread::spawn(move || read_loop(reader, tx));
        {
            let child = child.clone();
            let closed = closed.clone();
            std::thread::spawn(move || pump(rx, child, closed, sink));
        }

        Ok(Session {
            master: Mutex::new(pair.master),
            writer: Mutex::new(writer),
            child,
            pid,
            #[cfg(windows)]
            job,
            closed,
            info: TerminalInfo {
                shell: spec.label.clone(),
                cwd: cwd.to_string_lossy().into_owned(),
            },
        })
    }

    pub fn write(&self, data: &[u8]) -> Result<(), String> {
        let mut w = self.writer.lock().map_err(|_| "Terminal is busy.")?;
        w.write_all(data)
            .and_then(|_| w.flush())
            .map_err(|e| format!("Could not write to the terminal: {e}"))
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<(), String> {
        self.master
            .lock()
            .map_err(|_| "Terminal is busy.")?
            .resize(PtySize {
                rows: rows.clamp(1, 500),
                cols: cols.clamp(1, 500),
                pixel_width: 0,
                pixel_height: 0,
            })
            .map_err(|e| format!("Could not resize the terminal: {e}"))
    }

    /// True when the shell has a running child process (a command is running). Best effort: see
    /// `procs.rs` for the limits.
    pub fn is_busy(&self) -> bool {
        // A shell that has exited is not busy; its id may already belong to another program.
        if exit_code(&self.child).is_some() {
            return false;
        }
        match self.pid {
            Some(pid) => !procs::children_of(&procs::snapshot(), pid).is_empty(),
            None => false,
        }
    }

    /// Kills the shell and everything it started. Safe to call more than once.
    pub fn kill(&self) {
        self.closed.store(true, Ordering::SeqCst);
        // The tree is read first (once the shell dies its children lose their link to it), and not
        // at all when the shell already exited: its id may belong to another program. It also
        // catches a child the shell started before it was put in the job.
        let tree = match self.pid {
            Some(pid) if exit_code(&self.child).is_none() => {
                procs::descendants_of(&procs::snapshot(), pid)
            }
            _ => Vec::new(),
        };
        #[cfg(windows)]
        if let Some(job) = &self.job {
            // Everything the shell started since is in the job, whatever its parent links say.
            job.terminate();
        }
        for pid in tree {
            procs::terminate(pid);
        }
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.kill();
    }
}

fn read_loop(mut reader: Box<dyn Read + Send>, tx: mpsc::SyncSender<Vec<u8>>) {
    let mut buf = vec![0u8; READ_CHUNK];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        }
    }
}

fn exit_code(child: &Mutex<Box<dyn Child + Send + Sync>>) -> Option<i32> {
    let mut c = child.lock().ok()?;
    c.try_wait().ok().flatten().map(|s| s.exit_code() as i32)
}

fn flush(split: &mut Utf8Splitter, pending: &mut Vec<u8>, closed: &AtomicBool, sink: &Sink) {
    if pending.is_empty() {
        return;
    }
    let text = split.push(pending);
    pending.clear();
    if !text.is_empty() && !closed.load(Ordering::SeqCst) {
        sink(TermEvent::Output(text));
    }
}

/// Batches reads into events and reports the shell's end. A pseudo console does not always close
/// its output when the shell exits, so an idle pump also asks the child whether it has ended.
fn pump(
    rx: mpsc::Receiver<Vec<u8>>,
    child: Arc<Mutex<Box<dyn Child + Send + Sync>>>,
    closed: Arc<AtomicBool>,
    sink: Sink,
) {
    let mut split = Utf8Splitter::default();
    let mut pending: Vec<u8> = Vec::new();
    let mut code: Option<i32> = None;
    loop {
        match rx.recv_timeout(EXIT_POLL) {
            Ok(chunk) => {
                pending.extend_from_slice(&chunk);
                let deadline = Instant::now() + BATCH_WINDOW;
                let mut disconnected = false;
                while pending.len() < BATCH_MAX {
                    let left = deadline.saturating_duration_since(Instant::now());
                    match rx.recv_timeout(left) {
                        Ok(c) => pending.extend_from_slice(&c),
                        Err(mpsc::RecvTimeoutError::Timeout) => break,
                        Err(mpsc::RecvTimeoutError::Disconnected) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
                flush(&mut split, &mut pending, &closed, &sink);
                if disconnected {
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if closed.load(Ordering::SeqCst) {
                    break;
                }
                if let Some(c) = exit_code(&child) {
                    code = Some(c);
                    // Take what the shell wrote last, then stop.
                    while let Ok(c) = rx.recv_timeout(Duration::from_millis(100)) {
                        pending.extend_from_slice(&c);
                        if pending.len() >= BATCH_MAX {
                            flush(&mut split, &mut pending, &closed, &sink);
                        }
                    }
                    break;
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    flush(&mut split, &mut pending, &closed, &sink);
    let tail = split.finish();
    if !tail.is_empty() && !closed.load(Ordering::SeqCst) {
        sink(TermEvent::Output(tail));
    }
    if closed.load(Ordering::SeqCst) {
        return;
    }
    if code.is_none() {
        let until = Instant::now() + Duration::from_secs(2);
        while code.is_none() && Instant::now() < until {
            code = exit_code(&child);
            if code.is_none() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    sink(TermEvent::Exit(code.unwrap_or(-1)));
}

/// The open shells, by terminal id. Managed by Tauri (`lib.rs`).
#[derive(Default)]
pub struct TerminalState {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

impl TerminalState {
    fn get(&self, id: &str) -> Result<Arc<Session>, String> {
        self.sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable.")?
            .get(id)
            .cloned()
            .ok_or_else(|| "That terminal is not open.".to_string())
    }

    fn open_with(
        &self,
        id: &str,
        spec: &ShellSpec,
        cwd: &Path,
        cols: u16,
        rows: u16,
        sink: Sink,
    ) -> Result<TerminalInfo, String> {
        check_id(id)?;
        let exists = |s: &TerminalState| -> Result<bool, String> {
            Ok(s.sessions
                .lock()
                .map_err(|_| "Terminal state is unavailable.")?
                .contains_key(id))
        };
        if exists(self)? {
            return Err("That terminal is already open.".into());
        }
        let session = Session::spawn(spec, cwd, cols, rows, sink)?;
        let info = session.info.clone();
        let mut map = self
            .sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable.")?;
        if map.contains_key(id) {
            drop(map);
            session.kill();
            return Err("That terminal is already open.".into());
        }
        map.insert(id.to_string(), Arc::new(session));
        Ok(info)
    }

    /// Kills one shell and forgets it. Closing an id that is not open is not an error.
    pub fn close(&self, id: &str) -> Result<(), String> {
        check_id(id)?;
        let removed = self
            .sessions
            .lock()
            .map_err(|_| "Terminal state is unavailable.")?
            .remove(id);
        if let Some(session) = removed {
            session.kill();
            // Dropping the session closes the pseudo console, which can wait on the reader
            // thread; do it off the caller's thread.
            std::thread::spawn(move || drop(session));
        }
        Ok(())
    }

    /// Kills every shell (app exit). Does not wait for the pseudo consoles to close.
    pub fn kill_all(&self) {
        if let Ok(map) = self.sessions.lock() {
            for session in map.values() {
                session.kill();
            }
        }
    }
}

fn app_sink(app: AppHandle, id: String) -> Sink {
    Arc::new(move |event| {
        let _ = match event {
            TermEvent::Output(data) => app.emit("terminal-output", OutputPayload { id: &id, data }),
            TermEvent::Exit(code) => app.emit("terminal-exit", ExitPayload { id: &id, code }),
        };
    })
}

/// Opens a shell for terminal `id`. Never called by the app on its own: only when the owner opens
/// a terminal artifact. `cwd` must be an existing folder, else the user's home folder is used.
#[tauri::command]
pub async fn terminal_open(
    app: AppHandle,
    state: State<'_, TerminalState>,
    id: String,
    cwd: Option<String>,
    cols: u16,
    rows: u16,
) -> Result<TerminalInfo, String> {
    crate::guard::answered(async move {
        check_id(&id)?;
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        let comspec = std::env::var_os("COMSPEC");
        let spec = pick_shell(&path_var, comspec.as_deref());
        let dir = resolve_cwd(cwd.as_deref(), home_dir().as_deref());
        let sink = app_sink(app, id.clone());
        state.open_with(&id, &spec, &dir, cols, rows, sink)
    })
    .await
}

/// Sends the owner's keystrokes (or a paste) to the shell.
#[tauri::command]
pub async fn terminal_write(
    state: State<'_, TerminalState>,
    id: String,
    data: String,
) -> Result<(), String> {
    crate::guard::answered(async move {
        check_id(&id)?;
        if data.len() > WRITE_MAX {
            return Err("That is too much to paste into the terminal at once.".into());
        }
        state.get(&id)?.write(data.as_bytes())
    })
    .await
}

#[tauri::command]
pub async fn terminal_resize(
    state: State<'_, TerminalState>,
    id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    crate::guard::answered(async move {
        check_id(&id)?;
        state.get(&id)?.resize(cols, rows)
    })
    .await
}

/// Kills the terminal's shell and everything it started, and drops the session.
#[tauri::command]
pub async fn terminal_close(state: State<'_, TerminalState>, id: String) -> Result<(), String> {
    crate::guard::answered(async move { state.close(&id) }).await
}

/// True when the shell has a running child process, so closing the artifact needs a confirm.
#[tauri::command]
pub async fn terminal_is_busy(state: State<'_, TerminalState>, id: String) -> Result<bool, String> {
    crate::guard::answered(async move {
        check_id(&id)?;
        Ok(state.get(&id).map(|s| s.is_busy()).unwrap_or(false))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_short_and_plain() {
        assert!(valid_id("terminal-1"));
        assert!(valid_id("a_B-9"));
        assert!(valid_id(&"a".repeat(64)));
        assert!(!valid_id(""));
        assert!(!valid_id(&"a".repeat(65)));
        assert!(!valid_id("a b"));
        assert!(!valid_id("../x"));
        assert!(!valid_id("a\\b"));
        assert!(!valid_id("tab\u{e9}"));
    }

    #[test]
    fn cwd_falls_back_to_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let d = dir.path().to_str().unwrap();
        assert_eq!(resolve_cwd(Some(d), Some(home.path())), dir.path());
        assert_eq!(
            resolve_cwd(Some("Z:\\no\\such\\dir"), Some(home.path())),
            home.path()
        );
        assert_eq!(resolve_cwd(Some("  "), Some(home.path())), home.path());
        assert_eq!(resolve_cwd(None, Some(home.path())), home.path());
        // A file is not a folder.
        let file = dir.path().join("f.txt");
        std::fs::write(&file, "x").unwrap();
        assert_eq!(resolve_cwd(file.to_str(), Some(home.path())), home.path());
    }

    #[test]
    fn shell_choice_prefers_pwsh_then_powershell_then_cmd() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let join = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
        let none = pick_shell(
            &join(&[a.path(), b.path()]),
            Some(OsStr::new("C:\\x\\cmd.exe")),
        );
        assert_eq!(none.label, "Command Prompt");
        assert_eq!(none.program, "C:\\x\\cmd.exe");
        std::fs::write(b.path().join("powershell.exe"), "").unwrap();
        let ps = pick_shell(&join(&[a.path(), b.path()]), None);
        assert_eq!(ps.label, "PowerShell");
        assert!(ps.program.ends_with("powershell.exe"));
        std::fs::write(a.path().join("pwsh.exe"), "").unwrap();
        let p7 = pick_shell(&join(&[b.path(), a.path()]), None);
        assert!(p7.program.ends_with("pwsh.exe"));
        assert_eq!(p7.args, vec!["-NoLogo".to_string()]);
        assert_eq!(pick_shell(OsStr::new(""), None).program, "cmd.exe");
    }

    #[test]
    fn the_state_refuses_bad_ids_and_unknown_sessions() {
        let state = TerminalState::default();
        assert!(state.get("nope").is_err());
        assert!(state.close("bad id").is_err());
        assert!(state.close("never-opened").is_ok());
        let spec = ShellSpec {
            program: "cmd.exe".into(),
            args: vec![],
            label: "x".into(),
        };
        let sink: Sink = Arc::new(|_| {});
        assert!(
            state
                .open_with("bad id", &spec, Path::new("."), 80, 24, sink)
                .is_err()
        );
    }

    #[cfg(windows)]
    mod pty {
        use super::*;

        fn cmd_spec(args: &[&str]) -> ShellSpec {
            ShellSpec {
                program: "cmd.exe".into(),
                args: args.iter().map(|s| s.to_string()).collect(),
                label: "Command Prompt".into(),
            }
        }

        /// ConPTY asks where the cursor is (ESC[6n) and waits for the answer before it shows
        /// anything; xterm.js answers it in the app, so a test has to play the terminal's part.
        fn answer_cursor_query(session: &Session, output: &str) {
            if output.contains("\x1b[6n") {
                session.write(b"\x1b[1;1R").unwrap();
            }
        }

        fn channel_sink() -> (Sink, mpsc::Receiver<TermEvent>) {
            let (tx, rx) = mpsc::channel();
            let tx = Mutex::new(tx);
            let sink: Sink = Arc::new(move |e| {
                let _ = tx.lock().unwrap().send(e);
            });
            (sink, rx)
        }

        #[test]
        fn a_shell_runs_a_command_reports_its_output_and_exit_and_closes() {
            let state = TerminalState::default();
            let (sink, rx) = channel_sink();
            let cwd = std::env::temp_dir();
            let info = state
                .open_with(
                    "t-1",
                    &cmd_spec(&["/c", "echo hello"]),
                    &cwd,
                    80,
                    24,
                    sink.clone(),
                )
                .unwrap();
            assert_eq!(info.shell, "Command Prompt");
            // The same id cannot be opened twice.
            assert!(
                state
                    .open_with("t-1", &cmd_spec(&["/c", "echo x"]), &cwd, 80, 24, sink)
                    .is_err()
            );
            let mut text = String::new();
            let mut exit = None;
            let until = Instant::now() + Duration::from_secs(15);
            while Instant::now() < until && exit.is_none() {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(TermEvent::Output(s)) => {
                        answer_cursor_query(&state.get("t-1").unwrap(), &s);
                        text.push_str(&s);
                    }
                    Ok(TermEvent::Exit(c)) => exit = Some(c),
                    Err(_) => {}
                }
            }
            assert!(text.contains("hello"), "output was: {text:?}");
            assert_eq!(exit, Some(0));
            state.close("t-1").unwrap();
            assert!(state.get("t-1").is_err());
        }

        #[test]
        fn typed_input_reaches_the_shell_and_a_running_command_counts_as_busy() {
            let state = TerminalState::default();
            let (sink, rx) = channel_sink();
            let cwd = std::env::temp_dir();
            state
                .open_with("t-2", &cmd_spec(&[]), &cwd, 100, 30, sink)
                .unwrap();
            let session = state.get("t-2").unwrap();
            assert!(!session.is_busy());
            session.resize(120, 40).unwrap();
            session.write(b"echo typed-ok\r\n").unwrap();
            session.write(b"ping -n 20 127.0.0.1 > nul\r\n").unwrap();
            let mut text = String::new();
            let mut busy = false;
            let until = Instant::now() + Duration::from_secs(15);
            while Instant::now() < until && !(busy && text.contains("typed-ok")) {
                if let Ok(TermEvent::Output(s)) = rx.recv_timeout(Duration::from_millis(100)) {
                    answer_cursor_query(&session, &s);
                    text.push_str(&s);
                }
                busy = busy || session.is_busy();
            }
            assert!(text.contains("typed-ok"), "output was: {text:?}");
            assert!(busy, "the ping should have counted as a running command");
            // Closing kills the shell and the ping with it.
            let pid = session.pid.unwrap();
            drop(session);
            state.close("t-2").unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while Instant::now() < until && procs::snapshot().iter().any(|p| p.pid == pid) {
                std::thread::sleep(Duration::from_millis(100));
            }
            assert!(!procs::snapshot().iter().any(|p| p.pid == pid));
        }
    }
}
