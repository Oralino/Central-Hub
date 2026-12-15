// Terminals dock on the Jobs screen (T-094, design C): below the job's content, one live pane per worker
// with a worker rail on the left. A pane shows the worker's log as read-only terminal output. Take over
// holds the worker (its processes are suspended by the core) and opens a real shell in its worktree in the
// same pane; Hand back closes that shell and lets the worker run again. The terminals themselves live
// outside React (dockTerminals.ts, terminal/sessions.ts), so they survive collapsing and leaving the screen.
import "@xterm/xterm/css/xterm.css";
import { useEffect, useMemo, useRef, useState } from "react";
import { Badge, Button, Callout, EmptyState, Icon, ProviderMark, StatusDot, Tooltip, toProvider } from "../ui";
import { attachTerminal, closeTerminal, openTerminal, useTerminalSession } from "../terminal/sessions";
import { api } from "./client";
import type { Job, Task } from "./api";
import { DockResizer } from "./DockResizer";
import { attachOutput, dockOutputKey, dockShellKey, syncOutput } from "./dockTerminals";
import { canTakeOver, dockWorkers, folderName, workerState, type DockWorker, type WorkerState } from "./dockFormat";
import type { LogEntry } from "./LiveLog";
import { useDockLayout } from "./useDockLayout";

const NO_PROCESS =
  "This agent runs inside the app, so there is no separate process to hold. Its output is shown read-only.";

export function TerminalsDock({
  job,
  logs,
  onTaskChange,
}: {
  job: Job;
  /** The job's log lines, all agents. */
  logs: LogEntry[];
  /** A task came back from take over or hand back. */
  onTaskChange: (jobId: string, task: Task) => void;
}) {
  const { height, setHeight, collapsed, toggle } = useDockLayout();
  const workers = useMemo(() => dockWorkers(job.agents, job.tasks), [job.agents, job.tasks]);
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [busy, setBusy] = useState<Set<string>>(() => new Set());
  const [error, setError] = useState<{ taskId: string; message: string } | null>(null);
  const selected = workers.find((w) => w.agent.id === selectedId) ?? workers[0] ?? null;

  // A task that stops being held (handed back, or it ended) closes its shell, per job so a job
  // that is not on screen keeps its shells until it is shown again.
  const focusTask = useRef<string | null>(null);
  const heldShells = useRef(new Map<string, Set<string>>());
  useEffect(() => {
    const now = new Set(job.tasks.filter((t) => t.held).map((t) => dockShellKey(job.id, t.id)));
    for (const key of heldShells.current.get(job.id) ?? []) if (!now.has(key)) closeTerminal(key);
    heldShells.current.set(job.id, now);
  }, [job.id, job.tasks]);

  async function run(kind: "takeOver" | "handBack", worker: DockWorker) {
    const taskId = worker.task.id;
    if (busy.has(taskId)) return;
    setError(null);
    setBusy((prev) => new Set(prev).add(taskId));
    try {
      const task = await (kind === "takeOver" ? api.jobTakeOver : api.jobHandBack)(job.id, taskId);
      if (kind === "handBack") closeTerminal(dockShellKey(job.id, taskId));
      else {
        focusTask.current = taskId;
        setSelectedId(worker.agent.id);
      }
      onTaskChange(job.id, task);
    } catch (err) {
      setError({ taskId, message: err instanceof Error ? err.message : String(err) });
    } finally {
      setBusy((prev) => {
        const next = new Set(prev);
        next.delete(taskId);
        return next;
      });
    }
  }

  return (
    <section
      aria-label="Terminals"
      className="relative flex shrink-0 flex-col border-t border-line bg-bg"
      style={collapsed ? undefined : { height }}
    >
      {!collapsed && <DockResizer height={height} onHeight={setHeight} />}
      <header className="flex h-10 shrink-0 items-center gap-2.5 px-4">
        <Icon name="terminal" size={14} className="shrink-0 text-text-muted" />
        <h2 className="text-[13px] font-semibold text-text">Terminals</h2>
        <span className="inline-flex min-w-0 items-center gap-1 font-mono text-[11px] text-text-muted">
          <Icon name="branch" size={12} className="shrink-0" />
          <span className="truncate">{job.jobBranch}</span>
        </span>
        <span aria-hidden="true" className="text-text-muted">
          ·
        </span>
        <span className="shrink-0 text-[12px] text-text-muted">
          {workers.length} {workers.length === 1 ? "worker" : "workers"}
        </span>
        <Button
          className="ml-auto"
          variant="ghost"
          size="sm"
          icon={collapsed ? "chev-r" : "chev-d"}
          aria-expanded={!collapsed}
          aria-controls="terminals-dock-body"
          onClick={toggle}
        >
          {collapsed ? "Expand" : "Collapse"}
        </Button>
      </header>
      {!collapsed && (
        <div
          id="terminals-dock-body"
          className="grid min-h-0 flex-1 grid-cols-[220px_minmax(0,1fr)] border-t border-line"
        >
          {selected ? (
            <>
              <ul aria-label="Workers" className="min-h-0 space-y-2 overflow-y-auto border-r border-line p-2">
                {workers.map((w) => (
                  <WorkerCard
                    key={w.agent.id}
                    worker={w}
                    selected={w.agent.id === selected.agent.id}
                    busy={busy.has(w.task.id)}
                    onSelect={() => setSelectedId(w.agent.id)}
                    onTakeOver={() => void run("takeOver", w)}
                    onHandBack={() => void run("handBack", w)}
                  />
                ))}
              </ul>
              <WorkerPane
                key={selected.agent.id}
                jobId={job.id}
                worker={selected}
                logs={logs}
                error={error?.taskId === selected.task.id ? error.message : null}
                takeFocus={(taskId) => {
                  const mine = focusTask.current === taskId;
                  if (mine) focusTask.current = null;
                  return mine;
                }}
              />
            </>
          ) : (
            <div className="col-span-2 flex items-center justify-center overflow-y-auto">
              <EmptyState icon="terminal" title="No workers yet">
                Each worker of this job gets a terminal here once the orchestrator hands it a task.
              </EmptyState>
            </div>
          )}
        </div>
      )}
    </section>
  );
}

