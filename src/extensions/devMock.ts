// In-memory stand-in for the Tauri commands so `npm run dev` in a plain browser shows the
// Extensions screen. Chosen by client.ts only when __TAURI_INTERNALS__ is absent.
import type {
  AddedServer,
  Applied,
  BackupFile,
  BrowseItem,
  BrowsePage,
  CatalogueEntry,
  Change,
  Extension,
  ExtensionUpdate,
  Inventory,
  McpForm,
  Pasted,
  Plan,
  Suggestion,
  SuggestionStatus,
  Tool,
} from "./api";

import { GROK_FROM_CLAUDE } from "./list";

const pause = <T>(v: T, ms = 150) => new Promise<T>((r) => setTimeout(() => r(v), ms));

function row(p: Partial<Extension> & Pick<Extension, "id" | "name" | "kind" | "tool">): Extension {
  return {
    description: null,
    definedIn: "~/.claude.json",
    provides: [],
    enabled: true,
    readOnly: false,
    readOnlyReason: null,
    canToggle: true,
    canEdit: false,
    canRemove: false,
    parent: null,
    sharedWith: [],
    shareable: false,
    canReveal: true,
    ...p,
  };
}

function mcp(id: string, name: string, tool: Tool, description: string, provides: string[], enabled = true) {
  const fromClaude = tool === "claudeCode" && enabled ? [...provides, GROK_FROM_CLAUDE] : provides;
  return row({
    id,
    name,
    kind: "mcp",
    tool,
    description,
    provides: fromClaude,
    enabled,
    definedIn:
      tool === "antigravity"
        ? "~/.gemini/antigravity/mcp_config.json"
        : tool === "grok"
          ? "~/.grok/config.toml"
          : "~/.claude.json",
    canEdit: tool !== "grok" && tool !== "codex",
    canRemove: true,
    shareable: true,
    sharedWith: tool === "claudeCode" && name === "gateway" ? ["antigravity"] : [],
  });
}

function plugin(id: string, name: string, tool: Tool, description: string, provides: string[]) {
  return row({
    id,
    name,
    kind: "plugin",
    tool,
    description,
    provides,
    definedIn: "~/.claude/plugins/" + name,
    canRemove: true,
  });
}

function child(id: string, name: string, kind: "skill" | "agent", parent: string, description: string) {
  return row({
    id,
    name,
    kind,
    tool: "claudeCode",
    description,
    parent,
    definedIn: `~/.claude/plugins/${parent}/${kind}s/${name}`,
    readOnly: true,
    readOnlyReason: `Provided by the ${parent} plugin. Turn the plugin off or remove it to change this.`,
    canToggle: false,
  });
}

function skill(id: string, name: string, tool: Tool, description: string, canToggle = false, enabled = true) {
  return row({ id, name, kind: "skill", tool, description, definedIn: `~/.claude/skills/${name}`, canToggle, enabled });
}

function agent(id: string, name: string, tool: Tool, description: string) {
  return row({
    id,
    name,
    kind: "agent",
    tool,
    description,
    definedIn: `~/.claude/agents/${name}.md`,
    canToggle: false,
  });
}

function connector(id: string, name: string, description: string) {
  return row({
    id,
    name,
    kind: "connector",
    tool: "claudeAi",
    description,
    definedIn: "claude.ai account",
    readOnly: true,
    readOnlyReason: "Connectors are managed in your claude.ai settings. The hub only lists them.",
    canToggle: false,
    canReveal: false,
  });
}

let rows: Extension[] = [
  mcp("m1", "gateway", "claudeCode", "Local API gateway for free-tier models", ["Command: node", "4 tools"]),
  mcp("m2", "github", "claudeCode", "Issues, pull requests and code search", ["URL: https://api.example.com/mcp"]),
  mcp("m3", "filesystem", "claudeCode", "Read and write files in chosen folders", ["Command: npx"]),
  mcp("m4", "mumo", "claudeCode", "Music library helper", ["Command: python"], false),
  mcp("m5", "playwright", "claudeCode", "Drive a browser for UI checks", ["Command: npx"]),
  mcp("m6", "context7", "claudeCode", "Up-to-date library documentation", ["URL: https://mcp.example.com"]),
  mcp("m7", "gateway", "antigravity", "Local API gateway for free-tier models", ["Command: node"]),
  mcp("m8", "sqlite", "antigravity", "Query a local SQLite database", ["Command: uvx"]),
  mcp("m10", "linear", "grok", "Issues, projects and cycles in Linear", ["URL: mcp.linear.app"]),
  row({
    id: "m9",
    name: "billing-api",
    kind: "mcp",
    tool: "claudeCode",
    description: "Project-scope server from .mcp.json",
    definedIn: "~/work/shop/.mcp.json",
    provides: ["URL: https://billing.example.com/mcp"],
    readOnly: true,
    readOnlyReason: "This server lives in a project file. Edit that file in the project to change it.",
    canToggle: false,
  }),
  plugin("p1", "superpowers", "claudeCode", "Planning, debugging and review workflows", ["3 skills", "1 agent"]),
  plugin("p2", "frontend-design", "claudeCode", "Distinctive, production-grade interfaces", ["1 skill"]),
  plugin("p3", "code-review", "claudeCode", "Pull request review commands", ["2 skills"]),
  plugin("p4", "vercel", "claudeCode", "Deploy and inspect Vercel projects", ["MCP server: vercel"]),
  plugin("p5", "agy-theme-pack", "antigravity", "Colour themes for the Antigravity editor", ["4 themes"]),
  child("s1", "brainstorming", "skill", "superpowers", "Explore intent and design before building"),
  child("s2", "writing-plans", "skill", "superpowers", "Turn a spec into a step-by-step plan"),
  child("s3", "test-driven-development", "skill", "superpowers", "Write the failing test first"),
  child("s4", "design-critique", "skill", "frontend-design", "Review a UI against its design system"),
  skill("s5", "pdf", "claudeCode", "Read, merge and fill PDF files"),
  skill("s6", "xlsx", "claudeCode", "Create and edit spreadsheets", true, false),
  skill("s7", "docx", "claudeCode", "Create and edit Word documents", true),
  skill("s8", "workflow-notes", "antigravity", "Keep running notes during a long task"),
  row({
    id: "s9",
    name: "commit",
    kind: "skill",
    tool: "grok",
    description: "Create well-formatted git commits following conventional commits",
    definedIn: "~/.grok/skills/commit/SKILL.md",
    readOnly: true,
    readOnlyReason: "Read-only here. Manage Grok skills in Grok with /skills or Show in folder.",
    canToggle: false,
  }),
  agent("a1", "engineer", "claudeCode", "Standard coding tasks from a written brief"),
  agent("a2", "code-reviewer", "claudeCode", "Read-only review of a diff"),
  agent("a3", "qa-checker", "claudeCode", "Lint, tests, builds and scans"),
  agent("a4", "design-advisor", "claudeCode", "Design direction and UI critiques"),
  agent("a5", "senior-engineer", "claudeCode", "Hard coding that needs judgement"),
  agent("a6", "planner", "antigravity", "Breaks a goal into tasks"),
  connector("c1", "Gmail", "Search and read mail"),
  connector("c2", "Google Drive", "Find and read files in Drive"),
  connector("c3", "Render", "Manage Render services and logs"),
];

