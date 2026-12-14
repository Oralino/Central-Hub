// The four headline cards above a job: tasks, tokens, API cost against its limit, agents.
import { Button, StatCard } from "../ui";
import { formatTokens, formatUsd, jobCostUsd, normalizeUsage, type Job } from "./api";
import { gateBlock, type TaskBuckets } from "./display";

export interface JobLimitConfig {
  costLimitUsd?: number | null;
  tokenLimit?: number | null;
}

export function JobMetrics({
  job,
  buckets,
  limits,
  onOpenSettings,
}: {
  job: Job;
  buckets: TaskBuckets;
  limits?: JobLimitConfig;
  onOpenSettings?: () => void;
}) {
  const usage = { ...normalizeUsage(job.totalUsage), apiCostUsd: jobCostUsd(job) };
  const total = job.tasks.length;
  const activeAgents = job.agents.filter((a) => a.status === "running").length;
  const limit = jobLimit(usage, limits);

  return (
    <section className="grid shrink-0 grid-cols-4 gap-3" aria-label="Job metrics">
      <StatCard
        label="Tasks"
        value={`${buckets.done.length} / ${total}`}
        bar={{ pct: total > 0 ? (buckets.done.length / total) * 100 : 0, tone: "success" }}
        sub={
          <>
            {buckets.running.length} running · {buckets.review.length} review · {buckets.queued.length} queued
            {buckets.blocked.length > 0 && <span className="text-warning"> · {buckets.blocked.length} blocked</span>}
            {buckets.failed.length > 0 && <span className="text-danger"> · {buckets.failed.length} failed</span>}
          </>
        }
      />
      <StatCard
        label="Tokens"
        value={formatTokens(usage.totalTokens)}
        bar={{ pct: usage.totalTokens > 0 ? (usage.outputTokens / usage.totalTokens) * 100 : 0, tone: "accent" }}
        sub={
          <span className="font-mono">
            {formatTokens(usage.inputTokens)} in · {formatTokens(usage.outputTokens)} out
          </span>
        }
      />
      <StatCard
        label="API cost"
        value={formatUsd(usage.apiCostUsd)}
        // With no limit set the track stays empty, so the four cards keep the same shape.
        bar={{
          pct: limit?.pct ?? 0,
          tone: !limit ? "text" : limit.pct >= 100 ? "danger" : limit.pct >= 80 ? "warning" : "text",
        }}
        sub={limit ? `${limit.pct}% · ${limit.text}` : "API-billed only (plan separate)"}
        action={
          onOpenSettings && (
            <Button variant="ghost" size="sm" onClick={onOpenSettings}>
              {limit ? "Limit" : "Set limit"}
            </Button>
          )
        }
      />
      <StatCard
        label="Agents"
        value={`${activeAgents} / ${job.agents.length}`}
        bar={{ pct: job.agents.length > 0 ? (activeAgents / job.agents.length) * 100 : 0, tone: "accent" }}
        // While a review or QA prompt waits there is no countdown to claim: only the owner moves the job.
        // The "30m idle" text is a hint only; the backend does not enforce an idle limit.
        sub={
          gateBlock(job)
            ? "Waiting for you"
            : limit
              ? `${job.agents.length - activeAgents} not running`
              : "Stops at provider quota or 30m idle"
        }
      />
    </section>
  );
}

/** The job's spend against the API cost cap, else the token cap; null when neither is set. */
function jobLimit(
  usage: ReturnType<typeof normalizeUsage>,
  limits?: JobLimitConfig,
): { pct: number; text: string } | null {
  const costCap = limits?.costLimitUsd && limits.costLimitUsd > 0 ? limits.costLimitUsd : null;
  if (costCap !== null) {
    return {
      pct: Math.round((usage.apiCostUsd / costCap) * 100),
      text: `${formatUsd(usage.apiCostUsd)} of ${formatUsd(costCap)} API cap`,
    };
  }
  const tokenCap = limits?.tokenLimit && limits.tokenLimit > 0 ? limits.tokenLimit : null;
  if (tokenCap !== null) {
    return {
      pct: Math.round((usage.totalTokens / tokenCap) * 100),
      text: `${formatTokens(usage.totalTokens)} of ${formatTokens(tokenCap)} tokens`,
    };
  }
  return null;
}
