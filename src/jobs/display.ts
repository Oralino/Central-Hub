// How jobs, tasks and agents are shown: status words, dots and the task counts used by the
// job list, the metric cards and the board. Pure functions, shared by the Jobs screen,
// the chat's job card and Home.
import type { Status, Tone } from "../ui";
import { toTimestampMs } from "../lib/time";
import type { AgentState, AgentStatus, Job, JobStatus, Task, TaskStatus } from "./api";

export function jobStatusBadge(status: JobStatus): { label: string; tone: Tone; dot: Status } {
  switch (status) {
    case "running":
      return { label: "Running", tone: "accent", dot: "running" };
    case "blocked":
      return { label: "Blocked", tone: "warning", dot: "blocked" };
    case "pending":
      return { label: "Pending", tone: "neutral", dot: "queued" };
    case "completed":
      return { label: "Done", tone: "success", dot: "done" };
    case "failed":
      return { label: "Failed", tone: "danger", dot: "failed" };
    case "cancelled":
      return { label: "Cancelled", tone: "danger", dot: "failed" };
  }
}

export function agentStatusDot(status: AgentStatus): { label: string; status: Status } {
  switch (status) {
    case "running":
      return { label: "Running", status: "running" };
    case "done":
      return { label: "Done", status: "done" };
    case "failed":
      return { label: "Failed", status: "failed" };
    case "cancelled":
      return { label: "Stopped", status: "failed" };
    case "idle":
      return { label: "Idle", status: "idle" };
  }
}

/** The StatusDot for a task: a queued task is grey, the rest match their word. */
export const TASK_DOT: Record<TaskStatus, Status> = {
  queued: "queued",
  running: "running",
  review: "review",
  done: "done",
  failed: "failed",
  cancelled: "failed",
  blocked: "blocked",
};

/** A blocked job is still live: its workers wait for the owner. */
export function isJobActive(job: Pick<Job, "status">): boolean {
  return job.status === "running" || job.status === "pending" || job.status === "blocked";
}

export function isOrchestratorAgent(agent: Pick<AgentState, "id">): boolean {
  const id = agent.id.toLowerCase();
  return id === "orchestrator" || id === "orch";
}

export type TaskBuckets = Record<TaskStatus, Task[]>;

export function bucketTasks(tasks: Task[]): TaskBuckets {
  const buckets: TaskBuckets = {
    queued: [],
    running: [],
    review: [],
    done: [],
    failed: [],
    cancelled: [],
    blocked: [],
  };
  for (const task of tasks) buckets[task.status].push(task);
  return buckets;
}

/** Order of task segments in a job's progress strip: finished work first. */
export const TASK_STATUS_ORDER: TaskStatus[] = [
  "done",
  "running",
  "review",
  "blocked",
  "failed",
  "cancelled",
  "queued",
];

/** Why a blocked job or task waits, in one line for lists; null when it is not blocked. */
export function blockedReason(item: Pick<Job, "status" | "blocked">): string | null {
  return item.status === "blocked" ? item.blocked?.reason || "Waiting for you." : null;
}

/** When the job started and when it ended (or now, while it runs), in Unix milliseconds. */
export function jobSpan(job: Job, nowMs = Date.now()): { startMs: number; endMs: number } {
  const startMs = toTimestampMs(job.createdAt) || nowMs;
  const endMs = isJobActive(job) ? nowMs : Math.max(startMs, toTimestampMs(job.updatedAt));
  return { startMs, endMs };
}

export function upsertJob(list: Job[], incoming: Job): Job[] {
  const index = list.findIndex((j) => j.id === incoming.id);
  if (index === -1) return [incoming, ...list];
  const next = list.slice();
  next[index] = incoming;
  return next;
}
