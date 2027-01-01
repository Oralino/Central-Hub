// In-memory mock for browser preview (npm run dev). Real settings live in settings.json
// and API keys live in Windows Credential Manager via Rust.
import {
  BACKGROUND_EXTENSIONS,
  DEFAULT_RULES,
  DEFAULT_SUBAGENTS,
  DEFAULT_TEXT,
  type AppSettings,
  type CentralApiView,
  type KeyStatus,
  type ProviderStatus,
  type RoutingAgentRef,
  type RoutingConfig,
  type RoutingPreview,
  type RoutingPreviewInput,
  type RoutingRule,
  type RoutingWorker,
  type RulesOverview,
  type ThemeBackground,
  type ToolId,
  type ToolInstallEvent,
  type ToolSetupStatus,
  type WorktreeFolder,
  ToolUpdate,
  ToolUpdateEvent,
} from "./api";

const mockUpdate = (u: Partial<ToolUpdate>, installed: string | null = null): ToolUpdate => ({
  state: "unknown",
  installed,
  latest: null,
  message: null,
  checkedAt: null,
  ...u,
});

let mockTools: ToolSetupStatus[] = [
  {
    id: "claude",
    label: "Claude Code",
    installed: true,
    path: "C:\\Users\\you\\.local\\bin\\claude.exe",
    source: "detected",
    version: "2.1.3",
    install: {
      kind: "command",
      display: 'powershell.exe -NoProfile -ExecutionPolicy Bypass -Command "irm https://claude.ai/install.ps1 | iex"',
    },
    installing: false,
    update: mockUpdate({ state: "upToDate", latest: "2.1.3", checkedAt: Date.now() - 300_000 }, "2.1.3"),
  },
  {
    id: "codex",
    label: "Codex CLI",
    installed: false,
    path: null,
    source: null,
    version: null,
    install: { kind: "command", display: "npm install -g @openai/codex" },
    installing: false,
    update: mockUpdate({}),
  },
  {
    id: "antigravity",
    label: "Antigravity",
    installed: false,
    path: null,
    source: null,
    version: null,
    install: { kind: "url", url: "https://antigravity.google/download" },
    installing: false,
    update: mockUpdate({}),
  },
  {
    id: "grok",
    label: "Grok",
    installed: true,
    path: "C:\\Users\\you\\.grok\\bin\\grok.exe",
    source: "detected",
    version: "1.0.0",
    install: {
      kind: "command",
      display: 'powershell.exe -NoProfile -Command "irm https://x.ai/cli/install.ps1 | iex"',
    },
    installing: false,
    update: mockUpdate({}, "1.0.0"),
  },
  {
    id: "ollama",
    label: "Ollama",
    installed: true,
    path: "C:\\Program Files\\Ollama\\ollama.exe",
    source: "detected",
    version: "0.5.7",
    install: { kind: "url", url: "https://ollama.com/download" },
    installing: false,
    update: mockUpdate({ state: "available", latest: "0.6.0" }, "0.5.7"),
  },
  {
    id: "strata",
    label: "Strata",
    installed: false,
    path: null,
    source: null,
    version: null,
    install: null,
    installing: false,
    update: null,
  },
];
const mockInstallTimers = new Map<ToolId, number[]>();
// What auto-detect finds per tool, so clearing a custom path falls back to it like the real command does.
type MockDetected = Pick<ToolSetupStatus, "installed" | "path" | "source" | "version">;
const mockDetected = new Map<ToolId, MockDetected>(
  mockTools.map(({ id, installed, path, source, version }) => [id, { installed, path, source, version }]),
);

function emitToolInstall(event: ToolInstallEvent) {
  window.dispatchEvent(new CustomEvent<ToolInstallEvent>("tool-install", { detail: event }));
}

