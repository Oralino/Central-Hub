//! Central's own list of requests Auto lets through without asking (T-209): reading, tests, lint
//! and builds inside the work folder, plus ordinary file edits there. Used by `Broker::request` for
//! runs whose tool has no checker of its own (local and API models), and for the rest of a reply
//! after "Allow and switch to Auto".
//!
//! It answers "is this one plainly fine?", so anything it can't read for certain asks the owner. It
//! keeps the work moving and is not a sandbox: a test or build runs whatever the project holds.

use std::path::Path;

use serde_json::Value;

use super::{inside, is_edit_tool, same_dir};

/// Longer commands are asked about rather than read.
const MAX_COMMAND: usize = 4000;

/// Folders whose files decide what tools run or may do, so an edit there always asks.
const PROTECTED: [&str; 12] = [
    ".git",
    ".claude",
    ".gemini",
    ".agents",
    ".agent",
    ".codex",
    ".antigravity",
    ".husky",
    ".vscode",
    ".idea",
    ".mcp.json",
    ".npmrc",
];

/// The words a package script's name may start with to count as a test, lint or build.
const SCRIPTS: [&str; 12] = [
    "test",
    "tests",
    "lint",
    "build",
    "typecheck",
    "type",
    "check",
    "format",
    "fmt",
    "compile",
    "unit",
    "coverage",
];

/// Project tools that check or build; also reached through `npx` when the project has them.
const CHECKERS: [&str; 10] = [
    "tsc", "eslint", "prettier", "vitest", "jest", "biome", "pytest", "ruff", "mypy", "rustfmt",
];

/// True when Auto lets this request through. `tool` and `input` are as the agent sent them (with the
/// names `acp::input` adds), `cwd` is the run's work folder.
pub(super) fn is_safe(tool: &str, input: &Value, cwd: &Path) -> bool {
    // The agent wants out of its tool's sandbox: always the owner's call.
    if ["BypassSandbox", "dangerouslyDisableSandbox"]
        .iter()
        .any(|k| !matches!(input.get(*k), None | Some(Value::Null | Value::Bool(false))))
    {
        return false;
    }
    if let Some(command) = input.get("command").and_then(Value::as_str) {
        let here = match input.get("cwd") {
            None | Some(Value::Null) => true,
            Some(Value::String(dir)) => same_dir(cwd, dir) || inside(cwd, dir),
            Some(_) => false,
        };
        let shell = matches!(tool, "Bash" | "PowerShell" | "run_command");
        return here && shell && command_is_safe(command, cwd);
    }
    let path = ["file_path", "notebook_path"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str));
    match path {
        Some(p) => edits_files(tool) && inside(cwd, p) && !is_protected(p, cwd),
        None => false,
    }
}

/// Claude Code's editing tools and Antigravity's.
fn edits_files(tool: &str) -> bool {
    is_edit_tool(tool)
        || matches!(
            tool,
            "write_file"
                | "edit_file"
                | "write_to_file"
                | "replace_file_content"
                | "multi_replace_file_content"
        )
}

/// True for a path inside `cwd` that goes through a protected folder, however Windows would read it
/// (any case, trailing dots and spaces, another stream of the file).
fn is_protected(path: &str, cwd: &Path) -> bool {
    let norm = path.replace('/', "\\").to_lowercase();
    let root = cwd
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase();
    let rest = norm.strip_prefix(&root).unwrap_or(&norm);
    rest.contains(':')
        || rest
            .split('\\')
            .map(|part| part.trim_end_matches(['.', ' ']))
            .any(|part| PROTECTED.contains(&part) || part.contains('~'))
}

/// True when every command of the line is on the list.
fn command_is_safe(line: &str, cwd: &Path) -> bool {
    if line.len() > MAX_COMMAND {
        return false;
    }
    split(line).is_some_and(|commands| {
        !commands.is_empty() && commands.iter().all(|words| words_are_safe(words, cwd))
    })
}

