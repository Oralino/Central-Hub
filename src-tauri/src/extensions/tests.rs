//! Tests for the scanners and the writer against a fixture home folder
//! (`src-tauri/tests/fixtures/home`, all values fake), copied to a temp dir per test.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::ExtensionsState;
use super::model::{ArgInput, Change, DiffKind, Kind, McpSpec, SecretInput, Tool, Transport};
use super::roots::{PARKED_KEY, Roots};
use super::writer;

const SECRETS: &[&str] = &[
    "fake-secret-url",
    "fake-secret-old",
    "fake-secret-header",
    "fake-secret-env",
    "fake-secret-arg",
    "fake-secret-new",
];

struct Env {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    state: ExtensionsState,
}

/// Copies the fixture home into a temp dir, filling in `{HOME}` placeholders.
fn env() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("home");
    copy_dir(&src, &home);
    let state = ExtensionsState::new(Roots::new(home.clone()), tmp.path().join("data"));
    Env {
        _tmp: tmp,
        home,
        state,
    }
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), &to).unwrap();
        }
    }
    let ip = dst
        .join(".claude")
        .join("plugins")
        .join("installed_plugins.json");
    if ip.is_file() {
        let home = dst.ancestors().find(|p| p.ends_with("home")).unwrap_or(dst);
        let text = std::fs::read_to_string(&ip).unwrap();
        let fixed = text.replace("{HOME}", &home.display().to_string().replace('\\', "/"));
        std::fs::write(&ip, fixed).unwrap();
    }
}

fn read(p: &Path) -> Vec<u8> {
    std::fs::read(p).unwrap()
}

fn json_of(p: &Path) -> Value {
    serde_json::from_slice(&read(p)).unwrap()
}

fn assert_no_secrets(text: &str) {
    for s in SECRETS {
        assert!(!text.contains(s), "secret {s} leaked");
    }
}

fn spec(name: &str, cmd: &str, args: Vec<ArgInput>, env: Vec<SecretInput>) -> McpSpec {
    McpSpec {
        name: name.into(),
        transport: Transport::Stdio,
        sse: false,
        command: Some(cmd.into()),
        args,
        url: None,
        url_keep: false,
        env,
        headers: vec![],
    }
}

// ---------- scanning ----------

