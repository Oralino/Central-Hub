// Jobs timeline (T-161): one row per agent that worked, with bars showing when each task ran.
// Rendered by JobActivity; clicking an agent row filters the live output below it.
import { Button, ProviderMark, SectionHeader, toProvider } from "../ui";
import { formatDuration, toTimestampMs } from "../lib/time";
import type { AgentState, Job, Task, TaskStatus } from "./api";
import { isJobActive, isOrchestratorAgent, jobSpan } from "./display";
import { placeBars, taskEndMs } from "./timelineBars";

const TICK_STEPS_MIN = [1, 2, 5, 10, 15, 30, 60, 120, 240];
const TARGET_TICKS = 5;
const MIN_BAR_PCT = 1.5;
/** A tick this close to "now" gives way to it so their labels never collide: 8% on wide axes, 13% on narrow ones. */
const NOW_ROOM_PCT = 8;
const NOW_ROOM_NARROW_PCT = 13;

type Bar = { task: Task; leftPct: number; widthPct: number; durationMs: number };

export function JobTimeline({
  job,
  nowMs,
  agentId,
  onAgent,
}: {
  job: Job;
  nowMs: number;
  agentId: string | null;
  onAgent: (id: string | null) => void;
}) {
  const { startMs, endMs } = jobSpan(job, nowMs);
  const step = tickStepMs(endMs - startMs);
  // The axis ends on a whole tick, a little past the last activity.
  const axisMs = Math.max(step, Math.ceil((endMs - startMs) / step) * step);
  const pct = (ms: number) => ((ms - startMs) / axisMs) * 100;
  const ticks = Array.from({ length: Math.round(axisMs / step) + 1 }, (_, i) => i * step);
  const tickPcts = ticks.map((t) => (t / axisMs) * 100);
  const active = isJobActive(job);
  const nowPct = active ? pct(nowMs) : null;

  const sortedAgents = [...job.agents].sort((a, b) => Number(isOrchestratorAgent(b)) - Number(isOrchestratorAgent(a)));
  const rows: { agent: AgentState; label: string; bars: Bar[]; leadPct: number | null }[] = [];
  const idleAgents: AgentState[] = [];

  for (const agent of sortedAgents) {
    const isLead = isOrchestratorAgent(agent);
    const bars = barsFor(agent, job.tasks, { startMs, nowMs, pct });
    if (isLead || bars.length > 0) {
      rows.push({
        agent,
        label: isLead ? "Lead" : agent.role,
        bars,
        // The lead plans, reviews and merges for the whole job; its row shows that as one line.
        leadPct: isLead ? pct(endMs) : null,
      });
    } else {
      idleAgents.push(agent);
    }
  }

  return (
    <section className="@container flex shrink-0 flex-col gap-3" aria-label="When each agent worked">
      <SectionHeader
        title="When each agent worked"
        meta={agentId === null ? "Pick an agent to see its output" : undefined}
        action={
          agentId !== null ? (
            <Button variant="ghost" size="sm" onClick={() => onAgent(null)}>
              Show everyone
            </Button>
          ) : undefined
        }
      />

      <div className="flex flex-col">
        <div className="grid grid-cols-[116px_minmax(0,1fr)] gap-x-3 @xl:grid-cols-[170px_minmax(0,1fr)]">
          <div />
          <div className="relative h-5" aria-hidden="true">
            {ticks.map((t, i) => {
              const gap = nowPct === null ? Infinity : Math.abs(tickPcts[i] - nowPct);
              if (gap < NOW_ROOM_PCT) return null;
              return (
                <span
                  key={t}
                  className={`absolute top-0 font-mono text-[11px] text-text-muted ${
                    i === 0 ? "" : i === ticks.length - 1 ? "-translate-x-full" : "-translate-x-1/2"
                  } ${gap < NOW_ROOM_NARROW_PCT ? "@max-xl:hidden" : ""}`}
                  style={{ left: `${tickPcts[i]}%` }}
                >
                  {Math.round(t / 60_000)}m
                </span>
              );
            })}
            {nowPct !== null && (
              <span
                className={`absolute top-0 bg-bg px-1 font-mono text-[11px] text-text ${
                  nowPct < 6 ? "" : nowPct > 92 ? "-translate-x-full" : "-translate-x-1/2"
                }`}
                style={{ left: `${nowPct}%` }}
              >
                now
              </span>
            )}
          </div>
        </div>

        {rows.map(({ agent, label, bars, leadPct }) => {
          const selected = agentId === agent.id;
          return (
            <TimelineRow
              key={agent.id}
              agent={agent}
              label={label}
              bars={bars}
              leadPct={leadPct}
              tickPcts={tickPcts}
              nowPct={nowPct}
              selected={selected}
              onToggle={() => onAgent(selected ? null : agent.id)}
            />
          );
        })}
      </div>

      {idleAgents.length > 0 && (
        <p className="text-[12px] text-text-muted">Had nothing to do: {idleAgents.map((a) => a.role).join(", ")}</p>
      )}
    </section>
  );
}