const plans = new Map<string, Change>();
let counter = 0;

export const listExtensions = (): Promise<Inventory> =>
  pause({
    extensions: rows.map((r) => ({ ...r })),
    tools: [
      { tool: "claudeCode", installed: true, note: null },
      { tool: "antigravity", installed: true, note: null },
      { tool: "codex", installed: false, note: "Not found on this PC" },
      { tool: "grok", installed: true, note: null },
      { tool: "claudeAi", installed: true, note: null },
    ],
    warnings: ["Could not read ~/.gemini/old-config.json. It was skipped."],
  });

export const getMcpForm = (id: string): Promise<McpForm> => {
  const r = rows.find((x) => x.id === id);
  const http = r?.provides.some((p) => p.startsWith("URL")) ?? false;
  return pause({
    name: r?.name ?? "server",
    transport: http ? "http" : "stdio",
    command: http ? null : "npx",
    args: http
      ? []
      : [
          { value: "-y", masked: false },
          { value: "@scope/server", masked: false },
          { value: "•••••", masked: true },
        ],
    url: http ? "https://api.example.com/mcp?•••••" : null,
    urlMasked: http,
    env: [{ key: "API_TOKEN", hasValue: true }],
    headers: http ? [{ key: "Authorization", hasValue: true }] : [],
  });
};

export const planChange = (change: Change): Promise<Plan> => {
  const planId = `plan-${++counter}`;
  plans.set(planId, change);
  const name = (id: string) => rows.find((r) => r.id === id)?.name ?? "item";
  const file = "~/.claude.json";
  let title = "Change";
  let diff: Plan["diff"] = [];
  let command: string | null = null;
  switch (change.op) {
    case "setEnabled":
      title = `${change.enabled ? "Turn on" : "Turn off"} ${name(change.id)}`;
      diff = [
        { kind: "ctx", text: `"${name(change.id)}": {` },
        { kind: "del", text: `  "disabled": ${!change.enabled}` },
        { kind: "add", text: `  "disabled": ${change.enabled ? "false" : "true"}` },
        { kind: "ctx", text: "}" },
      ];
      break;
    case "addMcp":
      title = `Add ${change.spec.name}`;
      diff = [
        { kind: "add", text: `"${change.spec.name}": {` },
        { kind: "add", text: `  "command": "${change.spec.command ?? ""}",` },
        { kind: "add", text: '  "env": { "API_TOKEN": "•••••" }' },
        { kind: "add", text: "}" },
      ];
      break;
    case "editMcp":
      title = `Edit ${change.spec.name}`;
      diff = [
        { kind: "ctx", text: `"${change.spec.name}": {` },
        { kind: "del", text: '  "command": "npx",' },
        { kind: "add", text: `  "command": "${change.spec.command ?? ""}",` },
        { kind: "ctx", text: '  "env": { "API_TOKEN": "•••••" }' },
        { kind: "ctx", text: "}" },
      ];
      break;
    case "removeMcp":
      title = `Remove ${name(change.id)}`;
      diff = [
        { kind: "del", text: `"${name(change.id)}": {` },
        { kind: "del", text: '  "command": "npx"' },
        { kind: "del", text: "}" },
      ];
      break;
    case "installPlugin":
      title = `Install ${change.target}`;
      command = `claude plugin install ${change.target}`;
      break;
    case "uninstallPlugin":
      title = `Uninstall ${name(change.id)}`;
      command = `claude plugin uninstall ${name(change.id)}`;
      break;
    case "restoreBackup":
      break;
    case "undo":
      title = "Undo the last change";
      diff = [{ kind: "ctx", text: "Restores the file from its backup." }];
      break;
  }
  let fileLabel = "File to change";
  let files = command ? [] : [file];
  let backups = ["~/.central-hub/backups/claude.json.2026-12-09T10-00.bak"];
  let notes = ["Running sessions keep the old setting until they restart."];
  const target = change.op === "setEnabled" ? rows.find((r) => r.id === change.id) : undefined;
  if (change.op === "setEnabled" && target?.kind === "skill") {
    fileLabel = "Folder to move";
    const from = `~/.claude/skills/${target.name}`;
    const to = `~/.claude/skills-off/${target.name}`;
    const [oldP, newP] = change.enabled ? [to, from] : [from, to];
    files = [from];
    diff = [
      { kind: "del", text: oldP },
      { kind: "add", text: newP },
    ];
    backups = [];
    notes = [`Nothing is deleted. ${change.enabled ? "Turn off" : "Turn on"} moves it back.`];
  }
  if (change.op === "restoreBackup") {
    title = "Restore backup";
    diff = [
      { kind: "ctx", text: '"mcpServers": {' },
      { kind: "del", text: '  "gateway": { "command": "node" }' },
      { kind: "add", text: '  "gateway": { "command": "npx" }' },
      { kind: "ctx", text: "}" },
    ];
  }
  return pause({
    planId,
    fileLabel,
    title,
    subtitle: "Claude Code reads this file on its next start.",
    files,
    diff,
    command,
    backups,
    notes,
  });
};

