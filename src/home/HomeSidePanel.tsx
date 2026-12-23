// Home's right column (mockups/01-home.png): the usage of each connected plan (T-143), the job
// running now, and the default team that a new job starts with. Each section folds (T-145).
import { useEffect, useId, useState, type ReactNode } from "react";
import type { Job } from "../jobs/api";
import type { RosterPresetOption } from "../jobs/StartJobDialog";
import { bucketTasks, isJobActive, jobSpan } from "../jobs/display";
import { TaskStrip } from "../jobs/TaskStrip";
import { formatDuration } from "../lib/time";
import { useLoaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import { api as usageApi } from "../usage/client";
import { longWindowName, type ProviderQuota } from "../usage/api";
import {
  Button,
  Icon,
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
}: {
  jobs: Job[];
  team?: RosterPresetOption;
  onOpenJob: (jobId: string) => void;
  onEditTeam: () => void;
}) {
  const liveJob = jobs.find(isJobActive) ?? null;
  return (
    <>
      <PlansSection />
      <FoldSection id="job" title="Live job" foldedMeta={liveJob ? "1 running" : "None running"}>
        {liveJob ? (
          <LiveJobCard job={liveJob} onOpen={() => onOpenJob(liveJob.id)} />
        ) : (
          <p className="text-[12px] text-text-muted">No job running. Ask the assistant to build something.</p>
        )}
      </FoldSection>
      {team && <TeamSection team={team} onEdit={onEditTeam} />}
    </>
  );
}

const FOLD_KEY = "hub.home.folded.";

/**
 * One section of Home's panel, folded and opened by its title (T-145); the choice is kept on this
 * PC. Folded, `foldedMeta` says in a few words what is inside. Used by every section below.
 */
function FoldSection({
  id,
  title,
  meta,
  foldedMeta,
  action,
  children,
}: {
  id: string;
  title: string;
  meta?: ReactNode;
  foldedMeta?: ReactNode;
  action?: ReactNode;
  children: ReactNode;
}) {
  const bodyId = useId();
  const [folded, setFolded] = useState(() => {
    try {
      return localStorage.getItem(FOLD_KEY + id) === "1";
    } catch {
      return false;
    }
  });
  const toggle = () => {
    setFolded(!folded);
    try {
      localStorage.setItem(FOLD_KEY + id, folded ? "0" : "1");
    } catch {
      // Storage off: the fold still works for this session.
    }
  };
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <SectionHeader
        title={title}
        meta={folded ? foldedMeta : meta}
        action={action}
        collapsed={folded}
        onToggle={toggle}
        controls={bodyId}
      />
      {!folded && (
        <div id={bodyId} className="flex flex-col gap-3">
          {children}
        </div>
      )}
    </section>
  );
}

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

/** A reset time in as few words as it needs: "in 3h 25m" within a day, "Mon 2:00 AM" within a
 * week, else "Jan 13"; null for text that isn't a time. */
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
  // A weekday alone would read as this week's (Codex free resets monthly).
  if (mins >= 7 * 24 * 60) return at.toLocaleDateString([], { month: "short", day: "numeric" });
  return `${at.toLocaleDateString([], { weekday: "short" })} ${at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}`;
}

const QUOTA_RELOAD_MS = 5 * 60_000;

/** A whole percentage from 0 to 100, so the colour always agrees with the number shown. */
const clampPct = (v: number | null): number | null =>
  v === null || !Number.isFinite(v) ? null : Math.round(Math.max(0, Math.min(100, v)));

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
 * Plans (T-143): one block per connected plan, its logo and name with the share used in the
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
  // Claude Code's first reading can land after Home opens.
  useEffect(() => usageApi.onClaudeQuotaUpdated(reload), [reload]);
  // A failed reload keeps the last good reading instead of blanking the plans.
  const [lastGood, setLastGood] = useState<Plan[] | null>(null);
  const fresh = quotas.status === "ready" ? plansOf(quotas.value) : null;
  useEffect(() => {
    if (fresh) setLastGood(fresh);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a new reading matters
  }, [quotas]);
  const plans = fresh ?? lastGood ?? [];
  if ((fresh ?? lastGood) !== null && plans.length === 0) return null;
  // Folded, the section still says how close the nearest limit is.
  const most = Math.max(0, ...plans.flatMap((p) => p.windows.map((w) => 100 - w.left)));
  return (
    <FoldSection
      id="plans"
      title="Plans"
      meta={plans.length > 1 ? `${plans.length} connected` : undefined}
      foldedMeta={
        plans.length === 0 ? (
          quotas.status === "failed" && "Couldn't check"
        ) : (
          <span className={`flex items-center gap-1 ${most >= 75 ? usedTone(most).text : ""}`}>
            {most >= 75 && <Icon name="alert" size={12} />}
            Highest {most}% used
          </span>
        )
      }
    >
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
              {provider && (
                <span aria-hidden="true" className="flex">
                  <ProviderMark provider={provider} size="sm" />
                </span>
              )}
              <span className="min-w-0 flex-1 truncate text-[13px] text-text">{plan.name}</span>
              <span
                className={`flex shrink-0 items-center gap-1 font-mono text-[12px] tabular-nums ${usedTone(lowUsed).text}`}
              >
                {lowUsed >= 75 && <Icon name="alert" size={12} />}
                {lowUsed}% used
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
                    {100 - w.left}%<span className="sr-only"> used in the {w.label} window</span>
                  </span>
                </li>
              ))}
            </ul>
            {resets && <span className="text-[11px] text-text-muted">{resets}</span>}
          </div>
        );
      })}
    </FoldSection>
  );
}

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
      <span className="flex items-center gap-2">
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

  const agents = rows.reduce((n, r) => n + r.count, 0);
  return (
    <FoldSection
      id="team"
      title={team.name}
      foldedMeta={agents === 1 ? "1 agent" : `${agents} agents`}
      action={
        <Button variant="ghost" size="sm" onClick={onEdit}>
          Edit
        </Button>
      }
    >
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
    </FoldSection>
  );
}
