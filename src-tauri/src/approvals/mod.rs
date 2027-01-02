//! Approval broker (T-065): makes "Ask every time" real for Claude Code chats and build-job
//! workers. A run in Ask or Plan mode gets `--permission-prompt-tool` pointed at the hub's
//! approval MCP server (`server`); each permission request becomes a pending `ApprovalRequest`
//! here, the UI shows it (`src/approvals/`), and the owner's answer goes back to the CLI.
//! Unanswered requests are denied after the owner's timeout. A run's requests are denied when
//! it is stopped, ends or the app quits, so nothing waits forever and no entry is left over.
//! "Allow for this chat/job" saves the exact rule (tool + exact command or path) in memory.

mod acp;
mod safe;
pub mod server;
pub(crate) mod session;

use crate::providers::now_ms;
pub use session::{ApprovalSession, MCP_TOOL_TIMEOUT_ENV};

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Minutes before an unanswered request is denied, unless the owner changed it.
pub const DEFAULT_TIMEOUT_MINUTES: u64 = 10;
/// A plan approval waits at least this long: people read plans.
pub const PLAN_TIMEOUT_MINUTES: u64 = 30;
/// Claude Code's plan approval request.
const PLAN_TOOL: &str = "ExitPlanMode";
/// Claude Code's question to the owner (T-089). Only asked in Ask and Plan mode, where the
/// run has the hub's permission prompt tool; the answer goes back inside the tool input.
const QUESTION_TOOL: &str = "AskUserQuestion";
/// Longest deny reason passed on to the agent.
const MAX_REASON: usize = 2000;

/// Who is asking: a hub chat (its id arrives with the run's first line) or one build-job worker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ApprovalSource {
    #[serde(rename_all = "camelCase")]
    Chat {
        chat_id: Option<String>,
        model: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Job {
        job_id: String,
        task_id: String,
        agent_id: String,
        role: String,
        provider: String,
        model: String,
    },
}

impl ApprovalSource {
    /// Where "Allow for this chat/job" rules live: the chat, or the one worker of the job.
    fn scope(&self, session: &str) -> String {
        match self {
            ApprovalSource::Chat {
                chat_id: Some(id), ..
            } => format!("chat:{id}"),
            ApprovalSource::Chat { chat_id: None, .. } => format!("session:{session}"),
            ApprovalSource::Job {
                job_id, agent_id, ..
            } => format!("job:{job_id}:{agent_id}"),
        }
    }
}

/// What a request is about, for the dialog's layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RequestKind {
    Command,
    File,
    Plan,
    /// `AskUserQuestion` (T-089): answered with a card in the chat, not the approval dialog.
    Question,
    Other,
}

/// One permission request waiting for the owner. Mirrors `ApprovalRequest` in
/// `src/approvals/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalRequest {
    pub id: String,
    pub source: ApprovalSource,
    /// The tool that asks, as the cards name it: "Claude Code" or "Antigravity" (T-140).
    pub agent: String,
    /// Who asks when it isn't the chat's own agent: a subagent of some chat (T-140).
    pub asker: Option<String>,
    /// The run's work folder (chat folder or worker worktree).
    pub cwd: String,
    pub tool_name: String,
    /// The tool input exactly as the agent sent it.
    pub input: Value,
    pub kind: RequestKind,
    /// The command or path the request is about; a short detail for other tools.
    pub target: String,
    /// The exact rule "Allow for this chat/job" would save, when it can be saved.
    pub rule: Option<String>,
    /// Why it can only be allowed once, when it can't be saved.
    pub rule_blocked: Option<String>,
    /// The card can offer "Allow and switch to Auto" (T-209).
    pub can_switch_auto: bool,
    pub created_at_ms: u64,
    /// When it is denied unanswered; `None` when the owner chose never.
    pub expires_at_ms: Option<u64>,
}

/// The owner's answer from the dialog. Mirrors `ApprovalAnswer` in `src/approvals/api.ts`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Answer {
    AllowOnce,
    /// Allow and save the exact rule for this chat or worker.
    AllowAlways,
    /// Allow, and let Central's list answer the rest of this run (T-209); the chat's next message
    /// runs on Auto.
    AllowSwitchAuto,
    /// Approve a plan and let the rest of the run edit files without asking.
    ApprovePlanAcceptEdits,
    /// The owner's choices for an `AskUserQuestion` (T-089): question text -> the chosen option
    /// label (several joined with ", ") or the owner's own words.
    Question {
        answers: std::collections::BTreeMap<String, String>,
    },
    Deny {
        #[serde(default)]
        reason: Option<String>,
    },
}

/// How a request ended, for the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Allowed,
    Denied,
    TimedOut,
    /// The run was stopped or ended, or the app is quitting.
    Cancelled,
}

/// What goes back to the CLI.
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Allow { updated_input: Value },
    Deny { message: String },
}