/// Splits a line into its commands and their words, the same way for bash and PowerShell. `None` when
/// the two could read it differently or it holds anything beyond plain words, quotes, `&&`, `||`,
/// `;`, `|`, new lines and output thrown away: variables, substitution, blocks, groups, real
/// redirects, background jobs.
fn split(line: &str) -> Option<Vec<Vec<String>>> {
    // PowerShell takes typographic quotes and dashes for plain ones.
    if line
        .chars()
        .any(|c| matches!(c, '\u{2010}'..='\u{201f}' | '\0'))
    {
        return None;
    }
    let chars: Vec<char> = line.chars().collect();
    let mut commands = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut has_word = false;
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        // An escaped quote opens or closes nothing in bash, but does in PowerShell. Bash also drops
        // the backslash before these others, which can spell `..` or another drive.
        if c == '\\' && matches!(next, Some('"' | '\'' | '.' | ':' | '/' | '\\' | '~')) {
            return None;
        }
        if let Some(q) = quote {
            match c {
                '\n' | '\r' => return None,
                '$' | '`' if q == '"' => return None,
                _ if c == q => quote = None,
                _ => word.push(c),
            }
            i += 1;
            continue;
        }
        let end_word = |words: &mut Vec<String>, word: &mut String, has: &mut bool| {
            if std::mem::take(has) {
                words.push(std::mem::take(word));
            }
        };
        match c {
            '"' | '\'' => {
                quote = Some(c);
                has_word = true;
            }
            ' ' | '\t' => end_word(&mut words, &mut word, &mut has_word),
            '\n' | '\r' | ';' => {
                end_word(&mut words, &mut word, &mut has_word);
                commands.push(std::mem::take(&mut words));
            }
            '|' | '&' => {
                if next == Some(c) {
                    i += 1;
                } else if c == '&' {
                    return None;
                }
                end_word(&mut words, &mut word, &mut has_word);
                commands.push(std::mem::take(&mut words));
            }
            '>' => {
                if matches!(word.as_str(), "1" | "2" | "*") {
                    word.clear();
                    has_word = false;
                }
                end_word(&mut words, &mut word, &mut has_word);
                i = thrown_away(&chars, i + 1)?;
                continue;
            }
            '<' | '$' | '`' | '(' | ')' | '{' | '}' | '\0' => return None,
            '#' if !has_word => return None,
            _ => {
                word.push(c);
                has_word = true;
            }
        }
        i += 1;
    }
    if quote.is_some() {
        return None;
    }
    if has_word {
        words.push(word);
    }
    commands.push(words);
    commands.retain(|w| !w.is_empty());
    Some(commands)
}

/// After a `>` at `at - 1`: where the line goes on when the output is thrown away or joined to the
/// other stream, `None` when it goes to a file.
fn thrown_away(chars: &[char], at: usize) -> Option<usize> {
    let rest: String = chars[at..].iter().take(16).collect();
    let trimmed = rest.trim_start_matches(' ');
    let skipped = rest.len() - trimmed.len();
    ["&1", "&2", "/dev/null", "$null"]
        .iter()
        .find(|t| {
            trimmed.starts_with(**t)
                && trimmed[t.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| c.is_whitespace() || matches!(c, ';' | '|' | '&'))
        })
        .map(|t| at + skipped + t.len())
}