export const applyChange = (planId: string): Promise<Applied> => {
  const c = plans.get(planId);
  plans.delete(planId);
  if (c?.op === "setEnabled") rows = rows.map((r) => (r.id === c.id ? { ...r, enabled: c.enabled } : r));
  if (c?.op === "removeMcp" || c?.op === "uninstallPlugin") rows = rows.filter((r) => r.id !== c.id);
  if (c?.op === "addMcp") {
    const exists = rows.some((r) => r.tool === c.tool && r.name === c.spec.name && r.kind === "mcp");
    if (!exists) {
      rows = [
        ...rows,
        mcp(
          `m-${++counter}`,
          c.spec.name,
          c.tool,
          "Added from Discover",
          [c.spec.url ? `URL: ${c.spec.url}` : `Command: ${c.spec.command ?? "npx"}`],
          true,
        ),
      ];
    }
  }
  if (c?.op === "installPlugin") {
    const pluginName = c.target.split("@")[0] || c.target;
    const exists = rows.some((r) => r.tool === c.tool && r.name === pluginName && r.kind === "plugin");
    if (!exists) {
      rows = [...rows, plugin(`p-${++counter}`, pluginName, c.tool, "Installed from Discover", [])];
    }
  }
  if (mockPendingUpdates.has(planId)) {
    const updatedId = mockPendingUpdates.get(planId);
    mockPendingUpdates.delete(planId);
    mockUpdates = mockUpdates.filter((u) => u.id !== updatedId);
  }
  return pause({
    changeId: `change-${++counter}`,
    message: "Done.",
    backups: ["~/.central-hub/backups/claude.json.2026-12-09T10-00.bak"],
    undoable: c?.op !== "undo",
  });
};

export const discardPlan = (planId: string): Promise<void> => {
  plans.delete(planId);
  return pause(undefined, 0);
};

export const setShared = (id: string, tools: Tool[]): Promise<void> => {
  rows = rows.map((r) => (r.id === id ? { ...r, sharedWith: tools } : r));
  return pause(undefined, 100);
};

export const listBackups = (): Promise<BackupFile[]> => {
  const now = Math.floor(Date.now() / 1000);
  return pause([
    {
      tool: "claudeCode",
      file: "~/.claude.json",
      entries: [
        { id: "b1", label: "Turned off mumo.", time: now - 3600, undoable: true },
        { id: "b2", label: "Added playwright.", time: now - 86400 - 7200, undoable: false },
      ],
    },
    {
      tool: "antigravity",
      file: "~/.gemini/antigravity/mcp_config.json",
      entries: [{ id: "b3", label: null, time: now - 86400 * 12, undoable: false }],
    },
  ]);
};

export const revealExtension = (): Promise<void> => pause(undefined, 0);

// In-memory chat extension suggestions for browser dev preview (T-211).
let mockSuggestions: Suggestion[] = [
  {
    id: "sug-1",
    tool: "claudeCode",
    reason: "I can't reach your database yet. Supabase has its own server for this, so I'd use that one.",
    createdAtMs: Date.now() - 60_000,
    status: "open",
    added: [],
    entries: [
      {
        id: "supabase",
        kind: "mcp",
        title: "Supabase",
        description: "Query tables, read logs and manage your Supabase projects",
        publisher: "supabase.com",
        trust: "publisherChecked",
        sourceUrl: "https://github.com/supabase-community/supabase-mcp",
        homepage: "https://supabase.com",
        stars: 2400,
        topics: ["postgres", "database"],
        options: [
          {
            id: "supabase-online",
            runs: "online",
            sse: false,
            inputs: [],
            version: null,
            plugin: null,
            tools: ["claudeCode", "codex", "antigravity", "grok"],
            shown: "https://mcp.supabase.com/mcp",
          },
          {
            id: "supabase-local",
            runs: "local",
            sse: false,
            inputs: [
              {
                key: "SUPABASE_ACCESS_TOKEN",
                label: "Access token",
                description: "Personal access token from your Supabase account settings",
                required: true,
                secret: true,
                default: null,
                choices: [],
              },
            ],
            version: "0.4.2",
            plugin: null,
            tools: ["claudeCode", "antigravity"],
            shown: "npx -y @supabase/mcp-server-supabase@0.4.2",
          },
        ],
      },
      {
        id: "postgres-helper",
        kind: "mcp",
        title: "postgres-helper",
        description: "Read-only SQL queries and schema inspection against Postgres",
        publisher: "sample-dev",
        trust: "reviewed",
        sourceUrl: "https://github.com/sample-dev/postgres-helper",
        homepage: null,
        stars: 310,
        topics: ["postgres"],
        options: [
          {
            id: "pg-local",
            runs: "local",
            sse: false,
            inputs: [
              {
                key: "DATABASE_URL",
                label: "DATABASE_URL",
                description: "Paste your connection string",
                required: true,
                secret: true,
                default: "postgres://localhost:5432/app",
                choices: [],
              },
            ],
            version: "1.4.2",
            plugin: null,
            tools: ["claudeCode", "codex", "antigravity", "grok"],
            shown: "npx -y postgres-helper@1.4.2",
          },
        ],
      },
    ],
  },
];

const suggestionListeners = new Set<() => void>();
let signInCancelResolve: (() => void) | null = null;

function notifySuggestions() {
  for (const fn of suggestionListeners) fn();
}

export const listSuggestions = (_tool: Tool, _chatId: string | null, _runId: string | null): Promise<Suggestion[]> =>
  pause(
    mockSuggestions.map((s) => ({ ...s, added: s.added.map((a) => ({ ...a })) })),
    60,
  );

export const setSuggestion = (id: string, status: SuggestionStatus, added: AddedServer[]): Promise<void> => {
  mockSuggestions = mockSuggestions.map((s) =>
    s.id === id ? { ...s, status, added: added.map((a) => ({ ...a })) } : s,
  );
  notifySuggestions();
  return pause(undefined, 40);
};

export const planExtension = (
  entryId: string,
  optionId: string,
  tool: Tool,
  _values: Record<string, string>,
): Promise<{ plan: Plan; name: string }> => {
  const entry =
    mockSuggestions.flatMap((s) => s.entries).find((e) => e.id === entryId) ??
    mockCatalogue.find((e) => e.id === entryId) ??
    mockCommunity.find((e) => e.id === entryId) ??
    mockPastedById.get(entryId);
  const opt = entry?.options.find((o) => o.id === optionId) ?? entry?.options[0];
  const name = entry?.id ?? entryId;
  const planId = `plan-${++counter}`;
  const isPlugin = opt?.runs === "plugin";
  const file =
    tool === "antigravity"
      ? "~/.gemini/antigravity/mcp_config.json"
      : tool === "codex"
        ? "~/.codex/config.toml"
        : tool === "grok"
          ? "~/.grok/config.toml"
          : "~/.claude.json";
  plans.set(
    planId,
    isPlugin
      ? { op: "installPlugin", tool, target: opt?.plugin ?? name }
      : {
          op: "addMcp",
          tool,
          spec: {
            name,
            transport: opt?.runs === "online" ? "http" : "stdio",
            command: opt?.runs === "online" ? null : (opt?.shown ?? "npx"),
            args: [],
            url: opt?.runs === "online" ? opt.shown : null,
            urlKeep: false,
            env: [],
            headers: [],
          },
        },
  );
  return pause({
    name,
    plan: {
      planId,
      fileLabel: "File to change",
      title: `Add ${entry?.title ?? name}`,
      subtitle: `${tool} reads this file on its next start.`,
      files: isPlugin ? [] : [file],
      diff: isPlugin
        ? []
        : [
            { kind: "add", text: `"${name}": {` },
            { kind: "add", text: `  "${opt?.runs === "online" ? "url" : "command"}": "${opt?.shown ?? ""}"` },
            { kind: "add", text: "}" },
          ],
      command: isPlugin ? (opt?.shown ?? null) : null,
      backups: isPlugin ? [] : [`~/.central-hub/backups/${tool}.bak`],
      notes: [],
    },
  });
};

