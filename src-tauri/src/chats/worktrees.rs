//! Chat worktrees (T-101): a chat can work in its own git worktree, a separate copy of the repo
//! on a new branch, so it never touches the owner's folder or other chats. Chosen in the branch
//! picker before the first message; the chat then simply runs with the worktree as its folder
//! (`runs::plan_run` needs no change), and this store maps that folder back to the repo for the
//! sidebar and the branch picker.
//!
//! Since T-228 a chat can also move to another branch later (`chats/moves.rs`): every branch in
//! use has its own folder, so a move never changes the branch under another chat. The worktree can
//! then be on a branch that already existed (`folder_for_branch`) or on a name the owner or the
//! agent picked, and its branch is read from git each time (`live_branch`), never assumed.
//!
//! Safety rules (git worktree and branch operations on the owner's repos are an always-hard
//! area):
//! - Names are checked, and every ref is passed as a full `refs/heads/...` name so a tag can't
//!   shadow a branch. A branch checked out in another folder is never taken from it.
//! - Nothing is forced: no `--force`, no `reset`, no `clean`. `git worktree remove` without
//!   `--force` refuses a worktree with tracked or untracked uncommitted changes (git-ignored files
//!   are removed with the folder), and the hub reports that.
//! - A branch is deleted only when the hub made it (or git's log shows it is that branch under a
//!   new name) and its work is provably elsewhere: every commit is in its start
//!   branch, or GitHub says its PR is merged and the PR's head is exactly the branch's tip. The
//!   delete itself is `update-ref -d <ref> <tip>`, so it fails if the branch moved meanwhile.
//! - Merges are checked for conflicts first (`git merge-tree`), so a conflicting merge never
//!   touches a folder; they run only into a clean folder with no unfinished operation, and a
//!   merge that stops with `MERGE_HEAD` is undone with `merge --abort`. `reset --merge` only runs
//!   when git was killed/timed out or in our temporary worktree, never after a normal refusal in
//!   an owner's folder; when undoing isn't possible the owner is told which folder to check.
//! - Only the hub's own worktree records are ever pruned, never the owner's other worktrees.
//! - Pushes are plain `git push -u origin <branch>`, only for the branch the worktree is on, and
//!   never for its start branch, the default branch or a build job's;
//!   `gh` always gets `--repo` for `origin`, so a clone with an `upstream` remote can't open a
//!   PR on the wrong repository.
//! - Every path the UI sends must be a worktree this store created, under its own root, and one
//!   write runs at a time.

use crate::providers::now_ms;
use crate::store::io::JsonFile;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::branches::{
    base_of, branch_exists, check_name, current_of, dirty_status, head_is_on_a_branch,
    move_changes, repo_dir, same_path_key, unfinished_operation,
};
use crate::workspace::git::{GitOutput, run_command_with_timeout, run_git_with_timeout};

/// Longest a read may wait for git.
const READ_WAIT: Duration = Duration::from_secs(8);
/// Longest listing `.worktreeinclude` files may wait for git.
const COPY_WAIT: Duration = Duration::from_secs(30);
/// Longest a `worktree add`, merge or removal may take (a big checkout on a slow disk).
const WRITE_WAIT: Duration = Duration::from_secs(180);
/// How long a measured worktree folder size is reused before walking the disk again.
const SIZE_CACHE_TTL: Duration = Duration::from_secs(60);
/// Longest a push or a `gh` call may take.
const NET_WAIT: Duration = Duration::from_secs(120);
/// Longest the owner's setup command may run (`npm install` on a cold cache).
const SETUP_WAIT: Duration = Duration::from_secs(15 * 60);
/// Ignored files copied from `.worktreeinclude`: at most this many, and this many bytes.
const MAX_COPY_FILES: usize = 500;
const MAX_COPY_BYTES: u64 = 200 * 1024 * 1024;
/// Longest setup command accepted, and how much of its output is kept for the chat.
const MAX_SETUP_CMD: usize = 500;
const SETUP_TAIL: usize = 1500;
/// Files counted when measuring a worktree's size; a bigger tree reports "at least".
const MAX_SIZE_FILES: usize = 300_000;
/// The prefix of every chat worktree branch.
pub const BRANCH_PREFIX: &str = "hub/";
/// Build-job branches, which a chat worktree may not start from.
const JOB_PREFIX: &str = "hub/job-";

/// One write (create, PR, merge, remove) at a time, so two can't race on a name, a folder or a
/// branch.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn write_lock() -> std::sync::MutexGuard<'static, ()> {
    WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// One chat worktree the hub made. Kept after removal (`removed`), so the chat can show what
/// happened to it and stay read-only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatWorktree {
    /// The worktree folder; the chat runs here.
    pub path: String,
    /// The folder the owner picked for the chat, which the sidebar files the chat under.
    pub repo: String,
    /// The branch it is on. On disk this stays the one it was made with; every record handed out
    /// has the branch git says it is on now (`with_live_branch`).
    pub branch: String,
    /// The branch it was made with, when it is on another one now. Never saved.
    #[serde(default, skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub made_branch: Option<String>,
    /// True when its branch existed before the worktree: the hub never deletes that branch.
    #[serde(default)]
    pub existing_branch: bool,
    /// The local branch it started from; PRs and the merge check use it.
    pub base: String,
    pub created_ms: u64,
    /// The pull request opened from this worktree, if any.
    #[serde(default)]
    pub pr: Option<u64>,
    /// The branch `pr` was opened from; `None` (older records) is the one it was made with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pr_branch: Option<String>,
    #[serde(default)]
    pub removed: bool,
    #[serde(default)]
    pub branch_deleted: bool,
    /// Why the branch was kept or deleted, or why the folder disappeared.
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Data {
    #[serde(default)]
    worktrees: Vec<ChatWorktree>,
    /// The owner's setup command per repo, keyed by `same_path_key` of the repo folder.
    #[serde(default)]
    setup: HashMap<String, String>,
    /// The owner's chosen folder for new worktrees (Settings, General); `None` is the default.
    #[serde(default)]
    custom_root: Option<String>,
    /// Every folder a worktree was ever made in, so worktrees made before a change of folder
    /// stay managed (listed, merged, removed) where they are.
    #[serde(default)]
    past_roots: Vec<String>,
}

impl Data {
    /// The record for a path: the live one when there is one, else the newest removed one.
    fn find(&self, path: &str) -> Option<usize> {
        let key = same_path_key(path);
        let mut found = None;
        for (i, w) in self.worktrees.iter().enumerate() {
            if same_path_key(&w.path) == key {
                if !w.removed {
                    return Some(i);
                }
                found = Some(i);
            }
        }
        found
    }

    fn knows_path(&self, path: &Path) -> bool {
        let key = same_path_key(&path.to_string_lossy());
        self.worktrees.iter().any(|w| same_path_key(&w.path) == key)
    }
}

/// The record file `<app data>/chat-worktrees.json` and the folder worktrees live in,
/// `<app data>/worktrees/chats` (next to the build jobs' worktrees).
pub struct WorktreeStore {
    file: JsonFile,
    /// `<app data>/worktrees/chats`, used unless the owner chose another folder.
    default_root: PathBuf,
    data: Mutex<Data>,
    /// Cached `(measured_at, bytes, partial)` per `same_path_key` so status calls skip repeated walks.
    size_cache: Mutex<HashMap<String, (Instant, u64, bool)>>,
}

/// What `create` did, for the "Worktree ready" message.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateResult {
    pub worktree: ChatWorktree,
    /// Ignored files copied because `.worktreeinclude` lists them (relative paths).
    pub copied: Vec<String>,
    /// Matching files not copied because a limit was reached.
    pub skipped: usize,
    pub has_include_file: bool,
    /// Non-empty when listing or copying `.worktreeinclude` files hit an error or timeout.
    #[serde(default)]
    pub copy_warning: Option<String>,
    pub setup: Option<SetupOutcome>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetupOutcome {
    pub command: String,
    pub ok: bool,
    pub seconds: u64,
    /// The end of its output, for a failed run.
    pub tail: String,
}

/// The worktree's state for the branch picker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeStatus {
    pub worktree: ChatWorktree,
    pub exists: bool,
    /// False when the start branch was deleted or renamed since.
    pub base_exists: bool,
    /// Commits on the branch that its start branch doesn't have (or, without a start branch,
    /// that no other local branch has).
    pub ahead: u32,
    /// Commits not on GitHub yet (all of `ahead` when the branch was never pushed).
    pub unpushed: u32,
    pub dirty_count: u32,
    /// Folder size in MB when measured or cached; `None` when not requested yet or unavailable.
    pub size_mb: Option<u64>,
    pub size_partial: bool,
}

/// What Create PR did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrResult {
    pub number: u64,
    /// True when a new PR was opened; false for a push to the PR it had, or a PR that already
    /// existed on GitHub and was adopted.
    pub created: bool,
}

/// A branch "Merge to…" can target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeTarget {
    pub branch: String,
    /// The folder it's checked out in; `None` means a temporary worktree is used.
    pub folder: Option<String>,
    /// Why it can't be picked right now.
    pub blocked: Option<String>,
}

/// What removing would do (or did) to the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchFate {
    pub delete: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeSettings {
    pub setup_command: String,
    /// The lines of the repo's `.worktreeinclude`, or `None` when it has none.
    pub include: Option<Vec<String>>,
    pub location: String,
}

/// Where a chat on some branch works, from `folder_for_branch` and `new_branch`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchFolder {
    pub folder: String,
    pub branch: String,
    /// Set when a worktree was made for it just now.
    pub created: Option<CreateResult>,
    /// Uncommitted files brought along (`new_branch` with `bring`).
    pub brought: usize,
}

/// The branch checked out in `dir` or the repo around it, read from git's own files: cheap enough
/// for every sidebar refresh. `None` when detached (also during a rebase), not a repo, or on a
/// network path, which could hang. Called by `with_live_branch` and `ChatsState::list`.
pub(crate) fn live_branch(dir: &Path) -> Option<String> {
    if dir.to_string_lossy().starts_with(r"\\") || !dir.is_dir() {
        return None;
    }
    let dot = dir
        .ancestors()
        .map(|a| a.join(".git"))
        .find(|p| p.exists())?;
    let git_dir = if dot.is_dir() {
        dot
    } else {
        let text = std::fs::read_to_string(&dot).ok()?;
        // `join` keeps an absolute path as it is.
        dot.parent()?
            .join(text.trim().strip_prefix("gitdir:")?.trim())
    };
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    head.trim()
        .strip_prefix("ref: refs/heads/")
        .filter(|b| *b != ".invalid")
        .map(str::to_string)
}

/// The project's `.git` folder when `dir` is the top of a worktree, where it is a file pointing
/// there (`<repo>/.git/worktrees/<name>`). `None` for an ordinary folder or repo. Called by
/// `runs::agy_command`.
pub(crate) fn shared_git_dir(dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(dir.join(".git")).ok()?;
    let own = dir.join(text.trim().strip_prefix("gitdir:")?.trim());
    // git's own pointer from there to the shared folder, usually `../..`.
    let shared = std::fs::read_to_string(own.join("commondir")).ok()?;
    real_path(&own.join(shared.trim())).ok()
}

/// The record with the branch its folder is on now: an agent may have renamed it or switched. A
/// PR number belongs to the branch it was opened from, so it goes with that branch.
fn with_live_branch(mut w: ChatWorktree) -> ChatWorktree {
    if w.removed {
        return w;
    }
    let pr_branch = w.pr_branch.clone().unwrap_or_else(|| w.branch.clone());
    if let Some(now) = live_branch(Path::new(&w.path))
        && now != w.branch
    {
        w.made_branch = Some(std::mem::replace(&mut w.branch, now));
    }
    if pr_branch != w.branch {
        w.pr = None;
    }
    w
}

fn heads(name: &str) -> String {
    format!("refs/heads/{name}")
}

