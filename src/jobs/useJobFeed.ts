// Live state of every build job this session: the job list from the core, kept current by
// `job-event`s, plus each job's live log. Owned by JobsView, which App keeps mounted so logs
// survive leaving the Jobs screen. Announces a job finishing or failing with a toast.
import { useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useToast } from "../ui";
import { api } from "./client";
import {
  describeProviderEvent,
  formatTimeStamp,
  providerMeta,
  type Job,
  type JobEvent,
  type JobStatus,
  type ProviderEvent,
} from "./api";
import { isJobActive, isOrchestratorAgent, upsertJob } from "./display";
import type { LogEntry, LogKind } from "./LiveLog";
import { isEditTool, notifyFilesChanged } from "../artifacts/store";

/** Task worktree by "jobId:taskId", so an agent's edit can reload artifacts open on it. */
const taskWorktrees = new Map<string, string>();
// Tasks whose last tool step was an edit: the file is written after the step is reported,
// so their artifacts reload on the task's next event (T-064).
const pendingTaskEdits = new Set<string>();

const MAX_LOG_LINES = 500;

function logKindOf(ev: ProviderEvent): LogKind {
  switch (ev.kind) {
    case "tool_use":
      return "tool";
    case "text_delta":
      return "text";
    case "refused":
      return "refused";
    case "failed":
    case "cancelled":
      return "failed";
    case "done":
      return "done";
    default:
      return "info";
  }
}

const DEV_MOCK_INITIAL_LOGS: Record<string, LogEntry[]> = {
  "job-042": [
    // Seeds are tool lines; the entries after them show the other kinds in the Terminals dock (T-094).
    ...[
      {
        id: "seed-1",
        ts: "14:20:04",
        agentId: "orchestrator",
        who: "Assistant",
        textClass: "text-provider-claude",
        text: "Created job branch hub/job-042 from HEAD (a84f2c1)",
      },
      {
        id: "seed-2",
        ts: "14:20:09",
        agentId: "orchestrator",
        who: "Assistant",
        textClass: "text-provider-claude",
        text: "assign_task t-01 -> Backend #1 (worktree hub/job-042/t-01)",
      },
      {
        id: "seed-3",
        ts: "14:21:12",
        agentId: "a5",
        who: "Local tester",
        textClass: "text-provider-strata",
        text: "run_command cargo test oauth_fixture -- 14 passed",
      },
      {
        id: "seed-4",
        ts: "14:21:40",
        agentId: "orchestrator",
        who: "Assistant",
        textClass: "text-provider-claude",
        text: "merge_task t-02 (mock OAuth fixture) -> hub/job-042 clean",
      },
      {
        id: "seed-5",
        ts: "14:22:08",
        agentId: "a2",
        who: "UI builder",
        textClass: "text-provider-antigravity",
        text: "write_file src/components/TokenExpiryBanner.tsx (+64 -4)",
      },
      {
        id: "seed-6",
        ts: "14:22:19",
        agentId: "a1",
        who: "Backend #1",
        textClass: "text-provider-claude",
        text: "run_command cargo test retry_queue -- running 6 tests",
      },
      {
        id: "seed-7",
        ts: "14:22:31",
        agentId: "a3",
        who: "Code reviewer",
        textClass: "text-provider-claude",
        text: "read_file src/auth/refresh_lock.rs (lines 1-140)",
      },
    ].map((e): LogEntry => ({ ...e, kind: "tool" })),
    {
      id: "seed-8",
      kind: "text",
      ts: "14:22:40",
      agentId: "a1",
      who: "Backend #1",
      textClass: "text-provider-claude",
      text: "The retry queue needs a cap on attempts. I will add max_attempts and test the cancel path.",
    },
    {
      id: "seed-9",
      kind: "refused",
      ts: "14:22:51",
      agentId: "a1",
      who: "Backend #1",
      textClass: "text-danger",
      text: "refused Bash rm -rf target (outside the allowed commands)",
    },
    {
      id: "seed-10",
      kind: "tool",
      ts: "14:23:02",
      agentId: "a3",
      who: "Code reviewer",
      textClass: "text-provider-claude",
      text: "read_file src/auth/retry_queue.rs (lines 1-90)",
    },
    {
      id: "seed-11",
      kind: "done",
      ts: "14:23:10",
      agentId: "a5",
      who: "Local tester",
      textClass: "text-provider-strata",
      text: "finished",
    },
  ],
};

