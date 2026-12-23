//! One folder per running Central for the files of that run (T-152): `runtime/<process id>/`.
//! It holds what only this process can answer for: the browser tools' MCP config (port and
//! token), the approval configs and the list of project files the browser tools touched. A dev
//! app beside an installed one shares the app data folder, and with one set of files the
//! second start overwrote or deleted what the first one's chats still used.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::browser::agy;
use crate::terminal::procs::{self, ProcInfo};

/// This process's own folder under `root`, empty. Called once at launch, before anything is
/// written there. Cleans up after Centrals that are gone: puts back the project files their
/// browser tools touched, then deletes their folders. Folders of running ones are left alone.
pub fn prepare(root: &Path) -> PathBuf {
    let me = std::process::id();
    let _ = std::fs::create_dir_all(root);
    // One Central at a time, so one that starts at the same moment can't have its new folder
    // deleted as an old one's. Without the lock nothing is cleaned up; a later launch does it.
    let lock = lock(root);
    if lock.is_some() {
        // Folders first, processes second: a folder seen here belongs to a process that had
        // already started, so it can't be missing from the process list while it runs.
        let found = run_folders(root);
        clean(root, &found, me, &procs::snapshot());
    }
    let own = root.join(me.to_string());
    let _ = std::fs::create_dir_all(&own);
    own
}

/// The cleanup lock, held until the returned file is dropped (Windows also frees it if the
/// process dies). None when another Central still holds it after two seconds.
fn lock(root: &Path) -> Option<File> {
    let file = File::create(root.join("cleanup.lock")).ok()?;
    for _ in 0..40 {
        match file.try_lock() {
            Ok(()) => return Some(file),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
            Err(TryLockError::Error(_)) => return None,
        }
    }
    None
}

/// The run folders in `root` with the process id each is named after.
fn run_folders(root: &Path) -> Vec<(u32, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((e.file_name().to_str()?.parse().ok()?, e.path())))
        .collect()
}

fn clean(root: &Path, found: &[(u32, PathBuf)], me: u32, running: &[ProcInfo]) {
    // Our own program name; a reused id that now belongs to another program doesn't count.
    let Some(name) = running.iter().find(|p| p.pid == me).map(|p| &p.exe) else {
        // No usable process list: nothing can be called dead.
        return;
    };
    let other = |pid: u32| {
        running
            .iter()
            .any(|p| p.pid == pid && pid != me && p.exe.eq_ignore_ascii_case(name))
    };
    for (pid, dir) in found {
        if !other(*pid) {
            agy::recover(dir);
            let _ = std::fs::remove_dir_all(dir);
        }
    }
    // Versions up to 0.1.7 keep their files in `root` itself. They may still be in use while any
    // other Central runs, and a chat fails to start when its config file is missing.
    if !running.iter().any(|p| other(p.pid)) {
        agy::recover(root);
        let _ = std::fs::remove_file(root.join("browser-mcp.json"));
        let _ = std::fs::remove_dir_all(root.join("approvals"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, exe: &str) -> ProcInfo {
        ProcInfo {
            pid,
            parent: 1,
            exe: exe.into(),
        }
    }

    /// A run folder with a browser config, and a leftovers list naming a file the hub made in
    /// `project`.
    fn run_folder(dir: &Path, project: &Path) -> PathBuf {
        std::fs::create_dir_all(dir.join("approvals")).unwrap();
        std::fs::write(dir.join("browser-mcp.json"), "{}").unwrap();
        std::fs::write(dir.join("approvals").join("approve-1.json"), "{}").unwrap();
        std::fs::create_dir_all(project).unwrap();
        let touched = project.join("mcp_config.json");
        std::fs::write(&touched, "{}").unwrap();
        let list = serde_json::json!([{ "path": touched, "original": null, "made_dir": false }]);
        std::fs::write(dir.join(agy::LEFTOVERS), list.to_string()).unwrap();
        touched
    }

    #[test]
    fn a_second_central_leaves_the_running_ones_files_alone() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("runtime");
        let live = run_folder(&root.join("10"), &t.path().join("live"));
        let dead = run_folder(&root.join("11"), &t.path().join("dead"));
        let reused = run_folder(&root.join("12"), &t.path().join("reused"));
        let old = run_folder(&root, &t.path().join("old"));
        let running = [
            proc(10, "Central-Hub.exe"),
            proc(12, "notepad.exe"),
            proc(20, "central-hub.exe"),
        ];
        clean(&root, &run_folders(&root), 20, &running);
        assert!(root.join("10").join("browser-mcp.json").exists());
        assert!(root.join("10/approvals/approve-1.json").exists());
        assert!(live.exists(), "the running Central still needs it");
        assert!(!root.join("11").exists() && !dead.exists());
        assert!(!root.join("12").exists() && !reused.exists());
        // An older version may be the one that runs, so its files stay too.
        assert!(root.join("browser-mcp.json").exists() && old.exists());
        assert!(root.join("approvals").exists());
    }

    #[test]
    fn the_only_central_clears_everything_left_behind() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("runtime");
        // Our own id was used by an earlier run that crashed.
        let own = run_folder(&root.join("20"), &t.path().join("own"));
        let old = run_folder(&root, &t.path().join("old"));
        std::fs::create_dir_all(root.join("keep-me")).unwrap();
        clean(
            &root,
            &run_folders(&root),
            20,
            &[proc(20, "central-hub.exe")],
        );
        assert!(!root.join("20").exists() && !own.exists());
        assert!(!root.join("browser-mcp.json").exists() && !old.exists());
        assert!(!root.join("approvals").exists());
        assert!(root.join("keep-me").exists(), "not a run folder");
    }

    #[test]
    fn nothing_is_deleted_without_a_process_list() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("runtime");
        let touched = run_folder(&root.join("11"), &t.path().join("p"));
        clean(&root, &run_folders(&root), 20, &[]);
        assert!(root.join("11").join("browser-mcp.json").exists() && touched.exists());
    }

    #[test]
    fn a_central_that_is_cleaning_up_keeps_others_from_it() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("runtime");
        let touched = run_folder(&root.join("999999999"), &t.path().join("p"));
        let held = lock(&root).unwrap();
        let own = prepare(&root);
        assert!(own.is_dir(), "it still starts, with its own folder");
        assert!(root.join("999999999").exists() && touched.exists());
        drop(held);
        prepare(&root);
        if cfg!(windows) {
            assert!(!root.join("999999999").exists() && !touched.exists());
        }
    }

    #[test]
    fn prepare_gives_this_process_an_empty_folder() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("runtime");
        let own = prepare(&root);
        assert_eq!(own, root.join(std::process::id().to_string()));
        std::fs::write(own.join("browser-mcp.json"), "{}").unwrap();
        assert_eq!(prepare(&root), own);
        if cfg!(windows) {
            assert_eq!(std::fs::read_dir(&own).unwrap().count(), 0);
        }
    }
}
