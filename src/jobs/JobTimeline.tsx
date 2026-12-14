// Jobs timeline (COMPONENTS.md "Timeline"): one row per agent, one bar per task it worked on,
// from when the task was created to its last update (or now, while it runs). Done bars are
// solid grey, running bars striped blue, review and failed bars outlined, so state reads from
// fill and outline as well as colour. A dashed line marks now while the job runs.
import { ProviderMark, SectionHeader, toProvider } from "../ui";
import { formatDuration, toTimestampMs } from "../lib/time";
import type { AgentState, Job, Task, TaskStatus } from "./api";
import { isJobActive, isOrchestratorAgent, jobSpan } from "./display";

const TICK_STEPS_MIN = [1, 2, 5, 10, 15, 30, 60, 120, 240];
const TARGET_TICKS = 5;
const MIN_BAR_PCT = 1.5;

type Bar = { task: Task; leftPct: number; widthPct: number };

export function JobTimeline({ job, nowMs }: { job: Job; nowMs: number }) {
  const { startMs, endMs } = jobSpan(job, nowMs);
  const step = tickStepMs(endMs - startMs);
  // The axis ends on a whole tick, a little past the last activity.
  const axisMs = Math.max(step, Math.ceil((endMs - startMs) / step) * step);
  const pct = (ms: number) => ((ms - startMs) / axisMs) * 100;
  const ticks = Array.from({ length: Math.round(axisMs / step) + 1 }, (_, i) => i * step);
  const tickPcts = ticks.map((t) => (t / axisMs) * 100);
  const nowPct = isJobActive(job) ? pct(nowMs) : null;

  const rows = [...job.agents]
    .sort((a, b) => Number(isOrchestratorAgent(b)) - Number(isOrchestratorAgent(a)))
    .map((agent) => ({
      agent,
      bars: barsFor(agent, job.tasks, { startMs, nowMs, pct }),
      // The lead plans, reviews and merges for the whole job; its row shows that as one line.
      leadPct: isOrchestratorAgent(agent) ? pct(endMs) : null,
    }));

  return (
    <section className="flex shrink-0 flex-col gap-3" aria-label="Timeline">
      <SectionHeader title="Timeline" action={<Legend />} />
      <div className="grid grid-cols-[168px_minmax(0,1fr)] gap-x-3 rounded-lg border border-line bg-surface-card px-4 py-3">
        <div />
        <div className="relative h-5" aria-hidden="true">
          {ticks.map((t, i) => (
            <span
              key={t}
              className="absolute top-0 -translate-x-1/2 font-mono text-[10px] text-text-muted first:translate-x-0 last:-translate-x-full"
              style={{ left: `${tickPcts[i]}%` }}
            >
              {Math.round(t / 60_000)}m
            </span>
          ))}
          {nowPct !== null && (
            <span
              className="absolute top-0 -translate-x-1/2 bg-surface-card px-1 font-mono text-[10px] text-text"
              style={{ left: `${nowPct}%` }}
            >
              now
            </span>
          )}
        </div>

        {rows.map(({ agent, bars, leadPct }) => (
          <TimelineRow key={agent.id} agent={agent} bars={bars} leadPct={leadPct} tickPcts={tickPcts} nowPct={nowPct} />
        ))}
      </div>
    </section>
  );
}

