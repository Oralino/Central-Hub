// Contract between the Settings tab and the Rust `store` and `providers` modules (T-016).
// Raw API keys are sent only to `set_provider_key` (Windows Credential Manager) and
// are never returned by Rust; only masked suffixes cross back to the UI.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";

export type ThemePreference = "system" | "light" | "dark" | "warm" | "charcoal" | "custom";
/** Palettes a custom theme can be based on. */
export type CustomBase = "light" | "dark" | "warm" | "charcoal";
export type BackgroundKind = "image" | "video";

/** A file the hub copied into its own backgrounds folder (T-030); `file` is its name only. */
export interface ThemeBackground {
  file: string;
  kind: BackgroundKind;
}

export interface ThemeAreas {
  chat: boolean;
  sidebar: boolean;
  panel: boolean;
}

export interface CustomTheme {
  id: string;
  name: string;
  base: CustomBase;
  background: ThemeBackground | null;
  /** 0 to 90: how strongly each area's own colour covers the background. */
  dim: number;
  /** 0 to 20 px. */
  blur: number;
  areas: ThemeAreas;
  /** Background position (T-031): -50 to 50, percent of the window. */
  offsetX: number;
  offsetY: number;
  /** Background size, 50 to 200 percent; 100 fills the window. */
  zoom: number;
  /** Per-panel card/box opacity (0 to 100%) when that panel shows a background (T-051). */
  sidebarOpacity?: number;
  chatOpacity?: number;
  panelOpacity?: number;
}

/** Pick a media file the background layer can play: the formats the importer accepts. */
export const BACKGROUND_EXTENSIONS = ["png", "jpg", "jpeg", "webp", "gif", "mp4", "webm"];
export type ProviderKind = "cli" | "api" | "local";
/** What build-job workers may do without asking; `fullAccess` is opt-in. `ask` is shown as
 * "Ask every time" (T-065): Claude Code workers ask the owner before each edit and command. */
export type WorkerPermissions = "ask" | "acceptEdits" | "fullAccess";
/** How an open chat moves to another model by default (T-046). */
export type SwitchCarrySetting = "handoff" | "full";
/** Which model keeps the rolling context handoff up to date (T-046). */
export type HandoffWriter = "local" | "haiku" | "chatModel";

export type LineSpacing = "tight" | "normal" | "roomy";
export type ChatWidth = "narrow" | "comfortable" | "wide" | "full";

/** Reading settings from Appearance > Text (T-089). Fonts are a keyword ("default", "geist", "geist-mono",
 * "serif", "dyslexia") or "system:" and an installed family. Mirrors `TextSettings` in store/model.rs. */
export interface TextSettings {
  /** Chat text size in px, 12 to 20; 15 is the design size. */
  size: number;
  chatFont: string;
  codeFont: string;
  lineSpacing: LineSpacing;
  chatWidth: ChatWidth;
  /** "default", a tint ("warm", "cool", "green", "rose") or "#rrggbb". */
  chatColor: string;
  /** Chat text brightness in percent, 60 to 120; 100 is the theme's own. */
  chatBrightness: number;
}

export const DEFAULT_TEXT: TextSettings = {
  size: 15,
  chatFont: "default",
  codeFont: "geist-mono",
  lineSpacing: "normal",
  chatWidth: "comfortable",
  chatColor: "default",
  chatBrightness: 100,
};

