//! Worktree-scoped tool sandbox for Harness B (`read_file`, `write_file`, `list_dir`,
//! `run_command`). Enforces canonical path confinement, explicit command allowlisting,
//! output caps, and Job Object process cancellation via `crate::providers::process`.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fmt;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::cancel::CancelToken;
use crate::providers::ProviderEvent;
use crate::providers::process::{self, CliCommand, Limits};
use crate::workspace::git::normalize_git_path;

/// Default maximum bytes returned by `read_file`.
pub const DEFAULT_MAX_READ_BYTES: usize = 64 * 1024;
/// Default maximum bytes accepted by `write_file`.
pub const DEFAULT_MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;
/// Default maximum stdout bytes captured by `run_command`.
pub const DEFAULT_MAX_COMMAND_OUTPUT_BYTES: usize = 64 * 1024;
/// Default maximum directory entries returned by `list_dir`.
pub const DEFAULT_MAX_LIST_ENTRIES: usize = 256;

/// Safe read-only `git` subcommands permitted when `git` is on the command allowlist.
const ALLOWED_GIT_SUBCOMMANDS: [&str; 7] = [
    "status",
    "diff",
    "log",
    "show",
    "rev-parse",
    "ls-files",
    "grep",
];

/// Errors returned by `WorktreeSandbox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxError {
    PathEscape(String),
    ProtectedPath(String),
    CommandNotAllowed(String),
    InvalidArgument(String),
    OutputTooLarge(String),
    NotFound(String),
    Cancelled,
    TimedOut,
    Io(String),
}

impl SandboxError {
    /// True when the error represents a policy refusal (escape, protected path, disallowed cmd).
    pub fn is_refusal(&self) -> bool {
        matches!(
            self,
            Self::PathEscape(_) | Self::ProtectedPath(_) | Self::CommandNotAllowed(_)
        )
    }
}

impl fmt::Display for SandboxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::PathEscape(msg) => write!(f, "path escapes worktree: {msg}"),
            Self::ProtectedPath(msg) => write!(f, "protected path cannot be modified: {msg}"),
            Self::CommandNotAllowed(msg) => write!(f, "command not allowed: {msg}"),
            Self::InvalidArgument(msg) => write!(f, "invalid argument: {msg}"),
            Self::OutputTooLarge(msg) => write!(f, "size limit exceeded: {msg}"),
            Self::NotFound(msg) => write!(f, "path not found: {msg}"),
            Self::Cancelled => write!(f, "command cancelled"),
            Self::TimedOut => write!(f, "command timed out"),
            Self::Io(msg) => write!(f, "io error: {msg}"),
        }
    }
}

impl std::error::Error for SandboxError {}

/// Explicit command allowlist for `run_command`.
/// Shells (`cmd`, `powershell`, `pwsh`, `bash`, `sh`, `wsl`) and arbitrary paths are never
/// allowed unless explicitly constructed for a test; even then, path separators and shell
/// characters in `program` are always rejected.
#[derive(Debug, Clone)]
pub struct CommandAllowlist {
    allowed: BTreeSet<String>,
    /// Owner opted in to full access: any bare program name is allowed (still no paths).
    any: bool,
}

impl Default for CommandAllowlist {
    fn default() -> Self {
        Self::from_names([
            "cargo", "rustc", "rustfmt", "npm", "npx", "node", "pnpm", "yarn", "python", "python3",
            "pytest", "git", "go", "dotnet", "tsc", "vitest", "jest",
        ])
    }
}

impl CommandAllowlist {
    pub fn from_names<I, S>(names: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let allowed = names
            .into_iter()
            .map(|s| normalize_program_key(s.as_ref()))
            .filter(|s| !s.is_empty())
            .collect();
        Self {
            allowed,
            any: false,
        }
    }

    /// Allows any program by bare name (including shells), for workers the owner gave full
    /// access in Settings; argument and `git` option checks are skipped too. Called by
    /// `orchestrator::launchers`.
    pub fn unrestricted() -> Self {
        Self {
            allowed: BTreeSet::new(),
            any: true,
        }
    }

    /// Validates `program` and `args` against the allowlist and returns the canonical command key.
    pub fn validate(&self, program: &str, args: &[String]) -> Result<String, SandboxError> {
        let trimmed = program.trim();
        if trimmed.is_empty() {
            return Err(SandboxError::CommandNotAllowed(
                "program name is empty".into(),
            ));
        }
        if trimmed.contains('\0')
            || trimmed.contains('/')
            || trimmed.contains('\\')
            || trimmed.contains(':')
            || trimmed.contains("..")
            || trimmed.chars().any(char::is_whitespace)
        {
            return Err(SandboxError::CommandNotAllowed(format!(
                "program must be a bare allowlisted command name, got '{trimmed}'"
            )));
        }

        let key = normalize_program_key(trimmed);
        if self.any {
            return Ok(key);
        }
        if !self.allowed.contains(&key) {
            return Err(SandboxError::CommandNotAllowed(format!(
                "'{trimmed}' is not in the command allowlist"
            )));
        }

        for arg in args {
            if arg.contains('\0') {
                return Err(SandboxError::InvalidArgument(
                    "argument contains NUL byte".into(),
                ));
            }
        }

        if key == "git" {
            validate_git_args(args)?;
        }

        Ok(key)
    }
}

fn normalize_program_key(program: &str) -> String {
    let lower = program.trim().to_ascii_lowercase();
    for ext in [".exe", ".cmd", ".bat", ".com"] {
        if let Some(stem) = lower.strip_suffix(ext) {
            return stem.to_string();
        }
    }
    lower
}

