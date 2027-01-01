//! Automatic tool updates (T-132, owner decision 2026-12-21): checks each CLI's newest version
//! at launch and every 6 hours, and updates it with its own updater while nothing uses it
//! (`gate`). Off by a switch in Settings > Tools; first installs still ask (T-116). The state
//! per tool goes to `ToolsSection.tsx` in `tool_setup_statuses` and as `tool-update` events.
//!
//! An updater runs outside the hub's kill-on-close jobs on purpose: closing the hub halfway
//! must not leave a tool half installed.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use super::{ToolId, detect, find_npm, find_winget, gate, is_installing, os_args, probe_version};
use crate::providers::{http, ollama, process};
use crate::terminal::procs;

pub const UPDATE_EVENT: &str = "tool-update";
/// Lets the app finish starting (and its own launch probes end) before the first check.
const FIRST_CHECK: Duration = Duration::from_secs(45);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often a waiting update looks whether its tool is free.
const POLL: Duration = Duration::from_secs(20);
const NET_TIMEOUT: Duration = Duration::from_secs(10);
const UPDATE_TIMEOUT: Duration = Duration::from_secs(15 * 60);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum UpdateState {
    /// Not checked yet, or the check failed (`message` says why).
    #[default]
    Unknown,
    Checking,
    UpToDate,
    Available,
    /// Will update as soon as nothing uses the tool; `message` says what does.
    Waiting,
    Updating,
    Failed,
}

/// One tool's update state. Mirrors `ToolUpdate` in `src/settings/api.ts`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolUpdate {
    pub state: UpdateState,
    pub installed: Option<String>,
    pub latest: Option<String>,
    pub message: Option<String>,
    pub checked_at: Option<u64>,
    /// The owner asked for this update, so it goes ahead with the switch off too.
    #[serde(skip)]
    requested: bool,
}

#[derive(Clone, Serialize)]
struct UpdateEvent {
    id: ToolId,
    update: ToolUpdate,
}

static UPDATES: Mutex<BTreeMap<ToolId, ToolUpdate>> = Mutex::new(BTreeMap::new());
/// Held for a check or an update, so only one works at a time.
static PASS: Mutex<()> = Mutex::new(());

fn pass() -> MutexGuard<'static, ()> {
    PASS.lock().unwrap_or_else(|e| e.into_inner())
}

/// `PASS` if it is free; None while a check or an update runs.
fn try_pass() -> Option<MutexGuard<'static, ()>> {
    match PASS.try_lock() {
        Ok(g) => Some(g),
        Err(TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// The tools with an update source; Strata has none.
const UPDATABLE: [ToolId; 4] = [
    ToolId::Claude,
    ToolId::Codex,
    ToolId::Antigravity,
    ToolId::Ollama,
];

/// The state the UI shows for `id`; None for a tool that has no update source.
pub fn status(id: ToolId) -> Option<ToolUpdate> {
    UPDATABLE.contains(&id).then(|| {
        UPDATES
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
            .unwrap_or_default()
    })
}

/// Changes a tool's state and tells the window.
fn set(app: &AppHandle, id: ToolId, change: impl FnOnce(&mut ToolUpdate)) {
    let update = {
        let mut all = UPDATES.lock().unwrap_or_else(|e| e.into_inner());
        let u = all.entry(id).or_default();
        let before = u.clone();
        change(u);
        if *u == before {
            return; // a waiting tool is looked at every few seconds
        }
        u.clone()
    };
    let _ = app.emit(UPDATE_EVENT, UpdateEvent { id, update });
}

// ---------- versions ----------

/// The first dotted number in `text`: "2.1.354 (Claude Code)" is "2.1.354".
pub(super) fn version_number(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|w| w.trim_matches('.'))
        .find(|w| w.contains('.') && w.split('.').all(|p| !p.is_empty() && p.len() <= 9))
        .map(str::to_string)
}

fn is_newer(latest: &str, installed: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    let (mut a, mut b) = (parts(latest), parts(installed));
    let len = a.len().max(b.len());
    a.resize(len, 0);
    b.resize(len, 0);
    a > b
}

fn fetch(url: &str) -> Result<String, String> {
    let (status, body) = http::get_json(url, &[], NET_TIMEOUT)?;
    if status != 200 {
        return Err(format!("the server answered {status}"));
    }
    Ok(String::from_utf8_lossy(&body).into_owned())
}

/// The `version` field of a JSON reply, only when it is a plain version number: it can end up
/// on a command line.
fn json_version(body: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(body).ok()?;
    let v = v["version"].as_str()?;
    (version_number(v).as_deref() == Some(v)).then(|| v.to_string())
}

/// The channel Claude Code's own updater follows, from the owner's Claude settings.
fn claude_channel(settings: &str) -> &'static str {
    let v: serde_json::Value = serde_json::from_str(settings).unwrap_or_default();
    if v["autoUpdatesChannel"] == "stable" {
        "stable"
    } else {
        "latest"
    }
}

