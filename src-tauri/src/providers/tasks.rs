//! Claude Code's task list (T-048). Headless Claude Code plans with `TaskCreate` (`subject`) and
//! `TaskUpdate` (`taskId`, `status`, optional `subject`); ids are "1", "2", ... per session, in
//! creation order. `TaskBoard` replays those calls, live from `claude_cli::Parser` and from a
//! session's JSONL when a chat is opened or resumed, so the chat can show the current list.
//! Antigravity sends its whole list with every `update_steps` call (`steps`: `[{title, status}]`,
//! sometimes as a JSON string); `apply_steps` replaces the list with it.

use serde::Serialize;
use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// One step in the list the chat shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanTask {
    pub id: String,
    pub subject: String,
    /// "pending", "in_progress" or "completed"
    pub status: String,
}

/// Replays task tool calls. A `TaskCreate` after every shown task is finished starts a fresh
/// list (a new plan); the id counter keeps counting, as Claude Code's does.
#[derive(Debug, Default, Clone)]
pub struct TaskBoard {
    created: u32,
    tasks: Vec<PlanTask>,
    /// The team-progress plugin's current plan: title, task titles, done count, finished.
    progress: Progress,
}

/// State of the team-progress plugin's `progress` calls; omitted fields keep their value and a
/// new title starts a fresh plan, as the plugin itself does.
#[derive(Debug, Default, Clone)]
struct Progress {
    title: Option<String>,
    tasks: Vec<String>,
    done: usize,
    finished: bool,
}

/// True for the team-progress plugin's progress tool, whatever MCP prefix it is served under
/// (`mcp__team-progress__progress`, or a plugin-scoped name).
fn is_team_progress(tool: &str) -> bool {
    tool.contains("team-progress") && tool.ends_with("__progress")
}

const MAX_TASKS: usize = 50;
const MAX_SUBJECT_CHARS: usize = 200;

fn clean_subject(s: &str) -> String {
    s.trim().chars().take(MAX_SUBJECT_CHARS).collect()
}

impl TaskBoard {
    /// Applies one tool call; true when the shown list changed. Called by
    /// `claude_cli::Parser::line` and `from_session`.
    pub fn apply(&mut self, tool: &str, input: &Value) -> bool {
        if is_team_progress(tool) {
            return self.apply_progress(input);
        }
        match tool {
            "TaskCreate" => {
                self.created += 1;
                let subject = clean_subject(input["subject"].as_str().unwrap_or_default());
                if subject.is_empty() {
                    return false;
                }
                if self.tasks.iter().all(|t| t.status == "completed") {
                    self.tasks.clear();
                }
                if self.tasks.len() >= MAX_TASKS {
                    return false;
                }
                self.tasks.push(PlanTask {
                    id: self.created.to_string(),
                    subject,
                    status: "pending".into(),
                });
                true
            }
            "TaskUpdate" => {
                let id = match &input["taskId"] {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => return false,
                };
                let Some(pos) = self.tasks.iter().position(|t| t.id == id) else {
                    return false;
                };
                let mut changed = false;
                match input["status"].as_str() {
                    Some("deleted") => {
                        self.tasks.remove(pos);
                        return true;
                    }
                    Some(s @ ("pending" | "in_progress" | "completed"))
                        if self.tasks[pos].status != s =>
                    {
                        self.tasks[pos].status = s.to_string();
                        changed = true;
                    }
                    _ => {}
                }
                if let Some(subject) = input["subject"].as_str().map(clean_subject)
                    && !subject.is_empty()
                    && self.tasks[pos].subject != subject
                {
                    self.tasks[pos].subject = subject;
                    changed = true;
                }
                changed
            }
            _ => false,
        }
    }

