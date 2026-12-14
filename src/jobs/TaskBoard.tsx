// The job's task board: Queued, Running, Review and Done columns. Failed tasks sit at the top
// of Done with a red edge. Clicking a task filters the live log to its agent. A task with work
// on disk offers its changes and files as artifacts (T-064). Tasks waiting for the owner get a
// Blocked column of their own (first, only while there are any), each card with its reason (T-090).
import { Badge, Button, Callout, ProviderMark, SectionHeader, StatusDot, toProvider, type Status } from "../ui";
import { openArtifact } from "../artifacts/store";
import type { StepSkip } from "../review/api";
import { skipTagText } from "../review/display";
import { providerMeta, type AgentState, type Task } from "./api";
import { BlockedActions } from "./BlockedActions";
import type { TaskBuckets } from "./display";
import { RoutedBadge } from "./RoutedBadge";

type Column = { title: string; status: Status; tasks: Task[]; empty: string; failed?: Task[]; cancelled?: Task[] };
type Variant = "done" | "failed" | "cancelled" | "blocked";

export function TaskBoard({
  jobId,
  repoPath,
  jobBranch,
  buckets,
  total,
  agentsById,
  filterAgentId,
  onToggleAgent,
  onTaskChange,
  onOpenWorkerSettings,
  skips = [],
}: {
  jobId: string;
  repoPath: string;
  jobBranch: string;
  buckets: TaskBuckets;
  total: number;
  agentsById: Map<string, AgentState>;
  filterAgentId: string | null;
  onToggleAgent: (agentId: string) => void;
  /** A blocked task's block was dismissed or retried; the task the command returned. */
  onTaskChange?: (task: Task) => void;
  /** Opens Settings on Build-job workers, for a permission block. */
  onOpenWorkerSettings?: () => void;
  /** Steps the owner skipped, shown on their task as a neutral tag ("Review skipped by owner"). */
  skips?: StepSkip[];
}) {
  const columns: Column[] = [
    ...(buckets.blocked.length > 0
      ? [{ title: "Blocked", status: "blocked" as const, tasks: buckets.blocked, empty: "Nothing blocked" }]
      : []),
    { title: "Queued", status: "queued", tasks: buckets.queued, empty: "No queued tasks" },
    { title: "Running", status: "running", tasks: buckets.running, empty: "No running tasks" },
    { title: "Review", status: "review", tasks: buckets.review, empty: "Nothing in review" },
    {
      title: "Done",
      status: "done",
      tasks: buckets.done,
      empty: "No completed tasks",
      failed: buckets.failed,
      cancelled: buckets.cancelled,
    },
  ];

  const card = (task: Task, variant?: Variant) => (
    <TaskCard
      key={task.id}
      jobId={jobId}
      task={task}
      variant={variant}
      onTaskChange={onTaskChange}
      onOpenWorkerSettings={onOpenWorkerSettings}
      skips={skips.filter((s) => s.taskId === task.id)}
      assignee={task.assigneeId ? agentsById.get(task.assigneeId) : undefined}
      highlighted={task.assigneeId !== null && task.assigneeId === filterAgentId}
      onToggleAgent={onToggleAgent}
      repoPath={repoPath}
      jobBranch={jobBranch}
    />
  );

  return (
    <section className="flex shrink-0 flex-col gap-3" aria-label="Task board">
      <SectionHeader
        title="Task board"
        meta={`${total} tasks`}
        action={
          <Button size="sm" variant="ghost" icon="branch" onClick={() => openArtifact({ kind: "git", root: repoPath })}>
            History
          </Button>
        }
      />
      <div className={`grid gap-3 ${columns.length > 4 ? "grid-cols-5" : "grid-cols-4"}`}>
        {columns.map((col) => {
          const failed = col.failed ?? [];
          const cancelled = col.cancelled ?? [];
          return (
            <div
              key={col.title}
              className="flex max-h-[260px] flex-col gap-2 overflow-y-auto rounded-lg border border-line bg-surface-card p-2.5"
            >
              <div className="flex items-center gap-2 px-1 py-0.5">
                {/* The pulsing blue dot means work is happening, so an empty Running column shows a still one. */}
                <StatusDot status={col.status === "running" && col.tasks.length === 0 ? "queued" : col.status} />
                <span className="text-[12px] font-medium text-text">{col.title}</span>
                <span className="font-mono text-[11px] text-text-muted tabular-nums">{col.tasks.length}</span>
                {(failed.length > 0 || cancelled.length > 0) && (
                  <span className="ml-auto flex items-center gap-1">
                    {failed.length > 0 && (
                      <Badge tone="danger" dot="failed">
                        {failed.length} failed
                      </Badge>
                    )}
                    {cancelled.length > 0 && <Badge dot="failed">{cancelled.length} cancelled</Badge>}
                  </span>
                )}
              </div>
              {failed.map((task) => card(task, "failed"))}
              {cancelled.map((task) => card(task, "cancelled"))}
              {col.tasks.map((task) =>
                card(task, col.status === "done" ? "done" : col.status === "blocked" ? "blocked" : undefined),
              )}
              {col.tasks.length === 0 && failed.length === 0 && cancelled.length === 0 && (
                <div className="px-1 py-2 text-[12px] text-text-muted">{col.empty}</div>
              )}
            </div>
          );
        })}
      </div>
    </section>
  );
}

