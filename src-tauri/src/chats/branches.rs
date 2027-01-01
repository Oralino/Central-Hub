//! The branch picker in the chat box (T-096): list a folder's local branches, and switch the
//! project folder itself to one. Picking a branch for one chat is not done here: that moves the
//! chat to the branch's own folder (`moves.rs`, T-228). What changes the owner's repository here
//! is deliberately small and never destructive: `git switch` without `--force` or
//! `--discard-changes`, and `git stash` (which keeps everything). Nothing here
//! deletes a branch, resets, or touches a remote.
//!
//! The folder comes from the page (like `artifacts::repo_url`); it must be an existing directory
//! inside a git work tree, and branch names are checked before they reach git.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::State;

use super::ChatsState;
use super::runs::ChatRuns;
use super::worktrees::{Place, WorktreeStore, place_of};
use crate::workspace::git::run_git_with_timeout;

/// Longest a read may wait for git.
const READ_WAIT: Duration = Duration::from_secs(8);
/// Longest a switch, stash or create may take (a big checkout on a slow disk).
const WRITE_WAIT: Duration = Duration::from_secs(60);
/// Branches listed, newest commit first; a repository with more shows the most recent ones.
const MAX_BRANCHES: usize = 60;
/// Uncommitted files named in the confirm dialog; the rest are only counted.
const MAX_DIRTY_LISTED: usize = 8;
/// Longest branch name accepted.
const MAX_NAME: usize = 200;

/// One change at a time: a switch must not overlap another switch or a stash.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

/// How a branch relates to the default branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Relation {
    /// It is the default branch.
    Base,
    /// It has commits the default branch does not.
    Ahead,
    /// Its commits are all in the default branch already.
    Merged,
    /// It points at the same commit as the default branch.
    Same,
    /// There is no default branch to compare with.
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub current: bool,
    pub relation: Relation,
    /// Commits ahead of the default branch (for `Ahead`).
    pub ahead: u32,
    /// The other worktree this branch is checked out in (a job's, say), when a chat can't join
    /// it there. Git refuses to check it out twice, so it can't be picked.
    pub locked_by: Option<String>,
    /// True when it is the branch the project folder is on, seen from a chat elsewhere (T-228).
    pub in_project: bool,
    /// Titles of other chats working on it in their own folder (T-228): picking it shares that.
    pub used_by: Vec<String>,
    /// True when it is checked out in a chat's own folder, whether or not a chat is there now.
    pub in_worktree: bool,
    /// The folder behind `locked_by`, for `for_chats`.
    #[serde(skip)]
    pub held_in: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchList {
    /// False for a missing folder or one that is not a git work tree: the picker stays hidden.
    pub is_repo: bool,
    /// The checked-out branch; none when HEAD is detached.
    pub current: Option<String>,
    /// The default branch the notes compare against.
    pub base: Option<String>,
    pub branches: Vec<BranchInfo>,
    /// False before the first commit: there is nothing to start a branch from.
    pub has_commits: bool,
    /// Uncommitted files, counting untracked ones.
    pub dirty_count: u32,
    /// The first few, as `M path` lines, for the confirm dialog.
    pub dirty_files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SwitchResult {
    pub list: BranchList,
    /// True when the uncommitted changes were stashed first (and are still in `git stash`).
    pub stashed: bool,
}

fn not_a_repo() -> BranchList {
    BranchList {
        is_repo: false,
        current: None,
        base: None,
        branches: Vec::new(),
        has_commits: false,
        dirty_count: 0,
        dirty_files: Vec::new(),
    }
}

/// The folder as a directory inside a git work tree, or why it isn't one.
pub(crate) fn repo_dir(folder: &str) -> Result<PathBuf, String> {
    let dir = PathBuf::from(folder);
    if !dir.is_dir() {
        return Err("This folder no longer exists.".into());
    }
    let inside = run_git_with_timeout(&dir, ["rev-parse", "--is-inside-work-tree"], READ_WAIT)?;
    if inside.success() && inside.stdout.trim() == "true" {
        Ok(dir)
    } else {
        Err("This folder isn't a git repository.".into())
    }
}

/// A branch name git accepts, that can't be read as an option. `@{-1}` style shortcuts and
/// anything git's own ref-name rules reject are refused.
pub(crate) fn check_name(dir: &Path, name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > MAX_NAME {
        return Err("Give the branch a name of up to 200 characters.".into());
    }
    if name.starts_with('-') {
        return Err("A branch name can't start with a dash.".into());
    }
    let full = format!("refs/heads/{name}");
    let ok = run_git_with_timeout(dir, ["check-ref-format", full.as_str()], READ_WAIT)?;
    if ok.success() {
        Ok(())
    } else {
        Err(format!(
            "\"{name}\" isn't a valid branch name. Use letters, digits, / - _ . and no spaces."
        ))
    }
}

pub(crate) fn branch_exists(dir: &Path, name: &str) -> bool {
    let full = format!("refs/heads/{name}");
    run_git_with_timeout(
        dir,
        ["show-ref", "--verify", "--quiet", full.as_str()],
        READ_WAIT,
    )
    .map(|o| o.success())
    .unwrap_or(false)
}

/// `git status --porcelain=v1 -z`: `XY path` entries; a rename or copy is followed by its
/// source path as one more entry, which is skipped. Returns display lines like `M path`.
fn parse_dirty(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut fields = text.split('\0').filter(|f| !f.is_empty());
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        let (code, path) = entry.split_at(2);
        if code.contains('R') || code.contains('C') {
            fields.next();
        }
        let shown = if code == "??" {
            "??".to_string()
        } else {
            code.trim().chars().next().unwrap_or('M').to_string()
        };
        out.push(format!("{shown} {}", path.trim_start()));
    }
    out
}