    /// Replaces the list with Antigravity's `update_steps` `steps` (an array, or a JSON string
    /// of one); true when the shown list changed. Called by `antigravity::Parser::line` and
    /// `from_agy_logs`.
    pub fn apply_steps(&mut self, steps: &Value) -> bool {
        // The value may arrive JSON-encoded once or twice.
        let mut owned = steps.clone();
        for _ in 0..2 {
            let Value::String(text) = &owned else { break };
            let Ok(parsed) = serde_json::from_str::<Value>(text) else {
                return false;
            };
            owned = parsed;
        }
        let v = &owned;
        let Some(list) = v.as_array() else {
            return false;
        };
        let tasks: Vec<PlanTask> = list
            .iter()
            .filter_map(|s| {
                let subject = clean_subject(
                    s["title"]
                        .as_str()
                        .or(s["name"].as_str())
                        .or(s["description"].as_str())
                        // Grok's plan entries (ACP, T-230).
                        .or(s["content"].as_str())
                        .unwrap_or_default(),
                );
                (!subject.is_empty()).then_some((subject, s["status"].as_str().unwrap_or("")))
            })
            .take(MAX_TASKS)
            .enumerate()
            .map(|(i, (subject, status))| PlanTask {
                id: (i + 1).to_string(),
                subject,
                status: match status.to_ascii_lowercase().as_str() {
                    "in_progress" | "in-progress" | "active" | "running" => "in_progress",
                    "completed" | "complete" | "done" | "finished" => "completed",
                    _ => "pending",
                }
                .to_string(),
            })
            .collect();
        if tasks == self.tasks {
            return false;
        }
        self.tasks = tasks;
        true
    }

