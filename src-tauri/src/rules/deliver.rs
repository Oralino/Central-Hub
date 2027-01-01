//! Hands an agent its rules (T-133) through the channel its CLI has for instructions, and
//! starts subagents with only what their role needs (T-134).
//!
//! - Claude Code (Ollama, Strata and API models on it too): a system prompt file, because
//!   Windows limits a command line to 32,767 characters.
//! - Codex: `developerInstructions` on `thread/start` and `thread/resume`.
//! - Antigravity: `systemPrompt.append` on `session/new` and `session/resume`.
//! - The hub's tool loop: its system message; build-job CLIs: the prompt.

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::{Audience, Loads, PLACE, RuleSet, RuleSource, for_run};
use crate::chats::model::Tool;
use crate::providers::ProviderEvent;
use crate::providers::process::{CliCommand, LineParser};

/// Written after a subagent's rules: rule files are written for whoever leads the work.
const SUBAGENT_NOTE: &str = "You are a subagent working for another agent, which leads the work. \
Follow the rules above for the task you were given, but leave the lead's steps to it: don't start \
other agents, reviewers or QA runs, and don't commit, push or open pull requests, even where a \
rule asks for them.";

/// The whole system prompt of a subagent that reviews a diff the hub put in its task.
const DIFF_REVIEWER: &str = "You are a careful code reviewer. The diff in the task is the scope of \
the review. Judge from the diff first; when a hunk can't be judged alone, read only the lines \
around it or search for the callers it affects. Don't read whole files or unrelated code. Report \
only problems you can explain with a concrete failure, each with file:line. Say so when you \
couldn't check something, and say \"No findings\" when there are none.";

/// For Antigravity, whose file reader shows no line numbers (since 1.6.1): the hub numbers the
/// diff for it (`subagents::diff::numbered`).
const NUMBERED_DIFF: &str = "The number in front of each diff line is its line in the new version \
of the file: use it in file:line, and don't count lines yourself. For a place outside the diff, \
name the function and quote the line instead of guessing its number. You can't run \
commands here, not even a search such as rg or grep: one is refused and can end your work without \
an answer. Open a file with your file reader when you need it.";

/// Claude Code's tools per kind of subagent. No `Agent`: subagents don't start subagents.
const DIFF_TOOLS: &str = "Read,Grep,Glob";
const READ_TOOLS: &str = "Read,Grep,Glob,Bash,WebFetch,WebSearch";
const WRITE_TOOLS: &str = "Read,Grep,Glob,Bash,Edit,Write,WebFetch,WebSearch";
/// Also refused by name, in case a later CLI adds them whatever `--tools` says.
const NO_AGENTS: &str = "Agent,Task";

/// First Claude Code known to take `--system-prompt-snapshot`.
const SNAPSHOT_FLAG_SINCE: [u64; 3] = [2, 1, 354];

/// Prompt files are named by their content; one unused for this long is deleted at startup.
const PROMPT_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
const MAX_SESSIONS: usize = 3000;
const SESSIONS_FILE: &str = "sessions.json";

/// Claude Code and Codex sessions and the fingerprint of the rules they hold. Both CLIs keep
/// the instructions a session started with and ignore new ones on a resume, so a chat would
/// never see rules changed later (found by probe). Antigravity takes the new ones.
static SESSIONS: Mutex<VecDeque<(String, String)>> = Mutex::new(VecDeque::new());

/// A local model's source and name, for the check that the rules fit its context window.
pub type LocalModel<'a> = Option<(&'a str, &'a str)>;

/// Gives a chat run its rules. Called by `chats::runs` for every CLI chat it starts or resumes,
/// after the command is built. `chat_id` is the session being resumed.
pub fn arm_chat(
    tool: Tool,
    cmd: &mut CliCommand,
    parser: LineParser,
    chat_id: Option<&str>,
    local: LocalModel,
) -> Result<LineParser, String> {
    if PLACE.get().is_none() {
        return Ok(parser);
    }
    let loads = match tool {
        Tool::ClaudeCode if is_simple(cmd) => Loads::Nothing,
        Tool::ClaudeCode => Loads::Claude,
        Tool::Codex => Loads::Codex,
        Tool::Antigravity => Loads::Antigravity,
        Tool::Grok => Loads::Grok,
        _ => return Ok(parser),
    };
    let set = for_run(&cmd.cwd, loads, Audience::Main);
    check_fit(&set, local)?;
    match tool {
        Tool::ClaudeCode => {
            if !set.text.is_empty() {
                add_claude_prompt(cmd, &set.text)?;
            }
            skip_files(cmd, &sent_claude_files(&set.sources, &["sent", "near"]));
            Ok(track_session(cmd, parser, chat_id, fingerprint(&set.text)))
        }
        Tool::Codex => {
            let text = with_folder_note(&cmd.cwd, set.text);
            Ok(arm_codex(parser, chat_id, text))
        }
        _ if set.text.is_empty() => Ok(parser),
        _ => {
            let text = set.text;
            Ok(crate::subagents::parent::rewrite_writes(parser, move |v| {
                edit_instructions(v, |old| format!("{text}\n\n{old}"));
            }))
        }
    }
}

