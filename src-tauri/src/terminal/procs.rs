//! Process-tree helpers for a terminal's shell (Windows Toolhelp snapshot).
//!
//! Limits (best effort): a snapshot is a moment in time; a process whose parent has already
//! exited is no longer linked to the shell, so a detached background program is not seen; and
//! Windows may reuse a parent's id, which can very rarely link an unrelated process.

/// A process in a snapshot.
#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub parent: u32,
    pub exe: String,
}

#[cfg(windows)]
pub fn snapshot() -> Vec<ProcInfo> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    // SAFETY: plain Win32 calls; the snapshot handle is closed before returning and the entry
    // struct is zero-initialised with its `dwSize` set as the API requires.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            out.push(ProcInfo {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                exe: String::from_utf16_lossy(&entry.szExeFile[..len]),
            });
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

#[cfg(not(windows))]
pub fn snapshot() -> Vec<ProcInfo> {
    Vec::new()
}

/// Console helper processes that belong to the pseudo console, not to what the user runs.
fn is_console_helper(exe: &str) -> bool {
    let e = exe.to_ascii_lowercase();
    e == "conhost.exe" || e == "openconsole.exe"
}

/// Direct children of `root` in `procs`, without console helpers.
pub fn children_of(procs: &[ProcInfo], root: u32) -> Vec<ProcInfo> {
    procs
        .iter()
        .filter(|p| p.parent == root && p.pid != root && !is_console_helper(&p.exe))
        .cloned()
        .collect()
}

/// All descendants of `root` (children, their children, ...), each once.
pub fn descendants_of(procs: &[ProcInfo], root: u32) -> Vec<u32> {
    let mut found: Vec<u32> = Vec::new();
    let mut queue = vec![root];
    while let Some(parent) = queue.pop() {
        for p in procs {
            if p.parent == parent && p.pid != root && !found.contains(&p.pid) {
                found.push(p.pid);
                queue.push(p.pid);
            }
        }
    }
    found
}

#[cfg(windows)]
pub fn terminate(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: the handle is only used for this call and closed right after.
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            TerminateProcess(h, 1);
            CloseHandle(h);
        }
    }
}

#[cfg(not(windows))]
pub fn terminate(_pid: u32) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, exe: &str) -> ProcInfo {
        ProcInfo {
            pid,
            parent,
            exe: exe.into(),
        }
    }

    #[test]
    fn children_skip_console_helpers() {
        let procs = vec![
            p(10, 1, "pwsh.exe"),
            p(11, 10, "conhost.exe"),
            p(12, 10, "node.exe"),
            p(13, 99, "other.exe"),
        ];
        let kids = children_of(&procs, 10);
        assert_eq!(kids.len(), 1);
        assert_eq!(kids[0].pid, 12);
    }

    #[test]
    fn descendants_walk_the_whole_tree_once() {
        let procs = vec![
            p(10, 1, "pwsh.exe"),
            p(12, 10, "npm.exe"),
            p(13, 12, "node.exe"),
            p(14, 13, "esbuild.exe"),
            p(20, 2, "other.exe"),
        ];
        let mut d = descendants_of(&procs, 10);
        d.sort_unstable();
        assert_eq!(d, vec![12, 13, 14]);
    }

    #[test]
    fn a_parent_cycle_cannot_loop_forever() {
        let procs = vec![p(10, 11, "a.exe"), p(11, 10, "b.exe")];
        let d = descendants_of(&procs, 10);
        assert_eq!(d, vec![11]);
    }
}
