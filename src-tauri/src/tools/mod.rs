//! Tool setup (T-116): finds the CLIs the hub drives (Claude Code, Codex, Antigravity,
//! Ollama, Strata), lets the owner point at an existing exe, and installs the ones that have
//! an installer. The provider finders (`find_claude`, `find_codex`, `find_strata`,
//! `Roots::agy_exe`) call `override_for` first. Overrides live in their own file
//! (`tool-paths.json`) so a settings save can't clobber them. Installers run only from the
//! hard-coded recipes below, inside the providers' Job Object, so cancel kills the whole tree.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock, mpsc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter};

use crate::providers::ProviderEvent;
use crate::providers::process::{self, CliCommand, Limits};
use crate::store::io as store_io;

pub mod gate;
#[cfg(test)]
mod tests;
pub mod updates;

const PATHS_FILE_NAME: &str = "tool-paths.json";
/// Name of the Tauri event that carries installer output and the final result.
pub const INSTALL_EVENT: &str = "tool-install";
const INSTALL_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const VERSION_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolId {
    Claude,
    Codex,
    Antigravity,
    Grok,
    Ollama,
    Strata,
}

impl ToolId {
    pub const ALL: [ToolId; 6] = [
        ToolId::Claude,
        ToolId::Codex,
        ToolId::Antigravity,
        ToolId::Grok,
        ToolId::Ollama,
        ToolId::Strata,
    ];

    fn label(self) -> &'static str {
        match self {
            ToolId::Claude => "Claude Code",
            ToolId::Codex => "Codex CLI",
            ToolId::Antigravity => "Antigravity",
            ToolId::Grok => "Grok",
            ToolId::Ollama => "Ollama",
            ToolId::Strata => "Strata",
        }
    }

    /// The file stem the tool's executable must have (case-insensitive).
    fn exe_stem(self) -> &'static str {
        match self {
            ToolId::Claude => "claude",
            ToolId::Codex => "codex",
            ToolId::Antigravity => "agy",
            ToolId::Grok => "grok",
            ToolId::Ollama => "ollama",
            ToolId::Strata => "strata",
        }
    }
}

// ---------- overrides ----------

#[derive(Debug, Default, Serialize, Deserialize)]
struct PathsFile {
    #[serde(default)]
    paths: BTreeMap<ToolId, PathBuf>,
}

static OVERRIDES: OnceLock<RwLock<BTreeMap<ToolId, PathBuf>>> = OnceLock::new();
static PATHS_FILE: OnceLock<PathBuf> = OnceLock::new();

fn overrides() -> &'static RwLock<BTreeMap<ToolId, PathBuf>> {
    OVERRIDES.get_or_init(|| RwLock::new(BTreeMap::new()))
}

/// Reads `tool-paths.json` from `dir`. A missing or unreadable file means no overrides; an
/// entry that fails `check_shape` (a hand-edited file) is dropped, so the file can't point a
/// finder at a network share or a differently named program.
fn read_paths_file(dir: &Path) -> BTreeMap<ToolId, PathBuf> {
    std::fs::read(dir.join(PATHS_FILE_NAME))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PathsFile>(&bytes).ok())
        .map(|f| f.paths)
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, p)| check_shape(*id, p).is_ok())
        .collect()
}

/// Writes the overrides atomically (temp file + rename) to `tool-paths.json` in `dir`.
fn write_paths_file(dir: &Path, paths: &BTreeMap<ToolId, PathBuf>) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(&PathsFile {
        paths: paths.clone(),
    })
    .map_err(|e| format!("Couldn't serialize tool paths: {e}."))?;
    store_io::write_atomic_verified(&dir.join(PATHS_FILE_NAME), &bytes)
}

/// Loads the saved overrides into the process-wide map. Called once from lib.rs setup with
/// the same app-data folder the store uses.
pub fn load(data_dir: &Path) {
    let _ = PATHS_FILE.set(data_dir.to_path_buf());
    *overrides().write().unwrap_or_else(|e| e.into_inner()) = read_paths_file(data_dir);
}

/// The owner's chosen exe for `id`, only while that file still exists and still passes
/// `check_shape`. Called first by every finder so a "Locate…" choice wins over auto-detection.
pub fn override_for(id: ToolId) -> Option<PathBuf> {
    overrides()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .filter(|p| check_shape(id, p).is_ok() && p.is_file())
        .cloned()
}

