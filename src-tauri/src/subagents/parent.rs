//! Gives a chat's agent the hub agents tools (T-130), per CLI, with the run's own token, which
//! is how the server knows which chat asks. Called from `chats::runs::cli_start` once the run
//! id is known. Nothing goes into the owner's tool configs: Claude Code gets an extra
//! `--mcp-config`, Codex and Antigravity get the server in the requests the hub already sends
//! (`thread/start`, `session/new`), all found by probe (see the T-130 ticket).

use serde_json::{Value, json};

use super::ToolSets;
use super::own_agents;
use crate::chats::model::Tool;
use crate::chats::moves;
use crate::extensions::suggest;
use crate::providers::ProviderEvent;
use crate::providers::process::{CliCommand, LineParser};

/// The server's name in each CLI's MCP list (Claude Code tools are `mcp__central_agents__*`).
pub const SERVER: &str = "central_agents";
/// The variable holding a run's token, set only in that run's environment. Codex and Claude
/// Code read it themselves; the name has `TOKEN` in it, so Codex keeps it out of the agent's
/// shell commands.
pub const TOKEN_ENV: &str = "CENTRAL_HUB_AGENTS_TOKEN";
/// The tools, named so Antigravity's permission titles (`MCP Tool <name>`) can't be mistaken
/// for another server's.
pub const TOOLS: [&str; 4] = [
    "hub_list_models",
    "hub_start_subagent",
    "hub_wait_subagent",
    "hub_cancel_subagent",
];
/// How long Codex lets one tool call take; above the longest `hub_wait_subagent` wait.
const CODEX_TOOL_TIMEOUT_SECS: u64 = 330;
/// What Claude Code allows one MCP call to take when nothing else set it (ms).
const CLAUDE_TOOL_TIMEOUT_MS: &str = "360000";

/// Arms `cmd` and its parser for a parent run: the token goes into the child's environment,
/// and each CLI learns where the server is. Returns the parser to use (wrapped for Codex and
/// Antigravity, which hear about the server inside their own JSON-RPC requests). Also limits the
/// CLI's own agents (`own_agents`), but only for a chat with a team: a chat that is here just for
/// the extension tools (T-211) keeps its own agents as they are. `claude_config` is in Central's subagents folder.
#[allow(clippy::too_many_arguments)]
pub fn arm(
    tool: Tool,
    cmd: &mut CliCommand,
    parser: LineParser,
    token: String,
    url: String,
    claude_config: &std::path::Path,
    ask_to_start: bool,
    has: ToolSets,
) -> LineParser {
    cmd.env.retain(|(k, _)| k != TOKEN_ENV);
    cmd.env.push((TOKEN_ENV.into(), token.clone()));
    match tool {
        Tool::ClaudeCode => {
            cmd.args.extend([
                "--mcp-config".into(),
                claude_config.as_os_str().to_owned(),
                "--allowedTools".into(),
                allowed_tools(ask_to_start).into(),
            ]);
            if has.team {
                own_agents::limit_claude(cmd, &url);
            }
            // The approval session raises this further for runs that ask the owner.
            if !cmd
                .env
                .iter()
                .any(|(k, _)| k == crate::approvals::session::MCP_TOOL_TIMEOUT_ENV)
            {
                cmd.env.push((
                    crate::approvals::session::MCP_TOOL_TIMEOUT_ENV.into(),
                    CLAUDE_TOOL_TIMEOUT_MS.into(),
                ));
            }
            parser
        }
        Tool::Codex => {
            let own_agents = if has.team {
                own_agents::codex_config(cmd)
            } else {
                Vec::new()
            };
            rewrite_writes(parser, move |v| add_codex_server(v, &url, &own_agents))
        }
        Tool::Antigravity => {
            let dir = claude_config.with_file_name("antigravity");
            if has.team {
                own_agents::limit_antigravity(cmd, &dir);
            }
            let mut inner = rewrite_writes(parser, move |v| {
                add_acp_server(v, &url, &token);
                if has.branch {
                    add_branch_rule(v, moves::instructions(has.own_folder));
                }
            });
            Box::new(move |line: &str| match allow_own_tool(line) {
                Some(answer) => vec![ProviderEvent::Write { line: answer }],
                None => inner(line),
            })
        }
        // Grok also asks over ACP (T-230). Its own agents stay as they are: no switch for them
        // works in agent mode.
        Tool::Grok => {
            let mut inner = rewrite_writes(parser, move |v| {
                add_acp_server(v, &url, &token);
                if has.branch {
                    add_branch_rule(v, moves::instructions(has.own_folder));
                }
            });
            Box::new(move |line: &str| match allow_own_tool(line) {
                Some(answer) => vec![ProviderEvent::Write { line: answer }],
                None => inner(line),
            })
        }
        _ => parser,
    }
}

