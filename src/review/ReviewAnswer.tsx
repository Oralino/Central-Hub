// The answer at the top of the Review view (T-161): how far the job is on its way to being merged, with the one
// button that fits. While the review and QA gate asks for something GateBanner says it, the same as in Tasks;
// the rest (still working, finish, create the pull request, CI, merge) is said here. Rendered by ReviewTab.
import { useState, type ReactNode } from "react";
import { Answer, Button, Callout, useToast, type AnswerTone, type IconName } from "../ui";
import type { Job } from "../jobs/api";
import type { ReviewState } from "./api";
import { reviewApi } from "./client";
import {
  createPrReasons,
  gateMode,
  latestVerdict,
  mergeReasons,
  reviewOf,
  reviewPhase,
  type ReviewPhase,
} from "./display";
import { GateBanner } from "./GateBanner";
import { runLabel, useGateStep } from "./GateActions";
import { MergeDialog, useCi, useDraft } from "./PullRequest";
import { prUnreadableNote } from "./prUnreadable";
import { openLink, useOpenExternal } from "../lib/useOpenExternal";
import { errorText } from "./ReviewPanels";

export function ReviewAnswer({
  job,
  account,
  ci,
  onState,
  onJobChange,
  onCancelJob,
  onOpenTask,
  cancelling,
}: {
  job: Job;
  /** The folder's GitHub account; undefined while it is read. */
  account: string | null | undefined;
  ci: ReturnType<typeof useCi>;
  onState: (review: ReviewState) => void;
  onJobChange: (job: Job) => void;
  onCancelJob: () => void;
  onOpenTask: (taskId: string) => void;
  cancelling: boolean;
}) {
  const phase = reviewPhase(job);
  // A blocked agent comes first: neither the review nor QA goes on until the owner deals with it.
  const waiting = job.tasks.find((t) => t.status === "blocked");
  if (waiting)
    return (
      <Say
        icon="alert"
        tone="warn"
        title={`${waiting.assigneeRole || "An agent"} needs you`}
        actions={
          <Button size="sm" variant="primary" icon="arrow-right" onClick={() => onOpenTask(waiting.id)}>
            Open the task
          </Button>
        }
      >
        {latestVerdict(reviewOf(job)) === "changesRequested" &&
          "The review asked for changes and the writer can't go on with them. "}
        {waiting.blocked?.reason}
      </Say>
    );
  if (gateMode(job) !== null)
    return <GateBanner job={job} inReview onState={onState} onCancelJob={onCancelJob} cancelling={cancelling} />;
  if (phase === "pr") return <PrAnswer job={job} ci={ci} onJobChange={onJobChange} />;
  if (job.status === "failed" || job.status === "cancelled")
    return (
      <Say icon="x" tone="muted" title={`This job ${job.status === "failed" ? "failed" : "was cancelled"}`}>
        There is nothing to review or merge. The tasks that finished are still on the job's branch.
      </Say>
    );
  if (job.status === "completed" && createPrReasons(job).length === 0)
    return <CreateAnswer job={job} account={account} onJobChange={onJobChange} />;
  if (phase === "ready") return <FinishAnswer job={job} onJobChange={onJobChange} />;
  return <EarlyAnswer job={job} phase={phase} onState={onState} />;
}

function Say({
  icon,
  tone,
  title,
  actions,
  children,
}: {
  icon: IconName;
  tone: AnswerTone;
  title: string;
  actions?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-3">
      <Answer icon={icon} tone={tone} title={title}>
        <span className="wrap-anywhere">{children}</span>
      </Answer>
      {actions && <div className="flex flex-wrap items-center gap-2 pl-8">{actions}</div>}
    </div>
  );
}

