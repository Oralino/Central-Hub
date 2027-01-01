//! Types for the sidebar's folders and chats (T-009). Mirrors `src/chats/api.ts`;
//! field names are camelCase on the wire. Only names, titles, times and folders cross to
//! the UI for the index; message text crosses only in a `Transcript` the owner opened.

use serde::{Deserialize, Serialize};

pub use crate::extensions::model::Tool;

/// One chat in another tool's history.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatSummary {
    pub tool: Tool,
    /// The tool's own id: a Claude Code session id or an Antigravity conversation id.
    pub id: String,
    pub title: String,
    /// The folder the chat ran in (Claude Code `cwd`, Antigravity workspace), if any.
    pub folder: Option<String>,
    /// Last activity, milliseconds since the Unix epoch.
    pub updated_ms: u64,
    /// Hub thread id when this chat is part of a switched-model thread (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// Sidebar group for a switched thread: the tool its first segment started in, so a chat
    /// stays where it began after a model switch. Set by `threads::fold_threads`; `None` means
    /// group by `tool`. Read by `ChatSummary::group` (used by `build_index`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_tool: Option<Tool>,
}

impl ChatSummary {
    /// The tool row this chat is listed under in the sidebar.
    pub fn group(&self) -> Tool {
        self.group_tool.unwrap_or(self.tool)
    }
}

/// One tool's chats inside a folder, newest first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolGroup {
    pub tool: Tool,
    pub chats: Vec<ChatSummary>,
}

/// A project folder merged across tools.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// Normalised key (lowercase, backslashes); stable across scans, used for open state.
    pub key: String,
    /// Path as shown, from the newest chat in it.
    pub path: String,
    /// Last path segment.
    pub name: String,
    pub updated_ms: u64,
    pub tools: Vec<ToolGroup>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatToolStatus {
    pub tool: Tool,
    pub installed: bool,
    pub chats: usize,
}

/// Everything the sidebar needs, from one scan.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatIndex {
    /// Most recent activity first.
    pub folders: Vec<Folder>,
    /// Chats with no folder, newest first.
    pub loose: Vec<ChatSummary>,
    pub tools: Vec<ChatToolStatus>,
    /// Sources that couldn't be read; never contains chat content.
    pub warnings: Vec<String>,
    /// Claude Code chats on a Local · API model (T-034): session id -> "model via source".
    pub via: std::collections::HashMap<String, String>,
    /// Number of archived chats across tools (T-050).
    #[serde(default)]
    pub archived_count: usize,
    /// `"tool:id"` keys of the chats the owner renamed (T-186).
    pub renamed: Vec<String>,
    /// The git branch each chat folder is on now (T-228), by `ChatSummary::folder`.
    pub branches: std::collections::HashMap<String, String>,
}

/// Archived chats list returned for the sidebar's Archived view (T-050).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedChats {
    pub chats: Vec<ChatSummary>,
    pub via: std::collections::HashMap<String, String>,
    pub renamed: Vec<String>,
}

/// Outcome of archiving or unarchiving a chat (T-050).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveResult {
    pub archived_in_source: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Preview shown in the Delete confirmation dialog before deleting files on disk (T-050).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeletePreview {
    pub title: String,
    pub tool: Tool,
    pub can_delete: bool,
    pub files: Vec<String>,
    pub archived_segments: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    User,
    Assistant,
    /// A tool step; `text` is the tool name only.
    Tool,
    /// A model switch divider inside a multi-segment thread (T-046).
    Switch,
    /// The model's reasoning before a reply or a step (T-062); `text` is the reasoning,
    /// shown collapsed. Never sent back to a model or into a handoff.
    Thinking,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub role: Role,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handoff_tokens: Option<u64>,
    /// How long a `Thinking` message took, when the transcript's timestamps tell (T-062).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thought_seconds: Option<u64>,
    /// For a `Tool` step, what it worked on (a file, a command), when the transcript keeps it:
    /// listed in the reply's work line (T-207).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// What a `Tool` step is for in the agent's own words (`providers::step_summary`, T-207).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// When a `User` message was sent, ms since the Unix epoch, when the history keeps it: the
    /// chat view places each subagent card in the reply it was started in (T-149).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
    /// A `Tool` step the owner didn't allow, when the history keeps that: it isn't shown as done
    /// (T-140).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub denied: bool,
    /// The error of a `Tool` step whose command failed, when the history keeps it (T-207).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
    /// Not counted in a switched thread's segment positions: a message its reader didn't show when
    /// older threads were saved (T-207). See `chats::segment_range`.
    #[serde(skip)]
    pub uncounted: bool,
    /// A `Tool` step's call id, so its result can be matched while the history is read (T-207).
    #[serde(skip)]
    pub call_id: Option<String>,
    /// On a `User` message, how long the reply to it took (T-217). Set by `times::place`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worked: Option<Worked>,
}

/// What the line under a finished reply says: its time and the most RAM its processes used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Worked {
    pub seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_mb: Option<u64>,
}

impl Message {
    /// Builds a plain message without switch/model metadata.
    pub fn new(role: Role, text: impl Into<String>) -> Self {
        Self {
            role,
            text: text.into(),
            model_label: None,
            handoff_text: None,
            handoff_tokens: None,
            thought_seconds: None,
            detail: None,
            summary: None,
            at_ms: None,
            denied: false,
            failed: None,
            uncounted: false,
            call_id: None,
            worked: None,
        }
    }

    /// A tool step with what it worked on (T-116); an empty detail is left out.
    pub fn tool(name: impl Into<String>, detail: String) -> Self {
        let mut m = Self::new(Role::Tool, name);
        m.detail = (!detail.trim().is_empty()).then_some(detail);
        m
    }
}

/// A chat's history, loaded only when the owner opens that chat.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transcript {
    pub tool: Tool,
    pub id: String,
    pub title: String,
    pub folder: Option<String>,
    /// False when the hub can't read this chat's history (Codex, or an Antigravity file that
    /// couldn't be decoded; T-024 decodes Antigravity's protobuf steps).
    pub history_available: bool,
    pub messages: Vec<Message>,
    /// True when older messages were left out (only the newest are kept).
    pub truncated: bool,
    /// How many older messages were left out: where the shown ones start (T-185).
    pub hidden: usize,
    /// False when the hub can't reply in this chat (T-010): Codex, and Antigravity chats
    /// started in the app until the owner copies them for the CLI (T-024).
    pub can_continue: bool,
    /// Active model id, when known (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Human-readable active model label (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_label: Option<String>,
    /// Active Local · API source id, if any (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Active Local · API engine, if any (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engine: Option<crate::chats::runs::Engine>,
    /// Active thinking effort, if any (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<crate::providers::Effort>,
    /// Hub thread id when this chat is linked to a thread (T-046).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
    /// Claude Code's current task list, replayed from the session file (T-048).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<crate::providers::tasks::PlanTask>,
}
