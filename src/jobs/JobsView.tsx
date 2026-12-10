// Jobs & Live Progress screen (T-013 / T-014). Matches jobs-mockup.html and DESIGN.md.
import { useEffect, useMemo, useRef, useState } from "react";
import { IconActivity, IconGitBranch, IconPlus } from "@tabler/icons-react";
import { api } from "./client";
import {
  describeProviderEvent,
  formatTimeStamp,
  formatTokens,
  formatUsd,
  normalizeUsage,
  providerMeta,
  type AgentState,
  type AgentStatus,
  type Job,
  type JobEvent,
  type JobStatus,
  type Task,
} from "./api";
import StartJobDialog, { type RosterPresetOption } from "./StartJobDialog";

export interface JobLimitConfig {
  costLimitUsd?: number | null;
  tokenLimit?: number | null;
}

export interface JobFocusRequest {
  id: string;
  seq: number;
  job?: Job;
  focus?: boolean;
}

export interface JobsViewProps {
  jobRequest?: JobFocusRequest | null;
  projectFolders?: string[];
  rosters?: RosterPresetOption[];
  limitConfig?: JobLimitConfig;
  onOpenSettings?: () => void;
  onRunningCountChange?: (count: number) => void;
  onJobsChange?: (jobs: Job[]) => void;
  /** False while another view is shown; JobsView stays mounted so logs and live updates
   * survive leaving the tab (App keeps it mounted and hidden). */
  visible?: boolean;
}

interface LogEntry {
  id: string;
  ts: string;
  agentId: string;
  who: string;
  textClass: string;
  text: string;
}

const MAX_LOG_LINES = 500;

const DEV_MOCK_INITIAL_LOGS: Record<string, LogEntry[]> = {
  "job-042": [
    {
      id: "seed-1",
      ts: "14:20:04",
      agentId: "orchestrator",
      who: "Assistant",
      textClass: "text-claude",
      text: "Created job branch hub/job-042 from HEAD (a84f2c1)",
    },
    {
      id: "seed-2",
      ts: "14:20:09",
      agentId: "orchestrator",
      who: "Assistant",
      textClass: "text-claude",
      text: "assign_task t-01 -> Backend #1 (worktree hub/job-042/t-01)",
    },
    {
      id: "seed-3",
      ts: "14:21:12",
      agentId: "a5",
      who: "Local tester",
      textClass: "text-strata",
      text: "run_command cargo test oauth_fixture -- 14 passed",
    },
    {
      id: "seed-4",
      ts: "14:21:40",
      agentId: "orchestrator",
      who: "Assistant",
      textClass: "text-claude",
      text: "merge_task t-02 (mock OAuth fixture) -> hub/job-042 clean",
    },
    {
      id: "seed-5",
      ts: "14:22:08",
      agentId: "a2",
      who: "UI builder",
      textClass: "text-agy",
      text: "write_file src/components/TokenExpiryBanner.tsx (+64 -4)",
    },
    {
      id: "seed-6",
      ts: "14:22:19",
      agentId: "a1",
      who: "Backend #1",
      textClass: "text-claude",
      text: "run_command cargo test retry_queue -- running 6 tests",
    },
    {
      id: "seed-7",
      ts: "14:22:31",
      agentId: "a3",
      who: "Code reviewer",
      textClass: "text-claude",
      text: "read_file src/auth/refresh_lock.rs (lines 1-140)",
    },
  ],
};

function jobStatusChipProps(status: JobStatus): {
  label: string;
  chipClass: string;
  dotClass: string;
} {
  switch (status) {
    case "running":
      return {
        label: "Running",
        chipClass: "text-accent bg-accent/12",
        dotClass: "bg-accent run-dot",
      };
    case "pending":
      return {
        label: "Pending",
        chipClass: "text-fg-2 bg-hover",
        dotClass: "bg-fg-muted",
      };
    case "completed":
      return {
        label: "Done",
        chipClass: "text-success bg-success/12",
        dotClass: "bg-success",
      };
    case "failed":
      return {
        label: "Failed",
        chipClass: "text-danger bg-danger/12",
        dotClass: "bg-danger",
      };
    case "cancelled":
      return {
        label: "Cancelled",
        chipClass: "text-danger bg-danger/12",
        dotClass: "bg-danger",
      };
  }
}

