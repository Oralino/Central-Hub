// The two things the owner does at a review or QA prompt: run the step, or skip it for one task.
// Nothing starts without a click, and a skip asks once (the cautious button has the focus, Esc
// cancels, a click outside does nothing) and is recorded on the task. Shared by the banner on the
// job and the "Needs you" rows. The actions are Tauri commands only; no hub tool reaches them.
import { useState } from "react";
import { Button, Dialog, Kbd, useToast } from "../ui";
import type { GateStep, ReviewState } from "./api";
import { reviewApi } from "./client";
import { errorText } from "./ReviewPanels";

const NAME: Record<GateStep, string> = { review: "Review", qa: "QA" };

/** Button words per step; a QA prompt after a failed run runs it "again". */
export const runLabel = (step: GateStep, again = false) =>
  `${step === "review" ? "Run review" : "Run QA"}${again ? " again" : ""}`;
export const skipLabel = (step: GateStep) => `Skip ${step === "review" ? "review" : "QA"} for this task`;

/** Runs or skips a step for a job; the failure of either is shown as a toast. */
export function useGateStep(jobId: string, onState?: (review: ReviewState) => void) {
  const toast = useToast();
  const [busy, setBusy] = useState<"run" | "skip" | null>(null);

  const act = async (kind: "run" | "skip", call: () => Promise<ReviewState>) => {
    setBusy(kind);
    try {
      onState?.(await call());
      return true;
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
      return false;
    } finally {
      setBusy(null);
    }
  };

  return {
    busy,
    run: (step: GateStep) =>
      act("run", () => (step === "review" ? reviewApi.startReview(jobId) : reviewApi.startQa(jobId))),
    skip: (step: GateStep, taskId: string) =>
      act("skip", () => (step === "review" ? reviewApi.skipReview(jobId, taskId) : reviewApi.skipQa(jobId, taskId))),
  };
}

/** The one-click confirm of a skip: no reason field; the skip is recorded on the task. */
export function SkipStepDialog({
  open,
  step,
  taskId,
  taskTitle,
  jobBranch,
  busy,
  onConfirm,
  onCancel,
}: {
  open: boolean;
  step: GateStep;
  taskId: string;
  taskTitle?: string | null;
  jobBranch?: string | null;
  busy?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const review = step === "review";
  const word = review ? "review" : "QA";
  const target = jobBranch ? <span className="font-mono">{jobBranch}</span> : "the job branch";
  return (
    <Dialog
      open={open}
      onClose={onCancel}
      backdropClose={false}
      closeDisabled={busy}
      size="md"
      title={`Skip ${word} for this task?`}
      description={
        <>
          <span className="font-mono">{taskId}</span> {taskTitle}
        </>
      }
      footer={
        <>
          <span className="mr-auto flex items-center gap-1.5 text-[12px] text-text-muted">
            <Kbd>Esc</Kbd> cancels
          </span>
          <Button size="sm" busy={busy} onClick={onConfirm}>
            Skip {word}
          </Button>
          <Button size="sm" variant="primary" disabled={busy} onClick={onCancel} data-autofocus>
            Keep {word}
          </Button>
        </>
      }
    >
      <p>
        {review
          ? "The task goes on without a reviewer. Nothing checks the diff before it can be merged into "
          : "The task goes on without QA. Nothing runs the repository's checks before it can be merged into "}
        {target}.
      </p>
      <ul className="mt-3 list-disc space-y-1.5 pl-5">
        <li>
          The skip is recorded on the task as <strong className="text-text">{NAME[step]} skipped by owner</strong>, with
          the time, and shows in the Review tab.
        </li>
        <li>{review ? "QA is a separate step. You are asked about it next." : "Review stays as it is."}</li>
        <li>Other tasks keep their {word}.</li>
      </ul>
    </Dialog>
  );
}

/**
 * The inline actions of a "Needs you" row for a review or QA prompt: Run (the one primary) and Skip,
 * which asks first. The job's own events update the row afterwards.
 */
export function GateActions({
  jobId,
  taskId,
  taskTitle,
  step,
  again = false,
  onChanged,
  className = "",
}: {
  jobId: string;
  taskId: string;
  taskTitle?: string | null;
  step: GateStep;
  /** The step ran before (a failed QA run): the button says "Run QA again". */
  again?: boolean;
  onChanged?: (review: ReviewState) => void;
  className?: string;
}) {
  const { busy, run, skip } = useGateStep(jobId, onChanged);
  const [confirm, setConfirm] = useState(false);
  const word = step === "review" ? "review" : "QA";
  return (
    <div className={`flex flex-col gap-2 ${className}`}>
      <div className="flex flex-wrap items-center gap-1.5">
        <Button
          size="sm"
          variant="primary"
          icon="play"
          busy={busy === "run"}
          disabled={busy !== null}
          onClick={() => void run(step)}
        >
          {runLabel(step, again)}
        </Button>
        <Button size="sm" disabled={busy !== null} onClick={() => setConfirm(true)}>
          Skip {word}
        </Button>
      </div>
      <SkipStepDialog
        open={confirm}
        step={step}
        taskId={taskId}
        taskTitle={taskTitle}
        busy={busy === "skip"}
        onConfirm={() => void skip(step, taskId).then((ok) => ok && setConfirm(false))}
        onCancel={() => setConfirm(false)}
      />
    </div>
  );
}