    /// Replays the last `update_steps` call in an Antigravity conversation's own logs
    /// (`<brain>/<id>/.system_generated/logs/chunks/transcript/*.jsonl`); empty when there are
    /// none. Called when an Antigravity transcript loads.
    pub fn from_agy_logs(conversation_dir: &Path) -> Self {
        let mut board = Self::default();
        let dir = conversation_dir
            .join(".system_generated")
            .join("logs")
            .join("chunks")
            .join("transcript");
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return board;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
            .collect();
        files.sort();
        for path in files {
            let Ok(file) = std::fs::File::open(&path) else {
                continue;
            };
            for line in BufReader::new(file).lines().map_while(Result::ok) {
                if !line.contains("update_steps") {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                for call in v["tool_calls"].as_array().into_iter().flatten() {
                    if call["name"] == "update_steps" {
                        board.apply_steps(&call["args"]["steps"]);
                    }
                }
            }
        }
        board
    }

    /// Applies a team-progress `progress` call (the owner's CLAUDE.md has Claude report plans
    /// through it): tasks before `done` are completed, the next one is in progress, and all are
    /// completed once `finished` is true. Replaces the shown list; true when it changed.
    fn apply_progress(&mut self, input: &Value) -> bool {
        let p = &mut self.progress;
        if let Some(title) = input["title"].as_str().map(clean_subject)
            && p.title.as_deref() != Some(title.as_str())
        {
            *p = Progress {
                title: Some(title),
                ..Progress::default()
            };
        }
        if let Some(list) = input["tasks"].as_array() {
            p.tasks = list
                .iter()
                .filter_map(|t| t["title"].as_str().or(t.as_str()).map(clean_subject))
                .filter(|t| !t.is_empty())
                .take(MAX_TASKS)
                .collect();
        }
        if let Some(n) = input["done"].as_u64() {
            p.done = n as usize;
        }
        if let Some(f) = input["finished"].as_bool() {
            p.finished = f;
        }
        if p.tasks.is_empty() {
            return false;
        }
        let tasks: Vec<PlanTask> = p
            .tasks
            .iter()
            .enumerate()
            .map(|(i, subject)| PlanTask {
                id: format!("p{}", i + 1),
                subject: subject.clone(),
                status: if p.finished || i < p.done {
                    "completed"
                } else if i == p.done {
                    "in_progress"
                } else {
                    "pending"
                }
                .to_string(),
            })
            .collect();
        if tasks == self.tasks {
            return false;
        }
        self.tasks = tasks;
        true
    }

    /// Marks the shown team-progress plan finished, when that is what the list shows and it
    /// isn't already: a reply that ended normally is done with its plan even if the agent
    /// skipped its last `finished` call. TaskCreate lists are left alone (they span turns).
    /// True when the list changed. Called by `claude_cli::Parser` on a successful result and
    /// by `from_session` at each turn's end.
    pub fn finish_progress(&mut self) -> bool {
        let shows_progress = self.tasks.first().is_some_and(|t| t.id.starts_with('p'));
        if !shows_progress || self.progress.finished {
            return false;
        }
        self.apply_progress(&serde_json::json!({"finished": true}))
    }

    /// The list to show, in creation order.
    pub fn tasks(&self) -> Vec<PlanTask> {
        self.tasks.clone()
    }

    /// Replays the main agent's task calls in a Claude Code session file (subagent lines
    /// skipped). Missing or unreadable files give an empty board. Called when a chat's
    /// transcript loads and before a resumed run, so later ids line up.
    pub fn from_session(path: &Path) -> Self {
        let mut board = Self::default();
        let Ok(file) = std::fs::File::open(path) else {
            return board;
        };
        // Whether the last finished assistant message ended its turn (not a tool call).
        let mut turn_ended = false;
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            // Skip subagent lines before inspecting user prompts or stop reasons.
            if line.contains("\"isSidechain\"")
                && serde_json::from_str::<Value>(&line).is_ok_and(|v| v["isSidechain"] == true)
            {
                continue;
            }
            // A new prompt means the previous reply, and any plan it reported, is over.
            if line.contains("\"type\":\"user\"") && !line.contains("tool_result") {
                board.finish_progress();
                turn_ended = false;
            }
            if line.contains("\"type\":\"assistant\"") {
                if line.contains("\"stop_reason\":\"end_turn\"") {
                    turn_ended = true;
                } else if line.contains("\"stop_reason\":\"tool_use\"") {
                    turn_ended = false;
                }
            }
            // Cheap filter first: most lines are not task calls.
            if !line.contains("\"Task") && !line.contains("team-progress") {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if v["type"] != "assistant" || v["isSidechain"] == true {
                continue;
            }
            for b in v["message"]["content"].as_array().into_iter().flatten() {
                if b["type"] == "tool_use" {
                    board.apply(b["name"].as_str().unwrap_or_default(), &b["input"]);
                }
            }
        }
        if turn_ended {
            board.finish_progress();
        }
        board
    }
}

/// Where Claude Code keeps a session's JSONL: `~/.claude/projects/<folder with every
/// non-alphanumeric character as '-'>/<id>.jsonl`. Used to seed a resumed run's board.
pub fn claude_session_path(home: &Path, folder: &Path, session_id: &str) -> PathBuf {
    let encoded: String = folder
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    home.join(".claude")
        .join("projects")
        .join(encoded)
        .join(format!("{session_id}.jsonl"))
}

/// The session file for `session_id`: the encoded-folder path when it exists, otherwise the
/// first `~/.claude/projects/*/<id>.jsonl` (folder names Claude Code encodes differently, such
/// as very long or non-ASCII paths). Called by `chats::runs::plan_run` to seed a resumed run.
pub fn find_claude_session(home: &Path, folder: &Path, session_id: &str) -> Option<PathBuf> {
    let direct = claude_session_path(home, folder, session_id);
    if direct.is_file() {
        return Some(direct);
    }
    let name = format!("{session_id}.jsonl");
    std::fs::read_dir(home.join(".claude").join("projects"))
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path().join(&name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn subjects(b: &TaskBoard) -> Vec<(String, String)> {
        b.tasks()
            .into_iter()
            .map(|t| (t.subject, t.status))
            .collect()
    }

    #[test]
    fn creates_updates_and_deletes() {
        let mut b = TaskBoard::default();
        assert!(b.apply("TaskCreate", &json!({"subject": "Read code"})));
        assert!(b.apply("TaskCreate", &json!({"subject": "Fix bug"})));
        assert!(b.apply(
            "TaskUpdate",
            &json!({"taskId": "1", "status": "in_progress"})
        ));
        assert!(!b.apply(
            "TaskUpdate",
            &json!({"taskId": "1", "status": "in_progress"})
        ));
        assert!(b.apply("TaskUpdate", &json!({"taskId": 2, "subject": "Fix it"})));
        assert!(!b.apply("TaskUpdate", &json!({"taskId": "9", "status": "completed"})));
        assert_eq!(
            subjects(&b),
            vec![
                ("Read code".into(), "in_progress".into()),
                ("Fix it".into(), "pending".into())
            ]
        );
        assert!(b.apply("TaskUpdate", &json!({"taskId": "2", "status": "deleted"})));
        assert_eq!(b.tasks().len(), 1);
        assert!(!b.apply("Read", &json!({})));
    }

    #[test]
    fn a_new_plan_after_all_done_starts_fresh_and_ids_keep_counting() {
        let mut b = TaskBoard::default();
        b.apply("TaskCreate", &json!({"subject": "A"}));
        b.apply("TaskUpdate", &json!({"taskId": "1", "status": "completed"}));
        b.apply("TaskCreate", &json!({"subject": "B"}));
        let t = b.tasks();
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].id.as_str(), t[0].subject.as_str()), ("2", "B"));
    }

    #[test]
    fn replays_a_session_file_skipping_subagents() {
        let path = std::env::temp_dir().join(format!("hub-tasks-{}.jsonl", std::process::id()));
        let lines = [
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"TaskCreate","input":{"subject":"Plan"}}]}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"tool_use","name":"TaskCreate","input":{"subject":"Sub"}}]}}"#,
            r#"{"type":"user","message":{"content":"Task #1 created"}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"TaskUpdate","input":{"taskId":"1","status":"completed"}}]}}"#,
        ];
        std::fs::write(&path, lines.join("\n")).unwrap();
        let b = TaskBoard::from_session(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(subjects(&b), vec![("Plan".into(), "completed".into())]);
        assert!(
            TaskBoard::from_session(Path::new("missing.jsonl"))
                .tasks()
                .is_empty()
        );
    }

    #[test]
    fn team_progress_calls_become_the_list() {
        let mut b = TaskBoard::default();
        let tool = "mcp__team-progress__progress";
        let tasks = json!([{"title": "Write script", "role": "lead"}, {"title": "Write tests", "role": "lead"}, {"title": "Run tests", "role": "lead"}]);
        assert!(b.apply(
            tool,
            &json!({"title": "Word count", "tasks": tasks, "done": 0})
        ));
        assert_eq!(
            subjects(&b),
            vec![
                ("Write script".into(), "in_progress".into()),
                ("Write tests".into(), "pending".into()),
                ("Run tests".into(), "pending".into())
            ]
        );
        // Omitted fields keep their value.
        assert!(b.apply(tool, &json!({"done": 2})));
        assert_eq!(b.tasks()[2].status, "in_progress");
        assert!(b.apply(tool, &json!({"finished": true})));
        assert!(b.tasks().iter().all(|t| t.status == "completed"));
        // A new title starts a fresh plan; a call with no tasks yet changes nothing.
        assert!(!b.apply(tool, &json!({"title": "Next job", "phase": "triage"})));
        assert!(b.apply(tool, &json!({"tasks": ["One"]})));
        assert_eq!(subjects(&b), vec![("One".into(), "in_progress".into())]);
        assert!(!b.apply("mcp__other__progress", &json!({"tasks": ["X"]})));
    }

    #[test]
    fn a_finished_reply_finishes_its_team_progress_plan() {
        let mut b = TaskBoard::default();
        b.apply(
            "mcp__team-progress__progress",
            &json!({"title": "Job", "tasks": ["A", "B", "C"], "done": 2}),
        );
        assert!(b.finish_progress());
        assert!(b.tasks().iter().all(|t| t.status == "completed"));
        assert!(!b.finish_progress());
        // TaskCreate lists span turns and are left alone.
        let mut c = TaskBoard::default();
        c.apply("TaskCreate", &json!({"subject": "Keep"}));
        assert!(!c.finish_progress());
        assert_eq!(c.tasks()[0].status, "pending");

        let path = std::env::temp_dir().join(format!("hub-tasks-end-{}.jsonl", std::process::id()));
        let lines = [
            r#"{"type":"assistant","message":{"stop_reason":"tool_use","content":[{"type":"tool_use","name":"mcp__team-progress__progress","input":{"title":"J","tasks":["A","B"],"done":1}}]}}"#,
            r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"done"}]}}"#,
        ];
        std::fs::write(&path, lines.join("\n")).unwrap();
        let replayed = TaskBoard::from_session(&path);
        let _ = std::fs::remove_file(&path);
        assert!(replayed.tasks().iter().all(|t| t.status == "completed"));
    }

    #[test]
    fn sidechain_and_prior_turn_end_do_not_finish_active_team_progress() {
        // Sidechain user prompt and end_turn must not close the main agent's active plan.
        let path =
            std::env::temp_dir().join(format!("hub-tasks-sidechain-{}.jsonl", std::process::id()));
        let lines = [
            r#"{"type":"user","message":{"content":"do work"}}"#,
            r#"{"type":"assistant","message":{"stop_reason":"tool_use","content":[{"type":"tool_use","name":"mcp__team-progress__progress","input":{"title":"Main","tasks":["Step 1","Step 2"],"done":0}}]}}"#,
            r#"{"type":"user","isSidechain":true,"message":{"content":"subagent prompt"}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"stop_reason":"end_turn","content":[{"type":"text","text":"subagent done"}]}}"#,
        ];
        std::fs::write(&path, lines.join("\n")).unwrap();
        let replayed = TaskBoard::from_session(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(
            subjects(&replayed),
            vec![
                ("Step 1".into(), "in_progress".into()),
                ("Step 2".into(), "pending".into()),
            ]
        );

        // Turn 1's end_turn must be cleared by Turn 2's user prompt so an unfinished Turn 2 plan stays active.
        let path2 =
            std::env::temp_dir().join(format!("hub-tasks-turn2-{}.jsonl", std::process::id()));
        let lines2 = [
            r#"{"type":"user","message":{"content":"turn 1"}}"#,
            r#"{"type":"assistant","message":{"stop_reason":"end_turn","content":[{"type":"text","text":"ok"}]}}"#,
            r#"{"type":"user","message":{"content":"turn 2"}}"#,
            r#"{"type":"assistant","message":{"stop_reason":null,"content":[{"type":"tool_use","name":"mcp__team-progress__progress","input":{"title":"Turn 2","tasks":["Alpha","Beta"],"done":1}}]}}"#,
        ];
        std::fs::write(&path2, lines2.join("\n")).unwrap();
        let replayed2 = TaskBoard::from_session(&path2);
        let _ = std::fs::remove_file(&path2);
        assert_eq!(
            subjects(&replayed2),
            vec![
                ("Alpha".into(), "completed".into()),
                ("Beta".into(), "in_progress".into()),
            ]
        );
    }

    #[test]
    fn antigravity_steps_replace_the_list() {
        let mut b = TaskBoard::default();
        let raw = r#"[{"status":"done","title":"Prepare"},{"status":"in_progress","title":"Build"},{"status":"pending","title":"Test"}]"#;
        assert!(b.apply_steps(&json!(raw)));
        assert!(!b.apply_steps(&json!(raw)));
        assert_eq!(
            subjects(&b),
            vec![
                ("Prepare".into(), "completed".into()),
                ("Build".into(), "in_progress".into()),
                ("Test".into(), "pending".into())
            ]
        );
        // Double-encoded and as a plain array both work.
        assert!(b.apply_steps(&json!(
            serde_json::to_string(&json!([{"title": "Only", "status": "pending"}])).unwrap()
        )));
        assert_eq!(b.tasks().len(), 1);
        assert!(b.apply_steps(&json!([{"title": "A", "status": "completed"}])));
        assert!(!b.apply_steps(&json!("not json")));
    }

    #[test]
    fn replays_antigravity_logs() {
        let dir = std::env::temp_dir().join(format!("hub-agy-tasks-{}", std::process::id()));
        let logs = dir.join(".system_generated/logs/chunks/transcript");
        std::fs::create_dir_all(&logs).unwrap();
        let call = |steps: &str| {
            json!({"tool_calls": [{"name": "update_steps", "args": {"steps": steps}}]}).to_string()
        };
        std::fs::write(
            logs.join("00000000.jsonl"),
            call(r#"[{"status":"in_progress","title":"One"}]"#),
        )
        .unwrap();
        std::fs::write(
            logs.join("00000001.jsonl"),
            call(
                r#"[{"status":"completed","title":"One"},{"status":"in_progress","title":"Two"}]"#,
            ),
        )
        .unwrap();
        let b = TaskBoard::from_agy_logs(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            subjects(&b),
            vec![
                ("One".into(), "completed".into()),
                ("Two".into(), "in_progress".into())
            ]
        );
        assert!(
            TaskBoard::from_agy_logs(Path::new("missing"))
                .tasks()
                .is_empty()
        );
    }

    #[test]
    fn session_path_encodes_the_folder() {
        let p = claude_session_path(
            Path::new("C:\\Users\\me"),
            Path::new("C:\\Documents\\Script\\Central Hub"),
            "abc",
        );
        assert!(p.ends_with("projects\\C--Documents-Script-Central-Hub\\abc.jsonl"));
    }
}
