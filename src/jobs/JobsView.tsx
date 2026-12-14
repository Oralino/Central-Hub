// Jobs screen (T-013 / T-014, redesigned in T-021 after mockups/03-jobs.png): the job list on
// the left; on the right the chosen job's metrics, timeline, task board, agents and live log.
// Live state comes from useJobFeed; this file owns selection, filters and the job actions.
import { lazy, Suspense, useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, Callout, EmptyState, Icon, Segmented } from "../ui";
import { ReviewTab } from "../review/ReviewTab";
import { GateBanner } from "../review/GateBanner";
import type { ReviewState } from "../review/api";
import { gateMode } from "../review/display";
import { useNow } from "../lib/useNow";
import { api } from "./client";
import type { AgentState, Job, Task } from "./api";
import { AgentPanel } from "./AgentPanel";
import { bucketTasks, gateBlock, isJobActive, jobStatusBadge, upsertJob, waitingJobCount } from "./display";
import { JobList } from "./JobList";
import { JobMetrics, type JobLimitConfig } from "./JobMetrics";
import { JobTimeline } from "./JobTimeline";
import { LiveLog } from "./LiveLog";
import StartJobDialog, { type RosterPresetOption } from "./StartJobDialog";
import { TaskBoard } from "./TaskBoard";
import { publishJobLogs, publishJobs } from "./logStore";
import { useJobFeed } from "./useJobFeed";

// Loaded on first use, so xterm stays out of the main bundle (T-094).
const TerminalsDock = lazy(() => import("./TerminalsDock").then((m) => ({ default: m.TerminalsDock })));

export type { JobLimitConfig };

export interface JobFocusRequest {
  id: string;
  seq: number;
  job?: Job;
  focus?: boolean;
  /** Also filter the log to this task's agent (a "Needs you" row or a toast for a task, T-090). */
  taskId?: string;
}

export interface JobsViewProps {
  jobRequest?: JobFocusRequest | null;
  projectFolders?: string[];
  rosters?: RosterPresetOption[];
  limitConfig?: JobLimitConfig;
  onOpenSettings?: () => void;
  /** Opens Settings on Build-job workers, for a permission block. */
  onOpenWorkerSettings?: () => void;
  onRunningCountChange?: (count: number) => void;
  /** How many jobs wait on a review or QA prompt (the amber count on the sidebar's Jobs row). */
  onWaitingCountChange?: (count: number) => void;
  onJobsChange?: (jobs: Job[]) => void;
  /** False while another view is shown; JobsView stays mounted so logs and live updates
   * survive leaving the tab (App keeps it mounted and hidden). */
  visible?: boolean;
}

