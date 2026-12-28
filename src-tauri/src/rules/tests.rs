use super::*;
use std::fs;

struct World {
    _dir: tempfile::TempDir,
    home: PathBuf,
    repo: PathBuf,
}

/// A home folder with a global rules file, and a repository inside it.
fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let repo = home.join("code/app");
    fs::create_dir_all(repo.join(".git")).unwrap();
    fs::create_dir_all(home.join(".claude")).unwrap();
    fs::write(home.join(".claude/CLAUDE.md"), "GLOBAL").unwrap();
    World {
        _dir: dir,
        home,
        repo,
    }
}

fn settings(w: &World) -> RulesSettings {
    RulesSettings {
        global_file: Some(w.home.join(".claude/CLAUDE.md").display().to_string()),
        extra: "EXTRA".into(),
        project_files: true,
    }
}

fn states(set: &RuleSet) -> Vec<(String, String)> {
    set.sources
        .iter()
        .map(|s| (s.label.clone(), s.state.clone()))
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

#[test]
fn every_agent_gets_every_rule_once() {
    let w = world();
    fs::write(w.repo.join("CLAUDE.md"), "PROJECT-C").unwrap();
    fs::write(w.repo.join("AGENTS.md"), "PROJECT-A").unwrap();
    let all = ["GLOBAL", "EXTRA", "PROJECT-A", "PROJECT-C"];
    for (loads, own) in [
        (Loads::Nothing, vec![]),
        (Loads::Claude, vec!["GLOBAL", "PROJECT-C"]),
        (Loads::Codex, vec!["PROJECT-A"]),
        (Loads::Antigravity, vec!["PROJECT-A"]),
    ] {
        let set = collect(&settings(&w), &w.home, &w.repo, loads, Audience::Main);
        for rule in all {
            // Sent by the hub exactly when the CLI doesn't load it.
            assert_eq!(
                set.text.contains(rule),
                !own.contains(&rule),
                "{loads:?} {rule}"
            );
        }
        assert_eq!(set.sources.len(), 4, "{loads:?}");
    }
    let set = collect(
        &settings(&w),
        &w.home,
        &w.repo,
        Loads::Nothing,
        Audience::Main,
    );
    assert!(
        set.text.find("GLOBAL") < set.text.find("PROJECT-A"),
        "global first"
    );
}

#[test]
fn a_gemini_only_project_reaches_every_tool() {
    let w = world();
    fs::write(w.repo.join("GEMINI.md"), "BRITISH").unwrap();
    let s = RulesSettings::default();
    let claude = collect(&s, &w.home, &w.repo, Loads::Claude, Audience::Main);
    assert!(claude.text.contains("BRITISH"));
    let gemini = collect(&s, &w.home, &w.repo, Loads::Antigravity, Audience::Main);
    assert_eq!(gemini.text, "");
    assert_eq!(states(&gemini), pairs(&[("GEMINI.md", "native")]));
}

#[test]
fn folders_down_to_the_chats_own_are_read_and_the_home_folder_is_not_a_project() {
    let w = world();
    let sub = w.repo.join("web");
    fs::create_dir_all(&sub).unwrap();
    fs::write(w.repo.join("CLAUDE.md"), "ROOT").unwrap();
    fs::write(sub.join("CLAUDE.md"), "WEB").unwrap();
    fs::write(w.home.join("CLAUDE.md"), "HOME").unwrap();
    let s = RulesSettings::default();
    let set = collect(&s, &w.home, &sub, Loads::Nothing, Audience::Main);
    assert_eq!(
        states(&set),
        pairs(&[("CLAUDE.md", "sent"), ("web/CLAUDE.md", "sent")])
    );
    assert!(
        collect(&s, &w.home, &w.home, Loads::Nothing, Audience::Main)
            .sources
            .is_empty()
    );
}

#[test]
fn problems_are_listed_and_repeats_sent_once() {
    let w = world();
    fs::write(w.repo.join("AGENTS.md"), "SAME").unwrap();
    fs::write(w.repo.join("CLAUDE.md"), "SAME\n").unwrap();
    fs::write(w.repo.join("GEMINI.md"), [0xff, 0xfe, 0x00]).unwrap();
    let mut s = settings(&w);
    s.global_file = Some(w.home.join("gone.md").display().to_string());
    s.extra = "  ".into();
    let set = collect(&s, &w.home, &w.repo, Loads::Nothing, Audience::Main);
    assert_eq!(
        states(&set),
        pairs(&[
            ("~/gone.md", "missing"),
            ("AGENTS.md", "sent"),
            ("CLAUDE.md", "same"),
            ("GEMINI.md", "unreadable"),
        ])
    );
    assert_eq!(set.text.matches("SAME").count(), 1);
    s.project_files = false;
    let set = collect(&s, &w.home, &w.repo, Loads::Nothing, Audience::Main);
    assert_eq!(set.sources.len(), 1);
}

const DOC: &str = "Intro\n\n# Style\nBritish\n```\n# not a heading\n```\n# Team\n\n<!-- main agent only -->\nspawn reviewers\n## Details\nmore\n# Tests\nrun them\n## Release\n<!-- Main Agent Only -->\npublish\n## Local\nstay\n";

#[test]
fn marked_sections_are_kept_from_subagents() {
    let got = without_main_only(DOC);
    for kept in ["Intro", "British", "# not a heading", "run them", "stay"] {
        assert!(got.contains(kept), "{kept}");
    }
    for gone in ["spawn reviewers", "more", "publish", "Release"] {
        assert!(!got.contains(gone), "{gone}");
    }
}

#[test]
fn the_settings_table_lists_top_sections_and_marked_ones() {
    let got: Vec<(String, bool)> = sections(DOC)
        .into_iter()
        .map(|s| (s.title, s.main_only))
        .collect();
    let want = [
        ("Introduction", false),
        ("Style", false),
        ("Team", true),
        ("Tests", false),
        ("Release", true),
    ];
    assert_eq!(got, want.map(|(t, m)| (t.to_string(), m)));
}

#[test]
fn imports_stay_inside_the_project() {
    let w = world();
    fs::create_dir_all(w.repo.join("docs")).unwrap();
    fs::write(w.repo.join("docs/style.md"), "STYLE").unwrap();
    fs::write(w.home.join("secret.md"), "SECRET").unwrap();
    let text = "@docs/style.md\n@../../secret.md\nmail @someone here\n```\n@docs/style.md\n```\n";
    fs::write(w.repo.join("CLAUDE.md"), text).unwrap();
    let s = RulesSettings::default();
    let set = collect(&s, &w.home, &w.repo, Loads::Nothing, Audience::Main);
    assert_eq!(set.text.matches("STYLE").count(), 1);
    assert!(!set.text.contains("SECRET"));
    assert!(set.text.contains("mail @someone here"));
    // Files that import each other end.
    fs::write(w.repo.join("CLAUDE.md"), "@CLAUDE.md\n@CLAUDE.md\nEND\n").unwrap();
    let set = collect(&s, &w.home, &w.repo, Loads::Nothing, Audience::Main);
    assert!(set.text.contains("END"));
}

/// Codex and Antigravity load the file but not what it imports (T-137).
#[test]
fn imports_of_a_file_the_cli_loads_are_sent_when_it_does_not_write_them_in() {
    let w = world();
    fs::create_dir_all(w.repo.join("docs")).unwrap();
    fs::write(w.repo.join("docs/rules.md"), "IMPORTED\n@more.md\n").unwrap();
    fs::write(w.repo.join("docs/more.md"), "NESTED").unwrap();
    fs::write(w.home.join("secret.md"), "SECRET").unwrap();
    let text = "OWN\n@docs/rules.md\n@docs/rules.md\n@../../secret.md\n@docs/none.md\n";
    fs::write(w.repo.join("AGENTS.md"), text).unwrap();
    let s = RulesSettings::default();
    for loads in [Loads::Codex, Loads::Antigravity] {
        let set = collect(&s, &w.home, &w.repo, loads, Audience::Main);
        for word in ["IMPORTED", "NESTED"] {
            assert_eq!(set.text.matches(word).count(), 1, "{loads:?} {word}");
        }
        // Its own text is loaded by the CLI, and nothing outside the project is read.
        assert!(!set.text.contains("OWN") && !set.text.contains("SECRET"));
        let find = |label: &str| set.sources.iter().find(|r| r.label == label).unwrap();
        assert_eq!(find("AGENTS.md").state, "native");
        assert_eq!(find("AGENTS.md").tokens, estimate_tokens(text.trim()));
        assert_eq!(find("docs/rules.md").state, "sent");
    }
    // The import is a rule file of its own: sent once, not twice.
    fs::write(w.repo.join("AGENTS.md"), "OWN\n@CLAUDE.md\n").unwrap();
    fs::write(w.repo.join("CLAUDE.md"), "SHARED").unwrap();
    let set = collect(&s, &w.home, &w.repo, Loads::Codex, Audience::Main);
    assert_eq!(set.text.matches("SHARED").count(), 1);
    // One the CLI loads too isn't sent at all.
    fs::write(w.repo.join("GEMINI.md"), "@AGENTS.md\n").unwrap();
    let set = collect(&s, &w.home, &w.repo, Loads::Antigravity, Audience::Main);
    assert!(!set.text.contains("OWN"));
    // A subagent doesn't get what only the main agent's section imports.
    let text = format!("# A\n{MAIN_ONLY}\n@docs/rules.md\n# B\nEND\n");
    fs::write(w.repo.join("AGENTS.md"), text).unwrap();
    let sub = collect(&s, &w.home, &w.repo, Loads::Codex, Audience::Subagent);
    assert!(!sub.text.contains("IMPORTED"));
    let main = collect(&s, &w.home, &w.repo, Loads::Codex, Audience::Main);
    assert!(main.text.contains("IMPORTED"));
}

#[test]
fn a_subagent_keeps_its_tools_own_global_file_and_dot_claude_rules() {
    let w = world();
    fs::create_dir_all(w.repo.join(".claude")).unwrap();
    fs::write(w.repo.join(".claude/CLAUDE.md"), "DOT").unwrap();
    // Nothing linked: the hub sends the file the tool would have loaded.
    let s = RulesSettings::default();
    let sub = collect(&s, &w.home, &w.repo, Loads::ClaudeOff, Audience::Subagent);
    assert!(sub.text.contains("GLOBAL") && sub.text.contains("DOT"));
    // A chat's tool loads it itself, and the list says so; other tools don't have it.
    let main = collect(&s, &w.home, &w.repo, Loads::Claude, Audience::Main);
    assert_eq!(main.text, "");
    assert_eq!(
        states(&main),
        pairs(&[
            ("~/.claude/CLAUDE.md", "native"),
            (".claude/CLAUDE.md", "native")
        ])
    );
    let codex = collect(&s, &w.home, &w.repo, Loads::CodexOff, Audience::Subagent);
    assert!(!codex.text.contains("GLOBAL") && codex.text.contains("DOT"));
}

#[test]
fn a_file_the_tool_already_imports_is_not_sent_again() {
    let w = world();
    fs::write(w.repo.join("AGENTS.md"), "SHARED").unwrap();
    fs::write(w.repo.join("CLAUDE.md"), "@AGENTS.md\n").unwrap();
    let s = RulesSettings::default();
    let set = collect(&s, &w.home, &w.repo, Loads::Claude, Audience::Main);
    assert_eq!(set.text, "");
    let set = collect(&s, &w.home, &w.repo, Loads::Nothing, Audience::Main);
    assert_eq!(set.text.matches("SHARED").count(), 1);
}

/// Twenty rules, with `changed` of them reworded.
fn drifted(changed: usize, word: &str) -> String {
    (0..20)
        .map(|i| match i < changed {
            true => format!("- rule {i} {word}\n"),
            false => format!("- rule {i}\n"),
        })
        .collect()
}

#[test]
fn nearly_the_same_files_are_sent_once_and_the_tools_own_is_kept() {
    let w = world();
    fs::write(w.repo.join("AGENTS.md"), drifted(1, "AAA")).unwrap();
    fs::write(w.repo.join("CLAUDE.md"), drifted(1, "CCC")).unwrap();
    fs::write(w.repo.join("GEMINI.md"), drifted(1, "GGG")).unwrap();
    let s = RulesSettings::default();
    for (loads, want, sent) in [
        (Loads::Nothing, ["sent", "near", "near"], Some("AAA")),
        (Loads::Claude, ["near", "native", "near"], None),
        (Loads::ClaudeOff, ["near", "sent", "near"], Some("CCC")),
        (Loads::Codex, ["native", "near", "near"], None),
        (Loads::CodexOff, ["sent", "near", "near"], Some("AAA")),
        // It loads both of its files itself: only the third can be left out.
        (Loads::Antigravity, ["native", "near", "native"], None),
    ] {
        let set = collect(&s, &w.home, &w.repo, loads, Audience::Main);
        let project: Vec<_> = set
            .sources
            .iter()
            .filter(|s| s.scope == "project")
            .collect();
        let got: Vec<_> = project.iter().map(|s| s.state.as_str()).collect();
        assert_eq!(got, want, "{loads:?}");
        for word in ["AAA", "CCC", "GGG"] {
            assert_eq!(set.text.contains(word), sent == Some(word), "{loads:?}");
        }
        for s in project {
            assert_eq!(s.like.is_some(), s.state == "near", "{loads:?}");
            assert!(s.state != "near" || s.tokens == 0);
        }
    }
    let set = collect(&s, &w.home, &w.repo, Loads::Antigravity, Audience::Main);
    assert_eq!(
        set.sources.iter().find_map(|s| s.like.as_deref()),
        Some("GEMINI.md")
    );
}

#[test]
fn files_that_differ_more_or_add_rules_are_all_sent() {
    let w = world();
    let s = RulesSettings::default();
    let second = |agents: String, claude: String| {
        fs::write(w.repo.join("AGENTS.md"), agents).unwrap();
        fs::write(w.repo.join("CLAUDE.md"), claude).unwrap();
        let set = collect(&s, &w.home, &w.repo, Loads::Nothing, Audience::Main);
        set.sources[1].state.clone()
    };
    // Exactly 90% is near, one line less is not.
    assert_eq!(second(drifted(0, ""), drifted(2, "X")), "near");
    assert_eq!(second(drifted(0, ""), drifted(3, "X")), "sent");
    // All of the first file plus rules of its own.
    let more = format!("{}- new 1\n- new 2\n- new 3\n", drifted(0, ""));
    assert_eq!(second(drifted(0, ""), more.clone()), "sent");
    // The other way round nothing is lost: the first file has more.
    let spaced = drifted(1, "X")
        .replace('\n', "\r\n\r\n")
        .replace("- ", "-   ");
    assert_eq!(second(more, spaced), "near");
    // A line repeated in one file counts as often as the other has it.
    assert_eq!(second("- a\n- b\n".into(), "- a\n".repeat(20)), "sent");
}

#[test]
fn near_copies_are_looked_for_in_one_project_folder_only() {
    let w = world();
    let sub = w.repo.join("web");
    fs::create_dir_all(&sub).unwrap();
    fs::write(w.home.join(".claude/CLAUDE.md"), drifted(1, "HOME")).unwrap();
    fs::write(w.repo.join("CLAUDE.md"), drifted(1, "ROOT")).unwrap();
    fs::write(sub.join("AGENTS.md"), drifted(1, "WEB")).unwrap();
    let set = collect(&settings(&w), &w.home, &sub, Loads::Nothing, Audience::Main);
    assert!(set.sources.iter().all(|s| s.state == "sent"));
    for word in ["HOME", "ROOT", "WEB"] {
        assert!(set.text.contains(word), "{word}");
    }
}

#[test]
fn an_exact_copy_is_still_listed_as_the_same_text() {
    let w = world();
    fs::write(w.repo.join("AGENTS.md"), drifted(0, "")).unwrap();
    fs::write(w.repo.join("CLAUDE.md"), drifted(0, "")).unwrap();
    let s = RulesSettings::default();
    let set = collect(&s, &w.home, &w.repo, Loads::ClaudeOff, Audience::Subagent);
    assert_eq!(
        states(&set)[1..],
        pairs(&[("AGENTS.md", "same"), ("CLAUDE.md", "sent")])
    );
    assert_eq!(set.text.matches("- rule 7").count(), 1);
}

#[test]
fn a_copy_is_only_left_out_for_text_the_tool_really_loads() {
    let w = world();
    fs::create_dir_all(w.repo.join("docs")).unwrap();
    fs::write(w.repo.join("docs/a.md"), drifted(0, "")).unwrap();
    fs::write(w.repo.join("AGENTS.md"), "@docs/a.md\n").unwrap();
    let s = RulesSettings::default();
    let state = |loads| {
        let set = collect(&s, &w.home, &w.repo, loads, Audience::Main);
        let source = set.sources.iter().find(|s| s.label == "CLAUDE.md");
        source.unwrap().state.clone()
    };
    // Codex and Antigravity see the bare `@docs/a.md`, so the hub sends that file (T-137): an exact
    // copy of it is not needed again, a near one is no copy of what the tool loads.
    for (changed, want) in [(0, "same"), (1, "sent")] {
        fs::write(w.repo.join("CLAUDE.md"), drifted(changed, "X")).unwrap();
        assert_eq!(state(Loads::Codex), want);
        assert_eq!(state(Loads::Antigravity), want);
    }
    assert_eq!(state(Loads::Nothing), "near");
    fs::write(w.repo.join("AGENTS.md"), drifted(0, "")).unwrap();
    assert_eq!(state(Loads::Codex), "near");
    // Past Codex's size limit the rules are cut off.
    let long = format!("{}\n{}", "x".repeat(CODEX_PROJECT_BYTES), drifted(0, ""));
    fs::write(w.repo.join("AGENTS.md"), long).unwrap();
    assert_eq!(state(Loads::Codex), "sent");
    assert_eq!(state(Loads::Antigravity), "near");
    // An override file replaces `AGENTS.md` in Codex.
    fs::write(w.repo.join("AGENTS.md"), drifted(0, "")).unwrap();
    fs::write(w.repo.join("AGENTS.override.md"), "other").unwrap();
    assert_eq!(state(Loads::Codex), "sent");
}

/// T-205: on Central API the global file isn't there at all, so a project file that repeats it is
/// still sent.
#[test]
fn central_api_gets_the_projects_rules_without_the_global_ones() {
    let w = world();
    fs::write(w.repo.join("AGENTS.md"), "GLOBAL").unwrap();
    fs::write(w.repo.join("CLAUDE.md"), "PROJECT").unwrap();
    let s = RulesSettings::default();
    let set = collect(&s, &w.home, &w.repo, Loads::ClaudeProject, Audience::Main);
    assert!(set.text.contains("GLOBAL") && !set.text.contains("PROJECT"));
    assert_eq!(
        states(&set),
        pairs(&[("AGENTS.md", "sent"), ("CLAUDE.md", "native")])
    );
}

#[test]
fn shared_import_between_native_files_is_listed_once_without_verbatim_prefix() {
    let w = world();
    fs::create_dir_all(w.repo.join("docs")).unwrap();
    fs::write(w.repo.join("docs/extra.md"), "CODEWORD-SHARED").unwrap();
    fs::write(w.repo.join("AGENTS.md"), "@docs/extra.md\n").unwrap();
    fs::write(w.repo.join("GEMINI.md"), "@docs/extra.md\n").unwrap();
    let s = RulesSettings::default();
    let set = collect(&s, &w.home, &w.repo, Loads::Antigravity, Audience::Main);
    let extras: Vec<_> = set
        .sources
        .iter()
        .filter(|src| src.label == "docs/extra.md")
        .collect();
    assert_eq!(extras.len(), 1);
    assert_eq!(extras[0].state, "sent");
    assert!(!extras[0].path.as_deref().unwrap_or("").starts_with(r"\\?\"));
    assert!(set.text.contains("CODEWORD-SHARED"));
}