/// Starts a Claude Code chat on Central API slim (T-205): most free models refuse the 24k tokens
/// a full chat opens with. It keeps the tools for files, commands and the web and the project's
/// rules, and leaves out the owner's global rules, MCP servers, skills, subagents and the longer
/// guides. Called by `chats::runs` instead of `arm_chat`.
pub fn arm_central_api(
    cmd: &mut CliCommand,
    parser: LineParser,
    chat_id: Option<&str>,
) -> Result<LineParser, String> {
    if PLACE.get().is_none() {
        return Ok(parser);
    }
    let set = super::for_central_api(&cmd.cwd);
    let mut skip = sent_claude_files(&set.sources, &["sent", "near"]);
    skip.extend(super::claude_globals());
    slim_chat(cmd, &set.text, &skip)?;
    Ok(track_session(cmd, parser, chat_id, fingerprint(&set.text)))
}

/// `text`, and for a folder inside `AppData` (where the hub keeps worktrees) how to work there.
/// Codex's Windows sandbox runs commands as another Windows user, who can use the folder but not
/// see the ones above it: PowerShell then starts in `C:\` without a word, and a writer looking
/// for its files there found none (T-135). Full paths, `git -C` and `cmd` work (probe). Only for
/// Codex; called for its chats, subagents and build-job workers.
fn with_folder_note(cwd: &Path, text: String) -> String {
    let hidden = cwd
        .components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case("AppData"));
    if !hidden {
        return text;
    }
    let folder = cwd.display();
    let note = format!(
        "Your folder is {folder}. PowerShell starts in C:\\ here, whatever working directory you \
         set, and so does every program it runs; Set-Location can't reach the folder. So in every \
         command give files by their full path in quotes, use git -C \"{folder}\", and run any \
         other program (python, npm, cargo, tests) as cmd /c \"cd /d \"{folder}\" && <command>\". \
         Files that belong to this folder are only there: don't search the rest of the disk for \
         them."
    );
    if text.is_empty() {
        note
    } else {
        format!("{text}\n\n{note}")
    }
}

/// Codex: the rules go in the request that opens the thread. A resumed thread whose rules
/// changed also gets them as a developer message right before its next turn.
fn arm_codex(parser: LineParser, chat_id: Option<&str>, text: String) -> LineParser {
    let parser = {
        let text = text.clone();
        crate::subagents::parent::rewrite_writes(parser, move |v| {
            if !text.is_empty() {
                edit_instructions(v, |old| format!("{text}\n\n{old}"));
            }
        })
    };
    track_codex(parser, chat_id, text)
}

/// Remembers the rules a Codex thread holds, and tells a resumed one about changed rules.
/// Called for chats (`arm_codex`) and subagents (`arm_subagent`).
fn track_codex(mut parser: LineParser, chat_id: Option<&str>, text: String) -> LineParser {
    let now = fingerprint(&text);
    let changed = chat_id.is_some_and(|id| recorded_rules(id).unwrap_or_default() != now);
    Box::new(move |line: &str| {
        let mut out = Vec::new();
        for e in parser(line) {
            match &e {
                ProviderEvent::Started { session_id, .. } if !session_id.is_empty() => {
                    record_session(session_id, &now);
                }
                ProviderEvent::Write { line } if changed => {
                    out.extend(inject_before_turn(line, &text))
                }
                _ => {}
            }
            out.push(e);
        }
        out
    })
}

/// The request that adds the current rules to a Codex thread, when `line` starts its turn. Its
/// text id is one the adapter never waits for, so the answer is ignored.
fn inject_before_turn(line: &str, text: &str) -> Option<ProviderEvent> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v["method"] != "turn/start" {
        return None;
    }
    let text = if text.is_empty() {
        "The rules given earlier in this conversation no longer apply. Stop following them. The \
         project's own rule files that you load yourself still apply."
    } else {
        text
    };
    let line = json!({
        "jsonrpc": "2.0",
        "id": "hub-rules",
        "method": "thread/inject_items",
        "params": {
            "threadId": v["params"]["threadId"],
            "items": [{
                "type": "message",
                "role": "developer",
                "content": [{ "type": "input_text", "text": text }],
            }],
        },
    })
    .to_string();
    Some(ProviderEvent::Write { line })
}

