//! Git worktree, branch, and merge manager for target repositories (T-013).
//!
//! Hard rule: never touch or modify the owner's currently checked-out branch, index, or
//! working tree. Every job gets its own branch (`hub/job-<id>`) checked out inside a
//! hub-managed integration worktree (`<worktrees_root>/hub/job-<id>/_merge`), and each
//! worker task runs in an isolated worktree (`<worktrees_root>/hub/job-<id>/<task-id>`).
//! Merges run only inside the integration worktree; conflicts abort cleanly. On finish
//! or cancel, all hub-managed worktrees are removed while the reviewable `hub/job-<id>`
//! branch remains in the target repository.

pub mod git;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use git::{
    GIT_TIMEOUT, normalize_git_path, run_git, run_git_ok, run_git_with_identity,
    run_git_with_identity_timeout,
};

/// Reserved folder name for the job's integration worktree under `hub/job-<id>/`.
const MERGE_WORKTREE_DIR: &str = "_merge";

/// Default byte cap for `diff_task` output so large binaries or dumps cannot blow memory.
pub const DEFAULT_MAX_DIFF_BYTES: usize = 64 * 1024;

/// Errors returned by workspace operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    InvalidId(String),
    NotAGitRepo(String),
    NoCommits(String),
    BranchAlreadyExists(String),
    TaskAlreadyExists(String),
    TaskNotFound(String),
    AlreadyCleanedUp,
    DirtyIntegrationWorktree(String),
    GitFailed(String),
    Io(String),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(msg) => write!(f, "invalid workspace identifier: {msg}"),
            Self::NotAGitRepo(msg) => write!(f, "target folder is not a git repository: {msg}"),
            Self::NoCommits(msg) => write!(f, "target repository has no commits yet: {msg}"),
            Self::BranchAlreadyExists(b) => write!(f, "branch already exists: {b}"),
            Self::TaskAlreadyExists(id) => write!(f, "task worktree already exists: {id}"),
            Self::TaskNotFound(id) => write!(f, "task worktree not found: {id}"),
            Self::AlreadyCleanedUp => write!(f, "job workspace has already been cleaned up"),
            Self::DirtyIntegrationWorktree(msg) => {
                write!(f, "integration worktree is not clean: {msg}")
            }
            Self::GitFailed(msg) => write!(f, "git command failed: {msg}"),
            Self::Io(msg) => write!(f, "filesystem error: {msg}"),
        }
    }
}

impl std::error::Error for WorkspaceError {}

impl From<WorkspaceError> for String {
    fn from(value: WorkspaceError) -> Self {
        value.to_string()
    }
}

/// Metadata for one isolated worker task worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskWorktree {
    pub task_id: String,
    pub branch: String,
    pub path: PathBuf,
}

/// Review snapshot of a task worktree against the job branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskDiff {
    pub task_id: String,
    pub branch: String,
    pub commits_ahead: u64,
    pub has_uncommitted: bool,
    pub changed_files: Vec<String>,
    pub diff: String,
    pub truncated: bool,
}

/// Outcome of merging a task branch into the job branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum MergeOutcome {
    Merged {
        commit: String,
        #[serde(rename = "filesChanged")]
        files_changed: Vec<String>,
    },
    NothingToMerge,
    Conflict {
        #[serde(rename = "conflictedFiles")]
        conflicted_files: Vec<String>,
        summary: String,
    },
}

/// Summary returned when cleaning up a job's hub-managed worktrees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanupReport {
    pub job_branch: String,
    pub job_branch_preserved: bool,
    pub removed_worktrees: Vec<PathBuf>,
    pub deleted_task_branches: Vec<String>,
    pub warnings: Vec<String>,
}

/// Manages one build job's branch (`hub/job-<id>`), its integration worktree, and all
/// isolated per-task worker worktrees inside `<worktrees_root>/hub/job-<id>/<task-id>`.
#[derive(Debug)]
pub struct JobWorkspace {
    job_id: String,
    repo_root: PathBuf,
    owner_branch: Option<String>,
    base_commit: String,
    job_branch: String,
    job_dir: PathBuf,
    merge_worktree: PathBuf,
    tasks: BTreeMap<String, TaskWorktree>,
    merged_tasks: BTreeSet<String>,
    cleaned_up: bool,
}

