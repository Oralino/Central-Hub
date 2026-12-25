// How jobs, tasks and agents are shown: status words, dots and the task counts used by the
// job list, the metric cards and the board. Pure functions, shared by the Jobs screen,
// the chat's job card and Home.
import type { Status, Tone } from "../ui";
import { toTimestampMs } from "../lib/time";
import type { AgentState, AgentStatus, BlockKind, Blocked, Job, JobStatus, Task, TaskStatus } from "./api";

/** The blocks that mean "your team asks for review or QA": the two prompts and the round limit. */
export type GateBlockKind = "reviewPending" | "qaPending" | "reviewCap";

export const isGateBlockKind = (kind: BlockKind | null | undefined): kind is GateBlockKind =>
  kind === "reviewPending" || kind === "qaPending" || kind === "reviewCap";

/** A review or QA prompt (not the round limit), which has Run and Skip actions of its own. */
export const isGatePromptKind = (kind: BlockKind | null | undefined): kind is "reviewPending" | "qaPending" =>
  kind === "reviewPending" || kind === "qaPending";

/** The block of a job that waits on the review and QA gate; null for any other state. */
export function gateBlock(job: Pick<Job, "status" | "blocked">): (Blocked & { kind: GateBlockKind }) | null {
  const b = job.status === "blocked" ? job.blocked : null;
  return b && isGateBlockKind(b.kind) ? (b as Blocked & { kind: GateBlockKind }) : null;
}

/** The reason of a failed QA run starts with these words (`gate_block` in the core). */
export const QA_FAILED_PREFIX = "QA failed";

/** Added once to the reason of a job loaded after the hub closed (`BLOCKED_RESTART_NOTE` in the core). */
export const BLOCKED_RESTART_TEXT = "The hub closed, so the agent stopped";

/** The job was loaded after a restart: its agents are gone, so Run and Skip would be refused. */
export const isRestartedBlock = (blocked: Pick<Blocked, "reason"> | null | undefined): boolean =>
  !!blocked && blocked.reason.includes(BLOCKED_RESTART_TEXT);

/** What a gate block waits for, in a word or two: "review", "QA", "QA failed" or "round limit". */
export function gateWaitLabel(blocked: Pick<Blocked, "kind" | "reason">): string {
  if (blocked.kind === "reviewCap") return "round limit";
  if (blocked.kind === "qaPending") return blocked.reason.startsWith(QA_FAILED_PREFIX) ? "QA failed" : "QA";
  return "review";
}

/**
 * The badge of a job. A job blocked on the review or QA gate is "Waiting for you" (amber, pause icon):
 * only the owner can move it. Any other block keeps the word "Blocked".
 */
export function jobStatusBadge(
  status: JobStatus,
  blockKind?: BlockKind | null,
): { label: string; tone: Tone; dot: Status } {
  switch (status) {
    case "running":
      return { label: "Running", tone: "accent", dot: "running" };
    case "blocked":
      return { label: isGateBlockKind(blockKind) ? "Waiting for you" : "Blocked", tone: "warning", dot: "blocked" };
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

/** The error of a job its owner cancelled (`OWNER_CANCEL` in the core); any other text says what stopped it. */
export const OWNER_CANCEL_TEXT = "Cancelled by user";

/** The id of the terminal that is the owner's shell in a held task's folder (T-094). */
export const heldShellKey = (jobId: string, taskId: string) => `dock:${jobId}:${taskId}`;

/** Take over only makes sense while the agent runs (or waits on the owner) and is a process the hub can hold. */
export function canTakeOver(task: Task): boolean {
  return task.takeoverable === true && !task.held && (task.status === "running" || task.status === "blocked");
}

/** The last folder of a path, for "Your shell in <folder>". */
export function folderName(path: string | null): string {
  if (!path) return "its folder";
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts[parts.length - 1] ?? path;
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

/** The job-list line of a blocked job: "Waiting for you - review", else "Blocked: <reason>"; null when not blocked. */
export function blockedSummary(job: Pick<Job, "status" | "blocked">): string | null {
  const gate = gateBlock(job);
  if (gate) return `Waiting for you - ${gateWaitLabel(gate)}`;
  const reason = blockedReason(job);
  return reason === null ? null : `Blocked: ${reason}`;
}

/** How many jobs wait on the review and QA gate, for the amber count in the sidebar. */
export const waitingJobCount = (jobs: Pick<Job, "status" | "blocked">[]): number =>
  jobs.filter((j) => gateBlock(j) !== null).length;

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
