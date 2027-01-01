//! Unit tests for `extensions::catalogue` (T-211): parsing, trust, validation, text cleaning,
//! search ranking, disk caching/refresh backoff, and `build_spec` safety checks.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::*;

fn sample_server(name: &str, title: &str, stars: u64, owner: &str, url: &str) -> Value {
    json!({
        "server": {
            "name": name,
            "title": title,
            "description": format!("{title} MCP server"),
            "version": "1.2.3",
            "websiteUrl": "https://example.com",
            "repository": { "url": "https://github.com/example/repo" },
            "remotes": [
                {
                    "type": "streamable-http",
                    "url": url
                }
            ],
            "_meta": {
                "io.modelcontextprotocol.registry/publisher-provided": {
                    "github": {
                        "displayName": title,
                        "nameWithOwner": format!("{owner}/repo"),
                        "stargazerCount": stars,
                        "topics": ["database", "cloud"]
                    }
                }
            }
        },
        "_meta": {
            "io.modelcontextprotocol.registry/official": {
                "status": "active",
                "isLatest": true
            }
        }
    })
}

fn page_with_n_servers(n: usize) -> Vec<u8> {
    let servers: Vec<Value> = (0..n)
        .map(|i| {
            sample_server(
                &format!("io.github.owner{i}/srv{i}"),
                &format!("Server {i}"),
                i as u64,
                &format!("owner{i}"),
                &format!("https://srv{i}.example.com/mcp"),
            )
        })
        .collect();
    serde_json::to_vec(&json!({ "servers": servers, "metadata": {} })).unwrap()
}

#[test]
fn parses_remotes_packages_trust_and_publisher() {
    let item = json!({
        "server": {
            "name": "com.supabase/mcp",
            "title": "Supabase",
            "description": "Manage Supabase projects",
            "version": "2.0.0",
            "websiteUrl": "https://supabase.com",
            "repository": { "url": "https://github.com/supabase/mcp" },
            "remotes": [
                {
                    "type": "streamable-http",
                    "url": "https://mcp.supabase.com/mcp",
                    "headers": [
                        {
                            "name": "Authorization",
                            "value": "Bearer {token}",
                            "isRequired": true,
                            "variables": {
                                "token": { "description": "Personal access token" }
                            }
                        }
                    ]
                },
                {
                    "type": "sse",
                    "url": "https://mcp.supabase.com/sse"
                }
            ],
            "packages": [
                {
                    "registryType": "npm",
                    "identifier": "@supabase/mcp-server",
                    "version": "1.2.3",
                    "transport": { "type": "stdio" },
                    "runtimeArguments": [
                        { "type": "positional", "value": "-y" }
                    ],
                    "packageArguments": [
                        {
                            "type": "named",
                            "name": "--project-ref",
                            "isRequired": false,
                            "description": "Project reference"
                        },
                        {
                            "type": "named",
                            "name": "--read-only",
                            "format": "boolean",
                            "isRequired": false
                        }
                    ],
                    "environmentVariables": [
                        {
                            "name": "SUPABASE_ACCESS_TOKEN",
                            "isRequired": true
                        }
                    ]
                },
                {
                    "registryType": "pypi",
                    "identifier": "supabase-mcp",
                    "version": "0.4.1",
                    "transport": { "type": "stdio" }
                },
                {
                    "registryType": "oci",
                    "identifier": "ghcr.io/supabase/mcp",
                    "version": "1.0.0",
                    "transport": { "type": "stdio" },
                    "environmentVariables": [
                        { "name": "API_KEY", "isRequired": true }
                    ]
                }
            ],
            "_meta": {
                "io.modelcontextprotocol.registry/publisher-provided": {
                    "github": {
                        "displayName": "Supabase MCP",
                        "nameWithOwner": "supabase/mcp",
                        "stargazerCount": 500,
                        "topics": ["postgres", "supabase"]
                    }
                }
            }
        },
        "_meta": {
            "io.modelcontextprotocol.registry/official": {
                "status": "active",
                "isLatest": true
            }
        }
    });

    let entry = parse_github_item(&item).expect("valid entry");
    assert_eq!(entry.id, "mcp:com.supabase/mcp");
    assert_eq!(entry.trust, Trust::PublisherChecked);
    assert_eq!(entry.publisher, "supabase.com");
    assert_eq!(entry.options.len(), 5);

    // Streamable HTTP remote: all 4 tools, secret Authorization header.
    let http = &entry.options[0];
    assert_eq!(http.runs, Runs::Online);
    assert!(!http.sse);
    assert_eq!(
        http.tools,
        vec![Tool::ClaudeCode, Tool::Codex, Tool::Antigravity, Tool::Grok]
    );
    assert_eq!(http.inputs.len(), 1);
    assert!(http.inputs[0].secret);
    assert!(http.inputs[0].required);

    // SSE remote: ClaudeCode only.
    let sse = &entry.options[1];
    assert!(sse.sse);
    assert_eq!(sse.tools, vec![Tool::ClaudeCode]);

    // npm package: skipped duplicate -y and optional boolean --read-only, kept --project-ref.
    let npm = &entry.options[2];
    assert_eq!(npm.command.as_deref(), Some("npx"));
    assert_eq!(npm.args.len(), 3); // -y, @supabase/mcp-server@1.2.3, [--project-ref, <project-ref>]
    assert_eq!(
        npm.shown,
        "npx -y @supabase/mcp-server@1.2.3 --project-ref <project-ref>"
    );
    assert!(
        npm.inputs
            .iter()
            .find(|i| i.key == "SUPABASE_ACCESS_TOKEN")
            .unwrap()
            .secret
    );

    // pypi package.
    let pypi = &entry.options[3];
    assert_eq!(pypi.command.as_deref(), Some("uvx"));
    assert_eq!(pypi.shown, "uvx supabase-mcp==0.4.1");

    // oci package: includes -e API_KEY and tagged image.
    let oci = &entry.options[4];
    assert_eq!(oci.command.as_deref(), Some("docker"));
    assert_eq!(
        oci.shown,
        "docker run -i --rm -e API_KEY ghcr.io/supabase/mcp:1.0.0"
    );

    // GitHub-namespaced server is Reviewed with GitHub owner as publisher.
    let gh = parse_github_item(&sample_server(
        "io.github.alice/cool-mcp",
        "Cool",
        10,
        "alice",
        "https://cool.example.com/mcp",
    ))
    .unwrap();
    assert_eq!(gh.trust, Trust::Reviewed);
    assert_eq!(gh.publisher, "alice");
}

