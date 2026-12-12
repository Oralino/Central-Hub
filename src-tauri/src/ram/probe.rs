//! Reads processes and their memory from Windows (T-063). Read-only: a process snapshot from
//! Toolhelp and each process's private working set from `K32GetProcessMemoryInfo`, the same
//! "Private WS" figure `scripts/measure-ram.ps1` and Task Manager's "Memory" column use.

/// One running process: its id, its parent's id and its file name in lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

#[cfg(windows)]
pub use win::{private_bytes, processes};

#[cfg(windows)]
mod win {
    use super::Proc;
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

    /// Every process on the PC now. Empty when the snapshot can't be taken.
    pub fn processes() -> Vec<Proc> {
        // SAFETY: plain snapshot call; the handle is closed below.
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return Vec::new();
        }
        let mut out = Vec::new();
        // SAFETY: a zeroed PROCESSENTRY32W with dwSize set is what Process32FirstW expects.
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        // SAFETY: `snap` is a valid snapshot and `entry` is initialised as required.
        let mut more = unsafe { Process32FirstW(snap, &mut entry) } != 0;
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            out.push(Proc {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                name: String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase(),
            });
            // SAFETY: same snapshot and entry as above.
            more = unsafe { Process32NextW(snap, &mut entry) } != 0;
        }
        // SAFETY: closed exactly once.
        unsafe { CloseHandle(snap) };
        out
    }

    /// The process's private working set in bytes, or `None` when it can't be opened (gone,
    /// or a protected system process).
    pub fn private_bytes(pid: u32) -> Option<u64> {
        // SAFETY: OpenProcess returns null on failure, checked before use.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: zeroed counters are valid; `cb` tells the call which layout it fills.
        let mut ex2: PROCESS_MEMORY_COUNTERS_EX2 = unsafe { std::mem::zeroed() };
        ex2.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
        // SAFETY: the handle is open and `ex2` is `cb` bytes long.
        let ok = unsafe {
            K32GetProcessMemoryInfo(
                handle,
                (&raw mut ex2).cast::<PROCESS_MEMORY_COUNTERS>(),
                ex2.cb,
            )
        } != 0;
        let bytes = if ok {
            Some(ex2.PrivateWorkingSetSize as u64)
        } else {
            // Windows before 10 1809 has no EX2: fall back to the private commit.
            // SAFETY: as above, with the older layout.
            let mut ex: PROCESS_MEMORY_COUNTERS_EX = unsafe { std::mem::zeroed() };
            ex.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            let ok = unsafe {
                K32GetProcessMemoryInfo(
                    handle,
                    (&raw mut ex).cast::<PROCESS_MEMORY_COUNTERS>(),
                    ex.cb,
                )
            } != 0;
            ok.then_some(ex.PrivateUsage as u64)
        };
        // SAFETY: closed exactly once.
        unsafe { CloseHandle(handle) };
        bytes
    }
}

// The hub is Windows-only; these stand-ins keep the crate building and testable elsewhere.
#[cfg(not(windows))]
pub fn processes() -> Vec<Proc> {
    Vec::new()
}

#[cfg(not(windows))]
pub fn private_bytes(_pid: u32) -> Option<u64> {
    None
}