/// Checks the shape of `p` without touching the disk: a local drive path (no network share,
/// `\\?\` or device path) to an .exe/.cmd file whose name matches the tool. Called by
/// `validate_path`, `read_paths_file` and `override_for`, so a saved path is re-checked every
/// time it is used.
fn check_shape(id: ToolId, p: &Path) -> Result<(), String> {
    if !p.is_absolute() {
        return Err("Choose the full path to the file.".into());
    }
    let local_drive = matches!(
        p.components().next(),
        Some(Component::Prefix(pre)) if matches!(pre.kind(), Prefix::Disk(_))
    );
    if !local_drive {
        return Err("Choose a file on a local drive, such as one under C:\\.".into());
    }
    let ext = p
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    if !matches!(ext.as_deref(), Some("exe" | "cmd")) {
        return Err("Choose an .exe or .cmd file.".into());
    }
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if stem != id.exe_stem() {
        return Err(format!(
            "That file isn't {}: expected a file named {}.exe or {}.cmd.",
            id.label(),
            id.exe_stem(),
            id.exe_stem()
        ));
    }
    Ok(())
}

/// Checks that `path` is a local, existing .exe/.cmd file whose name matches the tool.
/// Called by `tool_set_path`; nothing else may reach the override map.
fn validate_path(id: ToolId, path: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(path.trim());
    check_shape(id, &p)?;
    if !p.is_file() {
        return Err("That file doesn't exist.".into());
    }
    Ok(p)
}

/// Saves (or, with `None`, removes) one override in memory and on disk. The map is only
/// changed when the write succeeds. `SAVE` serialises saves; the map's write lock is taken
/// only for the final swap, so finders never wait on the disk write.
fn store_override(id: ToolId, path: Option<PathBuf>) -> Result<(), String> {
    static SAVE: Mutex<()> = Mutex::new(());
    let dir = PATHS_FILE
        .get()
        .ok_or("The hub's data folder isn't ready yet.")?;
    let _saving = SAVE.lock().unwrap_or_else(|e| e.into_inner());
    let mut next = overrides()
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    match path {
        Some(p) => next.insert(id, p),
        None => next.remove(&id),
    };
    write_paths_file(dir, &next)?;
    *overrides().write().unwrap_or_else(|e| e.into_inner()) = next;
    Ok(())
}

// ---------- detection ----------

fn path_dirs() -> Vec<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect()
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    path_dirs()
        .into_iter()
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

fn env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var).map(PathBuf::from)
}

/// Ollama's exe: the override, else `ollama.exe` on PATH, else its per-user install folder.
/// Called by tool setup, and by `providers::ollama_runtime`, which starts it for a subagent
/// when it isn't running.
pub fn find_ollama() -> Option<PathBuf> {
    if let Some(p) = override_for(ToolId::Ollama) {
        return Some(p);
    }
    find_on_path("ollama.exe").or_else(|| {
        env_path("LOCALAPPDATA")
            .map(|d| d.join("Programs").join("Ollama").join("ollama.exe"))
            .filter(|p| p.is_file())
    })
}

/// The exe the hub would run for `id` right now (override first), or None.
fn detect(id: ToolId) -> Option<PathBuf> {
    let home = || env_path("USERPROFILE").unwrap_or_default();
    match id {
        ToolId::Claude => crate::chats::runs::find_claude(&home()),
        ToolId::Codex => crate::providers::openai::find_codex(),
        ToolId::Strata => crate::providers::strata::find_strata(),
        ToolId::Ollama => find_ollama(),
        ToolId::Grok => {
            Some(crate::extensions::roots::Roots::new(home()).grok_exe()).filter(|p| p.is_file())
        }
        ToolId::Antigravity => {
            Some(crate::extensions::roots::Roots::new(home()).agy_exe()).filter(|p| p.is_file())
        }
    }
}

// ---------- install recipes ----------

/// What the UI shows before the owner confirms an install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum InstallRecipe {
    Command { display: String },
    Url { url: String },
}