#[test]
fn skips_bad_registries_versions_and_inactive_items() {
    let mut inactive = sample_server(
        "io.github.a/b",
        "Inactive",
        1,
        "a",
        "https://a.example.com/mcp",
    );
    inactive["_meta"]["io.modelcontextprotocol.registry/official"]["status"] = json!("deprecated");
    assert!(parse_github_item(&inactive).is_none());

    let mut old = sample_server("io.github.a/b", "Old", 1, "a", "https://a.example.com/mcp");
    old["_meta"]["io.modelcontextprotocol.registry/official"]["isLatest"] = json!(false);
    assert!(parse_github_item(&old).is_none());

    let bad_packages = json!({
        "server": {
            "name": "io.github.a/bad",
            "title": "Bad",
            "description": "All options invalid",
            "version": "1.0.0",
            "remotes": [
                { "type": "streamable-http", "url": "http://insecure.example.com/mcp" }
            ],
            "packages": [
                { "registryType": "nuget", "identifier": "Foo", "version": "1.0.0", "transport": { "type": "stdio" } },
                { "registryType": "npm", "identifier": "pkg", "version": "latest", "transport": { "type": "stdio" } },
                { "registryType": "npm", "identifier": "pkg", "version": "^1.2.3", "transport": { "type": "stdio" } },
                { "registryType": "npm", "identifier": "-badflag", "version": "1.0.0", "transport": { "type": "stdio" } },
                { "registryType": "pypi", "identifier": "pkg;rm", "version": "1.0.0", "transport": { "type": "stdio" } },
                { "registryType": "oci", "identifier": "ghcr.io/a/b:latest", "transport": { "type": "stdio" } },
                { "registryType": "oci", "identifier": "ghcr.io/a/b", "transport": { "type": "stdio" } },
                { "registryType": "npm", "identifier": "good", "version": "1.0.0", "transport": { "type": "sse" } }
            ]
        },
        "_meta": {
            "io.modelcontextprotocol.registry/official": {
                "status": "active",
                "isLatest": true
            }
        }
    });
    assert!(parse_github_item(&bad_packages).is_none());
}