// Sample rules for the browser preview; the ids are those of the mock "Default Team" roster.
const sampleRules: RoutingRule[] = [
  {
    id: "auth",
    name: "Auth and login",
    enabled: true,
    when: { kinds: [], roles: [], keywords: ["login", "oauth", "token"], paths: ["src/auth/**"] },
    agent: "backend-builder-1",
    reviewer: "code-reviewer",
    qa: null,
  },
  {
    id: "ui",
    name: "UI and styling",
    enabled: true,
    when: { kinds: ["feature", "bugfix"], roles: [], keywords: [], paths: ["src/**/*.tsx", "*.css"] },
    agent: "ui-builder",
    reviewer: null,
    qa: null,
  },
  {
    id: "docs",
    name: "Docs and README",
    enabled: true,
    when: { kinds: ["docs"], roles: [], keywords: [], paths: ["docs/**", "*.md"] },
    agent: "gateway-researcher",
    reviewer: "code-reviewer",
    qa: null,
  },
  {
    id: "refactor",
    name: "Refactors go to Codex",
    enabled: false,
    when: { kinds: ["refactor"], roles: [], keywords: [], paths: [] },
    agent: "codex-worker",
    reviewer: null,
    qa: null,
  },
];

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
  autoUpdateTools: true,
  approvalTimeoutMinutes: 10,
  text: { ...DEFAULT_TEXT },
  promptSuggestions: true,
  suggestExtensions: true,
  communityInChats: false,
  notifications: { blocked: true, finished: true, failed: true, prReady: true },
  githubAccounts: {},
  routing: { rules: sampleRules, defaultAgent: null },
  defaultRosterId: null,
  subagents: { ...DEFAULT_SUBAGENTS, models: { "agy:gemini-4-hydrogen": "write", "codex:gpt-6-luna": "read" } },
  rules: { ...DEFAULT_RULES },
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
    label: "Central API",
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
  // `?grok=missing` or `?grok=ready` shows the other states of the Grok row; Sign in also makes it ready.
  {
    id: "grok",
    label: "Grok",
    kind: "cli",
    available: mockGrokState() !== "missing",
    configured: mockGrokState() === "ready",
    maskedKey: null,
    detail: null,
    models: mockGrokState() === "ready" ? ["grok-4.7", "grok-4.6"] : [],
  },
  {
    id: "xai",
    label: "Grok API",
    kind: "api",
    available: false,
    configured: false,
    maskedKey: null,
    detail: null,
    models: [],
  },
];

function mockGrokState(): string {
  return typeof window === "undefined" ? "" : (new URLSearchParams(window.location.search).get("grok") ?? "");
}

export async function signInGrok(): Promise<void> {
  await new Promise((r) => setTimeout(r, 1200));
  mockProviders = mockProviders.map((p) =>
    p.id === "grok" ? { ...p, configured: true, models: ["grok-4.7", "grok-4.6"] } : p,
  );
}

function maskSecret(raw: string): string {
  const trimmed = raw.trim();
  const tail = trimmed.slice(-4).replace(/[^a-zA-Z0-9_-]/g, "*");
  return `•••••${tail}`;
}

export async function getSettings(): Promise<AppSettings> {
  return {
    ...mockSettings,
    notifications: { ...mockSettings.notifications },
    githubAccounts: { ...mockSettings.githubAccounts },
    routing: cloneRouting(mockSettings.routing),
  };
}

function cloneRouting(routing: RoutingConfig): RoutingConfig {
  return {
    defaultAgent: routing.defaultAgent,
    rules: routing.rules.map((r) => ({
      ...r,
      when: {
        kinds: [...r.when.kinds],
        roles: [...r.when.roles],
        keywords: [...r.when.keywords],
        paths: [...r.when.paths],
      },
    })),
  };
}

/** The linked rules file for the browser preview (T-133). */
export const getRulesOverview = (path: string): Promise<RulesOverview> =>
  Promise.resolve({
    label: path,
    state: "sent",
    tokens: 2400,
    sections: [
      { title: "Style", tokens: 600, mainOnly: false },
      { title: "Team process", tokens: 1500, mainOnly: true },
      { title: "Tests", tokens: 300, mainOnly: false },
    ],
  });
export const suggestedRuleFiles = (): Promise<string[]> => Promise.resolve(["C:\\Users\\you\\.claude\\CLAUDE.md"]);
export const pickRulesFile = (): Promise<string | null> => Promise.resolve("C:\\Users\\you\\rules.md");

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
    autoUpdateTools: settings.autoUpdateTools,
    approvalTimeoutMinutes: settings.approvalTimeoutMinutes,
    text: { ...settings.text },
    promptSuggestions: settings.promptSuggestions,
    suggestExtensions: settings.suggestExtensions,
    communityInChats: settings.communityInChats,
    notifications: { ...settings.notifications },
    githubAccounts: { ...settings.githubAccounts },
    routing: cloneRouting(settings.routing),
    defaultRosterId: settings.defaultRosterId,
    subagents: { ...settings.subagents, models: { ...settings.subagents.models } },
    rules: { ...settings.rules },
  };
  return { ...mockSettings, routing: cloneRouting(mockSettings.routing) };
}

