// Contract between the Jobs UI and the Rust `orchestrator` module (T-013 / T-014).
// Mirrors src-tauri/src/orchestrator/model.rs and src-tauri/src/orchestrator/mod.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ReviewState } from "../review/api";
import type { RouteInfo } from "../settings/api";

export type TaskStatus = "queued" | "running" | "review" | "done" | "failed" | "cancelled" | "blocked";
export type JobStatus = "pending" | "running" | "blocked" | "completed" | "failed" | "cancelled";
/**
 * Why a job or task needs the owner (T-090). Mirrors `BlockKind` in orchestrator/model.rs.
 * `reviewPending` and `qaPending` are the review and QA prompts: nothing starts until the owner clicks;
 * a failed QA run is `qaPending` with a reason that starts "QA failed". `readyToFinish` follows them: only
 * the owner's Finish is left (T-162).
 */
export type BlockKind =
  "approval" | "stuck" | "reviewCap" | "reviewPending" | "qaPending" | "readyToFinish" | "permission" | "other";
/** What a blocked job or task waits for. `since` is Unix seconds. */
export interface Blocked {
  kind: BlockKind;
  reason: string;
  since: number;
}
export type AgentStatus = "idle" | "running" | "done" | "failed" | "cancelled";

export interface JobUsage {
  inputTokens?: number;
  outputTokens?: number;
  cacheReadTokens?: number;
  apiCostUsd?: number;
  costUsd?: number;
  // Snake-case fallbacks in case raw provider usage is forwarded directly.
  input_tokens?: number;
  output_tokens?: number;
  cache_read_tokens?: number;
  api_cost_usd?: number;
  cost_usd?: number;
}

export interface WorkerSpec {
  id: string;
  role: string;
  provider: string;
  model: string;
  effort?: string;
  harness?: string;
}

export interface StartJobRequest {
  title?: string;
  goal: string;
  repoPath: string;
  rosterName?: string;
  orchestratorProvider?: string;
  orchestratorModel?: string;
  orchestratorEffort?: string;
  workers: WorkerSpec[];
  autoRun?: boolean;
  chatId?: string | null;
}

export interface Task {
  id: string;
  title: string;
  description: string;
  assigneeId: string | null;
  assigneeRole: string;
  status: TaskStatus;
  branch: string | null;
  worktreePath: string | null;
  summary: string | null;
  reviewNote: string | null;
  mergedCommit: string | null;
  usage: JobUsage;
  /** USD this task cost through API keys (T-073). */
  apiCostUsd?: number;
  /** Set while the task is blocked. */
  blocked?: Blocked | null;
  /** How the task got its agent (T-093). Absent on tasks saved before it. */
  routedBy?: RouteInfo | null;
  /** The owner holds this task's agent: its processes are suspended (T-094). */
  held?: boolean;
  /** The agent is a process the hub can hold; false for agents that run inside the app (T-094). */
  takeoverable?: boolean;
  /** When the agent's run ended (T-175). Absent while it runs, and on tasks saved before it. */
  endedAt?: number | null;
  createdAt: string | number;
  updatedAt: string | number;
}

export interface AgentState {
  id: string;
  role: string;
  provider: string;
  model: string;
  status: AgentStatus;
  currentTaskId: string | null;
  usage: JobUsage;
  apiCostUsd?: number;
}

/** Where a job's pull request stands (T-091). Mirrors `PrState` in orchestrator/model.rs. */
export type PrStatus = "open" | "merged" | "closed";
export interface PrState {
  number: number;
  url: string;
  headSha: string;
  base: string;
  title: string;
  body: string;
  state: PrStatus;
  /** Set when Central can no longer read this pull request on GitHub (T-166). */
  unreadable?: string | null;
  /** The owner dismissed an unreadable pull request from Home, Needs you and polling (T-166). */
  dismissed?: boolean;
}
export type CheckState = "pass" | "fail" | "running" | "pending" | "notRun";
export interface CiCheck {
  name: string;
  state: CheckState;
  durationSecs?: number | null;
}
export type CiOverall = "none" | "running" | "failing" | "passing";
/** The latest CI result of the pull request; `updatedAt` is Unix seconds. */
export interface CiSummary {
  checks: CiCheck[];
  overall: CiOverall;
  updatedAt: number;
  /** The owner sent the failure to the agent, so it no longer waits on the owner. */
  sentToAgent: boolean;
}

