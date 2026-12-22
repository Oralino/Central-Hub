//! Keeps a chat's CLI from starting agents of its own while Settings › Subagents is on (T-139):
//! they run the CLI's own models, whatever the owner enabled. Each CLI asks Central before an
//! agent starts (all found by probe, see the ticket) and only its search and web helpers pass.
//! Nothing goes into the owner's or the project's config files:
//! - Claude Code: an http hook on the subagents server, in the run's `--settings`.
//! - Codex: a command hook in the thread's `config`, trusted by its own hash only.
//! - Antigravity: a command hook in a folder of Central's own, added to the run's workspace.
//!
//! The command hooks run this program with `HOOK_FLAG`; `run_hook` answers them.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::parent::{SERVER, TOKEN_ENV};
use crate::providers::process::{self, CliCommand, Limits, LineParser};

/// Where Claude Code asks on Central's subagents server.
pub const HOOK_PATH: &str = "/hooks/agent";
/// Starts this program as a hook instead of the app.
const HOOK_FLAG: &str = "--agent-hook";
/// Claude Code's other built-in agents, denied by name too so a chat isn't offered them.
const CLAUDE_HIDDEN: [&str; 5] = [
    "general-purpose",
    "claude",
    "Plan",
    "statusline-setup",
    "claude-code-guide",
];
/// Codex's tool that starts an agent: `spawn_agent`, or `collaborationspawn_agent` with newer
/// models (GPT-6), which has no agent types: each one is a copy of the chat's agent, with its
/// task encrypted. No search helper can be told apart there, so none starts (probe).
const CODEX_MATCHER: &str = ".*spawn_agent$";
/// Seconds a CLI waits for the answer.
const HOOK_TIMEOUT_SECS: u64 = 10;
/// How long Codex may take to list the hook; normally a quarter of a second.
const TRUST_DEADLINE: Duration = Duration::from_secs(5);

/// A Codex hook's key and hash.
type Trust = (String, String);

/// The CLI that asks, which decides the names and the shape of the answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker {
    Claude,
    Codex,
    Antigravity,
}

impl Asker {
    /// The agents a chat keeps (owner, 2026-12-22): searching code and reading web pages.
    /// `web-fetch` is a chat's only way to read a page where Claude Code uses it; Codex and
    /// Antigravity's `research` search the web with their own tools.
    fn kept(self) -> &'static [&'static str] {
        match self {
            Asker::Claude => &["Explore", "web-fetch"],
            Asker::Codex => &["explorer"],
            Asker::Antigravity => &["research"],
        }
    }

    fn arg(self) -> &'static str {
        match self {
            Asker::Claude => "claude",
            Asker::Codex => "codex",
            Asker::Antigravity => "antigravity",
        }
    }
}