/// What a subagent is started for; decides its tools and prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// Reads the diff in its task, and files only around it.
    ReviewDiff,
    /// Reads and runs read-only commands.
    Read,
    Write,
}

/// Starts a subagent lean: its rules, a short note and the tools its job needs, without the
/// chat extras, the owner's MCP servers and skills, or the CLI's own subagents. Returns the
/// parser to use and the list of rules it was given. `resume` is the session of a follow-up
/// (T-135), which hears about rules changed since. Called by `subagents::launch_real`.
pub fn arm_subagent(
    tool: Tool,
    job: Job,
    cmd: &mut CliCommand,
    parser: LineParser,
    local: LocalModel,
    resume: Option<&str>,
) -> Result<(LineParser, Vec<RuleSource>), String> {
    // Antigravity has no switch for its own rule files; the others' are turned off below. With
    // project files off in Settings, Codex keeps the ones it loads itself, as in a chat.
    let project_files = super::current().project_files;
    let loads = match tool {
        Tool::Antigravity => Loads::Antigravity,
        Tool::Grok => Loads::Grok,
        Tool::Codex if project_files => Loads::CodexOff,
        Tool::Codex => Loads::Codex,
        Tool::ClaudeCode if !is_simple(cmd) => Loads::ClaudeOff,
        _ => Loads::Nothing,
    };
    let set = for_run(&cmd.cwd, loads, Audience::Subagent);
    check_fit(&set, local)?;
    let text = if set.text.is_empty() {
        SUBAGENT_NOTE.to_string()
    } else {
        format!("{}\n\n{SUBAGENT_NOTE}", set.text)
    };
    let parser = match tool {
        Tool::ClaudeCode => {
            lean_claude(
                cmd,
                job,
                &text,
                &sent_claude_files(&set.sources, &["sent", "same", "near"]),
            )?;
            track_session(cmd, parser, resume, fingerprint(&text))
        }
        Tool::Codex => {
            let text = with_folder_note(&cmd.cwd, text);
            track_codex(
                crate::subagents::parent::rewrite_writes(parser, {
                    let text = text.clone();
                    move |v| lean_codex(v, job, &text, project_files)
                }),
                resume,
                text,
            )
        }
        Tool::Antigravity | Tool::Grok => {
            crate::subagents::parent::rewrite_writes(parser, move |v| {
                let role = if job == Job::ReviewDiff {
                    format!("{DIFF_REVIEWER} {NUMBERED_DIFF}\n\n{text}")
                } else {
                    text.clone()
                };
                edit_instructions(v, |_| role.clone());
            })
        }
        _ => parser,
    };
    Ok((parser, set.sources))
}

/// Rules for an agent with no instruction channel of its own (`Loads::Nothing`: the hub's
/// tool loop) or one the hub only gives a prompt (build-job CLIs). Empty when none.
pub fn text_for(cwd: &Path, loads: Loads, who: Audience) -> String {
    for_run(cwd, loads, who).text
}

/// Refuses a build-job agent on a local model whose window the rules would fill, as chats do.
/// Called by `orchestrator::launchers` before it starts one.
pub fn check_job_fit(cwd: &Path, who: Audience, source: &str, model: &str) -> Result<(), String> {
    check_fit(&for_run(cwd, Loads::Nothing, who), Some((source, model)))
}

/// `prompt` with the rules a build-job CLI doesn't load by itself. They follow the prompt: the
/// CLIs title a session by its first line. Called by `orchestrator::launchers` and `driver`.
pub fn with_rules(prompt: &str, cwd: &Path, loads: Loads, who: Audience) -> String {
    let mut text = text_for(cwd, loads, who);
    if loads == Loads::Codex {
        text = with_folder_note(cwd, text);
    }
    if text.is_empty() {
        prompt.to_string()
    } else {
        format!("{prompt}\n\n{text}")
    }
}

/// The rules a build job's Claude Code run doesn't load by itself, as a prompt file.
pub fn arm_job_claude(cmd: &mut CliCommand, who: Audience) -> Result<(), String> {
    let loads = if is_simple(cmd) {
        Loads::Nothing
    } else {
        Loads::Claude
    };
    let set = for_run(&cmd.cwd, loads, who);
    if !set.text.is_empty() {
        add_claude_prompt(cmd, &set.text)?;
    }
    skip_files(cmd, &sent_claude_files(&set.sources, &["sent", "near"]));
    Ok(())
}

