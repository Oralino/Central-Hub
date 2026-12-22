//! The rules every agent follows, whatever model runs it (T-133): the owner's global rules
//! (Settings › Rules: a linked file, extra text, or both) and the project's own rule files
//! (`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`). The hub reads them fresh for each reply and sends
//! what the agent's CLI doesn't load by itself through its system instructions (`deliver`).
//! Rule files are only read, never edited.
//!
//! What each CLI loads by itself (found by probe, 2026-12-21): Claude Code its `CLAUDE.md`
//! files (or a project's `AGENTS.md` when it has none), Codex `AGENTS.md`, Antigravity `AGENTS.md` and `GEMINI.md`.

pub mod deliver;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};

use serde::Serialize;

use crate::chats::model::Tool;
use crate::store::model::RulesSettings;

/// Rule files looked for in a project, in the order they are sent.
const PROJECT_FILES: [&str; 4] = ["AGENTS.md", "CLAUDE.md", ".claude/CLAUDE.md", "GEMINI.md"];
/// Largest rule file read; a bigger one is listed as unreadable instead of cut.
const MAX_FILE_BYTES: u64 = 512 * 1024;
/// How deep `@file` imports are followed.
const MAX_IMPORT_DEPTH: usize = 5;
/// Under a heading, keeps that section from subagents and build-job workers.
const MAIN_ONLY: &str = "<!-- main agent only -->";

/// Where the hub keeps rule prompt files and the owner's home folder; set once at startup.
/// Unset in tests, where runs are built without rules.
struct Place {
    dir: PathBuf,
    home: PathBuf,
}
static PLACE: OnceLock<Place> = OnceLock::new();
/// Settings › Rules, mirrored here so the run builders need no app handle. Set by
/// `store::StoreState` when settings load and on every save, like `chats::next_prompt`.
static CURRENT: RwLock<Option<RulesSettings>> = RwLock::new(None);

/// Called once from `lib.rs` setup, before any chat can start.
pub fn init(data_dir: &Path, home: &Path) {
    let _ = PLACE.set(Place {
        dir: data_dir.join("rules"),
        home: home.to_path_buf(),
    });
    deliver::load_sessions(&data_dir.join("rules"));
    deliver::remove_old_prompts(&data_dir.join("rules"));
}

pub fn set_current(settings: &RulesSettings) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Some(settings.clone());
}

fn current() -> RulesSettings {
    CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_default()
}

/// Which rule files the agent's CLI loads by itself in this run, so they aren't sent twice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Loads {
    /// Claude Code: `CLAUDE.md`. It can read `AGENTS.md` too, depending on its version, settings
    /// and the project's files, so the hub sends that one and has it skip its own copy
    /// (`deliver::skip_files`).
    Claude,
    /// Codex: `AGENTS.md`.
    Codex,
    /// Antigravity: `AGENTS.md` and `GEMINI.md`.
    Antigravity,
    /// Claude Code or Codex with its own loading turned off (a subagent): the hub also sends the
    /// tool's own global file, which it would have followed.
    ClaudeOff,
    CodexOff,
    /// A plain chat or the hub's tool loop.
    Nothing,
}

impl Loads {
    fn loads(self, path: &Path) -> bool {
        let names: &[&str] = match self {
            Loads::Claude => &["CLAUDE.md"],
            Loads::Codex => &["AGENTS.md"],
            Loads::Antigravity => &["AGENTS.md", "GEMINI.md"],
            Loads::ClaudeOff | Loads::CodexOff | Loads::Nothing => &[],
        };
        path.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| names.iter().any(|x| n.eq_ignore_ascii_case(x)))
    }

    /// The rule files in the home folder this tool follows in every project.
    fn own_globals(self) -> &'static [&'static str] {
        match self {
            Loads::Claude | Loads::ClaudeOff => &[".claude/CLAUDE.md"],
            Loads::Codex | Loads::CodexOff => &[".codex/AGENTS.md"],
            Loads::Antigravity => &[
                ".gemini/GEMINI.md",
                ".gemini/AGENTS.md",
                ".gemini/config/GEMINI.md",
                ".gemini/config/AGENTS.md",
            ],
            Loads::Nothing => &[],
        }
    }
}