/// The answer to one hook call: refuse with what to do instead, or let it go on. A kept helper
/// loses a `model` the chat picked, so it stays on the chat's own. Called by the server (Claude
/// Code) and `run_hook`.
pub fn check(asker: Asker, call: &Value) -> Value {
    let kept = |name: &Value| name.as_str().is_some_and(|n| asker.kept().contains(&n));
    let (tool, input, name_key) = match asker {
        Asker::Claude => (&call["tool_name"], &call["tool_input"], "subagent_type"),
        Asker::Codex => (&call["tool_name"], &call["tool_input"], "agent_type"),
        Asker::Antigravity => (
            &call["toolCall"]["name"],
            &call["toolCall"]["args"],
            "TypeName",
        ),
    };
    let tool = tool.as_str().unwrap_or_default();
    let refused = || {
        let only = match (asker, tool) {
            (Asker::Codex, "spawn_agent") => "only agent_type \"explorer\"".to_string(),
            (Asker::Claude | Asker::Antigravity, _) => {
                format!("only {}", asker.kept().join(" and "))
            }
            _ => "no agent of Codex's own (search the code yourself)".to_string(),
        };
        let reason = format!(
            "Not started: with Settings › Subagents on, {only} may start here, because other \
             agents would ignore the models the user enabled. Use hub_start_subagent of the \
             {SERVER} tools instead: pick a model from hub_list_models and the nearest role \
             (reviewer, qa, coder or writer), and put what this agent should do in the task. If \
             no model fits, do the work yourself and say so."
        );
        match asker {
            Asker::Antigravity => json!({ "decision": "deny", "reason": reason }),
            _ => json!({ "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": reason,
            }}),
        }
    };
    let ok = match (asker, tool) {
        (Asker::Claude, "Agent" | "Task") | (Asker::Codex, "spawn_agent") => kept(&input[name_key]),
        (Asker::Codex, t) if t.ends_with("spawn_agent") => false,
        // One agent per call in the arguments, or a list of them.
        (Asker::Antigravity, "invoke_subagent") => match input["Subagents"].as_array() {
            Some(list) => !list.is_empty() && list.iter().all(|s| kept(&s[name_key])),
            None => kept(&input[name_key]),
        },
        // Scripts and teams that start agents of any kind.
        (Asker::Claude, "Workflow") => false,
        (Asker::Antigravity, "define_subagent" | "swarm" | "run_workflow") => false,
        // Another tool: the matchers don't ask about it.
        _ => return json!({}),
    };
    if !ok {
        return refused();
    }
    let without_model = |v: &Value| {
        let mut v = v.clone();
        let had = v.as_object_mut().and_then(|o| o.remove("model")).is_some();
        (v, had)
    };
    match asker {
        Asker::Claude | Asker::Codex => {
            let (input, had) = without_model(input);
            if !had {
                return json!({});
            }
            let mut out = json!({ "hookEventName": "PreToolUse", "updatedInput": input });
            if asker == Asker::Codex {
                // Codex takes changed arguments only with an "allow".
                out["permissionDecision"] = json!("allow");
            }
            json!({ "hookSpecificOutput": out })
        }
        // Its changes are merged over the call, so the chat's model is named, not removed.
        Asker::Antigravity => {
            let mut changes = json!({});
            if let Some(list) = input["Subagents"].as_array()
                && list.iter().any(|s| s.get("Model").is_some())
            {
                let mut list = list.clone();
                for s in &mut list {
                    s["Model"] = json!("inherit");
                }
                changes["Subagents"] = json!(list);
            }
            if input.get("Model").is_some() {
                changes["Model"] = json!("inherit");
            }
            match changes == json!({}) {
                true => changes,
                false => json!({ "decision": "allow", "overwrite": changes }),
            }
        }
    }
}

/// Answers a command hook when this program was started as one: the call on stdin, the answer
/// on stdout. True when it did, and the app must not start. Called first thing in `lib::run`.
/// Input it can't read is refused: a hook that says nothing lets the agent start.
pub fn run_hook() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(HOOK_FLAG) {
        return false;
    }
    let asker = match args.next().as_deref() {
        Some("antigravity") => Asker::Antigravity,
        _ => Asker::Codex,
    };
    let mut call = Vec::new();
    let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut call);
    println!("{}", ascii(&answer(asker, &String::from_utf8_lossy(&call))));
    true
}

/// JSON in plain ASCII: PowerShell, between this program and Codex, reads a program's output in
/// the PC's own code page and would spoil other characters.
fn ascii(v: &Value) -> String {
    let mut out = String::new();
    for c in v.to_string().chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        }
    }
    out
}

fn answer(asker: Asker, text: &str) -> Value {
    let call = serde_json::from_str(text).unwrap_or_else(|_| match asker {
        Asker::Antigravity => json!({ "toolCall": { "name": "invoke_subagent" } }),
        _ => json!({ "tool_name": "spawn_agent" }),
    });
    check(asker, &call)
}

/// Claude Code: `url` is the subagents server's MCP address. An http hook, as the shell a
/// command would run in depends on the PC (Git Bash or PowerShell).
pub fn limit_claude(cmd: &mut CliCommand, url: &str) {
    let hook = json!({
        "matcher": "Agent|Task|Workflow",
        "hooks": [{
            "type": "http",
            "url": format!("{}{HOOK_PATH}", url.trim_end_matches("/mcp")),
            "headers": { "Authorization": format!("Bearer ${TOKEN_ENV}") },
            "allowedEnvVars": [TOKEN_ENV],
            "timeout": HOOK_TIMEOUT_SECS,
            // Claude Code 2.1.295 or later: no answer from Central, no agent.
            "onFailure": "block"
        }]
    });
    crate::rules::deliver::edit_settings(cmd, |s| {
        let hooks = s.entry("hooks").or_insert_with(|| json!({}));
        if let Some(hooks) = hooks.as_object_mut()
            && let Some(list) = hooks
                .entry("PreToolUse")
                .or_insert_with(|| json!([]))
                .as_array_mut()
        {
            list.push(hook);
        }
    });
    let denied = CLAUDE_HIDDEN.map(|a| format!("Agent({a})"));
    cmd.args
        .extend(["--disallowedTools".into(), denied.join(",").into()]);
}