// "Test routing" in the browser: a small copy of the Rust resolver (the real one is
// `resolve_route`), enough to show every kind of answer.
function globRegex(glob: string): RegExp {
  const pattern = glob.replace(/\\/g, "/").toLowerCase();
  const segs = pattern.split("/");
  let body = "";
  segs.forEach((seg, i) => {
    const last = i === segs.length - 1;
    if (seg === "**") body += last ? ".*" : "(?:.*/)?";
    else
      body +=
        seg
          .replace(/[.+^${}()|[\]]/g, "\\$&")
          .replace(/\*/g, "[^/]*")
          .replace(/\?/g, "[^/]") + (last ? "" : "/");
  });
  const anywhere = pattern.includes("/") ? "^" : "^(?:.*/)?";
  return new RegExp(`${anywhere}${body}$`);
}

function extractPaths(text: string): string[] {
  return (text.match(/[\w.@-]+(?:[/\\][\w.@-]+)+|[\w-]+\.(?:rs|tsx?|jsx?|css|md|json|toml)\b/g) ?? []).map((p) =>
    p.replace(/\\/g, "/").toLowerCase(),
  );
}

function ref(w: RoutingWorker): RoutingAgentRef {
  return { id: w.id, name: w.role, provider: w.provider, model: w.model };
}