/// Refuses a run whose rules would fill more than half of a local model's window: the model
/// would lose the task or the rules without anyone noticing. Cloud models all have room.
fn check_fit(set: &RuleSet, local: LocalModel) -> Result<(), String> {
    let Some((source @ ("ollama" | "strata"), model)) = local else {
        return Ok(());
    };
    // Reading the window asks the local server, so only when there is something to check.
    let tokens = set.tokens();
    if tokens == 0 {
        return Ok(());
    }
    let loaded = crate::providers::ollama::run_options().0;
    let window = crate::chats::handoff::context_window_tokens(
        Tool::Hub,
        Some(source),
        model,
        (source == "ollama")
            .then_some(loaded)
            .flatten()
            .and_then(|n| u32::try_from(n).ok()),
    );
    fits(tokens, window, model)
}

fn fits(tokens: u64, window: u64, model: &str) -> Result<(), String> {
    if tokens <= window / 2 {
        return Ok(());
    }
    Err(format!(
        "Your rules are about {}k tokens, too much for {model}, which has room for {}k and needs at least half of it for the work. Pick a model with a larger context, shorten the rules, or mark sections \"main agent only\" so subagents skip them.",
        tokens.div_ceil(1000),
        window / 1000
    ))
}

/// Claude Code's simple mode loads no rule files (Strata asks for it at small contexts).
fn is_simple(cmd: &CliCommand) -> bool {
    cmd.env
        .iter()
        .any(|(k, v)| k == "CLAUDE_CODE_SIMPLE" && v == "1")
}

/// Removes every `flag value` pair and returns the last value.
fn take_pair(cmd: &mut CliCommand, flag: &str) -> Option<OsString> {
    let mut last = None;
    while let Some(i) = cmd.args.iter().position(|a| a == flag) {
        cmd.args.remove(i);
        if i < cmd.args.len() {
            last = Some(cmd.args.remove(i));
        }
    }
    last
}

/// Puts `text` before what the command already appends to the system prompt, as a file.
fn add_claude_prompt(cmd: &mut CliCommand, text: &str) -> Result<(), String> {
    let old = take_pair(cmd, "--append-system-prompt");
    let all = match old.as_deref().and_then(|o| o.to_str()) {
        Some(old) => format!("{text}\n\n{old}"),
        None => text.to_string(),
    };
    let file = prompt_file(&all)?;
    cmd.args
        .extend(["--append-system-prompt-file".into(), file.into_os_string()]);
    Ok(())
}

/// The files the hub sends that Claude Code could load too, as its `claudeMdExcludes` wants them.
/// Since 2.1.277 it reads a project's `AGENTS.md` when there is no `CLAUDE.md`, or always, as the
/// owner's settings say: skipping the copy is right in every case. `states` is "sent" and "near"
/// (left out as a near copy, so Claude Code must not load it either), plus "same"
/// where the hub sends every file: in a chat, "same" can mean that a `CLAUDE.md` Claude Code
/// loads imports the file, and an excluded file is dropped from the import too (probe).
fn sent_claude_files(sources: &[RuleSource], states: &[&str]) -> Vec<String> {
    sources
        .iter()
        .filter(|s| states.contains(&s.state.as_str()))
        .filter_map(|s| s.path.as_deref())
        .map(|p| p.replace('\\', "/"))
        .filter(|p| {
            let p = p.to_ascii_lowercase();
            p.ends_with("/claude.md") || p.ends_with("/agents.md")
        })
        .collect()
}

/// Keeps Claude Code from loading `files` itself, through the run's own `--settings` (added to
/// what the owner's settings exclude). Called for chats, subagents and build-job workers.
fn skip_files(cmd: &mut CliCommand, files: &[String]) {
    if files.is_empty() {
        return;
    }
    edit_settings(cmd, |s| {
        s.insert("claudeMdExcludes".into(), json!(files));
    });
}

/// Changes the JSON in a Claude Code command's `--settings`, adding the flag when it has none.
/// One that names a file is left alone.
pub(crate) fn edit_settings(
    cmd: &mut CliCommand,
    edit: impl FnOnce(&mut serde_json::Map<String, Value>),
) {
    let Some(i) = cmd.args.iter().position(|a| a == "--settings") else {
        let mut s = serde_json::Map::new();
        edit(&mut s);
        cmd.args
            .extend(["--settings".into(), Value::Object(s).to_string().into()]);
        return;
    };
    if let Some(slot) = cmd.args.get_mut(i + 1)
        && let Some(Value::Object(mut s)) = slot.to_str().and_then(|t| serde_json::from_str(t).ok())
    {
        edit(&mut s);
        *slot = Value::Object(s).to_string().into();
    }
}