#[test]
fn cleans_untrusted_text_and_drops_options_with_bidi_or_control_chars() {
    let long_title = format!("A\u{202E}B\u{200B}C\t\n{}", "x".repeat(120));
    let item = json!({
        "server": {
            "name": "io.github.a/clean",
            "title": long_title,
            "description": "Line1\n\nLine2\u{FEFF}\u{0007}end",
            "version": "1.0.0",
            "websiteUrl": "http://not-https.example.com",
            "repository": { "url": "https://github.com/a/clean" },
            "remotes": [
                { "type": "streamable-http", "url": "https://bad.example.com/\u{202E}mcp" },
                { "type": "streamable-http", "url": "https://good.example.com/mcp" }
            ]
        },
        "_meta": {
            "io.modelcontextprotocol.registry/official": {
                "status": "active",
                "isLatest": true
            }
        }
    });

    let entry = parse_github_item(&item).unwrap();
    assert_eq!(entry.title.chars().count(), 80);
    assert!(!entry.title.contains('\u{202E}'));
    assert!(!entry.title.contains('\u{200B}'));
    assert_eq!(entry.description, "Line1 Line2end");
    assert_eq!(entry.homepage, None);
    assert_eq!(
        entry.source_url.as_deref(),
        Some("https://github.com/a/clean")
    );
    assert_eq!(entry.options.len(), 1);
    assert_eq!(entry.options[0].shown, "https://good.example.com/mcp");
}

#[test]
fn search_ranks_publisher_checked_exact_match_above_third_party() {
    let dir = tempfile::tempdir().unwrap();
    let cache_path = dir.path().join("catalogue.json");
    let plugins_path = dir.path().join("marketplace.json");

    let mut entries = vec![
        parse_github_item(&sample_server(
            "io.github.someone/supabase-helper",
            "Supabase Helper",
            5000,
            "someone",
            "https://helper.example.com/mcp",
        ))
        .unwrap(),
        parse_github_item(&sample_server(
            "com.supabase/mcp",
            "Supabase",
            200,
            "supabase",
            "https://mcp.supabase.com/mcp",
        ))
        .unwrap(),
    ];
    for i in 0..50 {
        entries.push(
            parse_github_item(&sample_server(
                &format!("io.github.other/item{i}"),
                &format!("Other {i}"),
                1,
                "other",
                &format!("https://o{i}.example.com/mcp"),
            ))
            .unwrap(),
        );
    }
    save_cache(&cache_path, now_secs(), &entries).unwrap();

    // Add a Claude plugin too.
    std::fs::write(
        &plugins_path,
        serde_json::to_vec(&json!({
            "plugins": [
                {
                    "name": "supabase-tools",
                    "description": "Extra tools for Supabase",
                    "author": { "name": "Anthropic" },
                    "category": "database"
                }
            ]
        }))
        .unwrap(),
    )
    .unwrap();

    let cat = Catalogue::new(
        cache_path,
        plugins_path,
        Box::new(|_| Err("no network expected".into())),
    );

    assert!(cat.search("the mcp server", None, 10).is_err());

    let results = cat
        .search("connect to my supabase mcp server", None, 10)
        .unwrap();
    assert_eq!(results[0].id, "mcp:com.supabase/mcp");
    assert!(
        results
            .iter()
            .any(|e| e.id == "plugin:supabase-tools@claude-plugins-official")
    );

    // Codex filter excludes Claude-only plugin.
    let codex_only = cat.search("supabase", Some(Tool::Codex), 10).unwrap();
    assert!(codex_only.iter().all(|e| e.kind == Kind::Mcp));
}