/** Only the mock's Linear plugins need a sign-in (T-214). */
export const pluginSignInState = (tool: Tool, name: string): Promise<"needed" | "notNeeded" | "inTool" | "noServer"> =>
  pause(!name.includes("linear") ? "notNeeded" : tool === "antigravity" ? "inTool" : "needed", 300);

export const signInExtension = (tool: Tool, _name: string): Promise<"done" | "notNeeded" | "inTool" | "noServer"> => {
  if (tool === "antigravity" || tool === "grok") return pause("inTool", 100);
  return new Promise((resolve, reject) => {
    const timer = window.setTimeout(() => {
      signInCancelResolve = null;
      resolve("done");
    }, 900);
    signInCancelResolve = () => {
      window.clearTimeout(timer);
      signInCancelResolve = null;
      reject("Sign-in was skipped.");
    };
  });
};

export const tryExtension = (_tool: Tool, _name: string): Promise<void> => pause(undefined, 900);

export const cancelSignIn = (): Promise<void> => {
  signInCancelResolve?.();
  return pause(undefined, 0);
};

export function onSuggestionsChanged(handler: () => void): () => void {
  suggestionListeners.add(handler);
  return () => suggestionListeners.delete(handler);
}

// Discover catalogue, community search, pasted entries and updates mocks (T-212).
let mockFetchedAt: number | null = Math.floor(Date.now() / 1000) - 7200;
const mockPastedById = new Map<string, CatalogueEntry>();
const mockPendingUpdates = new Map<string, string>();
let mockUpdates: ExtensionUpdate[] = [
  {
    id: "m5",
    tool: "claudeCode",
    name: "playwright",
    title: "Playwright",
    from: "0.0.21",
    to: "0.0.24",
  },
];

function catMcp(
  id: string,
  title: string,
  description: string,
  publisher: string,
  trust: CatalogueEntry["trust"],
  opts: {
    onlineUrl?: string;
    command?: string;
    version?: string | null;
    tools?: Tool[];
    inputs?: CatalogueEntry["options"][number]["inputs"];
    stars?: number;
    topics?: string[];
  },
): CatalogueEntry {
  const tools = opts.tools ?? ["claudeCode", "codex", "antigravity", "grok"];
  const options: CatalogueEntry["options"] = [];
  if (opts.onlineUrl) {
    options.push({
      id: `${id}-online`,
      runs: "online",
      sse: false,
      inputs: opts.inputs ?? [],
      version: null,
      plugin: null,
      tools,
      shown: opts.onlineUrl,
    });
  }
  if (opts.command) {
    options.push({
      id: `${id}-local`,
      runs: "local",
      sse: false,
      inputs: opts.onlineUrl ? [] : (opts.inputs ?? []),
      version: opts.version ?? null,
      plugin: null,
      tools,
      shown: opts.command,
    });
  }
  return {
    id,
    kind: "mcp",
    title,
    description,
    publisher,
    trust,
    sourceUrl: `https://github.com/example/${id}-mcp`,
    homepage: `https://${id}.example.com`,
    stars: opts.stars ?? 500,
    topics: opts.topics ?? [],
    options,
  };
}

function catPlugin(
  id: string,
  title: string,
  description: string,
  publisher: string,
  tools: Tool[] = ["claudeCode"],
  stars = 400,
  topics: string[] = [],
): CatalogueEntry {
  return {
    id,
    kind: "plugin",
    title,
    description,
    publisher,
    trust: "reviewed",
    sourceUrl: `https://github.com/example/${id}-plugin`,
    homepage: null,
    stars,
    topics,
    options: [
      {
        id: `${id}-plugin`,
        runs: "plugin",
        sse: false,
        inputs: [],
        version: null,
        plugin: `${id}@official`,
        tools,
        shown: `claude plugin install ${id}@official`,
      },
    ],
  };
}