impl Decision {
    /// The permission prompt tool's answer: `{"behavior":"allow","updatedInput":...}` or
    /// `{"behavior":"deny","message":...}`.
    pub fn to_prompt_json(&self) -> Value {
        match self {
            Decision::Allow { updated_input } => {
                json!({ "behavior": "allow", "updatedInput": updated_input })
            }
            Decision::Deny { message } => json!({ "behavior": "deny", "message": message }),
        }
    }

    fn cancelled() -> Self {
        Decision::Deny {
            message: "The run was stopped, so this request was denied.".into(),
        }
    }
}

/// A request that ended. Mirrors `ApprovalResolved` in `src/approvals/api.ts`.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalResolved {
    pub request: ApprovalRequest,
    pub outcome: Outcome,
}

/// Events for the UI (`approval-requested`, `approval-resolved`).
#[derive(Debug, Clone, PartialEq)]
pub enum BrokerEvent {
    Requested(ApprovalRequest),
    Resolved(ApprovalResolved),
}

fn resolved(request: ApprovalRequest, outcome: Outcome) -> BrokerEvent {
    BrokerEvent::Resolved(ApprovalResolved { request, outcome })
}

/// Receives broker events; lib.rs turns them into Tauri events.
pub type Notifier = Arc<dyn Fn(BrokerEvent) + Send + Sync>;
/// The owner's timeouts, read for each request.
pub type TimeoutSource = Arc<dyn Fn() -> Timeouts + Send + Sync>;

/// How long a request waits before it is denied; `None` is "never auto-deny".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timeouts {
    pub normal: Option<Duration>,
    /// Plan approvals (`ExitPlanMode`).
    pub plan: Option<Duration>,
}

impl Timeouts {
    /// From Settings' approval timeout in minutes (`None` = never): plans wait at least
    /// `PLAN_TIMEOUT_MINUTES`.
    pub fn from_minutes(minutes: Option<u64>) -> Self {
        let mins = |m: u64| Duration::from_secs(m * 60);
        Self {
            normal: minutes.map(|m| mins(m.max(1))),
            plan: minutes.map(|m| mins(m.max(PLAN_TIMEOUT_MINUTES))),
        }
    }
}

/// `MCP_TOOL_TIMEOUT` for a run that asks (T-065), in milliseconds: the longest wait the owner's
/// timeouts allow (plans included) plus a minute, so the hub's own denial reaches the CLI
/// before the CLI abandons the call. A day when requests never time out.
pub fn mcp_tool_timeout_ms(t: Timeouts) -> u64 {
    const NEVER_MS: u64 = 24 * 60 * 60 * 1000;
    const SLACK_MS: u64 = 60_000;
    match (t.normal, t.plan) {
        (Some(n), Some(p)) => (n.max(p).as_millis() as u64).saturating_add(SLACK_MS),
        _ => NEVER_MS,
    }
}

/// An exact saved rule: one tool and one exact command or path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Rule {
    tool: String,
    target: String,
}

impl Rule {
    fn text(&self) -> String {
        format!("{}({})", self.tool, self.target)
    }
}

/// The pending requests, the open runs and the saved rules.
#[derive(Clone)]
pub struct Broker {
    inner: Arc<Inner>,
}

struct Inner {
    state: Mutex<State>,
    notify: Notifier,
    timeouts: TimeoutSource,
}

#[derive(Default)]
struct State {
    next: u64,
    shut: bool,
    /// Oldest first, so the UI answers in the order asked.
    pending: Vec<Pending>,
    sessions: HashMap<String, Session>,
    rules: HashMap<String, HashSet<Rule>>,
}

struct Session {
    source: ApprovalSource,
    agent: String,
    asker: Option<String>,
    cwd: PathBuf,
    token: String,
    /// Set by "Approve, accept edits" on a plan: later file edits pass without asking.
    accept_edits: bool,
    /// A run in a mode that never asks the owner (Accept edits, Full access): the permission prompt
    /// tool is armed only so the agent can ask a question, so every other request is refused,
    /// as a headless run with no prompt tool would.
    questions_only: bool,
    /// Requests on Central's list (`safe`) pass without asking (T-209).
    auto: bool,
    /// Its cards offer "Allow and switch to Auto".
    can_switch_auto: bool,
    waiting: Arc<AtomicUsize>,
}

struct Pending {
    request: ApprovalRequest,
    session: String,
    plan: bool,
    rule: Option<Rule>,
    tx: mpsc::Sender<Decision>,
}

/// One open run: its id, its bearer token and its count of requests waiting for the owner.
pub(crate) struct OpenedSession {
    pub id: String,
    pub token: String,
    pub waiting: Arc<AtomicUsize>,
}