/// One command: a bare program name on the list, with arguments that stay in the work folder.
fn words_are_safe(words: &[String], cwd: &Path) -> bool {
    let Some((program, args)) = words.split_first() else {
        return false;
    };
    let program = program.to_ascii_lowercase();
    let program = [".exe", ".cmd"]
        .iter()
        .find_map(|e| program.strip_suffix(e))
        .unwrap_or(&program);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let first = args.first().copied().unwrap_or("");
    // Printing words touches nothing, so they may look like any path.
    if matches!(program, "echo" | "write-output" | "write-host") {
        return true;
    }
    if !args.iter().all(|a| stays_inside(a, cwd)) {
        return false;
    }
    let has = |bad: &[&str]| {
        args.iter()
            .any(|a| bad.contains(&a.split(['=', ':']).next().unwrap_or(a)))
    };
    // PowerShell also reads the environment and the registry as drives (`Env:`, `HKCU:`).
    if matches!(
        program,
        "ls" | "dir" | "type" | "cat" | "cd" | "sls" | "gci" | "gc"
    ) || program.contains('-')
    {
        let named_drive = |a: &&str| {
            let value = match a.strip_prefix('-') {
                Some(flag) => flag.split_once(':').map_or("", |(_, v)| v),
                None => a,
            };
            value
                .split(',')
                .any(|part| part.find(':').is_some_and(|at| at != 1))
        };
        if args.iter().any(named_drive) {
            return false;
        }
    }
    match program {
        // Without a folder it goes home, and `-` goes back to wherever it was.
        "cd" | "set-location" => args.len() == 1 && !first.starts_with(['-', '+']),
        "ls" | "dir" | "gci" | "get-childitem" | "pwd" | "get-location" | "cat" | "type" | "gc"
        | "get-content" | "head" | "tail" | "wc" | "grep" | "findstr" | "select-string" | "sls"
        | "test-path" | "resolve-path" | "which" | "where" | "get-command" | "stat" | "file"
        | "diff" | "cmp" | "basename" | "dirname" | "true" | "select-object" | "measure-object"
        | "sort-object" | "format-table" | "format-list" | "out-string" | "get-item" | "whoami" => {
            true
        }
        "rg" => !has(&["--pre", "--hostname-bin"]),
        "find" => !args.iter().any(|a| {
            ["-exec", "-ok", "-delete", "-fprint", "-fls"]
                .iter()
                .any(|bad| a.starts_with(bad))
        }),
        // Only "print these lines": sed can also write files and run commands.
        "sed" => {
            first == "-n"
                && args.len() >= 2
                && args[1].strip_suffix('p').is_some_and(|lines| {
                    !lines.is_empty()
                        && lines
                            .chars()
                            .all(|c| c.is_ascii_digit() || c == ',' || c == '$')
                })
                && args[2..].iter().all(|a| !a.starts_with('-'))
        }
        "git" => git_is_safe(&args),
        "npm" | "pnpm" | "yarn" | "bun" => match first {
            "run" | "run-script" => args.get(1).is_some_and(|s| is_check_script(s)),
            "test" | "t" => true,
            "ls" | "list" | "why" => program != "bun",
            "lint" | "build" | "typecheck" => matches!(program, "pnpm" | "yarn"),
            _ => version_only(&args),
        },
        // Only what the project has installed: `npx` would download the rest.
        "npx" => {
            let args = args.strip_prefix(&["--no-install"]).unwrap_or(&args);
            args.first().is_some_and(|tool| {
                CHECKERS.contains(tool)
                    && ["", ".cmd"].iter().any(|ext| {
                        cwd.join("node_modules")
                            .join(".bin")
                            .join(format!("{tool}{ext}"))
                            .is_file()
                    })
            })
        }
        "cargo" => {
            matches!(
                first,
                "test" | "check" | "build" | "clippy" | "fmt" | "tree" | "metadata" | "doc"
            ) && !has(&["--config"])
                || version_only(&args)
        }
        "go" => {
            matches!(first, "test" | "build" | "vet" | "version" | "list")
                && !has(&[
                    "-exec",
                    "--exec",
                    "-toolexec",
                    "--toolexec",
                    "-vettool",
                    "--vettool",
                ])
        }
        "dotnet" => matches!(first, "test" | "build") || version_only(&args),
        "python" | "python3" | "py" => {
            (first == "-m"
                && args.get(1).is_some_and(|m| {
                    matches!(*m, "pytest" | "unittest" | "mypy" | "ruff" | "compileall")
                }))
                || version_only(&args)
        }
        "node" | "rustc" | "deno" | "java" | "gcc" | "cmake" => version_only(&args),
        p => CHECKERS.contains(&p),
    }
}

fn version_only(args: &[&str]) -> bool {
    matches!(args, ["--version" | "-v" | "-V" | "-version"])
}

/// `test`, `lint:fix`, `build-storybook`: a script named after a check.
fn is_check_script(name: &str) -> bool {
    let word = name.split([':', '-', '_', '.']).next().unwrap_or(name);
    SCRIPTS.contains(&word)
}

/// Git commands that only read: the harness's list (`status`, `diff`, `log`, ...), and the listing
/// forms of a few that can also change things.
fn git_is_safe(args: &[&str]) -> bool {
    let args = args.strip_prefix(&["--no-pager"]).unwrap_or(args);
    let owned: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    if crate::harness::sandbox::validate_git_args(&owned).is_ok() {
        return true;
    }
    match args {
        ["branch", rest @ ..] => rest.iter().all(|a| {
            matches!(
                *a,
                "-a" | "-r" | "-v" | "-vv" | "--all" | "--list" | "--remotes" | "--show-current"
            )
        }),
        ["remote"] | ["remote", "-v"] => true,
        ["stash" | "worktree", "list"] => true,
        ["blame" | "describe" | "shortlog", rest @ ..] => {
            !rest.iter().any(|a| a.starts_with("--output"))
        }
        _ => version_only(args),
    }
}

