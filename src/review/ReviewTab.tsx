// Review view of a job (T-091, T-092, redesigned in T-161): the answer with its buttons, the five steps (Review,
// QA, Pull request, CI, Merge) in a strip, and one section at a time below: Changes, Comments, Checks or Pull
// request, opening on the one the step is about. Every step is started by the owner; Merge asks first.
import { lazy, Suspense, useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Button, Callout, ProviderLogo, Segmented, Spinner, toProvider } from "../ui";
import { JOBS_OWNER, type Artifact } from "../artifacts/store";
import { useFillHeight } from "../lib/useFillHeight";
import type { Job, Task } from "../jobs/api";
import { toTimestampMs } from "../lib/time";
import type { ReviewComment, ReviewState } from "./api";
import { reviewApi } from "./client";
import { CommentsSection } from "./CommentsSection";
import {
  agentName,
  gateMode,
  gateTask,
  latestVerdict,
  reviewerNote,
  reviewOf,
  reviewPhase,
  stripCells,
  timeoutText,
  type StripCell,
} from "./display";
import { MarkIcon } from "./MarkIcon";
import { CiSection, PullRequestCard, PullRequestForm, useAccount, useCi } from "./PullRequest";
import { ReviewAnswer } from "./ReviewAnswer";
import { QaSection, ReviewSwitches } from "./ReviewPanels";
import { setThreadController, type ThreadController } from "./threadStore";

const DiffArtifact = lazy(() => import("../artifacts/DiffArtifact"));

/** How often the state is read again while a review or QA run is going; the core's events do the same job. */
const POLL_MS = 2000;
const MIN_DIFF_HEIGHT = 440;

/** The job's branch as the source of Changes, beside the tasks that wait for review. */
const MERGED = "merged";
const shorten = (text: string) => (text.length > 40 ? `${text.slice(0, 39).trimEnd()}…` : text);

type Section = "changes" | "comments" | "checks" | "pr";

/** The section the job's step is about. */
function sectionFor(job: Job): Section {
  const r = reviewOf(job);
  const phase = reviewPhase(job);
  if (phase === "pr") return job.pr?.state === "open" ? "checks" : "pr";
  if (phase === "qa") return "checks";
  if (job.status === "completed" && (phase === "ready" || phase === "off")) return "pr";
  if (phase === "blocked") return "comments";
  return !r.reviewing && gateMode(job) === "reviewChanges" ? "comments" : "changes";
}

