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
    assert!(skill.read_only && !skill.can_toggle);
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
    assert!(find("antigravity:skill:gateway-swarm").read_only);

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
fn codex_config_is_read_only() {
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
    assert!(docs.read_only && !docs.can_toggle);
    assert_eq!(
        docs.provides,
        vec!["Command: npx", "2 arguments", "1 environment variable"]
    );
    assert!(
        inv.tools
            .iter()
            .any(|t| t.tool == Tool::Codex && t.installed)
    );
    assert!(
        e.state
            .plan(&Change::SetEnabled {
                id: "codex:mcp:docs".into(),
                enabled: false
            })
            .is_err()
    );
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
        "claudeCode:skill:developing-with-streamlit",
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
