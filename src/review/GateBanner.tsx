// The top of a job while the review and QA gate wants something (T-161: it takes the place of JobAnswer):
// a prompt per step with Run and Skip, the failed QA and changes-requested prompts with Send back and
// Override, the round-limit prompt with Take over, and the running states. Every step is started by
// the owner. A job loaded after the hub closed shows the prompt but offers only Open Review tab and
// Cancel job, because its agents are gone and the core would refuse Run and Skip.
import { useState, type ReactNode } from "react";
import { Button, Dialog, GatePrompt, Meter, useToast, type AnswerTone, type IconName } from "../ui";
import { useNow } from "../lib/useNow";
import { formatAge, toTimestampMs } from "../lib/time";
import type { Job } from "../jobs/api";
import { isRestartedBlock } from "../jobs/display";
import type { DiffComment, GateStep, ReviewState } from "./api";
import { reviewApi } from "./client";
import { diffCommentsText } from "./messages";
import { CheckRow } from "./CheckRow";
import {
  agentName,
  clockTime,
  durationText,
  gateMode,
  gateSteps,
  gateTask,
  isWaitingMode,
  latestQa,
  latestRound,
  openMust,
  qaFailureText,
  reviewOf,
  stepSkip,
  timeoutText,
  waitingBranch,
} from "./display";
import { SkipStepDialog, runLabel, skipLabel, useGateStep } from "./GateActions";
import { InstructionsDialog, OverrideVerdictDialog, errorText, useSentResult, useTakeOver } from "./ReviewPanels";

