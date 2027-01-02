//! Data models and validation for agent rosters and app settings (T-012).
//!
//! Field names are camelCase on the wire to match the TypeScript UI contract.
//! Unknown fields are ignored on load and never written back, so a file from a newer app
//! version still loads (its extra keys are dropped on the next save) and stray secrets
//! (API keys, tokens) can never reach `rosters.json` or `settings.json` through an extra
//! field. Text fields that look like credentials are refused by `reject_secret_like`.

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
    /// Grok Build, xAI's CLI (T-230).
    Grok,
    /// The Grok API with the owner's xAI key (T-230).
    GrokApi,
    /// Central API: the connected router. `router` is what the removed own router wrote (T-205).
    #[serde(alias = "router")]
    FreeLlmApi,
}

impl ProviderKind {
    /// The provider an id names, in every spelling the app has used: roster kinds
    /// (`freeLlmApi`), chat sources (`freellm`), ledger and status ids (`claude_code`) and CLI
    /// names (`agy`). The one place that knows them (T-231); the UI's is `toProvider` in
    /// `src/lib/providers.ts`.
    pub fn from_id(id: &str) -> Option<Self> {
        let key: String = id
            .trim()
            .chars()
            .filter(|c| !matches!(c, '_' | '-'))
            .map(|c| c.to_ascii_lowercase())
            .collect();
        Some(match key.as_str() {
            "claudecode" => Self::ClaudeCode,
            "anthropicapi" | "anthropic" => Self::AnthropicApi,
            "openai" | "openaiapi" => Self::OpenAi,
            "codex" | "codexcli" => Self::Codex,
            "ollama" => Self::Ollama,
            "strata" => Self::Strata,
            "antigravity" | "agy" => Self::Antigravity,
            "grok" => Self::Grok,
            "grokapi" | "xai" => Self::GrokApi,
            "freellmapi" | "freellm" => Self::FreeLlmApi,
            _ => return None,
        })
    }

    /// The name the app shows.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::AnthropicApi => "Anthropic API",
            Self::OpenAi => "OpenAI API",
            Self::Codex => "Codex",
            Self::Ollama => "Ollama",
            Self::Strata => "Strata",
            Self::Antigravity => "Antigravity",
            Self::Grok => "Grok",
            Self::GrokApi => "Grok API",
            Self::FreeLlmApi => crate::providers::central_api::LABEL,
        }
    }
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
    System,
    Light,
    #[default]
    Dark,
    /// Softer dark with warm grays (T-028); the UI applies it on top of dark.
    Warm,
    /// The Claude desktop dark palette (T-029); also applied on top of dark.
    Charcoal,
    /// One of the owner's saved custom themes (T-030), named by `active_custom_theme`.
    Custom,
}

/// What an agent does in a build job (T-092). The free-text `role` stays as the label.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RoleKind {
    Writer,
    Reviewer,
    Qa,
}

impl RoleKind {
    /// The kind of an agent: the explicit `kind` when set, else a guess from legacy free-text
    /// roles ("Code reviewer" is a reviewer, "QA checker" is QA), else a writer.
    pub fn resolve(kind: Option<RoleKind>, role: &str) -> RoleKind {
        if let Some(kind) = kind {
            return kind;
        }
        // Whole words only: "Reviewer-fixer" is a reviewer, "Preview builder" and "Aqua" are not.
        let role = role.to_ascii_lowercase();
        let mut words = role.split(|c: char| !c.is_ascii_alphanumeric());
        if words.clone().any(|w| w.starts_with("review")) {
            RoleKind::Reviewer
        } else if words.any(|w| w == "qa") {
            RoleKind::Qa
        } else {
            RoleKind::Writer
        }
    }
}

/// One agent entry inside a roster preset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSpec {
    pub id: String,
    pub role: String,
    /// Writer, reviewer or QA (T-092); `None` for rosters saved before it existed.
    #[serde(default)]
    pub role_kind: Option<RoleKind>,
    pub provider: ProviderKind,
    pub model: String,
    #[serde(default)]
    pub effort: Option<Effort>,
    pub harness: HarnessKind,
    pub count: u8,
    /// Whether chats may hand it work (T-144); `None` takes the provider's default, see `in_chats`.
    #[serde(default)]
    pub use_in_chats: Option<bool>,
}

impl AgentSpec {
    /// Whether chats may use this member: the owner's choice, else yes unless its provider bills
    /// per use, so an update never starts spending on an API key by itself (owner, 2026-12-22).
    pub fn in_chats(&self) -> bool {
        self.use_in_chats.unwrap_or(!matches!(
            self.provider,
            ProviderKind::AnthropicApi | ProviderKind::OpenAi | ProviderKind::GrokApi
        ))
    }

