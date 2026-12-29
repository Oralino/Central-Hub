//! One run's approvals (T-065): its MCP config file and token, and the wrapper that keeps them
//! exactly as long as the run. Stop denies what the run waits on at once; the end of the run
//! (its event stream closing, so its process tree is gone) closes the session, which denies
//! anything left, forgets the token and deletes the config file.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};

use super::Broker;
use crate::providers::process::{self, CliCommand, Limits, LineParser};
use crate::providers::{PermissionMode, ProviderEvent, RunningTask, claude_cli};

/// The variable Claude Code reads for how long an MCP tool call may take, in milliseconds.
pub const MCP_TOOL_TIMEOUT_ENV: &str = "MCP_TOOL_TIMEOUT";

/// Approvals for one run, opened by `Approvals::open` (Claude Code) or `open_acp` (Antigravity).
pub struct ApprovalSession {
    broker: Broker,
    id: String,
    /// `None` for an Antigravity run, which asks over its own output.
    config_path: Option<PathBuf>,
    waiting: Arc<AtomicUsize>,
}

impl ApprovalSession {
    pub(super) fn new(
        broker: Broker,
        id: String,
        config_path: Option<PathBuf>,
        waiting: Arc<AtomicUsize>,
    ) -> Self {
        Self {
            broker,
            id,
            config_path,
            waiting,
        }
    }

    /// Names who asks on this run's cards, when it isn't the chat's own agent (T-209).
    pub fn name_asker(&self, agent: &str, asker: &str) {
        self.broker.set_asker(&self.id, agent, Some(asker.into()));
    }

    /// The run's `--mcp-config` file (holds the token; deleted when the session ends).
    pub fn config_path(&self) -> &Path {
        self.config_path.as_deref().unwrap_or(Path::new(""))
    }

    /// Adds `--mcp-config` and `--permission-prompt-tool` to `cmd` when `mode` asks the owner,
    /// and sets `MCP_TOOL_TIMEOUT` for the run: Claude Code gives up on an MCP tool call after
    /// about 60 s by default, far shorter than the owner's approval timeout, so it is set to
    /// that timeout (read now, at spawn) plus a minute, and a day when it is "never".
    pub fn arm(&self, cmd: &mut CliCommand, mode: PermissionMode) -> bool {
        let armed = claude_cli::add_approval_tool(cmd, mode, self.config_path());
        if armed {
            cmd.env.retain(|(k, _)| k != MCP_TOOL_TIMEOUT_ENV);
            cmd.env.push((
                MCP_TOOL_TIMEOUT_ENV.into(),
                self.broker.mcp_tool_timeout_ms().to_string(),
            ));
        }
        armed
    }

    /// Arms the prompt tool for a run whose every permission request goes to the owner, whatever
    /// the mode (used for Accept edits chats: the CLI itself waves edits through and asks only
    /// about what it would not allow on its own, such as an install or a network call).
    pub fn arm_asking(&self, cmd: &mut CliCommand) {
        claude_cli::add_question_tool(cmd, self.config_path(), true);
        cmd.env.retain(|(k, _)| k != MCP_TOOL_TIMEOUT_ENV);
        cmd.env.push((
            MCP_TOOL_TIMEOUT_ENV.into(),
            self.broker.mcp_tool_timeout_ms().to_string(),
        ));
    }

    /// For a Claude Code subagent on Auto (T-209): what its checker leaves open goes to the owner, but
    /// it gets no question or plan tools.
    pub fn arm_commands(&self, cmd: &mut CliCommand) {
        claude_cli::add_prompt_tool(cmd, self.config_path());
        cmd.env.retain(|(k, _)| k != MCP_TOOL_TIMEOUT_ENV);
        cmd.env.push((
            MCP_TOOL_TIMEOUT_ENV.into(),
            self.broker.mcp_tool_timeout_ms().to_string(),
        ));
    }

    /// Central's own list answers what it knows is safe (`safe`), for a model whose tool has no
    /// checker (T-209).
    pub fn use_safe_list(&self) {
        self.broker.set_auto(&self.id);
    }

    /// The cards of this run offer "Allow and switch to Auto" (T-209).
    pub fn offer_auto(&self) {
        self.broker.offer_auto(&self.id);
    }