export function GateBanner({
  job,
  onState,
  onOpenReviewTab,
  onCancelJob,
  cancelling = false,
  inReview = false,
}: {
  job: Job;
  /** The review state a command returned; the core's job events carry the rest. */
  onState: (review: ReviewState) => void;
  onOpenReviewTab?: () => void;
  onCancelJob?: () => void;
  cancelling?: boolean;
  /** At the top of the Review view, which shows the steps, the rounds and the checks itself. */
  inReview?: boolean;
}) {
  const mode = gateMode(job);
  const toast = useToast();
  const now = useNow(30_000, mode !== null && isWaitingMode(mode));
  const { handle, notice } = useSentResult(job.repoPath);
  const gate = useGateStep(job.id, onState);
  const takeOver = useTakeOver(job);
  const [skipping, setSkipping] = useState<GateStep | null>(null);
  const [override, setOverride] = useState(false);
  const [instruct, setInstruct] = useState(false);
  const [preview, setPreview] = useState<string | null>(null);
  const [sending, setSending] = useState(false);
  const [stopping, setStopping] = useState(false);

  if (!mode) return null;
  const r = reviewOf(job);
  const task = gateTask(job);
  const block = job.blocked;
  const restarted = isRestartedBlock(block);
  const waiting = isWaitingMode(mode);
  const reviewSkip = stepSkip(job, "review");
  const run = latestQa(r);
  const failing = run?.checks.find((c) => c.state === "fail");
  const must = openMust(r);
  const rounds = r.rounds.length;
  const busy = gate.busy !== null;
  const taskName = task && (
    <>
      <span className="font-mono text-text-tertiary">{task.id}</span> {task.title}
    </>
  );

  const openTab = !inReview && (
    <Button
      size="sm"
      variant="ghost"
      icon="external"
      className="max-sm:-ml-2.75 max-sm:w-full"
      onClick={onOpenReviewTab}
    >
      Open Review tab
    </Button>
  );
  const skipButton = (step: GateStep) => (
    <Button size="sm" disabled={busy} onClick={() => setSkipping(step)}>
      {skipLabel(step)}
    </Button>
  );
  const overrideButton = (
    <Button size="sm" icon="shield" disabled={busy} onClick={() => setOverride(true)}>
      Accept anyway
    </Button>
  );

  // What "Send back to the agent" sends, shown in full before it goes.
  const undealt: DiffComment[] = must.map((c) => ({
    path: c.path,
    line: c.line,
    side: c.side,
    code: "",
    text: c.text,
  }));
  const askSendBack = () => {
    if (mode === "qaFailed" && failing) setPreview(qaFailureText(waitingBranch(job), failing));
    else if (mode === "reviewChanges") setPreview(diffCommentsText(job.jobBranch, waitingBranch(job), undealt));
  };
  const sendBack = async () => {
    setSending(true);
    try {
      const sent =
        mode === "qaFailed"
          ? await reviewApi.sendQaFailureToWorker(job.id)
          : await reviewApi.sendDiffComments(job.id, undealt);
      handle(sent, "Sent to the writer as a new task.");
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setSending(false);
      setPreview(null);
    }
  };
  const sendBackButton = (primary: boolean) => (
    <Button size="sm" variant={primary ? "primary" : "secondary"} icon="undo" disabled={busy} onClick={askSendBack}>
      Send back to the agent
    </Button>
  );
  const stopReview = async () => {
    setStopping(true);
    try {
      onState(await reviewApi.stopReview(job.id));
    } catch (e) {
      toast.show({ tone: "danger", message: errorText(e) });
    } finally {
      setStopping(false);
    }
  };

  let icon: IconName = "pause";
  let tone: AnswerTone = "warn";
  let title: string;
  let text: ReactNode = null;
  let detail: ReactNode = null;
  let actions: ReactNode = null;

  const required = r.config.review && r.config.qa ? "review and QA" : r.config.review ? "review" : "QA";
  const meter = (value: number, danger: boolean) => (
    <div className="max-w-sm">
      <Meter
        value={value}
        max={r.config.maxRounds}
        label="Review rounds"
        format={(v, m) => `Round ${v} of ${m}`}
        warnAt={101}
        dangerAt={danger ? 100 : 101}
      />
    </div>
  );

  switch (mode) {
    case "reviewPending":
      if (r.reviewBlocker) icon = "alert";
      title = r.reviewBlocker
        ? "The review can't start"
        : rounds > 0
          ? "The work changed, ready for another review"
          : "Ready for your review step";
      text = (
        <span>
          {taskName}.{" "}
          {r.reviewBlocker ??
            `Your team requires ${required} before this job can finish. Nothing starts until you click.`}
        </span>
      );
      actions = (
        <>
          <Button
            size="sm"
            variant="primary"
            icon="play"
            busy={gate.busy === "run"}
            disabled={busy || !!r.reviewBlocker}
            onClick={() => void gate.run("review")}
          >
            {runLabel("review", rounds > 0)}
          </Button>
          {skipButton("review")}
          {openTab}
        </>
      );
      break;
    case "reviewChanges":
      icon = "alert";
      title = "The review asked for changes";
      text = (
        <span>
          {taskName}. {agentName(latestRound(r)?.provider ?? "")}, round {rounds} of {r.config.maxRounds}: {must.length}{" "}
          must-fix {must.length === 1 ? "comment" : "comments"} still open.
        </span>
      );
      detail = meter(rounds, false);
      actions = (
        <>
          {sendBackButton(true)}
          {overrideButton}
          {openTab}
        </>
      );
      break;
    case "cap":
      icon = "alert";
      tone = "danger";
      title = `The review used all ${r.config.maxRounds} rounds`;
      text = (
        <span>{taskName}. The reviewer still asks for changes and no agent is working on it, so it is your call.</span>
      );
      detail = <>{meter(rounds, true)}</>;
      actions = (
        <>
          <Button size="sm" variant="primary" icon="terminal" disabled={busy} onClick={takeOver}>
            Take over task
          </Button>
          <Button size="sm" icon="send" disabled={busy} onClick={() => setInstruct(true)}>
            Send instructions
          </Button>
          {overrideButton}
          {openTab}
        </>
      );
      break;
    case "qaPending": {
      const approved = rounds > 0 && !r.override && r.config.review && !reviewSkip;
      title = approved
        ? "Review approved, ready for QA"
        : reviewSkip
          ? "Review skipped by you, ready for QA"
          : "Ready for QA";
      text = approved ? (
        <span>
          {taskName}. {agentName(latestRound(r)?.provider ?? "")} approved round {rounds}. QA runs the repository's own
          checks on the job branch and changes nothing.
        </span>
      ) : reviewSkip ? (
        <span>
          {taskName}. You skipped the review at {clockTime(reviewSkip.at)}. Your team still requires QA.
        </span>
      ) : (
        <span>{taskName}. Your team requires QA before this job can finish. Nothing starts until you click.</span>
      );
      actions = (
        <>
          <Button
            size="sm"
            variant="primary"
            icon="play"
            busy={gate.busy === "run"}
            disabled={busy}
            onClick={() => void gate.run("qa")}
          >
            {runLabel("qa")}
          </Button>
          {skipButton("qa")}
          {openTab}
        </>
      );
      break;
    }
    case "qaFailed":
      icon = "alert";
      tone = "danger";
      title = failing ? `QA failed: ${failing.name}` : "QA failed";
      text = (
        <span>
          {taskName}. The checks after it didn't run.{" "}
          {reviewSkip && "You skipped the review, so it can't be sent back to the writer."}
        </span>
      );
      detail = failing && (
        <ul className="overflow-hidden rounded-md border border-line bg-surface-sunk">
          <CheckRow
            name={failing.name}
            command={failing.command}
            state="fail"
            duration={[failing.exitCode === null ? "" : `exit ${failing.exitCode}`, durationText(failing.durationMs)]
              .filter(Boolean)
              .join(", ")}
            log={failing.logTail}
          />
        </ul>
      );
      // The core refuses to send work back for a task whose review the owner skipped.
      actions = (
        <>
          {!reviewSkip && sendBackButton(true)}
          <Button
            size="sm"
            variant={reviewSkip ? "primary" : "secondary"}
            icon="refresh"
            busy={gate.busy === "run"}
            disabled={busy}
            onClick={() => void gate.run("qa")}
          >
            {runLabel("qa", true)}
          </Button>
          {skipButton("qa")}
          {overrideButton}
          {openTab}
        </>
      );
      break;
    case "reviewing":
      icon = "jobs";
      tone = "running";
      title = "A reviewer is reading the changes";
      text = (
        <span>
          {taskName}. A review round times out after {timeoutText(r)}.
        </span>
      );
      detail = meter(rounds + 1, false);
      actions = (
        <>
          <Button size="sm" variant="danger" icon="stop" busy={stopping} onClick={() => void stopReview()}>
            Stop review
          </Button>
          {openTab}
        </>
      );
      break;
    case "qaRunning": {
      const done = run?.checks.filter((c) => c.state === "pass" || c.state === "fail").length ?? 0;
      icon = "jobs";
      tone = "running";
      title = `QA is running, ${done} of ${run?.checks.length ?? 0} checks done`;
      text = <span>{taskName}. Checks run one after another and stop at the first failure.</span>;
      detail = run && (
        <ul className="divide-y divide-line overflow-hidden rounded-md border border-line bg-surface-sunk">
          {run.checks.map((c) => (
            <CheckRow
              key={c.name}
              name={c.name}
              command={c.command}
              state={c.state}
              duration={durationText(c.durationMs)}
            />
          ))}
        </ul>
      );
      actions = openTab && <span className="max-sm:w-full sm:-ml-2.75">{openTab}</span>;
      break;
    }
  }

  // After a restart the agents are gone: keep the question, drop the actions the core would refuse.
  if (restarted && waiting) {
    text = block?.reason;
    actions = (
      <>
        {onCancelJob && (
          <Button size="sm" variant="danger" icon="stop" busy={cancelling} onClick={onCancelJob}>
            Cancel job
          </Button>
        )}
        {openTab}
      </>
    );
  }

  const age = block ? formatAge(toTimestampMs(block.since), now) : "now";
  const taskIdNow = task?.id ?? "";
  return (
    <>
      <GatePrompt
        tone={tone}
        label={waiting ? "Waiting for you" : "Review and QA"}
        icon={icon}
        title={title}
        detail={
          <>
            {!inReview && detail}
            {notice}
          </>
        }
        steps={inReview ? undefined : gateSteps(job, mode)}
        actions={actions}
      >
        {text}
        {waiting && block && (
          <span className="text-text-muted">{age === "now" ? "It has just asked." : `Waiting for ${age}.`}</span>
        )}
      </GatePrompt>
      {skipping && taskIdNow && (
        <SkipStepDialog
          open
          step={skipping}
          taskId={taskIdNow}
          taskTitle={task?.title}
          jobBranch={job.jobBranch}
          busy={gate.busy === "skip"}
          onConfirm={() => void gate.skip(skipping, taskIdNow).then((ok) => ok && setSkipping(null))}
          onCancel={() => setSkipping(null)}
        />
      )}
      <InstructionsDialog
        job={job}
        open={instruct}
        onClose={() => setInstruct(false)}
        onSent={(sent) => handle(sent, "Instructions sent to the writer as a new task.")}
      />
      <OverrideVerdictDialog job={job} open={override} onClose={() => setOverride(false)} onState={onState} />
      <Dialog
        open={preview !== null}
        onClose={() => !sending && setPreview(null)}
        closeDisabled={sending}
        title="Send this to the writer?"
        description="This is the exact message. The writer gets it as a new task on the job branch."
        footer={
          <>
            <Button size="sm" onClick={() => setPreview(null)} disabled={sending} data-autofocus>
              Cancel
            </Button>
            <Button size="sm" variant="primary" icon="send" busy={sending} onClick={() => void sendBack()}>
              Send to agent
            </Button>
          </>
        }
      >
        <pre className="max-h-72 overflow-auto rounded-md bg-surface-sunk p-3 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
          {preview}
        </pre>
      </Dialog>
    </>
  );
}
