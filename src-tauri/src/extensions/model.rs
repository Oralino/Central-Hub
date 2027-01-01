//! Types shared by the scanners, the writer and the Tauri commands (T-005).
//! Mirrors `src/extensions/api.ts`; field names are camelCase on the wire.
//! Nothing here carries a secret value: env and header values never leave the core.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The tool an extension belongs to. `ClaudeAi` covers connectors and skills synced from claude.ai.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Tool {
    ClaudeCode,
    Antigravity,
    Codex,
    /// Grok Build, xAI's CLI (T-230).
    Grok,
    ClaudeAi,
    /// The hub's own Plain chats (T-035); never an extension owner.
    Hub,
}

impl Tool {
    /// Name shown to the owner.
    pub fn label(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "Claude Code",
            Tool::Antigravity => "Antigravity",
            Tool::Codex => "Codex",
            Tool::Grok => "Grok",
            Tool::ClaudeAi => "claude.ai",
            Tool::Hub => "Hub",
        }
    }

    /// Prefix used in extension ids and backup folders.
    pub fn key(self) -> &'static str {
        match self {
            Tool::ClaudeCode => "claudeCode",
            Tool::Antigravity => "antigravity",
            Tool::Codex => "codex",
            Tool::Grok => "grok",
            Tool::ClaudeAi => "claudeAi",
            Tool::Hub => "hub",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Mcp,
    Plugin,
    Skill,
    Agent,
    Connector,
}

/// One row in the Extensions tab.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub tool: Tool,
    pub description: Option<String>,
    pub defined_in: String,
    pub provides: Vec<String>,
    pub enabled: bool,
    pub read_only: bool,
    pub read_only_reason: Option<String>,
    pub can_toggle: bool,
    pub can_edit: bool,
    pub can_remove: bool,
    pub parent: Option<String>,
    pub shared_with: Vec<Tool>,
    pub shareable: bool,
    pub can_reveal: bool,
    /// Folder or file "Show in folder" opens. Kept in the core; the UI asks by id.
    #[serde(skip)]
    pub reveal: Option<PathBuf>,
}

impl Extension {
    /// A read-only row with no actions; scanners fill in the rest.
    pub fn new(id: String, name: String, kind: Kind, tool: Tool, defined_in: String) -> Self {
        Self {
            id,
            name,
            kind,
            tool,
            description: None,
            defined_in,
            provides: Vec::new(),
            enabled: true,
            read_only: true,
            read_only_reason: None,
            can_toggle: false,
            can_edit: false,
            can_remove: false,
            parent: None,
            shared_with: Vec::new(),
            shareable: false,
            can_reveal: false,
            reveal: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub tool: Tool,
    pub installed: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub extensions: Vec<Extension>,
    pub tools: Vec<ToolStatus>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Transport {
    Stdio,
    Http,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArgField {
    pub value: String,
    pub masked: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretField {
    pub key: String,
    pub has_value: bool,
}

/// The edit form's starting values, masked.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpForm {
    pub name: String,
    pub transport: Transport,
    pub command: Option<String>,
    pub args: Vec<ArgField>,
    pub url: Option<String>,
    pub url_masked: bool,
    pub env: Vec<SecretField>,
    pub headers: Vec<SecretField>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArgInput {
    Keep(usize),
    Set(String),
}

/// Debug hides the value (see the impl below).
#[derive(Clone, PartialEq, Deserialize)]
pub struct SecretInput {
    pub key: String,
    /// `None` keeps the value already stored under `key`.
    pub value: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpSpec {
    pub name: String,
    pub transport: Transport,
    /// The older online transport some servers still use (T-211). Only Claude Code takes it.
    #[serde(default)]
    pub sse: bool,
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<ArgInput>,
    pub url: Option<String>,
    #[serde(default)]
    pub url_keep: bool,
    #[serde(default)]
    pub env: Vec<SecretInput>,
    #[serde(default)]
    pub headers: Vec<SecretInput>,
}

/// A change the owner asked for. Every one is planned (preview) before it is applied.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Change {
    SetEnabled {
        id: String,
        enabled: bool,
    },
    AddMcp {
        tool: Tool,
        spec: McpSpec,
    },
    EditMcp {
        id: String,
        spec: McpSpec,
    },
    RemoveMcp {
        id: String,
    },
    /// Replaces one argument that holds a package's version (T-212, `discover::updates`).
    UpdateMcp {
        id: String,
        from: String,
        to: String,
    },
    InstallPlugin {
        tool: Tool,
        target: String,
    },
    UninstallPlugin {
        id: String,
    },
    Undo {
        change_id: String,
    },
    /// Restores the hub-managed sections of a config file from a backup (T-008).
    RestoreBackup {
        backup_id: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DiffKind {
    Add,
    Del,
    Ctx,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub text: String,
}

/// What the preview dialog shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub plan_id: String,
    /// "File to change", "Folder to move" or "File to move".
    pub file_label: String,
    pub title: String,
    pub subtitle: String,
    pub files: Vec<String>,
    pub diff: Vec<DiffLine>,
    pub command: Option<String>,
    pub backups: Vec<String>,
    pub notes: Vec<String>,
}

/// One backup in the Backups dialog (T-008).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    pub id: String,
    pub label: Option<String>,
    pub time: u64,
    pub undoable: bool,
}

/// Backups of one config file, newest first.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupFile {
    pub tool: Tool,
    pub file: String,
    pub entries: Vec<BackupEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    pub change_id: String,
    pub message: String,
    pub backups: Vec<String>,
    pub undoable: bool,
}

impl std::fmt::Debug for SecretInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v = if self.value.is_some() {
            "<set>"
        } else {
            "<keep>"
        };
        write!(f, "SecretInput({}: {v})", self.key)
    }
}