    /// The build job's orchestrator row. A chat never uses it: there the chat's model leads.
    /// Mirrors `isOrchestratorAgent` in `src/roster/api.ts`.
    pub fn is_lead(&self) -> bool {
        let lead = |s: &str| {
            let s = s.trim();
            s.eq_ignore_ascii_case("assistant") || s.eq_ignore_ascii_case("orchestrator")
        };
        lead(&self.id) || lead(&self.role)
    }
}

/// Named collection of agents that can be selected for a build job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RosterPreset {
    pub id: String,
    pub name: String,
    pub agents: Vec<AgentSpec>,
    #[serde(default)]
    pub built_in: bool,
}

/// How switching models in an open chat carries context over (T-046).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SwitchCarry {
    #[default]
    Handoff,
    Full,
}

/// Which model writes background chat handoff summaries (T-046).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HandoffWriter {
    #[default]
    Local,
    Haiku,
    ChatModel,
}

/// `AppSettings::quota_warn_pct` (T-046): percentage left at which a low-quota callout appears,
/// or `None` for off. Its own type so a settings file without the field defaults to 5%.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QuotaWarnPct(pub Option<u8>);

impl Default for QuotaWarnPct {
    fn default() -> Self {
        Self(Some(5))
    }
}

/// Whether clicking the window close button (X) hides Central to the system tray (T-052).
/// Own type so both `AppSettings::default()` and legacy `settings.json` default to `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CloseToTray(pub bool);

impl Default for CloseToTray {
    fn default() -> Self {
        Self(true)
    }
}

/// Whether the chat box suggests a next message after a reply (T-101). Own type so both
/// `AppSettings::default()` and legacy `settings.json` default to `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PromptSuggestions(pub bool);

impl Default for PromptSuggestions {
    fn default() -> Self {
        Self(true)
    }
}

/// Whether Central checks GitHub Releases automatically on startup and every 4 hours (T-054).
/// Own type so both `AppSettings::default()` and legacy `settings.json` default to `true`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AutoCheckUpdates(pub bool);

impl Default for AutoCheckUpdates {
    fn default() -> Self {
        Self(true)
    }
}

/// Whether the CLI tools are updated automatically (T-132). Own type so both
/// `AppSettings::default()` and older settings files default to `true` (owner decision).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AutoUpdateTools(pub bool);

impl Default for AutoUpdateTools {
    fn default() -> Self {
        Self(true)
    }
}

/// How tight the chat's lines sit (T-089, Appearance, Text).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineSpacing {
    Tight,
    #[default]
    Normal,
    Roomy,
}

/// How wide the chat's message column grows (T-089).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ChatWidth {
    Narrow,
    #[default]
    Comfortable,
    Wide,
    Full,
}

pub const MIN_TEXT_SIZE: u8 = 12;
pub const MAX_TEXT_SIZE: u8 = 20;
pub const MAX_FONT_NAME_LEN: usize = 80;

/// Reading settings from Appearance > Text (T-089). Fonts are a keyword the page knows
/// ("default", "geist", "geist-mono", "serif", "dyslexia") or an installed family as "system:<name>".
/// `#[serde(default)]` on the struct so a settings file without it, or with only some of the
/// fields, loads with these defaults.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextSettings {
    /// Chat text size in px; the side panel and code scale with it. 15 is the design size.
    pub size: u8,
    pub chat_font: String,
    pub code_font: String,
    pub line_spacing: LineSpacing,
    pub chat_width: ChatWidth,
    /// Chat text colour: "default", a tint ("warm", "cool", "green", "rose") or "#rrggbb" (T-089).
    pub chat_color: String,
    /// Chat text brightness in percent, 60 to 120; 100 is the theme's own (T-089).
    pub chat_brightness: u8,
}

pub const MIN_CHAT_BRIGHTNESS: u8 = 60;
pub const MAX_CHAT_BRIGHTNESS: u8 = 120;

impl Default for TextSettings {
    fn default() -> Self {
        Self {
            size: 15,
            chat_font: "default".into(),
            code_font: "geist-mono".into(),
            line_spacing: LineSpacing::Normal,
            chat_width: ChatWidth::Comfortable,
            chat_color: "default".into(),
            chat_brightness: 100,
        }
    }
}

/// Which Windows notifications the hub shows while its window is not focused (T-090).
/// All on by default, also for a `settings.json` without the field or with only some of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NotificationSettings {
    /// A job or chat needs the owner (blocked, or waiting for an approval).
    pub blocked: bool,
    /// A job finished.
    pub finished: bool,
    /// A job failed.
    pub failed: bool,
    /// A pull request's checks are all green and it can be merged (T-091).
    pub pr_ready: bool,
}