/// Validates a job or task identifier for safe use in git branch names and directory paths.
pub fn validate_slug(value: &str) -> Result<(), WorkspaceError> {
    if value.is_empty() || value.len() > 64 {
        return Err(WorkspaceError::InvalidId(
            "identifier must be 1..=64 characters".into(),
        ));
    }
    if value.starts_with('-') || value.starts_with('.') {
        return Err(WorkspaceError::InvalidId(
            "identifier must not start with '-' or '.'".into(),
        ));
    }
    if !value
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(WorkspaceError::InvalidId(
            "identifier may contain only ASCII letters, digits, '-' and '_'".into(),
        ));
    }
    Ok(())
}

impl JobWorkspace {
    /// Initializes a new job workspace for `repo_path`.
    ///
    /// Creates branch `hub/job-<job_id>` at the repository's current `HEAD` commit and checks
    /// it out inside `<worktrees_root>/hub/job-<job_id>/_merge`. Never touches the owner's
    /// working tree, index, or currently checked-out branch.
    pub fn create(
        repo_path: &Path,
        worktrees_root: &Path,
        job_id: &str,
    ) -> Result<Self, WorkspaceError> {
        validate_slug(job_id)?;
        if !repo_path.is_dir() {
            return Err(WorkspaceError::NotAGitRepo(format!(
                "path is not a directory: {}",
                repo_path.display()
            )));
        }

        let top = run_git_ok(repo_path, ["rev-parse", "--show-toplevel"])
            .map_err(WorkspaceError::NotAGitRepo)?;
        let repo_root = normalize_git_path(&PathBuf::from(top));

        let base_commit = run_git_ok(&repo_root, ["rev-parse", "--verify", "HEAD"])
            .map_err(WorkspaceError::NoCommits)?;

        let owner_branch = run_git_ok(&repo_root, ["symbolic-ref", "--short", "HEAD"]).ok();

        let job_branch = format!("hub/job-{job_id}");
        let job_ref = format!("refs/heads/{job_branch}");
        let exists = run_git(&repo_root, ["show-ref", "--verify", "--quiet", &job_ref])
            .map_err(WorkspaceError::GitFailed)?
            .success();
        if exists {
            return Err(WorkspaceError::BranchAlreadyExists(job_branch));
        }

        let base_root = normalize_git_path(worktrees_root);
        let job_dir = base_root.join("hub").join(format!("job-{job_id}"));
        let merge_worktree = job_dir.join(MERGE_WORKTREE_DIR);

        std::fs::create_dir_all(&job_dir)
            .map_err(|e| WorkspaceError::Io(format!("create job worktree dir: {e}")))?;

        let add = run_git(
            &repo_root,
            [
                "worktree",
                "add",
                "-b",
                &job_branch,
                merge_worktree.to_string_lossy().as_ref(),
                &base_commit,
            ],
        )
        .map_err(WorkspaceError::GitFailed)?;
        if !add.success() {
            let _ = std::fs::remove_dir_all(&job_dir);
            return Err(WorkspaceError::GitFailed(add.combined_error()));
        }

        Ok(Self {
            job_id: job_id.to_string(),
            repo_root,
            owner_branch,
            base_commit,
            job_branch,
            job_dir,
            merge_worktree,
            tasks: BTreeMap::new(),
            merged_tasks: BTreeSet::new(),
            cleaned_up: false,
        })
    }

    pub fn job_id(&self) -> &str {
        &self.job_id
    }

    pub fn repo_root(&self) -> &Path {
        &self.repo_root
    }

    pub fn owner_branch(&self) -> Option<&str> {
        self.owner_branch.as_deref()
    }

    pub fn base_commit(&self) -> &str {
        &self.base_commit
    }

    pub fn job_branch(&self) -> &str {
        &self.job_branch
    }

    pub fn job_dir(&self) -> &Path {
        &self.job_dir
    }

    pub fn merge_worktree(&self) -> &Path {
        &self.merge_worktree
    }

    pub fn is_cleaned_up(&self) -> bool {
        self.cleaned_up
    }

    pub fn task_worktree(&self, task_id: &str) -> Option<&TaskWorktree> {
        self.tasks.get(task_id)
    }

    pub fn task_worktrees(&self) -> Vec<TaskWorktree> {
        self.tasks.values().cloned().collect()
    }