const mockCatalogue: CatalogueEntry[] = [
  catMcp(
    "supabase",
    "Supabase",
    "Query tables, read logs and manage your Supabase projects",
    "supabase.com",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.supabase.com/mcp",
      command: "npx -y @supabase/mcp-server-supabase@0.4.2",
      version: "0.4.2",
      stars: 2400,
      topics: ["postgres", "database", "sql"],
    },
  ),
  catMcp(
    "linear",
    "Linear",
    "Create and triage issues, projects and cycles in Linear",
    "linear.app",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.linear.app/mcp",
      stars: 2100,
      topics: ["issues", "tasks", "project"],
    },
  ),
  catMcp("github", "GitHub", "Issues, pull requests, reviews and code search", "github.com", "publisherChecked", {
    onlineUrl: "https://api.githubcopilot.com/mcp/",
    stars: 4200,
    topics: ["git", "prs", "code"],
  }),
  catMcp(
    "playwright",
    "Playwright",
    "Drive a real browser for UI checks and screenshots",
    "microsoft.com",
    "publisherChecked",
    {
      command: "npx -y @playwright/mcp@0.0.24",
      version: "0.0.24",
      stars: 3800,
      topics: ["browser", "testing", "e2e"],
    },
  ),
  catMcp(
    "filesystem",
    "Filesystem",
    "Read, search and edit files in chosen folders",
    "modelcontextprotocol.io",
    "reviewed",
    {
      command: "npx -y @modelcontextprotocol/server-filesystem@0.6.2",
      version: "0.6.2",
      stars: 3500,
      topics: ["files", "local"],
    },
  ),
  catMcp("context7", "Context7", "Up-to-date library and framework documentation", "upstash.com", "publisherChecked", {
    onlineUrl: "https://mcp.context7.com/mcp",
    stars: 3100,
    topics: ["docs", "reference"],
  }),
  catMcp("sqlite", "SQLite", "Query and inspect local SQLite database files", "modelcontextprotocol.io", "reviewed", {
    command: "uvx mcp-server-sqlite@0.5.0",
    version: "0.5.0",
    tools: ["claudeCode", "antigravity"],
    stars: 1900,
    topics: ["database", "sql"],
  }),
  catPlugin(
    "neon",
    "Neon",
    "Manage Neon projects, branches and serverless Postgres databases",
    "neon.tech",
    ["claudeCode"],
    1700,
    ["postgres", "database"],
  ),
  catPlugin(
    "prisma",
    "Prisma",
    "Schema migrations and SQL queries for Prisma Postgres",
    "prisma.io",
    ["claudeCode"],
    1650,
    ["postgres", "orm"],
  ),
  catPlugin(
    "alloydb",
    "AlloyDB",
    "Create, connect to and query AlloyDB for PostgreSQL",
    "cloud.google.com",
    ["claudeCode"],
    1100,
    ["postgres", "gcp"],
  ),
  catPlugin("vercel", "Vercel", "Deploy, inspect logs and manage Vercel projects", "vercel.com", ["claudeCode"], 2200, [
    "deploy",
    "hosting",
  ]),
  catPlugin("superpowers", "Superpowers", "Planning, debugging and review workflows", "obra", ["claudeCode"], 2600, [
    "workflow",
    "planning",
  ]),
  catPlugin(
    "code-review",
    "Code review",
    "Pull request review commands and diff checks",
    "anthropic.com",
    ["claudeCode"],
    1800,
    ["review", "pr"],
  ),
  catMcp("sentry", "Sentry", "Inspect error traces, releases and stack frames", "sentry.io", "publisherChecked", {
    onlineUrl: "https://mcp.sentry.dev/mcp",
    stars: 1600,
    topics: ["errors", "monitoring"],
  }),
  catMcp("notion", "Notion", "Search, read and update Notion pages and databases", "notion.so", "publisherChecked", {
    onlineUrl: "https://mcp.notion.com/mcp",
    stars: 1950,
    topics: ["docs", "wiki"],
  }),
  catMcp("figma", "Figma", "Read design frames, tokens and layout specs from Figma", "figma.com", "publisherChecked", {
    onlineUrl: "https://mcp.figma.com/mcp",
    stars: 2050,
    topics: ["design", "ui"],
  }),
  catMcp(
    "stripe",
    "Stripe",
    "Inspect customers, invoices, subscriptions and webhooks",
    "stripe.com",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.stripe.com",
      stars: 1750,
      topics: ["payments", "billing"],
    },
  ),
  catMcp(
    "cloudflare",
    "Cloudflare",
    "Manage Workers, KV, R2 buckets and D1 databases",
    "cloudflare.com",
    "publisherChecked",
    {
      onlineUrl: "https://docs.mcp.cloudflare.com/mcp",
      stars: 1500,
      topics: ["edge", "deploy"],
    },
  ),
  catMcp("slack", "Slack", "Read channels, threads and post status updates", "slack.com", "publisherChecked", {
    onlineUrl: "https://mcp.slack.com/mcp",
    stars: 1450,
    topics: ["chat", "team"],
  }),
  catMcp("atlassian", "Atlassian", "Search Jira issues and Confluence pages", "atlassian.com", "publisherChecked", {
    onlineUrl: "https://mcp.atlassian.com/v1/sse",
    stars: 1400,
    topics: ["jira", "confluence"],
  }),
  catMcp("datadog", "Datadog", "Query metrics, logs and monitors in Datadog", "datadoghq.com", "publisherChecked", {
    onlineUrl: "https://mcp.datadoghq.com/mcp",
    inputs: [
      {
        key: "DD_API_KEY",
        label: "Datadog API key",
        description: "API key from Organization Settings",
        required: true,
        secret: true,
        default: null,
        choices: [],
      },
    ],
    stars: 1200,
    topics: ["logs", "metrics"],
  }),
  catMcp(
    "posthog",
    "PostHog",
    "Query product analytics, funnels and feature flags",
    "posthog.com",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.posthog.com/mcp",
      stars: 1180,
      topics: ["analytics", "flags"],
    },
  ),
  catMcp("redis", "Redis", "Inspect keys, streams and cache memory usage", "redis.io", "publisherChecked", {
    command: "npx -y @redis/mcp-server@1.1.0",
    version: "1.1.0",
    inputs: [
      {
        key: "REDIS_URL",
        label: "Redis URL",
        description: "Connection string for your Redis instance",
        required: true,
        secret: true,
        default: null,
        choices: [],
      },
    ],
    stars: 1120,
    topics: ["cache", "database"],
  }),
  catMcp(
    "mongodb",
    "MongoDB",
    "Run read queries and inspect collections and indexes",
    "mongodb.com",
    "publisherChecked",
    {
      command: "npx -y mongodb-mcp-server@0.9.1",
      version: "0.9.1",
      inputs: [
        {
          key: "MDB_MCP_CONNECTION_STRING",
          label: "Connection string",
          description: null,
          required: true,
          secret: true,
          default: null,
          choices: [],
        },
      ],
      stars: 1090,
      topics: ["database", "nosql"],
    },
  ),
  catMcp("docker", "Docker", "Inspect running containers, images and compose logs", "docker.com", "publisherChecked", {
    command: "npx -y @docker/mcp-server@0.3.4",
    version: "0.3.4",
    stars: 1050,
    topics: ["containers", "devops"],
  }),
  catMcp("kubernetes", "Kubernetes", "Read pods, deployments, events and cluster logs", "cncf.io", "reviewed", {
    command: "npx -y mcp-server-kubernetes@2.2.0",
    version: "2.2.0",
    tools: ["claudeCode", "codex"],
    stars: 980,
    topics: ["k8s", "devops"],
  }),
  catMcp(
    "aws-docs",
    "AWS Docs",
    "Search current AWS service and API documentation",
    "aws.amazon.com",
    "publisherChecked",
    {
      command: "uvx awslabs.aws-documentation-mcp-server@1.0.8",
      version: "1.0.8",
      stars: 960,
      topics: ["aws", "docs"],
    },
  ),
  catMcp(
    "firebase",
    "Firebase",
    "Manage Firestore, Auth users and Cloud Functions",
    "firebase.google.com",
    "publisherChecked",
    {
      command: "npx -y firebase-tools@13.31.0 experimental:mcp",
      version: "13.31.0",
      stars: 940,
      topics: ["gcp", "database"],
    },
  ),
  catMcp(
    "planetscale",
    "PlanetScale",
    "Inspect branches, deploy requests and slow queries",
    "planetscale.com",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.planetscale.com/mcp",
      stars: 890,
      topics: ["mysql", "database"],
    },
  ),
  catMcp("turso", "Turso", "Manage libSQL databases and run SQL queries", "turso.tech", "publisherChecked", {
    onlineUrl: "https://mcp.turso.tech/mcp",
    stars: 860,
    topics: ["sqlite", "database"],
  }),
  catMcp(
    "upstash",
    "Upstash",
    "Manage serverless Redis, QStash and Vector indexes",
    "upstash.com",
    "publisherChecked",
    {
      command: "npx -y @upstash/mcp-server@0.2.5",
      version: "0.2.5",
      stars: 830,
      topics: ["redis", "queue"],
    },
  ),
  catMcp("resend", "Resend", "Inspect sent emails, domains and webhook deliveries", "resend.com", "publisherChecked", {
    command: "npx -y @resend/mcp-server@0.4.0",
    version: "0.4.0",
    inputs: [
      {
        key: "RESEND_API_KEY",
        label: "API key",
        description: null,
        required: true,
        secret: true,
        default: null,
        choices: [],
      },
    ],
    stars: 810,
    topics: ["email"],
  }),
  catMcp("twilio", "Twilio", "Check SMS logs, phone numbers and Verify status", "twilio.com", "publisherChecked", {
    command: "npx -y @twilio-alpha/mcp@0.2.1",
    version: "0.2.1",
    stars: 790,
    topics: ["sms", "messaging"],
  }),
  catMcp(
    "shopify",
    "Shopify",
    "Query store products, orders and storefront API docs",
    "shopify.dev",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.shopify.dev/mcp",
      stars: 770,
      topics: ["commerce"],
    },
  ),
  catMcp("paypal", "PayPal", "Inspect orders, invoices and dispute status", "paypal.com", "publisherChecked", {
    onlineUrl: "https://mcp.paypal.com/mcp",
    stars: 740,
    topics: ["payments"],
  }),
  catMcp("hubspot", "HubSpot", "Read CRM contacts, deals and company records", "hubspot.com", "publisherChecked", {
    onlineUrl: "https://mcp.hubspot.com/mcp",
    stars: 720,
    topics: ["crm"],
  }),
  catMcp(
    "intercom",
    "Intercom",
    "Search customer conversations and help centre articles",
    "intercom.com",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.intercom.com/mcp",
      stars: 700,
      topics: ["support"],
    },
  ),
  catMcp("zendesk", "Zendesk", "Read support tickets, macros and customer history", "zendesk.com", "publisherChecked", {
    onlineUrl: "https://mcp.zendesk.com/mcp",
    stars: 680,
    topics: ["support"],
  }),
  catMcp("asana", "Asana", "Read and update tasks, sections and project timelines", "asana.com", "publisherChecked", {
    onlineUrl: "https://mcp.asana.com/mcp",
    stars: 660,
    topics: ["tasks"],
  }),
  catMcp("monday", "Monday.com", "Query boards, items and workflow updates", "monday.com", "publisherChecked", {
    onlineUrl: "https://mcp.monday.com/mcp",
    stars: 640,
    topics: ["tasks"],
  }),
  catMcp(
    "gitlab",
    "GitLab",
    "Browse merge requests, pipelines and repository issues",
    "gitlab.com",
    "publisherChecked",
    {
      onlineUrl: "https://gitlab.com/api/v4/mcp",
      stars: 620,
      topics: ["git", "ci"],
    },
  ),
  catMcp(
    "bitbucket",
    "Bitbucket",
    "Inspect pull requests, branches and build pipelines",
    "bitbucket.org",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.bitbucket.org/mcp",
      stars: 600,
      topics: ["git", "ci"],
    },
  ),
  catMcp(
    "netlify",
    "Netlify",
    "Deploy sites, check build logs and manage env vars",
    "netlify.com",
    "publisherChecked",
    {
      command: "npx -y @netlify/mcp@1.0.2",
      version: "1.0.2",
      stars: 590,
      topics: ["deploy", "hosting"],
    },
  ),
  catMcp("render", "Render", "Inspect services, deploy logs and Postgres databases", "render.com", "publisherChecked", {
    onlineUrl: "https://mcp.render.com/mcp",
    stars: 580,
    topics: ["deploy", "hosting"],
  }),
  catMcp("fly-io", "Fly.io", "Check machines, regions, volumes and app logs", "fly.io", "publisherChecked", {
    command: "npx -y @flyio/mcp-server@0.3.0",
    version: "0.3.0",
    stars: 560,
    topics: ["deploy", "hosting"],
  }),
  catMcp("railway", "Railway", "Manage services, variables and deployment logs", "railway.com", "publisherChecked", {
    command: "npx -y @railway/mcp-server@0.4.1",
    version: "0.4.1",
    stars: 540,
    topics: ["deploy"],
  }),
  catMcp("brave-search", "Brave Search", "Web and local search without tracking", "brave.com", "publisherChecked", {
    command: "npx -y @brave/brave-search-mcp-server@1.2.0",
    version: "1.2.0",
    inputs: [
      {
        key: "BRAVE_API_KEY",
        label: "Brave API key",
        description: null,
        required: true,
        secret: true,
        default: null,
        choices: [],
      },
    ],
    stars: 530,
    topics: ["search", "web"],
  }),
  catMcp("exa", "Exa", "Semantic web search and code research", "exa.ai", "publisherChecked", {
    onlineUrl: "https://mcp.exa.ai/mcp",
    stars: 520,
    topics: ["search", "web"],
  }),
  catMcp(
    "firecrawl",
    "Firecrawl",
    "Crawl and extract clean markdown from web pages",
    "firecrawl.dev",
    "publisherChecked",
    {
      command: "npx -y firecrawl-mcp@1.5.0",
      version: "1.5.0",
      inputs: [
        {
          key: "FIRECRAWL_API_KEY",
          label: "API key",
          description: null,
          required: true,
          secret: true,
          default: null,
          choices: [],
        },
      ],
      stars: 510,
      topics: ["scrape", "web"],
    },
  ),
  catMcp(
    "browserbase",
    "Browserbase",
    "Run cloud browser sessions for scraping and QA",
    "browserbase.com",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.browserbase.com/mcp",
      stars: 495,
      topics: ["browser"],
    },
  ),
  catMcp(
    "puppeteer",
    "Puppeteer",
    "Automate Chromium for screenshots and DOM checks",
    "modelcontextprotocol.io",
    "reviewed",
    {
      command: "npx -y @modelcontextprotocol/server-puppeteer@0.6.2",
      version: "0.6.2",
      tools: ["claudeCode", "antigravity"],
      stars: 480,
      topics: ["browser", "testing"],
    },
  ),
  catMcp("memory", "Memory", "Persistent knowledge graph stored on this PC", "modelcontextprotocol.io", "reviewed", {
    command: "npx -y @modelcontextprotocol/server-memory@0.6.2",
    version: "0.6.2",
    stars: 470,
    topics: ["memory", "notes"],
  }),
  catMcp(
    "sequential-thinking",
    "Sequential Thinking",
    "Structured step-by-step reasoning scratchpad",
    "modelcontextprotocol.io",
    "reviewed",
    {
      command: "npx -y @modelcontextprotocol/server-sequential-thinking@0.6.2",
      version: "0.6.2",
      stars: 460,
      topics: ["reasoning"],
    },
  ),
  catMcp("git-mcp", "Git", "Read git status, diffs, history and blame locally", "modelcontextprotocol.io", "reviewed", {
    command: "uvx mcp-server-git@0.6.2",
    version: "0.6.2",
    stars: 450,
    topics: ["git"],
  }),
  catMcp("fetch-mcp", "Fetch", "Fetch web pages and convert HTML to markdown", "modelcontextprotocol.io", "reviewed", {
    command: "uvx mcp-server-fetch@0.6.2",
    version: "0.6.2",
    stars: 440,
    topics: ["web", "http"],
  }),
  catPlugin(
    "frontend-design",
    "Frontend design",
    "Distinctive, production-grade UI design workflows",
    "anthropic.com",
    ["claudeCode"],
    900,
    ["ui", "design"],
  ),
  catPlugin(
    "security-audit",
    "Security audit",
    "Dependency and static security review commands",
    "anthropic.com",
    ["claudeCode"],
    850,
    ["security"],
  ),
  catPlugin(
    "tdd-suite",
    "TDD suite",
    "Test-first workflow helpers and coverage checks",
    "community",
    ["claudeCode", "codex"],
    610,
    ["testing"],
  ),
  catPlugin(
    "doc-writer",
    "Doc writer",
    "Keep READMEs and API references aligned with code",
    "community",
    ["claudeCode", "antigravity"],
    550,
    ["docs"],
  ),
  catPlugin(
    "agy-theme-pack",
    "Antigravity themes",
    "Colour themes for the Antigravity editor",
    "antigravity.google",
    ["antigravity"],
    420,
    ["themes"],
  ),
];

