//! Tests of rule-based routing (T-093): matching, globs, resolution order, reviewer and QA
//! overrides, settings and snapshot compatibility, and the engine going through a rule. No real
//! agent: workers are the mock provider.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde_json::json;
use tempfile::TempDir;

use super::engine::OrchestratorState;
use super::model::{AgentState, AgentStatus, Job, StartJobRequest, Task, TaskStatus, WorkerSpec};
use super::review::{ReviewConfig, pick_reviewer_for};
use super::routing::{
    PreviewInput, RouteInfo, RouteRequest, RouteSource, RoutingConfig, RoutingRule, RuleMatch,
    TaskKind, extract_paths, glob_match, preview_with, resolve_route, validate_glob,
};
use super::tools::{AssignTaskInput, execute_hub_tool};
use crate::extensions::roots::Roots;
use crate::providers::Usage;
use crate::store::{AppSettings, RoleKind, validate_settings};
use crate::workspace::git::run_git_ok;

fn spec(id: &str, role: &str, provider: &str, model: &str, kind: Option<RoleKind>) -> WorkerSpec {
    WorkerSpec {
        id: id.into(),
        role: role.into(),
        provider: provider.into(),
        model: model.into(),
        effort: None,
        harness: None,
        tool: None,
        role_kind: kind,
    }
}

fn roster() -> Vec<WorkerSpec> {
    vec![
        spec("be1", "Backend", "claudeCode", "sonnet", None),
        spec("be2", "Backend", "claudeCode", "opus", None),
        spec("ui", "UI builder", "antigravity", "gemini", None),
        spec("rev", "Code reviewer", "anthropicApi", "opus", None),
        spec("qa", "QA checker", "ollama", "qwen", None),
    ]
}

fn agents_of(specs: &[WorkerSpec]) -> Vec<AgentState> {
    specs
        .iter()
        .map(|w| AgentState {
            api_cost_usd: 0.0,
            id: w.id.clone(),
            role: w.role.clone(),
            provider: w.provider.clone(),
            model: w.model.clone(),
            status: AgentStatus::Idle,
            current_task_id: None,
            usage: Usage::default(),
        })
        .collect()
}

fn map_of(specs: &[WorkerSpec]) -> HashMap<String, WorkerSpec> {
    specs.iter().map(|w| (w.id.clone(), w.clone())).collect()
}

fn rule(id: &str, name: &str, when: RuleMatch, agent: Option<&str>) -> RoutingRule {
    RoutingRule {
        id: id.into(),
        name: name.into(),
        enabled: true,
        when,
        agent: agent.map(str::to_string),
        reviewer: None,
        qa: None,
    }
}

fn keywords(words: &[&str]) -> RuleMatch {
    RuleMatch {
        keywords: words.iter().map(|w| w.to_string()).collect(),
        ..RuleMatch::default()
    }
}

fn paths(globs: &[&str]) -> RuleMatch {
    RuleMatch {
        paths: globs.iter().map(|w| w.to_string()).collect(),
        ..RuleMatch::default()
    }
}

fn config(rules: Vec<RoutingRule>) -> RoutingConfig {
    RoutingConfig {
        rules,
        default_agent: None,
    }
}

fn request<'a>(title: &'a str, description: &'a str) -> RouteRequest<'a> {
    RouteRequest {
        title,
        description,
        kind: None,
        role: None,
        agent_id: None,
        files: &[],
        use_rules: true,
    }
}

fn route(config: &RoutingConfig, req: &RouteRequest<'_>) -> Result<super::routing::Route, String> {
    let specs = roster();
    resolve_route(config, &agents_of(&specs), &map_of(&specs), req)
}

fn route_id(config: &RoutingConfig, title: &str, description: &str) -> String {
    route(config, &request(title, description))
        .unwrap()
        .agent_id
}

// ---- Globs ----------------------------------------------------------------------------------

#[test]
fn glob_star_stays_in_one_folder() {
    assert!(glob_match("src/*.rs", "src/main.rs"));
    assert!(!glob_match("src/*.rs", "src/auth/login.rs"));
    assert!(glob_match("src/a*c.rs", "src/abc.rs"));
    assert!(glob_match("src/a*c.rs", "src/ac.rs"));
    assert!(!glob_match("src/a*c.rs", "src/abd.rs"));
}

#[test]
fn glob_double_star_spans_folders_and_may_be_empty() {
    assert!(glob_match("src/**", "src/a/b/c.rs"));
    assert!(glob_match("src/**/*.rs", "src/c.rs"));
    assert!(glob_match("src/**/*.rs", "src/a/b/c.rs"));
    assert!(glob_match("**/login.rs", "src/auth/login.rs"));
    assert!(glob_match("**/login.rs", "login.rs"));
    assert!(!glob_match("src/**/*.rs", "lib/a.rs"));
    assert!(glob_match("src/**/auth/**/*.ts", "src/x/auth/y/z.ts"));
}

