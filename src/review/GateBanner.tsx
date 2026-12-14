// The banner on a job that says what the review and QA gate wants (the "Waiting for you" design):
// a prompt per step with Run and Skip, the failed QA and changes-requested prompts with Send back and
// Override, the round-limit prompt with Take over, and the running states. Every step is started by
// the owner. A job loaded after the hub closed shows the prompt but offers only Open Review tab and
// Cancel job, because its agents are gone and the core would refuse Run and Skip.
import { useState, type ReactNode } from "react";
import { Badge, Button, Dialog, GatePrompt, Icon, Meter, useToast } from "../ui";
import { useNow } from "../lib/useNow";
import { formatAge, toTimestampMs } from "../lib/time";
import type { Job } from "../jobs/api";
import { isRestartedBlock } from "../jobs/display";
import type { GateStep, ReviewState } from "./api";
import { reviewApi } from "./client";
import { CheckRow } from "./CheckRow";
import {
  agentName,
  clockTime,
  commentPlace,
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
} from "./display";
import { SkipStepDialog, runLabel, skipLabel, useGateStep } from "./GateActions";
import { OverrideVerdictDialog, errorText, useSentResult, useTakeOver } from "./ReviewPanels";
import { RoundsList } from "./VerdictCard";

export function GateBanner({
  job,
  onState,
  onOpenReviewTab,
  onCancelJob,
  cancelling = false,
}: {
  job: Job;
  /** The review state a command returned; the core's job events carry the rest. */
  onState: (review: ReviewState) => void;
  onOpenReviewTab: () => void;
  onCancelJob?: () => void;
  cancelling?: boolean;
}) {
  const mode = gateMode(job);
  const toast = useToast();
  const now = useNow(30_000, mode !== null && isWaitingMode(mode));
  const { handle, notice } = useSentResult();
  const gate = useGateStep(job.id, onState);
  const takeOver = useTakeOver(job);
  const [skipping, setSkipping] = useState<GateStep | null>(null);
  const [override, setOverride] = useState(false);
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

  const openTab = (
    <Button size="sm" variant="ghost" icon="external" onClick={onOpenReviewTab}>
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
      Override verdict
    </Button>
  );

  // What "Send back to worker" sends, shown in full before it goes.
  const askSendBack = () => {
    if (mode === "qaFailed" && failing) setPreview(qaFailureText(task?.branch ?? null, failing));
    else if (mode === "reviewChanges") setPreview(must.map((c) => `- ${commentPlace(c)}: ${c.text}`).join("\n"));
  };
  const sendBack = async () => {
    setSending(true);
    try {
      const sent =
        mode === "qaFailed"
          ? await reviewApi.sendQaFailureToWorker(job.id)
          : await reviewApi.sendDiffComments(
              job.id,
              must.map((c) => ({ path: c.path, line: c.line, side: c.side, code: "", text: c.text })),
            );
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
      Send back to worker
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

  let icon: ReactNode = null;
  let title: ReactNode;
  let tag: ReactNode = null;
  let text: ReactNode = null;
  let detail: ReactNode = null;
  let actions: ReactNode = null;
  let hint: ReactNode = null;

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
      title = taskName;
      tag = (
        <Badge tone="warning" dot="blocked">
          Ready for review
        </Badge>
      );
      text = `${rounds > 0 ? "The work changed since the last review. " : ""}Your team requires ${required} before this job can finish. Nothing starts until you click.`;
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
      hint = r.reviewBlocker ?? (
        <>
          Up to {r.config.maxRounds} rounds, {timeoutText(r)} each. Skipping is recorded on the task as owner-skipped.
        </>
      );
      break;
    case "reviewChanges":
      icon = <Icon name="alert" size={16} className="text-warning" />;
      title = <>Review asked for changes on {taskName}</>;
      tag = (
        <Badge tone="warning" icon="alert">
          Changes requested
        </Badge>
      );
      text = `${agentName(latestRound(r)?.provider ?? "")}, round ${rounds} of ${r.config.maxRounds}: ${must.length} must-fix comment${must.length === 1 ? "" : "s"} still open.`;
      detail = meter(rounds, false);
      actions = (
        <>
          {sendBackButton(true)}
          {overrideButton}
          {openTab}
        </>
      );
      hint = `Send back delivers the ${must.length} open must-fix comment${must.length === 1 ? "" : "s"} to the writer, who starts the next round of work.`;
      break;
    case "cap":
      icon = <Icon name="alert" size={16} className="text-danger" />;
      title = (
        <>
          Review used all {r.config.maxRounds} rounds on {taskName}
        </>
      );
      tag = (
        <Badge tone="danger" icon="alert">
          Round limit reached
        </Badge>
      );
      text = `The reviewer still asks for changes after ${r.config.maxRounds} rounds. Take over the task yourself, or override the verdict with a reason.`;
      detail = (
        <>
          {meter(rounds, true)}
          <RoundsList review={r} />
        </>
      );
      actions = (
        <>
          <Button size="sm" variant="primary" icon="terminal" disabled={busy} onClick={takeOver}>
            Take over task
          </Button>
          {overrideButton}
          {openTab}
        </>
      );
      hint = "Take over opens a terminal in the writer's worktree. Override asks for a reason and records it.";
      break;
    case "qaPending": {
      const approved = rounds > 0 && !r.override && r.config.review && !reviewSkip;
      icon = approved ? <Icon name="check" size={16} className="text-success" /> : null;
      title = approved ? (
        "Review approved, ready for QA"
      ) : reviewSkip ? (
        "Review skipped by you, ready for QA"
      ) : (
        <>Ready for QA: {taskName}</>
      );
      tag = (
        <Badge tone="warning" dot="blocked">
          Ready for QA
        </Badge>
      );
      text = approved ? (
        <>
          {agentName(latestRound(r)?.provider ?? "")} approved round {rounds}. Your team also requires QA, which runs
          the repository's checks on the job branch.
        </>
      ) : reviewSkip ? (
        <>
          {taskName}: you skipped review at {clockTime(reviewSkip.at)}. QA is still required by your team.
        </>
      ) : (
        "Your team requires QA before this job can finish. Nothing starts until you click."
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
      hint = "QA runs repository commands, not an agent. Skipping is recorded on the task as owner-skipped.";
      break;
    }
    case "qaFailed":
      icon = <Icon name="alert" size={16} className="text-danger" />;
      title = <>QA failed on {taskName}</>;
      tag = (
        <Badge tone="danger" icon="alert">
          QA failed
        </Badge>
      );
      text =
        "QA stopped at the first failing check. Send it back to the writer, or override and accept the work as it is.";
      detail = failing && (
        <ul className="overflow-hidden rounded-md border border-line bg-surface-sunk">
          <CheckRow
            name={failing.name}
            command={failing.command}
            state="fail"
            duration={[failing.exitCode === null ? "" : `exit ${failing.exitCode}`, durationText(failing.durationMs)]
              .filter(Boolean)
              .join(" · ")}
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
      hint = reviewSkip
        ? "Send back is not offered because you skipped the review of this task. Override asks for a reason and records it."
        : "Send back delivers the failing command, exit code and log excerpt to the writer. Override asks for a reason and records it.";
      break;
    case "reviewing":
      title = <>A reviewer is checking {taskName}</>;
      tag = (
        <Badge tone="accent" dot="running">
          Round {rounds + 1} of {r.config.maxRounds}
        </Badge>
      );
      text = `The reviewer reads the task diff on ${job.jobBranch}. A review round times out after ${timeoutText(r)}.`;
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
      title = <>QA is running on {taskName}</>;
      tag = (
        <Badge tone="accent" dot="running">
          {done} of {run?.checks.length ?? 0} checks
        </Badge>
      );
      text = "Checks run one after another and stop at the first failure.";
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
      actions = openTab;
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
    hint = null;
  }

  const age = block ? formatAge(toTimestampMs(block.since), now) : "now";
  const taskIdNow = task?.id ?? "";
  return (
    <>
      <GatePrompt
        tone={waiting ? "waiting" : "running"}
        label={waiting ? "Waiting for you" : "Review and QA"}
        icon={icon}
        title={title}
        tag={tag}
        aside={
          waiting && block ? (
            <span className="inline-flex items-center gap-1.5 font-mono text-[12px] text-warning">
              <Icon name="clock" size={12} />
              Waiting {age === "now" ? "just now" : age}
            </span>
          ) : undefined
        }
        detail={
          <>
            {detail}
            {notice}
          </>
        }
        steps={gateSteps(job, mode)}
        actions={actions}
        hint={hint}
      >
        {text}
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