impl Broker {
    pub fn new(notify: Notifier, timeouts: TimeoutSource) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new(State::default()),
                notify,
                timeouts,
            }),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, events: Vec<BrokerEvent>) {
        for e in events {
            (self.inner.notify)(e);
        }
    }

    /// `MCP_TOOL_TIMEOUT` for a run started now, from the owner's current timeouts.
    pub fn mcp_tool_timeout_ms(&self) -> u64 {
        mcp_tool_timeout_ms((self.inner.timeouts)())
    }

    /// Registers a run that may ask, with a fresh random token only its MCP config holds.
    pub(crate) fn open_session(
        &self,
        source: ApprovalSource,
        cwd: PathBuf,
    ) -> Result<OpenedSession, String> {
        let token = crate::orchestrator::hub_mcp::generate_hex_token()?;
        let mut st = self.lock();
        if st.shut {
            return Err("Central is closing.".into());
        }
        st.next += 1;
        let id = format!("s{}", st.next);
        let waiting = Arc::new(AtomicUsize::new(0));
        st.sessions.insert(
            id.clone(),
            Session {
                source,
                agent: "Claude Code".into(),
                asker: None,
                cwd,
                token: token.clone(),
                accept_edits: false,
                questions_only: false,
                auto: false,
                can_switch_auto: false,
                waiting: Arc::clone(&waiting),
            },
        );
        Ok(OpenedSession { id, token, waiting })
    }

    /// Names who asks in this run, for the cards (T-140). A run is Claude Code's own until told.
    pub(crate) fn set_asker(&self, session: &str, agent: &str, asker: Option<String>) {
        if let Some(s) = self.lock().sessions.get_mut(session) {
            s.agent = agent.into();
            s.asker = asker;
        }
    }

    /// Marks a run as questions-only (see `Session::questions_only`).
    pub(crate) fn set_questions_only(&self, session: &str) {
        if let Some(s) = self.lock().sessions.get_mut(session) {
            s.questions_only = true;
        }
    }

    /// Lets what is on Central's list through (see `Session::auto`).
    pub(crate) fn set_auto(&self, session: &str) {
        if let Some(s) = self.lock().sessions.get_mut(session) {
            s.auto = true;
            s.can_switch_auto = false;
        }
    }

    /// Offers "Allow and switch to Auto" on this run's cards.
    pub(crate) fn offer_auto(&self, session: &str) {
        if let Some(s) = self.lock().sessions.get_mut(session) {
            s.can_switch_auto = !s.auto;
        }
    }

    /// The open run a bearer token belongs to. Compared in constant time per run.
    pub fn session_for_token(&self, token: &str) -> Option<String> {
        let st = self.lock();
        let mut found = None;
        for (id, s) in &st.sessions {
            if crate::orchestrator::hub_mcp::constant_time_eq(token.as_bytes(), s.token.as_bytes())
            {
                found = Some(id.clone());
            }
        }
        found
    }

    /// Records the chat a run belongs to once its first line names it, and moves rules saved
    /// before that onto the chat. Job runs are left as they are.
    pub fn set_chat(&self, session: &str, chat_id: &str, model: &str) {
        if chat_id.is_empty() {
            return;
        }
        let mut st = self.lock();
        let Some(s) = st.sessions.get_mut(session) else {
            return;
        };
        let ApprovalSource::Chat {
            chat_id: id,
            model: m,
        } = &mut s.source
        else {
            return;
        };
        let was_unknown = id.is_none();
        *id = Some(chat_id.to_string());
        if !model.is_empty() {
            *m = Some(model.to_string());
        }
        if was_unknown {
            let source = s.source.clone();
            let early = st.rules.remove(&format!("session:{session}"));
            if let Some(rules) = early {
                st.rules
                    .entry(source.scope(session))
                    .or_default()
                    .extend(rules);
            }
        }
    }

    /// Asks the owner about one tool call of `session`. Returns at once (allow) when a saved
    /// rule or an approved plan covers it, or (deny) when the run is gone or the app is closing.
    pub fn request(&self, session: &str, tool_name: &str, input: Value) -> Waiter {
        let mut events = Vec::new();
        let waiter = {
            let mut st = self.lock();
            if st.shut {
                return Waiter::ready(Decision::Deny {
                    message: "Central is closing, so this request was denied.".into(),
                });
            }
            let Some(s) = st.sessions.get(session) else {
                return Waiter::ready(Decision::cancelled());
            };
            let (source, agent, asker, cwd, waiting, accept_edits) = (
                s.source.clone(),
                s.agent.clone(),
                s.asker.clone(),
                s.cwd.clone(),
                Arc::clone(&s.waiting),
                s.accept_edits,
            );
            let plan = tool_name == PLAN_TOOL;
            let question = tool_name == QUESTION_TOOL;
            if s.questions_only && !question {
                return Waiter::ready(Decision::Deny {
                    message: "This chat's permission mode doesn't allow that, so it was not run."
                        .into(),
                });
            }
            let (kind, target, rule) = rule_for(tool_name, &input, &cwd);
            let scope = source.scope(session);
            // Only edits inside the work folder: a path outside it, with `..` or on another
            // drive still asks, even after "Approve, accept edits".
            if !plan
                && accept_edits
                && kind == RequestKind::File
                && is_edit_tool(tool_name)
                && inside(&cwd, &target)
            {
                return Waiter::ready(Decision::Allow {
                    updated_input: input,
                });
            }
            if let Ok(r) = &rule
                && st.rules.get(&scope).is_some_and(|set| set.contains(r))
            {
                return Waiter::ready(Decision::Allow {
                    updated_input: input,
                });
            }
            if s.auto && safe::is_safe(tool_name, &input, &cwd) {
                return Waiter::ready(Decision::Allow {
                    updated_input: input,
                });
            }
            let can_switch_auto = s.can_switch_auto && !plan && !question;
            let timeouts = (self.inner.timeouts)();
            // People think about a question as long as about a plan.
            let timeout = if plan || question {
                timeouts.plan
            } else {
                timeouts.normal
            };
            let now = now_ms();
            st.next += 1;
            let request = ApprovalRequest {
                id: format!("ap-{}", st.next),
                source,
                agent,
                asker,
                cwd: cwd.to_string_lossy().into_owned(),
                tool_name: tool_name.to_string(),
                input,
                kind,
                target,
                rule: rule.as_ref().ok().map(Rule::text),
                rule_blocked: rule.as_ref().err().cloned(),
                can_switch_auto,
                created_at_ms: now,
                expires_at_ms: timeout.map(|t| now + t.as_millis() as u64),
            };
            let hold = HoldGuard::new(waiting);
            let (tx, rx) = mpsc::channel();
            events.push(BrokerEvent::Requested(request.clone()));
            let id = request.id.clone();
            st.pending.push(Pending {
                request,
                session: session.to_string(),
                plan,
                rule: rule.ok(),
                tx,
            });
            Waiter(WaiterKind::Wait {
                broker: self.clone(),
                id,
                rx,
                timeout,
                plan,
                _hold: hold,
            })
        };
        self.emit(events);
        waiter
    }

    /// The owner's answer from the dialog.
    pub fn answer(&self, id: &str, answer: Answer) -> Result<(), String> {
        let mut events = Vec::new();
        {
            let mut st = self.lock();
            let pos = st
                .pending
                .iter()
                .position(|p| p.request.id == id)
                .ok_or("This request was already answered or has ended.")?;
            let p = &st.pending[pos];
            // A question is answered with its card only: allowing it as it stands would hand
            // the agent no answer, and a card's answer fits no other request.
            let is_question = p.request.kind == RequestKind::Question;
            match &answer {
                Answer::Question { .. } if !is_question => {
                    return Err("Only a question can be answered with choices.".into());
                }
                Answer::AllowOnce
                | Answer::AllowAlways
                | Answer::AllowSwitchAuto
                | Answer::ApprovePlanAcceptEdits
                    if is_question =>
                {
                    return Err("A question needs an answer or Skip.".into());
                }
                _ => {}
            }
            if answer == Answer::AllowSwitchAuto && !p.request.can_switch_auto {
                return Err("This request can't switch to Auto.".into());
            }
            let save = match &answer {
                Answer::AllowAlways => Some(p.rule.clone().ok_or_else(|| {
                    p.request
                        .rule_blocked
                        .clone()
                        .unwrap_or_else(|| "This request can only be allowed once.".into())
                })?),
                Answer::ApprovePlanAcceptEdits if !p.plan => {
                    return Err("Only a plan can be approved with accept edits.".into());
                }
                _ => None,
            };
            let p = st.pending.remove(pos);
            let (decision, outcome) = match &answer {
                Answer::Deny { reason } if is_question => (
                    Decision::Deny {
                        message: skip_message(reason.as_deref()),
                    },
                    Outcome::Denied,
                ),
                Answer::Deny { reason } => (
                    Decision::Deny {
                        message: deny_message(p.plan, reason.as_deref()),
                    },
                    Outcome::Denied,
                ),
                Answer::Question { answers } => (
                    Decision::Allow {
                        updated_input: with_answers(&p.request.input, answers),
                    },
                    Outcome::Allowed,
                ),
                _ => (
                    Decision::Allow {
                        updated_input: p.request.input.clone(),
                    },
                    Outcome::Allowed,
                ),
            };
            if answer == Answer::ApprovePlanAcceptEdits
                && let Some(s) = st.sessions.get_mut(&p.session)
            {
                s.accept_edits = true;
                s.can_switch_auto = true;
            }
            if answer == Answer::AllowSwitchAuto {
                // What this run already waits on and the list covers passes too.
                let cwd = st.sessions.get_mut(&p.session).map(|s| {
                    s.auto = true;
                    s.can_switch_auto = false;
                    s.cwd.clone()
                });
                if let Some(cwd) = cwd {
                    let (pass, keep): (Vec<Pending>, Vec<Pending>) =
                        std::mem::take(&mut st.pending).into_iter().partition(|q| {
                            q.session == p.session
                                && safe::is_safe(&q.request.tool_name, &q.request.input, &cwd)
                        });
                    st.pending = keep;
                    for q in pass {
                        let _ = q.tx.send(Decision::Allow {
                            updated_input: q.request.input.clone(),
                        });
                        events.push(resolved(q.request, Outcome::Allowed));
                    }
                }
            }
            if let Some(rule) = save {
                let scope = st
                    .sessions
                    .get(&p.session)
                    .map(|s| s.source.scope(&p.session));
                if let Some(scope) = scope {
                    st.rules
                        .entry(scope.clone())
                        .or_default()
                        .insert(rule.clone());
                    // Identical requests already waiting in the same chat or worker pass too.
                    let same: Vec<usize> = st
                        .pending
                        .iter()
                        .enumerate()
                        .filter(|(_, q)| {
                            q.rule.as_ref() == Some(&rule)
                                && st
                                    .sessions
                                    .get(&q.session)
                                    .is_some_and(|s| s.source.scope(&q.session) == scope)
                        })
                        .map(|(i, _)| i)
                        .collect();
                    for i in same.into_iter().rev() {
                        let q = st.pending.remove(i);
                        let _ = q.tx.send(Decision::Allow {
                            updated_input: q.request.input.clone(),
                        });
                        events.push(resolved(q.request, Outcome::Allowed));
                    }
                }
            }
            let _ = p.tx.send(decision);
            events.push(resolved(p.request, outcome));
        }
        self.emit(events);
        Ok(())
    }

    /// Denies every request `session` is waiting on (Stop, or the run ended). The run stays
    /// registered until its `ApprovalSession` is dropped.
    pub fn cancel_session(&self, session: &str) {
        let events = {
            let mut st = self.lock();
            drain(&mut st, |p| p.session == session, Decision::cancelled())
        };
        self.emit(events);
    }

    /// Drops the rules saved with "Allow for this chat" for `chat_id`, e.g. when the chat's
    /// permission mode leaves "Ask every time". Requests already waiting stay.
    pub fn forget_chat_rules(&self, chat_id: &str) {
        let mut st = self.lock();
        st.rules.remove(&format!("chat:{chat_id}"));
        // A run that doesn't know its chat yet keeps its rules under its session; those are
        // not this chat's.
    }

    /// A deleted chat: drops its saved rules and denies the requests it still waits on.
    pub fn forget_chat(&self, chat_id: &str) {
        let events = {
            let mut st = self.lock();
            st.rules.remove(&format!("chat:{chat_id}"));
            drain(
                &mut st,
                |p| {
                    matches!(&p.request.source,
                        ApprovalSource::Chat { chat_id: Some(c), .. } if c == chat_id)
                },
                Decision::cancelled(),
            )
        };
        self.emit(events);
    }

    /// Ends a run: denies what it waits on, forgets its token and the rules saved before its
    /// chat was known. Rules saved on the chat or job stay for later runs.
    pub(crate) fn close_session(&self, session: &str) {
        let events = {
            let mut st = self.lock();
            let events = drain(&mut st, |p| p.session == session, Decision::cancelled());
            st.sessions.remove(session);
            st.rules.remove(&format!("session:{session}"));
            events
        };
        self.emit(events);
    }

    /// App quit: denies everything pending and refuses new runs and requests.
    pub fn shutdown(&self) {
        let events = {
            let mut st = self.lock();
            st.shut = true;
            let events = drain(
                &mut st,
                |_| true,
                Decision::Deny {
                    message: "Central is closing, so this request was denied.".into(),
                },
            );
            st.sessions.clear();
            events
        };
        self.emit(events);
    }

    /// Requests waiting for the owner, oldest first.
    pub fn pending(&self) -> Vec<ApprovalRequest> {
        self.lock()
            .pending
            .iter()
            .map(|p| p.request.clone())
            .collect()
    }

    /// Ends a request whose time ran out, if nobody answered it first.
    fn expire(&self, id: &str, plan: bool) -> Option<Decision> {
        let (decision, event) = {
            let mut st = self.lock();
            let pos = st.pending.iter().position(|p| p.request.id == id)?;
            let p = st.pending.remove(pos);
            let minutes = p
                .request
                .expires_at_ms
                .map(|e| e.saturating_sub(p.request.created_at_ms).div_ceil(60_000))
                .unwrap_or(0);
            let message = if p.request.kind == RequestKind::Question {
                "The owner hasn't answered your question yet, so it timed out. Continue with \
                 your best judgement and say what you assumed."
                    .to_string()
            } else if plan {
                "The owner hasn't answered the plan yet, so the request timed out. Keep planning: \
                 refine the plan if useful and ask for approval again later."
                    .to_string()
            } else {
                format!(
                    "Nobody answered this request within {minutes} minutes, so Central denied \
                     it (the request timed out). Nothing was run or changed. Continue without it, \
                     or tell the owner what you need."
                )
            };
            (
                Decision::Deny { message },
                resolved(p.request, Outcome::TimedOut),
            )
        };
        self.emit(vec![event]);
        Some(decision)
    }
}