/// Cuts a chat's Claude Code command down to what a subagent needs (T-134): measured at about
/// 5k to 10k tokens before the rules, against 63k for a chat with the owner's whole setup.
/// `sent` are the `CLAUDE.md` files the hub sends itself, without the sections for the main
/// agent. Only those are kept from loading twice; the owner's settings, hooks, sign-in and any
/// other rule file Claude Code finds still apply.
fn lean_claude(cmd: &mut CliCommand, job: Job, text: &str, sent: &[String]) -> Result<(), String> {
    let (tools, flag, prompt) = match job {
        Job::ReviewDiff => (
            DIFF_TOOLS,
            "--system-prompt-file",
            format!("{DIFF_REVIEWER}\n\n{text}"),
        ),
        Job::Read => (READ_TOOLS, "--append-system-prompt-file", text.to_string()),
        Job::Write => (WRITE_TOOLS, "--append-system-prompt-file", text.to_string()),
    };
    lean_command(cmd, tools, flag, &prompt, sent)
}

/// Replaces what a chat's command adds (guide, browser tools, tool list) with `tools` and `prompt`,
/// and turns off MCP servers, skills, subagents and auto memory. Called by `lean_claude` and
/// `slim_chat`.
fn lean_command(
    cmd: &mut CliCommand,
    tools: &str,
    flag: &str,
    prompt: &str,
    skip: &[String],
) -> Result<(), String> {
    let file = prompt_file(prompt)?;
    lean_args(cmd, tools, flag, file, skip);
    Ok(())
}

/// The arguments of `lean_command`, without writing the prompt file.
fn lean_args(cmd: &mut CliCommand, tools: &str, flag: &str, file: PathBuf, skip: &[String]) {
    for flag in [
        "--append-system-prompt",
        "--tools",
        "--mcp-config",
        "--allowedTools",
    ] {
        take_pair(cmd, flag);
    }
    cmd.args.extend([
        "--strict-mcp-config".into(),
        "--disable-slash-commands".into(),
        "--tools".into(),
        tools.into(),
        "--disallowedTools".into(),
        NO_AGENTS.into(),
        flag.into(),
        file.into_os_string(),
    ]);
    skip_files(cmd, skip);
    edit_settings(cmd, |s| {
        s.insert("autoMemoryEnabled".into(), json!(false));
    });
}

/// The command of a slim chat: `rules`, the short chat guide and the tools for the work. The
/// approval server adds the ones that ask the owner (`AskUserQuestion`, `ExitPlanMode`).
fn slim_chat(cmd: &mut CliCommand, rules: &str, skip: &[String]) -> Result<(), String> {
    let guide = format!(
        "{}\n\n{}",
        crate::providers::chat_guide::claude_code(),
        crate::providers::claude_cli::INTERRUPT_NUDGE
    );
    let guide = crate::chats::next_prompt::append_to_system(guide);
    let prompt = if rules.is_empty() {
        guide
    } else {
        format!("{rules}\n\n{guide}")
    };
    lean_command(
        cmd,
        WRITE_TOOLS,
        "--append-system-prompt-file",
        &prompt,
        skip,
    )
}

/// The same for Codex, on the thread it opens: no own rule files (the hub sends them), skills,
/// apps, plugins or subagents. MCP servers in the owner's `config.toml` stay: Codex has no
/// switch for all of them. A diff reviewer also gets a short base prompt.
fn lean_codex(v: &mut Value, job: Job, text: &str, own_files_off: bool) {
    if !matches!(v["method"].as_str(), Some("thread/start" | "thread/resume")) {
        return;
    }
    let Some(params) = v.get_mut("params").and_then(Value::as_object_mut) else {
        return;
    };
    params.insert("developerInstructions".into(), json!(text));
    if job == Job::ReviewDiff {
        params.insert("baseInstructions".into(), json!(DIFF_REVIEWER));
    }
    let config = params.entry("config").or_insert_with(|| json!({}));
    if let Some(c) = config.as_object_mut() {
        if own_files_off {
            c.insert("project_doc_max_bytes".into(), json!(0));
        }
        c.insert("skills.include_instructions".into(), json!(false));
        for feature in ["apps", "plugins"] {
            c.insert(format!("features.{feature}"), json!(false));
        }
        // The older `features.multi_agent` no longer takes the tools away (probe, 0.179).
        c.insert("agents.enabled".into(), json!(false));
    }
}

/// Edits the instructions in the request that opens a Codex thread, or an Antigravity or Grok session.
fn edit_instructions(v: &mut Value, edit: impl Fn(&str) -> String) {
    let slot = match v["method"].as_str() {
        Some("thread/start" | "thread/resume") => &mut v["params"]["developerInstructions"],
        _ => match crate::providers::acp::instructions_slot(v) {
            Some(slot) => slot,
            None => return,
        },
    };
    let old = slot.as_str().unwrap_or_default().to_string();
    *slot = json!(edit(&old).trim_end());
}

