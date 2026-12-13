import { useState } from "react";
import type { BackgroundTask, ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { useLiveChat } from "../chats/liveRuns";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Button, Disclosure, Icon, StatusDot } from "../ui";

/**
 * Background tasks of the open chat (T-055): the commands and subagents Claude Code left
 * running after its reply, each with how long it has run and its own Stop. With none it says
 * nothing is running. The list comes from the live run (`useLiveChat`), the stop from the run that
 * listed the tasks. A new message in the chat ends them (this version), and the row says so.
 */
export function BackgroundTasksRow({ chat }: { chat: ChatRef }) {
  const live = useLiveChat(chat);
  const tasks = live.backgroundTasks ?? [];
  const runId = live.backgroundRunId;
  const now = useNow(1000, tasks.length > 0);
  // Tasks whose Stop was pressed, until the CLI drops them from the list.
  const [stopping, setStopping] = useState<ReadonlySet<string>>(new Set());
  const [error, setError] = useState<string | null>(null);

  const stop = (task: BackgroundTask) => {
    if (!runId) return;
    setError(null);
    setStopping((s) => new Set(s).add(task.id));
    api.stopBackgroundTask(runId, task.id).catch((e) => {
      setStopping((s) => {
        const next = new Set(s);
        next.delete(task.id);
        return next;
      });
      setError(typeof e === "string" ? e : "The task couldn't be stopped.");
    });
  };

  return (
    <Disclosure
      id="panel.background"
      title="Background tasks"
      icon="layers"
      summary={tasks.length > 0 ? `${tasks.length} running` : "None"}
      status={tasks.length > 0 ? <StatusDot status="running" /> : undefined}
      defaultOpen
    >
      {tasks.length === 0 ? (
        <p className="text-[12px] text-text-tertiary">Nothing is running in the background.</p>
      ) : (
        <>
          <ul className="flex flex-col gap-1.5">
            {tasks.map((task) => (
              <li key={task.id} className="flex items-center gap-2 text-[12px]">
                <Icon
                  name={task.kind === "local_agent" ? "robot" : "terminal"}
                  size={14}
                  className="shrink-0 text-text-tertiary"
                  label={task.kind === "local_agent" ? "Subagent" : "Command"}
                />
                <span className="min-w-0 flex-1 truncate text-text-secondary" title={task.description}>
                  {task.description}
                </span>
                {task.startedMs > 0 && (
                  <span className="shrink-0 text-text-muted tabular-nums">{formatDuration(now - task.startedMs)}</span>
                )}
                <Button variant="danger" size="sm" busy={stopping.has(task.id)} onClick={() => stop(task)}>
                  Stop
                </Button>
              </li>
            ))}
          </ul>
          {error && <p className="text-[12px] text-danger">{error}</p>}
          <p className="text-[11px] text-text-muted">Sending the next message in this chat ends them.</p>
        </>
      )}
    </Disclosure>
  );
}
