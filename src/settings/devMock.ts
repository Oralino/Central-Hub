// In-memory mock for browser preview (npm run dev). Real settings live in settings.json
// and API keys live in Windows Credential Manager via Rust.
import type { AppSettings, KeyStatus, ProviderStatus } from "./api";

let mockSettings: AppSettings = {
  theme: "system",
  costLimitUsd: null,
  tokenLimit: null,
  workerPermissions: "acceptEdits",
  workerMaxMinutes: null,
  ollamaContextTokens: null,
};

let mockProviders: ProviderStatus[] = [
  {
    id: "claude",
    label: "Claude Code",
    kind: "cli",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "~\\.local\\bin\\claude.exe",
    models: ["claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5"],
  },
  {
    id: "antigravity",
    label: "Antigravity",
    kind: "cli",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "~\\.gemini\\bin\\agy.exe",
    models: ["gemini-2.5-pro", "claude-sonnet-4-6"],
  },
  {
    id: "anthropic",
    label: "Anthropic API",
    kind: "api",
    available: true,
    configured: true,
    maskedKey: "•••••7k2m",
    detail: null,
    models: ["claude-opus-4-6", "claude-sonnet-4-6", "claude-haiku-4-5"],
  },
  {
    id: "openai",
    label: "OpenAI API",
    kind: "api",
    available: false,
    configured: false,
    maskedKey: null,
    detail: null,
    models: ["gpt-5", "o4-mini"],
  },
  {
    id: "ollama",
    label: "Ollama",
    kind: "local",
    available: true,
    configured: true,
    maskedKey: null,
    detail: "http://127.0.0.1:11434",
    models: ["qwen3-27b-64k", "llama4-8b"],
  },
  {
    id: "strata",
    label: "Strata",
    kind: "local",
    available: false,
    configured: false,
    maskedKey: null,
    detail: "http://127.0.0.1:8080",
    models: [],
  },
  {
    id: "freellm",
    label: "FreeLLMAPI",
    kind: "local",
    available: true,
    configured: false,
    maskedKey: null,
    detail: "http://127.0.0.1:31415",
    models: ["auto-free", "deepseek-r1", "gemini-flash-free"],
  },
  {
    id: "codex",
    label: "Codex CLI",
    kind: "cli",
    available: false,
    configured: false,
    maskedKey: null,
    detail: null,
    models: [],
  },
];

function maskSecret(raw: string): string {
  const trimmed = raw.trim();
  const tail = trimmed.slice(-4).replace(/[^a-zA-Z0-9_-]/g, "*");
  return `•••••${tail}`;
}

export async function getSettings(): Promise<AppSettings> {
  return { ...mockSettings };
}

export async function saveSettings(settings: AppSettings): Promise<AppSettings> {
  mockSettings = {
    theme: settings.theme,
    costLimitUsd: settings.costLimitUsd,
    tokenLimit: settings.tokenLimit,
    workerPermissions: settings.workerPermissions,
    workerMaxMinutes: settings.workerMaxMinutes,
    ollamaContextTokens: settings.ollamaContextTokens,
  };
  return { ...mockSettings };
}

export async function providerStatuses(): Promise<ProviderStatus[]> {
  return mockProviders.map((p) => ({ ...p, models: [...p.models] }));
}

export async function setProviderKey(provider: string, key: string): Promise<KeyStatus> {
  const trimmed = key.trim();
  if (trimmed.length < 4) {
    throw new Error("Enter a valid key or token.");
  }
  const masked = maskSecret(trimmed);
  mockProviders = mockProviders.map((p) =>
    p.id === provider
      ? {
          ...p,
          configured: true,
          available: p.kind === "api" ? true : p.available,
          maskedKey: masked,
        }
      : p,
  );
  return { provider, configured: true, masked };
}

export async function deleteProviderKey(provider: string): Promise<KeyStatus> {
  mockProviders = mockProviders.map((p) =>
    p.id === provider
      ? {
          ...p,
          configured: false,
          available: p.kind === "api" ? false : p.available,
          maskedKey: null,
        }
      : p,
  );
  return { provider, configured: false, masked: null };
}
