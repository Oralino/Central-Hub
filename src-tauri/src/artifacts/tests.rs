use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use super::terminal::{self, TerminalEvent};
use super::*;

fn git(dir: &Path, args: &[&str]) {
    let out = crate::workspace::git::run_git_with_identity(dir, args).unwrap();
    assert!(out.success(), "git {args:?}: {}", out.combined_error());
}

/// A repo with one commit: src/lib.rs (3 lines) and README.md.
fn repo() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["config", "user.name", "Test"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    // Byte-exact fixtures, whatever the machine's global setting (Windows runners use true).
    git(&root, &["config", "core.autocrlf", "false"]);
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/lib.rs"), "one\ntwo\nthree\n").unwrap();
    fs::write(root.join("README.md"), "# Readme\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first commit"]);
    (dir, root)
}

#[test]
fn relative_paths_stay_inside_the_root() {
    assert!(check_relative("src/lib.rs").is_ok());
    assert!(check_relative("./src\\lib.rs").is_ok());
    assert!(check_relative("../secret").is_err());
    assert!(check_relative("src/../../x").is_err());
    assert!(check_relative("/etc/passwd").is_err());
    assert!(check_relative(".git/config").is_err());
    assert!(check_relative(".GIT/hooks/pre-commit").is_err());
    assert!(check_relative("").is_err());
    assert!(check_relative(".github/workflows/ci.yml").is_ok());
}

#[test]
fn roots_must_be_absolute_existing_folders() {
    assert!(resolve_root("relative/path").is_err());
    assert!(resolve_root("").is_err());
    let (_d, root) = repo();
    assert!(resolve_root(&root.join("README.md").to_string_lossy()).is_err());
    assert_eq!(resolve_root(&root.to_string_lossy()).unwrap(), root);
}

#[cfg(unix)]
#[test]
fn symlinks_out_of_the_root_are_refused() {
    let (_d, root) = repo();
    let outside = tempfile::tempdir().unwrap();
    fs::write(outside.path().join("secret.txt"), "x").unwrap();
    std::os::unix::fs::symlink(outside.path().join("secret.txt"), root.join("link.txt")).unwrap();
    assert!(read_file(&root, "link.txt").is_err());
    assert!(write_file(&root, "link.txt", "y", None).is_err());
}

#[test]
fn ref_names_are_checked() {
    assert!(valid_ref("HEAD"));
    assert!(valid_ref("hub/job-12"));
    assert!(valid_ref("main~1"));
    assert!(!valid_ref("--output=/tmp/x"));
    assert!(!valid_ref("a..b"));
    assert!(!valid_ref("a b"));
    assert!(!valid_ref(""));
}

#[test]
fn tree_lists_files_with_git_status() {
    let (_d, root) = repo();
    fs::write(root.join("src/lib.rs"), "one\n2\nthree\n").unwrap();
    fs::write(root.join("new.txt"), "hi\n").unwrap();
    fs::write(root.join(".gitignore"), "ignored.log\n").unwrap();
    fs::write(root.join("ignored.log"), "x").unwrap();
    let t = list_tree(&root, MAX_TREE_FILES).unwrap();
    assert!(t.is_repo);
    assert_eq!(t.branch.as_deref(), Some("main"));
    let get = |p: &str| t.files.iter().find(|f| f.path == p).cloned();
    assert_eq!(get("src/lib.rs").unwrap().status.as_deref(), Some(" M"));
    assert_eq!(get("new.txt").unwrap().status.as_deref(), Some("??"));
    assert_eq!(get("README.md").unwrap().status, None);
    assert!(get("ignored.log").is_none());
    assert!(!t.truncated);
}

#[test]
fn tree_shows_deleted_files_and_caps() {
    let (_d, root) = repo();
    fs::remove_file(root.join("README.md")).unwrap();
    let t = list_tree(&root, MAX_TREE_FILES).unwrap();
    let readme = t.files.iter().find(|f| f.path == "README.md").unwrap();
    assert_eq!(readme.status.as_deref(), Some(" D"));
    let capped = list_tree(&root, 1).unwrap();
    assert_eq!(capped.files.len(), 1);
    assert!(capped.truncated);
}

#[test]
fn tree_walks_plain_folders_and_skips_heavy_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(root.join("node_modules/x")).unwrap();
    fs::write(root.join("node_modules/x/i.js"), "").unwrap();
    fs::create_dir_all(root.join("a")).unwrap();
    fs::write(root.join("a/b.txt"), "").unwrap();
    let t = list_tree(&root, MAX_TREE_FILES).unwrap();
    assert!(!t.is_repo);
    let paths: Vec<_> = t.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["a/b.txt"]);
}

