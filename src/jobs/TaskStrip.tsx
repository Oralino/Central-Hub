// A job's progress as one short segment per task, finished work first, coloured by status
// (mockups/03-jobs.png job list and Home's live job).
import type { Task, TaskStatus } from "./api";
import { TASK_STATUS_ORDER } from "./display";

const SEGMENT: Record<TaskStatus, string> = {
  done: "bg-success",
  running: "bg-accent",
  review: "bg-warning",
  blocked: "bg-warning",
  failed: "bg-danger",
  cancelled: "bg-danger",
  queued: "bg-line-strong",
};

export function TaskStrip({ tasks, label }: { tasks: Task[]; label: string }) {
  const ordered = [...tasks].sort((a, b) => TASK_STATUS_ORDER.indexOf(a.status) - TASK_STATUS_ORDER.indexOf(b.status));
  if (ordered.length === 0) return <div className="h-[3px] rounded-full bg-line-strong" aria-hidden="true" />;
  return (
    <div role="img" aria-label={label} className="flex gap-[3px]">
      {ordered.map((task) => (
        <span key={task.id} className={`h-[3px] min-w-0 flex-1 rounded-full ${SEGMENT[task.status]}`} />
      ))}
    </div>
  );
}