function agentDotProps(status: AgentStatus): { label: string; dotClass: string } {
  switch (status) {
    case "running":
      return { label: "Running", dotClass: "bg-accent run-dot" };
    case "done":
      return { label: "Done", dotClass: "bg-success" };
    case "failed":
      return { label: "Failed", dotClass: "bg-danger" };
    case "cancelled":
      return { label: "Stopped", dotClass: "bg-danger" };
    case "idle":
      return { label: "Idle", dotClass: "bg-fg-muted" };
  }
}

function isOrchestratorAgent(agent: AgentState): boolean {
  const id = agent.id.toLowerCase();
  return id === "orchestrator" || id === "orch";
}

function upsertJob(list: Job[], incoming: Job): Job[] {
  const idx = list.findIndex((j) => j.id === incoming.id);
  if (idx === -1) return [incoming, ...list];
  const next = list.slice();
  next[idx] = incoming;
  return next;
}

export default function JobsView({
  jobRequest = null,
  projectFolders = [],
  rosters,
  limitConfig,
  onOpenSettings,
  onRunningCountChange,
  onJobsChange,
  visible = true,
}: JobsViewProps) {
  const [jobs, setJobs] = useState<Job[]>([]);
  const [loading, setLoading] = useState(true);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [selectedJobId, setSelectedJobId] = useState<string | null>(jobRequest?.id ?? null);
  const [selectedAgentId, setSelectedAgentId] = useState<string | null>(null);
  const [logsByJob, setLogsByJob] = useState<Record<string, LogEntry[]>>(() =>
    "__TAURI_INTERNALS__" in window ? {} : DEV_MOCK_INITIAL_LOGS,
  );
  const [startDialogOpen, setStartDialogOpen] = useState(false);
  const [prefillGoal, setPrefillGoal] = useState("");
  const [prefillFolder, setPrefillFolder] = useState<string | null>(null);
  const [cancellingJob, setCancellingJob] = useState(false);
  const [stoppingAgents, setStoppingAgents] = useState<Set<string>>(() => new Set());

  const logBoxRef = useRef<HTMLDivElement>(null);
  const logSeqRef = useRef(0);
  const jobsRef = useRef<Job[]>(jobs);
  jobsRef.current = jobs;

  useEffect(() => {
    if (!jobRequest) return;
    if (jobRequest.job) {
      const started = jobRequest.job;
      setJobs((prev) => upsertJob(prev, started));
    }
    if (jobRequest.focus !== false) {
      setSelectedJobId(jobRequest.id);
    }
  }, [jobRequest]);

  useEffect(() => {
    let active = true;
    setLoading(true);
    api
      .listJobs()
      .then((loaded) => {
        if (!active) return;
        setJobs(loaded);
        setSelectedJobId((prev) => {
          if (prev && loaded.some((j) => j.id === prev)) return prev;
          return loaded[0]?.id ?? null;
        });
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
        const next = list.length >= MAX_LOG_LINES ? [...list.slice(1 - MAX_LOG_LINES), { id, ...entry }] : [...list, { id, ...entry }];
        return { ...prev, [jobId]: next };
      });
    }

    function resolveAgentMeta(jobId: string, agentId: string): { who: string; textClass: string } {
      const job = jobsRef.current.find((j) => j.id === jobId);
      const agent = job?.agents.find((a) => a.id === agentId);
      if (agent) {
        return { who: agent.role, textClass: providerMeta(agent.provider).textClass };
      }
      if (agentId === "orchestrator" || agentId === "orch") {
        return { who: "Assistant", textClass: "text-claude" };
      }
      return { who: agentId || "Hub", textClass: "text-fg" };
    }

    function handleEvent(event: JobEvent) {
      if (disposed) return;
      switch (event.kind) {
        case "job_updated": {
          {
            const exists = jobsRef.current.some((j) => j.id === event.jobId);
            if (exists) {
              setJobs((prev) =>
                prev.map((j) =>
                  j.id === event.jobId
                    ? {
                        ...j,
                        status: event.status,
                        jobBranch: event.jobBranch,
                        summary: event.summary,
                        error: event.error,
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
                  setSelectedJobId((prev) => prev ?? fetched.id);
                })
                .catch(() => {});
            }
          }
          break;
        }
        case "task_updated": {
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
        case "usage_updated": {
          setJobs((prev) =>
            prev.map((j) => {
              if (j.id !== event.jobId) return j;
              const nextAgents = j.agents.map((a) =>
                a.id === event.agentId ? { ...a, usage: event.usage } : a,
              );
              const nextTasks = event.taskId
                ? j.tasks.map((t) => (t.id === event.taskId ? { ...t, usage: event.usage } : t))
                : j.tasks;
              return { ...j, agents: nextAgents, tasks: nextTasks, totalUsage: event.jobTotal };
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
        setActionError(`Live job updates are unavailable (${why}). Reopen the app to retry.`);
      });

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    onJobsChange?.(jobs);
    if (!onRunningCountChange) return;
    const running = jobs.filter((j) => j.status === "running" || j.status === "pending").length;
    onRunningCountChange(running);
  }, [jobs, onRunningCountChange, onJobsChange]);

  const activeJob = useMemo(
    () => jobs.find((j) => j.id === selectedJobId) ?? jobs[0] ?? null,
    [jobs, selectedJobId],
  );

  // Clear agent filter when switching jobs if that agent does not exist in the new job.
  useEffect(() => {
    if (!activeJob || !selectedAgentId) return;
    if (!activeJob.agents.some((a) => a.id === selectedAgentId)) {
      setSelectedAgentId(null);
    }
  }, [activeJob, selectedAgentId]);

  const rawLogs = activeJob ? logsByJob[activeJob.id] ?? [] : [];
  const filteredLogs = useMemo(
    () => (selectedAgentId ? rawLogs.filter((l) => l.agentId === selectedAgentId) : rawLogs),
    [rawLogs, selectedAgentId],
  );

  useEffect(() => {
    const el = logBoxRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [filteredLogs.length, activeJob?.id, selectedAgentId, visible]);

  function openNewJobDialog(goal = "", folder: string | null = null) {
    setPrefillGoal(goal);
    setPrefillFolder(folder ?? activeJob?.repoPath ?? projectFolders[0] ?? null);
    setStartDialogOpen(true);
  }

  async function handleCancelJob(job: Job) {
    if (cancellingJob) return;
    setCancellingJob(true);
    setActionError(null);
    try {
      const updated = await api.cancelJob(job.id);
      setJobs((prev) => upsertJob(prev, updated));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setCancellingJob(false);
    }
  }

  async function handleStopAgent(jobId: string, agentId: string) {
    if (stoppingAgents.has(agentId)) return;
    setStoppingAgents((prev) => new Set(prev).add(agentId));
    setActionError(null);
    try {
      const updated = await api.cancelAgent(jobId, agentId);
      setJobs((prev) => upsertJob(prev, updated));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setStoppingAgents((prev) => {
        const next = new Set(prev);
        next.delete(agentId);
        return next;
      });
    }
  }

  function toggleAgentFilter(agentId: string | null) {
    if (!agentId) return;
    setSelectedAgentId((prev) => (prev === agentId ? null : agentId));
  }

  const knownFolders = useMemo(() => {
    const set = new Set<string>(projectFolders);
    for (const j of jobs) {
      if (j.repoPath) set.add(j.repoPath);
    }
    return Array.from(set);
  }, [projectFolders, jobs]);

  if (loading && jobs.length === 0) {
    return (
      <main className="flex min-h-0 flex-col bg-page">
        <header className="flex h-[44px] shrink-0 items-center justify-between border-b border-line px-4">
          <h1 className="text-[15px] font-medium text-fg">Jobs</h1>
        </header>
        <div className="flex flex-1 items-center justify-center text-[13px] text-fg-muted">
          Loading jobs…
        </div>
      </main>
    );
  }

  if (!activeJob) {
    return (
      <main className="flex min-h-0 flex-col bg-page">
        <header className="flex h-[44px] shrink-0 items-center justify-between border-b border-line px-4">
          <h1 className="text-[15px] font-medium text-fg">Jobs</h1>
          <button
            type="button"
            onClick={() => openNewJobDialog()}
            className="inline-flex h-7 items-center gap-1.5 rounded-lg bg-primary px-2.5 text-[12px] font-medium text-on-primary transition-opacity hover:opacity-90"
          >
            <IconPlus size={14} aria-hidden="true" />
            Start job
          </button>
        </header>

        <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
          <IconActivity size={24} className="text-fg-muted" aria-hidden="true" />
          <div className="text-[15px] font-medium text-fg">No build jobs yet</div>
          <p className="max-w-[360px] text-[13px] text-fg-muted">
            Start a job to run an orchestrator and workers on an isolated git branch without touching your checked-out branch.
          </p>
          {loadError && (
            <p role="alert" className="mt-1 text-[12px] text-danger">
              {loadError}
            </p>
          )}
          <button
            type="button"
            onClick={() => openNewJobDialog()}
            className="mt-2 h-8 rounded-lg bg-primary px-3.5 text-[12px] font-medium text-on-primary transition-opacity hover:opacity-90"
          >
            Start job
          </button>
        </div>

        <StartJobDialog
          open={startDialogOpen}
          onClose={() => setStartDialogOpen(false)}
          onStarted={(job) => {
            setJobs((prev) => upsertJob(prev, job));
            setSelectedJobId(job.id);
            setSelectedAgentId(null);
          }}
          projectFolders={knownFolders}
          defaultFolder={prefillFolder}
          defaultGoal={prefillGoal}
          rosters={rosters}
        />
      </main>
    );
  }

  const statusChip = jobStatusChipProps(activeJob.status);
  const isJobActive = activeJob.status === "running" || activeJob.status === "pending";
  const usage = normalizeUsage(activeJob.totalUsage);

  const queuedTasks = activeJob.tasks.filter((t) => t.status === "queued");
  const runningTasks = activeJob.tasks.filter((t) => t.status === "running");
  const reviewTasks = activeJob.tasks.filter((t) => t.status === "review");
  const doneTasks = activeJob.tasks.filter((t) => t.status === "done");
  const failedTasks = activeJob.tasks.filter((t) => t.status === "failed");

  const agentById = new Map<string, AgentState>();
  for (const a of activeJob.agents) agentById.set(a.id, a);

  const taskById = new Map<string, Task>();
  for (const t of activeJob.tasks) taskById.set(t.id, t);

  // Limit tile calculation (API cost cap takes priority, else token limit, else No limit).
  const costCap = limitConfig?.costLimitUsd && limitConfig.costLimitUsd > 0 ? limitConfig.costLimitUsd : null;
  const tokenCap = limitConfig?.tokenLimit && limitConfig.tokenLimit > 0 ? limitConfig.tokenLimit : null;
  let limitPct: number | null = null;
  let limitSub = "Stops at provider quota or 30m idle";
  if (costCap !== null) {
    limitPct = Math.round((usage.apiCostUsd / costCap) * 100);
    limitSub = `${formatUsd(usage.apiCostUsd)} of ${formatUsd(costCap)} API cap`;
  } else if (tokenCap !== null) {
    limitPct = Math.round((usage.totalTokens / tokenCap) * 100);
    limitSub = `${formatTokens(usage.totalTokens)} of ${formatTokens(tokenCap)} tokens`;
  }
  const limitBarClass =
    limitPct !== null && limitPct >= 100
      ? "bg-danger"
      : limitPct !== null && limitPct >= 80
        ? "bg-warning"
        : "bg-accent";

  const selectedAgent = selectedAgentId ? agentById.get(selectedAgentId) ?? null : null;

  function renderTaskCard(task: Task, opts?: { muted?: boolean; failed?: boolean }) {
    const assignee = task.assigneeId ? agentById.get(task.assigneeId) : undefined;
    const chipMeta = providerMeta(assignee?.provider ?? "");
    const isFiltered = Boolean(task.assigneeId && selectedAgentId === task.assigneeId);

    return (
      <button
        key={task.id}
        type="button"
        onClick={() => toggleAgentFilter(task.assigneeId)}
        title={task.reviewNote || task.summary || task.description || task.title}
        className={`w-full rounded-md border bg-page p-2 text-left transition-colors hover:bg-hover ${
          opts?.failed
            ? "border-danger/40"
            : isFiltered
              ? "border-accent"
              : "border-line"
        }`}
      >
        <div
          className={`text-[12px] leading-snug ${opts?.muted ? "text-fg-2" : "text-fg"}`}
        >
          {task.title}
        </div>
        {opts?.failed && (task.reviewNote || task.summary) && (
          <div className="mt-1 truncate text-[11px] text-danger">
            {task.reviewNote || task.summary}
          </div>
        )}
        <div className="mt-1.5 flex items-center justify-between gap-1.5">
          <span
            className={`inline-flex max-w-[72%] items-center truncate rounded-md px-1.5 py-0.5 text-[11px] font-medium ${chipMeta.chipClass}`}
          >
            {task.assigneeRole || assignee?.role || "Unassigned"}
            {chipMeta.billed ? " $" : ""}
          </span>
          {opts?.failed ? (
            <span className="inline-flex shrink-0 items-center gap-1 rounded-md bg-danger/12 px-1.5 py-0.5 text-[11px] font-medium text-danger">
              <span className="size-[6px] rounded-full bg-danger" aria-hidden="true" />
              Failed
            </span>
          ) : opts?.muted ? (
            <span className="shrink-0 text-[11px] text-fg-muted">
              {task.mergedCommit ? "Merged" : "Done"}
            </span>
          ) : (
            <span className="shrink-0 font-mono text-[11px] text-fg-muted">{task.id}</span>
          )}
        </div>
      </button>
    );
  }

  return (
    <main className="flex min-h-0 flex-col bg-page">
      <header className="flex shrink-0 items-center justify-between gap-4 border-b border-line px-4 py-2.5">
        <div className="min-w-0">
          <div className="flex items-center gap-2.5">
            {jobs.length > 1 ? (
              <select
                aria-label="Select job"
                value={activeJob.id}
                onChange={(e) => {
                  setSelectedJobId(e.target.value);
                  setSelectedAgentId(null);
                  setActionError(null);
                }}
                className="h-7 max-w-[420px] truncate rounded-lg border border-line-strong bg-raised px-2 text-[14px] font-medium text-fg"
              >
                {jobs.map((j) => (
                  <option key={j.id} value={j.id}>
                    {j.title} ({j.id})
                  </option>
                ))}
              </select>
            ) : (
              <h1 className="truncate text-[15px] font-medium text-fg">{activeJob.title}</h1>
            )}
            <span
              role="status"
              aria-live="polite"
              className={`inline-flex shrink-0 items-center gap-1.5 rounded-md px-1.5 py-0.5 text-[11px] font-medium ${statusChip.chipClass}`}
            >
              <span className={`size-[7px] rounded-full ${statusChip.dotClass}`} aria-hidden="true" />
              {statusChip.label}
            </span>
          </div>

          <div className="mt-0.5 flex flex-wrap items-center gap-2 text-[11px] text-fg-muted">
            <span className="inline-flex items-center gap-1 font-mono">
              <IconGitBranch size={12} aria-hidden="true" />
              {activeJob.jobBranch}
            </span>
            <span aria-hidden="true">·</span>
            {activeJob.rosterName && <span>Roster: {activeJob.rosterName}</span>}
            <span aria-hidden="true">·</span>
            <span className="truncate font-mono" title={activeJob.repoPath}>
              {activeJob.repoPath}
            </span>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <button
            type="button"
            onClick={() => openNewJobDialog()}
            className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] font-medium text-fg transition-colors hover:bg-hover"
          >
            Start job
          </button>
          {isJobActive ? (
            <button
              type="button"
              onClick={() => handleCancelJob(activeJob)}
              className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] font-medium text-danger transition-colors hover:bg-hover"
            >
              {cancellingJob ? "Cancelling…" : "Cancel job"}
            </button>
          ) : (
            <button
              type="button"
              onClick={() => openNewJobDialog(activeJob.goal, activeJob.repoPath)}
              className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] font-medium text-fg transition-colors hover:bg-hover"
            >
              Start again
            </button>
          )}
        </div>
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-3.5 overflow-hidden p-4">
        {(actionError || activeJob.error) && (
          <div
            role="alert"
            className="shrink-0 rounded-lg border border-danger/30 bg-danger/10 px-3 py-2 text-[12px] text-danger"
          >
            {actionError || activeJob.error}
          </div>
        )}

        {activeJob.summary && activeJob.status === "completed" && (
          <div className="shrink-0 rounded-lg border border-line bg-sunk px-3 py-2 text-[12px] text-fg-2">
            {activeJob.summary}
          </div>
        )}

        {/* 4 metric tiles */}
        <section className="grid shrink-0 grid-cols-4 gap-2.5" aria-label="Job metrics">
          <div className="rounded-lg border border-line bg-sunk p-3">
            <div className="text-[11px] text-fg-muted">Tasks</div>
            <div className="mt-0.5 text-[18px] font-medium text-fg tabular-nums">
              {doneTasks.length} of {activeJob.tasks.length}
            </div>
            <div className="mt-0.5 truncate text-[11px] text-fg-muted">
              {runningTasks.length} running · {reviewTasks.length} review · {queuedTasks.length} queued
              {failedTasks.length > 0 && (
                <span className="text-danger"> · {failedTasks.length} failed</span>
              )}
            </div>
          </div>

          <div className="rounded-lg border border-line bg-sunk p-3">
            <div className="text-[11px] text-fg-muted">Tokens</div>
            <div className="mt-0.5 text-[18px] font-medium text-fg tabular-nums">
              {formatTokens(usage.totalTokens)}
            </div>
            <div className="mt-0.5 text-[11px] text-fg-muted tabular-nums">
              {formatTokens(usage.inputTokens)} in · {formatTokens(usage.outputTokens)} out
            </div>
          </div>

          <div className="rounded-lg border border-line bg-sunk p-3">
            <div className="text-[11px] text-fg-muted">API cost</div>
            <div className="mt-0.5 text-[18px] font-medium text-fg tabular-nums">
              {formatUsd(usage.apiCostUsd)}
            </div>
            <div className="mt-0.5 truncate text-[11px] text-fg-muted">
              API-billed only (plan separate)
            </div>
          </div>

          <div className="rounded-lg border border-line bg-sunk p-3">
            <div className="flex items-center justify-between gap-2">
              <span className="text-[11px] text-fg-muted">
                {limitPct !== null ? "% of limit" : "Limit"}
              </span>
              {onOpenSettings ? (
                <button
                  type="button"
                  onClick={onOpenSettings}
                  className="text-[11px] text-accent hover:underline"
                >
                  Settings
                </button>
              ) : (
                <span className="text-[11px] text-fg-muted">Settings</span>
              )}
            </div>
            <div className="mt-0.5 text-[18px] font-medium text-fg tabular-nums">
              {limitPct !== null ? `${limitPct}%` : "No limit"}
            </div>
            <div className="mt-0.5 truncate text-[11px] text-fg-muted">{limitSub}</div>
            {limitPct !== null && (
              <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-line">
                <div
                  className={`h-full rounded-full transition-[width] duration-300 ease-out ${limitBarClass}`}
                  style={{ width: `${Math.min(100, Math.max(0, limitPct))}%` }}
                />
              </div>
            )}
          </div>
        </section>

        {/* 4-column task board */}
        <section className="grid shrink-0 grid-cols-4 gap-2.5" aria-label="Task board">
          <div className="flex max-h-[240px] flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-sunk p-2.5">
            <div className="flex items-center justify-between px-0.5">
              <span className="text-[12px] font-medium text-fg">Queued</span>
              <span className="text-[11px] text-fg-muted tabular-nums">{queuedTasks.length}</span>
            </div>
            {queuedTasks.length === 0 ? (
              <div className="px-0.5 py-2 text-[11px] text-fg-muted">No queued tasks</div>
            ) : (
              queuedTasks.map((task) => renderTaskCard(task))
            )}
          </div>

          <div className="flex max-h-[240px] flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-sunk p-2.5">
            <div className="flex items-center justify-between px-0.5">
              <span className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
                <span
                  className={`size-[7px] rounded-full ${runningTasks.length > 0 ? "bg-accent run-dot" : "bg-fg-muted"}`}
                  aria-hidden="true"
                />
                Running
              </span>
              <span className="text-[11px] text-fg-muted tabular-nums">{runningTasks.length}</span>
            </div>
            {runningTasks.length === 0 ? (
              <div className="px-0.5 py-2 text-[11px] text-fg-muted">No running tasks</div>
            ) : (
              runningTasks.map((task) => renderTaskCard(task))
            )}
          </div>

          <div className="flex max-h-[240px] flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-sunk p-2.5">
            <div className="flex items-center justify-between px-0.5">
              <span className="text-[12px] font-medium text-fg">Review</span>
              <span className="text-[11px] text-fg-muted tabular-nums">{reviewTasks.length}</span>
            </div>
            {reviewTasks.length === 0 ? (
              <div className="px-0.5 py-2 text-[11px] text-fg-muted">Nothing in review</div>
            ) : (
              reviewTasks.map((task) => renderTaskCard(task))
            )}
          </div>

          <div className="flex max-h-[240px] flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-sunk p-2.5">
            <div className="flex items-center justify-between px-0.5">
              <span className="flex items-center gap-1.5 text-[12px] font-medium text-fg">
                Done
                {failedTasks.length > 0 && (
                  <span className="rounded-md bg-danger/12 px-1.5 py-px text-[11px] font-medium text-danger">
                    {failedTasks.length} failed
                  </span>
                )}
              </span>
              <span className="text-[11px] text-fg-muted tabular-nums">{doneTasks.length}</span>
            </div>
            {failedTasks.map((task) => renderTaskCard(task, { failed: true }))}
            {doneTasks.length === 0 && failedTasks.length === 0 ? (
              <div className="px-0.5 py-2 text-[11px] text-fg-muted">No completed tasks</div>
            ) : (
              doneTasks.map((task) => renderTaskCard(task, { muted: true }))
            )}
          </div>
        </section>

        {/* Agent list beside mono live log */}
        <section className="grid min-h-0 flex-1 grid-cols-[280px_minmax(0,1fr)] gap-3">
          <div className="flex min-h-0 flex-col overflow-hidden rounded-lg border border-line bg-page">
            <div className="flex shrink-0 items-center justify-between border-b border-line bg-sunk px-3 py-2">
              <span className="text-[12px] font-medium text-fg">Agents</span>
              {selectedAgentId && (
                <button
                  type="button"
                  onClick={() => setSelectedAgentId(null)}
                  className="text-[11px] text-fg-muted hover:text-fg hover:underline"
                >
                  Show all
                </button>
              )}
            </div>
            <div className="min-h-0 flex-1 divide-y divide-line overflow-y-auto">
              {activeJob.agents.map((agent) => {
                const dot = agentDotProps(agent.status);
                const chip = providerMeta(agent.provider);
                const currentTask = agent.currentTaskId ? taskById.get(agent.currentTaskId) : undefined;
                const isSelected = selectedAgentId === agent.id;
                const canStop = agent.status === "running" && !isOrchestratorAgent(agent);
                const isStopping = stoppingAgents.has(agent.id);

                return (
                  // The row is not itself a button: the filter toggle and Stop are sibling
                  // buttons (a button inside role="button" is invalid for screen readers).
                  <div
                    key={agent.id}
                    onClick={() => toggleAgentFilter(agent.id)}
                    className={`flex cursor-pointer items-start justify-between gap-2 px-3 py-2 transition-colors ${
                      isSelected ? "bg-selected" : "hover:bg-hover"
                    }`}
                  >
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        toggleAgentFilter(agent.id);
                      }}
                      aria-pressed={isSelected}
                      aria-label={`Show only ${agent.role}'s log`}
                      className="min-w-0 flex-1 rounded-sm text-left"
                    >
                      <div className="flex items-center gap-1.5">
                        <span
                          className={`size-[7px] shrink-0 rounded-full ${dot.dotClass}`}
                          title={dot.label}
                          aria-label={dot.label}
                          role="img"
                        />
                        <span className="truncate text-[12px] font-medium text-fg">{agent.role}</span>
                        <span
                          className={`ml-auto shrink-0 rounded-md px-1.5 py-0.5 text-[11px] font-medium ${chip.chipClass}`}
                        >
                          {chip.label}
                        </span>
                      </div>
                      <div className="mt-0.5 truncate pl-3.5 text-[11px] text-fg-muted">
                        {currentTask ? currentTask.title : dot.label}
                      </div>
                    </button>

                    {canStop && (
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          handleStopAgent(activeJob.id, agent.id);
                        }}
                        title={`Stop ${agent.role}`}
                        className="shrink-0 rounded-md px-1.5 py-0.5 text-[11px] text-danger transition-colors hover:bg-hover"
                      >
                        {isStopping ? "Stopping…" : "Stop"}
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
          </div>

          <div className="flex min-h-0 flex-col overflow-hidden rounded-lg border border-line bg-sunk">
            <div className="flex shrink-0 items-center justify-between border-b border-line bg-page px-3 py-2">
              <div className="flex items-center gap-2">
                <span className="text-[12px] font-medium text-fg">Live log</span>
                <span className="rounded-md border border-line bg-sunk px-1.5 py-0.5 text-[11px] text-fg-muted">
                  {selectedAgent ? selectedAgent.role : "All agents"}
                </span>
              </div>
              {selectedAgent && (
                <button
                  type="button"
                  onClick={() => setSelectedAgentId(null)}
                  className="text-[11px] text-fg-muted hover:text-fg hover:underline"
                >
                  Clear filter
                </button>
              )}
            </div>
            <div
              ref={logBoxRef}
              aria-live="polite"
              className="min-h-0 flex-1 space-y-1 overflow-y-auto p-3 font-mono text-[11.5px] leading-[1.6]"
            >
              {filteredLogs.length === 0 ? (
                <div className="text-fg-muted">
                  {selectedAgent
                    ? `No log lines yet for ${selectedAgent.role}.`
                    : "Waiting for agent activity…"}
                </div>
              ) : (
                filteredLogs.map((entry) => (
                  <div key={entry.id} className="flex gap-2">
                    <span className="shrink-0 text-fg-muted tabular-nums">[{entry.ts}]</span>
                    <span className={`shrink-0 font-medium ${entry.textClass}`}>{entry.who}:</span>
                    <span className="break-all text-fg-2">{entry.text}</span>
                  </div>
                ))
              )}
            </div>
          </div>
        </section>
      </div>

      <StartJobDialog
        open={startDialogOpen}
        onClose={() => setStartDialogOpen(false)}
        onStarted={(job) => {
          setJobs((prev) => upsertJob(prev, job));
          setSelectedJobId(job.id);
          setSelectedAgentId(null);
          setActionError(null);
        }}
        projectFolders={knownFolders}
        defaultFolder={prefillFolder}
        defaultGoal={prefillGoal}
        rosters={rosters}
      />
    </main>
  );
}
