//! Chat worktrees (T-101): a chat can work in its own git worktree, a separate copy of the repo
//! on a new branch, so it never touches the owner's folder or other chats. Chosen in the branch
//! picker before the first message; the chat then simply runs with the worktree as its folder
//! (`runs::plan_run` needs no change), and this store maps that folder back to the repo for the
//! sidebar and the branch picker.
//!
//! Safety rules (git worktree and branch operations on the owner's repos are an always-hard
//! area):
//! - Always a new branch (`git worktree add -b`), never an existing one; names are checked, and
//!   every ref is passed as a full `refs/heads/...` name so a tag can't shadow a branch.
//! - Nothing is forced: no `--force`, no `reset`, no `clean`. `git worktree remove` without
//!   `--force` refuses a worktree with uncommitted changes, and the hub reports that.
//! - A branch is deleted only when its work is provably elsewhere: every commit is in its start
//!   branch, or GitHub says its PR is merged and the PR's head is exactly the branch's tip. The
//!   delete itself is `update-ref -d <ref> <tip>`, so it fails if the branch moved meanwhile.
//! - Merges are checked for conflicts first (`git merge-tree`), so a conflicting merge never
//!   touches a folder; they run only into a clean folder with no unfinished operation, and a
//!   merge that fails or is killed half way is undone (`merge --abort`, or `reset --merge` when
//!   git wrote the files but not the commit), which puts that clean folder back as it was; when
//!   that isn't possible the owner is told which folder to check.
//! - Only the hub's own worktree records are ever pruned, never the owner's other worktrees.
//! - Pushes are plain `git push -u origin <branch>`, only for the worktree's own `hub/` branch;
//!   `gh` always gets `--repo` for `origin`, so a clone with an `upstream` remote can't open a
//!   PR on the wrong repository.
//! - Every path the UI sends must be a worktree this store created, under its own root, and one
//!   write runs at a time.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::branches::{
    branch_exists, check_name, dirty_status, repo_dir, same_path_key, unfinished_operation,
};
use crate::workspace::git::{GitOutput, run_command_with_timeout, run_git_with_timeout};

/// Longest a read may wait for git.
const READ_WAIT: Duration = Duration::from_secs(8);
/// Longest a `worktree add`, merge or removal may take (a big checkout on a slow disk).
const WRITE_WAIT: Duration = Duration::from_secs(180);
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
    /// The worktree's own branch, `hub/<name>`.
    pub branch: String,
    /// The local branch it started from; PRs and the merge check use it.
    pub base: String,
    pub created_ms: u64,
    /// The pull request opened from this worktree, if any.
    #[serde(default)]
    pub pr: Option<u64>,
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
    file: PathBuf,
    /// `<app data>/worktrees/chats`, used unless the owner chose another folder.
    default_root: PathBuf,
    data: Mutex<Data>,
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
    pub size_mb: u64,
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

fn now_ms() -> u64 {
    crate::providers::now_ms()
}

fn heads(name: &str) -> String {
    format!("refs/heads/{name}")
}

impl WorktreeStore {
    /// Loads the record file; a missing one starts empty, a corrupt one is kept as `.bad`.
    pub fn load(data_dir: &Path) -> Self {
        let file = data_dir.join("chat-worktrees.json");
        let data = match std::fs::read(&file) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("central-hub: chat-worktrees.json is unreadable ({e}); kept as .bad");
                let _ = std::fs::rename(&file, file.with_extension("json.bad"));
                Data::default()
            }),
            Err(_) => Data::default(),
        };
        Self {
            file,
            default_root: real_path_lenient(&data_dir.join("worktrees").join("chats")),
            data: Mutex::new(data),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Data> {
        self.data.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn save(&self, data: &Data) -> Result<(), String> {
        if let Some(dir) = self.file.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save worktrees: {e}."))?;
        }
        let json = serde_json::to_vec_pretty(data).map_err(|e| e.to_string())?;
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, json).map_err(|e| format!("Couldn't save worktrees: {e}."))?;
        std::fs::rename(&tmp, &self.file).map_err(|e| format!("Couldn't save worktrees: {e}."))
    }

    /// Every record, for the sidebar and the picker.
    pub fn all(&self) -> Vec<ChatWorktree> {
        self.lock().worktrees.clone()
    }

    fn get(&self, path: &str) -> Option<ChatWorktree> {
        let data = self.lock();
        data.find(path).map(|i| data.worktrees[i].clone())
    }

    /// The repo folder a chat folder belongs to, when that folder is one of our worktrees.
    pub fn repo_of(&self, folder: &str) -> Option<String> {
        self.get(folder).map(|w| w.repo)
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
        let gone: Vec<ChatWorktree> = self
            .lock()
            .worktrees
            .iter()
            .filter(|w| {
                !w.removed && (!Path::new(&w.path).exists() || !Path::new(&w.repo).is_dir())
            })
            .cloned()
            .collect();
        if gone.is_empty() {
            return;
        }
        for w in &gone {
            if let Ok(dir) = repo_dir(&w.repo) {
                forget_worktree(&dir, &w.path);
            }
        }
        let mut data = self.lock();
        for w in data.worktrees.iter_mut() {
            if !w.removed && gone.iter().any(|g| g.path == w.path) {
                w.removed = true;
                w.note = Some(if !Path::new(&w.repo).is_dir() {
                    format!(
                        "The repo folder {} was moved or deleted, so this worktree can't be used any more. The worktree folder {} is left as it was.",
                        w.repo, w.path
                    )
                } else {
                    format!(
                        "The worktree folder was deleted outside the hub, so the hub cleaned up git's record of it. The branch {} is kept.",
                        w.branch
                    )
                });
            }
        }
        let _ = self.save(&data);
    }
}

