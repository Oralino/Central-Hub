//! Fixture tests for the chat scanners and grouping (T-009). Each test builds a fake home.

use std::fs;
use std::path::Path;

use super::claude::{ClaudeScanner, HEAD_CAP, LINE_CAP, TAIL_BYTES, read_transcript, shorten};
use super::model::{Role, Tool};
use super::*;

fn home() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

fn session(home: &Path, project: &str, id: &str, lines: &[String]) -> std::path::PathBuf {
    let dir = home.join(".claude").join("projects").join(project);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{id}.jsonl"));
    fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

fn user(cwd: &str, text: &str) -> String {
    serde_json::json!({"type":"user","cwd":cwd,"sessionId":"s","message":{"role":"user","content":text}})
        .to_string()
}

fn assistant(cwd: &str, parts: serde_json::Value) -> String {
    serde_json::json!({"type":"assistant","cwd":cwd,"message":{"role":"assistant","content":parts}})
        .to_string()
}

fn custom_title(t: &str) -> String {
    serde_json::json!({"type":"custom-title","customTitle":t,"sessionId":"s"}).to_string()
}

fn ai_title(t: &str) -> String {
    serde_json::json!({"type":"ai-title","aiTitle":t,"sessionId":"s"}).to_string()
}

const CWD: &str = "C:\\Code\\App";

#[test]
fn newest_custom_title_wins_over_ai_title_and_prompt() {
    let h = home();
    session(
        h.path(),
        "C--Code-App",
        "a1",
        &[
            r#"{"type":"queue-operation"}"#.into(),
            user(CWD, "build the thing"),
            ai_title("AI name"),
            custom_title("Old name"),
            custom_title("New name"),
        ],
    );
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title, "New name");
    assert_eq!(chats[0].folder.as_deref(), Some(CWD));
    assert_eq!(chats[0].tool, Tool::ClaudeCode);
    assert!(chats[0].updated_ms > 0);
}

#[test]
fn ai_title_used_when_no_custom_title() {
    let h = home();
    session(
        h.path(),
        "p",
        "a1",
        &[user(CWD, "hello"), ai_title("Named by AI")],
    );
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "Named by AI");
}

#[test]
fn falls_back_to_first_real_prompt_skipping_meta_commands_and_tool_results() {
    let h = home();
    let meta = serde_json::json!({"type":"user","isMeta":true,"cwd":CWD,"message":{"content":"meta text"}}).to_string();
    let command = user(CWD, "<command-name>/clear</command-name>");
    let tool_result = serde_json::json!({"type":"user","cwd":CWD,"message":{"content":[{"type":"tool_result","content":"x"}]}}).to_string();
    let side =
        serde_json::json!({"type":"user","isSidechain":true,"cwd":CWD,"message":{"content":"sub"}})
            .to_string();
    let long = format!("Fix   the\nlogin {}", "word ".repeat(40));
    session(
        h.path(),
        "p",
        "a1",
        &[meta, command, tool_result, side, user(CWD, &long)],
    );
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert!(chats[0].title.starts_with("Fix the login word"));
    assert!(chats[0].title.ends_with('…'));
    assert!(chats[0].title.chars().count() <= 60);
}

#[test]
fn a_compaction_summary_is_not_used_as_the_title() {
    let h = home();
    let flagged = serde_json::json!({"type":"user","isCompactSummary":true,"cwd":CWD,"message":{"content":"This session is being continued from a previous conversation that ran out of context."}}).to_string();
    let unflagged = user(
        CWD,
        "This session is being continued from a previous conversation that ran out of context.",
    );
    session(
        h.path(),
        "p",
        "a1",
        &[flagged, unflagged, user(CWD, "Real prompt")],
    );
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "Real prompt");
}

#[test]
fn a_wake_wrapper_is_not_used_as_the_title() {
    let h = home();
    let wake = user(
        CWD,
        "<wake reason=\"mention\" current-time=\"2026-12-11T10:00:00Z\">\n  <message>hi</message>\n</wake>",
    );
    session(h.path(), "p", "a1", &[wake, user(CWD, "Fix the sidebar")]);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "Fix the sidebar");
}

#[test]
fn prompt_from_text_parts_array() {
    let h = home();
    let line = serde_json::json!({"type":"user","cwd":CWD,"message":{"content":[{"type":"text","text":"from parts"}]}}).to_string();
    session(h.path(), "p", "a1", &[line]);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "from parts");
}

#[test]
fn no_title_no_prompt_no_cwd_is_untitled_and_loose() {
    let h = home();
    session(h.path(), "p", "a1", &[r#"{"type":"summary"}"#.into()]);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "Untitled chat");
    assert_eq!(chats[0].folder, None);
}

#[test]
fn cwd_found_after_a_huge_early_line() {
    let h = home();
    let big =
        serde_json::json!({"type":"file-history-snapshot","blob":"x".repeat(300_000)}).to_string();
    session(h.path(), "p", "a1", &[big, user(CWD, "after big")]);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].folder.as_deref(), Some(CWD));
    assert_eq!(chats[0].title, "after big");
}

#[test]
fn head_read_stops_at_the_cap() {
    let h = home();
    let filler = serde_json::json!({"type":"x","blob":"y".repeat(HEAD_CAP as usize)}).to_string();
    session(h.path(), "p", "a1", &[filler, user(CWD, "too late")]);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].folder, None);
}

#[test]
fn title_only_looked_for_in_the_tail() {
    let h = home();
    let filler: Vec<String> = (0..(TAIL_BYTES as usize / 100 + 50))
        .map(|i| serde_json::json!({"type":"progress","n":i,"pad":"z".repeat(90)}).to_string())
        .collect();
    let mut lines = vec![user(CWD, "first prompt"), custom_title("Early title")];
    lines.extend(filler);
    session(h.path(), "p", "a1", &lines);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    // An early title past the 64 KB tail is not read; the prompt is the fallback.
    assert_eq!(chats[0].title, "first prompt");
}

#[test]
fn subagent_files_and_other_files_are_skipped() {
    let h = home();
    let p = session(h.path(), "p", "a1", &[user(CWD, "main")]);
    let sub = p.parent().unwrap().join("a1").join("subagents");
    fs::create_dir_all(&sub).unwrap();
    fs::write(sub.join("agent-1.jsonl"), user(CWD, "sub") + "\n").unwrap();
    fs::write(p.parent().unwrap().join("notes.txt"), "x").unwrap();
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats.len(), 1);
}

#[test]
fn rescan_reads_only_changed_files() {
    let h = home();
    let projects = h.path().join(".claude/projects");
    session(h.path(), "p", "a1", &[user(CWD, "one")]);
    let p2 = session(h.path(), "p", "a2", &[user(CWD, "two")]);
    let mut scanner = ClaudeScanner::default();
    assert_eq!(scanner.scan(&projects).len(), 2);
    assert_eq!(scanner.last_reads, 2);
    assert_eq!(scanner.scan(&projects).len(), 2);
    assert_eq!(scanner.last_reads, 0);
    fs::write(
        &p2,
        [user(CWD, "two"), custom_title("Renamed")].join("\n") + "\n",
    )
    .unwrap();
    let chats = scanner.scan(&projects);
    assert_eq!(scanner.last_reads, 1);
    assert!(chats.iter().any(|c| c.title == "Renamed"));
    fs::remove_file(&p2).unwrap();
    assert_eq!(scanner.scan(&projects).len(), 1);
    assert!(scanner.path_of("a2").is_none());
}

#[test]
fn missing_projects_folder_gives_no_chats() {
    let h = home();
    assert!(
        ClaudeScanner::default()
            .scan(&h.path().join(".claude/projects"))
            .is_empty()
    );
}

fn at(line: String, time: &str) -> String {
    let mut v: serde_json::Value = serde_json::from_str(&line).unwrap();
    v["timestamp"] = time.into();
    v.to_string()
}

#[test]
fn thinking_shows_with_how_long_it_took_and_empty_thinking_is_dropped() {
    let h = home();
    let p = session(
        h.path(),
        "p",
        "t1",
        &[
            at(user(CWD, "question"), "2026-12-12T10:00:00.000Z"),
            at(
                assistant(CWD, serde_json::json!([{"type":"thinking","thinking":"Check the store first."}])),
                "2026-12-12T10:00:07.400Z",
            ),
            at(
                assistant(CWD, serde_json::json!([{"type":"tool_use","name":"Read","input":{}}])),
                "2026-12-12T10:00:08.000Z",
            ),
            at(
                serde_json::json!({"type":"user","cwd":CWD,"message":{"content":[{"type":"tool_result","content":"x"}]}}).to_string(),
                "2026-12-12T10:00:09.000Z",
            ),
            at(
                assistant(CWD, serde_json::json!([{"type":"thinking","thinking":""}])),
                "2026-12-12T10:00:10.000Z",
            ),
            at(
                assistant(CWD, serde_json::json!([{"type":"thinking","thinking":"Now guard it."}])),
                "2026-12-12T10:00:12.000Z",
            ),
            at(assistant(CWD, serde_json::json!([{"type":"text","text":"Fixed."}])), "2026-12-12T10:00:13.000Z"),
        ],
    );
    let (msgs, _) = read_transcript(&p).unwrap();
    let got: Vec<(Role, &str, Option<u64>)> = msgs
        .iter()
        .map(|m| (m.role, m.text.as_str(), m.thought_seconds))
        .collect();
    assert_eq!(
        got,
        vec![
            (Role::User, "question", None),
            (Role::Thinking, "Check the store first.", Some(8)),
            (Role::Tool, "Read", None),
            (Role::Thinking, "Now guard it.", Some(2)),
            (Role::Assistant, "Fixed.", None),
        ]
    );
}

