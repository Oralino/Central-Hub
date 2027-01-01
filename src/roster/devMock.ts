// In-memory mock for `npm run dev` in a plain browser without Tauri.
import type { MemberStatus, ProviderStatus, RosterPreset } from "./api";

let presets: RosterPreset[] = [
  {
    id: "default",
    name: "Default Team",
    builtIn: true,
    agents: [
      {
        id: "orchestrator",
        role: "Assistant",
        provider: "claudeCode",
        model: "opus",
        effort: "medium",
        harness: "native",
        count: 1,
      },
      {
        id: "backend-builder",
        role: "Backend builder",
        provider: "claudeCode",
        model: "sonnet",
        effort: "medium",
        harness: "native",
        count: 2,
      },
      {
        id: "ui-builder",
        role: "UI builder",
        provider: "antigravity",
        model: "gemini-4-neon",
        effort: "high",
        harness: "agyCli",
        count: 1,
      },
      {
        id: "gateway-researcher",
        role: "Research drafter",
        provider: "freeLlmApi",
        model: "auto",
        effort: "medium",
        harness: "claudeCode",
        count: 1,
      },
      {
        id: "code-reviewer",
        role: "Code reviewer",
        roleKind: "reviewer",
        provider: "anthropicApi",
        model: "claude-opus-5-5",
        effort: "high",
        harness: "hubToolLoop",
        count: 1,
      },
      {
        id: "quick-fixer",
        role: "Quick fixer",
        provider: "ollama",
        model: "qwen38-27b-64k",
        effort: "low",
        harness: "claudeCode",
        count: 1,
      },
      {
        id: "local-test-runner",
        role: "Local test runner",
        provider: "strata",
        model: "strata",
        effort: null,
        harness: "hubToolLoop",
        count: 1,
      },
      {
        id: "codex-worker",
        role: "Codex worker",
        provider: "codex",
        model: "gpt-6.3-astra",
        effort: "medium",
        harness: "native",
        count: 1,
      },
    ],
  },
  {
    id: "deep-audit",
    name: "Deep review squad",
    builtIn: false,
    agents: [
      {
        id: "orchestrator",
        role: "Assistant",
        provider: "claudeCode",
        model: "opus",
        effort: "medium",
        harness: "native",
        count: 1,
      },
      {
        id: "core-implementer",
        role: "Core implementer",
        provider: "claudeCode",
        model: "opus",
        effort: "high",
        harness: "native",
        count: 2,
      },
      {
        id: "qa-checker",
        role: "QA checker",
        roleKind: "qa",
        provider: "antigravity",
        model: "gemini-4-carbon",
        effort: "high",
        harness: "agyCli",
        count: 1,
      },
    ],
  },
];

const mockStatuses: ProviderStatus[] = [
  {
    id: "claude_code",
    label: "Claude Code",
    kind: "cli",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "Plan login",
    models: ["opus", "sonnet", "haiku"],
  },
  {
    id: "antigravity",
    label: "Antigravity",
    kind: "cli",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "agy CLI",
    models: ["gemini-4-neon", "gemini-4-carbon", "gemini-4-hydrogen"],
  },
  {
    id: "freellm",
    label: "Central API",
    kind: "local",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "http://127.0.0.1:31415",
    models: ["auto", "gemini-2.5-pro", "deepseek-r1"],
  },
  {
    id: "ollama",
    label: "Ollama",
    kind: "local",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "http://127.0.0.1:11434",
    models: ["qwen38-27b-64k", "llama4-8b-32k", "deepseek-r2-14b"],
  },
  {
    id: "strata",
    label: "Strata",
    kind: "local",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "http://127.0.0.1:8080",
    models: ["strata"],
  },
  {
    id: "anthropic",
    label: "Anthropic API",
    kind: "api",
    available: true,
    configured: true,
    maskedKey: "••••4821",
    detail: null,
    models: ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"],
  },
  {
    id: "openai",
    label: "OpenAI API",
    kind: "api",
    available: true,
    configured: false,
    maskedKey: null,
    detail: "No API key saved",
    models: ["gpt-5.2", "gpt-5.2-mini", "o4-mini"],
  },
  {
    id: "codex",
    label: "Codex",
    kind: "cli",
    available: false,
    configured: false,
    maskedKey: null,
    detail: "Not installed",
    models: ["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-luna"],
  },
  {
    id: "grok",
    label: "Grok",
    kind: "cli",
    available: true,
    configured: true,
    maskedKey: null,
    detail: null,
    models: ["grok-4.7", "grok-4.6"],
  },
  {
    id: "xai",
    label: "Grok API",
    kind: "api",
    available: false,
    configured: false,
    maskedKey: null,
    detail: "No API key saved",
    models: ["grok-4.7", "grok-4.6", "grok-4.3"],
  },
];

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

export async function listRosters(): Promise<RosterPreset[]> {
  return clone(presets);
}

export async function saveRoster(preset: RosterPreset): Promise<RosterPreset> {
  if (preset.builtIn || presets.some((p) => p.id === preset.id && p.builtIn)) {
    throw new Error("Built-in presets can't be modified. Save a copy with a new id instead.");
  }
  const clean = clone({ ...preset, builtIn: false });
  const idx = presets.findIndex((p) => p.id === clean.id);
  if (idx >= 0) {
    presets[idx] = clean;
  } else {
    presets.push(clean);
  }
  return clone(clean);
}

export async function deleteRoster(id: string): Promise<void> {
  const existing = presets.find((p) => p.id === id);
  if (!existing) throw new Error(`Roster preset '${id}' was not found.`);
  if (existing.builtIn) throw new Error("Built-in presets can't be deleted.");
  presets = presets.filter((p) => p.id !== id);
}

export async function providerStatuses(): Promise<ProviderStatus[]> {
  return clone(mockStatuses);
}

/** The sample team shows each state: Codex isn't there, "strata" isn't a model, plans have quota. */
export async function checkTeam(team: RosterPreset): Promise<MemberStatus[]> {
  await new Promise((r) => setTimeout(r, 250));
  const quota: Record<string, number> = { claudeCode: 87, antigravity: 49 };
  return team.agents
    .filter((a) => a.id !== "orchestrator")
    .map((a) => {
      const state = a.provider === "codex" ? "unavailable" : a.model === "strata" ? "notFound" : "ready";
      return {
        agentId: a.id,
        state,
        reason:
          state === "ready"
            ? null
            : state === "notFound"
              ? `Strata doesn't list "${a.model}".`
              : "Codex isn't set up, or its model list couldn't be read.",
        inChats: true,
        paid: a.provider === "anthropicApi" || a.provider === "openAi" || a.provider === "grokApi",
        quotaLeft: quota[a.provider] ?? null,
        exhausted: false,
      };
    });
}