export interface AppSettings {
  theme: ThemePreference;
  costLimitUsd: number | null;
  tokenLimit: number | null;
  workerPermissions: WorkerPermissions;
  /** Longest one worker may run, in minutes; null = no limit. */
  workerMaxMinutes: number | null;
  /** Context window (tokens) for hub workers on Ollama; null = Ollama's own default. */
  ollamaContextTokens: number | null;
  /** Minutes with no chat reply before a Strata model the hub started is stopped (T-038); null is Never */
  strataIdleMinutes: number | null;
  /** Saved custom themes (T-030). */
  customThemes: CustomTheme[];
  /** Id of the theme in use when `theme` is "custom". */
  activeCustomTheme: string | null;
  /** Default carry mode when switching models in an open chat (T-046). */
  switchCarry: SwitchCarrySetting;
  /** Writer used for rolling context handoffs (T-046). */
  handoffWriter: HandoffWriter;
  /** Chosen Ollama model for handoffs when `handoffWriter` is "local"; null = Auto. */
  handoffLocalModel: string | null;
  /** Warn when remaining quota drops to or below this percent (1..=99); null = Off. */
  quotaWarnPct: number | null;
  /** Hide the window to the Windows system tray on close instead of quitting (T-052). */
  closeToTray: boolean;
  /** Check GitHub Releases automatically and download verified updates in the background (T-054). */
  autoCheckUpdates: boolean;
  /** Update the CLI tools (Claude Code, Codex, Antigravity, Ollama) automatically (T-132). */
  autoUpdateTools: boolean;
  /** Minutes before an unanswered "Ask every time" request is denied (2, 10 or 30); null = never (T-065). */
  approvalTimeoutMinutes: number | null;
  /** Text size, fonts, line spacing and chat width (T-089). */
  text: TextSettings;
  /** Suggest a next message after a reply, Tab to accept (T-101). */
  promptSuggestions: boolean;
  /** Let agents search the extension catalogue and suggest extensions in chats (T-211). */
  suggestExtensions: boolean;
  /** Include unreviewed community results from the open MCP Registry in chat suggestions (T-212). */
  communityInChats: boolean;
  /** Which Windows notifications to show while the window is not focused (T-090). */
  notifications: NotificationSettings;
  /** GitHub account name per repository folder (a normalised path), for pull requests (T-091). Names only, no tokens. */
  githubAccounts: Record<string, string>;
  /** Ordered rules that pick the agent, reviewer and QA agent for a task (T-093). */
  routing: RoutingConfig;
  /** Roster preset ("team") new jobs start from; null or a deleted id means the first preset. Set in the Roster tab. */
  defaultRosterId: string | null;
  /** Subagents on any model (T-130): the master switch, limits and per-model access. */
  subagents: SubagentSettings;
  /** The rules every agent follows, whatever model runs it (T-133). */
  rules: RulesSettings;
}

/** Settings > Rules (T-133). */
export interface RulesSettings {
  /** Full path of a linked rules file; read for each reply, never edited. */
  globalFile: string | null;
  /** Rules typed in Settings, sent after the linked file. */
  extra: string;
  /** Send the project's AGENTS.md, CLAUDE.md and GEMINI.md to every agent. */
  projectFiles: boolean;
}

export const DEFAULT_RULES: RulesSettings = { globalFile: null, extra: "", projectFiles: true };

/** Longest extra rules; matches MAX_EXTRA_RULES_CHARS in store/model.rs. */
export const MAX_EXTRA_RULES_CHARS = 40_000;

/** A linked file as Settings > Rules shows it. Mirrors `RulesOverview` in src-tauri/src/rules. */
export interface RulesOverview {
  label: string;
  state: "sent" | "missing" | "unreadable";
  tokens: number;
  sections: { title: string; tokens: number; mainOnly: boolean }[];
}

/** How chats use the owner's team (T-130, T-144), set in the Roster. Who is on it is the team's own business. */
export interface SubagentSettings {
  /** Chats may hand work to their team. */
  enabled: boolean;
  /** Members at work at once per chat, 1 to 8. */
  maxRunning: number;
  /** Token budget per chat, 10 000 to 5 000 000. */
  budgetTokens: number;
  /** Apply a finished worktree writer's changes to the chat's folder by itself (default on). */
  autoMerge: boolean;
  /** When a chat's budget runs out: ask the owner, or let the chat's own model finish. */
  onBudgetOut: "ask" | "lead";
  /** What writers may do without asking; "chat" follows the chat (T-209). Reviewers and QA only read. */
  permissions: "chat" | "auto" | "acceptEdits";
  /** What Settings > Subagents allowed before T-144, by model key; the Roster offers these once. */
  models: Record<string, "off" | "read" | "write">;
}

export const DEFAULT_SUBAGENTS: SubagentSettings = {
  enabled: true,
  maxRunning: 3,
  budgetTokens: 400_000,
  autoMerge: true,
  onBudgetOut: "ask",
  permissions: "chat",
  models: {},
};

/** Kind of work a task is; rules can match on it. Mirrors `TaskKind` in orchestrator/routing.rs. */
export type TaskKind = "feature" | "bugfix" | "docs" | "test" | "refactor" | "chore";
export const TASK_KINDS: TaskKind[] = ["feature", "bugfix", "docs", "test", "refactor", "chore"];