function TaskCard({
  jobId,
  task,
  variant,
  assignee,
  highlighted,
  onToggleAgent,
  onTaskChange,
  onOpenWorkerSettings,
  skips,
  repoPath,
  jobBranch,
}: {
  jobId: string;
  task: Task;
  skips: StepSkip[];
  onTaskChange?: (task: Task) => void;
  onOpenWorkerSettings?: () => void;
  variant?: Variant;
  assignee?: AgentState;
  highlighted: boolean;
  onToggleAgent: (agentId: string) => void;
  repoPath: string;
  jobBranch: string;
}) {
  const provider = toProvider(assignee?.provider ?? "");
  const billed = providerMeta(assignee?.provider ?? "").billed;
  const note = task.reviewNote || task.summary;
  const edge =
    variant === "failed"
      ? "border-danger"
      : variant === "blocked"
        ? "border-warning"
        : highlighted
          ? "border-accent"
          : "border-line";

  // A merged task's work is its merge commit on the job branch; an unmerged one is in its worktree.
  const changes = task.mergedCommit
    ? () => openArtifact({ kind: "diff", root: repoPath, commit: task.mergedCommit!, label: `${task.id} · merged` })
    : task.worktreePath
      ? () => openArtifact({ kind: "diff", root: task.worktreePath!, base: jobBranch, label: `Changes · ${task.id}` })
      : null;

  return (
    <div className="flex flex-col gap-1">
      <button
        type="button"
        onClick={() => task.assigneeId && onToggleAgent(task.assigneeId)}
        title={note || task.description || task.title}
        className={`w-full rounded-md border bg-surface-sunk px-3 py-2.5 text-left transition-colors hover:border-line-strong dark:bg-surface-raised ${edge}`}
      >
        <div className={`text-[13px] leading-snug ${variant === "done" ? "text-text-tertiary" : "text-text"}`}>
          <span className="mr-1.5 font-mono text-[11px] text-text-muted">{task.id}</span>
          {task.title}
        </div>
        {variant === "failed" && note && <div className="mt-1 truncate text-[11px] text-danger">{note}</div>}
        {variant === "cancelled" && note && <div className="mt-1 truncate text-[11px] text-text-muted">{note}</div>}
        {task.routedBy && (
          <div className="mt-1.5 space-y-1">
            <RoutedBadge info={task.routedBy} />
            <div className="line-clamp-2 text-[11px] leading-snug text-text-muted">{task.routedBy.reason}</div>
          </div>
        )}
        <div className="mt-2 flex items-center justify-between gap-1.5">
          <span className="flex min-w-0 items-center gap-1.5 text-[12px] text-text-tertiary">
            {provider && <ProviderMark provider={provider} size="sm" />}
            <span className="truncate">
              {task.assigneeRole || assignee?.role || "Unassigned"}
              {billed ? " · API $" : ""}
            </span>
          </span>
          {variant === "failed" && <StatusDot status="failed" label />}
          {variant === "cancelled" && <StatusDot status="failed" label="Cancelled" />}
          {variant === "blocked" && <StatusDot status="blocked" label />}
          {variant === "done" && (
            <span className="shrink-0 font-mono text-[11px] text-text-muted">
              {task.mergedCommit ? "merged" : "done"}
            </span>
          )}
        </div>
        {skips.length > 0 && (
          <div className="mt-2 flex flex-wrap gap-1">
            {skips.map((s) => (
              <Badge key={s.step} icon="x">
                {skipTagText(s.step)}
              </Badge>
            ))}
          </div>
        )}
      </button>
      {variant === "blocked" && (
        <>
          <Callout tone="warning" icon="pause">
            {task.blocked?.reason || "Waiting for you."}
          </Callout>
          <BlockedActions
            jobId={jobId}
            taskId={task.id}
            kind={task.blocked?.kind}
            live={
              assignee?.status === "running" && assignee.currentTaskId === task.id
                ? { agentId: assignee.id, takeoverable: task.takeoverable }
                : null
            }
            onChanged={onTaskChange}
            onOpenWorkerSettings={onOpenWorkerSettings}
          />
        </>
      )}
      {changes && (
        <div className="flex gap-1">
          <Button size="sm" variant="ghost" icon="diff" onClick={changes}>
            Changes
          </Button>
          {task.worktreePath && !task.mergedCommit && (
            <Button
              size="sm"
              variant="ghost"
              icon="folder"
              onClick={() => openArtifact({ kind: "tree", root: task.worktreePath! })}
            >
              Files
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