const mockCommunity: CatalogueEntry[] = [
  catMcp(
    "postgres-helper",
    "postgres-helper",
    "Read-only SQL queries and schema inspection against Postgres",
    "sample-dev",
    "unreviewed",
    {
      command: "npx -y postgres-helper@1.4.2",
      version: "1.4.2",
      inputs: [
        {
          key: "DATABASE_URL",
          label: "DATABASE_URL",
          description: "Paste your connection string",
          required: true,
          secret: true,
          default: null,
          choices: [],
        },
      ],
      stars: 310,
      topics: ["postgres", "sql"],
    },
  ),
  catMcp(
    "pg-explain",
    "pg-explain",
    "Explain query plans and suggest missing Postgres indexes",
    "db-tools.dev",
    "publisherChecked",
    {
      onlineUrl: "https://mcp.db-tools.dev/pg-explain",
      stars: 185,
      topics: ["postgres", "performance"],
    },
  ),
  catMcp("tiny-csv", "tiny-csv", "Query and filter local CSV and Parquet files with SQL", "indie-maker", "unreviewed", {
    command: "npx -y tiny-csv-mcp",
    version: null,
    stars: 92,
    topics: ["csv", "sql", "data"],
  }),
];

function installedFor(entry: CatalogueEntry): BrowseItem["installed"] {
  const found: BrowseItem["installed"] = rows
    .filter(
      (r) =>
        r.kind === entry.kind &&
        (r.name.toLowerCase() === entry.id.toLowerCase() || r.name.toLowerCase() === entry.title.toLowerCase()),
    )
    .map((r) => ({ tool: r.tool, name: r.name, enabled: r.enabled }));
  const cc = found.find((i) => i.tool === "claudeCode" && i.enabled);
  if (
    cc &&
    entry.kind === "mcp" &&
    entry.options.some((o) => o.tools.includes("grok")) &&
    !found.some((i) => i.tool === "grok")
  ) {
    found.push({ tool: "grok", name: cc.name, enabled: true, from: "claudeCode" });
  }
  return found;
}

