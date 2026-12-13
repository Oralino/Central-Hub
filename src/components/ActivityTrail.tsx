// Live activity row (T-056): what the agent is doing right now ("Editing DESIGN.md") while a reply
// runs, and a "Worked for 45s · Ran 2 commands" line when it ends. Used by ChatView; the data is the
// tool_use items liveRuns already keeps (all providers send them), so Claude, Codex, Qwen and Gemini
// look the same. Tool steps stay hidden in the transcript (T-026); this is the compact view.
import { useEffect, useState } from "react";
import type { LiveItem } from "../chats/liveRuns";
import { formatElapsed } from "../lib/format";
import { Icon, Spinner, type IconName } from "../ui";
import { formatMb } from "../lib/format";
import { chatRam, useRamNow } from "../ram/useRam";

type Kind = "read" | "edit" | "command" | "search" | "web" | "task" | "other";

const KINDS: [kind: Kind, words: string[]][] = [
  ["edit", ["edit", "write", "patch", "replace"]],
  ["read", ["read", "view", "open"]],
  ["command", ["bash", "command", "shell", "exec", "run"]],
  ["search", ["grep", "search", "glob", "find", "list"]],
  ["web", ["web", "fetch", "browse"]],
  ["task", ["job", "task", "todo"]],
];

function kindOf(tool: string): Kind {
  const name = tool.toLowerCase();
  return KINDS.find(([, words]) => words.some((w) => name.includes(w)))?.[0] ?? "other";
}

const ICONS: Record<Kind, IconName> = {
  read: "file",
  edit: "file",
  command: "terminal",
  search: "search",
  web: "cloud",
  task: "jobs",
  other: "tool",
};

const PRESENT: Record<Kind, string> = {
  read: "Reading",
  edit: "Editing",
  command: "Running",
  search: "Searching",
  web: "Fetching",
  task: "Updating tasks",
  other: "Using",
};

/** "mcp__team-progress__progress" becomes "progress". */
function shortToolName(tool: string): string {
  return tool.split("__").filter(Boolean).pop() ?? tool;
}

/** Last path segment of a file path, or a command cut to a short line. */
function shortDetail(kind: Kind, tool: string, detail: string): string {
  const d = detail.trim().replace(/\s+/g, " ");
  if (!d) return kind === "other" ? shortToolName(tool) : "";
  if (kind === "read" || kind === "edit") return d.split(/[\\/]/).filter(Boolean).pop() ?? d;
  const cut = d.length > 48 ? `${d.slice(0, 47)}…` : d;
  return kind === "other" ? `${shortToolName(tool)} ${cut}` : cut;
}

/** What the agent is doing now, from the newest tool step of the current reply (null before any). */
export function currentActivity(items: LiveItem[]): { icon: IconName; text: string } | null {
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "user") return null;
    if (it.kind === "tool") {
      const kind = kindOf(it.tool);
      return { icon: ICONS[kind], text: `${PRESENT[kind]} ${shortDetail(kind, it.tool, it.detail)}`.trim() };
    }
  }
  return null;
}

/** A finished tool step as a short line: "npm test", "Read client.ts" (T-072 context panel). */
export function stepLine(tool: string, detail: string): { icon: IconName; text: string } {
  const kind = kindOf(tool);
  const d = shortDetail(kind, tool, detail);
  const text = kind === "read" ? `Read ${d}` : kind === "edit" ? `Edited ${d}` : d || shortToolName(tool);
  return { icon: ICONS[kind], text: text.trim() };
}

/** "Edited 1 file · Ran 2 commands" for the tool steps since the last user message. */
export function summarizeSteps(items: LiveItem[]): string {
  const n: Record<Kind, number> = { read: 0, edit: 0, command: 0, search: 0, web: 0, task: 0, other: 0 };
  for (let i = items.length - 1; i >= 0 && items[i].kind !== "user"; i--) {
    const it = items[i];
    if (it.kind === "tool") n[kindOf(it.tool)]++;
  }
  const plural = (c: number, one: string, many: string) => `${c} ${c === 1 ? one : many}`;
  const parts: string[] = [];
  if (n.edit) parts.push(`Edited ${plural(n.edit, "file", "files")}`);
  if (n.read) parts.push(`Read ${plural(n.read, "file", "files")}`);
  if (n.command) parts.push(`Ran ${plural(n.command, "command", "commands")}`);
  if (n.search) parts.push(`${plural(n.search, "search", "searches")}`);
  if (n.web) parts.push(`${plural(n.web, "web fetch", "web fetches")}`);
  if (n.task) parts.push(`Updated tasks`);
  if (n.other) parts.push(`${plural(n.other, "other step", "other steps")}`);
  return parts.join(" · ");
}

/** Spinner, "Working…", elapsed time and the current step, above the composer while a reply runs. */
export function WorkingIndicator({
  startedAt,
  items,
  runId,
}: {
  startedAt: number;
  items: LiveItem[];
  /** Shows the RAM of the reply's processes when it has any (T-063). */
  runId?: string;
}) {
  const [now, setNow] = useState(Date.now());
  const ram = chatRam(useRamNow(), runId ?? "");
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.max(0, Math.floor((now - startedAt) / 1000));
  const activity = currentActivity(items);
  return (
    <p className="flex min-w-0 items-center gap-2 text-[12px] text-text-muted" role="status">
      <Spinner />
      <span className="shrink-0">Working…</span>
      <span className="shrink-0 font-mono text-[11px] tabular-nums">
        {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
      </span>
      {activity && (
        <>
          <span aria-hidden="true" className="shrink-0 text-text-tertiary">
            ·
          </span>
          <Icon name={activity.icon} size={12} className="shrink-0" />
          <span className="min-w-0 truncate font-mono text-[11px]">{activity.text}</span>
        </>
      )}
      {ram?.running && ram.mb > 0 && (
        <span
          className="ml-auto flex shrink-0 items-center gap-1.5 font-mono text-[11px] tabular-nums"
          aria-label={`This reply's agent uses ${formatMb(ram.mb)} of RAM`}
        >
          <Icon name="cpu" size={12} />
          {formatMb(ram.mb)}
        </span>
      )}
    </p>
  );
}

/** "Worked for 45s · Ran 2 commands · peak 351 MB RAM" left in the chat after a reply ends. */
export function WorkedLine({ seconds, summary, peakMb }: { seconds: number; summary: string; peakMb?: number }) {
  return (
    <p className="flex items-center gap-2 text-[12px] text-text-tertiary">
      <Icon name="check" size={12} />
      <span>Worked for {formatElapsed(seconds)}</span>
      {summary && <span className="font-mono text-[11px]">· {summary}</span>}
      {peakMb ? <span className="font-mono text-[11px]">· peak {formatMb(peakMb)} RAM</span> : null}
    </p>
  );
}