#[test]
fn scan_finds_every_kind_from_every_tool() {
    let e = env();
    let inv = e.state.list();
    let find = |id: &str| {
        inv.extensions
            .iter()
            .find(|x| x.id == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    };

    let cc = find("claudeCode:mcp:3daistudio");
    assert!(cc.enabled && cc.can_toggle && cc.can_edit && cc.shareable);
    assert_eq!(cc.provides, vec!["URL: mcp.example.com"]);
    assert!(
        !find("claudeCode:mcp:old-tool").enabled,
        "parked server shows as off"
    );
    assert!(find("claudeCode:mcp@C:/Work/app:vercel").read_only);

    let plugin = find("claudeCode:plugin:team-progress@agent-progress-mod");
    assert!(plugin.enabled);
    assert_eq!(
        plugin.description.as_deref(),
        Some("Progress band for the lead.")
    );
    assert_eq!(
        find("claudeCode:skill:team-progress/progress")
            .parent
            .as_deref(),
        Some("team-progress")
    );

    let skill = find("claudeCode:skill:developing-with-streamlit");
    assert_eq!(
        skill.description.as_deref(),
        Some("Use for ALL Streamlit tasks: apps and \"themes\".")
    );
    assert!(
        !skill.read_only && skill.can_toggle && skill.enabled,
        "skills have an off switch (T-008)"
    );
    assert!(!inv.extensions.iter().any(|x| x.name == "no-skill-md"));
    assert_eq!(find("claudeAi:skill:built-in-browser").tool, Tool::ClaudeAi);
    assert_eq!(
        find("claudeCode:agent:engineer").provides,
        vec!["Model: sonnet"]
    );
    assert_eq!(
        find("claudeCode:agent:code-reviewer")
            .description
            .as_deref(),
        Some("Read-only reviewer for any project.")
    );

    let gmail = find("claudeAi:connector:Gmail");
    assert!(gmail.read_only && gmail.kind == Kind::Connector);

    assert!(find("antigravity:mcp:gateway").enabled);
    assert!(!find("antigravity:mcp:ollama").enabled);
    assert_eq!(
        find("antigravity:mcp:render").provides,
        vec!["URL: mcp.render.example", "1 header"]
    );
    let mumo = find("antigravity:plugin:mumo");
    assert!(!mumo.enabled && mumo.provides.contains(&"MCP server: mumo".to_string()));
    assert!(find("antigravity:plugin:migrated-settings").enabled);
    assert!(
        !find("antigravity:mcp:mumo/mumo").enabled,
        "plugin child follows the plugin"
    );
    assert!(find("antigravity:agent:migrated-settings/engineer").read_only);
    assert!(find("antigravity:skill:gateway-swarm").can_toggle);
    assert!(
        find("claudeAi:skill:built-in-browser").read_only,
        "synced skills stay read-only"
    );

    let codex = inv.tools.iter().find(|t| t.tool == Tool::Codex).unwrap();
    assert!(!codex.installed);
    assert!(inv.warnings.is_empty(), "{:?}", inv.warnings);
    assert_no_secrets(&serde_json::to_string(&inv).unwrap());
}

#[test]
fn broken_config_becomes_a_warning() {
    let e = env();
    std::fs::write(e.home.join(".gemini/config/mcp_config.json"), "{ not json").unwrap();
    let inv = e.state.list();
    assert!(inv.warnings.iter().any(|w| w.contains("mcp_config.json")));
    assert!(
        inv.extensions
            .iter()
            .any(|x| x.id == "claudeCode:mcp:3daistudio")
    );
}

#[test]
fn codex_servers_can_be_turned_off_but_not_edited() {
    let e = env();
    std::fs::create_dir_all(e.home.join(".codex")).unwrap();
    std::fs::write(
        e.home.join(".codex/config.toml"),
        "[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs\"]\n[mcp_servers.docs.env]\nTOKEN = \"fake-secret-env\"\n",
    )
    .unwrap();
    let inv = e.state.list();
    let docs = inv
        .extensions
        .iter()
        .find(|x| x.id == "codex:mcp:docs")
        .unwrap();
    assert!(docs.can_toggle && docs.can_remove && !docs.can_edit);
    assert_eq!(
        docs.provides,
        vec!["Command: npx", "2 arguments", "1 environment variable"]
    );
    assert!(
        inv.tools
            .iter()
            .any(|t| t.tool == Tool::Codex && t.installed)
    );
    let off = e
        .state
        .plan(&Change::SetEnabled {
            id: "codex:mcp:docs".into(),
            enabled: false,
        })
        .unwrap();
    // One changed line, and none of the env values around it.
    assert_no_secrets(&format!("{off:?}"));
    e.state.apply(&off.plan_id).unwrap();
    let docs = |e: &Env| {
        let rows = e.state.list().extensions;
        rows.into_iter().find(|x| x.id == "codex:mcp:docs").unwrap()
    };
    assert!(!docs(&e).enabled);
    assert!(writer::mcp_form(&e.state.roots, "codex:mcp:docs").is_err());
}

/// Adding to Codex keeps its file, and Undo gives back the exact bytes (T-211).
#[test]
fn a_server_is_added_to_codex_and_undone() {
    let e = env();
    let path = e.home.join(".codex/config.toml");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let before = "# my notes\nmodel = \"gpt\"\n";
    std::fs::write(&path, before).unwrap();
    let change = Change::AddMcp {
        tool: Tool::Codex,
        spec: spec(
            "pg",
            "npx",
            vec![ArgInput::Set("-y".into())],
            vec![SecretInput {
                key: "DB_URL".into(),
                value: Some("fake-secret-new".into()),
            }],
        ),
    };
    let plan = e.state.plan(&change).unwrap();
    assert_no_secrets(&format!("{plan:?}"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let applied = e.state.apply(&plan.plan_id).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with(before) && text.contains("fake-secret-new"));
    assert!(text.contains("startup_timeout_sec = 120\n"));
    let row = e
        .state
        .list()
        .extensions
        .into_iter()
        .find(|x| x.id == "codex:mcp:pg");
    assert!(row.unwrap().can_remove);
    assert!(e.state.plan(&change).unwrap_err().contains("already"));
    let undo = e
        .state
        .plan(&Change::Undo {
            change_id: applied.change_id,
        })
        .unwrap();
    assert!(undo.diff.iter().any(|l| l.kind == DiffKind::Del));
    assert_no_secrets(&format!("{undo:?}"));
    e.state.apply(&undo.plan_id).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
}

/// Each tool's own field names for an online server, and SSE only where it works (T-211).
#[test]
fn an_online_server_is_written_the_way_each_tool_reads_it() {
    let e = env();
    std::fs::create_dir_all(e.home.join(".codex")).unwrap();
    let online = |sse| McpSpec {
        transport: Transport::Http,
        sse,
        command: None,
        url: Some("https://mcp.example.dev/mcp".into()),
        ..spec("remote-x", "", vec![], vec![])
    };
    let add = |tool, sse| {
        let plan = e.state.plan(&Change::AddMcp {
            tool,
            spec: online(sse),
        })?;
        e.state.apply(&plan.plan_id)
    };
    assert!(add(Tool::Codex, true).is_err() && add(Tool::Antigravity, true).is_err());
    add(Tool::Antigravity, false).unwrap();
    let agy = json_of(&e.home.join(".gemini/config/mcp_config.json"));
    assert_eq!(
        agy["mcpServers"]["remote-x"]["serverUrl"],
        "https://mcp.example.dev/mcp"
    );
    add(Tool::ClaudeCode, true).unwrap();
    let claude = json_of(&e.home.join(".claude.json"));
    assert_eq!(claude["mcpServers"]["remote-x"]["type"], "sse");
    add(Tool::Codex, false).unwrap();
}

/// Helper: marks Grok as installed in the temp fixture home by creating `.grok/bin/grok.exe`.
fn install_grok(home: &Path) {
    let exe = home.join(".grok/bin/grok.exe");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(exe, b"").unwrap();
}

/// Grok list, add, turn off/on, remove, backup, comments, secret masking and Claude name clash (T-230).
#[test]
fn grok_mcp_servers_list_add_toggle_remove_and_keep_comments_and_backups() {
    let e = env();
    // Before grok.exe exists, Grok is reported as not installed.
    let inv = e.state.list();
    let grok_status = inv.tools.iter().find(|t| t.tool == Tool::Grok).unwrap();
    assert!(!grok_status.installed);

    install_grok(&e.home);
    let path = e.home.join(".grok/config.toml");
    let before = "# my grok config\n[models]\ndefault = \"grok-4.5\"\n\n# keep this note\n[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs\"]\n\n[mcp_servers.docs.env]\nTOKEN = \"fake-secret-env\"\n";
    std::fs::write(&path, before).unwrap();

    // List finds Grok's MCP server, notes Claude Code servers loaded by Grok, and hides secrets.
    let inv = e.state.list();
    assert!(
        inv.tools
            .iter()
            .any(|t| t.tool == Tool::Grok && t.installed)
    );
    let docs = inv
        .extensions
        .iter()
        .find(|x| x.id == "grok:mcp:docs")
        .unwrap();
    assert!(docs.enabled && docs.can_toggle && docs.can_remove && !docs.can_edit && docs.shareable);
    assert_eq!(
        docs.provides,
        vec!["Command: npx", "2 arguments", "1 environment variable"]
    );
    let cc_active = inv
        .extensions
        .iter()
        .find(|x| x.id == "claudeCode:mcp:3daistudio")
        .unwrap();
    assert!(
        cc_active
            .provides
            .iter()
            .any(|p| p == super::scan::GROK_FROM_CLAUDE),
        "{:?}",
        cc_active.provides
    );
    let cc_parked = inv
        .extensions
        .iter()
        .find(|x| x.id == "claudeCode:mcp:old-tool")
        .unwrap();
    assert!(
        !cc_parked
            .provides
            .iter()
            .any(|p| p == super::scan::GROK_FROM_CLAUDE)
    );
    assert_no_secrets(&serde_json::to_string(&inv).unwrap());
    assert!(writer::mcp_form(&e.state.roots, "grok:mcp:docs").is_err());

    // Name clash with an active server loaded from ~/.claude.json is refused; parked one is allowed.
    let clash = Change::AddMcp {
        tool: Tool::Grok,
        spec: spec(
            "3daistudio",
            "npx",
            vec![ArgInput::Set("-y".into())],
            vec![],
        ),
    };
    let err = e.state.plan(&clash).unwrap_err();
    assert!(
        err.contains("Claude Code") && err.contains("3daistudio"),
        "{err}"
    );

    // Add an HTTP server: uses `headers` (not `http_headers`), preserves comments, makes a backup, masks secrets.
    let add_http = Change::AddMcp {
        tool: Tool::Grok,
        spec: McpSpec {
            name: "remote-api".into(),
            transport: Transport::Http,
            sse: false,
            command: None,
            args: vec![],
            url: Some("https://mcp.example.dev/mcp?token=fake-secret-url".into()),
            url_keep: false,
            env: vec![],
            headers: vec![SecretInput {
                key: "Authorization".into(),
                value: Some("Bearer fake-secret-header".into()),
            }],
        },
    };
    let plan = e.state.plan(&add_http).unwrap();
    assert_no_secrets(&format!("{plan:?}"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    let added = e.state.apply(&plan.plan_id).unwrap();
    assert_eq!(added.backups.len(), 1);
    let after_add = std::fs::read_to_string(&path).unwrap();
    assert!(after_add.starts_with(before));
    assert!(after_add.contains("[mcp_servers.remote-api.headers]"));
    assert!(!after_add.contains("http_headers"));
    assert!(after_add.contains("Bearer fake-secret-header"));

    // Turn off and turn back on: comments and unrelated settings survive, no secrets in diff.
    let off = e
        .state
        .plan(&Change::SetEnabled {
            id: "grok:mcp:docs".into(),
            enabled: false,
        })
        .unwrap();
    assert_no_secrets(&format!("{off:?}"));
    e.state.apply(&off.plan_id).unwrap();
    assert!(
        !e.state
            .list()
            .extensions
            .into_iter()
            .find(|x| x.id == "grok:mcp:docs")
            .unwrap()
            .enabled
    );
    let on = e
        .state
        .plan(&Change::SetEnabled {
            id: "grok:mcp:docs".into(),
            enabled: true,
        })
        .unwrap();
    e.state.apply(&on.plan_id).unwrap();
    assert!(
        e.state
            .list()
            .extensions
            .into_iter()
            .find(|x| x.id == "grok:mcp:docs")
            .unwrap()
            .enabled
    );

    // Remove drops the server and its subtable, keeps comments & other servers, makes a backup, and can Undo.
    let before_rm = std::fs::read_to_string(&path).unwrap();
    let rm = e
        .state
        .plan(&Change::RemoveMcp {
            id: "grok:mcp:remote-api".into(),
        })
        .unwrap();
    assert_no_secrets(&format!("{rm:?}"));
    let removed = e.state.apply(&rm.plan_id).unwrap();
    assert_eq!(removed.backups.len(), 1);
    let after_rm = std::fs::read_to_string(&path).unwrap();
    assert!(after_rm.contains("# my grok config") && after_rm.contains("# keep this note"));
    assert!(after_rm.contains("default = \"grok-4.5\"") && after_rm.contains("[mcp_servers.docs]"));
    assert!(!after_rm.contains("remote-api") && !after_rm.contains("fake-secret-header"));
    let backups: Vec<_> = std::fs::read_dir(e.state.backups_dir().join("grok"))
        .unwrap()
        .collect();
    assert!(backups.len() >= 3);

    // Undo restores the exact bytes before removal.
    let undo = e
        .state
        .plan(&Change::Undo {
            change_id: removed.change_id,
        })
        .unwrap();
    assert_no_secrets(&format!("{undo:?}"));
    e.state.apply(&undo.plan_id).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), before_rm);

    // Grok plugins are unsupported with a clear /plugins message.
    assert!(
        e.state
            .plan(&Change::InstallPlugin {
                tool: Tool::Grok,
                target: "deploy-tools".into(),
            })
            .unwrap_err()
            .contains("/plugins")
    );
}

/// Grok skills list read-only from Grok/.agents/.cursor/paths/bundled and skip ~/.claude/ (T-230).
#[test]
fn grok_skills_are_read_only_and_exclude_claude_folders() {
    let e = env();
    install_grok(&e.home);
    let put = |rel: &str, body: &str| {
        let p = e.home.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    };
    put(
        ".grok/config.toml",
        "[compat.claude]\nmcps = false\n\n[skills]\npaths = [\"~/team-skills\"]\nignore = [\"~/team-skills/wip\"]\ndisabled = [\"agent-helper\"]\n",
    );
    put(
        ".grok/skills/nested/deploy/SKILL.md",
        "---\nname: deploy\ndescription: Deploy the app.\n---\n",
    );
    put(
        ".grok/commands/quick.md",
        "---\ndescription: Quick slash command.\n---\n",
    );
    put(
        ".agents/skills/agent-helper/SKILL.md",
        "---\nname: agent-helper\ndescription: Shared agents skill.\n---\n",
    );
    put(
        ".cursor/skills/cursor-one/SKILL.md",
        "---\nname: cursor-one\ndescription: From Cursor.\n---\n",
    );
    put(
        ".cursor/skills/shell/SKILL.md",
        "---\nname: shell\ndescription: Cursor default.\n---\n",
    );
    put(
        "team-skills/extra/SKILL.md",
        "---\nname: extra\ndescription: Team skill.\n---\n",
    );
    put(
        "team-skills/wip/SKILL.md",
        "---\nname: wip\ndescription: Ignored.\n---\n",
    );
    put(
        ".grok/bundled/skills/bundled-one/SKILL.md",
        "---\nname: bundled-one\ndescription: Bundled.\n---\n",
    );

    let inv = e.state.list();
    let grok_skills: Vec<_> = inv
        .extensions
        .iter()
        .filter(|x| x.tool == Tool::Grok && x.kind == Kind::Skill)
        .collect();
    let names: Vec<&str> = grok_skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "agent-helper",
            "bundled-one",
            "cursor-one",
            "deploy",
            "extra",
            "quick"
        ]
    );
    // Claude's own skill (`developing-with-streamlit`) is not duplicated under Grok.
    assert!(!names.contains(&"developing-with-streamlit"));
    // Cursor's default `shell` skill and ignored `wip` skill are excluded.
    assert!(!names.contains(&"shell") && !names.contains(&"wip"));
    for s in &grok_skills {
        assert!(s.read_only && !s.can_toggle && !s.can_remove);
    }
    let disabled = grok_skills
        .iter()
        .find(|s| s.name == "agent-helper")
        .unwrap();
    assert!(!disabled.enabled);

    // With `[compat.claude] mcps = false`, Claude Code servers aren't tagged as loaded by Grok
    // and adding the same name to Grok is allowed.
    let cc = inv
        .extensions
        .iter()
        .find(|x| x.id == "claudeCode:mcp:3daistudio")
        .unwrap();
    assert!(
        !cc.provides
            .iter()
            .any(|p| p == super::scan::GROK_FROM_CLAUDE)
    );
    assert!(
        e.state
            .plan(&Change::AddMcp {
                tool: Tool::Grok,
                spec: spec("3daistudio", "npx", vec![], vec![]),
            })
            .is_ok()
    );
}

