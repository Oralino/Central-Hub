//! Starting Ollama for a subagent (T-141), and listing what it has installed while it isn't
//! running. A server the hub starts lives in a kill-on-close job, so it ends with the hub.
//! One started by anyone else is never touched.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::{ollama, process};

const START_WAIT: Duration = Duration::from_secs(30);
/// The context models load with on a server the hub starts. Ollama's own default (4096 on most
/// PCs) is under what a subagent needs (`subagents::context_guard`). A model's own `num_ctx`
/// and the owner's `OLLAMA_CONTEXT_LENGTH` both win.
const CONTEXT: &str = "32768";

/// How long after a subagent asked for it an update leaves the hub's server alone: its model
/// may not be loaded yet.
const KEEP_AFTER_USE: Duration = Duration::from_secs(600);

/// The server the hub started, held until the hub closes (or an update needs it gone).
static OURS: Mutex<Option<process::Job>> = Mutex::new(None);
static LAST_USE: Mutex<Option<Instant>> = Mutex::new(None);

fn running() -> bool {
    ollama::check_status(ollama::DEFAULT_BASE_URL, Duration::from_millis(500)).running
}

/// Returns once Ollama answers, starting `ollama serve` with no window if nothing does.
/// Called on a subagent's own thread before it launches (`subagents`).
pub fn ensure_running(cancel: &AtomicBool, status: &dyn Fn(&str)) -> Result<(), String> {
    // One start at a time: two servers would fight for the port.
    let mut ours = OURS.lock().unwrap_or_else(|e| e.into_inner());
    *LAST_USE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    if running() {
        return Ok(());
    }
    if crate::tools::gate::updating(crate::tools::ToolId::Ollama) {
        return Err("Ollama is being updated. Try again in a few minutes.".into());
    }
    status("Starting Ollama");
    let exe = crate::tools::find_ollama().ok_or("Ollama isn't installed.")?;
    // One the hub started earlier that stopped answering goes first.
    *ours = None;
    let job = process::Job::new().map_err(|e| format!("Couldn't start Ollama: {e}."))?;
    let mut cmd = Command::new(&exe);
    cmd.arg("serve")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if std::env::var_os("OLLAMA_CONTEXT_LENGTH").is_none() {
        cmd.env("OLLAMA_CONTEXT_LENGTH", CONTEXT);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Couldn't start Ollama: {e}."))?;
    if let Err(e) = job.assign(&child) {
        let _ = child.kill();
        return Err(format!("Couldn't start Ollama: {e}."));
    }
    let deadline = Instant::now() + START_WAIT;
    while !running() {
        if cancel.load(Ordering::SeqCst) {
            return Err("Stopped while Ollama was starting.".into());
        }
        if matches!(child.try_wait(), Ok(Some(_))) || Instant::now() >= deadline {
            return Err("Ollama didn't start. Open Ollama and try again.".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    *ours = Some(job);
    Ok(())
}

/// Ends the hub's own server when it holds no model and no subagent asked for it lately, so
/// an update can replace Ollama.
pub fn stop_if_idle() {
    let mut ours = OURS.lock().unwrap_or_else(|e| e.into_inner());
    let recent = LAST_USE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_some_and(|at| at.elapsed() < KEEP_AFTER_USE);
    if ours.is_some()
        && !recent
        && ollama::loaded_models(ollama::DEFAULT_BASE_URL, Duration::from_secs(2))
            .is_ok_and(|m| m.is_empty())
    {
        *ours = None;
    }
}

/// Ollama's models folder: `OLLAMA_MODELS`, else `.ollama\models` in the user folder.
fn models_dir() -> Option<PathBuf> {
    std::env::var_os("OLLAMA_MODELS")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join(".ollama").join("models"))
        })
}

/// The installed models' names, read from disk without starting anything.
pub fn installed_models() -> Vec<String> {
    models_dir().map(|d| read_manifests(&d)).unwrap_or_default()
}

/// Names from `manifests\<host>\<namespace>\<model>\<tag>`, written as Ollama does: the
/// default host and its `library` namespace are left out. Newer Ollama versions write
/// `manifests-v2` (host `ollama.com`) beside the old folder, so both are read.
fn read_manifests(models: &Path) -> Vec<String> {
    fn entries(dir: &Path) -> Vec<(String, PathBuf)> {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
            .collect()
    }
    let mut out = Vec::new();
    let hosts = ["manifests", "manifests-v2"]
        .into_iter()
        .flat_map(|folder| entries(&models.join(folder)));
    for (host, path) in hosts {
        for (space, path) in entries(&path) {
            for (model, path) in entries(&path) {
                for (tag, path) in entries(&path) {
                    if !path.is_file() {
                        continue;
                    }
                    let name = match (host.as_str(), space.as_str()) {
                        ("registry.ollama.ai" | "ollama.com", "library") => {
                            format!("{model}:{tag}")
                        }
                        ("registry.ollama.ai" | "ollama.com", _) => {
                            format!("{space}/{model}:{tag}")
                        }
                        _ => format!("{host}/{space}/{model}:{tag}"),
                    };
                    out.push(name);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_names_are_written_as_ollama_writes_them() {
        let root = std::env::temp_dir().join(format!("hub-ollama-{}", std::process::id()));
        for path in [
            "manifests/registry.ollama.ai/library/llama3.1/latest",
            "manifests/registry.ollama.ai/someone/tiny/q4",
            "manifests/hf.co/org/repo/Q8",
            "manifests-v2/ollama.com/library/llama3.1/latest",
            "manifests-v2/ollama.com/library/qwen/latest",
        ] {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "{}").unwrap();
        }
        assert_eq!(
            read_manifests(&root),
            [
                "hf.co/org/repo:Q8",
                "llama3.1:latest",
                "qwen:latest",
                "someone/tiny:q4"
            ]
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
