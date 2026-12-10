//! Continuing an imported chat from the hub (T-010). `send_chat_message` resumes a Claude
//! Code or Antigravity chat through its CLI and streams `chat-event`s to the chat view
//! (`src/chats/api.ts`); `cancel_chat_run` stops it. One run per chat at a time. The
//! chat's id and folder come from the hub's own index (`ChatsState`), never from the UI.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use super::ChatsState;
use super::model::{ChatSummary, Tool};
use crate::extensions::roots::Roots;
use crate::providers::process::{self, CliCommand, Limits, LineParser};
use crate::providers::{PermissionMode, ProviderEvent, antigravity, claude_cli};

/// Longest prompt the hub sends (characters); far above anything typed by hand.
const MAX_PROMPT: usize = 200_000;

/// Why an Antigravity app chat can't be continued from the hub.
pub const APP_CHAT: &str = "This chat was started in the Antigravity app, and the Antigravity CLI can only continue its own chats. Continue it in Antigravity.";

/// Runs in flight, by run id.
#[derive(Default)]
pub struct ChatRuns {
    runs: Mutex<HashMap<String, Run>>,
    next: AtomicU64,
}

struct Run {
    tool: Tool,
    chat_id: String,
    cancel: Box<dyn Fn() + Send>,
}

/// Payload of the `chat-event` Tauri event.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatEvent {
    pub run_id: String,
    pub event: ProviderEvent,
}

/// Ids are the tools' own UUIDs; anything else is refused so an id can never be read
/// as a command-line flag.
pub fn valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len())
        && !id.starts_with('-')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Builds the CLI run and its parser for one chat. Pure apart from the file checks, so
/// the folder and program rules are testable.
pub fn plan_run(
    roots: &Roots,
    claude_exe: Option<PathBuf>,
    chat: &ChatSummary,
    prompt: &str,
    mode: PermissionMode,
) -> Result<(CliCommand, LineParser), String> {
    let folder = chat
        .folder
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| p.is_dir());
    match chat.tool {
        Tool::ClaudeCode => {
            let cwd = folder.ok_or(
                "This chat's folder is gone, and Claude Code can only continue a chat from its own folder.",
            )?;
            let exe = claude_exe.ok_or(
                "Claude Code isn't installed where the hub can find it (claude.exe on PATH).",
            )?;
            let mut parser = claude_cli::Parser::default();
            Ok((
                claude_cli::command(exe, &chat.id, cwd, prompt, mode),
                Box::new(move |l: &str| parser.line(l)),
            ))
        }
        Tool::Antigravity => {
            let exe = roots.agy_exe();
            if !exe.is_file() {
                return Err(
                    "The Antigravity CLI isn't installed (~\\.gemini\\bin\\agy.exe).".into(),
                );
            }
            if !super::can_continue(roots, Tool::Antigravity, &chat.id) {
                return Err(APP_CHAT.into());
            }
            let cwd = folder.unwrap_or_else(|| roots.home.clone());
            let mut parser = antigravity::Parser::default();
            Ok((
                antigravity::command(exe, &chat.id, cwd, prompt, mode),
                Box::new(move |l: &str| parser.line(l)),
            ))
        }
        other => Err(format!(
            "Continuing {} chats from the hub isn't supported.",
            other.label()
        )),
    }
}

/// `claude.exe` on PATH, else the native installer's `~\.local\bin`. A `claude.cmd`
/// (npm install) is the last resort; std runs it through cmd.exe.
pub fn find_claude(home: &Path) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let dirs: Vec<PathBuf> = std::env::split_paths(&path).collect();
    let local = home.join(".local").join("bin");
    ["claude.exe", "claude.cmd"].iter().find_map(|name| {
        dirs.iter()
            .chain(std::iter::once(&local))
            .map(|d| d.join(name))
            .find(|p| p.is_file())
    })
}

