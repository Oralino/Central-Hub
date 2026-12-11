// Contract between the Settings tab and the Rust `store` and `providers` modules (T-016).
// Raw API keys are sent only to `set_provider_key` (Windows Credential Manager) and
// are never returned by Rust; only masked suffixes cross back to the UI.
import { invoke } from "@tauri-apps/api/core";

export type ThemePreference = "system" | "light" | "dark" | "warm" | "charcoal";
export type ProviderKind = "cli" | "api" | "local";
/** What build-job workers may do without asking; `fullAccess` is opt-in. */
export type WorkerPermissions = "acceptEdits" | "fullAccess";

export interface AppSettings {
  theme: ThemePreference;
  costLimitUsd: number | null;
  tokenLimit: number | null;
  workerPermissions: WorkerPermissions;
  /** Longest one worker may run, in minutes; null = no limit. */
  workerMaxMinutes: number | null;
  /** Context window (tokens) for hub workers on Ollama; null = Ollama's own default. */
  ollamaContextTokens: number | null;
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

export const providerStatuses = () => invoke<ProviderStatus[]>("provider_statuses");

export const setProviderKey = (provider: string, key: string) =>
  invoke<KeyStatus>("set_provider_key", { provider, key });

export const deleteProviderKey = (provider: string) => invoke<KeyStatus>("delete_provider_key", { provider });

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : "Something went wrong. Try again.";
}