/// True for an argument that can't name anything outside the work folder.
fn stays_inside(arg: &str, cwd: &Path) -> bool {
    if arg == "--%" {
        return false;
    }
    if let Some(flag) = arg.strip_prefix('-') {
        return match flag.split_once(['=', ':']) {
            Some((name, value)) => !has_separator(name) && value_stays_inside(value, cwd),
            None => !has_separator(flag) && !flag.contains(".."),
        };
    }
    value_stays_inside(arg, cwd)
}

fn has_separator(s: &str) -> bool {
    s.contains(['/', '\\'])
}

/// Each comma-separated part (PowerShell takes a list of paths), a Git Bash `/c/x` read as `C:\x`.
fn value_stays_inside(value: &str, cwd: &Path) -> bool {
    value.split(',').all(|part| {
        // A wildcard after a dot can match `..`.
        let climbs =
            |c: &str| c.trim() == ".." || (c.starts_with('.') && c.contains(['*', '?', '[']));
        if part.starts_with('~') || part.contains("::") || part.split(['/', '\\']).any(climbs) {
            return false;
        }
        let b = part.as_bytes();
        let msys = b.len() >= 2
            && b[0] == b'/'
            && b[1].is_ascii_alphabetic()
            && matches!(b.get(2), None | Some(b'/'));
        if msys {
            return inside(cwd, &format!("{}:{}/", &part[1..2], &part[2..]));
        }
        inside(cwd, part)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn ok(cmd: &str) -> bool {
        command_is_safe(cmd, Path::new("C:\\work\\app"))
    }

    #[test]
    fn reading_tests_lint_and_builds_run() {
        for cmd in [
            "git status",
            "git --no-pager log --oneline -5",
            "git diff --stat HEAD~1",
            "git branch --show-current",
            "node --version",
            "npm test",
            "npm run lint",
            "npm run test:unit -- --watch=false",
            "npm run build 2>&1 | tail -20",
            "pnpm lint",
            "cd src && ls -la",
            "cd C:\\work\\app && npm test",
            "cd /c/work/app && cargo test",
            "cargo clippy --all-targets -- -D warnings",
            "python -m pytest tests -q",
            "Get-ChildItem . | Select-Object -First 5",
            "Get-Content src\\main.rs",
            "rg 'foo$' src",
            "grep -rn \"needle\" src 2>/dev/null",
            "Get-ChildItem missing 2>$null",
            "sed -n 1,50p src/main.rs",
            "find . -name '*.ts'",
            "echo \"a/../b\"",
            "git status; git log -1",
            "ls\ngit status",
            "tsc --noEmit",
            "git show HEAD:src/main.rs",
            "grep -rn \"key: b\" src",
            "Get-Content C:\\work\\app\\src\\a.rs",
            "Get-ChildItem -Path:src",
        ] {
            assert!(ok(cmd), "{cmd}");
        }
    }

    #[test]
    fn anything_that_changes_or_leaves_asks() {
        for cmd in [
            "",
            "rm -rf build",
            "Remove-Item a.txt",
            "git push --force",
            "git push",
            "git reset --hard",
            "git clean -fdx",
            "git commit -m x",
            "git checkout -- .",
            "git branch -D main",
            "git branch new",
            "git stash",
            "git remote add x y",
            "git -c core.pager=evil log",
            "git diff --output=x",
            "npm install",
            "npm ci",
            "npm outdated",
            "npm publish",
            "npm run deploy",
            "npm run start",
            "npx cowsay",
            "npx tsc",
            "node script.js",
            "python x.py",
            "cargo run",
            "cargo test --config x",
            "go test -exec ./x",
            "curl https://example.com",
            "npm test && rm -rf /",
            "npm test; curl x",
            "ls | sh",
            "sort -o x y",
            "find . -delete",
            "find . -exec rm {} +",
            "sed -i s/a/b/ x",
            "sed -n '1e rm x' a",
            "rg --pre ./evil x",
            "./git status",
            "C:\\evil\\git.exe status",
        ] {
            assert!(!ok(cmd), "{cmd}");
        }
    }

    #[test]
    fn paths_outside_the_folder_ask() {
        for cmd in [
            "cat ../secret",
            "cat ~/.ssh/id_rsa",
            "cat /etc/passwd",
            "cat /c/Users/x/.ssh/id_rsa",
            "type C:\\Users\\x\\a.txt",
            "Get-Content -Path:C:\\x",
            "Get-Content a.txt,C:\\Users\\x\\b",
            "Get-Content Microsoft.PowerShell.Core\\FileSystem::C:\\x",
            "grep -f/etc/passwd x",
            "grep --file=/etc/passwd x",
            "cd .. && ls",
            "npm test --prefix ../other",
            "cd && cat .ssh/id_rsa",
            "cd - && cat x",
            "Set-Location; Get-Content x",
            "cat .\\./secret",
            "cat C\\:/Users/x/a",
            "cat .?/secret",
            "cat .[.]/secret",
            "cat \".. /secret\"",
            "Get-ChildItem Env:",
            "gci HKCU:\\Software",
            "Get-Content -Path:Env:PATH",
            "cat a,Env:PATH",
            "git diff --no-index a C:\\b",
        ] {
            assert!(!ok(cmd), "{cmd}");
        }
    }

    /// Lines that bash or PowerShell splits elsewhere than a simple reading would.
    #[test]
    fn a_line_the_shells_could_read_differently_asks() {
        for cmd in [
            "ls \\\" ; rm -rf x \\\"",
            "ls \"$(rm x)\"",
            "ls $(rm x)",
            "ls `rm x`",
            "ls & rm x",
            "ls > out.txt",
            "ls 2>/dev/nullx",
            "ls >> out.txt",
            "cat < a",
            "ls # it's\nrm x ; echo '",
            "ls \"a\nrm x\"",
            "ls \u{201c}a\u{201d}",
            "cat {a,/etc/passwd}",
            "echo $HOME",
            "FOO=1 npm test",
            "ls 'open",
            "Get-Content --% C:\\x",
            "gci | % { rm $_ }",
        ] {
            assert!(!ok(cmd), "{cmd}");
        }
        assert!(!ok(&format!("ls {}", "a".repeat(MAX_COMMAND))));
    }

    #[test]
    fn npx_runs_only_what_the_project_has() {
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("node_modules/.bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("tsc.cmd"), "").unwrap();
        assert!(command_is_safe("npx tsc --noEmit", dir.path()));
        assert!(command_is_safe("npx --no-install tsc", dir.path()));
        assert!(!command_is_safe("npx eslint .", dir.path()));
        assert!(!command_is_safe("npx evil", dir.path()));
    }

    #[test]
    fn requests_are_judged_by_tool_folder_and_file() {
        let cwd = Path::new("C:\\work\\app");
        let safe = |tool: &str, input: Value| is_safe(tool, &input, cwd);
        assert!(safe("Bash", json!({ "command": "npm test" })));
        assert!(safe(
            "run_command",
            json!({ "command": "git status", "cwd": "c:/work/app/" })
        ));
        assert!(!safe(
            "run_command",
            json!({ "command": "git status", "cwd": "C:\\other" })
        ));
        assert!(!safe(
            "run_command",
            json!({ "command": "git status", "BypassSandbox": true })
        ));
        assert!(!safe(
            "Bash",
            json!({ "command": "ls", "dangerouslyDisableSandbox": true })
        ));
        assert!(!safe("SomeTool", json!({ "command": "ls" })));
        assert!(safe("Edit", json!({ "file_path": "C:\\work\\app\\a.rs" })));
        assert!(safe("write_file", json!({ "file_path": "src/a.rs" })));
        for path in [
            "C:\\other\\a.rs",
            "..\\a.rs",
            ".git/hooks/pre-commit",
            "C:\\work\\app\\.GIT\\config",
            ".claude\\settings.json",
            ".git.\\config",
            "GIT~1\\config",
            "a.txt:stream",
        ] {
            assert!(!safe("Write", json!({ "file_path": path })), "{path}");
        }
        assert!(!safe("Read", json!({ "file_path": "C:\\work\\app\\a.rs" })));
        assert!(!safe("WebFetch", json!({ "url": "https://example.com" })));
    }
}
