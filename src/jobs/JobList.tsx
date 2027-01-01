// The Jobs page body when no job is open (T-161): live jobs under "Now" and ended jobs under
// "Earlier", one column of rows between hairlines. Rendered by JobsView, which owns the header.
import { useMemo, useRef, useState } from "react";
import { formatAge, formatDuration, toTimestampMs } from "../lib/time";
import { Button, Icon, SectionHeader, Segmented, StatusDot, inputClass } from "../ui";
import type { Job, JobStatus } from "./api";
import { bucketTasks, folderName, isJobActive, jobSpan } from "./display";
import { currentTasks } from "./currentTasks";
import { TaskStrip } from "./TaskStrip";

type EndedFilter = "all" | "finished" | "failed";

const FILTERS: { value: EndedFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "finished", label: "Finished" },
  { value: "failed", label: "Failed or cancelled" },
];

const TOOLS_THRESHOLD = 8;
const EARLIER_LIMIT = 5;

function newestMs(job: Job): number {
  return toTimestampMs(job.createdAt) || toTimestampMs(job.updatedAt);
}

function matchesFilter(job: Job, filter: EndedFilter): boolean {
  if (filter === "finished") return job.status === "completed";
  if (filter === "failed") return job.status === "failed" || job.status === "cancelled";
  return true;
}

export function JobList({ jobs, now, onOpen }: { jobs: Job[]; now: number; onOpen: (jobId: string) => void }) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<EndedFilter>("all");
  const [showAllEarlier, setShowAllEarlier] = useState(false);
  const listRef = useRef<HTMLDivElement>(null);

  const hasTools = jobs.length > TOOLS_THRESHOLD;
  const trimmedQuery = hasTools ? query.trim().toLowerCase() : "";
  const activeFilter: EndedFilter = hasTools ? filter : "all";

  const live = useMemo(
    () =>
      jobs
        .filter(isJobActive)
        .sort(
          (a, b) =>
            Number(b.status === "blocked") - Number(a.status === "blocked") ||
            newestMs(b) - newestMs(a) ||
            toTimestampMs(b.updatedAt) - toTimestampMs(a.updatedAt),
        ),
    [jobs],
  );

  const ended = useMemo(() => jobs.filter((job) => !isJobActive(job)), [jobs]);

  const matchedEnded = useMemo(
    () =>
      ended.filter((job) => {
        if (!matchesFilter(job, activeFilter)) return false;
        if (!trimmedQuery) return true;
        return (
          job.title.toLowerCase().includes(trimmedQuery) ||
          folderName(job.repoPath).toLowerCase().includes(trimmedQuery)
        );
      }),
    [ended, activeFilter, trimmedQuery],
  );

  const searching = trimmedQuery !== "";
  const collapsible = !searching && matchedEnded.length > EARLIER_LIMIT + 1;
  const visibleEnded = collapsible && !showAllEarlier ? matchedEnded.slice(0, EARLIER_LIMIT) : matchedEnded;
  const hiddenCount = matchedEnded.length - EARLIER_LIMIT;

  // ArrowUp and ArrowDown move focus between job rows across both sections.
  function onArrow(ev: React.KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const rows = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])];
    const i = rows.indexOf(ev.target as HTMLElement);
    if (i < 0) return;
    ev.preventDefault();
    rows[i + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
  }

  return (
    <div ref={listRef} onKeyDown={onArrow} className="flex flex-col gap-7">
      {hasTools && (
        <div className="flex flex-wrap items-center gap-2.5">
          <div className="relative max-w-105 min-w-0 flex-1 basis-50">
            <Icon
              name="search"
              size={16}
              className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-text-muted"
            />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Find a job"
              aria-label="Find a job"
              className={`${inputClass()} pl-8`}
            />
          </div>
          <div className="max-w-full overflow-x-auto">
            <Segmented size="sm" aria-label="Show" value={filter} onChange={setFilter} options={FILTERS} />
          </div>
        </div>
      )}

      {live.length > 0 && (
        <section aria-label="Now">
          <SectionHeader title="Now" className="mb-2" />
          <div>
            {live.map((job, i) => (
              <JobRow key={job.id} job={job} now={now} first={i === 0} onOpen={() => onOpen(job.id)} />
            ))}
          </div>
        </section>
      )}

      {(ended.length > 0 || searching || activeFilter !== "all") && (
        <section aria-label="Earlier">
          <SectionHeader title="Earlier" className="mb-2" />
          {matchedEnded.length === 0 ? (
            <p className="py-3 text-[12px] text-text-muted">No job matches.</p>
          ) : (
            <div>
              {visibleEnded.map((job, i) => (
                <JobRow key={job.id} job={job} now={now} first={i === 0} onOpen={() => onOpen(job.id)} />
              ))}
              {collapsible && (
                <div className="border-t border-line pt-1.5">
                  <Button variant="ghost" size="sm" className="-ml-0.75" onClick={() => setShowAllEarlier((v) => !v)}>
                    {showAllEarlier ? "Show fewer" : `Show ${hiddenCount} more`}
                  </Button>
                </div>
              )}
            </div>
          )}
        </section>
      )}
    </div>
  );
}