/// Writes a prompt to `<app data>/rules/prompt-<content hash>.md`, reused while it is the same.
fn prompt_file(text: &str) -> Result<PathBuf, String> {
    let dir = &PLACE.get().ok_or("The rules folder isn't ready.")?.dir;
    write_prompt(dir, text)
}

fn write_prompt(dir: &Path, text: &str) -> Result<PathBuf, String> {
    let path = dir.join(format!("prompt-{}.md", fingerprint(text)));
    // Written again when it exists, so its age counts from the last use and an edited or cut
    // file is put right.
    crate::store::io::write_atomic_verified(&path, text.as_bytes())
        .map_err(|e| format!("Couldn't save the rules for this run: {e}"))?;
    Ok(path)
}

/// Called once at startup, when no run can be reading one.
pub(super) fn remove_old_prompts(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let ours = name
            .to_str()
            .is_some_and(|n| n.starts_with("prompt-") && n.ends_with(".md"));
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok())
            .is_some_and(|age| age > PROMPT_MAX_AGE);
        if ours && old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// A stable content hash (FNV-1a, 64 bits); empty for no text. Names files and spots changes,
/// nothing secret.
fn fingerprint(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Keeps a Claude Code chat on its current rules: remembers which rules a new session recorded,
/// and has a resumed one whose rules changed since send its prompt fresh instead of the record.
/// Only then, because a fresh prompt can cost the chat its prompt cache.
fn track_session(
    cmd: &mut CliCommand,
    mut parser: LineParser,
    chat_id: Option<&str>,
    now: String,
) -> LineParser {
    if let Some(id) = chat_id {
        // A session the hub never gave rules recorded none.
        let recorded = recorded_rules(id).unwrap_or_default();
        if recorded != now && takes_snapshot_flag(&cmd.program) {
            cmd.args
                .extend(["--system-prompt-snapshot".into(), "off".into()]);
        }
        return parser;
    }
    Box::new(move |line: &str| {
        let events = parser(line);
        for e in &events {
            if let ProviderEvent::Started { session_id, .. } = e
                && !session_id.is_empty()
                && recorded_rules(session_id).is_none()
            {
                record_session(session_id, &now);
            }
        }
        events
    })
}

fn takes_snapshot_flag(program: &Path) -> bool {
    crate::tools::probe_version(program).is_some_and(|v| version_at_least(&v, SNAPSHOT_FLAG_SINCE))
}

fn version_at_least(text: &str, min: [u64; 3]) -> bool {
    let mut parts = text
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u64>().unwrap_or(0));
    let v = [(); 3].map(|()| parts.next().unwrap_or(0));
    v >= min
}

fn recorded_rules(id: &str) -> Option<String> {
    SESSIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(s, _)| s == id)
        .map(|(_, h)| h.clone())
}

fn record_session(id: &str, rules: &str) {
    // Held while saving, so two new chats can't write their lists in the wrong order.
    let mut all = SESSIONS.lock().unwrap_or_else(|e| e.into_inner());
    if all.iter().any(|(s, r)| s == id && r == rules) {
        return;
    }
    all.retain(|(s, _)| s != id);
    all.push_back((id.to_string(), rules.to_string()));
    while all.len() > MAX_SESSIONS {
        all.pop_front();
    }
    if let Some(place) = PLACE.get()
        && let Ok(bytes) = serde_json::to_vec(&*all)
        && let Err(e) =
            crate::store::io::write_atomic_verified(&place.dir.join(SESSIONS_FILE), &bytes)
    {
        eprintln!("central-hub: couldn't save which rules a chat started with ({e})");
    }
}