/// Codex: the thread `config` entries that make it ask before `spawn_agent`. `cmd` is the run's
/// own command, whose program and prefix list the hook to learn its hash. When that fails its
/// agents are turned off instead: losing `explorer` beats ignoring the owner's settings.
pub fn codex_config(cmd: &CliCommand) -> Vec<(String, Value)> {
    let hook = this_program().and_then(|exe| {
        let command = codex_command(&exe);
        let trust = codex_trust(cmd, &command)?;
        Some(codex_entries(&command, trust))
    });
    hook.unwrap_or_else(|| {
        eprintln!("central-hub: Codex's own agents are off for this reply (no hook)");
        vec![("agents.enabled".to_string(), json!(false))]
    })
}

fn codex_entries(command: &str, (key, hash): Trust) -> Vec<(String, Value)> {
    vec![
        (
            "hooks.PreToolUse".to_string(),
            json!([{ "matcher": CODEX_MATCHER, "hooks": [{
                "type": "command", "command": command, "timeout": HOOK_TIMEOUT_SECS }] }]),
        ),
        (
            "hooks.state".to_string(),
            json!({ key: { "trusted_hash": hash } }),
        ),
    ]
}

/// Codex runs a hook in PowerShell (probe). The pipe makes PowerShell wait for a windowed
/// program, which the release build is.
fn codex_command(exe: &str) -> String {
    format!(
        "& '{}' {HOOK_FLAG} {} | Write-Output",
        exe.replace('\'', "''"),
        Asker::Codex.arg()
    )
}

/// The key and hash under which Codex lists the hook. Codex runs a hook only once its hash is
/// trusted; naming ours trusts nothing else (`--dangerously-bypass-hook-trust` would also run
/// what a project brings). A short `codex app-server`, no model request. Where Codex can only
/// be started through its `codex.cmd`, the quotes don't survive and there is no answer.
fn codex_trust(run: &CliCommand, command: &str) -> Option<Trust> {
    // Tests must not start the real Codex.
    if cfg!(test) {
        return None;
    }
    let mut args: Vec<_> = run
        .args
        .iter()
        .take_while(|a| *a != "app-server")
        .cloned()
        .collect();
    args.extend([
        "-c".into(),
        format!(
            "hooks.PreToolUse=[{{matcher=\"{CODEX_MATCHER}\",hooks=[{{type=\"command\",\
             command={},timeout={HOOK_TIMEOUT_SECS}}}]}}]",
            json!(command)
        )
        .into(),
        "app-server".into(),
    ]);
    let lines = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"clientInfo":{"name":"central-hub","version":"hooks"}}}),
        json!({"jsonrpc":"2.0","method":"initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"hooks/list","params":{"cwds":[run.cwd]}}),
    ];
    let cmd = CliCommand {
        program: run.program.clone(),
        args,
        cwd: run.cwd.clone(),
        stdin: lines.map(|l| format!("{l}\n")).concat().into_bytes(),
        env_remove: Vec::new(),
        env: Vec::new(),
    };
    let found: Arc<OnceLock<Option<Trust>>> = Arc::default();
    let slot = Arc::clone(&found);
    let parse: LineParser = Box::new(move |line: &str| {
        if let Ok(v) = serde_json::from_str::<Value>(line)
            && v["id"] == 2
        {
            let _ = slot.set(listed_hook(&v["result"]));
        }
        Vec::new()
    });
    let limits = Limits {
        idle: TRUST_DEADLINE,
        grace: Duration::from_secs(2),
        raw_lines: false,
        stderr_lines: false,
    };
    let task = process::start_interactive_plain(cmd, parse, limits).ok()?;
    let deadline = Instant::now() + TRUST_DEADLINE;
    while Instant::now() < deadline && found.get().is_none() {
        if let Err(std::sync::mpsc::RecvTimeoutError::Disconnected) =
            task.events.recv_timeout(Duration::from_millis(20))
        {
            break;
        }
    }
    task.cancel();
    found.get().cloned().flatten()
}