#[test]
fn status_parser_handles_renames() {
    let raw = "R  new.rs\0old.rs\0 M a.rs\0?? b.rs\0";
    let m = parse_status_z(raw);
    assert_eq!(m.get("new.rs").map(String::as_str), Some("R "));
    assert_eq!(m.get("a.rs").map(String::as_str), Some(" M"));
    assert!(!m.contains_key("old.rs"));
}

#[test]
fn files_read_and_save_with_a_conflict_check() {
    let (_d, root) = repo();
    let f = read_file(&root, "src/lib.rs").unwrap();
    assert_eq!(f.text.as_deref(), Some("one\ntwo\nthree\n"));
    assert!(!f.binary);
    let new_ms = write_file(&root, "src/lib.rs", "changed\n", Some(f.modified_ms)).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "changed\n"
    );
    // A stale load time is refused.
    assert!(write_file(&root, "src/lib.rs", "again\n", Some(new_ms + 5000)).is_err());
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "changed\n"
    );
    // New files in existing folders are fine; new folders are not made.
    write_file(&root, "src/new.rs", "x", None).unwrap();
    assert!(write_file(&root, "nope/new.rs", "x", None).is_err());
    assert!(write_file(&root, ".git/config", "x", None).is_err());
}

#[test]
fn binary_and_large_files_are_not_sent_as_text() {
    let (_d, root) = repo();
    fs::write(root.join("bin.dat"), [0u8, 1, 2, 3]).unwrap();
    let b = read_file(&root, "bin.dat").unwrap();
    assert!(b.binary && b.text.is_none());
    let big = vec![b'a'; (MAX_FILE_BYTES + 1) as usize];
    fs::write(root.join("big.txt"), big).unwrap();
    let l = read_file(&root, "big.txt").unwrap();
    assert!(l.too_large && l.text.is_none());
}

#[test]
fn diff_covers_edits_and_untracked_files() {
    let (_d, root) = repo();
    fs::write(root.join("src/lib.rs"), "one\nTWO\nthree\n").unwrap();
    fs::write(root.join("added.txt"), "a\nb").unwrap();
    let d = diff(&root, None, None).unwrap();
    assert!(d.is_repo);
    assert_eq!(d.base_label, "HEAD");
    assert!(d.diff.contains("diff --git a/src/lib.rs b/src/lib.rs"));
    assert!(d.diff.contains("-two\n+TWO\n"));
    assert!(
        d.diff
            .contains("diff --git a/added.txt b/added.txt\nnew file mode 100644")
    );
    assert!(
        d.diff
            .contains("@@ -0,0 +1,2 @@\n+a\n+b\n\\ No newline at end of file\n")
    );
    let only = diff(&root, None, Some("added.txt")).unwrap();
    assert!(!only.diff.contains("src/lib.rs"));
    assert!(only.diff.contains("added.txt"));
}

#[test]
fn diff_against_a_branch_uses_the_merge_base() {
    let (_d, root) = repo();
    git(&root, &["branch", "hub/job-1"]);
    git(&root, &["checkout", "-q", "-b", "task"]);
    fs::write(root.join("task.txt"), "task work\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "task"]);
    // The job branch moves on; its new file must not show as removed in the task's diff.
    git(&root, &["checkout", "-q", "hub/job-1"]);
    fs::write(root.join("other.txt"), "other\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "other"]);
    git(&root, &["checkout", "-q", "task"]);
    let d = diff(&root, Some("hub/job-1"), None).unwrap();
    assert!(d.diff.contains("task.txt"));
    assert!(!d.diff.contains("other.txt"));
    assert!(diff(&root, Some("no-such-branch"), None).is_err());
    assert!(diff(&root, Some("--evil"), None).is_err());
}

#[test]
fn diff_outside_git_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    assert!(!diff(&root, None, None).unwrap().is_repo);
}

#[test]
fn diff_in_a_repo_without_commits() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    git(&root, &["init", "-q"]);
    fs::write(root.join("a.txt"), "a\n").unwrap();
    let d = diff(&root, None, None).unwrap();
    assert!(d.diff.contains("+a\n"));
}