/// Also used by `approvals::safe` (T-209).
pub(crate) fn validate_git_args(args: &[String]) -> Result<(), SandboxError> {
    let Some(first) = args.first() else {
        return Err(SandboxError::CommandNotAllowed(
            "git requires an allowlisted subcommand".into(),
        ));
    };
    // Block top-level flags like `-C`, `-c`, `--git-dir`, `--work-tree` that could escape
    // the worktree or execute arbitrary git config hooks.
    if first.starts_with('-') {
        return Err(SandboxError::CommandNotAllowed(format!(
            "git global flag '{first}' is not allowed in the sandbox"
        )));
    }
    let sub = first.to_ascii_lowercase();
    if !ALLOWED_GIT_SUBCOMMANDS.contains(&sub.as_str()) {
        return Err(SandboxError::CommandNotAllowed(format!(
            "git subcommand '{first}' is not allowed in the sandbox"
        )));
    }
    // Options that read or write files outside the worktree or run programs, and paths
    // outside it: `git diff <path> <path>` silently turns into `--no-index` when a path is
    // outside the repo, so positional arguments (also after `--`) are checked too.
    let mut after_dashdash = false;
    for arg in &args[1..] {
        if !after_dashdash && arg == "--" {
            after_dashdash = true;
            continue;
        }
        if !after_dashdash
            && arg.starts_with('-')
            && let Some(bad) = forbidden_git_option(&sub, arg)
        {
            return Err(SandboxError::CommandNotAllowed(format!(
                "git option '{bad}' is not allowed in the sandbox"
            )));
        }
        if (after_dashdash || !arg.starts_with('-')) && is_outside_path_arg(arg) {
            return Err(SandboxError::PathEscape(format!(
                "git path '{arg}' must be relative to the worktree"
            )));
        }
    }
    Ok(())
}

/// True for an argument that names a path outside the worktree: absolute (`/x`, `\\x`),
/// drive-letter (`C:x`) or with a `..` component. Revision ranges like `main..HEAD` and
/// `HEAD:src/x` are not paths with a `..` component, so they pass.
fn is_outside_path_arg(arg: &str) -> bool {
    let b = arg.as_bytes();
    if arg.starts_with('/') || arg.starts_with('\\') {
        return true;
    }
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        return true;
    }
    arg.split(['/', '\\']).any(|c| c == "..")
}