#[test]
fn segment_coordinates_skip_thinking_so_saved_threads_keep_their_place() {
    let m = |r: Role| Message::new(r, "x");
    let raw = vec![
        m(Role::User),
        m(Role::Thinking),
        m(Role::Assistant),
        m(Role::User),
        m(Role::Thinking),
        m(Role::Assistant),
    ];
    assert_eq!(counted_len(&raw), 4);
    // Messages 2..4 (second exchange) include the thinking before its reply.
    assert_eq!(segment_range(&raw, 2, Some(4)), (3, 6));
    // The first exchange stops before the next prompt.
    assert_eq!(segment_range(&raw, 0, Some(2)), (0, 3));
    assert_eq!(segment_range(&raw, 0, None), (0, 6));
    assert_eq!(segment_range(&raw, 9, None), (6, 6));
}

#[test]
fn an_uncounted_step_stays_with_the_message_before_it() {
    let m = |r: Role, uncounted: bool| Message {
        uncounted,
        ..Message::new(r, "x")
    };
    let raw = vec![
        m(Role::User, false),
        m(Role::Tool, false),
        m(Role::Thinking, false),
        m(Role::Tool, true),
        m(Role::Thinking, false),
        m(Role::Assistant, false),
    ];
    assert_eq!(counted_len(&raw), 3);
    assert_eq!(segment_range(&raw, 0, Some(2)), (0, 4));
    assert_eq!(segment_range(&raw, 2, None), (4, 6));
}

#[test]
fn transcript_keeps_prompts_text_and_tool_names_and_joins_assistant_blocks() {
    let h = home();
    let p = session(
        h.path(),
        "p",
        "a1",
        &[
            user(CWD, "<system-reminder>skip</system-reminder>"),
            user(CWD, "question"),
            assistant(CWD, serde_json::json!([{"type":"thinking","thinking":"hidden"}])),
            assistant(CWD, serde_json::json!([{"type":"text","text":"part one"}])),
            assistant(CWD, serde_json::json!([{"type":"text","text":"part two"}])),
            assistant(CWD, serde_json::json!([{"type":"tool_use","name":"Bash","input":{"command":"secret"}}])),
            serde_json::json!({"type":"user","cwd":CWD,"message":{"content":[{"type":"tool_result","content":"output"}]}}).to_string(),
            assistant(CWD, serde_json::json!([{"type":"text","text":"done"}])),
            custom_title("T"),
        ],
    );
    let (msgs, truncated) = read_transcript(&p).unwrap();
    assert!(!truncated);
    let got: Vec<(Role, &str)> = msgs.iter().map(|m| (m.role, m.text.as_str())).collect();
    assert_eq!(
        got,
        vec![
            (Role::User, "question"),
            (Role::Thinking, "hidden"),
            (Role::Assistant, "part one\n\npart two"),
            (Role::Tool, "Bash"),
            (Role::Assistant, "done"),
        ]
    );
}

#[test]
fn a_failed_command_keeps_its_error_and_a_refused_step_does_not() {
    let h = home();
    let step = |id: &str| {
        assistant(
            CWD,
            serde_json::json!([{"type":"tool_use","id":id,"name":"Bash","input":{"command":"npm test"}}]),
        )
    };
    let result = |id: &str, failed: bool, text: &str| {
        serde_json::json!({"type":"user","cwd":CWD,"message":{"content":[
            {"type":"tool_result","tool_use_id":id,"is_error":failed,"content":text}]}})
        .to_string()
    };
    let p = session(
        h.path(),
        "p",
        "a1",
        &[
            user(CWD, "go"),
            step("t1"),
            step("t2"),
            step("t3"),
            result("t2", true, "This command requires approval"),
            result("t1", true, "Exit code 1\n1 of 43 failed"),
            result("t3", false, "Exit code 1 is what it prints"),
        ],
    );
    let (msgs, _) = read_transcript(&p).unwrap();
    let failed: Vec<Option<&str>> = msgs.iter().map(|m| m.failed.as_deref()).collect();
    assert_eq!(
        failed,
        [None, Some("Exit code 1\n1 of 43 failed"), None, None]
    );
}

#[test]
fn a_further_page_brings_back_older_messages() {
    let h = home();
    let lines: Vec<String> = (0..(claude::TRANSCRIPT_KEEP + 5))
        .map(|i| user(CWD, &format!("q{i}")))
        .collect();
    let p = session(h.path(), "p", "a1", &lines);
    let (msgs, hidden, _) = claude::read_transcript_from(&p, Some(0)).unwrap();
    assert_eq!(hidden, 0);
    assert_eq!(msgs.len(), claude::TRANSCRIPT_KEEP + 5);
    assert_eq!(msgs[0].text, "q0");
    // A start already shown stays, however many messages arrived after it.
    let (msgs, hidden, _) = claude::read_transcript_from(&p, Some(2)).unwrap();
    assert_eq!((hidden, msgs[0].text.as_str()), (2, "q2"));
    assert_eq!(msgs.len(), claude::TRANSCRIPT_KEEP + 3);
}

#[test]
fn transcript_keeps_only_the_newest_messages() {
    let h = home();
    let lines: Vec<String> = (0..(claude::TRANSCRIPT_KEEP + 5))
        .map(|i| user(CWD, &format!("q{i}")))
        .collect();
    let p = session(h.path(), "p", "a1", &lines);
    let (msgs, truncated) = read_transcript(&p).unwrap();
    assert!(truncated);
    assert_eq!(msgs.len(), claude::TRANSCRIPT_KEEP);
    assert_eq!(
        msgs.last().unwrap().text,
        format!("q{}", claude::TRANSCRIPT_KEEP + 4)
    );
}

#[test]
fn shorten_collapses_whitespace_and_cuts() {
    assert_eq!(shorten("  a \n b  ", 10), "a b");
    assert_eq!(shorten("abcdefghij", 5), "abcd…");
}

#[test]
fn prompt_starting_with_angle_bracket_is_kept_but_wrappers_are_not() {
    let h = home();
    session(
        h.path(),
        "p",
        "a1",
        &[
            user(CWD, "<system-reminder>x</system-reminder>"),
            user(CWD, "<div> is misaligned"),
        ],
    );
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "<div> is misaligned");
}

#[test]
fn same_session_in_two_folders_is_listed_once() {
    let h = home();
    let old = session(h.path(), "p1", "dup", &[user(CWD, "old copy")]);
    std::thread::sleep(std::time::Duration::from_millis(20));
    session(h.path(), "p2", "dup", &[user("C:\\New", "new copy")]);
    let _ = old;
    let mut scanner = ClaudeScanner::default();
    let chats = scanner.scan(&h.path().join(".claude/projects"));
    assert_eq!(chats.len(), 1);
    assert_eq!(chats[0].title, "new copy");
    assert!(
        scanner
            .path_of("dup")
            .unwrap()
            .to_string_lossy()
            .contains("p2")
    );
}

#[test]
fn title_line_starting_exactly_at_the_tail_window_is_read() {
    let h = home();
    let title = custom_title("Edge title");
    let filler_len = TAIL_BYTES as usize - title.len() - 1; // title + its newline fill the window
    let filler = format!("{{\"type\":\"x\",\"p\":\"{}\"}}", "q".repeat(filler_len));
    let p = session(h.path(), "p", "a1", &[user(CWD, "prompt"), filler]);
    // Append the title so it begins exactly TAIL_BYTES before the end.
    let mut bytes = fs::read(&p).unwrap();
    bytes.extend_from_slice(title.as_bytes());
    bytes.push(b'\n');
    fs::write(&p, &bytes).unwrap();
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].title, "Edge title");
}

#[test]
fn long_lines_are_skipped_in_the_head_read() {
    let h = home();
    let big = user("C:\\Big", &"b".repeat(LINE_CAP + 10));
    session(h.path(), "p", "a1", &[big, user(CWD, "small")]);
    let chats = ClaudeScanner::default().scan(&h.path().join(".claude/projects"));
    assert_eq!(chats[0].folder.as_deref(), Some(CWD));
    assert_eq!(chats[0].title, "small");
}

// ---- Antigravity ----

fn agy_db(path: &Path, rows: &[(&str, &str, &str, &str, &str, i64)]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE conversation_summaries (conversation_id text PRIMARY KEY, title text NOT NULL DEFAULT '', \
         preview text NOT NULL DEFAULT '', step_count integer NOT NULL DEFAULT 0, last_modified_time datetime NOT NULL, \
         workspace_uris text NOT NULL, status text NOT NULL DEFAULT '', nesting_depth integer NOT NULL DEFAULT 0);",
    )
    .unwrap();
    for (id, title, preview, time, ws, depth) in rows {
        conn.execute(
            "INSERT INTO conversation_summaries (conversation_id, title, preview, last_modified_time, workspace_uris, nesting_depth) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            rusqlite::params![id, title, preview, time, ws, depth],
        )
        .unwrap();
    }
}

#[test]
fn antigravity_reads_both_dbs_dedupes_and_skips_subagents() {
    let h = home();
    let roots = Roots::new(h.path().to_path_buf());
    agy_db(
        &roots.agy_app_db(),
        &[
            (
                "c1",
                "Shared chat",
                "",
                "2026-11-30 04:17:05.1071503+00:00",
                r#"["file:///c%3A/Code/App"]"#,
                0,
            ),
            (
                "c2",
                "Sub agent",
                "",
                "2026-12-01 00:00:00+00:00",
                r#"["file:///c%3A/Code/App"]"#,
                1,
            ),
            (
                "c3",
                "",
                "preview text here",
                "2026-12-02 00:00:00+00:00",
                "",
                0,
            ),
        ],
    );
    agy_db(
        &roots.agy_cli_db(),
        &[(
            "c1",
            "Shared chat newer",
            "",
            "2026-12-03 10:00:00+00:00",
            r#"["file:///c%3A/Code/App/"]"#,
            0,
        )],
    );
    // A row whose time and title were stored as integers still counts.
    rusqlite::Connection::open(roots.agy_app_db())
        .unwrap()
        .execute(
            "INSERT INTO conversation_summaries (conversation_id, title, last_modified_time, workspace_uris) VALUES ('c4', 42, 0, '[]')",
            [],
        )
        .unwrap();
    let mut warnings = Vec::new();
    let mut chats = antigravity::scan(&[&roots.agy_app_db(), &roots.agy_cli_db()], &mut warnings);
    chats.sort_by(|a, b| a.id.cmp(&b.id));
    assert!(warnings.is_empty());
    assert_eq!(chats.len(), 3);
    assert_eq!(chats[0].title, "Shared chat newer");
    assert_eq!(chats[2].title, "42");
    assert_eq!(chats[0].folder.as_deref(), Some("C:\\Code\\App"));
    assert_eq!(chats[1].title, "preview text here");
    assert_eq!(chats[1].folder, None);
}