impl Default for NotificationSettings {
    fn default() -> Self {
        Self {
            blocked: true,
            finished: true,
            failed: true,
            pr_ready: true,
        }
    }
}

/// A colour setting is a known keyword or exactly `#rrggbb`, nothing a stylesheet could be
/// broken with.
fn valid_color(value: &str) -> bool {
    matches!(value, "default" | "warm" | "cool" | "green" | "rose")
        || (value.len() == 7
            && value.starts_with('#')
            && value[1..].chars().all(|c| c.is_ascii_hexdigit()))
}

/// A font setting is a keyword, or "system:" and an installed family name without anything
/// that could end a CSS string or declaration.
fn validate_font(value: &str, what: &str) -> Result<(), String> {
    let name = value.strip_prefix("system:").unwrap_or(value);
    let bad = |c: char| c.is_control() || c == '\\' || "\"'`;{}<>()/@:".contains(c);
    if name.trim().is_empty() || name.chars().count() > MAX_FONT_NAME_LEN || name.chars().any(bad) {
        return Err(format!("{what} isn't a font name the hub can use."));
    }
    Ok(())
}

/// Reads the `text` block field by field: a value that doesn't parse or doesn't pass the checks
/// keeps its default, the rest is used.
fn lenient_text_settings<'de, D>(d: D) -> Result<TextSettings, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(d)?;
    Ok(text_settings_from_value(&value))
}

pub fn text_settings_from_value(value: &serde_json::Value) -> TextSettings {
    let mut out = TextSettings::default();
    let Some(obj) = value.as_object() else {
        return out;
    };
    if let Some(n) = obj.get("size").and_then(serde_json::Value::as_u64)
        && (MIN_TEXT_SIZE as u64..=MAX_TEXT_SIZE as u64).contains(&n)
    {
        out.size = n as u8;
    }
    for (key, slot) in [
        ("chatFont", &mut out.chat_font),
        ("codeFont", &mut out.code_font),
    ] {
        if let Some(f) = obj.get(key).and_then(serde_json::Value::as_str)
            && validate_font(f, "").is_ok()
        {
            *slot = f.to_string();
        }
    }
    if let Some(v) = obj
        .get("lineSpacing")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.line_spacing = v;
    }
    if let Some(v) = obj
        .get("chatWidth")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
    {
        out.chat_width = v;
    }
    if let Some(c) = obj.get("chatColor").and_then(serde_json::Value::as_str)
        && valid_color(c)
    {
        out.chat_color = c.to_string();
    }
    if let Some(n) = obj
        .get("chatBrightness")
        .and_then(serde_json::Value::as_u64)
        && (MIN_CHAT_BRIGHTNESS as u64..=MAX_CHAT_BRIGHTNESS as u64).contains(&n)
    {
        out.chat_brightness = n as u8;
    }
    out
}

pub fn validate_text_settings(t: &TextSettings) -> Result<(), String> {
    if !(MIN_TEXT_SIZE..=MAX_TEXT_SIZE).contains(&t.size) {
        return Err(format!(
            "Text size must be between {MIN_TEXT_SIZE} and {MAX_TEXT_SIZE} px."
        ));
    }
    validate_font(&t.chat_font, "The chat font")?;
    validate_font(&t.code_font, "The code font")?;
    if !valid_color(&t.chat_color) {
        return Err("The chat text colour isn't one the hub can use.".into());
    }
    if !(MIN_CHAT_BRIGHTNESS..=MAX_CHAT_BRIGHTNESS).contains(&t.chat_brightness) {
        return Err(format!(
            "Chat text brightness must be between {MIN_CHAT_BRIGHTNESS} and {MAX_CHAT_BRIGHTNESS} percent."
        ));
    }
    Ok(())
}