export interface Job {
  id: string;
  title: string;
  goal: string;
  repoPath: string;
  jobBranch: string;
  status: JobStatus;
  rosterName: string | null;
  orchestratorModel: string;
  tasks: Task[];
  agents: AgentState[];
  totalUsage: JobUsage;
  /** USD the job spent through API keys, live (T-073). */
  apiCostUsd?: number;
  summary: string | null;
  error: string | null;
  chatId?: string | null;
  /** Set while the job is blocked: the oldest thing it waits for. */
  blocked?: Blocked | null;
  /** The pull request opened from the job branch, and its CI result (T-091). */
  pr?: PrState | null;
  ci?: CiSummary | null;
  /** Reviewer and QA gates: rounds, comments, QA runs (T-092). Absent on jobs saved before it. */
  review?: ReviewState | null;
  createdAt: string | number;
  updatedAt: string | number;
}

/** One provider event, as serialized by `ProviderEvent` in src-tauri/src/providers/mod.rs. */
export type ProviderEvent =
  | { kind: "started"; model: string; session_id: string }
  | { kind: "text_delta"; text: string }
  | { kind: "thinking_delta"; text: string }
  | { kind: "thinking_started" }
  | { kind: "tool_use"; tool: string; detail: string; summary?: string }
  | { kind: "tool_failed"; tool: string; detail: string; error: string }
  | { kind: "refused"; tool: string; detail: string }
  | { kind: "usage"; input_tokens: number; output_tokens: number; cache_read_tokens: number }
  | { kind: "billing"; api_key: boolean }
  | { kind: "cost"; total_usd: number; session_total: boolean }
  | { kind: "notice"; text: string }
  | { kind: "done"; response: string }
  | { kind: "failed"; error: string }
  | { kind: "cancelled" };

/** Live `job-event` payloads; mirrors `JobEvent` in src-tauri/src/orchestrator/model.rs. */
export type JobEvent =
  | {
      kind: "job_updated";
      jobId: string;
      status: JobStatus;
      jobBranch: string;
      summary: string | null;
      error: string | null;
      blocked?: Blocked | null;
    }
  | {
      kind: "task_updated";
      jobId: string;
      task: Task;
    }
  | {
      kind: "agent_updated";
      jobId: string;
      agent: AgentState;
    }
  | {
      kind: "agent_log";
      jobId: string;
      agentId: string;
      taskId: string | null;
      event: ProviderEvent;
    }
  | {
      kind: "hub_tool_called";
      jobId: string;
      tool: string;
      summary: string;
    }
  | {
      kind: "limit_warning";
      jobId: string;
      reason: string;
    }
  | {
      kind: "usage_updated";
      jobId: string;
      agentId: string;
      taskId: string | null;
      usage: JobUsage;
      jobTotal: JobUsage;
      jobApiCostUsd: number;
    }
  | {
      kind: "pr_updated";
      jobId: string;
      pr: PrState | null;
      ci: CiSummary | null;
    }
  | {
      kind: "review_updated";
      jobId: string;
      review: ReviewState;
    };

/**
 * Turns a worker's provider event into one live-log line for JobsView. `stream` marks text
 * that arrives in pieces (text_delta) and is joined onto the previous piece. Usage events
 * return null: they update the metric tiles instead. Thinking is shown in chats only (T-062).
 */
export function describeProviderEvent(ev: ProviderEvent): { text: string; error?: boolean; stream?: boolean } | null {
  switch (ev.kind) {
    case "started":
      return { text: `started (${ev.model})` };
    case "text_delta":
      return { text: ev.text, stream: true };
    case "tool_use":
      return { text: ev.detail ? `${ev.tool} ${logLine(ev.detail)}` : ev.tool };
    case "refused":
      return { text: `refused ${ev.tool} ${logLine(ev.detail)}`.trim(), error: true };
    case "done":
      return { text: "finished" };
    case "failed":
      return { text: `failed: ${ev.error}`, error: true };
    case "cancelled":
      return { text: "cancelled", error: true };
    case "notice":
      return { text: ev.text };
    case "tool_failed":
    case "usage":
    case "billing":
    case "cost":
    case "thinking_delta":
    case "thinking_started":
      return null;
  }
}

/** A step's detail as one log line: a whole script is kept in chat folds, cut here (T-116). */
function logLine(detail: string): string {
  const flat = detail.replace(/\s+/g, " ").trim();
  return flat.length > 120 ? `${flat.slice(0, 119)}…` : flat;
}

/** The job's API-key spend: the live figure the hub keeps (T-073), else what usage carried. */
export function jobCostUsd(job: Job): number {
  return job.apiCostUsd ?? normalizeUsage(job.totalUsage).apiCostUsd;
}

export interface NormalizedUsage {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens: number;
  totalTokens: number;
  apiCostUsd: number;
}