#[test]
fn antigravity_bad_db_is_a_warning() {
    let h = home();
    let roots = Roots::new(h.path().to_path_buf());
    fs::create_dir_all(roots.agy_app_db().parent().unwrap()).unwrap();
    fs::write(roots.agy_app_db(), "not a database").unwrap();
    let mut warnings = Vec::new();
    let chats = antigravity::scan(&[&roots.agy_app_db(), &roots.agy_cli_db()], &mut warnings);
    assert!(chats.is_empty());
    assert_eq!(warnings.len(), 1);
}

#[test]
fn time_and_uri_parsing() {
    assert_eq!(
        antigravity::parse_time("1970-01-01 00:00:01+00:00"),
        Some(1000)
    );
    assert_eq!(
        antigravity::parse_time("1970-01-01T01:00:00.5+01:00"),
        Some(500)
    );
    assert_eq!(
        antigravity::parse_time("2000-03-01T00:00:00Z"),
        Some(951_868_800_000)
    );
    assert_eq!(antigravity::parse_time("garbage"), None);
    assert_eq!(
        antigravity::first_workspace(r#"["file:///c%3A/Users/me/My%20App"]"#).as_deref(),
        Some("C:\\Users\\me\\My App")
    );
    assert_eq!(antigravity::first_workspace(""), None);
    assert_eq!(
        antigravity::first_workspace(r#"["file:///c%3A/odd%zzname"]"#).as_deref(),
        Some("C:\\odd%zzname")
    );
    assert_eq!(
        antigravity::first_workspace(r#"["file://server/share/proj"]"#).as_deref(),
        Some("\\\\server\\share\\proj")
    );
    assert_eq!(antigravity::first_workspace("[]"), None);
}

// ---- Index ----

fn chat(tool: Tool, id: &str, folder: Option<&str>, t: u64) -> ChatSummary {
    ChatSummary {
        tool,
        id: id.into(),
        title: id.into(),
        folder: folder.map(Into::into),
        updated_ms: t,
        thread: None,
        group_tool: None,
    }
}

#[test]
fn index_merges_folders_across_tools_and_sorts() {
    let chats = vec![
        chat(Tool::Antigravity, "g1", Some("C:\\Code\\App\\"), 50),
        chat(Tool::Antigravity, "g0", Some("c:\\code\\app"), 1),
        chat(Tool::ClaudeCode, "k1", Some("C:\\Code\\App"), 10),
        chat(
            Tool::ClaudeCode,
            "k2",
            Some("C:\\Code\\App\\.claude\\worktrees\\x"),
            30,
        ),
        chat(Tool::ClaudeCode, "k3", Some("C:\\Other"), 100),
        chat(Tool::Antigravity, "g2", None, 5),
    ];
    let idx = build_index(chats, vec![], vec![]);
    assert_eq!(idx.folders.len(), 2);
    assert_eq!(idx.folders[0].path, "C:\\Other");
    let app = &idx.folders[1];
    assert_eq!(app.name, "App");
    assert_eq!(app.updated_ms, 50);
    let tools: Vec<Tool> = app.tools.iter().map(|g| g.tool).collect();
    assert_eq!(tools, vec![Tool::ClaudeCode, Tool::Antigravity]);
    let claude_ids: Vec<&str> = app.tools[0].chats.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(claude_ids, vec!["k2", "k1"]);
    // The worktree chat keeps its own folder for resuming.
    assert!(
        app.tools[0].chats[0]
            .folder
            .as_deref()
            .unwrap()
            .ends_with("worktrees\\x")
    );
    assert_eq!(idx.loose.len(), 1);
}

#[test]
fn index_groups_switched_thread_under_its_starting_tool() {
    // A Hub chat switched to Antigravity: the active segment is Antigravity, but the
    // sidebar keeps it under Hub. In a temp folder it stays listed, under Chats (T-168).
    let switched = ChatSummary {
        group_tool: Some(Tool::Hub),
        ..chat(Tool::Antigravity, "a1", Some("C:\\Code\\App"), 50)
    };
    let scratch = ChatSummary {
        group_tool: Some(Tool::Hub),
        ..chat(
            Tool::Antigravity,
            "a2",
            Some("C:\\Users\\alice\\AppData\\Local\\Temp\\x"),
            40,
        )
    };
    let idx = build_index(vec![switched, scratch], vec![], vec![]);
    assert_eq!(idx.folders.len(), 1);
    assert_eq!(idx.loose.len(), 1);
    assert_eq!(idx.loose[0].id, "a2");
    for f in &idx.folders {
        let tools: Vec<Tool> = f.tools.iter().map(|g| g.tool).collect();
        assert_eq!(tools, vec![Tool::Hub]);
        assert_eq!(f.tools[0].chats[0].tool, Tool::Antigravity);
    }
}

#[test]
fn scratch_and_temp_folders_are_hidden_from_sidebar() {
    let chats = vec![
        ChatSummary {
            tool: Tool::Antigravity,
            id: "s1".into(),
            title: "Scratch".into(),
            folder: Some("C:\\Users\\alice\\.gemini\\antigravity\\scratch\\demo".into()),
            updated_ms: 90,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::Antigravity,
            id: "s2".into(),
            title: "Playground".into(),
            folder: Some("C:/Users/alice/.gemini/antigravity-cli/playground/foo".into()),
            updated_ms: 80,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "s3".into(),
            title: "Brain".into(),
            folder: Some("C:\\Users\\alice\\.gemini\\antigravity\\brain\\conv-1".into()),
            updated_ms: 70,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "s4".into(),
            title: "Temp".into(),
            folder: Some("C:\\Users\\alice\\AppData\\Local\\Temp\\wt".into()),
            updated_ms: 60,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "s5".into(),
            title: "Claude 3p scratch".into(),
            folder: Some(
                "C:\\Users\\alice\\AppData\\Local\\Claude-3p\\scratch-workspaces\\org\\proj\\scratch-2026-11-28-3c17a9"
                    .into(),
            ),
            updated_ms: 58,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "s6".into(),
            title: "Claude Data scratch".into(),
            folder: Some(
                "C:\\Users\\alice\\AppData\\Local\\Claude-Data\\claude-abc\\scratch-workspaces\\org\\proj\\scratch-2026-10-26-28dad7"
                    .into(),
            ),
            updated_ms: 56,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "s7".into(),
            title: "Claude Roaming scratch".into(),
            folder: Some(
                "C:\\Users\\alice\\AppData\\Roaming\\Claude\\scratch-workspaces\\org\\proj\\scratch-2026-09-22-b5a4ae"
                    .into(),
            ),
            updated_ms: 54,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "s8".into(),
            title: "Claude dot scratch".into(),
            folder: Some("C:\\Users\\alice\\.claude\\scratch\\tmp".into()),
            updated_ms: 52,
            thread: None,
            group_tool: None,
        },
        ChatSummary {
            tool: Tool::ClaudeCode,
            id: "keep".into(),
            title: "Real project".into(),
            folder: Some("C:\\Code\\real-project".into()),
            updated_ms: 50,
            thread: None,
            group_tool: None,
        },
    ];
    let idx = build_index(chats, Vec::new(), Vec::new());
    assert_eq!(idx.folders.len(), 1);
    assert_eq!(idx.folders[0].path, "C:\\Code\\real-project");
    let loose_ids: Vec<&str> = idx.loose.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(loose_ids, vec!["s5", "s6", "s7"]);
    assert!(idx.loose.iter().all(|c| c.folder.is_some()));
}

#[test]
fn state_lists_and_opens_transcripts_and_reports_codex_missing() {
    let h = home();
    session(
        h.path(),
        "p",
        "a1",
        &[
            user(CWD, "hi"),
            assistant(CWD, serde_json::json!([{"type":"text","text":"hello"}])),
        ],
    );
    let roots = Roots::new(h.path().to_path_buf());
    agy_db(
        &roots.agy_app_db(),
        &[("g1", "Agy chat", "", "2026-12-01 00:00:00+00:00", "", 0)],
    );
    let state = ChatsState::new(roots, &std::env::temp_dir().join("hub-test-no-backends"));
    let idx = state.list();
    let codex = idx.tools.iter().find(|t| t.tool == Tool::Codex).unwrap();
    assert!(!codex.installed);
    assert!(
        idx.tools
            .iter()
            .find(|t| t.tool == Tool::Antigravity)
            .unwrap()
            .installed
    );
    let t = state.transcript(Tool::ClaudeCode, "a1").unwrap();
    assert!(t.history_available);
    assert_eq!(t.messages.len(), 2);
    let g = state.transcript(Tool::Antigravity, "g1").unwrap();
    assert!(!g.history_available);
    assert_eq!(g.title, "Agy chat");
    assert!(state.transcript(Tool::ClaudeCode, "nope").is_err());
}

fn write_claude_meta(dir: &Path, name: &str, value: serde_json::Value) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join(name), value.to_string()).unwrap();
}

#[test]
fn claude_archived_chats_are_hidden_from_sidebar() {
    let h = home();
    session(h.path(), "p1", "c_3p", &[user(CWD, "archived in 3p")]);
    session(
        h.path(),
        "p2",
        "c_prior",
        &[user("C:\\Code\\ArchivedOnly", "archived prior id")],
    );
    session(h.path(), "p3", "c_roam", &[user(CWD, "archived roaming")]);
    session(
        h.path(),
        "p4",
        "c_active",
        &[user(CWD, "explicitly active")],
    );
    session(
        h.path(),
        "p5",
        "c_cli_only",
        &[user(CWD, "no desktop meta")],
    );

    let base_3p = h
        .path()
        .join("AppData\\Local\\Claude-3p\\claude-code-sessions\\org\\usr");
    write_claude_meta(
        &base_3p,
        "local_1.json",
        serde_json::json!({ "isArchived": true, "cliSessionId": "c_3p" }),
    );
    let base_data = h
        .path()
        .join("AppData\\Local\\Claude-Data\\claude_prof\\claude-code-sessions\\org\\usr");
    write_claude_meta(
        &base_data,
        "local_2.json",
        serde_json::json!({
            "isArchived": true,
            "cliSessionId": "c_newer",
            "priorCliSessionIds": ["c_prior"]
        }),
    );
    write_claude_meta(
        &base_data,
        "local_3.json",
        serde_json::json!({ "isArchived": false, "cliSessionId": "c_active" }),
    );
    let base_roam = h
        .path()
        .join("AppData\\Roaming\\Claude\\claude-code-sessions\\org\\usr");
    write_claude_meta(
        &base_roam,
        "local_4.json",
        serde_json::json!({ "isArchived": true, "cliSessionId": "c_roam" }),
    );

    let idx = ChatsState::new(
        Roots::new(h.path().to_path_buf()),
        &std::env::temp_dir().join("hub-test-no-backends"),
    )
    .list();
    assert_eq!(idx.folders.len(), 1);
    assert_eq!(idx.folders[0].path, CWD);
    let mut ids: Vec<&str> = idx.folders[0].tools[0]
        .chats
        .iter()
        .map(|c| c.id.as_str())
        .collect();
    ids.sort();
    assert_eq!(ids, vec!["c_active", "c_cli_only"]);
}

#[test]
fn antigravity_archived_chats_are_hidden_from_sidebar() {
    let h = home();
    let roots = Roots::new(h.path().to_path_buf());
    agy_db(
        &roots.agy_app_db(),
        &[
            (
                "a_live",
                "Active chat",
                "",
                "2026-12-01 00:00:00+00:00",
                r#"["file:///c%3A/Code/App"]"#,
                0,
            ),
            (
                "a_arch",
                "Archived chat",
                "",
                "2026-12-02 00:00:00+00:00",
                r#"["file:///c%3A/Code/ArchivedOnly"]"#,
                0,
            ),
            (
                "a_unindexed",
                "Unindexed chat",
                "",
                "2026-12-03 00:00:00+00:00",
                r#"["file:///c%3A/Code/App"]"#,
                0,
            ),
        ],
    );
    let conn = rusqlite::Connection::open(roots.agy_app_db()).unwrap();
    conn.execute_batch(
        "CREATE TABLE conversations_fts (conversation_id text, archived integer);
         INSERT INTO conversations_fts (conversation_id, archived) VALUES ('a_live', 0);
         INSERT INTO conversations_fts (conversation_id, archived) VALUES ('a_arch', 1);",
    )
    .unwrap();

    let (chats, bad) = super::antigravity::read_db(&roots.agy_app_db()).unwrap();
    assert_eq!(bad, 0);
    let mut ids: Vec<&str> = chats.iter().map(|c| c.id.as_str()).collect();
    ids.sort();
    assert_eq!(ids, vec!["a_live", "a_unindexed"]);
}

/// Timing on the real home folder; prints counts and milliseconds only, never titles.
/// Run with `cargo test --release real_home_timing -- --ignored --nocapture`.
#[test]
#[ignore]
fn real_home_timing() {
    let state = ChatsState::new(
        Roots::from_env().unwrap(),
        &std::env::temp_dir().join("hub-test-no-backends"),
    );
    let t = std::time::Instant::now();
    let idx = state.list();
    let cold = t.elapsed();
    let t = std::time::Instant::now();
    let idx2 = state.list();
    let warm = t.elapsed();
    let chats: usize = idx
        .folders
        .iter()
        .flat_map(|f| &f.tools)
        .map(|g| g.chats.len())
        .sum();
    println!(
        "folders {} chats-in-folders {} loose {} tools {:?} warnings {} | cold {:?} warm {:?} (same {})",
        idx.folders.len(),
        chats,
        idx.loose.len(),
        idx.tools
            .iter()
            .map(|t| (t.tool.key(), t.installed, t.chats))
            .collect::<Vec<_>>(),
        idx.warnings.len(),
        cold,
        warm,
        idx2.folders.len() == idx.folders.len()
    );
}

// --- Antigravity history decoding and app-chat copy (T-024) ---

/// Protobuf helpers for fixtures: a length-delimited field and a varint field.
fn pb_bytes(num: u32, body: &[u8]) -> Vec<u8> {
    let mut out = pb_varint_raw(u64::from(num) << 3 | 2);
    out.extend(pb_varint_raw(body.len() as u64));
    out.extend_from_slice(body);
    out
}
fn pb_varint(num: u32, v: u64) -> Vec<u8> {
    let mut out = pb_varint_raw(u64::from(num) << 3);
    out.extend(pb_varint_raw(v));
    out
}
fn pb_varint_raw(mut v: u64) -> Vec<u8> {
    let mut out = Vec::new();
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return out;
        }
        out.push(b | 0x80);
    }
}

