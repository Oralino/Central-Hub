// The pieces of the Review tab that belong to the reviewer and QA gates (T-092): the per-job
// switches, the QA checks, the locked-PR reasons and the screen for a review that ran out of rounds.
// Every step is started by the owner. Overriding needs a typed reason, abandoning asks first and
// keeps the branch, and nothing here is a default-focused destructive or merging action.
import { useState } from "react";
import {
  Button,
  Callout,
  Card,
  ConfirmDialog,
  Dialog,
  Disclosure,
  Icon,
  Meter,
  SectionHeader,
  Switch,
  textareaClass,
  useToast,
} from "../ui";
import { openArtifact, sendToAgent } from "../artifacts/store";
import { api as jobsApi } from "../jobs/client";
import type { Job } from "../jobs/api";
import type { ReviewState, Sent } from "./api";
import { reviewApi } from "./client";
import { CheckRow } from "./CheckRow";
import { CommentThread } from "./CommentThread";
import { createPrReasons, durationText, latestQa, openMust, qaFailureText, qaIsFresh, reviewOf } from "./display";
import { RoundsList } from "./VerdictCard";

export const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** What to do with a message the core built for the writer: it was assigned, or the owner pastes it. */
export function useSentResult() {
  const toast = useToast();
  const [leftover, setLeftover] = useState<Sent | null>(null);
  const handle = (sent: Sent, assigned: string) => {
    if (sent.delivery.kind === "assigned") {
      toast.show({ tone: "success", message: assigned });
      setLeftover(null);
    } else if (sendToAgent(sent.message)) {
      toast.show({ tone: "info", message: "No agent can take it, so it is in the chat's message box." });
      setLeftover(null);
    } else setLeftover(sent);
  };
  const copy = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      toast.show({ tone: "info", message: "Copied." });
    } catch {
      toast.show({ tone: "danger", message: "Couldn't copy. Select the text and copy it yourself." });
    }
  };
  const notice = leftover && (
    <Callout tone="info" icon="send">
      <p>
        {leftover.delivery.kind === "notDelivered" ? leftover.delivery.reason : ""} Paste this to the agent yourself:
      </p>
      <pre className="mt-2 max-h-48 overflow-auto rounded-md bg-surface-sunk p-2 font-mono text-[11px] whitespace-pre-wrap text-text-secondary">
        {leftover.message}
      </pre>
      <Button size="sm" className="mt-2" icon="copy" onClick={() => void copy(leftover.message)}>
        Copy message
      </Button>
    </Callout>
  );
  return { handle, notice, copy };
}

