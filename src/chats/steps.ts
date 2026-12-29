// The words for an agent's tool steps: its own summary of a command when it gave one, else "Reading
// client.ts" while one runs and "Read client.ts" after; and the count of a group of them (T-207). Every provider sends the same steps, so Claude, Codex,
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
  if (kind === "task") return "";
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

/** Plain-English step labels for hub extension tools (T-211). */
function extensionStep(
  tool: string,
  detail: string,
  state?: "running" | "denied",
): { icon: IconName; text: string } | null {
  const lower = tool.toLowerCase();
  if (lower.endsWith("hub_find_extensions")) {
    const q = detail.trim().replace(/^["']|["']$/g, "");
    if (state === "denied")
      return { icon: "search", text: q ? `Denied searching extensions for "${q}"` : "Denied searching extensions" };
    const verb = state === "running" ? "Searching" : "Searched";
    return { icon: "search", text: q ? `${verb} extensions for "${q}"` : `${verb} extensions` };
  }
  if (lower.endsWith("hub_suggest_extension")) {
    if (state === "denied") return { icon: "extensions", text: "Denied suggesting an extension" };
    return { icon: "extensions", text: state === "running" ? "Suggesting an extension" : "Suggested an extension" };
  }
  return null;
}

/** What the agent is doing now: the step it is running, which is the newest item while nothing came
 * after it. A step followed by text or thinking has ended, so it isn't named any more (T-116). */
export function currentActivity(items: LiveItem[]): { icon: IconName; text: string } | null {
  const it = items[items.length - 1];
  if (it?.kind !== "tool") return null;
  const ext = extensionStep(it.tool, it.detail, "running");
  if (ext) return ext;
  const kind = kindOf(it.tool);
  if (it.summary) return { icon: ICONS[kind], text: it.summary };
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

/** A tool step as a short line: "Read client.ts", "Ran npm test", or the agent's own summary of a command.
 * Used by WorkLine and the panel's ChatStepsSection (T-072). A step that is still running or waiting for
 * an answer isn't said to have happened, and nor is a denied one (T-140). */
export function stepLine(
  s: { tool: string; detail: string; summary?: string },
  state?: "running" | "denied",
): { icon: IconName; text: string } {
  const ext = extensionStep(s.tool, s.detail, state);
  if (ext) return ext;
  const kind = kindOf(s.tool);
  const what = s.summary ?? shortDetail(kind, s.tool, s.detail);
  if (state === "denied") return { icon: ICONS[kind], text: `Denied ${what || shortToolName(s.tool)}`.trim() };
  if (s.summary) return { icon: ICONS[kind], text: s.summary };
  if (kind === "command" && !what)
    return { icon: ICONS[kind], text: `${state === "running" ? "Running" : "Ran"} a command` };
  return { icon: ICONS[kind], text: `${(state === "running" ? PRESENT : PAST)[kind]} ${what}`.trim() };
}

type Step = Extract<WorkItem, { kind: "step" }>;
type Thought = Extract<WorkItem, { kind: "thought" }>;

/** The thoughts a step of a work line opens to: what the agent made of it, which is the thinking right
 * after it. Steps that ran together share the one after them; steps with none after them get the
 * thinking before them. Ended thoughts without text are left out. Called by WorkLine. */
export function thoughtsOf(items: readonly WorkItem[], at: number): Thought[] {
  const run = (from: number, by: 1 | -1) => {
    let i = from + by;
    while (items[i]?.kind === "step") i += by;
    const found: Thought[] = [];
    for (let it = items[i]; it?.kind === "thought"; it = items[(i += by)])
      if (it.live || it.text.trim()) found.push(it);
    return by === 1 ? found : found.reverse();
  };
  const after = run(at, 1);
  return after.length > 0 ? after : run(at, -1);
}

/** "5 steps, 1 failed": a closed work line. What the steps were shows once it opens. */
export function workCount(steps: readonly Step[]): string {
  const denied = steps.filter((s) => s.denied).length;
  const failed = steps.filter((s) => s.failed && !s.denied).length;
  return [
    `${steps.length} ${steps.length === 1 ? "step" : "steps"}`,
    failed > 0 && `${failed} failed`,
    denied > 0 && `${denied} denied`,
  ]
    .filter(Boolean)
    .join(", ");
}