/// A conversation file with the real `steps` columns and the given (type, payload) rows.
fn agy_conversation(path: &Path, steps: &[(i64, Vec<u8>)]) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(
        "CREATE TABLE steps (idx integer PRIMARY KEY, step_type integer NOT NULL DEFAULT 0, \
         status integer NOT NULL DEFAULT 0, step_payload blob, step_format integer NOT NULL DEFAULT 0)",
    )
    .unwrap();
    for (i, (kind, payload)) in steps.iter().enumerate() {
        conn.execute(
            "INSERT INTO steps (idx, step_type, step_payload) VALUES (?1, ?2, ?3)",
            rusqlite::params![i as i64, kind, payload],
        )
        .unwrap();
    }
}

fn user_step(text: &str) -> (i64, Vec<u8>) {
    // Metadata first (field 5), as in real files, then the user input at 19.2.
    let mut p = pb_bytes(5, &pb_bytes(12, b"some-id"));
    p.extend(pb_bytes(
        19,
        &[
            pb_bytes(2, text.as_bytes()),
            pb_bytes(3, &pb_bytes(1, text.as_bytes())),
        ]
        .concat(),
    ));
    (14, p)
}
fn reply_step(text: &str) -> (i64, Vec<u8>) {
    let mut p = pb_varint(1, 7);
    p.extend(pb_bytes(20, &pb_bytes(1, text.as_bytes())));
    (15, p)
}
/// A response step that thought for 5 s first; an empty `text` leaves only the thought.
fn thought_step(thought: &str, text: &str) -> (i64, Vec<u8>) {
    let mut body = pb_bytes(3, thought.as_bytes());
    if !text.is_empty() {
        body.extend(pb_bytes(1, text.as_bytes()));
    }
    body.extend(pb_bytes(11, &pb_varint(1, 5)));
    (15, pb_bytes(20, &body))
}
/// A finished `run_command` step, laid out as in real files.
fn command_step(command: &str, code: u64, output: &str) -> (i64, Vec<u8>) {
    let args = serde_json::json!({ "CommandLine": command, "toolSummary": "Run it" }).to_string();
    let call = [pb_bytes(2, b"run_command"), pb_bytes(3, args.as_bytes())].concat();
    let mut result = pb_varint(3, code);
    result.extend(pb_bytes(4, output.as_bytes()));
    let shown = pb_bytes(3, &pb_bytes(10, &pb_bytes(3, &result)));
    let mut p = pb_bytes(5, &pb_bytes(4, &call));
    p.extend(pb_bytes(140, &pb_bytes(2, &shown)));
    (132, p)
}

/// A saved reply shows what the live one showed: thoughts, what each step worked on and which
/// commands failed (T-207).
#[test]
fn agy_history_keeps_thoughts_step_details_and_failed_commands() {
    let h = home();
    let db = h.path().join("c.db");
    let long = "x".repeat(20_000);
    agy_conversation(
        &db,
        &[
            user_step("go"),
            thought_step("Tests first.", ""),
            command_step("npm test", 1, &format!("{long}\n1 of 43 failed\r\n")),
            command_step("git status", 0, "clean"),
            reply_step("One failed."),
            thought_step("Say more.", "It is the parser."),
        ],
    );
    let (msgs, _) = super::agy_history::read_transcript(&db).unwrap();
    let got: Vec<(Role, &str, Option<&str>)> = msgs
        .iter()
        .map(|m| (m.role, m.text.as_str(), m.detail.as_deref()))
        .collect();
    assert_eq!(
        got,
        vec![
            (Role::User, "go", None),
            (Role::Thinking, "Tests first.", None),
            (Role::Tool, "run_command", Some("npm test")),
            (Role::Tool, "run_command", Some("git status")),
            (Role::Assistant, "One failed.", None),
            (Role::Thinking, "Say more.", None),
            (Role::Assistant, "It is the parser.", None),
        ]
    );
    assert_eq!(msgs[1].thought_seconds, Some(5));
    assert_eq!(msgs[2].summary.as_deref(), Some("Run it"));
    let error = msgs[2].failed.as_deref().unwrap();
    assert!(error.starts_with("Exit code 1\n…x") && error.ends_with("1 of 43 failed"));
    assert_eq!(msgs[3].failed, None);
    // The two replies were one message when older threads were saved.
    assert_eq!(counted_len(&msgs), 4);
}
fn tool_step(name: &str, output_len: usize) -> (i64, Vec<u8>) {
    let meta = pb_bytes(
        4,
        &[pb_bytes(1, b"call_1"), pb_bytes(2, name.as_bytes())].concat(),
    );
    let mut p = pb_bytes(5, &meta);
    p.extend(pb_bytes(140, &vec![b'x'; output_len]));
    (132, p)
}