/// Grok servers can be shared with other tools' workers, and Claude servers aren't shared to Grok (T-230).
#[test]
fn grok_sharing_works_without_duplicating_claude_servers() {
    let e = env();
    install_grok(&e.home);
    std::fs::write(
        e.home.join(".grok/config.toml"),
        "[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs\"]\n[mcp_servers.docs.env]\nTOKEN = \"fake-secret-env\"\n",
    )
    .unwrap();
    e.state
        .set_shared("grok:mcp:docs", &[Tool::ClaudeCode, Tool::Grok])
        .unwrap();
    let cfg = e.state.worker_mcp_config(Tool::ClaudeCode);
    assert_eq!(cfg["mcpServers"]["docs"]["env"]["TOKEN"], "fake-secret-env");

    // Antigravity server shared to Grok works.
    e.state
        .set_shared("antigravity:mcp:gateway", &[Tool::Grok])
        .unwrap();
    let grok_cfg = e.state.worker_mcp_config(Tool::Grok);
    assert!(grok_cfg["mcpServers"]["gateway"].is_object());

    // Claude Code server is not stored as shared to Grok (Grok loads ~/.claude.json itself).
    e.state
        .set_shared("claudeCode:mcp:3daistudio", &[Tool::Grok, Tool::Codex])
        .unwrap();
    let cc = e
        .state
        .list()
        .extensions
        .into_iter()
        .find(|x| x.id == "claudeCode:mcp:3daistudio")
        .unwrap();
    assert_eq!(cc.shared_with, vec![Tool::Codex]);
}

