//! Artifacts panel back end (T-064): read-only views of a project folder for the code
//! artifacts (file tree with git status, file viewer and editor, diff of the agent's edits,
//! git history) plus the two writes the owner can make from the panel: saving a file from
//! the editor and reverting one diff hunk. Every path is resolved inside the folder the
//! artifact was opened on; `..`, absolute paths, symlinks that leave the folder and `.git/`
//! are refused. A reverted hunk is saved as a patch in the hub's data folder first, so the
//! owner can put it back (`artifact_reapply_hunk`).

pub mod data;
#[cfg(test)]
mod data_tests;
pub mod preview;
#[cfg(test)]
mod preview_tests;
pub mod repo;
pub mod slides;
#[cfg(test)]
mod slides_tests;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::State;

use std::ffi::{OsStr, OsString};

use crate::workspace::git::{self, GitOutput, normalize_git_path};

/// Settings that make git's output the same on every machine: file names unquoted (so
/// non-ASCII names read as they are) and diffs with `a/` and `b/` prefixes, whatever the
/// owner's own git config says.
const GIT_FIXED: [&str; 8] = [
    "-c",
    "core.quotePath=false",
    "-c",
    "diff.noprefix=false",
    "-c",
    "diff.mnemonicPrefix=false",
    "-c",
    "color.ui=never",
];

fn fixed_args<I, S>(args: I) -> Vec<OsString>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    GIT_FIXED
        .iter()
        .map(OsString::from)
        .chain(args.into_iter().map(|a| a.as_ref().to_os_string()))
        .collect()
}

fn run_git<I, S>(root: &Path, args: I) -> Result<GitOutput, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git::run_git(root, fixed_args(args))
}

fn run_git_ok<I, S>(root: &Path, args: I) -> Result<String, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    git::run_git_ok(root, fixed_args(args))
}

/// Files listed in one tree; a bigger folder is cut and says so.
pub const MAX_TREE_FILES: usize = 20_000;
/// Largest file the viewer opens.
pub const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// Largest diff sent to the panel.
pub const MAX_DIFF_BYTES: usize = 4 * 1024 * 1024;
/// Untracked files bigger than this show as added without their lines.
const MAX_UNTRACKED_DIFF_BYTES: u64 = 512 * 1024;
/// Commits listed in the git artifact.
pub const MAX_LOG: usize = 500;
/// Git's well-known empty tree, the base of a repository with no commit yet.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// Folders skipped when listing a folder that isn't a git repository.
const SKIP_DIRS: [&str; 6] = [
    "node_modules",
    ".git",
    "target",
    "dist",
    ".venv",
    "__pycache__",
];

/// Where reverted hunks are kept so they can be put back.
pub struct ArtifactsState {
    patches_dir: PathBuf,
}