fn hunk_of(diff_text: &str, file: &str) -> String {
    // The file's header plus its first hunk.
    let start = diff_text
        .find(&format!("diff --git a/{file} b/{file}"))
        .unwrap();
    let rest = &diff_text[start..];
    let end = rest[1..]
        .find("\ndiff --git ")
        .map_or(rest.len(), |i| i + 2);
    rest[..end].to_string()
}

#[test]
fn reverting_a_hunk_backs_it_up_and_undo_puts_it_back() {
    let (_d, root) = repo();
    let patches = tempfile::tempdir().unwrap();
    fs::write(root.join("src/lib.rs"), "one\nTWO\nthree\n").unwrap();
    let d = diff(&root, None, None).unwrap();
    let patch = hunk_of(&d.diff, "src/lib.rs");
    let r = revert_hunk(&root, patches.path(), &patch).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "one\ntwo\nthree\n"
    );
    assert!(
        patches
            .path()
            .join(format!("{}.patch", r.backup_id))
            .exists()
    );
    reapply_hunk(&root, patches.path(), &r.backup_id).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "one\nTWO\nthree\n"
    );
}

#[test]
fn reverting_a_new_file_removes_it_and_undo_restores_it() {
    let (_d, root) = repo();
    let patches = tempfile::tempdir().unwrap();
    fs::write(root.join("added.txt"), "a\nb\n").unwrap();
    let d = diff(&root, None, None).unwrap();
    let r = revert_hunk(&root, patches.path(), &hunk_of(&d.diff, "added.txt")).unwrap();
    assert!(!root.join("added.txt").exists());
    reapply_hunk(&root, patches.path(), &r.backup_id).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("added.txt")).unwrap(),
        "a\nb\n"
    );
}

#[test]
fn reverting_keeps_crlf_files_crlf_with_autocrlf() {
    // The usual Windows setup: LF in the repo, CRLF in the working tree.
    let (_d, root) = repo();
    git(&root, &["config", "core.autocrlf", "true"]);
    fs::write(root.join("src/lib.rs"), "one\r\ntwo\r\nthree\r\n").unwrap();
    let patches = tempfile::tempdir().unwrap();
    fs::write(root.join("src/lib.rs"), "one\r\nTWO\r\nthree\r\n").unwrap();
    let d = diff(&root, None, None).unwrap();
    let r = revert_hunk(&root, patches.path(), &hunk_of(&d.diff, "src/lib.rs")).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "one\r\ntwo\r\nthree\r\n"
    );
    reapply_hunk(&root, patches.path(), &r.backup_id).unwrap();
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "one\r\nTWO\r\nthree\r\n"
    );
}