const CLAUDE_PS_ARGS: [&str; 5] = [
    "-NoProfile",
    "-ExecutionPolicy",
    "Bypass",
    "-Command",
    "irm https://claude.ai/install.ps1 | iex",
];
const GROK_PS_ARGS: [&str; 5] = [
    "-NoProfile",
    "-ExecutionPolicy",
    "Bypass",
    "-Command",
    "irm https://x.ai/cli/unified/install.ps1 | iex",
];
const CODEX_NPM_ARGS: [&str; 3] = ["install", "-g", "@openai/codex"];
const OLLAMA_WINGET_ARGS: [&str; 7] = [
    "install",
    "--id",
    "Ollama.Ollama",
    "-e",
    "--silent",
    "--accept-source-agreements",
    "--accept-package-agreements",
];
const OLLAMA_URL: &str = "https://ollama.com/download";
const ANTIGRAVITY_URL: &str = "https://antigravity.google/download";

/// The exact command line, as the owner would type it (arguments with spaces quoted).
fn display_command(program: &str, args: &[&str]) -> String {
    let mut out = program.to_string();
    for a in args {
        out.push(' ');
        if a.contains(' ') {
            out.push('"');
            out.push_str(a);
            out.push('"');
        } else {
            out.push_str(a);
        }
    }
    out
}

/// What will run, with the resolved program path.
enum Plan {
    Command {
        program: PathBuf,
        args: Vec<OsString>,
    },
    Url(&'static str),
}

fn os_args(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}

fn find_powershell() -> PathBuf {
    env_path("SystemRoot")
        .map(|r| {
            r.join("System32")
                .join("WindowsPowerShell")
                .join("v1.0")
                .join("powershell.exe")
        })
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"))
}

fn find_npm() -> Option<PathBuf> {
    find_on_path("npm.cmd").or_else(|| {
        env_path("ProgramFiles")
            .map(|d| d.join("nodejs").join("npm.cmd"))
            .filter(|p| p.is_file())
    })
}

fn find_winget() -> Option<PathBuf> {
    find_on_path("winget.exe").or_else(|| {
        env_path("LOCALAPPDATA")
            .map(|d| d.join("Microsoft").join("WindowsApps").join("winget.exe"))
            .filter(|p| p.is_file())
    })
}

/// The install recipe for `id`, resolved against this machine. `Ok(None)` means locate-only.
/// Called by `tool_install`, which runs it.
fn plan(id: ToolId) -> Result<Option<Plan>, String> {
    Ok(match id {
        ToolId::Claude => Some(Plan::Command {
            program: find_powershell(),
            args: os_args(&CLAUDE_PS_ARGS),
        }),
        ToolId::Grok => Some(Plan::Command {
            program: find_powershell(),
            args: os_args(&GROK_PS_ARGS),
        }),
        ToolId::Codex => Some(Plan::Command {
            program: find_npm().ok_or(
                "Codex installs with npm. Install Node.js LTS from https://nodejs.org first.",
            )?,
            args: os_args(&CODEX_NPM_ARGS),
        }),
        ToolId::Ollama => Some(match find_winget() {
            Some(program) => Plan::Command {
                program,
                args: os_args(&OLLAMA_WINGET_ARGS),
            },
            None => Plan::Url(OLLAMA_URL),
        }),
        ToolId::Antigravity => Some(Plan::Url(ANTIGRAVITY_URL)),
        ToolId::Strata => None,
    })
}

/// The recipe the UI shows for `id`. Uses fixed display names (`powershell.exe`, `npm.cmd`,
/// `winget`) so the text is stable; Ollama falls back to its download page without winget.
fn recipe(id: ToolId) -> Option<InstallRecipe> {
    let command = |program: &str, args: &[&str]| InstallRecipe::Command {
        display: display_command(program, args),
    };
    match id {
        ToolId::Claude => Some(command("powershell.exe", &CLAUDE_PS_ARGS)),
        ToolId::Grok => Some(command("powershell.exe", &GROK_PS_ARGS)),
        ToolId::Codex => Some(command("npm.cmd", &CODEX_NPM_ARGS)),
        ToolId::Ollama => Some(if find_winget().is_some() {
            command("winget", &OLLAMA_WINGET_ARGS)
        } else {
            InstallRecipe::Url {
                url: OLLAMA_URL.into(),
            }
        }),
        ToolId::Antigravity => Some(InstallRecipe::Url {
            url: ANTIGRAVITY_URL.into(),
        }),
        ToolId::Strata => None,
    }
}

// ---------- status ----------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSetupStatus {
    pub id: ToolId,
    pub label: String,
    pub installed: bool,
    pub path: Option<String>,
    /// "custom" (the owner's choice) or "detected".
    pub source: Option<&'static str>,
    pub version: Option<String>,
    pub install: Option<InstallRecipe>,
    pub installing: bool,
    /// The tool's update state (T-132); None when it has no update source.
    pub update: Option<updates::ToolUpdate>,
}