impl ArtifactsState {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            patches_dir: data_dir.join("artifacts").join("reverted"),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TreeFile {
    /// Path relative to the root, with `/` separators.
    pub path: String,
    /// Two-letter `git status --porcelain` code (`" M"`, `"??"`, `"A "` ...); absent when clean.
    pub status: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeListing {
    pub root: String,
    pub is_repo: bool,
    /// Current branch, or a short commit id when detached; absent outside git.
    pub branch: Option<String>,
    pub files: Vec<TreeFile>,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub path: String,
    /// UTF-8 text; absent for binary or oversized files.
    pub text: Option<String>,
    pub binary: bool,
    pub too_large: bool,
    pub size: u64,
    pub modified_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffResult {
    pub is_repo: bool,
    /// What the diff is against, as the owner should read it ("HEAD", "hub/job-12").
    pub base_label: String,
    /// The commit the diff is against.
    pub base_commit: Option<String>,
    /// Unified diff text (git format), tracked changes first, then untracked files.
    pub diff: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub time_ms: u64,
    pub subject: String,
    /// Branch and tag names pointing here (`HEAD -> main`, `origin/main`, `tag: v1`).
    pub refs: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitLog {
    pub is_repo: bool,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub commits: Vec<Commit>,
    /// Uncommitted changes in the working tree, as status codes per path.
    pub dirty: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitFile {
    pub path: String,
    /// `A`, `M`, `D`, `R` ... from `--name-status`.
    pub status: String,
    /// Absent for binary files.
    pub added: Option<u64>,
    pub removed: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetail {
    pub sha: String,
    pub author: String,
    pub time_ms: u64,
    pub message: String,
    pub files: Vec<CommitFile>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RevertResult {
    /// Name of the saved patch, for `artifact_reapply_hunk`.
    pub backup_id: String,
}

// ---------------------------------------------------------------------------------------
// Path rules

/// The folder an artifact was opened on: absolute, existing, canonical.
pub fn resolve_root(root: &str) -> Result<PathBuf, String> {
    // Network paths and odd roots are refused before the disk is touched; so is a folder that is, or
    // sits inside, a place that holds secrets (T-089 review).
    let text = crate::files::guard::pre_check_root(root)?;
    let p = Path::new(&text);
    if !p.is_absolute() {
        return Err("The artifact's folder must be a full path.".into());
    }
    let canon = fs::canonicalize(p).map_err(|_| format!("The folder {root} doesn't exist."))?;
    if !canon.is_dir() {
        return Err(format!("{root} isn't a folder."));
    }
    crate::files::guard::post_check_root(&canon)?;
    Ok(canon)
}

/// Checks a root-relative path: no absolute part, no `..`, nothing inside `.git`.
pub fn check_relative(rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim().replace('\\', "/");
    if rel.is_empty() {
        return Err("No file was named.".into());
    }
    let path = PathBuf::from(&rel);
    let mut out = PathBuf::new();
    for (i, c) in path.components().enumerate() {
        match c {
            Component::Normal(part) => {
                if i == 0 && part.to_string_lossy().eq_ignore_ascii_case(".git") {
                    return Err("Files inside .git can't be opened here.".into());
                }
                out.push(part);
            }
            Component::CurDir => {}
            _ => return Err(format!("{rel} isn't a path inside this folder.")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err("No file was named.".into());
    }
    Ok(out)
}

/// Resolves `rel` inside `root` and refuses anything that ends up outside it (symlinks
/// included). `must_exist` false allows a new file whose parent folder exists.
pub fn resolve_in_root(root: &Path, rel: &str, must_exist: bool) -> Result<PathBuf, String> {
    let rel_path = check_relative(rel)?;
    let joined = root.join(&rel_path);
    let probe = if joined.exists() {
        joined.clone()
    } else if must_exist {
        return Err(format!("{rel} doesn't exist any more."));
    } else {
        joined
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| format!("{rel} has no folder."))?
    };
    let canon = fs::canonicalize(&probe).map_err(|_| format!("{rel} can't be read."))?;
    if !canon.starts_with(root) {
        return Err(format!("{rel} points outside this folder."));
    }
    Ok(joined)
}

fn modified_ms(path: &Path) -> u64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64)
}

fn is_repo(root: &Path) -> bool {
    run_git_ok(root, ["rev-parse", "--is-inside-work-tree"]).is_ok_and(|s| s == "true")
}

fn current_branch(root: &Path) -> Option<String> {
    if let Ok(b) = run_git_ok(root, ["symbolic-ref", "--quiet", "--short", "HEAD"])
        && !b.is_empty()
    {
        return Some(b);
    }
    run_git_ok(root, ["rev-parse", "--short", "HEAD"])
        .ok()
        .filter(|s| !s.is_empty())
}

/// A git ref or commit the owner's UI may name: no option-looking or odd characters.
pub fn valid_ref(r: &str) -> bool {
    !r.is_empty()
        && r.len() <= 200
        && !r.starts_with('-')
        && !r.contains("..")
        && r.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '.' | '~' | '^'))
}

fn valid_sha(s: &str) -> bool {
    (4..=64).contains(&s.len()) && s.chars().all(|c| c.is_ascii_hexdigit())
}

// ---------------------------------------------------------------------------------------
// Tree

/// Parses `git status --porcelain=v1 -z`: renames carry the old path as the next entry.
pub fn parse_status_z(raw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut parts = raw.split('\0');
    while let Some(entry) = parts.next() {
        if entry.len() < 4 {
            continue;
        }
        let code = &entry[..2];
        let path = entry[3..].to_string();
        if code.starts_with('R') || code.starts_with('C') {
            parts.next(); // the old name
        }
        out.insert(path, code.to_string());
    }
    out
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>, cap: usize) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= cap {
            return true;
        }
        let Ok(kind) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if kind.is_dir() {
            if SKIP_DIRS.contains(&name.as_str()) {
                continue;
            }
            if walk(root, &e.path(), out, cap) {
                return true;
            }
        } else if kind.is_file()
            && let Ok(rel) = e.path().strip_prefix(root)
        {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
    false
}

pub fn list_tree(root: &Path, cap: usize) -> Result<TreeListing, String> {
    let root_str = normalize_git_path(root).to_string_lossy().into_owned();
    if !is_repo(root) {
        let mut files = Vec::new();
        let truncated = walk(root, root, &mut files, cap);
        return Ok(TreeListing {
            root: root_str,
            is_repo: false,
            branch: None,
            files: files
                .into_iter()
                .map(|path| TreeFile { path, status: None })
                .collect(),
            truncated,
        });
    }
    let listed = run_git(
        root,
        [
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ],
    )?;
    if !listed.success() {
        return Err(listed.combined_error());
    }
    let status = run_git(
        root,
        ["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    let statuses = if status.success() {
        parse_status_z(&status.stdout)
    } else {
        BTreeMap::new()
    };
    let mut seen = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    let mut truncated = false;
    for path in listed.stdout.split('\0').filter(|p| !p.is_empty()) {
        if !seen.insert(path.to_string()) {
            continue; // ls-files repeats paths with merge conflicts
        }
        if files.len() >= cap {
            truncated = true;
            break;
        }
        files.push(TreeFile {
            path: path.to_string(),
            status: statuses.get(path).cloned(),
        });
    }
    // Staged renames and deletions aren't in ls-files output under their status path.
    for (path, code) in &statuses {
        if !seen.contains(path) && files.len() < cap {
            seen.insert(path.clone());
            files.push(TreeFile {
                path: path.clone(),
                status: Some(code.clone()),
            });
        }
    }
    Ok(TreeListing {
        root: root_str,
        is_repo: true,
        branch: current_branch(root),
        files,
        truncated,
    })
}

// ---------------------------------------------------------------------------------------
// Files

pub fn read_file(root: &Path, rel: &str) -> Result<FileContent, String> {
    let path = resolve_in_root(root, rel, true)?;
    let meta = fs::metadata(&path).map_err(|e| format!("{rel} can't be read: {e}"))?;
    if !meta.is_file() {
        return Err(format!("{rel} isn't a file."));
    }
    let size = meta.len();
    let base = FileContent {
        path: rel.replace('\\', "/"),
        text: None,
        binary: false,
        too_large: false,
        size,
        modified_ms: modified_ms(&path),
    };
    if size > MAX_FILE_BYTES {
        return Ok(FileContent {
            too_large: true,
            ..base
        });
    }
    let bytes = fs::read(&path).map_err(|e| format!("{rel} can't be read: {e}"))?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Ok(FileContent {
            binary: true,
            ..base
        });
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(FileContent {
            text: Some(text),
            ..base
        }),
        Err(_) => Ok(FileContent {
            binary: true,
            ..base
        }),
    }
}

/// Saves the editor's text. `expected_modified_ms` is the time the editor loaded; when the
/// file changed on disk since (the agent edited it), the save is refused so neither side's
/// work is lost silently. Returns the new modified time.
pub fn write_file(
    root: &Path,
    rel: &str,
    text: &str,
    expected_modified_ms: Option<u64>,
) -> Result<u64, String> {
    let path = resolve_in_root(root, rel, false)?;
    if path.is_dir() {
        return Err(format!("{rel} is a folder."));
    }
    if let Some(expected) = expected_modified_ms
        && path.exists()
        && modified_ms(&path) != expected
    {
        return Err(format!(
            "{rel} changed on disk after you opened it. Reload it, then make your edit again."
        ));
    }
    fs::write(&path, text).map_err(|e| format!("{rel} couldn't be saved: {e}"))?;
    Ok(modified_ms(&path))
}

// ---------------------------------------------------------------------------------------
// Diff

fn untracked_diff(root: &Path, rel: &str) -> Option<String> {
    let path = resolve_in_root(root, rel, true).ok()?;
    let meta = fs::metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let head = format!("diff --git a/{rel} b/{rel}\nnew file mode 100644\n");
    if meta.len() > MAX_UNTRACKED_DIFF_BYTES {
        return Some(format!("{head}Binary files /dev/null and b/{rel} differ\n"));
    }
    let bytes = fs::read(&path).ok()?;
    let Ok(text) = String::from_utf8(bytes) else {
        return Some(format!("{head}Binary files /dev/null and b/{rel} differ\n"));
    };
    if text.contains('\0') {
        return Some(format!("{head}Binary files /dev/null and b/{rel} differ\n"));
    }
    if text.is_empty() {
        return Some(head);
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut out = format!(
        "{head}--- /dev/null\n+++ b/{rel}\n@@ -0,0 +1,{} @@\n",
        lines.len()
    );
    for line in &lines {
        out.push('+');
        out.push_str(line);
    }
    if !text.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
    Some(out)
}

/// Diff of the working tree against `base` (default `HEAD`). For a branch base the diff is
/// against the merge base, so a job task shows only its own work. `only` limits it to one path.
pub fn diff(root: &Path, base: Option<&str>, only: Option<&str>) -> Result<DiffResult, String> {
    if !is_repo(root) {
        return Ok(DiffResult {
            is_repo: false,
            base_label: String::new(),
            base_commit: None,
            diff: String::new(),
            truncated: false,
        });
    }
    let label = base.unwrap_or("HEAD").trim().to_string();
    if !valid_ref(&label) {
        return Err(format!("{label} isn't a branch or commit name."));
    }
    let only = only.map(check_relative).transpose()?;
    let only_git = only
        .as_ref()
        .map(|p| p.to_string_lossy().replace('\\', "/"));
    let has_head = run_git_ok(root, ["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok();
    let base_commit = if !has_head {
        EMPTY_TREE.to_string()
    } else if label == "HEAD" {
        run_git_ok(root, ["rev-parse", "HEAD"])?
    } else {
        let spec = format!("{label}^{{commit}}");
        run_git_ok(root, ["rev-parse", "--verify", "--quiet", &spec])
            .map_err(|_| format!("{label} doesn't exist in this repository."))?;
        run_git_ok(root, ["merge-base", &label, "HEAD"])?
    };
    let mut args: Vec<String> = [
        "diff",
        "--no-color",
        "--no-ext-diff",
        "-M",
        base_commit.as_str(),
        "--",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(p) = &only_git {
        args.push(p.clone());
    }
    let tracked = run_git(root, &args)?;
    if !tracked.success() {
        return Err(tracked.combined_error());
    }
    let mut text = tracked.stdout;
    let mut ls_args = vec!["ls-files", "-z", "--others", "--exclude-standard"];
    if let Some(p) = &only_git {
        ls_args.push("--");
        ls_args.push(p);
    }
    let untracked = run_git(root, &ls_args)?;
    if untracked.success() {
        for rel in untracked.stdout.split('\0').filter(|p| !p.is_empty()) {
            if text.len() > MAX_DIFF_BYTES {
                break;
            }
            if let Some(d) = untracked_diff(root, rel) {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&d);
            }
        }
    }
    let truncated = text.len() > MAX_DIFF_BYTES;
    if truncated {
        let mut cut = MAX_DIFF_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        // Keep whole files only, so the panel never shows half a hunk.
        let keep = text[..cut].rfind("\ndiff --git ").map_or(0, |i| i + 1);
        text.truncate(keep);
    }
    Ok(DiffResult {
        is_repo: true,
        base_label: label,
        base_commit: Some(base_commit),
        diff: text,
        truncated,
    })
}

/// The paths a patch touches, from its `---`/`+++` headers, each checked against the root.
pub fn patch_paths(patch: &str) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    for line in patch.lines() {
        let rest = line
            .strip_prefix("--- ")
            .or_else(|| line.strip_prefix("+++ "));
        let Some(rest) = rest else { continue };
        let rest = rest.split('\t').next().unwrap_or(rest).trim();
        if rest == "/dev/null" {
            continue;
        }
        let rel = rest
            .strip_prefix("a/")
            .or_else(|| rest.strip_prefix("b/"))
            .ok_or_else(|| "The hunk has an unexpected file header.".to_string())?;
        check_relative(rel)?;
        if !paths.iter().any(|p| p == rel) {
            paths.push(rel.to_string());
        }
    }
    if paths.is_empty() {
        return Err("The hunk names no file.".into());
    }
    if patch.contains("\nGIT binary patch") {
        return Err("Binary changes can't be reverted from the panel.".into());
    }
    Ok(paths)
}

fn now_id() -> String {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}-{:09}", d.as_secs(), d.subsec_nanos())
}

/// Takes one hunk (or a whole file's patch) back out of the working tree. The patch is saved
/// under `patches_dir` first; `git apply --check` runs before anything changes.
pub fn revert_hunk(root: &Path, patches_dir: &Path, patch: &str) -> Result<RevertResult, String> {
    if !is_repo(root) {
        return Err("Reverting needs a git repository.".into());
    }
    patch_paths(patch)?;
    fs::create_dir_all(patches_dir).map_err(|e| format!("The backup folder can't be made: {e}"))?;
    let id = now_id();
    let file = patches_dir.join(format!("{id}.patch"));
    let mut body = patch.to_string();
    if !body.ends_with('\n') {
        body.push('\n');
    }
    fs::write(&file, &body).map_err(|e| format!("The backup couldn't be saved: {e}"))?;
    let file_arg = normalize_git_path(&file).to_string_lossy().into_owned();
    let check = run_git(root, ["apply", "--check", "-R", "--recount", &file_arg])?;
    if !check.success() {
        let _ = fs::remove_file(&file);
        return Err(format!(
            "The file changed since the diff was loaded, so nothing was reverted. Refresh the diff and try again. ({})",
            check.combined_error()
        ));
    }
    let applied = run_git(root, ["apply", "-R", "--recount", &file_arg])?;
    if !applied.success() {
        return Err(applied.combined_error());
    }
    fs::write(
        patches_dir.join(format!("{id}.root")),
        normalize_git_path(root).to_string_lossy().as_bytes(),
    )
    .map_err(|e| format!("The backup couldn't be saved: {e}"))?;
    Ok(RevertResult { backup_id: id })
}

/// Puts a reverted hunk back (Undo). Only for the folder it came from.
pub fn reapply_hunk(root: &Path, patches_dir: &Path, backup_id: &str) -> Result<(), String> {
    if backup_id.is_empty() || !backup_id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err("That undo isn't available.".into());
    }
    let file = patches_dir.join(format!("{backup_id}.patch"));
    let saved_root = fs::read_to_string(patches_dir.join(format!("{backup_id}.root")))
        .map_err(|_| "That undo isn't available any more.".to_string())?;
    if Path::new(saved_root.trim()) != normalize_git_path(root) {
        return Err("That undo belongs to another folder.".into());
    }
    let file_arg = normalize_git_path(&file).to_string_lossy().into_owned();
    let check = run_git(root, ["apply", "--check", "--recount", &file_arg])?;
    if !check.success() {
        return Err(format!(
            "The file changed since the revert, so the change can't be put back. ({})",
            check.combined_error()
        ));
    }
    let applied = run_git(root, ["apply", "--recount", &file_arg])?;
    if !applied.success() {
        return Err(applied.combined_error());
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------
// Git history

pub fn parse_log(raw: &str) -> Vec<Commit> {
    raw.split('\x1e')
        .filter_map(|rec| {
            let rec = rec.trim_start_matches('\n');
            if rec.trim().is_empty() {
                return None;
            }
            let f: Vec<&str> = rec.split('\x1f').collect();
            if f.len() < 6 {
                return None;
            }
            Some(Commit {
                sha: f[0].to_string(),
                parents: f[1].split_whitespace().map(str::to_string).collect(),
                author: f[2].to_string(),
                time_ms: f[3].trim().parse::<u64>().unwrap_or(0) * 1000,
                subject: f[4].to_string(),
                refs: f[5]
                    .trim()
                    .split(", ")
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .collect(),
            })
        })
        .collect()
}

pub fn git_log(root: &Path, limit: usize) -> Result<GitLog, String> {
    if !is_repo(root) {
        return Ok(GitLog {
            is_repo: false,
            head: None,
            branch: None,
            commits: Vec::new(),
            dirty: 0,
        });
    }
    let head = run_git_ok(root, ["rev-parse", "HEAD"]).ok();
    let mut commits = Vec::new();
    if head.is_some() {
        let n = format!("-n{}", limit.clamp(1, MAX_LOG));
        let out = run_git(
            root,
            [
                "log",
                "--all",
                "--date-order",
                n.as_str(),
                "--format=%H%x1f%P%x1f%an%x1f%at%x1f%s%x1f%D%x1e",
            ],
        )?;
        if !out.success() {
            return Err(out.combined_error());
        }
        commits = parse_log(&out.stdout);
    }
    let dirty = run_git(root, ["status", "--porcelain=v1", "-z"])
        .map(|o| parse_status_z(&o.stdout).len())
        .unwrap_or(0);
    Ok(GitLog {
        is_repo: true,
        head,
        branch: current_branch(root),
        commits,
        dirty,
    })
}

pub fn parse_numstat(numstat: &str, name_status: &str) -> Vec<CommitFile> {
    let mut status_by_path = BTreeMap::new();
    for line in name_status.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() >= 2 {
            let path = parts.last().unwrap_or(&"").to_string();
            status_by_path.insert(path, parts[0].chars().next().unwrap_or('M').to_string());
        }
    }
    numstat
        .lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 3 {
                return None;
            }
            let raw_path = parts[2..].join("\t");
            // Renames: "old => new" or "dir/{old => new}/file".
            let path = if let (Some(l), Some(r)) = (raw_path.find('{'), raw_path.find('}')) {
                let inner = &raw_path[l + 1..r];
                let new = inner.split(" => ").last().unwrap_or(inner);
                format!("{}{}{}", &raw_path[..l], new, &raw_path[r + 1..]).replace("//", "/")
            } else {
                raw_path
                    .split(" => ")
                    .last()
                    .unwrap_or(&raw_path)
                    .to_string()
            };
            Some(CommitFile {
                status: status_by_path
                    .get(&path)
                    .cloned()
                    .unwrap_or_else(|| "M".into()),
                added: parts[0].parse().ok(),
                removed: parts[1].parse().ok(),
                path,
            })
        })
        .collect()
}

fn first_parent(root: &Path, sha: &str) -> Option<String> {
    let spec = format!("{sha}^1");
    run_git_ok(root, ["rev-parse", "--verify", "--quiet", &spec]).ok()
}

pub fn commit_detail(root: &Path, sha: &str) -> Result<CommitDetail, String> {
    if !valid_sha(sha) {
        return Err("That isn't a commit id.".into());
    }
    let head = run_git_ok(root, ["show", "-s", "--format=%H%x1f%an%x1f%at%x1f%B", sha])?;
    let f: Vec<&str> = head.splitn(4, '\x1f').collect();
    if f.len() < 4 {
        return Err("Git returned an unexpected commit format.".into());
    }
    let (numstat, names) = match first_parent(root, sha) {
        Some(parent) => (
            run_git_ok(root, ["diff", "--numstat", "-M", &parent, sha])?,
            run_git_ok(root, ["diff", "--name-status", "-M", &parent, sha])?,
        ),
        None => (
            run_git_ok(root, ["show", "--format=", "--numstat", "-M", sha])?,
            run_git_ok(root, ["show", "--format=", "--name-status", "-M", sha])?,
        ),
    };
    Ok(CommitDetail {
        sha: f[0].to_string(),
        author: f[1].to_string(),
        time_ms: f[2].trim().parse::<u64>().unwrap_or(0) * 1000,
        message: f[3].trim().to_string(),
        files: parse_numstat(&numstat, &names),
    })
}

/// The patch a commit introduced, for the diff artifact.
pub fn commit_diff(root: &Path, sha: &str) -> Result<DiffResult, String> {
    if !valid_sha(sha) {
        return Err("That isn't a commit id.".into());
    }
    // Against the first parent, so a merge commit (a job task merged into hub/job-N) shows
    // what the merge brought in rather than git's combined diff.
    let out = match first_parent(root, sha) {
        Some(parent) => run_git(
            root,
            ["diff", "--no-color", "--no-ext-diff", "-M", &parent, sha],
        )?,
        None => run_git(
            root,
            [
                "show",
                "--format=",
                "--no-color",
                "--no-ext-diff",
                "-M",
                sha,
            ],
        )?,
    };
    if !out.success() {
        return Err(out.combined_error());
    }
    let mut text = out.stdout;
    let truncated = text.len() > MAX_DIFF_BYTES;
    if truncated {
        let mut cut = MAX_DIFF_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        let keep = text[..cut].rfind("\ndiff --git ").map_or(0, |i| i + 1);
        text.truncate(keep);
    }
    Ok(DiffResult {
        is_repo: true,
        base_label: sha.chars().take(7).collect(),
        base_commit: Some(sha.to_string()),
        diff: text,
        truncated,
    })
}

// ---------------------------------------------------------------------------------------
// Commands

#[tauri::command(async)]
pub fn artifact_tree(root: String) -> Result<TreeListing, String> {
    list_tree(&resolve_root(&root)?, MAX_TREE_FILES)
}

#[tauri::command(async)]
pub fn artifact_read_file(root: String, path: String) -> Result<FileContent, String> {
    read_file(&resolve_root(&root)?, &path)
}

#[tauri::command(async)]
pub fn artifact_write_file(
    root: String,
    path: String,
    text: String,
    expected_modified_ms: Option<u64>,
) -> Result<u64, String> {
    write_file(&resolve_root(&root)?, &path, &text, expected_modified_ms)
}

#[tauri::command(async)]
pub fn artifact_diff(
    root: String,
    base: Option<String>,
    path: Option<String>,
) -> Result<DiffResult, String> {
    diff(&resolve_root(&root)?, base.as_deref(), path.as_deref())
}

#[tauri::command(async)]
pub fn artifact_revert_hunk(
    state: State<'_, ArtifactsState>,
    root: String,
    patch: String,
) -> Result<RevertResult, String> {
    revert_hunk(&resolve_root(&root)?, &state.patches_dir, &patch)
}

#[tauri::command(async)]
pub fn artifact_reapply_hunk(
    state: State<'_, ArtifactsState>,
    root: String,
    backup_id: String,
) -> Result<(), String> {
    reapply_hunk(&resolve_root(&root)?, &state.patches_dir, &backup_id)
}

#[tauri::command(async)]
pub fn artifact_git_log(root: String, limit: Option<usize>) -> Result<GitLog, String> {
    git_log(&resolve_root(&root)?, limit.unwrap_or(200))
}

#[tauri::command(async)]
pub fn artifact_commit(root: String, sha: String) -> Result<CommitDetail, String> {
    commit_detail(&resolve_root(&root)?, &sha)
}

#[tauri::command(async)]
pub fn artifact_commit_diff(root: String, sha: String) -> Result<DiffResult, String> {
    commit_diff(&resolve_root(&root)?, &sha)
}

/// Asks where to save (the Windows Save dialog) and writes the artifact's text there.
/// Returns false when the owner cancelled.
#[tauri::command(async)]
pub fn artifact_download(
    app: tauri::AppHandle,
    file_name: String,
    text: String,
) -> Result<bool, String> {
    save_as(&app, &file_name, text.as_bytes())
}

/// Like `artifact_download`, for binary exports (an image as PNG, T-070). The bytes are
/// the raw request body; the suggested name is in the `x-file-name` header.
#[tauri::command(async)]
pub fn artifact_download_bytes(
    app: tauri::AppHandle,
    request: tauri::ipc::Request<'_>,
) -> Result<bool, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("Expected the file's bytes.".into());
    };
    let name = request
        .headers()
        .get("x-file-name")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .unwrap_or_else(|| "export".into());
    save_as(&app, &name, bytes)
}

/// `%XX` escapes back to bytes (the UI sends the name with encodeURIComponent).
pub(crate) fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && s.is_char_boundary(i + 3)
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn save_as(app: &tauri::AppHandle, file_name: &str, bytes: &[u8]) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let name: String = file_name
        .chars()
        .map(|c| {
            if r#"<>:"/\|?*"#.contains(c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let Some(picked) = app.dialog().file().set_file_name(name).blocking_save_file() else {
        return Ok(false);
    };
    let path = picked
        .into_path()
        .map_err(|e| format!("That location can't be written: {e}"))?;
    fs::write(&path, bytes).map_err(|e| format!("The file couldn't be saved: {e}"))?;
    Ok(true)
}

/// Opens a file of the artifact (or, with no path, its folder) in its Windows app.
#[tauri::command(async)]
pub fn artifact_open_external(
    app: tauri::AppHandle,
    root: String,
    path: Option<String>,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let root = crate::files::guard::checked_root(&root)?;
    let target = match path.as_deref() {
        Some(rel) => {
            if let Some(why) = crate::files::guard::odd_component(rel) {
                return Err(why);
            }
            let full = resolve_in_root(&root, rel, true)?;
            crate::files::guard::check_resolved(&root, &full)?;
            // Both the name as written and the real name on disk must be a kind of file that is safe
            // to hand to Windows (documents, media, data, code), never a program or an unknown type.
            let real = std::fs::canonicalize(&full).unwrap_or_else(|_| full.clone());
            let real_name = real
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if full.is_file()
                && !(crate::files::guard::is_openable(rel)
                    && crate::files::guard::is_openable(&real_name))
            {
                return Err(
                    "The hub only opens documents, pictures, audio, video and plain text or code from here. Use Reveal in folder to find this file and open it yourself if you trust it."
                        .into(),
                );
            }
            full
        }
        None => root,
    };
    app.opener()
        .open_path(
            normalize_git_path(&target).to_string_lossy().into_owned(),
            None::<String>,
        )
        .map_err(|e| format!("Windows couldn't open it: {e}"))
}
