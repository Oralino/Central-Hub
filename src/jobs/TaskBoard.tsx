// The board of a job's Tasks view (T-161): Next, Working, Checking and Done between hairlines, plus Needs you,
// Failed and Cancelled only while they hold a card. A working job keeps its four columns so cards can be seen
// moving; an ended one drops the empty ones. A card opens its task in TaskPanel, below the board (JobsView).
import { useMemo, useState, type KeyboardEvent } from "react";
import { formatDuration, toTimestampMs } from "../lib/time";
import { parseRouterModel } from "../providers/display";
import { Button, Icon, ProviderLogo, StatusDot, toProvider, type IconName } from "../ui";
import type { AgentState, Job, Task } from "./api";
import { bucketTasks, gateBlock, isJobActive } from "./display";
import type { LogEntry } from "./LiveLog";
import { taskEndMs } from "./timelineBars";

interface Column {
  key: string;
  title: string;
  /** "running" stands for the blue dot; the rest are icons. */
  icon: IconName | "running";
  ink: string;
  tasks: Task[];
  /** Said while the column is empty; a column without it only shows with cards in it. */
  empty?: string;
  /** Waiting and finished work steps back. */
  quiet?: boolean;
}

/** Cards shown before "Show more": fewer while the board has all its columns. */
const LIVE_CAP = 3;
const ENDED_CAP = 8;