/// Deletes git's administrative entry (`<common dir>/worktrees/<id>`) of the one worktree whose
/// `gitdir` points at `worktree_path`, when that folder no longer exists. A targeted
/// `git worktree prune`: other missing worktrees of the repo (on an unplugged drive, say) keep
/// their entries.
fn forget_worktree(repo: &Path, worktree_path: &str) {
    if Path::new(worktree_path).exists() {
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

/// `<four words of the title>`, lower case, letters and digits only.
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
    } else if s == "job" || s.starts_with("job-") {
        // `hub/job-*` names belong to build jobs.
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
    // Copying and the setup command run without the write lock: setup can take minutes, and
    // nothing else touches this new folder.
    let path = PathBuf::from(&record.path);
    let (copied, skipped, has_include_file) = copy_included(&dir, &path);
    let command = store.setup_command(folder);
    let setup = (!command.is_empty()).then(|| run_setup(&path, &command));
    Ok(CreateResult {
        worktree: record,
        copied,
        skipped,
        has_include_file,
        setup,
    })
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
    let dir = dir.to_path_buf();
    check_name(&dir, base)?;
    if !branch_exists(&dir, base) {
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
                let leaf = if n == 1 {
                    name.clone()
                } else {
                    format!("{name}-{n}")
                };
                (format!("{BRANCH_PREFIX}{leaf}"), root.join(&leaf))
            })
            // Free in git, on disk and in the hub's own records (a removed worktree's path is
            // never reused, so its record can't be mistaken for the new one).
            .find(|(b, p)| {
                !b.starts_with(JOB_PREFIX)
                    && !branch_exists(&dir, b)
                    && !p.exists()
                    && !data.knows_path(p)
            })
            .ok_or("Couldn't find a free name for the worktree.")?
    };
    check_name(&dir, &branch)?;
    std::fs::create_dir_all(&root)
        .map_err(|e| format!("Couldn't create the worktree folder: {e}."))?;
    let path_s = path.to_string_lossy().to_string();
    let added = git(
        &dir,
        &["worktree", "add", "-b", &branch, &path_s, &heads(base)],
        WRITE_WAIT,
    );
    if let Err(e) = added.and_then(|o| ok_or_err(o, "Couldn't create the worktree")) {
        let left = if path.exists() || branch_exists(&dir, &branch) {
            format!(" Git may have left {path_s} and the branch {branch} behind.")
        } else {
            String::new()
        };
        return Err(format!("{e}{left}"));
    }
    let record = ChatWorktree {
        path: path_s.clone(),
        repo: folder.to_string(),
        branch,
        base: base.to_string(),
        created_ms: now_ms(),
        pr: None,
        removed: false,
        branch_deleted: false,
        note: None,
    };
    let mut data = store.lock();
    data.worktrees.push(record.clone());
    store.save(&data)?;
    Ok(record)
}

