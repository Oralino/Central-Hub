// Small shared pieces for the Extensions screen: the source chip and the search highlight.
// Used by the rows, their details and the backups dialog.
import type { ReactNode } from "react";
import type { Tool } from "./api";
import { TOOL_LABEL } from "./list";
import { ProviderChip, type Provider } from "../ui";

/** The logo that stands for a tool. */
export const toolProvider = (tool: Tool): Provider => (tool === "claudeAi" ? "claude" : tool);

export function SourceChip({ tool }: { tool: Tool }) {
  return <ProviderChip provider={toolProvider(tool)}>{TOOL_LABEL[tool]}</ProviderChip>;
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
      <mark key={at} className="rounded-xs bg-line-strong text-text">
        {text.slice(at, at + needle.length)}
      </mark>,
    );
    pos = at + needle.length;
  }
  if (pos < text.length) out.push(text.slice(pos));
  return out;
}