#[test]
fn agy_history_reads_an_ask_question_step_as_a_question_block() {
    let h = home();
    let db = h.path().join("q.db");
    let args = br#"{"questions":[{"is_multi_select":false,"options":["Bar","Line"],"question":"Which chart?"}]}"#;
    let meta = pb_bytes(
        4,
        &[
            pb_bytes(1, b"call_9"),
            pb_bytes(2, b"ask_question"),
            pb_bytes(3, args),
        ]
        .concat(),
    );
    agy_conversation(
        &db,
        &[
            user_step("ask me"),
            reply_step("One question first."),
            (132, pb_bytes(5, &meta)),
        ],
    );
    let (msgs, _) = super::agy_history::read_transcript(&db).unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[1].role, Role::Assistant);
    assert!(
        msgs[1]
            .text
            .starts_with("One question first.\n\n```question\n")
    );
    assert!(msgs[1].text.contains("\"question\":\"Which chart?\""));
}

#[test]
fn agy_history_maps_steps_to_messages() {
    let h = home();
    let db = h.path().join("c.db");
    agy_conversation(
        &db,
        &[
            user_step("can you see my message?"),
            (101, pb_bytes(114, &pb_bytes(1, b"[Message] system notice"))),
            reply_step("Looking."),
            tool_step("read_file", 20_000),
            reply_step("Yes, I can."),
            reply_step("Anything else?"),
            (17, pb_bytes(24, &pb_bytes(3, &pb_bytes(1, b"error")))),
            reply_step("   "),
        ],
    );
    let (messages, truncated) = super::agy_history::read_transcript(&db).unwrap();
    assert!(!truncated);
    let got: Vec<(Role, &str)> = messages.iter().map(|m| (m.role, m.text.as_str())).collect();
    assert_eq!(
        got,
        vec![
            (Role::User, "can you see my message?"),
            (Role::Assistant, "Looking."),
            (Role::Tool, "read_file"),
            (Role::Assistant, "Yes, I can.\n\nAnything else?"),
        ]
    );
}

#[test]
fn agy_history_keeps_the_newest_messages() {
    let h = home();
    let db = h.path().join("c.db");
    let steps: Vec<_> = (0..super::claude::TRANSCRIPT_KEEP + 5)
        .map(|i| user_step(&format!("m{i}")))
        .collect();
    agy_conversation(&db, &steps);
    let (messages, truncated) = super::agy_history::read_transcript(&db).unwrap();
    assert!(truncated);
    assert_eq!(messages.len(), super::claude::TRANSCRIPT_KEEP);
    assert_eq!(messages[0].text, "m5");
}

#[test]
fn agy_string_at_handles_cut_and_bad_payloads() {
    use super::agy_history::string_at;
    let (_, payload) = tool_step("run_command", 50_000);
    // Cut mid-output, as the reader's substr does: the name still decodes.
    assert_eq!(
        string_at(&payload[..200], &[5, 4, 2]).as_deref(),
        Some("run_command")
    );
    assert_eq!(string_at(&payload, &[19, 2]), None, "missing field");
    assert_eq!(string_at(&[0xff, 0xff, 0xff], &[1]), None, "not protobuf");
    assert_eq!(string_at(&[0x0b, 0x01], &[1]), None, "group wire type");
    assert_eq!(string_at(&[], &[1]), None);
}

#[test]
fn agy_transcript_reads_app_chats_and_copy_makes_them_continuable() {
    let h = home();
    let roots = Roots::new(h.path().to_path_buf());
    let id = "be79849d-62dc-44aa-9b49-c17c247a5c13";
    let app = roots.agy_app_conversation(id);
    fs::create_dir_all(app.parent().unwrap()).unwrap();
    agy_conversation(&app, &[user_step("hello"), reply_step("hi")]);
    let before = fs::read(&app).unwrap();

    assert!(!can_continue(&roots, Tool::Antigravity, id));
    assert!(copy_app_chat(&roots, id).is_err(), "no agy.exe yet");
    fs::create_dir_all(roots.agy_exe().parent().unwrap()).unwrap();
    fs::write(roots.agy_exe(), b"").unwrap();

    copy_app_chat(&roots, id).unwrap();
    assert!(can_continue(&roots, Tool::Antigravity, id));
    assert_eq!(
        fs::read(&app).unwrap(),
        before,
        "the app's file is untouched"
    );
    let cli = roots.agy_cli_conversation(id);
    let (messages, _) = super::agy_history::read_transcript(&cli).unwrap();
    assert_eq!(messages.len(), 2);
    let left: Vec<_> = fs::read_dir(cli.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left.len(), 1, "no temp file left: {left:?}");

    // An existing CLI copy is never overwritten.
    fs::write(&cli, b"cli copy").unwrap();
    copy_app_chat(&roots, id).unwrap();
    assert_eq!(fs::read(&cli).unwrap(), b"cli copy");

    assert!(copy_app_chat(&roots, "../evil").is_err());
    assert!(
        copy_app_chat(&roots, "0000-missing").is_err(),
        "no app file"
    );
}

/// Owner's real Antigravity files, counts and timing only (`cargo test real_agy_history -- --ignored --nocapture`).
#[test]
#[ignore]
fn real_agy_history() {
    let roots = Roots::from_env().unwrap();
    for dir in [
        roots
            .agy_app_conversation("x")
            .parent()
            .unwrap()
            .to_path_buf(),
        roots
            .agy_cli_conversation("x")
            .parent()
            .unwrap()
            .to_path_buf(),
    ] {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let start = std::time::Instant::now();
            let r = super::agy_history::read_transcript(&e.path());
            let ms = start.elapsed().as_millis();
            match r {
                Ok((m, t)) => {
                    let count = |r: Role| m.iter().filter(|x| x.role == r).count();
                    println!(
                        "{:>6} ms  user {:>3}  reply {:>3}  tool {:>4}  cut {t}",
                        ms,
                        count(Role::User),
                        count(Role::Assistant),
                        count(Role::Tool)
                    );
                }
                Err(err) => println!("ERR {err}"),
            }
        }
    }
}

#[test]
fn hub_chats_are_listed_tagged_and_readable() {
    let h = home();
    let data = tempfile::tempdir().unwrap();
    let state = ChatsState::new(Roots::new(h.path().to_path_buf()), data.path());
    let chat = state
        .hub
        .create(
            Some(CWD.to_string()),
            "ollama",
            "qwen3:8b:latest",
            "What is Rust?",
        )
        .unwrap();
    state
        .hub
        .append(&chat.id, super::hub::StoredRole::Assistant, "A language.")
        .unwrap();
    fs::write(data.path().join("hub-chats").join("broken.json"), b"nope").unwrap();

    let idx = state.list();
    assert_eq!(idx.folders.len(), 1);
    let group = &idx.folders[0].tools[0];
    assert_eq!(group.tool, Tool::Hub);
    assert_eq!(group.chats[0].title, "What is Rust?");
    assert_eq!(idx.via[&chat.id], "qwen3:8b via Ollama");
    assert_eq!(
        idx.warnings,
        ["A hub chat file couldn't be read: broken.json"]
    );

    let t = state.transcript(Tool::Hub, &chat.id).unwrap();
    assert!(t.history_available && t.can_continue && !t.truncated);
    assert_eq!(
        t.messages.iter().map(|m| m.role).collect::<Vec<_>>(),
        [Role::User, Role::Assistant]
    );
    assert!(can_continue(&state.roots, Tool::Hub, &chat.id));
}

#[test]
fn claude_transcript_reads_last_assistant_model() {
    let h = home();
    let p = session(
        h.path(),
        "p",
        "m1",
        &[
            user(CWD, "hi"),
            serde_json::json!({
                "type": "assistant",
                "cwd": CWD,
                "message": {
                    "model": "claude-opus-5-5",
                    "role": "assistant",
                    "content": [{"type": "text", "text": "hello"}]
                }
            })
            .to_string(),
        ],
    );
    let (msgs, truncated, model) = claude::read_transcript_with_model(&p).unwrap();
    assert!(!truncated);
    assert_eq!(msgs.len(), 2);
    assert_eq!(model.as_deref(), Some("claude-opus-5-5"));
}

#[test]
fn a_synthetic_placeholder_reply_is_not_the_chats_model() {
    // After a stopped turn Claude Code writes "No response requested." as model
    // `<synthetic>`; the chat's model stays the last real one (T-111).
    let h = home();
    let reply = |model: &str, text: &str| {
        serde_json::json!({
            "type": "assistant",
            "cwd": CWD,
            "message": { "model": model, "role": "assistant", "content": [{"type": "text", "text": text}] }
        })
        .to_string()
    };
    let p = session(
        h.path(),
        "p",
        "m2",
        &[
            user(CWD, "hi"),
            reply("claude-haiku-5-5", "hello"),
            reply("<synthetic>", "No response requested."),
        ],
    );
    let (msgs, _, model) = claude::read_transcript_with_model(&p).unwrap();
    assert_eq!(model.as_deref(), Some("claude-haiku-5-5"));
    assert!(
        msgs.last().unwrap().text.contains("No response requested."),
        "the placeholder's text still shows"
    );
}

