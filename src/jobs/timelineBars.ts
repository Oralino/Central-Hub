// When each task's agent worked, and where its bar goes in the Activity timeline (T-175).
// Used by JobTimeline and, for the time on a card, TaskBoard.
import { toTimestampMs } from "../lib/time.ts";
import type { Task } from "./api";

/**
 * When the agent stopped working on `task`. `updatedAt` alone is too late: review, merge and Finish move it.
 * A task saved without `endedAt` therefore ends at the latest when its agent got the next one, because an
 * agent works on one task at a time. `tasks` are all tasks of the job.
 */
export function taskEndMs(task: Task, tasks: Task[], nowMs: number): number {
  const from = toTimestampMs(task.createdAt);
  if (task.status === "running") return Math.max(from, nowMs);
  const ended = toTimestampMs(task.endedAt);
  if (ended) return Math.max(from, ended);
  let end = task.status === "blocked" ? nowMs : toTimestampMs(task.updatedAt);
  for (const other of tasks.slice(tasks.indexOf(task) + 1)) {
    if (other.assigneeId === task.assigneeId) end = Math.min(end, toTimestampMs(other.createdAt) || end);
  }
  return Math.max(from, end);
}

/**
 * Places one row's bars, in percent of the axis, so that none covers another. Each is at least `minPct` wide;
 * a bar that needs the room moves the ones after it along, and the axis' end pushes them back.
 * `spans` are in order of their start.
 */
export function placeBars(
  spans: { fromPct: number; toPct: number }[],
  minPct: number,
): { leftPct: number; widthPct: number }[] {
  const min = Math.min(minPct, 100 / Math.max(1, spans.length));
  let edge = 0;
  const bars = spans.map(({ fromPct, toPct }, i) => {
    const next = spans[i + 1]?.fromPct ?? 100;
    const left = Math.max(edge, fromPct);
    edge = Math.max(left + min, Math.min(toPct, next));
    return { left, right: edge };
  });
  let limit = 100;
  for (const bar of [...bars].reverse()) {
    bar.right = Math.min(bar.right, limit);
    bar.left = Math.max(0, Math.min(bar.left, bar.right - min));
    limit = bar.left;
  }
  return bars.map(({ left, right }) => ({ leftPct: left, widthPct: right - left }));
}
