// Pure helpers for the Terminals dock (T-094): how a log entry is written into an xterm, how the
// dock's height is kept in range, and which task stands for a worker. No React, no xterm.
import type { AgentState, Task } from "./api";
import { isOrchestratorAgent } from "./display";
import type { LogEntry } from "./LiveLog";

const RESET = "\x1b[0m";
const DIM = "\x1b[90m";
const BOLD = "\x1b[1m";
const RED = "\x1b[31m";
const GREEN = "\x1b[32m";

/**
 * One log entry as ANSI text for the output pane, without a trailing newline (the caller joins
 * entries, and a streamed entry can still grow). Tool use is `● Tool detail`; a refusal or failure is
 * red and keeps its word; done is green; plain text stays plain. Usage lines never reach the log.
 */
export function formatLogEntry(entry: Pick<LogEntry, "kind" | "text">): string {
  const text = entry.text.replace(/\r?\n/g, "\r\n");
  switch (entry.kind) {
    case "tool": {
      const space = text.indexOf(" ");
      const tool = space === -1 ? text : text.slice(0, space);
      const detail = space === -1 ? "" : text.slice(space + 1);
      return `${BOLD}● ${tool}${RESET}${detail ? ` ${DIM}${detail}${RESET}` : ""}`;
    }
    case "refused":
    case "failed":
      // The text already says "refused ..." or "failed: ...", so the word is there with the colour.
      return `${RED}✗ ${text}${RESET}`;
    case "done":
      return `${GREEN}✓ Done${RESET}`;
    case "info":
      return `${DIM}${text}${RESET}`;
    default:
      return text;
  }
}

/** The dock's height limits: 120px up to 60% of the window. */
export const DOCK_MIN_HEIGHT = 120;
export const DOCK_MAX_FRACTION = 0.6;
export const DOCK_DEFAULT_HEIGHT = 280;

/** Keeps the dock's height between 120px and 60% of the window (never below 120). */
export function clampDockHeight(height: number, windowHeight: number): number {
  const max = Math.max(DOCK_MIN_HEIGHT, Math.floor(windowHeight * DOCK_MAX_FRACTION));
  const h = Number.isFinite(height) ? height : DOCK_DEFAULT_HEIGHT;
  return Math.min(max, Math.max(DOCK_MIN_HEIGHT, Math.round(h)));
}

export interface DockWorker {
  agent: AgentState;
  /** The task the pane shows and Take over acts on. */
  task: Task;
}

/** Tasks that are being worked on, ahead of finished and waiting ones when picking a worker's task. */
const LIVE_TASK: Task["status"][] = ["blocked", "running", "review"];

function updatedMs(task: Task): number {
  const t = typeof task.updatedAt === "number" ? task.updatedAt : Date.parse(task.updatedAt);
  return Number.isFinite(t) ? t : 0;
}

/**
 * The workers of a job with the task each one stands for: its current task, else the live task it
 * was given, else its latest one. The orchestrator and agents with no task are left out.
 */
export function dockWorkers(agents: AgentState[], tasks: Task[]): DockWorker[] {
  const workers: DockWorker[] = [];
  for (const agent of agents) {
    if (isOrchestratorAgent(agent)) continue;
    const own = tasks.filter((t) => t.assigneeId === agent.id);
    const task =
      own.find((t) => t.id === agent.currentTaskId) ??
      own
        .slice()
        .sort(
          (a, b) =>
            Number(LIVE_TASK.includes(b.status)) - Number(LIVE_TASK.includes(a.status)) || updatedMs(b) - updatedMs(a),
        )[0];
    if (task) workers.push({ agent, task });
  }
  return workers;
}

export type WorkerState = "working" | "blocked" | "done" | "failed" | "cancelled" | "held" | "review" | "queued";

/** What the worker's card says. Held wins: the owner has the worker, whatever the task was doing. */
export function workerState(task: Task): WorkerState {
  if (task.held) return "held";
  switch (task.status) {
    case "running":
      return "working";
    case "blocked":
      return "blocked";
    case "done":
      return "done";
    case "failed":
      return "failed";
    case "cancelled":
      return "cancelled";
    case "review":
      return "review";
    case "queued":
      return "queued";
  }
}

/** Take over only makes sense while the worker runs (or waits on the owner) and is a process the hub can hold. */
export function canTakeOver(task: Task): boolean {
  return task.takeoverable === true && !task.held && (task.status === "running" || task.status === "blocked");
}

/** The last folder of a path, for "Your shell in <folder>". */
export function folderName(path: string | null): string {
  if (!path) return "its folder";
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
}