/// Application-wide settings persisted in `settings.json`.
///
/// Cost and token limits default to `None` (no limit, matching owner decision).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub theme: ThemeMode,
    #[serde(default)]
    pub cost_limit_usd: Option<f64>,
    #[serde(default)]
    pub token_limit: Option<u64>,
    /// What build-job workers may do without asking. Default `acceptEdits` (file edits
    /// only); the owner can opt in to `fullAccess` (edits and any command) in Settings
    /// (owner decision 2026-12-10), or pick `ask` so Claude Code workers ask for each edit
    /// and command (T-065).
    #[serde(default)]
    pub worker_permissions: crate::providers::PermissionMode,
    /// Optional longest a single worker may run, in minutes; `None` (default) means no
    /// limit, like Claude Code and Antigravity. Reaching it cancels that worker.
    #[serde(default)]
    pub worker_max_minutes: Option<u64>,
    /// Optional context window (tokens) for hub tool-loop workers on Ollama. `None`
    /// (default) keeps Ollama's own default; a value makes those workers use Ollama's
    /// native `/api/chat` with `options.num_ctx`, which the OpenAI-compatible endpoint
    /// ignores, so long tool loops don't silently lose their early messages.
    #[serde(default)]
    pub ollama_context_tokens: Option<u32>,
    /// Minutes with no chat reply before a Strata model the hub started is stopped (T-038);
    /// `null` is Never. Default 15.
    #[serde(default)]
    pub strata_idle_minutes: StrataIdleMinutes,
    /// Saved custom themes (T-030).
    #[serde(default)]
    pub custom_themes: Vec<CustomTheme>,
    /// Id of the custom theme in use; required when `theme` is `custom`.
    #[serde(default)]
    pub active_custom_theme: Option<String>,
    /// Default way to carry context when switching models in a chat (T-046).
    #[serde(default)]
    pub switch_carry: SwitchCarry,
    /// Which model writes background handoff summaries (T-046).
    #[serde(default)]
    pub handoff_writer: HandoffWriter,
    /// Optional Ollama model override for writing handoff summaries (T-046).
    #[serde(default)]
    pub handoff_local_model: Option<String>,
    /// Remaining quota percentage that triggers the low-quota warning callout (T-046).
    #[serde(default)]
    pub quota_warn_pct: QuotaWarnPct,
    /// Hide the main window to the Windows system tray on close instead of quitting (T-052).
    #[serde(default)]
    pub close_to_tray: CloseToTray,
    /// Check GitHub Releases automatically and download verified updates in the background (T-054).
    #[serde(default)]
    pub auto_check_updates: AutoCheckUpdates,
    /// Update the CLI tools (Claude Code, Codex, Antigravity, Ollama) automatically (T-132).
    #[serde(default)]
    pub auto_update_tools: AutoUpdateTools,
    /// Minutes before an unanswered "Ask every time" request is denied; `null` is never (T-065).
    #[serde(default)]
    pub approval_timeout_minutes: ApprovalTimeoutMinutes,
    /// Text size, fonts, line spacing and chat width (T-089). Read leniently: one bad value (a
    /// hand edit, or a value a newer version wrote) falls back to its default and never sends
    /// the whole settings file to quarantine.
    #[serde(default, deserialize_with = "lenient_text_settings")]
    pub text: TextSettings,
    /// Suggest a next message after each reply, Tab to accept (T-101). Default on. The chat's
    /// own model writes it inline (`chats::next_prompt`).
    #[serde(default)]
    pub prompt_suggestions: PromptSuggestions,
    /// Subagents on other models (T-130): off until the owner turns it on.
    #[serde(default)]
    pub subagents: SubagentSettings,
    /// Chats get the two tools that find and suggest extensions (T-211).
    #[serde(default = "on")]
    pub suggest_extensions: bool,
    /// Their searches also ask the open MCP Registry, which gets the words (T-212).
    #[serde(default)]
    pub community_in_chats: bool,
    /// The rules every agent follows, whatever model runs it (T-133).
    #[serde(default)]
    pub rules: RulesSettings,
    /// Which toasts to show while the window is not focused (T-090).
    #[serde(default)]
    pub notifications: NotificationSettings,
    /// The GitHub account (a name, never a token) each repository's pull requests are made
    /// with, keyed by the repository folder (T-091). The token comes from `gh` at call time.
    #[serde(default)]
    pub github_accounts: std::collections::BTreeMap<String, String>,
    /// Ordered rules that pick the agent, reviewer and QA agent for a task (T-093).
    #[serde(default)]
    pub routing: crate::orchestrator::routing::RoutingConfig,
    /// Id of the roster preset ("team") new jobs and the Home panel start from; `None` or an
    /// id that no longer exists means the first preset. Set from the Roster tab.
    #[serde(default)]
    pub default_roster_id: Option<String>,
}

pub const MAX_CUSTOM_THEMES: usize = 20;
pub const MAX_THEME_NAME_LEN: usize = 40;
pub const MAX_THEME_DIM: u8 = 90;
pub const MAX_THEME_BLUR: u8 = 20;
/// Background position (T-031): offsets in percent of the window, zoom in percent.
pub const MAX_THEME_OFFSET: i8 = 50;
pub const MIN_THEME_ZOOM: u16 = 50;
pub const MAX_THEME_ZOOM: u16 = 200;