pub(super) fn load_sessions(dir: &Path) {
    if let Some(saved) = std::fs::read(dir.join(SESSIONS_FILE))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
    {
        *SESSIONS.lock().unwrap_or_else(|e| e.into_inner()) = saved;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// T-205: a slim chat keeps its session, model and mode, and loses what a full chat adds.
    #[test]
    fn a_slim_chat_drops_the_extras_and_the_global_rules() {
        let mut c = cmd(&[
            "--resume",
            "s1",
            "--model",
            "auto",
            "--permission-mode",
            "plan",
            "--mcp-config",
            "browser.json",
            "--allowedTools",
            "mcp__hub-browser",
            "--tools",
            "Agent,Bash",
            "--append-system-prompt",
            "long guide",
        ]);
        let skip = ["C:/u/.claude/CLAUDE.md".to_string()];
        lean_args(
            &mut c,
            WRITE_TOOLS,
            "--append-system-prompt-file",
            "p.md".into(),
            &skip,
        );
        let args: Vec<_> = c.args.iter().filter_map(|a| a.to_str()).collect();
        let all = args.join(" ");
        assert!(
            all.starts_with("--resume s1 --model auto --permission-mode plan"),
            "{all}"
        );
        for gone in ["browser", "long guide", "Agent,Bash"] {
            assert!(!all.contains(gone), "{gone}: {all}");
        }
        for kept in [
            "--strict-mcp-config",
            "--disable-slash-commands",
            WRITE_TOOLS,
            "p.md",
            ".claude/CLAUDE.md",
        ] {
            assert!(all.contains(kept), "{kept}: {all}");
        }
    }

    fn cmd(args: &[&str]) -> CliCommand {
        CliCommand {
            program: "claude.exe".into(),
            args: args.iter().map(Into::into).collect(),
            cwd: ".".into(),
            stdin: Vec::new(),
            env_remove: Vec::new(),
            env: Vec::new(),
        }
    }

    #[test]
    fn pairs_are_taken_out_whole() {
        let mut c = cmd(&[
            "-p",
            "--mcp-config",
            "a",
            "--model",
            "m",
            "--mcp-config",
            "b",
        ]);
        assert_eq!(take_pair(&mut c, "--mcp-config").unwrap(), "b");
        assert_eq!(c.args, ["-p", "--model", "m"]);
        assert!(take_pair(&mut c, "--mcp-config").is_none());
    }

    #[test]
    fn rules_go_before_the_hubs_own_instructions() {
        let mut v = json!({"method":"thread/start","params":{"developerInstructions":"guide"}});
        edit_instructions(&mut v, |old| format!("rules\n\n{old}"));
        assert_eq!(v["params"]["developerInstructions"], "rules\n\nguide");
        let mut v = json!({"method":"session/resume","params":{"_meta":{"antigravity":{"systemPrompt":{"append":"guide"}}}}});
        edit_instructions(&mut v, |old| format!("rules\n\n{old}"));
        assert_eq!(
            v["params"]["_meta"]["antigravity"]["systemPrompt"]["append"],
            "rules\n\nguide"
        );
        let other = json!({"method":"turn/start","params":{}});
        let mut v = other.clone();
        edit_instructions(&mut v, |_| "x".into());
        assert_eq!(v, other);
    }

    #[test]
    fn changed_rules_reach_a_codex_thread_before_its_turn() {
        let turn = json!({"method":"turn/start","params":{"threadId":"t1"}}).to_string();
        let Some(ProviderEvent::Write { line }) = inject_before_turn(&turn, "new rules") else {
            panic!("nothing injected");
        };
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["method"], "thread/inject_items");
        assert_eq!(v["params"]["threadId"], "t1");
        assert_eq!(v["params"]["items"][0]["content"][0]["text"], "new rules");
        let other = json!({"method":"thread/resume","params":{}}).to_string();
        assert!(inject_before_turn(&other, "x").is_none());
    }

    #[test]
    fn codex_is_told_how_to_work_in_a_folder_its_sandbox_cannot_see_into() {
        let worktree = Path::new("C:/Users/you/AppData/Roaming/app/worktrees/x");
        let text = with_folder_note(worktree, "rules".into());
        assert!(text.starts_with("rules\n\n") && text.contains("worktrees"));
        assert!(!with_folder_note(worktree, String::new()).starts_with('\n'));
        let job = |loads| with_rules("Do it", worktree, loads, Audience::Subagent);
        assert!(job(Loads::Codex).starts_with("Do it\n\n") && job(Loads::Codex).contains("git -C"));
        assert!(!job(Loads::Antigravity).contains("git -C"));
        assert_eq!(
            with_folder_note(Path::new("C:/code/app"), "rules".into()),
            "rules"
        );
    }

    #[test]
    fn a_codex_subagent_loads_nothing_of_its_own() {
        let mut v = json!({"method":"thread/start","params":{"developerInstructions":"guide","config":{"keep":1}}});
        lean_codex(&mut v, Job::Read, "rules", true);
        let p = &v["params"];
        assert_eq!(p["developerInstructions"], "rules");
        assert_eq!(p["config"]["keep"], 1);
        assert_eq!(p["config"]["project_doc_max_bytes"], 0);
        assert_eq!(p["config"]["agents.enabled"], false);
        assert!(p.get("baseInstructions").is_none());
        lean_codex(&mut v, Job::ReviewDiff, "rules", true);
        assert_eq!(v["params"]["baseInstructions"], DIFF_REVIEWER);
    }

    #[test]
    fn claude_skips_only_the_files_the_hub_sends() {
        let source = |path: &str, state: &str| RuleSource {
            scope: "project".into(),
            label: path.into(),
            path: Some(path.into()),
            tokens: 1,
            state: state.into(),
            like: None,
        };
        let sources = [
            source("C:\\app\\CLAUDE.md", "sent"),
            source("C:\\app\\web\\CLAUDE.md", "same"),
            source("C:\\app\\old\\CLAUDE.md", "unreadable"),
            source("C:\\app\\AGENTS.md", "sent"),
            source("C:\\app\\web\\AGENTS.md", "near"),
            source("C:\\app\\web\\GEMINI.md", "near"),
        ];
        let near = sent_claude_files(&sources, &["near"]);
        assert_eq!(
            near,
            ["C:/app/web/AGENTS.md"],
            "Claude Code never reads GEMINI.md"
        );
        let got = sent_claude_files(&sources, &["sent"]);
        assert_eq!(got, ["C:/app/CLAUDE.md", "C:/app/AGENTS.md"]);
        let got = sent_claude_files(&sources, &["sent", "same"]);
        assert_eq!(
            got,
            [
                "C:/app/CLAUDE.md",
                "C:/app/web/CLAUDE.md",
                "C:/app/AGENTS.md"
            ]
        );
        for args in [&["-p"][..], &["-p", "--settings", r#"{"keep":1}"#]] {
            let mut c = cmd(args);
            skip_files(&mut c, &got);
            let s: Value = serde_json::from_str(c.args.last().unwrap().to_str().unwrap()).unwrap();
            assert_eq!(s["claudeMdExcludes"][2], "C:/app/AGENTS.md");
            assert_eq!(s.get("keep").is_some(), args.len() > 1);
        }
        // Nothing sent, or settings kept in a file: the command stays as it is.
        let mut c = cmd(&["-p", "--settings", "C:/s.json"]);
        skip_files(&mut c, &got);
        assert_eq!(c.args, ["-p", "--settings", "C:/s.json"]);
        let mut c = cmd(&["-p"]);
        skip_files(&mut c, &[]);
        assert_eq!(c.args, ["-p"]);
    }

    #[test]
    fn a_file_that_a_loaded_claude_md_imports_is_not_skipped() {
        let dir = tempfile::tempdir().unwrap();
        let (home, repo) = (dir.path().join("home"), dir.path().join("app"));
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(repo.join("AGENTS.md"), "SHARED").unwrap();
        let settings = crate::store::model::RulesSettings {
            project_files: true,
            ..Default::default()
        };
        let skipped = || {
            let set = crate::rules::collect(&settings, &home, &repo, Loads::Claude, Audience::Main);
            sent_claude_files(&set.sources, &["sent", "near"]).len()
        };
        assert_eq!(skipped(), 1, "sent by the hub, so Claude Code skips it");
        std::fs::write(repo.join("CLAUDE.md"), "@AGENTS.md").unwrap();
        assert_eq!(skipped(), 0, "Claude Code loads it through CLAUDE.md");
        // A worker's copy lacks the main-agent section in the middle, so the texts differ.
        let marked = "# A\none\n# Team\n<!-- main agent only -->\nlead\n# B\ntwo\n";
        std::fs::write(repo.join("AGENTS.md"), marked).unwrap();
        for who in [Audience::Main, Audience::Subagent] {
            let set = crate::rules::collect(&settings, &home, &repo, Loads::Claude, who);
            assert_eq!(set.sources[0].state, "same", "{who:?}");
            assert!(sent_claude_files(&set.sources, &["sent", "near"]).is_empty());
        }
        // With its own loading off nothing is imported: the text is sent, once.
        let set = crate::rules::collect(
            &settings,
            &home,
            &repo,
            Loads::ClaudeOff,
            Audience::Subagent,
        );
        assert_eq!(set.text.matches("two").count(), 1);
    }

    #[test]
    fn only_rules_that_leave_room_for_work_start_on_a_small_model() {
        assert!(fits(16_000, 32_000, "m").is_ok());
        let e = fits(16_001, 32_000, "small").unwrap_err();
        assert!(
            e.contains("17k") && e.contains("small") && e.contains("32k"),
            "{e}"
        );
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(version_at_least(
            "2.1.354 (Claude Code)",
            SNAPSHOT_FLAG_SINCE
        ));
        assert!(version_at_least("2.10.0", SNAPSHOT_FLAG_SINCE));
        assert!(!version_at_least("2.1.99", SNAPSHOT_FLAG_SINCE));
        assert!(!version_at_least("unknown", SNAPSHOT_FLAG_SINCE));
    }

    #[test]
    fn a_prompt_file_is_named_by_its_text() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_prompt(dir.path(), "one").unwrap();
        assert_eq!(a, write_prompt(dir.path(), "one").unwrap());
        assert_ne!(a, write_prompt(dir.path(), "two").unwrap());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "one");
        // Fresh files stay.
        remove_old_prompts(dir.path());
        assert!(a.is_file());
        assert_eq!(fingerprint(""), "");
    }
}