/** What a rule looks at: every non-empty list must match, any entry inside a list is enough. */
export interface RuleMatch {
  kinds: TaskKind[];
  roles: string[];
  /** Case-insensitive substrings of the task title and description. */
  keywords: string[];
  /** Globs (`*`, `**`, `?`) against the paths a task touches. */
  paths: string[];
}

export interface RoutingRule {
  id: string;
  name: string;
  enabled: boolean;
  when: RuleMatch;
  /** Agent id or role that writes the task; null leaves the choice to the default. */
  agent: string | null;
  /** Agent id or role that reviews it, instead of the job's reviewer. */
  reviewer: string | null;
  /** Agent id or role named for QA of the task. */
  qa: string | null;
}

export interface RoutingConfig {
  rules: RoutingRule[];
  /** Agent id or role used when no rule matches; null is the first idle writer. */
  defaultAgent: string | null;
}

/** How a task got its agent. Mirrors `RouteInfo` in orchestrator/routing.rs. */
export type RouteSource = "explicit" | "rule" | "default";
export interface RouteInfo {
  source: RouteSource;
  ruleId?: string | null;
  ruleName?: string | null;
  /** One short sentence, for example "matched keyword 'login'". */
  reason: string;
  reviewer?: string | null;
  qa?: string | null;
}

/** What "Test routing" sends to `routing_preview`. */
export interface RoutingPreviewInput {
  title: string;
  description: string;
  kind?: TaskKind | null;
  role?: string | null;
  files?: string[];
  /** A live job: its agents are used and a busy target is reported as a warning. */
  jobId?: string | null;
  /** The roster of a new job, when no jobId is given. */
  workers?: RoutingWorker[];
}

export interface RoutingWorker {
  id: string;
  role: string;
  provider: string;
  model: string;
  roleKind?: "writer" | "reviewer" | "qa" | null;
}

export interface RoutingAgentRef {
  id: string;
  name: string;
  provider: string;
  model: string;
}

export interface RoutingPreview {
  agentId: string;
  agentName: string;
  provider: string;
  model: string;
  source: RouteSource;
  ruleId: string | null;
  ruleName: string | null;
  reason: string;
  reviewer: RoutingAgentRef | null;
  qa: RoutingAgentRef | null;
  warnings: string[];
}

/** Mirrors `NotificationSettings` in store/model.rs. All on by default. */
export interface NotificationSettings {
  /** A job or chat needs you (blocked, or waiting for an approval). */
  blocked: boolean;
  /** A job finished. */
  finished: boolean;
  /** A job failed. */
  failed: boolean;
  /** A pull request's checks are all green and it can be merged (T-091). */
  prReady: boolean;
}

export interface ProviderStatus {
  id: string;
  label: string;
  kind: ProviderKind;
  available: boolean;
  configured: boolean;
  maskedKey: string | null;
  detail: string | null;
  models: string[];
}

export type ToolId = "claude" | "codex" | "antigravity" | "grok" | "ollama" | "strata";
export type InstallRecipe = { kind: "command"; display: string } | { kind: "url"; url: string };
export interface ToolSetupStatus {
  id: ToolId;
  label: string;
  installed: boolean;
  path: string | null;
  source: "custom" | "detected" | null;
  version: string | null;
  install: InstallRecipe | null;
  installing: boolean;
  /** Null for a tool with no update source (Strata). */
  update: ToolUpdate | null;
}
export type ToolUpdateState = "unknown" | "checking" | "upToDate" | "available" | "waiting" | "updating" | "failed";
/** A tool's update state (T-132). Mirrors `ToolUpdate` in src-tauri/src/tools/updates.rs. */
export interface ToolUpdate {
  state: ToolUpdateState;
  installed: string | null;
  latest: string | null;
  /** What a waiting update waits for, or why a check or update failed. */
  message: string | null;
  checkedAt: number | null;
}
/** Payload of the `tool-update` event. */
export interface ToolUpdateEvent {
  id: ToolId;
  update: ToolUpdate;
}
export interface ToolInstallEvent {
  id: ToolId;
  line?: string;
  done?: boolean;
  ok?: boolean;
  error?: string | null;
}

export interface KeyStatus {
  provider: string;
  configured: boolean;
  masked: string | null;
}

export const getRulesOverview = (path: string) => invoke<RulesOverview>("get_rules_overview", { path });