/// Async so the PATH scan, spawn and thread snapshot stay off the UI thread.
#[tauri::command(async)]
pub fn send_chat_message(
    app: AppHandle,
    chats: State<'_, ChatsState>,
    runs: State<'_, ChatRuns>,
    tool: Tool,
    id: String,
    prompt: String,
    mode: PermissionMode,
) -> Result<String, String> {
    if prompt.trim().is_empty() {
        return Err("Type a message first.".into());
    }
    if prompt.chars().count() > MAX_PROMPT {
        return Err("This message is too long to send.".into());
    }
    if !valid_id(&id) {
        return Err("This chat's id isn't one the hub can continue.".into());
    }
    let chat = chats
        .summary(tool, &id)
        .ok_or("This chat is no longer in the list. Refresh and try again.")?;

    let mut map = runs.runs.lock().unwrap_or_else(|e| e.into_inner());
    if map.values().any(|r| r.tool == tool && r.chat_id == id) {
        return Err("This chat is still replying. Stop it or wait for it to finish.".into());
    }
    let claude = (tool == Tool::ClaudeCode)
        .then(|| find_claude(&chats.roots.home))
        .flatten();
    let (cmd, parser) = plan_run(&chats.roots, claude, &chat, &prompt, mode)?;
    let task = process::start(cmd, parser, Limits::default())
        .map_err(|e| format!("Couldn't start {}: {e}.", tool.label()))?;
    let (events, cancel) = task.into_parts();

    let run_id = format!("run-{}", runs.next.fetch_add(1, Ordering::SeqCst) + 1);
    map.insert(
        run_id.clone(),
        Run {
            tool,
            chat_id: id,
            cancel,
        },
    );
    drop(map);

    let forward_id = run_id.clone();
    std::thread::spawn(move || {
        let free = || {
            app.state::<ChatRuns>()
                .runs
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&forward_id);
        };
        for event in events {
            // Free the chat as soon as its reply ends, so a quick follow-up isn't refused
            // while the CLI spends its grace period exiting (that tree is still closed).
            if event.is_terminal() {
                free();
            }
            let _ = app.emit(
                "chat-event",
                ChatEvent {
                    run_id: forward_id.clone(),
                    event,
                },
            );
        }
        // The stream closed: the process tree is gone (process::start ends the job).
        free();
    });
    Ok(run_id)
}