#[test]
fn multi_segment_thread_folds_sidebar_and_stitches_transcript_with_switch_markers() {
    let h = home();
    let data = tempfile::tempdir().unwrap();
    let roots = Roots::new(h.path().to_path_buf());
    fs::create_dir_all(roots.agy_exe().parent().unwrap()).unwrap();
    fs::write(roots.agy_exe(), b"").unwrap();

    // Segment 0: Claude Code session c1 (Opus).
    session(
        h.path(),
        "p",
        "c1",
        &[
            user(CWD, "Initial prompt"),
            serde_json::json!({
                "type": "assistant",
                "cwd": CWD,
                "message": {
                    "model": "claude-opus-5-5",
                    "role": "assistant",
                    "content": [{"type": "text", "text": "First reply"}]
                }
            })
            .to_string(),
        ],
    );

    // Segment 1: Hub chat h1 seeded with handoff.
    let state = ChatsState::new(roots, data.path());
    let hub_prompt = handoff::wrap_seeded_prompt("Goal: finish auth", "Second question");
    let h1 = state
        .hub
        .create(Some(CWD.to_string()), "ollama", "qwen3:8b", &hub_prompt)
        .unwrap();
    state
        .hub
        .append(&h1.id, super::hub::StoredRole::Assistant, "Hub answer")
        .unwrap();

    // Segment 2: Switch back to c1 with delta prompt.
    let back_prompt = handoff::wrap_seeded_prompt(
        "Since you were last here:\nUser: Second question",
        "Back to opus",
    );
    session(
        h.path(),
        "p",
        "c1",
        &[
            user(CWD, "Initial prompt"),
            serde_json::json!({
                "type": "assistant",
                "cwd": CWD,
                "message": {
                    "model": "claude-opus-5-5",
                    "role": "assistant",
                    "content": [{"type": "text", "text": "First reply"}]
                }
            })
            .to_string(),
            user(CWD, &back_prompt),
            serde_json::json!({
                "type": "assistant",
                "cwd": CWD,
                "message": {
                    "model": "claude-opus-5-5",
                    "role": "assistant",
                    "content": [{"type": "text", "text": "Final reply"}]
                }
            })
            .to_string(),
        ],
    );

    let initial_summary = ChatSummary {
        tool: Tool::ClaudeCode,
        id: "c1".into(),
        title: "Initial prompt".into(),
        folder: Some(CWD.into()),
        updated_ms: 100,
        thread: None,
        group_tool: None,
    };
    let t = state
        .threads
        .ensure_thread(
            &initial_summary,
            threads::Segment {
                tool: Tool::ClaudeCode,
                chat_id: "c1".into(),
                model: "opus".into(),
                model_label: "Opus 5.5".into(),
                source: None,
                engine: None,
                effort: None,
                carry: None,
                handoff_text: None,
                handoff_tokens: None,
                is_switch_back: false,
                is_reset: false,
                started_ms: 100,
                start_index: 0,
                left_at_count: None,
            },
        )
        .unwrap();
    state
        .threads
        .commit_switch(
            &t.id,
            2,
            threads::Segment {
                tool: Tool::Hub,
                chat_id: h1.id.clone(),
                model: "qwen3:8b".into(),
                model_label: "qwen3:8b via Ollama".into(),
                source: Some("ollama".into()),
                engine: Some(runs::Engine::Plain),
                effort: None,
                carry: Some(crate::store::model::SwitchCarry::Handoff),
                handoff_text: Some("Goal: finish auth".into()),
                handoff_tokens: Some(5),
                is_switch_back: false,
                is_reset: false,
                started_ms: 200,
                start_index: 0,
                left_at_count: None,
            },
        )
        .unwrap();
    state
        .threads
        .commit_switch(
            &t.id,
            2,
            threads::Segment {
                tool: Tool::ClaudeCode,
                chat_id: "c1".into(),
                model: "opus".into(),
                model_label: "Opus 5.5".into(),
                source: None,
                engine: None,
                effort: None,
                carry: Some(crate::store::model::SwitchCarry::Handoff),
                handoff_text: Some("Since you were last here:\nUser: Second question".into()),
                handoff_tokens: Some(12),
                is_switch_back: true,
                is_reset: false,
                started_ms: 300,
                start_index: 2,
                left_at_count: None,
            },
        )
        .unwrap();

    // Sidebar folding hides h1 and exposes only active c1 with thread id & original title.
    let idx = state.list();
    assert_eq!(idx.folders.len(), 1);
    assert_eq!(idx.folders[0].tools.len(), 1);
    let shown = &idx.folders[0].tools[0].chats;
    assert_eq!(shown.len(), 1);
    assert_eq!(shown[0].id, "c1");
    assert_eq!(shown[0].title, "Initial prompt");
    assert_eq!(shown[0].thread.as_deref(), Some(t.id.as_str()));

    // Transcript stitches all 3 segments cleanly with Switch markers and stripped wrappers.
    let tr = state.transcript(Tool::ClaudeCode, "c1").unwrap();
    assert!(tr.history_available);
    assert_eq!(tr.thread.as_deref(), Some(t.id.as_str()));
    assert_eq!(tr.model.as_deref(), Some("opus"));
    assert_eq!(tr.model_label.as_deref(), Some("Opus 5.5"));

    let roles: Vec<Role> = tr.messages.iter().map(|m| m.role).collect();
    assert_eq!(
        roles,
        [
            Role::User,
            Role::Assistant,
            Role::Switch,
            Role::User,
            Role::Assistant,
            Role::Switch,
            Role::User,
            Role::Assistant,
        ]
    );
    assert_eq!(tr.messages[0].text, "Initial prompt");
    assert_eq!(tr.messages[1].model_label.as_deref(), Some("Opus 5.5"));
    assert_eq!(
        tr.messages[2].text,
        "Opus 5.5 → qwen3:8b via Ollama (Handoff, 5 tokens)"
    );
    assert_eq!(
        tr.messages[2].handoff_text.as_deref(),
        Some("Goal: finish auth")
    );
    assert_eq!(tr.messages[3].text, "Second question");
    assert_eq!(
        tr.messages[4].model_label.as_deref(),
        Some("qwen3:8b via Ollama")
    );
    assert_eq!(
        tr.messages[5].text,
        "qwen3:8b via Ollama → Opus 5.5 (Switch back, 12 tokens)"
    );
    assert_eq!(tr.messages[6].text, "Back to opus");
    assert_eq!(tr.messages[7].model_label.as_deref(), Some("Opus 5.5"));
}

#[test]
fn archive_and_unarchive_sync_hub_claude_and_antigravity() {
    let h = home();
    let data_dir = h.path().join("hub-data");
    let roots = Roots::new(h.path().to_path_buf());
    session(
        h.path(),
        "p1",
        "c_desk",
        &[user(CWD, "Desktop claude chat")],
    );
    session(h.path(), "p1", "c_cli", &[user(CWD, "CLI claude chat")]);
    let meta_dir = h
        .path()
        .join("AppData\\Local\\Claude-Data\\claude_prof\\claude-code-sessions\\org\\usr");
    write_claude_meta(
        &meta_dir,
        "local_1.json",
        serde_json::json!({ "isArchived": false, "cliSessionId": "c_desk", "title": "Keep" }),
    );
    agy_db(
        &roots.agy_app_db(),
        &[(
            "a_1",
            "Agy chat",
            "",
            "2026-12-01 00:00:00+00:00",
            r#"["file:///c%3A/Code/App"]"#,
            0,
        )],
    );
    let conn = rusqlite::Connection::open(roots.agy_app_db()).unwrap();
    conn.execute_batch(
        "CREATE TABLE conversations_fts (conversation_id text, archived integer);
         INSERT INTO conversations_fts (conversation_id, archived) VALUES ('a_1', 0);",
    )
    .unwrap();
    drop(conn);

    let state = ChatsState::new(roots.clone(), &data_dir);
    let hub_chat = state
        .hub
        .create(Some(CWD.into()), "ollama", "llama3.1:8b", "Hub chat")
        .unwrap();

    // Archive Claude Desktop-backed chat, CLI-only chat, Antigravity chat, and Hub chat.
    let res_desk = state
        .set_archived(Tool::ClaudeCode, "c_desk", true)
        .unwrap();
    assert!(res_desk.archived_in_source);
    assert!(
        meta_dir.join("local_1.json.bak").is_file(),
        "backup created"
    );
    let meta: serde_json::Value =
        serde_json::from_slice(&fs::read(meta_dir.join("local_1.json")).unwrap()).unwrap();
    assert_eq!(meta["isArchived"], true);
    assert_eq!(meta["title"], "Keep");

    let res_cli = state.set_archived(Tool::ClaudeCode, "c_cli", true).unwrap();
    assert!(!res_cli.archived_in_source);

    let res_agy = state.set_archived(Tool::Antigravity, "a_1", true).unwrap();
    assert!(res_agy.archived_in_source);

    state.set_archived(Tool::Hub, &hub_chat.id, true).unwrap();

    let idx = state.list();
    assert!(idx.folders.is_empty());
    assert_eq!(idx.archived_count, 4);

    let archived = state.list_archived();
    assert_eq!(archived.chats.len(), 4);
    assert!(
        state.transcript(Tool::ClaudeCode, "c_desk").is_ok(),
        "archived Claude transcript can still be opened"
    );

    // Antigravity's CLI writes its own flag back to 0: the chat must stay in Archived (T-169).
    rusqlite::Connection::open(roots.agy_app_db())
        .unwrap()
        .execute("UPDATE conversations_fts SET archived = 0", [])
        .unwrap();
    assert!(state.list().folders.is_empty());
    let kept = state.list_archived().chats;
    assert_eq!(kept.iter().filter(|c| c.id == "a_1").count(), 1);
    assert_eq!(kept.len(), 4);

    // Unarchive reverses Hub + source tools cleanly, preserving original .bak content.
    state
        .set_archived(Tool::ClaudeCode, "c_desk", false)
        .unwrap();
    let meta_after: serde_json::Value =
        serde_json::from_slice(&fs::read(meta_dir.join("local_1.json")).unwrap()).unwrap();
    assert_eq!(meta_after["isArchived"], false);
    let bak_after: serde_json::Value =
        serde_json::from_slice(&fs::read(meta_dir.join("local_1.json.bak")).unwrap()).unwrap();
    assert_eq!(bak_after["isArchived"], false, "original backup preserved");

    state.set_archived(Tool::Antigravity, "a_1", false).unwrap();
    state
        .set_archived(Tool::ClaudeCode, "c_cli", false)
        .unwrap();
    state.set_archived(Tool::Hub, &hub_chat.id, false).unwrap();

    let idx2 = state.list();
    assert_eq!(idx2.archived_count, 0);
    assert_eq!(idx2.folders.len(), 1);
}

