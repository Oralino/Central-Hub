// Live activity row (T-056): what the agent is doing right now ("Editing DESIGN.md") while a reply
// runs, and a "Worked for 45s · Ran 2 commands" line when it ends. Used by ChatView; the data is the
// tool_use items liveRuns already keeps (all providers send them), so Claude, Codex, Qwen and Gemini
// look the same. Tool steps stay hidden in the transcript (T-026); this is the compact view.
import { useEffect, useState } from "react";
import type { LiveItem } from "../chats/liveRuns";
import { Button, Icon, Spinner, type IconName } from "../ui";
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

/** What the agent is doing now: the step it is running, which is the newest item while nothing came
 * after it. A step followed by text or thinking has ended, so it isn't named any more (T-116). */
export function currentActivity(items: LiveItem[]): { icon: IconName; text: string } | null {
  const it = items[items.length - 1];
  if (it?.kind !== "tool") return null;
  const kind = kindOf(it.tool);
  return { icon: ICONS[kind], text: `${PRESENT[kind]} ${shortDetail(kind, it.tool, it.detail)}`.trim() };
}

/** The items since the owner's last message: the reply in progress. */
function currentTurn(items: LiveItem[]): LiveItem[] {
  for (let i = items.length - 1; i >= 0; i--) if (items[i].kind === "user") return items.slice(i + 1);
  return items;
}

/** The thought the agent is in right now, if any: the newest item, still open (T-116). Its text may
 * be empty: the summary of a thought arrives after it starts, or never. */
export function liveThought(items: LiveItem[]): Extract<LiveItem, { kind: "thinking" }> | null {
  const it = items[items.length - 1];
  return it?.kind === "thinking" && it.endedAt === null ? it : null;
}

const PAST: Record<Kind, string> = {
  read: "Read",
  edit: "Edited",
  command: "Ran",
  search: "Searched",
  web: "Fetched",
  task: "Updated tasks",
  other: "Used",
};

/** What a folded section counts its steps as (T-119): "2 commands · 1 file". */
const NOUN: Record<Kind, [string, string]> = {
  read: ["file", "files"],
  edit: ["edit", "edits"],
  command: ["command", "commands"],
  search: ["search", "searches"],
  web: ["web fetch", "web fetches"],
  task: ["task update", "task updates"],
  other: ["other step", "other steps"],
};

/** A step as a row of the reply's fold (T-116): "Running npm test" while it runs, "Ran npm test" after.
 * The detail is whole, line breaks kept: the fold shows its first line and opens to the rest. */
export function foldStepLine(
  tool: string,
  detail: string,
  running: boolean,
  denied = false,
): { icon: IconName; verb: string; detail: string; noun: [string, string] } {
  const kind = kindOf(tool);
  const whole = detail.trim() || (kind === "other" ? shortToolName(tool) : "");
  if (denied) return { icon: ICONS[kind], verb: "Denied", detail: whole, noun: ["denied step", "denied steps"] };
  return { icon: ICONS[kind], verb: (running ? PRESENT : PAST)[kind], detail: whole, noun: NOUN[kind] };
}

/** A tool step as a short line: "npm test", "Read client.ts" (T-072 context panel, ChatStepsSection).
 * A step that is still running or waiting for an answer isn't said to have happened, and nor is a
 * denied one (T-140). */
export function stepLine(tool: string, detail: string, state?: "running" | "denied"): { icon: IconName; text: string } {
  const kind = kindOf(tool);
  const d = shortDetail(kind, tool, detail) || (kind === "other" ? shortToolName(tool) : "");
  const verb = kind === "read" || kind === "edit" ? (state === "running" ? PRESENT : PAST)[kind] : "";
  const text = state === "denied" ? `Denied ${d}` : `${verb} ${d || shortToolName(tool)}`;
  return { icon: ICONS[kind], text: text.trim() };
}

/** "Edited 1 file · Ran 2 commands" for the tool steps since the last user message. */
export function summarizeSteps(items: LiveItem[]): string {
  const n: Record<Kind, number> = { read: 0, edit: 0, command: 0, search: 0, web: 0, task: 0, other: 0 };
  for (let i = items.length - 1; i >= 0 && items[i].kind !== "user"; i--) {
    const it = items[i];
    if (it.kind === "tool" && !it.denied) n[kindOf(it.tool)]++;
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

/** Steps a reply takes before the Working row offers "Jump to steps" (T-119, owner 2026-12-15). */
const JUMP_AFTER_STEPS = 5;

/** Spinner, what the agent is doing (thinking, a step, waiting for an answer), elapsed time and RAM,
 * above the composer while a reply runs. While it thinks, the newest lines of the thought show
 * under it (T-116): the reply's fold may have scrolled out of view, so this is where the owner looks. */
export function WorkingIndicator({
  startedAt,
  items,
  runId,
  waiting = false,
  onShowSteps,
  foldOpen = false,
}: {
  startedAt: number;
  items: LiveItem[];
  /** Shows the RAM of the reply's processes when it has any (T-063). */
  runId?: string;
  /** A question or permission request in this chat waits for the owner. */
  waiting?: boolean;
  /** Scrolls to the top of the reply's fold. */
  onShowSteps?: () => void;
  /** The reply's fold is open. Folded, its header sits right above this row and opens it itself (T-119). */
  foldOpen?: boolean;
}) {
  const [now, setNow] = useState(Date.now());
  const ram = chatRam(useRamNow(), runId ?? "");
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.max(0, Math.floor((now - startedAt) / 1000));
  const thought = waiting ? null : liveThought(items);
  const activity = waiting || thought ? null : currentActivity(items);
  const label = waiting ? "Waiting for your answer" : thought ? "Thinking…" : "Working…";
  const peek = thought?.text.trim();
  // "Jump to steps" once the reply has taken a few steps, and only while its fold is open (T-119).
  const stepsTaken = currentTurn(items).filter((it) => it.kind === "tool").length;
  const showJump = foldOpen && stepsTaken >= JUMP_AFTER_STEPS;
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <p className="flex min-w-0 items-center gap-2 text-[12px] text-text-muted" role="status">
        <Spinner />
        <span className={`shrink-0 ${thought || waiting ? "text-text-secondary" : ""}`}>{label}</span>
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
      {peek && (
        // The newest two lines of the thought; the start of a long one scrolls off the top. Not in
        // the status text, so a screen reader hears "Thinking…" once, not every word.
        <div
          aria-hidden="true"
          className="ml-[5px] flex max-h-10 flex-col-reverse overflow-hidden border-l border-line-strong pl-3.5 text-[13px] leading-5 whitespace-pre-wrap text-text-muted"
        >
          <div>{peek}</div>
        </div>
      )}
      {onShowSteps && showJump && (
        <Button variant="ghost" size="sm" icon="chev-u" className="self-start" onClick={onShowSteps}>
          Jump to steps
        </Button>
      )}
    </div>
  );
}