/// The version winget would upgrade Ollama to, from its `list` table: the words after the
/// package id are the installed version, the available one if there is one, and the source. The
/// header is translated by Windows, so only the row is read.
fn parse_winget(out: &str) -> Option<String> {
    let row = out.lines().find(|l| l.contains("Ollama.Ollama"))?;
    let words: Vec<&str> = row
        .split_once("Ollama.Ollama")?
        .1
        .split_whitespace()
        .filter(|w| version_number(w).as_deref() == Some(w))
        .collect();
    words.last().map(|w| (*w).to_string())
}

/// npm's name for this PC's Codex program package, without the scope.
const CODEX_PLATFORM: &str = if cfg!(target_arch = "aarch64") {
    "win32-arm64"
} else {
    "win32-x64"
};

/// The target folder inside it.
const CODEX_TRIPLE: &str = if cfg!(target_arch = "aarch64") {
    "aarch64-pc-windows-msvc"
} else {
    "x86_64-pc-windows-msvc"
};

/// `version`, once the registry has its Windows program too (`lookup` gets a registry
/// address). OpenAI publishes that after the launcher package, and npm silently skips an
/// optional package it can't get, which leaves a Codex that doesn't start (T-150).
fn codex_published(
    version: String,
    lookup: impl Fn(&str) -> Result<String, String>,
) -> Result<String, String> {
    let url = format!("https://registry.npmjs.org/@openai/codex/{version}-{CODEX_PLATFORM}");
    match lookup(&url) {
        Ok(_) => Ok(version),
        Err(e) if e.ends_with(" 404") => Err(format!("{version} is still being published")),
        Err(e) => Err(e),
    }
}

/// The newest version of `id` its publisher offers, and for the npm Codex at `exe` one that
/// npm can install whole.
fn latest(id: ToolId, exe: &Path) -> Result<String, String> {
    let odd = || "the answer had no version".to_string();
    match id {
        ToolId::Claude => {
            let settings = super::env_path("USERPROFILE")
                .and_then(|h| std::fs::read_to_string(h.join(".claude").join("settings.json")).ok())
                .unwrap_or_default();
            let body = fetch(&format!(
                "https://downloads.claude.ai/claude-code-releases/{}",
                claude_channel(&settings)
            ))?;
            version_number(&body)
                .filter(|v| v == body.trim())
                .ok_or_else(odd)
        }
        ToolId::Codex => {
            let version = json_version(&fetch("https://registry.npmjs.org/@openai/codex/latest")?)
                .ok_or_else(odd)?;
            match codex_npm_package(exe) {
                Some(_) => codex_published(version, fetch),
                None => Ok(version),
            }
        }
        // The manifest agy's own updater reads.
        ToolId::Antigravity => {
            let arch = if cfg!(target_arch = "aarch64") {
                "arm64"
            } else {
                "amd64"
            };
            json_version(&fetch(&format!(
                "https://antigravity-cli-auto-updater-974169037036.us-central1.run.app/manifests/windows_{arch}.json"
            ))?)
            .ok_or_else(odd)
        }
        // The file Grok's own installer and updater read.
        ToolId::Grok => {
            let body = fetch("https://x.ai/cli/unified/latest-windows")?;
            version_number(&body).ok_or_else(odd)
        }
        ToolId::Ollama => {
            let winget = find_winget().ok_or("winget isn't available on this PC")?;
            let out = process::run_collect(
                &winget,
                os_args(&[
                    "list",
                    "--id",
                    "Ollama.Ollama",
                    "-e",
                    "--disable-interactivity",
                    "--accept-source-agreements",
                ]),
                Duration::from_secs(60),
                "winget",
            )
            .map_err(|_| "winget doesn't manage this Ollama".to_string())?;
            parse_winget(&out).ok_or_else(odd)
        }
        ToolId::Strata => Err("Strata has no update source".into()),
    }
}

// ---------- what keeps a tool busy ----------

/// Every program file below `dir`.
fn programs_in(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (path, kind) = (entry.path(), entry.file_type());
        if kind.is_ok_and(|k| k.is_dir()) {
            if depth > 0 {
                programs_in(&path, depth - 1, out);
            }
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            out.push(path);
        }
    }
}