/// Returns the offending option when `arg` is a `sub` option that escapes the worktree:
/// `--no-index` and `--output` (read/write any file), `--ext-diff`/`--textconv` and
/// `-O`/`--open-files-in-pager` (run programs), `-f`/`--file`, `-X`/`--exclude-from` and
/// `--orderfile`/`-O` (read any file). Called by `validate_git_args`.
fn forbidden_git_option(sub: &str, arg: &str) -> Option<&'static str> {
    let lower = arg.to_ascii_lowercase();
    const LONG: [&str; 8] = [
        "--no-index",
        "--output",
        "--ext-diff",
        "--textconv",
        "--open-files-in-pager",
        "--file",
        "--exclude-from",
        "--orderfile",
    ];
    // Real options that are also prefixes of a blocked one.
    const SAFE_EXACT: [&str; 2] = ["--text", "--exclude"];
    // The option name without any `=value`; git also accepts unique abbreviations (`--outp`).
    let name = lower.split('=').next().unwrap_or("");
    if name.starts_with("--")
        && name.len() > 4
        && !SAFE_EXACT.contains(&name)
        && let Some(opt) = LONG.into_iter().find(|opt| opt.starts_with(name))
    {
        return Some(opt);
    }
    // Short options, possibly bundled (`-nf`, `-iO`). Case matters. The scan stops at the
    // first option that takes a value for this subcommand, since the rest is that value.
    let (blocked, takes_value): (&[(char, &'static str)], &str) = match sub {
        "grep" => (&[('f', "-f"), ('O', "-O")], "eABCm"),
        "diff" | "log" | "show" => (&[('O', "-O")], "SGUMCBlIL"),
        "ls-files" => (&[('X', "-X")], "x"),
        "status" => (&[], "u"),
        _ => (&[], ""),
    };
    if let Some(flags) = arg.strip_prefix('-').filter(|f| !f.starts_with('-')) {
        for c in flags.chars() {
            if let Some((_, name)) = blocked.iter().find(|(b, _)| *b == c) {
                return Some(name);
            }
            if takes_value.contains(c) || c.is_ascii_digit() {
                break;
            }
        }
    }
    None
}

/// Configuration for `WorktreeSandbox`.
#[derive(Debug, Clone)]
pub struct SandboxConfig {
    pub allowlist: CommandAllowlist,
    pub max_read_bytes: usize,
    pub max_write_bytes: usize,
    pub max_command_output_bytes: usize,
    pub max_list_entries: usize,
    pub command_idle_timeout: Duration,
    pub command_grace_timeout: Duration,
}

impl Default for SandboxConfig {
    fn default() -> Self {
        Self {
            allowlist: CommandAllowlist::default(),
            max_read_bytes: DEFAULT_MAX_READ_BYTES,
            max_write_bytes: DEFAULT_MAX_WRITE_BYTES,
            max_command_output_bytes: DEFAULT_MAX_COMMAND_OUTPUT_BYTES,
            max_list_entries: DEFAULT_MAX_LIST_ENTRIES,
            command_idle_timeout: Duration::from_secs(120),
            command_grace_timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadFileResult {
    pub path: String,
    pub content: String,
    pub truncated: bool,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteFileResult {
    pub path: String,
    pub bytes_written: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirEntryInfo {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListDirResult {
    pub path: String,
    pub entries: Vec<DirEntryInfo>,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub program: String,
    pub exit_code: Option<i32>,
    pub success: bool,
    pub stdout: String,
    pub stderr_summary: Option<String>,
    pub truncated: bool,
}

/// Scopes all file and command operations strictly to one canonicalized worktree root.
#[derive(Debug, Clone)]
pub struct WorktreeSandbox {
    canonical_root: PathBuf,
    display_root: PathBuf,
    input_root: Option<PathBuf>,
    config: SandboxConfig,
}

impl WorktreeSandbox {
    pub fn new(worktree_root: &Path, config: SandboxConfig) -> Result<Self, SandboxError> {
        let canonical_root = std::fs::canonicalize(worktree_root)
            .map_err(|e| SandboxError::Io(format!("canonicalize worktree root: {e}")))?;
        if !canonical_root.is_dir() {
            return Err(SandboxError::InvalidArgument(
                "worktree root must be an existing directory".into(),
            ));
        }
        let display_root = normalize_git_path(&canonical_root);
        let input_root = if worktree_root.is_absolute()
            && !worktree_root
                .components()
                .any(|c| matches!(c, Component::ParentDir))
        {
            let norm = normalize_git_path(worktree_root);
            let key = |p: &Path| {
                p.to_string_lossy()
                    .replace('/', "\\")
                    .trim_end_matches('\\')
                    .to_ascii_lowercase()
            };
            if key(&norm) != key(&display_root) {
                Some(norm)
            } else {
                None
            }
        } else {
            None
        };
        Ok(Self {
            canonical_root,
            display_root,
            input_root,
            config,
        })
    }

    pub fn root(&self) -> &Path {
        &self.canonical_root
    }

    pub fn config(&self) -> &SandboxConfig {
        &self.config
    }

    /// Reads a UTF-8 (lossy) file inside the worktree, capped at `max_read_bytes`.
    pub fn read_file(
        &self,
        path: &str,
        start_line: Option<usize>,
        max_lines: Option<usize>,
    ) -> Result<ReadFileResult, SandboxError> {
        let target = self.resolve_existing_path(path, false)?;
        let meta = std::fs::metadata(&target).map_err(|e| SandboxError::Io(e.to_string()))?;
        if meta.is_dir() {
            return Err(SandboxError::InvalidArgument(format!(
                "'{path}' is a directory, not a file"
            )));
        }

        let mut file = std::fs::File::open(&target).map_err(|e| SandboxError::Io(e.to_string()))?;
        let cap = self.config.max_read_bytes;

        // A line range is read by walking the file line by line, so lines past the first
        // `max_read_bytes` are reachable; only the returned slice is capped. Each line is
        // read through a bounded buffer and the walk stops after `MAX_SCAN_BYTES`, so a huge
        // file (or one with no newlines) can't exhaust memory or stall the worker.
        if start_line.is_some() || max_lines.is_some() {
            const MAX_SCAN_BYTES: u64 = 256 * 1024 * 1024;
            let start = start_line.unwrap_or(1).saturating_sub(1);
            let mut content = String::new();
            let mut taken = 0usize;
            let mut truncated = false;
            let mut scanned: u64 = 0;
            let mut reader = std::io::BufReader::new(file);
            let mut line = Vec::new();
            let mut index = 0usize;
            loop {
                line.clear();
                // Keep at most `cap + 1` bytes of the line; skip the rest of an overlong line.
                let mut kept = 0usize;
                let mut ended = false;
                loop {
                    let buf = std::io::BufRead::fill_buf(&mut reader)
                        .map_err(|e| SandboxError::Io(e.to_string()))?;
                    if buf.is_empty() {
                        break;
                    }
                    let (chunk, found) = match buf.iter().position(|b| *b == b'\n') {
                        Some(p) => (&buf[..=p], true),
                        None => (buf, false),
                    };
                    let n = chunk.len();
                    if kept <= cap {
                        let room = (cap + 1 - kept).min(n);
                        line.extend_from_slice(&chunk[..room]);
                        kept += room;
                    }
                    std::io::BufRead::consume(&mut reader, n);
                    scanned += n as u64;
                    ended = true;
                    if found || scanned > MAX_SCAN_BYTES {
                        break;
                    }
                }
                if !ended {
                    break; // end of file
                }
                if scanned > MAX_SCAN_BYTES {
                    truncated = true;
                    break;
                }
                let i = index;
                index += 1;
                if i < start {
                    continue;
                }
                if max_lines.is_some_and(|m| taken >= m) {
                    truncated = true;
                    break;
                }
                let text = String::from_utf8_lossy(&line);
                let text = text.trim_end_matches(['\n', '\r']);
                if content.len() + text.len() + 1 > cap {
                    truncated = true;
                    break;
                }
                if taken > 0 {
                    content.push('\n');
                }
                content.push_str(text);
                taken += 1;
            }
            return Ok(ReadFileResult {
                path: self.relative_display(&target),
                content,
                truncated,
                total_bytes: meta.len(),
            });
        }
        let mut buf = Vec::new();
        file.by_ref()
            .take((cap + 1) as u64)
            .read_to_end(&mut buf)
            .map_err(|e| SandboxError::Io(e.to_string()))?;

        let truncated = buf.len() > cap;
        if truncated {
            buf.truncate(cap);
        }

        let content = String::from_utf8_lossy(&buf).into_owned();

        Ok(ReadFileResult {
            path: self.relative_display(&target),
            content,
            truncated,
            total_bytes: meta.len(),
        })
    }

    /// Writes `content` to a file inside the worktree, creating parent folders if needed.
    /// Rejects path escapes, symlinks escaping the worktree, `.git` edits, and oversized writes.
    pub fn write_file(&self, path: &str, content: &str) -> Result<WriteFileResult, SandboxError> {
        if content.len() > self.config.max_write_bytes {
            return Err(SandboxError::OutputTooLarge(format!(
                "write size {} exceeds limit of {} bytes",
                content.len(),
                self.config.max_write_bytes
            )));
        }
        let target = self.resolve_write_path(path)?;
        std::fs::write(&target, content.as_bytes()).map_err(|e| SandboxError::Io(e.to_string()))?;
        Ok(WriteFileResult {
            path: self.relative_display(&target),
            bytes_written: content.len(),
        })
    }

    /// Lists entries in a directory inside the worktree (defaults to the worktree root).
    pub fn list_dir(&self, path: Option<&str>) -> Result<ListDirResult, SandboxError> {
        let raw = path.unwrap_or(".");
        let target = self.resolve_existing_path(raw, true)?;
        let meta = std::fs::metadata(&target).map_err(|e| SandboxError::Io(e.to_string()))?;
        if !meta.is_dir() {
            return Err(SandboxError::InvalidArgument(format!(
                "'{raw}' is not a directory"
            )));
        }

        let mut entries = Vec::new();
        for item in std::fs::read_dir(&target).map_err(|e| SandboxError::Io(e.to_string()))? {
            let item = item.map_err(|e| SandboxError::Io(e.to_string()))?;
            let entry_path = item.path();
            // Skip any symlink that points outside the worktree.
            if let Ok(canon) = std::fs::canonicalize(&entry_path)
                && !self.is_within_root(&canon)
            {
                continue;
            }
            let md = match std::fs::symlink_metadata(&entry_path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            entries.push(DirEntryInfo {
                name: item.file_name().to_string_lossy().into_owned(),
                is_dir: md.is_dir(),
                size: if md.is_file() { md.len() } else { 0 },
            });
        }

        entries.sort_by(|a, b| a.name.cmp(&b.name));
        let truncated = entries.len() > self.config.max_list_entries;
        if truncated {
            entries.truncate(self.config.max_list_entries);
        }

        Ok(ListDirResult {
            path: self.relative_display(&target),
            entries,
            truncated,
        })
    }

    /// Runs an allowlisted command inside the worktree using `crate::providers::process`
    /// (Windows Job Object with kill-on-close, idle watchdog, and immediate cancellation).
    pub fn run_command(
        &self,
        program: &str,
        args: &[String],
        cancel: &CancelToken,
    ) -> Result<CommandResult, SandboxError> {
        if cancel.is_cancelled() {
            return Err(SandboxError::Cancelled);
        }

        let key = self.config.allowlist.validate(program, args)?;
        let resolved_program = resolve_on_path(program, &self.canonical_root).ok_or_else(|| {
            SandboxError::NotFound(format!("allowlisted command '{program}' not found on PATH"))
        })?;

        let program_path = resolved_program.clone();
        let cmd = CliCommand {
            program: resolved_program,
            args: args.iter().map(OsString::from).collect(),
            cwd: self.display_root.clone(),
            stdin: Vec::new(),
            env_remove: vec!["CLAUDECODE"],
            env: Vec::new(),
        };

        let cap = self.config.max_command_output_bytes;
        let seen_bytes = Arc::new(AtomicUsize::new(0));
        let parser_bytes = Arc::clone(&seen_bytes);
        let parser: process::LineParser = Box::new(move |line| {
            let prev = parser_bytes.fetch_add(line.len().saturating_add(1), Ordering::Relaxed);
            if prev <= cap {
                vec![ProviderEvent::TextDelta {
                    text: line.to_string(),
                }]
            } else {
                Vec::new()
            }
        });

        let limits = Limits {
            idle: self.config.command_idle_timeout,
            grace: self.config.command_grace_timeout,
            raw_lines: true,
            stderr_lines: false,
        };

        let running =
            process::start(cmd, parser, limits).map_err(|e| SandboxError::Io(e.to_string()))?;
        let (events, task_cancel) = running.into_parts();
        // Removed when this command returns, so hooks do not pile up command after command.
        let _cancel_hook = cancel.register_scoped(task_cancel);

        let mut stdout = String::new();
        let mut first_line = true;
        let mut truncated = false;
        let mut exit_code: Option<i32> = None;
        let mut stderr_summary: Option<String> = None;

        for event in events {
            match event {
                ProviderEvent::TextDelta { text } => {
                    if !truncated {
                        if !std::mem::take(&mut first_line) {
                            if stdout.len() < cap {
                                stdout.push('\n');
                            } else {
                                truncated = true;
                            }
                        }
                        if !truncated {
                            let remaining = cap.saturating_sub(stdout.len());
                            if text.len() <= remaining {
                                stdout.push_str(&text);
                            } else {
                                let mut cut = remaining;
                                while cut > 0 && !text.is_char_boundary(cut) {
                                    cut -= 1;
                                }
                                stdout.push_str(&text[..cut]);
                                truncated = true;
                            }
                        }
                    }
                }
                ProviderEvent::Cancelled => return Err(SandboxError::Cancelled),
                ProviderEvent::Done { .. } => {
                    exit_code = Some(0);
                }
                ProviderEvent::Failed { error } => {
                    if process::is_idle_stop(&error, &program_path) {
                        return Err(SandboxError::TimedOut);
                    }
                    let (parsed_code, tail) = parse_process_exit(&error);
                    exit_code = parsed_code;
                    if exit_code != Some(0) {
                        stderr_summary = tail.or(Some(error));
                    }
                }
                _ => {}
            }
        }

        if seen_bytes.load(Ordering::Relaxed) > cap {
            truncated = true;
        }

        if cancel.is_cancelled() {
            return Err(SandboxError::Cancelled);
        }

        let success = exit_code == Some(0);
        Ok(CommandResult {
            program: key,
            exit_code,
            success,
            stdout,
            stderr_summary,
            truncated,
        })
    }

    fn resolve_existing_path(
        &self,
        raw: &str,
        allow_empty_or_dot: bool,
    ) -> Result<PathBuf, SandboxError> {
        let candidate = self.prepare_candidate(raw, allow_empty_or_dot)?;
        self.verify_ancestors_confined(&candidate)?;

        let canonical = match std::fs::canonicalize(&candidate) {
            Ok(p) => p,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // Even if the target does not exist, check whether it is a broken symlink
                // pointing outside the worktree.
                if let Ok(link_target) = std::fs::read_link(&candidate) {
                    let resolved_link = if link_target.is_absolute() {
                        link_target
                    } else {
                        candidate
                            .parent()
                            .unwrap_or(&self.canonical_root)
                            .join(link_target)
                    };
                    if !self.is_within_root(&resolved_link) {
                        return Err(SandboxError::PathEscape(format!(
                            "symlink '{raw}' targets outside the worktree"
                        )));
                    }
                }
                return Err(SandboxError::NotFound(raw.to_string()));
            }
            Err(e) => return Err(SandboxError::Io(e.to_string())),
        };

        if !self.is_within_root(&canonical) {
            return Err(SandboxError::PathEscape(format!(
                "'{raw}' resolves outside the worktree"
            )));
        }
        Ok(canonical)
    }

    fn resolve_write_path(&self, raw: &str) -> Result<PathBuf, SandboxError> {
        let candidate = self.prepare_candidate(raw, false)?;
        self.verify_ancestors_confined(&candidate)?;

        // Never allow modifying `.git` (in a git worktree, `.git` is a pointer file).
        if self.touches_git_metadata(&candidate) {
            return Err(SandboxError::ProtectedPath(
                "cannot modify .git inside the worktree".into(),
            ));
        }

        // If the target already exists, refuse symlinks outright and verify canonical location.
        if let Ok(meta) = std::fs::symlink_metadata(&candidate) {
            if meta.file_type().is_symlink() {
                return Err(SandboxError::PathEscape(format!(
                    "refusing to write through symlink '{raw}'"
                )));
            }
            let canonical =
                std::fs::canonicalize(&candidate).map_err(|e| SandboxError::Io(e.to_string()))?;
            if !self.is_within_root(&canonical) {
                return Err(SandboxError::PathEscape(format!(
                    "'{raw}' resolves outside the worktree"
                )));
            }
            if meta.is_dir() {
                return Err(SandboxError::InvalidArgument(format!(
                    "'{raw}' is an existing directory"
                )));
            }
            return Ok(canonical);
        }

        let parent = candidate.parent().ok_or_else(|| {
            SandboxError::PathEscape(format!("'{raw}' has no valid parent inside worktree"))
        })?;
        let file_name = candidate.file_name().ok_or_else(|| {
            SandboxError::InvalidArgument(format!("'{raw}' has no valid file name"))
        })?;

        std::fs::create_dir_all(parent).map_err(|e| SandboxError::Io(e.to_string()))?;
        let canonical_parent =
            std::fs::canonicalize(parent).map_err(|e| SandboxError::Io(e.to_string()))?;
        if !self.is_within_root(&canonical_parent) {
            return Err(SandboxError::PathEscape(format!(
                "parent of '{raw}' resolves outside the worktree"
            )));
        }
        Ok(canonical_parent.join(file_name))
    }

    fn prepare_candidate(
        &self,
        raw: &str,
        allow_empty_or_dot: bool,
    ) -> Result<PathBuf, SandboxError> {
        let trimmed = raw.trim();
        if trimmed.contains('\0') {
            return Err(SandboxError::PathEscape("path contains NUL byte".into()));
        }
        if trimmed.starts_with(r"\\?\") || trimmed.starts_with(r"\\.\") {
            return Err(SandboxError::PathEscape(format!(
                "device/verbatim path '{raw}' is not allowed"
            )));
        }
        if trimmed.is_empty() || trimmed == "." {
            if allow_empty_or_dot {
                return Ok(self.canonical_root.clone());
            }
            return Err(SandboxError::InvalidArgument("path cannot be empty".into()));
        }

        let path = Path::new(trimmed);
        if path.components().any(|c| c == Component::ParentDir) {
            return Err(SandboxError::PathEscape(format!(
                "parent traversal '..' is not allowed: '{raw}'"
            )));
        }

        if path.is_absolute()
            || path
                .components()
                .next()
                .is_some_and(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        {
            // Absolute paths are only permitted if they are already lexically within the worktree.
            let Some(rel) = self.strip_root_prefix(path) else {
                return Err(SandboxError::PathEscape(format!(
                    "absolute path outside worktree: '{raw}'"
                )));
            };
            // Only the part below the root is checked for aliasing names: the root itself
            // may legitimately contain a short name such as `RUNNER~1`.
            check_aliasing(&rel, raw)?;
            if rel.is_empty() {
                return Ok(self.canonical_root.clone());
            }
            return Ok(self.canonical_root.join(&rel));
        }

        check_aliasing(trimmed, raw)?;
        Ok(self.canonical_root.join(path))
    }

    /// Walks up from `candidate` to the nearest existing ancestor and verifies it is
    /// canonically within `self.canonical_root`.
    fn verify_ancestors_confined(&self, candidate: &Path) -> Result<(), SandboxError> {
        let mut cursor = candidate;
        loop {
            // `symlink_metadata` (not `exists`) so a broken symlink or junction counts as an
            // existing ancestor: it must not be skipped and later traversed by `create_dir_all`.
            if std::fs::symlink_metadata(cursor).is_ok() {
                let canon = std::fs::canonicalize(cursor).map_err(|_| {
                    SandboxError::PathEscape(format!(
                        "ancestor '{}' is a link that cannot be resolved",
                        cursor.display()
                    ))
                })?;
                if !self.is_within_root(&canon) {
                    return Err(SandboxError::PathEscape(format!(
                        "ancestor '{}' resolves outside the worktree",
                        cursor.display()
                    )));
                }
                return Ok(());
            }
            match cursor.parent() {
                Some(parent) if parent != cursor => cursor = parent,
                _ => {
                    return Err(SandboxError::PathEscape(
                        "path has no existing ancestor inside the worktree".into(),
                    ));
                }
            }
        }
    }

    /// True when `candidate` names `.git` (or anything under it) inside the worktree. The root
    /// prefix is compared case- and slash-insensitively, as Windows does; a path that matches
    /// no known root form is treated as protected (fail closed). Called by `resolve_write_path`.
    fn touches_git_metadata(&self, candidate: &Path) -> bool {
        let Some(rel) = self.strip_root_prefix(candidate) else {
            return true;
        };
        rel.to_ascii_lowercase().split(['\\', '/']).any(|name| {
            let name = name.split(':').next().unwrap_or("");
            name.trim_end_matches(['.', ' ']) == ".git"
        })
    }

    /// Strips the worktree root prefix from `candidate` (trying `display_root`, `canonical_root`,
    /// and the uncanonicalized `input_root`) and returns the relative tail.
    /// Called by `prepare_candidate` and `touches_git_metadata`.
    fn strip_root_prefix(&self, candidate: &Path) -> Option<String> {
        [
            Some(self.display_root.as_path()),
            Some(self.canonical_root.as_path()),
            self.input_root.as_deref(),
        ]
        .into_iter()
        .flatten()
        .find_map(|root| strip_one_root(candidate, root))
    }

    fn is_within_root(&self, canonical_path: &Path) -> bool {
        #[cfg(windows)]
        {
            let root_norm = normalize_git_path(&self.canonical_root)
                .to_string_lossy()
                .to_ascii_lowercase();
            let path_norm = normalize_git_path(canonical_path)
                .to_string_lossy()
                .to_ascii_lowercase();
            if path_norm == root_norm {
                return true;
            }
            let prefix = if root_norm.ends_with('\\') {
                root_norm
            } else {
                format!("{root_norm}\\")
            };
            path_norm.starts_with(&prefix)
        }
        #[cfg(not(windows))]
        {
            canonical_path.starts_with(&self.canonical_root)
        }
    }

    fn relative_display(&self, canonical_path: &Path) -> String {
        let clean_root = normalize_git_path(&self.canonical_root);
        let clean_path = normalize_git_path(canonical_path);
        match clean_path.strip_prefix(&clean_root) {
            Ok(rel) if rel.as_os_str().is_empty() => ".".into(),
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => clean_path.to_string_lossy().into_owned(),
        }
    }
}

/// True for a path component Windows would alias to another name: an NTFS stream (`a:b`),
/// trailing dots or spaces (`.git.` opens `.git`), or an 8.3 short name (`GIT~1`).
/// Called by `prepare_candidate` so `.git` checks and allowlists see the real name.
fn is_aliasing_name(name: &str) -> bool {
    if name.contains(':') || name.ends_with('.') || name.ends_with(' ') {
        return true;
    }
    let bytes = name.as_bytes();
    bytes
        .windows(2)
        .any(|w| w[0] == b'~' && w[1].is_ascii_digit())
}

/// Refuses `rel` (a path relative to the worktree) when any component is an aliasing name.
/// Called by `prepare_candidate`.
fn check_aliasing(rel: &str, raw: &str) -> Result<(), SandboxError> {
    match rel
        .split(['/', '\\'])
        .find(|c| !c.is_empty() && *c != "." && is_aliasing_name(c))
    {
        Some(name) => Err(SandboxError::PathEscape(format!(
            "path component '{name}' in '{raw}' is not allowed (stream, trailing dot/space or short name)"
        ))),
        None => Ok(()),
    }
}

/// Returns `candidate`'s relative tail under `root` when `candidate` is lexically inside `root`
/// (case- and slash-insensitively on Windows), or `None` otherwise. Called by `strip_root_prefix`.
fn strip_one_root(candidate: &Path, root: &Path) -> Option<String> {
    #[cfg(windows)]
    {
        let cand_norm = normalize_git_path(candidate)
            .to_string_lossy()
            .replace('/', "\\");
        let cand_trimmed = cand_norm.trim_end_matches('\\');
        let cand_lower = cand_trimmed.to_ascii_lowercase();
        let root_lower = normalize_git_path(root)
            .to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase();
        if cand_lower == root_lower {
            return Some(String::new());
        }
        let prefix = format!("{root_lower}\\");
        if cand_lower.starts_with(&prefix) {
            return Some(
                cand_trimmed[prefix.len()..]
                    .trim_start_matches('\\')
                    .to_string(),
            );
        }
        None
    }
    #[cfg(not(windows))]
    {
        candidate
            .strip_prefix(root)
            .ok()
            .map(|p| p.to_string_lossy().into_owned())
    }
}

/// Resolves an allowlisted bare program name strictly via `PATH` directories (excluding `.`
/// and the worktree itself, preventing CWD executable hijacking).
fn resolve_on_path(program: &str, canonical_worktree: &Path) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    let candidates: Vec<String> = {
        let lower = program.to_ascii_lowercase();
        if lower.ends_with(".exe") || lower.ends_with(".cmd") || lower.ends_with(".bat") {
            vec![program.to_string()]
        } else {
            #[cfg(windows)]
            {
                vec![
                    format!("{program}.exe"),
                    format!("{program}.cmd"),
                    format!("{program}.bat"),
                    program.to_string(),
                ]
            }
            #[cfg(not(windows))]
            {
                vec![program.to_string()]
            }
        }
    };

    for dir in std::env::split_paths(&path_var) {
        if dir.as_os_str().is_empty() || dir == Path::new(".") {
            continue;
        }
        if let Ok(canon_dir) = std::fs::canonicalize(&dir)
            && canon_dir == canonical_worktree
        {
            continue;
        }
        for name in &candidates {
            let full = dir.join(name);
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

/// Parses `crate::providers::process::exit_message` format:
/// `"<program> stopped (exit code <N>): <tail>"` or `"... without a reply"`.
fn parse_process_exit(error: &str) -> (Option<i32>, Option<String>) {
    let marker = "(exit code ";
    let Some(start) = error.find(marker) else {
        return (None, Some(error.to_string()));
    };
    let rest = &error[start + marker.len()..];
    let Some(end) = rest.find(')') else {
        return (None, Some(error.to_string()));
    };
    let code = rest[..end].parse::<i32>().ok();
    let after = &rest[end + 1..];
    let tail = after
        .strip_prefix(": ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    (code, tail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::git::run_git_ok;
    use std::thread;
    use tempfile::TempDir;

    fn make_sandbox() -> (TempDir, PathBuf, WorktreeSandbox) {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("worktree");
        std::fs::create_dir_all(&wt).unwrap();
        let sb = WorktreeSandbox::new(&wt, SandboxConfig::default()).unwrap();
        (tmp, wt, sb)
    }

    #[test]
    fn read_write_and_list_inside_worktree() {
        let (_tmp, _wt, sb) = make_sandbox();
        let w = sb
            .write_file("src/hello.txt", "line1\nline2\nline3\n")
            .unwrap();
        assert_eq!(w.path, "src/hello.txt");
        assert_eq!(w.bytes_written, 18);

        let r = sb.read_file("src/hello.txt", None, None).unwrap();
        assert_eq!(r.content, "line1\nline2\nline3\n");
        assert!(!r.truncated);

        let sliced = sb.read_file("src/hello.txt", Some(2), Some(1)).unwrap();
        assert_eq!(sliced.content, "line2");
        assert!(sliced.truncated);

        let dir = sb.list_dir(Some("src")).unwrap();
        assert_eq!(dir.entries.len(), 1);
        assert_eq!(dir.entries[0].name, "hello.txt");
    }

    #[test]
    fn rejects_parent_traversal_and_absolute_paths_outside_worktree() {
        let (tmp, _wt, sb) = make_sandbox();
        let outside = tmp.path().join("secret.txt");
        std::fs::write(&outside, "top secret").unwrap();

        assert!(matches!(
            sb.read_file("../secret.txt", None, None),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.read_file("sub/../../secret.txt", None, None),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.read_file(outside.to_string_lossy().as_ref(), None, None),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.write_file("../pwned.txt", "bad"),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.write_file(outside.to_string_lossy().as_ref(), "bad"),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.list_dir(Some("..")),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.write_file(".git", "corrupt"),
            Err(SandboxError::ProtectedPath(_))
        ));
        assert!(matches!(
            sb.write_file(".git/config", "corrupt"),
            Err(SandboxError::ProtectedPath(_))
        ));
        assert!(matches!(
            sb.read_file("C:secret.txt", None, None),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.read_file(r"\\?\C:\Windows\win.ini", None, None),
            Err(SandboxError::PathEscape(_))
        ));
    }

    #[test]
    fn rejects_canonical_escape_and_symlink_or_junction_when_permitted() {
        let (tmp, wt, sb) = make_sandbox();
        let outside_dir = tmp.path().join("outside_dir");
        std::fs::create_dir_all(&outside_dir).unwrap();
        let outside_file = outside_dir.join("escape.txt");
        std::fs::write(&outside_file, "outside content").unwrap();

        // Direct canonical confinement check always runs regardless of OS reparse privileges.
        let outside_canon = std::fs::canonicalize(&outside_file).unwrap();
        assert!(!sb.is_within_root(&outside_canon));
        let sibling_prefix = tmp.path().join("worktree-evil");
        std::fs::create_dir_all(&sibling_prefix).unwrap();
        let sibling_canon = std::fs::canonicalize(&sibling_prefix).unwrap();
        assert!(
            !sb.is_within_root(&sibling_canon),
            "sibling folder sharing the worktree name prefix must not pass confinement"
        );

        // When the OS allows creating a junction/symlink, verify read/write/list all reject it.
        let link = wt.join("escape_link");
        let created = create_dir_link(&link, &outside_dir);
        if created {
            assert!(matches!(
                sb.read_file("escape_link/escape.txt", None, None),
                Err(SandboxError::PathEscape(_))
            ));
            assert!(matches!(
                sb.write_file("escape_link/new.txt", "nope"),
                Err(SandboxError::PathEscape(_))
            ));
            assert!(matches!(
                sb.list_dir(Some("escape_link")),
                Err(SandboxError::PathEscape(_))
            ));
        }
    }

    fn create_dir_link(link: &Path, target: &Path) -> bool {
        #[cfg(windows)]
        {
            if std::os::windows::fs::symlink_dir(target, link).is_ok() {
                return true;
            }
            std::process::Command::new("cmd")
                .args([
                    "/c",
                    "mklink",
                    "/J",
                    link.to_string_lossy().as_ref(),
                    target.to_string_lossy().as_ref(),
                ])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|s| s.success())
                .unwrap_or(false)
        }
        #[cfg(not(windows))]
        {
            std::os::unix::fs::symlink(target, link).is_ok()
        }
    }

    #[test]
    fn rejects_disallowed_commands_shells_and_unsafe_git_subcommands() {
        let (_tmp, _wt, sb) = make_sandbox();
        let cancel = CancelToken::new();

        for bad in [
            "cmd",
            "cmd.exe",
            "powershell",
            "pwsh",
            "bash",
            "sh",
            "curl",
            "taskkill",
            "C:\\Windows\\System32\\cmd.exe",
            ".\\cargo.exe",
            "cargo && echo hi",
        ] {
            let err = sb.run_command(bad, &[], &cancel).unwrap_err();
            assert!(
                matches!(err, SandboxError::CommandNotAllowed(_)),
                "expected CommandNotAllowed for '{bad}', got {err:?}"
            );
        }

        // Unsafe git subcommands and global flags must be rejected.
        for bad_git in [
            vec!["push".into()],
            vec!["checkout".into(), "main".into()],
            vec!["worktree".into(), "remove".into()],
            vec!["-C".into(), "..".into(), "status".into()],
            vec!["-c".into(), "core.fsmonitor=calc".into(), "status".into()],
        ] {
            let err = sb.run_command("git", &bad_git, &cancel).unwrap_err();
            assert!(
                matches!(err, SandboxError::CommandNotAllowed(_)),
                "expected CommandNotAllowed for git {bad_git:?}, got {err:?}"
            );
        }
    }

    #[test]
    fn git_options_that_escape_the_worktree_are_rejected() {
        let list = CommandAllowlist::default();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for bad in [
            &["diff", "--no-index", "a", "C:/secret"][..],
            &["grep", "--no-index", "x"],
            &["diff", "--output=C:/x.txt"],
            &["log", "--output", "C:/x.txt"],
            &["log", "--outp=C:/x.txt"],
            &["diff", "--ext-diff"],
            &["show", "--textconv", "HEAD"],
            &["grep", "-O", "x"],
            &["grep", "-iO", "x"],
            &["grep", "-f", "C:/secret"],
            &["ls-files", "-X", "C:/secret"],
            &["diff", "--orderfile=C:/secret"],
            &["grep", "-nf", "C:/secret", "pat"],
            &["grep", "-lf", "notes.txt", "pat"],
            &["log", "-mOorder.txt"],
            &["diff", "--", "C:/Users/x/secret", "NUL"],
            &["diff", "C:/Users/x/secret", "README.md"],
            &["diff", "../outside.txt", "README.md"],
            &["show", "\\\\server\\share\\x"],
            &["log", "--", "/etc/passwd"],
        ] {
            assert!(
                list.validate("git", &args(bad))
                    .is_err_and(|e| e.is_refusal()),
                "expected git {bad:?} to be rejected"
            );
        }
        for ok in [
            &["log", "-Sfoo", "-n5", "--oneline"][..],
            &["grep", "-e", "fix", "-i"],
            &["diff", "--stat", "--", "--output"],
            &["status", "--porcelain"],
            &["log", "main..HEAD", "--", "src/lib.rs"],
            &["show", "HEAD:src/lib.rs"],
            &["grep", "--text", "-n", "x"],
            &["diff", "-L:src/a.rs:10,20"],
            &["ls-files", "--exclude-standard", "-o"],
        ] {
            assert!(list.validate("git", &args(ok)).is_ok(), "git {ok:?}");
        }
    }

    #[test]
    fn git_metadata_aliases_are_protected() {
        let (_tmp, wt, sb) = make_sandbox();
        let upper = wt.to_string_lossy().to_uppercase();
        let forward = wt.to_string_lossy().replace('\\', "/");
        for bad in [
            ".git".to_string(),
            ".GIT/config".to_string(),
            "sub/.git ".to_string(),
            format!("{upper}\\.git"),
            format!("{forward}/.git"),
        ] {
            let err = sb.write_file(&bad, "gitdir: elsewhere").unwrap_err();
            assert!(
                matches!(err, SandboxError::ProtectedPath(_)),
                "expected ProtectedPath writing '{bad}', got {err:?}"
            );
        }
        for bad in [".git.", ".git::$DATA", "GIT~1"] {
            let err = sb.write_file(bad, "gitdir: elsewhere").unwrap_err();
            assert!(
                matches!(err, SandboxError::PathEscape(_)),
                "expected PathEscape writing '{bad}', got {err:?}"
            );
        }
        assert!(sb.write_file("src/.gitignore", "x").is_ok());
    }

    #[test]
    fn short_name_in_the_root_does_not_block_absolute_paths() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("RUNNER~1").join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let sb = WorktreeSandbox::new(&wt, SandboxConfig::default()).unwrap();
        let abs = format!("{}\\notes.txt", wt.display());
        let r = sb.write_file(&abs, "x");
        assert!(r.is_ok(), "{abs}: {r:?}");
        let canon_abs = format!("{}\\notes2.txt", sb.display_root.display());
        let r2 = sb.write_file(&canon_abs, "y");
        assert!(r2.is_ok(), "{canon_abs}: {r2:?}");
        assert!(matches!(
            sb.write_file("GIT~1", "x"),
            Err(SandboxError::PathEscape(_))
        ));
        assert!(matches!(
            sb.write_file(&format!("{}\\GIT~1", wt.display()), "x"),
            Err(SandboxError::PathEscape(_))
        ));
    }

    #[test]
    fn line_ranges_reach_past_the_read_cap() {
        let (_tmp, wt, sb) = make_sandbox();
        let mut big = String::new();
        for i in 1..=20_000 {
            big.push_str(&format!("line {i}\r\n"));
        }
        std::fs::write(wt.join("big.txt"), &big).unwrap();
        assert!(big.len() > DEFAULT_MAX_READ_BYTES);
        let r = sb.read_file("big.txt", Some(19_999), Some(5)).unwrap();
        assert_eq!(r.content, "line 19999\nline 20000");
        assert!(!r.truncated);
        let r = sb.read_file("big.txt", Some(10), Some(2)).unwrap();
        assert_eq!(r.content, "line 10\nline 11");
        assert!(r.truncated);
    }

    #[test]
    fn command_output_keeps_indentation_and_blank_lines() {
        let (_tmp, wt, _) = make_sandbox();
        let sb = WorktreeSandbox::new(
            &wt,
            SandboxConfig {
                allowlist: CommandAllowlist::from_names(["git"]),
                ..SandboxConfig::default()
            },
        )
        .unwrap();
        run_git_ok(&wt, ["init", "-b", "main"]).unwrap();
        std::fs::write(wt.join("a.txt"), "x").unwrap();
        run_git_ok(&wt, ["add", "a.txt"]).unwrap();
        // A modified, unstaged file is listed as " M a.txt": the leading space must survive.
        run_git_ok(
            &wt,
            [
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "c",
            ],
        )
        .unwrap();
        std::fs::write(wt.join("a.txt"), "z").unwrap();
        let out = sb
            .run_command(
                "git",
                &["status".into(), "--porcelain".into()],
                &CancelToken::new(),
            )
            .unwrap();
        assert_eq!(out.stdout, " M a.txt");
    }

    #[test]
    fn broken_link_ancestor_is_refused() {
        let (tmp, wt, sb) = make_sandbox();
        let target = tmp.path().join("outside-missing");
        let link = wt.join("dangling");
        if !create_dir_link(&link, &target) {
            return; // links not permitted on this machine
        }
        let err = sb.write_file("dangling/new/file.txt", "x").unwrap_err();
        assert!(err.is_refusal(), "got {err:?}");
        assert!(
            !target.exists(),
            "nothing may be created outside the worktree"
        );
    }

    #[test]
    fn enforces_read_write_and_command_output_caps() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let cfg = SandboxConfig {
            max_read_bytes: 16,
            max_write_bytes: 32,
            max_command_output_bytes: 20,
            ..SandboxConfig::default()
        };
        let sb = WorktreeSandbox::new(&wt, cfg).unwrap();

        assert!(matches!(
            sb.write_file("big.txt", &"a".repeat(64)),
            Err(SandboxError::OutputTooLarge(_))
        ));

        sb.write_file("small.txt", "0123456789abcdefghij").unwrap();
        let r = sb.read_file("small.txt", None, None).unwrap();
        assert!(r.truncated);
        assert_eq!(r.content.len(), 16);
    }

    #[test]
    fn run_command_executes_allowlisted_program_and_caps_output() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let cfg = SandboxConfig {
            max_command_output_bytes: 32,
            ..SandboxConfig::default()
        };
        let sb = WorktreeSandbox::new(&wt, cfg).unwrap();
        let cancel = CancelToken::new();

        let res = sb
            .run_command(
                "python",
                &[
                    "-c".into(),
                    "for i in range(20): print(f'line-{i:02d}-payload')".into(),
                ],
                &cancel,
            )
            .unwrap();
        assert!(res.success, "{res:?}");
        assert_eq!(res.exit_code, Some(0));
        assert!(res.truncated);
        assert!(res.stdout.len() <= 32);
    }

    /// T-126: a command that starts something which keeps printing on the same output (a dev
    /// server) and then exits returns with the command, not when the server stops (never).
    #[cfg(windows)]
    #[test]
    fn run_command_returns_when_the_command_exits_even_if_a_child_keeps_printing() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let sb = WorktreeSandbox::new(&wt, SandboxConfig::default()).unwrap();
        let cancel = CancelToken::new();
        let started = std::time::Instant::now();
        let res = sb
            .run_command(
                "python",
                &[
                    "-c".into(),
                    "import subprocess, sys; subprocess.Popen([sys.executable, '-c', 'import time; [(print(i, flush=True), time.sleep(0.25)) for i in range(120)]']); print('server started', flush=True)".into(),
                ],
                &cancel,
            )
            .unwrap();
        assert!(res.success, "{res:?}");
        assert!(res.stdout.contains("server started"), "{res:?}");
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "the command only returned after {:?}",
            started.elapsed()
        );
    }

    #[cfg(windows)]
    #[test]
    fn run_command_cancels_via_job_object_promptly() {
        let tmp = TempDir::new().unwrap();
        let wt = tmp.path().join("wt");
        std::fs::create_dir_all(&wt).unwrap();
        let sb = WorktreeSandbox::new(&wt, SandboxConfig::default()).unwrap();
        let cancel = CancelToken::new();
        let cancel_trigger = cancel.clone();

        let killer = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            cancel_trigger.cancel();
        });

        let started = std::time::Instant::now();
        // Spawn a Python process that also spawns a sleeping grandchild so we verify the
        // entire Windows Job Object process tree terminates cleanly on cancel.
        let res = sb.run_command(
            "python",
            &[
                "-c".into(),
                "import subprocess, sys, time; subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(30)']); print('ready', flush=True); time.sleep(30)".into(),
            ],
            &cancel,
        );
        killer.join().unwrap();

        assert!(matches!(res, Err(SandboxError::Cancelled)), "{res:?}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "cancellation took too long: {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_very_long_output_line_is_cut_and_said_to_be() {
        let (_tmp, wt, sandbox) = make_sandbox();
        // One line of about 300 KB, printed by git from a file.
        std::fs::write(wt.join("long.txt"), "x".repeat(300_000)).unwrap();
        run_git_ok(&wt, ["init", "-q"]).unwrap();
        run_git_ok(&wt, ["add", "long.txt"]).unwrap();
        let args = ["grep".to_string(), "--cached".into(), "x".into()];
        let out = sandbox
            .run_command("git", &args, &CancelToken::new())
            .unwrap();
        assert!(out.success && out.truncated);
        assert_eq!(out.stdout.len(), DEFAULT_MAX_COMMAND_OUTPUT_BYTES);
    }
}
