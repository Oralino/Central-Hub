// In-memory stand-in for the Tauri commands so `npm run dev` in a plain browser shows the
// Extensions screen. Chosen by client.ts only when __TAURI_INTERNALS__ is absent.
import type { Applied, BackupFile, Change, Extension, Inventory, McpForm, Plan, Tool } from "./api";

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
  return row({
    id,
    name,
    kind: "mcp",
    tool,
    description,
    provides,
    enabled,
    definedIn: tool === "antigravity" ? "~/.gemini/antigravity/mcp_config.json" : "~/.claude.json",
    canEdit: true,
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