/// Who gets the rules: a subagent or build-job worker doesn't get "main agent only" sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    Main,
    Subagent,
}

/// One entry of the "Rules" list in a chat or subagent. Mirrors `RuleSource` in `chats/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSource {
    /// "global" or "project".
    pub scope: String,
    /// The file as shown (`~/.claude/CLAUDE.md`, `CLAUDE.md`), or "Extra rules".
    pub label: String,
    /// The file on disk; none for the extra rules.
    pub path: Option<String>,
    /// Estimated size of what this agent gets of it.
    pub tokens: u64,
    /// "sent" (by the hub), "native" (the CLI loads it itself), "same" (another file with the
    /// same text was sent), "missing" or "unreadable".
    pub state: String,
}

/// What one agent gets: the text the hub sends and the list shown to the owner.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RuleSet {
    pub text: String,
    pub sources: Vec<RuleSource>,
}

impl RuleSet {
    /// Every rule token in the agent's context, whoever loads it.
    pub fn tokens(&self) -> u64 {
        self.sources.iter().map(|s| s.tokens).sum()
    }
}

/// A rough token count. Rule files measured 2.7 to 2.8 characters a token (Claude Code's own
/// count of two of them), so 3 is close without a tokenizer.
pub fn estimate_tokens(text: &str) -> u64 {
    (text.chars().count() as u64).div_ceil(3)
}

/// The rules for an agent running in `cwd` under the saved settings; empty before `init`.
pub fn for_run(cwd: &Path, loads: Loads, who: Audience) -> RuleSet {
    match PLACE.get() {
        Some(p) => collect(&current(), &p.home, cwd, loads, who),
        None => RuleSet::default(),
    }
}

/// Gathers global then project rules. Pure apart from reading the files, so it is testable.
pub fn collect(
    settings: &RulesSettings,
    home: &Path,
    cwd: &Path,
    loads: Loads,
    who: Audience,
) -> RuleSet {
    let own: Vec<PathBuf> = loads.own_globals().iter().map(|f| join(home, f)).collect();
    let linked = settings.global_file.as_deref().map(PathBuf::from);
    let mut files: Vec<Found> = Vec::new();
    // The tool's own global file is followed whether or not it is the linked one.
    for path in own
        .iter()
        .filter(|p| p.is_file() && !linked.as_ref().is_some_and(|l| same_path(l, p)))
        .chain(linked.iter())
    {
        files.push(Found {
            scope: "global",
            label: home_label(path, home),
            root: linked_root(path),
            native: loads.loads(path) && own.iter().any(|o| same_path(o, path)),
            path: path.clone(),
        });
    }
    let globals = files.len();
    if settings.project_files {
        let root = project_root(cwd);
        for dir in dirs_between(&root, cwd) {
            // The home folder is not a project, though it may hold a CLI's own files.
            if same_path(&dir, home) {
                continue;
            }
            for name in PROJECT_FILES {
                let path = join(&dir, name);
                if path.is_file() {
                    files.push(Found {
                        scope: "project",
                        label: path
                            .strip_prefix(&root)
                            .map(|p| p.to_string_lossy().replace('\\', "/"))
                            .unwrap_or_else(|_| name.to_string()),
                        root: root.clone(),
                        native: loads.loads(&path),
                        path,
                    });
                }
            }
        }
    }

    // What the agent already has, checked for repeats: a `CLAUDE.md` that only imports
    // `AGENTS.md` gives Claude Code both.
    let texts: Vec<_> = files.iter().map(|f| read_rules(&f.path, &f.root)).collect();
    let mut have: Vec<String> = files
        .iter()
        .zip(&texts)
        .filter(|(f, _)| f.native)
        .filter_map(|(_, t)| t.as_ref().ok().map(|t| t.trim().to_string()))
        .collect();

    let mut out = RuleSet::default();
    let mut bodies: Vec<String> = Vec::new();
    let extra = settings.extra.trim();
    for (i, (file, text)) in files.into_iter().zip(texts).enumerate() {
        if i == globals {
            add_extra(&mut out, &mut bodies, extra);
        }
        add_file(&mut out, &mut bodies, &mut have, file, text, who);
    }
    if out.sources.len() == globals {
        add_extra(&mut out, &mut bodies, extra);
    }

    if !bodies.is_empty() {
        out.text = format!(
            "# The user's rules\nFollow these rules for all your work here. They apply to every \
             agent, whatever tool or model a rule file names. If a project rule conflicts with a \
             global rule, the project rule wins. They replace any earlier version of these rules \
             in this conversation.\n\n{}",
            bodies.join("\n\n")
        );
    }
    out
}

