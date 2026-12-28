// A task opened from the board (T-161), below it: why it waits and what to do about that, its agent's output,
// and its changes and files. Take over holds the agent (the core suspends its processes) and opens a real shell
// in its worktree in place of the output; Hand back lets it run again. Rendered by JobsView.
import { lazy, Suspense, useMemo, useRef, useState } from "react";
import { openArtifact } from "../artifacts/store";
import { formatMb } from "../lib/format";
import { parseRouterModel } from "../providers/display";
import { agentRam, useRamNow } from "../ram/useRam";
import type { StepSkip } from "../review/api";
import type { RouteInfo } from "../settings/api";
import { skipTagText } from "../review/display";
import { Badge, Button, Callout, ConfirmDialog, Icon, ProviderLogo, StatusDot, toProvider } from "../ui";
import { api } from "./client";
import { formatTokens, formatUsd, normalizeUsage, type AgentState, type Job, type Task } from "./api";
import { BlockedActions, canResumeBlock } from "./BlockedActions";
import { TASK_DOT, canTakeOver, folderName, isJobActive } from "./display";
import { LiveLog, type LogEntry } from "./LiveLog";
import { taskLog } from "./logStore";

// xterm loads with the first shell, so it stays out of the main bundle (T-094).
const HeldShell = lazy(() => import("./HeldShell").then((m) => ({ default: m.HeldShell })));

const NO_PROCESS = "This agent runs inside Central, so you can stop it but not take it over.";

