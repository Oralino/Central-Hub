// Live state of every build job this session: the job list from the core, kept current by
// `job-event`s, plus each job's live log. Owned by JobsView, which App keeps mounted so logs
// survive leaving the Jobs screen. Announces a job finishing or failing with a toast.
import { providerText } from "../lib/providers";
import { useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import { useToast } from "../ui";
import { api } from "./client";
import {
  describeProviderEvent,
  formatTimeStamp,
  type Job,
  type JobEvent,
  type JobStatus,
  type ProviderEvent,
} from "./api";
import { isJobActive, isOrchestratorAgent, upsertJob } from "./display";
import { DEV_MOCK_INITIAL_LOGS } from "./devMockLogs";
import { joinLog } from "./logJoin";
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
    !import.meta.env.DEV || "__TAURI_INTERNALS__" in window ? {} : DEV_MOCK_INITIAL_LOGS,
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
    // or any other event for that agent closes it. `raw` keeps the untrimmed text (T-181).
    const openStream = new Map<string, { id: string; raw: string }>();

    /** Adds a line to a job's log, or joins a streamed piece onto the agent's open line
     * (joinLog). Called by handleEvent. */
    function appendLog(jobId: string, entry: Omit<LogEntry, "id">, stream = false) {
      const key = `${jobId}\u0000${entry.agentId}`;
      const line = stream ? openStream.get(key) : undefined;
      const joined = joinLog(line?.raw ?? "", entry.text);
      const id = line?.id ?? `log-${++logSeqRef.current}`;
      if (stream && joined.open) openStream.set(key, { id, raw: joined.raw });
      else openStream.delete(key);
      if (line) {
        setLogsByJob((prev) => ({
          ...prev,
          [jobId]: (prev[jobId] ?? []).map((l) => (l.id === id ? { ...l, text: joined.text } : l)),
        }));
        return;
      }
      entry = { ...entry, text: joined.text };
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
        return { who: agent.role, textClass: providerText(agent.provider) };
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
