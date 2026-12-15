//! Thin, windowless `git` subprocess helpers used by `workspace`.
//! Every command sets `GIT_TERMINAL_PROMPT=0` and `CREATE_NO_WINDOW` on Windows.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Longest a single git command may run (a large `worktree add` or merge included). A hung
/// git (credential helper, lock wait) is killed instead of holding the job's workspace
/// lock forever.
pub const GIT_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// Result of running one git command.
#[derive(Debug, Clone)]
pub struct GitOutput {
    pub stdout: String,
    pub stderr: String,
    pub code: Option<i32>,
}

impl GitOutput {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    pub fn combined_error(&self) -> String {
        let err = self.stderr.trim();
        let out = self.stdout.trim();
        if !err.is_empty() {
            err.to_string()
        } else if !out.is_empty() {
            out.to_string()
        } else {
            format!("git exited with status {:?}", self.code)
        }
    }
}

/// Strips Windows verbatim path prefixes (`\\?\`) so `git` accepts canonicalized paths.
pub fn normalize_git_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// Runs `git -C <cwd> <args...>` with no console window and non-interactive env, killed
/// after `GIT_TIMEOUT`.
pub fn run_git<I, S>(cwd: &Path, args: I) -> Result<GitOutput, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_git_with_timeout(cwd, args, GIT_TIMEOUT)
}

/// `run_git` with an explicit time limit. Output pipes are drained on their own threads so
/// a chatty command can't block on a full pipe while we wait.
pub fn run_git_with_timeout<I, S>(
    cwd: &Path,
    args: I,
    timeout: Duration,
) -> Result<GitOutput, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let dir = normalize_git_path(cwd);
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(&dir)
        .arg("-c")
        .arg("gc.auto=0")
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    run_command(cmd, "git", timeout)
}

/// Runs a prepared command windowless inside a Job Object (so its whole process tree dies
/// with it), with stdin closed, output drained on threads and a time limit. `label` names
/// the program in error messages. Callers set the arguments and environment (T-091: `gh`).
pub fn run_command(mut cmd: Command, label: &str, timeout: Duration) -> Result<GitOutput, String> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    run_command_with_timeout(cmd, label, timeout)
}

/// Runs a prepared command (stdin null, stdout and stderr piped) in a Windows Job Object with
/// no console window, and kills it with every child it started if it runs past `timeout`.
/// Shared by git and the chat worktree helpers (setup command, `gh`), T-101. `label` names the
/// program in error messages.
pub fn run_command_with_timeout(
    mut cmd: Command,
    label: &str,
    timeout: Duration,
) -> Result<GitOutput, String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let job = crate::providers::process::Job::new()
        .map_err(|e| format!("failed to create {label} job object: {e}"))?;
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to start {label}: {e}"))?;
    let mut early_status = None;
    if let Err(e) = job.assign(&child) {
        match child.try_wait() {
            Ok(Some(status)) => early_status = Some(status),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("failed to assign {label} to job object: {e}"));
            }
        }
    }
    let drain = |pipe: Option<Box<dyn Read + Send>>| {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut p) = pipe {
                let _ = p.read_to_end(&mut buf);
            }
            let _ = tx.send(buf);
        });
        rx
    };
    let out = drain(
        child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );
    let err = drain(
        child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>),
    );

    let status = if let Some(status) = early_status {
        job.terminate();
        status
    } else {
        let deadline = Instant::now() + timeout;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    // Kill any lingering hook or grandchild still holding stdout/stderr pipes.
                    job.terminate();
                    break status;
                }
                Ok(None) if Instant::now() >= deadline => {
                    job.terminate();
                    let _ = child.wait();
                    let _ = out.recv_timeout(Duration::from_millis(500));
                    let _ = err.recv_timeout(Duration::from_millis(500));
                    return Err(format!(
                        "{label} timed out after {}",
                        format_timeout(timeout)
                    ));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(e) => {
                    job.terminate();
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = out.recv_timeout(Duration::from_millis(500));
                    let _ = err.recv_timeout(Duration::from_millis(500));
                    return Err(format!("failed to wait for {label}: {e}"));
                }
            }
        }
    };
    let stdout = out.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    let stderr = err.recv_timeout(Duration::from_secs(2)).unwrap_or_default();

    Ok(GitOutput {
        stdout: String::from_utf8_lossy(&stdout).into_owned(),
        stderr: String::from_utf8_lossy(&stderr).into_owned(),
        code: status.code(),
    })
}

fn format_timeout(timeout: Duration) -> String {
    if timeout >= Duration::from_secs(1) {
        format!("{}s", timeout.as_secs())
    } else {
        format!("{}ms", timeout.as_millis())
    }
}

/// Runs a git command and returns stdout without trailing whitespace on exit code 0.
/// Leading spaces are kept: `status --porcelain` lines start with a significant space.
pub fn run_git_ok<I, S>(cwd: &Path, args: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = run_git(cwd, args)?;
    if out.success() {
        Ok(out.stdout.trim_end().to_string())
    } else {
        Err(out.combined_error())
    }
}

/// Returns true if `user.name` and `user.email` are already configured in `cwd`.
pub fn has_git_identity(cwd: &Path) -> bool {
    let has_name = run_git(cwd, ["config", "user.name"])
        .map(|o| o.success() && !o.stdout.trim().is_empty())
        .unwrap_or(false);
    let has_email = run_git(cwd, ["config", "user.email"])
        .map(|o| o.success() && !o.stdout.trim().is_empty())
        .unwrap_or(false);
    has_name && has_email
}

/// Runs a git command that creates a commit/merge, supplying a local fallback identity
/// via `-c` flags only when the repository has no `user.name`/`user.email` configured.
/// Never writes to git config files.
pub fn run_git_with_identity<I, S>(cwd: &Path, args: I) -> Result<GitOutput, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    run_git_with_identity_timeout(cwd, args, GIT_TIMEOUT)
}

/// `run_git_with_identity` with an explicit timeout. Called by `run_git_with_identity` and
/// `workspace::JobWorkspace::merge_task_with_timeout`.
pub fn run_git_with_identity_timeout<I, S>(
    cwd: &Path,
    args: I,
    timeout: Duration,
) -> Result<GitOutput, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut full_args: Vec<std::ffi::OsString> = Vec::new();
    if !has_git_identity(cwd) {
        full_args.push("-c".into());
        full_args.push("user.name=Central Hub".into());
        full_args.push("-c".into());
        full_args.push("user.email=central-hub@localhost".into());
    }
    for arg in args {
        full_args.push(arg.as_ref().to_os_string());
    }
    run_git_with_timeout(cwd, full_args, timeout)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn run_git_with_timeout_kills_child_tree_on_timeout() {
        let tmp = TempDir::new().unwrap();
        let started = Instant::now();
        let err = run_git_with_timeout(
            tmp.path(),
            ["-c", "alias.hang=!sh -c 'sleep 30'", "hang"],
            Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(err.contains("timed out"), "unexpected error: {err}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "grandchild kept pipe open after timeout ({:?})",
            started.elapsed()
        );
    }
}