fn on() -> bool {
    true
}

fn default_zoom() -> u16 {
    100
}

fn default_box_opacity() -> u8 {
    100
}

/// Kind of a custom theme background file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BackgroundKind {
    Image,
    Video,
}

/// A background file the hub copied into its own `backgrounds` folder (see `backgrounds.rs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeBackground {
    pub file: String,
    pub kind: BackgroundKind,
}

/// Which areas of the window show the background.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeAreas {
    #[serde(default)]
    pub chat: bool,
    #[serde(default)]
    pub sidebar: bool,
    #[serde(default)]
    pub panel: bool,
}

/// A named custom theme: base palette, optional background, dim and blur, and its areas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomTheme {
    pub id: String,
    pub name: String,
    pub base: ThemeMode,
    #[serde(default)]
    pub background: Option<ThemeBackground>,
    pub dim: u8,
    pub blur: u8,
    #[serde(default)]
    pub areas: ThemeAreas,
    /// Moves the background sideways / up and down, -50..=50 % of the window (T-031), so a
    /// part of the picture hidden behind a solid area can be brought into view.
    #[serde(default)]
    pub offset_x: i8,
    #[serde(default)]
    pub offset_y: i8,
    /// Background size, 50..=200 % (100 fills the window). Below 100 the whole picture fits.
    #[serde(default = "default_zoom")]
    pub zoom: u16,
    /// Per-panel card/box opacity (0..=100 %) when that area shows a background (T-051).
    #[serde(default)]
    pub sidebar_opacity: u8,
    #[serde(default = "default_box_opacity")]
    pub chat_opacity: u8,
    #[serde(default = "default_box_opacity")]
    pub panel_opacity: u8,
}

/// Validates the custom theme list and the active id. Called by `validate_settings`.
fn validate_custom_themes(settings: &AppSettings) -> Result<(), String> {
    if settings.custom_themes.len() > MAX_CUSTOM_THEMES {
        return Err(format!(
            "You can save at most {MAX_CUSTOM_THEMES} custom themes."
        ));
    }
    let mut seen = HashSet::new();
    for t in &settings.custom_themes {
        validate_id(&t.id, "Custom theme")?;
        if !seen.insert(t.id.as_str()) {
            return Err(format!("Duplicate custom theme id '{}'.", t.id));
        }
        let name = t.name.trim();
        if name.is_empty() || name.chars().count() > MAX_THEME_NAME_LEN {
            return Err(format!(
                "Custom theme name must be 1 to {MAX_THEME_NAME_LEN} characters."
            ));
        }
        if name.chars().any(|c| c.is_control()) {
            return Err("Custom theme name cannot contain control characters.".into());
        }
        if !matches!(
            t.base,
            ThemeMode::Light | ThemeMode::Dark | ThemeMode::Warm | ThemeMode::Charcoal
        ) {
            return Err("A custom theme's base must be Light, Dark, Warm or Charcoal.".into());
        }
        if t.dim > MAX_THEME_DIM {
            return Err(format!("Dim must be between 0 and {MAX_THEME_DIM}."));
        }
        if t.blur > MAX_THEME_BLUR {
            return Err(format!("Blur must be between 0 and {MAX_THEME_BLUR}."));
        }
        if t.offset_x.abs() > MAX_THEME_OFFSET || t.offset_y.abs() > MAX_THEME_OFFSET {
            return Err(format!(
                "Background position must be between -{MAX_THEME_OFFSET} and {MAX_THEME_OFFSET}."
            ));
        }
        if !(MIN_THEME_ZOOM..=MAX_THEME_ZOOM).contains(&t.zoom) {
            return Err(format!(
                "Background zoom must be between {MIN_THEME_ZOOM} and {MAX_THEME_ZOOM}."
            ));
        }
        if t.sidebar_opacity > 100 || t.chat_opacity > 100 || t.panel_opacity > 100 {
            return Err("Box opacity must be between 0 and 100.".into());
        }
        if let Some(bg) = &t.background {
            let kind = super::backgrounds::kind_of_background_name(&bg.file)
                .ok_or("A theme background must be a file the hub imported.")?;
            if kind != bg.kind {
                return Err("The theme background's kind doesn't match its file.".into());
            }
        }
    }
    if settings.theme == ThemeMode::Custom {
        match &settings.active_custom_theme {
            Some(id) if seen.contains(id.as_str()) => {}
            _ => return Err("The active custom theme doesn't exist.".into()),
        }
    }
    Ok(())
}

/// `AppSettings::strata_idle_minutes` (T-038): one of `STRATA_IDLE_CHOICES`, or `None` for
/// Never. Its own type so a settings file without the field gets 15, not Never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StrataIdleMinutes(pub Option<u32>);