#[test]
fn glob_question_mark_is_one_character() {
    assert!(glob_match("src/?.rs", "src/a.rs"));
    assert!(!glob_match("src/?.rs", "src/ab.rs"));
    assert!(!glob_match("src/?.rs", "src/.rs"));
}

#[test]
fn glob_normalises_windows_paths_and_case() {
    assert!(glob_match("src/auth/**", "src\\auth\\Login.rs"));
    assert!(glob_match("src\\auth\\**", "src/auth/login.rs"));
    assert!(glob_match("SRC/Auth/**", "src/auth/login.rs"));
    assert!(glob_match("src/**", "./src/a.rs"));
}

#[test]
fn glob_bare_names_directories_and_trailing_slash() {
    // No slash: the file name at any depth.
    assert!(glob_match("*.md", "docs/guide/intro.md"));
    assert!(glob_match("Cargo.toml", "src-tauri/Cargo.toml"));
    assert!(!glob_match("*.md", "docs/guide/intro.rs"));
    // A plain folder covers what is under it.
    assert!(glob_match("src/auth", "src/auth/login.rs"));
    assert!(!glob_match("src/auth", "src/authors/a.rs"));
    assert!(glob_match("src/auth/", "src/auth/login.rs"));
}

#[test]
fn glob_validation_rejects_bad_patterns() {
    assert!(validate_glob("src/**/*.rs").is_ok());
    assert!(validate_glob("").is_err());
    assert!(validate_glob("   ").is_err());
    assert!(validate_glob("src/[ab].rs").is_err());
    assert!(validate_glob("src/{a,b}.rs").is_err());
    assert!(validate_glob("src/a**b").is_err());
    assert!(validate_glob("../secrets").is_err());
    assert!(validate_glob("**/**/a/**/b/**/c/**/d").is_err());
    assert!(validate_glob(&"a".repeat(500)).is_err());
}

// ---- Path extraction ------------------------------------------------------------------------

#[test]
fn paths_are_extracted_from_descriptions() {
    let found = extract_paths(
        "Fix the bug in `src/auth/login.ts:42` and update README.md. See https://example.com/a/b.html, \
         then edit (docs\\guide.md) and Cargo.lock; version 1.2 stays out.",
    );
    assert!(
        found.contains(&"src/auth/login.ts".to_string()),
        "{found:?}"
    );
    assert!(found.contains(&"readme.md".to_string()), "{found:?}");
    assert!(found.contains(&"docs/guide.md".to_string()), "{found:?}");
    assert!(found.contains(&"cargo.lock".to_string()), "{found:?}");
    assert!(
        !found.iter().any(|p| p.contains("example.com")),
        "{found:?}"
    );
    assert!(!found.iter().any(|p| p == "1.2"), "{found:?}");
}

#[test]
fn description_paths_feed_path_rules() {
    let cfg = config(vec![rule(
        "r1",
        "Auth",
        paths(&["src/auth/**"]),
        Some("ui"),
    )]);
    let routed = route(&cfg, &request("Fix it", "Touch src/auth/token.rs please")).unwrap();
    assert_eq!(routed.agent_id, "ui");
    assert_eq!(routed.info.reason, "matched path src/auth/**");
}

#[test]
fn declared_files_match_path_rules() {
    let cfg = config(vec![rule("r1", "Docs", paths(&["docs/**"]), Some("ui"))]);
    let files = vec!["docs\\a.md".to_string()];
    let req = RouteRequest {
        files: &files,
        ..request("t", "d")
    };
    assert_eq!(route(&cfg, &req).unwrap().agent_id, "ui");
}

// ---- Matching -------------------------------------------------------------------------------

#[test]
fn first_matching_rule_wins_and_order_matters() {
    let a = rule("a", "A", keywords(&["login"]), Some("ui"));
    let b = rule("b", "B", keywords(&["login"]), Some("be2"));
    assert_eq!(
        route_id(&config(vec![a.clone(), b.clone()]), "Login page", "x"),
        "ui"
    );
    assert_eq!(route_id(&config(vec![b, a]), "Login page", "x"), "be2");
}

#[test]
fn disabled_rules_are_skipped() {
    let mut off = rule("a", "A", keywords(&["login"]), Some("ui"));
    off.enabled = false;
    let on = rule("b", "B", keywords(&["login"]), Some("be2"));
    assert_eq!(route_id(&config(vec![off, on]), "Login page", "x"), "be2");
}

