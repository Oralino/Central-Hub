//! Types for the sidebar's folders and chats (T-009). Mirrors `src/chats/api.ts`;
//! field names are camelCase on the wire. Only names, titles, times and folders cross to
//! the UI for the index; message text crosses only in a `Transcript` the owner opened.

use serde::Serialize;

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    User,
    Assistant,
    /// A tool step; `text` is the tool name only.
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub role: Role,
    pub text: String,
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
    /// False when the hub can't reply in this chat (T-010): Codex, and Antigravity chats
    /// started in the app until the owner copies them for the CLI (T-024).
    pub can_continue: bool,
}