/// Our hook in a `hooks/list` answer: the one from the command line.
fn listed_hook(result: &Value) -> Option<Trust> {
    result["data"]
        .as_array()?
        .iter()
        .flat_map(|d| d["hooks"].as_array().into_iter().flatten())
        .find(|h| h["source"] == "sessionFlags")
        .and_then(|h| {
            Some((
                h["key"].as_str()?.to_string(),
                h["currentHash"].as_str()?.to_string(),
            ))
        })
}

/// Antigravity: writes the hook file into `dir` and adds that folder to the run's workspace.
/// It loads hooks from files only, and this one is Central's own. Checked for each run, so a
/// changed file doesn't last, and written whole, as another chat may be reading it. Without it
/// the chat runs as before, with a line in the log.
pub fn limit_antigravity(cmd: &mut CliCommand, dir: &Path) {
    let Some(exe) = this_program() else { return };
    let hooks = json!({ "central-agents": { "PreToolUse": [{
        "matcher": "invoke_subagent|define_subagent|swarm|run_workflow",
        "hooks": [{
            "type": "command",
            // Run by cmd.exe (Antigravity's docs).
            "command": format!("\"{exe}\" {HOOK_FLAG} {}", Asker::Antigravity.arg()),
            "timeout": HOOK_TIMEOUT_SECS
        }]
    }]}});
    let file = dir.join(".agents").join("hooks.json");
    let hooks = hooks.to_string();
    let written = match std::fs::read(&file) {
        Ok(now) if now == hooks.as_bytes() => Ok(()),
        _ => crate::store::io::write_atomic_verified(&file, hooks.as_bytes()),
    };
    match written {
        Ok(()) => cmd.args.extend(["--add-dir".into(), dir.into()]),
        Err(e) => eprintln!("central-hub: Antigravity's own agents aren't limited ({e})"),
    }
}

