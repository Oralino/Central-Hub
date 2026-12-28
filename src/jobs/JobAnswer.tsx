// The top of a job's Tasks view (T-161): one sentence that says how the job stands and whether it needs the
// owner, then a line of facts with "Details". Rendered by JobsView; while the review and QA gate asks for
// something, GateBanner takes the sentence's place.
import { useId, useState, type ReactNode } from "react";
import { openArtifact } from "../artifacts/store";
import { formatMb } from "../lib/format";
import { formatDuration } from "../lib/time";
import { parseRouterModel } from "../providers/display";
import { agentRam, useRamNow } from "../ram/useRam";
import { Answer, Button, Icon } from "../ui";
import { formatTokens, formatUsd, jobCostUsd, normalizeUsage, providerMeta, type Job, type Task } from "./api";
import { OWNER_CANCEL_TEXT, bucketTasks, folderName, isJobActive, isOrchestratorAgent, jobSpan } from "./display";

export interface JobLimitConfig {
  costLimitUsd?: number | null;
  tokenLimit?: number | null;
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

export function JobAnswer({
  job,
  onOpenTask,
  onOpenReview,
}: {
  job: Job;
  onOpenTask: (taskId: string) => void;
  onOpenReview: () => void;
}) {
  const { blocked, running, queued, done, failed } = bucketTasks(job.tasks);
  const total = job.tasks.length;
  const working = running.filter((t) => !t.held);
  const link = (task: Task) => (
    <Button variant="ghost" size="sm" className="max-w-full" onClick={() => onOpenTask(task.id)}>
      <span className="truncate">{task.title}</span>
    </Button>
  );

  // A job can stay blocked while an agent works on what the owner sent after the last review round.
  if (job.status === "blocked" && (blocked.length > 0 || working.length === 0)) {
    if (blocked.length === 0)
      return (
        <Answer icon="alert" tone="warn" title="This job needs you">
          {job.blocked?.reason || "It waits for your answer."}
        </Answer>
      );
    return (
      <Answer
        icon="alert"
        tone="warn"
        title={
          blocked.length === 1 ? `${blocked[0].assigneeRole || "A task"} needs you` : `${blocked.length} tasks need you`
        }
      >
        <span>Waiting:</span>
        {blocked.map((t) => (
          <span key={t.id} className="-mx-1 min-w-0">
            {link(t)}
          </span>
        ))}
        {working.length > 0 && (
          <span className="text-text-muted">{plural(working.length, "other task")} carrying on.</span>
        )}
      </Answer>
    );
  }
  if (isJobActive(job)) {
    const held = running.filter((t) => t.held);
    return (
      <Answer
        icon="jobs"
        tone="running"
        title={
          total === 0
            ? "The lead is planning the tasks"
            : working.length > 0
              ? `${plural(working.length, "agent")} working, ${done.length} of ${total} tasks done`
              : `${done.length} of ${total} tasks done`
        }
      >
        {held.length > 0 ? (
          <>
            <span>You took over</span>
            {held.map((t) => (
              <span key={t.id} className="-mx-1 min-w-0">
                {link(t)}
              </span>
            ))}
            <span>Hand it back when you're finished.</span>
          </>
        ) : (
          <span>Nothing needs you.{queued.length > 0 && ` ${plural(queued.length, "task")} still to start.`}</span>
        )}
      </Answer>
    );
  }
  if (job.status === "completed")
    return (
      <div className="flex flex-col gap-3">
        <Answer
          icon="check"
          tone={failed.length > 0 ? "muted" : "ok"}
          title={
            failed.length > 0
              ? `Finished, but ${failed.length === 1 ? "one task" : `${failed.length} tasks`} failed`
              : total === 1
                ? "Finished: the task is done"
                : `Finished: all ${done.length} tasks are done`
          }
        >
          {failed.length > 0 && (
            <>
              <span>Failed:</span>
              {failed.map((t) => (
                <span key={t.id} className="-mx-1 min-w-0">
                  {link(t)}
                </span>
              ))}
            </>
          )}
          <span className="line-clamp-2">{job.summary || "The work is on its own branch."}</span>
        </Answer>
        <div className="pl-8">
          <Button
            size="sm"
            variant={job.pr ? "secondary" : "primary"}
            icon={job.pr ? "branch" : "diff"}
            onClick={onOpenReview}
          >
            {job.pr
              ? `Pull request #${job.pr.number}${job.pr.state === "open" ? "" : ` (${job.pr.state})`}`
              : "Look at the changes"}
          </Button>
        </div>
      </div>
    );
  if (job.status === "failed")
    return (
      <Answer
        icon="alert"
        tone="danger"
        title={
          failed.length === 1 ? `Stopped: ${failed[0].assigneeRole || "an agent"} couldn't finish` : "This job failed"
        }
      >
        {failed.map((t) => (
          <span key={t.id} className="-mx-1 min-w-0">
            {link(t)}
          </span>
        ))}
        {job.error && <span className="wrap-anywhere">{job.error}</span>}
        <span>
          {done.length} of {plural(total, "task")} finished before that.
        </span>
      </Answer>
    );
  const byOwner = !job.error || job.error === OWNER_CANCEL_TEXT;
  return (
    <Answer icon="x" tone="muted" title={byOwner ? "You cancelled this job" : "This job was stopped"}>
      {!byOwner && <span className="wrap-anywhere">{job.error}</span>}
      <span>
        {done.length} of {plural(total, "task")} done.
      </span>
    </Answer>
  );
}

/** Folder, time, tokens and cost in one line; the rest of what is known about the job opens below it. */
export function JobFacts({
  job,
  nowMs,
  limits,
  onOpenSettings,
}: {
  job: Job;
  nowMs: number;
  limits?: JobLimitConfig;
  onOpenSettings?: () => void;
}) {
  const [open, setOpen] = useState(false);
  const id = useId();
  const ram = useRamNow();
  const live = isJobActive(job);
  const usage = normalizeUsage(job.totalUsage);
  const cost = jobCostUsd(job);
  const { startMs, endMs } = jobSpan(job, nowMs);
  const limit = jobLimit(usage.totalTokens, cost, limits);
  const near = live && limit !== null && limit.pct >= 80;
  const lead = job.agents.find(isOrchestratorAgent);
  const memory = job.agents.reduce((sum, a) => {
    const t = agentRam(ram, job.id, a.id);
    return t?.running ? sum + t.mb : sum;
  }, 0);
  const billed = cost > 0 ? `${formatUsd(cost)} billed` : "No extra cost";
  const limitButton = onOpenSettings && (
    <Button variant="ghost" size="sm" onClick={onOpenSettings}>
      {limit ? "Change limit" : "Set limit"}
    </Button>
  );

  return (
    <div className="flex flex-col gap-3 text-[12px] text-text-muted @2xl:pl-8">
      <div className="flex min-h-7 flex-wrap items-center gap-x-4.5 gap-y-1">
        <span className="inline-flex min-w-0 items-center gap-1.5" title={job.repoPath}>
          <Icon name="folder" size={12} className="shrink-0" />
          <span className="truncate">{folderName(job.repoPath)}</span>
        </span>
        <span className="inline-flex items-center gap-1.5">
          <Icon name="clock" size={12} />
          {formatDuration(endMs - startMs)}
          {live && " so far"}
        </span>
        {!limit?.tokens && <span>{formatTokens(usage.totalTokens)} tokens</span>}
        {limit && (live || near) ? (
          <span
            className={`inline-flex items-center gap-1.5 ${near ? (limit.pct >= 100 ? "text-danger" : "text-warning") : ""}`}
          >
            {near && <Icon name="alert" size={12} />}
            {limit.text}
          </span>
        ) : (
          <span>{billed}</span>
        )}
        {near && limitButton}
        <Button
          variant="ghost"
          size="sm"
          className="-mx-2"
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          onClick={() => setOpen(!open)}
        >
          {open ? "Hide details" : "Details"}
        </Button>
      </div>
      {open && (
        <div id={id} className="flex max-w-225 flex-col gap-3">
          <dl className="grid gap-x-4 gap-y-2 @2xl:grid-cols-[7.5rem_minmax(0,1fr)]">
            <Fact name="What you asked for" strong>
              <span className="whitespace-pre-wrap">{job.goal}</span>
            </Fact>
            {job.status === "completed" && job.summary && (
              <Fact name="Result">
                <span className="whitespace-pre-wrap">{job.summary}</span>
              </Fact>
            )}
            <Fact name="Branch">
              <span className="font-mono">{job.jobBranch}</span>
            </Fact>
            <Fact name="Folder">
              <span className="font-mono">{job.repoPath}</span>
            </Fact>
            <Fact name="Team">
              {job.rosterName ? `${job.rosterName}, led by ` : "Led by "}
              {lead?.provider === "router" && parseRouterModel(lead.model).entryId === null ? (
                "Central API"
              ) : (
                <>
                  {lead ? `${providerMeta(lead.provider).label} ` : ""}
                  <span className="font-mono">
                    {lead?.provider === "router"
                      ? parseRouterModel(lead.model).modelName
                      : (lead?.model ?? job.orchestratorModel)}
                  </span>
                </>
              )}
            </Fact>
            <Fact name="Tokens">
              {formatTokens(usage.inputTokens)} in, {formatTokens(usage.outputTokens)} out
            </Fact>
            <Fact name="Billed per use">
              <span className="flex flex-wrap items-center gap-x-1.5">
                {limit ? `${limit.text}.` : `${formatUsd(cost)}.`} Work on your plans isn't billed.
                {limitButton}
              </span>
            </Fact>
            {memory > 0 && <Fact name="Memory">{formatMb(memory)} for the agents now</Fact>}
          </dl>
          <div>
            <Button size="sm" icon="branch" onClick={() => openArtifact({ kind: "git", root: job.repoPath })}>
              History
            </Button>
          </div>
        </div>
      )}
    </div>
  );
}

function Fact({ name, strong = false, children }: { name: string; strong?: boolean; children: ReactNode }) {
  return (
    <>
      <dt>{name}</dt>
      <dd className={`wrap-anywhere ${strong ? "text-text" : "text-text-secondary"}`}>{children}</dd>
    </>
  );
}

/** The job's spend against the API cost cap, else the token cap; null when neither is set. */
function jobLimit(
  totalTokens: number,
  cost: number,
  limits?: JobLimitConfig,
): { pct: number; text: string; tokens: boolean } | null {
  const costCap = limits?.costLimitUsd ?? 0;
  if (costCap > 0)
    return {
      pct: Math.round((cost / costCap) * 100),
      text: `${formatUsd(cost)} of your ${formatUsd(costCap)} limit`,
      tokens: false,
    };
  const tokenCap = limits?.tokenLimit ?? 0;
  if (tokenCap > 0)
    return {
      pct: Math.round((totalTokens / tokenCap) * 100),
      text: `${formatTokens(totalTokens)} of your ${formatTokens(tokenCap)} token limit`,
      tokens: true,
    };
  return null;
}