// One agent row across both label and lane; clicking the label toggles output filtering.
function TimelineRow({
  agent,
  label,
  bars,
  leadPct,
  tickPcts,
  nowPct,
  selected,
  onToggle,
}: {
  agent: AgentState;
  label: string;
  bars: Bar[];
  leadPct: number | null;
  tickPcts: number[];
  nowPct: number | null;
  selected: boolean;
  onToggle: () => void;
}) {
  const provider = toProvider(agent.provider);
  return (
    <div
      className={`grid grid-cols-[116px_minmax(0,1fr)] items-center gap-x-3 rounded-sm transition-colors @xl:grid-cols-[170px_minmax(0,1fr)] ${
        selected ? "bg-surface-raised" : ""
      }`}
    >
      <button
        type="button"
        aria-pressed={selected}
        onClick={onToggle}
        className={`flex h-8 min-w-0 cursor-pointer items-center gap-2 rounded-sm px-1.5 text-left outline-none focus-visible:shadow-focus ${
          selected ? "" : "hover:bg-surface-sunk"
        }`}
      >
        {provider && <ProviderMark provider={provider} size="sm" />}
        <span className="truncate text-[13px] text-text" title={label}>
          {label}
        </span>
      </button>
      <div className="relative h-8" role="list" aria-label={`${label}'s tasks`}>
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
        {bars.map((bar) => (
          <TaskBar key={bar.task.id} {...bar} />
        ))}
        {nowPct !== null && (
          <span
            aria-hidden="true"
            className="absolute inset-y-0 border-l border-dashed border-text"
            style={{ left: `${nowPct}%` }}
          />
        )}
      </div>
    </div>
  );
}

const BAR_STYLE: Record<Exclude<TaskStatus, "queued">, string> = {
  done: "border-transparent bg-line-strong text-text",
  running: "border-transparent bg-accent text-on-primary",
  review: "border-line-strong bg-transparent text-text-secondary",
  blocked: "border-warning bg-warning-tint text-warning",
  failed: "border-danger bg-danger-tint text-danger",
  cancelled: "border-transparent bg-line-strong text-text-muted",
};

function TaskBar({ task, leftPct, widthPct, durationMs }: Bar) {
  const status = task.status === "queued" ? "running" : task.status;
  const description = `${task.id} ${task.title}, ${status}, ${formatDuration(durationMs)}`;
  return (
    <div
      role="listitem"
      title={description}
      aria-label={description}
      className={`absolute top-1/2 flex h-4.5 -translate-y-1/2 items-center overflow-hidden rounded-xs border text-[11px] whitespace-nowrap ${BAR_STYLE[status]}`}
      // The 2px keep a task apart from the one its agent took right after it.
      style={{ left: `${leftPct}%`, width: `calc(${widthPct}% - 2px)` }}
    >
      {/* The padding sits in here, so a very short bar can be narrower than it. */}
      <span className="min-w-0 truncate px-1.5">{task.title}</span>
    </div>
  );
}

/** An agent's tasks as bars, in the order it worked on them. Called for each row by JobTimeline. */
function barsFor(
  agent: AgentState,
  tasks: Task[],
  { startMs, nowMs, pct }: { startMs: number; nowMs: number; pct: (ms: number) => number },
): Bar[] {
  const spans = tasks
    .filter((task) => task.assigneeId === agent.id && task.status !== "queued")
    .map((task) => {
      const from = Math.max(startMs, toTimestampMs(task.createdAt) || startMs);
      return { task, from, to: Math.max(from, taskEndMs(task, tasks, nowMs)) };
    })
    .sort((a, b) => a.from - b.from);
  const places = placeBars(
    spans.map(({ from, to }) => ({ fromPct: pct(from), toPct: pct(to) })),
    MIN_BAR_PCT,
  );
  return spans.map(({ task, from, to }, i) => ({ task, durationMs: to - from, ...places[i] }));
}

/** The smallest step in TICK_STEPS_MIN that gives at most TARGET_TICKS intervals. */
function tickStepMs(spanMs: number): number {
  const minutes =
    TICK_STEPS_MIN.find((m) => spanMs / (m * 60_000) <= TARGET_TICKS) ?? TICK_STEPS_MIN[TICK_STEPS_MIN.length - 1];
  return minutes * 60_000;
}