// ---------- the edit form ----------

#[test]
fn mcp_form_masks_values() {
    let e = env();
    let f = writer::mcp_form(&e.state.roots, "antigravity:mcp:gateway").unwrap();
    assert_eq!(f.args.len(), 3);
    assert!(f.args[2].masked);
    let o = writer::mcp_form(&e.state.roots, "antigravity:mcp:ollama").unwrap();
    assert_eq!(
        o.env.iter().map(|s| s.key.as_str()).collect::<Vec<_>>(),
        vec!["OLLAMA_HOST", "API_KEY"]
    );
    let c = writer::mcp_form(&e.state.roots, "claudeCode:mcp:3daistudio").unwrap();
    assert!(c.url_masked);
    assert_no_secrets(&format!("{f:?}{o:?}{c:?}"));
}

// ---------- plan and apply ----------

#[test]
fn plan_writes_nothing_and_masks_the_diff() {
    let e = env();
    let path = e.home.join(".gemini/config/mcp_config.json");
    let before = read(&path);
    let plan = e
        .state
        .plan(&Change::SetEnabled {
            id: "antigravity:mcp:ollama".into(),
            enabled: true,
        })
        .unwrap();
    assert_eq!(read(&path), before);
    assert!(
        plan.diff
            .iter()
            .any(|l| l.kind == DiffKind::Del && l.text.contains("\"disabled\": true"))
    );
    assert_eq!(plan.files, vec!["~\\.gemini\\config\\mcp_config.json"]);
    assert_eq!(plan.backups.len(), 1);
    assert_no_secrets(&serde_json::to_string(&plan).unwrap());
}

#[test]
fn toggle_antigravity_mcp_backs_up_keeps_style_and_undoes() {
    let e = env();
    let path = e.home.join(".gemini/config/mcp_config.json");
    let original = read(&path);
    let plan = e
        .state
        .plan(&Change::SetEnabled {
            id: "antigravity:mcp:gateway".into(),
            enabled: false,
        })
        .unwrap();
    let applied = e.state.apply(&plan.plan_id).unwrap();
    assert!(applied.undoable && applied.message.ends_with('.'));

    let after = String::from_utf8(read(&path)).unwrap();
    assert!(
        after.contains("            \"disabled\": true"),
        "4-space style kept:\n{after}"
    );
    let v = json_of(&path);
    assert_eq!(v["mcpServers"]["gateway"]["disabled"], json!(true));
    assert_eq!(
        v["mcpServers"]["render"],
        json!({"url":"https://mcp.render.example/mcp","headers":{"Authorization":"Bearer fake-secret-header"}})
    );
    let keys: Vec<&String> = v["mcpServers"].as_object().unwrap().keys().collect();
    assert_eq!(keys, vec!["render", "ollama", "gateway"], "order kept");

    let backups: Vec<PathBuf> = std::fs::read_dir(e.state.backups_dir().join("antigravity"))
        .unwrap()
        .map(|d| d.unwrap().path())
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(read(&backups[0]), original);

    let undo = e
        .state
        .plan(&Change::Undo {
            change_id: applied.change_id,
        })
        .unwrap();
    e.state.apply(&undo.plan_id).unwrap();
    assert_eq!(read(&path), original, "undo restores the exact bytes");
}

