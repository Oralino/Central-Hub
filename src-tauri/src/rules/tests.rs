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
