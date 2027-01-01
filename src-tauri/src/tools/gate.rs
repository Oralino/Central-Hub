//! Keeps a tool's runs and its update apart (T-132). Every CLI process the hub starts holds a
//! `Use` while it lives (`process::spawn_in_job` puts it on the process's job); an update takes
//! the tool's `Lock`, which it only gets while nothing uses the tool. A run that starts during
//! an update waits for it, so a chat never launches a half-replaced program.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::ToolId;

/// How long a new run waits for an update before it gives up with a message. Most updates take
/// less; longer would leave the owner looking at a chat that says nothing.
const WAIT: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
struct Slot {
    users: usize,
    updating: bool,
}

/// The state of every tool. One for the whole app (`GATE`); its own type so a test can have one.
struct Gate {
    slots: Mutex<[Slot; ToolId::ALL.len()]>,
    changed: Condvar,
}

static GATE: Gate = Gate::new();

impl Gate {
    const fn new() -> Self {
        Gate {
            slots: Mutex::new(
                [Slot {
                    users: 0,
                    updating: false,
                }; ToolId::ALL.len()],
            ),
            changed: Condvar::new(),
        }
    }

    fn slots(&self) -> MutexGuard<'_, [Slot; ToolId::ALL.len()]> {
        self.slots.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn enter(&'static self, id: ToolId, wait: Duration) -> io::Result<Use> {
        let deadline = Instant::now() + wait;
        let mut s = self.slots();
        while s[id as usize].updating {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::Error::other(format!(
                    "{} is being updated. Try again in a few minutes",
                    id.label()
                )));
            }
            s = self
                .changed
                .wait_timeout(s, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        s[id as usize].users += 1;
        Ok(Use(self, id))
    }

    fn begin_update(&'static self, id: ToolId) -> Result<Lock, usize> {
        let mut s = self.slots();
        let slot = &mut s[id as usize];
        if slot.users > 0 || slot.updating {
            return Err(slot.users);
        }
        slot.updating = true;
        Ok(Lock(self, id))
    }

    fn updating(&self, id: ToolId) -> bool {
        self.slots()[id as usize].updating
    }
}

/// Which tool a command line runs. Codex installed by npm runs as `node ...\codex.js`.
fn tool_of(program: &Path, args: &[OsString]) -> Option<ToolId> {
    let stem = |p: &Path| {
        p.file_stem()
            .map(|s| s.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default()
    };
    let name = stem(program);
    if name == "node" {
        let script = args.first().map(Path::new)?;
        return (stem(script) == "codex").then_some(ToolId::Codex);
    }
    ToolId::ALL.into_iter().find(|id| id.exe_stem() == name)
}

/// One running process of a tool; dropped when it is over.
pub struct Use(&'static Gate, ToolId);

impl Drop for Use {
    fn drop(&mut self) {
        self.0.slots()[self.1 as usize].users -= 1;
        self.0.changed.notify_all();
    }
}

/// The right to replace a tool's program; new runs wait until it is dropped.
pub struct Lock(&'static Gate, ToolId);

impl Drop for Lock {
    fn drop(&mut self) {
        self.0.slots()[self.1 as usize].updating = false;
        self.0.changed.notify_all();
    }
}

/// Registers a process about to start. Waits while the tool is being updated. `None` for a
/// program that isn't one of the tools. Called by every launcher of a tool's CLI.
pub fn enter(program: &Path, args: &[OsString]) -> io::Result<Option<Use>> {
    tool_of(program, args)
        .map(|id| GATE.enter(id, WAIT))
        .transpose()
}

/// Registers a use of Ollama over HTTP, which starts no process: held for each request that can
/// load or run a model. Called by `providers::http` and `ollama_relay`.
pub fn enter_ollama() -> io::Result<Use> {
    GATE.enter(ToolId::Ollama, WAIT)
}

/// Takes the tool for an update, or says how many processes of it are running (0 when another
/// update has it). Called by `updates::update_one`.
pub fn begin_update(id: ToolId) -> Result<Lock, usize> {
    GATE.begin_update(id)
}

/// True while `id` is being replaced. Background reads (model lists, version probes) skip the
/// tool then instead of waiting.
pub fn updating(id: ToolId) -> bool {
    GATE.updating(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_is_matched_to_its_tool() {
        let t = |p: &str, a: &[&str]| {
            let args: Vec<OsString> = a.iter().map(Into::into).collect();
            tool_of(Path::new(p), &args)
        };
        assert_eq!(t(r"C:\x\claude.exe", &["-p"]), Some(ToolId::Claude));
        assert_eq!(t(r"C:\x\AGY.EXE", &["acp"]), Some(ToolId::Antigravity));
        assert_eq!(t(r"C:\x\codex.cmd", &[]), Some(ToolId::Codex));
        assert_eq!(
            t(r"C:\n\node.exe", &[r"C:\npm\codex\bin\codex.js", "exec"]),
            Some(ToolId::Codex)
        );
        assert_eq!(t(r"C:\n\node.exe", &["server.js"]), None);
        assert_eq!(t("git", &["status"]), None);
    }

    #[test]
    fn runs_and_an_update_never_overlap() {
        let gate: &'static Gate = Box::leak(Box::new(Gate::new()));
        let id = ToolId::Codex;
        let a = gate.enter(id, WAIT).unwrap();
        let b = gate.enter(id, WAIT).unwrap();
        assert_eq!(gate.begin_update(id).err(), Some(2));
        drop(a);
        assert_eq!(gate.begin_update(id).err(), Some(1));
        drop(b);

        let lock = gate.begin_update(id).ok().unwrap();
        assert!(gate.updating(id) && !gate.updating(ToolId::Claude));
        assert_eq!(gate.begin_update(id).err(), Some(0));
        let refused = gate.enter(id, Duration::from_millis(20)).err().unwrap();
        assert!(refused.to_string().contains("being updated"));

        let waiting = std::thread::spawn(move || gate.enter(id, WAIT).unwrap());
        std::thread::sleep(Duration::from_millis(50));
        assert!(!waiting.is_finished());
        drop(lock);
        drop(waiting.join().unwrap());
        assert!(!gate.updating(id));
        assert!(gate.begin_update(id).is_ok());
    }
}