// One job as a full-width row between hairlines; rendered by JobList for both Now and Earlier. The hidden commas
// keep a screen reader from running the cells together ("3 of 3" and "1m ago" read as "3 of 31m ago").
function JobRow({ job, now, first, onOpen }: { job: Job; now: number; first: boolean; onOpen: () => void }) {
  const folder = folderName(job.repoPath);
  const current = currentTasks(job.tasks);
  const tasks = bucketTasks(current);
  const progress = progressWord(job, tasks.done.length, tasks.failed.length, current.length);
  const age = jobAgeText(job, now);

  return (
    <button
      type="button"
      data-row-id={job.id}
      onClick={onOpen}
      className={`flex min-h-10.5 w-full cursor-pointer items-center gap-3 border-t px-2 py-2 text-left transition-colors duration-[120ms] outline-none hover:bg-surface-sunk focus-visible:shadow-focus ${
        first ? "border-transparent" : "border-line"
      }`}
    >
      <JobStateIcon status={job.status} />
      <span className="flex min-w-0 flex-1 flex-wrap items-center gap-x-4 gap-y-1 @3xl:grid @3xl:grid-cols-[minmax(0,1.6fr)_minmax(0,0.85fr)_11.5rem_5rem]">
        <span className="order-1 min-w-0 flex-1 basis-3/4 truncate text-text" title={job.title}>
          {job.title}
        </span>
        <span
          className="order-3 min-w-0 flex-1 basis-1/4 truncate text-[12px] text-text-muted @3xl:order-2"
          title={job.repoPath || undefined}
        >
          <span className="sr-only">, </span>
          {folder}
        </span>
        <span className="order-4 flex min-w-0 items-center gap-2.5 whitespace-nowrap @3xl:order-3">
          <span className="w-21 shrink-0">
            <TaskStrip tasks={current} label={`${tasks.done.length} of ${current.length} tasks done`} />
          </span>
          <span className={`truncate text-[12px] tabular-nums ${progress.tone}`}>
            <span className="sr-only">, </span>
            {progress.text}
          </span>
        </span>
        <span className="order-2 text-right text-[12px] whitespace-nowrap text-text-muted tabular-nums @3xl:order-4">
          <span className="sr-only">, </span>
          {age}
        </span>
      </span>
      <Icon name="chev-r" size={14} className="shrink-0 text-text-muted" />
    </button>
  );
}

function JobStateIcon({ status }: { status: JobStatus }) {
  switch (status) {
    case "running":
      return (
        <span className="inline-flex size-4 shrink-0 items-center justify-center">
          <StatusDot status="running" />
          <span className="sr-only">Running</span>
        </span>
      );
    case "pending":
      return (
        <span className="inline-flex size-4 shrink-0 items-center justify-center text-text-muted">
          <Icon name="clock" size={16} />
          <span className="sr-only">Pending</span>
        </span>
      );
    case "blocked":
      return (
        <span className="inline-flex size-4 shrink-0 items-center justify-center text-warning">
          <Icon name="alert" size={16} />
          <span className="sr-only">Blocked</span>
        </span>
      );
    case "completed":
      return (
        <span className="inline-flex size-4 shrink-0 items-center justify-center text-text-muted">
          <Icon name="check" size={16} />
          <span className="sr-only">Finished</span>
        </span>
      );
    case "failed":
      return (
        <span className="inline-flex size-4 shrink-0 items-center justify-center text-danger">
          <Icon name="alert" size={16} />
          <span className="sr-only">Failed</span>
        </span>
      );
    case "cancelled":
      return (
        <span className="inline-flex size-4 shrink-0 items-center justify-center text-text-muted">
          <Icon name="x" size={16} />
          <span className="sr-only">Cancelled</span>
        </span>
      );
  }
}

function progressWord(job: Job, doneCount: number, failedCount: number, total: number): { text: string; tone: string } {
  if (job.status === "blocked") return { text: "Needs you", tone: "text-warning" };
  if (job.status === "failed") return { text: "Failed", tone: "text-danger" };
  if (job.status === "cancelled") return { text: "Cancelled", tone: "text-text-muted" };
  if (job.status === "completed" && failedCount > 0) return { text: `${failedCount} failed`, tone: "text-text-muted" };
  return { text: `${doneCount} of ${total}`, tone: "text-text-muted" };
}

function jobAgeText(job: Job, now: number): string {
  if (isJobActive(job)) {
    const { startMs, endMs } = jobSpan(job, now);
    return formatDuration(endMs - startMs);
  }
  const at = toTimestampMs(job.updatedAt) || toTimestampMs(job.createdAt);
  const raw = at ? formatAge(at, now) : "now";
  return raw === "now" ? "now" : `${raw} ago`;
}