/** State 7 and the compact row: review and QA are per-job switches; both off collapses the screen. */
export function ReviewSwitches({
  job,
  compact,
  onChange,
}: {
  job: Job;
  compact?: boolean;
  onChange: (review: ReviewState) => void;
}) {
  const toast = useToast();
  const r = reviewOf(job);
  const [busy, setBusy] = useState(false);
  const ended = job.status === "completed" || job.status === "failed" || job.status === "cancelled";
  const running = r.reviewing || r.qaRunning;
  const locked = ended || running || !!job.pr;
  const why = ended
    ? "The job has finished, so this can no longer be changed."
    : job.pr
      ? "The pull request is open."
      : running
        ? "Wait for the running review or QA to finish first."
        : undefined;

  const set = async (review: boolean, qa: boolean) => {
    setBusy(true);
    try {
      onChange(await reviewApi.setReviewConfig(job.id, review, qa));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  const reviewSwitch = (
    <Switch
      checked={r.config.review}
      disabled={locked || busy}
      onChange={(v) => void set(v, r.config.qa)}
      label={compact ? "Review" : "Reviewer agent"}
      hint={
        compact
          ? undefined
          : r.config.review
            ? "On. A reviewer on another provider or model reads the diff before task merges."
            : `Off. Task merges into ${job.jobBranch} do not wait for a verdict.`
      }
    />
  );
  const qaSwitch = (
    <Switch
      checked={r.config.qa}
      disabled={locked || busy}
      onChange={(v) => void set(r.config.review, v)}
      label={compact ? "QA" : "QA checks"}
      hint={
        compact
          ? undefined
          : r.config.qa
            ? "On. The repository's own checks run in the job worktree before a pull request."
            : "Off. The CI checks only run on GitHub after the pull request is open."
      }
    />
  );

  if (compact)
    return (
      <div className="flex flex-wrap items-center gap-x-6 gap-y-2 px-1 text-[13px]">
        <span className="text-[12px] text-text-muted">For this job</span>
        {reviewSwitch}
        {qaSwitch}
        {why && <span className="text-[11px] text-text-muted">{why}</span>}
      </div>
    );

  return (
    <section aria-label="Review and QA for this job" className="flex flex-col gap-3">
      <SectionHeader title="Review and QA for this job" meta="per-job setting" />
      <Card className="flex flex-col gap-4 p-4 text-[13px]">
        {reviewSwitch}
        {qaSwitch}
        {why ? (
          <p className="text-[12px] text-text-muted">{why}</p>
        ) : (
          <p className="text-[12px] text-text-muted">
            Turning review on reads the current diff as round 1. Turning QA on runs the checks once review allows it.
          </p>
        )}
      </Card>
    </section>
  );
}

/** Which row keeps Create PR locked; the same lines the core refuses with. */
export function GateCard({ job }: { job: Job }) {
  const reasons = createPrReasons(job);
  if (reasons.length === 0) return null;
  return (
    <Card className="flex flex-col gap-2 p-4">
      <h3 className="flex items-center gap-2 text-[13px] font-medium text-text">
        <Icon name="shield" size={14} className="text-text-muted" />
        Create PR is locked
      </h3>
      <ul className="flex flex-col gap-1.5">
        {reasons.map((reason) => (
          <li key={reason} className="flex items-start gap-1.5 text-[12px] text-text-secondary">
            <Icon name="x" size={12} className="mt-0.5 shrink-0 text-text-muted" />
            {reason}
          </li>
        ))}
      </ul>
    </Card>
  );
}

/** Everything the reviewer and the owner wrote, with its place, for comments the diff does not show. */
export function AllComments({ job, onDismiss }: { job: Job; onDismiss: (commentId: string) => Promise<void> }) {
  const r = reviewOf(job);
  if (r.comments.length === 0) return null;
  const open = r.comments.filter((c) => c.status === "open" || c.status === "fixing").length;
  return (
    <Disclosure
      id={`review-comments-${job.id}`}
      title="All comments"
      icon="comment"
      summary={`${r.comments.length} in total · ${open} open`}
      defaultOpen
    >
      <div className="p-3">
        <CommentThread comments={r.comments} showPlace onDismiss={onDismiss} />
      </div>
    </Disclosure>
  );
}

/** States 2 and 3: the repository's checks as a list, the failing one with its log and Send to agent. */
export function QaSection({ job, onState }: { job: Job; onState: (review: ReviewState) => void }) {
  const r = reviewOf(job);
  const toast = useToast();
  const { handle, notice, copy } = useSentResult();
  const run = latestQa(r);
  const fresh = qaIsFresh(r, run);
  const [starting, setStarting] = useState(false);
  const [preview, setPreview] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const running = r.qaRunning || (!!run && run.endedAt === null);
  const failing = run?.checks.find((c) => c.state === "fail");
  const done = run?.checks.filter((c) => c.state === "pass" || c.state === "fail").length ?? 0;

  const start = async () => {
    setStarting(true);
    try {
      onState(await reviewApi.startQa(job.id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setStarting(false);
    }
  };

  const send = async () => {
    setSending(true);
    try {
      handle(await reviewApi.sendQaFailureToWorker(job.id), "Failure sent to the agent as a new task.");
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setSending(false);
      setPreview(null);
    }
  };

  const tally = run
    ? [
        run.checks.filter((c) => c.state === "pass").length + " passed",
        ...(failing ? [`${run.checks.filter((c) => c.state === "fail").length} failed`] : []),
        ...(running ? [`${run.checks.length - done} to go`] : []),
      ].join(" · ")
    : "Not run yet";

  return (
    <section aria-label="QA checks" className="flex flex-col gap-3">
      <SectionHeader
        title="QA checks"
        meta={tally}
        action={
          <Button
            size="sm"
            variant={run ? "secondary" : "primary"}
            icon="play"
            busy={starting || running}
            disabled={running}
            onClick={() => void start()}
          >
            {run ? "Re-run QA" : "Run QA"}
          </Button>
        }
      />
      <p className="flex items-center gap-1.5 text-[12px] text-text-muted">
        <Icon name="shield" size={12} className="shrink-0" />
        Runs the repository's own checks in the job worktree. It makes no edits and cannot push.
      </p>
      {notice}
      {run && !fresh && !running && (
        <Callout tone="warning">A review round came after this run, so it no longer counts. Run QA again.</Callout>
      )}
      {running && run && (
        <Meter progress value={done} max={run.checks.length} label="Checks" format={(v, m) => `${v} of ${m} done`} />
      )}
      {!run ? (
        <p className="text-[13px] text-text-muted">
          QA has not run for this job. It starts only when you click Run QA, and review must allow it first.
        </p>
      ) : (
        <ul
          aria-live="polite"
          className="flex flex-col divide-y divide-line overflow-hidden rounded-lg border border-line bg-surface-card"
        >
          {run.checks.map((c) => (
            <CheckRow
              key={c.name}
              name={c.name}
              command={c.command}
              state={c.state}
              duration={durationText(c.durationMs)}
              log={c.logTail}
            >
              {c.state === "fail" && (
                <>
                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      size="sm"
                      variant="primary"
                      icon="send"
                      onClick={() => setPreview(qaFailureText(job.tasks[job.tasks.length - 1]?.branch ?? null, c))}
                    >
                      Send to agent
                    </Button>
                    <Button size="sm" variant="ghost" icon="copy" onClick={() => void copy(c.logTail)}>
                      Copy log
                    </Button>
                  </div>
                  <p className="text-[11px] text-text-muted">
                    Sends the failing command, its exit code and this excerpt to the writer. It does not send anything
                    else.
                  </p>
                </>
              )}
            </CheckRow>
          ))}
        </ul>
      )}
      <Dialog
        open={preview !== null}
        onClose={() => setPreview(null)}
        title="Send this failure to the agent?"
        description="This is the exact message. The agent gets it as a new task on the job branch."
        footer={
          <>
            <Button size="sm" onClick={() => setPreview(null)} data-autofocus>
              Cancel
            </Button>
            <Button size="sm" variant="primary" icon="send" busy={sending} onClick={() => void send()}>
              Send to agent
            </Button>
          </>
        }
      >
        <pre className="max-h-72 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {preview}
        </pre>
      </Dialog>
    </section>
  );
}

/** Right column once review and QA are satisfied but the job is still open: one click finishes it. */
export function FinishCard({ job, onJobChange }: { job: Job; onJobChange: (job: Job) => void }) {
  const toast = useToast();
  const [busy, setBusy] = useState(false);
  if (job.status === "completed") return null;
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
    <Card className="flex flex-col gap-3 p-4">
      <h3 className="flex items-center gap-2 text-[13px] font-medium text-text">
        <Icon name="check" size={14} className="text-success" />
        Review and QA are done
      </h3>
      <p className="text-[12px] text-text-secondary">
        Finishing merges the reviewed tasks into <span className="font-mono">{job.jobBranch}</span> and ends the job, so
        its pull request can be opened. Nothing is pushed.
      </p>
      <Button variant="primary" icon="check" busy={busy} onClick={() => void finish()}>
        Finish job
      </Button>
    </Card>
  );
}

/** Opens a terminal in the writer's worktree, so the owner edits the work themselves. */
export function useTakeOver(job: Job) {
  const toast = useToast();
  const worktree = job.tasks[job.tasks.length - 1]?.worktreePath ?? job.repoPath;
  return () => {
    openArtifact({ kind: "terminal", root: worktree });
    toast.show({ tone: "info", message: "Terminal opened in the writer's worktree." });
  };
}

/** Accepting the work without an approval needs a typed reason, which is kept with the job. */
export function OverrideVerdictDialog({
  job,
  open,
  onClose,
  onState,
}: {
  job: Job;
  open: boolean;
  onClose: () => void;
  onState: (review: ReviewState) => void;
}) {
  const toast = useToast();
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);

  const override = async () => {
    setBusy(true);
    try {
      onState(await reviewApi.overrideReviewVerdict(job.id, reason.trim()));
      onClose();
      setReason("");
      toast.show({ tone: "info", message: "Verdict overridden. Your reason is kept with the job." });
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={open}
      onClose={onClose}
      closeDisabled={busy}
      title="Override the review verdict?"
      description="The work counts as approved and QA as passed, whatever the reviewer said. Your reason is saved."
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={busy}>
            Keep the verdict
          </Button>
          <Button size="sm" icon="shield" busy={busy} disabled={!reason.trim()} onClick={() => void override()}>
            Override verdict
          </Button>
        </>
      }
    >
      <label htmlFor={`override-reason-${job.id}`} className="mb-1.5 block text-[12px] text-text-secondary">
        Reason
      </label>
      <textarea
        id={`override-reason-${job.id}`}
        rows={3}
        autoFocus
        className={textareaClass}
        placeholder="Why is it fine to go on?"
        value={reason}
        onChange={(e) => setReason(e.target.value)}
      />
    </Dialog>
  );
}

/** State 6: the review used all its rounds. Why it stopped on the left, what the owner can do on the right. */
export function BlockedView({
  job,
  onState,
  onJobChange,
}: {
  job: Job;
  onState: (review: ReviewState) => void;
  onJobChange: (job: Job) => void;
}) {
  const r = reviewOf(job);
  const toast = useToast();
  const { handle, notice } = useSentResult();
  const stuck = r.comments.filter((c) => c.status === "open" || c.status === "fixing");
  const resolved = r.comments.length - stuck.length;
  const must = openMust(r).length;
  const worktree = job.tasks[job.tasks.length - 1]?.worktreePath ?? job.repoPath;

  const [override, setOverride] = useState(false);
  const [note, setNote] = useState("");
  const [notePreview, setNotePreview] = useState(false);
  const [abandon, setAbandon] = useState(false);
  const [busy, setBusy] = useState<"note" | "abandon" | null>(null);

  const dismiss = async (id: string) => {
    try {
      onState(await reviewApi.dismissReviewComment(job.id, id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    }
  };

  const sendNote = async () => {
    setBusy("note");
    try {
      const sent = await reviewApi.sendDiffComments(job.id, [
        { path: "", line: 0, side: "new", code: "", text: note.trim() },
      ]);
      handle(sent, "Instructions sent to the writer as a new task.");
      setNote("");
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(null);
      setNotePreview(false);
    }
  };

  const doAbandon = async () => {
    setBusy("abandon");
    try {
      onJobChange(await jobsApi.cancelJob(job.id));
      toast.show({ tone: "info", message: `Job stopped. The branch ${job.jobBranch} and its commits are kept.` });
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(null);
      setAbandon(false);
    }
  };

  const takeOver = useTakeOver(job);

  return (
    <div className="flex flex-col gap-5">
      <Callout tone="warning" icon="pause">
        <p className="text-[13px] font-medium">Blocked after {r.config.maxRounds} review rounds</p>
        <p className="mt-1">
          The reviewer still asks for changes ({must} must fix open). No agent is working on it; the job is paused until
          you decide.
        </p>
      </Callout>
      <div className="grid grid-cols-[minmax(0,1fr)_326px] gap-5">
        <div className="flex min-w-0 flex-col gap-5">
          <section aria-label="Why the review stopped" className="flex flex-col gap-3">
            <SectionHeader title="Why it stopped" meta={`${stuck.length} open`} />
            <CommentThread comments={stuck} showPlace onDismiss={dismiss} />
            {resolved > 0 && (
              <p className="flex items-center gap-1.5 text-[12px] text-text-muted">
                <Icon name="check" size={12} />
                {resolved} other comment{resolved === 1 ? "" : "s"} fixed or dismissed in earlier rounds
              </p>
            )}
          </section>
          <RoundsList review={r} />
        </div>
        <aside aria-label="What you can do" className="flex min-w-0 flex-col gap-4">
          <SectionHeader title="What you can do" as="h3" />
          {notice}
          <Card className="flex flex-col gap-2 p-4">
            <h4 className="text-[13px] font-medium text-text">Take over</h4>
            <p className="text-[12px] text-text-secondary">
              Open a terminal in the writer's worktree and edit it yourself. The review cannot run again after the cap,
              so override the verdict when you are done.
            </p>
            <p className="truncate font-mono text-[11px] text-text-muted" title={worktree}>
              {worktree}
            </p>
            <div>
              <Button size="sm" icon="terminal" onClick={takeOver}>
                Take over
              </Button>
            </div>
          </Card>
          <Card className="flex flex-col gap-2 p-4">
            <h4 className="text-[13px] font-medium text-text">Override verdict</h4>
            <p className="text-[12px] text-text-secondary">
              Accept the work as it is. It needs a reason; the reason is kept with the job.
            </p>
            <div>
              <Button size="sm" icon="shield" onClick={() => setOverride(true)}>
                Override verdict
              </Button>
            </div>
          </Card>
          <Card className="flex flex-col gap-2 p-4">
            <h4 className="text-[13px] font-medium text-text">Give instructions</h4>
            <p className="text-[12px] text-text-secondary">
              Send the writer a note as a new task. You see the exact text first.
            </p>
            <textarea
              rows={3}
              aria-label="Instructions for the writer"
              className={textareaClass}
              placeholder="What should the writer do?"
              value={note}
              onChange={(e) => setNote(e.target.value)}
            />
            <div>
              <Button size="sm" icon="send" disabled={!note.trim()} onClick={() => setNotePreview(true)}>
                Review message
              </Button>
            </div>
          </Card>
          <Card className="flex flex-col gap-2 p-4">
            <h4 className="text-[13px] font-medium text-text">Abandon job</h4>
            <p className="text-[12px] text-text-secondary">
              Stops the job. Branch <span className="font-mono">{job.jobBranch}</span> and its commits are kept. Asks
              first.
            </p>
            <div>
              <Button size="sm" variant="danger" icon="trash" onClick={() => setAbandon(true)}>
                Abandon job
              </Button>
            </div>
          </Card>
        </aside>
      </div>

      <OverrideVerdictDialog job={job} open={override} onClose={() => setOverride(false)} onState={onState} />

      <Dialog
        open={notePreview}
        onClose={() => busy === null && setNotePreview(false)}
        closeDisabled={busy === "note"}
        title="Send this to the writer?"
        description="This is the exact message. The writer gets it as a new task on the job branch."
        footer={
          <>
            <Button size="sm" onClick={() => setNotePreview(false)} disabled={busy === "note"} data-autofocus>
              Cancel
            </Button>
            <Button size="sm" variant="primary" icon="send" busy={busy === "note"} onClick={() => void sendNote()}>
              Send to agent
            </Button>
          </>
        }
      >
        <pre className="max-h-72 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {note.trim()}
        </pre>
      </Dialog>

      <ConfirmDialog
        open={abandon}
        tone="danger"
        title={`Abandon job ${job.title}?`}
        confirmLabel="Abandon job"
        cancelLabel="Keep job"
        busy={busy === "abandon"}
        onConfirm={() => void doAbandon()}
        onCancel={() => setAbandon(false)}
      >
        <p>
          The job stops and its running agents are cancelled. The branch{" "}
          <span className="font-mono">{job.jobBranch}</span> and its commits are kept; nothing is deleted.
        </p>
      </ConfirmDialog>
    </div>
  );
}
