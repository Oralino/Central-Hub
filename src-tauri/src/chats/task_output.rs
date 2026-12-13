//! Live output of a background command or subagent (T-075). Claude Code writes what a background command
//! prints to `<temp>\claude\<project>\<session>\tasks\<task id>.output`. The panel shows the end of
//! that file when the owner opens the task. A subagent has no readable output file; its transcript
//! is `~\.claude\projects\<project>\<session>\subagents\agent-<task id>.jsonl`, shown here as
//! plain text (what it says and which tools it runs). Read only, and only those two places: both
//! ids must be plain names, so no path can leave the folder.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use serde::Serialize;
use serde_json::Value;

use super::runs::valid_id;

/// The most of a task's output the panel gets: its last 64 KB.
const TAIL: u64 = 64 * 1024;
/// How much of a subagent's transcript is read before it is turned into text. A transcript line is
/// JSON and one tool result can fill hundreds of KB, so a 64 KB cut would often hold no whole line.
const AGENT_TAILS: [u64; 3] = [1024 * 1024, 4 * 1024 * 1024, 16 * 1024 * 1024];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutput {
    /// False until the CLI has created the file (a task that has printed nothing yet).
    pub found: bool,
    pub text: String,
    /// True when the start was cut off to keep the answer small.
    pub truncated: bool,
}

/// Looks for `<root>\*\<chat>\<folder>\<file>`. The project folder's name is the CLI's own (a
/// hash of the working folder), so every folder under `root` is tried. A resumed chat can run
/// under a newer session id than the hub's chat id, so when the chat's own folder has no such
/// file, any session's folder with that file will do (task ids are random).
fn find_file(root: &Path, chat_id: &str, folder: &str, file: &str) -> Option<PathBuf> {
    // The panel asks again every second while a task runs, and the search walks every project
    // folder: remember where the file was (task ids are random, so the key is the file's name).
    static FOUND: OnceLock<Mutex<HashMap<PathBuf, PathBuf>>> = OnceLock::new();
    let key = root.join(folder).join(file);
    let cache = FOUND.get_or_init(Default::default);
    let hit = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .filter(|p| p.is_file())
        .cloned();
    if hit.is_some() {
        return hit;
    }
    let found = search_file(root, chat_id, folder, file)?;
    let mut map = cache.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 256 {
        map.clear();
    }
    map.insert(key, found.clone());
    Some(found)
}

fn search_file(root: &Path, chat_id: &str, folder: &str, file: &str) -> Option<PathBuf> {
    let projects: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|d| d.path())
        .collect();
    projects
        .iter()
        .map(|p| p.join(chat_id).join(folder).join(file))
        .find(|p| p.is_file())
        .or_else(|| {
            projects
                .iter()
                .filter_map(|p| std::fs::read_dir(p).ok())
                .flat_map(|d| d.flatten())
                .map(|session| session.path().join(folder).join(file))
                .find(|p| p.is_file())
        })
}

/// A command's output file: `<root>\*\<chat>\tasks\<task>.output`.
fn find_output(root: &Path, chat_id: &str, task_id: &str) -> Option<PathBuf> {
    find_file(root, chat_id, "tasks", &format!("{task_id}.output"))
}

/// The last `tail` bytes of a file as text, from a whole line (called by `read_in` and `read_agent`).
/// Returns the text, whether the start was cut off, and whether the cut left at least one whole
/// line (false only when the tail was one broken line, so a larger tail could show more).
fn read_tail(path: &Path, tail: u64) -> std::io::Result<(String, bool, bool)> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let truncated = len > tail;
    if truncated {
        file.seek(SeekFrom::Start(len - tail))?;
    }
    let mut bytes = Vec::new();
    file.take(tail).read_to_end(&mut bytes)?;
    let mut text = String::from_utf8_lossy(&bytes).into_owned();
    let mut whole_line = true;
    if truncated {
        // A cut can land inside a line; drop the broken first one.
        match text.find('\n') {
            Some(i) => {
                text.drain(..=i);
            }
            None => whole_line = false,
        }
    }
    Ok((text, truncated, whole_line))
}