#[test]
fn delete_session_file_guards_paths_and_deletes_valid_threads() {
    let h = home();
    let data_dir = h.path().join("hub-data");
    let roots = Roots::new(h.path().to_path_buf());
    let valid_path = session(h.path(), "p1", "c_del", &[user(CWD, "Delete me")]);
    let outside = h.path().join("outside.jsonl");
    fs::write(&outside, "{}").unwrap();
    let subagent = h.path().join(".claude/projects/p1/sub/agent.jsonl");
    fs::create_dir_all(subagent.parent().unwrap()).unwrap();
    fs::write(&subagent, "{}").unwrap();
    let non_jsonl = h.path().join(".claude/projects/p1/note.txt");
    fs::write(&non_jsonl, "keep").unwrap();

    assert!(super::claude::delete_session_file(&outside, &roots.claude_projects()).is_err());
    assert!(super::claude::delete_session_file(&subagent, &roots.claude_projects()).is_err());
    assert!(super::claude::delete_session_file(&non_jsonl, &roots.claude_projects()).is_err());
    assert!(outside.is_file());
    assert!(subagent.is_file());
    assert!(non_jsonl.is_file());

    let state = ChatsState::new(roots.clone(), &data_dir);
    let hub_chat = state
        .hub
        .create(Some(CWD.into()), "ollama", "llama3.1:8b", "Thread part 1")
        .unwrap();
    let thread = state
        .threads
        .ensure_thread(
            &hub_chat.summary(),
            super::threads::Segment {
                tool: Tool::Hub,
                chat_id: hub_chat.id.clone(),
                model: "llama3.1:8b".into(),
                model_label: "llama3.1:8b via Ollama".into(),
                source: Some("ollama".into()),
                engine: Some(super::runs::Engine::Plain),
                effort: None,
                carry: None,
                handoff_text: None,
                handoff_tokens: None,
                is_switch_back: false,
                is_reset: false,
                started_ms: 1,
                start_index: 0,
                left_at_count: None,
            },
        )
        .unwrap();
    state
        .threads
        .commit_switch(
            &thread.id,
            1,
            super::threads::Segment {
                tool: Tool::ClaudeCode,
                chat_id: "c_del".into(),
                model: "sonnet".into(),
                model_label: "Sonnet 5.5".into(),
                source: None,
                engine: None,
                effort: None,
                carry: Some(crate::store::model::SwitchCarry::Handoff),
                handoff_text: Some("Goal".into()),
                handoff_tokens: Some(1),
                is_switch_back: false,
                is_reset: false,
                started_ms: 2,
                start_index: 0,
                left_at_count: None,
            },
        )
        .unwrap();

    // Claude.ai chats cannot be deleted; Antigravity and Codex can (no file here, so nothing to remove).
    let ai_preview = state.preview_delete(Tool::ClaudeAi, "a_1").unwrap();
    assert!(!ai_preview.can_delete);
    assert!(state.delete_chat(Tool::ClaudeAi, "a_1").is_err());
    let agy_preview = state.preview_delete(Tool::Antigravity, "a_1").unwrap();
    assert!(agy_preview.can_delete);
    assert!(agy_preview.files.is_empty());

    // Thread preview lists both the Hub chat file and the Claude Code session file.
    let preview = state.preview_delete(Tool::ClaudeCode, "c_del").unwrap();
    assert!(preview.can_delete);
    assert_eq!(preview.files.len(), 2);

    state.delete_chat(Tool::ClaudeCode, "c_del").unwrap();
    assert!(!valid_path.is_file(), "Claude JSONL deleted");
    assert!(
        state.hub.file_path(&hub_chat.id).is_none(),
        "Hub file deleted"
    );
    assert!(
        state
            .threads
            .find_by_chat(Tool::ClaudeCode, "c_del")
            .is_none()
    );
}

#[test]
fn stitched_transcript_loads_before_switched_segment_flushes() {
    let h = home();
    let roots = Roots::new(h.path().to_path_buf());
    let old_id = "11111111-1111-1111-1111-111111111111";
    let new_id = "22222222-2222-2222-2222-222222222222";
    let old_cli = roots.agy_cli_conversation(old_id);
    fs::create_dir_all(old_cli.parent().unwrap()).unwrap();
    agy_conversation(&old_cli, &[user_step("first task"), reply_step("working")]);
    agy_db(
        &roots.agy_cli_db(),
        &[(
            old_id,
            "Switched chat",
            "",
            "2026-12-12 00:00:00+00:00",
            r#"["file:///c%3A/Code/App"]"#,
            0,
        )],
    );

    let data_dir = h.path().join("hub-data");
    let state = ChatsState::new(roots, &data_dir);
    state.list();
    let old_summary = state.summary(Tool::Antigravity, old_id).unwrap();
    let thread = state
        .threads
        .ensure_thread(
            &old_summary,
            super::threads::Segment {
                tool: Tool::Antigravity,
                chat_id: old_id.into(),
                model: "claude-sonnet-4-6".into(),
                model_label: "Sonnet".into(),
                source: None,
                engine: None,
                effort: None,
                carry: None,
                handoff_text: None,
                handoff_tokens: None,
                is_switch_back: false,
                is_reset: false,
                started_ms: 1,
                start_index: 0,
                left_at_count: None,
            },
        )
        .unwrap();
    state
        .threads
        .commit_switch(
            &thread.id,
            2,
            super::threads::Segment {
                tool: Tool::Antigravity,
                chat_id: new_id.into(),
                model: "gemini-4-neon".into(),
                model_label: "Gemini".into(),
                source: None,
                engine: None,
                effort: None,
                carry: Some(crate::store::model::SwitchCarry::Full),
                handoff_text: Some("full".into()),
                handoff_tokens: Some(42),
                is_switch_back: false,
                is_reset: false,
                started_ms: 2,
                start_index: 0,
                left_at_count: None,
            },
        )
        .unwrap();

    // `new_id` has no conversation file or index summary yet, as right after `Started`.
    assert!(state.summary(Tool::Antigravity, new_id).is_none());
    let t = state.transcript(Tool::Antigravity, new_id).unwrap();
    assert!(t.history_available);
    assert!(t.can_continue);
    assert_eq!(t.id, new_id);
    assert_eq!(t.model_label.as_deref(), Some("Gemini"));
    assert_eq!(t.messages.len(), 3);
    assert_eq!(t.messages[0].text, "first task");
    assert_eq!(t.messages[1].text, "working");
    assert_eq!(t.messages[2].role, Role::Switch);
}

// Deleting an Antigravity/Codex file removes only a file of the right type inside its folder.
#[test]
fn delete_chat_file_checks_folder_and_extension() {
    let dir = std::env::temp_dir().join(format!("hub-del-{}", std::process::id()));
    let sub = dir.join("sessions");
    std::fs::create_dir_all(&sub).unwrap();
    let ok = sub.join("a.jsonl");
    let wrong_ext = sub.join("a.txt");
    let outside = dir.join("b.jsonl");
    for p in [&ok, &wrong_ext, &outside] {
        std::fs::write(p, "x").unwrap();
    }
    assert!(super::delete_chat_file(&wrong_ext, &sub, &["jsonl"]).is_err());
    assert!(super::delete_chat_file(&outside, &sub, &["jsonl"]).is_err());
    super::delete_chat_file(&ok, &sub, &["jsonl"]).unwrap();
    assert!(!ok.exists() && wrong_ext.exists() && outside.exists());
    super::delete_chat_file(&ok, &sub, &["jsonl"]).unwrap(); // already gone is fine
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn subagent_sessions_are_left_out_of_the_lists() {
    let mut chats = vec![
        chat(Tool::ClaudeCode, "mine", None, 1),
        chat(Tool::Codex, "helper", None, 2),
    ];
    let sessions =
        std::collections::HashMap::from([("helper".to_string(), "subagent: qa, M".to_string())]);
    super::without_subagents(&mut chats, &sessions);
    assert_eq!(
        chats.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["mine"]
    );
}

#[test]
fn job_folder_sessions_are_left_out_of_the_lists() {
    let mut chats = vec![
        chat(
            Tool::ClaudeCode,
            "worker",
            Some("c:/Data/worktrees/hub/job-1-1/task-1"),
            1,
        ),
        chat(
            Tool::Codex,
            "chat-worktree",
            Some("C:\\Data\\worktrees\\chats\\x"),
            2,
        ),
        chat(
            Tool::Codex,
            "look-alike",
            Some("C:\\Data\\worktrees\\hubble"),
            3,
        ),
        chat(Tool::ClaudeCode, "no-folder", None, 4),
        chat(
            Tool::Antigravity,
            "lead",
            Some("C:\\Data\\worktrees\\runtime\\1-1"),
            5,
        ),
    ];
    super::without_job_folders(&mut chats, std::path::Path::new("C:\\Data\\worktrees"));
    assert_eq!(
        chats.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
        ["chat-worktree", "look-alike", "no-folder"]
    );
}

#[test]
fn scratch_named_folders_go_to_chats_not_projects() {
    let index = build_index(
        vec![
            chat(
                Tool::ClaudeCode,
                "suffix",
                Some("C:\\Users\\a\\t130-scratch"),
                9,
            ),
            chat(Tool::Codex, "pad", Some("C:/work/Scratchpad/probe"), 8),
            chat(Tool::ClaudeCode, "plain", Some("C:\\work\\scratch\\"), 7),
            chat(
                Tool::Hub,
                "hub-temp",
                Some("C:\\Users\\a\\AppData\\Local\\Temp\\p"),
                6,
            ),
            chat(
                Tool::ClaudeCode,
                "real",
                Some("C:\\work\\llm-from-scratch"),
                5,
            ),
            chat(
                Tool::ClaudeCode,
                "my-pad",
                Some("C:\\work\\my_scratchpad"),
                3,
            ),
            chat(Tool::ClaudeCode, "inside", Some("C:\\scratch\\my-app"), 4),
        ],
        vec![],
        vec![],
    );
    let ids: Vec<_> = index.loose.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["suffix", "pad", "plain", "hub-temp", "my-pad"]);
    let projects: Vec<_> = index.folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        projects,
        ["C:\\work\\llm-from-scratch", "C:\\scratch\\my-app"]
    );
}