/// A rule file to go through, before its text is read.
struct Found {
    scope: &'static str,
    label: String,
    path: PathBuf,
    /// The folder its links and imports must stay in.
    root: PathBuf,
    /// The CLI loads it itself.
    native: bool,
}

/// The rules typed in Settings, between the global and the project files.
fn add_extra(out: &mut RuleSet, bodies: &mut Vec<String>, extra: &str) {
    if extra.is_empty() {
        return;
    }
    out.sources.push(RuleSource {
        scope: "global".into(),
        label: "Extra rules".into(),
        path: None,
        tokens: estimate_tokens(extra),
        state: "sent".into(),
    });
    bodies.push(block("global", "Extra rules", extra));
}

/// Puts one rule file into `out`: its text when the hub sends it, or only its list entry when
/// the CLI loads it itself, the agent already has its text, or it can't be read.
fn add_file(
    out: &mut RuleSet,
    bodies: &mut Vec<String>,
    have: &mut Vec<String>,
    file: Found,
    text: Result<String, &'static str>,
    who: Audience,
) {
    let mut entry = RuleSource {
        scope: file.scope.into(),
        label: file.label,
        path: Some(file.path.display().to_string()),
        tokens: 0,
        state: "sent".into(),
    };
    match text {
        Err(state) => entry.state = state.into(),
        // The CLI loads the whole file, sections for the main agent included.
        Ok(text) if file.native => {
            entry.tokens = estimate_tokens(&text);
            entry.state = "native".into();
        }
        Ok(text) => {
            let text = match who {
                Audience::Main => text,
                Audience::Subagent => without_main_only(&text),
            };
            let text = text.trim().to_string();
            if text.is_empty() {
                // Nothing in it for this agent: listed with 0 tokens.
            } else if have.iter().any(|h| h.contains(&text)) {
                entry.state = "same".into();
            } else {
                entry.tokens = estimate_tokens(&text);
                bodies.push(block(file.scope, &entry.label, &text));
                have.push(text);
            }
        }
    }
    out.sources.push(entry);
}

fn block(scope: &str, label: &str, text: &str) -> String {
    format!("<rules scope=\"{scope}\" source=\"{label}\">\n{text}\n</rules>")
}

/// Where the owner's linked file and its imports may live: the file's real folder, so a link
/// into a dotfiles repository works.
fn linked_root(path: &Path) -> PathBuf {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    real.parent().unwrap_or(&real).to_path_buf()
}

/// A rule file with its `@file` imports written in, or the list state that says why not.
/// A project's file must resolve inside the project (`root`): a cloned repository can't use a
/// link or an import to send the owner's other files to a model.
fn read_rules(path: &Path, root: &Path) -> Result<String, &'static str> {
    if !path.is_file() {
        return Err("missing");
    }
    let root = root.canonicalize().map_err(|_| "unreadable")?;
    read_inside(path, &root, 0, &mut { MAX_FILE_BYTES }).ok_or("unreadable")
}