export default function JobsView({
  jobRequest = null,
  projectFolders = [],
  rosters,
  limitConfig,
  onOpenSettings,
  onOpenWorkerSettings,
  onRunningCountChange,
  onWaitingCountChange,
  onJobsChange,
  visible = true,
}: JobsViewProps) {
  const { jobs, setJobs, loading, loadError, liveError, logsByJob } = useJobFeed();
  const [selectedJobId, setSelectedJobId] = useState<string | null>(jobRequest?.id ?? null);
  const [filterAgentId, setFilterAgentId] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [startDialog, setStartDialog] = useState<{ goal: string; folder: string | null } | null>(null);
  const [jobTab, setJobTab] = useState<"overview" | "review">("overview");
  const [cancellingJob, setCancellingJob] = useState(false);
  const [stoppingAgents, setStoppingAgents] = useState<Set<string>>(() => new Set());
  const jobsRef = useRef(jobs);
  jobsRef.current = jobs;

  useEffect(() => {
    if (!jobRequest) return;
    const started = jobRequest.job;
    if (started) setJobs((prev) => upsertJob(prev, started));
    if (jobRequest.focus !== false) selectJob(jobRequest.id);
    const assignee = jobsRef.current
      .find((j) => j.id === jobRequest.id)
      ?.tasks.find((t) => t.id === jobRequest.taskId)?.assigneeId;
    if (assignee) setFilterAgentId(assignee);
  }, [jobRequest, setJobs]);

  // The artifacts panel's agent log tabs read the logs and jobs from here (T-084).
  useEffect(() => publishJobLogs(logsByJob), [logsByJob]);
  useEffect(() => publishJobs(jobs), [jobs]);

  useEffect(() => {
    onJobsChange?.(jobs);
    // A blocked job is live but not running: "N running" in the sidebar stays about blue work.
    onRunningCountChange?.(jobs.filter((j) => isJobActive(j) && j.status !== "blocked").length);
    onWaitingCountChange?.(waitingJobCount(jobs));
  }, [jobs, onRunningCountChange, onWaitingCountChange, onJobsChange]);

  const activeJob = jobs.find((j) => j.id === selectedJobId) ?? jobs[0] ?? null;
  const now = useNow(1000, visible && activeJob !== null && isJobActive(activeJob));

  // Drop the agent filter when the shown job has no such agent.
  useEffect(() => {
    if (filterAgentId && !activeJob?.agents.some((a) => a.id === filterAgentId)) setFilterAgentId(null);
  }, [activeJob, filterAgentId]);

  const knownFolders = useMemo(() => {
    const set = new Set<string>(projectFolders);
    for (const j of jobs) if (j.repoPath) set.add(j.repoPath);
    return Array.from(set);
  }, [projectFolders, jobs]);

  function selectJob(jobId: string) {
    setSelectedJobId(jobId);
    setFilterAgentId(null);
    setActionError(null);
  }

  function openStartDialog(goal = "", folder: string | null = null) {
    setStartDialog({ goal, folder: folder ?? activeJob?.repoPath ?? projectFolders[0] ?? null });
  }

  async function runJobAction(action: () => Promise<Job>) {
    setActionError(null);
    try {
      const updated = await action();
      setJobs((prev) => upsertJob(prev, updated));
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    }
  }

  async function cancelJob(job: Job) {
    if (cancellingJob) return;
    setCancellingJob(true);
    await runJobAction(() => api.cancelJob(job.id));
    setCancellingJob(false);
  }

  async function stopAgent(jobId: string, agentId: string) {
    if (stoppingAgents.has(agentId)) return;
    setStoppingAgents((prev) => new Set(prev).add(agentId));
    await runJobAction(() => api.cancelAgent(jobId, agentId));
    setStoppingAgents((prev) => {
      const next = new Set(prev);
      next.delete(agentId);
      return next;
    });
  }

  // A task returned by take over or hand back (T-094); the task_updated event says the same.
  const replaceTask = (jobId: string, task: Task) =>
    setJobs((prev) =>
      prev.map((j) => (j.id === jobId ? { ...j, tasks: j.tasks.map((t) => (t.id === task.id ? task : t)) } : j)),
    );

  const toggleAgentFilter = (agentId: string) => setFilterAgentId((prev) => (prev === agentId ? null : agentId));

  const startJobDialog = (
    <StartJobDialog
      open={startDialog !== null}
      onClose={() => setStartDialog(null)}
      onStarted={(job) => {
        setJobs((prev) => upsertJob(prev, job));
        selectJob(job.id);
      }}
      projectFolders={knownFolders}
      defaultFolder={startDialog?.folder ?? null}
      defaultGoal={startDialog?.goal ?? ""}
      rosters={rosters}
    />
  );

  if (!activeJob) {
    return (
      <main data-area="chat" className="flex min-h-0 flex-col bg-bg">
        <header className="flex h-14 shrink-0 items-center justify-between border-b border-line px-6">
          <h1 className="text-title text-text">Jobs</h1>
        </header>
        <div className="flex flex-1 flex-col items-center justify-center">
          {loading ? (
            <p className="text-[13px] text-text-muted">Loading jobs…</p>
          ) : (
            <EmptyState
              icon="jobs"
              title="No build jobs yet"
              action={
                <Button icon="play" onClick={() => openStartDialog()}>
                  Start job
                </Button>
              }
            >
              Start a job to run an orchestrator and workers on an isolated git branch without touching your checked-out
              branch.
              {loadError && (
                <span role="alert" className="mt-2 block text-[12px] text-danger">
                  {loadError}
                </span>
              )}
            </EmptyState>
          )}
        </div>
        {startJobDialog}
      </main>
    );
  }

  const buckets = bucketTasks(activeJob.tasks);
  const agentsById = new Map<string, AgentState>(activeJob.agents.map((a) => [a.id, a]));
  const tasksById = new Map<string, Task>(activeJob.tasks.map((t) => [t.id, t]));
  const filterAgent = filterAgentId ? (agentsById.get(filterAgentId) ?? null) : null;
  const logs = logsByJob[activeJob.id] ?? [];
  const errorText = actionError || liveError || activeJob.error;
  // A review or QA prompt has its own banner; any other block keeps the plain "Blocked" notice.
  const gateWaiting = gateBlock(activeJob) !== null && gateMode(activeJob) !== null;
  const setReview = (review: ReviewState) =>
    setJobs((prev) => prev.map((j) => (j.id === activeJob.id ? { ...j, review } : j)));

  return (
    <main data-area="chat" className="grid min-h-0 grid-cols-[264px_minmax(0,1fr)] bg-bg">
      <JobList jobs={jobs} selectedId={activeJob.id} onSelect={selectJob} onNewJob={() => openStartDialog()} />

      <div className="flex min-h-0 flex-col">
        <JobHeader
          job={activeJob}
          cancelling={cancellingJob}
          onCancel={() => void cancelJob(activeJob)}
          onRestart={() => openStartDialog(activeJob.goal, activeJob.repoPath)}
        />

        <div className="flex shrink-0 items-center px-6 pt-3">
          <Segmented
            aria-label="Job view"
            value={jobTab}
            onChange={setJobTab}
            options={[
              { value: "overview", label: "Overview" },
              {
                value: "review",
                label: "Review",
                marker: gateWaiting ? { icon: "pause", label: "waiting for you" } : undefined,
              },
            ]}
          />
        </div>

        {jobTab === "review" && (
          <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6 py-5">
            {errorText && (
              <Callout tone="danger" className="shrink-0">
                {errorText}
              </Callout>
            )}
            <ReviewTab
              job={activeJob}
              visible={visible}
              onJobChange={(updated) => setJobs((prev) => upsertJob(prev, updated))}
            />
          </div>
        )}

        <div
          className={`${jobTab === "review" ? "hidden" : "flex"} min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-6 py-5`}
        >
          {activeJob.status === "blocked" && !gateWaiting && (
            <Callout tone="warning" icon="pause" className="shrink-0">
              <span className="font-medium">Blocked: </span>
              {activeJob.blocked?.reason || "This job is waiting for you."}
            </Callout>
          )}
          <GateBanner
            job={activeJob}
            onState={setReview}
            onOpenReviewTab={() => setJobTab("review")}
            onCancelJob={() => void cancelJob(activeJob)}
            cancelling={cancellingJob}
          />
          {errorText && (
            <Callout tone="danger" className="shrink-0">
              {errorText}
            </Callout>
          )}
          {activeJob.summary && activeJob.status === "completed" && (
            <Callout tone="success" className="shrink-0">
              {activeJob.summary}
            </Callout>
          )}

          <JobMetrics job={activeJob} buckets={buckets} limits={limitConfig} onOpenSettings={onOpenSettings} />
          <JobTimeline job={activeJob} nowMs={now} />
          <TaskBoard
            jobId={activeJob.id}
            onTaskChange={(task) => replaceTask(activeJob.id, task)}
            onOpenWorkerSettings={onOpenWorkerSettings}
            repoPath={activeJob.repoPath}
            jobBranch={activeJob.jobBranch}
            skips={activeJob.review?.skips}
            buckets={buckets}
            total={activeJob.tasks.length}
            agentsById={agentsById}
            filterAgentId={filterAgentId}
            onToggleAgent={toggleAgentFilter}
          />

          <section className="grid h-[340px] shrink-0 grid-cols-[300px_minmax(0,1fr)] gap-3">
            <AgentPanel
              jobId={activeJob.id}
              agents={activeJob.agents}
              tasksById={tasksById}
              filterAgentId={filterAgentId}
              stoppingIds={stoppingAgents}
              onToggleAgent={toggleAgentFilter}
              onClearFilter={() => setFilterAgentId(null)}
              onStop={(agentId) => void stopAgent(activeJob.id, agentId)}
            />
            <LiveLog
              entries={filterAgentId ? logs.filter((l) => l.agentId === filterAgentId) : logs}
              agentName={filterAgent?.role ?? null}
              onClearFilter={() => setFilterAgentId(null)}
              visible={visible}
            />
          </section>
        </div>

        <Suspense fallback={null}>
          <TerminalsDock job={activeJob} logs={logs} onTaskChange={replaceTask} />
        </Suspense>
      </div>

      {startJobDialog}
    </main>
  );
}