/** Before the gate asks: the agents work, or a finished job still misses a step. Either step can be run already. */
function EarlyAnswer({
  job,
  phase,
  onState,
}: {
  job: Job;
  phase: ReviewPhase;
  onState: (review: ReviewState) => void;
}) {
  const r = reviewOf(job);
  const gate = useGateStep(job.id, onState);
  const done = job.status === "completed";
  const step = phase === "review" ? "review" : phase === "qa" ? "qa" : null;
  const blocker = step === "review" ? r.reviewBlocker : null;
  const again = step === "review" ? r.rounds.length > 0 : r.qaRuns.length > 0;
  const next =
    phase === "off"
      ? "Review and QA are off for this job, so only GitHub checks it later."
      : latestVerdict(r) === "changesRequested"
        ? "The review asked for changes, and the writer is on them."
        : phase === "qa"
          ? "The review is done. QA comes when the tasks are finished."
          : "The review starts when the tasks are done. You can already look at the changes so far.";
  return (
    <Say
      icon={done || blocker ? "alert" : "jobs"}
      tone={done || blocker ? "warn" : "running"}
      title={
        blocker
          ? "The review can't start"
          : done
            ? `${step === "qa" ? "QA" : "A review"} is still missing`
            : "The agents are still working"
      }
      actions={
        step &&
        !blocker && (
          <Button
            size="sm"
            variant={done ? "primary" : "secondary"}
            icon="play"
            busy={gate.busy === "run"}
            disabled={gate.busy !== null}
            onClick={() => void gate.run(step)}
          >
            {runLabel(step, again)}
          </Button>
        )
      }
    >
      {blocker ?? (done ? createPrReasons(job).join(" ") : next)}
    </Say>
  );
}

