// The job's task board: Queued, Running, Review and Done columns. Failed tasks sit at the top
// of Done with a red edge. Clicking a task filters the live log to its agent.
import { Badge, ProviderMark, SectionHeader, StatusDot, toProvider, type Status } from "../ui";
import { providerMeta, type AgentState, type Task } from "./api";
import type { TaskBuckets } from "./display";

type Column = { title: string; status: Status; tasks: Task[]; empty: string; failed?: Task[] };

export function TaskBoard({
  buckets,
  total,
  agentsById,
  filterAgentId,
  onToggleAgent,
}: {
  buckets: TaskBuckets;
  total: number;
  agentsById: Map<string, AgentState>;
  filterAgentId: string | null;
  onToggleAgent: (agentId: string) => void;
}) {
  const columns: Column[] = [
    { title: "Queued", status: "queued", tasks: buckets.queued, empty: "No queued tasks" },
    { title: "Running", status: "running", tasks: buckets.running, empty: "No running tasks" },
    { title: "Review", status: "review", tasks: buckets.review, empty: "Nothing in review" },
    { title: "Done", status: "done", tasks: buckets.done, empty: "No completed tasks", failed: buckets.failed },
  ];

  const card = (task: Task, variant?: "done" | "failed") => (
    <TaskCard
      key={task.id}
      task={task}
      variant={variant}
      assignee={task.assigneeId ? agentsById.get(task.assigneeId) : undefined}
      highlighted={task.assigneeId !== null && task.assigneeId === filterAgentId}
      onToggleAgent={onToggleAgent}
    />
  );

  return (
    <section className="flex shrink-0 flex-col gap-3" aria-label="Task board">
      <SectionHeader title="Task board" meta={`${total} tasks`} />
      <div className="grid grid-cols-4 gap-3">
        {columns.map((col) => {
          const failed = col.failed ?? [];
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
                {failed.length > 0 && (
                  <span className="ml-auto">
                    <Badge tone="danger" dot="failed">
                      {failed.length} failed
                    </Badge>
                  </span>
                )}
              </div>
              {failed.map((task) => card(task, "failed"))}
              {col.tasks.map((task) => card(task, col.status === "done" ? "done" : undefined))}
              {col.tasks.length === 0 && failed.length === 0 && (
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
  task,
  variant,
  assignee,
  highlighted,
  onToggleAgent,
}: {
  task: Task;
  variant?: "done" | "failed";
  assignee?: AgentState;
  highlighted: boolean;
  onToggleAgent: (agentId: string) => void;
}) {
  const provider = toProvider(assignee?.provider ?? "");
  const billed = providerMeta(assignee?.provider ?? "").billed;
  const note = task.reviewNote || task.summary;
  const edge = variant === "failed" ? "border-danger" : highlighted ? "border-accent" : "border-line";

  return (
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
      <div className="mt-2 flex items-center justify-between gap-1.5">
        <span className="flex min-w-0 items-center gap-1.5 text-[12px] text-text-tertiary">
          {provider && <ProviderMark provider={provider} size="sm" />}
          <span className="truncate">
            {task.assigneeRole || assignee?.role || "Unassigned"}
            {billed ? " · API $" : ""}
          </span>
        </span>
        {variant === "failed" && <StatusDot status="failed" label />}
        {variant === "done" && (
          <span className="shrink-0 font-mono text-[11px] text-text-muted">
            {task.mergedCommit ? "merged" : "done"}
          </span>
        )}
      </div>
    </button>
  );
}