#[test]
fn claude_mcp_off_parks_and_on_restores() {
    let e = env();
    let path = e.home.join(".claude.json");
    let original = read(&path);
    let off = e
        .state
        .plan(&Change::SetEnabled {
            id: "claudeCode:mcp:3daistudio".into(),
            enabled: false,
        })
        .unwrap();
    assert!(off.notes.iter().any(|n| n.contains(PARKED_KEY)));
    e.state.apply(&off.plan_id).unwrap();
    let v = json_of(&path);
    assert!(v["mcpServers"].as_object().unwrap().is_empty());
    assert!(v[PARKED_KEY]["3daistudio"].is_object());
    assert_eq!(v["lastRatio"], json!(0.25));
    assert_eq!(v["oauthAccount"]["emailAddress"], "owner@example.com");
    assert!(!read(&path).ends_with(b"\n"), "no final newline added");

    let on = e
        .state
        .plan(&Change::SetEnabled {
            id: "claudeCode:mcp:3daistudio".into(),
            enabled: true,
        })
        .unwrap();
    e.state.apply(&on.plan_id).unwrap();
    assert_eq!(
        read(&path),
        original,
        "untouched members kept byte for byte"
    );
    assert!(
        e.state
            .plan(&Change::SetEnabled {
                id: "claudeCode:mcp:3daistudio".into(),
                enabled: true
            })
            .is_err()
    );
}

#[test]
fn apply_refuses_when_file_changed_after_preview() {
    let e = env();
    let path = e.home.join(".gemini/config/mcp_config.json");
    let plan = e
        .state
        .plan(&Change::RemoveMcp {
            id: "antigravity:mcp:render".into(),
        })
        .unwrap();
    let mut changed = read(&path);
    changed.extend_from_slice(b" ");
    std::fs::write(&path, &changed).unwrap();
    let err = e.state.apply(&plan.plan_id).unwrap_err();
    assert!(err.contains("changed since the preview"));
    assert_eq!(read(&path), changed, "file untouched");
    assert!(!e.state.backups_dir().exists(), "no backup either");
    assert!(e.state.apply(&plan.plan_id).is_err(), "a plan is used once");
}

#[test]
fn add_edit_and_remove_claude_mcp() {
    let e = env();
    let path = e.home.join(".claude.json");
    let add = spec(
        "github",
        "npx",
        vec![
            ArgInput::Set("-y".into()),
            ArgInput::Set("server-github".into()),
        ],
        vec![SecretInput {
            key: "GITHUB_TOKEN".into(),
            value: Some("fake-secret-new".into()),
        }],
    );
    let plan = e
        .state
        .plan(&Change::AddMcp {
            tool: Tool::ClaudeCode,
            spec: add.clone(),
        })
        .unwrap();
    assert_no_secrets(&serde_json::to_string(&plan).unwrap());
    e.state.apply(&plan.plan_id).unwrap();
    let v = json_of(&path);
    assert_eq!(
        v["mcpServers"]["github"],
        json!({"type":"stdio","command":"npx","args":["-y","server-github"],"env":{"GITHUB_TOKEN":"fake-secret-new"}})
    );
    assert!(
        e.state
            .plan(&Change::AddMcp {
                tool: Tool::ClaudeCode,
                spec: add
            })
            .is_err(),
        "duplicate name"
    );

    // Edit: rename, keep the token, add an argument.
    let edit = spec(
        "gh",
        "npx",
        vec![
            ArgInput::Set("-y".into()),
            ArgInput::Set("server-github".into()),
            ArgInput::Set("--read-only".into()),
        ],
        vec![SecretInput {
            key: "GITHUB_TOKEN".into(),
            value: None,
        }],
    );
    let plan = e
        .state
        .plan(&Change::EditMcp {
            id: "claudeCode:mcp:github".into(),
            spec: edit,
        })
        .unwrap();
    e.state.apply(&plan.plan_id).unwrap();
    let v = json_of(&path);
    assert!(v["mcpServers"].get("github").is_none());
    assert_eq!(
        v["mcpServers"]["gh"]["env"]["GITHUB_TOKEN"],
        "fake-secret-new"
    );
    assert_eq!(
        v["mcpServers"]["gh"]["args"],
        json!(["-y", "server-github", "--read-only"])
    );

    let plan = e
        .state
        .plan(&Change::RemoveMcp {
            id: "claudeCode:mcp:gh".into(),
        })
        .unwrap();
    e.state.apply(&plan.plan_id).unwrap();
    assert!(json_of(&path)["mcpServers"].get("gh").is_none());
}