    /// Creates an isolated worktree under `<worktrees_root>/hub/job-<id>/<task_id>`
    /// on branch `hub/job-<id>-<task_id>` starting from the current tip of `hub/job-<id>`.
    pub fn create_task_worktree(&mut self, task_id: &str) -> Result<TaskWorktree, WorkspaceError> {
        if self.cleaned_up {
            return Err(WorkspaceError::AlreadyCleanedUp);
        }
        validate_slug(task_id)?;
        if task_id == MERGE_WORKTREE_DIR {
            return Err(WorkspaceError::InvalidId(
                "task_id cannot use the reserved '_merge' name".into(),
            ));
        }
        if self.tasks.contains_key(task_id) {
            return Err(WorkspaceError::TaskAlreadyExists(task_id.to_string()));
        }

        // Git cannot store both `refs/heads/hub/job-<id>` (file) and
        // `refs/heads/hub/job-<id>/<task>` (dir) at the same time, so the task branch uses
        // a hyphenated suffix while its worktree folder sits at `hub/job-<id>/<task-id>`.
        let task_branch = format!("{}-{task_id}", self.job_branch);
        let task_ref = format!("refs/heads/{task_branch}");
        let exists = run_git(
            &self.repo_root,
            ["show-ref", "--verify", "--quiet", &task_ref],
        )
        .map_err(WorkspaceError::GitFailed)?
        .success();
        if exists {
            return Err(WorkspaceError::BranchAlreadyExists(task_branch));
        }

        let job_tip = run_git_ok(
            &self.repo_root,
            [
                "rev-parse",
                "--verify",
                &format!("refs/heads/{}", self.job_branch),
            ],
        )
        .map_err(WorkspaceError::GitFailed)?;

        let path = self.job_dir.join(task_id);
        let add = run_git(
            &self.repo_root,
            [
                "worktree",
                "add",
                "-b",
                &task_branch,
                path.to_string_lossy().as_ref(),
                &job_tip,
            ],
        )
        .map_err(WorkspaceError::GitFailed)?;
        if !add.success() {
            return Err(WorkspaceError::GitFailed(add.combined_error()));
        }

        let worktree = TaskWorktree {
            task_id: task_id.to_string(),
            branch: task_branch,
            path,
        };
        self.tasks.insert(task_id.to_string(), worktree.clone());
        Ok(worktree)
    }

    /// Commits any staged, unstaged, or untracked changes inside `task_id`'s worktree onto
    /// the task's own branch. Returns `Ok(None)` if the worktree is already clean.
    pub fn commit_task_changes(
        &self,
        task_id: &str,
        message: &str,
    ) -> Result<Option<String>, WorkspaceError> {
        let task = self
            .tasks
            .get(task_id)
            .ok_or_else(|| WorkspaceError::TaskNotFound(task_id.to_string()))?;

        let status =
            run_git_ok(&task.path, ["status", "--porcelain"]).map_err(WorkspaceError::GitFailed)?;
        if status.is_empty() {
            return Ok(None);
        }

        let add = run_git(&task.path, ["add", "-A"]).map_err(WorkspaceError::GitFailed)?;
        if !add.success() {
            return Err(WorkspaceError::GitFailed(add.combined_error()));
        }

        let commit = run_git_with_identity(&task.path, ["commit", "-m", message])
            .map_err(WorkspaceError::GitFailed)?;
        if !commit.success() {
            return Err(WorkspaceError::GitFailed(commit.combined_error()));
        }

        let sha =
            run_git_ok(&task.path, ["rev-parse", "HEAD"]).map_err(WorkspaceError::GitFailed)?;
        Ok(Some(sha))
    }

    /// Produces a review diff and changed-file summary for `task_id` against `hub/job-<id>`.
    pub fn diff_task(
        &self,
        task_id: &str,
        max_diff_bytes: usize,
    ) -> Result<TaskDiff, WorkspaceError> {
        let task = self
            .tasks
            .get(task_id)
            .ok_or_else(|| WorkspaceError::TaskNotFound(task_id.to_string()))?;

        let range = format!("refs/heads/{}..refs/heads/{}", self.job_branch, task.branch);
        let ahead_raw = run_git_ok(&self.repo_root, ["rev-list", "--count", &range])
            .map_err(WorkspaceError::GitFailed)?;
        let commits_ahead = ahead_raw.parse::<u64>().unwrap_or(0);

        let porcelain =
            run_git_ok(&task.path, ["status", "--porcelain"]).map_err(WorkspaceError::GitFailed)?;
        let has_uncommitted = !porcelain.is_empty();

        let mut files = BTreeSet::new();
        let triple = format!("refs/heads/{}...HEAD", self.job_branch);
        if let Ok(committed_files) = run_git_ok(&task.path, ["diff", "--name-only", &triple]) {
            for line in committed_files.lines().filter(|l| !l.trim().is_empty()) {
                files.insert(line.trim().to_string());
            }
        }
        for line in porcelain.lines() {
            if line.len() > 3 {
                let name = line[3..].trim();
                if !name.is_empty() {
                    files.insert(name.to_string());
                }
            }
        }

        let mut combined_diff = String::new();
        if commits_ahead > 0 {
            let committed =
                run_git(&task.path, ["diff", &triple]).map_err(WorkspaceError::GitFailed)?;
            if committed.success() && !committed.stdout.is_empty() {
                combined_diff.push_str(&committed.stdout);
            }
        }
        if has_uncommitted {
            let uncommitted =
                run_git(&task.path, ["diff", "HEAD"]).map_err(WorkspaceError::GitFailed)?;
            if uncommitted.success() && !uncommitted.stdout.is_empty() {
                if !combined_diff.is_empty() {
                    combined_diff.push('\n');
                }
                combined_diff.push_str(&uncommitted.stdout);
            }
        }

        let (diff, truncated) = cap_utf8(combined_diff, max_diff_bytes);

        Ok(TaskDiff {
            task_id: task.task_id.clone(),
            branch: task.branch.clone(),
            commits_ahead,
            has_uncommitted,
            changed_files: files.into_iter().collect(),
            diff,
            truncated,
        })
    }

