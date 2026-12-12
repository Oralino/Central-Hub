//! Terminal artifact (T-064): runs one command the owner typed in the panel, in the
//! artifact's folder, and streams its output as `artifact-terminal` events. Each command
//! runs in its own Windows Job Object through `providers::process`, so Stop (or closing
//! the app) kills the whole process tree. No shell stays open between commands; the
//! owner's environment and global configs are not touched.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::providers::ProviderEvent;
use crate::providers::process::{self, CliCommand, Limits};

/// A command with no output for this long is stopped (a dev server that went quiet).
const IDLE: Duration = Duration::from_secs(12 * 60 * 60);
/// Longest command text accepted.
const MAX_COMMAND: usize = 8 * 1024;

type StopFn = Box<dyn Fn() + Send>;

#[derive(Default)]
pub struct TerminalState {
    runs: Arc<Mutex<HashMap<String, StopFn>>>,
    seq: AtomicU64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum TerminalEvent {
    Line {
        #[serde(rename = "runId")]
        run_id: String,
        text: String,
    },
    Exit {
        #[serde(rename = "runId")]
        run_id: String,
        code: i32,
    },
    Failed {
        #[serde(rename = "runId")]
        run_id: String,
        error: String,
    },
    Stopped {
        #[serde(rename = "runId")]
        run_id: String,
    },
}

/// The marker the wrapper prints last, with the exit code. Unique per run so a command's
/// own output can't fake it.
pub fn exit_marker(token: &str) -> String {
    format!("__HUB_EXIT_{token}__:")
}

/// Splits the exit marker off a line: `(text before it, exit code)`.
pub fn split_exit(line: &str, marker: &str) -> Option<(String, i32)> {
    let at = line.rfind(marker)?;
    let code = line[at + marker.len()..].trim().parse::<i32>().unwrap_or(1);
    Some((line[..at].to_string(), code))
}

/// The code in `process`'s "stopped (exit code N)" message.
pub fn exit_code_in(error: &str) -> Option<i32> {
    let at = error.find("(exit code ")? + "(exit code ".len();
    let digits: String = error[at..]
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '-')
        .collect();
    digits.parse().ok()
}

/// Standard base64 (for PowerShell's `-EncodedCommand`).
pub fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

/// The program, arguments and stdin that run `command` with stderr merged into stdout and
/// the exit code printed after `marker`.
pub fn shell_command(command: &str, marker: &str, cwd: &Path) -> CliCommand {
    #[cfg(windows)]
    {
        let script = format!(
            "$ErrorActionPreference='Continue'\n\
             [Console]::OutputEncoding=[System.Text.Encoding]::UTF8\n\
             $global:LASTEXITCODE=0\n\
             $hubCode=0\n\
             try {{ & {{\n{command}\n}} 2>&1 | ForEach-Object {{ \"$_\" }}; if ($global:LASTEXITCODE) {{ $hubCode=$global:LASTEXITCODE }} }} catch {{ \"$_\"; $hubCode=1 }}\n\
             Write-Output \"{marker}$hubCode\"\n"
        );
        let utf16: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
        CliCommand {
            program: PathBuf::from("powershell.exe"),
            args: [
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
            ]
            .iter()
            .map(OsString::from)
            .chain(std::iter::once(OsString::from(base64(&utf16))))
            .collect(),
            cwd: cwd.to_path_buf(),
            stdin: Vec::new(),
            env_remove: vec!["CLAUDECODE"],
            env: Vec::new(),
        }
    }
    #[cfg(not(windows))]
    {
        let script = format!("exec 2>&1\n(\n{command}\n)\nprintf '\\n{marker}%s\\n' \"$?\"\n");
        CliCommand {
            program: PathBuf::from("sh"),
            args: vec![OsString::from("-s")],
            cwd: cwd.to_path_buf(),
            stdin: script.into_bytes(),
            env_remove: vec!["CLAUDECODE"],
            env: Vec::new(),
        }
    }
}