export interface JobFeed {
  jobs: Job[];
  setJobs: Dispatch<SetStateAction<Job[]>>;
  loading: boolean;
  /** Listing the jobs failed. */
  loadError: string | null;
  /** Live updates could not be subscribed to. */
  liveError: string | null;
  logsByJob: Record<string, LogEntry[]>;
}

export function useJobFeed(): JobFeed {
  const toast = useToast();
  const [jobs, setJobs] = useState<Job[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [liveError, setLiveError] = useState<string | null>(null);
  const [logsByJob, setLogsByJob] = useState<Record<string, LogEntry[]>>(() =>
    "__TAURI_INTERNALS__" in window ? {} : DEV_MOCK_INITIAL_LOGS,
  );
  const logSeqRef = useRef(0);
  const jobsRef = useRef<Job[]>(jobs);
  jobsRef.current = jobs;
  const toastRef = useRef(toast);
  toastRef.current = toast;

  // A toast when a running job ends, so the owner hears about it from any screen.
  function announceFinish(job: Job, next: JobStatus) {
    if (!isJobActive(job) || isJobActive({ status: next })) return;
    if (next === "completed") toastRef.current.show({ tone: "success", message: `${job.title} is done.` });
    else if (next === "failed") toastRef.current.show({ tone: "danger", message: `${job.title} failed.` });
  }

  useEffect(() => {
    let active = true;
    setLoading(true);
    api
      .listJobs()
      .then((loaded) => {
        if (!active) return;
        setJobs(loaded);
        setLoadError(null);
      })
      .catch((err) => {
        if (!active) return;
        setLoadError(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (active) setLoading(false);
      });

    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let disposed = false;

    // Streamed text pieces are joined onto the open line of the same agent until a newline
    // or any other event for that agent closes it.
    const openStream = new Map<string, string>();

    function appendLog(jobId: string, entry: Omit<LogEntry, "id">, stream = false) {
      const key = `${jobId}\u0000${entry.agentId}`;
      const openId = openStream.get(key);
      if (stream && openId) {
        const text = entry.text;
        if (text.includes("\n")) openStream.delete(key);
        setLogsByJob((prev) => ({
          ...prev,
          [jobId]: (prev[jobId] ?? []).map((l) =>
            l.id === openId ? { ...l, text: (l.text + text).replace(/\s+$/, "") } : l,
          ),
        }));
        return;
      }
      const id = `log-${++logSeqRef.current}`;
      if (stream && !entry.text.includes("\n")) openStream.set(key, id);
      else openStream.delete(key);
      entry = { ...entry, text: entry.text.replace(/\s+$/, "") };
      setLogsByJob((prev) => {
        const list = prev[jobId] ?? [];
        const next =
          list.length >= MAX_LOG_LINES
            ? [...list.slice(1 - MAX_LOG_LINES), { id, ...entry }]
            : [...list, { id, ...entry }];
        return { ...prev, [jobId]: next };
      });
    }

    function resolveAgentMeta(jobId: string, agentId: string): { who: string; textClass: string } {
      const job = jobsRef.current.find((j) => j.id === jobId);
      const agent = job?.agents.find((a) => a.id === agentId);
      if (agent) {
        return { who: agent.role, textClass: providerMeta(agent.provider).textClass };
      }
      if (isOrchestratorAgent({ id: agentId })) {
        return { who: "Assistant", textClass: "text-provider-claude" };
      }
      return { who: agentId || "Hub", textClass: "text-text" };
    }

    function handleEvent(event: JobEvent) {
      if (disposed) return;
      switch (event.kind) {
        case "job_updated": {
          {
            const previous = jobsRef.current.find((j) => j.id === event.jobId);
            if (previous) {
              announceFinish(previous, event.status);
              setJobs((prev) =>
                prev.map((j) =>
                  j.id === event.jobId
                    ? {
                        ...j,
                        status: event.status,
                        jobBranch: event.jobBranch,
                        summary: event.summary,
                        error: event.error,
                        blocked: event.blocked ?? null,
                      }
                    : j,
                ),
              );
            } else {
              api
                .getJob(event.jobId)
                .then((fetched) => {
                  if (disposed) return;
                  setJobs((prev) => upsertJob(prev, fetched));
                })
                .catch(() => {});
            }
          }
          break;
        }
        case "task_updated": {
          // Open artifacts on the task's worktree reload (T-064).
          if (event.task.worktreePath) {
            taskWorktrees.set(`${event.jobId}:${event.task.id}`, event.task.worktreePath);
            pendingTaskEdits.delete(`${event.jobId}:${event.task.id}`);
            notifyFilesChanged(event.task.worktreePath, null, "agent");
          }
          setJobs((prev) =>
            prev.map((j) => {
              if (j.id !== event.jobId) return j;
              const exists = j.tasks.some((t) => t.id === event.task.id);
              const tasks = exists
                ? j.tasks.map((t) => (t.id === event.task.id ? event.task : t))
                : [...j.tasks, event.task];
              return { ...j, tasks };
            }),
          );
          break;
        }
        case "agent_updated": {
          setJobs((prev) =>
            prev.map((j) => {
              if (j.id !== event.jobId) return j;
              const exists = j.agents.some((a) => a.id === event.agent.id);
              const agents = exists
                ? j.agents.map((a) => (a.id === event.agent.id ? event.agent : a))
                : [...j.agents, event.agent];
              return { ...j, agents };
            }),
          );
          break;
        }
        case "agent_log": {
          if (event.taskId) {
            const key = `${event.jobId}:${event.taskId}`;
            if (pendingTaskEdits.delete(key)) {
              const root = taskWorktrees.get(key);
              if (root) notifyFilesChanged(root, null, "agent");
            }
            if (event.event.kind === "tool_use" && isEditTool(event.event.tool)) pendingTaskEdits.add(key);
          }
          const line = describeProviderEvent(event.event);
          if (!line) break;
          const meta = resolveAgentMeta(event.jobId, event.agentId);
          appendLog(
            event.jobId,
            {
              ts: formatTimeStamp(),
              agentId: event.agentId,
              who: meta.who,
              textClass: line.error ? "text-danger" : meta.textClass,
              text: line.text,
              kind: logKindOf(event.event),
              taskId: event.taskId,
            },
            line.stream,
          );
          break;
        }
        case "hub_tool_called": {
          const agentId = "orchestrator";
          const meta = resolveAgentMeta(event.jobId, agentId);
          const text = event.summary ? `${event.tool}: ${event.summary}` : event.tool;
          appendLog(event.jobId, {
            ts: formatTimeStamp(),
            agentId,
            who: meta.who,
            textClass: meta.textClass,
            text,
          });
          break;
        }
        case "limit_warning": {
          appendLog(event.jobId, {
            ts: formatTimeStamp(),
            agentId: "hub",
            who: "Limit",
            textClass: "text-warning",
            text: `${event.reason}. The job stops when the limit is reached.`,
          });
          break;
        }
        case "pr_updated": {
          setJobs((prev) => prev.map((j) => (j.id === event.jobId ? { ...j, pr: event.pr, ci: event.ci } : j)));
          break;
        }
        case "review_updated": {
          setJobs((prev) => prev.map((j) => (j.id === event.jobId ? { ...j, review: event.review } : j)));
          break;
        }
        case "usage_updated": {
          setJobs((prev) =>
            prev.map((j) => {
              if (j.id !== event.jobId) return j;
              const nextAgents = j.agents.map((a) => (a.id === event.agentId ? { ...a, usage: event.usage } : a));
              const nextTasks = event.taskId
                ? j.tasks.map((t) => (t.id === event.taskId ? { ...t, usage: event.usage } : t))
                : j.tasks;
              return {
                ...j,
                agents: nextAgents,
                tasks: nextTasks,
                totalUsage: event.jobTotal,
                apiCostUsd: event.jobApiCostUsd,
              };
            }),
          );
          break;
        }
      }
    }

    api
      .onJobEvent(handleEvent)
      .then((fn) => {
        if (disposed) fn();
        else unlisten = fn;
      })
      .catch((err) => {
        if (disposed) return;
        const why = err instanceof Error ? err.message : String(err);
        setLiveError(`Live job updates are unavailable (${why}). Reopen the app to retry.`);
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  return { jobs, setJobs, loading, loadError, liveError, logsByJob };
}