    /// Merges `task_id`'s branch into `hub/job-<id>` inside the isolated integration worktree.
    ///
    /// If `auto_commit` is true, uncommitted edits inside the task's worktree are committed to
    /// the task branch before merging. On merge conflict or interrupted merge, the merge is
    /// aborted so the integration worktree stays completely clean.
    pub fn merge_task(
        &mut self,
        task_id: &str,
        commit_message: Option<&str>,
        auto_commit: bool,
    ) -> Result<MergeOutcome, WorkspaceError> {
        self.merge_task_with_timeout(task_id, commit_message, auto_commit, GIT_TIMEOUT)
    }

    /// `merge_task` with an explicit timeout for the `git merge` step.
    fn merge_task_with_timeout(
        &mut self,
        task_id: &str,
        commit_message: Option<&str>,
        auto_commit: bool,
        timeout: std::time::Duration,
    ) -> Result<MergeOutcome, WorkspaceError> {
        if self.cleaned_up {
            return Err(WorkspaceError::AlreadyCleanedUp);
        }
        let task = self
            .tasks
            .get(task_id)
            .cloned()
            .ok_or_else(|| WorkspaceError::TaskNotFound(task_id.to_string()))?;

        if auto_commit {
            let msg = format!("task({task_id}): save worktree changes");
            self.commit_task_changes(task_id, &msg)?;
        }

        let range = format!("refs/heads/{}..refs/heads/{}", self.job_branch, task.branch);
        let ahead_raw = run_git_ok(&self.repo_root, ["rev-list", "--count", &range])
            .map_err(WorkspaceError::GitFailed)?;
        let commits_ahead = ahead_raw.parse::<u64>().unwrap_or(0);
        if commits_ahead == 0 {
            return Ok(MergeOutcome::NothingToMerge);
        }

        // Confirm the integration worktree is clean before starting a merge.
        let merge_status = run_git_ok(&self.merge_worktree, ["status", "--porcelain"])
            .map_err(WorkspaceError::GitFailed)?;
        if !merge_status.is_empty() {
            return Err(WorkspaceError::DirtyIntegrationWorktree(merge_status));
        }

        let pre_merge_head = run_git_ok(&self.merge_worktree, ["rev-parse", "HEAD"])
            .map_err(WorkspaceError::GitFailed)?;
        let merge_msg = commit_message
            .map(str::to_string)
            .unwrap_or_else(|| format!("merge task {task_id} into {}", self.job_branch));
        let task_ref = format!("refs/heads/{}", task.branch);

        let merge = match run_git_with_identity_timeout(
            &self.merge_worktree,
            ["merge", "--no-ff", "-m", &merge_msg, &task_ref],
            timeout,
        ) {
            Ok(out) => out,
            Err(merge_err) => {
                if let Err(abort_err) =
                    recover_interrupted_merge(&self.merge_worktree, &pre_merge_head)
                {
                    return Err(WorkspaceError::GitFailed(format!(
                        "{merge_err}; merge recovery failed: {abort_err}"
                    )));
                }
                return Err(WorkspaceError::GitFailed(merge_err));
            }
        };

        if merge.success() {
            let commit = run_git_ok(&self.merge_worktree, ["rev-parse", "HEAD"])
                .map_err(WorkspaceError::GitFailed)?;
            let changed_raw = run_git_ok(
                &self.merge_worktree,
                [
                    "diff-tree",
                    "--no-commit-id",
                    "--name-only",
                    "-r",
                    "-m",
                    "--first-parent",
                    "HEAD",
                ],
            )
            .unwrap_or_default();
            let files_changed = changed_raw
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string)
                .collect();
            self.merged_tasks.insert(task_id.to_string());
            return Ok(MergeOutcome::Merged {
                commit,
                files_changed,
            });
        }

