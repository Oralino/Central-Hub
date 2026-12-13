// The build jobs' live logs, shared with the artifacts panel (T-084). JobsView owns the logs
// (`useJobFeed`); it publishes them here so an agent's log tab can show its own lines without
// App re-rendering on every line. Kept in memory only, like the logs themselves.
import { useMemo, useSyncExternalStore } from "react";
import type { LogEntry } from "./LiveLog";

type Logs = Record<string, LogEntry[]>;

let current: Logs = {};
const listeners = new Set<() => void>();

export function publishJobLogs(logs: Logs) {
  if (logs === current) return;
  current = logs;
  listeners.forEach((l) => l());
}

function subscribe(l: () => void) {
  listeners.add(l);
  return () => {
    listeners.delete(l);
  };
}

/** The log lines of one agent of one job, oldest first. */
export function useAgentLog(jobId: string, agentId: string): LogEntry[] {
  const all = useSyncExternalStore(subscribe, () => current);
  return useMemo(() => (all[jobId] ?? []).filter((e) => e.agentId === agentId), [all, jobId, agentId]);
}