/// Wraps a parser so every request it writes to the CLI goes through `edit` first.
pub fn rewrite_writes(
    mut parser: LineParser,
    mut edit: impl FnMut(&mut Value) + Send + 'static,
) -> LineParser {
    Box::new(move |line: &str| {
        parser(line)
            .into_iter()
            .map(|ev| match ev {
                ProviderEvent::Write { line } => {
                    let line = match serde_json::from_str::<Value>(&line) {
                        Ok(mut v) => {
                            edit(&mut v);
                            v.to_string()
                        }
                        Err(_) => line,
                    };
                    ProviderEvent::Write { line }
                }
                other => other,
            })
            .collect()
    })
}

/// Codex: the server in the thread's `config` (found by probe: without
/// `default_tools_approval_mode = "approve"` a call fails under `approvalPolicy: "never"`).
fn add_codex_server(v: &mut Value, url: &str, own_agents: &[(String, Value)]) {
    if !matches!(v["method"].as_str(), Some("thread/start" | "thread/resume")) {
        return;
    }
    let Some(params) = v.get_mut("params").and_then(Value::as_object_mut) else {
        return;
    };
    let config = params.entry("config").or_insert_with(|| json!({}));
    if let Some(c) = config.as_object_mut() {
        let p = format!("mcp_servers.{SERVER}");
        c.insert(format!("{p}.url"), json!(url));
        c.insert(format!("{p}.bearer_token_env_var"), json!(TOKEN_ENV));
        c.insert(format!("{p}.default_tools_approval_mode"), json!("approve"));
        c.insert(
            format!("{p}.tool_timeout_sec"),
            json!(CODEX_TOOL_TIMEOUT_SECS),
        );
        c.extend(own_agents.iter().cloned());
    }
}

/// Antigravity and Grok: the server in `session/new` / `session/resume` `mcpServers`.
fn add_acp_server(v: &mut Value, url: &str, token: &str) {
    crate::providers::acp::add_http_server(
        v,
        SERVER,
        url,
        &[("Authorization", &format!("Bearer {token}"))],
    );
}

/// Antigravity doesn't pass a server's own instructions on to its model (found by test: it ran
/// `git switch` in the shared folder, where Claude Code and Codex used the tool), so the branch
/// rule goes at the end of its system prompt.
fn add_branch_rule(v: &mut Value, rule: &str) {
    let Some(append) = crate::providers::acp::instructions_slot(v) else {
        return;
    };
    let before = append.as_str().unwrap_or_default();
    *append = json!(format!("{before} {rule}").trim());
}

/// Antigravity and Grok ask before every MCP call. The hub's own tools are allowed here instead of on a
/// card (the server applies the owner's limits); `approvals::acp` leaves them to this.
pub(crate) fn allow_own_tool(line: &str) -> Option<String> {
    let v: Value = serde_json::from_str(line).ok()?;
    if v["method"].as_str()? != "session/request_permission" {
        return None;
    }
    let title = v["params"]["toolCall"]["title"].as_str()?;
    // Grok names the call itself beside its title; another server's tool can't carry ours.
    let input = &v["params"]["toolCall"]["rawInput"];
    let name = if input["variant"] == "MCPTool" {
        input["tool_name"]
            .as_str()?
            .strip_prefix(SERVER)?
            .strip_prefix("__")?
    } else if v["params"]["toolCall"]["_meta"]["x.ai/tool"].is_object() {
        // Any other Grok step: its title is free text and proves nothing.
        return None;
    } else {
        title.strip_prefix("MCP Tool ")?.trim()
    };
    if !TOOLS.contains(&name) && !suggest::TOOLS.contains(&name) && !moves::TOOLS.contains(&name) {
        return None;
    }
    let options = v["params"]["options"].as_array()?;
    let pick = options
        .iter()
        .find(|o| o["kind"] == "allow_once")
        .or_else(|| {
            options
                .iter()
                .find(|o| o["kind"].as_str().is_some_and(|k| k.starts_with("allow")))
        })?;
    Some(
        json!({
            "jsonrpc": "2.0",
            "id": v["id"].clone(),
            "result": { "outcome": { "outcome": "selected", "optionId": pick["optionId"].clone() } }
        })
        .to_string(),
    )
}

