// In-memory mock for browser preview (npm run dev). Real settings live in settings.json
// and API keys live in Windows Credential Manager via Rust.
import {
  BACKGROUND_EXTENSIONS,
  DEFAULT_TEXT,
  type AppSettings,
  type KeyStatus,
  type ProviderStatus,
  type ThemeBackground,
  type WorktreeFolder,
} from "./api";

let mockSettings: AppSettings = {
  theme: "dark",
  costLimitUsd: null,
  tokenLimit: null,
  workerPermissions: "acceptEdits",
  workerMaxMinutes: null,
  ollamaContextTokens: null,
  strataIdleMinutes: 15,
  customThemes: [],
  activeCustomTheme: null,
  switchCarry: "handoff",
  handoffWriter: "local",
  handoffLocalModel: null,
  quotaWarnPct: 5,
  closeToTray: true,
  autoCheckUpdates: true,
  approvalTimeoutMinutes: 10,
  text: { ...DEFAULT_TEXT },
  promptSuggestions: true,
  suggestionWriter: "haiku",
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
    strataIdleMinutes: settings.strataIdleMinutes,
    customThemes: settings.customThemes.map((t) => ({ ...t, areas: { ...t.areas } })),
    activeCustomTheme: settings.activeCustomTheme,
    switchCarry: settings.switchCarry,
    handoffWriter: settings.handoffWriter,
    handoffLocalModel: settings.handoffLocalModel,
    quotaWarnPct: settings.quotaWarnPct,
    closeToTray: settings.closeToTray,
    autoCheckUpdates: settings.autoCheckUpdates,
    approvalTimeoutMinutes: settings.approvalTimeoutMinutes,
    text: { ...settings.text },
    promptSuggestions: settings.promptSuggestions,
    suggestionWriter: settings.suggestionWriter,
  };
  return { ...mockSettings };
}

export async function listSystemFonts(): Promise<string[]> {
  return [
    "Arial",
    "Bahnschrift",
    "Calibri",
    "Cambria",
    "Cascadia Code",
    "Cascadia Mono",
    "Comic Sans MS",
    "Consolas",
    "Courier New",
    "Georgia",
    "Lucida Console",
    "Segoe UI",
    "Segoe UI Variable",
    "Tahoma",
    "Times New Roman",
    "Verdana",
  ];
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

// Theme backgrounds (T-030): a file picked in the browser becomes an object URL under a fake
// name; any other name shows a sample gradient, so the editor works without the Tauri core.
const mockBackgrounds = new Map<string, string>();
const SAMPLE_GRADIENT =
  "data:image/svg+xml," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" width="640" height="400"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#1e3a8a"/><stop offset="1" stop-color="#9d174d"/></linearGradient></defs><rect width="640" height="400" fill="url(#g)"/></svg>',
  );

export async function pickThemeBackground(): Promise<ThemeBackground | null> {
  const input = document.createElement("input");
  input.type = "file";
  input.accept = BACKGROUND_EXTENSIONS.map((e) => `.${e}`).join(",");
  const file = await new Promise<File | null>((resolve) => {
    input.addEventListener("change", () => resolve(input.files?.[0] ?? null));
    input.addEventListener("cancel", () => resolve(null));
    input.click();
  });
  if (!file) return null;
  const ext = file.name.split(".").pop()?.toLowerCase() ?? "";
  if (!BACKGROUND_EXTENSIONS.includes(ext)) throw new Error("Choose a PNG, JPG, WebP, GIF, MP4 or WebM file.");
  const name = `${Math.random().toString(16).slice(2, 18).padEnd(16, "0")}.${ext}`;
  mockBackgrounds.set(name, URL.createObjectURL(file));
  return { file: name, kind: ext === "mp4" || ext === "webm" ? "video" : "image" };
}

export async function deleteThemeBackground(file: string): Promise<void> {
  if (mockSettings.customThemes.some((t) => t.background?.file === file)) {
    throw new Error("A saved theme still uses that background.");
  }
  const url = mockBackgrounds.get(file);
  if (url) URL.revokeObjectURL(url);
  mockBackgrounds.delete(file);
}

export async function themeBackgroundUrl(file: string): Promise<string> {
  return mockBackgrounds.get(file) ?? SAMPLE_GRADIENT;
}

const MOCK_DEFAULT_WORKTREE_FOLDER = "C:\\Users\\you\\AppData\\Roaming\\com.oralino.centralhub\\worktrees\\chats";
let mockWorktreeFolder: string | null = null;
const mockFolderState = (): WorktreeFolder => ({
  path: mockWorktreeFolder ?? MOCK_DEFAULT_WORKTREE_FOLDER,
  defaultPath: MOCK_DEFAULT_WORKTREE_FOLDER,
  isDefault: mockWorktreeFolder === null,
  inUse: 3,
});
export const getWorktreeFolder = async (): Promise<WorktreeFolder> => mockFolderState();
export const setWorktreeFolder = async (path: string | null): Promise<WorktreeFolder> => {
  mockWorktreeFolder = path && path.trim() ? path.trim() : null;
  return mockFolderState();
};
export const pickWorktreeFolder = async (): Promise<string | null> => "D:\\Projects\\_worktrees";
