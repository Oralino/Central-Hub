// Inline job card rendered inside ChatView when a build job is associated with a conversation.
// Matches the approved chat_job_card_mockup.html / jobs-mockup.html card and DESIGN.md rules (T-020).
import { IconActivity } from "@tabler/icons-react";
import type { Job } from "./api";

export interface ChatJobCardProps {
  job: Job;
  onOpenJob: (jobId: string) => void;
  onCancel?: (jobId: string) => void;
  cancelling?: boolean;
}

export default function ChatJobCard({
  job,
  onOpenJob,
  onCancel,
  cancelling = false,
}: ChatJobCardProps) {
  const totalTasks = job.tasks.length;
  const doneTasks = job.tasks.filter((t) => t.status === "done").length;
  const activeWorkers = job.agents.filter((a) => a.status === "running").length;
  const isActive = job.status === "running" || job.status === "pending";

  const pct =
    totalTasks > 0
      ? Math.min(100, Math.round((doneTasks / totalTasks) * 100))
      : job.status === "completed"
        ? 100
        : 0;

  let iconClass = "text-accent";
  let barClass = "bg-accent";
  let dotClass = "bg-accent run-dot";
  let statusText = "";

  switch (job.status) {
    case "running":
      statusText = `Running on ${job.jobBranch} · ${activeWorkers} active ${activeWorkers === 1 ? "worker" : "workers"}`;
      break;
    case "pending":
      dotClass = "bg-fg-muted";
      statusText = `Starting on ${job.jobBranch}`;
      break;
    case "completed":
      iconClass = "text-success";
      barClass = "bg-success";
      dotClass = "bg-success";
      statusText = `Done on ${job.jobBranch}`;
      break;
    case "failed":
      iconClass = "text-danger";
      barClass = "bg-danger";
      dotClass = "bg-danger";
      statusText = `Failed on ${job.jobBranch}`;
      break;
    case "cancelled":
      iconClass = "text-danger";
      barClass = "bg-danger";
      dotClass = "bg-danger";
      statusText = `Cancelled on ${job.jobBranch}`;
      break;
  }

  return (
    <div className="max-w-[540px] rounded-lg border border-line-strong bg-page p-3.5">
      <div className="flex items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2">
          <IconActivity size={16} className={`shrink-0 ${iconClass}`} aria-hidden="true" />
          <span className="truncate text-[13px] font-medium text-fg">{job.title}</span>
        </div>
        <span className="shrink-0 text-[11px] text-fg-muted tabular-nums">
          {doneTasks} of {totalTasks} {totalTasks === 1 ? "task" : "tasks"}
        </span>
      </div>

      <div
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={pct}
        aria-label={`${job.title} progress`}
        className="mt-2.5 h-[5px] w-full overflow-hidden rounded-full bg-line"
      >
        <div
          className={`h-full rounded-full transition-[width] duration-300 ease-out ${barClass}`}
          style={{ width: `${pct}%` }}
        />
      </div>

      <div className="mt-3 flex items-center justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2 text-[11px] text-fg-muted" role="status" aria-live="polite">
          <span className={`size-[7px] shrink-0 rounded-full ${dotClass}`} aria-hidden="true" />
          <span className="truncate">{statusText}</span>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <button
            type="button"
            onClick={() => onOpenJob(job.id)}
            aria-label={`Open job: ${job.title}`}
            className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] font-medium text-fg transition-colors hover:bg-hover"
          >
            Open job
          </button>
          {isActive && onCancel && (
            <button
              type="button"
              disabled={cancelling}
              aria-busy={cancelling}
              aria-label={`Cancel job: ${job.title}`}
              onClick={() => onCancel(job.id)}
              className="h-7 rounded-lg border border-line-strong px-2.5 text-[12px] text-danger transition-colors hover:bg-hover disabled:opacity-50"
            >
              {cancelling ? "Cancelling…" : "Cancel job"}
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
