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
  | "grok"
  | "grokApi"
  | "freeLlmApi";

export type HarnessKind = "native" | "claudeCode" | "hubToolLoop" | "agyCli";

export type Effort = "low" | "medium" | "high" | "xhigh" | "max";

/** What a member does in a build job (T-092) or a chat (T-144). The free-text `role` is its name. */
export type RoleKind = "writer" | "reviewer" | "qa";

export const ROLE_KIND_LABELS: Record<RoleKind, string> = {
  writer: "Writer",
  reviewer: "Reviewer",
  qa: "QA",
};

/** The kind the core assumes for a roster saved before role kinds existed (mirrors `RoleKind::resolve`). */
export function guessRoleKind(role: string): RoleKind {
  const r = role.toLowerCase();
  // Whole words, as the core reads them: "Preview builder" is a writer.
  const words = r.split(/[^a-z0-9]+/);
  return words.some((w) => w.startsWith("review")) ? "reviewer" : words.includes("qa") ? "qa" : "writer";
}

export interface AgentSpec {
  id: string;
  role: string;
  /** Writer, reviewer or QA; absent in rosters saved before T-092. */
  roleKind?: RoleKind | null;
  provider: ProviderKind;
  model: string;
  effort: Effort | null;
  harness: HarnessKind;
  count: number;
  /** Whether chats may hand it work (T-144); absent takes the default, see `inChats` in team.ts. */
  useInChats?: boolean | null;
}

/** Whether one member can work now, from `check_team`. Mirrors `MemberStatus` in src-tauri/src/subagents. */
export interface MemberStatus {
  agentId: string;
  /** "notFound": its tool doesn't list the model; "unavailable": the tool can't be used here. */
  state: "ready" | "notFound" | "unavailable";
  reason: string | null;
  inChats: boolean;
  paid: boolean;
  /** Its plan's tightest window, 0 to 100; null for local and billed models. */
  quotaLeft: number | null;
  exhausted: boolean;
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
  billed: boolean;
  defaultHarness: HarnessKind;
  harnesses: HarnessKind[];
  /** Offered when the provider's own list can't be read. */
  fallbackModels: string[];
  note?: string;
}

export const PROVIDER_META: Record<ProviderKind, ProviderMeta> = {
  claudeCode: {
    kind: "claudeCode",
    label: "Claude Code",
    billed: false,
    defaultHarness: "native",
    harnesses: ["native", "claudeCode"],
    fallbackModels: ["opus", "sonnet", "haiku"],
  },
  antigravity: {
    kind: "antigravity",
    label: "Antigravity",
    billed: false,
    defaultHarness: "agyCli",
    harnesses: ["agyCli", "native"],
    fallbackModels: [
      "gemini-4-neon",
      "gemini-4-carbon",
      "gemini-4-hydrogen",
      "claude-opus-5-5",
      "claude-sonnet-5-5",
      "gemini-pro-orchestrator-neon",
      "gemini-pro-orchestrator",
      "gemini-pro-orchestrator-argon",
    ],
  },
  freeLlmApi: {
    kind: "freeLlmApi",
    label: "Central API",
    billed: false,
    defaultHarness: "claudeCode",
    harnesses: ["claudeCode", "hubToolLoop"],
    fallbackModels: ["auto"],
    note: "FreeLLMAPI picks the model. Free models may keep what you send, so leave private code out.",
  },
  ollama: {
    kind: "ollama",
    label: "Ollama",
    billed: false,
    defaultHarness: "claudeCode",
    harnesses: ["claudeCode", "hubToolLoop"],
    fallbackModels: ["qwen38-27b-64k", "llama4-8b-32k", "deepseek-r2-14b"],
  },
  strata: {
    kind: "strata",
    label: "Strata",
    billed: false,
    defaultHarness: "claudeCode",
    harnesses: ["claudeCode", "hubToolLoop"],
    fallbackModels: ["strata"],
  },
  anthropicApi: {
    kind: "anthropicApi",
    label: "Anthropic API",
    billed: true,
    defaultHarness: "hubToolLoop",
    harnesses: ["hubToolLoop", "claudeCode", "native"],
    fallbackModels: ["claude-opus-5-6", "claude-sonnet-5-6", "claude-haiku-5-5"],
  },
  openAi: {
    kind: "openAi",
    label: "OpenAI API",
    billed: true,
    defaultHarness: "hubToolLoop",
    harnesses: ["hubToolLoop", "claudeCode", "native"],
    fallbackModels: ["gpt-5.2", "gpt-5.2-mini", "o4-mini"],
  },
  codex: {
    kind: "codex",
    label: "Codex",
    billed: false,
    defaultHarness: "native",
    harnesses: ["native"],
    fallbackModels: ["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"],
  },
  grok: {
    kind: "grok",
    label: "Grok",
    billed: false,
    defaultHarness: "native",
    harnesses: ["native"],
    fallbackModels: ["grok-4.7", "grok-4.6"],
  },
  grokApi: {
    kind: "grokApi",
    label: "Grok API",
    billed: true,
    defaultHarness: "hubToolLoop",
    harnesses: ["hubToolLoop"],
    fallbackModels: ["grok-4.7", "grok-4.6", "grok-4.3"],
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
  claudeCode: "Harness A: runs Claude Code CLI pointed at the provider's endpoint via worker env vars.",
  hubToolLoop: "Harness B: Central's built-in read/write/run loop scoped strictly to the worktree.",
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
  grok: "grok",
  xai: "grokApi",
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

/** Which of a team's workers can work now; the team may still be unsaved. */
export function checkTeam(team: RosterPreset): Promise<MemberStatus[]> {
  return invoke("check_team", { team });
}

export function providerStatuses(): Promise<ProviderStatus[]> {
  return invoke("provider_statuses");
}
