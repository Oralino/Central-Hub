// Contract between the Jobs UI and the Rust `orchestrator` module (T-013 / T-014).
// Mirrors src-tauri/src/orchestrator/model.rs and src-tauri/src/orchestrator/mod.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type TaskStatus = "queued" | "running" | "review" | "done" | "failed";
export type JobStatus = "pending" | "running" | "completed" | "failed" | "cancelled";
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
  /** USD this task cost through API keys (T-085). */
  apiCostUsd?: number;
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
  /** USD the job spent through API keys, live (T-085). */
  apiCostUsd?: number;
  summary: string | null;
  error: string | null;
  chatId?: string | null;
  createdAt: string | number;
  updatedAt: string | number;
}

/** One provider event, as serialized by `ProviderEvent` in src-tauri/src/providers/mod.rs. */
export type ProviderEvent =
  | { kind: "started"; model: string; session_id: string }
  | { kind: "text_delta"; text: string }
  | { kind: "thinking_delta"; text: string }
  | { kind: "tool_use"; tool: string; detail: string }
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
      return { text: ev.detail ? `${ev.tool} ${ev.detail}` : ev.tool };
    case "refused":
      return { text: `refused ${ev.tool} ${ev.detail}`.trim(), error: true };
    case "done":
      return { text: "finished" };
    case "failed":
      return { text: `failed: ${ev.error}`, error: true };
    case "cancelled":
      return { text: "cancelled", error: true };
    case "notice":
      return { text: ev.text };
    case "usage":
    case "billing":
    case "cost":
    case "thinking_delta":
      return null;
  }
}

/** The job's API-key spend: the live figure the hub keeps (T-085), else what usage carried. */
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
        label: "FreeLLMAPI",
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

export const onJobEvent = (handler: (event: JobEvent) => void): Promise<UnlistenFn> =>
  listen<JobEvent>("job-event", (e) => handler(e.payload));

export const pickFolder = async (): Promise<string | null> => {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ directory: true, title: "Target project folder" });
  return typeof picked === "string" ? picked : null;
};
