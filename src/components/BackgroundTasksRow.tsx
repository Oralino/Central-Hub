import { useState } from "react";
import type { BackgroundTask, ChatRef, Subagent } from "../chats/api";
import { api } from "../chats/client";
import { openArtifact } from "../artifacts/store";
import { useLiveChat } from "../chats/liveRuns";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { providerMeta } from "../jobs/api";
import { Button, MascotAvatar, PanelBlock, StatusDot, creatureFor } from "../ui";

/** The model of the newest subagent doing this task. A subagent's description is the task's in one
 * line, cut with "…" when long (`shorten` in Rust). */
function modelOf(subagents: Subagent[] | undefined, task: string): string | undefined {
  const flat = task.trim().split("\n")[0].split(/\s+/).join(" ").trim();
  const same = (d: string) => (d.endsWith("…") ? flat.startsWith(d.slice(0, -1)) : flat === d);
  const matches = (subagents ?? []).filter((s) => same(s.description));
  const running = matches.filter((s) => s.status === "running" || s.status === "spawning");
  return (running.pop() ?? matches.pop())?.model;
}

/**
 * Background tasks of the open chat (T-055): the commands and subagents Claude Code left
 * running after its reply, each with how long it has run and its own Stop. A block of Overview's Now
 * box, there only while something runs. The list comes from the live run (`useLiveChat`), the stop from the run that
 * listed the tasks. A new message goes to Claude alongside them (T-127), and the row says so.
 */
export function BackgroundTasksRow({ chat }: { chat: ChatRef }) {
  const live = useLiveChat(chat);
  const tasks = live.backgroundTasks ?? [];
  const subagents = live.subagents;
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

  if (tasks.length === 0) return null;
  return (
    <PanelBlock title="In the background" trail={<StatusDot status="running" label={`${tasks.length} running`} />}>
      <ul className="flex flex-col gap-1.5">
        {tasks.map((task) => (
          <li key={task.id} className="flex items-center gap-2 text-[12px]">
            <MascotAvatar
              creature={
                task.kind === "local_agent" ? creatureFor(chat.tool, modelOf(subagents, task.description)) : "terminal"
              }
              provider={chat.tool}
              status="running"
              label={`${providerMeta(chat.tool).label} ${task.kind === "local_agent" ? "subagent" : "command"}, running`}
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
            <Button
              variant="danger"
              size="sm"
              aria-label={`Stop ${task.description}`}
              busy={stopping.has(task.id)}
              onClick={() => stop(task)}
            >
              Stop
            </Button>
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="text-[12px] text-danger">
          {error}
        </p>
      )}
      <p className="text-[11px] text-text-muted">
        They keep running when you send a message. Claude reads it alongside them.
      </p>
    </PanelBlock>
  );
}
