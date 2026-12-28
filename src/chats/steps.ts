// The words for an agent's tool steps: "Reading client.ts" while one runs, "Read client.ts" after, and
// the one line that names a group of them (T-207). Every provider sends the same steps, so Claude, Codex,
// Qwen and Gemini look the same. Used by the chat's WorkLine and the panel's ChatStepsSection. No React,
// so tests can run it.
import type { LiveItem } from "./liveRuns";
import type { WorkItem } from "./replyGroups";
import type { IconName } from "../ui/icons";

type Kind = "read" | "edit" | "command" | "search" | "web" | "task" | "other";

/** First match wins: "TodoWrite" is a task update, not an edit. */
const KINDS: [kind: Kind, words: string[]][] = [
  ["task", ["job", "task", "todo", "update_steps", "update_focus"]],
  ["edit", ["edit", "write", "patch", "replace", "file_change"]],
  ["read", ["read", "view", "open"]],
  ["command", ["bash", "command", "shell", "exec", "run"]],
  ["search", ["grep", "search", "glob", "find", "list"]],
  ["web", ["web", "fetch", "browse"]],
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
  const d = detail
    .trim()
    .replace(/\s+/g, " ")
    // The folder change agents put before a command would hide the command itself.
    .replace(/^cd ("[^"]*"|'[^']*'|\S+) ?(&&|;) ?/, "");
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

type Step = Extract<WorkItem, { kind: "step" }>;

/** One step as an opened work line lists it: its icon, a verb and all of what it worked on. */
export function stepRow(s: Step): { icon: IconName; verb: string; detail: string } {
  const kind = kindOf(s.tool);
  const verb = s.denied ? "Denied" : (s.running ? PRESENT : PAST)[kind];
  return { icon: ICONS[kind], verb, detail: s.detail.trim() || (kind === "other" ? shortToolName(s.tool) : "") };
}

/** "Read Badge.tsx, store.ts and 1 more, ran npm test": the finished steps of a work line by name, since
 * a bare count says nothing (T-207). Kinds stay in the order they first came; a repeated name counts once. */
export function workTitle(steps: readonly Step[]): string {
  const groups = new Map<string, { kind: Kind; names: Set<string> }>();
  for (const s of steps) {
    const kind = kindOf(s.tool);
    const verb = s.denied ? "Denied" : PAST[kind];
    const group = groups.get(verb) ?? { kind: s.denied ? "other" : kind, names: new Set() };
    group.names.add(shortDetail(kind, s.tool, s.detail));
    groups.set(verb, group);
  }
  const text = [...groups]
    .map(([verb, { kind, names }]) => {
      const all = [...names].filter(Boolean);
      // One command can fill the line; a file name can't. Task updates have no name worth showing.
      const shown = kind === "task" ? [] : all.slice(0, kind === "command" ? 1 : 2);
      const more = kind === "task" ? 0 : all.length - shown.length;
      const list = more > 0 ? `${shown.join(", ")} and ${more} more` : shown.join(" and ");
      if (list) return `${verb.toLowerCase()} ${list}`;
      return kind === "command" ? "ran a command" : verb === "Denied" ? "denied a step" : verb.toLowerCase();
    })
    .join(", ");
  return text.charAt(0).toUpperCase() + text.slice(1);
}