    /// For a mode that never asks the owner: arms the same prompt tool, but only so the agent can
    /// ask a question card; every other request is refused (see `Session::questions_only`).
    pub fn arm_questions_only(&self, cmd: &mut CliCommand) {
        // No plan tool here: nothing in this mode can approve a plan, so the agent is not offered one.
        claude_cli::add_question_tool(cmd, self.config_path(), false);
        self.broker.set_questions_only(&self.id);
        cmd.env.retain(|(k, _)| k != MCP_TOOL_TIMEOUT_ENV);
        cmd.env.push((
            MCP_TOOL_TIMEOUT_ENV.into(),
            self.broker.mcp_tool_timeout_ms().to_string(),
        ));
    }

    /// Starts `cmd` and ties this session to the run: the idle limit pauses while a request
    /// waits, a run chat's id is recorded from its `Started` line, Stop denies pending requests
    /// before the process tree is ended, and the session closes when the run's stream does.
    pub fn start(
        self,
        cmd: CliCommand,
        parser: LineParser,
        limits: Limits,
    ) -> std::io::Result<RunningTask> {
        let task = process::start_with_hold(cmd, parser, limits, Some(Arc::clone(&self.waiting)))?;
        Ok(self.watch(task))
    }

    /// `start` for a run whose input stays open (T-055): background tasks keep it alive.
    pub fn start_interactive(
        self,
        cmd: CliCommand,
        parser: LineParser,
        limits: Limits,
    ) -> std::io::Result<RunningTask> {
        let task = process::start_interactive_with_hold(
            cmd,
            parser,
            limits,
            Some(Arc::clone(&self.waiting)),
        )?;
        Ok(self.watch(task))
    }

    /// `start` for a Claude Code subagent, whose input stays open for messages (T-144, T-209).
    pub fn start_steerable(
        self,
        cmd: CliCommand,
        parser: LineParser,
        limits: Limits,
    ) -> std::io::Result<RunningTask> {
        let task = process::start_steerable_with_hold(
            cmd,
            parser,
            limits,
            Some(Arc::clone(&self.waiting)),
        )?;
        Ok(self.watch(task))
    }

    /// `start` for an Antigravity run (T-140): what it asks goes to the owner (`acp::ask_owner`).
    pub fn start_acp(
        self,
        cmd: CliCommand,
        parser: LineParser,
        limits: Limits,
    ) -> std::io::Result<RunningTask> {
        let control = Arc::new(OnceLock::new());
        let parser = super::acp::ask_owner(
            self.broker.clone(),
            self.id.clone(),
            Arc::clone(&control),
            parser,
        );
        let task =
            process::start_plain_with_hold(cmd, parser, limits, Some(Arc::clone(&self.waiting)))?;
        if let Some(input) = task.control() {
            let _ = control.set(input);
        }
        Ok(self.watch(task))
    }

    fn watch(self, task: RunningTask) -> RunningTask {
        // What the plain task carries besides its events: the live input channel (T-055) and the
        // job its processes run in, for the RAM tracker.
        let (control, job) = (task.control(), task.job());
        let (events, cancel) = task.into_parts();
        let (tx, rx) = mpsc::channel();
        let broker = self.broker.clone();
        let id = self.id.clone();
        let stop: Box<dyn Fn() + Send> = Box::new(move || {
            broker.cancel_session(&id);
            cancel();
        });
        std::thread::spawn(move || {
            let session = self;
            for event in events {
                if let ProviderEvent::Started { model, session_id } = &event {
                    session.broker.set_chat(&session.id, session_id, model);
                }
                let terminal = event.is_terminal();
                if tx.send(event).is_err() {
                    // Nobody reads the run any more: dropping `events` ends its process tree.
                    break;
                }
                if terminal {
                    session.broker.cancel_session(&session.id);
                }
            }
            drop(session);
        });
        let mut out = match control {
            Some(c) => RunningTask::with_control(rx, stop, c),
            None => RunningTask::new(rx, stop),
        };
        if let Some(job) = job {
            out = out.with_job(job);
        }
        out
    }
}

impl Drop for ApprovalSession {
    fn drop(&mut self) {
        self.broker.close_session(&self.id);
        if let Some(path) = &self.config_path {
            let _ = std::fs::remove_file(path);
        }
    }
}