impl Default for StrataIdleMinutes {
    fn default() -> Self {
        Self(Some(15))
    }
}

/// The idle times Settings offers for Strata models the hub started.
pub const STRATA_IDLE_CHOICES: [u32; 4] = [5, 15, 30, 60];

/// `AppSettings::approval_timeout_minutes` (T-065): minutes before an unanswered "Ask every
/// time" request is denied, one of `APPROVAL_TIMEOUT_CHOICES`, or `None` for never auto-deny.
/// Its own type so a settings file without the field gets 10, not never.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ApprovalTimeoutMinutes(pub Option<u64>);

impl Default for ApprovalTimeoutMinutes {
    fn default() -> Self {
        Self(Some(crate::approvals::DEFAULT_TIMEOUT_MINUTES))
    }
}

/// The approval timeouts Settings offers.
pub const APPROVAL_TIMEOUT_CHOICES: [u64; 3] = [2, 10, 30];

/// Bounds for `AppSettings::ollama_context_tokens`.
pub const MIN_OLLAMA_CONTEXT: u32 = 2_048;
pub const MAX_OLLAMA_CONTEXT: u32 = 1_048_576;

/// Built-in presets that are always available and cannot be modified or deleted.
pub fn default_rosters() -> Vec<RosterPreset> {
    vec![RosterPreset {
        id: DEFAULT_ROSTER_ID.to_string(),
        name: "Default Team".to_string(),
        agents: vec![
            AgentSpec {
                id: "orchestrator".to_string(),
                role: "Orchestrator".to_string(),
                role_kind: None,
                provider: ProviderKind::ClaudeCode,
                model: "opus".to_string(),
                effort: Some(Effort::Medium),
                harness: HarnessKind::ClaudeCode,
                count: 1,
                use_in_chats: None,
            },
            AgentSpec {
                id: "worker".to_string(),
                role: "Worker".to_string(),
                role_kind: None,
                provider: ProviderKind::ClaudeCode,
                model: "sonnet".to_string(),
                effort: Some(Effort::Medium),
                harness: HarnessKind::ClaudeCode,
                count: 2,
                use_in_chats: None,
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

/// Rejects values that look like accidentally pasted API keys or bearer tokens. Called by
/// `check_roster_secrets` on save only: a stricter rule must never make an older saved
/// `rosters.json` fail to load and be quarantined. Splits the value into words on spaces
/// and punctuation (`key=sk-...`, `"ghp_..."`, `(AKIA...)`), then checks key prefixes,
/// AWS ids, JWTs, long hex runs and long mixed-case runs.
fn reject_secret_like(value: &str, field: &str) -> Result<(), String> {
    let reject = || {
        Err(format!(
            "{field} looks like a secret or token. Credentials must never be stored in roster settings."
        ))
    };
    if value.to_ascii_lowercase().starts_with("bearer ") {
        return reject();
    }
    if value
        .split(is_secret_separator)
        .filter(|w| !w.is_empty())
        .any(looks_like_secret)
    {
        return reject();
    }
    Ok(())
}

/// Characters that split a value into words for secret detection (`key=sk-...`, `"ghp_..."`).
pub(crate) fn is_secret_separator(c: char) -> bool {
    c.is_whitespace() || "=:\"'`(),;<>[]{}|".contains(c)
}

/// True when one word looks like an API key or token: provider key prefixes, AWS ids, JWTs,
/// long hex runs or long mixed-case runs. Shared by `reject_secret_like` and the handoff
/// summary redaction in `chats::handoff`.
pub(crate) fn looks_like_secret(word: &str) -> bool {
    // Lower-case prefixes of common providers' keys and tokens.
    const PREFIXES: [&str; 26] = [
        "sk-",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "aiza",
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "xoxa-",
        "xoxs-",
        "xapp-",
        "gsk_",
        "hf_",
        "ya29.",
        "1//",
        "pplx-",
        "r8_",
        "npm_",
        "pypi-",
        "lin_api_",
    ];
    // Short words with a key prefix are ordinary names ("sk-learn", "Aizawa"); real keys
    // are much longer.
    const MIN_PREFIXED_KEY_LEN: usize = 16;
    let lower = word.to_ascii_lowercase();
    if word.len() >= MIN_PREFIXED_KEY_LEN && PREFIXES.iter().any(|p| lower.starts_with(p)) {
        return true;
    }
    // AWS access key ids: AKIA/ASIA + 16 upper-case letters or digits.
    if word.len() == 20
        && (word.starts_with("AKIA") || word.starts_with("ASIA"))
        && word
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return true;
    }
    // JWTs (Google, Azure and many others): base64 JSON header and dot-separated parts.
    if word.starts_with("eyJ") && word.matches('.').count() >= 2 {
        return true;
    }
    // Hex tokens (GitHub classic PATs, Heroku and Azure keys): 32+ hex digits.
    if word.len() >= 32 && word.chars().all(|c| c.is_ascii_hexdigit()) {
        return true;
    }
    // Generic keys: a long run of mixed-case letters and digits, optionally with
    // base64 punctuation. Model names are short segments between separators.
    if word.len() >= 32
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_+/".contains(c))
        && word.chars().any(|c| c.is_ascii_uppercase())
        && word.chars().any(|c| c.is_ascii_lowercase())
        && word.chars().any(|c| c.is_ascii_digit())
        && longest_alnum_run(word) >= 24
    {
        return true;
    }
    false
}

/// Length of the longest run of ASCII letters and digits in `word`, so model names made
/// of short segments (`Qwen2.5-Coder-32B-Instruct`) are told apart from random keys.
fn longest_alnum_run(word: &str) -> usize {
    word.split(|c: char| !c.is_ascii_alphanumeric())
        .map(str::len)
        .max()
        .unwrap_or(0)
}

/// Refuses a roster whose ids, name, roles or models look like credentials. Called by
/// `StoreState::save_roster` only (not on load, see `reject_secret_like`).
pub fn check_roster_secrets(preset: &RosterPreset) -> Result<(), String> {
    reject_secret_like(&preset.id, "Roster id")?;
    reject_secret_like(&preset.name, "Roster name")?;
    for agent in &preset.agents {
        reject_secret_like(&agent.id, "Agent id")?;
        reject_secret_like(&agent.role, "Agent role")?;
        reject_secret_like(&agent.model, "Agent model")?;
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
    Ok(trimmed.to_string())
}

/// Validates and normalizes one agent spec.
pub fn validate_agent(agent: &AgentSpec) -> Result<AgentSpec, String> {
    validate_id(&agent.id, "Agent")?;
    let role = validate_text(&agent.role, "Agent role", MAX_LABEL_LEN)?;
    let mut model = validate_text(&agent.model, "Agent model", MAX_MODEL_LEN)?;
    // The connected router chooses; names from before it did are not on its list (T-205).
    if agent.provider == ProviderKind::FreeLlmApi {
        model = crate::providers::central_api::AUTO.into();
    }
    if !(MIN_AGENT_COUNT..=MAX_AGENT_COUNT).contains(&agent.count) {
        return Err(format!(
            "Agent count must be between {MIN_AGENT_COUNT} and {MAX_AGENT_COUNT}."
        ));
    }
    Ok(AgentSpec {
        id: agent.id.clone(),
        role,
        role_kind: agent.role_kind,
        provider: agent.provider,
        model,
        effort: agent.effort,
        harness: agent.harness,
        count: agent.count,
        use_in_chats: agent.use_in_chats,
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
    validate_subagents(&settings.subagents)?;
    validate_rules(&settings.rules)?;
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
    if let Some(n) = settings.ollama_context_tokens
        && !(MIN_OLLAMA_CONTEXT..=MAX_OLLAMA_CONTEXT).contains(&n)
    {
        return Err(format!(
            "Ollama context window must be between {MIN_OLLAMA_CONTEXT} and {MAX_OLLAMA_CONTEXT} tokens."
        ));
    }
    if let Some(m) = settings.strata_idle_minutes.0
        && !STRATA_IDLE_CHOICES.contains(&m)
    {
        return Err("Strata idle stop must be 5, 15, 30 or 60 minutes, or Never.".into());
    }
    if let Some(m) = settings.approval_timeout_minutes.0
        && !APPROVAL_TIMEOUT_CHOICES.contains(&m)
    {
        return Err("Approval timeout must be 2, 10 or 30 minutes, or never.".into());
    }
    if let Some(pct) = settings.quota_warn_pct.0
        && !(1..=99).contains(&pct)
    {
        return Err("Quota warning threshold must be between 1% and 99%, or off.".into());
    }
    if let Some(id) = &settings.default_roster_id {
        validate_id(id, "Default roster")?;
    }
    for (repo, account) in &settings.github_accounts {
        if repo.trim().is_empty() || !crate::github::valid_account(account) {
            return Err(
                "A GitHub account name has letters, digits and hyphens only, up to 39 characters."
                    .into(),
            );
        }
    }
    if let Some(raw_model) = settings.handoff_local_model.as_deref() {
        let model = raw_model.trim();
        if model.is_empty() {
            return Err("Handoff local model cannot be empty.".into());
        }
        reject_secret_like(model, "Handoff local model")?;
        if !crate::chats::runs::valid_model(model) {
            return Err("Handoff local model has an invalid model name.".into());
        }
    }
    validate_text_settings(&settings.text)?;
    settings.routing.validate()?;
    validate_custom_themes(settings)
}

/// How far a model could be used as a subagent before teams decided it (T-130 to T-143). Read only
/// to offer those models for the owner's team once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SubagentAccess {
    Off,
    Read,
    Write,
}

/// What happens to unfinished work when a chat's team budget runs out (T-144).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BudgetOut {
    /// The chat shows the handoffs and asks the owner.
    #[default]
    Ask,
    /// The chat's own model finishes from the handoffs.
    Lead,
}

/// What a chat's writers may do without asking (T-209). Reviewers and QA are always read only.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MemberPermissions {
    /// Whatever the chat may do.
    #[default]
    Chat,
    Auto,
    AcceptEdits,
}

/// How chats use the owner's team (T-130, T-144; set in the Roster). Which members and models is
/// the team's own business (`RosterPreset`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubagentSettings {
    /// Chats may hand work to their team. On for new installs (owner, 2026-12-22).
    pub enabled: bool,
    /// Subagents running at once per chat; more wait their turn.
    pub max_running: u8,
    /// Tokens all of one chat's subagents may use together.
    pub budget_tokens: u64,
    /// Apply a finished worktree writer's changes to the chat's folder by itself (owner,
    /// 2026-12-20); off, the card's "Merge into chat" button does it.
    pub auto_merge: bool,
    pub on_budget_out: BudgetOut,
    pub permissions: MemberPermissions,
    /// What Settings › Subagents allowed before T-144, by model key. The Roster offers these
    /// models once and then empties it.
    pub models: std::collections::BTreeMap<String, SubagentAccess>,
}

impl Default for SubagentSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_running: 3,
            budget_tokens: 400_000,
            auto_merge: true,
            on_budget_out: BudgetOut::Ask,
            permissions: MemberPermissions::Chat,
            models: Default::default(),
        }
    }
}

