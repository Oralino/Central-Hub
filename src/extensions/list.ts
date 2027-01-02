// What the Extensions list shows, worked out from the inventory (T-159). Pure functions used by
// ExtensionsView, ExtensionRow and Verdict; tested in tests/extensions/list.test.ts.
import { providerName } from "../lib/providers.ts";
import type { Extension, Kind, Tool } from "./api";

export const KINDS: { id: Kind; label: string }[] = [
  { id: "mcp", label: "MCP servers" },
  { id: "plugin", label: "Plugins" },
  { id: "skill", label: "Skills" },
  { id: "agent", label: "Agents" },
  { id: "connector", label: "Connectors" },
];

export const TOOL_LABEL: Record<Tool, string> = {
  claudeCode: providerName("claudeCode"),
  antigravity: providerName("antigravity"),
  codex: providerName("codex"),
  grok: providerName("grok"),
  claudeAi: "claude.ai",
};

/** Note put in `provides` on an active Claude Code MCP server when Grok also loads `~/.claude.json`. */
export const GROK_FROM_CLAUDE = "Grok gets it from Claude Code";

/** Rows a long section shows before "Show more"; one row over the limit is shown instead of a button. */
export const SECTION_ROWS = 5;

export interface Filters {
  query: string;
  tool: Tool | "all";
  offOnly: boolean;
}

/** True when the extension passes the search, the tool filter and "only turned off". */
export function matches(e: Extension, { query, tool, offOnly }: Filters): boolean {
  if (tool !== "all" && e.tool !== tool) return false;
  if (offOnly && e.enabled) return false;
  const q = query.trim().toLowerCase();
  if (!q) return true;
  const kind = KINDS.find((k) => k.id === e.kind)?.label ?? "";
  return [e.name, e.description ?? "", kind, TOOL_LABEL[e.tool], e.parent ?? "", ...e.provides].some((f) =>
    f.toLowerCase().includes(q),
  );
}

const pluginKey = (tool: Tool, name: string) => `${tool}:${name}`;

/** The items that came with a plugin that is itself in the list, by that plugin's id. */
export function pluginContents(all: Extension[]): Map<string, Extension[]> {
  const plugins = new Map(all.filter((e) => e.kind === "plugin").map((e) => [pluginKey(e.tool, e.name), e.id]));
  const out = new Map<string, Extension[]>();
  for (const e of all) {
    const id = e.parent === null ? undefined : plugins.get(pluginKey(e.tool, e.parent));
    if (id === undefined) continue;
    const items = out.get(id);
    if (items) items.push(e);
    else out.set(id, [e]);
  }
  return out;
}

/** Alphabetical, so a row never moves when it is switched; the tool settles equal names. */
export function byName(a: Extension, b: Extension): number {
  return a.name.localeCompare(b.name) || a.tool.localeCompare(b.tool);
}