/// Starts `command` and calls `emit` for each event until the run ends. Returns the stop
/// function; the caller keeps it until the final event.
pub fn start(
    run_id: &str,
    command: &str,
    cwd: &Path,
    emit: impl Fn(TerminalEvent) + Send + 'static,
    on_end: impl FnOnce() + Send + 'static,
) -> Result<StopFn, String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("Type a command first.".into());
    }
    if command.len() > MAX_COMMAND {
        return Err("That command is too long.".into());
    }
    let token: String = run_id.chars().filter(char::is_ascii_alphanumeric).collect();
    let marker = exit_marker(&token);
    let cmd = shell_command(command, &marker, cwd);
    let parse_marker = marker.clone();
    let parser: process::LineParser = Box::new(move |line| match split_exit(line, &parse_marker) {
        Some((before, code)) => {
            let mut ev = Vec::new();
            if !before.is_empty() {
                ev.push(ProviderEvent::TextDelta { text: before });
            }
            ev.push(ProviderEvent::Done {
                response: code.to_string(),
            });
            ev
        }
        None => vec![ProviderEvent::TextDelta {
            text: line.to_string(),
        }],
    });
    let limits = Limits {
        idle: IDLE,
        grace: Duration::from_secs(2),
        raw_lines: true,
    };
    let task = process::start(cmd, parser, limits)
        .map_err(|e| format!("The terminal couldn't start: {e}"))?;
    let (events, stop) = task.into_parts();
    let id = run_id.to_string();
    std::thread::spawn(move || {
        let mut pending_blank = false;
        for event in events {
            let terminal = event.is_terminal();
            match event {
                ProviderEvent::TextDelta { text } => {
                    // The wrapper's own newline before the marker shows as one blank line.
                    if text.is_empty() {
                        if pending_blank {
                            emit(TerminalEvent::Line {
                                run_id: id.clone(),
                                text: String::new(),
                            });
                        }
                        pending_blank = true;
                        continue;
                    }
                    if pending_blank {
                        emit(TerminalEvent::Line {
                            run_id: id.clone(),
                            text: String::new(),
                        });
                        pending_blank = false;
                    }
                    emit(TerminalEvent::Line {
                        run_id: id.clone(),
                        text,
                    });
                }
                ProviderEvent::Done { response } => emit(TerminalEvent::Exit {
                    run_id: id.clone(),
                    code: response.parse().unwrap_or(0),
                }),
                ProviderEvent::Cancelled => emit(TerminalEvent::Stopped { run_id: id.clone() }),
                // `exit 3` inside the command ends the shell before the marker prints.
                ProviderEvent::Failed { error } => match exit_code_in(&error) {
                    Some(code) => emit(TerminalEvent::Exit {
                        run_id: id.clone(),
                        code,
                    }),
                    None => emit(TerminalEvent::Failed {
                        run_id: id.clone(),
                        error,
                    }),
                },
                _ => {}
            }
            if terminal {
                break;
            }
        }
        on_end();
    });
    Ok(stop)
}

#[tauri::command(async)]
pub fn artifact_terminal_run(
    app: AppHandle,
    state: State<'_, TerminalState>,
    root: String,
    command: String,
) -> Result<String, String> {
    let cwd = super::resolve_root(&root)?;
    let n = state.seq.fetch_add(1, Ordering::Relaxed);
    let run_id = format!("term{}x{n}", std::process::id());
    let runs = Arc::clone(&state.runs);
    let end_id = run_id.clone();
    // Held while starting, so a command that ends at once can't be removed before it's added.
    let mut table = state.runs.lock().unwrap_or_else(|e| e.into_inner());
    let stop = start(
        &run_id,
        &command,
        &crate::workspace::git::normalize_git_path(&cwd),
        move |ev| {
            let _ = app.emit("artifact-terminal", ev);
        },
        move || {
            runs.lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&end_id);
        },
    )?;
    table.insert(run_id.clone(), stop);
    drop(table);
    Ok(run_id)
}

#[tauri::command(async)]
pub fn artifact_terminal_stop(state: State<'_, TerminalState>, run_id: String) {
    if let Some(stop) = state
        .runs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&run_id)
    {
        stop();
    }
}