        // Capture conflicted paths before aborting the merge cleanly.
        let conflicted_raw = run_git_ok(
            &self.merge_worktree,
            ["diff", "--name-only", "--diff-filter=U"],
        )
        .unwrap_or_default();
        let conflicted_files: Vec<String> = conflicted_raw
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect();

        let in_merge = run_git(
            &self.merge_worktree,
            ["rev-parse", "--verify", "MERGE_HEAD"],
        )
        .map(|o| o.success())
        .unwrap_or(false);

        if in_merge || !conflicted_files.is_empty() {
            let abort = run_git(&self.merge_worktree, ["merge", "--abort"])
                .map_err(WorkspaceError::GitFailed)?;
            if !abort.success() {
                return Err(WorkspaceError::GitFailed(format!(
                    "merge conflict occurred and abort failed: {}",
                    abort.combined_error()
                )));
            }
            let summary = if conflicted_files.is_empty() {
                merge.combined_error()
            } else {
                format!(
                    "merge conflict in {} file(s): {}",
                    conflicted_files.len(),
                    conflicted_files.join(", ")
                )
            };
            return Ok(MergeOutcome::Conflict {
                conflicted_files,
                summary,
            });
        }

        Err(WorkspaceError::GitFailed(merge.combined_error()))
    }

    /// Removes one worker task worktree and optionally deletes its temporary task branch.
    /// Never removes the job branch (`hub/job-<id>`) or the owner's branch.
    pub fn remove_task_worktree(
        &mut self,
        task_id: &str,
        delete_branch: bool,
    ) -> Result<(), WorkspaceError> {
        let Some(task) = self.tasks.remove(task_id) else {
            return Ok(());
        };
        remove_worktree_path(&self.repo_root, &task.path)?;
        if delete_branch && self.can_delete_branch(&task.branch) {
            let _ = run_git(&self.repo_root, ["branch", "-D", &task.branch]);
        }
        Ok(())
    }

    /// Removes all task worktrees and the job's integration worktree, deletes task branches,
    /// and prunes git worktree metadata while keeping the reviewable `hub/job-<id>` branch.
    /// Safe to call more than once.
    pub fn cleanup(&mut self) -> Result<CleanupReport, WorkspaceError> {
        let mut removed_worktrees = Vec::new();
        let mut deleted_task_branches = Vec::new();
        let mut warnings = Vec::new();

        let tasks: Vec<TaskWorktree> = std::mem::take(&mut self.tasks).into_values().collect();
        for task in tasks {
            match remove_worktree_path(&self.repo_root, &task.path) {
                Ok(()) => removed_worktrees.push(task.path),
                Err(e) => warnings.push(format!("task {} worktree: {e}", task.task_id)),
            }
            if self.can_delete_branch(&task.branch) {
                match run_git(&self.repo_root, ["branch", "-D", &task.branch]) {
                    Ok(out) if out.success() => deleted_task_branches.push(task.branch),
                    Ok(out) => warnings.push(format!(
                        "delete branch {}: {}",
                        task.branch,
                        out.combined_error()
                    )),
                    Err(e) => warnings.push(format!("delete branch {}: {e}", task.branch)),
                }
            }
        }

        if self.merge_worktree.exists() {
            match remove_worktree_path(&self.repo_root, &self.merge_worktree) {
                Ok(()) => removed_worktrees.push(self.merge_worktree.clone()),
                Err(e) => warnings.push(format!("merge worktree: {e}")),
            }
        }

        if let Err(e) = run_git_ok(&self.repo_root, ["worktree", "prune"]) {
            warnings.push(format!("worktree prune: {e}"));
        }

        if self.job_dir.exists()
            && let Err(e) = std::fs::remove_dir_all(&self.job_dir)
        {
            warnings.push(format!("remove job dir: {e}"));
        }

        let job_ref = format!("refs/heads/{}", self.job_branch);
        let job_branch_preserved = run_git(
            &self.repo_root,
            ["show-ref", "--verify", "--quiet", &job_ref],
        )
        .map(|o| o.success())
        .unwrap_or(false);

        self.cleaned_up = true;

        Ok(CleanupReport {
            job_branch: self.job_branch.clone(),
            job_branch_preserved,
            removed_worktrees,
            deleted_task_branches,
            warnings,
        })
    }

    fn can_delete_branch(&self, branch: &str) -> bool {
        if branch == self.job_branch {
            return false;
        }
        if self.owner_branch.as_deref() == Some(branch) {
            return false;
        }
        branch.starts_with(&format!("{}-", self.job_branch))
    }
}