/// Removes the pending requests `which` picks, sends each `decision`, and returns their
/// `Cancelled` events.
fn drain(st: &mut State, which: impl Fn(&Pending) -> bool, decision: Decision) -> Vec<BrokerEvent> {
    let (gone, keep): (Vec<Pending>, Vec<Pending>) =
        std::mem::take(&mut st.pending).into_iter().partition(which);
    st.pending = keep;
    gone.into_iter()
        .map(|p| {
            let _ = p.tx.send(decision.clone());
            resolved(p.request, Outcome::Cancelled)
        })
        .collect()
}

/// Waits for the owner's answer to one request.
pub struct Waiter(WaiterKind);

enum WaiterKind {
    Ready(Decision),
    Wait {
        broker: Broker,
        id: String,
        rx: mpsc::Receiver<Decision>,
        timeout: Option<Duration>,
        plan: bool,
        _hold: HoldGuard,
    },
}

impl Waiter {
    fn ready(d: Decision) -> Self {
        Self(WaiterKind::Ready(d))
    }

    /// Blocks until the owner answers, the run ends, or the timeout denies it.
    pub fn wait(self) -> Decision {
        match self.0 {
            WaiterKind::Ready(d) => d,
            WaiterKind::Wait {
                broker,
                id,
                rx,
                timeout,
                plan,
                _hold,
            } => {
                let got = match timeout {
                    Some(t) => rx.recv_timeout(t),
                    None => rx.recv().map_err(|_| mpsc::RecvTimeoutError::Disconnected),
                };
                match got {
                    Ok(d) => d,
                    // Answered at the last moment: the answer is already in the channel.
                    Err(mpsc::RecvTimeoutError::Timeout) => broker
                        .expire(&id, plan)
                        .unwrap_or_else(|| rx.recv().unwrap_or_else(|_| Decision::cancelled())),
                    Err(mpsc::RecvTimeoutError::Disconnected) => Decision::cancelled(),
                }
            }
        }
    }