/// Uncommitted files, or why git could not say (a switch must not guess "clean").
pub(crate) fn dirty_status(dir: &Path) -> Result<Vec<String>, String> {
    let out = run_git_with_timeout(dir, ["status", "--porcelain=v1", "-z"], READ_WAIT)?;
    if out.success() {
        Ok(parse_dirty(&out.stdout))
    } else {
        Err(format!(
            "Couldn't read this folder's changes: {}",
            out.combined_error()
        ))
    }
}

fn dirty_of(dir: &Path) -> Vec<String> {
    dirty_status(dir).unwrap_or_default()
}

/// What the folder is in the middle of (git's own marker files), if anything. Stashing during
/// one would end it for good: `git stash` resets the tree and removes `MERGE_HEAD` and friends.
pub(crate) fn unfinished_operation(dir: &Path) -> Option<&'static str> {
    const MARKERS: [(&str, &str); 7] = [
        ("MERGE_HEAD", "merge"),
        ("CHERRY_PICK_HEAD", "cherry-pick"),
        ("REVERT_HEAD", "revert"),
        ("rebase-merge", "rebase"),
        ("rebase-apply", "rebase"),
        ("BISECT_LOG", "bisect"),
        ("sequencer", "cherry-pick or revert"),
    ];
    MARKERS
        .iter()
        .find(|(marker, _)| {
            run_git_with_timeout(dir, ["rev-parse", "--git-path", marker], READ_WAIT)
                .ok()
                .filter(|o| o.success())
                .map(|o| dir.join(o.stdout.trim()).exists())
                .unwrap_or(false)
        })
        .map(|(_, what)| *what)
}

/// True when some local branch contains HEAD. Switching away from a commit no branch contains
/// would leave it reachable only through the reflog. An unborn HEAD counts as contained.
pub(crate) fn head_is_on_a_branch(dir: &Path) -> bool {
    run_git_with_timeout(
        dir,
        [
            "for-each-ref",
            "--contains",
            "HEAD",
            "--format=%(refname)",
            "refs/heads",
        ],
        READ_WAIT,
    )
    .map(|o| !o.success() || !o.stdout.trim().is_empty())
    .unwrap_or(true)
}

