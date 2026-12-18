import { useState } from "react";
import type { BackgroundTask, ChatRef } from "../chats/api";
import { api } from "../chats/client";
import { openArtifact } from "../artifacts/store";
import { useLiveChat } from "../chats/liveRuns";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Button, Icon, LedgerRow, StatusDot } from "../ui";

/**
 * Background tasks of the open chat (T-055): the commands and subagents Claude Code left
 * running after its reply, each with how long it has run and its own Stop. With none it says
 * nothing is running. The list comes from the live run (`useLiveChat`), the stop from the run that
 * listed the tasks. A new message goes to Claude alongside them (T-127), and the row says so.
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

  // Opens the task's live output (a command) or transcript (a subagent) as a tab of the artifacts panel (T-075).
  const open = (task: BackgroundTask) =>
    openArtifact({
      kind: "task",
      root: "",
      taskId: task.id,
      chatId: chat.id,
      title: task.description,
      agent: task.kind === "local_agent",
    });

  return (
    <LedgerRow
      icon="layers"
      label="Background tasks"
      value={
        tasks.length > 0 ? (
          <span className="inline-flex items-center gap-1.5">
            <StatusDot status="running" />
            {tasks.length} running
          </span>
        ) : (
          "None"
        )
      }
      autoOpen={tasks.length > 0}
      storageKey="hub.ledger.panel.background"
    >
      {tasks.length === 0 ? (
        <p>Nothing is running in the background.</p>
      ) : (
        <div className="flex flex-col gap-2">
          <ul className="flex flex-col gap-1.5">
            {tasks.map((task) => (
              <li key={task.id} className="flex items-center gap-2 text-[12px]">
                <Icon
                  name={task.kind === "local_agent" ? "robot" : "terminal"}
                  size={14}
                  className="shrink-0 text-text-tertiary"
                  label={task.kind === "local_agent" ? "Subagent" : "Command"}
                />
                <button
                  type="button"
                  onClick={() => open(task)}
                  title={
                    task.kind === "local_agent" ? "Show what it is doing in the panel" : "Show its output in the panel"
                  }
                  className="min-w-0 flex-1 cursor-pointer truncate rounded-xs text-left text-text-secondary outline-none hover:text-text focus-visible:shadow-focus"
                >
                  {task.description}
                </button>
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
          <p className="text-[11px] text-text-muted">
            They keep running when you send a message. Claude reads it alongside them.
          </p>
        </div>
      )}
    </LedgerRow>
  );
}
