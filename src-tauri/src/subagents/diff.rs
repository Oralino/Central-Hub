//! The `diff` option of `hub_start_subagent` (T-134): the hub runs `git diff` and puts the
//! result in the subagent's task. The parent doesn't spend output tokens pasting it, the
//! subagent doesn't spend steps finding it, and models that may not run commands in read-only
//! mode (Antigravity) can review changes too. Called by `Subagents::start`.

use std::collections::{BTreeSet, HashSet};
use std::path::Path;

use serde_json::Value;

use crate::workspace::git::run_git_ok;

/// Largest diff sent, about 40k tokens; a larger one is refused, never cut.
const MAX_DIFF_CHARS: usize = 120_000;
/// Lines of context around each hunk: enough to judge most hunks without opening the file.
const CONTEXT: &str = "-U8";
const MAX_NEW_FILES: usize = 50;

/// Files written by a tool, long and not worth a reviewer's tokens; sent only when `paths`
/// names one (T-135). Lower case, any package manager.
const LOCK_FILES: [&str; 21] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
    "deno.lock",
    "cargo.lock",
    "poetry.lock",
    "uv.lock",
    "pdm.lock",
    "pipfile.lock",
    "composer.lock",
    "gemfile.lock",
    "go.sum",
    "packages.lock.json",
    "gradle.lockfile",
    "podfile.lock",
    "pubspec.lock",
    "mix.lock",
    "flake.lock",
];
const GENERATED_ENDINGS: [&str; 5] = [".min.js", ".min.css", ".js.map", ".css.map", ".mjs.map"];
const KEY_ENDINGS: [&str; 5] = [".pem", ".key", ".pfx", ".p12", ".keystore"];
/// `.env` files that hold no real values, by their last part (`.env.example`).
const ENV_TEMPLATES: [&str; 5] = ["example", "sample", "template", "dist", "defaults"];

/// Why a changed file stays out of the diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LeftOut {
    /// May hold passwords or keys: the diff goes to another company's model. Never sent.
    Secret,
    /// A lock or generated file.
    Generated,
}

