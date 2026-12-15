// Home's right column (T-123, mockup brain/design/mockups/home-panel-v2.html option A): the
// plans you have connected with their five-hour and long windows as two thin lines each, this
// computer's local models under them, the job running now, every chat that is working across
// your projects, and the default team. Nothing here repeats the main Home column (today's
// tokens, spend, merged tasks, recent chats) or the sidebar's counts. A provider, a window or
// a local source you don't have is left out.
import { useEffect, useState } from "react";
import { api as chatsApi } from "../chats/client";
import { chatKey, type ChatIndex, type ChatSummary, type ChatTool } from "../chats/api";
import { useActiveChatKeys, useLiveChat } from "../chats/liveRuns";
import { currentActivity } from "../components/ActivityTrail";
import type { Job } from "../jobs/api";
import type { RosterPresetOption } from "../jobs/StartJobDialog";
import { bucketTasks, isJobActive, jobSpan } from "../jobs/display";
import { TaskStrip } from "../jobs/TaskStrip";
import { formatElapsed } from "../lib/format";
import { formatDuration } from "../lib/time";
import { useLoaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import { api as strataApi } from "../strata/client";
import type { StrataRun } from "../strata/api";
import { api as systemApi } from "../system/client";
import type { MemorySnapshot } from "../system/api";
import { api as usageApi } from "../usage/client";
import { longWindowName, type ProviderQuota } from "../usage/api";
import {
  Badge,
  Button,
  MascotAvatar,
  ProviderMark,
  SectionHeader,
  StatusDot,
  creatureFor,
  providerName,
  toProvider,
} from "../ui";

export function HomeSidePanel({
  jobs,
  team,
  onOpenJob,
  onEditTeam,
  onOpenChat,
}: {
  jobs: Job[];
  team?: RosterPresetOption;
  onOpenJob: (jobId: string) => void;
  onEditTeam: () => void;
  onOpenChat: (chat: ChatSummary) => void;
}) {
  const liveJob = jobs.find(isJobActive) ?? null;
  const activeChats = useActiveChatKeys();
  return (
    <>
      <PlansSection />
      <ThisComputerSection workRunning={!!liveJob || activeChats.size > 0} />
      <section aria-label="Live job" className="flex flex-col gap-2.5">
        <SectionHeader title="Live job" />
        {liveJob ? (
          <LiveJobCard job={liveJob} onOpen={() => onOpenJob(liveJob.id)} />
        ) : (
          <p className="text-[12px] text-text-muted">No job running. Ask the assistant to build something.</p>
        )}
      </section>
      <RunningNowSection onOpenChat={onOpenChat} />
      {team && <TeamSection team={team} onEdit={onEditTeam} />}
    </>
  );
}

// ---------------------------------------------------------------- Plans

/** One window of a plan: the five hours, or the long one (a week, or a month on Codex free). */
interface PlanWindow {
  label: "5h" | "week" | "month";
  left: number;
  resets: string | null;
}

/** One connected provider's plan (or one pool of it, for Antigravity's model groups). */
interface Plan {
  key: string;
  provider: string;
  name: string;
  windows: PlanWindow[];
}

/** Amber from 75% used, red from 90%. */
function usedTone(used: number): { ink: string; text: string } {
  if (used >= 90) return { ink: "bg-danger", text: "text-danger" };
  if (used >= 75) return { ink: "bg-warning", text: "text-warning" };
  return { ink: "bg-text", text: "text-text-secondary" };
}

/** A reset time in as few words as it needs: "in 3h 25m" within a day, else "Mon 2:00 AM"; null
 * for text that isn't a time. */
function resetShort(raw: string | null, now: number): string | null {
  if (!raw) return null;
  // Only an ISO time is read as a time (Date.parse also accepts loose words and guesses).
  const ms = /^\d{4}-\d{2}-\d{2}T/.test(raw) ? Date.parse(raw) : Number.NaN;
  // Some readers pass on the CLI's own words: keep "Resets in 2h" as "in 2h", drop anything else.
  if (Number.isNaN(ms)) return /^resets\s+/i.test(raw) ? raw.replace(/^resets\s+/i, "") : null;
  const mins = Math.round((ms - now) / 60000);
  if (mins <= 0) return "any moment now";
  if (mins < 24 * 60) return `in ${mins >= 60 ? `${Math.floor(mins / 60)}h ` : ""}${mins % 60}m`;
  const at = new Date(ms);
  return `${at.toLocaleDateString([], { weekday: "short" })} ${at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
}

const QUOTA_RELOAD_MS = 5 * 60_000;

const clampPct = (v: number | null): number | null =>
  v === null || !Number.isFinite(v) ? null : Math.max(0, Math.min(100, v));

/**
 * The plans to show: only signed-in providers, each window it reports and nothing it doesn't.
 * Claude Code first (the owner reads its usage first), then the others in the order the core
 * lists them. The quota command names providers in snake case, so ids go through toProvider.
 */
function plansOf(quotas: ProviderQuota[]): Plan[] {
  const plans = quotas
    .filter((q) => q.status === "available")
    .flatMap((q) => {
      const provider = toProvider(q.provider);
      const base = provider ? providerName(provider) : q.provider;
      return q.pools.map((pool): Plan => {
        const five = clampPct(pool.fiveHourRemainingPct);
        const long = clampPct(pool.weeklyRemainingPct);
        const windows: PlanWindow[] = [];
        if (five !== null) windows.push({ label: "5h", left: five, resets: pool.fiveHourResets });
        if (long !== null)
          windows.push({
            label: longWindowName(pool) === "monthly" ? "month" : "week",
            left: long,
            resets: pool.weeklyResets,
          });
        // Several pools (Antigravity's model groups): name the pool beside the provider.
        const name = q.pools.length > 1 ? `${base} · ${pool.name.replace(/\s*pool$/i, "")}` : base;
        return { key: `${q.provider}:${pool.name}`, provider: q.provider, name, windows };
      });
    })
    .filter((p) => p.windows.length > 0);
  const rank = (p: Plan) => (toProvider(p.provider) === "claudeCode" ? 0 : 1);
  return plans.sort((a, b) => rank(a) - rank(b));
}

/**
 * Plans (T-123): one block per connected plan, its logo and name with the share used in the
 * window that is closer to its limit, then one thin line per window ("5h", "week") that fills
 * as the plan is used, with its share used, and when each resets. Shown as used, like the
 * composer's usage chip, so both read the same way. Hidden when no plan is signed in.
 */
function PlansSection() {
  const [quotas, reload] = useLoaded(() => usageApi.getProviderQuotas());
  const now = useNow(60_000);
  // The core caches each reading for a few minutes; ask again so a Home left open stays true.
  useEffect(() => {
    const timer = setInterval(reload, QUOTA_RELOAD_MS);
    return () => clearInterval(timer);
  }, [reload]);
  // A failed reload keeps the last good reading instead of blanking the plans.
  const [lastGood, setLastGood] = useState<Plan[] | null>(null);
  const fresh = quotas.status === "ready" ? plansOf(quotas.value) : null;
  useEffect(() => {
    if (fresh) setLastGood(fresh);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a new reading matters
  }, [quotas]);
  const plans = fresh ?? lastGood ?? [];
  if ((fresh ?? lastGood) !== null && plans.length === 0) return null;
  return (
    <section aria-label="Plans" className="flex flex-col gap-3">
      <SectionHeader title="Plans" meta={plans.length > 1 ? `${plans.length} connected` : undefined} />
      {quotas.status === "loading" && !lastGood && <p className="text-[12px] text-text-muted">Checking your plans…</p>}
      {quotas.status === "failed" && !lastGood && (
        <p className="text-[12px] text-text-muted">Couldn't check your plans.</p>
      )}
      {plans.map((plan) => {
        // The window closest to its limit is the one with the least left.
        const low = plan.windows.reduce((m, w) => (w.left < m.left ? w : m));
        const lowUsed = 100 - low.left;
        const provider = toProvider(plan.provider);
        const resets = plan.windows
          .map((w) => {
            const at = resetShort(w.resets, now);
            return at ? `${w.label} resets ${at}` : null;
          })
          .filter(Boolean)
          .join(" · ");
        return (
          <div key={plan.key} className="flex flex-col gap-1.5">
            <div className="flex min-w-0 items-center gap-2">
              {provider && <ProviderMark provider={provider} size="sm" />}
              <span className="min-w-0 flex-1 truncate text-[13px] text-text">{plan.name}</span>
              <span className={`shrink-0 font-mono text-[12px] tabular-nums ${usedTone(lowUsed).text}`}>
                {Math.round(lowUsed)}% used
              </span>
            </div>
            <ul className="grid grid-cols-[40px_minmax(0,1fr)_36px] items-center gap-x-2 gap-y-1">
              {plan.windows.map((w) => (
                <li key={w.label} className="contents">
                  <span className="font-mono text-[11px] text-text-muted">{w.label}</span>
                  <span aria-hidden="true" className="h-1 overflow-hidden rounded-full bg-surface-raised">
                    <span
                      className={`block h-full rounded-full ${usedTone(100 - w.left).ink}`}
                      style={{ width: `${100 - w.left}%` }}
                    />
                  </span>
                  <span className="text-right font-mono text-[11px] text-text-muted tabular-nums">
                    {Math.round(100 - w.left)}%<span className="sr-only"> used in the {w.label} window</span>
                  </span>
                </li>
              ))}
            </ul>
            {resets && <span className="text-[11px] text-text-muted">{resets}</span>}
          </div>
        );
      })}
    </section>
  );
}

// ---------------------------------------------------------------- This computer

const LOCAL_POLL_MS = 15_000;

/** What this computer holds now: loaded Ollama models, Strata runs and the memory readings. */
interface LocalState {
  ollama: string[] | null;
  strata: StrataRun[];
  memory: MemorySnapshot | null;
}

/** Polls the local readings while Home shows; a failed read keeps the last memory reading. */
function useLocalState(enabled: boolean): [LocalState, () => void] {
  const [state, setState] = useState<LocalState>({ ollama: null, strata: [], memory: null });
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    const read = () => {
      Promise.all([
        systemApi.ollamaLoadedModels().catch(() => null),
        strataApi.strataRuns().catch(() => [] as StrataRun[]),
        systemApi.systemMemory().catch(() => null),
      ]).then(([ollama, strata, memory]) => {
        if (alive) setState((s) => ({ ollama: ollama ?? s.ollama, strata, memory: memory ?? s.memory }));
      });
    };
    read();
    const timer = setInterval(read, LOCAL_POLL_MS);
    return () => {
      alive = false;
      clearInterval(timer);
    };
  }, [enabled, tick]);
  return [state, () => setTick((t) => t + 1)];
}

const gb = (mb: number) => (mb / 1024).toFixed(1);

/**
 * This computer (T-123): only when Ollama or Strata is set up here. The local models in memory
 * now, each with Unload where the hub may unload it (Ollama, or a Strata run the hub started),
 * then graphics memory and RAM as thin bars. Unload waits while a chat or job is working, since
 * it may be using the model, and while another unload is still going.
 */
function ThisComputerSection({ workRunning }: { workRunning: boolean }) {
  const [catalog] = useLoaded(() => chatsApi.listModels());
  const hasLocal =
    catalog.status === "ready" &&
    catalog.value.local.some((s) => (s.id === "ollama" || s.id === "strata") && s.models.length > 0);
  const [local, refresh] = useLocalState(hasLocal);
  const [busy, setBusy] = useState<string | null>(null);
  if (!hasLocal) return null;

  const runs = local.strata.filter((r) => r.state !== "stopped" && r.state !== "failed");
  const loaded = [
    ...(local.ollama ?? []).map((m) => ({ key: `ollama:${m}`, model: m, source: "ollama" as const, canStop: true })),
    ...runs.map((r) => ({ key: `strata:${r.id}`, model: r.id, source: "strata" as const, canStop: r.byHub })),
  ];
  const unload = (item: (typeof loaded)[number]) => {
    setBusy(item.key);
    const done =
      item.source === "ollama" ? systemApi.ollamaSetLoaded(item.model, false) : strataApi.strataStop(item.model);
    done
      .catch(() => undefined)
      .finally(() => {
        setBusy(null);
        refresh();
      });
  };
  const gpu = local.memory?.gpus[0] ?? null;
  return (
    <section aria-label="This computer" className="flex flex-col gap-2.5">
      <SectionHeader title="This computer" meta={loaded.length > 0 ? `${loaded.length} loaded` : "nothing loaded"} />
      {loaded.length > 0 && (
        <ul className="flex flex-col gap-1">
          {loaded.map((item) => (
            <li key={item.key} className="flex min-w-0 items-center gap-2.5">
              <MascotAvatar
                creature={creatureFor(item.source, item.model)}
                provider={item.source}
                status="done"
                label={`${item.source === "ollama" ? "Ollama" : "Strata"}, loaded`}
              />
              <span className="flex min-w-0 flex-1 flex-col">
                <span className="truncate font-mono text-[12px] text-text" title={item.model}>
                  {item.model}
                </span>
                <span className="text-[11px] text-text-muted">
                  {item.source === "ollama" ? "Ollama" : item.canStop ? "Strata" : "Strata, started in the Strata app"}
                </span>
              </span>
              {item.canStop && (
                <Button
                  variant="ghost"
                  size="sm"
                  busy={busy === item.key}
                  disabled={busy !== null || workRunning}
                  title={workRunning ? "A chat or job is working; unload when it is done" : undefined}
                  onClick={() => unload(item)}
                >
                  Unload
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
      {local.memory && (
        <div className="flex flex-col gap-1.5">
          {gpu && <MemoryLine label="Graphics memory" usedMb={gpu.totalMb - gpu.freeMb} totalMb={gpu.totalMb} />}
          {local.memory.ramTotalMb > 0 && (
            <MemoryLine
              label="RAM"
              usedMb={local.memory.ramTotalMb - local.memory.ramFreeMb}
              totalMb={local.memory.ramTotalMb}
            />
          )}
        </div>
      )}
    </section>
  );
}

function MemoryLine({ label, usedMb, totalMb }: { label: string; usedMb: number; totalMb: number }) {
  const pct = totalMb > 0 ? Math.max(0, Math.min(100, (usedMb / totalMb) * 100)) : 0;
  return (
    <div className="flex flex-col gap-1">
      <span className="flex justify-between gap-2 text-[12px] text-text-secondary">
        {label}
        <span className="font-mono text-[11px] text-text-muted tabular-nums">
          {gb(usedMb)} / {gb(totalMb)} GB
        </span>
      </span>
      <span aria-hidden="true" className="h-1 overflow-hidden rounded-full bg-surface-raised">
        <span className="block h-full rounded-full bg-text-tertiary" style={{ width: `${pct}%` }} />
      </span>
    </div>
  );
}

// ---------------------------------------------------------------- Live job

/** The job running now, as on the Home of v0.1.4: its title and time, one segment per task and
 * the count of each state. */
function LiveJobCard({ job, onOpen }: { job: Job; onOpen: () => void }) {
  const now = useNow(1000);
  const { startMs } = jobSpan(job, now);
  const tasks = bucketTasks(job.tasks);
  const parts = [
    `${tasks.done.length} done`,
    `${tasks.running.length} running`,
    tasks.review.length > 0 ? `${tasks.review.length} in review` : null,
    tasks.queued.length > 0 ? `${tasks.queued.length} queued` : null,
  ].filter(Boolean);
  return (
    <button
      type="button"
      onClick={onOpen}
      className="flex flex-col gap-2.5 rounded-lg border border-line bg-surface-card p-3 text-left transition-colors hover:border-line-strong"
    >
      <span className="flex min-w-0 items-center gap-2">
        <StatusDot status="running" />
        <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-text">{job.title}</span>
        <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
          {formatDuration(now - startMs)}
        </span>
      </span>
      <TaskStrip tasks={job.tasks} label={parts.join(", ")} />
      <span className="text-[12px] text-text-tertiary">{parts.join(" · ")}</span>
    </button>
  );
}

// ---------------------------------------------------------------- Running now

/** Every chat in the index, by key, so a working chat can show its title and folder. */
function indexChats(index: ChatIndex): Map<string, ChatSummary> {
  const all = [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose];
  return new Map(all.map((c) => [chatKey(c), c]));
}

/**
 * Running now (T-123): every chat with a reply running or background tasks left, across all
 * projects, each with its mascot, what it is doing and for how long. Pressing one opens it.
 * Hidden while nothing runs (the Live job above covers jobs).
 */
function RunningNowSection({ onOpenChat }: { onOpenChat: (chat: ChatSummary) => void }) {
  const keys = useActiveChatKeys();
  const [index, setIndex] = useState<Map<string, ChatSummary>>(new Map());
  // Re-read the index when the set of working chats changes, so a brand-new chat finds its title.
  const signature = [...keys].sort().join("|");
  useEffect(() => {
    if (!signature) return;
    let alive = true;
    chatsApi
      .listChats()
      .then((i) => {
        if (alive) setIndex(indexChats(i));
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [signature]);
  if (keys.size === 0) return null;
  return (
    <section aria-label="Running now" className="flex flex-col gap-1.5">
      <SectionHeader title="Running now" meta={`${keys.size} across your projects`} />
      <ul className="flex flex-col">
        {[...keys].map((key) => (
          <RunningChatRow key={key} chatKey={key} summary={index.get(key) ?? null} onOpen={onOpenChat} />
        ))}
      </ul>
    </section>
  );
}

function RunningChatRow({
  chatKey: key,
  summary,
  onOpen,
}: {
  chatKey: string;
  summary: ChatSummary | null;
  onOpen: (chat: ChatSummary) => void;
}) {
  const live = useLiveChat(key);
  const running = !!live.run;
  const now = useNow(1000, running);
  const tool = key.slice(0, key.indexOf(":")) as ChatTool;
  const background = live.backgroundTasks?.length ?? 0;
  const activity = running ? (currentActivity(live.items)?.text ?? "Working…") : null;
  const folder = summary?.folder?.split(/[\\/]/).filter(Boolean).pop() ?? null;
  const detail = [folder, activity ?? (background > 0 ? `${background} left running` : null)]
    .filter(Boolean)
    .join(" · ");
  return (
    <li>
      <button
        type="button"
        disabled={!summary}
        onClick={() => summary && onOpen(summary)}
        className="-mx-2 flex w-[calc(100%+16px)] min-w-0 cursor-pointer items-center gap-2.5 rounded-md px-2 py-1.5 text-left outline-none hover:bg-surface-raised focus-visible:shadow-focus disabled:cursor-default"
      >
        <MascotAvatar
          creature={creatureFor(tool, summary?.via ?? "")}
          provider={tool}
          status={running ? "running" : "idle"}
          label={running ? "Working" : "Background tasks running"}
        />
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="flex min-w-0 items-center gap-2">
            <StatusDot status={running ? "running" : "idle"} />
            <span className="min-w-0 flex-1 truncate text-[13px] text-text">{summary?.title ?? "A new chat"}</span>
          </span>
          <span className="flex min-w-0 items-center gap-1.5 text-[11px] text-text-muted">
            {!running && background > 0 && <Badge>Background</Badge>}
            <span className="min-w-0 truncate">{detail}</span>
          </span>
        </span>
        {running && live.run?.startedAt && (
          <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
            {formatElapsed(Math.floor((now - live.run.startedAt) / 1000))}
          </span>
        )}
      </button>
    </li>
  );
}

// ---------------------------------------------------------------- Team

function TeamSection({ team, onEdit }: { team: RosterPresetOption; onEdit: () => void }) {
  // One line per model: the orchestrator first, then workers grouped with a count.
  const workers = new Map<string, { provider: string; model: string; count: number }>();
  for (const w of team.workers) {
    const key = `${w.provider}:${w.model}`;
    const entry = workers.get(key) ?? { provider: w.provider, model: w.model, count: 0 };
    entry.count += 1;
    workers.set(key, entry);
  }
  const rows = [
    ...(team.orchestratorModel
      ? [{ provider: team.orchestratorProvider ?? "", model: team.orchestratorModel, count: 1, role: "lead" }]
      : []),
    ...Array.from(workers.values(), (w) => ({ ...w, role: w.count > 1 ? "workers" : "worker" })),
  ];

  return (
    <section className="flex flex-col gap-2.5">
      <SectionHeader
        title={team.name}
        action={
          <Button variant="ghost" size="sm" onClick={onEdit}>
            Edit
          </Button>
        }
      />
      <ul className="flex flex-col gap-2.5">
        {rows.map((row) => {
          const provider = toProvider(row.provider);
          return (
            <li key={`${row.role}:${row.provider}:${row.model}`} className="flex items-center gap-2.5">
              <MascotAvatar
                creature={creatureFor(row.provider, row.model)}
                provider={row.provider}
                status="idle"
                label={provider ? providerName(provider) : row.model}
              />
              <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-text">
                {row.model}
                {row.count > 1 && <span className="text-text-muted"> ×{row.count}</span>}
              </span>
              <span className="shrink-0 text-[11px] text-text-muted">{row.role}</span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
