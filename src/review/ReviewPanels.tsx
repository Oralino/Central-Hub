// The pieces of the Review tab that belong to the reviewer and QA gates (T-092): the per-job
// switches, the QA checks, the locked-PR reasons and the screen for a review that ran out of rounds.
// Every step is started by the owner. Overriding needs a typed reason, abandoning asks first and
// keeps the branch, and nothing here is a default-focused destructive or merging action.
import { useState } from "react";
import { Button, Callout, Dialog, Icon, Meter, SectionHeader, Switch, textareaClass, useToast } from "../ui";
import { openArtifact } from "../artifacts/store";
import { openChatWith } from "../claudeweb/seed";
import type { Job } from "../jobs/api";
import type { ReviewState, Sent, DiffComment } from "./api";
import { reviewApi } from "./client";
import { diffCommentsText } from "./messages";
import { CheckList, CheckLog } from "./CheckList";
import {
  gateTask,
  durationText,
  latestQa,
  qaFailureText,
  qaIsFresh,
  reviewOf,
  stepSkip,
  waitingBranch,
} from "./display";

export const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** What to do with a message the core built for the writer: it was assigned, or the owner pastes it. */
export function useSentResult(repoPath: string) {
  const toast = useToast();
  const [leftover, setLeftover] = useState<Sent | null>(null);
  const handle = (sent: Sent, assigned: string) => {
    if (sent.delivery.kind === "assigned") {
      toast.show({ tone: "success", message: assigned });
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
      <p>{leftover.delivery.kind === "notDelivered" ? leftover.delivery.reason : ""} Give it to an agent yourself:</p>
      <pre className="mt-2 max-h-48 overflow-auto rounded-md bg-surface-sunk p-2 font-mono text-[11px] whitespace-pre-wrap text-text-secondary">
        {leftover.message}
      </pre>
      <div className="mt-2 flex flex-wrap gap-2 max-sm:flex-col max-sm:items-start">
        <Button size="sm" icon="chat" onClick={() => openChatWith({ text: leftover.message, folder: repoPath })}>
          Open in a new chat
        </Button>
        <Button
          size="sm"
          variant="ghost"
          icon="copy"
          className="max-sm:-ml-2.75"
          onClick={() => void copy(leftover.message)}
        >
          Copy message
        </Button>
      </div>
    </Callout>
  );
  return { handle, notice, copy };
}

/** State 7 and the compact row: review and QA are per-job switches; both off collapses the screen. */
export function ReviewSwitches({ job, onChange }: { job: Job; onChange: (review: ReviewState) => void }) {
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

  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
      <Switch
        checked={r.config.review}
        disabled={locked || busy}
        onChange={(v) => void set(v, r.config.qa)}
        label="Review"
      />
      <Switch
        checked={r.config.qa}
        disabled={locked || busy}
        onChange={(v) => void set(r.config.review, v)}
        label="QA"
      />
      {why && <span className="text-text-muted">{why}</span>}
    </div>
  );
}

