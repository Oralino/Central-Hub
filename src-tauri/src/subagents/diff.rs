//! The `diff` option of `hub_start_subagent` (T-134): the hub runs `git diff` and puts the
//! result in the subagent's task. The parent doesn't spend output tokens pasting it, the
//! subagent doesn't spend steps finding it, and models that may not run commands in read-only
//! mode (Antigravity) can review changes too. Called by `Subagents::start`.

use std::path::Path;

use serde_json::Value;

use crate::workspace::git::run_git_ok;

/// Largest diff sent, about 40k tokens; a larger one is refused, never cut.
const MAX_DIFF_CHARS: usize = 120_000;
/// Lines of context around each hunk: enough to judge most hunks without opening the file.
const CONTEXT: &str = "-U8";
const MAX_NEW_FILES: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffText {
    /// One line for the owner's card: what was compared and how large it is.
    pub summary: String,
    pub text: String,
}

/// Reads `{ base?, head?, paths? }` against the repository at `folder`. `base` defaults to HEAD.
/// Without `head` it is everything since `base`, uncommitted changes included; with it, what
/// `head` changed since it left `base` (as a pull request shows).
pub fn read(folder: &Path, spec: &Value) -> Result<DiffText, String> {
    let text = |k: &str| spec[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let base = text("base").unwrap_or("HEAD");
    let head = text("head");
    let base_id = commit(folder, base)?;
    let tip = match head {
        Some(h) => commit(folder, h)?,
        None => "HEAD".to_string(),
    };
    // Unrelated histories have no merge base: compare with the base itself.
    let from = run_git_ok(folder, ["merge-base", &base_id, &tip]).unwrap_or(base_id);
    // Anything but a list of names is refused: ignoring it would send the whole diff.
    let paths: Vec<&str> = match &spec["paths"] {
        Value::Null => Vec::new(),
        v => v
            .as_array()
            .and_then(|a| a.iter().map(Value::as_str).collect())
            .ok_or("`paths` must be a list of file or folder names.")?,
    };

    let mut args = vec![
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        CONTEXT,
        &from,
    ];
    if head.is_some() {
        args.push(&tip);
    }
    args.push("--");
    args.extend(&paths);
    let diff = run_git_ok(folder, &args).map_err(|e| format!("Couldn't read the diff: {e}"))?;

    // `git diff` leaves out files git doesn't track yet: name them, so they aren't missed.
    let mut new_files = Vec::new();
    if head.is_none() {
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "--"];
        args.extend(&paths);
        let list = run_git_ok(folder, &args).unwrap_or_default();
        new_files = list.lines().map(str::to_string).collect();
    }
    if diff.trim().is_empty() && new_files.is_empty() {
        return Err(format!(
            "That diff is empty: nothing changed since {base}. Check `base`, `head` and `paths`."
        ));
    }
    let size = diff.chars().count();
    if size > MAX_DIFF_CHARS {
        return Err(format!(
            "That diff has {size} characters; the most one subagent gets is {MAX_DIFF_CHARS}. Start one per group of files with `paths`."
        ));
    }
    let what = match head {
        Some(h) => format!("{base}...{h}"),
        None => format!("changes since {base}, uncommitted ones included"),
    };
    let summary = format!("{what} ({} lines)", diff.lines().count());
    // A fence longer than any in the diff, so changed Markdown can't close it early.
    let longest = diff
        .split(|c| c != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat(longest.max(2) + 1);
    let mut out = format!("Diff to work from: {summary}\n{fence}diff\n{diff}\n{fence}");
    if head.is_some() && commit(folder, "HEAD").ok().as_deref() != Some(tip.as_str()) {
        out.push_str(
            "\n\nThis version isn't checked out: files in the folder may differ from the diff. \
             Trust the diff, and say so when you can't confirm something from it.",
        );
    }
    if !new_files.is_empty() {
        let more = new_files.len().saturating_sub(MAX_NEW_FILES);
        new_files.truncate(MAX_NEW_FILES);
        out.push_str("\n\nNew files git doesn't track yet (not in the diff; read them):\n");
        out.push_str(&new_files.join("\n"));
        if more > 0 {
            out.push_str(&format!("\nand {more} more"));
        }
    }
    Ok(DiffText { summary, text: out })
}

/// The commit a name stands for. `--end-of-options` keeps a name from being read as a flag.
fn commit(folder: &Path, name: &str) -> Result<String, String> {
    run_git_ok(
        folder,
        [
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{name}^{{commit}}"),
        ],
    )
    .map_err(|_| format!("`{name}` isn't a branch or commit in this chat's folder."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    fn git(dir: &Path, args: &[&str]) {
        crate::workspace::git::run_git_with_identity(dir, args)
            .map(|o| assert!(o.success(), "{args:?}"))
            .unwrap();
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        git(d, &["init", "-q", "-b", "main"]);
        fs::write(d.join("a.txt"), "one\n").unwrap();
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "first"]);
        dir
    }

    #[test]
    fn uncommitted_changes_and_new_files_are_included() {
        let dir = repo();
        fs::write(dir.path().join("a.txt"), "two\n").unwrap();
        fs::write(dir.path().join("new.txt"), "x\n").unwrap();
        let d = read(dir.path(), &json!({})).unwrap();
        assert!(d.text.contains("-one") && d.text.contains("+two"));
        assert!(d.text.contains("new.txt"));
        let only = read(dir.path(), &json!({"paths": ["a.txt"]})).unwrap();
        assert!(!only.text.contains("new.txt"));
    }

    #[test]
    fn a_head_gives_only_what_that_branch_changed() {
        let dir = repo();
        let d = dir.path();
        git(d, &["checkout", "-q", "-b", "feat"]);
        fs::write(d.join("b.txt"), "```\nfeature\n").unwrap();
        git(d, &["add", "."]);
        git(d, &["commit", "-q", "-m", "feat"]);
        git(d, &["checkout", "-q", "main"]);
        fs::write(d.join("a.txt"), "main moved\n").unwrap();
        git(d, &["commit", "-q", "-am", "main"]);
        let got = read(d, &json!({"base": "main", "head": "feat"})).unwrap();
        assert!(got.text.contains("+feature"));
        assert!(!got.text.contains("main moved"));
        assert!(got.text.contains("isn't checked out"));
        assert!(
            !read(d, &json!({"base": "HEAD~1", "head": "main"}))
                .unwrap()
                .text
                .contains("isn't checked out")
        );
        // The diff holds a ``` line, so its fence is longer.
        assert!(got.text.contains("\n````diff\n"));
    }

    #[test]
    fn bad_names_empty_and_oversized_diffs_are_refused() {
        let dir = repo();
        let d = dir.path();
        assert!(read(d, &json!({})).unwrap_err().contains("empty"));
        assert!(
            read(d, &json!({"paths": "a.txt"}))
                .unwrap_err()
                .contains("list")
        );
        for name in ["nope", "--output=x"] {
            let e = read(d, &json!({"base": name})).unwrap_err();
            assert!(e.contains("isn't a branch"), "{e}");
        }
        assert!(!d.join("x").exists());
        fs::write(d.join("a.txt"), "line\n".repeat(30_000)).unwrap();
        assert!(read(d, &json!({})).unwrap_err().contains("`paths`"));
    }
}
