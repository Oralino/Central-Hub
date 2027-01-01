// The Jobs tab (T-161): the list of jobs, or one job over the full width with a way back. A job has three
// views: Tasks (the answer, the board and the opened task), Activity (when each agent worked and what it
// wrote) and Review. Live state comes from useJobFeed; this file owns what is open and the job's actions.
import { useEffect, useMemo, useRef, useState } from "react";
import { Announcer, Answer, Button, Callout, ConfirmDialog, EmptyState, Segmented } from "../ui";
import { ReviewTab } from "../review/ReviewTab";
import { GateBanner } from "../review/GateBanner";
import type { ReviewState } from "../review/api";
import { gateMode, readyToFinish } from "../review/display";
import { FinishAnswer } from "../review/ReviewAnswer";
import { useNow } from "../lib/useNow";
import { api } from "./client";
import type { Job, Task } from "./api";
import {
  OWNER_CANCEL_TEXT,
  blockedSummary,
  gateBlock,
  heldShellKey,
  isJobActive,
  upsertJob,
  waitingJobCount,
} from "./display";
import { currentTasks } from "./currentTasks";
import { JobActivity } from "./JobActivity";
import { JobAnswer, JobFacts, type JobLimitConfig } from "./JobAnswer";
import { JobList } from "./JobList";
import { mockInitialJob } from "./mockGate";
import StartJobDialog, { type RosterPresetOption } from "./StartJobDialog";
import { TaskBoard } from "./TaskBoard";
import { TaskPanel } from "./TaskPanel";
import { publishJobLogs, publishJobs } from "./logStore";
import { useJobFeed } from "./useJobFeed";

export type { JobLimitConfig };

