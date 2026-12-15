import { useState } from "react";
import { openArtifact } from "../artifacts/store";
import type { BackgroundTask, ChatRef, Subagent } from "../chats/api";
import { api } from "../chats/client";
import { useLiveChat } from "../chats/liveRuns";
import { isLiveLine, joinSubagentLines, type SubagentLine } from "../chats/subagentLines";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Badge, Button, LedgerRow, MascotAvatar, StatusDot, creatureFor, type Creature } from "../ui";
import type { Status } from "../ui/StatusDot";

type State = Subagent["status"];
type Line = SubagentLine;

const DOT: Record<State, Status> = { spawning: "queued", running: "running", done: "done", failed: "failed" };
const WORD: Record<State, string> = { spawning: "Spawning", running: "Working", done: "Finished", failed: "Failed" };
const isLive = isLiveLine;

/**
 * Subagents of the open chat (T-087), with what Claude Code left running in the background
 * (T-055) folded in (T-122): one line per subagent or command, each with its mascot (the
 * provider's creature, or the terminal for a command), its state, how long it has run and its
 * latest step. Running background work has its own Stop, and a line backed by a task opens its
 * output or transcript as a side panel tab. Finished lines fold under "Show N finished". The
 * lists come from the live run and clear when the next message is sent, which also ends the
 * background work.
 */
export function SubagentsRow({ chat }: { chat: ChatRef }) {
  const live = useLiveChat(chat);
  const lines = joinSubagentLines(live.subagents ?? [], live.backgroundTasks ?? []);
  const runId = live.backgroundRunId;
  const running = lines.filter(isLive);
  const finished = lines.filter((l) => !isLive(l));
  const failed = finished.filter((l) => l.state === "failed").length;
  const done = finished.length - failed;
  const now = useNow(1000, running.length > 0);
  const [showFinished, setShowFinished] = useState(false);
  // Tasks whose Stop was pressed, until the CLI drops them from the list.
  const [stopping, setStopping] = useState<ReadonlySet<string>>(new Set());
  const [error, setError] = useState<string | null>(null);

  if (lines.length === 0) return null;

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

  // Opens the task's live output (a command) or transcript (a subagent) as a side panel tab (T-075).
  const open = (line: Line) => {
    if (!line.task) return;
    openArtifact({
      kind: "task",
      root: "",
      taskId: line.task.id,
      chatId: chat.id,
      title: line.description,
      agent: line.kind === "agent",
    });
  };

  const summary = [running.length && `${running.length} running`, done && `${done} done`, failed && `${failed} failed`]
    .filter(Boolean)
    .join(" · ");

  const row = (line: Line) => {
    const creature: Creature | null =
      line.kind === "command" ? "terminal" : (creatureFor(chat.tool, line.agentType) ?? "claude");
    const liveLine = isLive(line);
    const body = (
      <>
        <MascotAvatar
          creature={creature}
          provider={chat.tool}
          status={DOT[line.state]}
          label={`${line.kind === "command" ? "Command" : "Subagent"}, ${WORD[line.state].toLowerCase()}`}
        />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-2">
            <span
              className={`min-w-0 flex-1 truncate ${line.kind === "command" ? "font-mono text-[12px]" : "text-[13px]"} ${
                liveLine ? "text-text" : "text-text-tertiary"
              }`}
              title={line.description}
            >
              {line.description}
            </span>
            {liveLine && line.startedMs > 0 && (
              <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
                {formatDuration(now - line.startedMs)}
              </span>
            )}
          </span>
          <span className="flex min-w-0 items-center gap-1.5 text-[11px] text-text-muted">
            {line.task && liveLine ? <Badge>Background</Badge> : <span className="shrink-0">{WORD[line.state]}</span>}
            {line.agentType && <span className="min-w-0 truncate font-mono">{line.agentType}</span>}
            {line.activity && line.state !== "done" && (
              <span className="min-w-0 truncate font-mono">{line.activity}</span>
            )}
          </span>
        </span>
      </>
    );
    return (
      <li key={line.id} className="flex items-center gap-2">
        {line.task ? (
          <button
            type="button"
            onClick={() => open(line)}
            title={
              line.kind === "agent" ? "Show what it is doing in the side panel" : "Show its output in the side panel"
            }
            className="-ml-2 flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 rounded-md px-2 py-1 text-left outline-none hover:bg-surface-raised focus-visible:shadow-focus"
          >
            {body}
          </button>
        ) : (
          <div className="flex min-w-0 flex-1 items-center gap-2.5 py-1">{body}</div>
        )}
        {line.task && liveLine && (
          <Button
            variant="danger"
            size="sm"
            busy={stopping.has(line.task.id)}
            onClick={() => line.task && stop(line.task)}
          >
            Stop
          </Button>
        )}
      </li>
    );
  };

  return (
    <LedgerRow
      icon="robot"
      label="Subagents"
      value={
        <span className="inline-flex items-center gap-1.5">
          {running.length > 0 && <StatusDot status="running" />}
          {summary}
        </span>
      }
      autoOpen={running.length > 0}
      storageKey="hub.ledger.panel.subagents"
    >
      {running.length > 0 && <ul className="flex flex-col gap-1">{running.map(row)}</ul>}
      {finished.length > 0 && (
        <>
          <div className="-ml-2">
            <Button variant="ghost" size="sm" aria-expanded={showFinished} onClick={() => setShowFinished((v) => !v)}>
              {showFinished ? "Hide" : "Show"} {finished.length} finished
            </Button>
          </div>
          {showFinished && <ul className="flex flex-col gap-1">{finished.map(row)}</ul>}
        </>
      )}
      {error && <p className="text-[12px] text-danger">{error}</p>}
      {running.some((l) => l.task) && (
        <p className="text-[11px] text-text-muted">Sending the next message in this chat ends background tasks.</p>
      )}
    </LedgerRow>
  );
}