/// First useful line of `--version` output; skips "Warning:" lines (Ollama prints one when
/// its server isn't running) unless one of them holds the version, as Ollama's does.
fn first_version_line(output: &str) -> Option<String> {
    let lines = || output.lines().map(str::trim).filter(|l| !l.is_empty());
    lines()
        .find(|l| !l.to_ascii_lowercase().starts_with("warning"))
        .or_else(|| lines().find_map(|l| Some(l.split_once("client version is ")?.1)))
        .map(|l| l.chars().take(120).collect())
}

pub(crate) fn probe_version(exe: &Path) -> Option<String> {
    process::run_collect(
        exe,
        vec!["--version".into()],
        VERSION_TIMEOUT,
        "version check",
    )
    .ok()
    .and_then(|out| first_version_line(&out))
}

/// Builds one tool's status, including its version probe (up to 5 s). Called by the status
/// commands, which run it off the UI thread.
fn status_for(id: ToolId) -> ToolSetupStatus {
    let exe = detect(id);
    let custom = override_for(id);
    let source = exe.as_ref().map(|p| {
        if custom.as_ref() == Some(p) {
            "custom"
        } else {
            "detected"
        }
    });
    // While the program is being replaced, the last version read is shown.
    let version = if gate::updating(id) {
        updates::status(id).and_then(|u| u.installed)
    } else {
        exe.as_deref().and_then(probe_version)
    };
    ToolSetupStatus {
        id,
        label: id.label().into(),
        installed: exe.is_some(),
        path: exe.map(|p| p.to_string_lossy().into_owned()),
        source,
        version,
        install: recipe(id),
        installing: is_installing(id),
        update: updates::status(id),
    }
}

/// Status without probing, for a probe thread that panicked.
fn fallback_status(id: ToolId) -> ToolSetupStatus {
    ToolSetupStatus {
        id,
        label: id.label().into(),
        installed: false,
        path: None,
        source: None,
        version: None,
        install: recipe(id),
        installing: is_installing(id),
        update: updates::status(id),
    }
}

/// Status of every tool; the five version probes run in parallel threads.
#[tauri::command]
pub fn tool_setup_statuses() -> Vec<ToolSetupStatus> {
    let handles: Vec<_> = ToolId::ALL
        .into_iter()
        .map(|id| std::thread::spawn(move || status_for(id)))
        .collect();
    handles
        .into_iter()
        .zip(ToolId::ALL)
        .map(|(h, id)| h.join().unwrap_or_else(|_| fallback_status(id)))
        .collect()
}

/// Points the hub at an existing exe for `id` (the "Locate…" button).
#[tauri::command]
pub fn tool_set_path(id: ToolId, path: String) -> Result<ToolSetupStatus, String> {
    let p = validate_path(id, &path)?;
    store_override(id, Some(p))?;
    Ok(status_for(id))
}

/// Forgets the owner's choice for `id`; auto-detection applies again.
#[tauri::command]
pub fn tool_clear_path(id: ToolId) -> Result<ToolSetupStatus, String> {
    store_override(id, None)?;
    Ok(status_for(id))
}

// ---------- install ----------

/// Cancel flags of the installs running now, one per tool.
static INSTALLS: Mutex<BTreeMap<ToolId, Arc<AtomicBool>>> = Mutex::new(BTreeMap::new());

fn is_installing(id: ToolId) -> bool {
    INSTALLS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(&id)
}

/// Payload of the `tool-install` event: an output line, or the final result.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum InstallEvent {
    Line {
        id: ToolId,
        line: String,
    },
    Done {
        id: ToolId,
        done: bool,
        ok: bool,
        error: Option<String>,
    },
}