/// `left` is what may still be read for the whole tree, so files that import each other end.
fn read_inside(path: &Path, root: &Path, depth: usize, left: &mut u64) -> Option<String> {
    let real = path.canonicalize().ok()?;
    let size = real.metadata().ok()?.len();
    if !real.starts_with(root) || size > *left {
        return None;
    }
    *left -= size;
    let bytes = std::fs::read(&real).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let dir = real.parent()?.to_path_buf();
    let mut fence = Fence::default();
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            let in_code = fence.is_code(line);
            // Claude Code's import syntax, for a line that is only the import: other CLIs
            // would see a bare `@docs/style.md`.
            let import = line
                .trim()
                .strip_prefix('@')
                .filter(|p| !in_code && !p.is_empty() && !p.contains(char::is_whitespace));
            match import {
                Some(p) if depth < MAX_IMPORT_DEPTH => {
                    read_inside(&dir.join(p), root, depth + 1, left)
                        .unwrap_or_else(|| line.to_string())
                }
                _ => line.to_string(),
            }
        })
        .collect();
    Some(lines.join("\n"))
}

/// Tracks ``` and ~~~ blocks, so a `# comment` in a code sample isn't read as a heading.
#[derive(Default)]
struct Fence(Option<(char, usize)>);

impl Fence {
    /// True when `line` belongs to a code block, its fences included.
    fn is_code(&mut self, line: &str) -> bool {
        let t = line.trim_start();
        let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'));
        let len = mark.map_or(0, |c| t.chars().take_while(|x| *x == c).count());
        match (self.0, mark) {
            (Some((open, n)), Some(c)) if c == open && len >= n && t[len..].trim().is_empty() => {
                self.0 = None;
                true
            }
            (Some(_), _) => true,
            (None, Some(c)) if len >= 3 => {
                self.0 = Some((c, len));
                true
            }
            _ => false,
        }
    }
}

/// A heading's level (1 to 6) and title.
fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = &line[level..];
    ((1..=6).contains(&level) && (rest.is_empty() || rest.starts_with([' ', '\t'])))
        .then(|| (level, rest.trim().trim_end_matches('#').trim_end()))
}

/// True when the first non-empty line after a heading is the marker.
fn marked(rest: &[&str]) -> bool {
    rest.iter()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .is_some_and(|l| l.eq_ignore_ascii_case(MAIN_ONLY))
}

/// `text` without the sections marked `<!-- main agent only -->`, subsections included.
fn without_main_only(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut fence = Fence::default();
    let mut skipping: Option<usize> = None;
    let mut kept = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        if !fence.is_code(line)
            && let Some((level, _)) = heading(line)
        {
            if skipping.is_some_and(|s| level <= s) {
                skipping = None;
            }
            if skipping.is_none() && marked(&lines[i + 1..]) {
                skipping = Some(level);
            }
        }
        if skipping.is_none() {
            kept.push(*line);
        }
    }
    kept.join("\n")
}

/// One section of the linked file, for the table in Settings › Rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSection {
    pub title: String,
    pub tokens: u64,
    pub main_only: bool,
}

/// The file's sections: its top-level headings, plus any deeper heading that carries the marker
/// on its own, so the table shows every section kept from subagents.
fn sections(text: &str) -> Vec<RuleSection> {
    let lines: Vec<&str> = text.lines().collect();
    let mut fence = Fence::default();
    let heads: Vec<(usize, usize, &str, bool)> = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            if fence.is_code(line) {
                return None;
            }
            let (level, title) = heading(line)?;
            Some((i, level, title, marked(&lines[i + 1..])))
        })
        .collect();
    let top = heads.iter().map(|h| h.1).min().unwrap_or(1);
    let mut out = Vec::new();
    let intro = heads.first().map_or(lines.len(), |h| h.0);
    let intro_text = lines[..intro].join("\n");
    if !intro_text.trim().is_empty() {
        out.push(RuleSection {
            title: "Introduction".into(),
            tokens: estimate_tokens(&intro_text),
            main_only: false,
        });
    }
    let mut parent_marked = false;
    for (n, (at, level, title, is_marked)) in heads.iter().enumerate() {
        if *level == top {
            parent_marked = *is_marked;
        } else if !is_marked || parent_marked {
            continue;
        }
        let end = heads[n + 1..]
            .iter()
            .find(|h| h.1 <= *level)
            .map_or(lines.len(), |h| h.0);
        out.push(RuleSection {
            title: title.to_string(),
            tokens: estimate_tokens(&lines[*at..end].join("\n")),
            main_only: *is_marked,
        });
    }
    out
}