/// A subagent's transcript: `<root>\*\<chat>\subagents\agent-<task>.jsonl`.
fn find_agent(root: &Path, chat_id: &str, task_id: &str) -> Option<PathBuf> {
    find_file(
        root,
        chat_id,
        "subagents",
        &format!("agent-{task_id}.jsonl"),
    )
}

fn clip(text: &str, n: usize) -> String {
    let one: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let one = one.trim();
    if one.chars().count() > n {
        format!("{}…", one.chars().take(n).collect::<String>())
    } else {
        one.to_string()
    }
}

/// The part of a tool call worth showing: its command, file, pattern or address.
fn tool_summary(input: &Value) -> String {
    for key in [
        "command",
        "file_path",
        "path",
        "pattern",
        "url",
        "query",
        "description",
    ] {
        if let Some(v) = input[key].as_str() {
            return clip(v, 160);
        }
    }
    String::new()
}

/// One transcript line as plain text: the agent's words, its tool calls, and a short echo of
/// what each call returned. Lines of any other kind give nothing.
fn render_line(v: &Value, first_user: &mut bool) -> String {
    let content = &v["message"]["content"];
    let mut out = String::new();
    match v["type"].as_str() {
        Some("assistant") => {
            for block in content.as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("text") => {
                        let t = block["text"].as_str().unwrap_or_default().trim();
                        if !t.is_empty() {
                            out.push_str(t);
                            out.push('\n');
                        }
                    }
                    Some("tool_use") => {
                        let name = block["name"].as_str().unwrap_or("tool");
                        out.push_str(&format!("→ {name} {}\n", tool_summary(&block["input"])));
                    }
                    _ => {}
                }
            }
        }
        Some("user") => {
            let text = match content {
                Value::String(t) => Some(t.as_str()),
                _ => None,
            };
            if let Some(t) = text.filter(|_| *first_user) {
                *first_user = false;
                out.push_str(&format!("Task: {}\n\n", clip(t, 600)));
            }
            for block in content.as_array().into_iter().flatten() {
                match block["type"].as_str() {
                    Some("tool_result") => {
                        let body = match &block["content"] {
                            Value::String(t) => t.clone(),
                            Value::Array(a) => a
                                .iter()
                                .filter_map(|b| b["text"].as_str())
                                .collect::<Vec<_>>()
                                .join(" "),
                            _ => String::new(),
                        };
                        out.push_str(&format!("   ↳ {}\n", clip(&body, 120)));
                    }
                    Some("text") if *first_user => {
                        *first_user = false;
                        let t = block["text"].as_str().unwrap_or_default();
                        out.push_str(&format!("Task: {}\n\n", clip(t, 600)));
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    out
}

/// A subagent's transcript tail as plain text.
fn read_agent(path: &Path) -> std::io::Result<(String, bool)> {
    // A line bigger than the tail leaves no whole line to show, so the tail grows (up to the last
    // size); a transcript whose last line is bigger than that shows nothing.
    let mut result = (String::new(), false);
    for tail in AGENT_TAILS {
        let (raw, truncated, whole_line) = read_tail(path, tail)?;
        let mut first_user = !truncated;
        let text: String = raw
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .map(|v| render_line(&v, &mut first_user))
            .collect();
        // Only a tail that was one broken line is worth a bigger one: lines that all render to
        // nothing would otherwise be re-read at every poll.
        let retry = !whole_line;
        result = (text, truncated);
        if !retry {
            break;
        }
    }
    Ok(result)
}

fn read_in(root: &Path, chat_id: &str, task_id: &str) -> Result<TaskOutput, String> {
    if !valid_id(chat_id) || !valid_id(task_id) {
        return Err("That task's id isn't valid.".into());
    }
    let Some(path) = find_output(root, chat_id, task_id) else {
        return Ok(TaskOutput {
            found: false,
            text: String::new(),
            truncated: false,
        });
    };
    let (text, truncated, _) =
        read_tail(&path, TAIL).map_err(|e| format!("Couldn't read the task's output: {e}"))?;
    Ok(TaskOutput {
        found: true,
        text,
        truncated,
    })
}

fn read_agent_in(root: &Path, chat_id: &str, task_id: &str) -> Result<TaskOutput, String> {
    if !valid_id(chat_id) || !valid_id(task_id) {
        return Err("That task's id isn't valid.".into());
    }
    let Some(path) = find_agent(root, chat_id, task_id) else {
        return Ok(TaskOutput {
            found: false,
            text: String::new(),
            truncated: false,
        });
    };
    let (text, truncated) =
        read_agent(&path).map_err(|e| format!("Couldn't read the subagent's transcript: {e}"))?;
    Ok(TaskOutput {
        found: true,
        text,
        truncated,
    })
}

/// The end of a background command's output, or a subagent's transcript as plain text, for the
/// side panel's task tab.
#[tauri::command(async)]
pub fn read_background_output(
    chat_id: String,
    task_id: String,
    agent: bool,
) -> Result<TaskOutput, String> {
    if agent {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .ok_or("The home folder isn't known.")?;
        return read_agent_in(&home.join(".claude").join("projects"), &chat_id, &task_id);
    }
    read_in(&std::env::temp_dir().join("claude"), &chat_id, &task_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(root: &Path, project: &str, chat: &str, task: &str, text: &str) {
        let dir = root.join(project).join(chat).join("tasks");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{task}.output")), text).unwrap();
    }

    #[test]
    fn the_output_is_found_under_any_project_folder() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "aaaa", "other", "t1", "not this one");
        write(tmp.path(), "bbbb", "chat-1", "t1", "hello\nworld\n");
        let out = read_in(tmp.path(), "chat-1", "t1").unwrap();
        assert!(out.found && !out.truncated);
        assert_eq!(out.text, "hello\nworld\n");
    }

    #[test]
    fn a_resumed_chat_finds_its_task_under_the_newer_session() {
        let tmp = tempfile::tempdir().unwrap();
        write(
            tmp.path(),
            "bbbb",
            "newer-session",
            "t9",
            "from the new session",
        );
        let out = read_in(tmp.path(), "old-chat", "t9").unwrap();
        assert!(out.found);
        assert_eq!(out.text, "from the new session");
    }

    #[test]
    fn a_task_that_printed_nothing_yet_is_not_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        let out = read_in(tmp.path(), "chat-1", "t1").unwrap();
        assert!(!out.found && out.text.is_empty());
    }

    #[test]
    fn only_the_end_of_a_long_output_comes_back() {
        let tmp = tempfile::tempdir().unwrap();
        let line = "0123456789abcdef\n";
        let text = line.repeat(10_000);
        write(tmp.path(), "p", "c", "t", &text);
        let out = read_in(tmp.path(), "c", "t").unwrap();
        assert!(out.truncated);
        assert!(out.text.len() as u64 <= TAIL);
        // Starts on a whole line.
        assert!(out.text.starts_with("0123456789abcdef"));
        assert!(out.text.ends_with('\n'));
    }

    #[test]
    fn a_transcript_line_bigger_than_the_output_tail_still_shows() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("proj").join("chat-1").join("subagents");
        std::fs::create_dir_all(&dir).unwrap();
        let big = "x".repeat(200 * 1024);
        let lines = [
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Reading it."}]}}"#.to_string(),
            format!(
                r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","content":"{big}"}}]}}}}"#
            ),
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Done reading."}]}}"#.to_string(),
        ];
        std::fs::write(
            dir.join("agent-big.jsonl"),
            lines.join(
                "
",
            ),
        )
        .unwrap();
        let out = read_agent_in(tmp.path(), "chat-1", "big").unwrap();
        assert!(out.found);
        assert!(
            out.text.contains("Done reading."),
            "text was: {}",
            out.text.len()
        );
    }

    #[test]
    fn a_transcript_line_over_a_megabyte_still_shows_the_whole_lines_around_it() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("proj").join("chat-1").join("subagents");
        std::fs::create_dir_all(&dir).unwrap();
        let big = "x".repeat(2 * 1024 * 1024);
        let lines = [
            format!(
                r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","content":"{big}"}}]}}}}"#
            ),
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Last words."}]}}"#.to_string(),
        ];
        std::fs::write(
            dir.join("agent-huge.jsonl"),
            lines.join(
                "
",
            ),
        )
        .unwrap();
        let out = read_agent_in(tmp.path(), "chat-1", "huge").unwrap();
        assert!(out.text.contains("Last words."));
    }

    #[test]
    fn a_last_line_over_a_megabyte_makes_the_tail_grow_until_a_whole_line_fits() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("proj").join("chat-1").join("subagents");
        std::fs::create_dir_all(&dir).unwrap();
        let big = "x".repeat(2 * 1024 * 1024);
        let lines = [
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Earlier words."}]}}"#.to_string(),
            format!(
                r#"{{"type":"user","message":{{"role":"user","content":[{{"type":"tool_result","content":"{big}"}}]}}}}"#
            ),
        ];
        std::fs::write(
            dir.join("agent-last.jsonl"),
            lines.join(
                "
",
            ),
        )
        .unwrap();
        let out = read_agent_in(tmp.path(), "chat-1", "last").unwrap();
        assert!(out.text.contains("Earlier words."));
    }

    #[test]
    fn a_found_file_is_remembered_and_forgotten_when_it_goes() {
        let tmp = tempfile::tempdir().unwrap();
        write(tmp.path(), "aaaa", "chat-9", "tc", "first");
        assert_eq!(read_in(tmp.path(), "chat-9", "tc").unwrap().text, "first");
        let file = tmp.path().join("aaaa/chat-9/tasks/tc.output");
        std::fs::remove_file(&file).unwrap();
        assert!(!read_in(tmp.path(), "chat-9", "tc").unwrap().found);
        write(tmp.path(), "bbbb", "chat-9", "tc", "moved");
        assert_eq!(read_in(tmp.path(), "chat-9", "tc").unwrap().text, "moved");
    }

    #[test]
    fn a_subagent_transcript_reads_as_plain_text() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("proj").join("chat-1").join("subagents");
        std::fs::create_dir_all(&dir).unwrap();
        let lines = [
            r#"{"type":"user","message":{"role":"user","content":"Find the config loader"}}"#,
            r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Looking now."},{"type":"tool_use","name":"Grep","input":{"pattern":"fn load_config"}}]}}"#,
            r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"src/config.rs:12"}]}}"#,
            r#"{"type":"queue-operation","operation":"enqueue"}"#,
            "not json at all",
        ];
        std::fs::write(dir.join("agent-a1b2.jsonl"), lines.join("\n")).unwrap();
        let out = read_agent_in(tmp.path(), "chat-1", "a1b2").unwrap();
        assert!(out.found);
        assert!(out.text.starts_with("Task: Find the config loader"));
        assert!(out.text.contains("Looking now."));
        assert!(out.text.contains("→ Grep fn load_config"));
        assert!(out.text.contains("↳ src/config.rs:12"));
        assert!(!out.text.contains("queue-operation"));
    }

    #[test]
    fn a_missing_subagent_transcript_is_not_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!read_agent_in(tmp.path(), "c", "a1").unwrap().found);
        assert!(read_agent_in(tmp.path(), "..", "a1").is_err());
    }

    #[test]
    fn ids_that_could_leave_the_folder_are_refused() {
        let tmp = tempfile::tempdir().unwrap();
        for bad in ["..", "a/b", "a\\b", "", "-x"] {
            assert!(read_in(tmp.path(), bad, "t").is_err(), "{bad}");
            assert!(read_in(tmp.path(), "c", bad).is_err(), "{bad}");
        }
    }
}
