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
export const SPLIT_MIN = 0.2;
export const SPLIT_MAX = 0.8;
export const SPLIT_DEFAULT = 0.55;

const DEFAULT_WIDTH: Record<PanelTool, number> = {
  overview: 360,
  changes: 640,
  files: 620,
  terminal: 520,
  browser: 640,
};

export type PanelWidths = Record<PanelTool, number> & { split?: number };

export interface PanelLayout {
  open: boolean;
  tool: PanelTool;
  below: PanelTool | null;
}

export const defaultWidth = (tool: PanelTool) => DEFAULT_WIDTH[tool];
export const clampWidth = (w: number) => Math.min(PANEL_MAX, Math.max(PANEL_MIN, Math.round(w)));

/** Clamps the top half's height share to 20%–80%, falling back to the default for invalid numbers. */
export function clampSplit(share: number): number {
  if (!Number.isFinite(share)) return SPLIT_DEFAULT;
  return Math.round(Math.min(SPLIT_MAX, Math.max(SPLIT_MIN, share)) * 1000) / 1000;
}

/** Reads the saved top-half height share from storage, falling back to `SPLIT_DEFAULT`. */
export function readSplit(saved: string | null): number {
  if (saved === null || saved.trim() === "") return SPLIT_DEFAULT;
  const parsed = Number(saved);
  return Number.isFinite(parsed) && parsed > 0 ? clampSplit(parsed) : SPLIT_DEFAULT;
}

/**
 * Each tool's saved width, plus the optional `"split"` width used while two tools show.
 * `saved` is the stored JSON; before T-151 there were two widths, one for Activity and one
 * for the old side panel, which the tools start from.
 */
export function readWidths(saved: string | null, oldActivity: string | null, oldSide: string | null): PanelWidths {
  let stored: Record<string, unknown> = {};
  try {
    stored = (JSON.parse(saved ?? "{}") as Record<string, unknown>) ?? {};
  } catch {
    // A broken value counts as none.
  }
  const out = {} as PanelWidths;
  for (const { id } of PANEL_TOOLS) {
    const own = stored[id];
    const old = Number(id === "overview" ? oldActivity : oldSide);
    out[id] = clampWidth(typeof own === "number" && own > 0 ? own : old > 0 ? old : DEFAULT_WIDTH[id]);
  }
  if (typeof stored.split === "number" && stored.split > 0) {
    out.split = clampWidth(stored.split);
  }
  return out;
}

/** Width of the panel for the current tool(s): split uses its own width, defaulting to the wider tool. */
export function widthFor(widths: PanelWidths, tool: PanelTool, below: PanelTool | null): number {
  if (below) return widths.split ?? Math.max(defaultWidth(tool), defaultWidth(below));
  return widths[tool];
}

/**
 * Pressing a tool on the rail (or its shortcut): a shown tool is removed (lower closes, upper
 * promotes lower, last hides the panel); a tool not shown replaces the top half and opens the panel.
 */
export function pressRailTool(state: PanelLayout, pressed: PanelTool): PanelLayout {
  if (state.open && state.below === pressed) return { ...state, below: null };
  if (state.open && state.tool === pressed) {
    if (state.below) return { open: true, tool: state.below, below: null };
    return { ...state, open: false };
  }
  return { open: true, tool: pressed, below: state.below };
}

/**
 * Owner action (a file link, Review, an agent row): if the tool is already in the lower half it
 * stays there; otherwise it goes to the top half. Always opens the panel.
 */
export function openTool(state: PanelLayout, target: PanelTool): PanelLayout {
  if (state.below === target) return { ...state, open: true };
  return { open: true, tool: target, below: state.below };
}

/** Places a tool in the top half; choosing the lower half's tool swaps the two halves. */
export function setTopTool(state: PanelLayout, next: PanelTool): PanelLayout {
  if (state.below === next) return { open: true, tool: next, below: state.tool };
  return { open: true, tool: next, below: state.below };
}

/** Places a tool in the lower half; choosing the top half's tool swaps them (or picks another top tool). */
export function setBelowTool(state: PanelLayout, next: PanelTool): PanelLayout {
  if (state.tool === next) {
    const top = state.below ?? (next === "overview" ? "changes" : "overview");
    return { open: true, tool: top, below: next };
  }
  return { open: true, tool: state.tool, below: next };
}

/** Swaps the top and lower halves when both are open. */
export function swapHalves(state: PanelLayout): PanelLayout {
  if (!state.below) return state;
  return { ...state, tool: state.below, below: state.tool };
}

/** Closes the lower half, leaving only the top tool. */
export function closeBelow(state: PanelLayout): PanelLayout {
  return { ...state, below: null };
}