/** Rule files the installed tools already keep in the home folder (full paths). */
export const suggestedRuleFiles = () => invoke<string[]>("suggested_rule_files");

/** Opens the file dialog for a rules file; null when cancelled. */
export async function pickRulesFile(): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const path = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Rules files", extensions: ["md", "mdc", "txt"] }],
  });
  return typeof path === "string" ? path : null;
}

export const getSettings = () => invoke<AppSettings>("get_settings");

export const saveSettings = (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings });

/** Where a sample task would go under the saved routing rules (the engine's own resolver). */
export const routingPreview = (input: RoutingPreviewInput) => invoke<RoutingPreview>("routing_preview", { input });

/** Opens the file dialog and copies the chosen file into the hub's backgrounds folder; null when cancelled. */
export async function pickThemeBackground(): Promise<ThemeBackground | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const path = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Pictures and videos", extensions: BACKGROUND_EXTENSIONS }],
  });
  if (typeof path !== "string") return null;
  return invoke<ThemeBackground>("import_theme_background", { path });
}

/** Deletes an imported background no saved theme uses; refused by the core otherwise. */
export const deleteThemeBackground = (file: string) => invoke<void>("delete_theme_background", { file });

/** The URL the webview loads a background from (asset protocol, scoped to the backgrounds folder). */
export async function themeBackgroundUrl(file: string): Promise<string> {
  return convertFileSrc(await invoke<string>("theme_background_path", { file }));
}

/** The font families installed on this PC, for Appearance > Text (T-089). */
export const listSystemFonts = () => invoke<string[]>("list_system_fonts");

export const providerStatuses = () => invoke<ProviderStatus[]>("provider_statuses");
/** Signs in to Grok in the browser; resolves when that finished, rejects with why it didn't. */
export const signInGrok = () => invoke<void>("grok_sign_in");
/** The FreeLLMAPI connected as Central API (T-205). */
export interface CentralApiView {
  connection: { router: "freellmapi"; address: string } | null;
  maskedKey: string | null;
  modelCount: number;
  /** Why it can't be used right now; null when it works or none is connected. */
  problem: string | null;
}
export const centralApiStatus = () => invoke<CentralApiView>("central_api_status");
/** Checks the router first: nothing is saved when it doesn't answer or refuses the key. */
export const connectCentralApi = (address: string, key: string | null) =>
  invoke<CentralApiView>("connect_central_api", { address, key });
export const disconnectCentralApi = () => invoke<CentralApiView>("disconnect_central_api");
export const toolSetupStatuses = () => invoke<ToolSetupStatus[]>("tool_setup_statuses");
export const toolSetPath = (id: ToolId, path: string) => invoke<ToolSetupStatus>("tool_set_path", { id, path });
export const toolClearPath = (id: ToolId) => invoke<ToolSetupStatus>("tool_clear_path", { id });
export const toolInstall = (id: ToolId) => invoke<void>("tool_install", { id });
export const toolInstallCancel = (id: ToolId) => invoke<void>("tool_install_cancel", { id });
/** Starts a check of every tool; results arrive as `tool-update` events (T-132). */
export const toolCheckUpdates = () => invoke<void>("tool_check_updates");
export const toolUpdateNow = (id: ToolId) => invoke<void>("tool_update_now", { id });

export const setProviderKey = (provider: string, key: string) =>
  invoke<KeyStatus>("set_provider_key", { provider, key });

export const deleteProviderKey = (provider: string) => invoke<KeyStatus>("delete_provider_key", { provider });

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong. Try again.";
}

/** Where new chat worktrees are made (Settings, General). */
export interface WorktreeFolder {
  path: string;
  defaultPath: string;
  isDefault: boolean;
  /** Worktrees still on disk, wherever they live. */
  inUse: number;
}

export const getWorktreeFolder = () => invoke<WorktreeFolder>("chat_worktree_folder");
/** Points new worktrees at `path`; null goes back to the default. Existing worktrees stay put. */
export const setWorktreeFolder = (path: string | null) => invoke<WorktreeFolder>("set_chat_worktree_folder", { path });
/** Opens the folder dialog; null when cancelled. */
export async function pickWorktreeFolder(): Promise<string | null> {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const path = await open({ multiple: false, directory: true });
  return typeof path === "string" ? path : null;
}
