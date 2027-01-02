// Pure helpers for Discover and Add your own in the Extensions tab (T-212).
// Used by DiscoverView, AddOwnDialog and ExtensionsView; tested in tests/extensions/discover.test.ts.
import { formatAge, toTimestampMs } from "../lib/time.ts";
import type { BrowseItem, CatalogueEntry, Kind, Pasted, Tool } from "./api";
import { TOOL_LABEL } from "./list.ts";
import { formatToolList, REVIEW_TOOLS } from "./suggest.ts";

/** Unique tools an entry works in across all install options, in display order (T-212). */
export function supportedTools(entry: CatalogueEntry): Tool[] {
  const seen = new Set<Tool>();
  for (const opt of entry.options) {
    for (const t of opt.tools) seen.add(t);
  }
  return REVIEW_TOOLS.filter((t) => seen.has(t));
}

/** True when every tool the entry supports already has it installed (T-212). */
export function isFullyInstalled(item: BrowseItem): boolean {
  const supported = supportedTools(item.entry);
  if (supported.length === 0) return false;
  const have = new Set(item.installed.map((i) => i.tool));
  return supported.every((t) => have.has(t));
}

/** Short singular kind label for a Discover row (T-212). */
export function kindLabel(kind: Kind): string {
  switch (kind) {
    case "mcp":
      return "MCP server";
    case "plugin":
      return "Plugin";
    case "skill":
      return "Skill";
    case "agent":
      return "Agent";
    case "connector":
      return "Connector";
  }
}

/** Publisher line in an open Discover row; notes MCP Registry check when applicable (T-212). */
export function publisherLine(entry: CatalogueEntry): string {
  if (entry.trust === "publisherChecked" && entry.kind === "mcp") {
    return `${entry.publisher}, name checked by the MCP Registry`;
  }
  return entry.publisher;
}

/** Plain summary of what the entry's first option needs before it can run (T-212). */
export function needsLine(entry: CatalogueEntry): string | null {
  const opt = entry.options[0];
  if (!opt) return null;
  const required = opt.inputs.filter((i) => i.required).map((i) => i.label);
  if (required.length > 0) {
    if (opt.runs === "online") return `${required.join(", ")}. May ask you to sign in`;
    return required.join(", ");
  }
  if (opt.runs === "online") return "May ask you to sign in";
  return null;
}

/** Lists tools where an entry is already installed, flagging disabled or inherited entries (T-212, T-230). */
export function installedInLine(installed: BrowseItem["installed"]): string | null {
  if (installed.length === 0) return null;
  return installed
    .map((i) =>
      i.from
        ? `${TOOL_LABEL[i.tool]} (from ${TOOL_LABEL[i.from]})`
        : i.enabled
          ? TOOL_LABEL[i.tool]
          : `${TOOL_LABEL[i.tool]} (turned off)`,
    )
    .join(", ");
}

/** Header age label for the catalogue timestamp (unix seconds), or null when unknown (T-212). */
export function updatedLabel(fetchedAt: number | null, nowMs = Date.now()): string | null {
  if (fetchedAt === null) return null;
  const ms = toTimestampMs(fetchedAt);
  if (ms === 0) return null;
  const age = formatAge(ms, nowMs);
  return age === "now" ? "Updated just now" : `Updated ${age} ago`;
}

/** Summary line in AddOwnDialog when pasted text parses into one or more entries (T-212). */
export function pastedSummary(items: readonly Pasted[]): string {
  if (items.length === 0) return "";
  if (items.length === 1) {
    const e = items[0].entry;
    const noun = e.kind === "plugin" ? "plugin" : "server";
    return `Found one ${noun}: ${e.title}`;
  }
  return `Found ${items.length} servers`;
}

/** Toast message after adding an extension from Discover or Add your own (T-212). */
export function addedToastText(title: string, tools: readonly Tool[]): string {
  if (tools.length === 0) return `Added ${title}`;
  return `Added ${title} to ${formatToolList(tools)}`;
}