export function normalizeUsage(u?: JobUsage | null): NormalizedUsage {
  if (!u) {
    return { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, totalTokens: 0, apiCostUsd: 0 };
  }
  const inputTokens = u.inputTokens ?? u.input_tokens ?? 0;
  const outputTokens = u.outputTokens ?? u.output_tokens ?? 0;
  const cacheReadTokens = u.cacheReadTokens ?? u.cache_read_tokens ?? 0;
  const apiCostUsd = u.apiCostUsd ?? u.costUsd ?? u.api_cost_usd ?? u.cost_usd ?? 0;
  return {
    inputTokens,
    outputTokens,
    cacheReadTokens,
    totalTokens: inputTokens + outputTokens,
    apiCostUsd,
  };
}

export interface ProviderMeta {
  label: string;
  textClass: string;
  billed: boolean;
}

export function providerMeta(provider: string): ProviderMeta {
  const key = provider
    .trim()
    .toLowerCase()
    .replace(/[\s_-]+/g, "");
  switch (key) {
    case "claudecode":
    case "claude":
      return {
        label: "Claude Code",
        textClass: "text-provider-claude",
        billed: false,
      };
    case "anthropicapi":
    case "anthropic":
      return {
        label: "Anthropic API $",
        textClass: "text-provider-claude",
        billed: true,
      };
    case "antigravity":
    case "agy":
      return {
        label: "Antigravity",
        textClass: "text-provider-antigravity",
        billed: false,
      };
    case "ollama":
      return {
        label: "Ollama",
        textClass: "text-provider-ollama",
        billed: false,
      };
    case "strata":
      return {
        label: "Strata",
        textClass: "text-provider-strata",
        billed: false,
      };
    case "freellmapi":
    case "freellm":
    case "gateway":
      return {
        label: "Central API",
        textClass: "text-provider-freellm",
        billed: false,
      };
    case "openai":
    case "openaiapi":
      return {
        label: "OpenAI $",
        textClass: "text-provider-codex",
        billed: true,
      };
    case "codex":
    case "codexcli":
      return {
        label: "Codex",
        textClass: "text-provider-codex",
        billed: false,
      };
    case "grok":
      return {
        label: "Grok",
        textClass: "text-provider-grok",
        billed: false,
      };
    case "grokapi":
    case "xai":
      return {
        label: "Grok API $",
        textClass: "text-provider-grok",
        billed: true,
      };
    default:
      return {
        label: provider || "Provider",
        textClass: "text-provider-codex",
        billed: false,
      };
  }
}

export { formatTokens, formatUsd } from "../lib/format";

export function formatTimeStamp(ts?: string | number): string {
  if (typeof ts === "string" && /^\d{2}:\d{2}:\d{2}$/.test(ts)) return ts;
  const date = ts !== undefined ? new Date(ts) : new Date();
  if (Number.isNaN(date.getTime())) return new Date().toTimeString().slice(0, 8);
  return date.toTimeString().slice(0, 8);
}

export const startJob = (request: StartJobRequest) => invoke<Job>("start_job", { request });
export const getJob = (jobId: string) => invoke<Job>("get_job", { jobId });
export const listJobs = () => invoke<Job[]>("list_jobs");
export const cancelJob = (jobId: string) => invoke<Job>("cancel_job", { jobId });
export const cancelAgent = (jobId: string, agentId: string) => invoke<Job>("cancel_agent", { jobId, agentId });

/**
 * Owner action: runs a blocked task again with the current settings; the old task ends as failed and
 * a new task takes its place. `allowFullAccess` gives that one run full access (permission blocks only)
 * and never changes the saved setting. Not reachable from any hub tool.
 */
export const retryBlockedTask = (jobId: string, taskId: string, allowFullAccess: boolean) =>
  invoke<Task>("retry_blocked_task", { jobId, taskId, allowFullAccess });
/** Owner action: lifts the block on a task (not an approval) and puts the task back. */
export const dismissBlockedTask = (jobId: string, taskId: string) =>
  invoke<Task>("dismiss_blocked_task", { jobId, taskId });

/** Holds a running worker's processes so the owner can work in its folder (T-094). */
export const jobTakeOver = (jobId: string, taskId: string) => invoke<Task>("job_take_over", { jobId, taskId });
/** Lets a held worker run again (T-094). */
export const jobHandBack = (jobId: string, taskId: string) => invoke<Task>("job_hand_back", { jobId, taskId });

export const onJobEvent = (handler: (event: JobEvent) => void): Promise<UnlistenFn> =>
  listen<JobEvent>("job-event", (e) => handler(e.payload));

export const pickFolder = async (): Promise<string | null> => {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ directory: true, title: "Target project folder" });
  return typeof picked === "string" ? picked : null;
};