function JobHeader({
  job,
  cancelling,
  onCancel,
  onRestart,
}: {
  job: Job;
  cancelling: boolean;
  onCancel: () => void;
  onRestart: () => void;
}) {
  const badge = jobStatusBadge(job.status, job.blocked?.kind);
  return (
    <header className="flex shrink-0 items-center justify-between gap-4 border-b border-line px-6 py-3">
      <div className="min-w-0">
        <div className="flex items-center gap-2.5">
          <h2 className="truncate text-title text-text">{job.title}</h2>
          <span role="status" aria-live="polite">
            <Badge tone={badge.tone} dot={badge.dot}>
              {badge.label}
            </Badge>
          </span>
        </div>
        <div className="mt-1 flex flex-wrap items-center gap-2 font-mono text-[11px] text-text-muted">
          <span className="inline-flex items-center gap-1">
            <Icon name="branch" size={12} />
            {job.jobBranch}
          </span>
          {job.rosterName && (
            <>
              <span aria-hidden="true">·</span>
              <span className="font-sans">{job.rosterName}</span>
            </>
          )}
          <span aria-hidden="true">·</span>
          <span className="truncate" title={job.repoPath}>
            {job.repoPath}
          </span>
        </div>
      </div>
      {isJobActive(job) ? (
        <Button size="sm" variant="danger" icon="stop" busy={cancelling} onClick={onCancel}>
          {cancelling ? "Cancelling…" : "Cancel job"}
        </Button>
      ) : (
        <Button size="sm" icon="refresh" onClick={onRestart}>
          Start again
        </Button>
      )}
    </header>
  );
}
