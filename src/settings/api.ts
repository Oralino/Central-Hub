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
/** Which model guesses the next message (T-101). */
export type SuggestionWriter = "haiku" | "local";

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
  /** Minutes before an unanswered "Ask every time" request is denied (2, 10 or 30); null = never (T-065). */
  approvalTimeoutMinutes: number | null;
  /** Text size, fonts, line spacing and chat width (T-089). */
  text: TextSettings;
  /** Suggest a next message after a reply, Tab to accept (T-101). */
  promptSuggestions: boolean;
  /** Which model makes that guess (T-101). */
  suggestionWriter: SuggestionWriter;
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

export interface KeyStatus {
  provider: string;
  configured: boolean;
  masked: string | null;
}

export const getSettings = () => invoke<AppSettings>("get_settings");

export const saveSettings = (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings });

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
