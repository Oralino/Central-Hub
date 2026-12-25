// A job's progress as one short segment per task, finished work first. Rendered by JobList and
// HomeSidePanel; stays neutral grey by default and reserves colour for running, blocked and failed.
import type { Task, TaskStatus } from "./api";
import { TASK_STATUS_ORDER } from "./display";

const SEGMENT: Record<TaskStatus, string> = {
  done: "bg-text-muted",
  running: "bg-accent",
  review: "bg-text-muted/60",
  blocked: "bg-warning",
  failed: "bg-danger",
  cancelled: "bg-line-strong",
  queued: "bg-line-strong",
};

export function TaskStrip({ tasks, label }: { tasks: Task[]; label: string }) {
  const ordered = [...tasks].sort((a, b) => TASK_STATUS_ORDER.indexOf(a.status) - TASK_STATUS_ORDER.indexOf(b.status));
  if (ordered.length === 0) return <div className="h-0.75 w-full rounded-full bg-line-strong" aria-hidden="true" />;
  return (
    <div role="img" aria-label={label} className="flex w-full gap-0.75">
      {ordered.map((task) => (
        <span key={task.id} className={`h-0.75 min-w-0 flex-1 rounded-full ${SEGMENT[task.status]}`} />
      ))}
    </div>
  );
}