fn this_program() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(exe.to_str()?.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn claude(input: Value) -> Value {
        check(
            Asker::Claude,
            &json!({ "tool_name": "Agent", "tool_input": input }),
        )
    }
    fn codex(input: Value) -> Value {
        check(
            Asker::Codex,
            &json!({ "tool_name": "spawn_agent", "tool_input": input }),
        )
    }
    fn agy(tool: &str, args: Value) -> Value {
        check(
            Asker::Antigravity,
            &json!({ "toolCall": { "name": tool, "args": args } }),
        )
    }

    #[test]
    fn only_the_search_and_web_helpers_start() {
        for v in [
            claude(json!({ "subagent_type": "Explore" })),
            claude(json!({ "subagent_type": "web-fetch" })),
            codex(json!({ "agent_type": "explorer", "message": "m" })),
            agy("invoke_subagent", json!({ "TypeName": "research" })),
            agy(
                "invoke_subagent",
                json!({ "Subagents": [{ "TypeName": "research" }] }),
            ),
            agy("run_command", json!({})),
        ] {
            assert_eq!(v, json!({}));
        }
        for v in [
            claude(json!({ "subagent_type": "code-reviewer" })),
            claude(json!({ "subagent_type": "my-plugin:Explore" })),
            claude(json!({ "prompt": "no type" })),
            codex(json!({ "agent_type": "worker" })),
            codex(json!({ "message": "no type" })),
        ] {
            let out = &v["hookSpecificOutput"];
            assert_eq!(out["permissionDecision"], "deny", "{v}");
            let reason = out["permissionDecisionReason"].as_str().unwrap();
            assert!(reason.contains("hub_start_subagent"));
        }
        for v in [
            agy("invoke_subagent", json!({ "TypeName": "self" })),
            agy(
                "invoke_subagent",
                json!({ "Subagents": [{ "TypeName": "research" }, { "TypeName": "self" }] }),
            ),
            agy("invoke_subagent", json!({ "Subagents": [] })),
            agy("define_subagent", json!({ "name": "research" })),
            agy("swarm", json!({})),
            agy("run_workflow", json!({})),
        ] {
            assert_eq!(v["decision"], "deny", "{v}");
            assert!(v["reason"].as_str().unwrap().contains("only research"));
        }
    }

    #[test]
    fn a_helper_stays_on_the_chats_model() {
        let got = claude(json!({ "subagent_type": "Explore", "prompt": "p", "model": "opus" }));
        let out = &got["hookSpecificOutput"];
        assert_eq!(
            out["updatedInput"],
            json!({ "subagent_type": "Explore", "prompt": "p" })
        );
        assert!(out.get("permissionDecision").is_none());
        let got = codex(json!({ "agent_type": "explorer", "model": "gpt-6-sol" }));
        let out = &got["hookSpecificOutput"];
        assert_eq!(out["updatedInput"], json!({ "agent_type": "explorer" }));
        assert_eq!(out["permissionDecision"], "allow");
        let got = agy(
            "invoke_subagent",
            json!({ "TypeName": "research", "Prompt": "p", "Model": "pro" }),
        );
        assert_eq!(got["overwrite"], json!({ "Model": "inherit" }));
        let got = agy(
            "invoke_subagent",
            json!({ "Subagents": [{ "TypeName": "research", "Model": "pro" }] }),
        );
        let want = json!({ "Subagents": [{ "TypeName": "research", "Model": "inherit" }] });
        assert_eq!(got["overwrite"], want);
        assert_eq!(got["decision"], "allow");
    }

    /// GPT-6 models: no agent types, so not even one named like the helper.
    #[test]
    fn codexs_newer_agent_tool_starts_nothing() {
        let input = json!({ "task_name": "explorer", "fork_turns": "all", "message": "gAAA" });
        let call = json!({ "tool_name": "collaborationspawn_agent", "tool_input": input });
        let out = &check(Asker::Codex, &call)["hookSpecificOutput"];
        assert_eq!(out["permissionDecision"], "deny");
        let reason = out["permissionDecisionReason"].as_str().unwrap();
        assert!(reason.contains("search the code yourself") && !reason.contains("only explorer"));
    }

    #[test]
    fn a_workflow_is_refused_in_claude_code() {
        let got = check(
            Asker::Claude,
            &json!({ "tool_name": "Workflow", "tool_input": {} }),
        );
        assert_eq!(got["hookSpecificOutput"]["permissionDecision"], "deny");
    }

    #[test]
    fn answers_are_plain_ascii_and_read_back_the_same() {
        let v = json!({ "reason": "Settings › Subagents é 😀 \"q\"" });
        let text = ascii(&v);
        assert!(text.is_ascii());
        assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), v);
    }

    #[test]
    fn a_call_that_cannot_be_read_is_refused() {
        assert_eq!(answer(Asker::Antigravity, "oops")["decision"], "deny");
        let got = answer(Asker::Codex, "");
        assert_eq!(got["hookSpecificOutput"]["permissionDecision"], "deny");
    }

    #[test]
    fn codex_trusts_only_the_hook_from_the_command_line() {
        let list = json!({ "data": [{ "hooks": [
            { "key": "theirs", "source": "project", "currentHash": "sha256:1" },
            { "key": "ours", "source": "sessionFlags", "currentHash": "sha256:2" }] }] });
        assert_eq!(listed_hook(&list), Some(("ours".into(), "sha256:2".into())));
        assert_eq!(listed_hook(&json!({ "data": [] })), None);
        assert_eq!(
            codex_command(r"C:\Users\O'Neil\central-hub.exe"),
            r"& 'C:\Users\O''Neil\central-hub.exe' --agent-hook codex | Write-Output"
        );
    }

    #[test]
    fn codex_is_given_the_hook_and_its_trust() {
        let got = codex_entries("cmd", ("key".into(), "sha256:2".into()));
        assert_eq!(got[0].0, "hooks.PreToolUse");
        assert_eq!(got[0].1[0]["matcher"], CODEX_MATCHER);
        assert_eq!(got[0].1[0]["hooks"][0]["command"], "cmd");
        assert_eq!(got[1].0, "hooks.state");
        assert_eq!(got[1].1["key"]["trusted_hash"], "sha256:2");
    }

    #[test]
    fn antigravity_gets_the_hook_from_centrals_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("agy hooks");
        let mut c = CliCommand {
            program: "agy".into(),
            args: vec!["acp".into()],
            cwd: ".".into(),
            stdin: vec![],
            env_remove: vec![],
            env: vec![],
        };
        limit_antigravity(&mut c, &home);
        assert_eq!(c.args[1], "--add-dir");
        assert_eq!(c.args[2], home.as_os_str());
        let text = std::fs::read_to_string(home.join(".agents/hooks.json")).unwrap();
        let v: Value = serde_json::from_str(&text).unwrap();
        let hook = &v["central-agents"]["PreToolUse"][0];
        assert!(
            hook["matcher"]
                .as_str()
                .unwrap()
                .contains("invoke_subagent")
        );
        let command = hook["hooks"][0]["command"].as_str().unwrap();
        assert!(command.starts_with('"') && command.ends_with("--agent-hook antigravity"));
    }
}
