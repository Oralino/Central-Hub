// Jobs & Live Progress screen (T-013 / T-014). Matches jobs-mockup.html and DESIGN.md.
import { useEffect, useMemo, useRef, useState } from "react";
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
import { Badge, Button, EmptyState, Icon, ProviderMark, SectionHeader, StatusDot, inputClass, toProvider, type Status, type Tone } from "../ui";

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
  ],
};

function jobStatusChipProps(status: JobStatus): { label: string; tone: Tone; dot: Status } {
  switch (status) {
    case "running":
      return { label: "Running", tone: "accent", dot: "running" };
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

function agentDotProps(status: AgentStatus): { label: string; status: Status } {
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
        return { who: "Assistant", textClass: "text-provider-claude" };
      }
      return { who: agentId || "Hub", textClass: "text-text" };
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
      <main className="flex min-h-0 flex-col bg-bg">
        <header className="flex h-14 shrink-0 items-center justify-between border-b border-line px-6">
          <h1 className="text-[15px] font-semibold tracking-[-.01em] text-text">Jobs</h1>
        </header>
        <div className="flex flex-1 items-center justify-center text-[13px] text-text-muted">Loading jobs…</div>
      </main>
    );
  }

  if (!activeJob) {
    return (
      <main className="flex min-h-0 flex-col bg-bg">
        <header className="flex h-14 shrink-0 items-center justify-between border-b border-line px-6">
          <h1 className="text-[15px] font-semibold tracking-[-.01em] text-text">Jobs</h1>
          <Button variant="primary" size="sm" icon="plus" onClick={() => openNewJobDialog()}>
            Start job
          </Button>
        </header>

        <div className="flex flex-1 flex-col items-center justify-center">
          <EmptyState
            icon="jobs"
            title="No build jobs yet"
            action={
              <Button icon="play" onClick={() => openNewJobDialog()}>
                Start job
              </Button>
            }
          >
            Start a job to run an orchestrator and workers on an isolated git branch without touching your checked-out branch.
            {loadError && (
              <span role="alert" className="mt-2 block text-[12px] text-danger">
                {loadError}
              </span>
            )}
          </EmptyState>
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

  const activeAgents = activeJob.agents.filter((a) => a.status === "running").length;
  const taskPct = activeJob.tasks.length > 0 ? (doneTasks.length / activeJob.tasks.length) * 100 : 0;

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

  const selectedAgent = selectedAgentId ? agentById.get(selectedAgentId) ?? null : null;

  function renderTaskCard(task: Task, opts?: { muted?: boolean; failed?: boolean }) {
    const assignee = task.assigneeId ? agentById.get(task.assigneeId) : undefined;
    const chipMeta = providerMeta(assignee?.provider ?? "");
    const mark = toProvider(assignee?.provider ?? "");
    const isFiltered = Boolean(task.assigneeId && selectedAgentId === task.assigneeId);

    return (
      <button
        key={task.id}
        type="button"
        onClick={() => toggleAgentFilter(task.assigneeId)}
        title={task.reviewNote || task.summary || task.description || task.title}
        className={`w-full rounded-md border bg-surface-sunk px-3 py-2.5 text-left dark:bg-surface-raised transition-colors hover:border-line-strong ${
          opts?.failed ? "border-danger" : isFiltered ? "border-accent" : "border-line"
        }`}
      >
        <div className={`text-[13px] leading-snug ${opts?.muted ? "text-text-tertiary" : "text-text"}`}>
          <span className="mr-1.5 font-mono text-[11px] text-text-muted">{task.id}</span>
          {task.title}
        </div>
        {opts?.failed && (task.reviewNote || task.summary) && (
          <div className="mt-1 truncate text-[11px] text-danger">{task.reviewNote || task.summary}</div>
        )}
        <div className="mt-2 flex items-center justify-between gap-1.5">
          <span className="flex min-w-0 items-center gap-1.5 text-[12px] text-text-tertiary">
            {mark && <ProviderMark provider={mark} size="sm" />}
            <span className="truncate">
              {task.assigneeRole || assignee?.role || "Unassigned"}
              {chipMeta.billed ? " · API $" : ""}
            </span>
          </span>
          {opts?.failed ? (
            <StatusDot status="failed" label />
          ) : opts?.muted ? (
            <span className="shrink-0 font-mono text-[11px] text-text-muted">{task.mergedCommit ? "merged" : "done"}</span>
          ) : null}
        </div>
      </button>
    );
  }

  const columns: { title: string; status: Status; tasks: Task[]; empty: string; extra?: Task[] }[] = [
    { title: "Queued", status: "queued", tasks: queuedTasks, empty: "No queued tasks" },
    { title: "Running", status: "running", tasks: runningTasks, empty: "No running tasks" },
    { title: "Review", status: "review", tasks: reviewTasks, empty: "Nothing in review" },
    { title: "Done", status: "done", tasks: doneTasks, empty: "No completed tasks", extra: failedTasks },
  ];

  return (
    <main className="flex min-h-0 flex-col bg-bg">
      <header className="flex shrink-0 items-center justify-between gap-4 border-b border-line px-6 py-3">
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
                className={`${inputClass({ size: "sm" })} max-w-[420px] truncate text-[14px] font-semibold`}
              >
                {jobs.map((j) => (
                  <option key={j.id} value={j.id}>
                    {j.title} ({j.id})
                  </option>
                ))}
              </select>
            ) : (
              <h1 className="truncate text-[17px] font-semibold tracking-[-.01em] text-text">{activeJob.title}</h1>
            )}
            <span role="status" aria-live="polite">
              <Badge tone={statusChip.tone} dot={statusChip.dot}>
                {statusChip.label}
              </Badge>
            </span>
          </div>

          <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-[11px] text-text-muted">
            <span className="inline-flex items-center gap-1">
              <Icon name="branch" size={12} />
              {activeJob.jobBranch}
            </span>
            {activeJob.rosterName && (
              <>
                <span aria-hidden="true">·</span>
                <span className="font-sans">{activeJob.rosterName}</span>
              </>
            )}
            <span aria-hidden="true">·</span>
            <span className="truncate" title={activeJob.repoPath}>
              {activeJob.repoPath}
            </span>
          </div>
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Button size="sm" icon="plus" onClick={() => openNewJobDialog()}>
            Start job
          </Button>
          {isJobActive ? (
            <Button size="sm" variant="danger" icon="stop" busy={cancellingJob} onClick={() => handleCancelJob(activeJob)}>
              {cancellingJob ? "Cancelling…" : "Cancel job"}
            </Button>
          ) : (
            <Button size="sm" icon="refresh" onClick={() => openNewJobDialog(activeJob.goal, activeJob.repoPath)}>
              Start again
            </Button>
          )}
        </div>
      </header>

      <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-hidden px-6 py-5">
        {(actionError || activeJob.error) && (
          <div role="alert" className="flex shrink-0 items-start gap-2 rounded-md border border-danger bg-danger-tint px-3 py-2 text-[12px] text-danger">
            <Icon name="alert" size={14} className="mt-px shrink-0" />
            {actionError || activeJob.error}
          </div>
        )}

        {activeJob.summary && activeJob.status === "completed" && (
          <div className="flex shrink-0 items-start gap-2 rounded-md border border-line bg-surface-card px-3 py-2 text-[12px] text-text-secondary">
            <Icon name="check" size={14} className="mt-px shrink-0 text-success" />
            {activeJob.summary}
          </div>
        )}

        <section className="grid shrink-0 grid-cols-4 gap-3" aria-label="Job metrics">
          <MetricTile
            label="Tasks"
            value={`${doneTasks.length} / ${activeJob.tasks.length}`}
            bar={{ pct: taskPct, className: "bg-success" }}
            sub={
              <>
                {runningTasks.length} running · {reviewTasks.length} review · {queuedTasks.length} queued
                {failedTasks.length > 0 && <span className="text-danger"> · {failedTasks.length} failed</span>}
              </>
            }
          />
          <MetricTile
            label="Tokens"
            value={formatTokens(usage.totalTokens)}
            bar={{ pct: usage.totalTokens > 0 ? (usage.outputTokens / usage.totalTokens) * 100 : 0, className: "bg-accent" }}
            sub={
              <span className="font-mono">
                {formatTokens(usage.inputTokens)} in · {formatTokens(usage.outputTokens)} out
              </span>
            }
          />
          <MetricTile
            label="API cost"
            value={formatUsd(usage.apiCostUsd)}
            bar={
              limitPct !== null
                ? {
                    pct: limitPct,
                    className: limitPct >= 100 ? "bg-danger" : limitPct >= 80 ? "bg-warning" : "bg-text",
                  }
                : undefined
            }
            sub={limitPct !== null ? `${limitPct}% · ${limitSub}` : "API-billed only (plan separate)"}
            action={
              onOpenSettings ? (
                <button type="button" onClick={onOpenSettings} className="text-[11px] text-text-muted hover:text-text">
                  {limitPct !== null ? "Limit" : "Set limit"}
                </button>
              ) : undefined
            }
          />
          <MetricTile
            label="Agents"
            value={`${activeAgents} / ${activeJob.agents.length}`}
            bar={{
              pct: activeJob.agents.length > 0 ? (activeAgents / activeJob.agents.length) * 100 : 0,
              className: "bg-accent",
            }}
            sub={limitPct === null ? limitSub : `${activeJob.agents.length - activeAgents} not running`}
          />
        </section>

        <section className="flex shrink-0 flex-col gap-3" aria-label="Task board">
          <SectionHeader title="Task board" meta={`${activeJob.tasks.length} tasks`} />
          <div className="grid grid-cols-4 gap-3">
            {columns.map((col) => (
              <div key={col.title} className="flex max-h-[260px] flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-surface-card p-2.5">
                <div className="flex items-center gap-2 px-1 py-0.5">
                  <StatusDot status={col.status === "running" && col.tasks.length === 0 ? "queued" : col.status} />
                  <span className="text-[12px] font-medium text-text">{col.title}</span>
                  <span className="font-mono text-[11px] text-text-muted tabular-nums">{col.tasks.length}</span>
                  {col.extra && col.extra.length > 0 && (
                    <span className="ml-auto">
                      <Badge tone="danger" dot="failed">
                        {col.extra.length} failed
                      </Badge>
                    </span>
                  )}
                </div>
                {col.extra?.map((task) => renderTaskCard(task, { failed: true }))}
                {col.tasks.length === 0 && !(col.extra && col.extra.length > 0) ? (
                  <div className="px-1 py-2 text-[12px] text-text-muted">{col.empty}</div>
                ) : (
                  col.tasks.map((task) => renderTaskCard(task, col.status === "done" ? { muted: true } : undefined))
                )}
              </div>
            ))}
          </div>
        </section>

        <section className="grid min-h-0 flex-1 grid-cols-[300px_minmax(0,1fr)] gap-3">
          <div className="flex min-h-0 flex-col gap-2.5">
            <SectionHeader
              title="Agents"
              action={
                selectedAgentId ? (
                  <Button variant="ghost" size="sm" onClick={() => setSelectedAgentId(null)}>
                    Show all
                  </Button>
                ) : undefined
              }
            />
            <div className="min-h-0 flex-1 divide-y divide-line overflow-y-auto rounded-lg border border-line bg-surface-card">
              {activeJob.agents.map((agent) => {
                const dot = agentDotProps(agent.status);
                const chip = providerMeta(agent.provider);
                const mark = toProvider(agent.provider);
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
                    className={`flex cursor-pointer items-center gap-2.5 px-3 py-2.5 transition-colors ${
                      isSelected ? "bg-surface-raised" : "hover:bg-surface-raised"
                    }`}
                  >
                    {mark ? <ProviderMark provider={mark} /> : <span className="size-6 shrink-0" />}
                    <button
                      type="button"
                      onClick={(e) => {
                        e.stopPropagation();
                        toggleAgentFilter(agent.id);
                      }}
                      aria-pressed={isSelected}
                      aria-label={`Show only ${agent.role}'s log`}
                      className="min-w-0 flex-1 rounded-xs text-left"
                    >
                      <div className="flex items-center gap-2">
                        <span className="truncate text-[13px] font-medium text-text">{agent.role}</span>
                        <span className="ml-auto shrink-0">
                          <StatusDot status={dot.status} label={dot.label} />
                        </span>
                      </div>
                      <div className="mt-0.5 truncate text-[12px] text-text-muted">
                        {currentTask ? currentTask.title : chip.label}
                      </div>
                    </button>

                    {canStop && (
                      <Button
                        size="sm"
                        variant="danger"
                        busy={isStopping}
                        title={`Stop ${agent.role}`}
                        onClick={(e) => {
                          e.stopPropagation();
                          handleStopAgent(activeJob.id, agent.id);
                        }}
                      >
                        {isStopping ? "Stopping…" : "Stop"}
                      </Button>
                    )}
                  </div>
                );
              })}
            </div>
          </div>

          <div className="flex min-h-0 flex-col gap-2.5">
            <SectionHeader
              title="Live log"
              meta={selectedAgent ? selectedAgent.role : "all agents"}
              action={
                selectedAgent ? (
                  <Button variant="ghost" size="sm" onClick={() => setSelectedAgentId(null)}>
                    Clear filter
                  </Button>
                ) : undefined
              }
            />
            <div
              ref={logBoxRef}
              aria-live="polite"
              className="min-h-0 flex-1 space-y-1 overflow-y-auto rounded-lg border border-line bg-surface-sunk p-3.5 font-mono text-[12px] leading-[1.65]"
            >
              {filteredLogs.length === 0 ? (
                <div className="text-text-muted">
                  {selectedAgent ? `No log lines yet for ${selectedAgent.role}.` : "Waiting for agent activity…"}
                </div>
              ) : (
                filteredLogs.map((entry) => (
                  <div key={entry.id} className="flex gap-2.5">
                    <span className="shrink-0 text-text-muted tabular-nums">{entry.ts}</span>
                    <span className={`shrink-0 ${entry.textClass}`}>{entry.who}</span>
                    <span className="break-all text-text-secondary">{entry.text}</span>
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

// One headline number for the job: label, value, a thin bar and a sub line (StatCard family).
function MetricTile({
  label,
  value,
  sub,
  bar,
  action,
}: {
  label: string;
  value: string;
  sub: React.ReactNode;
  bar?: { pct: number; className: string };
  action?: React.ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-2.5 rounded-lg border border-line bg-surface-card p-4">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium tracking-[.04em] text-text-tertiary uppercase">{label}</span>
        {action}
      </div>
      <div className="text-[28px] leading-none font-light tracking-[-.02em] text-text tabular-nums">{value}</div>
      <div className="h-[3px] overflow-hidden rounded-full bg-surface-raised">
        {bar && (
          <div
            className={`h-full rounded-full transition-[width] duration-300 ease-out ${bar.className}`}
            style={{ width: `${Math.min(100, Math.max(0, bar.pct))}%` }}
          />
        )}
      </div>
      <div className="truncate text-[12px] text-text-muted">{sub}</div>
    </div>
  );
}