#[test]
fn edit_keeps_masked_values_and_rejects_literal_mask() {
    let e = env();
    let id = "antigravity:mcp:gateway".to_string();
    let bad = spec(
        "gateway",
        "node",
        vec![
            ArgInput::Set("C:\\mcp\\gateway-mcp.mjs".into()),
            ArgInput::Set("--api-key".into()),
            ArgInput::Set("•••••".into()),
        ],
        vec![],
    );
    assert!(
        e.state
            .plan(&Change::EditMcp {
                id: id.clone(),
                spec: bad
            })
            .unwrap_err()
            .contains("•••••")
    );
    // Keep only works for hidden arguments; a visible one at that index is refused.
    let visible = spec("gateway", "node", vec![ArgInput::Keep(0)], vec![]);
    assert!(
        e.state
            .plan(&Change::EditMcp {
                id: id.clone(),
                spec: visible
            })
            .is_err()
    );
    let out_of_range = spec("gateway", "node", vec![ArgInput::Keep(9)], vec![]);
    assert!(
        e.state
            .plan(&Change::EditMcp {
                id: id.clone(),
                spec: out_of_range
            })
            .is_err()
    );

    let keep = spec(
        "gateway",
        "node",
        vec![
            ArgInput::Set("C:\\mcp\\gateway-mcp.mjs".into()),
            ArgInput::Set("--api-key".into()),
            ArgInput::Keep(2),
        ],
        vec![],
    );
    assert_eq!(
        e.state
            .plan(&Change::EditMcp {
                id: id.clone(),
                spec: keep
            })
            .unwrap_err(),
        "Nothing changed."
    );

    // Switch the http server's header but keep its URL.
    let render = McpSpec {
        name: "render".into(),
        transport: Transport::Http,
        sse: false,
        command: None,
        args: vec![],
        url: None,
        url_keep: true,
        env: vec![],
        headers: vec![SecretInput {
            key: "Authorization".into(),
            value: Some("Bearer fake-secret-new".into()),
        }],
    };
    let plan = e
        .state
        .plan(&Change::EditMcp {
            id: "antigravity:mcp:render".into(),
            spec: render,
        })
        .unwrap();
    assert!(
        plan.diff
            .iter()
            .any(|l| l.kind == DiffKind::Add && l.text.contains("(changed)")),
        "a secret-only edit still shows a change"
    );
    assert_no_secrets(&serde_json::to_string(&plan).unwrap());
    e.state.apply(&plan.plan_id).unwrap();
    let v = json_of(&e.home.join(".gemini/config/mcp_config.json"));
    assert_eq!(
        v["mcpServers"]["render"]["url"],
        "https://mcp.render.example/mcp"
    );
    assert_eq!(
        v["mcpServers"]["render"]["headers"]["Authorization"],
        "Bearer fake-secret-new"
    );
}

#[test]
fn undo_is_refused_after_someone_else_writes() {
    let e = env();
    let path = e.home.join(".claude/settings.json");
    let plan = e
        .state
        .plan(&Change::SetEnabled {
            id: "claudeCode:plugin:team-progress@agent-progress-mod".into(),
            enabled: false,
        })
        .unwrap();
    let applied = e.state.apply(&plan.plan_id).unwrap();
    assert_eq!(
        json_of(&path)["enabledPlugins"]["team-progress@agent-progress-mod"],
        json!(false)
    );
    let mut v = json_of(&path);
    v["model"] = json!("sonnet");
    std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    let err = e
        .state
        .plan(&Change::Undo {
            change_id: applied.change_id,
        })
        .unwrap_err();
    assert!(err.contains("changed after the hub wrote it"));
}

#[test]
fn antigravity_plugin_toggle_and_new_mcp_file() {
    let e = env();
    let plan = e
        .state
        .plan(&Change::SetEnabled {
            id: "antigravity:plugin:mumo".into(),
            enabled: true,
        })
        .unwrap();
    e.state.apply(&plan.plan_id).unwrap();
    let v = json_of(&e.home.join(".gemini/config/config.json"));
    assert_eq!(v["plugins"]["mumo"]["enabled"], json!(true));
    assert_eq!(v["userSettings"]["theme"], "dark");

    // Adding to a missing mcp_config.json creates it, with nothing to back up; undo deletes it.
    let path = e.home.join(".gemini/config/mcp_config.json");
    std::fs::remove_file(&path).unwrap();
    let plan = e
        .state
        .plan(&Change::AddMcp {
            tool: Tool::Antigravity,
            spec: spec("fs", "npx", vec![ArgInput::Set("fs".into())], vec![]),
        })
        .unwrap();
    assert!(plan.backups.is_empty());
    let applied = e.state.apply(&plan.plan_id).unwrap();
    assert_eq!(
        json_of(&path),
        json!({"mcpServers": {"fs": {"command": "npx", "args": ["fs"]}}})
    );
    let undo = e
        .state
        .plan(&Change::Undo {
            change_id: applied.change_id,
        })
        .unwrap();
    e.state.apply(&undo.plan_id).unwrap();
    assert!(!path.exists());
}

#[test]
fn read_only_rows_cannot_be_changed() {
    let e = env();
    for id in [
        "claudeAi:connector:Gmail",
        "claudeAi:skill:built-in-browser",
        "antigravity:mcp:mumo/mumo",
    ] {
        assert!(
            e.state
                .plan(&Change::SetEnabled {
                    id: id.into(),
                    enabled: false
                })
                .is_err(),
            "{id}"
        );
        assert!(
            e.state.plan(&Change::RemoveMcp { id: id.into() }).is_err(),
            "{id}"
        );
    }
    assert!(
        e.state
            .plan(&Change::AddMcp {
                tool: Tool::Codex,
                spec: spec("x", "y", vec![], vec![])
            })
            .is_err()
    );
    let bad = spec("bad name!", "npx", vec![], vec![]);
    assert!(
        e.state
            .plan(&Change::AddMcp {
                tool: Tool::ClaudeCode,
                spec: bad
            })
            .is_err()
    );
}

#[test]
fn install_target_is_validated() {
    let e = env();
    for t in ["", "--evil", "a\nb"] {
        assert!(
            e.state
                .plan(&Change::InstallPlugin {
                    tool: Tool::ClaudeCode,
                    target: t.into()
                })
                .is_err(),
            "{t:?}"
        );
    }
}

// ---------- backups ----------

#[test]
fn backups_keep_the_newest_twenty() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("mcp_config.json");
    for i in 0..23 {
        let p = writer::backup_path(
            tmp.path(),
            Tool::Antigravity,
            &file,
            &format!("2026-01-01T00-00-{i:02}Z"),
        );
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, b"x").unwrap();
    }
    writer::make_backup(tmp.path(), Tool::Antigravity, &file, b"new").unwrap();
    let left: Vec<String> = std::fs::read_dir(tmp.path().join("antigravity"))
        .unwrap()
        .map(|d| d.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(left.len(), writer::KEEP_BACKUPS);
    assert!(
        !left.iter().any(|f| f.contains("00-00-00Z")),
        "oldest removed"
    );
}

#[test]
fn stamp_formats_utc() {
    use std::time::{Duration, UNIX_EPOCH};
    assert_eq!(
        writer::stamp(UNIX_EPOCH + Duration::from_secs(1_796_826_725)),
        "2026-12-09T14-32-05Z"
    );
    assert_eq!(
        writer::stamp(UNIX_EPOCH + Duration::from_secs(951_782_400)),
        "2000-02-29T00-00-00Z"
    );
}

