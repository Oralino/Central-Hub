//! Read-only facts about the folder a chat runs in, for the context panel (T-083): where it
//! is, which git branch it is on, which instruction files it has, and what changed in it
//! since the chat was opened here. Only `git` read commands run, with a short time limit, and
//! the folder always comes from the chat itself (`ChatsState::summary`), never from a path the
//! page sends.
//!
//! "Since the chat was opened" is per chat, not per folder: two chats in one repository must
//! not share its pile of uncommitted files. The first time a chat's changes are read in this
//! app session, the content of every file that is already changed is fingerprinted
//! (`Baseline`); later reads list only files that are new or different from that.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::State;

use super::ChatsState;
use super::model::Tool;
use super::runs::valid_id;
use crate::workspace::git::run_git_with_timeout;

/// Longest a panel refresh may wait for git. The panel shows what it has when this runs out.
const GIT_WAIT: Duration = Duration::from_secs(8);
/// Changed files listed; the rest are only counted.
const MAX_FILES: usize = 200;
/// Files fingerprinted per read. A repository with more changed files than this (a build folder
/// that is not ignored) compares the rest by name only.
const MAX_HASHED: usize = 1000;
/// Paths handed to one `git hash-object`.
const HASH_BATCH: usize = 100;
/// New files whose lines are counted per read, and the most bytes read for that in total. A
/// repository with thousands of untracked files (a build folder that is not ignored) shows their
/// names without `+N` numbers instead of reading them all on every refresh.
const MAX_COUNTED_FILES: usize = 200;
const MAX_COUNTED_TOTAL: u64 = 8 * 1_048_576;
/// Instruction files the agent tools read from a project folder.
const INSTRUCTION_FILES: [&str; 3] = ["CLAUDE.md", "AGENTS.md", "GEMINI.md"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstructionFile {
    pub name: String,
    pub found: bool,
}

/// Where a chat runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEnvironment {
    /// The chat's folder; none for a chat that has no folder.
    pub folder: Option<String>,
    /// False when the folder was deleted or moved.
    pub folder_exists: bool,
    pub is_repo: bool,
    /// The checked-out branch, or "detached <short id>".
    pub branch: Option<String>,
    pub instructions: Vec<InstructionFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    /// "M" changed, "A" added, "D" deleted, "R" renamed, "?" new and not yet tracked.
    pub status: String,
    /// Lines added and removed against the last commit. A new untracked text file counts all its
    /// lines as added; binary and very large files have none.
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// When the file was last written, milliseconds since the Unix epoch; none for a deleted file.
    pub modified_ms: Option<u64>,
}

/// What changed in a chat's folder since the chat was opened in this app session. Files are
/// newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatChanges {
    pub is_repo: bool,
    pub files: Vec<ChangedFile>,
    /// Totals over the listed files.
    pub added: u32,
    pub removed: u32,
    /// Files changed beyond the ones listed.
    pub more: u32,
    /// Files that were already changed (uncommitted) when the chat was opened, and are not
    /// counted above.
    pub already: u32,
    /// When the chat was opened here, milliseconds since the Unix epoch.
    pub since_ms: u64,
}

/// What each already-changed file looked like when a chat was first opened here.
#[derive(Debug, Clone)]
pub struct Baseline {
    at_ms: u64,
    /// Path to a fingerprint of its content ("gone" for a deleted file).
    prints: HashMap<String, String>,
}

/// The baselines of this app session, by chat. In memory only: a restart starts over, so
/// "since opened" means since the chat was opened after the app started.
#[derive(Default)]
pub struct WorkspaceBaselines(
    Mutex<HashMap<(Tool, String), Baseline>>,
    /// Taken as a new chat's run starts, by run id, until the chat has its own id.
    Mutex<HashMap<String, Baseline>>,
);

impl WorkspaceBaselines {
    /// Notes what `dir` holds before a new chat's agent starts (`chats::runs::cli_start`). Without
    /// it the first read came once the chat was listed, after what the agent had already written.
    pub(crate) fn begin(&self, run_id: &str, dir: &Path) {
        if let Some(scan) = scan(dir) {
            let baseline = Baseline {
                at_ms: now_ms(),
                prints: scan.prints(),
            };
            let mut new = self.1.lock().unwrap_or_else(|e| e.into_inner());
            new.insert(run_id.to_string(), baseline);
        }
    }

