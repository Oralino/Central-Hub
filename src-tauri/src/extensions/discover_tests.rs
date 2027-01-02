//! Tests for Discover (T-212), on a small catalogue and a temp home. No network.

use serde_json::json;

use super::*;
use crate::extensions::catalogue::{COMMUNITY, Catalogue, Trust};
use crate::extensions::roots::Roots;

fn server(name: &str, title: &str, extra: serde_json::Value) -> serde_json::Value {
    let mut s = json!({"name": name, "title": title, "description": "d", "version": "1"});
    for (k, v) in extra.as_object().unwrap() {
        s[k] = v.clone();
    }
    json!({"server": s, "_meta": {"io.modelcontextprotocol.registry/official": {"status": "active", "isLatest": true}}})
}

fn catalogue(dir: &std::path::Path) -> Catalogue {
    let remote = |u: &str| json!({"remotes": [{"type": "streamable-http", "url": u}]});
    let mut servers = vec![
        server(
            "acme/pg",
            "PG",
            json!({"packages": [{"registryType": "npm", "identifier": "@acme/pg", "version": "1.10.0", "transport": {"type": "stdio"}}]}),
        ),
        server(
            "com.supabase/mcp",
            "Supabase",
            remote("https://mcp.supabase.com/mcp"),
        ),
    ];
    servers.extend((0..50).map(|n| {
        server(
            &format!("acme/f{n}"),
            &format!("F{n}"),
            remote(&format!("https://f{n}.dev/mcp")),
        )
    }));
    let listed = serde_json::to_vec(&json!({ "servers": servers })).unwrap();
    let open = serde_json::to_vec(&json!({"servers": [
        server("app.linear/linear", "Linear", remote("https://mcp.linear.app/mcp")),
        server("io.github.some/linear", "Linear", remote("https://some.dev/mcp")),
    ]}))
    .unwrap();
    Catalogue::new(
        dir.join("c.json"),
        dir.join("none.json"),
        Box::new(move |url| {
            let empty = br#"{"servers":[]}"#.to_vec();
            Ok((
                200,
                if !url.contains("registry.modelcontextprotocol.io") {
                    listed.clone()
                } else if url.contains("search=linear") {
                    open.clone()
                } else {
                    empty
                },
            ))
        }),
    )
}

fn state(dir: &std::path::Path) -> ExtensionsState {
    let home = dir.join("home");
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    std::fs::write(
        home.join(".codex/config.toml"),
        "[mcp_servers.pg]\nenabled = false\ncommand = 'npx'\nargs = ['-y', '@acme/pg@1.9.2']\n\n[plugins.\"browser@openai-bundled\"]\nenabled = true\n",
    )
    .unwrap();
    std::fs::write(
        home.join(".claude.json"),
        r#"{"mcpServers":{"mine":{"command":"npx","args":["@acme/pg@1.9.2"],"env":{"K":"hush"}},"new":{"command":"npx","args":["@acme/pg@2.0.0"]}}}"#,
    )
    .unwrap();
    ExtensionsState::new(Roots::new(home), dir.join("data"))
}

#[test]
fn community_results_are_labelled_and_can_be_planned_after_a_restart() {
    let d = tempfile::tempdir().unwrap();
    let c = catalogue(d.path());
    // Several words match no name, so the longest one is asked alone.
    let found = c.community("linear bugs", None).unwrap();
    let seen: Vec<_> = found.iter().map(|e| (&*e.id, e.trust)).collect();
    assert_eq!(
        seen[0],
        ("community:app.linear/linear", Trust::PublisherChecked)
    );
    assert_eq!(seen[1].1, Trust::Unreviewed);
    assert!(c.community("  ", None).is_err());
    let again = catalogue(d.path());
    let id = format!("{COMMUNITY}app.linear/linear");
    assert_eq!(again.get(&id).unwrap().publisher, "linear.app");
}