fn remove_worktree_path(repo_root: &Path, worktree_path: &Path) -> Result<(), WorkspaceError> {
    let remove = run_git(
        repo_root,
        [
            "worktree",
            "remove",
            "--force",
            worktree_path.to_string_lossy().as_ref(),
        ],
    )
    .map_err(WorkspaceError::GitFailed)?;
    if remove.success() {
        return Ok(());
    }
    if worktree_path.exists() {
        std::fs::remove_dir_all(worktree_path)
            .map_err(|e| WorkspaceError::Io(format!("remove {}: {e}", worktree_path.display())))?;
    }
    let _ = run_git(repo_root, ["worktree", "prune"]);
    Ok(())
}

/// Restores `worktree` to `pre_merge_head` after an interrupted/timed-out merge: removes
/// any stale `index.lock`, aborts `MERGE_HEAD` if present, and resets/cleans leftover state.
/// Called by `merge_task_with_timeout`.
fn recover_interrupted_merge(worktree: &Path, pre_merge_head: &str) -> Result<(), String> {
    let lock_rel = run_git_ok(worktree, ["rev-parse", "--git-path", "index.lock"])?;
    let lock_path = {
        let p = Path::new(&lock_rel);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            worktree.join(p)
        }
    };
    if lock_path.file_name() == Some(std::ffi::OsStr::new("index.lock"))
        && lock_path.is_file()
        && let Err(e) = std::fs::remove_file(&lock_path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return Err(format!("remove stale index.lock: {e}"));
    }

    let in_merge = run_git(worktree, ["rev-parse", "--verify", "MERGE_HEAD"])?;
    if in_merge.success() {
        let abort = run_git(worktree, ["merge", "--abort"])?;
        if !abort.success() {
            return Err(abort.combined_error());
        }
    }

    let current_head = run_git_ok(worktree, ["rev-parse", "HEAD"])?;
    let status = run_git_ok(worktree, ["status", "--porcelain"])?;
    if current_head != pre_merge_head || !status.is_empty() {
        let reset = run_git(worktree, ["reset", "--hard", pre_merge_head])?;
        if !reset.success() {
            return Err(reset.combined_error());
        }
        let clean = run_git(worktree, ["clean", "-fd"])?;
        if !clean.success() {
            return Err(clean.combined_error());
        }
    }
    Ok(())
}

