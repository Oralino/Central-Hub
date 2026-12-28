//! Prompt compression for the API router (T-193): shortens what commands printed before a request
//! goes to a provider. Pure, called by `routing::relay` on the Chat Completions body.
//!
//! Only tool results change. The owner's words, system prompts, the model's own text and files
//! read with a file tool stay exact, since an edit needs the exact text. Every rule but the last
//! (`fit_window`) depends only on the output itself and what came before it, so an old message
//! looks the same on every turn and the provider's prompt cache keeps working.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How much is taken out. The owner's setting; `Standard` drops only noise and repeats.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Off,
    #[default]
    Standard,
    /// Also cuts the middle out of long command output, and shortens the oldest results when
    /// the conversation nearly fills the model's context window.
    Strong,
}

/// Results shorter than this are left alone: a note would save next to nothing.
const MIN_CHARS: usize = 400;
/// Equal or passing lines in a row before they are folded into one note.
const MIN_RUN: usize = 4;
/// Strong: output longer than this keeps its start, its end and the lines that report problems.
const LONG_LINES: usize = 220;
const HEAD_LINES: usize = 40;
const TAIL_LINES: usize = 100;
/// Strong: at most this many problem lines from the middle.
const MAX_KEPT_MIDDLE: usize = 60;
/// Strong: the newest results that `fit_window` never shortens.
const RECENT_RESULTS: usize = 6;

/// Shortens the tool results in a Chat Completions `body` and returns the characters saved.
/// `window` is the model's context window in tokens, when known.
pub fn compress(body: &mut Value, level: Level, window: Option<u64>) -> usize {
    if level == Level::Off {
        return 0;
    }
    let before = tool_chars(body);
    let shells = shell_calls(body);
    let mut seen: HashMap<u64, usize> = HashMap::new();
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut nth = 0;
    for m in messages.iter_mut().filter(|m| m["role"] == "tool") {
        nth += 1;
        let shell = m["tool_call_id"].as_str().and_then(|id| shells.get(id)) == Some(&true);
        let Some(text) = m.get_mut("content").and_then(string_content) else {
            continue;
        };
        if text.len() < MIN_CHARS {
            continue;
        }
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        if let Some(first) = seen.get(&h.finish()) {
            let back = nth - first;
            *text = format!("[Central: the same output as {back} tool results earlier.]");
            continue;
        }
        seen.insert(h.finish(), nth);
        if shell {
            let short = shorten_output(text, level);
            if short.len() < text.len() {
                *text = short;
            }
        }
    }
    if level == Level::Strong
        && let Some(window) = window
    {
        fit_window(body, window);
    }
    before.saturating_sub(tool_chars(body))
}

/// The text of a message's content: a plain string, or the only part when that is text.
fn string_content(content: &mut Value) -> Option<&mut String> {
    match content {
        Value::String(s) => Some(s),
        Value::Array(parts) if parts.len() == 1 => match parts[0].get_mut("text") {
            Some(Value::String(s)) => Some(s),
            _ => None,
        },
        _ => None,
    }
}

fn tool_chars(body: &Value) -> usize {
    let messages = body["messages"].as_array().map(Vec::as_slice);
    messages
        .unwrap_or_default()
        .iter()
        .filter(|m| m["role"] == "tool")
        .map(|m| match &m["content"] {
            Value::String(s) => s.len(),
            Value::Array(parts) => parts
                .iter()
                .filter_map(|p| p["text"].as_str())
                .map(str::len)
                .sum(),
            _ => 0,
        })
        .sum()
}

/// For each tool call id: whether the tool runs commands. A command that only prints files
/// (`cat`, `Get-Content`, `sed -n`) counts as reading, so its text stays exact.
fn shell_calls(body: &Value) -> HashMap<String, bool> {
    let messages = body["messages"].as_array().map(Vec::as_slice);
    let mut out = HashMap::new();
    for call in messages
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m["tool_calls"].as_array())
        .flatten()
    {
        let (Some(id), Some(name)) = (call["id"].as_str(), call["function"]["name"].as_str())
        else {
            continue;
        };
        let name = name.to_ascii_lowercase();
        let runs = ["bash", "shell", "exec", "command", "terminal"]
            .iter()
            .any(|w| name.contains(w));
        let args = call["function"]["arguments"].as_str().unwrap_or_default();
        out.insert(id.to_string(), runs && !prints_files(args));
    }
    out
}