/// Stashes everything uncommitted in `dir`, untracked files too, and returns the entry's commit id;
/// `None` when nothing was saved. Called by `switch_to` and `move_changes`, under `WRITE_LOCK`.
fn stash_all(dir: &Path, message: &str) -> Result<Option<String>, String> {
    let before = stash_tip(dir);
    let pushed = run_git_with_timeout(
        dir,
        ["stash", "push", "--include-untracked", "-m", message],
        WRITE_WAIT,
    );
    // Judge by the stash itself, not the exit code: a timeout can come after the entry
    // exists, and a push that saved nothing (a submodule-only change) still exits 0.
    let after = stash_tip(dir);
    let saved = after.filter(|a| Some(a) != before.as_ref());
    match pushed {
        Ok(o) if o.success() => Ok(saved),
        Ok(o) => Err(format!(
            "Couldn't stash your changes: {}.{}",
            o.combined_error(),
            if saved.is_some() {
                " Some of them may be in `git stash`; check the folder."
            } else {
                ""
            }
        )),
        Err(e) => Err(if saved.is_some() {
            format!("{e}. Your changes are in `git stash`; check the folder before going on.")
        } else {
            e
        }),
    }
}

/// Moves the uncommitted changes of `from` to `to`, a clean worktree of the same repo on the same
/// commit, and returns how many files. Through `git stash`, which both folders share: should
/// anything fail, the changes go back to `from` or stay in the stash, and the error says which.
/// Called by `worktrees::new_branch`.
pub(crate) fn move_changes(from: &Path, to: &Path) -> Result<usize, String> {
    let _one_at_a_time = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let n = dirty_status(from)?.len();
    if n == 0 {
        return Ok(0);
    }
    let Some(id) = stash_all(from, "Central: moving changes to a new branch")? else {
        return Ok(0);
    };
    let applied = run_git_with_timeout(to, ["stash", "apply", "--index", id.as_str()], WRITE_WAIT);
    match applied {
        Ok(o) if o.success() => {
            drop_stash(from, &id);
            Ok(n)
        }
        failed => {
            let why = match failed {
                Ok(o) => o.combined_error(),
                Err(e) => e,
            };
            Err(if pop_stash(from, &id) {
                format!(
                    "Couldn't bring the uncommitted changes: {why}. They are still where they were."
                )
            } else {
                format!(
                    "Couldn't bring the uncommitted changes: {why}. They are safe in `git stash`."
                )
            })
        }
    }
}

/// The commit id of the newest stash entry, if there is one.
fn stash_tip(dir: &Path) -> Option<String> {
    run_git_with_timeout(
        dir,
        ["rev-parse", "-q", "--verify", "refs/stash"],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| o.stdout.trim().to_string())
    .filter(|id| !id.is_empty())
}

/// Puts back exactly the stash entry with this commit id (not whatever is on top: another
/// process may have pushed one since). False when it could not be found or applied.
fn pop_stash(dir: &Path, id: &str) -> bool {
    stash_entry(dir, id).is_some_and(|entry| {
        run_git_with_timeout(dir, ["stash", "pop", entry.as_str()], WRITE_WAIT)
            .map(|o| o.success())
            .unwrap_or(false)
    })
}

/// Drops exactly this stash entry. Left behind when that fails: an extra copy does no harm.
fn drop_stash(dir: &Path, id: &str) {
    if let Some(entry) = stash_entry(dir, id) {
        let _ = run_git_with_timeout(dir, ["stash", "drop", entry.as_str()], READ_WAIT);
    }
}

/// The `stash@{n}` name this commit id has right now.
fn stash_entry(dir: &Path, id: &str) -> Option<String> {
    let list = run_git_with_timeout(dir, ["stash", "list", "--format=%H"], READ_WAIT)
        .ok()
        .filter(|o| o.success())?;
    let index = list.stdout.lines().position(|l| l.trim() == id)?;
    Some(format!("stash@{{{index}}}"))
}

pub(crate) fn current_of(dir: &Path) -> Option<String> {
    let out = run_git_with_timeout(dir, ["branch", "--show-current"], READ_WAIT).ok()?;
    let name = out.stdout.trim();
    (out.success() && !name.is_empty()).then(|| name.to_string())
}