export const browseExtensions = (q: {
  query: string;
  kind: "mcp" | "plugin" | null;
  tool: Tool | null;
  offset: number;
}): Promise<BrowsePage> => {
  const needle = q.query.trim().toLowerCase();
  const filtered = mockCatalogue.filter((e) => {
    if (q.kind && e.kind !== q.kind) return false;
    if (q.tool && !e.options.some((o) => o.tools.includes(q.tool!))) return false;
    if (!needle) return true;
    return [e.title, e.id, e.description, e.publisher, ...e.topics].some((f) => f.toLowerCase().includes(needle));
  });
  const slice = filtered.slice(q.offset, q.offset + 40);
  return pause(
    {
      items: slice.map((entry) => ({ entry, installed: installedFor(entry) })),
      total: filtered.length,
      fetchedAt: mockFetchedAt,
    },
    120,
  );
};

export const refreshCatalogue = (): Promise<void> => {
  mockFetchedAt = Math.floor(Date.now() / 1000);
  return pause(undefined, 250);
};

export const searchCommunity = (query: string, tool: Tool | null): Promise<BrowseItem[]> => {
  const needle = query.trim().toLowerCase();
  const filtered = mockCommunity.filter((e) => {
    if (tool && !e.options.some((o) => o.tools.includes(tool))) return false;
    if (!needle) return false;
    return [e.title, e.id, e.description, e.publisher, ...e.topics].some((f) => f.toLowerCase().includes(needle));
  });
  return pause(
    filtered.map((entry) => ({ entry, installed: installedFor(entry) })),
    250,
  );
};