/// True while Windows runs the program at `path`: it can't be opened for writing then. Nothing
/// is written.
fn is_running(path: &Path) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
}

/// The npm package folder of a Codex that npm installed next to the shim `exe`.
fn codex_npm_package(exe: &Path) -> Option<PathBuf> {
    let package = exe
        .parent()?
        .join("node_modules")
        .join("@openai")
        .join("codex");
    package.join("package.json").is_file().then_some(package)
}

/// Whether the npm Codex next to the shim `exe` has its program, looked for where the
/// package's own launcher (`bin/codex.js`) looks. False when the package is gone too.
fn codex_has_program(exe: &Path) -> bool {
    let Some(package) = codex_npm_package(exe) else {
        return false;
    };
    let name = format!("codex-{CODEX_PLATFORM}");
    let nested = package.join("node_modules").join("@openai").join(&name);
    // npm may put it next to the launcher package instead.
    let beside = package.with_file_name(&name);
    let root = [nested, beside]
        .into_iter()
        .find(|p| p.join("package.json").is_file())
        .unwrap_or_else(|| package.clone());
    root.join("vendor")
        .join(CODEX_TRIPLE)
        .join("bin")
        .join("codex.exe")
        .is_file()
}

/// An npm Codex that can't start because its program is missing.
fn codex_is_broken(exe: &Path) -> bool {
    codex_npm_package(exe).is_some() && !codex_has_program(exe)
}

/// Why `id` can't be updated now although the hub isn't using it. Codex and Ollama are replaced
/// file by file, so they must not run anywhere on the PC; Claude Code and agy swap in a new file
/// and don't mind.
fn outside_use(id: ToolId, exe: &Path) -> Option<String> {
    match id {
        ToolId::Codex => {
            let mut files = vec![exe.to_path_buf()];
            if let Some(package) = codex_npm_package(exe) {
                programs_in(&package, 8, &mut files);
            }
            files
                .iter()
                .any(|f| is_running(f))
                .then(|| "Updates when Codex is closed in your other windows.".into())
        }
        ToolId::Ollama => {
            // One the hub started for a subagent is its own to close.
            crate::providers::ollama_runtime::stop_if_idle();
            if !is_process(OLLAMA_SERVER) {
                return None;
            }
            // Started by hand (`ollama serve`): the hub couldn't start it again the same way.
            if !is_process(OLLAMA_APP) {
                return Some("Updates when the Ollama you started in a terminal is closed.".into());
            }
            match ollama::loaded_models(ollama::DEFAULT_BASE_URL, Duration::from_secs(2)) {
                Ok(m) if m.is_empty() => None,
                Ok(_) => Some("Updates when Ollama has no model loaded.".into()),
                // Too busy to answer counts as busy.
                Err(_) => Some("Updates when Ollama answers again.".into()),
            }
        }
        _ => None,
    }
}

const OLLAMA_APP: &str = "ollama app.exe";
const OLLAMA_SERVER: &str = "ollama.exe";

fn is_process(name: &str) -> bool {
    procs::snapshot()
        .iter()
        .any(|p| p.exe.eq_ignore_ascii_case(name))
}

// ---------- updating ----------

/// npm installing Codex `version` into the folder of the shim `exe`.
fn codex_npm_install(exe: &Path, version: &str) -> Result<(PathBuf, Vec<OsString>), String> {
    let npm = find_npm().ok_or("npm wasn't found. Install Node.js to update Codex.")?;
    let prefix = exe.parent().ok_or("Codex has no folder to update.")?;
    let mut args = os_args(&["install", "-g", "--prefix"]);
    args.push(prefix.into());
    args.push(format!("@openai/codex@{version}").into());
    Ok((npm, args))
}

/// The command that updates the tool at `exe` to `latest`.
fn update_command(
    id: ToolId,
    exe: &Path,
    latest: &str,
) -> Result<(PathBuf, Vec<OsString>), String> {
    let own = |args: &[&str]| Ok((exe.to_path_buf(), os_args(args)));
    match id {
        ToolId::Claude | ToolId::Antigravity | ToolId::Grok => own(&["update"]),
        // `codex update` would have npm replace the codex.exe that is running it, which Windows
        // refuses, so npm is called directly, on the folder this Codex is in.
        ToolId::Codex => match codex_npm_package(exe) {
            Some(_) => codex_npm_install(exe, latest),
            None => own(&["update"]),
        },
        ToolId::Ollama => {
            let winget = find_winget().ok_or("winget isn't available on this PC.")?;
            let mut args = os_args(&[
                "upgrade",
                "--id",
                "Ollama.Ollama",
                "-e",
                "--silent",
                "--disable-interactivity",
                "--accept-source-agreements",
                "--accept-package-agreements",
            ]);
            // Windows may remember an older folder than the one Ollama was moved to; without
            // this the update would install a second copy there.
            if let Some(dir) = exe.parent() {
                args.push("--location".into());
                args.push(dir.into());
            }
            Ok((winget, args))
        }
        ToolId::Strata => Err("Strata has no updater.".into()),
    }
}