fn left_out(path: &str) -> Option<LeftOut> {
    let name = path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
        .to_ascii_lowercase();
    let template = |part: &str| ENV_TEMPLATES.contains(&part);
    let env = name == ".envrc"
        || name
            .strip_suffix(".env")
            .is_some_and(|stem| !template(stem))
        || name
            .strip_prefix(".env.")
            .is_some_and(|rest| !template(rest.rsplit('.').next().unwrap_or(rest)));
    let key = KEY_ENDINGS.iter().any(|e| name.ends_with(e))
        || matches!(
            name.as_str(),
            "id_rsa" | "id_ed25519" | "id_ecdsa" | "id_dsa"
        );
    if env || key {
        Some(LeftOut::Secret)
    } else if LOCK_FILES.contains(&name.as_str())
        || GENERATED_ENDINGS.iter().any(|e| name.ends_with(e))
    {
        Some(LeftOut::Generated)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffText {
    /// One line for the owner's card: what was compared and how large it is.
    pub summary: String,
    pub text: String,
}

/// The changed files in `git diff --name-status -z`: each one's name now, and its name before
/// when it was renamed or copied.
fn changed_files(list: &str) -> Vec<(&str, Option<&str>)> {
    let mut parts = list.split('\0');
    let mut out = Vec::new();
    while let (Some(status), Some(first)) = (parts.next(), parts.next()) {
        if status.starts_with(['R', 'C']) {
            let Some(now) = parts.next() else { break };
            out.push((now, Some(first)));
        } else {
            out.push((first, None));
        }
    }
    out
}

/// The pathspec that keeps a lock or generated file out: one for all files of its kind, as
/// hundreds of names wouldn't fit one Windows command line.
fn kind_of(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let kind = GENERATED_ENDINGS
        .iter()
        .find(|e| name.ends_with(*e))
        .map_or(name.clone(), |e| format!("*{e}"));
    format!(":(top,exclude,icase,glob)**/{kind}")
}

/// `text` with each diff line's number in the new version of its file in front, for a model
/// whose file reader shows none (Antigravity, T-135). Called by `Subagents::start`.
pub fn numbered(text: &str) -> String {
    let start = |header: &str, sign: char| -> Option<(u64, u64)> {
        let part = header.split(' ').find(|p| p.starts_with(sign))?;
        let mut n = part[1..].split(',').map(str::parse::<u64>);
        let first = n.next()?.ok()?;
        Some((first, n.next().and_then(Result::ok).unwrap_or(1)))
    };
    let mut out = String::with_capacity(text.len() + text.len() / 8);
    // The next line number, and how many old and new lines the hunk still has: only those are
    // numbered, so nothing in the code can be taken for a header.
    let (mut at, mut old, mut new) = (0, 0, 0);
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if old == 0 && new == 0 {
            if line.starts_with("@@ ")
                && let (Some(o), Some(n)) = (start(line, '-'), start(line, '+'))
            {
                (at, old, new) = (n.0, o.1, n.1);
            }
        } else if line.starts_with('-') {
            old = old.saturating_sub(1);
            out.push_str("      ");
        } else if !line.starts_with('\\') {
            if !line.starts_with('+') {
                old = old.saturating_sub(1);
            }
            new = new.saturating_sub(1);
            out.push_str(&format!("{at:>5} "));
            at += 1;
        }
        out.push_str(line);
    }
    out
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

    // Asked for by its own name, a lock file is wanted; a folder or nothing means it isn't.
    let named = |file: &str| {
        paths.iter().any(|p| {
            let p = p.replace('\\', "/");
            let p = p.trim_start_matches("./");
            file == p || file.ends_with(&format!("/{p}"))
        })
    };
    let drops = |file: &str| match left_out(file) {
        Some(LeftOut::Generated) if named(file) => None,
        why => why,
    };
    let git_diff = |options: &[&str], paths: &[&str]| {
        // The last two undo settings that would change the names or add a submodule's files.
        let mut args = vec![
            "diff",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--no-relative",
            "--submodule=short",
        ];
        args.extend(options);
        args.push(&from);
        if head.is_some() {
            args.push(&tip);
        }
        args.push("--");
        args.extend(paths);
        run_git_ok(folder, &args).map_err(|e| format!("Couldn't read the diff: {e}"))
    };
    // Read without `paths`: they could hide the old name of a renamed secret file.
    let list = git_diff(&["--name-status", "-M30%", "-C30%", "-z"], &[])?;
    let all = changed_files(&list);
    let within = git_diff(&["--name-only", "--no-renames", "-z"], &paths)?;
    let within: HashSet<&str> = within.split('\0').collect();
    let mut dropped: Vec<(String, LeftOut)> = Vec::new();
    for (now, before) in &all {
        // A secret file under a new, ordinary name still holds the secrets.
        let secret = before.is_some_and(|b| left_out(b) == Some(LeftOut::Secret));
        for (f, why) in [
            (Some(*now), secret.then_some(LeftOut::Secret)),
            (*before, None),
        ] {
            if let Some(f) = f.filter(|f| within.contains(f))
                && let Some(why) = why.or_else(|| drops(f))
                && !dropped.iter().any(|(d, _)| d == f)
            {
                dropped.push((f.to_string(), why));
            }
        }
    }
    let kept_kinds: HashSet<String> = within
        .iter()
        .filter(|f| left_out(f) == Some(LeftOut::Generated) && drops(f).is_none())
        .map(|f| kind_of(f))
        .collect();
    let excludes: BTreeSet<String> = dropped
        .iter()
        .map(|(f, why)| match (why, kind_of(f)) {
            (LeftOut::Generated, kind) if !kept_kinds.contains(&kind) => kind,
            _ => format!(":(top,exclude,literal){f}"),
        })
        .collect();
    let mut wanted = paths.clone();
    wanted.extend(excludes.iter().map(String::as_str));
    // Without renames, a left-out file can't come along as the old side of another one.
    let options: &[&str] = if dropped.is_empty() {
        &[CONTEXT]
    } else {
        &[CONTEXT, "--no-renames"]
    };
    let diff = git_diff(options, &wanted)?;

    // `git diff` leaves out files git doesn't track yet: name them, so they aren't missed.
    let mut new_files = Vec::new();
    if head.is_none() {
        let mut args = vec!["ls-files", "--others", "--exclude-standard", "--"];
        args.extend(&paths);
        let list = run_git_ok(folder, &args).unwrap_or_default();
        for f in list.lines() {
            match drops(f) {
                Some(why) => dropped.push((f.to_string(), why)),
                None => new_files.push(f.to_string()),
            }
        }
    }
    let names = |why: LeftOut| {
        let all: Vec<&str> = dropped
            .iter()
            .filter(|(_, w)| *w == why)
            .map(|(f, _)| f.as_str())
            .collect();
        let shown = all[..all.len().min(MAX_NEW_FILES)].join(", ");
        match all.len().saturating_sub(MAX_NEW_FILES) {
            0 => shown,
            more => format!("{shown} and {more} more"),
        }
    };
    let (secrets, generated) = (names(LeftOut::Secret), names(LeftOut::Generated));
    if diff.trim().is_empty() && new_files.is_empty() {
        if !dropped.is_empty() {
            let mut why = String::from("Nothing in that diff can be sent.");
            if !generated.is_empty() {
                why.push_str(&format!(
                    " Lock and generated files are left out unless `paths` names them: {generated}."
                ));
            }
            if !secrets.is_empty() {
                why.push_str(&format!(
                    " Files that may hold passwords or keys are never sent: {secrets}."
                ));
            }
            return Err(why);
        }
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
    let summary = match dropped.len() {
        0 => format!("{what} ({} lines)", diff.lines().count()),
        n => format!(
            "{what} ({} lines, {n} lock, generated or secret files left out)",
            diff.lines().count()
        ),
    };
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
    if !generated.is_empty() {
        out.push_str(&format!(
            "\n\nAlso changed, left out as lock or generated files: {generated}"
        ));
    }
    if !secrets.is_empty() {
        out.push_str(&format!(
            "\n\nAlso changed, left out because they may hold passwords or keys (don't open them): {secrets}"
        ));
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
    fn secrets_and_lock_files_are_left_out() {
        for f in [
            ".env",
            "web/.env.local",
            "a\\.ENV",
            ".env.example.local",
            "certs/server.key",
            "prod.env",
            ".envrc",
            "id_rsa",
        ] {
            assert_eq!(left_out(f), Some(LeftOut::Secret), "{f}");
        }
        for f in ["Cargo.lock", "web/package-lock.json", "dist/app.min.js"] {
            assert_eq!(left_out(f), Some(LeftOut::Generated), "{f}");
        }
        for f in [
            ".env.example",
            "example.env",
            "src/lock.rs",
            "environment.ts",
            "keys.ts",
            "a.rs",
        ] {
            assert_eq!(left_out(f), None, "{f}");
        }

        let dir = repo();
        let d = dir.path();
        fs::create_dir(d.join("web")).unwrap();
        for (f, text) in [
            (".env", "KEY=old\n"),
            ("web/yarn.lock", "v1\n"),
            ("web/b.txt", "b\n"),
        ] {
            fs::write(d.join(f), text).unwrap();
        }
        git(d, &["add", "-f", "."]);
        git(d, &["commit", "-q", "-m", "files"]);
        fs::write(d.join(".env"), "KEY=hunter2\n").unwrap();
        fs::write(d.join("web/yarn.lock"), "v2\n").unwrap();
        let e = read(d, &json!({})).unwrap_err();
        assert!(e.contains("yarn.lock") && e.contains(".env"), "{e}");
        assert!(!e.contains("hunter2"));
        let named = read(d, &json!({"paths": ["web/yarn.lock"]})).unwrap();
        assert!(named.text.contains("+v2"));
        assert!(
            read(d, &json!({"paths": [".env"]}))
                .unwrap_err()
                .contains("never sent")
        );

        // From a subfolder too, and with a secret file renamed to an ordinary name.
        fs::write(d.join("web/b.txt"), "b2\n").unwrap();
        for folder in [d.to_path_buf(), d.join("web")] {
            let got = read(&folder, &json!({})).unwrap();
            assert!(got.text.contains("+b2"));
            assert!(got.text.contains("web/yarn.lock") && !got.text.contains("+v2"));
            assert!(got.text.contains("don't open them): .env"));
            assert!(!got.text.contains("hunter2") && !got.text.contains("KEY=old"));
            assert!(got.summary.contains("2 lock"), "{}", got.summary);
        }
    }

    #[test]
    fn a_renamed_or_copied_secret_file_stays_out() {
        let dir = repo();
        let d = dir.path();
        fs::create_dir(d.join("web")).unwrap();
        let body: String = (0..20).map(|i| format!("KEY_{i}=hunter{i}\n")).collect();
        fs::write(d.join("web/.env"), &body).unwrap();
        git(d, &["add", "-f", "."]);
        git(d, &["commit", "-q", "-m", "env"]);
        // A setting that would shorten the names in a subfolder.
        git(d, &["config", "diff.relative", "true"]);
        git(d, &["mv", "web/.env", "web/settings.txt"]);
        fs::write(d.join("web/settings.txt"), format!("{body}NEW=hunter99\n")).unwrap();
        fs::write(d.join("a.txt"), "changed\n").unwrap();
        for folder in [d.to_path_buf(), d.join("web")] {
            for spec in [
                json!({}),
                json!({"paths": [":/web/settings.txt", ":/a.txt"]}),
            ] {
                let got = read(&folder, &spec).unwrap();
                assert!(got.text.contains("+changed"));
                assert!(!got.text.contains("hunter"), "{}", got.text);
                assert!(got.text.contains("web/settings.txt"));
            }
        }
    }

    #[test]
    fn many_generated_files_fit_one_command() {
        let dir = repo();
        let d = dir.path();
        let long = "x".repeat(60);
        for i in 0..600 {
            fs::write(d.join(format!("{long}{i}.min.js")), "a\n").unwrap();
        }
        git(d, &["add", "."]);
        fs::write(d.join("a.txt"), "changed\n").unwrap();
        let got = read(d, &json!({})).unwrap();
        assert!(got.text.contains("+changed") && !got.text.contains("+a\n"));
        assert!(got.text.contains("and 550 more"));
        // One asked for by name comes, its kind still stays out.
        let one = format!("{long}1.min.js");
        let got = read(d, &json!({"paths": [one, "a.txt"]})).unwrap();
        assert!(got.text.contains("+a\n"));
    }

    #[test]
    fn each_diff_line_gets_its_number_in_the_new_file() {
        let text = "Diff\n@@ -3,3 +7,4 @@ fn a()\n one\n-two\n+2\n+@@ -1 +1 @@\n three\n```\nafter\n@@ -1 +1 @@\n-a\n\\ No newline at end of file\n+b\nend";
        assert_eq!(
            numbered(text),
            "Diff\n@@ -3,3 +7,4 @@ fn a()\n    7  one\n      -two\n    8 +2\n    9 +@@ -1 +1 @@\n   10  three\n```\nafter\n@@ -1 +1 @@\n      -a\n\\ No newline at end of file\n    1 +b\nend"
        );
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