/// True when a command prints file contents, in any part of a chain (`cd x && cat y`).
fn prints_files(args: &str) -> bool {
    const READERS: [&str; 10] = [
        "cat",
        "type",
        "head",
        "tail",
        "sed",
        "bat",
        "get-content",
        "gc",
        "git show",
        "git diff",
    ];
    let args = args.to_ascii_lowercase().replace("\\n", "\n");
    args.split(['"', '\'', ';', '&', '|', '\n', '(', ','])
        .map(str::trim_start)
        .any(|part| {
            READERS.iter().any(|r| {
                part.strip_prefix(r)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
            })
        })
}

/// One command's output without colour codes, redrawn progress lines, long blank gaps, repeated
/// lines and runs of passing tests; `Strong` also cuts the middle of long output.
fn shorten_output(text: &str, level: Level) -> String {
    let clean = strip_ansi(text);
    // A progress bar redraws its line after a carriage return: only the last drawing counts.
    let lines: Vec<&str> = clean
        .split('\n')
        .map(|l| {
            let l = l.trim_end_matches('\r');
            l.rsplit('\r').next().unwrap_or(l).trim_end()
        })
        .collect();
    let folded = fold_runs(&lines);
    if level == Level::Strong && folded.len() > LONG_LINES {
        cut_middle(&folded).join("\n")
    } else {
        folded.join("\n")
    }
}

