// Small shared pieces for the Extensions screen: labels, source chip, status dot, match
// highlight. Used by the list, details panel and dialogs.
import type { ReactNode } from "react";
import type { Kind, Tool } from "./api";
import { Icon, ProviderChip, StatusDot as Dot } from "../ui";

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

export function KindIcon({ kind }: { kind: Kind }) {
  const p = { size: 16, "aria-hidden": true as const, className: "shrink-0 text-text-secondary" };
  switch (kind) {
    case "mcp":
      return <Icon name="plug" {...p} />;
    case "plugin":
      return <Icon name="extensions" {...p} />;
    case "skill":
      return <Icon name="bolt" {...p} />;
    case "agent":
      return <Icon name="robot" {...p} />;
    case "connector":
      return <Icon name="cloud" {...p} />;
  }
}

export function SourceChip({ tool }: { tool: Tool }) {
  return (
    <ProviderChip provider={tool === "claudeAi" ? "claude" : tool}>{TOOL_LABEL[tool]}</ProviderChip>
  );
}

// Status is a dot plus text, never colour alone.
export function StatusDot({ enabled }: { enabled: boolean }) {
  return (
    <span className="shrink-0">
      <Dot status={enabled ? "done" : "idle"} label={enabled ? "On" : "Off"} />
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
      <mark key={at} className="rounded-sm bg-warning-tint text-text">
        {text.slice(at, at + needle.length)}
      </mark>,
    );
    pos = at + needle.length;
  }
  if (pos < text.length) out.push(text.slice(pos));
  return out;
}