function makePastedEntry(
  name: string,
  runs: "online" | "local",
  shown: string,
  values: Record<string, string>,
): Pasted {
  const cleanName = name.replace(/[^A-Za-z0-9_-]/g, "-") || "custom-server";
  const listed =
    mockCatalogue.find(
      (e) =>
        e.id.toLowerCase() === cleanName.toLowerCase() ||
        e.options.some((o) => o.shown.toLowerCase() === shown.toLowerCase()),
    ) ?? null;
  const inputs = Object.keys(values).map((key) => ({
    key,
    label: key,
    description: null,
    required: true,
    secret: true,
    default: null,
    choices: [],
  }));
  const entry: CatalogueEntry = {
    id: cleanName,
    kind: "mcp",
    title: cleanName,
    description: "Pasted by you",
    publisher: "Custom",
    trust: "unreviewed",
    sourceUrl: null,
    homepage: null,
    stars: 0,
    topics: [],
    options: [
      {
        id: `${cleanName}-pasted`,
        runs,
        sse: false,
        inputs,
        version: null,
        plugin: null,
        tools: ["claudeCode", "codex", "antigravity", "grok"],
        shown,
      },
    ],
  };
  mockPastedById.set(entry.id, entry);
  return { entry, values, listed };
}

export const readPastedExtension = (text: string): Promise<Pasted[]> => {
  const trimmed = text.trim();
  if (!trimmed) return Promise.reject("Paste a link, a command or a JSON block.");
  // JSON config: { "mcpServers": { ... } }
  if (trimmed.startsWith("{")) {
    try {
      const parsed = JSON.parse(trimmed) as { mcpServers?: Record<string, Record<string, unknown>> };
      const servers = parsed.mcpServers ?? (parsed as Record<string, Record<string, unknown>>);
      const out: Pasted[] = [];
      for (const [name, cfg] of Object.entries(servers)) {
        if (!cfg || typeof cfg !== "object") continue;
        const env = (cfg.env && typeof cfg.env === "object" ? cfg.env : {}) as Record<string, string>;
        const values: Record<string, string> = {};
        for (const [k, v] of Object.entries(env)) {
          if (typeof v === "string") values[k] = v;
        }
        if (typeof cfg.url === "string") {
          out.push(makePastedEntry(name, "online", cfg.url, values));
        } else if (typeof cfg.command === "string") {
          const args = Array.isArray(cfg.args) ? cfg.args.map(String).join(" ") : "";
          out.push(makePastedEntry(name, "local", [cfg.command, args].filter(Boolean).join(" "), values));
        }
      }
      if (out.length === 0) return Promise.reject("No MCP servers were found in that JSON.");
      return pause(out, 100);
    } catch {
      return Promise.reject("That JSON has a syntax error. Check the brackets and quotes.");
    }
  }
  // URL directly
  if (/^https:\/\//i.test(trimmed)) {
    try {
      const u = new URL(trimmed);
      const name = u.hostname.replace(/^mcp\./, "").split(".")[0] || "server";
      return pause([makePastedEntry(name, "online", trimmed, {})], 100);
    } catch {
      return Promise.reject("That link is not a valid URL.");
    }
  }
  // claude / codex / grok mcp add ...
  const urlMatch = trimmed.match(/https:\/\/\S+/i);
  if (/^(claude|codex|grok)\s+mcp\s+add\b/i.test(trimmed)) {
    const tokens = trimmed.split(/\s+/);
    const values: Record<string, string> = {};
    for (let i = 0; i < tokens.length; i++) {
      if ((tokens[i] === "-e" || tokens[i] === "--env") && tokens[i + 1]?.includes("=")) {
        const [k, ...rest] = tokens[i + 1].split("=");
        values[k] = rest.join("=");
      }
    }
    if (urlMatch) {
      const urlIdx = tokens.indexOf(urlMatch[0]);
      const name = (urlIdx > 0 ? tokens[urlIdx - 1] : "server").replace(/^--.*/, "server");
      return pause([makePastedEntry(name, "online", urlMatch[0], values)], 100);
    }
    const sepIdx = tokens.indexOf("--");
    if (sepIdx > 0 && sepIdx < tokens.length - 1) {
      const name = tokens[sepIdx - 1] || "server";
      const cmd = tokens.slice(sepIdx + 1).join(" ");
      return pause([makePastedEntry(name, "local", cmd, values)], 100);
    }
  }
  // Inline env + npx/uvx/node command (e.g. API_KEY=sk-123 npx -y my-server)
  const envMatch = trimmed.match(/^([A-Z][A-Z0-9_]*)=(\S+)\s+(.+)$/);
  if (envMatch) {
    const [, key, val, cmd] = envMatch;
    const pkg =
      cmd
        .split(/\s+/)
        .pop()
        ?.replace(/^@[^/]+\//, "")
        .replace(/@.+$/, "") ?? "server";
    return pause([makePastedEntry(pkg, "local", cmd, { [key]: val })], 100);
  }
  if (/^(npx|uvx|node|python)\s+/i.test(trimmed)) {
    const pkg =
      trimmed
        .split(/\s+/)
        .pop()
        ?.replace(/^@[^/]+\//, "")
        .replace(/@.+$/, "") ?? "server";
    return pause([makePastedEntry(pkg, "local", trimmed, {})], 100);
  }
  return Promise.reject("Could not read a server link, command or JSON config from that text.");
};

export const listExtensionUpdates = (): Promise<ExtensionUpdate[]> => pause([...mockUpdates], 120);

export const planExtensionUpdate = (id: string, to: string): Promise<Plan> => {
  const u = mockUpdates.find((x) => x.id === id);
  const planId = `plan-${++counter}`;
  mockPendingUpdates.set(planId, id);
  return pause({
    planId,
    fileLabel: "File to change",
    title: `Update ${u?.title ?? id} to ${to}`,
    subtitle: "Claude Code reads this file on its next start.",
    files: ["~/.claude.json"],
    diff: [
      { kind: "ctx", text: `"${u?.name ?? id}": {` },
      { kind: "del", text: `  "args": ["-y", "@playwright/mcp@${u?.from ?? "0.0.21"}"]` },
      { kind: "add", text: `  "args": ["-y", "@playwright/mcp@${to}"]` },
      { kind: "ctx", text: "}" },
    ],
    command: null,
    backups: ["~/.central-hub/backups/claude.json.2026-12-29T10-00.bak"],
    notes: ["Running sessions keep the old version until they restart."],
  });
};
