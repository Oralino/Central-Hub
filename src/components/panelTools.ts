// The side panel's five tools (T-151): what the rail lists, and which tool shows each kind of open
// artifact. Kept free of React, so the rules can be tested on their own.
import type { ArtifactKind, ArtifactSpec } from "../artifacts/store";
import type { IconName } from "../ui";

export type PanelTool = "overview" | "changes" | "files" | "terminal" | "browser";

export interface PanelToolInfo {
  id: PanelTool;
  label: string;
  icon: IconName;
  keys: string;
  /** Whether it works only in a chat with a folder. */
  needsFolder: boolean;
}

export const PANEL_TOOLS: PanelToolInfo[] = [
  { id: "overview", label: "Overview", icon: "list", keys: "Ctrl+Shift+A", needsFolder: false },
  { id: "changes", label: "Changes", icon: "diff", keys: "Ctrl+Shift+D", needsFolder: true },
  { id: "files", label: "Files", icon: "folder", keys: "Ctrl+Shift+F", needsFolder: true },
  { id: "terminal", label: "Terminal", icon: "terminal", keys: "Ctrl+`", needsFolder: true },
  { id: "browser", label: "Browser", icon: "globe", keys: "Ctrl+Shift+B", needsFolder: false },
];

export const toolInfo = (id: PanelTool) => PANEL_TOOLS.find((t) => t.id === id)!;

/** The tool an open artifact shows in. Logs of tasks and agents belong to Overview, which lists them. */
export function toolOf(kind: ArtifactKind): PanelTool {
  switch (kind) {
    case "diff":
    case "git":
      return "changes";
    case "terminal":
    case "browser":
      return kind;
    case "task":
    case "agentlog":
    case "subagent":
      return "overview";
    default:
      return "files";
  }
}

/** Tabs a tool always has, for the chat's folder. They open when first shown and can't be closed. */
export const FIXED_TABS: Partial<Record<PanelTool, { kind: "diff" | "git" | "tree"; label: string }[]>> = {
  changes: [
    { kind: "diff", label: "Uncommitted" },
    { kind: "git", label: "History" },
  ],
  files: [{ kind: "tree", label: "All files" }],
};

export const fixedSpec = (kind: "diff" | "git" | "tree", root: string): ArtifactSpec => ({ kind, root });

/** The tool a pressed shortcut names, or "toggle" for showing and hiding the panel. */
export function toolForKey(e: {
  ctrlKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
  metaKey: boolean;
  code: string;
}): PanelTool | "toggle" | null {
  if (!e.ctrlKey || e.altKey || e.metaKey) return null;
  if (!e.shiftKey) return e.code === "Backquote" ? "terminal" : e.code === "Backslash" ? "toggle" : null;
  const byCode: Record<string, PanelTool> = { KeyA: "overview", KeyD: "changes", KeyF: "files", KeyB: "browser" };
  return byCode[e.code] ?? null;
}

export const PANEL_MIN = 320;
export const PANEL_MAX = 1200;
const DEFAULT_WIDTH: Record<PanelTool, number> = {
  overview: 360,
  changes: 560,
  files: 620,
  terminal: 520,
  browser: 640,
};

export const defaultWidth = (tool: PanelTool) => DEFAULT_WIDTH[tool];
export const clampWidth = (w: number) => Math.min(PANEL_MAX, Math.max(PANEL_MIN, Math.round(w)));

/**
 * Each tool's saved width. `saved` is the stored JSON; before T-151 there were two widths, one for
 * Activity and one for the old side panel, which the tools start from.
 */
export function readWidths(
  saved: string | null,
  oldActivity: string | null,
  oldSide: string | null,
): Record<PanelTool, number> {
  let stored: Record<string, unknown> = {};
  try {
    stored = (JSON.parse(saved ?? "{}") as Record<string, unknown>) ?? {};
  } catch {
    // A broken value counts as none.
  }
  const out = {} as Record<PanelTool, number>;
  for (const { id } of PANEL_TOOLS) {
    const own = stored[id];
    const old = Number(id === "overview" ? oldActivity : oldSide);
    out[id] = clampWidth(typeof own === "number" && own > 0 ? own : old > 0 ? old : DEFAULT_WIDTH[id]);
  }
  return out;
}