#[test]
fn lists_are_anded_and_entries_are_ored() {
    let when = RuleMatch {
        kinds: vec![TaskKind::Bugfix, TaskKind::Test],
        keywords: vec!["login".into(), "signup".into()],
        paths: vec!["src/**".into(), "tests/**".into()],
        roles: vec![],
    };
    let cfg = config(vec![rule("a", "A", when, Some("ui"))]);
    let hit = |kind: Option<TaskKind>, title: &str, desc: &str| {
        let req = RouteRequest {
            kind,
            ..request(title, desc)
        };
        route(&cfg, &req).unwrap().info.source == RouteSource::Rule
    };
    assert!(hit(Some(TaskKind::Bugfix), "signup crash", "in src/a.rs"));
    assert!(hit(Some(TaskKind::Test), "login", "in tests/a.rs"));
    // One list failing is enough to miss.
    assert!(!hit(Some(TaskKind::Feature), "login", "in src/a.rs"));
    assert!(!hit(None, "login", "in src/a.rs"));
    assert!(!hit(Some(TaskKind::Bugfix), "billing", "in src/a.rs"));
    assert!(!hit(Some(TaskKind::Bugfix), "login", "in lib/a.rs"));
}

#[test]
fn keywords_ignore_case_and_search_title_and_description() {
    let cfg = config(vec![rule("a", "A", keywords(&["OAuth"]), Some("ui"))]);
    assert_eq!(route_id(&cfg, "Add OAUTH", "x"), "ui");
    assert_eq!(route_id(&cfg, "t", "uses oauth2 flow"), "ui");
    let miss = route(&cfg, &request("t", "plain password")).unwrap();
    assert_eq!(miss.info.source, RouteSource::Default);
    // Blank keywords never match.
    let blank = config(vec![rule("a", "A", keywords(&["  "]), Some("ui"))]);
    assert_eq!(
        route(&blank, &request("t", "d")).unwrap().info.source,
        RouteSource::Default
    );
}

#[test]
fn kinds_and_roles_match() {
    let when = RuleMatch {
        kinds: vec![TaskKind::Docs],
        ..RuleMatch::default()
    };
    let cfg = config(vec![rule("a", "Docs", when, Some("ui"))]);
    let req = RouteRequest {
        kind: Some(TaskKind::Docs),
        ..request("t", "d")
    };
    let routed = route(&cfg, &req).unwrap();
    assert_eq!(routed.agent_id, "ui");
    assert_eq!(routed.info.reason, "matched kind docs");

    // A given `role` routes explicitly, so a role rule only adds what it sets besides the
    // writer: here the reviewer.
    let when = RuleMatch {
        roles: vec!["Backend".into()],
        ..RuleMatch::default()
    };
    let mut by_role = rule("b", "Backend review", when, None);
    by_role.reviewer = Some("rev".into());
    let cfg = config(vec![by_role]);
    let req = RouteRequest {
        role: Some("backend"),
        ..request("t", "d")
    };
    let routed = route(&cfg, &req).unwrap();
    assert_eq!(routed.agent_id, "be1");
    assert_eq!(routed.info.source, RouteSource::Explicit);
    assert_eq!(routed.info.reviewer.as_deref(), Some("rev"));
    assert_eq!(routed.info.rule_name.as_deref(), Some("Backend review"));
    // Without a role the rule does not match.
    let plain = route(&cfg, &request("t", "d")).unwrap();
    assert_eq!(plain.info.reviewer, None);
    assert_eq!(plain.info.rule_name, None);
}

#[test]
fn a_rule_with_empty_lists_matches_everything() {
    let cfg = config(vec![rule("a", "All", RuleMatch::default(), Some("ui"))]);
    let routed = route(&cfg, &request("anything", "at all")).unwrap();
    assert_eq!(routed.agent_id, "ui");
    assert_eq!(routed.info.reason, "catch-all rule");
}

#[test]
fn unknown_kind_strings_are_ignored() {
    let parsed: AssignTaskInput = serde_json::from_value(json!({
        "title": "t", "description": "d", "kind": "mystery", "files": ["a.rs"]
    }))
    .unwrap();
    assert_eq!(parsed.kind, None);
    assert_eq!(parsed.files, vec!["a.rs".to_string()]);
    let known: AssignTaskInput = serde_json::from_value(json!({
        "title": "t", "description": "d", "kind": "Bugfix"
    }))
    .unwrap();
    assert_eq!(known.kind, Some(TaskKind::Bugfix));
    let numeric: AssignTaskInput =
        serde_json::from_value(json!({ "title": "t", "description": "d", "kind": 5 })).unwrap();
    assert_eq!(numeric.kind, None);
}

// ---- Resolution order -----------------------------------------------------------------------