const CARD_BORDER = {
  selected: "border-line-strong bg-surface-raised",
  blocked: "border-warning bg-surface-card hover:bg-surface-raised",
  idle: "border-line bg-surface-card hover:bg-surface-raised",
};

function WorkerCard({
  worker,
  selected,
  busy,
  onSelect,
  onTakeOver,
  onHandBack,
}: {
  worker: DockWorker;
  selected: boolean;
  busy: boolean;
  onSelect: () => void;
  onTakeOver: () => void;
  onHandBack: () => void;
}) {
  const { agent, task } = worker;
  const state = workerState(task);
  const live = task.status === "running" || task.status === "blocked";
  const border = selected ? CARD_BORDER.selected : state === "blocked" ? CARD_BORDER.blocked : CARD_BORDER.idle;
  return (
    <li className={`rounded-lg border p-2.5 transition-colors ${border}`}>
      <button
        type="button"
        aria-pressed={selected}
        aria-label={`Show ${agent.role}'s terminal`}
        onClick={onSelect}
        className="flex w-full min-w-0 items-start gap-2 rounded-xs text-left"
      >
        <ProviderMark provider={toProvider(agent.provider) ?? "hub"} />
        <span className="min-w-0 flex-1">
          <span className="block truncate text-[13px] font-medium text-text">{agent.role}</span>
          <span className="block truncate text-[12px] text-text-muted">{task.title}</span>
        </span>
      </button>
      <div className="mt-2">
        <StateChip state={state} reason={task.blocked?.reason} />
      </div>
      {task.held ? (
        <Button className="mt-2" size="sm" icon="play" busy={busy} onClick={onHandBack}>
          {busy ? "Handing back…" : "Hand back"}
        </Button>
      ) : canTakeOver(task) ? (
        <Button className="mt-2" size="sm" icon="terminal" busy={busy} onClick={onTakeOver}>
          {busy ? "Taking over…" : "Take over"}
        </Button>
      ) : live && task.takeoverable === false ? (
        <p className="mt-2 text-[11px] leading-snug text-text-muted">{NO_PROCESS}</p>
      ) : null}
    </li>
  );
}