impl WorktreeStore {
    /// Loads the record file; a missing one starts empty, a corrupt one is kept as `.bad`.
    pub fn load(data_dir: &Path) -> Self {
        let (file, data) = JsonFile::open(data_dir.join("chat-worktrees.json"));
        Self {
            file,
            default_root: real_path_lenient(&data_dir.join("worktrees").join("chats")),
            data: Mutex::new(data),
            size_cache: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, data: &Data) -> Result<(), String> {
        self.file
            .save(data)
            .map_err(|e| format!("Couldn't save worktrees: {e}"))
    }

    /// Every record, for the sidebar and the picker.
    pub fn all(&self) -> Vec<ChatWorktree> {
        let all = self.lock().worktrees.clone();
        all.into_iter().map(with_live_branch).collect()
    }

    pub(crate) fn get(&self, path: &str) -> Option<ChatWorktree> {
        let found = {
            let data = self.lock();
            data.find(path).map(|i| data.worktrees[i].clone())
        };
        found.map(with_live_branch)
    }

    /// The repo folder a chat folder belongs to, when that folder is one of our worktrees.
    pub fn repo_of(&self, folder: &str) -> Option<String> {
        let data = self.lock();
        data.find(folder).map(|i| data.worktrees[i].repo.clone())
    }

    /// The project folder a chat in `folder` belongs to: a worktree's repo, else the folder.
    pub fn home_of(&self, folder: &str) -> String {
        self.repo_of(folder).unwrap_or_else(|| folder.to_string())
    }

    /// The folder new worktrees are made in: the owner's choice, else the default.
    fn root(&self) -> PathBuf {
        self.lock()
            .custom_root
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_else(|| self.default_root.clone())
    }

    /// Every folder this store has made worktrees in: the current one, the default and past ones.
    fn all_roots(&self) -> Vec<PathBuf> {
        let data = self.lock();
        let mut roots = vec![self.default_root.clone()];
        roots.extend(data.custom_root.iter().map(PathBuf::from));
        roots.extend(data.past_roots.iter().map(PathBuf::from));
        roots
    }

    fn inside_root(&self, path: &str) -> bool {
        let key = same_path_key(path);
        self.all_roots()
            .iter()
            .any(|r| key.starts_with(&format!("{}/", same_path_key(&r.to_string_lossy()))))
    }

    /// The live record for a path the UI sent; refuses anything this store didn't create.
    fn record(&self, path: &str) -> Result<ChatWorktree, String> {
        let w = self
            .get(path)
            .ok_or("This isn't a worktree the hub made.")?;
        if !self.inside_root(&w.path) {
            return Err("Refused: this worktree is outside the hub's worktree folder.".into());
        }
        if w.removed {
            return Err("This worktree was removed.".into());
        }
        Ok(w)
    }

    fn update(
        &self,
        path: &str,
        f: impl FnOnce(&mut ChatWorktree),
    ) -> Result<ChatWorktree, String> {
        let mut data = self.lock();
        let i = data
            .find(path)
            .ok_or("This isn't a worktree the hub made.")?;
        f(&mut data.worktrees[i]);
        let out = data.worktrees[i].clone();
        self.save(&data)?;
        Ok(out)
    }

    pub fn setup_command(&self, repo: &str) -> String {
        self.lock()
            .setup
            .get(&same_path_key(repo))
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_setup_command(&self, repo: &str, command: &str) -> Result<(), String> {
        let command = command.trim();
        if command.chars().count() > MAX_SETUP_CMD {
            return Err("Keep the setup command under 500 characters.".into());
        }
        if command.contains(['\n', '\r']) {
            return Err("Use one line for the setup command (join steps with &&).".into());
        }
        let mut data = self.lock();
        if command.is_empty() {
            data.setup.remove(&same_path_key(repo));
        } else {
            data.setup.insert(same_path_key(repo), command.to_string());
        }
        self.save(&data)
    }

    /// Marks records whose folder is gone (deleted by hand, a moved disk) as removed and drops
    /// git's record of exactly those worktrees, never the owner's other worktrees. The branch is
    /// kept. Cheap when nothing is gone: runs on each sidebar refresh.
    pub fn reconcile(&self) {
        // A removal in progress deletes the folder itself: don't race it. The next refresh checks.
        let _guard = match WRITE_LOCK.try_lock() {
            Ok(g) => g,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        self.reconcile_locked();
    }

    /// `reconcile` that waits for the write lock instead of skipping: tests run many worktree
    /// writes in parallel, and on a busy machine (CI) the lock can stay taken for a long time.
    #[cfg(test)]
    fn reconcile_waiting(&self) {
        let _guard = write_lock();
        self.reconcile_locked();
    }

    /// The work of `reconcile`, with the write lock held by the caller. Only folders confirmed
    /// deleted (volume reachable, parent folder present, OS reports missing), or that git no longer
    /// knows (`dropped_by_git`), are marked removed.
    fn reconcile_locked(&self) {
        // A chat's agent can remove its own worktree, but Windows keeps the folder it runs in, empty.
        // It goes here once the agent has ended: `remove_dir` only ever takes an empty folder.
        let removed: Vec<String> = self
            .lock()
            .worktrees
            .iter()
            .filter(|w| w.removed)
            .map(|w| w.path.clone())
            .collect();
        for path in removed {
            if Path::new(&path).is_dir() && self.inside_root(&path) {
                let _ = std::fs::remove_dir(&path);
            }
        }
        let live = self.lock().worktrees.clone();
        let gone: Vec<(ChatWorktree, bool)> = live
            .iter()
            .filter_map(|w| {
                if w.removed {
                    return None;
                }
                let repo_missing = is_definitely_missing(Path::new(&w.repo));
                (is_definitely_missing(Path::new(&w.path)) || repo_missing || dropped_by_git(w))
                    .then(|| (w.clone(), repo_missing))
            })
            .collect();
        if gone.is_empty() {
            return;
        }
        let mut kept = HashMap::new();
        for (w, _) in &gone {
            if let Ok(dir) = repo_dir(&w.repo) {
                forget_worktree(&dir, &w.path);
                kept.insert(w.path.clone(), branch_exists(&dir, &w.branch));
            }
            if dropped_by_git(w) {
                let _ = std::fs::remove_dir(&w.path);
            }
        }
        let mut data = self.lock();
        for w in data.worktrees.iter_mut() {
            if !w.removed
                && let Some((_, repo_missing)) = gone.iter().find(|(g, _)| g.path == w.path)
            {
                w.removed = true;
                // Never deleted: nothing shows that what is left in it is saved anywhere else.
                let left = if !*repo_missing && Path::new(&w.path).is_dir() {
                    format!(
                        " Files are left in {}: delete that folder if you don't need them.",
                        w.path
                    )
                } else {
                    String::new()
                };
                w.note = Some(if *repo_missing {
                    format!(
                        "The repo folder {} was moved or deleted, so this worktree can't be used any more. The worktree folder {} is left as it was.",
                        w.repo, w.path
                    )
                } else if kept.get(&w.path) == Some(&false) {
                    w.branch_deleted = true;
                    format!(
                        "This chat's folder was removed outside Central's menu. There is no branch {} any more.{left}",
                        w.branch
                    )
                } else {
                    format!(
                        "This chat's folder was removed outside Central's menu. The branch {} is kept.{left}",
                        w.branch
                    )
                });
            }
        }
        let _ = self.save(&data);
    }
}

/// True when the chat's branch is gone and nothing is left in its folder to lose: an agent that was
/// told the branch isn't needed deleted it with plain git, which leaves the folder on a bare commit
/// (`main` is open in the project folder, so it can't switch there). A rebase, open changes or
/// commits no branch has all count as work. Called by `moves::settle`.
pub(crate) fn is_abandoned(w: &ChatWorktree) -> bool {
    let dir = Path::new(&w.path);
    w.removed
        || (repo_dir(&w.path).is_ok()
            && live_branch(dir).is_none()
            && !branch_exists(dir, &w.branch)
            && unfinished_operation(dir).is_none()
            && dirty_status(dir).is_ok_and(|d| d.is_empty())
            && head_is_on_a_branch(dir))
}

/// True when the folder is still there but is no worktree any more: its `.git` file is gone or
/// points nowhere, and git doesn't list it, as after an agent's own `git worktree remove`. Any doubt
/// (git failing, say) counts as "still a worktree".
fn dropped_by_git(w: &ChatWorktree) -> bool {
    let dir = Path::new(&w.path);
    let link = dir.join(".git");
    let cut = match link.try_exists() {
        Ok(false) => true,
        Ok(true) => std::fs::read_to_string(&link).is_ok_and(|text| {
            text.trim()
                .strip_prefix("gitdir:")
                .is_some_and(|to| matches!(dir.join(to.trim()).try_exists(), Ok(false)))
        }),
        Err(_) => false,
    };
    dir.is_dir() && cut && repo_dir(&w.repo).is_ok_and(|repo| !still_registered(&repo, &w.path))
}

/// True when the volume root (drive letter, UNC share, or `/`) of `path` is reachable.
/// Called by `is_definitely_missing` so an unplugged drive never looks like a deleted folder.
fn volume_available(path: &Path) -> bool {
    let mut root = PathBuf::new();
    for c in path.components() {
        match c {
            std::path::Component::Prefix(p) => root.push(p.as_os_str()),
            std::path::Component::RootDir => root.push(c.as_os_str()),
            _ => break,
        }
    }
    root.as_os_str().is_empty() || std::fs::metadata(&root).is_ok()
}

/// True only when `path` is confirmed deleted: its volume and parent exist and the OS reports it
/// missing. Unplugged drives, missing parent roots and I/O errors return false.
fn is_definitely_missing(path: &Path) -> bool {
    volume_available(path)
        && path.parent().is_some_and(Path::is_dir)
        && matches!(path.try_exists(), Ok(false))
}

/// Deletes git's administrative entry (`<common dir>/worktrees/<id>`) of the one worktree whose
/// `gitdir` points at `worktree_path`, when that folder is confirmed deleted. A targeted
/// `git worktree prune`: other missing worktrees of the repo (on an unplugged drive, say) keep
/// their entries.
fn forget_worktree(repo: &Path, worktree_path: &str) {
    if !is_definitely_missing(Path::new(worktree_path)) {
        return;
    }
    let Some(common) = git(repo, &["rev-parse", "--git-common-dir"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .map(|o| {
            let p = PathBuf::from(o.stdout.trim());
            if p.is_absolute() { p } else { repo.join(p) }
        })
    else {
        return;
    };
    let want = same_path_key(&Path::new(worktree_path).join(".git").to_string_lossy());
    let Ok(entries) = std::fs::read_dir(common.join("worktrees")) else {
        return;
    };
    for e in entries.flatten() {
        let gitdir = std::fs::read_to_string(e.path().join("gitdir")).unwrap_or_default();
        if !gitdir.trim().is_empty() && same_path_key(gitdir.trim()) == want {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// True when `s` is a reserved Windows device name (`con`, `prn`, `aux`, `nul`, `com0`-`com9`,
/// `lpt0`-`lpt9`), which cannot be used as a folder name on Windows. Called by `slug`.
fn is_windows_reserved(s: &str) -> bool {
    matches!(
        s,
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "com0"
            | "com1"
            | "com2"
            | "com3"
            | "com4"
            | "com5"
            | "com6"
            | "com7"
            | "com8"
            | "com9"
            | "lpt0"
            | "lpt1"
            | "lpt2"
            | "lpt3"
            | "lpt4"
            | "lpt5"
            | "lpt6"
            | "lpt7"
            | "lpt8"
            | "lpt9"
    )
}

/// `<four words of the title>`, lower case, letters and digits only. Prefixes `chat-` for
/// build-job names (`hub/job-*`) and reserved Windows device names.
pub fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(4)
        .map(str::to_string)
        .collect();
    let s = words.join("-");
    let s: String = s.chars().take(40).collect();
    let s = s.trim_matches('-').to_string();
    if s.is_empty() {
        "chat".into()
    } else if s == "job" || s.starts_with("job-") || is_windows_reserved(&s) {
        // `hub/job-*` names belong to build jobs; reserved device names can't be folders on Windows.
        format!("chat-{s}")
    } else {
        s
    }
}

fn ok_or_err(out: GitOutput, what: &str) -> Result<GitOutput, String> {
    if out.success() {
        Ok(out)
    } else {
        Err(format!("{what}: {}", out.combined_error().trim()))
    }
}

fn git(dir: &Path, args: &[&str], wait: Duration) -> Result<GitOutput, String> {
    run_git_with_timeout(dir, args, wait)
}

/// The commit a branch points at.
fn tip(dir: &Path, branch: &str) -> Option<String> {
    git(
        dir,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{}^{{commit}}", heads(branch)),
        ],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| o.stdout.trim().to_string())
}

fn count(dir: &Path, args: &[&str]) -> u32 {
    let mut all = vec!["rev-list", "--count"];
    all.extend_from_slice(args);
    git(dir, &all, READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .and_then(|o| o.stdout.trim().parse().ok())
        .unwrap_or(0)
}

/// Commits on `branch` that `base` doesn't have; without `base`, commits no other local branch
/// has.
fn ahead_of(dir: &Path, branch: &str, base: &str) -> u32 {
    if branch_exists(dir, base) {
        count(dir, &[&heads(branch), "--not", &heads(base)])
    } else {
        // `--exclude` before `--branches` matches the short name (`hub/x`), not `refs/heads/hub/x`.
        let exclude = format!("--exclude={branch}");
        count(dir, &[&heads(branch), "--not", &exclude, "--branches"])
    }
}

/// True when every commit of `branch` is in `base`.
fn is_ancestor(dir: &Path, branch: &str, base: &str) -> bool {
    branch_exists(dir, base)
        && git(
            dir,
            &["merge-base", "--is-ancestor", &heads(branch), &heads(base)],
            READ_WAIT,
        )
        .map(|o| o.success())
        .unwrap_or(false)
}

/// Creates a worktree for a new chat in `folder`, on a new branch from the local branch `base`.
pub fn create(
    store: &WorktreeStore,
    folder: &str,
    base: &str,
    title: &str,
) -> Result<CreateResult, String> {
    let dir = repo_dir(folder)?;
    let record = add_worktree(store, &dir, folder, base, title)?;
    Ok(prepare(store, &dir, record))
}

/// Copies the listed files into a new worktree and runs the setup command. Without the write
/// lock: setup can take minutes, and nothing else touches this new folder.
fn prepare(store: &WorktreeStore, dir: &Path, record: ChatWorktree) -> CreateResult {
    let path = PathBuf::from(&record.path);
    let (copied, skipped, has_include_file, copy_warning) = copy_included(dir, &path);
    let command = store.setup_command(&record.repo);
    let setup = (!command.is_empty()).then(|| run_setup(&path, &command));
    CreateResult {
        worktree: record,
        copied,
        skipped,
        has_include_file,
        copy_warning,
        setup,
    }
}

/// The folder a chat of the project `home` works in to be on the existing branch `branch`: the
/// project folder when it is checked out there, the worktree of another chat of this project when
/// it is there (they share it), else a new worktree. Nothing is switched anywhere. Called by
/// `moves::move_to_branch` and, for a new chat, `open_chat_branch`.
pub fn folder_for_branch(
    store: &WorktreeStore,
    home: &str,
    branch: &str,
) -> Result<BranchFolder, String> {
    let dir = repo_dir(home)?;
    check_name(&dir, branch)?;
    let guard = write_lock();
    if !branch_exists(&dir, branch) {
        return Err(format!("There is no branch named \"{branch}\" here."));
    }
    if branch.starts_with(JOB_PREFIX) {
        return Err(format!("{branch} belongs to a build job."));
    }
    let found = |folder: String| BranchFolder {
        folder,
        branch: branch.to_string(),
        created: None,
        brought: 0,
    };
    if let Some((_, held)) = checked_out(&dir).into_iter().find(|(b, _)| b == branch) {
        return match place_of(store, home, &held) {
            Place::Project => Ok(found(home.to_string())),
            Place::Chat(path) => Ok(found(path)),
            Place::Elsewhere => Err(format!(
                "{branch} is checked out in {held}, a folder Central didn't make. Git allows a branch in one folder only."
            )),
        };
    }
    let path = free_path(store, &slug(branch))?;
    let path_s = path.to_string_lossy().to_string();
    // Detached at the full ref first, then attached with `--no-guess`, so a tag or a remote branch
    // of the same name can't be taken for it (as `merge_to` does).
    let added = git(
        &dir,
        &["worktree", "add", "--detach", &path_s, &heads(branch)],
        WRITE_WAIT,
    )
    .and_then(|o| ok_or_err(o, "Couldn't create the worktree"))
    .and_then(|_| {
        git(&path, &["switch", "--no-guess", branch], WRITE_WAIT)
            .and_then(|o| ok_or_err(o, "Couldn't create the worktree"))
    })
    .and_then(|_| match live_branch(&path) {
        Some(b) if b == branch => Ok(()),
        _ => Err(format!("Couldn't check out {branch}.")),
    });
    if let Err(e) = added {
        let warn = if path.exists() {
            cleanup_temp_worktree(&dir, &path_s).unwrap_or_default()
        } else {
            String::new()
        };
        return Err(format!("{e}{warn}"));
    }
    let base = base_of(&dir).unwrap_or_else(|| branch.to_string());
    let record = save_record(store, path_s.clone(), home, branch, &base, true)?;
    drop(guard);
    Ok(BranchFolder {
        created: Some(prepare(store, &dir, record)),
        ..found(path_s)
    })
}

/// Makes the new branch `name` in its own worktree, from where `from` (the chat's folder) is now.
/// `bring` moves that folder's uncommitted changes there; without it they stay. Called by
/// `moves::create_branch`.
pub fn new_branch(
    store: &WorktreeStore,
    from: &str,
    name: &str,
    bring: bool,
) -> Result<BranchFolder, String> {
    let dir = repo_dir(from)?;
    let home = store.home_of(from);
    let name = name.trim();
    check_name(&dir, name)?;
    if name.starts_with(JOB_PREFIX) {
        return Err(format!(
            "Names starting with {JOB_PREFIX} are for build jobs."
        ));
    }
    if bring && let Some(what) = unfinished_operation(&dir) {
        return Err(format!("Finish or abort the {what} in this folder first."));
    }
    let guard = write_lock();
    if branch_exists(&dir, name) {
        return Err(format!("A branch named \"{name}\" already exists."));
    }
    let start = head(&dir)
        .ok_or("This project has no commits yet. Make the first one, then create a branch.")?;
    let base = current_of(&dir)
        .or_else(|| base_of(&dir))
        .unwrap_or_else(|| name.to_string());
    let path = free_path(store, &slug(name))?;
    let path_s = path.to_string_lossy().to_string();
    add_new_branch(&dir, name, &path, &start)?;
    let moved = if bring {
        move_changes(&dir, &path)
    } else {
        Ok(0)
    };
    let brought = match moved {
        Ok(n) => n,
        // The changes are back where they were: take the new branch away again, so a retry works.
        Err(e) => {
            let warn = cleanup_temp_worktree(&dir, &path_s);
            if warn.is_none() {
                let _ = git(&dir, &["update-ref", "-d", &heads(name), &start], READ_WAIT);
            }
            return Err(format!("{e}{}", warn.unwrap_or_default()));
        }
    };
    let record = save_record(store, path_s.clone(), &home, name, &base, false)?;
    drop(guard);
    Ok(BranchFolder {
        folder: path_s,
        branch: name.to_string(),
        created: Some(prepare(store, &dir, record)),
        brought,
    })
}

/// Who a folder with a branch checked out belongs to, seen from the project `home`.
pub(crate) enum Place {
    Project,
    /// A chat worktree of this project, by its path as recorded.
    Chat(String),
    Elsewhere,
}

/// Tells `folder_for_branch` and the branch list which checked-out branches a chat can join.
pub(crate) fn place_of(store: &WorktreeStore, home: &str, held: &str) -> Place {
    let top = git(
        Path::new(home),
        &["rev-parse", "--show-toplevel"],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| same_path_key(o.stdout.trim()));
    if top.as_deref() == Some(same_path_key(held).as_str()) {
        return Place::Project;
    }
    match store.record(held) {
        Ok(w) if same_path_key(&w.repo) == same_path_key(home) => Place::Chat(w.path),
        _ => Place::Elsewhere,
    }
}

/// A free folder under the worktree root: not on disk and never used by an earlier record (a
/// removed worktree's path is never reused, so its record can't be mistaken for the new one).
fn free_path(store: &WorktreeStore, name: &str) -> Result<PathBuf, String> {
    let root = store.root();
    let data = store.lock();
    (1..100)
        .map(|n| root.join(numbered(name, n)))
        .find(|p| !p.exists() && !data.knows_path(p))
        .ok_or_else(|| "Couldn't find a free name for the worktree.".into())
}

fn numbered(name: &str, n: u32) -> String {
    if n == 1 {
        name.to_string()
    } else {
        format!("{name}-{n}")
    }
}

/// Runs `git worktree add -b <branch> <path> <start>`. Called under the write lock.
fn add_new_branch(dir: &Path, branch: &str, path: &Path, start: &str) -> Result<(), String> {
    if let Some(root) = path.parent() {
        std::fs::create_dir_all(root)
            .map_err(|e| format!("Couldn't create the worktree folder: {e}."))?;
    }
    let path_s = path.to_string_lossy().to_string();
    let added = git(
        dir,
        // Without `--no-track`, a start point with an upstream could set this branch's.
        &[
            "worktree",
            "add",
            "--no-track",
            "-b",
            branch,
            &path_s,
            start,
        ],
        WRITE_WAIT,
    );
    added
        .and_then(|o| ok_or_err(o, "Couldn't create the worktree"))
        .map(|_| ())
        .map_err(|e| {
            if path.exists() || branch_exists(dir, branch) {
                format!("{e} Git may have left {path_s} and the branch {branch} behind.")
            } else {
                e
            }
        })
}

fn save_record(
    store: &WorktreeStore,
    path: String,
    repo: &str,
    branch: &str,
    base: &str,
    existing_branch: bool,
) -> Result<ChatWorktree, String> {
    let record = ChatWorktree {
        path,
        repo: repo.to_string(),
        branch: branch.to_string(),
        made_branch: None,
        existing_branch,
        base: base.to_string(),
        created_ms: now_ms(),
        pr: None,
        pr_branch: None,
        removed: false,
        branch_deleted: false,
        note: None,
    };
    let mut data = store.lock();
    data.worktrees.push(record.clone());
    store.save(&data)?;
    Ok(record)
}

/// Picks a free name, runs `git worktree add -b` and saves the record, under the write lock.
fn add_worktree(
    store: &WorktreeStore,
    dir: &Path,
    folder: &str,
    base: &str,
    title: &str,
) -> Result<ChatWorktree, String> {
    let _guard = write_lock();
    check_name(dir, base)?;
    if !branch_exists(dir, base) {
        return Err(format!("There's no local branch called {base}."));
    }
    if base.starts_with(JOB_PREFIX) {
        return Err(format!(
            "{base} belongs to a build job. Start the worktree from another branch."
        ));
    }
    let name = slug(title);
    let root = store.root();
    let (branch, path) = {
        let data = store.lock();
        (1..100)
            .map(|n| {
                let leaf = numbered(&name, n);
                (format!("{BRANCH_PREFIX}{leaf}"), root.join(&leaf))
            })
            // Free in git too, so folder and branch keep the same name.
            .find(|(b, p)| {
                !b.starts_with(JOB_PREFIX)
                    && !branch_exists(dir, b)
                    && !p.exists()
                    && !data.knows_path(p)
            })
            .ok_or("Couldn't find a free name for the worktree.")?
    };
    check_name(dir, &branch)?;
    add_new_branch(dir, &branch, &path, &heads(base))?;
    save_record(
        store,
        path.to_string_lossy().to_string(),
        folder,
        &branch,
        base,
        false,
    )
}

/// Copies the ignored, untracked files `.worktreeinclude` lists (gitignore syntax, the same
/// file Claude Code uses) from the repo into the new worktree. Uses `check-ignore` for short
/// lists to stay fast, and reports listing or copy failures in the warning string instead of
/// dropping files silently. Symlinks and paths outside either folder are skipped.
fn copy_included(repo: &Path, dest: &Path) -> (Vec<String>, usize, bool, Option<String>) {
    let top = git(repo, &["rev-parse", "--show-toplevel"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .map(|o| PathBuf::from(o.stdout.trim()))
        .unwrap_or_else(|| repo.to_path_buf());
    let include = top.join(".worktreeinclude");
    if !include.is_file() {
        return (Vec::new(), 0, false, None);
    }
    let split_nul = |out: &str| -> Vec<String> {
        out.split('\0')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    };
    let include_s = include.to_string_lossy().to_string();
    let matching = match git(
        &top,
        &[
            "ls-files",
            "--others",
            "--ignored",
            "-z",
            "--exclude-from",
            &include_s,
        ],
        COPY_WAIT,
    ) {
        Ok(o) if o.success() => split_nul(&o.stdout),
        Ok(o) => {
            return (
                Vec::new(),
                0,
                true,
                Some(format!(
                    "couldn't list .worktreeinclude files ({})",
                    o.combined_error().trim()
                )),
            );
        }
        Err(e) => {
            return (
                Vec::new(),
                0,
                true,
                Some(format!("couldn't list .worktreeinclude files ({e})")),
            );
        }
    };
    if matching.is_empty() {
        return (Vec::new(), 0, true, None);
    }
    let fast_safe = matching.len() <= 100
        && matching.iter().map(|p| p.len() + 3).sum::<usize>() <= 8_000
        && matching
            .iter()
            .all(|p| !p.contains(['"', '\\']) && !p.chars().any(char::is_control));
    let ignored: std::collections::HashSet<String> = if fast_safe {
        let mut args = vec!["-c", "core.quotepath=false", "check-ignore", "--"];
        args.extend(matching.iter().map(String::as_str));
        match git(&top, &args, COPY_WAIT) {
            // `check-ignore` exits 0 when some paths match and 1 when none do.
            Ok(o) if o.code == Some(0) || o.code == Some(1) => o
                .stdout
                .lines()
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            Ok(o) => {
                return (
                    Vec::new(),
                    0,
                    true,
                    Some(format!(
                        "couldn't check ignored .worktreeinclude files ({})",
                        o.combined_error().trim()
                    )),
                );
            }
            Err(e) => {
                return (
                    Vec::new(),
                    0,
                    true,
                    Some(format!(
                        "couldn't check ignored .worktreeinclude files ({e})"
                    )),
                );
            }
        }
    } else {
        match git(
            &top,
            &[
                "ls-files",
                "--others",
                "--ignored",
                "--exclude-standard",
                "-z",
            ],
            COPY_WAIT,
        ) {
            Ok(o) if o.success() => split_nul(&o.stdout).into_iter().collect(),
            Ok(o) => {
                return (
                    Vec::new(),
                    0,
                    true,
                    Some(format!(
                        "couldn't list .worktreeinclude files ({})",
                        o.combined_error().trim()
                    )),
                );
            }
            Err(e) => {
                return (
                    Vec::new(),
                    0,
                    true,
                    Some(format!("couldn't list .worktreeinclude files ({e})")),
                );
            }
        }
    };
    let (mut copied, mut skipped, mut failed_copies, mut bytes) =
        (Vec::new(), 0usize, 0usize, 0u64);
    for rel in matching.into_iter().filter(|r| ignored.contains(r)) {
        let safe = !rel.contains("..") && !Path::new(&rel).is_absolute();
        let src = top.join(&rel);
        let Ok(meta) = std::fs::symlink_metadata(&src) else {
            continue;
        };
        if !safe || meta.file_type().is_symlink() || !meta.is_file() {
            continue;
        }
        if copied.len() >= MAX_COPY_FILES || bytes + meta.len() > MAX_COPY_BYTES {
            skipped += 1;
            continue;
        }
        let to = dest.join(&rel);
        let ok = to
            .parent()
            .is_some_and(|parent| std::fs::create_dir_all(parent).is_ok())
            && std::fs::copy(&src, &to).is_ok();
        if ok {
            bytes += meta.len();
            copied.push(rel.replace('\\', "/"));
        } else {
            failed_copies += 1;
        }
    }
    let warning = (failed_copies > 0).then(|| {
        format!(
            "{failed_copies} listed file{} couldn't be copied",
            if failed_copies == 1 { "" } else { "s" }
        )
    });
    (copied, skipped, true, warning)
}

/// Runs the owner's setup command in the worktree through `cmd.exe`, windowless, killed with
/// its whole process tree after `SETUP_WAIT`. Resolves `System32\cmd.exe` and sets
/// `NoDefaultCurrentDirectoryInExePath=1` so a repo-committed `npm.cmd` can't shadow PATH tools.
fn run_setup(dir: &Path, command: &str) -> SetupOutcome {
    let started = Instant::now();
    #[cfg(windows)]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let shell = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join("System32").join("cmd.exe"))
            .filter(|p| p.is_file())
            .unwrap_or_else(|| PathBuf::from("cmd.exe"));
        let mut c = Command::new(shell);
        c.env("NoDefaultCurrentDirectoryInExePath", "1");
        c.raw_arg(format!("/D /S /C \"{command}\""));
        c
    };
    #[cfg(not(windows))]
    let mut cmd = {
        let mut c = Command::new("cmd");
        c.arg("/C").arg(command);
        c
    };
    cmd.current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let result = run_command_with_timeout(cmd, "the setup command", SETUP_WAIT);
    let seconds = started.elapsed().as_secs();
    match result {
        Ok(out) => {
            let ok = out.success();
            let text = format!("{}{}", out.stdout, out.stderr);
            let n = text.chars().count();
            let tail: String = text.chars().skip(n.saturating_sub(SETUP_TAIL)).collect();
            SetupOutcome {
                command: command.into(),
                ok,
                seconds,
                tail: if ok { String::new() } else { tail },
            }
        }
        Err(e) => SetupOutcome {
            command: command.into(),
            ok: false,
            seconds,
            tail: e,
        },
    }
}

/// Bytes under `dir`, counting at most `MAX_SIZE_FILES` files; symlinks are not followed.
fn dir_size(dir: &Path) -> (u64, bool) {
    let (mut total, mut files, mut stack) = (0u64, 0usize, vec![dir.to_path_buf()]);
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(m) = e.metadata() {
                total += m.len();
                files += 1;
                if files >= MAX_SIZE_FILES {
                    return (total, true);
                }
            }
        }
    }
    (total, false)
}

/// Reads a worktree's status, measuring its folder size when asked (and caching it).
/// Called by `status_with_size` callers and tests that want an up-to-date measurement.
#[cfg(test)]
pub fn status(store: &WorktreeStore, path: &str) -> Result<WorktreeStatus, String> {
    status_with_size(store, path, true)
}

/// Reads a worktree's status; when `include_size` is false it skips walking the disk and returns
/// any previously cached size (or `None`). Called by the `chat_worktree_status` command and `status`.
pub fn status_with_size(
    store: &WorktreeStore,
    path: &str,
    include_size: bool,
) -> Result<WorktreeStatus, String> {
    let w = store
        .get(path)
        .ok_or("This isn't a worktree the hub made.")?;
    let dir = PathBuf::from(&w.path);
    let exists = !w.removed && dir.is_dir();
    if !exists {
        return Ok(WorktreeStatus {
            worktree: w,
            exists,
            base_exists: true,
            ahead: 0,
            unpushed: 0,
            dirty_count: 0,
            size_mb: None,
            size_partial: false,
        });
    }
    let base_exists = branch_exists(&dir, &w.base);
    let ahead = ahead_of(&dir, &w.branch, &w.base);
    let upstream = git(
        &dir,
        &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| o.stdout.trim().to_string());
    let unpushed = match upstream {
        Some(u) => count(&dir, &["HEAD", "--not", &u]),
        None => ahead,
    };
    let dirty_count = dirty_status(&dir).map(|d| d.len() as u32).unwrap_or(0);
    let key = same_path_key(&w.path);
    let cached = store
        .size_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .copied();
    let (size_mb, size_partial) = if include_size {
        if let Some((at, bytes, partial)) = cached
            && at.elapsed() < SIZE_CACHE_TTL
        {
            (Some(bytes / (1024 * 1024)), partial)
        } else {
            let (bytes, partial) = dir_size(&dir);
            store
                .size_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key, (Instant::now(), bytes, partial));
            (Some(bytes / (1024 * 1024)), partial)
        }
    } else if let Some((_, bytes, partial)) = cached {
        (Some(bytes / (1024 * 1024)), partial)
    } else {
        (None, false)
    };
    Ok(WorktreeStatus {
        worktree: w,
        exists,
        base_exists,
        ahead,
        unpushed,
        dirty_count,
        size_mb,
        size_partial,
    })
}

/// `owner/repo` of the `origin` remote when it is on github.com.
fn origin_repo(dir: &Path) -> Option<String> {
    let url = git(dir, &["remote", "get-url", "origin"], READ_WAIT)
        .ok()
        .filter(|o| o.success())?
        .stdout
        .trim()
        .to_string();
    parse_github_repo(&url)
}

pub fn parse_github_repo(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://github.com/")
        .or_else(|| url.strip_prefix("http://github.com/"))
        .or_else(|| url.strip_prefix("git@github.com:"))
        .or_else(|| url.strip_prefix("ssh://git@github.com/"))?;
    let rest = rest.trim_end_matches('/').trim_end_matches(".git");
    let mut parts = rest.split('/');
    let (owner, repo) = (parts.next()?, parts.next()?);
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('-')
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c))
    };
    (ok(owner) && ok(repo) && parts.next().is_none()).then(|| format!("{owner}/{repo}"))
}

/// The number in the first `/pull/<n>` of `text`.
pub fn pr_number(text: &str) -> Option<u64> {
    text.split("/pull/").nth(1).and_then(|s| {
        s.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .ok()
    })
}

/// The GitHub account the owner set for a repository folder (T-091), looked up by the caller.
pub type AccountFor<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Runs `gh` in `dir`, windowless and with a timeout. With an `account` (the owner's choice for
/// this repo in Settings, T-091) its token goes into this child's `GH_TOKEN`, read now and never
/// kept; without one, an inherited `GH_TOKEN` is dropped so `gh` uses its own login, as the job
/// PR flow does.
fn gh(dir: &Path, account: Option<&str>, args: &[&str]) -> Result<GitOutput, String> {
    let mut cmd = Command::new("gh");
    match account {
        Some(a) => {
            cmd.env("GH_TOKEN", crate::github::GhCli::token(a)?);
        }
        None => {
            cmd.env_remove("GH_TOKEN").env_remove("GITHUB_TOKEN");
        }
    }
    cmd.args(args)
        .current_dir(dir)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    run_command_with_timeout(cmd, "gh", NET_WAIT).map_err(|e| {
        if e.contains("failed to start") {
            "Creating a PR needs the GitHub CLI (gh). Install it and sign in with `gh auth login`."
                .into()
        } else {
            e
        }
    })
}

/// Pushes the worktree's branch and opens a PR into its start branch on `origin`'s GitHub repo,
/// or pushes new commits to the PR it already has. Returns the PR number.
pub fn create_pr(
    store: &WorktreeStore,
    path: &str,
    account_for: AccountFor<'_>,
) -> Result<PrResult, String> {
    // No write lock: it only pushes this worktree's own branch, and the network can be slow.
    let w = store.record(path)?;
    let dir = PathBuf::from(&w.path);
    if w.branch == w.base
        || w.branch.starts_with(JOB_PREFIX)
        || base_of(&dir).as_deref() == Some(w.branch.as_str())
    {
        return Err(format!(
            "Refused: {} isn't a branch to open a pull request from.",
            w.branch
        ));
    }
    let repo = origin_repo(&dir)
        .ok_or("This repo's origin isn't on GitHub, so the hub can't open a PR for it.")?;
    let refspec = format!("{}:{}", heads(&w.branch), heads(&w.branch));
    ok_or_err(
        git(&dir, &["push", "-u", "origin", &refspec], NET_WAIT)?,
        "Couldn't push the branch",
    )?;
    if let Some(n) = w.pr {
        return Ok(PrResult {
            number: n,
            created: false,
        });
    }
    let account = account_for(&w.repo);
    let out = gh(
        &dir,
        account.as_deref(),
        &[
            "pr", "create", "--repo", &repo, "--base", &w.base, "--head", &w.branch, "--fill",
        ],
    )?;
    let text = format!("{}\n{}", out.stdout, out.stderr);
    // "already exists: <url>" is a PR the hub didn't record yet: adopt it.
    let n = pr_number(&text).filter(|_| out.success() || text.contains("already exists"));
    let n = match n {
        Some(n) => n,
        None if out.success() => {
            return Err("The PR was created, but its number couldn't be read.".into());
        }
        None => {
            return Err(format!(
                "Couldn't create the PR: {}",
                out.combined_error().trim()
            ));
        }
    };
    store.update(path, |r| {
        r.pr = Some(n);
        r.pr_branch = Some(w.branch.clone());
    })?;
    Ok(PrResult {
        number: n,
        created: out.success(),
    })
}

/// `(branch, folder)` for every branch checked out in some worktree of the repo.
fn checked_out(dir: &Path) -> Vec<(String, String)> {
    let Some(list) = git(dir, &["worktree", "list", "--porcelain"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
    else {
        return Vec::new();
    };
    list.stdout
        .split("\n\n")
        .filter_map(|block| {
            let mut path = None;
            let mut branch = None;
            for line in block.lines() {
                if let Some(p) = line.strip_prefix("worktree ") {
                    path = Some(p.trim().replace('/', "\\"));
                } else if let Some(b) = line.strip_prefix("branch refs/heads/") {
                    branch = Some(b.trim().to_string());
                }
            }
            Some((branch?, path?))
        })
        .collect()
}

/// Local branches the worktree's branch can be merged into, with where the merge would run.
/// Uses full `refs/heads/...` names so a tag sharing a branch name never turns it into `heads/<name>`.
pub fn merge_targets(store: &WorktreeStore, path: &str) -> Result<Vec<MergeTarget>, String> {
    let w = store.record(path)?;
    let dir = PathBuf::from(&w.path);
    let refs = ok_or_err(
        git(
            &dir,
            &[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname)",
                "refs/heads",
            ],
            READ_WAIT,
        )?,
        "Couldn't list branches",
    )?;
    let holders = checked_out(&dir);
    let jobs_root = same_path_key(
        &store
            .default_root
            .parent()
            .unwrap_or(&store.default_root)
            .to_string_lossy(),
    );
    Ok(refs
        .stdout
        .lines()
        .filter_map(|l| l.trim().strip_prefix("refs/heads/"))
        .filter(|b| !b.is_empty() && *b != w.branch)
        .take(60)
        .map(|b| {
            let folder = holders
                .iter()
                .find(|(hb, _)| hb == b)
                .map(|(_, p)| p.clone());
            let blocked = if b.starts_with(JOB_PREFIX) {
                Some("used by a build job".to_string())
            } else {
                match &folder {
                    Some(f) => {
                        let k = same_path_key(f);
                        if store.inside_root(f) {
                            Some("used by another chat's worktree".to_string())
                        } else if k.starts_with(&format!("{jobs_root}/")) {
                            Some("used by a build job".to_string())
                        } else if dirty_status(Path::new(f))
                            .map(|d| !d.is_empty())
                            .unwrap_or(true)
                        {
                            Some("that folder has uncommitted changes".to_string())
                        } else {
                            unfinished_operation(Path::new(f))
                                .map(|op| format!("that folder has an unfinished {op}"))
                        }
                    }
                    None => None,
                }
            };
            MergeTarget {
                branch: b.to_string(),
                folder,
                blocked,
            }
        })
        .collect())
}

/// `Some(true)` when merging `branch` into `target` would conflict, `Some(false)` when it
/// wouldn't, `None` when git can't tell (too old for `merge-tree --write-tree`).
fn would_conflict(dir: &Path, target: &str, branch: &str) -> Option<bool> {
    let out = git(
        dir,
        &[
            "merge-tree",
            "--write-tree",
            "--quiet",
            &heads(target),
            &heads(branch),
        ],
        WRITE_WAIT,
    )
    .ok()?;
    match out.code {
        Some(0) => Some(false),
        Some(1) => Some(true),
        _ => None,
    }
}

fn head(dir: &Path) -> Option<String> {
    git(
        dir,
        &["rev-parse", "--verify", "--quiet", "HEAD"],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| o.stdout.trim().to_string())
}

/// Full ref name that `HEAD` points at (e.g. `refs/heads/main`), or `None` when detached.
/// Called by `merge_to` to confirm a merge runs on the target branch itself, never a detached HEAD.
fn symbolic_ref_head(dir: &Path) -> Option<String> {
    git(dir, &["symbolic-ref", "--quiet", "HEAD"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .map(|o| o.stdout.trim().to_string())
}

/// Puts `dir` back the way it was after a merge that failed or was killed. `merge --abort` runs
/// whenever `MERGE_HEAD` exists; `reset --merge` runs only when `allow_reset` is true (a timeout
/// or kill, or our own temporary worktree), so a normal refusal in an owner's folder never
/// discards staged changes. Returns a warning naming the folder when undoing fails.
fn undo_failed_merge(dir: &Path, before: Option<&str>, allow_reset: bool) -> Option<String> {
    let now = head(dir);
    if now.as_deref() != before {
        return Some(format!(
            " Git may have finished the merge anyway: check the latest commit in {}.",
            dir.display()
        ));
    }
    let dirty = |d: &Path| dirty_status(d).map(|f| !f.is_empty()).unwrap_or(true);
    if unfinished_operation(dir) == Some("merge") {
        let _ = git(dir, &["merge", "--abort"], WRITE_WAIT);
    } else if allow_reset && dirty(dir) {
        let _ = git(dir, &["reset", "--merge"], WRITE_WAIT);
    } else {
        return None;
    }
    (unfinished_operation(dir).is_some() || dirty(dir)).then(|| {
        format!(
            " The merge stopped half way in {} and couldn't be undone: run `git merge --abort` there, or check its changes.",
            dir.display()
        )
    })
}

/// Removes a temporary merge worktree and returns a warning suffix if cleanup failed.
fn cleanup_temp_worktree(dir: &Path, tmp: &str) -> Option<String> {
    let removed = git(dir, &["worktree", "remove", tmp], WRITE_WAIT)
        .map(|o| o.success())
        .unwrap_or(false);
    (!removed).then(|| {
        format!(
            " The temporary worktree {tmp} couldn't be removed; delete it after closing anything using it."
        )
    })
}

/// Merges the worktree's branch into `target` (a merge commit, nothing pushed). Runs in the
/// folder where `target` is checked out, or in a temporary worktree attached explicitly to
/// `refs/heads/<target>` and removed afterwards. Verifies `HEAD` and that `target` advanced.
pub fn merge_to(store: &WorktreeStore, path: &str, target: &str) -> Result<String, String> {
    let _guard = write_lock();
    let w = store.record(path)?;
    let dir = PathBuf::from(&w.path);
    check_name(&dir, target)?;
    let t = merge_targets(store, path)?
        .into_iter()
        .find(|t| t.branch == target)
        .ok_or("That branch isn't one this worktree can merge into.")?;
    if let Some(why) = t.blocked {
        return Err(format!("Not merged: {why}."));
    }
    if dirty_status(&dir).map(|d| !d.is_empty()).unwrap_or(true) {
        return Err(
            "Not merged: the worktree has uncommitted changes. Ask the agent to commit them first."
                .into(),
        );
    }
    // Checked in git's object store first, so a conflicting merge never touches a folder.
    if would_conflict(&dir, target, &w.branch) == Some(true) {
        return Err(format!(
            "Not merged: it would conflict with {target}. Merge {} yourself to resolve it.",
            w.branch
        ));
    }
    let (merge_dir, temp) = match &t.folder {
        Some(f) => (PathBuf::from(f), None),
        None => {
            let tmp = store.root().join(format!("_merge-{}", now_ms()));
            let tmp_s = tmp.to_string_lossy().to_string();
            // Detach at the unambiguous ref first, then `git switch --no-guess` (which only attaches
            // local branches, never tags or remote DWIM branches) so a tag can't detach the merge.
            let added = git(
                &dir,
                &["worktree", "add", "--detach", &tmp_s, &heads(target)],
                WRITE_WAIT,
            )
            .and_then(|o| ok_or_err(o, "Couldn't prepare the merge"))
            .and_then(|_| {
                git(&tmp, &["switch", "--no-guess", target], WRITE_WAIT)
                    .and_then(|o| ok_or_err(o, "Couldn't prepare the merge"))
            });
            if let Err(e) = added {
                let warn = if tmp.exists() {
                    cleanup_temp_worktree(&dir, &tmp_s).unwrap_or_default()
                } else {
                    String::new()
                };
                return Err(format!("{e}{warn}"));
            }
            (tmp, Some(tmp_s))
        }
    };
    let target_ref = heads(target);
    if symbolic_ref_head(&merge_dir).as_deref() != Some(target_ref.as_str()) {
        let msg = if temp.is_some() {
            format!("Not merged: couldn't check out {target} in the temporary worktree.")
        } else {
            format!(
                "Not merged: {target} isn't checked out in {} any more.",
                merge_dir.display()
            )
        };
        let warn = temp
            .as_deref()
            .and_then(|tmp| cleanup_temp_worktree(&dir, tmp))
            .unwrap_or_default();
        return Err(format!("{msg}{warn}"));
    }
    let before = head(&merge_dir);
    let target_before = tip(&dir, target);
    let was_ancestor = is_ancestor(&dir, &w.branch, target);
    let merged = git(
        &merge_dir,
        &[
            "merge",
            "--no-ff",
            "-m",
            &format!("Merge branch '{}' into {target}", w.branch),
            &heads(&w.branch),
        ],
        WRITE_WAIT,
    );
    let mut result = match merged {
        Ok(o) if o.success() => {
            if is_ancestor(&dir, &w.branch, target)
                && (was_ancestor || tip(&dir, target).is_some_and(|now| Some(now) != target_before))
            {
                Ok(())
            } else {
                Err(format!(
                    "Not merged: git reported success, but {target} didn't change."
                ))
            }
        }
        Ok(o) => {
            let warn = undo_failed_merge(&merge_dir, before.as_deref(), temp.is_some())
                .unwrap_or_default();
            let detail = format!("{}{}", o.stdout, o.stderr);
            Err(if detail.contains("CONFLICT") {
                format!(
                    "Not merged: it would conflict with {target}. Merge {} yourself to resolve it.{warn}",
                    w.branch
                )
            } else {
                format!("Not merged: {}{warn}", o.combined_error().trim())
            })
        }
        // Only reset when git actually ran and may have been killed mid-flight (or in our temp worktree).
        Err(e) => {
            let allow_reset =
                temp.is_some() || e.contains("timed out") || e.contains("failed to wait");
            Err(format!(
                "Not merged: {e}.{}",
                undo_failed_merge(&merge_dir, before.as_deref(), allow_reset).unwrap_or_default()
            ))
        }
    };
    if let Some(tmp) = temp
        && let Some(warn) = cleanup_temp_worktree(&dir, &tmp)
    {
        result = match result {
            Ok(()) => {
                return Ok(format!(
                    "Merged {} into {target}. Nothing was pushed.{warn}",
                    w.branch
                ));
            }
            Err(e) => Err(format!("{e}{warn}")),
        };
    }
    result?;
    Ok(match t.folder {
        Some(f) => format!(
            "Merged {} into {target} in {f}. Nothing was pushed.",
            w.branch
        ),
        None => format!(
            "Merged {} into {target} (in a temporary worktree, now removed). Nothing was pushed.",
            w.branch
        ),
    })
}

/// Whether removing would delete the branch, and why. Deleting needs proof the work is safe:
/// every commit is in the start branch, or GitHub says the PR is merged and its head is the
/// branch's exact tip (squash and rebase merges, which git can't see).
pub fn branch_fate(
    store: &WorktreeStore,
    path: &str,
    account_for: AccountFor<'_>,
) -> Result<BranchFate, String> {
    let w = store.record(path)?;
    let dir = repo_dir(&w.repo).unwrap_or_else(|_| PathBuf::from(&w.path));
    let repo = origin_repo(&dir);
    let account = account_for(&w.repo);
    Ok(fate_of(&dir, &w, |n| {
        pr_merged_head(&dir, repo.as_deref(), account.as_deref(), n)
    }))
}

/// The PR's head commit when GitHub says it's merged (on `origin`'s repo).
fn pr_merged_head(dir: &Path, repo: Option<&str>, account: Option<&str>, n: u64) -> Option<String> {
    let repo = repo?;
    let out = gh(
        dir,
        account,
        &[
            "pr",
            "view",
            &n.to_string(),
            "--repo",
            repo,
            "--json",
            "state,headRefOid",
        ],
    )
    .ok()?;
    let v: serde_json::Value = serde_json::from_str(&out.stdout).ok()?;
    if v["state"] == "MERGED" {
        v["headRefOid"].as_str().map(str::to_string)
    } else {
        None
    }
}

/// The decision plus the tip it was made on, so the delete can be refused if the branch moved.
fn fate_of(
    dir: &Path,
    w: &ChatWorktree,
    merged_head: impl Fn(u64) -> Option<String>,
) -> BranchFate {
    fate_and_tip(dir, w, merged_head).0
}

fn fate_and_tip(
    dir: &Path,
    w: &ChatWorktree,
    merged_head: impl Fn(u64) -> Option<String>,
) -> (BranchFate, Option<String>) {
    let keep = |reason: &str| {
        let fate = BranchFate {
            delete: false,
            reason: reason.to_string(),
        };
        (fate, None)
    };
    let Some(tip) = tip(dir, &w.branch) else {
        return keep(&format!("{} couldn't be read", w.branch));
    };
    // Only a branch the hub made is ever deleted. After a switch the worktree may be on the
    // owner's own branch, even `main`; a rename is the same branch, and git's log of it says so.
    if w.existing_branch {
        return keep("it existed before this chat used it");
    }
    if let Some(made) = &w.made_branch
        && !was_renamed(dir, made, &w.branch)
    {
        return keep("Central didn't make it");
    }
    // In its start branch, or in the default one: the start branch may be gone by now. Never in
    // itself, which is what `base` is for a branch made where there was no other.
    let holder = [Some(w.base.clone()), base_of(dir)]
        .into_iter()
        .flatten()
        .find(|b| *b != w.branch && is_ancestor(dir, &w.branch, b));
    if let Some(holder) = holder {
        return (
            BranchFate {
                delete: true,
                reason: format!("all its commits are in {holder}"),
            },
            Some(tip),
        );
    }
    if let Some(n) = w.pr {
        let fate = match merged_head(n) {
            Some(head) if head == tip => BranchFate {
                delete: true,
                reason: format!(
                    "PR #{n} is merged on GitHub and has exactly this branch's last commit"
                ),
            },
            Some(_) => BranchFate {
                delete: false,
                reason: format!("it has commits made after PR #{n} was merged"),
            },
            None => BranchFate {
                delete: false,
                reason: format!("PR #{n} isn't merged yet, or GitHub couldn't be reached"),
            },
        };
        return (fate, Some(tip));
    }
    if !branch_exists(dir, &w.base) {
        return (
            BranchFate {
                delete: false,
                reason: format!("its start branch {} no longer exists", w.base),
            },
            Some(tip),
        );
    }
    let n = ahead_of(dir, &w.branch, &w.base);
    (
        BranchFate {
            delete: false,
            reason: format!(
                "{n} commit{} not in {}",
                if n == 1 { " is" } else { "s are" },
                w.base
            ),
        },
        Some(tip),
    )
}

/// Whether git's log of `to` says it is `from` under a new name (`git branch -m`).
fn was_renamed(dir: &Path, from: &str, to: &str) -> bool {
    let want = format!("Branch: renamed {} to {}", heads(from), heads(to));
    git(
        dir,
        &["reflog", "show", "--format=%gs", &heads(to), "--"],
        READ_WAIT,
    )
    .is_ok_and(|o| o.success() && o.stdout.lines().any(|l| l.trim() == want))
}

/// Deletes the branch the hub made for a worktree that has moved to another one since, when
/// nothing is on it that its start branch lacks. Left alone, each chat whose agent made its own
/// branch would leave an empty `hub/` one behind. Called by `remove`.
fn drop_unused_made_branch(repo: &Path, w: &ChatWorktree) {
    let Some(made) = w.made_branch.as_ref().filter(|_| !w.existing_branch) else {
        return;
    };
    if made == &w.base
        || !is_ancestor(repo, made, &w.base)
        || checked_out(repo).iter().any(|(b, _)| b == made)
    {
        return;
    }
    if let Some(tip) = tip(repo, made) {
        let _ = git(repo, &["update-ref", "-d", &heads(made), &tip], READ_WAIT);
    }
}

/// True when git still lists `path` as a worktree of the repo.
fn still_registered(repo: &Path, path: &str) -> bool {
    let key = same_path_key(path);
    git(repo, &["worktree", "list", "--porcelain"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .map(|o| {
            o.stdout.lines().any(|l| {
                l.strip_prefix("worktree ")
                    .is_some_and(|p| same_path_key(p.trim()) == key)
            })
        })
        .unwrap_or(true)
}

/// Removes the worktree folder (never forced) and deletes the branch only when `branch_fate`
/// proves its work is safe. The record stays, marked removed, so the chat goes read-only.
pub fn remove(
    store: &WorktreeStore,
    path: &str,
    account_for: AccountFor<'_>,
) -> Result<BranchFate, String> {
    let w = store.record(path)?;
    let repo = repo_dir(&w.repo)
        .map_err(|_| "The repo folder this worktree belongs to is gone.".to_string())?;
    // GitHub is asked before taking the write lock (it can take up to two minutes).
    let gh_repo = origin_repo(&repo);
    let account = account_for(&w.repo);
    let merged_head =
        w.pr.and_then(|n| pr_merged_head(&repo, gh_repo.as_deref(), account.as_deref(), n));
    let _guard = write_lock();
    let w = store.record(path)?;
    if let Ok(dirty) = dirty_status(Path::new(&w.path))
        && !dirty.is_empty()
    {
        return Err(format!(
            "Not removed: the worktree has {} uncommitted change{} ({}). The hub never deletes uncommitted tracked or untracked work (only git-ignored files are removed with the folder): ask the agent to commit it, or open the folder and deal with it.",
            dirty.len(),
            if dirty.len() == 1 { "" } else { "s" },
            dirty.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    let removed = git(&repo, &["worktree", "remove", &w.path], WRITE_WAIT);
    let mut leftover = None;
    match removed {
        Ok(o) if o.success() => {}
        result => {
            // On Windows git can drop its record and then fail to delete a folder that some
            // program has open. The worktree is gone for git either way: say what's left.
            if still_registered(&repo, &w.path) {
                let detail = match result {
                    Ok(o) => o.combined_error().trim().to_string(),
                    Err(e) => e,
                };
                return Err(format!(
                    "Not removed (the hub never forces it; commit or move the changes first): {detail}"
                ));
            }
            leftover = Some(format!(
                " Some files were in use and stay in {}; delete that folder after closing the programs using it.",
                w.path
            ));
        }
    }
    let (fate, tip) = fate_and_tip(&repo, &w, |_| merged_head.clone());
    let mut deleted = false;
    if fate.delete
        && let Some(tip) = tip
    {
        // Safe by the proof above. `update-ref -d <ref> <old>` deletes only if the branch still
        // points at the commit that was checked (git's own `branch -d` only compares with HEAD).
        deleted = git(
            &repo,
            &["update-ref", "-d", &heads(&w.branch), &tip],
            READ_WAIT,
        )
        .map(|o| o.success())
        .unwrap_or(false);
    }
    drop_unused_made_branch(&repo, &w);
    // Deleted earlier, by the chat's agent say.
    let gone = !deleted && !branch_exists(&repo, &w.branch);
    let note = if gone {
        format!("There is no branch {} any more.", w.branch)
    } else if deleted {
        format!("Branch {} was deleted because {}.", w.branch, fate.reason)
    } else if fate.delete {
        format!("Branch {} is kept: deleting it failed.", w.branch)
    } else {
        format!("Branch {} is kept because {}.", w.branch, fate.reason)
    } + leftover.as_deref().unwrap_or("");
    store.update(path, |r| {
        r.removed = true;
        // The branch it was on last, now that the folder can't say any more.
        r.branch = w.branch.clone();
        r.branch_deleted = deleted || gone;
        r.note = Some(note.clone());
    })?;
    store
        .size_cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&same_path_key(&w.path));
    Ok(BranchFate {
        delete: deleted,
        reason: note,
    })
}

pub fn settings_of(store: &WorktreeStore, folder: &str) -> WorktreeSettings {
    let include = repo_dir(folder)
        .ok()
        .and_then(|d| git(&d, &["rev-parse", "--show-toplevel"], READ_WAIT).ok())
        .filter(|o| o.success())
        .map(|o| PathBuf::from(o.stdout.trim()).join(".worktreeinclude"))
        .and_then(|f| std::fs::read_to_string(f).ok())
        .map(|t| {
            t.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(str::to_string)
                .collect()
        });
    WorktreeSettings {
        setup_command: store.setup_command(folder),
        include,
        location: store.root().to_string_lossy().to_string(),
    }
}

/// Where new worktrees are made (Settings, General).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeFolder {
    pub path: String,
    pub default_path: String,
    pub is_default: bool,
    /// Worktrees still on disk (not removed), wherever they live.
    pub in_use: usize,
}

fn folder_of(store: &WorktreeStore) -> WorktreeFolder {
    let path = store.root();
    WorktreeFolder {
        is_default: same_path_key(&path.to_string_lossy())
            == same_path_key(&store.default_root.to_string_lossy()),
        path: path.to_string_lossy().to_string(),
        default_path: store.default_root.to_string_lossy().to_string(),
        in_use: store.lock().worktrees.iter().filter(|w| !w.removed).count(),
    }
}

/// The real path of an existing folder, without Windows' `\\?\` prefix. Git reports worktrees by
/// their real path, so a folder reached through a junction, a symlink or a `subst` drive must be
/// stored as what it really is, or the hub would not recognise its own worktrees.
fn real_path(path: &Path) -> Result<PathBuf, String> {
    let canon = std::fs::canonicalize(path)
        .map_err(|e| format!("Couldn't use that folder: {e}."))?
        .to_string_lossy()
        .to_string();
    let plain = if let Some(rest) = canon.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = canon.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        canon
    };
    Ok(PathBuf::from(plain))
}

/// `real_path` for a folder that may not exist yet: the nearest existing parent is resolved and the
/// rest joined on, so a data folder reached through a Windows short name (`RUNNER~1`) is stored
/// the way git writes it. Unchanged when nothing on the way can be resolved.
fn real_path_lenient(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut cur = path;
    loop {
        if let Ok(real) = real_path(cur) {
            return rest.iter().rev().fold(real, |acc, part| acc.join(part));
        }
        match (cur.parent(), cur.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name.to_os_string());
                cur = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// Refuses a folder that is, or might be, inside a git repository: a worktree nested there would
/// be swept away by `git clean`. Only git saying "not a git repository" lets it through; any other
/// failure (git missing, a timeout, "dubious ownership") is a refusal too.
fn refuse_inside_repo(dir: &Path) -> Result<(), String> {
    match git(dir, &["rev-parse", "--git-dir"], READ_WAIT) {
        Ok(o) if o.success() => {
            Err("That folder is inside a git repository. Pick a folder outside any repo.".into())
        }
        Ok(o) if o.stderr.to_lowercase().contains("not a git repository") => Ok(()),
        _ => Err(
            "Couldn't tell whether that folder is inside a git repository. Pick another folder."
                .into(),
        ),
    }
}

/// Points new worktrees at `choice` (`None` or empty goes back to the default). Nothing is moved
/// or deleted: worktrees already made stay where they are and stay managed there. The folder must
/// be absolute, not inside a git repository (a worktree there would nest in someone's repo), and
/// empty unless the hub has used it before. A refused choice creates nothing.
fn set_folder(store: &WorktreeStore, choice: Option<&str>) -> Result<WorktreeFolder, String> {
    let _guard = write_lock();
    let choice = choice.map(str::trim).filter(|c| !c.is_empty());
    let target = match choice {
        None => None,
        Some(c) => {
            let path = PathBuf::from(c);
            if !path.is_absolute() {
                return Err("Pick a full folder path, such as D:\\Projects\\_worktrees.".into());
            }
            // Check where it would be made before making anything.
            let existing = path
                .ancestors()
                .find(|a| a.is_dir())
                .ok_or("That folder's drive isn't available.")?;
            refuse_inside_repo(&real_path(existing)?)?;
            std::fs::create_dir_all(&path)
                .map_err(|e| format!("Couldn't use that folder: {e}."))?;
            let real = real_path(&path)?;
            let known = store.all_roots().iter().any(|r| {
                same_path_key(&r.to_string_lossy()) == same_path_key(&real.to_string_lossy())
            });
            let empty = std::fs::read_dir(&real)
                .map(|mut d| d.next().is_none())
                .unwrap_or(false);
            if !known && !empty {
                return Err(
                    "That folder isn't empty. Pick an empty folder or make a new one.".into(),
                );
            }
            Some(real.to_string_lossy().to_string())
        }
    };
    let mut data = store.lock();
    let current = data
        .custom_root
        .clone()
        .unwrap_or_else(|| store.default_root.to_string_lossy().to_string());
    let current_key = same_path_key(&current);
    // Remember a folder only if a worktree was made in it; an unused one is not trusted later.
    let used = data
        .worktrees
        .iter()
        .any(|w| same_path_key(&w.path).starts_with(&format!("{current_key}/")));
    let old_custom = data.custom_root.clone();
    let old_past = data.past_roots.clone();
    if used
        && !data
            .past_roots
            .iter()
            .any(|r| same_path_key(r) == current_key)
    {
        data.past_roots.push(current);
    }
    data.custom_root = target;
    // A failed save leaves memory as it was, matching the file.
    if let Err(e) = store.save(&data) {
        data.custom_root = old_custom;
        data.past_roots = old_past;
        return Err(e);
    }
    drop(data);
    Ok(folder_of(store))
}

// ---- Tauri commands ----

use super::ChatsState;
use tauri::State;

#[tauri::command]
pub fn list_chat_worktrees(chats: State<'_, ChatsState>) -> Vec<ChatWorktree> {
    chats.worktrees.all()
}

#[tauri::command]
pub fn create_chat_worktree(
    chats: State<'_, ChatsState>,
    folder: String,
    base: String,
    title: String,
) -> Result<CreateResult, String> {
    create(&chats.worktrees, &folder, &base, &title)
}

#[tauri::command]
pub fn chat_worktree_status(
    chats: State<'_, ChatsState>,
    path: String,
    include_size: Option<bool>,
) -> Result<WorktreeStatus, String> {
    status_with_size(&chats.worktrees, &path, include_size.unwrap_or(true))
}

#[tauri::command]
pub fn chat_worktree_create_pr(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<PrResult, String> {
    create_pr(&chats.worktrees, &path, &|repo| github_account(&app, repo))
}

/// The GitHub account set for `repo` in Settings (T-091), if any.
pub(crate) fn github_account(app: &tauri::AppHandle, repo: &str) -> Option<String> {
    use tauri::Manager;
    app.state::<crate::store::StoreState>()
        .get_settings()
        .github_accounts
        .get(&crate::github::repo_key(repo))
        .cloned()
}

#[tauri::command]
pub fn chat_worktree_merge_targets(
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<Vec<MergeTarget>, String> {
    merge_targets(&chats.worktrees, &path)
}

#[tauri::command]
pub fn chat_worktree_merge(
    chats: State<'_, ChatsState>,
    path: String,
    target: String,
) -> Result<String, String> {
    merge_to(&chats.worktrees, &path, &target)
}

#[tauri::command]
pub fn chat_worktree_branch_fate(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<BranchFate, String> {
    branch_fate(&chats.worktrees, &path, &|repo| github_account(&app, repo))
}

/// The folder a new chat starts in to work on the existing branch `branch` of `folder` (T-228).
#[tauri::command]
pub fn open_chat_branch(
    chats: State<'_, ChatsState>,
    folder: String,
    branch: String,
) -> Result<BranchFolder, String> {
    folder_for_branch(&chats.worktrees, &chats.worktrees.home_of(&folder), &branch)
}

/// Chats can share a worktree since T-228, so another one may be replying in it.
#[tauri::command]
pub fn remove_chat_worktree(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, super::runs::ChatRuns>,
    path: String,
) -> Result<BranchFate, String> {
    if let Some(title) = super::moves::replying_in(&chats, &runs, &path, None) {
        return Err(format!(
            "Not removed: \"{title}\" is working in this folder. Wait for its reply and background work to finish."
        ));
    }
    let fate = remove(&chats.worktrees, &path, &|repo| github_account(&app, repo))?;
    super::moves::send_home(&app, &path);
    Ok(fate)
}

#[tauri::command]
pub fn chat_worktree_settings(chats: State<'_, ChatsState>, folder: String) -> WorktreeSettings {
    settings_of(&chats.worktrees, &folder)
}

#[tauri::command]
pub fn set_chat_worktree_setup(
    chats: State<'_, ChatsState>,
    folder: String,
    command: String,
) -> Result<(), String> {
    chats.worktrees.set_setup_command(&folder, &command)
}

#[tauri::command]
pub fn chat_worktree_folder(chats: State<'_, ChatsState>) -> WorktreeFolder {
    folder_of(&chats.worktrees)
}

#[tauri::command]
pub fn set_chat_worktree_folder(
    chats: State<'_, ChatsState>,
    path: Option<String>,
) -> Result<WorktreeFolder, String> {
    set_folder(&chats.worktrees, path.as_deref())
}

/// Copies a subagent writer's work (T-130) from its worktree into the chat's folder, as
/// uncommitted changes the owner reviews there. Called by `subagents::merge_into_chat` on the
/// owner's "Merge into chat" only. The writer's changes are first committed on the worktree's own
/// `hub/` branch, which keeps a copy; the diff from `start` (the worktree's first commit) is
/// checked with `git apply --check` and only then applied at the top of the chat's repo, so a
/// patch that doesn't fit changes nothing. Nothing is forced and no branch of the owner's moves.
pub fn apply_to_folder(
    store: &WorktreeStore,
    path: &str,
    folder: &str,
    start: &str,
) -> Result<String, String> {
    if start.len() != 40 || !start.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("This writer's start point isn't known.".into());
    }
    let _guard = write_lock();
    let w = store.record(path)?;
    if w.removed {
        return Err("This writer's worktree was already removed.".into());
    }
    let wt = PathBuf::from(&w.path);
    let dir = repo_dir(folder)?;
    let top = ok_or_err(
        git(&dir, &["rev-parse", "--show-toplevel"], READ_WAIT)?,
        "Couldn't find the chat's repo",
    )?
    .stdout
    .trim()
    .to_string();
    ok_or_err(
        git(&wt, &["add", "-A"], WRITE_WAIT)?,
        "Couldn't stage the writer's changes",
    )?;
    let staged = git(&wt, &["diff", "--cached", "--quiet"], READ_WAIT)?;
    if !staged.success() {
        ok_or_err(
            git(
                &wt,
                &[
                    "-c",
                    "user.name=Central",
                    "-c",
                    "user.email=central@localhost",
                    "commit",
                    "--no-verify",
                    "-q",
                    "-m",
                    "Subagent writer's changes",
                ],
                WRITE_WAIT,
            )?,
            "Couldn't save the writer's changes on its branch",
        )?;
    }
    // Git writes the patch file itself, so its bytes never pass through a String (a file in
    // another encoding would otherwise be changed on the way). The file goes in every case.
    let patch = std::env::temp_dir().join(format!("central-subagent-{}.patch", now_ms()));
    struct Cleanup<'a>(&'a Path);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0);
        }
    }
    let _cleanup = Cleanup(&patch);
    let patch_arg = patch.to_string_lossy().to_string();
    let output = format!("--output={patch_arg}");
    ok_or_err(
        git(
            &wt,
            &["diff", "--binary", &output, start, "HEAD"],
            WRITE_WAIT,
        )?,
        "Couldn't read the writer's changes",
    )?;
    if std::fs::metadata(&patch).map(|m| m.len()).unwrap_or(0) == 0 {
        return Err("This writer didn't change anything.".into());
    }
    let top = PathBuf::from(top);
    let check = git(
        &top,
        &["apply", "--check", "--binary", &patch_arg],
        WRITE_WAIT,
    )?;
    if !check.success() {
        return Err(format!(
            "The writer's changes don't apply cleanly to the chat's folder ({}). Nothing was changed; its work stays on branch {} in {}.",
            check.combined_error().trim(),
            w.branch,
            w.path
        ));
    }
    ok_or_err(
        git(&top, &["apply", "--binary", &patch_arg], WRITE_WAIT)?,
        "Couldn't apply the writer's changes",
    )?;
    Ok(format!(
        "Applied the writer's changes to the chat's folder as uncommitted changes — combined folder needs a fresh check. Its branch {} keeps a copy.",
        w.branch
    ))
}

/// Whether a writer's merged changes (`start` to `branch`, see `apply_to_folder`) are gone from
/// `folder` again: every file it touched reads as it did at `start`. Read only, and false
/// whenever git can't tell. Called by `subagents` before it asks for a fresh check.
pub fn merge_undone(folder: &Path, start: &str, branch: &str) -> bool {
    // More files than this might not fit one Windows command line.
    const MAX_FILES: usize = 200;
    if start.len() != 40 || !start.bytes().all(|b| b.is_ascii_hexdigit()) {
        return false;
    }
    let Some(dir) = folder.to_str().and_then(|f| repo_dir(f).ok()) else {
        return false;
    };
    let read = |dir: &Path, args: &[&str]| {
        git(dir, args, READ_WAIT)
            .ok()
            .filter(|o| o.success())
            .map(|o| o.stdout)
    };
    let Some(top) = read(&dir, &["rev-parse", "--show-toplevel"]) else {
        return false;
    };
    let top = PathBuf::from(top.trim());
    let branch_ref = format!("refs/heads/{branch}");
    let changed = |filter: &str| {
        let args = [
            "diff",
            "--name-only",
            "--no-renames",
            "-z",
            filter,
            start,
            &branch_ref,
            "--",
        ];
        let out = read(&top, &args)?;
        // A name that isn't UTF-8 can't be passed back to git.
        (!out.contains('\u{FFFD}')).then(|| {
            out.split('\0')
                .filter(|f| !f.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
    };
    let (Some(files), Some(added)) = (changed("--diff-filter=ACDMT"), changed("--diff-filter=A"))
    else {
        return false;
    };
    // An added file is untracked in the folder, so the `git diff` below doesn't see it.
    if files.is_empty()
        || files.len() > MAX_FILES
        || added.iter().any(|f| top.join(f).symlink_metadata().is_ok())
    {
        return false;
    }
    let mut args = vec!["--literal-pathspecs", "diff", "--quiet", start, "--"];
    args.extend(files.iter().map(String::as_str));
    git(&top, &args, READ_WAIT).is_ok_and(|o| o.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, args: &[&str]) {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn s(p: &Path) -> String {
        p.to_string_lossy().to_string()
    }

    /// A repo with one commit on `main`, and a store whose data folder is a sibling.
    fn setup() -> (tempfile::TempDir, PathBuf, WorktreeStore) {
        let tmp = tempfile::tempdir().unwrap();
        let repo = tmp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run(&repo, &["init", "-q", "-b", "main"]);
        run(&repo, &["config", "user.email", "t@example.com"]);
        run(&repo, &["config", "user.name", "T"]);
        std::fs::write(repo.join("a.txt"), "a").unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "init"]);
        let store = WorktreeStore::load(&tmp.path().join("data"));
        (tmp, repo, store)
    }

    fn on(dir: &Path) -> String {
        live_branch(dir).unwrap_or_default()
    }

    /// T-228: each branch has its own folder, chats on the same branch share it, and the project
    /// folder's branch never moves.
    #[test]
    fn a_branch_opens_in_its_own_folder_and_the_project_folder_stays() {
        let (_tmp, repo, store) = setup();
        let home = s(&repo);
        run(&repo, &["branch", "feat/x"]);
        // A tag of the same name must not be taken for the branch.
        run(&repo, &["tag", "feat/x"]);
        let first = folder_for_branch(&store, &home, "feat/x").unwrap();
        assert!(first.created.is_some());
        assert_eq!(on(Path::new(&first.folder)), "feat/x");
        let shared = shared_git_dir(Path::new(&first.folder)).unwrap();
        assert_eq!(shared, real_path(&repo.join(".git")).unwrap());
        assert_eq!(shared_git_dir(&repo), None);
        assert_eq!(on(&repo), "main");
        let again = folder_for_branch(&store, &home, "feat/x").unwrap();
        assert!(again.created.is_none());
        assert_eq!(again.folder, first.folder);
        assert_eq!(
            folder_for_branch(&store, &home, "main").unwrap().folder,
            home
        );

        // The list shows both as free to pick, and says who is there.
        let seen = super::super::branches::for_chats(&store, &first.folder, |_| vec![]);
        let main = seen.branches.iter().find(|b| b.name == "main").unwrap();
        assert!(main.in_project && main.locked_by.is_none());
        let seen = super::super::branches::for_chats(&store, &home, |p| vec![p.to_string()]);
        let feat = seen.branches.iter().find(|b| b.name == "feat/x").unwrap();
        assert_eq!(feat.used_by, vec![first.folder.clone()]);
        assert!(feat.locked_by.is_none());

        // A folder the hub didn't make, a job's branch and a missing one are refused.
        let other = _tmp.path().join("mine");
        run(&repo, &["worktree", "add", "-q", "-b", "own", &s(&other)]);
        run(&repo, &["branch", "hub/job-1"]);
        for (branch, why) in [
            ("own", "didn't make"),
            ("hub/job-1", "build job"),
            ("no", "no branch"),
        ] {
            let err = folder_for_branch(&store, &home, branch).unwrap_err();
            assert!(err.contains(why), "{branch}: {err}");
        }
    }

    /// The branch was there before the chat, so removing the worktree never deletes it.
    #[test]
    fn a_branch_that_existed_before_is_never_deleted() {
        let (_tmp, repo, store) = setup();
        run(&repo, &["branch", "feat/x"]);
        let to = folder_for_branch(&store, &s(&repo), "feat/x").unwrap();
        // All its commits are in main, which would be reason enough for the hub's own branch.
        let fate = remove(&store, &to.folder, &|_| None).unwrap();
        assert!(!fate.delete, "{}", fate.reason);
        assert!(branch_exists(&repo, "feat/x"));
    }

    #[test]
    fn a_new_branch_takes_the_uncommitted_changes_only_when_asked() {
        let (_tmp, repo, store) = setup();
        std::fs::write(repo.join("a.txt"), "edited").unwrap();
        std::fs::write(repo.join("new.txt"), "n").unwrap();
        let left = new_branch(&store, &s(&repo), "fix/one", false).unwrap();
        assert_eq!(left.brought, 0);
        assert_eq!(dirty_status(&repo).unwrap().len(), 2);
        assert!(dirty_status(Path::new(&left.folder)).unwrap().is_empty());

        let moved = new_branch(&store, &s(&repo), "fix/two", true).unwrap();
        let wt = PathBuf::from(&moved.folder);
        assert_eq!(moved.brought, 2);
        assert!(dirty_status(&repo).unwrap().is_empty());
        assert_eq!(std::fs::read_to_string(wt.join("a.txt")).unwrap(), "edited");
        assert_eq!(std::fs::read_to_string(wt.join("new.txt")).unwrap(), "n");
        let stash = git(&repo, &["stash", "list"], READ_WAIT).unwrap().stdout;
        assert!(stash.trim().is_empty(), "{stash}");
        assert_eq!((on(&repo), on(&wt)), ("main".into(), "fix/two".into()));
        assert_eq!(store.get(&moved.folder).unwrap().base, "main");

        // From a worktree the new one still belongs to the project.
        let next = new_branch(&store, &moved.folder, "fix/three", false).unwrap();
        assert_eq!(store.home_of(&next.folder), s(&repo));
        assert_eq!(store.get(&next.folder).unwrap().base, "fix/two");
        for bad in ["fix/one", "-x", "hub/job-9", "a b"] {
            assert!(new_branch(&store, &s(&repo), bad, false).is_err(), "{bad}");
        }
    }

    /// An agent that renames its branch keeps the clean-up; one that switches to the owner's own
    /// branch must never cost the owner that branch.
    #[test]
    fn the_branch_shown_and_removed_is_the_one_git_is_on() {
        let (_tmp, repo, store) = setup();
        let renamed = create(&store, &s(&repo), "main", "one").unwrap().worktree;
        run(Path::new(&renamed.path), &["branch", "-m", "fix/one"]);
        store.update(&renamed.path, |w| w.pr = Some(7)).unwrap();
        let now = store.get(&renamed.path).unwrap();
        assert_eq!(now.branch, "fix/one");
        assert_eq!(now.made_branch.as_deref(), Some("hub/one"));
        // The PR was opened from the branch under its old name.
        assert_eq!(now.pr, None);
        assert!(remove(&store, &renamed.path, &|_| None).unwrap().delete);
        assert!(!branch_exists(&repo, "fix/one"));
        assert_eq!(store.get(&renamed.path).unwrap().branch, "fix/one");

        run(&repo, &["branch", "owners"]);
        let switched = create(&store, &s(&repo), "main", "two").unwrap().worktree;
        run(Path::new(&switched.path), &["switch", "-q", "owners"]);
        let fate = remove(&store, &switched.path, &|_| None).unwrap();
        assert!(!fate.delete, "{}", fate.reason);
        assert!(branch_exists(&repo, "owners"));
        // The empty branch the hub made for it goes.
        assert!(!branch_exists(&repo, "hub/two"));
    }

    /// T-228: an agent that removes its own branch leaves the folder it runs in behind, empty. The
    /// chat must not be stuck there, and files someone left in it are never deleted.
    #[test]
    fn a_worktree_an_agent_removed_itself_is_noticed_and_its_empty_folder_goes() {
        let (_tmp, repo, store) = setup();
        let make = |title: &str| create(&store, &s(&repo), "main", title).unwrap().worktree;
        let (empty, full, fine) = (make("one"), make("two"), make("three"));
        for w in [&empty, &full] {
            run(&repo, &["worktree", "remove", &w.path]);
            std::fs::create_dir_all(&w.path).unwrap();
        }
        run(&repo, &["branch", "-d", &empty.branch]);
        std::fs::write(Path::new(&full.path).join("left.txt"), "x").unwrap();
        // Antigravity left the files and a `.git` link to nowhere behind (found by test).
        let stale = make("four");
        let link = std::fs::read_to_string(Path::new(&stale.path).join(".git")).unwrap();
        run(&repo, &["worktree", "remove", &stale.path]);
        std::fs::create_dir_all(&stale.path).unwrap();
        std::fs::write(Path::new(&stale.path).join(".git"), link).unwrap();
        store.reconcile_waiting();

        let now = store.get(&empty.path).unwrap();
        assert!(now.removed && now.branch_deleted, "{:?}", now.note);
        assert!(!Path::new(&empty.path).exists());
        let now = store.get(&full.path).unwrap();
        assert!(now.removed && !now.branch_deleted);
        assert!(Path::new(&full.path).join("left.txt").exists());
        assert!(!store.get(&fine.path).unwrap().removed);
        let now = store.get(&stale.path).unwrap();
        assert!(now.removed && now.note.unwrap().contains("Files are left in"));
        assert!(Path::new(&stale.path).join(".git").exists());

        // The agent was still running in it then: the next refresh takes the empty folder.
        std::fs::remove_file(Path::new(&full.path).join("left.txt")).unwrap();
        store.reconcile_waiting();
        assert!(!Path::new(&full.path).exists());
    }

    /// T-228: a branch from a branch that is gone is safe to delete once `main` has its commits. One
    /// with no other branch to compare with never is: it once counted as merged into itself.
    #[test]
    fn a_branch_is_deleted_by_what_another_branch_holds_never_by_itself() {
        let (_tmp, repo, store) = setup();
        let a = new_branch(&store, &s(&repo), "test/a", false).unwrap();
        let b = new_branch(&store, &a.folder, "test/b", false).unwrap();
        let work = new_branch(&store, &a.folder, "test/work", false).unwrap();
        run(
            Path::new(&work.folder),
            &["commit", "-q", "--allow-empty", "-m", "work"],
        );
        assert!(remove(&store, &a.folder, &|_| None).unwrap().delete);
        assert!(remove(&store, &b.folder, &|_| None).unwrap().delete);
        assert!(!remove(&store, &work.folder, &|_| None).unwrap().delete);
        assert!(branch_exists(&repo, "test/work"));

        // No main or master, and the project folder on no branch.
        run(&repo, &["branch", "-m", "main", "trunk"]);
        run(&repo, &["switch", "-q", "--detach"]);
        let alone = new_branch(&store, &s(&repo), "alone", false).unwrap();
        run(
            Path::new(&alone.folder),
            &["commit", "-q", "--allow-empty", "-m", "only here"],
        );
        let fate = remove(&store, &alone.folder, &|_| None).unwrap();
        assert!(!fate.delete, "{}", fate.reason);
        assert!(branch_exists(&repo, "alone"));
    }

    /// T-228 (owner): "we don't need this branch" must not leave the chat on a bare commit.
    #[test]
    fn a_folder_whose_branch_is_gone_counts_as_abandoned_only_with_nothing_to_lose() {
        let (_tmp, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "one").unwrap().worktree;
        let dir = PathBuf::from(&w.path);
        let now = || is_abandoned(&store.get(&w.path).unwrap());
        assert!(!now());
        run(&dir, &["switch", "-q", "--detach"]);
        // Its branch is still there: it may only be looking at an older commit.
        assert!(!now());
        run(&dir, &["branch", "-D", &w.branch]);
        assert!(now());
        std::fs::write(dir.join("new.txt"), "x").unwrap();
        assert!(!now());
        run(&dir, &["add", "."]);
        run(&dir, &["commit", "-qm", "only here"]);
        assert!(!now());
        run(&dir, &["branch", "kept"]);
        assert!(now());
        let said = remove(&store, &w.path, &|_| None).unwrap().reason;
        assert!(said.contains("no branch"), "{said}");
        assert!(now() && !dir.exists() && branch_exists(&repo, "kept"));
    }

    /// T-130: a subagent writer's worktree changes land in the chat's folder as uncommitted
    /// changes (beside the owner's own), its branch keeps a commit, and a patch that doesn't fit
    /// changes nothing.
    #[test]
    fn a_writers_worktree_applies_to_a_dirty_chat_folder_and_conflicts_change_nothing() {
        let (_tmp, repo, store) = setup();
        let folder = repo.to_string_lossy().to_string();
        let made = create(&store, &folder, "main", "writer one").unwrap();
        let wt = PathBuf::from(&made.worktree.path);
        let start = run_git_with_timeout(&wt, ["rev-parse", "HEAD"], READ_WAIT)
            .unwrap()
            .stdout
            .trim()
            .to_string();
        // The owner has their own uncommitted work in the chat's folder.
        std::fs::write(repo.join("mine.txt"), "mine").unwrap();
        std::fs::write(wt.join("new.txt"), "from the writer").unwrap();
        std::fs::write(wt.join("a.txt"), "a changed").unwrap();
        let msg = apply_to_folder(&store, &made.worktree.path, &folder, &start).unwrap();
        assert!(msg.contains(&made.worktree.branch));
        assert_eq!(
            std::fs::read_to_string(repo.join("new.txt")).unwrap(),
            "from the writer"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.txt")).unwrap(),
            "a changed"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("mine.txt")).unwrap(),
            "mine"
        );
        // Nothing was committed in the chat's folder; the branch holds the writer's commit.
        let log = run_git_with_timeout(&repo, ["rev-list", "--count", "main"], READ_WAIT).unwrap();
        assert_eq!(log.stdout.trim(), "1");
        assert!(ahead_of(&repo, &made.worktree.branch, "main") == 1);

        // A second writer whose change clashes with the folder now: nothing changes.
        let made2 = create(&store, &folder, "main", "writer two").unwrap();
        let wt2 = PathBuf::from(&made2.worktree.path);
        let start2 = run_git_with_timeout(&wt2, ["rev-parse", "HEAD"], READ_WAIT)
            .unwrap()
            .stdout
            .trim()
            .to_string();
        std::fs::write(wt2.join("a.txt"), "a other").unwrap();
        let err = apply_to_folder(&store, &made2.worktree.path, &folder, &start2).unwrap_err();
        assert!(err.contains("don't apply cleanly"), "{err}");
        assert_eq!(
            std::fs::read_to_string(repo.join("a.txt")).unwrap(),
            "a changed"
        );
        // A writer that changed nothing is said so.
        let made3 = create(&store, &folder, "main", "writer three").unwrap();
        let start3 = run_git_with_timeout(
            Path::new(&made3.worktree.path),
            ["rev-parse", "HEAD"],
            READ_WAIT,
        )
        .unwrap()
        .stdout
        .trim()
        .to_string();
        assert!(
            apply_to_folder(&store, &made3.worktree.path, &folder, &start3)
                .unwrap_err()
                .contains("didn't change anything")
        );
        assert!(apply_to_folder(&store, &made3.worktree.path, &folder, "nothex").is_err());
    }

    /// T-130: two isolated writers can touch different files, each pass checks in its own
    /// checkout, and apply cleanly with `git apply --check`, yet break the combined result.
    /// That is why a writer's test result stays scoped to its checkout and the combined chat
    /// folder is marked as needing a fresh check after merge.
    #[test]
    fn two_clean_worktree_patches_can_still_break_the_combined_result() {
        let (_tmp, repo, store) = setup();
        std::fs::write(repo.join("config.txt"), "DEFAULT=10\n").unwrap();
        run(&repo, &["add", "config.txt"]);
        run(
            &repo,
            &[
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "commit",
                "-qm",
                "add default config",
            ],
        );
        let folder = repo.to_string_lossy().to_string();

        // Writer 1 changes the default from 10 to 20 in `config.txt`.
        let w1 = create(&store, &folder, "main", "change default").unwrap();
        let wt1 = PathBuf::from(&w1.worktree.path);
        let start1 = run_git_with_timeout(&wt1, ["rev-parse", "HEAD"], READ_WAIT)
            .unwrap()
            .stdout
            .trim()
            .to_string();
        std::fs::write(wt1.join("config.txt"), "DEFAULT=20\n").unwrap();
        // Writer 1 passes in isolation (no test relies on 10 yet in wt1).
        assert_eq!(
            std::fs::read_to_string(wt1.join("config.txt")).unwrap(),
            "DEFAULT=20\n"
        );

        // Writer 2 branches from the same `main` (where DEFAULT=10) and adds a test file
        // expecting DEFAULT=10.
        let w2 = create(&store, &folder, "main", "add default test").unwrap();
        let wt2 = PathBuf::from(&w2.worktree.path);
        let start2 = run_git_with_timeout(&wt2, ["rev-parse", "HEAD"], READ_WAIT)
            .unwrap()
            .stdout
            .trim()
            .to_string();
        std::fs::write(wt2.join("test_default.txt"), "EXPECT=10\n").unwrap();

        let check_dir = |dir: &Path| -> bool {
            let cfg = std::fs::read_to_string(dir.join("config.txt")).unwrap();
            let val = cfg.trim().strip_prefix("DEFAULT=").unwrap();
            match std::fs::read_to_string(dir.join("test_default.txt")) {
                Ok(test) => test.trim().strip_prefix("EXPECT=") == Some(val),
                Err(_) => true,
            }
        };
        // Both checkouts pass in isolation!
        assert!(check_dir(&wt1), "writer 1 passes in its own worktree");
        assert!(check_dir(&wt2), "writer 2 passes in its own worktree");

        // Both patches apply cleanly to the chat folder (`git apply --check` succeeds for both).
        let msg1 = apply_to_folder(&store, &w1.worktree.path, &folder, &start1).unwrap();
        let msg2 = apply_to_folder(&store, &w2.worktree.path, &folder, &start2).unwrap();
        assert!(msg1.contains("needs a fresh check"), "{msg1}");
        assert!(msg2.contains("needs a fresh check"), "{msg2}");

        // Yet the combined folder is broken: `config.txt` has 20 while `test_default.txt` expects 10.
        assert!(
            !check_dir(&repo),
            "combined chat folder fails even though both patches applied cleanly"
        );

        // Undone one by one, as the owner would: each merge counts as gone only once all its
        // files are back, an added (untracked) file included.
        let (b1, b2) = (&w1.worktree.branch, &w2.worktree.branch);
        assert!(!merge_undone(&repo, &start1, b1) && !merge_undone(&repo, &start2, b2));
        run(&repo, &["checkout", "--", "config.txt"]);
        assert!(merge_undone(&repo, &start1, b1));
        assert!(!merge_undone(&repo, &start2, b2));
        std::fs::remove_file(repo.join("test_default.txt")).unwrap();
        assert!(merge_undone(&repo, &start2, b2));
        // Git can't tell without the branch, so the check is still asked for.
        assert!(!merge_undone(&repo, &start1, "hub/gone"));
    }

    fn commit_in(dir: &Path, file: &str) {
        std::fs::write(dir.join(file), file).unwrap();
        run(dir, &["add", "."]);
        run(
            dir,
            &[
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "commit",
                "-qm",
                file,
            ],
        );
    }

    #[test]
    fn slug_is_short_and_safe() {
        assert_eq!(slug("Add a usage chip to the sidebar!"), "add-a-usage-chip");
        assert_eq!(slug("   "), "chat");
        assert_eq!(slug("Ünïcode ✓ only"), "n-code-only");
    }

    #[test]
    fn github_repo_and_pr_number_parsing() {
        assert_eq!(
            parse_github_repo("https://github.com/hasskeki/private-central-hub.git").as_deref(),
            Some("hasskeki/private-central-hub")
        );
        assert_eq!(
            parse_github_repo("git@github.com:Oralino/Central-Hub.git").as_deref(),
            Some("Oralino/Central-Hub")
        );
        assert_eq!(parse_github_repo("https://gitlab.com/a/b"), None);
        assert_eq!(parse_github_repo("https://github.com/-x/y"), None);
        assert_eq!(pr_number("https://github.com/a/b/pull/88\n"), Some(88));
        assert_eq!(
            pr_number(
                "a pull request for branch \"hub/x\" into branch \"main\" already exists:\nhttps://github.com/a/b/pull/12"
            ),
            Some(12)
        );
        assert_eq!(pr_number("https://github.com/a/b/issues/3"), None);
    }

    #[test]
    fn create_makes_a_new_branch_and_records_it() {
        let (_t, repo, store) = setup();
        let r = create(&store, &s(&repo), "main", "Add usage chip").unwrap();
        assert_eq!(r.worktree.branch, "hub/add-usage-chip");
        assert!(Path::new(&r.worktree.path).join("a.txt").is_file());
        assert_eq!(store.repo_of(&r.worktree.path), Some(s(&repo)));
        let r2 = create(&store, &s(&repo), "main", "Add usage chip").unwrap();
        assert_eq!(r2.worktree.branch, "hub/add-usage-chip-2");
    }

    #[test]
    fn create_refuses_bad_missing_or_job_base() {
        let (_t, repo, store) = setup();
        assert!(create(&store, &s(&repo), "nope", "x").is_err());
        assert!(create(&store, &s(&repo), "-x", "x").is_err());
        assert!(create(&store, &s(&repo.join("missing")), "main", "x").is_err());
        run(&repo, &["branch", "hub/job-7"]);
        assert!(create(&store, &s(&repo), "hub/job-7", "x").is_err());
    }

    #[test]
    fn a_removed_worktrees_path_is_never_reused() {
        let (_t, repo, store) = setup();
        let a = create(&store, &s(&repo), "main", "same title")
            .unwrap()
            .worktree;
        let fate = remove(&store, &a.path, &|_| None).unwrap();
        assert!(fate.delete, "no commits of its own, so the branch goes");
        let b = create(&store, &s(&repo), "main", "same title")
            .unwrap()
            .worktree;
        assert_ne!(a.path, b.path);
        assert!(status(&store, &b.path).unwrap().exists);
        assert!(!store.get(&b.path).unwrap().removed);
    }

    #[test]
    fn worktreeinclude_copies_only_listed_ignored_files() {
        let (_t, repo, store) = setup();
        std::fs::write(repo.join(".gitignore"), ".env.local\nsecret.txt\n").unwrap();
        std::fs::write(repo.join(".worktreeinclude"), ".env.local\n").unwrap();
        commit_in(&repo, "b.txt");
        std::fs::write(repo.join(".env.local"), "K=1").unwrap();
        std::fs::write(repo.join("secret.txt"), "no").unwrap();
        let r = create(&store, &s(&repo), "main", "x").unwrap();
        assert_eq!(r.copied, vec![".env.local".to_string()]);
        assert!(Path::new(&r.worktree.path).join(".env.local").is_file());
        assert!(!Path::new(&r.worktree.path).join("secret.txt").exists());
    }

    #[test]
    fn setup_command_runs_and_failure_keeps_the_worktree() {
        let (_t, repo, store) = setup();
        store
            .set_setup_command(&s(&repo), "echo hi> made.txt")
            .unwrap();
        let r = create(&store, &s(&repo), "main", "ok").unwrap();
        assert!(r.setup.as_ref().unwrap().ok);
        assert!(Path::new(&r.worktree.path).join("made.txt").is_file());
        store.set_setup_command(&s(&repo), "exit 3").unwrap();
        let r = create(&store, &s(&repo), "main", "bad").unwrap();
        assert!(!r.setup.unwrap().ok);
        assert!(Path::new(&r.worktree.path).is_dir());
        assert!(store.set_setup_command(&s(&repo), "a\nb").is_err());
    }

    #[test]
    fn remove_keeps_an_unmerged_branch_and_deletes_a_merged_one() {
        let (_t, repo, store) = setup();
        let a = create(&store, &s(&repo), "main", "unmerged")
            .unwrap()
            .worktree;
        commit_in(Path::new(&a.path), "x.txt");
        let fate = remove(&store, &a.path, &|_| None).unwrap();
        assert!(!fate.delete);
        assert!(branch_exists(&repo, &a.branch));
        assert!(!Path::new(&a.path).exists());
        assert!(store.record(&a.path).is_err());

        let b = create(&store, &s(&repo), "main", "merged")
            .unwrap()
            .worktree;
        commit_in(Path::new(&b.path), "y.txt");
        run(&repo, &["merge", "-q", "--no-ff", "--no-edit", &b.branch]);
        let fate = remove(&store, &b.path, &|_| None).unwrap();
        assert!(fate.delete);
        assert!(!branch_exists(&repo, &b.branch));
    }

    #[test]
    fn a_tag_named_like_the_base_does_not_fool_the_merge_check() {
        let (_t, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "tagged")
            .unwrap()
            .worktree;
        commit_in(Path::new(&w.path), "t.txt");
        // A tag called "main" at the worktree's tip: by short name it would look merged.
        let tip = tip(&repo, &w.branch).unwrap();
        run(&repo, &["tag", "main", &tip]);
        assert!(!fate_of(&repo, &w, |_| None).delete);
    }

    #[test]
    fn remove_refuses_uncommitted_changes() {
        let (_t, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "dirty").unwrap().worktree;
        std::fs::write(Path::new(&w.path).join("new.txt"), "x").unwrap();
        assert!(remove(&store, &w.path, &|_| None).is_err());
        assert!(Path::new(&w.path).join("new.txt").is_file());
    }

    #[test]
    fn squash_merge_needs_github_to_match_the_exact_tip() {
        let (_t, repo, store) = setup();
        let mut w = create(&store, &s(&repo), "main", "squash")
            .unwrap()
            .worktree;
        commit_in(Path::new(&w.path), "z.txt");
        w.pr = Some(7);
        let t = tip(&repo, &w.branch).unwrap();
        assert!(fate_of(&repo, &w, |_| Some(t.clone())).delete);
        assert!(!fate_of(&repo, &w, |_| Some("0".repeat(40))).delete);
        assert!(!fate_of(&repo, &w, |_| None).delete);
    }

    #[test]
    fn a_deleted_start_branch_still_counts_the_work() {
        let (_t, repo, store) = setup();
        run(&repo, &["branch", "topic"]);
        let w = create(&store, &s(&repo), "topic", "on topic")
            .unwrap()
            .worktree;
        commit_in(Path::new(&w.path), "k.txt");
        run(&repo, &["branch", "-D", "topic"]);
        let st = status(&store, &w.path).unwrap();
        assert!(!st.base_exists);
        assert_eq!(st.ahead, 1);
        assert!(!fate_of(&repo, &w, |_| None).delete);
    }

    #[test]
    fn merge_into_a_checked_out_clean_branch_and_a_temporary_worktree() {
        let (_t, repo, store) = setup();
        run(&repo, &["branch", "other"]);
        let w = create(&store, &s(&repo), "main", "feature")
            .unwrap()
            .worktree;
        commit_in(Path::new(&w.path), "f.txt");
        let targets = merge_targets(&store, &w.path).unwrap();
        let main = targets.iter().find(|t| t.branch == "main").unwrap();
        assert!(main.folder.is_some() && main.blocked.is_none());
        assert!(
            targets
                .iter()
                .find(|t| t.branch == "other")
                .unwrap()
                .folder
                .is_none()
        );
        merge_to(&store, &w.path, "main").unwrap();
        assert!(repo.join("f.txt").is_file());
        merge_to(&store, &w.path, "other").unwrap();
        assert!(is_ancestor(&repo, &w.branch, "other"));
        assert!(
            !store
                .root()
                .read_dir()
                .unwrap()
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("_merge"))
        );
    }

    #[test]
    fn merge_refuses_a_dirty_target_and_a_conflict_without_touching_the_folder() {
        let (_t, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "conflict")
            .unwrap()
            .worktree;
        std::fs::write(Path::new(&w.path).join("a.txt"), "theirs").unwrap();
        run(
            Path::new(&w.path),
            &[
                "-c",
                "user.email=t@example.com",
                "-c",
                "user.name=T",
                "commit",
                "-qam",
                "c1",
            ],
        );
        std::fs::write(repo.join("a.txt"), "dirty").unwrap();
        assert!(merge_to(&store, &w.path, "main").is_err());
        assert_eq!(
            std::fs::read_to_string(repo.join("a.txt")).unwrap(),
            "dirty"
        );
        run(&repo, &["checkout", "-q", "--", "a.txt"]);
        std::fs::write(repo.join("a.txt"), "ours").unwrap();
        run(&repo, &["commit", "-qam", "c2"]);
        let err = merge_to(&store, &w.path, "main").unwrap_err();
        assert!(err.contains("conflict"), "{err}");
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "ours");
        assert!(unfinished_operation(&repo).is_none());
    }

    #[test]
    fn a_half_done_merge_is_undone() {
        let (_t, repo, _store) = setup();
        run(&repo, &["checkout", "-q", "-b", "side"]);
        std::fs::write(repo.join("a.txt"), "side").unwrap();
        run(&repo, &["commit", "-qam", "side"]);
        run(&repo, &["checkout", "-q", "main"]);
        std::fs::write(repo.join("a.txt"), "main").unwrap();
        run(&repo, &["commit", "-qam", "main2"]);
        let _ = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["merge", "side"])
            .output();
        assert_eq!(unfinished_operation(&repo), Some("merge"));
        let before = head(&repo);
        assert!(undo_failed_merge(&repo, before.as_deref(), true).is_none());
        assert!(unfinished_operation(&repo).is_none());
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "main");
    }

    #[test]
    fn merged_files_without_merge_head_are_reset() {
        let (_t, repo, _store) = setup();
        let before = head(&repo);
        // What a killed `git merge` can leave: merged changes in the folder, HEAD unmoved.
        std::fs::write(repo.join("a.txt"), "merged").unwrap();
        run(&repo, &["add", "a.txt"]);
        assert!(undo_failed_merge(&repo, before.as_deref(), true).is_none());
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "a");
    }

    #[test]
    fn normal_failed_merge_keeps_staged_changes_intact() {
        let (_t, repo, _store) = setup();
        let before = head(&repo);
        std::fs::write(repo.join("a.txt"), "staged work").unwrap();
        run(&repo, &["add", "a.txt"]);
        assert!(undo_failed_merge(&repo, before.as_deref(), false).is_none());
        assert_eq!(
            std::fs::read_to_string(repo.join("a.txt")).unwrap(),
            "staged work"
        );
        let status = git(&repo, &["status", "--porcelain"], READ_WAIT).unwrap();
        assert!(status.stdout.contains("M  a.txt"), "{}", status.stdout);
    }

    #[test]
    fn merge_works_when_a_tag_shares_the_target_branch_name() {
        let (_t, repo, store) = setup();
        run(&repo, &["branch", "release"]);
        let release_base = tip(&repo, "release").unwrap();
        let w = create(&store, &s(&repo), "main", "tagged merge")
            .unwrap()
            .worktree;
        commit_in(Path::new(&w.path), "feat.txt");
        let feat_tip = tip(&repo, &w.branch).unwrap();
        // A tag with the same name as `release` makes short ref names ambiguous (`heads/release`).
        run(&repo, &["tag", "release", &feat_tip]);
        let targets = merge_targets(&store, &w.path).unwrap();
        let rel = targets.iter().find(|t| t.branch == "release").unwrap();
        assert!(rel.folder.is_none() && rel.blocked.is_none());
        assert!(!targets.iter().any(|t| t.branch == "heads/release"));
        merge_to(&store, &w.path, "release").unwrap();
        assert!(is_ancestor(&repo, &w.branch, "release"));
        assert_ne!(tip(&repo, "release").unwrap(), release_base);

        // Also works when the branch is checked out in the main repo folder.
        run(&repo, &["switch", "-q", "release"]);
        let w2 = create(&store, &s(&repo), "main", "tagged checked out")
            .unwrap()
            .worktree;
        commit_in(Path::new(&w2.path), "feat2.txt");
        let targets2 = merge_targets(&store, &w2.path).unwrap();
        let rel2 = targets2.iter().find(|t| t.branch == "release").unwrap();
        assert!(rel2.folder.is_some() && rel2.blocked.is_none());
        merge_to(&store, &w2.path, "release").unwrap();
        assert!(is_ancestor(&repo, &w2.branch, "release"));
    }

    #[test]
    fn reconcile_keeps_record_when_parent_or_drive_is_unavailable() {
        let (t, repo, store) = setup();
        let ext = t.path().join("ext").join("wt");
        set_folder(&store, Some(&s(&ext))).unwrap();
        let w = create(&store, &s(&repo), "main", "unplugged")
            .unwrap()
            .worktree;
        std::fs::remove_dir_all(t.path().join("ext")).unwrap();
        store.reconcile_waiting();
        let r = store.get(&w.path).unwrap();
        assert!(!r.removed);
        assert!(branch_exists(&repo, &w.branch));
    }

    #[test]
    fn slug_avoids_reserved_windows_names() {
        assert_eq!(slug("nul"), "chat-nul");
        assert_eq!(slug("CON"), "chat-con");
        assert_eq!(slug("com1"), "chat-com1");
        assert_eq!(slug("lpt9"), "chat-lpt9");
        assert_eq!(slug("con fix"), "con-fix");
        let (_t, repo, store) = setup();
        let r = create(&store, &s(&repo), "main", "nul").unwrap();
        assert_eq!(r.worktree.branch, "hub/chat-nul");
    }

    #[cfg(windows)]
    #[test]
    fn setup_command_ignores_executable_in_repo_root() {
        let (_t, repo, store) = setup();
        std::fs::write(repo.join("where.cmd"), "@echo HIJACKED & exit /b 99\r\n").unwrap();
        commit_in(&repo, "where.cmd");
        store.set_setup_command(&s(&repo), "where cmd").unwrap();
        let r = create(&store, &s(&repo), "main", "safe setup").unwrap();
        let outcome = r.setup.unwrap();
        assert!(outcome.ok, "tail: {}", outcome.tail);
        assert!(!outcome.tail.contains("HIJACKED"));
    }

    #[test]
    fn status_caches_dir_size_and_skips_walk_when_not_requested() {
        let (_t, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "size cache")
            .unwrap()
            .worktree;
        let first = status_with_size(&store, &w.path, false).unwrap();
        assert_eq!(first.size_mb, None);
        std::fs::write(
            Path::new(&w.path).join("big1.bin"),
            vec![0u8; 2 * 1024 * 1024],
        )
        .unwrap();
        let measured = status_with_size(&store, &w.path, true).unwrap();
        assert_eq!(measured.size_mb, Some(2));
        std::fs::write(
            Path::new(&w.path).join("big2.bin"),
            vec![0u8; 2 * 1024 * 1024],
        )
        .unwrap();
        let cached = status_with_size(&store, &w.path, true).unwrap();
        assert_eq!(cached.size_mb, Some(2));
        let cached_no_walk = status_with_size(&store, &w.path, false).unwrap();
        assert_eq!(cached_no_walk.size_mb, Some(2));
    }

    #[test]
    fn worktreeinclude_handles_ignored_and_unignored_matches_via_check_ignore() {
        let (_t, repo, store) = setup();
        std::fs::write(
            repo.join(".gitignore"),
            ".env.local\nsub/keep.cfg\nsub/with space.cfg\n",
        )
        .unwrap();
        std::fs::write(
            repo.join(".worktreeinclude"),
            ".env.local\nsub/*.cfg\nplain.cfg\n",
        )
        .unwrap();
        commit_in(&repo, "b.txt");
        std::fs::write(repo.join(".env.local"), "K=1").unwrap();
        std::fs::create_dir_all(repo.join("sub")).unwrap();
        std::fs::write(repo.join("sub").join("keep.cfg"), "ok").unwrap();
        std::fs::write(repo.join("sub").join("with space.cfg"), "ok").unwrap();
        std::fs::write(repo.join("sub").join("other.cfg"), "no").unwrap();
        std::fs::write(repo.join("plain.cfg"), "no").unwrap();
        let r = create(&store, &s(&repo), "main", "include check").unwrap();
        assert_eq!(r.copy_warning, None);
        assert!(r.copied.contains(&".env.local".to_string()));
        assert!(r.copied.contains(&"sub/keep.cfg".to_string()));
        assert!(r.copied.contains(&"sub/with space.cfg".to_string()));
        assert!(!Path::new(&r.worktree.path).join("sub/other.cfg").exists());
        assert!(!Path::new(&r.worktree.path).join("plain.cfg").exists());
    }

    #[test]
    fn a_job_like_title_gets_a_chat_branch() {
        assert_eq!(slug("Job board redesign"), "chat-job-board-redesign");
        let (_t, repo, store) = setup();
        let a = create(&store, &s(&repo), "main", "Job").unwrap().worktree;
        let b = create(&store, &s(&repo), "main", "Job").unwrap().worktree;
        assert!(!a.branch.starts_with(JOB_PREFIX) && !b.branch.starts_with(JOB_PREFIX));
    }

    #[test]
    fn a_moved_repo_makes_its_worktree_read_only() {
        let (t, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "moved").unwrap().worktree;
        std::fs::rename(&repo, t.path().join("moved-repo")).unwrap();
        store.reconcile_waiting();
        let r = store.get(&w.path).unwrap();
        assert!(r.removed && r.note.unwrap().contains("moved or deleted"));
    }

    #[test]
    fn paths_the_store_did_not_create_are_refused() {
        let (_t, repo, store) = setup();
        assert!(status(&store, &s(&repo)).is_err());
        assert!(remove(&store, &s(&repo), &|_| None).is_err());
        assert!(merge_to(&store, &s(&repo), "main").is_err());
    }

    #[test]
    fn reconcile_forgets_only_the_hubs_own_vanished_worktree() {
        let (t, repo, store) = setup();
        let w = create(&store, &s(&repo), "main", "gone").unwrap().worktree;
        // The owner's own worktree, also missing (an unplugged drive): git must keep its entry.
        let mine = t.path().join("mine");
        run(&repo, &["worktree", "add", "-q", "-b", "mine", &s(&mine)]);
        std::fs::remove_dir_all(&mine).unwrap();
        std::fs::remove_dir_all(&w.path).unwrap();
        store.reconcile_waiting();
        let r = store.get(&w.path).unwrap();
        assert!(r.removed && !r.branch_deleted);
        assert!(branch_exists(&repo, &w.branch));
        let list = String::from_utf8(
            std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["worktree", "list", "--porcelain"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        assert!(list.contains("branch refs/heads/mine"), "{list}");
        assert!(!list.contains(&w.branch), "{list}");
    }

    #[test]
    fn worktree_folder_can_change_and_old_worktrees_stay_managed() {
        let (tmp, repo, store) = setup();
        let first = create(&store, &s(&repo), "main", "first chat").unwrap();
        let new_root = tmp.path().join("elsewhere");
        let f = set_folder(&store, Some(&s(&new_root))).unwrap();
        assert!(!f.is_default);
        assert_eq!(f.in_use, 1);
        // The old worktree is still ours, and untouched.
        assert!(Path::new(&first.worktree.path).is_dir());
        assert!(store.record(&first.worktree.path).is_ok());
        // New ones go to the new folder.
        let second = create(&store, &s(&repo), "main", "second chat").unwrap();
        // Stored as its real path (a short `RUNNER~1` temp folder on CI reads back long).
        assert!(
            second
                .worktree
                .path
                .starts_with(&s(&real_path(&new_root).unwrap()))
        );
        // Back to the default.
        let f = set_folder(&store, None).unwrap();
        assert!(f.is_default);
        assert!(store.record(&second.worktree.path).is_ok());
    }

    #[test]
    fn worktree_folder_refuses_repos_relative_and_busy_folders() {
        let (tmp, repo, store) = setup();
        assert!(set_folder(&store, Some("relative/dir")).is_err());
        assert!(set_folder(&store, Some(&s(&repo.join("sub")))).is_err());
        assert!(
            !repo.join("sub").exists(),
            "a refused folder is not created"
        );
        let busy = tmp.path().join("busy");
        std::fs::create_dir_all(&busy).unwrap();
        std::fs::write(busy.join("x.txt"), "x").unwrap();
        assert!(set_folder(&store, Some(&s(&busy))).is_err());
        // A refused change leaves the folder as it was.
        assert!(folder_of(&store).is_default);
    }
}