#[test]
fn cache_ttl_failed_refresh_backoff_and_short_answer_protection() {
    let dir = tempfile::tempdir().unwrap();
    let cache_path = dir.path().join("catalogue.json");
    let plugins_path = dir.path().join("missing.json");

    // 1. Short answer (< 50 entries) fails and does not save.
    let short_cat = Catalogue::new(
        cache_path.clone(),
        plugins_path.clone(),
        Box::new(|_| Ok((200, page_with_n_servers(5)))),
    );
    assert!(short_cat.all().is_err());
    assert!(!cache_path.exists());

    // 2. Good download (>= 50) caches on disk and avoids a second fetch.
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_ref = calls.clone();
    let cat = Catalogue::new(
        cache_path.clone(),
        plugins_path.clone(),
        Box::new(move |_| {
            calls_ref.fetch_add(1, Ordering::SeqCst);
            Ok((200, page_with_n_servers(50)))
        }),
    );
    assert_eq!(cat.all().unwrap().len(), 50);
    assert_eq!(cat.all().unwrap().len(), 50);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(cat.status().count, 50);

    // 3. Expired cache with failing download returns older copy and backs off 10 min.
    let old_entries = cat.all().unwrap();
    save_cache(
        &cache_path,
        now_secs().saturating_sub(CACHE_TTL_SECS + 100),
        &old_entries,
    )
    .unwrap();
    let fail_calls = Arc::new(AtomicUsize::new(0));
    let fail_ref = fail_calls.clone();
    let stale_cat = Catalogue::new(
        cache_path,
        plugins_path,
        Box::new(move |_| {
            fail_ref.fetch_add(1, Ordering::SeqCst);
            Err("offline".into())
        }),
    );
    assert_eq!(stale_cat.all().unwrap().len(), 50);
    assert_eq!(stale_cat.all().unwrap().len(), 50);
    assert_eq!(fail_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn build_spec_handles_optional_groups_errors_and_url_host_safety() {
    let entry = Entry {
        id: "mcp:com.example/srv".into(),
        kind: Kind::Mcp,
        title: "My Cool! Server (v2)".into(),
        description: "Test".into(),
        publisher: "example.com".into(),
        trust: Trust::PublisherChecked,
        source_url: None,
        homepage: None,
        stars: 1,
        topics: vec![],
        options: vec![
            InstallOption {
                id: "local-1".into(),
                runs: Runs::Local,
                sse: false,
                url: None,
                command: Some("npx".into()),
                args: vec![
                    vec![vec![Piece::Text("-y".into())]],
                    vec![
                        vec![Piece::Text("--region".into())],
                        vec![Piece::Input("region".into())],
                    ],
                    vec![
                        vec![Piece::Text("--mode".into())],
                        vec![Piece::Input("mode".into())],
                    ],
                ],
                env: vec![
                    Pair {
                        name: "API_KEY".into(),
                        value: vec![Piece::Input("api_key".into())],
                    },
                    Pair {
                        name: "OPTIONAL_VAR".into(),
                        value: vec![Piece::Input("opt".into())],
                    },
                ],
                headers: vec![],
                inputs: vec![
                    Input {
                        key: "api_key".into(),
                        label: "API key".into(),
                        description: None,
                        required: true,
                        secret: true,
                        default: None,
                        choices: vec![],
                    },
                    Input {
                        key: "region".into(),
                        label: "Region".into(),
                        description: None,
                        required: false,
                        secret: false,
                        default: None,
                        choices: vec![],
                    },
                    Input {
                        key: "mode".into(),
                        label: "Mode".into(),
                        description: None,
                        required: false,
                        secret: false,
                        default: Some("ro".into()),
                        choices: vec!["ro".into(), "rw".into()],
                    },
                    Input {
                        key: "opt".into(),
                        label: "Opt".into(),
                        description: None,
                        required: false,
                        secret: false,
                        default: None,
                        choices: vec![],
                    },
                ],
                version: Some("1.0.0".into()),
                plugin: None,
                tools: vec![Tool::ClaudeCode, Tool::Codex],
                shown: "npx -y --region <region> --mode <mode>".into(),
            },
            InstallOption {
                id: "remote-1".into(),
                runs: Runs::Online,
                sse: true,
                url: Some(vec![
                    Piece::Text("https://".into()),
                    Piece::Input("tenant".into()),
                    Piece::Text(".example.com/v1/".into()),
                    Piece::Input("org".into()),
                ]),
                command: None,
                args: vec![],
                env: vec![],
                headers: vec![],
                inputs: vec![
                    Input {
                        key: "tenant".into(),
                        label: "Tenant".into(),
                        description: None,
                        required: true,
                        secret: false,
                        default: None,
                        choices: vec![],
                    },
                    Input {
                        key: "org".into(),
                        label: "Org".into(),
                        description: None,
                        required: true,
                        secret: false,
                        default: None,
                        choices: vec![],
                    },
                ],
                version: None,
                plugin: None,
                tools: vec![Tool::ClaudeCode],
                shown: "https://<tenant>.example.com/v1/<org>".into(),
            },
        ],
    };

    assert_eq!(server_name(&entry), "my-cool-server-v2");

    // Missing required input.
    let err = build_spec(&entry, "local-1", Tool::ClaudeCode, "srv", &BTreeMap::new()).unwrap_err();
    assert_eq!(err, "Enter API key.");

    // Unknown key.
    let mut vals = BTreeMap::new();
    vals.insert("api_key".into(), "secret".into());
    vals.insert("bogus".into(), "1".into());
    assert!(build_spec(&entry, "local-1", Tool::ClaudeCode, "srv", &vals).is_err());

    // Invalid choice.
    vals.remove("bogus");
    vals.insert("mode".into(), "admin".into());
    assert!(build_spec(&entry, "local-1", Tool::ClaudeCode, "srv", &vals).is_err());

    // Control char rejected.
    vals.insert("mode".into(), "ro".into());
    vals.insert("api_key".into(), "bad\nkey".into());
    assert!(build_spec(&entry, "local-1", Tool::ClaudeCode, "srv", &vals).is_err());

    // Valid local build: empty optional --region and OPTIONAL_VAR omitted; default --mode ro kept.
    vals.insert("api_key".into(), "good-key".into());
    vals.remove("mode");
    let spec = build_spec(&entry, "local-1", Tool::ClaudeCode, "srv", &vals).unwrap();
    assert_eq!(spec.transport, Transport::Stdio);
    assert_eq!(
        spec.args,
        vec![
            ArgInput::Set("-y".into()),
            ArgInput::Set("--mode".into()),
            ArgInput::Set("ro".into()),
        ]
    );
    assert_eq!(spec.env.len(), 1);
    assert_eq!(spec.env[0].key, "API_KEY");
    assert_eq!(spec.env[0].value.as_deref(), Some("good-key"));

    // Tool not supported on remote-1.
    assert!(build_spec(&entry, "remote-1", Tool::Codex, "srv", &BTreeMap::new()).is_err());

    // URL host injection blocked.
    let mut uvals = BTreeMap::new();
    uvals.insert("tenant".into(), "evil.com@".into());
    uvals.insert("org".into(), "a/b".into());
    assert!(build_spec(&entry, "remote-1", Tool::ClaudeCode, "srv", &uvals).is_err());

    // Valid host + percent-encoded path input.
    uvals.insert("tenant".into(), "acme-1".into());
    uvals.insert("org".into(), "my org/1".into());
    let rspec = build_spec(&entry, "remote-1", Tool::ClaudeCode, "srv", &uvals).unwrap();
    assert_eq!(
        rspec.url.as_deref(),
        Some("https://acme-1.example.com/v1/my%20org%2F1")
    );
    assert!(!rspec.url_keep);
}

/// Agents wrap the service's name in words like "official" and "search" (found testing Codex).
#[test]
fn a_rare_name_beats_common_words_and_a_checked_publisher() {
    let remote = |name: &str, title: &str, desc: &str, kind: &str, url: &str| {
        serde_json::json!({
            "server": {"name": name, "title": title, "description": desc, "version": "1",
                "remotes": [{"type": kind, "url": url}]},
            "_meta": {"io.modelcontextprotocol.registry/official": {"status": "active", "isLatest": true}}
        })
    };
    let mut servers = vec![
        remote(
            "microsoftdocs/mcp",
            "Microsoft Learn",
            "Official documentation",
            "sse",
            "https://learn.microsoft.com/api/mcp",
        ),
        remote(
            "com.microsoft/azure",
            "Azure",
            "Microsoft Azure tools",
            "streamable-http",
            "https://azure.dev/mcp",
        ),
        remote("acme/old", "Old", "x", "sse", "https://old.dev/sse"),
    ];
    servers.extend((0..55).map(|n| {
        let url = format!("https://m{n}.dev/mcp");
        remote(
            &format!("io.github.m{n}/x"),
            "Thing",
            "For Microsoft documentation",
            "streamable-http",
            &url,
        )
    }));
    let body = serde_json::to_vec(&serde_json::json!({ "servers": servers })).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let c = Catalogue::new(
        dir.path().join("c.json"),
        dir.path().join("p.json"),
        Box::new(move |_| Ok((200, body.clone()))),
    );
    let found = c
        .search(
            "official Microsoft Learn documentation search connector MCP",
            Some(Tool::Codex),
            5,
        )
        .unwrap();
    assert_eq!(found[0].id, "mcp:microsoftdocs/mcp");
    assert!(
        !found[0].options[0].sse,
        "only an address ending in /sse is the old transport"
    );
    assert!(c.get("mcp:acme/old").unwrap().options[0].sse);
    assert!(c.search("github", None, 5).unwrap().is_empty());
}