export async function routingPreview(input: RoutingPreviewInput): Promise<RoutingPreview> {
  const workers = input.workers ?? [];
  if (workers.length === 0) throw new Error("There is no roster to test against. Pick a roster first.");
  const find = (target: string | null) =>
    target ? workers.find((w) => w.id === target || w.role.toLowerCase() === target.toLowerCase()) : undefined;
  const isWriter = (w: RoutingWorker) =>
    (w.roleKind ?? (/review/i.test(w.role) ? "reviewer" : /qa/i.test(w.role) ? "qa" : "writer")) === "writer";
  const text = `${input.title}\n${input.description}`.toLowerCase();
  const files = [...(input.files ?? []).map((f) => f.replace(/\\/g, "/").toLowerCase()), ...extractPaths(text)];
  const rule = mockSettings.routing.rules.find((r) => {
    if (!r.enabled) return false;
    const w = r.when;
    if (w.kinds.length > 0 && !(input.kind && w.kinds.includes(input.kind))) return false;
    if (w.roles.length > 0 && !w.roles.some((x) => x.toLowerCase() === (input.role ?? "").toLowerCase())) return false;
    if (w.keywords.length > 0 && !w.keywords.some((k) => k.trim() && text.includes(k.trim().toLowerCase())))
      return false;
    if (w.paths.length > 0 && !w.paths.some((p) => files.some((f) => globRegex(p).test(f)))) return false;
    return true;
  });
  const warnings: string[] = [];
  let source: RoutingPreview["source"] = "default";
  let reason = "default: first idle writer";
  let writer = workers.find(isWriter);
  const target = rule?.agent ? find(rule.agent) : undefined;
  if (rule?.agent) {
    if (!target)
      throw new Error(
        `Routing rule '${rule.name}' targets '${rule.agent}', which is not an agent or role in this roster.`,
      );
    if (!isWriter(target))
      throw new Error(
        `Routing rule '${rule.name}' targets '${rule.agent}', an agent that does not take ordinary tasks.`,
      );
    writer = target;
    source = "rule";
    reason = `matched ${rule.when.keywords.length > 0 ? `keyword '${rule.when.keywords[0]}'` : rule.when.paths.length > 0 ? `path ${rule.when.paths[0]}` : rule.when.kinds.length > 0 ? `kind ${rule.when.kinds[0]}` : "everything (catch-all rule)"}`;
  } else if (mockSettings.routing.defaultAgent) {
    const d = find(mockSettings.routing.defaultAgent);
    if (!d) throw new Error("The default agent is not an agent or role in this roster.");
    writer = d;
    reason = `default agent '${mockSettings.routing.defaultAgent}'`;
  }
  if (!writer) throw new Error("No idle writer in this roster.");
  const reviewer = find(rule?.reviewer ?? null) ?? workers.find((w) => !isWriter(w) && /review/i.test(w.role)) ?? null;
  if (reviewer && reviewer.provider === writer.provider && reviewer.model === writer.model) {
    warnings.push(
      `The reviewer must run on a different provider than the writer (${writer.provider}), or on the same provider with a different model than ${writer.model}.`,
    );
  }
  const qa = find(rule?.qa ?? null);
  return {
    agentId: writer.id,
    agentName: writer.role,
    provider: writer.provider,
    model: writer.model,
    source,
    ruleId: rule?.id ?? null,
    ruleName: rule?.name ?? null,
    reason,
    reviewer: reviewer && warnings.length === 0 ? ref(reviewer) : null,
    qa: qa ? ref(qa) : null,
    warnings,
  };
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

let centralApi: CentralApiView = { connection: null, maskedKey: null, modelCount: 0, problem: null };
export const centralApiStatus = (): Promise<CentralApiView> => Promise.resolve(centralApi);
export async function connectCentralApi(address: string, key: string | null) {
  centralApi = {
    connection: { router: "freellmapi", address },
    maskedKey: key ? `••••${key.slice(-4)}` : centralApi.maskedKey,
    modelCount: 87,
    problem: null,
  };
  return centralApi;
}
export async function disconnectCentralApi(): Promise<CentralApiView> {
  centralApi = { connection: null, maskedKey: null, modelCount: 0, problem: null };
  return centralApi;
}

export async function toolSetupStatuses(): Promise<ToolSetupStatus[]> {
  return mockTools.map((tool) => ({ ...tool }));
}

export async function toolSetPath(id: ToolId, path: string): Promise<ToolSetupStatus> {
  mockTools = mockTools.map((tool) => (tool.id === id ? { ...tool, installed: true, path, source: "custom" } : tool));
  return { ...mockTools.find((tool) => tool.id === id)! };
}

export async function toolClearPath(id: ToolId): Promise<ToolSetupStatus> {
  const detected = mockDetected.get(id) ?? { installed: false, path: null, source: null, version: null };
  mockTools = mockTools.map((tool) => (tool.id === id ? { ...tool, ...detected } : tool));
  return { ...mockTools.find((tool) => tool.id === id)! };
}

export async function toolInstall(id: ToolId): Promise<void> {
  const tool = mockTools.find((item) => item.id === id);
  if (!tool) throw new Error("Unknown tool.");
  if (tool.installed) throw new Error(`${tool.label} is already installed.`);
  if (tool.install?.kind === "url") {
    window.open(tool.install.url, "_blank", "noopener,noreferrer");
    return;
  }
  mockTools = mockTools.map((item) => (item.id === id ? { ...item, installing: true } : item));
  const lines = [`Starting ${tool.label} installer`, "Downloading official installer", "Running installer"];
  const timers = lines.map((line, index) => window.setTimeout(() => emitToolInstall({ id, line }), 250 * (index + 1)));
  timers.push(
    window.setTimeout(() => {
      mockTools = mockTools.map((item) =>
        item.id === id
          ? {
              ...item,
              installed: true,
              installing: false,
              path: `C:\\Tools\\${id}.exe`,
              source: "detected",
              version: "1.0.0",
            }
          : item,
      );
      mockDetected.set(id, { installed: true, path: `C:\\Tools\\${id}.exe`, source: "detected", version: "1.0.0" });
      emitToolInstall({ id, line: "Installation complete", done: true, ok: true });
      mockInstallTimers.delete(id);
    }, 1000),
  );
  mockInstallTimers.set(id, timers);
}

export async function toolInstallCancel(id: ToolId): Promise<void> {
  mockInstallTimers.get(id)?.forEach((timer) => window.clearTimeout(timer));
  mockInstallTimers.delete(id);
  mockTools = mockTools.map((item) => (item.id === id ? { ...item, installing: false } : item));
  emitToolInstall({ id, done: true, ok: false, error: "Installation cancelled." });
}

function setMockUpdate(id: ToolId, change: Partial<ToolUpdate>) {
  mockTools = mockTools.map((t) => (t.id === id && t.update ? { ...t, update: { ...t.update, ...change } } : t));
  const update = mockTools.find((t) => t.id === id)?.update;
  if (update) window.dispatchEvent(new CustomEvent<ToolUpdateEvent>("tool-update", { detail: { id, update } }));
}

export async function toolCheckUpdates(): Promise<void> {
  for (const t of mockTools.filter((t) => t.installed && t.update)) {
    const before = t.update!.state;
    setMockUpdate(t.id, { state: "checking" });
    window.setTimeout(() => setMockUpdate(t.id, { state: before, checkedAt: Date.now() }), 700);
  }
}

export async function toolUpdateNow(id: ToolId): Promise<void> {
  setMockUpdate(id, { state: "updating" });
  window.setTimeout(() => {
    const latest = mockTools.find((t) => t.id === id)?.update?.latest ?? null;
    setMockUpdate(id, { state: "upToDate", installed: latest, checkedAt: Date.now() });
  }, 1500);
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
