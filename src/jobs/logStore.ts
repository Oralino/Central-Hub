// The build jobs' live logs, shared with the artifacts panel (T-084). JobsView owns the logs
// (`useJobFeed`); it publishes them here, with the job list, so an agent's log tab can show its
// own lines and its job's state without App re-rendering on every line. Kept in memory only,
// like the logs themselves.
import { useMemo, useSyncExternalStore } from "react";
import type { AgentState, Job, Task } from "./api";
import type { LogEntry } from "./LiveLog";

type Logs = Record<string, LogEntry[]>;

let current: Logs = {};
let currentJobs: Job[] = [];
const listeners = new Set<() => void>();

export function publishJobLogs(logs: Logs) {
  if (logs === current) return;
  current = logs;
  listeners.forEach((l) => l());
}

export function publishJobs(jobs: Job[]) {
  if (jobs === currentJobs) return;
  currentJobs = jobs;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

/** The lines of one task, oldest first. An agent works on several tasks, so its lines carry the task's id. */
export const taskLog = (logs: LogEntry[], task: Pick<Task, "id" | "assigneeId">): LogEntry[] =>
  logs.filter((e) => (e.taskId ? e.taskId === task.id : e.agentId === task.assigneeId));

/** The log lines of one agent of one job, oldest first. */
export function useAgentLog(jobId: string, agentId: string): LogEntry[] {
  const all = useSyncExternalStore(subscribe, () => current);
  return useMemo(() => (all[jobId] ?? []).filter((e) => e.agentId === agentId), [all, jobId, agentId]);
}

/** One job and one of its agents, as the Jobs screen last published them. */
export function usePublishedAgent(
  jobId: string,
  agentId: string,
): { job: Job | undefined; agent: AgentState | undefined } {
  const all = useSyncExternalStore(subscribe, () => currentJobs);
  return useMemo(() => {
    const job = all.find((j) => j.id === jobId);
    return { job, agent: job?.agents.find((a) => a.id === agentId) };
  }, [all, jobId, agentId]);
}
