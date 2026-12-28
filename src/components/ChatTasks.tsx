import { useState } from "react";
import type { PlanTask } from "../chats/api";
import { savedTasksOpen, saveTasksOpen } from "../chats/tasksOpen";
import { Button, Icon, Spinner } from "../ui";

/**
 * Claude Code's task list (T-048), pinned between the chat and the composer while it is
 * unfinished: open while a reply runs, one line when it ends, until the owner opens or closes it, which
 * then stays that way in this chat (T-208). A finished list moves into its reply (T-149). Rendered by ChatView from live `tasks` events, or from the transcript when a chat opens.
 */
export function ChatTasks({
  tasks,
  running,
  chatKey,
}: {
  tasks: PlanTask[];
  running: boolean;
  /** Tool and id; null for a chat that has no id yet. */
  chatKey: string | null;
}) {
  const [choice, setChoice] = useState(() => (chatKey ? savedTasksOpen(chatKey) : null));
  const open = choice ?? running;
  const toggle = () => {
    setChoice(!open);
    if (chatKey) saveTasksOpen(chatKey, !open);
  };
  const done = tasks.filter((t) => t.status === "completed").length;
  const allDone = done === tasks.length;
  return (
    <div className="mb-2 rounded-xl border border-line-strong px-3 py-1.5">
      <Button variant="ghost" size="sm" className="w-full" aria-expanded={open} onClick={toggle}>
        <span className="flex w-full items-center gap-2">
          <Icon name={allDone ? "check" : "jobs"} size={14} className={allDone ? "text-success" : "text-text"} />
          <span className="text-[13px] text-text">Tasks</span>
          <span className="ml-auto text-[12px] text-text-muted tabular-nums">
            {done} of {tasks.length}
            {allDone ? " done" : ""}
          </span>
          <Icon name={open ? "chev-d" : "chev-r"} size={13} className="text-text-muted" />
        </span>
      </Button>
      {open && <TaskRows tasks={tasks} />}
    </div>
  );
}

/** The list's rows. Used by ChatTasks and by a reply's finished-list line (T-149). */
export function TaskRows({ tasks }: { tasks: PlanTask[] }) {
  return (
    <ul className="mt-1 mb-1 flex flex-col gap-1 px-2.5" aria-label="Tasks">
      {tasks.map((t) => (
        <li key={t.id} className="flex items-start gap-2.5 text-[13px] leading-5">
          <span className="mt-[3px] flex h-3.5 w-3.5 shrink-0 items-center justify-center">
            {t.status === "completed" ? (
              <Icon name="check" size={13} className="text-success" label="Done" />
            ) : t.status === "in_progress" ? (
              <Spinner size={13} />
            ) : (
              <span aria-hidden="true" className="h-3 w-3 rounded-full border border-dashed border-line-strong" />
            )}
          </span>
          <span
            className={
              t.status === "completed"
                ? "text-text-muted line-through"
                : t.status === "in_progress"
                  ? "text-text"
                  : "text-text-muted"
            }
          >
            {t.subject}
            {t.status === "in_progress" && <span className="sr-only"> (in progress)</span>}
          </span>
        </li>
      ))}
    </ul>
  );
}