/** Review and QA are satisfied but the job is still open: one click finishes it. Also shown in Tasks (JobsView). */
export function FinishAnswer({ job, onJobChange }: { job: Job; onJobChange: (job: Job) => void }) {
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  const finish = async () => {
    setBusy(true);
    try {
      onJobChange(await reviewApi.completeJobAfterReview(job.id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Say
      icon="check"
      tone="ok"
      title={reviewOf(job).override ? "You accepted the work" : "Review and QA are done"}
      actions={
        <Button size="sm" variant="primary" icon="check" busy={busy} onClick={() => void finish()}>
          Finish job
        </Button>
      }
    >
      Finishing merges the reviewed tasks into the job's branch and ends the job, so its pull request can be opened.
      Nothing is pushed.
    </Say>
  );
}

/** The one click that pushes the branch and opens the pull request. */
function CreateAnswer({
  job,
  account,
  onJobChange,
}: {
  job: Job;
  account: string | null | undefined;
  onJobChange: (job: Job) => void;
}) {
  const toast = useToast();
  const { draft } = useDraft(job.id);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const unread = !reviewOf(job).config.review;
  const create = async () => {
    if (!draft) return;
    setBusy(true);
    setError(null);
    try {
      const updated = await reviewApi.createPr(job.id, draft.title, draft.body);
      onJobChange(updated);
      toast.show({ tone: "success", message: `Pull request #${updated.pr?.number ?? ""} opened.` });
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  if (account === null)
    return (
      <Say icon="alert" tone="warn" title="Add your GitHub account first">
        Central needs to know which account opens the pull request for this folder. Add it under Pull request.
      </Say>
    );
  return (
    <>
      <Say
        icon={unread ? "alert" : "check"}
        tone={unread ? "warn" : "ok"}
        title={unread ? "No agent has read these changes" : "Ready for a pull request"}
        actions={
          <Button
            size="sm"
            variant="primary"
            icon="merge"
            busy={busy}
            disabled={!account || !draft?.title.trim()}
            onClick={() => void create()}
          >
            Create pull request
          </Button>
        }
      >
        {unread && "Review is off for this job, so only GitHub checks it. "}
        Check the text under Pull request. <span className="font-mono">{job.jobBranch}</span> is pushed to origin when
        you click, not before.
      </Say>
      {error && <Callout tone="danger">{error}</Callout>}
    </>
  );
}

/** The pull request is open, merged or closed: what GitHub says, then Merge once nothing is in the way. */
function PrAnswer({
  job,
  ci,
  onJobChange,
}: {
  job: Job;
  ci: ReturnType<typeof useCi>;
  onJobChange: (job: Job) => void;
}) {
  const openExternal = useOpenExternal();
  const toast = useToast();
  const pr = job.pr!;
  const [merging, setMerging] = useState(false);
  const [dismissing, setDismissing] = useState(false);
  const checks = job.ci?.checks ?? [];
  const failing = checks.filter((c) => c.state === "fail");
  const going = checks.filter((c) => c.state === "running" || c.state === "pending").length;
  const passed = checks.filter((c) => c.state === "pass").length;
  const reasons = mergeReasons(job);
  const dismiss = async () => {
    setDismissing(true);
    try {
      onJobChange(await reviewApi.dismissUnreadablePr(job.id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setDismissing(false);
    }
  };
  const github = (
    <Button size="sm" variant="ghost" icon="external" onClick={() => openExternal(() => openLink(pr.url))}>
      Open on GitHub
    </Button>
  );
  const again = (
    <Button size="sm" icon="refresh" busy={ci.refreshing} onClick={ci.refresh}>
      Check again
    </Button>
  );

  if (pr.state === "merged")
    return (
      <Say icon="merge" tone="ok" title={`Merged into ${pr.base}`} actions={github}>
        Pull request #{pr.number} is in. There is nothing left to do here.
      </Say>
    );
  if (pr.state === "closed")
    return (
      <Say icon="x" tone="muted" title={`Pull request #${pr.number} was closed`} actions={github}>
        It was closed on GitHub without being merged. The job's branch is still there.
      </Say>
    );
  const unreadableNote = prUnreadableNote(pr);
  if (unreadableNote)
    return (
      <Say
        icon="alert"
        tone="warn"
        title={`Can't read pull request #${pr.number}`}
        actions={
          <>
            {again}
            {!pr.dismissed && (
              <Button size="sm" variant="ghost" icon="x" busy={dismissing} onClick={() => void dismiss()}>
                Dismiss
              </Button>
            )}
            {github}
          </>
        }
      >
        {unreadableNote}
      </Say>
    );
  if (failing.length > 0)
    return (
      <Say
        icon="alert"
        tone="danger"
        title={
          failing.length === 1
            ? `A check failed on GitHub: ${failing[0].name}`
            : `${failing.length} checks failed on GitHub`
        }
        actions={
          <>
            <Button size="sm" variant="primary" icon="chat" onClick={() => ci.ask(failing[0].name)}>
              Hand to an agent
            </Button>
            {again}
            {github}
          </>
        }
      >
        Pull request #{pr.number} can't be merged yet. {reasons.slice(1).join(" ")}
      </Say>
    );
  if (reasons.length === 0)
    return (
      <>
        <Say
          icon="check"
          tone="ok"
          title="Everything passed, ready to merge"
          actions={
            <>
              <Button size="sm" icon="merge" onClick={() => setMerging(true)}>
                Merge pull request
              </Button>
              {github}
            </>
          }
        >
          Pull request #{pr.number} goes into <span className="font-mono">{pr.base}</span>. This can't be undone from
          here.
        </Say>
        <MergeDialog job={job} open={merging} onClose={() => setMerging(false)} onJobChange={onJobChange} />
      </>
    );
  return (
    <Say
      icon={going > 0 ? "jobs" : "clock"}
      tone={going > 0 ? "running" : checks.length > 0 ? "warn" : "muted"}
      title={
        going > 0
          ? `GitHub is checking pull request #${pr.number}`
          : checks.length > 0
            ? `Pull request #${pr.number} can't be merged yet`
            : `Waiting for GitHub's checks of #${pr.number}`
      }
      actions={
        <>
          {again}
          {github}
        </>
      }
    >
      {going > 0 ? `${passed} of ${checks.length} checks passed so far.` : reasons.join(" ")}
    </Say>
  );
}