#[test]
fn default_fallback_is_the_first_idle_writer_or_the_default_agent() {
    let cfg = config(vec![rule("a", "A", keywords(&["login"]), Some("ui"))]);
    let routed = route(&cfg, &request("billing", "x")).unwrap();
    assert_eq!(routed.agent_id, "be1");
    assert_eq!(routed.info.source, RouteSource::Default);
    assert_eq!(routed.info.reason, "default: first idle writer");

    let cfg = RoutingConfig {
        default_agent: Some("UI builder".into()),
        ..cfg
    };
    let routed = route(&cfg, &request("billing", "x")).unwrap();
    assert_eq!(routed.agent_id, "ui");
    assert_eq!(routed.info.source, RouteSource::Default);
    assert_eq!(routed.info.reason, "default agent 'UI builder'");
}

#[test]
fn explicit_agent_id_beats_rules() {
    let cfg = config(vec![rule("a", "A", keywords(&["login"]), Some("ui"))]);
    let req = RouteRequest {
        agent_id: Some("be2"),
        ..request("login", "x")
    };
    let routed = route(&cfg, &req).unwrap();
    assert_eq!(routed.agent_id, "be2");
    assert_eq!(routed.info.source, RouteSource::Explicit);
    assert_eq!(routed.info.reason, "agentId given by the orchestrator");
    assert_eq!(routed.info.rule_name, None);
}

#[test]
fn explicit_role_beats_rules() {
    let cfg = config(vec![rule("a", "A", keywords(&["login"]), Some("ui"))]);
    let req = RouteRequest {
        role: Some("backend"),
        ..request("login", "x")
    };
    let routed = route(&cfg, &req).unwrap();
    assert_eq!(routed.agent_id, "be1");
    assert_eq!(routed.info.source, RouteSource::Explicit);
}

#[test]
fn blank_agent_id_and_role_count_as_missing() {
    let cfg = config(vec![rule("a", "A", keywords(&["login"]), Some("ui"))]);
    let req = RouteRequest {
        agent_id: Some(" "),
        role: Some(""),
        ..request("login", "x")
    };
    assert_eq!(route(&cfg, &req).unwrap().info.source, RouteSource::Rule);
}

#[test]
fn rules_off_goes_to_the_first_idle_writer() {
    let cfg = RoutingConfig {
        default_agent: Some("ui".into()),
        ..config(vec![rule("a", "A", keywords(&["login"]), Some("ui"))])
    };
    let req = RouteRequest {
        use_rules: false,
        ..request("login", "x")
    };
    let routed = route(&cfg, &req).unwrap();
    assert_eq!(routed.agent_id, "be1");
    assert_eq!(routed.info.source, RouteSource::Default);
}

#[test]
fn a_busy_rule_target_is_an_error_naming_the_rule() {
    let cfg = config(vec![
        rule("a", "Login owner", keywords(&["login"]), Some("ui")),
        rule("b", "Backup", keywords(&["login"]), Some("be2")),
    ]);
    let specs = roster();
    let mut agents = agents_of(&specs);
    agents[2].status = AgentStatus::Running;
    let err = resolve_route(&cfg, &agents, &map_of(&specs), &request("login", "x")).unwrap_err();
    assert!(err.contains("Login owner"), "{err}");
    assert!(err.contains("busy"), "{err}");
}

#[test]
fn an_unknown_rule_target_is_an_error_naming_the_rule() {
    let cfg = config(vec![rule(
        "a",
        "Ghost rule",
        keywords(&["x"]),
        Some("nobody"),
    )]);
    let err = route(&cfg, &request("x", "d")).unwrap_err();
    assert!(
        err.contains("Ghost rule") && err.contains("nobody"),
        "{err}"
    );
}

#[test]
fn a_rule_cannot_target_a_reviewer_or_qa_agent() {
    for target in ["rev", "qa"] {
        let cfg = config(vec![rule("a", "Bad", keywords(&["x"]), Some(target))]);
        let err = route(&cfg, &request("x", "d")).unwrap_err();
        assert!(
            err.contains("Bad") && err.contains("does not take"),
            "{err}"
        );
    }
    // By role text too: nobody who takes tasks has it.
    let cfg = config(vec![rule(
        "a",
        "Bad",
        keywords(&["x"]),
        Some("Code reviewer"),
    )]);
    let err = route(&cfg, &request("x", "d")).unwrap_err();
    assert!(err.contains("Bad"), "{err}");
}

#[test]
fn a_busy_default_agent_is_an_error() {
    let cfg = RoutingConfig {
        default_agent: Some("ui".into()),
        rules: vec![],
    };
    let specs = roster();
    let mut agents = agents_of(&specs);
    agents[2].status = AgentStatus::Running;
    let err = resolve_route(&cfg, &agents, &map_of(&specs), &request("x", "d")).unwrap_err();
    assert!(err.contains("default agent"), "{err}");
}

// ---- Reviewer and QA ------------------------------------------------------------------------