/// Copies the ignored, untracked files `.worktreeinclude` lists (gitignore syntax, the same
/// file Claude Code uses) from the repo into the new worktree. Git does the matching:
/// files git ignores, intersected with files matching the include patterns. Symlinks and
/// anything resolving outside either folder are skipped.
fn copy_included(repo: &Path, dest: &Path) -> (Vec<String>, usize, bool) {
    let top = git(repo, &["rev-parse", "--show-toplevel"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .map(|o| PathBuf::from(o.stdout.trim()))
        .unwrap_or_else(|| repo.to_path_buf());
    let include = top.join(".worktreeinclude");
    if !include.is_file() {
        return (Vec::new(), 0, false);
    }
    let list = |extra: &[&str]| -> Vec<String> {
        let mut args = vec!["ls-files", "--others", "--ignored", "-z"];
        args.extend_from_slice(extra);
        git(&top, &args, READ_WAIT)
            .ok()
            .filter(|o| o.success())
            .map(|o| {
                o.stdout
                    .split('\0')
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let include_s = include.to_string_lossy().to_string();
    let matching = list(&["--exclude-from", &include_s]);
    let ignored: std::collections::HashSet<String> =
        list(&["--exclude-standard"]).into_iter().collect();
    let (mut copied, mut skipped, mut bytes) = (Vec::new(), 0usize, 0u64);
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
        if let Some(parent) = to.parent()
            && std::fs::create_dir_all(parent).is_ok()
            && std::fs::copy(&src, &to).is_ok()
        {
            bytes += meta.len();
            copied.push(rel.replace('\\', "/"));
        }
    }
    (copied, skipped, true)
}

/// Runs the owner's setup command in the worktree through `cmd.exe`, windowless, killed with
/// its whole process tree after `SETUP_WAIT`. A failure keeps the worktree.
fn run_setup(dir: &Path, command: &str) -> SetupOutcome {
    let started = Instant::now();
    let mut cmd = Command::new("cmd");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.raw_arg(format!("/D /S /C \"{command}\""));
    }
    #[cfg(not(windows))]
    cmd.arg("/C").arg(command);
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

pub fn status(store: &WorktreeStore, path: &str) -> Result<WorktreeStatus, String> {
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
            size_mb: 0,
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
    let (bytes, size_partial) = dir_size(&dir);
    Ok(WorktreeStatus {
        worktree: w,
        exists,
        base_exists,
        ahead,
        unpushed,
        dirty_count,
        size_mb: bytes / (1024 * 1024),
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
    if !w.branch.starts_with(BRANCH_PREFIX) {
        return Err("Refused: only a hub worktree's own branch can be pushed.".into());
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
    store.update(path, |w| w.pr = Some(n))?;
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
pub fn merge_targets(store: &WorktreeStore, path: &str) -> Result<Vec<MergeTarget>, String> {
    let w = store.record(path)?;
    let dir = PathBuf::from(&w.path);
    let refs = ok_or_err(
        git(
            &dir,
            &[
                "for-each-ref",
                "--sort=-committerdate",
                "--format=%(refname:short)",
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
        .map(str::trim)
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

/// Puts `dir` back the way it was after a merge that failed or was killed (a timeout, say,
/// while a merge hook ran). The folder was checked clean just before, so this loses nothing:
/// `merge --abort` when git stopped with `MERGE_HEAD`; `reset --merge` when git had already
/// written the merged files but not the commit (no `MERGE_HEAD` yet). Returns a warning naming
/// the folder when it couldn't, or when the merge commit may have been made after all.
fn undo_failed_merge(dir: &Path, before: Option<&str>) -> Option<String> {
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
    } else if dirty(dir) {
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

/// Merges the worktree's branch into `target` (a merge commit, nothing pushed). Runs in the
/// folder where `target` is checked out, or in a temporary worktree removed afterwards.
pub fn merge_to(store: &WorktreeStore, path: &str, target: &str) -> Result<String, String> {
    let _guard = write_lock();
    let w = store.record(path)?;
    let dir = PathBuf::from(&w.path);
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
            let added = git(&dir, &["worktree", "add", &tmp_s, target], WRITE_WAIT)
                .and_then(|o| ok_or_err(o, "Couldn't prepare the merge"));
            if let Err(e) = added {
                let cleaned = git(&dir, &["worktree", "remove", &tmp_s], WRITE_WAIT)
                    .map(|o| o.success())
                    .unwrap_or(false);
                return Err(if cleaned || !tmp.exists() {
                    e
                } else {
                    format!("{e} The temporary worktree {tmp_s} was left behind; delete it.")
                });
            }
            (tmp, Some(tmp_s))
        }
    };
    let before = head(&merge_dir);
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
        Ok(o) if o.success() => Ok(()),
        Ok(o) => {
            let warn = undo_failed_merge(&merge_dir, before.as_deref()).unwrap_or_default();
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
        // A timeout kills git part way: undo whatever it left behind.
        Err(e) => Err(format!(
            "Not merged: {e}.{}",
            undo_failed_merge(&merge_dir, before.as_deref()).unwrap_or_default()
        )),
    };
    if let Some(tmp) = temp {
        let removed = git(&dir, &["worktree", "remove", &tmp], WRITE_WAIT)
            .map(|o| o.success())
            .unwrap_or(false);
        if !removed {
            let warn = format!(
                " The temporary worktree {tmp} couldn't be removed; delete it after closing anything using it."
            );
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
    let Some(tip) = tip(dir, &w.branch) else {
        return (
            BranchFate {
                delete: false,
                reason: format!("{} couldn't be read", w.branch),
            },
            None,
        );
    };
    if is_ancestor(dir, &w.branch, &w.base) {
        return (
            BranchFate {
                delete: true,
                reason: format!("all its commits are in {}", w.base),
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
            "Not removed: the worktree has {} uncommitted change{} ({}). The hub never deletes uncommitted work: ask the agent to commit it, or open the folder and deal with it.",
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
    let note = if deleted {
        format!("Branch {} was deleted because {}.", w.branch, fate.reason)
    } else if fate.delete {
        format!("Branch {} is kept: deleting it failed.", w.branch)
    } else {
        format!("Branch {} is kept because {}.", w.branch, fate.reason)
    } + leftover.as_deref().unwrap_or("");
    store.update(path, |r| {
        r.removed = true;
        r.branch_deleted = deleted;
        r.note = Some(note.clone());
    })?;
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

#[tauri::command(async)]
pub fn list_chat_worktrees(chats: State<'_, ChatsState>) -> Vec<ChatWorktree> {
    chats.worktrees.all()
}

#[tauri::command(async)]
pub fn create_chat_worktree(
    chats: State<'_, ChatsState>,
    folder: String,
    base: String,
    title: String,
) -> Result<CreateResult, String> {
    create(&chats.worktrees, &folder, &base, &title)
}

#[tauri::command(async)]
pub fn chat_worktree_status(
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<WorktreeStatus, String> {
    status(&chats.worktrees, &path)
}

#[tauri::command(async)]
pub fn chat_worktree_create_pr(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<PrResult, String> {
    create_pr(&chats.worktrees, &path, &|repo| github_account(&app, repo))
}

/// The GitHub account set for `repo` in Settings (T-091), if any.
fn github_account(app: &tauri::AppHandle, repo: &str) -> Option<String> {
    use tauri::Manager;
    app.state::<crate::store::StoreState>()
        .get_settings()
        .github_accounts
        .get(&crate::github::repo_key(repo))
        .cloned()
}

#[tauri::command(async)]
pub fn chat_worktree_merge_targets(
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<Vec<MergeTarget>, String> {
    merge_targets(&chats.worktrees, &path)
}

#[tauri::command(async)]
pub fn chat_worktree_merge(
    chats: State<'_, ChatsState>,
    path: String,
    target: String,
) -> Result<String, String> {
    merge_to(&chats.worktrees, &path, &target)
}

#[tauri::command(async)]
pub fn chat_worktree_branch_fate(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<BranchFate, String> {
    branch_fate(&chats.worktrees, &path, &|repo| github_account(&app, repo))
}

#[tauri::command(async)]
pub fn remove_chat_worktree(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    path: String,
) -> Result<BranchFate, String> {
    remove(&chats.worktrees, &path, &|repo| github_account(&app, repo))
}

#[tauri::command(async)]
pub fn chat_worktree_settings(chats: State<'_, ChatsState>, folder: String) -> WorktreeSettings {
    settings_of(&chats.worktrees, &folder)
}

#[tauri::command(async)]
pub fn set_chat_worktree_setup(
    chats: State<'_, ChatsState>,
    folder: String,
    command: String,
) -> Result<(), String> {
    chats.worktrees.set_setup_command(&folder, &command)
}

#[tauri::command(async)]
pub fn chat_worktree_folder(chats: State<'_, ChatsState>) -> WorktreeFolder {
    folder_of(&chats.worktrees)
}

#[tauri::command(async)]
pub fn set_chat_worktree_folder(
    chats: State<'_, ChatsState>,
    path: Option<String>,
) -> Result<WorktreeFolder, String> {
    set_folder(&chats.worktrees, path.as_deref())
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
        assert!(undo_failed_merge(&repo, before.as_deref()).is_none());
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
        assert!(undo_failed_merge(&repo, before.as_deref()).is_none());
        assert_eq!(std::fs::read_to_string(repo.join("a.txt")).unwrap(), "a");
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
        for _ in 0..600 {
            store.reconcile();
            if store.get(&w.path).unwrap().removed {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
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
        // Reconcile skips while any write holds the lock (other tests run in parallel); the
        // app simply checks again on the next sidebar refresh.
        for _ in 0..600 {
            store.reconcile();
            if store.get(&w.path).unwrap().removed {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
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