/// The last line an updater printed, without colour codes, for its error message.
fn last_line(output: &str) -> Option<String> {
    output
        .split(['\n', '\r'])
        .map(|l| {
            let mut clean = String::new();
            let mut escape = false;
            for c in l.chars() {
                match c {
                    '\u{1b}' => escape = true,
                    _ if escape => escape = !c.is_ascii_alphabetic(),
                    _ if !c.is_control() => clean.push(c),
                    _ => {}
                }
            }
            clean.trim().chars().take(200).collect::<String>()
        })
        .rfind(|l| l.chars().any(char::is_alphabetic))
}

/// The updater running now, in the hub's data folder. Because it outlives the hub, a hub that is
/// started again meanwhile reads this and keeps the tool closed until it is done (`resume`).
#[derive(Serialize, serde::Deserialize)]
struct Marker {
    tool: ToolId,
    pid: u32,
    /// Its program's name, as Windows gives a finished process's id to another one.
    exe: String,
}

impl Marker {
    fn path() -> Option<PathBuf> {
        super::PATHS_FILE.get().map(|d| d.join("tool-update.json"))
    }

    fn write(tool: ToolId, pid: u32) -> Option<MarkerGuard> {
        let exe = procs::snapshot().into_iter().find(|p| p.pid == pid)?.exe;
        let bytes = serde_json::to_vec(&Marker { tool, pid, exe }).ok()?;
        std::fs::write(Self::path()?, bytes).ok()?;
        Some(MarkerGuard)
    }

    /// The updater an earlier run of the hub left working.
    fn left_running() -> Option<Marker> {
        let m: Marker = serde_json::from_slice(&std::fs::read(Self::path()?).ok()?).ok()?;
        if !m.is_running(&procs::snapshot()) {
            drop(MarkerGuard); // it finished while the hub was closed
            return None;
        }
        Some(m)
    }

    fn is_running(&self, all: &[procs::ProcInfo]) -> bool {
        all.iter().any(|p| p.pid == self.pid && p.exe == self.exe)
    }
}

/// Removes the marker when the updater is over.
struct MarkerGuard;

impl Drop for MarkerGuard {
    fn drop(&mut self) {
        if let Some(p) = Marker::path() {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Where an updater's output goes.
fn update_log(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("central-update-{name}.log"))
}

/// Runs an updater to its end, without a window and outside any job (see the module comment).
/// Its output goes to a file, so a program the installer leaves running can't hold a pipe open.
fn run_updater(
    id: ToolId,
    program: &Path,
    args: &[OsString],
    log: &Path,
    timeout: Duration,
) -> Result<(), String> {
    let file = std::fs::File::create(log).map_err(|e| format!("Couldn't write a log: {e}."))?;
    let errors = file
        .try_clone()
        .map_err(|e| format!("Couldn't write a log: {e}."))?;
    let mut cmd = Command::new(program);
    process::add_tool_env(&mut cmd, program);
    cmd.args(args)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(file)
        .stderr(errors);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start the updater: {e}."))?;
    let _marker = Marker::write(id, child.id());
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(250));
            }
            Ok(None) => {
                for pid in procs::descendants_of(&procs::snapshot(), child.id()) {
                    procs::terminate(pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                return Err("The updater took too long and was stopped.".into());
            }
            // The tool must not be used while its updater may still run.
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Lost track of the updater: {e}."));
            }
        }
    };
    if status.success() {
        return Ok(());
    }
    let out = std::fs::read(log).unwrap_or_default();
    Err(last_line(&String::from_utf8_lossy(&out))
        .unwrap_or_else(|| format!("The updater ended with {status}.")))
}

