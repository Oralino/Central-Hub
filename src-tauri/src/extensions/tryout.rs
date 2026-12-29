//! Starts a server that runs on this PC once, right after the owner added it (T-212). The first
//! start downloads the package, which can outlast what a chat waits for: Codex then answers without
//! the server. It also shows at once whether the server works with the command and keys it was given.
//! Never before the owner's approval: the command is read back from the tool's own config.
//! Called by `signin::extension_try`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::writer;
use crate::providers::ProviderEvent;
use crate::providers::process::{CliCommand, Limits, start_interactive_plain};

/// Long enough for a big package on a slow line.
const WAIT: Duration = Duration::from_secs(180);

/// Starts `entry` (as the tool stores it), asks for its MCP greeting and ends it again, with
/// everything it started. `Err` says why it didn't answer, without the values it was given.
pub fn run(entry: &Value, cancel: &AtomicBool) -> Result<(), String> {
    run_for(entry, cancel, WAIT)
}

fn run_for(entry: &Value, cancel: &AtomicBool, wait: Duration) -> Result<(), String> {
    let command = entry["command"]
        .as_str()
        .ok_or("This server runs online, so there is nothing to start.")?;
    let env: Vec<(String, String)> = entry["env"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
        .collect();
    let hide = |text: &str| {
        let mut out = text.to_string();
        for (_, v) in env.iter().filter(|(_, v)| v.len() > 3) {
            out = out.replace(v.as_str(), super::mask::MASK);
        }
        let out = writer::mask_text(&out);
        out.chars().take(400).collect::<String>()
    };
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "central-hub", "version": "1"}}});
    let cmd = CliCommand {
        program: program(command)?,
        args: entry["args"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|a| a.as_str().map(Into::into))
            .collect(),
        cwd: std::env::temp_dir(),
        stdin: format!("{hello}\n").into_bytes(),
        env_remove: Vec::new(),
        env: env.iter().map(|(k, v)| (k.into(), v.into())).collect(),
    };
    // The greeting comes out as text; other lines are the server's own messages.
    let parser = Box::new(|line: &str| match serde_json::from_str::<Value>(line) {
        Ok(v) if v["id"] == 1 => vec![ProviderEvent::TextDelta {
            text: v.to_string(),
        }],
        _ => Vec::new(),
    });
    let limits = Limits {
        idle: wait + Duration::from_secs(5),
        stderr_lines: true,
        ..Limits::default()
    };
    let task = start_interactive_plain(cmd, parser, limits)
        .map_err(|e| format!("{command} couldn't be started: {e}."))?;
    let (events, stop) = task.into_parts();
    let deadline = Instant::now() + wait;
    let mut said: Vec<String> = Vec::new();
    let result = loop {
        if cancel.load(Ordering::SeqCst) {
            break Err("The check was skipped.".to_string());
        }
        if Instant::now() > deadline {
            break Err("It didn't answer within 3 minutes.".to_string());
        }
        match events.recv_timeout(Duration::from_millis(200)) {
            Ok(ProviderEvent::TextDelta { text }) => {
                // What the server prints on the side explains a failure best.
                let Ok(v @ Value::Object(_)) = serde_json::from_str::<Value>(&text) else {
                    if said.len() < 200 {
                        said.push(text);
                    }
                    continue;
                };
                break match v["error"]["message"].as_str() {
                    Some(e) => Err(hide(e)),
                    None => Ok(()),
                };
            }
            Ok(ProviderEvent::Failed { error }) => {
                break Err(hide(reason(&said).unwrap_or(&error)));
            }
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                break Err("It stopped without answering.".to_string());
            }
        }
    };
    stop();
    result
}

/// The line that says what went wrong. npm ends with where its log is, and puts the reason before.
fn reason(said: &[String]) -> Option<&str> {
    let lines = || {
        said.iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.contains("complete log of this run"))
    };
    let telling = |l: &&str| {
        let l = l.to_lowercase();
        ["error", "not found", "missing", "required", "invalid"]
            .iter()
            .any(|w| l.contains(w))
            && l.split_whitespace().count() > 4
    };
    lines().find(telling).or_else(|| lines().next_back())
}

/// The program behind a command as written in a config: `npx` is `npx.cmd` on Windows.
fn program(command: &str) -> Result<PathBuf, String> {
    let path = Path::new(command);
    if path.is_file() {
        return Ok(path.to_path_buf());
    }
    let bare = !command.contains(['/', '\\']);
    bare.then(|| writer::find_on_path(command))
        .flatten()
        .or_else(|| bare.then(|| exact_on_path(command)).flatten())
        .ok_or_else(|| {
            format!("{command} isn't installed on this PC, or not on its PATH. Install it first.")
        })
}

/// A command written with its ending (`node.exe`), which `find_on_path` would add once more.
fn exact_on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(script: &str) -> Value {
        json!({"command": "node", "args": ["-e", script], "env": {"SECRET_A": "hush-hush"}})
    }
    static OFF: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_server_that_greets_is_fine_and_its_noise_is_ignored() {
        let ok = node(
            "console.log('starting');process.stdin.once('data',()=>console.log(JSON.stringify({jsonrpc:'2.0',id:1,result:{}})));setInterval(()=>{},1000)",
        );
        let started = Instant::now();
        assert_eq!(run(&ok, &OFF), Ok(()));
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn one_that_fails_says_why_without_its_keys() {
        let bad = node("console.error('bad key '+process.env.SECRET_A);process.exit(1)");
        let e = run(&bad, &OFF).unwrap_err();
        assert!(e.contains("bad key") && !e.contains("hush-hush"), "{e}");
        let npm = [
            "npm error code E404",
            "npm error 404 Not Found - GET https://registry.npmjs.org/x - Not found",
            "npm error A complete log of this run can be found in: C:\\x.log",
        ]
        .map(String::from);
        assert!(reason(&npm).unwrap().contains("404 Not Found"));
        let e = run(&json!({"command": "no-such-program-x"}), &OFF).unwrap_err();
        assert!(e.contains("isn't installed"), "{e}");
        assert!(run(&json!({"url": "https://x.dev"}), &OFF).is_err());
    }

    #[test]
    fn a_silent_one_is_stopped_by_time_or_by_the_owner() {
        let silent = node("setInterval(()=>{},1000)");
        let e = run_for(&silent, &OFF, Duration::from_millis(800)).unwrap_err();
        assert!(e.contains("3 minutes"), "{e}");
        let e = run(&silent, &AtomicBool::new(true)).unwrap_err();
        assert!(e.contains("skipped"), "{e}");
    }
}
