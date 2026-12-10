// Small shared pieces for the Extensions screen: labels, source chip, status dot, match
// highlight and button classes. Used by the list, details panel and dialogs.
import type { ReactNode } from "react";
import { IconBolt, IconCloud, IconPlug, IconPuzzle, IconRobot } from "@tabler/icons-react";
import type { Kind, Tool } from "./api";

export const KIND_LABEL: Record<Kind, string> = {
  mcp: "MCP server",
  plugin: "Plugin",
  skill: "Skill",
  agent: "Agent",
  connector: "Connector",
};

export const TOOL_LABEL: Record<Tool, string> = {
  claudeCode: "Claude Code",
  antigravity: "Antigravity",
  codex: "Codex",
  claudeAi: "claude.ai",
};

const TOOL_CHIP: Record<Tool, string> = {
  claudeCode: "text-claude bg-claude-bg",
  antigravity: "text-agy bg-agy-bg",
  codex: "text-codex bg-codex-bg",
  claudeAi: "text-accent bg-accent/12",
};

export const BTN_SECONDARY =
  "rounded-lg border border-line-strong px-3 py-1 text-fg hover:bg-hover disabled:opacity-50";
export const BTN_PRIMARY = "rounded-lg bg-primary px-3 py-1 text-on-primary disabled:opacity-50";
export const INPUT =
  "w-full rounded-lg border border-line-strong bg-page px-2 py-1 text-fg placeholder:text-fg-muted";

export function KindIcon({ kind }: { kind: Kind }) {
  const p = { size: 16, "aria-hidden": true as const, className: "shrink-0 text-fg-2" };
  switch (kind) {
    case "mcp":
      return <IconPlug {...p} />;
    case "plugin":
      return <IconPuzzle {...p} />;
    case "skill":
      return <IconBolt {...p} />;
    case "agent":
      return <IconRobot {...p} />;
    case "connector":
      return <IconCloud {...p} />;
  }
}

export function SourceChip({ tool }: { tool: Tool }) {
  return (
    <span className={`shrink-0 rounded-md px-1.5 py-px text-[11px] ${TOOL_CHIP[tool]}`}>{TOOL_LABEL[tool]}</span>
  );
}

// Status is a dot plus text, never colour alone.
export function StatusDot({ enabled }: { enabled: boolean }) {
  return (
    <span className="flex shrink-0 items-center gap-1 text-[11px] text-fg-2">
      <span className={`size-[7px] rounded-full ${enabled ? "bg-success" : "bg-fg-muted"}`} aria-hidden="true" />
      {enabled ? "On" : "Off"}
    </span>
  );
}

// Wraps case-insensitive matches of `q` in <mark>. Text stays text; React escapes it.
export function Highlight({ text, q }: { text: string; q: string }): ReactNode {
  const needle = q.trim().toLowerCase();
  if (!needle) return text;
  const lower = text.toLowerCase();
  const out: ReactNode[] = [];
  let pos = 0;
  for (let at = lower.indexOf(needle); at >= 0; at = lower.indexOf(needle, pos)) {
    if (at > pos) out.push(text.slice(pos, at));
    out.push(
      <mark key={at} className="rounded-sm bg-warning-bg text-fg">
        {text.slice(at, at + needle.length)}
      </mark>,
    );
    pos = at + needle.length;
  }
  if (pos < text.length) out.push(text.slice(pos));
  return out;
}