export function ReviewTab({
  job,
  visible = true,
  onJobChange,
  onCancelJob,
  onOpenTask,
  cancelling = false,
}: {
  job: Job;
  visible?: boolean;
  onJobChange: (job: Job) => void;
  onCancelJob: () => void;
  /** Shows a task in Tasks. */
  onOpenTask: (taskId: string) => void;
  cancelling?: boolean;
}) {
  const r = reviewOf(job);
  const ended = job.status === "completed" || job.status === "failed" || job.status === "cancelled";

  // The latest job and callback, so timers and the diff's controller never act on a stale copy.
  const jobRef = useRef(job);
  jobRef.current = job;
  const changeRef = useRef(onJobChange);
  changeRef.current = onJobChange;
  const pushJob = useCallback((next: Job) => changeRef.current(next), []);
  const pushReview = useCallback((review: ReviewState) => changeRef.current({ ...jobRef.current, review }), []);

  // While a review or QA run is going, read the state again every few seconds.
  const going = r.reviewing || r.qaRunning;
  useEffect(() => {
    if (!going) return;
    const id = window.setInterval(() => {
      reviewApi
        .getReviewState(jobRef.current.id)
        .then((next) => {
          if (JSON.stringify(next) !== JSON.stringify(jobRef.current.review)) pushReview(next);
        })
        .catch(() => undefined);
    }, POLL_MS);
    return () => window.clearInterval(id);
  }, [going, job.id, pushReview]);

  // The owner's choice of section holds until the job moves to another step.
  const suggested = sectionFor(job);
  const [section, setSection] = useState<Section>(suggested);
  useEffect(() => setSection(suggested), [suggested]);
  // The diff is made when Changes is first opened, then stays, so a comment being typed is not lost.
  const [diffOpened, setDiffOpened] = useState(false);
  useEffect(() => {
    if (section === "changes") setDiffOpened(true);
  }, [section]);

  // Work under review is not on the job's branch yet, so its own diff is what there is to read. The gate's task
  // is the one the reviewer read; the job's branch comes last, with what was merged before.
  const waiting = job.tasks.filter((t) => t.status === "review" && t.worktreePath && !t.mergedCommit);
  const gate = gateTask(job);
  const underReview = waiting.find((t) => t.id === gate?.id)?.id ?? MERGED;
  const [picked, setSource] = useState<string>(underReview);
  useEffect(() => setSource(underReview), [underReview]);
  // A picked task leaves the list once it is merged or thrown away; the work under review takes its place.
  const source = picked === MERGED || waiting.some((t) => t.id === picked) ? picked : underReview;

  // The diff shows the job's comments under their lines and adds the owner's through this.
  const [focus, setFocus] = useState<ThreadController["focus"]>(null);
  const canWrite = r.config.review && !ended;
  const controller = useMemo<ThreadController>(
    () => ({
      comments: r.comments,
      enabled: canWrite,
      reopens: !r.override && latestVerdict(r) === "approved",
      focus,
      add: async (comment) => {
        await reviewApi.addReviewComment(job.id, comment);
        pushReview(await reviewApi.getReviewState(job.id));
      },
      dismiss: async (commentId) => pushReview(await reviewApi.dismissReviewComment(job.id, commentId)),
    }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [r.comments, canWrite, r.override, r.rounds, focus, job.id, pushReview],
  );
  useEffect(() => setThreadController(job.id, controller), [job.id, controller]);
  useEffect(() => () => setThreadController(job.id, null), [job.id]);
  const showLine = (c: ReviewComment) => {
    setSource(underReview);
    setFocus({ path: c.path, line: c.line, side: c.side });
    setSection("changes");
  };

  const [account, setAccount] = useAccount(job.repoPath);
  const ci = useCi(job, pushJob);
  const open = r.comments.filter((c) => c.status === "open" || c.status === "fixing").length;
  // The text is built from the task summaries, so there is none before the job has finished.
  const canDraft = job.status === "completed" && !job.pr;

  return (
    <div className="flex flex-col gap-5">
      <ReviewAnswer
        job={job}
        account={account}
        ci={ci}
        onState={pushReview}
        onJobChange={pushJob}
        onCancelJob={onCancelJob}
        onOpenTask={onOpenTask}
        cancelling={cancelling}
      />
      {r.error && <Callout tone="danger">{r.error}</Callout>}
      <ReviewStrip job={job} />
      <ReviewFacts job={job} onChange={pushReview} />
      <div className="max-w-full self-start overflow-x-auto">
        <Segmented
          size="sm"
          aria-label="Show"
          value={section}
          onChange={setSection}
          options={[
            { value: "changes", label: "Changes" },
            { value: "comments", label: open > 0 ? `Comments ${open}` : "Comments" },
            { value: "checks", label: "Checks" },
            { value: "pr", label: "Pull request" },
          ]}
        />
      </div>

      {diffOpened && (
        <div hidden={section !== "changes"} className="flex flex-col gap-3">
          {waiting.length > 0 && (
            <div className="max-w-full self-start overflow-x-auto">
              <Segmented
                size="sm"
                aria-label="Whose changes"
                value={source}
                onChange={setSource}
                options={[
                  ...waiting.map((t) => ({ value: t.id, label: shorten(t.title) })),
                  { value: MERGED, label: "Merged so far" },
                ]}
              />
            </div>
          )}
          <JobDiff
            key={`${job.id}:${source}`}
            job={job}
            task={waiting.find((t) => t.id === source) ?? null}
            visible={visible && section === "changes"}
          />
        </div>
      )}
      {section === "comments" && (
        <CommentsSection
          review={r}
          canWrite={canWrite}
          onDismiss={canWrite ? controller.dismiss : undefined}
          onShow={showLine}
        />
      )}
      {section === "checks" && (
        <div className="flex flex-col gap-7">
          {job.pr && <CiSection job={job} refreshing={ci.refreshing} onRefresh={ci.refresh} onSend={ci.ask} />}
          <QaSection job={job} onState={pushReview} />
          {!job.pr && <CiSection job={job} refreshing={ci.refreshing} onRefresh={ci.refresh} onSend={ci.ask} />}
        </div>
      )}
      {section === "pr" &&
        (job.pr ? (
          <PullRequestCard job={job} />
        ) : canDraft ? (
          <PullRequestForm key={job.id} job={job} account={account} onAccount={setAccount} />
        ) : (
          <p className="text-[12px] text-text-muted">
            {ended
              ? "This job has no pull request."
              : "Its text is written from the finished tasks. You can change it here before anything is pushed, once the job is finished."}
          </p>
        ))}
      {ci.dialog}
    </div>
  );
}

function ReviewStrip({ job }: { job: Job }) {
  const { cells, current } = stripCells(job);
  return (
    <ol
      aria-label="Review steps"
      className="overflow-hidden rounded-lg border border-line bg-surface-card @2xl:grid @2xl:grid-cols-5"
    >
      {cells.map((cell) => (
        <StripCellView key={cell.key} cell={cell} current={cell.key === current} />
      ))}
    </ol>
  );
}

/** One step: beside each other on a wide page, one line each on a narrow one. */
function StripCellView({ cell, current }: { cell: StripCell; current: boolean }) {
  return (
    <li
      aria-current={current ? "step" : undefined}
      className={`flex min-w-0 items-center gap-3 border-l-2 px-4 py-1.5 @2xl:flex-col @2xl:items-start @2xl:gap-1 @2xl:border-b-2 @2xl:border-l-0 @2xl:py-3 ${current ? "border-text" : "border-transparent"}`}
    >
      <span className="w-24 shrink-0 truncate text-label text-text-tertiary @2xl:w-auto">
        {cell.label}
        <span className="sr-only">: </span>
      </span>
      <span className="flex shrink-0 items-center gap-1.5 text-[13px] font-medium text-text">
        <MarkIcon mark={cell.mark} />
        {cell.mark.word}
        <span className="sr-only">, </span>
      </span>
      <span className="min-w-0 truncate text-[12px] text-text-muted @2xl:max-w-full" title={cell.detail}>
        {cell.detail}
      </span>
    </li>
  );
}

/** Who reviews and who writes; Details has the switches of this job, the limits and what the owner decided. */
function ReviewFacts({ job, onChange }: { job: Job; onChange: (review: ReviewState) => void }) {
  const [open, setOpen] = useState(false);
  const r = reviewOf(job);
  const round = [...r.rounds].reverse().find((x) => x.reviewerId !== "user");
  const note = reviewerNote(r);
  const who = (provider: string, does: string) => {
    const p = toProvider(provider);
    return (
      <span className="inline-flex items-center gap-1.5">
        {p && <ProviderLogo provider={p} />}
        {agentName(provider)} {does}
      </span>
    );
  };
  return (
    <div className="flex flex-col gap-3 text-[12px] text-text-muted">
      <div className="flex min-h-7 flex-wrap items-center gap-x-4.5 gap-y-1">
        {round && who(round.provider, "reviews")}
        {r.writerProvider && who(r.writerProvider, "writes")}
        <Button
          variant="ghost"
          size="sm"
          className={round || r.writerProvider ? "-mx-2" : "-ml-2.75"}
          aria-expanded={open}
          onClick={() => setOpen(!open)}
        >
          {open ? "Hide details" : "Details"}
        </Button>
      </div>
      {open && (
        <dl className="grid max-w-225 gap-x-4 gap-y-2 @2xl:grid-cols-[7.5rem_minmax(0,1fr)]">
          <Fact name="For this job">
            <ReviewSwitches job={job} onChange={onChange} />
          </Fact>
          {round && (
            <Fact name="Reviewer">
              {agentName(round.provider)} <span className="font-mono">{round.model}</span>
            </Fact>
          )}
          {r.writerProvider && (
            <Fact name="Writer">
              {agentName(r.writerProvider)} <span className="font-mono">{r.writerModel}</span>
            </Fact>
          )}
          {note && <Fact name="Independence">{note}</Fact>}
          <Fact name="Limits">
            {r.config.maxRounds} rounds, {timeoutText(r)} each
          </Fact>
          {r.override && <Fact name="You accepted it">{r.override.reason}</Fact>}
          <Fact name="Branch">
            <span className="font-mono">{job.jobBranch}</span>
          </Fact>
        </dl>
      )}
    </div>
  );
}

function Fact({ name, children }: { name: string; children: ReactNode }) {
  return (
    <>
      <dt>{name}</dt>
      <dd className="wrap-anywhere text-text-secondary">{children}</dd>
    </>
  );
}

/** One waiting task's work, or the job branch against its base, with the review's line comments. Fills the window. */
function JobDiff({ job, task, visible }: { job: Job; task: Task | null; visible: boolean }) {
  const root = useRef<HTMLDivElement>(null);
  const height = useFillHeight(root, visible, MIN_DIFF_HEIGHT);
  const id = task ? `jobdiff:${job.id}:${task.id}` : `jobdiff:${job.id}`;
  const worktree = task?.worktreePath ?? null;
  // Read again when the task was worked on, or when another one was merged.
  const rev = task ? toTimestampMs(task.updatedAt) : job.tasks.filter((t) => t.mergedCommit).length;
  const artifact = useMemo<Artifact>(
    () => ({
      id,
      key: id,
      owner: JOBS_OWNER,
      spec: worktree
        ? { kind: "diff", root: worktree, base: job.jobBranch, reviewJob: job.id, label: "Task changes" }
        : { kind: "diff", root: job.repoPath, base: job.jobBranch, jobId: job.id, label: "Job changes" },
      title: "Job changes",
      openedBy: "owner",
      versions: [],
      rev,
    }),
    [id, worktree, rev, job.id, job.repoPath, job.jobBranch],
  );
  return (
    <section aria-label="Job changes">
      <div
        ref={root}
        style={{ height }}
        className="flex min-h-0 flex-col overflow-hidden rounded-lg border border-line bg-surface-card"
      >
        <Suspense
          fallback={
            <div className="flex flex-1 items-center justify-center">
              <Spinner />
            </div>
          }
        >
          <DiffArtifact artifact={artifact} active={visible} />
        </Suspense>
      </div>
    </section>
  );
}
