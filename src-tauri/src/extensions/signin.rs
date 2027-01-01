//! Signs a tool in to an online MCP server the owner just added (T-211), by running the tool's own
//! `mcp login`: the browser opens, and the tool keeps the token itself. Central never sees it.
//! For a plugin that brings its own servers or ChatGPT app, `plugin_signin` says what to sign in to
//! (T-214). Called from the review screen (`src/extensions/ReviewDialog.tsx`).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use super::model::Tool;
use super::plugin_signin;
use super::roots::Roots;
use super::writer;
use crate::providers::process::{Job, run_collect, run_collect_cancellable};

/// How long the owner has to finish in the browser.
const WAIT: Duration = Duration::from_secs(5 * 60);
const PROBE: Duration = Duration::from_secs(15);

/// One sign-in at a time; `cancel` is the owner's "Skip for now".
#[derive(Default)]
pub struct SignIn {
    busy: Mutex<()>,
    cancel: AtomicBool,
    /// The attempt that runs, and the last one the owner skipped. The page numbers them, so a skip
    /// that overtakes its own start still counts, and never hits the next attempt.
    attempts: Mutex<(u64, u64)>,
}

impl SignIn {
    /// Called once this attempt holds `busy`.
    fn begin(&self, attempt: u64) {
        let mut a = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        a.0 = attempt;
        self.cancel.store(a.1 == attempt, Ordering::SeqCst);
    }

    fn skip(&self, attempt: u64) {
        let mut a = self.attempts.lock().unwrap_or_else(|e| e.into_inner());
        a.1 = a.1.max(attempt);
        if a.0 == attempt {
            self.cancel.store(true, Ordering::SeqCst);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done,
    /// The server answers without a sign-in.
    NotNeeded,
    /// Antigravity and Grok sign in inside their own terminal menus (`/mcp`, `/mcps`).
    InTool,
    /// A plugin's sign-in is still to do. Only `plugin_sign_in_state` answers this.
    Needed,
    /// The plugin works, but not its online server: Codex doesn't load it, so there is nothing to
    /// sign in to (openai/codex issue 34859).
    NoServer,
}

/// The program and arguments that sign `tool` in to `name`.
fn login_command(tool: Tool, name: &str) -> Result<(PathBuf, Vec<OsString>), String> {
    let (program, mut args) = match tool {
        Tool::ClaudeCode => (
            writer::find_on_path("claude").ok_or("Couldn't find the claude command on PATH.")?,
            Vec::new(),
        ),
        Tool::Codex => {
            let c = crate::providers::openai::find_codex_program()
                .ok_or("Couldn't find the codex command.")?;
            (c.program, c.prefix)
        }
        Tool::Grok => {
            return Err(
                "Central can't sign Grok in to online servers. Sign in inside Grok with /mcps."
                    .into(),
            );
        }
        _ => return Err(format!("{} signs in by itself.", tool.label())),
    };
    args.extend(["mcp".into(), "login".into(), name.into()]);
    Ok((program, args))
}

/// Whether the server turns away a call without a token. A server that can't be reached counts as
/// needing one, so the tool's own login gives the reason.
fn needs_sign_in(url: &str) -> bool {
    status_without_token(url).is_none_or(|s| !(200..300).contains(&s))
}

/// The same for a plugin's server, which the owner didn't pick by its address: only a clear "who are
/// you" counts. A server that is down must not hold up a plugin that also has skills.
fn asks_for_sign_in(url: &str) -> bool {
    matches!(status_without_token(url), Some(401 | 403))
}

/// The HTTP status of a greeting without a token; `None` when the server can't be reached.
fn status_without_token(url: &str) -> Option<u16> {
    let body = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"mcp-client","version":"1"}}}"#;
    let headers = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json, text/event-stream"),
    ];
    let (status, _) = crate::providers::http::post_json(url, &headers, body, PROBE).ok()?;
    Some(status)
}