fn info_with(reviewer: Option<&str>, qa: Option<&str>) -> RouteInfo {
    RouteInfo {
        source: RouteSource::Rule,
        rule_id: Some("r".into()),
        rule_name: Some("Auth".into()),
        reason: "matched keyword 'auth'".into(),
        reviewer: reviewer.map(str::to_string),
        qa: qa.map(str::to_string),
    }
}

#[test]
fn reviewer_override_replaces_the_job_reviewer() {
    let mut specs = roster();
    specs.push(spec(
        "rev2",
        "Security reviewer",
        "openai",
        "gpt",
        Some(RoleKind::Reviewer),
    ));
    let agents = agents_of(&specs);
    let map = map_of(&specs);
    let writer = Some(("claudeCode", "sonnet"));
    let job = ReviewConfig::default();
    // No override: the first reviewer in roster order.
    let first = pick_reviewer_for(&agents, &map, &job, None, writer).unwrap();
    assert_eq!(first.id, "rev");
    // The rule names another one by id and by role.
    let by_id = pick_reviewer_for(
        &agents,
        &map,
        &job,
        Some(&info_with(Some("rev2"), None)),
        writer,
    )
    .unwrap();
    assert_eq!(by_id.id, "rev2");
    let by_role = pick_reviewer_for(
        &agents,
        &map,
        &job,
        Some(&info_with(Some("security reviewer"), None)),
        writer,
    )
    .unwrap();
    assert_eq!(by_role.id, "rev2");
    // Empty means the job's own choice.
    let blank = pick_reviewer_for(
        &agents,
        &map,
        &job,
        Some(&info_with(Some(" "), None)),
        writer,
    )
    .unwrap();
    assert_eq!(blank.id, "rev");
}

#[test]
fn reviewer_override_on_the_writers_provider_is_still_refused() {
    let specs = roster();
    let agents = agents_of(&specs);
    let map = map_of(&specs);
    // The rule asks for be2, which runs on the writer's provider and model.
    let err = pick_reviewer_for(
        &agents,
        &map,
        &ReviewConfig::default(),
        Some(&info_with(Some("be1"), None)),
        Some(("claudeCode", "sonnet")),
    )
    .unwrap_err();
    assert!(err.contains("different provider"), "{err}");
    assert!(err.contains("Auth"), "{err}");
    // Same provider with another model is allowed.
    let ok = pick_reviewer_for(
        &agents,
        &map,
        &ReviewConfig::default(),
        Some(&info_with(Some("be2"), None)),
        Some(("claudeCode", "sonnet")),
    )
    .unwrap();
    assert_eq!(ok.id, "be2");
    // An unknown reviewer is an error, not a quiet fall-back to the job's reviewer.
    let err = pick_reviewer_for(
        &agents,
        &map,
        &ReviewConfig::default(),
        Some(&info_with(Some("ghost"), None)),
        Some(("claudeCode", "sonnet")),
    )
    .unwrap_err();
    assert!(err.contains("ghost"), "{err}");
}

#[test]
fn a_rule_that_only_sets_reviewer_and_qa_leaves_the_writer_alone() {
    let mut r = rule("a", "Auth review", keywords(&["auth"]), None);
    r.reviewer = Some("rev".into());
    r.qa = Some("qa".into());
    let cfg = config(vec![r]);
    let routed = route(&cfg, &request("auth fix", "x")).unwrap();
    assert_eq!(routed.agent_id, "be1");
    assert_eq!(routed.info.source, RouteSource::Default);
    assert_eq!(routed.info.reviewer.as_deref(), Some("rev"));
    assert_eq!(routed.info.qa.as_deref(), Some("qa"));
    assert_eq!(routed.info.rule_name.as_deref(), Some("Auth review"));
    // An explicit agent keeps its choice and still gets the rule's reviewer.
    let req = RouteRequest {
        agent_id: Some("ui"),
        ..request("auth fix", "x")
    };
    let routed = route(&cfg, &req).unwrap();
    assert_eq!(routed.agent_id, "ui");
    assert_eq!(routed.info.source, RouteSource::Explicit);
    assert_eq!(routed.info.reviewer.as_deref(), Some("rev"));
}

#[test]
fn preview_and_engine_use_the_same_function() {
    let mut r = rule("a", "Auth", keywords(&["auth"]), Some("ui"));
    r.reviewer = Some("rev".into());
    r.qa = Some("qa".into());
    let cfg = config(vec![r]);
    let specs = roster();
    let agents = agents_of(&specs);
    let map = map_of(&specs);
    let req = request("Auth bug", "d");
    let direct = resolve_route(&cfg, &agents, &map, &req).unwrap();
    let preview = preview_with(&cfg, &agents, &map, &ReviewConfig::default(), &req, false).unwrap();
    assert_eq!(preview.agent_id, direct.agent_id);
    assert_eq!(preview.source, direct.info.source);
    assert_eq!(preview.reason, direct.info.reason);
    assert_eq!(preview.rule_name, direct.info.rule_name);
    assert_eq!(preview.agent_name, "UI builder");
    assert_eq!(preview.provider, "antigravity");
    assert_eq!(
        preview.reviewer.as_ref().map(|r| r.id.as_str()),
        Some("rev")
    );
    assert_eq!(preview.qa.as_ref().map(|r| r.id.as_str()), Some("qa"));
    assert!(preview.warnings.is_empty(), "{:?}", preview.warnings);
}