/// Leaves Ollama as it was before its update: running, or closed. Its installer starts the app
/// on its own, but not always.
fn settle_ollama(exe: &Path, ran_before: bool) {
    std::thread::sleep(Duration::from_secs(5));
    if !ran_before {
        // None ran when the update began, so these are the installer's. The app goes first, as
        // it starts the server again.
        for name in [OLLAMA_APP, OLLAMA_SERVER] {
            for p in procs::snapshot() {
                if p.exe.eq_ignore_ascii_case(name) {
                    procs::terminate(p.pid);
                }
            }
        }
        return;
    }
    if is_process(OLLAMA_APP) {
        return;
    }
    if let Some(app) = exe.parent().map(|d| d.join(OLLAMA_APP)) {
        let _ = Command::new(app)
            .arg("hidden") // as Windows starts it at sign-in: tray only, no window
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

/// Reads the versions of every tool, in parallel, and sets its state. Tools that are missing or
/// being installed are skipped. The caller holds `PASS`.
fn check_all(app: &AppHandle) {
    let checks: Vec<_> = UPDATABLE
        .into_iter()
        .filter(|id| !is_installing(*id))
        .filter_map(|id| Some((id, detect(id)?)))
        .map(|(id, exe)| {
            set(app, id, |u| u.state = UpdateState::Checking);
            let app = app.clone();
            let check = std::thread::spawn(move || {
                let installed = probe_version(&exe).and_then(|v| version_number(&v));
                let broken = installed.is_none() && id == ToolId::Codex && codex_is_broken(&exe);
                let latest = latest(id, &exe);
                set(&app, id, |u| {
                    *u = checked(installed, latest, u.requested, broken);
                });
            });
            (id, check)
        })
        .collect();
    for (id, check) in checks {
        if check.join().is_err() {
            set(app, id, |u| {
                u.state = UpdateState::Unknown;
                u.message = Some("Central had a problem during the check.".into());
            });
        }
    }
}

/// The state after a check. A `broken` install is offered the newest version although its
/// own can't be read.
fn checked(
    installed: Option<String>,
    latest: Result<String, String>,
    requested: bool,
    broken: bool,
) -> ToolUpdate {
    let (state, latest, message) = match (&installed, latest) {
        (Some(i), Ok(l)) if is_newer(&l, i) => (UpdateState::Available, Some(l), None),
        (Some(_), Ok(l)) => (UpdateState::UpToDate, Some(l), None),
        (None, Ok(l)) if broken => (
            UpdateState::Available,
            Some(l),
            Some("It doesn't start because part of it is missing. Updating reinstalls it.".into()),
        ),
        (None, _) => (
            UpdateState::Unknown,
            None,
            Some("Couldn't read the installed version.".into()),
        ),
        (_, Err(e)) => (
            UpdateState::Unknown,
            None,
            Some(format!("Couldn't check for updates: {e}.")),
        ),
    };
    ToolUpdate {
        requested: requested && state == UpdateState::Available,
        state,
        installed,
        latest,
        message,
        checked_at: Some(crate::providers::now_ms()),
    }
}

/// Puts Codex `previous` back after an update to `target` left it without its program.
/// Returns what to tell the owner. The caller still holds the tool's update lock.
fn roll_back(exe: &Path, target: &str, previous: &str) -> String {
    let restored = codex_npm_install(exe, previous).and_then(|(program, args)| {
        let log = update_log("codex-rollback");
        run_updater(ToolId::Codex, &program, &args, &log, UPDATE_TIMEOUT)
    });
    if restored.is_ok() && codex_has_program(exe) {
        format!("{target} didn't install completely, so {previous} was put back.")
    } else {
        format!("{target} didn't install completely, and {previous} couldn't be put back.")
    }
}

/// Updates one tool now if nothing uses it, else marks it waiting. The caller holds `PASS`.
fn update_one(app: &AppHandle, id: ToolId) {
    let Some((exe, target)) = detect(id).zip(status(id).and_then(|u| u.latest)) else {
        return;
    };
    let wait = |message: String| {
        set(app, id, |u| {
            u.state = UpdateState::Waiting;
            u.message = Some(message);
        });
    };
    if is_installing(id) {
        return;
    }
    let lock = match gate::begin_update(id) {
        Ok(lock) => lock,
        Err(n) => {
            return wait(format!(
                "Updates when Central is done with it ({n} running)."
            ));
        }
    };
    // Looked at with the tool already locked, so nothing of the hub's can start in between.
    if let Some(reason) = outside_use(id, &exe) {
        return wait(reason);
    }
    set(app, id, |u| {
        u.state = UpdateState::Updating;
        u.message = None;
    });
    let ollama_ran = is_process(OLLAMA_APP);
    // What to go back to if npm leaves a Codex that can't start.
    let previous = (id == ToolId::Codex && codex_has_program(&exe))
        .then(|| probe_version(&exe).and_then(|v| version_number(&v)))
        .flatten();
    let mut result = update_command(id, &exe, &target).and_then(|(program, args)| {
        let log = update_log(id.exe_stem());
        run_updater(id, &program, &args, &log, UPDATE_TIMEOUT)
    });
    if let Some(previous) = previous.filter(|_| !codex_has_program(&exe)) {
        result = Err(roll_back(&exe, &target, &previous));
    }
    if id == ToolId::Ollama {
        settle_ollama(&exe, ollama_ran);
    }
    drop(lock);
    let now = detect(id)
        .and_then(|exe| probe_version(&exe))
        .and_then(|v| version_number(&v));
    // The updaters can end without an error and still not have updated, so the version decides.
    let updated = now.as_deref().is_some_and(|n| !is_newer(&target, n));
    set(app, id, |u| {
        u.requested = false;
        u.checked_at = Some(crate::providers::now_ms());
        if updated {
            u.state = UpdateState::UpToDate;
            u.message = None;
        } else {
            u.state = UpdateState::Failed;
            u.message =
                Some(result.err().unwrap_or_else(|| {
                    "The updater finished, but the version didn't change.".into()
                }));
        }
        u.installed = now;
    });
    // A new version can bring new models (T-131).
    match id {
        ToolId::Claude => crate::chats::claude_models::expire(),
        _ => app.state::<crate::chats::runs::ChatRuns>().expire_models(),
    }
}

fn enabled(app: &AppHandle) -> bool {
    app.state::<crate::store::StoreState>()
        .get_settings()
        .auto_update_tools
        .0
}

/// Whether a tool in this state should be updated now.
fn is_due(u: &ToolUpdate, enabled: bool) -> bool {
    matches!(u.state, UpdateState::Available | UpdateState::Waiting) && (enabled || u.requested)
}

/// Updates every tool that is due. The caller holds `PASS`.
fn update_due(app: &AppHandle) {
    for id in UPDATABLE {
        // Read for each tool: an update takes minutes, and the switch may change meanwhile.
        let on = enabled(app);
        let Some(u) = status(id) else { continue };
        if is_due(&u, on) {
            if crate::guard::caught("a tool update", || update_one(app, id)).is_none() {
                set(app, id, |u| {
                    u.requested = false;
                    u.state = UpdateState::Failed;
                    u.message = Some("Central had a problem during the update.".into());
                });
            }
        } else if u.state == UpdateState::Waiting {
            // The switch was turned off while it waited.
            set(app, id, |u| {
                u.state = UpdateState::Available;
                u.message = None;
            });
        }
    }
}

/// The background loop, started once from lib.rs: a check at launch and every 6 hours, and in
/// between a look at whether a waiting tool is free. Costs nothing while no update is due.
pub fn start(app: AppHandle) {
    // Before anything can start a chat: an updater left from the last run keeps its tool.
    let left = Marker::left_running().and_then(|m| Some((gate::begin_update(m.tool).ok()?, m)));
    std::thread::spawn(move || {
        if let Some((lock, marker)) = left {
            let _pass = pass();
            set(&app, marker.tool, |u| u.state = UpdateState::Updating);
            let deadline = Instant::now() + UPDATE_TIMEOUT;
            while marker.is_running(&procs::snapshot()) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_secs(1));
            }
            drop(MarkerGuard);
            drop(lock);
            // The first check reads the version it ended with.
            set(&app, marker.tool, |u| u.state = UpdateState::Unknown);
        }
        std::thread::sleep(FIRST_CHECK);
        let mut last: Option<Instant> = None;
        loop {
            crate::guard::caught("the tool update check", || {
                let _pass = pass();
                if enabled(&app) && last.is_none_or(|t| t.elapsed() >= CHECK_EVERY) {
                    check_all(&app);
                    last = Some(Instant::now());
                }
                update_due(&app);
            });
            std::thread::sleep(POLL);
        }
    });
}