/** States 2 and 3: the repository's checks as a list, the failing one with its log and Send to agent. */
export function QaSection({ job, onState }: { job: Job; onState: (review: ReviewState) => void }) {
  const r = reviewOf(job);
  const toast = useToast();
  const { handle, notice, copy } = useSentResult(job.repoPath);
  const run = latestQa(r);
  const fresh = qaIsFresh(r, run);
  const [starting, setStarting] = useState(false);
  const [preview, setPreview] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const running = r.qaRunning || (!!run && run.endedAt === null);
  const canRerun = !!run && !job.pr && job.status !== "failed" && job.status !== "cancelled";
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
      ].join(", ")
    : undefined;

  return (
    <section aria-label="QA checks" className="flex flex-col gap-3">
      <SectionHeader
        title="QA, on this PC"
        meta={tally}
        // The first run is started by the button at the top of the view.
        action={
          canRerun && (
            <Button size="sm" icon="play" busy={starting || running} disabled={running} onClick={() => void start()}>
              Run again
            </Button>
          )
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
        <p className="text-[12px] text-text-muted">
          Not run yet. It starts when you click Run QA, once the review is done.
        </p>
      ) : (
        <CheckList
          label="QA checks"
          openRunning
          checks={run.checks.map((c) => ({ ...c, duration: durationText(c.durationMs) }))}
          details={(c) => (
            <>
              <CheckLog
                log={c.logTail}
                none={
                  c.state === "pass"
                    ? "Passed, and it printed nothing."
                    : c.state === "notRun"
                      ? "Didn't run, because a check before it failed."
                      : c.state === "running"
                        ? "Its output shows here."
                        : c.state === "fail"
                          ? "It printed nothing."
                          : "Its turn comes after the checks above."
                }
              />
              {c.state === "fail" && (
                <div className="flex flex-wrap items-center gap-2">
                  {!job.pr && !stepSkip(job, "review") && (
                    <Button size="sm" icon="undo" onClick={() => setPreview(qaFailureText(waitingBranch(job), c))}>
                      Send back to the agent
                    </Button>
                  )}
                  <Button size="sm" variant="ghost" icon="copy" onClick={() => void copy(c.logTail)}>
                    Copy log
                  </Button>
                </div>
              )}
            </>
          )}
        />
      )}
      <Dialog
        open={preview !== null}
        onClose={() => !sending && setPreview(null)}
        closeDisabled={sending}
        title="Send this failure to the agent?"
        description="This is the exact message. The agent gets it as a new task on the job branch."
        footer={
          <>
            <Button size="sm" onClick={() => setPreview(null)} disabled={sending} data-autofocus>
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

/** Opens a terminal in the writer's worktree, so the owner edits the work themselves. */
export function useTakeOver(job: Job) {
  const toast = useToast();
  const worktree = gateTask(job)?.worktreePath ?? job.repoPath;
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
      toast.show({ tone: "info", message: "Accepted. Your reason is kept with the job." });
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
      title="Accept the work as it is?"
      description="The work counts as approved and QA as passed, whatever the reviewer said. Your reason is saved."
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={busy}>
            Keep the verdict
          </Button>
          <Button size="sm" icon="shield" busy={busy} disabled={!reason.trim()} onClick={() => void override()}>
            Accept anyway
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

/** After the last round: a note to the writer as a new task, with the whole message shown as it will be sent. */
export function InstructionsDialog({
  job,
  open,
  onClose,
  onSent,
}: {
  job: Job;
  open: boolean;
  onClose: () => void;
  onSent: (sent: Sent) => void;
}) {
  const toast = useToast();
  const [note, setNote] = useState("");
  const comments: DiffComment[] = [{ path: "", line: 0, side: "new", code: "", text: note.trim() }];
  const [busy, setBusy] = useState(false);
  const send = async () => {
    setBusy(true);
    try {
      onSent(await reviewApi.sendDiffComments(job.id, comments));
      setNote("");
      onClose();
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      open={open}
      onClose={() => !busy && onClose()}
      closeDisabled={busy}
      title="Send instructions to the agent"
      description="The writer gets it as a new task."
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button
            size="sm"
            variant="primary"
            icon="send"
            busy={busy}
            disabled={!note.trim()}
            onClick={() => void send()}
          >
            Send to agent
          </Button>
        </>
      }
    >
      <textarea
        rows={4}
        autoFocus
        aria-label="Instructions for the writer"
        className={textareaClass}
        placeholder="What should the writer do?"
        value={note}
        onChange={(e) => setNote(e.target.value)}
      />
      {note.trim() && (
        <div className="mt-3 flex flex-col gap-1.5">
          <p className="text-[12px] text-text-muted">The whole message:</p>
          <pre
            aria-label="The whole message"
            className="max-h-48 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary"
          >
            {diffCommentsText(job.jobBranch, waitingBranch(job), comments)}
          </pre>
        </div>
      )}
    </Dialog>
  );
}