#[test]
fn diffs_read_the_same_whatever_the_owners_git_config() {
    // Non-ASCII names stay readable and headers keep a/ b/ with diff.noprefix set.
    let (_d, root) = repo();
    git(&root, &["config", "diff.noprefix", "true"]);
    git(&root, &["config", "core.quotePath", "true"]);
    let patches = tempfile::tempdir().unwrap();
    fs::write(root.join("café.txt"), "a\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "add"]);
    fs::write(root.join("café.txt"), "b\n").unwrap();
    let d = diff(&root, None, None).unwrap();
    assert!(
        d.diff.contains("diff --git a/café.txt b/café.txt"),
        "{}",
        d.diff
    );
    revert_hunk(&root, patches.path(), &hunk_of(&d.diff, "café.txt")).unwrap();
    assert_eq!(fs::read_to_string(root.join("café.txt")).unwrap(), "a\n");
}

#[test]
fn a_stale_hunk_changes_nothing() {
    let (_d, root) = repo();
    let patches = tempfile::tempdir().unwrap();
    fs::write(root.join("src/lib.rs"), "one\nTWO\nthree\n").unwrap();
    let patch = hunk_of(&diff(&root, None, None).unwrap().diff, "src/lib.rs");
    fs::write(root.join("src/lib.rs"), "one\nzwei\nthree\n").unwrap();
    assert!(revert_hunk(&root, patches.path(), &patch).is_err());
    assert_eq!(
        fs::read_to_string(root.join("src/lib.rs")).unwrap(),
        "one\nzwei\nthree\n"
    );
}

#[test]
fn patches_naming_outside_paths_are_refused() {
    let evil = "diff --git a/../x b/../x\n--- a/../x\n+++ b/../x\n@@ -1 +1 @@\n-a\n+b\n";
    assert!(patch_paths(evil).is_err());
    let git_dir = "--- a/.git/config\n+++ b/.git/config\n@@ -1 +1 @@\n-a\n+b\n";
    assert!(patch_paths(git_dir).is_err());
    let ok = "--- a/src/x.rs\n+++ b/src/x.rs\n@@ -1 +1 @@\n-a\n+b\n";
    assert_eq!(patch_paths(ok).unwrap(), vec!["src/x.rs".to_string()]);
    let (_d, root) = repo();
    let patches = tempfile::tempdir().unwrap();
    assert!(reapply_hunk(&root, patches.path(), "../../etc").is_err());
    assert!(reapply_hunk(&root, patches.path(), "123-456").is_err());
}

#[test]
fn undo_only_works_in_its_own_folder() {
    let (_d, root) = repo();
    let (_d2, other) = repo();
    let patches = tempfile::tempdir().unwrap();
    fs::write(root.join("src/lib.rs"), "one\nTWO\nthree\n").unwrap();
    let patch = hunk_of(&diff(&root, None, None).unwrap().diff, "src/lib.rs");
    let r = revert_hunk(&root, patches.path(), &patch).unwrap();
    assert!(reapply_hunk(&other, patches.path(), &r.backup_id).is_err());
}

#[test]
fn git_log_and_commit_detail() {
    let (_d, root) = repo();
    fs::write(root.join("src/lib.rs"), "one\ntwo\nthree\nfour\n").unwrap();
    fs::write(root.join("b.txt"), "b\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "second\n\nbody line"]);
    let log = git_log(&root, 50).unwrap();
    assert_eq!(log.commits.len(), 2);
    assert_eq!(log.commits[0].subject, "second");
    assert_eq!(log.commits[0].parents, vec![log.commits[1].sha.clone()]);
    assert!(log.commits[0].refs.iter().any(|r| r.contains("main")));
    assert_eq!(log.branch.as_deref(), Some("main"));
    assert_eq!(log.dirty, 0);
    let detail = commit_detail(&root, &log.commits[0].sha).unwrap();
    assert_eq!(detail.message, "second\n\nbody line");
    let lib = detail
        .files
        .iter()
        .find(|f| f.path == "src/lib.rs")
        .unwrap();
    assert_eq!((lib.added, lib.removed), (Some(1), Some(0)));
    assert_eq!(lib.status, "M");
    let b = detail.files.iter().find(|f| f.path == "b.txt").unwrap();
    assert_eq!(b.status, "A");
    let cd = commit_diff(&root, &log.commits[0].sha).unwrap();
    assert!(cd.diff.contains("+four"));
    assert!(commit_detail(&root, "HEAD; rm -rf").is_err());
}

#[test]
fn merge_commits_show_what_they_brought_in() {
    let (_d, root) = repo();
    git(&root, &["checkout", "-q", "-b", "task"]);
    fs::write(root.join("task.txt"), "task\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "task work"]);
    git(&root, &["checkout", "-q", "main"]);
    fs::write(root.join("README.md"), "# Readme\nmore\n").unwrap();
    git(&root, &["commit", "-q", "-am", "main work"]);
    git(
        &root,
        &["merge", "-q", "--no-ff", "-m", "merge task", "task"],
    );
    let head = run_git_ok(&root, ["rev-parse", "HEAD"]).unwrap();
    let d = commit_diff(&root, &head).unwrap();
    assert!(d.diff.contains("task.txt"));
    assert!(!d.diff.contains("README.md"));
    let detail = commit_detail(&root, &head).unwrap();
    assert_eq!(detail.files.len(), 1);
    assert_eq!(detail.files[0].path, "task.txt");
    // The root commit still works (no parent).
    let log = git_log(&root, 50).unwrap();
    let first = log.commits.last().unwrap();
    assert!(
        commit_diff(&root, &first.sha)
            .unwrap()
            .diff
            .contains("README.md")
    );
}

#[test]
fn numstat_parser_follows_renames() {
    let files = parse_numstat(
        "3\t1\tsrc/{old => new}/a.rs\n-\t-\timg.png\n",
        "R100\tsrc/old/a.rs\tsrc/new/a.rs\nA\timg.png\n",
    );
    assert_eq!(files[0].path, "src/new/a.rs");
    assert_eq!(files[0].status, "R");
    assert_eq!(files[1].added, None);
}

#[test]
fn base64_matches_the_standard() {
    assert_eq!(terminal::base64(b""), "");
    assert_eq!(terminal::base64(b"f"), "Zg==");
    assert_eq!(terminal::base64(b"fo"), "Zm8=");
    assert_eq!(terminal::base64(b"foobar"), "Zm9vYmFy");
}

#[test]
fn exit_marker_is_split_off() {
    let m = terminal::exit_marker("abc");
    assert_eq!(
        terminal::split_exit(&format!("{m}0"), &m),
        Some((String::new(), 0))
    );
    assert_eq!(
        terminal::split_exit(&format!("tail{m}2"), &m),
        Some(("tail".into(), 2))
    );
    assert_eq!(terminal::split_exit("__HUB_EXIT_other__:0", &m), None);
    assert_eq!(
        terminal::exit_code_in("powershell stopped (exit code 3): x"),
        Some(3)
    );
    assert_eq!(
        terminal::exit_code_in("powershell stopped (exit code unknown)"),
        None
    );
}

fn collect(command: &str, cwd: &Path) -> Vec<TerminalEvent> {
    let (tx, rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let _stop = terminal::start(
        "t1",
        command,
        cwd,
        move |e| {
            let _ = tx.send(e);
        },
        move || {
            let _ = done_tx.send(());
        },
    )
    .unwrap();
    done_rx.recv_timeout(Duration::from_secs(20)).unwrap();
    rx.try_iter().collect()
}

#[cfg(unix)]
#[test]
fn terminal_streams_output_and_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    let ev = collect("echo hello; echo oops 1>&2; exit 3", dir.path());
    let lines: Vec<_> = ev
        .iter()
        .filter_map(|e| match e {
            TerminalEvent::Line { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(lines, vec!["hello", "oops"]);
    assert!(matches!(
        ev.last(),
        Some(TerminalEvent::Exit { code: 3, .. })
    ));
}

#[cfg(unix)]
#[test]
fn terminal_runs_in_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("marker.txt"), "").unwrap();
    let ev = collect("ls", dir.path());
    assert!(
        ev.iter()
            .any(|e| matches!(e, TerminalEvent::Line { text, .. } if text == "marker.txt"))
    );
    assert!(matches!(
        ev.last(),
        Some(TerminalEvent::Exit { code: 0, .. })
    ));
}

#[cfg(windows)]
#[test]
fn terminal_on_windows_merges_stderr_and_reports_the_exit_code() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("marker.txt"), "").unwrap();
    let ev = collect(
        "Write-Output hello; cmd /c \"echo oops>&2\"; Get-ChildItem -Name; cmd /c exit 3",
        dir.path(),
    );
    let lines: Vec<String> = ev
        .iter()
        .filter_map(|e| match e {
            TerminalEvent::Line { text, .. } => Some(text.trim().to_string()),
            _ => None,
        })
        .collect();
    assert!(lines.iter().any(|l| l == "hello"), "{lines:?}");
    assert!(lines.iter().any(|l| l.contains("oops")), "{lines:?}");
    assert!(lines.iter().any(|l| l == "marker.txt"), "{lines:?}");
    assert!(
        matches!(ev.last(), Some(TerminalEvent::Exit { code: 3, .. })),
        "{ev:?}"
    );
}

#[cfg(windows)]
#[test]
fn terminal_stop_kills_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let (tx, rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let stop = terminal::start(
        "t2",
        "Start-Sleep -Seconds 60",
        dir.path(),
        move |e| {
            let _ = tx.send(e);
        },
        move || {
            let _ = done_tx.send(());
        },
    )
    .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    stop();
    done_rx.recv_timeout(Duration::from_secs(15)).unwrap();
    let ev: Vec<_> = rx.try_iter().collect();
    assert!(
        matches!(ev.last(), Some(TerminalEvent::Stopped { .. })),
        "{ev:?}"
    );
}

#[test]
fn terminal_refuses_empty_commands() {
    let dir = tempfile::tempdir().unwrap();
    assert!(terminal::start("t3", "  ", dir.path(), |_| {}, || {}).is_err());
}

#[test]
fn export_names_are_percent_decoded() {
    use super::percent_decode;
    assert_eq!(percent_decode("logo%20v2.png"), "logo v2.png");
    assert_eq!(percent_decode("caf%C3%A9.ico"), "café.ico");
    // Broken escapes stay as typed.
    assert_eq!(percent_decode("100%"), "100%");
    assert_eq!(percent_decode("a%zzb"), "a%zzb");
}