/// "Check for updates" in Settings > Tools. Returns at once; results arrive as events. Does
/// nothing while a check or an update runs.
#[tauri::command]
pub fn tool_check_updates(app: AppHandle) {
    std::thread::spawn(move || {
        if let Some(_pass) = try_pass() {
            check_all(&app);
            update_due(&app);
        }
    });
}

/// "Update now" on one tool, with the switch on or off. If the tool is in use, or another
/// update runs, it waits its turn.
#[tauri::command]
pub fn tool_update_now(app: AppHandle, id: ToolId) -> Result<(), String> {
    let known = status(id).is_some_and(|u| {
        u.latest.is_some()
            && matches!(
                u.state,
                UpdateState::Available | UpdateState::Waiting | UpdateState::Failed
            )
    });
    if !known {
        return Err(format!("There is no update for {} to install.", id.label()));
    }
    set(&app, id, |u| {
        u.requested = true;
        u.state = UpdateState::Waiting;
        u.message = Some("Starts in a moment.".into());
    });
    std::thread::spawn(move || {
        // Busy: the background loop picks the request up.
        if let Some(_pass) = try_pass() {
            update_due(&app);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_and_compared_as_numbers() {
        let v = |t: &str| version_number(t);
        assert_eq!(v("2.1.354 (Claude Code)").as_deref(), Some("2.1.354"));
        assert_eq!(v("codex-cli 0.177.4").as_deref(), Some("0.177.4"));
        assert_eq!(v("client version is 0.40.19").as_deref(), Some("0.40.19"));
        assert_eq!(v("no version 7"), None);
        assert!(is_newer("0.179.0", "0.177.4") && is_newer("1.10", "1.9.9"));
        assert!(!is_newer("1.6.1", "1.6.1") && !is_newer("2.1.352", "2.1.354"));
        assert!(!is_newer("1.6", "1.6.0"));
    }

    #[test]
    fn only_a_plain_version_is_taken_from_a_reply() {
        assert_eq!(
            json_version(r#"{"version":"0.179.0"}"#).as_deref(),
            Some("0.179.0")
        );
        for bad in [
            r#"{"version":"0.179.0 & calc"}"#,
            r#"{"version":"--evil"}"#,
            "{}",
            "<html>",
        ] {
            assert_eq!(json_version(bad), None, "{bad}");
        }
        assert_eq!(
            claude_channel(r#"{"autoUpdatesChannel":"stable"}"#),
            "stable"
        );
        assert_eq!(claude_channel("oops"), "latest");
    }

    #[test]
    fn winget_rows_give_the_newest_version_in_any_language() {
        let with = "Name  Id  Version Verfügbar Quelle\n-----\nOllama version 0.40.17 Ollama.Ollama 0.40.17 0.40.25   winget\n";
        assert_eq!(parse_winget(with).as_deref(), Some("0.40.25"));
        let without = "Ollama version 0.40.25 Ollama.Ollama 0.40.25 winget\n";
        assert_eq!(parse_winget(without).as_deref(), Some("0.40.25"));
        assert_eq!(parse_winget("No installed package found."), None);
    }

    #[test]
    fn a_check_sets_the_state() {
        let some = |v: &str| Some(v.to_string());
        let u = checked(some("1.0.0"), Ok("1.1.0".into()), true, false);
        assert_eq!((u.state, u.requested), (UpdateState::Available, true));
        let u = checked(some("1.1.0"), Ok("1.1.0".into()), true, false);
        assert_eq!((u.state, u.requested), (UpdateState::UpToDate, false));
        let u = checked(some("1.1.0"), Err("offline".into()), false, false);
        assert_eq!(u.state, UpdateState::Unknown);
        assert!(u.message.unwrap().contains("offline"));
        assert_eq!(
            checked(None, Ok("1.0.0".into()), false, false).state,
            UpdateState::Unknown
        );
        let u = checked(None, Ok("1.0.0".into()), false, true);
        assert_eq!(
            (u.state, u.latest.as_deref()),
            (UpdateState::Available, Some("1.0.0"))
        );
        assert!(is_due(&u, true));
        let u = checked(None, Err("offline".into()), false, true);
        assert_eq!(u.state, UpdateState::Unknown);
    }

    #[test]
    fn the_switch_or_a_request_makes_an_update_due_and_a_failure_does_not_repeat() {
        let u = |state, requested| ToolUpdate {
            state,
            requested,
            ..Default::default()
        };
        assert!(is_due(&u(UpdateState::Available, false), true));
        assert!(!is_due(&u(UpdateState::Available, false), false));
        assert!(is_due(&u(UpdateState::Waiting, true), false));
        for s in [
            UpdateState::Failed,
            UpdateState::UpToDate,
            UpdateState::Updating,
        ] {
            assert!(!is_due(&u(s, true), true));
        }
    }

    #[test]
    fn an_npm_codex_is_updated_in_its_own_folder_and_ollama_stays_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("codex.cmd");
        std::fs::write(&shim, "").unwrap();
        // Not from npm: Codex's own updater.
        let (program, args) = update_command(ToolId::Codex, &shim, "0.179.0").unwrap();
        assert_eq!((program, args), (shim.clone(), os_args(&["update"])));

        let package = dir.path().join("node_modules/@openai/codex");
        std::fs::create_dir_all(&package).unwrap();
        std::fs::write(package.join("package.json"), "{}").unwrap();
        if let Ok((_, args)) = update_command(ToolId::Codex, &shim, "0.179.0") {
            assert_eq!(args[3], dir.path().as_os_str());
            assert_eq!(args[4], "@openai/codex@0.179.0");
        }
        if let Ok((_, args)) =
            update_command(ToolId::Ollama, Path::new(r"D:\AI Apps\ollama.exe"), "1.0.0")
        {
            assert_eq!(
                args[args.len() - 2..],
                os_args(&["--location", r"D:\AI Apps"])
            );
        }
    }

    #[test]
    fn a_codex_without_its_windows_program_is_broken() {
        let dir = tempfile::tempdir().unwrap();
        let shim = dir.path().join("codex.cmd");
        // Not from npm: nothing to say about it.
        assert!(!codex_is_broken(&shim));
        let openai = dir.path().join("node_modules/@openai");
        std::fs::create_dir_all(openai.join("codex")).unwrap();
        std::fs::write(openai.join("codex/package.json"), "{}").unwrap();
        assert!(codex_is_broken(&shim));

        let name = format!("codex-{CODEX_PLATFORM}");
        for platform in [
            openai.join("codex/node_modules/@openai").join(&name),
            openai.join(&name),
        ] {
            let bin = platform.join("vendor").join(CODEX_TRIPLE).join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(platform.join("package.json"), "{}").unwrap();
            assert!(codex_is_broken(&shim), "no program yet");
            std::fs::write(bin.join("codex.exe"), "").unwrap();
            assert!(codex_has_program(&shim) && !codex_is_broken(&shim));
            std::fs::remove_dir_all(&platform).unwrap();
        }
    }

    #[test]
    fn a_codex_release_waits_for_its_windows_program() {
        let ask = |answer: Result<&str, &str>| {
            codex_published("0.180.0".into(), |url| {
                assert!(url.ends_with(&format!("/0.180.0-{CODEX_PLATFORM}")));
                answer.map(str::to_string).map_err(str::to_string)
            })
        };
        assert_eq!(ask(Ok("{}")).as_deref(), Ok("0.180.0"));
        assert_eq!(
            ask(Err("the server answered 404")),
            Err("0.180.0 is still being published".into())
        );
        assert_eq!(ask(Err("offline")), Err("offline".into()));
    }

    #[test]
    fn an_updater_from_an_earlier_run_is_known_by_its_id_and_name() {
        let m = Marker {
            tool: ToolId::Codex,
            pid: 7,
            exe: "cmd.exe".into(),
        };
        let p = |pid, exe: &str| procs::ProcInfo {
            pid,
            parent: 1,
            exe: exe.into(),
        };
        assert!(m.is_running(&[p(1, "x.exe"), p(7, "cmd.exe")]));
        assert!(!m.is_running(&[p(7, "notepad.exe"), p(8, "cmd.exe")]));
    }

    #[test]
    fn error_text_is_the_last_line_with_words() {
        let out = "start\n\u{1b}[31mnpm error EBUSY\u{1b}[0m\r\n----\n\n";
        assert_eq!(last_line(out).as_deref(), Some("npm error EBUSY"));
        assert_eq!(last_line(" \n--"), None);
    }

    #[cfg(windows)]
    #[test]
    fn a_running_program_is_noticed() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("deep").join("codex.exe");
        std::fs::create_dir(exe.parent().unwrap()).unwrap();
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("PING.EXE");
        std::fs::copy(ping, &exe).unwrap();
        let mut found = Vec::new();
        programs_in(dir.path(), 2, &mut found);
        assert!(found.len() == 1 && found[0] == exe);
        assert!(!is_running(&exe));
        let mut child = Command::new(&exe)
            .args(["-n", "30", "127.0.0.1"])
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let running = is_running(&exe);
        let _ = child.kill();
        let _ = child.wait();
        assert!(running);
    }

    #[cfg(windows)]
    #[test]
    fn an_updaters_failure_and_time_limit_are_reported() {
        let cmd = PathBuf::from(std::env::var_os("SystemRoot").unwrap())
            .join("System32")
            .join("cmd.exe");
        // Not the real logs: a test run would overwrite what the last update said.
        let dir = tempfile::tempdir().unwrap();
        let run = |id: ToolId, line: &str, limit| {
            run_updater(
                id,
                &cmd,
                &os_args(&["/c", line]),
                &dir.path().join(format!("{}.log", id.exe_stem())),
                Duration::from_secs(limit),
            )
        };
        assert_eq!(run(ToolId::Claude, "exit 0", 20), Ok(()));
        assert_eq!(
            run(ToolId::Codex, "echo it broke& exit 3", 20),
            Err("it broke".into())
        );
        assert!(
            run(ToolId::Strata, "ping -n 30 127.0.0.1", 1)
                .unwrap_err()
                .contains("too long")
        );
    }
}