function TimelineRow({
  agent,
  bars,
  leadPct,
  tickPcts,
  nowPct,
}: {
  agent: AgentState;
  bars: Bar[];
  leadPct: number | null;
  tickPcts: number[];
  nowPct: number | null;
}) {
  const provider = toProvider(agent.provider);
  return (
    <>
      <div className="flex h-8 min-w-0 items-center gap-2">
        {provider && <ProviderMark provider={provider} size="sm" />}
        <span className="truncate text-[13px] text-text">{agent.role}</span>
        {isOrchestratorAgent(agent) && <span className="shrink-0 text-[11px] text-text-muted">lead</span>}
      </div>
      <div className="relative h-8" role="list" aria-label={`${agent.role}'s tasks`}>
        {tickPcts.map((left) => (
          <span
            key={left}
            aria-hidden="true"
            className="absolute inset-y-0 w-px bg-line"
            style={{ left: `${left}%` }}
          />
        ))}
        {leadPct !== null && (
          <span
            aria-hidden="true"
            className="absolute top-1/2 left-0 h-0.5 -translate-y-1/2 rounded-full bg-line-strong"
            style={{ width: `${leadPct}%` }}
          />
        )}
        {bars.map(({ task, leftPct, widthPct }) => (
          <TaskBar key={task.id} task={task} leftPct={leftPct} widthPct={widthPct} />
        ))}
        {nowPct !== null && (
          <span
            aria-hidden="true"
            className="absolute inset-y-0 border-l border-dashed border-text"
            style={{ left: `${nowPct}%` }}
          />
        )}
      </div>
    </>
  );
}

const BAR_STYLE: Record<Exclude<TaskStatus, "queued">, string> = {
  done: "border-transparent bg-text-muted text-bg",
  running: "border-transparent bg-accent bg-hatched text-on-primary",
  review: "border-warning bg-warning-tint text-warning",
  blocked: "border-warning bg-warning-tint text-warning",
  failed: "border-danger bg-danger-tint text-danger",
  cancelled: "border-danger bg-danger-tint text-danger",
};

function TaskBar({ task, leftPct, widthPct }: { task: Task; leftPct: number; widthPct: number }) {
  const status = task.status === "queued" ? "running" : task.status;
  const duration = formatDuration(toTimestampMs(task.updatedAt) - toTimestampMs(task.createdAt));
  const description = `${task.id} ${task.title}, ${status}, ${duration}`;
  return (
    <div
      role="listitem"
      title={description}
      aria-label={description}
      className={`absolute top-1.5 flex h-5 items-center overflow-hidden rounded-xs border px-1.5 text-[11px] whitespace-nowrap ${BAR_STYLE[status]}`}
      style={{ left: `${leftPct}%`, width: `${widthPct}%` }}
    >
      <span className="truncate">
        <span className="font-mono">{task.id}</span> {task.title}
      </span>
    </div>
  );
}

function Legend() {
  const items: { label: string; swatch: string }[] = [
    { label: "done", swatch: "bg-text-muted" },
    { label: "running", swatch: "bg-accent bg-hatched" },
    { label: "review", swatch: "border border-warning" },
    { label: "blocked", swatch: "border border-dashed border-warning" },
    { label: "failed", swatch: "border border-danger" },
  ];
  return (
    <span className="flex items-center gap-3 text-[11px] text-text-muted">
      {items.map((item) => (
        <span key={item.label} className="flex items-center gap-1.5">
          <span aria-hidden="true" className={`size-2.5 rounded-xs ${item.swatch}`} />
          {item.label}
        </span>
      ))}
    </span>
  );
}

function barsFor(
  agent: AgentState,
  tasks: Task[],
  { startMs, nowMs, pct }: { startMs: number; nowMs: number; pct: (ms: number) => number },
): Bar[] {
  return tasks
    .filter((task) => task.assigneeId === agent.id && task.status !== "queued")
    .map((task) => {
      const from = Math.max(startMs, toTimestampMs(task.createdAt) || startMs);
      const to =
        task.status === "running" || task.status === "blocked" ? nowMs : Math.max(from, toTimestampMs(task.updatedAt));
      const leftPct = pct(from);
      return { task, leftPct, widthPct: Math.max(MIN_BAR_PCT, Math.min(100 - leftPct, pct(to) - leftPct)) };
    });
}

/** The smallest step in TICK_STEPS_MIN that gives at most TARGET_TICKS intervals. */
function tickStepMs(spanMs: number): number {
  const minutes =
    TICK_STEPS_MIN.find((m) => spanMs / (m * 60_000) <= TARGET_TICKS) ?? TICK_STEPS_MIN[TICK_STEPS_MIN.length - 1];
  return minutes * 60_000;
}
