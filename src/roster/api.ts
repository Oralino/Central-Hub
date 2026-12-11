// Contract between the Roster UI and the Rust `store` + `providers` modules (T-012).
// Mirrors `src-tauri/src/store/model.rs` and `src-tauri/src/providers/mod.rs`.
import { invoke } from "@tauri-apps/api/core";

export type ProviderKind =
  | "claudeCode"
  | "anthropicApi"
  | "openAi"
  | "codex"
  | "ollama"
  | "strata"
  | "antigravity"
  | "freeLlmApi";

export type HarnessKind = "native" | "claudeCode" | "hubToolLoop" | "agyCli";

export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

export interface AgentSpec {
  id: string;
  role: string;
  provider: ProviderKind;
  model: string;
  effort: Effort | null;
  harness: HarnessKind;
  count: number;
}

export interface RosterPreset {
  id: string;
  name: string;
  agents: AgentSpec[];
  builtIn: boolean;
}

export interface ProviderStatus {
  id: string;
  label: string;
  kind: "cli" | "api" | "local";
  available: boolean;
  configured: boolean;
  maskedKey: string | null;
  detail: string | null;
  models: string[];
}

export interface ProviderMeta {
  kind: ProviderKind;
  label: string;
  chipClass: string;
  billed: boolean;
  defaultHarness: HarnessKind;
  harnesses: HarnessKind[];
  fallbackModels: string[];
  note?: string;
}

export const PROVIDER_META: Record<ProviderKind, ProviderMeta> = {
  claudeCode: {
    kind: "claudeCode",
    label: "Claude Code",
    chipClass: "text-provider-claude bg-provider-claude/15",
    billed: false,
    defaultHarness: "native",
    harnesses: ["native", "claudeCode"],
    fallbackModels: ["opus", "sonnet", "haiku"],
  },
  antigravity: {
    kind: "antigravity",
    label: "Antigravity",
    chipClass: "text-provider-antigravity bg-provider-antigravity/15",
    billed: false,
    defaultHarness: "agyCli",
    harnesses: ["agyCli", "native"],
    fallbackModels: [
      "gemini-4-neon",
      "gemini-4-carbon",
      "gemini-4-hydrogen",
      "claude-opus-5-5",
      "claude-sonnet-5-5",
    ],
  },
  freeLlmApi: {
    kind: "freeLlmApi",
    label: "FreeLLMAPI",
    chipClass: "text-provider-freellm bg-provider-freellm/15",
    billed: false,
    defaultHarness: "claudeCode",
    harnesses: ["claudeCode", "hubToolLoop"],
    fallbackModels: ["auto", "gemini-2.5-pro", "deepseek-r1"],
    note: "Routes non-private prompts to http://127.0.0.1:31415. Avoid sending private code or secrets.",
  },
  ollama: {
    kind: "ollama",
    label: "Ollama",
    chipClass: "text-provider-ollama bg-provider-ollama/15",
    billed: false,
    defaultHarness: "claudeCode",
    harnesses: ["claudeCode", "hubToolLoop"],
    fallbackModels: ["qwen38-27b-64k", "llama4-8b-32k", "deepseek-r2-14b"],
  },
  strata: {
    kind: "strata",
    label: "Strata",
    chipClass: "text-provider-strata bg-provider-strata/15",
    billed: false,
    defaultHarness: "claudeCode",
    harnesses: ["claudeCode", "hubToolLoop"],
    fallbackModels: ["strata"],
  },
  anthropicApi: {
    kind: "anthropicApi",
    label: "Anthropic API",
    chipClass: "text-provider-claude bg-provider-claude/15",
    billed: true,
    defaultHarness: "hubToolLoop",
    harnesses: ["hubToolLoop", "claudeCode", "native"],
    fallbackModels: ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
  },
  openAi: {
    kind: "openAi",
    label: "OpenAI API",
    chipClass: "text-provider-codex bg-provider-codex/15",
    billed: true,
    defaultHarness: "hubToolLoop",
    harnesses: ["hubToolLoop", "claudeCode", "native"],
    fallbackModels: ["gpt-5.2", "gpt-5.2-mini", "o4-mini"],
  },
  codex: {
    kind: "codex",
    label: "Codex",
    chipClass: "text-provider-codex bg-provider-codex/15",
    billed: false,
    defaultHarness: "native",
    harnesses: ["native"],
    fallbackModels: ["codex-5", "codex-5-mini"],
  },
};

export const HARNESS_LABELS: Record<HarnessKind, string> = {
  native: "Native",
  claudeCode: "Claude Code",
  hubToolLoop: "Hub tool loop",
  agyCli: "agy CLI",
};

export const HARNESS_HINTS: Record<HarnessKind, string> = {
  native: "Uses the provider CLI's own tool loop directly inside the worker's git worktree.",
  claudeCode:
    "Harness A: runs Claude Code CLI pointed at the provider's endpoint via worker env vars.",
  hubToolLoop:
    "Harness B: Central Hub's built-in read/write/run loop scoped strictly to the worktree.",
  agyCli: "Runs Antigravity headless via agy.exe inside the worker's git worktree.",
};

export const EFFORT_LABELS: Record<Effort, string> = {
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "Extra high",
  max: "Max",
};

const STATUS_ID_TO_PROVIDER: Record<string, ProviderKind> = {
  claude_code: "claudeCode",
  claudecode: "claudeCode",
  anthropic: "anthropicApi",
  anthropic_api: "anthropicApi",
  anthropicapi: "anthropicApi",
  openai: "openAi",
  open_ai: "openAi",
  codex: "codex",
  ollama: "ollama",
  strata: "strata",
  antigravity: "antigravity",
  freellm: "freeLlmApi",
  freellmapi: "freeLlmApi",
  free_llm_api: "freeLlmApi",
};

export function mapStatusToProvider(statusId: string): ProviderKind | null {
  return STATUS_ID_TO_PROVIDER[statusId.toLowerCase()] ?? null;
}

export function isOrchestratorAgent(agent: AgentSpec): boolean {
  const id = agent.id.toLowerCase();
  const role = agent.role.trim().toLowerCase();
  return id === "assistant" || id === "orchestrator" || role === "assistant" || role === "orchestrator";
}

export function slugifyId(raw: string, fallbackPrefix: string): string {
  const cleaned = raw
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, "-")
    .replace(/^[^a-z0-9]+/, "")
    .replace(/-+$/, "")
    .slice(0, 56);
  if (cleaned.length > 0) return cleaned;
  return `${fallbackPrefix}-${Date.now().toString(36)}`;
}

export function listRosters(): Promise<RosterPreset[]> {
  return invoke("list_rosters");
}

export function saveRoster(preset: RosterPreset): Promise<RosterPreset> {
  return invoke("save_roster", { preset });
}

export function deleteRoster(id: string): Promise<void> {
  return invoke("delete_roster", { id });
}

export function providerStatuses(): Promise<ProviderStatus[]> {
  return invoke("provider_statuses");
}