#[test]
fn browsing_narrows_orders_and_says_what_is_installed() {
    let d = tempfile::tempdir().unwrap();
    let (c, s) = (catalogue(d.path()), state(d.path()));
    let all = c.all().unwrap();
    let popular = narrow(all.clone(), "", None, None);
    assert_eq!((popular.len(), &*popular[0].title), (52, "F0"));
    assert!(narrow(all.clone(), "", Some(Kind::Plugin), None).is_empty());
    let pg = items(narrow(all, "pg", None, Some(Tool::Codex)), &s);
    assert_eq!(pg.len(), 1);
    let on: Vec<_> = pg[0]
        .installed
        .iter()
        .map(|i| (i.tool, i.enabled))
        .collect();
    assert_eq!(on, [(Tool::Codex, false)]);
}

#[test]
fn discover_marks_claude_servers_as_available_in_grok() {
    let d = tempfile::tempdir().unwrap();
    let c = catalogue(d.path());
    let home = d.path().join("home");
    std::fs::create_dir_all(home.join(".grok/bin")).unwrap();
    std::fs::write(home.join(".grok/bin/grok.exe"), b"").unwrap();
    std::fs::write(
        home.join(".claude.json"),
        r#"{"mcpServers":{"supabase":{"type":"http","url":"https://mcp.supabase.com/mcp"}}}"#,
    )
    .unwrap();
    let s = ExtensionsState::new(Roots::new(home), d.path().join("data"));
    let all = c.all().unwrap();
    let supa = items(narrow(all, "supabase", None, None), &s);
    assert_eq!(supa.len(), 1);
    assert_eq!(
        supa[0].installed,
        vec![
            Installed {
                tool: Tool::ClaudeCode,
                name: "supabase".into(),
                enabled: true,
                from: None,
            },
            Installed {
                tool: Tool::Grok,
                name: "supabase".into(),
                enabled: true,
                from: Some(Tool::ClaudeCode),
            },
        ]
    );
}

#[test]
fn updates_are_offered_and_change_only_the_version() {
    let d = tempfile::tempdir().unwrap();
    let (c, s) = (catalogue(d.path()), state(d.path()));
    let all = c.all().unwrap();
    let found = updates(&s, &all);
    let ids: Vec<_> = found.iter().map(|u| &*u.id).collect();
    assert_eq!(ids, ["claudeCode:mcp:mine", "codex:mcp:pg"]);
    for u in &found {
        assert_eq!((&*u.from, &*u.to), ("1.9.2", "1.10.0"));
        let plan = plan_update(&s, u).unwrap();
        assert!(!format!("{plan:?}").contains("hush"));
        s.apply(&plan.plan_id).unwrap();
    }
    assert!(updates(&s, &all).is_empty());
    let home = &s.roots.home;
    let codex = std::fs::read_to_string(home.join(".codex/config.toml")).unwrap();
    assert!(codex.contains("['-y', \"@acme/pg@1.10.0\"]") && codex.contains("enabled = false"));
    let claude = std::fs::read_to_string(home.join(".claude.json")).unwrap();
    assert!(claude.contains("@acme/pg@1.10.0") && claude.contains("hush"));
}

#[test]
fn versions_compare_by_number_and_a_prerelease_comes_first() {
    for (a, b) in [
        ("1.9", "1.10"),
        ("1.0.0-beta.2", "1.0.0"),
        ("v1.2", "v1.2.1"),
    ] {
        assert!(newer(a, b) && !newer(b, a), "{a} {b}");
    }
    assert!(!newer("1.0", "1.0.0") && !newer("1.0.0", "1.0"));
}

#[test]
fn a_pasted_server_is_matched_with_the_catalogue() {
    let d = tempfile::tempdir().unwrap();
    let all = catalogue(d.path()).all().unwrap();
    let title = |text: &str| {
        let e = pasted::read(text).unwrap().remove(0).entry;
        listed(&e, &all).map(|l| l.title)
    };
    assert_eq!(
        title("https://mcp.supabase.com/mcp").as_deref(),
        Some("Supabase")
    );
    assert_eq!(title("npx -y @acme/pg").as_deref(), Some("PG"));
    assert_eq!(title("npx -y @acme/pg@0.1.0").as_deref(), Some("PG"));
    assert_eq!(title("https://other.dev/mcp"), None);
}