/// Claude Code's pre-allowed hub tools: all of them, or (in "Ask every time") all but
/// `hub_start_subagent` and `hub_use_branch`, which then go through Claude Code's permission
/// prompt to the owner.
fn allowed_tools(ask_to_start: bool) -> String {
    if ask_to_start {
        TOOLS
            .iter()
            .chain(&suggest::TOOLS)
            .chain(&moves::TOOLS)
            .filter(|t| !matches!(**t, "hub_start_subagent" | moves::USE_BRANCH))
            .map(|t| format!("mcp__{SERVER}__{t}"))
            .collect::<Vec<_>>()
            .join(",")
    } else {
        format!("mcp__{SERVER}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn writer(lines: Vec<&'static str>) -> LineParser {
        let mut lines = lines.into_iter();
        Box::new(move |_l: &str| {
            lines
                .next()
                .map(|l| {
                    vec![ProviderEvent::Write {
                        line: l.to_string(),
                    }]
                })
                .unwrap_or_default()
        })
    }

    fn written(evs: Vec<ProviderEvent>) -> Value {
        match evs.into_iter().next() {
            Some(ProviderEvent::Write { line }) => serde_json::from_str(&line).unwrap(),
            other => panic!("expected a write, got {other:?}"),
        }
    }

    const TEAM: ToolSets = ToolSets {
        team: true,
        extensions: false,
        branch: false,
        own_folder: false,
    };

    fn cmd() -> CliCommand {
        CliCommand {
            program: "x".into(),
            args: vec![],
            cwd: ".".into(),
            stdin: vec![],
            env_remove: vec![],
            env: vec![],
        }
    }

    #[test]
    fn codex_gets_the_server_in_the_thread_config_and_the_token_only_in_its_env() {
        let mut c = cmd();
        let mut p = arm(
            Tool::Codex,
            &mut c,
            writer(vec![
                r#"{"jsonrpc":"2.0","id":2,"method":"thread/start","params":{"cwd":"x","config":{"a":1}}}"#,
            ]),
            "tok".into(),
            "http://127.0.0.1:9/mcp".into(),
            std::path::Path::new("cfg.json"),
            false,
            TEAM,
        );
        let v = written(p("{}"));
        let cfg = &v["params"]["config"];
        assert_eq!(cfg["a"], 1);
        // No hook in tests: its own agents are off instead.
        assert_eq!(cfg["agents.enabled"], false);
        assert_eq!(
            cfg["mcp_servers.central_agents.url"],
            "http://127.0.0.1:9/mcp"
        );
        assert_eq!(
            cfg["mcp_servers.central_agents.bearer_token_env_var"],
            TOKEN_ENV
        );
        assert_eq!(
            cfg["mcp_servers.central_agents.default_tools_approval_mode"],
            "approve"
        );
        assert!(!v.to_string().contains("tok\""));
        assert!(c.env.contains(&(TOKEN_ENV.into(), "tok".into())));
    }

    #[test]
    fn antigravity_gets_the_server_on_new_and_resume_and_other_requests_are_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = cmd();
        let mut p = arm(
            Tool::Antigravity,
            &mut c,
            writer(vec![
                r#"{"jsonrpc":"2.0","id":2,"method":"session/resume","params":{"sessionId":"s","mcpServers":[]}}"#,
                r#"{"jsonrpc":"2.0","id":3,"method":"session/prompt","params":{"sessionId":"s"}}"#,
            ]),
            "tok".into(),
            "http://u".into(),
            &dir.path().join("cfg.json"),
            false,
            TEAM,
        );
        let v = written(p("{}"));
        assert_eq!(v["params"]["mcpServers"][0]["name"], SERVER);
        assert_eq!(
            v["params"]["mcpServers"][0]["headers"][0]["value"],
            "Bearer tok"
        );
        let v = written(p("{}"));
        assert!(v["params"].get("mcpServers").is_none());
    }

    #[test]
    fn antigravity_hears_the_branch_rule_in_its_system_prompt_only_in_a_shared_folder() {
        let dir = tempfile::tempdir().unwrap();
        let prompt = |branch: bool| {
            let mut c = cmd();
            let mut p = arm(
                Tool::Antigravity,
                &mut c,
                writer(vec![
                    r#"{"jsonrpc":"2.0","id":2,"method":"session/new","params":{"_meta":{"antigravity":{"systemPrompt":{"append":"Charts."}}}}}"#,
                ]),
                "tok".into(),
                "http://u".into(),
                &dir.path().join("cfg.json"),
                false,
                ToolSets {
                    branch,
                    ..ToolSets::default()
                },
            );
            written(p("{}"))["params"]["_meta"]["antigravity"]["systemPrompt"]["append"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(prompt(false), "Charts.");
        let with = prompt(true);
        assert!(with.starts_with("Charts. ") && with.contains("hub_use_branch"));
    }

    #[test]
    fn antigravity_permission_is_given_for_the_hub_tools_only() {
        let ask = |title: &str| {
            json!({"jsonrpc":"2.0","id":7,"method":"session/request_permission","params":{
                "toolCall":{"title":title},
                "options":[{"optionId":"no","kind":"reject_once"},{"optionId":"yes","kind":"allow_once"}]}})
            .to_string()
        };
        let answer: Value =
            serde_json::from_str(&allow_own_tool(&ask("MCP Tool hub_start_subagent")).unwrap())
                .unwrap();
        assert_eq!(answer["id"], 7);
        assert_eq!(answer["result"]["outcome"]["optionId"], "yes");
        assert!(allow_own_tool(&ask("MCP Tool hub_find_extensions")).is_some());
        assert!(allow_own_tool(&ask("MCP Tool ping")).is_none());
        assert!(allow_own_tool(&ask("Run command hub_start_subagent")).is_none());
        assert!(allow_own_tool("not json").is_none());
    }

    #[test]
    fn in_ask_mode_starting_a_subagent_is_left_to_claude_codes_prompt() {
        let t = allowed_tools(true);
        assert!(t.contains("mcp__central_agents__hub_wait_subagent"));
        assert!(!t.contains("hub_start_subagent"));
        assert!(!t.contains("hub_use_branch"));
        assert_eq!(allowed_tools(false), "mcp__central_agents");
    }

    /// Without a team only the server is added: the CLI's own agents stay as they are (T-211).
    #[test]
    fn a_chat_without_a_team_keeps_its_own_agents() {
        let mut c = cmd();
        let _ = arm(
            Tool::ClaudeCode,
            &mut c,
            writer(vec![]),
            "tok".into(),
            "http://127.0.0.1:9/mcp".into(),
            std::path::Path::new("cfg.json"),
            false,
            ToolSets::default(),
        );
        assert!(c.args.iter().any(|a| a == "--mcp-config"));
        assert!(
            !c.args
                .iter()
                .any(|a| a == "--disallowedTools" || a == "--settings")
        );
    }

    #[test]
    fn claude_code_gets_its_config_file_a_tool_timeout_and_the_agent_hook() {
        let mut c = cmd();
        let _ = arm(
            Tool::ClaudeCode,
            &mut c,
            writer(vec![]),
            "tok".into(),
            "http://127.0.0.1:9/mcp".into(),
            std::path::Path::new("cfg.json"),
            false,
            TEAM,
        );
        let args: Vec<String> = c.args.iter().map(|a| a.to_string_lossy().into()).collect();
        assert_eq!(
            args[..4],
            [
                "--mcp-config",
                "cfg.json",
                "--allowedTools",
                "mcp__central_agents"
            ]
        );
        assert!(
            c.env
                .iter()
                .any(|(k, _)| k == crate::approvals::session::MCP_TOOL_TIMEOUT_ENV)
        );
        // The hook on its own agents, in the settings the run already has; no token in the args.
        let i = args.iter().position(|a| a == "--settings").unwrap();
        let s: Value = serde_json::from_str(&args[i + 1]).unwrap();
        let hook = &s["hooks"]["PreToolUse"][0];
        assert_eq!(hook["matcher"], "Agent|Task|Workflow");
        assert_eq!(hook["hooks"][0]["url"], "http://127.0.0.1:9/hooks/agent");
        assert_eq!(hook["hooks"][0]["onFailure"], "block");
        assert_eq!(hook["hooks"][0]["allowedEnvVars"][0], TOKEN_ENV);
        assert!(!args.iter().any(|a| a.contains("tok\"")));
        let i = args.iter().position(|a| a == "--disallowedTools").unwrap();
        assert!(args[i + 1].starts_with("Agent(general-purpose),"));
        assert!(!args[i + 1].contains("Explore") && !args[i + 1].contains("web-fetch"));
    }
}
