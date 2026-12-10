//! Data models and validation for agent rosters and app settings (T-012).
//!
//! Field names are camelCase on the wire to match the TypeScript UI contract.
//! Every persisted struct rejects unknown fields so secrets (API keys, tokens,
//! credentials) can never sneak into `rosters.json` or `settings.json`.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

pub use crate::providers::Effort;

pub const MIN_AGENT_COUNT: u8 = 1;
pub const MAX_AGENT_COUNT: u8 = 16;
pub const MAX_AGENTS_PER_ROSTER: usize = 32;
pub const MAX_ID_LEN: usize = 64;
pub const MAX_LABEL_LEN: usize = 80;
pub const MAX_MODEL_LEN: usize = 128;

/// Built-in default preset id.
pub const DEFAULT_ROSTER_ID: &str = "default";

/// Provider backing an agent in the roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    ClaudeCode,
    AnthropicApi,
    OpenAi,
    Codex,
    Ollama,
    Strata,
    Antigravity,
    FreeLlmApi,
}

/// Execution harness used by an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HarnessKind {
    Native,
    ClaudeCode,
    HubToolLoop,
    AgyCli,
}

/// UI theme override persisted in `settings.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// One agent entry inside a roster preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AgentSpec {
    pub id: String,
    pub role: String,
    pub provider: ProviderKind,
    pub model: String,
    #[serde(default)]
    pub effort: Option<Effort>,
    pub harness: HarnessKind,
    pub count: u8,
}

/// Named collection of agents that can be selected for a build job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RosterPreset {
    pub id: String,
    pub name: String,
    pub agents: Vec<AgentSpec>,
    #[serde(default)]
    pub built_in: bool,
}

/// Application-wide settings persisted in `settings.json`.
///
/// Cost and token limits default to `None` (no limit, matching owner decision).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub cost_limit_usd: Option<f64>,
    #[serde(default)]
    pub token_limit: Option<u64>,
    /// What build-job workers may do without asking. Default `acceptEdits` (file edits
    /// only); the owner can opt in to `fullAccess` (edits and any command) in Settings
    /// (owner decision 2026-12-10).
    #[serde(default)]
    pub worker_permissions: crate::providers::PermissionMode,
    /// Optional longest a single worker may run, in minutes; `None` (default) means no
    /// limit, like Claude Code and Antigravity. Reaching it cancels that worker.
    #[serde(default)]
    pub worker_max_minutes: Option<u64>,
}

/// Built-in presets that are always available and cannot be modified or deleted.
pub fn default_rosters() -> Vec<RosterPreset> {
    vec![RosterPreset {
        id: DEFAULT_ROSTER_ID.to_string(),
        name: "Default Team".to_string(),
        agents: vec![
            AgentSpec {
                id: "orchestrator".to_string(),
                role: "Orchestrator".to_string(),
                provider: ProviderKind::ClaudeCode,
                model: "opus".to_string(),
                effort: Some(Effort::Medium),
                harness: HarnessKind::ClaudeCode,
                count: 1,
            },
            AgentSpec {
                id: "worker".to_string(),
                role: "Worker".to_string(),
                provider: ProviderKind::ClaudeCode,
                model: "sonnet".to_string(),
                effort: Some(Effort::Medium),
                harness: HarnessKind::ClaudeCode,
                count: 2,
            },
        ],
        built_in: true,
    }]
}

/// Checks that an id is safe for JSON keys, UI routing and filenames:
/// non-empty, <= 64 chars, starts with ASCII alphanumeric, rest `[A-Za-z0-9_-]`.
pub fn validate_id(id: &str, kind: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err(format!("{kind} id cannot be empty."));
    }
    if id.len() > MAX_ID_LEN {
        return Err(format!(
            "{kind} id is too long (max {MAX_ID_LEN} characters)."
        ));
    }
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return Err(format!("{kind} id cannot be empty."));
    };
    if !first.is_ascii_alphanumeric() {
        return Err(format!(
            "{kind} id must start with an ASCII letter or digit."
        ));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!(
            "{kind} id may only contain ASCII letters, digits, '-' and '_'."
        ));
    }
    Ok(())
}

/// Rejects values that look like accidentally pasted API keys or bearer tokens.
fn reject_secret_like(value: &str, field: &str) -> Result<(), String> {
    let lower = value.to_ascii_lowercase();
    const PREFIXES: [&str; 8] = [
        "sk-",
        "sk-ant-",
        "sk-proj-",
        "aiza",
        "ghp_",
        "github_pat_",
        "xoxb-",
        "bearer ",
    ];
    if PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return Err(format!(
            "{field} looks like a secret or token. Credentials must never be stored in roster settings."
        ));
    }
    Ok(())
}

fn validate_text(raw: &str, field: &str, max_len: usize) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} cannot be empty."));
    }
    if trimmed.chars().count() > max_len {
        return Err(format!("{field} is too long (max {max_len} characters)."));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(format!("{field} cannot contain control characters."));
    }
    reject_secret_like(trimmed, field)?;
    Ok(trimmed.to_string())
}

/// Validates and normalizes one agent spec.
pub fn validate_agent(agent: &AgentSpec) -> Result<AgentSpec, String> {
    validate_id(&agent.id, "Agent")?;
    let role = validate_text(&agent.role, "Agent role", MAX_LABEL_LEN)?;
    let model = validate_text(&agent.model, "Agent model", MAX_MODEL_LEN)?;
    if !(MIN_AGENT_COUNT..=MAX_AGENT_COUNT).contains(&agent.count) {
        return Err(format!(
            "Agent count must be between {MIN_AGENT_COUNT} and {MAX_AGENT_COUNT}."
        ));
    }
    Ok(AgentSpec {
        id: agent.id.clone(),
        role,
        provider: agent.provider,
        model,
        effort: agent.effort,
        harness: agent.harness,
        count: agent.count,
    })
}

/// Validates and normalizes a roster preset.
pub fn validate_roster(preset: &RosterPreset) -> Result<RosterPreset, String> {
    validate_id(&preset.id, "Roster")?;
    let name = validate_text(&preset.name, "Roster name", MAX_LABEL_LEN)?;
    if preset.agents.is_empty() {
        return Err("A roster preset must include at least one agent.".into());
    }
    if preset.agents.len() > MAX_AGENTS_PER_ROSTER {
        return Err(format!(
            "A roster preset can have at most {MAX_AGENTS_PER_ROSTER} agent entries."
        ));
    }
    let mut seen = HashSet::with_capacity(preset.agents.len());
    let mut agents = Vec::with_capacity(preset.agents.len());
    for agent in &preset.agents {
        let clean = validate_agent(agent)?;
        if !seen.insert(clean.id.clone()) {
            return Err(format!(
                "Duplicate agent id '{}' in roster '{}'.",
                clean.id, name
            ));
        }
        agents.push(clean);
    }
    Ok(RosterPreset {
        id: preset.id.clone(),
        name,
        agents,
        built_in: preset.built_in,
    })
}

/// Validates application settings.
pub fn validate_settings(settings: &AppSettings) -> Result<(), String> {
    if let Some(limit) = settings.cost_limit_usd
        && (!limit.is_finite() || limit <= 0.0)
    {
        return Err("Cost limit must be a positive finite number.".into());
    }
    if let Some(limit) = settings.token_limit
        && limit == 0
    {
        return Err("Token limit must be greater than zero.".into());
    }
    if let Some(m) = settings.worker_max_minutes
        && !(1..=10_080).contains(&m)
    {
        return Err("Worker runtime limit must be between 1 minute and 7 days.".into());
    }
    Ok(())
}