// ---------- sharing ----------

#[test]
fn sharing_reaches_only_the_worker_config() {
    let e = env();
    let agy_before = read(&e.home.join(".gemini/config/mcp_config.json"));
    let cc_before = read(&e.home.join(".claude.json"));
    e.state
        .set_shared(
            "antigravity:mcp:gateway",
            &[Tool::ClaudeCode, Tool::Antigravity],
        )
        .unwrap();
    e.state
        .set_shared("antigravity:mcp:ollama", &[Tool::ClaudeCode])
        .unwrap();
    assert!(
        e.state
            .set_shared("claudeCode:agent:engineer", &[Tool::Antigravity])
            .is_err()
    );

    let inv = e.state.list();
    let gw = inv
        .extensions
        .iter()
        .find(|x| x.id == "antigravity:mcp:gateway")
        .unwrap();
    assert_eq!(
        gw.shared_with,
        vec![Tool::ClaudeCode],
        "own tool is dropped"
    );

    let cfg = e.state.worker_mcp_config(Tool::ClaudeCode);
    let servers = cfg["mcpServers"].as_object().unwrap();
    assert_eq!(
        servers.keys().collect::<Vec<_>>(),
        vec!["gateway"],
        "disabled ollama left out"
    );
    assert_eq!(servers["gateway"]["type"], "stdio");
    assert_eq!(
        servers["gateway"]["args"][2], "fake-secret-arg",
        "worker gets real values"
    );

    assert_eq!(
        read(&e.home.join(".gemini/config/mcp_config.json")),
        agy_before
    );
    assert_eq!(read(&e.home.join(".claude.json")), cc_before);

    // Persisted in the hub's own file, names only.
    let saved = std::fs::read_to_string(e.state.data_dir.join("extensions.json")).unwrap();
    assert!(saved.contains("antigravity:mcp:gateway"));
    assert_no_secrets(&saved);
    let again = ExtensionsState::new(Roots::new(e.home.clone()), e.state.data_dir.clone());
    assert_eq!(again.worker_mcp_config(Tool::ClaudeCode), cfg);
}

/// Manual check against the owner's real configs (read-only): `cargo test real_home -- --ignored --nocapture`.
/// Prints names, kinds and whether each real file would be rewritten byte for byte; never values.
#[test]
#[ignore]
fn real_home_scan_is_read_only_and_round_trips() {
    let roots = Roots::from_env().unwrap();
    let inv = super::scan::scan(&roots, &Default::default());
    for x in &inv.extensions {
        println!(
            "{:?} {:?} {} on={} ro={} parent={:?}",
            x.tool, x.kind, x.name, x.enabled, x.read_only, x.parent
        );
    }
    println!("tools: {:?}", inv.tools);
    println!("warnings: {:?}", inv.warnings);
    for p in [
        roots.claude_json(),
        roots.claude_settings(),
        roots.agy_mcp(),
        roots.agy_config(),
    ] {
        if let Ok(doc) = super::jsonfile::JsonDoc::read(&p, &roots.display(&p), None) {
            let mut v = doc.value.clone();
            v["centralHubProbe"] = serde_json::json!({});
            println!(
                "splice-safe {}: {}",
                roots.display(&p),
                !doc.rewrites_other_lines(&v) && !doc.rewrites_other_lines(&doc.value)
            );
        }
    }
}

// ---------- T-008: skill and agent off switch, lasting undo, backups ----------

#[test]
fn skill_off_moves_folder_and_on_moves_it_back() {
    let e = env();
    let on = e.home.join(".claude/skills/developing-with-streamlit");
    let off = e
        .home
        .join(".claude/.hub-disabled/skills/developing-with-streamlit");
    let id = "claudeCode:skill:developing-with-streamlit";
    let plan = e
        .state
        .plan(&Change::SetEnabled {
            id: id.into(),
            enabled: false,
        })
        .unwrap();
    assert_eq!(plan.file_label, "Folder to move");
    assert!(plan.backups.is_empty());
    assert!(on.exists(), "plan moves nothing");
    let applied = e.state.apply(&plan.plan_id).unwrap();
    assert!(!on.exists() && off.join("SKILL.md").is_file());
    let row = e
        .state
        .list()
        .extensions
        .into_iter()
        .find(|x| x.id == id)
        .unwrap();
    assert!(!row.enabled && row.can_toggle);

    // Undo moves it back.
    let undo = e
        .state
        .plan(&Change::Undo {
            change_id: applied.change_id,
        })
        .unwrap();
    e.state.apply(&undo.plan_id).unwrap();
    assert!(on.join("SKILL.md").is_file() && !off.exists());

    // Off again, then Turn on.
    let p = e
        .state
        .plan(&Change::SetEnabled {
            id: id.into(),
            enabled: false,
        })
        .unwrap();
    e.state.apply(&p.plan_id).unwrap();
    let p = e
        .state
        .plan(&Change::SetEnabled {
            id: id.into(),
            enabled: true,
        })
        .unwrap();
    e.state.apply(&p.plan_id).unwrap();
    assert!(on.join("SKILL.md").is_file());
}

#[test]
fn agent_and_antigravity_skill_off_switch() {
    let e = env();
    let p = e
        .state
        .plan(&Change::SetEnabled {
            id: "claudeCode:agent:engineer".into(),
            enabled: false,
        })
        .unwrap();
    assert_eq!(p.file_label, "File to move");
    e.state.apply(&p.plan_id).unwrap();
    assert!(
        e.home
            .join(".claude/.hub-disabled/agents/engineer.md")
            .is_file()
    );
    assert!(!e.home.join(".claude/agents/engineer.md").exists());

    let p = e
        .state
        .plan(&Change::SetEnabled {
            id: "antigravity:skill:gateway-swarm".into(),
            enabled: false,
        })
        .unwrap();
    e.state.apply(&p.plan_id).unwrap();
    assert!(
        e.home
            .join(".gemini/config/.hub-disabled/skills/gateway-swarm/SKILL.md")
            .is_file()
    );
}