export function TaskPanel({
  job,
  task,
  logs,
  visible,
  stopping,
  onStop,
  onTaskChange,
  onOpenWorkerSettings,
  onClose,
}: {
  job: Job;
  task: Task;
  /** The job's log lines, all agents. */
  logs: LogEntry[];
  visible: boolean;
  stopping: boolean;
  /** Stops the task's agent; rejects with the reason when the core refuses. */
  onStop: (agentId: string) => Promise<void>;
  /** A task came back from a block action, take over or hand back. */
  onTaskChange: (task: Task) => void;
  onOpenWorkerSettings?: () => void;
  onClose: () => void;
}) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [confirmStop, setConfirmStop] = useState(false);
  const [showOutput, setShowOutput] = useState(false);
  // Only a take over made here puts the keyboard into the shell; opening a held task leaves it where it was.
  const tookOver = useRef(false);
  const ram = useRamNow();
  const entries = useMemo(() => taskLog(logs, task), [logs, task]);

  const agent = job.agents.find((a) => a.id === task.assigneeId);
  const who = task.assigneeRole || agent?.role || "The agent";
  const routerEntry = agent?.provider === "router" ? parseRouterModel(agent.model).entryId : null;
  const provider = toProvider(routerEntry ?? agent?.provider ?? "");
  const held = task.held === true;
  const active = isJobActive(job) && (task.status === "running" || task.status === "blocked");
  const onIt = active && agent?.status === "running" && agent.currentTaskId === task.id;
  const blocked = task.status === "blocked";
  // These blocks bring their own buttons, Take over included.
  const ownActions = blocked && canResumeBlock(task.blocked?.kind);
  const output = held || onIt || (active && (!blocked || entries.length > 0)) || showOutput;
  const skips = (job.review?.skips ?? []).filter((s) => s.taskId === task.id);
  const note = task.reviewNote || task.summary;

  async function hold(on: boolean) {
    setBusy(true);
    setError(null);
    tookOver.current = on;
    try {
      onTaskChange(await (on ? api.jobTakeOver : api.jobHandBack)(job.id, task.id));
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  async function stop() {
    if (!agent) return;
    setError(null);
    try {
      await onStop(agent.id);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setConfirmStop(false);
    }
  }

  // A merged task's work is its merge commit on the job branch; an unmerged one is in its worktree.
  const changes = task.mergedCommit
    ? () => openArtifact({ kind: "diff", root: job.repoPath, commit: task.mergedCommit!, label: `${task.id}, merged` })
    : task.worktreePath
      ? () =>
          openArtifact({ kind: "diff", root: task.worktreePath!, base: job.jobBranch, label: `Changes, ${task.id}` })
      : null;

  return (
    <section
      aria-label={task.title}
      className="flex scroll-my-5 flex-col gap-3 rounded-lg border border-line-strong bg-surface-sunk px-3.5 pt-2 pb-3.5 text-[12px] text-text-secondary"
    >
      <header className="flex items-center gap-2.5">
        {provider && <ProviderLogo provider={provider} named />}
        <h2 className="min-w-0 truncate text-[13px] font-medium text-text" title={task.title}>
          {task.title}
        </h2>
        <span className="shrink-0" role="status">
          {held ? (
            <span className="inline-flex items-center gap-1.5">
              <Icon name="terminal" size={12} />
              You took over
            </span>
          ) : task.status === "cancelled" ? (
            <span className="inline-flex items-center gap-1.5 text-text-muted">
              <Icon name="x" size={12} />
              Cancelled
            </span>
          ) : (
            <StatusDot status={TASK_DOT[task.status]} label={stateWord(task)} />
          )}
        </span>
        <Button variant="ghost" size="sm" icon="x" className="ml-auto" aria-label="Close task" onClick={onClose} />
      </header>

      {blocked && (
        <div className="flex max-w-225 flex-col gap-2.5">
          <p className="wrap-anywhere text-text">{task.blocked?.reason || "Waiting for you."}</p>
          {task.blocked?.kind === "approval" && <p>Answer it in Needs you, and the agent carries on.</p>}
          <BlockedActions
            jobId={job.id}
            taskId={task.id}
            kind={task.blocked?.kind}
            live={onIt && agent ? { agentId: agent.id, takeoverable: task.takeoverable } : null}
            onChanged={(t) => {
              tookOver.current = t.held === true;
              onTaskChange(t);
            }}
            onOpenWorkerSettings={onOpenWorkerSettings}
          />
        </div>
      )}
      {!blocked && note ? (
        <p className="line-clamp-6 max-w-225 wrap-anywhere whitespace-pre-wrap text-text">{note}</p>
      ) : (
        !blocked &&
        !active &&
        task.description && (
          <p className="line-clamp-6 max-w-225 wrap-anywhere whitespace-pre-wrap">{task.description}</p>
        )
      )}
      {error && <Callout tone="danger">{error}</Callout>}

      {output && (
        <div className="flex flex-col gap-2">
          <div className="flex min-h-7 flex-wrap items-center gap-2">
            <span className="min-w-0 flex-1">
              {held ? (
                <>
                  Your shell in{" "}
                  <span className="font-mono" title={task.worktreePath ?? undefined}>
                    {folderName(task.worktreePath)}
                  </span>
                  . {who} is paused.
                </>
              ) : (
                `What ${who} ${onIt && !blocked ? "is doing" : "did"}`
              )}
            </span>
            {held ? (
              <Button size="sm" variant="primary" icon="play" busy={busy} onClick={() => void hold(false)}>
                Hand back
              </Button>
            ) : (
              !ownActions && (
                <>
                  {canTakeOver(task) && (
                    <Button size="sm" icon="terminal" busy={busy} onClick={() => void hold(true)}>
                      Take over
                    </Button>
                  )}
                  {onIt && (
                    <Button size="sm" icon="stop" busy={stopping} onClick={() => setConfirmStop(true)}>
                      Stop agent
                    </Button>
                  )}
                </>
              )
            )}
          </div>
          {held ? (
            task.worktreePath ? (
              <Suspense fallback={<div className="h-70 rounded-lg border border-line bg-surface-sunk" />}>
                <HeldShell
                  jobId={job.id}
                  taskId={task.id}
                  folder={task.worktreePath}
                  label={`Shell in ${who}'s folder`}
                  takeFocus={tookOver.current}
                />
              </Suspense>
            ) : (
              <Callout tone="danger">This task has no folder yet, so there is no shell to open.</Callout>
            )
          ) : (
            <LiveLog
              entries={entries}
              showAgent={false}
              label={`Output of ${who}`}
              visible={visible}
              ended={!active}
              className="h-55"
            />
          )}
          {onIt && task.takeoverable === false && <p className="text-text-muted">{NO_PROCESS}</p>}
        </div>
      )}

      {skips.length > 0 && <Skips skips={skips} />}
      <div className="flex flex-wrap items-center gap-2">
        {changes && (
          <Button size="sm" icon="diff" onClick={changes}>
            Changes
          </Button>
        )}
        {task.worktreePath && !task.mergedCommit && (
          <Button size="sm" icon="folder" onClick={() => openArtifact({ kind: "tree", root: task.worktreePath! })}>
            Files
          </Button>
        )}
        {!active && !held && entries.length > 0 && (
          <Button size="sm" icon="terminal" aria-expanded={showOutput} onClick={() => setShowOutput(!showOutput)}>
            {showOutput ? "Hide output" : "Show output"}
          </Button>
        )}
        <TaskFacts task={task} agent={agent} ramMb={onIt ? agentRam(ram, job.id, agent.id)?.mb : undefined} />
      </div>

      <ConfirmDialog
        open={confirmStop}
        title={`Stop ${who}?`}
        tone="danger"
        confirmLabel="Stop agent"
        cancelLabel="Keep running"
        busy={stopping}
        onConfirm={() => void stop()}
        onCancel={() => setConfirmStop(false)}
      >
        <p>
          The task ends as cancelled. What the agent has done so far is kept on the task's own branch. The other agents
          carry on.
        </p>
      </ConfirmDialog>
    </section>
  );
}

/** Model, tokens, cost, memory and who chose the agent, in one muted line. */
function TaskFacts({ task, agent, ramMb }: { task: Task; agent?: AgentState; ramMb?: number }) {
  const tokens = normalizeUsage(task.usage).totalTokens;
  const cost = task.apiCostUsd ?? 0;
  const parts = [
    tokens > 0 && `${formatTokens(tokens)} tokens`,
    cost > 0 && `${formatUsd(cost)} billed`,
    ramMb && `${formatMb(ramMb)} of memory`,
    task.routedBy && chosenBy(task.routedBy),
  ].filter(Boolean);
  return (
    <span className="min-w-0 wrap-anywhere text-text-muted" title={task.routedBy?.reason}>
      <span className="font-mono">
        {[task.id, agent && (agent.provider === "router" ? parseRouterModel(agent.model).modelName : agent.model)]
          .filter(Boolean)
          .join(", ")}
      </span>
      {parts.length > 0 && `, ${parts.join(", ")}`}
    </span>
  );
}

function Skips({ skips }: { skips: StepSkip[] }) {
  return (
    <div className="flex flex-wrap gap-1">
      {skips.map((s) => (
        <Badge key={s.step} icon="x">
          {skipTagText(s.step)}
        </Badge>
      ))}
    </div>
  );
}

/** Who chose the task's agent; the full reason is in the tooltip. */
function chosenBy(info: RouteInfo): string {
  if (info.source === "rule") return info.ruleName ? `chosen by the rule "${info.ruleName}"` : "chosen by a rule";
  return info.source === "explicit" ? "chosen by the lead" : "the first free agent";
}

/** The word beside the task's title. */
function stateWord(task: Task): string {
  switch (task.status) {
    case "running":
      return "Working";
    case "blocked":
      return "Needs you";
    case "review":
      return "The lead is checking it";
    case "queued":
      return "Waiting its turn";
    case "done":
      return task.mergedCommit ? "Merged" : "Done";
    case "failed":
      return "Failed";
    case "cancelled":
      return "Cancelled";
  }
}