export function TaskBoard({
  job,
  allTasks,
  logs,
  nowMs,
  openId,
  onOpen,
}: {
  job: Job;
  /** The job's tasks with the replaced tries, which `job` leaves out: they tell when an agent moved on. */
  allTasks: Task[];
  logs: LogEntry[];
  nowMs: number;
  openId: string | null;
  /** Opens a task, or closes the open one. */
  onOpen: (taskId: string) => void;
}) {
  const [expanded, setExpanded] = useState<string | null>(null);
  const doing = useMemo(() => lastToolLines(logs), [logs]);
  const doingNow = (t: Task) =>
    inFolder(doing.get(t.id) ?? doing.get(`agent:${t.assigneeId}`) ?? "Working", t.worktreePath);
  const b = bucketTasks(job.tasks);
  // At the review and QA steps the work is over, so the empty columns say nothing.
  const working = isJobActive(job) && (!gateBlock(job) || b.running.length + b.blocked.length > 0);
  const agents = new Map(job.agents.map((a) => [a.id, a]));
  const all: Column[] = [
    { key: "blocked", title: "Needs you", icon: "alert", ink: "text-warning", tasks: b.blocked },
    {
      key: "next",
      title: "Next",
      icon: "clock",
      ink: "text-text-muted",
      tasks: b.queued,
      empty: "Nothing left to start",
      quiet: true,
    },
    { key: "working", title: "Working", icon: "running", ink: "", tasks: b.running, empty: "Nobody is working" },
    {
      key: "checking",
      title: "Checking",
      icon: "eye",
      ink: "text-text-secondary",
      tasks: b.review,
      empty: "Nothing to check",
    },
    { key: "failed", title: "Failed", icon: "alert", ink: "text-danger", tasks: b.failed },
    {
      key: "done",
      title: "Done",
      icon: "check",
      ink: "text-success",
      tasks: newestFirst(b.done),
      empty: "Nothing done yet",
      quiet: true,
    },
    { key: "cancelled", title: "Cancelled", icon: "x", ink: "text-text-muted", tasks: b.cancelled, quiet: true },
  ];
  const columns = all.filter((c) => c.tasks.length > 0 || (working && c.empty));
  const cap = working ? LIVE_CAP : ENDED_CAP;

  // Up and Down move inside a column, Left and Right to the next one that has cards.
  function onArrow(ev: KeyboardEvent<HTMLDivElement>) {
    const card = (ev.target as HTMLElement).closest<HTMLElement>("[data-task-id]");
    if (!card || !ev.key.startsWith("Arrow")) return;
    ev.preventDefault();
    const cols = [...ev.currentTarget.children].map((c) => [...c.querySelectorAll<HTMLElement>("[data-task-id]")]);
    const x = cols.findIndex((c) => c.includes(card));
    const y = cols[x].indexOf(card);
    if (ev.key === "ArrowUp" || ev.key === "ArrowDown") {
      cols[x][y + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
      return;
    }
    const side = ev.key === "ArrowRight" ? cols.slice(x + 1) : cols.slice(0, x).reverse();
    const target = side.find((c) => c.length > 0);
    target?.[Math.min(y, target.length - 1)].focus();
  }

  if (columns.length === 0) return <p className="text-[12px] text-text-muted">This job has no tasks.</p>;
  return (
    <div
      onKeyDown={onArrow}
      className="flex flex-col gap-5 @2xl:-mx-3 @2xl:grid @2xl:auto-cols-fr @2xl:grid-flow-col @2xl:gap-0"
      // Once the work is over, Done takes the width the other columns don't need.
      style={
        working
          ? undefined
          : { gridTemplateColumns: columns.map((c) => `minmax(0, ${c.key === "done" ? 3 : 1}fr)`).join(" ") }
      }
    >
      {columns.map((col) => {
        const open = expanded === col.key || col.tasks.slice(cap).some((t) => t.id === openId);
        const long = col.tasks.length > cap + 1;
        const shown = long && !open ? col.tasks.slice(0, cap) : col.tasks;
        return (
          <section
            key={col.key}
            aria-label={`${col.title}, ${col.tasks.length}`}
            className={`min-w-0 flex-col gap-1.5 @2xl:flex @2xl:border-l @2xl:border-line @2xl:px-3 @2xl:first:border-l-0 ${
              col.tasks.length === 0 ? "hidden" : "flex"
            }`}
          >
            <h2 className="flex h-7 items-center gap-2 text-[12px] font-medium text-text">
              {col.icon === "running" ? (
                // The pulsing blue dot means work is happening, so an empty column shows a still one.
                <StatusDot status={col.tasks.length > 0 ? "running" : "queued"} />
              ) : (
                <Icon name={col.icon} size={13} className={col.tasks.length > 0 ? col.ink : "text-text-muted"} />
              )}
              {col.title}
              <span className="font-mono text-[11px] font-normal text-text-muted tabular-nums">{col.tasks.length}</span>
            </h2>
            {shown.length === 0 ? (
              <p className="py-1.5 text-[12px] text-text-muted">{col.empty}</p>
            ) : (
              <ul
                className={`grid grid-cols-[repeat(auto-fill,minmax(min(100%,14.5rem),1fr))] gap-2 ${working ? "@2xl:grid-cols-1" : ""}`}
              >
                {shown.map((task) => (
                  <li key={task.id} className="flex min-w-0">
                    <TaskCard
                      task={task}
                      agent={task.assigneeId ? agents.get(task.assigneeId) : undefined}
                      doing={task.status === "running" && !task.held ? doingNow(task) : null}
                      ms={taskMs(task, allTasks, nowMs)}
                      quiet={!!col.quiet}
                      open={task.id === openId}
                      onOpen={() => onOpen(task.id)}
                    />
                  </li>
                ))}
              </ul>
            )}
            {long && (
              <Button
                variant="ghost"
                size="sm"
                className="self-start"
                onClick={() => setExpanded(open ? null : col.key)}
              >
                {open ? "Show fewer" : `Show ${col.tasks.length - cap} more`}
              </Button>
            )}
          </section>
        );
      })}
    </div>
  );
}

function TaskCard({
  task,
  agent,
  doing,
  ms,
  quiet,
  open,
  onOpen,
}: {
  task: Task;
  agent?: AgentState;
  /** What the agent is doing right now. */
  doing: string | null;
  /** How long the agent worked on it; null before it starts. */
  ms: number | null;
  quiet: boolean;
  open: boolean;
  onOpen: () => void;
}) {
  const routerEntry = agent?.provider === "router" ? parseRouterModel(agent.model).entryId : null;
  const provider = toProvider(routerEntry ?? agent?.provider ?? "");
  const edge =
    task.status === "blocked"
      ? "border-warning"
      : task.status === "failed"
        ? "border-danger"
        : open
          ? "border-text-muted"
          : "border-line hover:border-line-strong";
  return (
    <button
      type="button"
      data-task-id={task.id}
      aria-expanded={open}
      onClick={onOpen}
      className={`flex min-h-18.5 w-full min-w-0 cursor-pointer flex-col gap-1.5 rounded-lg border px-3 py-2.5 text-left transition-colors duration-[120ms] outline-none focus-visible:shadow-focus ${edge} ${
        open ? "bg-surface-raised" : quiet ? "" : "bg-surface-card"
      }`}
    >
      <span className={`line-clamp-2 leading-snug ${quiet ? "text-text-secondary" : "text-text"}`}>{task.title}</span>
      {task.held ? (
        <span className="flex items-center gap-1.5 text-[12px] text-text-secondary">
          <Icon name="terminal" size={12} />
          You took over
        </span>
      ) : doing !== null ? (
        <span className="flex min-w-0 items-center gap-1.5 text-[12px] text-accent">
          <StatusDot status="running" />
          <span className="truncate">{doing}</span>
        </span>
      ) : task.status === "blocked" ? (
        <span className="truncate text-[12px] text-warning">{task.blocked?.reason || "Waiting for you"}</span>
      ) : null}
      <span className="mt-auto flex min-w-0 items-center gap-1.5 text-[12px] text-text-muted">
        {provider && <ProviderLogo provider={provider} named />}
        <span className="min-w-0 flex-1 truncate">
          <span className="sr-only">, </span>
          {task.assigneeRole || agent?.role || "No agent yet"}
          <span className="sr-only">, </span>
        </span>
        {ms !== null && <span className="shrink-0 font-mono text-[11px] tabular-nums">{formatDuration(ms)}</span>}
      </span>
    </button>
  );
}

const newestFirst = (tasks: Task[]) =>
  [...tasks].sort((a, b) => toTimestampMs(b.updatedAt) - toTimestampMs(a.updatedAt));

/** How long a task took, or has taken so far; null before it starts. */
function taskMs(task: Task, tasks: Task[], nowMs: number): number | null {
  if (task.status === "queued") return null;
  const from = toTimestampMs(task.createdAt);
  if (!from) return null;
  return taskEndMs(task, tasks, nowMs) - from;
}

/** The last tool line ("Edit src/api/retry.ts") of each task, or of its agent for lines without a task. */
function lastToolLines(logs: LogEntry[]): Map<string, string> {
  const last = new Map<string, string>();
  for (const l of logs) if (l.kind === "tool") last.set(l.taskId || `agent:${l.agentId}`, l.text);
  return last;
}

/** Paths in the agent's own folder read from there: "Read calc.py". Tools write them with either slash. */
function inFolder(text: string, folder: string | null): string {
  if (!folder) return text;
  const plain = folder.replace(/[\\/]+$/, "");
  return [plain, plain.replace(/\\/g, "/")].reduce((t, p) => t.split(`${p}\\`).join("").split(`${p}/`).join(""), text);
}