#[test]
fn preview_ignores_busy_but_reports_it_for_a_job() {
    let cfg = config(vec![rule("a", "A", keywords(&["x"]), Some("ui"))]);
    let specs = roster();
    let mut agents = agents_of(&specs);
    agents[2].status = AgentStatus::Running;
    let map = map_of(&specs);
    let req = request("x", "d");
    let quiet = preview_with(&cfg, &agents, &map, &ReviewConfig::default(), &req, false).unwrap();
    assert_eq!(quiet.agent_id, "ui");
    assert!(quiet.warnings.is_empty());
    let loud = preview_with(&cfg, &agents, &map, &ReviewConfig::default(), &req, true).unwrap();
    assert!(
        loud.warnings.iter().any(|w| w.contains("busy")),
        "{:?}",
        loud.warnings
    );
}

#[test]
fn preview_warns_when_the_reviewer_shares_the_writers_provider() {
    let mut r = rule("a", "Same provider", keywords(&["x"]), Some("be1"));
    r.reviewer = Some("be1".into());
    let specs = roster();
    let preview = preview_with(
        &config(vec![r]),
        &agents_of(&specs),
        &map_of(&specs),
        &ReviewConfig::default(),
        &request("x", "d"),
        false,
    )
    .unwrap();
    assert!(preview.reviewer.is_none());
    assert!(
        preview
            .warnings
            .iter()
            .any(|w| w.contains("different provider")),
        "{:?}",
        preview.warnings
    );
}

#[test]
fn preview_input_reads_camel_case_and_lenient_kind() {
    let input: PreviewInput = serde_json::from_value(json!({
        "title": "t", "kind": "nope", "jobId": "job-1", "files": ["a"],
        "workers": [{ "id": "w", "role": "R", "provider": "mock", "model": "m" }]
    }))
    .unwrap();
    assert_eq!(input.kind, None);
    assert_eq!(input.job_id.as_deref(), Some("job-1"));
    assert_eq!(input.workers.len(), 1);
}

// ---- Settings and snapshots -----------------------------------------------------------------