    /// The new chat of `run_id` is `id`: what was noted at its start is its baseline.
    pub(crate) fn adopt(&self, run_id: &str, tool: Tool, id: &str) {
        let noted = self
            .1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(run_id);
        if let Some(baseline) = noted {
            let mut map = self.0.lock().unwrap_or_else(|e| e.into_inner());
            map.entry((tool, id.to_string())).or_insert(baseline);
        }
    }

    /// Drops what a run that never became a chat noted.
    pub(crate) fn forget(&self, run_id: &str) {
        self.1
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(run_id);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_repo(dir: &Path) -> bool {
    run_git_with_timeout(dir, ["rev-parse", "--is-inside-work-tree"], GIT_WAIT)
        .map(|o| o.success() && o.stdout.trim() == "true")
        .unwrap_or(false)
}

fn branch_of(dir: &Path) -> Option<String> {
    let named = run_git_with_timeout(dir, ["branch", "--show-current"], GIT_WAIT).ok()?;
    let name = named.stdout.trim();
    if named.success() && !name.is_empty() {
        return Some(name.to_string());
    }
    // Detached, or a repository with no commit yet.
    let short = run_git_with_timeout(dir, ["rev-parse", "--short", "HEAD"], GIT_WAIT).ok()?;
    let id = short.stdout.trim();
    (short.success() && !id.is_empty()).then(|| format!("detached {id}"))
}

/// The environment of a folder. Pure apart from the file and git reads.
pub fn environment_of(folder: Option<&Path>) -> ChatEnvironment {
    let Some(dir) = folder else {
        return ChatEnvironment {
            folder: None,
            folder_exists: false,
            is_repo: false,
            branch: None,
            instructions: Vec::new(),
        };
    };
    let exists = dir.is_dir();
    let repo = exists && is_repo(dir);
    ChatEnvironment {
        folder: Some(dir.display().to_string()),
        folder_exists: exists,
        is_repo: repo,
        branch: if repo { branch_of(dir) } else { None },
        instructions: if exists {
            INSTRUCTION_FILES
                .iter()
                .map(|name| InstructionFile {
                    name: (*name).to_string(),
                    found: dir.join(name).is_file(),
                })
                .collect()
        } else {
            Vec::new()
        },
    }
}

/// Splits git's NUL-separated output, dropping the empty piece after the last NUL.
fn nul_fields(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = text.split('\0').collect();
    if parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

/// `git diff --numstat -z HEAD`: `added<TAB>removed<TAB>path` per file; a rename is
/// `added<TAB>removed<TAB>` then the old and new path as two more fields. Binary files show `-`.
fn parse_numstat(text: &str) -> HashMap<String, (Option<u32>, Option<u32>)> {
    let mut counts = HashMap::new();
    let fields = nul_fields(text);
    let mut i = 0;
    while i < fields.len() {
        let mut cols = fields[i].splitn(3, '\t');
        let (added, removed, path) = (cols.next(), cols.next(), cols.next());
        i += 1;
        let (Some(added), Some(removed), Some(path)) = (added, removed, path) else {
            continue;
        };
        let path = if path.is_empty() {
            // A rename: the next two fields are the old and the new path.
            let new = fields.get(i + 1).copied().unwrap_or_default();
            i += 2;
            new
        } else {
            path
        };
        counts.insert(
            path.to_string(),
            (added.parse::<u32>().ok(), removed.parse::<u32>().ok()),
        );
    }
    counts
}

/// `git status --porcelain=v1 -z`: `XY<space>path` per entry; a rename or copy is followed by
/// its old path as an extra field.
fn parse_status(text: &str) -> Vec<(String, String)> {
    let fields = nul_fields(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < fields.len() {
        let entry = fields[i];
        i += 1;
        if entry.len() < 4 {
            continue;
        }
        let (code, path) = (&entry[..2], &entry[3..]);
        let (x, y) = (code.as_bytes()[0] as char, code.as_bytes()[1] as char);
        if x == 'R' || x == 'C' {
            i += 1; // the old path
        }
        let status = if code == "??" {
            "?"
        } else if x == 'R' || y == 'R' {
            "R"
        } else if x == 'D' || y == 'D' {
            "D"
        } else if x == 'A' || y == 'A' {
            "A"
        } else {
            "M"
        };
        out.push((path.to_string(), status.to_string()));
    }
    out
}

/// One changed file as git reports it, with what is needed to compare it with a baseline.
struct Entry {
    file: ChangedFile,
    print: String,
}

/// Everything about a repository's uncommitted files, read once.
struct Scan {
    entries: Vec<Entry>,
}

impl Scan {
    fn prints(&self) -> HashMap<String, String> {
        self.entries
            .iter()
            .map(|e| (e.file.path.clone(), e.print.clone()))
            .collect()
    }
}

fn repo_root(dir: &Path) -> Option<PathBuf> {
    let out = run_git_with_timeout(dir, ["rev-parse", "--show-toplevel"], GIT_WAIT).ok()?;
    let top = out.stdout.trim();
    (out.success() && !top.is_empty()).then(|| PathBuf::from(top))
}

/// Fingerprints the content of the given files (paths relative to `root`) with
/// `git hash-object`; a deleted file is "gone". Files past `MAX_HASHED`, or ones git could not
/// read, get "?" and are compared by name only.
fn fingerprints(root: &Path, entries: &[(String, String)]) -> HashMap<String, String> {
    let mut prints = HashMap::new();
    let mut live: Vec<&str> = Vec::new();
    for (path, status) in entries {
        if status == "D" {
            prints.insert(path.clone(), "gone".to_string());
        } else if live.len() < MAX_HASHED {
            live.push(path);
        } else {
            prints.insert(path.clone(), "?".to_string());
        }
    }
    for chunk in live.chunks(HASH_BATCH) {
        // Raw bytes, so a repository's clean filters (commands from its config) never run.
        let mut args: Vec<&str> = vec!["hash-object", "--no-filters", "--"];
        args.extend(chunk);
        let hashes = run_git_with_timeout(root, args, GIT_WAIT)
            .ok()
            .filter(|o| o.success());
        let lines: Vec<&str> = hashes
            .as_ref()
            .map(|o| o.stdout.lines().collect())
            .unwrap_or_default();
        for (i, path) in chunk.iter().enumerate() {
            let print = lines
                .get(i)
                .copied()
                .filter(|l| l.len() >= 7)
                .unwrap_or("?");
            prints.insert((*path).to_string(), print.to_string());
        }
    }
    prints
}

fn modified_ms(path: &Path) -> Option<u64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

/// Largest new file whose lines are counted (bigger ones show no numbers).
const MAX_COUNTED_BYTES: u64 = 1_048_576;

/// Lines in a new, untracked text file, so it can show `+N` like a tracked change does. None for
/// a file that is too big, unreadable or binary (it holds a NUL byte).
///
/// Called by `scan`, which gives it what is left of a per-scan byte budget: the file's size is
/// taken off `budget`, and a file that would not fit is skipped.
fn count_lines_within(path: &Path, budget: &mut u64) -> Option<u32> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_COUNTED_BYTES || meta.len() > *budget {
        return None;
    }
    *budget -= meta.len();
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let newlines = bytes.iter().filter(|b| **b == b'\n').count();
    let tail = usize::from(bytes.last().is_some_and(|b| *b != b'\n'));
    u32::try_from(newlines + tail).ok()
}

/// Reads a folder's uncommitted files: status, line counts against the last commit, when each
/// was written, and a fingerprint of its content. None when the folder is not a repository or
/// git cannot answer.
fn scan(dir: &Path) -> Option<Scan> {
    if !dir.is_dir() || !is_repo(dir) {
        return None;
    }
    let root = repo_root(dir)?;
    let status = run_git_with_timeout(
        &root,
        [
            "-c",
            "core.fsmonitor=false",
            "status",
            "--porcelain=v1",
            "-z",
            "-uall",
        ],
        GIT_WAIT,
    )
    .ok()
    .filter(|o| o.success())?;
    let found = parse_status(&status.stdout);
    // Line counts for tracked files. A repository with no commit has no HEAD to compare with.
    let counts = run_git_with_timeout(
        &root,
        [
            "-c",
            "core.fsmonitor=false",
            "diff",
            "--numstat",
            "-z",
            "HEAD",
        ],
        GIT_WAIT,
    )
    .ok()
    .filter(|o| o.success())
    .map(|o| parse_numstat(&o.stdout))
    .unwrap_or_default();
    let prints = fingerprints(&root, &found);
    let mut entries: Vec<Entry> = found
        .into_iter()
        .map(|(path, status)| {
            let (added, removed) = counts.get(&path).copied().unwrap_or((None, None));
            let modified = if status == "D" {
                None
            } else {
                modified_ms(&root.join(&path))
            };
            let print = prints.get(&path).cloned().unwrap_or_default();
            Entry {
                file: ChangedFile {
                    path,
                    status,
                    added,
                    removed,
                    modified_ms: modified,
                },
                print,
            }
        })
        .collect();
    // A new file is all added lines. Only the newest ones are read (the panel lists the newest
    // first), within a total byte budget, so a huge untracked folder stays cheap.
    let mut fresh: Vec<usize> = (0..entries.len())
        .filter(|&i| entries[i].file.status == "?" && entries[i].file.added.is_none())
        .collect();
    fresh.sort_by_key(|&i| std::cmp::Reverse(entries[i].file.modified_ms));
    let mut budget = MAX_COUNTED_TOTAL;
    for &i in fresh.iter().take(MAX_COUNTED_FILES) {
        if let Some(n) = count_lines_within(&root.join(&entries[i].file.path), &mut budget) {
            entries[i].file.added = Some(n);
            entries[i].file.removed = Some(0);
        }
    }
    Some(Scan { entries })
}

fn no_changes(is_repo: bool, since_ms: u64) -> ChatChanges {
    ChatChanges {
        is_repo,
        files: Vec::new(),
        added: 0,
        removed: 0,
        more: 0,
        already: 0,
        since_ms,
    }
}

/// The files of `scan` that are new or different since `baseline`, newest first, cut at
/// `MAX_FILES` (the rest counted). A file that was changed at the baseline and looks the same
/// now counts as `already`.
fn changes_since(scan: &Scan, baseline: &Baseline) -> ChatChanges {
    let (mut fresh, mut already) = (Vec::new(), 0u32);
    for e in &scan.entries {
        match baseline.prints.get(&e.file.path) {
            Some(then) if *then == e.print => already += 1,
            _ => fresh.push(&e.file),
        }
    }
    fresh.sort_by(|a, b| {
        b.modified_ms
            .cmp(&a.modified_ms)
            .then_with(|| a.path.cmp(&b.path))
    });
    let more = fresh.len().saturating_sub(MAX_FILES) as u32;
    let files: Vec<ChangedFile> = fresh.into_iter().take(MAX_FILES).cloned().collect();
    let added = files.iter().filter_map(|f| f.added).sum();
    let removed = files.iter().filter_map(|f| f.removed).sum();
    ChatChanges {
        is_repo: true,
        files,
        added,
        removed,
        more,
        already,
        since_ms: baseline.at_ms,
    }
}

/// What changed in `dir` since `baselines` first saw this chat. The first read of a chat only
/// takes the baseline and lists nothing.
fn read_changes(baselines: &WorkspaceBaselines, key: (Tool, String), dir: &Path) -> ChatChanges {
    let Some(scan) = scan(dir) else {
        return no_changes(false, 0);
    };
    let mut map = baselines.0.lock().unwrap_or_else(|e| e.into_inner());
    let baseline = map.entry(key).or_insert_with(|| Baseline {
        at_ms: now_ms(),
        prints: scan.prints(),
    });
    changes_since(&scan, baseline)
}

/// The folder of a chat, from the chat itself.
pub(crate) fn chat_folder(
    chats: &ChatsState,
    tool: Tool,
    id: &str,
) -> Result<Option<PathBuf>, String> {
    if !valid_id(id) {
        return Err("This chat's id isn't valid.".into());
    }
    let summary = chats
        .summary(tool, id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;
    Ok(summary.folder.map(PathBuf::from))
}

/// Where a chat runs: folder, git branch, instruction files (T-083).
#[tauri::command(async)]
pub fn get_chat_environment(
    chats: State<'_, ChatsState>,
    tool: Tool,
    id: String,
) -> Result<ChatEnvironment, String> {
    let folder = chat_folder(&chats, tool, &id)?;
    Ok(environment_of(folder.as_deref()))
}

/// What changed in the chat's folder since this chat was first opened in this app session
/// (T-083). Each chat has its own baseline, so chats in one repository do not share changes.
#[tauri::command(async)]
pub fn get_chat_changes(
    chats: State<'_, ChatsState>,
    baselines: State<'_, WorkspaceBaselines>,
    tool: Tool,
    id: String,
) -> Result<ChatChanges, String> {
    match chat_folder(&chats, tool, &id)? {
        Some(dir) => Ok(read_changes(&baselines, (tool, id), &dir)),
        None => Ok(no_changes(false, 0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn count_lines(path: &Path) -> Option<u32> {
        let mut budget = u64::MAX;
        count_lines_within(path, &mut budget)
    }

    use std::fs;
    use std::process::Command;

    /// Everything uncommitted, as if the chat had been opened before anything changed.
    fn changes_of(dir: &Path) -> ChatChanges {
        match scan(dir) {
            Some(s) => changes_since(
                &s,
                &Baseline {
                    at_ms: 0,
                    prints: HashMap::new(),
                },
            ),
            None => no_changes(false, 0),
        }
    }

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

    fn repo(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("central-hub-wsinfo-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q", "-b", "main"]);
        dir
    }

    #[test]
    fn numstat_reads_counts_binaries_and_renames() {
        let text = "3\t1\tsrc/a.ts\0-\t-\timg.png\x000\t0\t\0old.md\0new.md\0";
        let m = parse_numstat(text);
        assert_eq!(m["src/a.ts"], (Some(3), Some(1)));
        assert_eq!(m["img.png"], (None, None));
        assert_eq!(m["new.md"], (Some(0), Some(0)));
        assert!(!m.contains_key("old.md"));
    }

    #[test]
    fn status_reads_every_kind_and_skips_a_rename_source() {
        let text = " M a.ts\0A  b.ts\0 D c.ts\0R  new.md\0old.md\0?? d.ts\0";
        let got = parse_status(text);
        assert_eq!(
            got,
            vec![
                ("a.ts".to_string(), "M".to_string()),
                ("b.ts".to_string(), "A".to_string()),
                ("c.ts".to_string(), "D".to_string()),
                ("new.md".to_string(), "R".to_string()),
                ("d.ts".to_string(), "?".to_string()),
            ]
        );
    }

    #[test]
    fn a_chat_without_a_folder_or_with_a_gone_folder_has_nothing() {
        let none = environment_of(None);
        assert_eq!(none.folder, None);
        assert!(!none.is_repo && none.instructions.is_empty());
        let gone = environment_of(Some(Path::new("C:\\no\\such\\folder-for-test")));
        assert!(!gone.folder_exists && !gone.is_repo && gone.branch.is_none());
        assert!(!changes_of(Path::new("C:\\no\\such\\folder-for-test")).is_repo);
    }

    #[test]
    fn a_plain_folder_lists_its_instruction_files_but_is_no_repo() {
        let dir =
            std::env::temp_dir().join(format!("central-hub-wsinfo-{}-plain", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("CLAUDE.md"), "x").unwrap();
        let env = environment_of(Some(&dir));
        assert!(env.folder_exists && !env.is_repo && env.branch.is_none());
        let found: Vec<(&str, bool)> = env
            .instructions
            .iter()
            .map(|i| (i.name.as_str(), i.found))
            .collect();
        assert_eq!(
            found,
            vec![
                ("CLAUDE.md", true),
                ("AGENTS.md", false),
                ("GEMINI.md", false)
            ]
        );
        assert!(!changes_of(&dir).is_repo);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_repository_reports_its_branch_and_what_changed_since_the_last_commit() {
        let dir = repo("changes");
        fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(dir.join("gone.txt"), "bye\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "first"]);

        assert_eq!(environment_of(Some(&dir)).branch.as_deref(), Some("main"));
        assert!(changes_of(&dir).files.is_empty());

        fs::write(dir.join("a.txt"), "one\nTWO\nthree\nfour\n").unwrap(); // +2 -1
        fs::remove_file(dir.join("gone.txt")).unwrap();
        fs::write(dir.join("new.txt"), "fresh\n").unwrap();
        let c = changes_of(&dir);
        let by_path: HashMap<&str, &ChangedFile> =
            c.files.iter().map(|f| (f.path.as_str(), f)).collect();
        assert_eq!(c.files.len(), 3, "{c:?}");
        assert_eq!(by_path["a.txt"].status, "M");
        assert_eq!(
            (by_path["a.txt"].added, by_path["a.txt"].removed),
            (Some(2), Some(1))
        );
        assert_eq!(by_path["gone.txt"].status, "D");
        assert_eq!(by_path["new.txt"].status, "?");
        // A new text file counts all its lines as added.
        assert_eq!(
            (by_path["new.txt"].added, by_path["new.txt"].removed),
            (Some(1), Some(0))
        );
        // Totals cover the files that have counts.
        assert_eq!((c.added, c.removed), (3, 2));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn new_files_count_their_lines_and_binaries_do_not() {
        let dir = repo("countlines");
        fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        fs::write(dir.join("b.txt"), "one\ntwo").unwrap(); // no final newline
        fs::write(dir.join("empty.txt"), "").unwrap();
        fs::write(dir.join("bin.dat"), [1u8, 0, 2]).unwrap();
        assert_eq!(count_lines(&dir.join("a.txt")), Some(2));
        assert_eq!(count_lines(&dir.join("b.txt")), Some(2));
        assert_eq!(count_lines(&dir.join("empty.txt")), Some(0));
        assert_eq!(count_lines(&dir.join("bin.dat")), None);
        assert_eq!(count_lines(&dir.join("missing.txt")), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_repository_with_no_commit_yet_still_lists_new_files() {
        let dir = repo("nocommit");
        fs::write(dir.join("x.txt"), "x\n").unwrap();
        let env = environment_of(Some(&dir));
        assert!(env.is_repo);
        let c = changes_of(&dir);
        assert_eq!(c.files.len(), 1, "{c:?}");
        assert_eq!(c.files[0].status, "?");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_long_list_is_cut_and_the_rest_counted() {
        let dir = repo("many");
        for i in 0..(MAX_FILES + 5) {
            fs::write(dir.join(format!("f{i}.txt")), "x\n").unwrap();
        }
        let c = changes_of(&dir);
        assert_eq!(c.files.len(), MAX_FILES);
        assert_eq!(c.more, 5);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn only_so_many_new_files_have_their_lines_counted() {
        let dir = repo("countcap");
        for i in 0..(MAX_COUNTED_FILES + 10) {
            fs::write(
                dir.join(format!("n{i}.txt")),
                "x
y
",
            )
            .unwrap();
        }
        let scanned = scan(&dir).expect("a repository");
        assert_eq!(scanned.entries.len(), MAX_COUNTED_FILES + 10);
        let counted = scanned
            .entries
            .iter()
            .filter(|e| e.file.added == Some(2))
            .count();
        assert_eq!(counted, MAX_COUNTED_FILES);
        // The ones counted are the newest: the panel lists the newest files first.
        let mut newest: Vec<_> = scanned.entries.iter().collect();
        newest.sort_by_key(|e| std::cmp::Reverse(e.file.modified_ms));
        assert!(
            newest
                .iter()
                .take(MAX_COUNTED_FILES)
                .all(|e| e.file.added == Some(2))
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_byte_budget_stops_counting_big_new_files() {
        let dir = repo("bytecap");
        fs::write(
            dir.join("a.txt"),
            "x
"
            .repeat(10),
        )
        .unwrap();
        let mut budget = 5;
        assert_eq!(count_lines_within(&dir.join("a.txt"), &mut budget), None);
        let mut budget = 100;
        assert_eq!(
            count_lines_within(&dir.join("a.txt"), &mut budget),
            Some(10)
        );
        assert_eq!(budget, 80);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn files_come_newest_first() {
        let dir = repo("order");
        fs::write(dir.join("old.txt"), "x\n").unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        fs::write(dir.join("new.txt"), "y\n").unwrap();
        let c = changes_of(&dir);
        let order: Vec<&str> = c.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(order, vec!["new.txt", "old.txt"], "{c:?}");
        assert!(c.files.iter().all(|f| f.modified_ms.is_some()));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_chat_sees_only_what_changed_since_it_was_opened() {
        let dir = repo("baseline");
        for name in ["a.txt", "b.txt", "d.txt"] {
            fs::write(dir.join(name), "one\n").unwrap();
        }
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        // Already changed before the chat is opened: a.txt edited, c.txt new.
        fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        fs::write(dir.join("c.txt"), "c\n").unwrap();

        let baselines = WorkspaceBaselines::default();
        let key = (Tool::ClaudeCode, "chat-1".to_string());
        // The first read takes the baseline and lists nothing; both files are "already".
        let first = read_changes(&baselines, key.clone(), &dir);
        assert!(first.files.is_empty(), "{first:?}");
        assert_eq!(first.already, 2);

        // Then the chat works: a.txt edited again, e.txt created, d.txt deleted. c.txt and
        // b.txt are untouched.
        fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(dir.join("e.txt"), "e\n").unwrap();
        fs::remove_file(dir.join("d.txt")).unwrap();
        let next = read_changes(&baselines, key.clone(), &dir);
        let mut paths: Vec<&str> = next.files.iter().map(|f| f.path.as_str()).collect();
        paths.sort();
        assert_eq!(paths, vec!["a.txt", "d.txt", "e.txt"], "{next:?}");
        assert_eq!(next.already, 1, "c.txt stayed as it was");
        assert!(next.since_ms > 0);

        // A second chat in the same repository opens now: it sees none of the above.
        let other = read_changes(&baselines, (Tool::ClaudeCode, "chat-2".to_string()), &dir);
        assert!(other.files.is_empty(), "{other:?}");
        assert_eq!(other.already, 4);
        // And the first chat is not affected by the second one's baseline.
        assert_eq!(read_changes(&baselines, key, &dir).files.len(), 3);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_changed_back_to_its_baseline_content_is_not_new() {
        let dir = repo("same");
        fs::write(dir.join("a.txt"), "one\n").unwrap();
        git(&dir, &["add", "."]);
        git(&dir, &["commit", "-q", "-m", "first"]);
        fs::write(dir.join("a.txt"), "edited\n").unwrap();
        let baselines = WorkspaceBaselines::default();
        let key = (Tool::ClaudeCode, "chat-1".to_string());
        read_changes(&baselines, key.clone(), &dir);
        // Touched again with the same content: nothing new.
        fs::write(dir.join("a.txt"), "edited\n").unwrap();
        assert!(read_changes(&baselines, key, &dir).files.is_empty());
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_chats_result_counts_from_before_its_run() {
        let dir = tempfile::tempdir().unwrap();
        let git = |args: &[&str]| {
            let done = Command::new("git")
                .arg("-C")
                .arg(dir.path())
                .args(args)
                .output();
            assert!(done.unwrap().status.success(), "{args:?}");
        };
        git(&["init"]);
        let baselines = WorkspaceBaselines::default();
        baselines.begin("run", dir.path());
        fs::write(dir.path().join("new.txt"), "hi\n").unwrap();
        baselines.adopt("run", Tool::Antigravity, "chat");
        let changes = read_changes(&baselines, (Tool::Antigravity, "chat".into()), dir.path());
        assert_eq!(changes.files.len(), 1);
        assert_eq!(changes.already, 0);
    }
}