    /// The request id, when the request is waiting for the owner.
    pub fn id(&self) -> Option<&str> {
        match &self.0 {
            WaiterKind::Ready(_) => None,
            WaiterKind::Wait { id, .. } => Some(id),
        }
    }
}

/// Counts a request as waiting while it lives, so the run's idle limit pauses.
struct HoldGuard(Arc<AtomicUsize>);

impl HoldGuard {
    fn new(count: Arc<AtomicUsize>) -> Self {
        count.fetch_add(1, Ordering::SeqCst);
        Self(count)
    }
}

impl Drop for HoldGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn deny_message(plan: bool, reason: Option<&str>) -> String {
    let reason = reason
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(|r| r.chars().take(MAX_REASON).collect::<String>());
    match (plan, reason) {
        (true, Some(r)) => format!("The owner wants you to keep planning. Their note: {r}"),
        (true, None) => {
            "The owner wants you to keep planning. Revise the plan, then ask again.".into()
        }
        (false, Some(r)) => format!("The owner denied this request. Their reason: {r}"),
        (false, None) => "The owner denied this request. Don't try it again; continue another \
                          way or ask the owner."
            .into(),
    }
}

/// What the agent hears when the owner skips its question.
fn skip_message(reason: Option<&str>) -> String {
    let note = reason
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(|r| {
            format!(
                " Their note: {}",
                r.chars().take(MAX_REASON).collect::<String>()
            )
        })
        .unwrap_or_default();
    format!(
        "The owner skipped your question without answering.{note} Continue with your best \
         judgement and say what you assumed."
    )
}