fn cap_utf8(mut text: String, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text, false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    (text, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn init_repo() -> (TempDir, PathBuf) {
        let dir = TempDir::new().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git_ok(&repo, ["init", "-b", "main"]).unwrap();
        run_git_ok(&repo, ["config", "user.name", "Test Owner"]).unwrap();
        run_git_ok(&repo, ["config", "user.email", "owner@example.com"]).unwrap();
        std::fs::write(repo.join("README.md"), "# Test Repo\nline 2\n").unwrap();
        run_git_ok(&repo, ["add", "README.md"]).unwrap();
        run_git_ok(&repo, ["commit", "-m", "initial commit"]).unwrap();
        (dir, repo)
    }

    #[test]
    fn modified_file_names_keep_their_first_letter() {
        let (tmp, repo) = init_repo();
        let mut ws = JobWorkspace::create(&repo, &tmp.path().join("wt"), "names1").unwrap();
        let t = ws.create_task_worktree("task-1").unwrap();
        // A modified tracked file is listed by porcelain as " M README.md".
        std::fs::write(t.path.join("README.md"), "# changed\n").unwrap();
        let diff = ws.diff_task("task-1", DEFAULT_MAX_DIFF_BYTES).unwrap();
        assert_eq!(diff.changed_files, vec!["README.md".to_string()]);
        let _ = ws.cleanup();
    }

    #[test]
    fn creates_job_branch_and_task_worktrees_without_touching_owner_branch() {
        let (tmp, repo) = init_repo();
        let worktrees_root = tmp.path().join("worktrees");

        // Owner has uncommitted dirty edits AND an untracked file in their repo.
        std::fs::write(repo.join("README.md"), "# Owner dirty edit\n").unwrap();
        std::fs::write(repo.join("scratch.txt"), "do not touch").unwrap();
        let owner_head_before = run_git_ok(&repo, ["rev-parse", "HEAD"]).unwrap();
        let owner_branch_before = run_git_ok(&repo, ["symbolic-ref", "--short", "HEAD"]).unwrap();
        let owner_status_before = run_git_ok(&repo, ["status", "--porcelain"]).unwrap();

        let mut ws = JobWorkspace::create(&repo, &worktrees_root, "alpha1").unwrap();
        assert_eq!(ws.job_branch(), "hub/job-alpha1");
        assert_eq!(ws.owner_branch(), Some("main"));

        let t1 = ws.create_task_worktree("task-1").unwrap();
        let t2 = ws.create_task_worktree("task-2").unwrap();
        assert!(
            t1.path
                .ends_with(Path::new("hub").join("job-alpha1").join("task-1"))
        );
        assert!(
            t2.path
                .ends_with(Path::new("hub").join("job-alpha1").join("task-2"))
        );
        assert!(t1.path.join("README.md").is_file());
        assert!(t2.path.join("README.md").is_file());

        // Workers edit distinct files in their isolated worktrees.
        std::fs::write(t1.path.join("feature_a.txt"), "from worker 1\n").unwrap();
        std::fs::write(t2.path.join("feature_b.txt"), "from worker 2\n").unwrap();

        let diff1 = ws.diff_task("task-1", DEFAULT_MAX_DIFF_BYTES).unwrap();
        assert!(diff1.has_uncommitted);
        assert!(diff1.changed_files.iter().any(|f| f == "feature_a.txt"));

        let m1 = ws.merge_task("task-1", Some("merge task 1"), true).unwrap();
        assert!(matches!(m1, MergeOutcome::Merged { .. }));
        let m2 = ws.merge_task("task-2", Some("merge task 2"), true).unwrap();
        assert!(matches!(m2, MergeOutcome::Merged { .. }));

        let report = ws.cleanup().unwrap();
        assert!(report.job_branch_preserved);
        assert!(!t1.path.exists());
        assert!(!t2.path.exists());
        assert!(!ws.merge_worktree().exists());

        // Owner's checked-out branch, HEAD commit, dirty edits, and untracked files are untouched.
        assert_eq!(
            run_git_ok(&repo, ["rev-parse", "HEAD"]).unwrap(),
            owner_head_before
        );
        assert_eq!(
            run_git_ok(&repo, ["symbolic-ref", "--short", "HEAD"]).unwrap(),
            owner_branch_before
        );
        assert_eq!(
            run_git_ok(&repo, ["status", "--porcelain"]).unwrap(),
            owner_status_before
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("README.md")).unwrap(),
            "# Owner dirty edit\n"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("scratch.txt")).unwrap(),
            "do not touch"
        );
        assert!(!repo.join("feature_a.txt").exists());
        assert!(!repo.join("feature_b.txt").exists());

        // Job branch has both merged files and is reviewable from git.
        let file_a = run_git_ok(&repo, ["show", "hub/job-alpha1:feature_a.txt"]).unwrap();
        let file_b = run_git_ok(&repo, ["show", "hub/job-alpha1:feature_b.txt"]).unwrap();
        assert_eq!(file_a, "from worker 1");
        assert_eq!(file_b, "from worker 2");

        // No lingering task worktrees in `git worktree list`.
        let list = run_git_ok(&repo, ["worktree", "list", "--porcelain"]).unwrap();
        assert!(!list.contains("job-alpha1"));
    }

    #[test]
    fn merge_conflict_aborts_safely_without_corrupting_job_branch() {
        let (tmp, repo) = init_repo();
        let worktrees_root = tmp.path().join("worktrees");

        let mut ws = JobWorkspace::create(&repo, &worktrees_root, "conflict1").unwrap();
        let t1 = ws.create_task_worktree("worker-a").unwrap();
        let t2 = ws.create_task_worktree("worker-b").unwrap();

        // Both workers modify the exact same line of README.md differently.
        std::fs::write(
            t1.path.join("README.md"),
            "# Change from worker A\nline 2\n",
        )
        .unwrap();
        std::fs::write(
            t2.path.join("README.md"),
            "# Change from worker B\nline 2\n",
        )
        .unwrap();

        let first = ws.merge_task("worker-a", None, true).unwrap();
        let first_commit = match first {
            MergeOutcome::Merged { commit, .. } => commit,
            other => panic!("expected clean first merge, got {other:?}"),
        };

        let second = ws.merge_task("worker-b", None, true).unwrap();
        match second {
            MergeOutcome::Conflict {
                conflicted_files,
                summary,
            } => {
                assert!(conflicted_files.iter().any(|f| f == "README.md"));
                assert!(summary.contains("README.md"));
            }
            other => panic!("expected Conflict, got {other:?}"),
        }

        // Integration worktree must be completely clean and still at `first_commit`.
        let merge_status = run_git_ok(ws.merge_worktree(), ["status", "--porcelain"]).unwrap();
        assert!(
            merge_status.is_empty(),
            "dirty merge worktree: {merge_status}"
        );
        let tip = run_git_ok(ws.merge_worktree(), ["rev-parse", "HEAD"]).unwrap();
        assert_eq!(tip, first_commit);

        // A subsequent non-conflicting task still merges cleanly.
        let t3 = ws.create_task_worktree("worker-c").unwrap();
        std::fs::write(t3.path.join("clean.txt"), "ok\n").unwrap();
        let third = ws.merge_task("worker-c", None, true).unwrap();
        assert!(matches!(third, MergeOutcome::Merged { .. }));

        let report = ws.cleanup().unwrap();
        assert!(report.job_branch_preserved);
    }

    #[test]
    fn rejects_invalid_ids_and_non_git_directories() {
        let tmp = TempDir::new().unwrap();
        let not_repo = tmp.path().join("plain");
        std::fs::create_dir_all(&not_repo).unwrap();
        let wt = tmp.path().join("wt");

        assert!(matches!(
            JobWorkspace::create(&not_repo, &wt, "../escape"),
            Err(WorkspaceError::InvalidId(_))
        ));
        assert!(matches!(
            JobWorkspace::create(&not_repo, &wt, "-flag"),
            Err(WorkspaceError::InvalidId(_))
        ));
        assert!(matches!(
            JobWorkspace::create(&not_repo, &wt, "ok-id"),
            Err(WorkspaceError::NotAGitRepo(_))
        ));
    }

    #[test]
    fn cleanup_is_idempotent_and_preserves_job_branch() {
        let (tmp, repo) = init_repo();
        let mut ws = JobWorkspace::create(&repo, &tmp.path().join("wt"), "idem").unwrap();
        let _ = ws.create_task_worktree("t1").unwrap();

        let first = ws.cleanup().unwrap();
        assert!(first.job_branch_preserved);
        assert!(ws.is_cleaned_up());

        let second = ws.cleanup().unwrap();
        assert!(second.job_branch_preserved);
        assert!(matches!(
            ws.create_task_worktree("t2"),
            Err(WorkspaceError::AlreadyCleanedUp)
        ));
    }

    #[test]
    fn interrupted_merge_is_aborted_so_next_merge_succeeds() {
        let (tmp, repo) = init_repo();
        let mut ws = JobWorkspace::create(&repo, &tmp.path().join("wt"), "abort1").unwrap();
        let t1 = ws.create_task_worktree("task-1").unwrap();
        std::fs::write(t1.path.join("feature.txt"), "hello\n").unwrap();
        run_git_ok(&t1.path, ["add", "feature.txt"]).unwrap();
        run_git_ok(&t1.path, ["commit", "-m", "add feature"]).unwrap();

        let hooks_dir = tmp.path().join("hooks");
        std::fs::create_dir_all(&hooks_dir).unwrap();
        let marker = tmp.path().join("hook-ran");
        let marker_sh = marker.to_string_lossy().replace('\\', "/");
        std::fs::write(
            hooks_dir.join("prepare-commit-msg"),
            format!("#!/bin/sh\nprintf ok > \"{marker_sh}\"\nsleep 30\n"),
        )
        .unwrap();
        run_git_ok(
            &repo,
            [
                "config",
                "core.hooksPath",
                hooks_dir.to_string_lossy().as_ref(),
            ],
        )
        .unwrap();

        let err = ws
            .merge_task_with_timeout(
                "task-1",
                None,
                false,
                std::time::Duration::from_millis(1500),
            )
            .unwrap_err();
        assert!(
            matches!(&err, WorkspaceError::GitFailed(msg) if msg.contains("timed out")),
            "expected timed out GitFailed, got {err:?}"
        );
        assert!(
            marker.is_file(),
            "prepare-commit-msg hook did not run before timeout"
        );
        assert!(
            !run_git(ws.merge_worktree(), ["rev-parse", "--verify", "MERGE_HEAD"])
                .unwrap()
                .success(),
            "MERGE_HEAD should have been cleared by merge --abort"
        );
        assert!(
            run_git_ok(ws.merge_worktree(), ["status", "--porcelain"])
                .unwrap()
                .is_empty(),
            "integration worktree should be clean after interrupted merge"
        );

        run_git_ok(&repo, ["config", "--unset", "core.hooksPath"]).unwrap();
        let outcome = ws.merge_task("task-1", None, false).unwrap();
        assert!(matches!(outcome, MergeOutcome::Merged { .. }));
        let _ = ws.cleanup();
    }
}
