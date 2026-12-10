//! Thin, windowless `git` subprocess helpers used by `workspace`.
//! Every command sets `GIT_TERMINAL_PROMPT=0` and `CREATE_NO_WINDOW` on Windows.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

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

/// Runs `git -C <cwd> <args...>` with no console window and non-interactive env.
pub fn run_git<I, S>(cwd: &Path, args: I) -> Result<GitOutput, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let dir = normalize_git_path(cwd);
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(&dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output: Output = cmd
        .output()
        .map_err(|e| format!("failed to start git: {e}"))?;

    Ok(GitOutput {
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        code: output.status.code(),
    })
}

/// Runs a git command and returns trimmed stdout on exit code 0.
pub fn run_git_ok<I, S>(cwd: &Path, args: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = run_git(cwd, args)?;
    if out.success() {
        Ok(out.stdout.trim().to_string())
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
    run_git(cwd, full_args)
}