/// Settings › Rules (T-133), read by `rules::collect`. The default sends each project's own
/// rule files to every agent and has no global rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RulesSettings {
    /// A rule file on this PC (full path), read fresh for each reply and never edited.
    pub global_file: Option<String>,
    /// Rules typed in Settings, sent after the linked file.
    pub extra: String,
    /// Send the project's `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` to every agent.
    pub project_files: bool,
}

impl Default for RulesSettings {
    fn default() -> Self {
        Self {
            global_file: None,
            extra: String::new(),
            project_files: true,
        }
    }
}

/// Longest "Extra rules" text; longer rules belong in a file.
pub const MAX_EXTRA_RULES_CHARS: usize = 40_000;

/// Only text files can be linked: their content goes to every model the owner uses. Called by
/// `validate_rules` and `rules::get_rules_overview`.
pub fn check_rules_file(file: &str) -> Result<(), String> {
    let path = std::path::Path::new(file);
    let is_text = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["md", "mdc", "txt"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    });
    if path.is_absolute() && is_text {
        Ok(())
    } else {
        Err("Link a rules file that ends in .md, .mdc or .txt.".into())
    }
}

fn validate_rules(r: &RulesSettings) -> Result<(), String> {
    if let Some(file) = &r.global_file {
        check_rules_file(file)?;
    }
    if r.extra.chars().count() > MAX_EXTRA_RULES_CHARS {
        return Err(format!(
            "Extra rules can be up to {MAX_EXTRA_RULES_CHARS} characters. Put longer rules in a file and link it."
        ));
    }
    Ok(())
}

/// Highest "running at once" the owner may pick (owner, 2026-12-20: default 3, a cap is fine).
pub const MAX_SUBAGENTS_RUNNING: u8 = 8;

fn validate_subagents(s: &SubagentSettings) -> Result<(), String> {
    if !(1..=MAX_SUBAGENTS_RUNNING).contains(&s.max_running) {
        return Err(format!(
            "Subagents running at once must be between 1 and {MAX_SUBAGENTS_RUNNING}."
        ));
    }
    if !(10_000..=5_000_000).contains(&s.budget_tokens) {
        return Err("The subagent token budget must be between 10k and 5M tokens.".into());
    }
    if s.models.len() > 500
        || s.models
            .keys()
            .any(|k| k.is_empty() || k.len() > 200 || k.chars().any(char::is_control))
    {
        return Err("The subagent model list has an entry the hub can't use.".into());
    }
    Ok(())
}
