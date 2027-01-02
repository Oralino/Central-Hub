//! Where each tool keeps its extensions, relative to one home folder.
//! Used by the scanners and the writer; tests point `home` at a fixture folder.

use std::path::{Path, PathBuf};

/// Key in `~/.claude.json` where the hub parks Claude Code MCP servers that are turned off.
/// Claude Code has no off switch for user MCP servers; the owner chose this (2026-12-09).
pub const PARKED_KEY: &str = "centralHubParkedMcpServers";

/// Folder name, beside each tool's skills and agents, for turned-off ones. Neither tool loads
/// anything from it: both read only direct children of `skills/` and files in `agents/`.
pub const DISABLED_DIR: &str = ".hub-disabled";

#[derive(Debug, Clone)]
pub struct Roots {
    pub home: PathBuf,
}

impl Roots {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }

    /// The real home folder (`%USERPROFILE%`).
    pub fn from_env() -> Option<Self> {
        std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(|h| Self::new(PathBuf::from(h)))
    }

    pub fn claude_json(&self) -> PathBuf {
        self.home.join(".claude.json")
    }
    pub fn claude_dir(&self) -> PathBuf {
        self.home.join(".claude")
    }
    pub fn claude_settings(&self) -> PathBuf {
        self.claude_dir().join("settings.json")
    }
    pub fn claude_installed_plugins(&self) -> PathBuf {
        self.claude_dir()
            .join("plugins")
            .join("installed_plugins.json")
    }
    /// Where turned-off skills and agents go (owner decision 2026-12-09, T-008).
    pub fn claude_disabled(&self) -> PathBuf {
        self.claude_dir().join(DISABLED_DIR)
    }
    pub fn agy_disabled(&self) -> PathBuf {
        self.gemini_config().join(DISABLED_DIR)
    }
    pub fn gemini_config(&self) -> PathBuf {
        self.home.join(".gemini").join("config")
    }
    pub fn agy_mcp(&self) -> PathBuf {
        self.gemini_config().join("mcp_config.json")
    }
    pub fn agy_config(&self) -> PathBuf {
        self.gemini_config().join("config.json")
    }
    pub fn agy_exe(&self) -> PathBuf {
        if let Some(custom) = crate::tools::override_for(crate::tools::ToolId::Antigravity) {
            return custom;
        }
        self.home.join(".gemini").join("bin").join("agy.exe")
    }
    /// Grok Build's home folder (T-230).
    pub fn grok_dir(&self) -> PathBuf {
        self.home.join(".grok")
    }
    /// Grok's saved chats, one folder per chat id.
    pub fn grok_sessions(&self) -> PathBuf {
        self.grok_dir().join("agent-host").join("sessions")
    }
    pub fn grok_config(&self) -> PathBuf {
        self.grok_dir().join("config.toml")
    }
    /// The Grok CLI: the owner's choice in Settings, else where its installer puts it.
    pub fn grok_exe(&self) -> PathBuf {
        crate::tools::override_for(crate::tools::ToolId::Grok)
            .unwrap_or_else(|| self.grok_dir().join("bin").join("grok.exe"))
    }
    /// Claude Code session history, one folder per project (T-009).
    pub fn claude_projects(&self) -> PathBuf {
        self.claude_dir().join("projects")
    }
    /// Claude Desktop local session metadata dirs (used to filter archived chats).
    pub fn claude_session_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        let local = self.home.join("AppData").join("Local");
        let roaming = self.home.join("AppData").join("Roaming");
        dirs.push(local.join("Claude-3p").join("claude-code-sessions"));
        dirs.push(roaming.join("Claude").join("claude-code-sessions"));
        if let Ok(entries) = std::fs::read_dir(local.join("Claude-Data")) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    dirs.push(entry.path().join("claude-code-sessions"));
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir(local.join("Packages")) {
            for entry in entries.flatten() {
                if entry.file_type().is_ok_and(|t| t.is_dir())
                    && entry
                        .file_name()
                        .to_str()
                        .is_some_and(|n| n.starts_with("Claude_"))
                {
                    dirs.push(
                        entry
                            .path()
                            .join("LocalCache")
                            .join("Roaming")
                            .join("Claude")
                            .join("claude-code-sessions"),
                    );
                }
            }
        }
        dirs
    }
    /// Antigravity app's chat index (T-009).
    pub fn agy_app_db(&self) -> PathBuf {
        self.home
            .join(".gemini")
            .join("antigravity")
            .join("conversation_summaries.db")
    }
    /// The `agy` CLI keeps its own chat index (T-009).
    pub fn agy_cli_db(&self) -> PathBuf {
        self.home
            .join(".gemini")
            .join("antigravity-cli")
            .join("conversation_summaries.db")
    }
    /// A conversation the `agy` CLI can continue: only its own, never the app's (T-010).
    pub fn agy_cli_conversation(&self, id: &str) -> PathBuf {
        self.agy_cli_conversations().join(format!("{id}.db"))
    }

    /// The folder of the `agy` CLI's conversation files; `agy acp` sessions are written here.
    pub fn agy_cli_conversations(&self) -> PathBuf {
        self.home
            .join(".gemini")
            .join("antigravity-cli")
            .join("conversations")
    }
    /// A conversation file of the Antigravity app, read for its history (T-024).
    pub fn agy_app_conversation(&self, id: &str) -> PathBuf {
        self.home
            .join(".gemini")
            .join("antigravity")
            .join("conversations")
            .join(format!("{id}.db"))
    }
    pub fn codex_dir(&self) -> PathBuf {
        self.home.join(".codex")
    }
    pub fn codex_config(&self) -> PathBuf {
        self.codex_dir().join("config.toml")
    }

    /// Path for the UI with the home folder shown as `~` and backslashes kept.
    pub fn display(&self, p: &Path) -> String {
        match p.strip_prefix(&self.home) {
            Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
            Ok(rest) => format!("~\\{}", rest.display()).replace('/', "\\"),
            Err(_) => p.display().to_string(),
        }
    }
}