/// Runs a login that insists on a terminal (`claude mcp login` does) in a hidden pseudo console,
/// until it ends, `cancel` is set or `WAIT` is over. It never gets input: the browser finishes it.
/// The job kills its whole tree when this returns, however it returns.
fn run_in_console(
    program: &std::path::Path,
    args: &[OsString],
    wait: Duration,
    cancel: &AtomicBool,
) -> Result<(), String> {
    use portable_pty::{CommandBuilder, PtySize, native_pty_system};
    let fail = |e: String| format!("Couldn't start the sign-in: {e}.");
    // Counted as a use of the tool, so it isn't updated in the middle (T-132).
    let _tool = crate::tools::gate::enter(program, args).map_err(|e| fail(e.to_string()))?;
    let size = PtySize {
        rows: 40,
        // Wide, so a message isn't broken over lines.
        cols: 400,
        pixel_width: 0,
        pixel_height: 0,
    };
    let pair = native_pty_system()
        .openpty(size)
        .map_err(|e| fail(e.to_string()))?;
    let mut cmd = CommandBuilder::new(program);
    cmd.args(args);
    cmd.cwd(std::env::temp_dir());
    // Taken before the start: a reader that can't be made must not leave a login running.
    let mut reader = pair
        .master
        .try_clone_reader()
        .map_err(|e| fail(e.to_string()))?;
    let mut child = pair
        .slave
        .spawn_command(cmd)
        .map_err(|e| fail(e.to_string()))?;
    drop(pair.slave);
    // Without the job a cancelled login could leave its children running, so none starts without it.
    let job = child
        .process_id()
        .ok_or_else(|| "it ended at once".to_string())
        .and_then(|pid| {
            let job = Job::new().map_err(|e| e.to_string())?;
            job.assign_pid(pid).map_err(|e| e.to_string())?;
            Ok(job)
        });
    let _job = match job {
        Ok(job) => job,
        Err(e) => {
            if let Some(pid) = child.process_id() {
                writer::kill_pid_tree(pid);
            }
            let _ = child.kill();
            return Err(fail(e));
        }
    };
    let (tx, output) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = std::io::Read::read(&mut reader, &mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    // A console program asks where the cursor is and waits for the answer before it goes on.
    let mut writer = pair.master.take_writer().ok();
    let deadline = Instant::now() + wait;
    let mut said: Vec<u8> = Vec::new();
    loop {
        while let Ok(bytes) = output.try_recv() {
            if bytes.windows(4).any(|w| w == b"\x1b[6n")
                && let Some(w) = &mut writer
            {
                let _ = std::io::Write::write_all(w, b"\x1b[1;1R");
            }
            said.extend(bytes);
            let extra = said.len().saturating_sub(16 * 1024);
            said.drain(..extra);
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => {
                std::thread::sleep(Duration::from_millis(200));
                said.extend(output.try_iter().flatten());
                return Err(last_line(&String::from_utf8_lossy(&said)));
            }
            Ok(None) => {}
            Err(e) => return Err(format!("Lost track of the sign-in: {e}.")),
        }
        let stopped = cancel.load(Ordering::SeqCst);
        if stopped || Instant::now() > deadline {
            let _ = child.kill();
            return Err(if stopped {
                "The sign-in was stopped.".into()
            } else {
                "The sign-in wasn't finished within 5 minutes. Try again.".into()
            });
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// The last thing a console program said, without its colour and cursor codes.
fn last_line(raw: &str) -> String {
    let mut text = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\u{1b}' {
            text.push(c);
            continue;
        }
        match chars.next() {
            // A colour or cursor code ends at its first letter.
            Some('[') => while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {},
            // A title or link ends with BEL or ESC \.
            Some(']') => {
                while let Some(c) = chars.next() {
                    if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    text.lines()
        .map(|l| l.split('\r').next_back().unwrap_or(l).trim())
        .rfind(|l| !l.is_empty())
        .unwrap_or("The sign-in failed without saying why.")
        .to_string()
}

/// A failure as the page may show it.
fn shown(e: &str) -> String {
    writer::mask_text(e).chars().take(300).collect()
}

/// Whether Claude Code already holds a sign-in for `name`, from its own live check. Any doubt counts
/// as no: then its login runs, which is right for a new server.
fn claude_signed_in(name: &str) -> bool {
    let Some(claude) = writer::find_on_path("claude") else {
        return false;
    };
    let args = vec!["mcp".into(), "get".into(), name.into()];
    run_collect(&claude, args, PROBE, "The check").is_ok_and(|out| says_connected(&out))
}

/// Reads the `Status:` line of `claude mcp get`.
fn says_connected(out: &str) -> bool {
    out.lines()
        .filter_map(|l| l.trim().strip_prefix("Status:"))
        .any(|s| s.trim_matches(|c: char| !c.is_alphabetic()) == "Connected")
}

/// The names of a Claude Code plugin's servers that need a sign-in it doesn't have yet.
fn claude_asking(roots: &Roots, target: &str) -> Vec<String> {
    let mut names = asking(plugin_signin::claude_servers(roots, target));
    names.retain(|name| !claude_signed_in(name));
    names
}

/// The names of the servers that turn away a call without a token.
fn asking(servers: Vec<(String, String)>) -> Vec<String> {
    servers
        .into_iter()
        .filter(|(_, url)| asks_for_sign_in(url))
        .map(|(name, _)| name)
        .collect()
}

/// Whether the plugin `target` (`name@marketplace`) can't be used before a sign-in.
fn plugin_state(roots: &Roots, tool: Tool, target: &str) -> Result<Outcome, String> {
    let needed = match tool {
        Tool::ClaudeCode => !claude_asking(roots, target).is_empty(),
        Tool::Codex => {
            let apps = plugin_signin::codex_apps(roots, target);
            if apps.is_empty() && plugin_signin::codex_has_server(roots, target) {
                return Ok(Outcome::NoServer);
            }
            !apps.is_empty()
                && !plugin_signin::codex_missing(&apps, &AtomicBool::new(false))
                    .map_err(|e| shown(&e))?
                    .is_empty()
        }
        Tool::Antigravity
            if !asking(plugin_signin::antigravity_servers(roots, target)).is_empty() =>
        {
            return Ok(Outcome::InTool);
        }
        _ => false,
    };
    Ok(if needed {
        Outcome::Needed
    } else {
        Outcome::NotNeeded
    })
}

impl SignIn {
    fn run(&self, roots: &Roots, tool: Tool, name: &str, attempt: u64) -> Result<Outcome, String> {
        writer::valid_name(name)?;
        let (url, has_headers) = writer::online_url(roots, tool, name)?;
        // A server added with a key in a header signs in with that key.
        if has_headers || !needs_sign_in(&url) {
            return Ok(Outcome::NotNeeded);
        }
        if matches!(tool, Tool::Antigravity | Tool::Grok) {
            return Ok(Outcome::InTool);
        }
        if tool == Tool::ClaudeCode && claude_signed_in(name) {
            return Ok(Outcome::NotNeeded);
        }
        let _one = self
            .busy
            .try_lock()
            .map_err(|_| "Another sign-in is still open. Finish or skip it first.")?;
        self.begin(attempt);
        let (program, args) = login_command(tool, name)?;
        let ran = if tool == Tool::ClaudeCode {
            run_in_console(&program, &args, WAIT, &self.cancel)
        } else {
            run_collect_cancellable(&program, args, WAIT, "The sign-in", &self.cancel).map(|_| ())
        };
        ran.map(|()| Outcome::Done).map_err(|e| shown(&e))
    }

    /// Signs a just-added plugin in to everything it brings that asks for it (T-214): Claude Code
    /// through its login, one server after the other; Codex by connecting the plugin's ChatGPT app.
    fn run_plugin(
        &self,
        roots: &Roots,
        tool: Tool,
        target: &str,
        attempt: u64,
        open: &dyn Fn(&str) -> Result<(), String>,
    ) -> Result<Outcome, String> {
        let _one = self
            .busy
            .try_lock()
            .map_err(|_| "Another sign-in is still open. Finish or skip it first.")?;
        self.begin(attempt);
        match tool {
            Tool::ClaudeCode => {
                let servers = claude_asking(roots, target);
                // Skipped while the servers were still being asked.
                if self.cancel.load(Ordering::SeqCst) {
                    return Err("The sign-in was stopped.".into());
                }
                for name in &servers {
                    let (program, args) = login_command(tool, name)?;
                    run_in_console(&program, &args, WAIT, &self.cancel).map_err(|e| shown(&e))?;
                }
                Ok(if servers.is_empty() {
                    Outcome::NotNeeded
                } else {
                    Outcome::Done
                })
            }
            Tool::Codex => {
                let mut apps = plugin_signin::codex_apps(roots, target);
                if apps.is_empty() && plugin_signin::codex_has_server(roots, target) {
                    return Ok(Outcome::NoServer);
                }
                if !apps.is_empty() {
                    apps =
                        plugin_signin::codex_missing(&apps, &self.cancel).map_err(|e| shown(&e))?;
                }
                if apps.is_empty() {
                    return Ok(Outcome::NotNeeded);
                }
                plugin_signin::connect_codex(&apps, open, WAIT, &self.cancel)
                    .map(|()| Outcome::Done)
                    .map_err(|e| shown(&e))
            }
            _ => plugin_state(roots, tool, target),
        }
    }
}

#[tauri::command]
pub fn extension_sign_in(
    app: AppHandle,
    tool: Tool,
    name: String,
    attempt: u64,
) -> Result<Outcome, String> {
    let roots = app.state::<super::ExtensionsState>().roots.clone();
    let state = app.state::<SignIn>();
    if plugin_signin::split(&name).is_some() {
        let open = |url: &str| {
            use tauri_plugin_opener::OpenerExt;
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| format!("Couldn't open the browser: {e}."))
        };
        return state.run_plugin(&roots, tool, &name, attempt, &open);
    }
    state.run(&roots, tool, &name, attempt)
}

/// Asked right after a plugin was added, before the chat is told to go on. Signs in to nothing.
#[tauri::command]
pub fn plugin_sign_in_state(app: AppHandle, tool: Tool, name: String) -> Result<Outcome, String> {
    plugin_signin::split(&name).ok_or("That isn't a plugin's name.")?;
    let roots = app.state::<super::ExtensionsState>().roots.clone();
    plugin_state(&roots, tool, &name)
}

/// Starts a server that was just added once, see `tryout`. Shares "Skip" with the sign-in.
#[tauri::command]
pub fn extension_try(app: AppHandle, tool: Tool, name: String, attempt: u64) -> Result<(), String> {
    writer::valid_name(&name)?;
    let entry = writer::stored_entry(&app.state::<super::ExtensionsState>().roots, tool, &name)?;
    let state = app.state::<SignIn>();
    let _one = state
        .busy
        .try_lock()
        .map_err(|_| "Another server is still being checked.")?;
    state.begin(attempt);
    super::tryout::run(&entry, &state.cancel)
}

#[tauri::command]
pub fn extension_sign_in_cancel(state: tauri::State<'_, SignIn>, attempt: u64) {
    state.skip(attempt);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skip_counts_for_its_own_attempt_only() {
        let s = SignIn::default();
        let stopped = || s.cancel.load(Ordering::SeqCst);
        s.skip(1);
        s.begin(1);
        assert!(stopped(), "it came before the start");
        s.begin(2);
        assert!(!stopped());
        s.skip(1);
        assert!(!stopped(), "a late skip of the last one");
        s.skip(2);
        assert!(stopped());
        s.skip(3);
        s.skip(2);
        s.begin(3);
        assert!(stopped(), "an older skip doesn't undo a newer one");
    }

    #[test]
    fn only_a_connected_server_counts_as_signed_in() {
        let get = |status: &str| {
            format!("plugin:a:a:\n  Scope: User config\n  Status: {status}\n  Type: http\n")
        };
        assert!(says_connected(&get("✔ Connected")));
        assert!(!says_connected(&get("! Needs authentication")));
        assert!(!says_connected(&get("✘ Failed to connect")));
        assert!(!says_connected(&get("✘ Not Connected")));
        assert!(!says_connected("Connected"));
    }

    #[test]
    fn grok_login_command_points_to_mcps() {
        let err = login_command(Tool::Grok, "linear").unwrap_err();
        assert!(err.contains("/mcps"), "{err}");
    }

    #[test]
    fn the_reason_is_read_without_terminal_codes() {
        let raw = "\u{1b}[?25l\u{1b}]0;claude\u{7}Opening\r\n\u{1b}[31mNo server called x\u{1b}[0m\r\n\u{1b}[2K\r\n";
        assert_eq!(last_line(raw), "No server called x");
        assert!(last_line("\u{1b}[2J").contains("without saying why"));
    }

    #[cfg(windows)]
    #[test]
    fn a_console_login_ends_by_itself_fails_with_its_reason_and_can_be_stopped() {
        let cmd = PathBuf::from(std::env::var_os("ComSpec").unwrap());
        let run = |line: &str, stop: bool, wait| {
            let args: Vec<OsString> = vec!["/d".into(), "/c".into(), line.into()];
            run_in_console(&cmd, &args, wait, &AtomicBool::new(stop))
        };
        let long = Duration::from_secs(20);
        assert_eq!(run("exit 0", false, long), Ok(()));
        let e = run("echo nope& exit 3", false, long).unwrap_err();
        assert!(e.contains("nope"), "{e}");
        let started = Instant::now();
        assert!(
            run("ping -n 30 127.0.0.1", true, long)
                .unwrap_err()
                .contains("stopped")
        );
        let e = run("ping -n 30 127.0.0.1", false, Duration::from_millis(300)).unwrap_err();
        assert!(e.contains("5 minutes"), "{e}");
        assert!(started.elapsed() < Duration::from_secs(15));
    }
}