export interface JobFocusRequest {
  id: string;
  seq: number;
  job?: Job;
  focus?: boolean;
  /** Also open this task (a "Needs you" row or a toast for a task, T-090). */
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

type JobTab = "tasks" | "activity" | "review";

const NO_LOGS: never[] = [];

/** The task shown when a job is opened: the one that waits for the owner, if any. */
const taskInNeed = (job: Job | undefined) => job?.tasks.find((t) => t.status === "blocked")?.id ?? null;

/** The tab inside one Announcer, so a status is said whichever part of the tab shows it. */
export default function JobsView(props: JobsViewProps) {
  return (
    <Announcer>
      <Jobs {...props} />
    </Announcer>
  );
}

function Jobs({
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
  /** The open job; null shows the list. */
  const [jobId, setJobId] = useState<string | null>(jobRequest?.id ?? mockInitialJob());
  const [taskId, setTaskId] = useState<string | null>(null);
  const [tab, setTab] = useState<JobTab>("tasks");
  /** Why cancelling a job failed; shown on that job only. */
  const [cancelError, setCancelError] = useState<{ jobId: string; message: string } | null>(null);
  const [startDialog, setStartDialog] = useState<{ goal: string; folder: string | null } | null>(null);
  const [confirmCancel, setConfirmCancel] = useState(false);
  /** The job being cancelled. */
  const [cancellingId, setCancellingId] = useState<string | null>(null);
  const [stoppingAgents, setStoppingAgents] = useState<Set<string>>(() => new Set());
  const root = useRef<HTMLElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const jobsRef = useRef(jobs);
  jobsRef.current = jobs;

  function openJob(id: string, task: string | null) {
    setJobId(id);
    setTaskId(task);
    setTab("tasks");
    setCancelError(null);
    setConfirmCancel(false);
  }

  useEffect(() => {
    if (!jobRequest) return;
    const started = jobRequest.job;
    if (started) setJobs((prev) => upsertJob(prev, started));
    if (jobRequest.focus === false) return;
    const known = started ?? jobsRef.current.find((j) => j.id === jobRequest.id);
    openJob(jobRequest.id, jobRequest.taskId ?? taskInNeed(known));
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

  // A task that stops being held (handed back, or it ended) closes its shell, whether or not it is on screen.
  // The terminal module is loaded only then, so xterm stays out of the main bundle.
  const heldShells = useRef(new Set<string>());
  useEffect(() => {
    const held = new Set(jobs.flatMap((j) => j.tasks.filter((t) => t.held).map((t) => heldShellKey(j.id, t.id))));
    const ended = [...heldShells.current].filter((key) => !held.has(key));
    heldShells.current = held;
    if (ended.length > 0) void import("../terminal/sessions").then((m) => ended.forEach(m.closeTerminal));
  }, [jobs]);

  const job = jobs.find((j) => j.id === jobId) ?? null;
  // Opening a job replaces the row that had the focus: the heading takes it, so a screen reader says where it is
  // and Tab goes on from there. Not while another control has it, such as a dialog.
  const openedId = job?.id ?? null;
  useEffect(() => {
    if (openedId && visible && document.activeElement === document.body) heading.current?.focus();
  }, [openedId, visible]);
  const task = job?.tasks.find((t) => t.id === taskId) ?? null;
  const now = useNow(1000, visible && (job ? isJobActive(job) : jobs.some(isJobActive)));

  const knownFolders = useMemo(() => {
    const set = new Set<string>(projectFolders);
    for (const j of jobs) if (j.repoPath) set.add(j.repoPath);
    return Array.from(set);
  }, [projectFolders, jobs]);

  // An opened task is brought into view, since it sits below the board.
  function openTask(id: string) {
    setTab("tasks");
    setTaskId(id);
    requestAnimationFrame(() =>
      panel.current?.scrollIntoView({
        block: "nearest",
        behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth",
      }),
    );
  }
  function closeTask() {
    const id = taskId;
    setTaskId(null);
    if (id) focusOn(`[data-task-id="${CSS.escape(id)}"]`);
  }
  function backToList() {
    const id = jobId;
    setJobId(null);
    setTaskId(null);
    setCancelError(null);
    if (id) focusOn(`[data-row-id="${CSS.escape(id)}"]`);
  }
  const focusOn = (selector: string) =>
    requestAnimationFrame(() => root.current?.querySelector<HTMLElement>(selector)?.focus());

  function openStartDialog(goal = "", folder: string | null = null) {
    setStartDialog({ goal, folder: folder ?? job?.repoPath ?? projectFolders[0] ?? null });
  }

  async function cancelJob(id: string) {
    if (cancellingId) return;
    setCancellingId(id);
    setCancelError(null);
    try {
      const updated = await api.cancelJob(id);
      setJobs((prev) => upsertJob(prev, updated));
    } catch (err) {
      setCancelError({ jobId: id, message: err instanceof Error ? err.message : String(err) });
    } finally {
      setCancellingId(null);
      setConfirmCancel(false);
    }
  }

  // Agent ids repeat between jobs of the same team, so a stop is remembered per job. Rejects when the core
  // refuses: TaskPanel says why beside its button.
  async function stopAgent(id: string, agentId: string) {
    const key = `${id}:${agentId}`;
    if (stoppingAgents.has(key)) return;
    setStoppingAgents((prev) => new Set(prev).add(key));
    try {
      const updated = await api.cancelAgent(id, agentId);
      setJobs((prev) => upsertJob(prev, updated));
    } finally {
      setStoppingAgents((prev) => {
        const next = new Set(prev);
        next.delete(key);
        return next;
      });
    }
  }

  // A task returned by take over, hand back or a block action; the task_updated event says the same.
  // A retry returns the fresh task that takes the old one's place, so that one is shown.
  function taskChanged(id: string, changed: Task) {
    setJobs((prev) =>
      prev.map((j) => (j.id === id ? { ...j, tasks: j.tasks.map((t) => (t.id === changed.id ? changed : t)) } : j)),
    );
    setTaskId((open) => (open === null ? null : changed.id));
  }

  const startJobDialog = (
    <StartJobDialog
      open={startDialog !== null}
      onClose={() => setStartDialog(null)}
      onStarted={(started) => {
        setJobs((prev) => upsertJob(prev, started));
        openJob(started.id, null);
      }}
      projectFolders={knownFolders}
      defaultFolder={startDialog?.folder ?? null}
      defaultGoal={startDialog?.goal ?? ""}
      rosters={rosters}
    />
  );

  if (!job) {
    return (
      <main ref={root} data-area="chat" className="flex min-h-0 flex-col bg-bg">
        <header className="flex min-h-14 shrink-0 items-center justify-between gap-3 border-b border-line px-4 py-2 sm:px-6">
          <h1 className="text-title text-text">Jobs</h1>
          {jobs.length > 0 && (
            <Button size="sm" icon="plus" onClick={() => openStartDialog()}>
              New job
            </Button>
          )}
        </header>
        {jobs.length > 0 ? (
          <div className="min-h-0 flex-1 overflow-y-auto px-4 pt-5 pb-7 sm:px-6">
            <div className="@container mx-auto flex max-w-400 flex-col gap-5">
              {liveError && <Callout tone="danger">{liveError}</Callout>}
              <JobsAnswer jobs={jobs} onOpen={(j) => openJob(j.id, taskInNeed(j))} />
              <JobList jobs={jobs} now={now} onOpen={(id) => openJob(id, taskInNeed(jobs.find((j) => j.id === id)))} />
            </div>
          </div>
        ) : (
          <div className="flex flex-1 flex-col items-center justify-center">
            {loading ? (
              <p className="text-[13px] text-text-muted">Loading your jobs</p>
            ) : (
              <EmptyState
                icon="jobs"
                title="No build jobs yet"
                action={
                  <Button icon="plus" onClick={() => openStartDialog()}>
                    New job
                  </Button>
                }
              >
                Give a team a goal. A lead splits it into tasks, and agents work on them on a separate branch, so your
                own branch stays as it is.
                {loadError && (
                  <span role="alert" className="mt-2 block text-[12px] text-danger">
                    {loadError}
                  </span>
                )}
              </EmptyState>
            )}
          </div>
        )}
        {startJobDialog}
      </main>
    );
  }

  const logs = logsByJob[job.id] ?? NO_LOGS;
  /** The job without the tries that were replaced, for the answer and the board. */
  const current = { ...job, tasks: currentTasks(job.tasks) };
  const live = isJobActive(job);
  const mode = gateMode(job);
  const canFinish = readyToFinish(job);
  const gateWaiting = canFinish || (gateBlock(job) !== null && mode !== null);
  // A task that waits for the owner comes before a reviewer or QA that is merely running.
  const showGate = mode !== null && (gateWaiting || taskInNeed(job) === null);
  // A failed or cancelled job says its error in the answer.
  const answered = job.status === "failed" || job.status === "cancelled" || job.error === OWNER_CANCEL_TEXT;
  const cancelling = cancellingId === job.id;
  const failedCancel = cancelError?.jobId === job.id ? cancelError.message : null;
  const errorText = liveError || (answered ? null : job.error);
  const setReview = (review: ReviewState) =>
    setJobs((prev) => prev.map((j) => (j.id === job.id ? { ...j, review } : j)));

  return (
    <main
      ref={root}
      data-area="chat"
      className="flex min-h-0 min-w-0 flex-col bg-bg"
      onKeyDown={(ev) => {
        // Esc closes the open task, but belongs to the shell or a dialog when those have the keyboard.
        if (ev.key !== "Escape" || ev.defaultPrevented || !task || tab !== "tasks") return;
        if ((ev.target as HTMLElement).closest('.xterm, [role="dialog"], [role="menu"]')) return;
        closeTask();
      }}
    >
      <header className="flex min-h-14 shrink-0 flex-wrap items-center gap-x-3.5 gap-y-1.5 border-b border-line px-4 py-2 sm:px-6">
        <div className="flex max-w-full min-w-0 items-center gap-1.5">
          <Button
            variant="ghost"
            size="sm"
            icon="arrow-left"
            className="-ml-2.75"
            aria-label="All jobs"
            title="All jobs"
            onClick={backToList}
          />
          <h1
            ref={heading}
            tabIndex={-1}
            className="truncate rounded-xs text-title text-text outline-none"
            title={job.title}
          >
            {job.title}
          </h1>
        </div>
        <Segmented
          size="sm"
          aria-label="Job view"
          value={tab}
          onChange={setTab}
          options={[
            { value: "tasks", label: "Tasks" },
            { value: "activity", label: "Activity" },
            {
              value: "review",
              label: "Review",
              marker: gateWaiting ? { icon: "pause", label: "waiting for you" } : undefined,
            },
          ]}
        />
        <span className="ml-auto">
          {live ? (
            <Button size="sm" icon="stop" busy={cancelling} onClick={() => setConfirmCancel(true)}>
              Cancel job
            </Button>
          ) : (
            <Button size="sm" icon="refresh" onClick={() => openStartDialog(job.goal, job.repoPath)}>
              Start again
            </Button>
          )}
        </span>
      </header>

      <div key={`${job.id}:${tab}`} className="min-h-0 flex-1 overflow-y-auto px-4 pt-5 pb-7 sm:px-6">
        <div className="@container mx-auto flex max-w-400 flex-col gap-4">
          {failedCancel && (
            <div ref={(el) => el?.scrollIntoView({ block: "nearest" })}>
              <Callout tone="danger">The job could not be cancelled: {failedCancel}</Callout>
            </div>
          )}
          {errorText && <Callout tone="danger">{errorText}</Callout>}
          {tab === "review" && (
            <ReviewTab
              job={job}
              visible={visible}
              onJobChange={(updated) => setJobs((prev) => upsertJob(prev, updated))}
              onCancelJob={() => setConfirmCancel(true)}
              onOpenTask={openTask}
              cancelling={cancelling}
            />
          )}
          {tab === "activity" && <JobActivity job={job} logs={logs} nowMs={now} visible={visible} />}
          {tab === "tasks" && (
            <>
              {showGate ? (
                <GateBanner
                  job={job}
                  onState={setReview}
                  onOpenReviewTab={() => setTab("review")}
                  onCancelJob={() => setConfirmCancel(true)}
                  cancelling={cancelling}
                />
              ) : canFinish ? (
                <FinishAnswer job={job} onJobChange={(updated) => setJobs((prev) => upsertJob(prev, updated))} />
              ) : (
                <JobAnswer job={current} onOpenTask={openTask} onOpenReview={() => setTab("review")} />
              )}
              <JobFacts job={job} nowMs={now} limits={limitConfig} onOpenSettings={onOpenSettings} />
              <TaskBoard
                job={current}
                allTasks={job.tasks}
                logs={logs}
                nowMs={now}
                openId={task?.id ?? null}
                onOpen={(id) => (id === taskId ? closeTask() : openTask(id))}
              />
              {task && (
                <div ref={panel} className="scroll-my-5">
                  <TaskPanel
                    key={`${job.id}:${task.id}`}
                    job={job}
                    task={task}
                    logs={logs}
                    visible={visible}
                    stopping={stoppingAgents.has(`${job.id}:${task.assigneeId}`)}
                    onStop={(agentId) => stopAgent(job.id, agentId)}
                    onTaskChange={(changed) => taskChanged(job.id, changed)}
                    onOpenWorkerSettings={onOpenWorkerSettings}
                    onClose={closeTask}
                  />
                </div>
              )}
            </>
          )}
        </div>
      </div>

      <ConfirmDialog
        open={confirmCancel && live}
        title="Cancel this job?"
        tone="danger"
        confirmLabel="Cancel job"
        cancelLabel="Keep running"
        busy={cancelling}
        onConfirm={() => void cancelJob(job.id)}
        onCancel={() => setConfirmCancel(false)}
      >
        <p>
          All agents stop now. Merged work stays on the job's branch. Work that isn't merged yet is kept on each task's
          own branch.
        </p>
      </ConfirmDialog>
      {startJobDialog}
    </main>
  );
}

/** The answer above the list: the jobs that wait for the owner, else what is running. */
function JobsAnswer({ jobs, onOpen }: { jobs: Job[]; onOpen: (job: Job) => void }) {
  const waiting = jobs.filter((j) => j.status === "blocked");
  const running = jobs.filter((j) => isJobActive(j) && j.status !== "blocked");
  const link = (job: Job) => (
    <Button variant="ghost" size="sm" className="-mx-1 max-w-full" onClick={() => onOpen(job)}>
      <span className="truncate">{job.title}</span>
    </Button>
  );
  if (waiting.length > 0)
    return (
      <Answer
        icon="alert"
        tone="warn"
        title={waiting.length === 1 ? "One job is waiting for you" : `${waiting.length} jobs are waiting for you`}
      >
        {waiting.length === 1 ? (
          <>
            {link(waiting[0])}
            <span className="min-w-0 truncate">{blockedSummary(waiting[0])}</span>
          </>
        ) : (
          <span>They come first below.</span>
        )}
      </Answer>
    );
  if (running.length > 0)
    return (
      <Answer
        icon="jobs"
        tone="running"
        title={running.length === 1 ? "One job is running" : `${running.length} jobs are running`}
      >
        Nothing needs you.
      </Answer>
    );
  return (
    <Answer icon="check" tone="muted" title="Nothing is running">
      <span>Last job:</span>
      {link(jobs[0])}
    </Answer>
  );
}