/// The question tool's input with the owner's `answers` added, the shape Claude Code reads
/// (checked against the real CLI, T-089): `answers` maps each question's text to the answer.
fn with_answers(input: &Value, answers: &std::collections::BTreeMap<String, String>) -> Value {
    let mut out = input.clone();
    if let Some(obj) = out.as_object_mut() {
        obj.insert("answers".into(), json!(answers));
    }
    out
}

/// Tools that only change files; an approved plan with accept edits lets these through.
fn is_edit_tool(tool: &str) -> bool {
    matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit")
}

/// The request's kind, its command or path, and the exact rule it could be saved as (or why
/// it can only be allowed once).
fn rule_for(tool: &str, input: &Value, cwd: &Path) -> (RequestKind, String, Result<Rule, String>) {
    if tool == PLAN_TOOL {
        return (
            RequestKind::Plan,
            String::new(),
            Err("A plan is approved one at a time.".into()),
        );
    }
    if tool == QUESTION_TOOL {
        return (
            RequestKind::Question,
            String::new(),
            Err("A question is answered once.".into()),
        );
    }
    if let Some(cmd) = input.get("command").and_then(Value::as_str) {
        let rule = if cmd.trim().is_empty() {
            Err("An empty command can't be saved.".into())
        } else if input["cwd"].as_str().is_some_and(|d| !same_dir(cwd, d)) {
            Err("This command runs in another folder, so it can only be allowed once.".into())
        } else if once_only_command(cmd) {
            Err(
                "Commands with pipes, redirects, chaining or delete verbs can only be allowed once."
                    .into(),
            )
        } else {
            Ok(Rule {
                tool: tool.to_string(),
                target: cmd.to_string(),
            })
        };
        return (RequestKind::Command, cmd.to_string(), rule);
    }
    let path = ["file_path", "notebook_path", "path"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
        .filter(|p| !p.trim().is_empty());
    if let Some(path) = path {
        let rule = if inside(cwd, path) {
            Ok(Rule {
                tool: tool.to_string(),
                target: path.to_string(),
            })
        } else {
            Err("This path is outside the work folder, so it can only be allowed once.".into())
        };
        return (RequestKind::File, path.to_string(), rule);
    }
    (
        RequestKind::Other,
        crate::providers::tool_detail_line(input),
        Err("Only an exact command or file path can be saved; allow this once.".into()),
    )
}

/// True when `dir`, as an agent wrote it, is the work folder itself. Compared as text.
fn same_dir(cwd: &Path, dir: &str) -> bool {
    let norm = |s: &str| {
        s.replace('/', "\\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
    };
    dir == "." || norm(&cwd.to_string_lossy()) == norm(dir)
}

/// Commands that can never be saved as a rule: anything that pipes, redirects, chains or
/// substitutes, and anything with a delete verb.
fn once_only_command(cmd: &str) -> bool {
    const MARKS: [&str; 9] = ["|", ">", "<", ";", "&", "`", "$(", "\n", "\r"];
    const DELETE: [&str; 8] = [
        "rm",
        "del",
        "rmdir",
        "remove-item",
        "rd",
        "erase",
        "ri",
        "unlink",
    ];
    if MARKS.iter().any(|m| cmd.contains(m)) {
        return true;
    }
    // Each word by its file name, so `/bin/rm` and `C:\Windows\System32\cmd.exe` read as the
    // command they run.
    let words: Vec<String> = cmd
        .split(|c: char| c.is_whitespace() || "\"'(){}[],".contains(c))
        .map(|w| {
            let base = w
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(w)
                .to_ascii_lowercase();
            [".exe", ".cmd", ".bat", ".com"]
                .iter()
                .find_map(|ext| base.strip_suffix(ext))
                .unwrap_or(&base)
                .to_string()
        })
        .collect();
    words.iter().any(|w| DELETE.contains(&w.as_str()))
        // `git clean` deletes untracked files.
        || (words.iter().any(|w| w == "git") && words.iter().any(|w| w == "clean"))
}

/// True when `path` (absolute, or relative to `cwd`) stays inside `cwd`, compared without
/// touching the disk and without regard to case or slash direction. `..` never counts as inside,
/// and neither does a drive-relative path such as `C:foo`, which depends on that drive's own
/// current folder.
fn inside(cwd: &Path, path: &str) -> bool {
    let p = Path::new(path);
    if p.components().any(|c| c == Component::ParentDir) {
        return false;
    }
    let b = path.as_bytes();
    let drive_letter = b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':';
    if drive_letter && !matches!(b.get(2), Some(b'/' | b'\\')) {
        return false;
    }
    if !p.is_absolute() && !path.starts_with(['/', '\\']) {
        return true;
    }
    let norm = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let root = norm(&cwd.to_string_lossy());
    let full = norm(path);
    !root.is_empty() && (full == root || full.starts_with(&format!("{root}\\")))
}

/// The broker plus the shared approval server, managed as Tauri state and handed to the
/// worker launcher. Cheap to clone.
#[derive(Clone)]
pub struct Approvals {
    inner: Arc<ApprovalsInner>,
}

struct ApprovalsInner {
    broker: Broker,
    runtime_dir: PathBuf,
    server: Mutex<Option<server::ApprovalServer>>,
}

impl Approvals {
    /// `runtime_dir` holds the per-run MCP config files; ones a crash left behind (with dead
    /// tokens) are deleted here.
    pub fn new(broker: Broker, runtime_dir: PathBuf) -> Self {
        if let Ok(entries) = std::fs::read_dir(&runtime_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with("approve-") && name.ends_with(".json") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        Self {
            inner: Arc::new(ApprovalsInner {
                broker,
                runtime_dir,
                server: Mutex::new(None),
            }),
        }
    }

    pub fn broker(&self) -> &Broker {
        &self.inner.broker
    }

    /// The server's port, starting it on first use.
    fn port(&self) -> Result<u16, String> {
        let mut server = self.inner.server.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = server.as_ref().filter(|s| s.is_running()) {
            return Ok(s.port());
        }
        let s = server::ApprovalServer::start(self.inner.broker.clone())?;
        let port = s.port();
        *server = Some(s);
        Ok(port)
    }

    /// Opens approvals for one run in `cwd`: registers it with a fresh token and writes its
    /// `--mcp-config` file, which also keeps every server of `base_config` (a worker's shared
    /// MCP servers). The file and token go when the returned session is dropped.
    pub fn open(
        &self,
        source: ApprovalSource,
        cwd: &Path,
        base_config: Option<&Path>,
    ) -> Result<ApprovalSession, String> {
        let mut config = match base_config {
            Some(path) => {
                let bytes = std::fs::read(path)
                    .map_err(|e| format!("Couldn't read the run's MCP config: {e}"))?;
                serde_json::from_slice::<Value>(&bytes)
                    .map_err(|_| "The run's MCP config isn't valid JSON.".to_string())?
            }
            None => json!({}),
        };
        if !config.is_object() {
            return Err("The run's MCP config isn't a JSON object.".into());
        }
        let port = self.port()?;
        let opened = self.inner.broker.open_session(source, cwd.to_path_buf())?;
        let servers = config
            .as_object_mut()
            .map(|o| o.entry("mcpServers").or_insert_with(|| json!({})));
        match servers {
            Some(Value::Object(map)) => {
                map.insert(
                    crate::providers::claude_cli::APPROVAL_SERVER.into(),
                    json!({
                        "type": "http",
                        "url": format!("http://127.0.0.1:{port}/mcp"),
                        "headers": { "Authorization": format!("Bearer {}", opened.token) }
                    }),
                );
            }
            _ => {
                self.inner.broker.close_session(&opened.id);
                return Err("The run's MCP config has an unexpected mcpServers entry.".into());
            }
        }
        let path = self
            .inner
            .runtime_dir
            .join(format!("approve-{}.json", opened.id));
        if let Err(e) = write_new(&self.inner.runtime_dir, &path, &config) {
            self.inner.broker.close_session(&opened.id);
            return Err(e);
        }
        Ok(ApprovalSession::new(
            self.inner.broker.clone(),
            opened.id,
            Some(path),
            opened.waiting,
        ))
    }

    /// Opens approvals for one Antigravity or Grok run (`agent`) in `cwd` (T-140): its requests come over its own
    /// output (`acp`), so it needs neither the server nor a config file. `asker` names a subagent.
    pub fn open_acp(
        &self,
        agent: &str,
        source: ApprovalSource,
        cwd: &Path,
        asker: Option<String>,
    ) -> Result<ApprovalSession, String> {
        let broker = &self.inner.broker;
        let opened = broker.open_session(source, cwd.to_path_buf())?;
        broker.set_asker(&opened.id, agent, asker);
        Ok(ApprovalSession::new(
            broker.clone(),
            opened.id,
            None,
            opened.waiting,
        ))
    }

    /// App quit: denies everything pending and stops the server.
    pub fn shutdown(&self) {
        self.inner.broker.shutdown();
        let server = self
            .inner
            .server
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        drop(server);
    }
}

/// Writes `value` to a file that must not exist yet (owner-only on unix, like the hub tools').
fn write_new(dir: &Path, path: &Path, value: &Value) -> Result<(), String> {
    use std::io::Write;
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create the runtime folder: {e}"))?;
    let bytes = serde_json::to_vec(value).map_err(|e| format!("Couldn't write MCP config: {e}"))?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts
        .open(path)
        .map_err(|e| format!("Couldn't write MCP config: {e}"))?;
    file.write_all(&bytes)
        .map_err(|e| format!("Couldn't write MCP config: {e}"))
}

/// Requests waiting for the owner, oldest first (the UI loads these on start).
#[tauri::command]
pub fn list_approvals(state: tauri::State<'_, Approvals>) -> Vec<ApprovalRequest> {
    state.broker().pending()
}

/// The owner's answer to one request.
#[tauri::command]
pub fn answer_approval(
    state: tauri::State<'_, Approvals>,
    runs: tauri::State<'_, crate::chats::runs::ChatRuns>,
    subagents: tauri::State<'_, crate::subagents::Subagents>,
    id: String,
    answer: Answer,
) -> Result<(), String> {
    let broker = state.broker();
    // The chat whose reply moves to Auto; a subagent's card moves only that subagent (T-209).
    let chat = (answer == Answer::AllowSwitchAuto)
        .then(|| broker.pending().into_iter().find(|r| r.id == id))
        .flatten()
        .filter(|r| r.asker.is_none())
        .and_then(|r| match r.source {
            ApprovalSource::Chat { chat_id, .. } => chat_id,
            ApprovalSource::Job { .. } => None,
        });
    broker.answer(&id, answer)?;
    if let Some(chat) = chat {
        for run in runs.switch_to_auto(&chat) {
            subagents.switch_to_auto(&run);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