function StateChip({ state, reason }: { state: WorkerState; reason?: string }) {
  switch (state) {
    case "working":
      return (
        <Badge tone="accent" dot="running">
          Working
        </Badge>
      );
    case "blocked":
      return (
        <Tooltip content={reason || "Waiting for you."}>
          <span className="inline-flex">
            <Badge tone="warning" dot="blocked">
              Blocked
            </Badge>
            <span className="sr-only">: {reason || "Waiting for you."}</span>
          </span>
        </Tooltip>
      );
    case "done":
      return (
        <Badge tone="success" dot="done">
          Done
        </Badge>
      );
    case "failed":
      return (
        <Badge tone="danger" dot="failed">
          Failed
        </Badge>
      );
    case "cancelled":
      return <Badge dot="failed">Cancelled</Badge>;
    case "held":
      return <Badge icon="terminal">You are typing</Badge>;
    case "review":
      return (
        <Badge tone="warning" dot="review">
          In review
        </Badge>
      );
    case "queued":
      return <Badge dot="queued">Queued</Badge>;
  }
}

const SHELL_WORD = {
  starting: "Starting shell",
  running: "Shell running",
  exited: "Shell ended",
  failed: "No shell",
} as const;

const STATE_STATUS = {
  working: { status: "running", label: "Working" },
  blocked: { status: "blocked", label: "Blocked" },
  done: { status: "done", label: "Done" },
  failed: { status: "failed", label: "Failed" },
  cancelled: { status: "failed", label: "Cancelled" },
  held: { status: "idle", label: "You are typing" },
  review: { status: "review", label: "In review" },
  queued: { status: "queued", label: "Queued" },
} as const;

function WorkerPane({
  jobId,
  worker,
  logs,
  error,
  takeFocus,
}: {
  jobId: string;
  worker: DockWorker;
  logs: LogEntry[];
  error: string | null;
  /** True once, for the task the owner just took over: the shell then gets the keyboard. */
  takeFocus: (taskId: string) => boolean;
}) {
  const { agent, task } = worker;
  const held = task.held === true;
  const outKey = dockOutputKey(jobId, agent.id);
  const shellKey = dockShellKey(jobId, task.id);
  const worktree = task.worktreePath;
  const shell = useTerminalSession(shellKey);
  const box = useRef<HTMLDivElement>(null);
  const entries = useMemo(() => logs.filter((l) => l.agentId === agent.id), [logs, agent.id]);

  useEffect(() => {
    syncOutput(outKey, entries);
  }, [outKey, entries]);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    // Focus goes into the shell only when the owner has just taken over; showing a held worker's
    // pane any other way leaves the keyboard where it was.
    const before = document.activeElement as HTMLElement | null;
    let detach: () => void;
    let intoShell = false;
    if (held) {
      if (!worktree) return;
      // Idempotent: the shell is made once, here, the first time a held task's pane is shown.
      openTerminal(shellKey, worktree);
      detach = attachTerminal(shellKey, el);
      intoShell = takeFocus(task.id);
    } else {
      detach = attachOutput(outKey, el);
    }
    if (!intoShell && before && before !== document.body) before.focus();
    return detach;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [outKey, shellKey, held, worktree]);

  const word = held ? SHELL_WORD[shell.status] : STATE_STATUS[workerState(task)].label;
  return (
    <div className="flex min-h-0 min-w-0 flex-col">
      <div className="flex h-9 shrink-0 items-center gap-2 border-b border-line px-3.5 text-[12px]">
        <span className="inline-flex shrink-0 items-center gap-1.5 text-text-secondary">
          <Icon name="terminal" size={12} />
          {held ? (
            <span>
              Your shell in{" "}
              <span className="font-mono" title={worktree ?? undefined}>
                {folderName(worktree)}
              </span>
            </span>
          ) : (
            "Output (read-only)"
          )}
        </span>
        <span className="min-w-0 flex-1 truncate text-text-muted">
          {agent.role} · {task.title}
        </span>
        <span className="shrink-0" role="status" aria-live="polite">
          {held ? (
            <span className="text-text-secondary">{word}</span>
          ) : (
            <StatusDot status={STATE_STATUS[workerState(task)].status} label={word} />
          )}
        </span>
      </div>
      {(error || (held && !worktree)) && (
        <Callout tone="danger" className="mx-3.5 mt-2 shrink-0">
          {error ?? "This task has no folder yet, so there is no shell to open."}
        </Callout>
      )}
      <div className="min-h-0 flex-1 bg-surface-sunk px-3.5 py-3">
        <div ref={box} className="h-full w-full" aria-label={`${agent.role} terminal`} />
      </div>
    </div>
  );
}