/// Stops a run and everything it started. A run that already ended is not an error.
#[tauri::command]
pub fn cancel_chat_run(runs: State<'_, ChatRuns>, run_id: String) {
    if let Some(run) = runs
        .runs
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&run_id)
    {
        (run.cancel)();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(tool: Tool, folder: Option<&Path>) -> ChatSummary {
        ChatSummary {
            tool,
            id: "0b5a-11".into(),
            title: "t".into(),
            folder: folder.map(|f| f.display().to_string()),
            updated_ms: 0,
        }
    }

    #[test]
    fn ids_that_could_be_flags_are_refused() {
        assert!(valid_id("514b165e-f40b-4605-974b-fb5e9f033001"));
        for bad in [
            "",
            "-p",
            "--resume",
            "a b",
            "a;b",
            "a\"b",
            "..\\x",
            &"a".repeat(101),
        ] {
            assert!(!valid_id(bad), "{bad}");
        }
    }

    #[test]
    fn claude_needs_its_folder_and_program() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let gone = home.path().join("gone");
        let exe = Some(PathBuf::from("claude.exe"));
        let mode = PermissionMode::default();
        let err = |r: Result<(CliCommand, LineParser), String>| r.err().unwrap_or_default();
        assert!(
            err(plan_run(
                &roots,
                exe.clone(),
                &chat(Tool::ClaudeCode, Some(&gone)),
                "hi",
                mode
            ))
            .contains("folder is gone")
        );
        assert!(
            err(plan_run(
                &roots,
                None,
                &chat(Tool::ClaudeCode, Some(home.path())),
                "hi",
                mode
            ))
            .contains("isn't installed")
        );
        let (cmd, _) = plan_run(
            &roots,
            exe,
            &chat(Tool::ClaudeCode, Some(home.path())),
            "hi",
            mode,
        )
        .unwrap();
        assert_eq!(cmd.cwd, home.path());
        assert!(cmd.args.iter().any(|a| a == "acceptEdits"));
    }

    #[test]
    fn antigravity_runs_in_home_when_it_has_no_folder() {
        let home = tempfile::tempdir().unwrap();
        let roots = Roots::new(home.path().to_path_buf());
        let none = chat(Tool::Antigravity, None);
        assert!(
            plan_run(&roots, None, &none, "hi", PermissionMode::Plan).is_err(),
            "no agy.exe yet"
        );
        std::fs::create_dir_all(roots.agy_exe().parent().unwrap()).unwrap();
        std::fs::write(roots.agy_exe(), b"").unwrap();
        let err = plan_run(&roots, None, &none, "hi", PermissionMode::Plan).err();
        assert_eq!(
            err.as_deref(),
            Some(APP_CHAT),
            "an app chat has no CLI transcript"
        );
        let cli = roots.agy_cli_conversation(&none.id);
        std::fs::create_dir_all(cli.parent().unwrap()).unwrap();
        std::fs::write(&cli, b"").unwrap();
        let (cmd, _) = plan_run(&roots, None, &none, "hi", PermissionMode::Plan).unwrap();
        assert_eq!(cmd.cwd, home.path());
        assert_eq!(cmd.program, roots.agy_exe());
        assert!(
            plan_run(
                &roots,
                None,
                &chat(Tool::Codex, None),
                "hi",
                PermissionMode::Plan
            )
            .is_err()
        );
    }

    /// Real CLIs on throwaway chats only. Set HUB_SMOKE_TOOL (claudeCode|antigravity),
    /// HUB_SMOKE_ID and HUB_SMOKE_CWD. Prints event kinds and counts, never chat text.
    /// `cargo test real_cli_smoke -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_cli_smoke() {
        use std::time::{Duration, Instant};
        let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("set {k}"));
        let tool = match var("HUB_SMOKE_TOOL").as_str() {
            "antigravity" => Tool::Antigravity,
            _ => Tool::ClaudeCode,
        };
        let roots = Roots::from_env().unwrap();
        let chat = ChatSummary {
            tool,
            id: var("HUB_SMOKE_ID"),
            title: String::new(),
            folder: Some(var("HUB_SMOKE_CWD")),
            updated_ms: 0,
        };
        let claude = find_claude(&roots.home);
        let kinds = |events: &[ProviderEvent]| {
            let mut out: Vec<String> = Vec::new();
            for e in events {
                let k = serde_json::to_value(e).unwrap()["kind"]
                    .as_str()
                    .unwrap()
                    .to_string();
                if out.last() != Some(&k) {
                    out.push(k);
                }
            }
            out.join(" ")
        };

        let (cmd, parser) = plan_run(
            &roots,
            claude.clone(),
            &chat,
            "Reply with the single word PONG.",
            PermissionMode::Plan,
        )
        .unwrap();
        let t0 = Instant::now();
        let task = process::start(cmd, parser, Limits::default()).unwrap();
        let events: Vec<_> = task.events.iter().collect();
        println!("reply: {} in {:?}", kinds(&events), t0.elapsed());
        assert!(
            matches!(events.last(), Some(ProviderEvent::Done { .. })),
            "{}",
            kinds(&events)
        );

        let (cmd, parser) = plan_run(
            &roots,
            claude,
            &chat,
            "Write a 600-word story about a lighthouse.",
            PermissionMode::Plan,
        )
        .unwrap();
        let task = process::start(cmd, parser, Limits::default()).unwrap();
        let mut seen = Vec::new();
        while let Ok(e) = task.events.recv_timeout(Duration::from_secs(120)) {
            let text = matches!(e, ProviderEvent::TextDelta { .. });
            seen.push(e);
            if text {
                break;
            }
        }
        let t1 = Instant::now();
        task.cancel();
        seen.extend(task.events.iter());
        println!(
            "cancel: {} closed {:?} after Stop",
            kinds(&seen),
            t1.elapsed()
        );
        assert_eq!(seen.last(), Some(&ProviderEvent::Cancelled));
        assert!(t1.elapsed() < Duration::from_secs(5));
    }
}