/// The default branch: what `origin/HEAD` points at, else `main` or `master`, when it exists here.
pub(crate) fn base_of(dir: &Path) -> Option<String> {
    let from_origin = run_git_with_timeout(
        dir,
        ["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .and_then(|o| o.stdout.trim().strip_prefix("origin/").map(str::to_string));
    from_origin
        .into_iter()
        .chain(["main", "master"].map(String::from))
        .find(|name| branch_exists(dir, name))
}

/// Branch, the other worktree it is checked out in and that folder's own name, from `git worktree list --porcelain`.
fn locked_branches(dir: &Path) -> Vec<(String, String, String)> {
    let here = run_git_with_timeout(dir, ["rev-parse", "--show-toplevel"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
        .map(|o| same_path_key(o.stdout.trim()))
        .unwrap_or_default();
    let Some(list) = run_git_with_timeout(dir, ["worktree", "list", "--porcelain"], READ_WAIT)
        .ok()
        .filter(|o| o.success())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for block in list.stdout.split("\n\n") {
        let mut path = None;
        let mut branch = None;
        for line in block.lines() {
            if let Some(p) = line.strip_prefix("worktree ") {
                path = Some(p.trim().to_string());
            } else if let Some(b) = line.strip_prefix("branch refs/heads/") {
                branch = Some(b.trim().to_string());
            }
        }
        if let (Some(path), Some(branch)) = (path, branch)
            && same_path_key(&path) != here
        {
            let label = path
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&path)
                .to_string();
            out.push((branch, path, label));
        }
    }
    out
}

pub(crate) fn same_path_key(p: &str) -> String {
    p.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// The folder's branches and uncommitted files. A folder that isn't a repository is `is_repo: false`.
pub fn list_of(folder: &str) -> BranchList {
    let Ok(dir) = repo_dir(folder) else {
        return not_a_repo();
    };
    let current = current_of(&dir);
    let base = base_of(&dir);
    let locks = locked_branches(&dir);
    let refs = run_git_with_timeout(
        &dir,
        [
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:lstrip=2)\t%(objectname)",
            "refs/heads",
        ],
        READ_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| o.stdout)
    .unwrap_or_default();
    let rows: Vec<(String, String)> = refs
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(n, id)| (n.to_string(), id.to_string()))
        .collect();
    let base_tip = base
        .as_ref()
        .and_then(|b| rows.iter().find(|(n, _)| n == b))
        .map(|(_, id)| id.clone());
    let merged: HashSet<String> = base
        .as_ref()
        .and_then(|b| {
            run_git_with_timeout(
                &dir,
                [
                    "branch",
                    "--merged",
                    b.as_str(),
                    "--format=%(refname:short)",
                ],
                READ_WAIT,
            )
            .ok()
        })
        .filter(|o| o.success())
        .map(|o| o.stdout.lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default();

    let mut branches: Vec<BranchInfo> = rows
        .iter()
        .take(MAX_BRANCHES)
        .map(|(name, tip)| {
            let (relation, ahead) = match (&base, &base_tip) {
                (Some(b), _) if b == name => (Relation::Base, 0),
                (Some(b), Some(base_id)) => {
                    if tip == base_id {
                        (Relation::Same, 0)
                    } else if merged.contains(name) {
                        (Relation::Merged, 0)
                    } else {
                        let range = format!("{b}..{name}");
                        let n = run_git_with_timeout(
                            &dir,
                            ["rev-list", "--count", range.as_str()],
                            READ_WAIT,
                        )
                        .ok()
                        .filter(|o| o.success())
                        .and_then(|o| o.stdout.trim().parse::<u32>().ok())
                        .unwrap_or(0);
                        (Relation::Ahead, n)
                    }
                }
                _ => (Relation::Unknown, 0),
            };
            let lock = locks.iter().find(|(b, _, _)| b == name);
            BranchInfo {
                name: name.clone(),
                current: current.as_deref() == Some(name.as_str()),
                relation,
                ahead,
                locked_by: lock.map(|(_, _, label)| label.clone()),
                in_project: false,
                in_worktree: false,
                used_by: Vec::new(),
                held_in: lock.map(|(_, path, _)| path.clone()),
            }
        })
        .collect();
    // The branch in use is always listed, even in a repository with more branches than fit.
    if let Some(cur) = &current
        && !branches.iter().any(|b| &b.name == cur)
    {
        branches.insert(
            0,
            BranchInfo {
                name: cur.clone(),
                current: true,
                relation: Relation::Unknown,
                ahead: 0,
                locked_by: None,
                in_project: false,
                in_worktree: false,
                used_by: Vec::new(),
                held_in: None,
            },
        );
    }
    let dirty = dirty_of(&dir);
    BranchList {
        is_repo: true,
        current,
        base,
        branches,
        has_commits: !rows.is_empty(),
        dirty_count: dirty.len() as u32,
        dirty_files: dirty.into_iter().take(MAX_DIRTY_LISTED).collect(),
    }
}

/// Switches to an existing local branch. With `stash`, uncommitted changes (untracked files too)
/// are stashed first under a named entry; if the switch then fails, they are put back.
pub fn switch_to(folder: &str, branch: &str, stash: bool) -> Result<SwitchResult, String> {
    let dir = repo_dir(folder)?;
    check_name(&dir, branch)?;
    if !branch_exists(&dir, branch) {
        return Err(format!("There is no branch named \"{branch}\" here."));
    }
    if let Some(what) = unfinished_operation(&dir) {
        return Err(format!("Finish or abort the {what} in this folder first."));
    }
    if current_of(&dir).is_none() && !head_is_on_a_branch(&dir) {
        return Err(
            "This folder is on a commit that no branch contains. Create a branch here first, \
             or those commits would only be reachable through the reflog."
                .into(),
        );
    }
    let _one_at_a_time = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dirty = dirty_status(&dir)?;
    // The stash entry this call created, by commit id; none when nothing was saved.
    let saved = if stash && !dirty.is_empty() {
        stash_all(&dir, &format!("Central: before switching to {branch}"))?
    } else {
        None
    };
    match run_git_with_timeout(&dir, ["switch", branch], WRITE_WAIT) {
        Ok(o) if o.success() => {}
        Ok(o) => {
            let reason = o.combined_error();
            let restored = saved.as_deref().is_none_or(|id| pop_stash(&dir, id));
            return Err(if restored {
                format!("Couldn't switch to {branch}: {reason}")
            } else {
                format!(
                    "Couldn't switch to {branch}: {reason}. Your changes are still in `git stash`."
                )
            });
        }
        // Git was killed part-way: the tree may be half switched, so putting the stash back
        // now could pile conflicts on top. Leave it in the stash and say so.
        Err(e) => {
            return Err(if saved.is_some() {
                format!(
                    "Couldn't switch to {branch}: {e}. Your changes are safe in `git stash`; check the folder first."
                )
            } else {
                format!("Couldn't switch to {branch}: {e}")
            });
        }
    }
    Ok(SwitchResult {
        list: list_of(folder),
        stashed: saved.is_some(),
    })
}

/// `list_of` as one chat sees it (T-228): a branch in the project folder or in another chat's
/// worktree can be picked, because the chat then works there too. `titles` names the chats in a
/// folder. Called by `list_branches`.
pub fn for_chats(
    store: &WorktreeStore,
    folder: &str,
    titles: impl Fn(&str) -> Vec<String>,
) -> BranchList {
    let mut list = list_of(folder);
    let home = store.home_of(folder);
    for b in &mut list.branches {
        let Some(held) = &b.held_in else { continue };
        match place_of(store, &home, held) {
            Place::Project => (b.locked_by, b.in_project) = (None, true),
            Place::Chat(path) => {
                (b.locked_by, b.in_worktree, b.used_by) = (None, true, titles(&path));
            }
            Place::Elsewhere => {}
        }
    }
    list
}

/// The folder's local branches and uncommitted files (T-096), and who works on each (T-228).
#[tauri::command]
pub fn list_branches(chats: State<'_, ChatsState>, folder: String) -> BranchList {
    for_chats(&chats.worktrees, &folder, |path| chats.titles_in(path))
}

/// Switches the project folder itself to a local branch, which every chat working in it follows;
/// `stash` stashes uncommitted changes first (T-096). Refused while one of them is replying.
#[tauri::command]
pub fn switch_branch(
    app: tauri::AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    folder: String,
    branch: String,
    stash: bool,
) -> Result<SwitchResult, String> {
    if let Some(title) = super::moves::replying_in(&chats, &runs, &folder, None) {
        return Err(format!(
            "\"{title}\" is working in this folder. Wait for its reply to finish."
        ));
    }
    let done = switch_to(&folder, &branch, stash)?;
    super::moves::refresh_chats(&app);
    Ok(SwitchResult {
        list: for_chats(&chats.worktrees, &folder, |path| chats.titles_in(path)),
        ..done
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?} failed");
    }

    /// A repository on `main` with one commit.
    fn repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "central-hub-branches-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        dir
    }

    fn s(p: &Path) -> String {
        p.display().to_string()
    }

    #[test]
    fn dirty_lines_cover_each_kind_and_skip_a_rename_source() {
        let text = " M a.ts\0A  b.ts\0?? c.ts\0R  new.md\0old.md\0 D d.ts\0";
        assert_eq!(
            parse_dirty(text),
            vec!["M a.ts", "A b.ts", "?? c.ts", "R new.md", "D d.ts"]
        );
        assert!(parse_dirty("").is_empty());
    }

    #[test]
    fn a_folder_that_is_not_a_repository_is_hidden_not_an_error() {
        let dir =
            std::env::temp_dir().join(format!("central-hub-branches-{}-plain", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert!(!list_of(&s(&dir)).is_repo);
        assert!(!list_of("Z:\\definitely\\not\\here").is_repo);
        assert!(switch_to(&s(&dir), "main", false).is_err());
    }

    #[test]
    fn lists_branches_with_their_relation_and_the_dirty_files() {
        let dir = repo("list");
        git(&dir, &["switch", "-q", "-c", "feat/x"]);
        fs::write(dir.join("b.txt"), "x\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "x"]);
        git(&dir, &["branch", "same-as-main", "main"]);
        fs::write(dir.join("a.txt"), "changed\n").unwrap();
        fs::write(dir.join("new.txt"), "n\n").unwrap();
        let list = list_of(&s(&dir));
        assert!(list.is_repo);
        assert_eq!(list.current.as_deref(), Some("feat/x"));
        assert_eq!(list.base.as_deref(), Some("main"));
        let by = |n: &str| list.branches.iter().find(|b| b.name == n).unwrap().clone();
        assert_eq!(by("main").relation, Relation::Base);
        assert_eq!(by("same-as-main").relation, Relation::Same);
        assert_eq!(by("feat/x").relation, Relation::Ahead);
        assert_eq!(by("feat/x").ahead, 1);
        assert!(by("feat/x").current);
        assert_eq!(list.dirty_count, 2);
        assert!(list.dirty_files.contains(&"?? new.txt".to_string()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_branch_checked_out_in_another_worktree_is_locked() {
        let dir = repo("lock");
        let other = std::env::temp_dir().join(format!(
            "central-hub-branches-{}-lock-wt",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&other);
        git(
            &dir,
            &["worktree", "add", "-q", "-b", "hub/job-1", &s(&other)],
        );
        let list = list_of(&s(&dir));
        let job = list
            .branches
            .iter()
            .find(|b| b.name == "hub/job-1")
            .unwrap();
        assert_eq!(
            job.locked_by.as_deref(),
            Some(other.file_name().unwrap().to_str().unwrap())
        );
        assert!(
            list.branches
                .iter()
                .find(|b| b.name == "main")
                .unwrap()
                .locked_by
                .is_none()
        );
        assert!(switch_to(&s(&dir), "hub/job-1", false).is_err());
        let _ = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["worktree", "remove", "--force"])
            .arg(&other)
            .output();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn switching_with_stash_keeps_the_changes_in_the_stash() {
        let dir = repo("stash");
        git(&dir, &["branch", "other"]);
        fs::write(dir.join("a.txt"), "edited\n").unwrap();
        fs::write(dir.join("new.txt"), "n\n").unwrap();
        let done = switch_to(&s(&dir), "other", true).unwrap();
        assert!(done.stashed);
        assert_eq!(done.list.current.as_deref(), Some("other"));
        assert_eq!(done.list.dirty_count, 0);
        // git on Windows may check files out with CRLF line endings.
        let restored = fs::read_to_string(dir.join("a.txt")).unwrap();
        assert_eq!(restored.replace("\r\n", "\n"), "one\n");
        assert!(!dir.join("new.txt").exists());
        let stash = run_git_with_timeout(&dir, ["stash", "list"], READ_WAIT)
            .unwrap()
            .stdout;
        assert!(
            stash.contains("Central: before switching to other"),
            "{stash}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_switch_puts_back_its_own_stash_and_leaves_older_ones() {
        let dir = repo("restore");
        let other = std::env::temp_dir().join(format!(
            "central-hub-branches-{}-restore-wt",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&other);
        // An older stash the owner made themselves.
        fs::write(dir.join("a.txt"), "older work\n").unwrap();
        git(&dir, &["stash", "push", "-q", "-m", "owner's own"]);
        // The target branch is checked out in another worktree: it exists, so the stash goes
        // ahead, and then git refuses the switch.
        git(&dir, &["worktree", "add", "-q", "-b", "taken", &s(&other)]);
        fs::write(dir.join("a.txt"), "mine\n").unwrap();
        fs::write(dir.join("new.txt"), "n\n").unwrap();
        let err = switch_to(&s(&dir), "taken", true).unwrap_err();
        assert!(err.contains("Couldn't switch"), "{err}");
        assert_eq!(
            fs::read_to_string(dir.join("a.txt"))
                .unwrap()
                .replace("\r\n", "\n"),
            "mine\n"
        );
        assert!(dir.join("new.txt").exists());
        let stashes = run_git_with_timeout(&dir, ["stash", "list"], READ_WAIT)
            .unwrap()
            .stdout;
        assert_eq!(stashes.lines().count(), 1, "{stashes}");
        assert!(stashes.contains("owner's own"), "{stashes}");
        let _ = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["worktree", "remove", "--force"])
            .arg(&other)
            .output();
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&other);
    }

    #[test]
    fn a_merge_in_progress_is_refused_before_anything_is_stashed() {
        let dir = repo("merging");
        git(&dir, &["switch", "-q", "-c", "other"]);
        fs::write(dir.join("b.txt"), "b\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "b"]);
        git(&dir, &["switch", "-q", "main"]);
        git(&dir, &["merge", "-q", "--no-commit", "--no-ff", "other"]);
        let err = switch_to(&s(&dir), "other", true).unwrap_err();
        assert!(err.contains("merge"), "{err}");
        let stashes = run_git_with_timeout(&dir, ["stash", "list"], READ_WAIT)
            .unwrap()
            .stdout;
        assert!(stashes.trim().is_empty(), "{stashes}");
        assert!(dir.join("b.txt").exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commits_on_a_detached_head_are_not_left_behind() {
        let dir = repo("detached");
        git(&dir, &["switch", "-q", "--detach"]);
        // Still on main's commit: a branch contains it, so leaving is fine.
        assert!(switch_to(&s(&dir), "main", false).is_ok());
        git(&dir, &["switch", "-q", "--detach"]);
        fs::write(dir.join("a.txt"), "only here\n").unwrap();
        git(&dir, &["commit", "-q", "-am", "orphan"]);
        git(&dir, &["branch", "elsewhere", "main"]);
        let err = switch_to(&s(&dir), "elsewhere", false).unwrap_err();
        assert!(err.contains("no branch contains"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn switching_without_stash_carries_changes_or_refuses_on_conflict() {
        let dir = repo("carry");
        git(&dir, &["switch", "-q", "-c", "other"]);
        fs::write(dir.join("a.txt"), "other side\n").unwrap();
        git(&dir, &["commit", "-q", "-am", "other"]);
        git(&dir, &["switch", "-q", "main"]);
        fs::write(dir.join("new.txt"), "n\n").unwrap();
        // No conflict: the untracked file comes along.
        assert!(switch_to(&s(&dir), "other", false).is_ok());
        assert!(dir.join("new.txt").exists());
        // Conflict: a local edit to a file that differs on the target is refused, edit kept.
        git(&dir, &["switch", "-q", "main"]);
        fs::write(dir.join("a.txt"), "mine\n").unwrap();
        let err = switch_to(&s(&dir), "other", false).unwrap_err();
        assert!(err.contains("Couldn't switch"), "{err}");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).unwrap(), "mine\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_branch_names_are_refused() {
        let dir = repo("names");
        assert!(check_name(&dir, "feat/new-thing").is_ok());
        for bad in [
            "",
            "-D",
            "--force",
            "has space",
            "a..b",
            "x~1",
            "@{-1}",
            "end.lock",
            "/lead",
        ] {
            assert!(check_name(&dir, bad).is_err(), "{bad:?} should be refused");
        }
        assert!(switch_to(&s(&dir), "-f", false).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