/// T-186: a rename made before or after a model switch shows everywhere, and dropping it gives
/// back the first title, not the name the chat had when it switched.
#[test]
fn a_renamed_chat_keeps_its_original_title_through_a_model_switch() {
    let dir = tempfile::tempdir().unwrap();
    let state = ChatsState::new(Roots::new(dir.path().to_path_buf()), dir.path());
    let chat = |text: &str| state.hub.create(None, "ollama", "m", text).unwrap().id;
    let seg = |id: &str, started_ms| threads::Segment {
        tool: Tool::Hub,
        chat_id: id.into(),
        model: "m".into(),
        model_label: "m".into(),
        source: Some("ollama".into()),
        engine: Some(runs::Engine::Plain),
        effort: None,
        carry: None,
        handoff_text: None,
        handoff_tokens: None,
        is_switch_back: false,
        is_reset: false,
        started_ms,
        start_index: 0,
        left_at_count: None,
    };
    let title = |id: &str| {
        state.list();
        let shown = state.summary(Tool::Hub, id).unwrap().title;
        assert_eq!(state.title(Tool::Hub, id).as_ref(), Some(&shown));
        assert_eq!(state.thread_title(&state.threads.all()[0]), shown);
        shown
    };
    let first = chat("Original question");
    state.rename(Tool::Hub, &first, Some("Mine")).unwrap();
    state.list();
    assert_eq!(state.summary(Tool::Hub, &first).unwrap().title, "Mine");
    let own = state.own_summary(Tool::Hub, &first).unwrap();
    let thread = state.threads.ensure_thread(&own, seg(&first, 1)).unwrap();
    let second = chat("handoff");
    state
        .threads
        .commit_switch(&thread.id, 1, seg(&second, 2))
        .unwrap();
    assert_eq!(title(&second), "Mine");
    state.rename(Tool::Hub, &second, Some("Later")).unwrap();
    assert_eq!(title(&second), "Later");
    state.rename(Tool::Hub, &second, None).unwrap();
    assert_eq!(title(&second), "Original question");

    // An archived chat shows its new name too, though the last scan doesn't hold it.
    state.set_archived(Tool::Hub, &second, true).unwrap();
    state.rename(Tool::Hub, &second, Some("Archived")).unwrap();
    assert_eq!(title(&second), "Archived");
    assert_eq!(state.list_archived().chats[0].title, "Archived");
}

/// T-186: search neither finds nor shows the hidden title line.
#[test]
fn search_leaves_out_the_title_line() {
    let dir = tempfile::tempdir().unwrap();
    let state = ChatsState::new(Roots::new(dir.path().to_path_buf()), dir.path());
    let chat = state.hub.create(None, "ollama", "m", "How long?").unwrap();
    let reply = "<chat-title>Pasta tips</chat-title>\nBoil it.";
    state
        .hub
        .append_message(
            &chat.id,
            hub::StoredMessage::new(hub::StoredRole::Assistant, reply),
        )
        .unwrap();
    assert!(state.search("title", &|| false).hits.is_empty());
    let hits = state.search("boil", &|| false).hits;
    assert_eq!(hits[0].snippet.as_deref(), Some("Boil it."));
}

/// A message sent into a running reply, as Claude Code 2.1.358 saves one it read mid-turn.
fn steered(prompt: serde_json::Value, mode: &str, origin: serde_json::Value) -> String {
    serde_json::json!({"type":"attachment","isSidechain":false,"timestamp":"2026-12-28T09:10:37.914Z",
        "attachment":{"type":"queued_command","prompt":prompt,"commandMode":mode,"origin":origin,
            "hostsOwnTurn":true},"renderedRole":"system"})
    .to_string()
}

#[test]
fn a_message_steered_into_a_reply_stays_in_the_history() {
    let h = home();
    let text = |t: &str| assistant(CWD, serde_json::json!([{"type":"text","text":t}]));
    let p = session(
        h.path(),
        "p",
        "a1",
        &[
            user(CWD, "go"),
            assistant(
                CWD,
                serde_json::json!([{"type":"tool_use","id":"t1","name":"Bash","input":{}}]),
            ),
            steered("use tabs".into(), "prompt", serde_json::Value::Null),
            steered(
                serde_json::json!([{"type":"text","text":"and look at this"}]),
                "prompt",
                serde_json::json!({"kind":"human"}),
            ),
            // The CLI's own notices are not the owner's messages.
            steered(
                "<task-notification>x".into(),
                "prompt",
                serde_json::Value::Null,
            ),
            steered(
                "a task ended".into(),
                "task-notification",
                serde_json::Value::Null,
            ),
            steered(
                "from a peer".into(),
                "prompt",
                serde_json::json!({"kind":"peer"}),
            ),
            text("done"),
        ],
    );
    let (msgs, _) = read_transcript(&p).unwrap();
    let got: Vec<(Role, &str)> = msgs.iter().map(|m| (m.role, m.text.as_str())).collect();
    assert_eq!(
        got,
        vec![
            (Role::User, "go"),
            (Role::Tool, "Bash"),
            (Role::User, "use tabs"),
            (Role::User, "and look at this"),
            (Role::Assistant, "done"),
        ]
    );
    assert!(msgs[2].at_ms.is_some());
    // Threads saved before keep their positions.
    assert_eq!(super::counted_len(&msgs), 3);
}

#[test]
fn a_chat_keeps_the_level_it_runs_at() {
    let h = home();
    let data = tempfile::tempdir().unwrap();
    let reply = |effort: &str| {
        serde_json::json!({"type":"assistant","cwd":CWD,"effort":effort,"message":{"role":"assistant",
            "model":"claude-opus-5-6","content":[{"type":"tool_use","id":"t","name":"Agent",
            "input":{"effort":"low"}}]}})
        .to_string()
    };
    session(
        h.path(),
        "p",
        "ran",
        &[user(CWD, "hi"), reply("medium"), reply("high")],
    );
    // Its only reply is older than the part of the file read first.
    let long = "x".repeat(600 * 1024);
    session(
        h.path(),
        "p",
        "long",
        &[user(CWD, "hi"), reply("max"), user(CWD, &long)],
    );
    // Stopped before a reply began: only what was picked can tell.
    session(h.path(), "p", "stopped", &[user(CWD, "hi")]);
    let state = ChatsState::new(Roots::new(h.path().to_path_buf()), data.path());
    state.list();
    let pick = |model: &str, effort| super::picks::Pick {
        model: model.into(),
        effort: Some(effort),
    };
    state
        .picks
        .set("stopped", pick("haiku", Effort::Low))
        .unwrap();
    state.picks.set("ran", pick("opus", Effort::Low)).unwrap();

    let level = |id: &str| state.effort_of(Tool::ClaudeCode, id);
    assert_eq!(level("ran"), Some(Effort::High));
    assert_eq!(level("long"), Some(Effort::Max));
    assert_eq!(level("stopped"), Some(Effort::Low));
    assert_eq!(state.picked_model("ran"), None, "its file names the model");
    assert_eq!(state.picked_model("stopped").as_deref(), Some("haiku"));

    let t = state.transcript(Tool::ClaudeCode, "ran").unwrap();
    assert_eq!(t.effort, Some(Effort::High));
    let t = state.transcript(Tool::ClaudeCode, "stopped").unwrap();
    assert_eq!(
        (t.model.as_deref(), t.effort),
        (Some("haiku"), Some(Effort::Low))
    );

    // A chat on a Local · API model has no level of Central's.
    let local = super::backends::ChatBackend {
        source: "ollama".into(),
        model: "m".into(),
    };
    state.backends.set("ran", local).unwrap();
    assert_eq!(level("ran"), None);
}

#[test]
fn a_codex_turn_without_a_level_does_not_hide_the_picked_one() {
    let dir = tempfile::tempdir().unwrap();
    let turn = |effort: serde_json::Value| {
        serde_json::json!({"type":"turn_context","payload":{"model":"gpt-6-luna","effort":effort}})
            .to_string()
    };
    let p = dir.path().join("rollout.jsonl");
    let lines = [
        turn("medium".into()),
        turn("low".into()),
        turn(serde_json::Value::Null),
    ];
    fs::write(&p, lines.join("\n")).unwrap();
    assert_eq!(super::codex::last_effort(&p), Some(Effort::Low));
    fs::write(&p, turn("minimal".into())).unwrap();
    assert_eq!(
        super::codex::last_effort(&p),
        None,
        "not a level Central offers"
    );
}

/// T-228: a chat that was moved is listed, resumed and filed by where it works now, also after a
/// restart, and the chats beside it stay where they are.
#[test]
fn a_moved_chat_works_in_its_new_folder_and_stays_under_its_project() {
    let h = home();
    let data = tempfile::tempdir().unwrap();
    let repo = h.path().join("code").join("app");
    std::fs::create_dir_all(&repo).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&repo)
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&["branch", "fix/login"]);
    let cwd = repo.to_string_lossy().to_string();
    session(h.path(), "p", "moved", &[user(&cwd, "Fix it")]);
    session(h.path(), "p", "other", &[user(&cwd, "Ask")]);
    let open = || ChatsState::new(Roots::new(h.path().to_path_buf()), data.path());
    let folder = |chats: &ChatsState, id: &str| {
        let chat = chats.summary(Tool::ClaudeCode, id).unwrap();
        chat.folder.unwrap()
    };

    let chats = open();
    chats.list();
    let to = worktrees::folder_for_branch(&chats.worktrees, &cwd, "fix/login").unwrap();
    chats
        .set_folder(Tool::ClaudeCode, "moved", &to.folder)
        .unwrap();
    // The next send reads this, without a new scan.
    assert_eq!(folder(&chats, "moved"), to.folder);
    assert_eq!(chats.titles_in(&to.folder), vec!["Fix it"]);

    let chats = open();
    let index = chats.list();
    assert_eq!(folder(&chats, "moved"), to.folder);
    assert_eq!(folder(&chats, "other"), cwd);
    assert_eq!(index.branches[&to.folder], "fix/login");
    assert_eq!(index.branches[&cwd], "main");
    // What files it under the project (temp folders themselves are hidden from the sidebar).
    assert_eq!(chats.worktrees.repo_of(&to.folder), Some(cwd.clone()));

    chats.delete_chat(Tool::ClaudeCode, "moved").unwrap();
    session(h.path(), "p", "moved", &[user(&cwd, "Again")]);
    let chats = open();
    chats.list();
    assert_eq!(folder(&chats, "moved"), cwd);
}