/// Removes terminal escape sequences (colours, cursor moves, window titles).
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            out.push(c);
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one letter-like final character.
            Some('[') => {
                while let Some(&n) = chars.peek() {
                    if n == '\n' {
                        break;
                    }
                    chars.next();
                    if ('@'..='~').contains(&n) {
                        break;
                    }
                }
            }
            // OSC (titles, links): up to BEL or ESC \.
            Some(']') => {
                while let Some(&n) = chars.peek() {
                    if n == '\n' {
                        break;
                    }
                    chars.next();
                    if n == '\u{7}' {
                        break;
                    }
                    if n == '\u{1b}' {
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Folds equal lines in a row, passing-test lines in a row, and gaps of blank lines.
fn fold_runs(lines: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let same = lines[i..].iter().take_while(|l| **l == line).count();
        if line.is_empty() {
            out.extend(std::iter::repeat_n(String::new(), same.min(1)));
            i += same;
            continue;
        }
        if same >= MIN_RUN {
            out.push(line.to_string());
            out.push(format!("[Central: that line {} more times]", same - 1));
            i += same;
            continue;
        }
        let passing = lines[i..].iter().take_while(|l| is_passing(l)).count();
        if passing >= MIN_RUN {
            out.push(format!("[Central: {passing} passing tests left out]"));
            i += passing;
            continue;
        }
        out.push(line.to_string());
        i += 1;
    }
    out
}

/// One test runner line that says a single test passed (cargo, pytest -v, Go, Vitest and Jest).
fn is_passing(line: &str) -> bool {
    let l = line.trim();
    (l.starts_with("test ") && l.ends_with(" ... ok"))
        || l.starts_with("--- PASS: ")
        || l.starts_with("✓ ")
        || l.starts_with("√ ")
        || (l.contains("::") && l.contains(" PASSED"))
}

/// A line that reports a problem and is kept from the middle of long output.
fn is_problem(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    [
        "error",
        "warning",
        "failed",
        "failure",
        "panicked",
        "exception",
        "traceback",
        "fatal",
        "not found",
        "denied",
        "assert",
    ]
    .iter()
    .any(|w| l.contains(w))
}

/// Keeps the start, the end, and the problem lines (each with the line after it) between them.
fn cut_middle(lines: &[String]) -> Vec<String> {
    let end = lines.len() - TAIL_LINES;
    let mut out: Vec<String> = lines[..HEAD_LINES].to_vec();
    let (mut kept, mut left_out) = (0, 0);
    let note =
        |n: usize| format!("[Central: {n} lines left out; run it again with a filter to see them]");
    for i in HEAD_LINES..end {
        let wanted = is_problem(&lines[i]) || (i > HEAD_LINES && is_problem(&lines[i - 1]));
        if wanted && kept < MAX_KEPT_MIDDLE {
            if left_out > 0 {
                out.push(note(left_out));
                left_out = 0;
            }
            out.push(lines[i].clone());
            kept += 1;
        } else {
            left_out += 1;
        }
    }
    if left_out > 0 {
        out.push(note(left_out));
    }
    out.extend_from_slice(&lines[end..]);
    out
}

/// When the request nears the model's window (over 3/4, at about 4 characters a token), replaces
/// the oldest tool results with a note until it is under half. The big step is on purpose: it
/// changes old messages, so it should happen rarely, not a little on every turn.
fn fit_window(body: &mut Value, window: u64) {
    let budget = usize::try_from(window.saturating_mul(4)).unwrap_or(usize::MAX);
    let mut size = body.to_string().len();
    if size <= budget / 4 * 3 {
        return;
    }
    let Some(messages) = body.get_mut("messages").and_then(Value::as_array_mut) else {
        return;
    };
    let mut results: Vec<&mut Value> = messages
        .iter_mut()
        .filter(|m| m["role"] == "tool")
        .collect();
    let old = results.len().saturating_sub(RECENT_RESULTS);
    for m in results.iter_mut().take(old) {
        if size <= budget / 2 {
            return;
        }
        if let Some(text) = m.get_mut("content").and_then(string_content)
            && text.len() >= MIN_CHARS
        {
            size = size.saturating_sub(text.len());
            *text = "[Central: an old tool result was left out to fit the model's context; run the tool again if you need it.]".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A conversation with one tool call and its result per (tool, arguments, output).
    fn chat(calls: &[(&str, &str, &str)]) -> Value {
        let mut messages = vec![json!({ "role": "user", "content": "please  just\n\n\n\nfix it" })];
        for (i, (tool, args, output)) in calls.iter().enumerate() {
            let id = format!("c{i}");
            messages.push(json!({ "role": "assistant", "tool_calls": [{ "id": id, "type": "function", "function": { "name": tool, "arguments": args } }] }));
            messages.push(json!({ "role": "tool", "tool_call_id": id, "content": output }));
        }
        json!({ "model": "m", "messages": messages })
    }
    fn result(body: &Value, nth: usize) -> &str {
        body["messages"][nth * 2 + 2]["content"].as_str().unwrap()
    }
    const RUN: &str = r#"{"command":"cargo test"}"#;

    #[test]
    fn cleans_command_output_and_keeps_failures() {
        let mut out =
            String::from("\u{1b}[32mCompiling\u{1b}[0m hub\r\n10%\r55%\r100% done\n\n\n\n");
        for i in 0..50 {
            out += &format!("test a::t{i} ... ok\n");
        }
        out += "test b::bad ... FAILED\n";
        out += &"waiting\n".repeat(30);
        let mut body = chat(&[("Bash", RUN, &out)]);
        let saved = compress(&mut body, Level::Standard, None);
        assert_eq!(
            result(&body, 0),
            "Compiling hub\n100% done\n\n[Central: 50 passing tests left out]\ntest b::bad ... FAILED\nwaiting\n[Central: that line 29 more times]\n"
        );
        assert_eq!(saved, out.len() - result(&body, 0).len());
        assert_eq!(body["messages"][0]["content"], "please  just\n\n\n\nfix it");
    }

    #[test]
    fn files_stay_exact() {
        let file = "    }\n".repeat(200);
        for (tool, args) in [
            ("Read", r#"{"file_path":"a.rs"}"#),
            ("Bash", r#"{"command":"cat a.rs"}"#),
            ("Bash", r#"{"command":"cd src && sed -n 1,200p a.rs"}"#),
            ("Bash", r#"{"command":"git diff"}"#),
            (
                "shell",
                r#"{"command":["powershell","-Command","Get-Content a.rs"]}"#,
            ),
        ] {
            let mut body = chat(&[(tool, args, &file)]);
            assert_eq!(compress(&mut body, Level::Strong, None), 0, "{args}");
            assert_eq!(result(&body, 0), file, "{args}");
        }
        assert!(!prints_files(r#"{"command":"cargo test --test category"}"#));
    }

    #[test]
    fn the_same_output_twice_points_back() {
        let text = "line of text\nother\n".repeat(40);
        let mut body = chat(&[
            ("Read", "{}", &text),
            ("Grep", "{}", "x"),
            ("Read", "{}", &text),
        ]);
        assert!(compress(&mut body, Level::Standard, None) > 0);
        assert_eq!(result(&body, 0), text);
        assert_eq!(
            result(&body, 2),
            "[Central: the same output as 2 tool results earlier.]"
        );
    }

    /// The prompt cache needs old messages to look the same when the chat grows.
    #[test]
    fn earlier_messages_do_not_change_when_the_chat_grows() {
        let long: String = (0..600).map(|i| format!("step {i}\n")).collect();
        let first = [("Bash", RUN, long.as_str())];
        let more = [
            ("Bash", RUN, long.as_str()),
            ("Bash", RUN, "ok"),
            ("Bash", RUN, long.as_str()),
        ];
        for level in [Level::Standard, Level::Strong] {
            let (mut a, mut b) = (chat(&first), chat(&more));
            compress(&mut a, level, Some(200_000));
            compress(&mut b, level, Some(200_000));
            assert_eq!(result(&a, 0), result(&b, 0));
        }
    }

    #[test]
    fn strong_keeps_start_end_and_problems_of_long_output() {
        let out: String = (0..1000)
            .map(|i| {
                if i == 500 {
                    "error[E0308]: mismatched\n".to_string()
                } else {
                    format!("step {i}\n")
                }
            })
            .collect();
        let mut body = chat(&[("Bash", RUN, &out)]);
        assert_eq!(compress(&mut body.clone(), Level::Standard, None), 0);
        compress(&mut body, Level::Strong, None);
        let text = result(&body, 0);
        for part in [
            "step 0\n",
            "step 39\n",
            "error[E0308]: mismatched\nstep 501\n",
            "step 999",
            "lines left out",
        ] {
            assert!(text.contains(part), "{part}");
        }
        assert!(!text.contains("step 300\n") && text.lines().count() < 150);
    }

    #[test]
    fn strong_drops_the_oldest_results_only_near_the_window() {
        let outs: Vec<String> = (0..12).map(|i| format!("{i} ").repeat(2000)).collect();
        let calls: Vec<(&str, &str, &str)> =
            outs.iter().map(|o| ("Read", "{}", o.as_str())).collect();
        let mut roomy = chat(&calls);
        assert_eq!(compress(&mut roomy, Level::Strong, Some(200_000)), 0);
        let mut tight = chat(&calls);
        assert!(compress(&mut tight, Level::Strong, Some(12_000)) > 0);
        assert!(result(&tight, 0).starts_with("[Central: an old tool result"));
        assert_eq!(result(&tight, 11), outs[11]);
        assert_eq!(result(&tight, 6), outs[6]);
    }

    #[test]
    fn off_and_odd_bodies_change_nothing() {
        let mut body = chat(&[("Bash", RUN, &"x\n".repeat(500))]);
        let same = body.clone();
        assert_eq!(compress(&mut body, Level::Off, Some(1)), 0);
        assert_eq!(body, same);
        for mut odd in [
            json!(null),
            json!({}),
            json!({ "messages": [1, { "role": "tool" }, { "role": "tool", "content": [] }] }),
        ] {
            let same = odd.clone();
            assert_eq!(compress(&mut odd, Level::Strong, Some(1)), 0);
            assert_eq!(odd, same);
        }
        assert_eq!(strip_ansi("a\u{1b}"), "a");
        assert_eq!(strip_ansi("a\u{1b}[31"), "a");
    }
}
