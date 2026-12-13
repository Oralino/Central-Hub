// The Jobs screen's left column (mockups/03-jobs.png): every job this session, newest first,
// filtered by All, Live, Done or Failed. Each item shows its status, age, task strip and
// spend; picking one shows it on the right.
import { useState } from "react";
import { Button, Segmented, StatusDot } from "../ui";
import { formatAge, formatDuration, toTimestampMs } from "../lib/time";
import { formatUsd, normalizeUsage, type Job } from "./api";
import { blockedReason, bucketTasks, isJobActive, jobSpan, jobStatusBadge } from "./display";
import { TaskStrip } from "./TaskStrip";

type JobFilter = "all" | "live" | "done" | "failed";

const FILTERS: { value: JobFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "live", label: "Live" },
  { value: "done", label: "Done" },
  { value: "failed", label: "Failed" },
];

const MATCHES: Record<JobFilter, (job: Job) => boolean> = {
  all: () => true,
  live: isJobActive,
  done: (job) => job.status === "completed",
  failed: (job) => job.status === "failed" || job.status === "cancelled",
};

export function JobList({
  jobs,
  selectedId,
  onSelect,
  onNewJob,
}: {
  jobs: Job[];
  selectedId: string | null;
  onSelect: (jobId: string) => void;
  onNewJob: () => void;
}) {
  const [filter, setFilter] = useState<JobFilter>("all");
  const shown = jobs.filter(MATCHES[filter]);

  return (
    <aside className="flex min-h-0 flex-col border-r border-line" aria-label="Jobs">
      <header className="flex h-14 shrink-0 items-center justify-between gap-2 px-4">
        <h1 className="text-title text-text">Jobs</h1>
        <Button variant="primary" size="sm" icon="plus" onClick={onNewJob}>
          New
        </Button>
      </header>
      <div className="shrink-0 px-3 pb-3">
        <Segmented aria-label="Show jobs" size="sm" options={FILTERS} value={filter} onChange={setFilter} />
      </div>
      <ul className="min-h-0 flex-1 space-y-1 overflow-y-auto px-2 pb-3">
        {shown.length === 0 ? (
          <li className="px-2 py-3 text-[12px] text-text-muted">No {filter === "all" ? "" : `${filter} `}jobs.</li>
        ) : (
          shown.map((job) => (
            <li key={job.id}>
              <JobListItem job={job} selected={job.id === selectedId} onSelect={() => onSelect(job.id)} />
            </li>
          ))
        )}
      </ul>
    </aside>
  );
}

function JobListItem({ job, selected, onSelect }: { job: Job; selected: boolean; onSelect: () => void }) {
  const tasks = bucketTasks(job.tasks);
  const badge = jobStatusBadge(job.status);
  const { startMs, endMs } = jobSpan(job);
  const cost = normalizeUsage(job.totalUsage).apiCostUsd;
  const progress = `${tasks.done.length} of ${job.tasks.length}`;
  const waiting = blockedReason(job);
  const detail = [
    waiting ? `Blocked: ${waiting}` : null,
    progress,
    cost > 0 ? formatUsd(cost) : null,
    isJobActive(job) ? formatDuration(endMs - startMs) : null,
    job.status === "failed" && tasks.failed[0] ? `failed on ${tasks.failed[0].id}` : null,
  ].filter(Boolean);

  return (
    <button
      type="button"
      onClick={onSelect}
      aria-current={selected ? "true" : undefined}
      className={`flex w-full flex-col gap-2 rounded-md border px-3 py-2.5 text-left transition-colors ${
        selected ? "border-line-strong bg-surface-raised" : "border-transparent hover:bg-surface-card"
      }`}
    >
      <span className="flex items-center gap-2">
        <StatusDot status={badge.dot} />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-text">{job.title}</span>
        <span className="shrink-0 font-mono text-[11px] text-text-muted">
          {formatAge(toTimestampMs(job.updatedAt) || startMs)}
        </span>
      </span>
      <TaskStrip tasks={job.tasks} label={`${progress} tasks done, ${badge.label.toLowerCase()}`} />
      <span className={`truncate text-[12px] ${waiting ? "text-warning" : "text-text-tertiary"}`}>
        {detail.join(" · ")}
      </span>
    </button>
  );
}