#[test]
fn move_never_overwrites() {
    let e = env();
    let clash = e
        .home
        .join(".claude/.hub-disabled/skills/developing-with-streamlit");
    std::fs::create_dir_all(&clash).unwrap();
    let err = e
        .state
        .plan(&Change::SetEnabled {
            id: "claudeCode:skill:developing-with-streamlit".into(),
            enabled: false,
        })
        .unwrap_err();
    assert!(err.contains("won't overwrite"));
    // Plugin skills and synced skills still can't be moved.
    for id in [
        "claudeCode:skill:team-progress/progress",
        "claudeAi:skill:built-in-browser",
    ] {
        assert!(
            e.state
                .plan(&Change::SetEnabled {
                    id: id.into(),
                    enabled: false
                })
                .is_err(),
            "{id}"
        );
    }
}

#[test]
fn undo_survives_a_restart() {
    let e = env();
    let path = e.home.join(".gemini/config/mcp_config.json");
    let original = read(&path);
    let p = e
        .state
        .plan(&Change::RemoveMcp {
            id: "antigravity:mcp:render".into(),
        })
        .unwrap();
    let applied = e.state.apply(&p.plan_id).unwrap();
    let saved = std::fs::read_to_string(e.state.data_dir.join("undo.json")).unwrap();
    assert_no_secrets(&saved);

    let restarted = ExtensionsState::new(Roots::new(e.home.clone()), e.state.data_dir.clone());
    let undo = restarted
        .plan(&Change::Undo {
            change_id: applied.change_id,
        })
        .unwrap();
    restarted.apply(&undo.plan_id).unwrap();
    assert_eq!(read(&path), original);
}

#[test]
fn backups_are_listed_and_restore_only_managed_sections() {
    let e = env();
    let path = e.home.join(".claude.json");
    let p = e
        .state
        .plan(&Change::RemoveMcp {
            id: "claudeCode:mcp:3daistudio".into(),
        })
        .unwrap();
    e.state.apply(&p.plan_id).unwrap();

    let files = e.state.backups();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].file, "~\\.claude.json");
    let entry = &files[0].entries[0];
    assert_eq!(entry.label.as_deref(), Some("Removed 3daistudio."));
    assert!(entry.undoable);

    // Claude Code changes its own state meanwhile; restore must keep that.
    let mut v = json_of(&path);
    v["numStartups"] = json!(6);
    std::fs::write(&path, serde_json::to_vec_pretty(&v).unwrap()).unwrap();
    assert!(
        !e.state.backups()[0].entries[0].undoable,
        "file changed, so no undo"
    );

    let plan = e
        .state
        .plan(&Change::RestoreBackup {
            backup_id: entry.id.clone(),
        })
        .unwrap();
    assert!(plan.notes.iter().any(|n| n.contains("other settings")));
    assert_no_secrets(&serde_json::to_string(&plan).unwrap());
    e.state.apply(&plan.plan_id).unwrap();
    let v = json_of(&path);
    assert!(v["mcpServers"]["3daistudio"].is_object(), "server back");
    assert_eq!(v["numStartups"], json!(6), "Claude Code's own state kept");
    assert_eq!(
        e.state.backups()[0].entries.len(),
        2,
        "restore took a backup first"
    );
}

#[test]
fn restore_rejects_bad_ids() {
    let e = env();
    for id in [
        "claudeCode/../../x.bak",
        "claudeCode/..\\x",
        "codex/a.json.1.bak",
        "claudeCode/settings.json.bak",
        "nope",
    ] {
        assert!(
            e.state
                .plan(&Change::RestoreBackup {
                    backup_id: id.into()
                })
                .is_err(),
            "{id}"
        );
    }
}

#[test]
fn review_fixes_undo_records_are_used_once_and_checked() {
    let e = env();
    let p = e
        .state
        .plan(&Change::SetEnabled {
            id: "claudeCode:agent:engineer".into(),
            enabled: false,
        })
        .unwrap();
    let applied = e.state.apply(&p.plan_id).unwrap();
    let u = e
        .state
        .plan(&Change::Undo {
            change_id: applied.change_id.clone(),
        })
        .unwrap();
    e.state.apply(&u.plan_id).unwrap();
    assert!(
        e.state
            .plan(&Change::Undo {
                change_id: applied.change_id
            })
            .is_err(),
        "record used once"
    );

    // A tampered undo.json pointing elsewhere is refused; a corrupt one is kept aside.
    let undo_path = e.state.data_dir.join("undo.json");
    let mut v: Value = serde_json::from_slice(&read(&undo_path)).unwrap();
    let (id, rec) = v.as_object_mut().unwrap().iter_mut().next().unwrap();
    let id = id.clone();
    rec["moved"] = json!([e.home.join("elsewhere/a.md"), e.home.join("elsewhere/b.md")]);
    std::fs::write(&undo_path, serde_json::to_vec(&v).unwrap()).unwrap();
    let reloaded = ExtensionsState::new(Roots::new(e.home.clone()), e.state.data_dir.clone());
    assert!(
        reloaded
            .plan(&Change::Undo { change_id: id })
            .unwrap_err()
            .contains("outside")
    );

    std::fs::write(&undo_path, b"{ broken").unwrap();
    let _ = ExtensionsState::new(Roots::new(e.home.clone()), e.state.data_dir.clone());
    let mut names = std::fs::read_dir(&e.state.data_dir).unwrap().flatten();
    assert!(names.any(|f| {
        let n = f.file_name().to_string_lossy().into_owned();
        n.starts_with("undo.json.") && n.ends_with(".bad")
    }));
}

#[test]
fn file_move_never_replaces_a_file() {
    let e = env();
    let from = e.home.join(".claude/agents/engineer.md");
    let to = e.home.join(".claude/.hub-disabled/agents/engineer.md");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(&to, b"other").unwrap();
    assert!(super::moves::do_move(&from, &to, "a", "b").is_err());
    assert_eq!(read(&to), b"other");
    assert!(from.is_file());
}