/// `dir` with a `/` separated path added, in the system's own separators.
fn join(dir: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(dir.to_path_buf(), |d, part| d.join(part))
}

/// The nearest folder at or above `cwd` that holds `.git` (a folder, or a worktree's file),
/// else `cwd` itself.
fn project_root(cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find(|p| p.join(".git").exists())
        .unwrap_or(cwd)
        .to_path_buf()
}

/// `root` down to `cwd`, so rules nearer the working folder come later.
fn dirs_between(root: &Path, cwd: &Path) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = cwd
        .ancestors()
        .take_while(|p| p.starts_with(root))
        .map(Path::to_path_buf)
        .collect();
    dirs.reverse();
    dirs
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// `~/.claude/CLAUDE.md` for a file under the home folder, else its full path.
fn home_label(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(p) => format!("~/{}", p.to_string_lossy().replace('\\', "/")),
        Err(_) => path.display().to_string(),
    }
}

/// Settings › Rules: the linked file and its sections. Mirrors `RulesOverview` in
/// `settings/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesOverview {
    pub label: String,
    /// "sent", "missing" or "unreadable".
    pub state: String,
    pub tokens: u64,
    pub sections: Vec<RuleSection>,
}

/// Reads a linked file's headings for the Settings page. Only a file Settings would accept.
#[tauri::command(async)]
pub fn get_rules_overview(path: String) -> Result<RulesOverview, String> {
    crate::store::model::check_rules_file(&path)?;
    let path = PathBuf::from(path);
    let home = PLACE.get().map(|p| p.home.clone()).unwrap_or_default();
    let label = home_label(&path, &home);
    Ok(match read_rules(&path, &linked_root(&path)) {
        Ok(text) => RulesOverview {
            label,
            state: "sent".into(),
            tokens: estimate_tokens(&text),
            sections: sections(&text),
        },
        Err(state) => RulesOverview {
            label,
            state: state.into(),
            tokens: 0,
            sections: Vec::new(),
        },
    })
}

/// Rule files the tools already keep in the home folder, offered as one-click links in Settings.
#[tauri::command(async)]
pub fn suggested_rule_files() -> Vec<String> {
    let Some(home) = PLACE.get().map(|p| &p.home) else {
        return Vec::new();
    };
    [
        ".claude/CLAUDE.md",
        ".codex/AGENTS.md",
        ".gemini/GEMINI.md",
        ".gemini/AGENTS.md",
        ".gemini/config/GEMINI.md",
        ".gemini/config/AGENTS.md",
    ]
    .iter()
    .map(|p| join(home, p))
    .filter(|p| p.is_file())
    .map(|p| p.display().to_string())
    .collect()
}

/// The rules the open chat's next reply gets, for the Rules row in the context panel.
#[tauri::command(async)]
pub fn get_chat_rules(
    chats: tauri::State<'_, crate::chats::ChatsState>,
    tool: Tool,
    id: String,
) -> Result<Vec<RuleSource>, String> {
    let folder = crate::chats::workspace_info::chat_folder(&chats, tool, &id)?;
    let cwd = folder
        .filter(|f| f.is_dir())
        .unwrap_or_else(|| chats.roots.home.clone());
    let loads = match tool {
        // A Strata chat at a small context runs in simple mode, which loads no rule files.
        Tool::ClaudeCode
            if chats.backends.get(&id).is_some_and(|b| {
                b.source == "strata"
                    && crate::providers::strata_runtime::loaded_context_tokens(&b.model)
                        .is_some_and(|n| n <= crate::providers::strata::SIMPLE_CONTEXT_THRESHOLD)
            }) =>
        {
            Loads::Nothing
        }
        Tool::ClaudeCode => Loads::Claude,
        Tool::Codex => Loads::Codex,
        Tool::Antigravity => Loads::Antigravity,
        Tool::Hub => Loads::Nothing,
        // A claude.ai chat is only read here, never answered by the hub.
        Tool::ClaudeAi => return Ok(Vec::new()),
    };
    Ok(for_run(&cwd, loads, Audience::Main).sources)
}