/// Runs one install command to the end (or to cancel / the time limit), sending each output
/// line to `emit`. Runs inside `process::start`'s Job Object, so cancel and timeout kill the
/// whole tree. Returns Err with the reason on failure. Stdout and stderr lines both reach `emit`.
fn run_install(
    program: &Path,
    args: Vec<OsString>,
    id: ToolId,
    cancel: &AtomicBool,
    timeout: Duration,
    emit: &dyn Fn(InstallEvent),
) -> Result<(), String> {
    let cmd = CliCommand {
        program: program.to_path_buf(),
        args,
        cwd: std::env::temp_dir(),
        stdin: Vec::new(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    let parser: process::LineParser = Box::new(|line: &str| {
        vec![ProviderEvent::TextDelta {
            text: line.to_string(),
        }]
    });
    let limits = Limits {
        idle: timeout,
        grace: Duration::from_secs(2),
        raw_lines: false,
        stderr_lines: true,
    };
    let task = process::start(cmd, parser, limits)
        .map_err(|e| format!("Couldn't start the installer: {e}"))?;
    let (events, stop) = task.into_parts();
    let deadline = Instant::now() + timeout;
    let mut outcome: Option<String> = None;
    loop {
        let stopped = cancel.load(Ordering::SeqCst);
        if stopped || Instant::now() >= deadline {
            stop();
            return Err(if stopped {
                "The install was cancelled.".into()
            } else {
                "The install timed out after 15 minutes.".into()
            });
        }
        match events.recv_timeout(Duration::from_millis(250)) {
            Ok(ProviderEvent::TextDelta { text }) => emit(InstallEvent::Line { id, line: text }),
            Ok(ProviderEvent::Failed { error }) => outcome = Some(error),
            Ok(ProviderEvent::Cancelled) => outcome = Some("The install was cancelled.".into()),
            Ok(_) => {}
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    // The installers print no hub "result": a clean exit arrives as "(exit code 0)".
    match outcome {
        Some(e) if process::is_idle_stop(&e, program) => {
            Err("The installer stopped printing and was ended.".into())
        }
        Some(e) if !process::exited_cleanly(&e) => Err(e),
        _ => Ok(()),
    }
}

/// After an installer exits cleanly, checks the hub can now find the tool. Called by
/// `tool_install`; an installer that wrote outside the searched folders would otherwise be
/// reported as a success and then show "Not found".
fn verify_installed(id: ToolId) -> Result<(), String> {
    if detect(id).is_some() {
        Ok(())
    } else {
        Err(format!(
            "The installer finished but {} wasn't found. Use Locate… to choose its file.",
            id.label()
        ))
    }
}

/// Removes the tool's entry from `INSTALLS` when dropped, however the install ends.
struct InstallGuard(ToolId);

impl Drop for InstallGuard {
    fn drop(&mut self) {
        INSTALLS
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.0);
    }
}

/// Starts the install for `id` on a background thread and returns at once. Progress and the
/// result arrive as `tool-install` events. Rejects a second install of the same tool.
#[tauri::command]
pub fn tool_install(app: AppHandle, id: ToolId) -> Result<(), String> {
    if detect(id).is_some() {
        return Err(format!("{} is already installed.", id.label()));
    }
    if gate::updating(id) {
        return Err(format!("{} is being updated.", id.label()));
    }
    let plan = plan(id)?.ok_or_else(|| format!("{} can't be installed from here.", id.label()))?;
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut running = INSTALLS.lock().unwrap_or_else(|e| e.into_inner());
        if running.contains_key(&id) {
            return Err("already installing".into());
        }
        running.insert(id, Arc::clone(&cancel));
    }
    let guard = InstallGuard(id);
    let done = move |result: Result<(), String>| InstallEvent::Done {
        id,
        done: true,
        ok: result.is_ok(),
        error: result.err(),
    };
    match plan {
        Plan::Url(url) => {
            use tauri_plugin_opener::OpenerExt;
            let result = app
                .opener()
                .open_url(url, None::<String>)
                .map_err(|e| format!("Windows couldn't open the page: {e}"));
            drop(guard);
            let _ = app.emit(INSTALL_EVENT, done(result));
        }
        Plan::Command { program, args } => {
            std::thread::spawn(move || {
                let emit = |ev: InstallEvent| {
                    let _ = app.emit(INSTALL_EVENT, ev);
                };
                let result = crate::guard::caught("a tool install", || {
                    run_install(&program, args, id, &cancel, INSTALL_TIMEOUT, &emit)
                        .and_then(|()| verify_installed(id))
                })
                .unwrap_or_else(|| Err("Central had a problem during the install.".into()));
                drop(guard);
                emit(done(result));
            });
        }
    }
    Ok(())
}

/// Cancels the running install of `id`; its whole process tree is killed.
#[tauri::command]
pub fn tool_install_cancel(id: ToolId) {
    if let Some(flag) = INSTALLS.lock().unwrap_or_else(|e| e.into_inner()).get(&id) {
        flag.store(true, Ordering::SeqCst);
    }
}