#[test]
fn old_settings_files_load_without_routing() {
    let old: AppSettings = serde_json::from_str(r#"{ "theme": "dark" }"#).unwrap();
    assert!(old.routing.rules.is_empty());
    assert_eq!(old.routing.default_agent, None);
    validate_settings(&old).unwrap();
}

#[test]
fn routing_settings_roundtrip_and_apply_defaults() {
    let loaded: AppSettings = serde_json::from_str(
        r#"{ "routing": { "rules": [ { "id": "r1", "name": "Auth", "when": { "keywords": ["login"] }, "agent": "ui" } ] } }"#,
    )
    .unwrap();
    let rule = &loaded.routing.rules[0];
    assert!(rule.enabled, "enabled defaults to on");
    assert!(rule.when.kinds.is_empty() && rule.when.paths.is_empty());
    assert_eq!(rule.reviewer, None);
    let wire = serde_json::to_value(&loaded).unwrap();
    let back: AppSettings = serde_json::from_value(wire).unwrap();
    assert_eq!(back.routing, loaded.routing);
}

#[test]
fn old_task_snapshots_load_without_routed_by() {
    let task = Task {
        api_cost_usd: 0.0,
        id: "task-1".into(),
        title: "t".into(),
        description: "d".into(),
        assignee_id: "w".into(),
        assignee_role: "R".into(),
        status: TaskStatus::Done,
        branch: None,
        worktree_path: None,
        summary: None,
        review_note: None,
        merged_commit: None,
        usage: Usage::default(),
        blocked: None,
        routed_by: Some(info_with(Some("rev"), None)),
        held: false,
        takeoverable: false,
        ended_at: None,
        created_at: 1,
        updated_at: 1,
    };
    let mut wire = serde_json::to_value(&task).unwrap();
    assert_eq!(wire["routedBy"]["source"], "rule");
    assert_eq!(wire["routedBy"]["ruleName"], "Auth");
    wire.as_object_mut().unwrap().remove("routedBy");
    let old: Task = serde_json::from_value(wire).unwrap();
    assert_eq!(old.routed_by, None);
    // A job holding such a task loads too.
    let job_wire = json!({
        "id": "job-1", "title": "t", "goal": "g", "repoPath": "r", "jobBranch": "b",
        "status": "completed", "rosterName": null, "orchestratorModel": "m",
        "tasks": [serde_json::to_value(&old).unwrap()], "agents": [],
        "totalUsage": serde_json::to_value(Usage::default()).unwrap(),
        "summary": null, "error": null, "chatId": null, "createdAt": 1, "updatedAt": 1
    });
    let job: Job = serde_json::from_value(job_wire).unwrap();
    assert_eq!(job.tasks[0].routed_by, None);
}

fn valid_rule(id: &str) -> RoutingRule {
    rule(id, "Rule", keywords(&["login"]), Some("ui"))
}

fn settings_with(rules: Vec<RoutingRule>) -> AppSettings {
    AppSettings {
        routing: config(rules),
        ..AppSettings::default()
    }
}

#[test]
fn validate_settings_accepts_good_rules_and_rejects_bad_ones() {
    validate_settings(&settings_with(vec![valid_rule("a"), valid_rule("b")])).unwrap();

    let reject = |rules: Vec<RoutingRule>, why: &str| {
        let err = validate_settings(&settings_with(rules)).unwrap_err();
        assert!(err.to_lowercase().contains(why), "{why}: {err}");
    };
    let mut blank = valid_rule("a");
    blank.name = "  ".into();
    reject(vec![blank], "name");
    reject(vec![valid_rule("a"), valid_rule("a")], "duplicate");
    reject(vec![valid_rule("bad id!")], "id");
    reject(vec![valid_rule("")], "id");
    let mut long = valid_rule("a");
    long.name = "n".repeat(200);
    reject(vec![long], "too long");
    let mut glob = valid_rule("a");
    glob.when.paths = vec!["src/[x].rs".into()];
    reject(vec![glob], "pattern");
    let mut word = valid_rule("a");
    word.when.keywords = vec![String::new()];
    reject(vec![word], "keyword");
    let mut many = valid_rule("a");
    many.when.keywords = (0..30).map(|i| format!("k{i}")).collect();
    reject(vec![many], "more than");
    let mut target = valid_rule("a");
    target.agent = Some("x".repeat(300));
    reject(vec![target], "too long");
    let mut ctrl = valid_rule("a");
    ctrl.reviewer = Some("a\nb".into());
    reject(vec![ctrl], "control");

    let too_many: Vec<RoutingRule> = (0..51).map(|i| valid_rule(&format!("r{i}"))).collect();
    reject(too_many, "at most");
    let fifty: Vec<RoutingRule> = (0..50).map(|i| valid_rule(&format!("r{i}"))).collect();
    validate_settings(&settings_with(fifty)).unwrap();

    let mut bad_default = settings_with(vec![]);
    bad_default.routing.default_agent = Some("  ".into());
    assert!(validate_settings(&bad_default).is_err());
}

// ---- Engine ---------------------------------------------------------------------------------

fn init_repo(tmp: &TempDir) -> PathBuf {
    let repo = tmp.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    run_git_ok(&repo, ["init", "-b", "main"]).unwrap();
    run_git_ok(&repo, ["config", "user.name", "Test Owner"]).unwrap();
    run_git_ok(&repo, ["config", "user.email", "owner@example.com"]).unwrap();
    std::fs::write(repo.join("README.md"), "# Sample\n").unwrap();
    run_git_ok(&repo, ["add", "README.md"]).unwrap();
    run_git_ok(&repo, ["commit", "-m", "initial commit"]).unwrap();
    repo
}

fn engine_job(cfg: RoutingConfig) -> (TempDir, OrchestratorState, String) {
    let tmp = TempDir::new().unwrap();
    let repo = init_repo(&tmp);
    let home = tmp.path().join("home");
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let state =
        OrchestratorState::with_worktrees_root(Roots::new(home), data, tmp.path().join("wt"));
    let live = Arc::new(std::sync::Mutex::new(cfg));
    {
        let live = Arc::clone(&live);
        state.set_routing_source(Arc::new(move || live.lock().unwrap().clone()));
    }
    let job = state
        .create_job(
            StartJobRequest {
                title: Some("Routing".into()),
                goal: "Route things".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                workers: vec![
                    spec("w1", "Builder", "mock", "m1", None),
                    spec("w2", "Specialist", "mock", "m2", None),
                ],
                auto_run: Some(false),
                review: Some(false),
                qa: Some(false),
                ..Default::default()
            },
            Arc::new(|_| {}),
        )
        .unwrap();
    (tmp, state, job.id)
}

fn finish(state: &OrchestratorState, job_id: &str, task: &Task) -> Task {
    state
        .wait_for_task(job_id, &task.id, Duration::from_secs(30))
        .unwrap()
}

#[test]
fn assign_task_without_an_agent_goes_through_a_rule_and_records_it() {
    let (_tmp, state, job_id) = engine_job(config(vec![rule(
        "login",
        "Login work",
        keywords(&["login"]),
        Some("w2"),
    )]));

    // A rule match: no agentId, no role.
    let routed = state
        .assign_task(
            &job_id,
            AssignTaskInput {
                title: "Build the login form".into(),
                description: "Add a form".into(),
                ..AssignTaskInput::default()
            },
        )
        .unwrap();
    assert_eq!(routed.assignee_id, "w2");
    let info = routed.routed_by.clone().expect("route recorded");
    assert_eq!(info.source, RouteSource::Rule);
    assert_eq!(info.rule_id.as_deref(), Some("login"));
    assert_eq!(info.rule_name.as_deref(), Some("Login work"));
    assert_eq!(info.reason, "matched keyword 'login'");
    finish(&state, &job_id, &routed);

    // No match: the default, which is the first idle writer.
    let fallback = state
        .assign_task(
            &job_id,
            AssignTaskInput {
                title: "Write the billing report".into(),
                description: "Numbers".into(),
                ..AssignTaskInput::default()
            },
        )
        .unwrap();
    assert_eq!(fallback.assignee_id, "w1");
    let info = fallback.routed_by.clone().unwrap();
    assert_eq!(info.source, RouteSource::Default);
    assert_eq!(info.rule_name, None);
    finish(&state, &job_id, &fallback);

    // The orchestrator names the agent through the hub tool: explicit beats the rule.
    let explicit = execute_hub_tool(
        &state,
        &job_id,
        "assign_task",
        json!({ "title": "Login again", "description": "d", "agentId": "w1", "kind": "invented" }),
    )
    .unwrap();
    assert_eq!(explicit["assigneeId"], "w1");
    assert_eq!(explicit["routedBy"]["source"], "explicit");
    let task_id = explicit["id"].as_str().unwrap().to_string();
    state
        .wait_for_task(&job_id, &task_id, Duration::from_secs(30))
        .unwrap();

    // The route is saved with the job.
    let job = state.get_job(&job_id).unwrap();
    assert_eq!(job.tasks.len(), 3);
    assert!(job.tasks.iter().all(|t| t.routed_by.is_some()));
}

#[test]
fn a_busy_rule_target_fails_assign_task_and_names_the_rule() {
    let (_tmp, state, job_id) = engine_job(config(vec![rule(
        "slow",
        "Slow lane",
        RuleMatch::default(),
        Some("w2"),
    )]));
    // The mock worker paces its reply by the number of words, so a long description keeps w2
    // busy while the second task is assigned.
    let long = vec!["word"; 120].join(" ");
    let first = state
        .assign_task(
            &job_id,
            AssignTaskInput {
                title: "one".into(),
                description: long,
                ..AssignTaskInput::default()
            },
        )
        .unwrap();
    assert_eq!(first.assignee_id, "w2");
    let err = state
        .assign_task(
            &job_id,
            AssignTaskInput {
                title: "two".into(),
                description: "d".into(),
                ..AssignTaskInput::default()
            },
        )
        .unwrap_err();
    assert!(err.contains("Slow lane") && err.contains("busy"), "{err}");
    // The failed call left no task behind.
    assert_eq!(state.get_job(&job_id).unwrap().tasks.len(), 1);
    state.cancel_job(&job_id).unwrap();
}

#[test]
fn rules_are_read_live_at_assign_time() {
    let tmp = TempDir::new().unwrap();
    let repo = init_repo(&tmp);
    let home = tmp.path().join("home");
    let data = tmp.path().join("data");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&data).unwrap();
    let state =
        OrchestratorState::with_worktrees_root(Roots::new(home), data, tmp.path().join("wt"));
    let live = Arc::new(std::sync::Mutex::new(RoutingConfig::default()));
    {
        let live = Arc::clone(&live);
        state.set_routing_source(Arc::new(move || live.lock().unwrap().clone()));
    }
    let job = state
        .create_job(
            StartJobRequest {
                goal: "g".into(),
                repo_path: repo.to_string_lossy().into_owned(),
                workers: vec![
                    spec("w1", "Builder", "mock", "m1", None),
                    spec("w2", "Specialist", "mock", "m2", None),
                ],
                auto_run: Some(false),
                review: Some(false),
                qa: Some(false),
                ..Default::default()
            },
            Arc::new(|_| {}),
        )
        .unwrap();
    let assign = |title: &str| {
        let task = state
            .assign_task(
                &job.id,
                AssignTaskInput {
                    title: title.into(),
                    description: "d".into(),
                    ..AssignTaskInput::default()
                },
            )
            .unwrap();
        finish(&state, &job.id, &task);
        task.assignee_id
    };
    assert_eq!(assign("login one"), "w1");
    *live.lock().unwrap() = config(vec![rule("a", "A", keywords(&["login"]), Some("w2"))]);
    assert_eq!(assign("login two"), "w2");
}
