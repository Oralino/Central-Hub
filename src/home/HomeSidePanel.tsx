// Home's right column (T-122, mockups/activity-panel.html "Home"): the quota left in the most
// pressing window as the headline, the other windows as thin bars, the job running now with its
// agents' mascots, and the default team that a new job starts with.
import type { Job } from "../jobs/api";
import type { RosterPresetOption } from "../jobs/StartJobDialog";
import { providerMeta } from "../jobs/api";
import { agentStatusDot, bucketTasks, isJobActive, isOrchestratorAgent, jobSpan } from "../jobs/display";
import { formatResetTime } from "../lib/format";
import { formatDuration } from "../lib/time";
import { useLoaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import { api as usageApi } from "../usage/client";
import { longWindowName, type ProviderQuota } from "../usage/api";
import {
  Button,
  Icon,
  ListRow,
  MascotAvatar,
  Meter,
  SectionHeader,
  creatureFor,
  providerName,
  toProvider,
} from "../ui";

const MAX_WINDOWS = 6;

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
      <QuotaSection />
      {liveJob ? (
        <LiveJobSection job={liveJob} onOpen={() => onOpenJob(liveJob.id)} />
      ) : (
        <section className="flex flex-col gap-2.5">
          <SectionHeader title="Live job" />
          <p className="text-[12px] text-text-muted">No job running. Ask the assistant to build something.</p>
        </section>
      )}
      {team && <TeamSection team={team} onEdit={onEditTeam} />}
    </>
  );
}

/** The fill of a "left" bar: neutral, amber under 25% left, red under 10%. */
function leftTone(left: number): { ink: string; text: string } {
  if (left < 10) return { ink: "bg-danger", text: "text-danger" };
  if (left < 25) return { ink: "bg-warning", text: "text-warning" };
  return { ink: "bg-text", text: "text-text" };
}

/** A thin bar filled to the share left. */
function LeftBar({ left }: { left: number }) {
  const pct = Math.max(0, Math.min(100, left));
  // The share is written next to every bar, so the bar itself is decoration for screen readers.
  return (
    <div aria-hidden="true" className="h-1 overflow-hidden rounded-full bg-surface-raised">
      <div className={`h-full rounded-full ${leftTone(pct).ink}`} style={{ width: `${pct}%` }} />
    </div>
  );
}

/**
 * Quota left (T-122): Claude Code's five-hour window leads as a large number over a thin bar
 * with when it resets (its week, or the window with the least left, when that is all there is);
 * the other windows follow as one line and a thin bar each, Claude's first. Amber under 25%
 * left, red under 10%.
 */
function QuotaSection() {
  const [quotas] = useLoaded(() => usageApi.getProviderQuotas());
  const now = useNow(60_000);
  const windows = quotas.status === "ready" ? quotaWindows(quotas.value) : [];
  // Claude Code leads (its five hours, else its week); without it, the window with the least left.
  const lead =
    windows.find(isClaude) ?? windows.reduce<QuotaWindow | null>((m, w) => (!m || w.left < m.left ? w : m), null);
  const rest = windows.filter((w) => w !== lead).slice(0, MAX_WINDOWS - 1);
  return (
    <section aria-label="Quota left" className="flex flex-col gap-3">
      <SectionHeader title="Quota left" />
      {quotas.status === "loading" && <p className="text-[12px] text-text-muted">Checking quotas…</p>}
      {quotas.status === "failed" && <p className="text-[12px] text-text-muted">Couldn't check quotas.</p>}
      {quotas.status === "ready" && !lead && (
        <p className="text-[12px] text-text-muted">No plan or quota is signed in.</p>
      )}
      {lead && (
        <>
          <div className="flex items-end justify-between gap-3">
            <span
              className={`text-[40px] leading-none font-light tracking-tight tabular-nums ${leftTone(lead.left).text}`}
            >
              {Math.round(lead.left)}
              <span className="ml-0.5 text-[20px] text-text-tertiary">%</span>
            </span>
            <span className="min-w-0 truncate pb-1 text-right text-[12px] text-text-secondary">{lead.label} left</span>
          </div>
          <LeftBar left={lead.left} />
          {lead.resets && (
            <span className="-mt-1 truncate text-[11px] text-text-muted">{formatResetTime(lead.resets, now)}</span>
          )}
          {rest.length > 0 && (
            <ul className="flex flex-col gap-2.5 border-t border-line pt-3">
              {rest.map((w) => (
                <li key={w.key} className="flex flex-col gap-1" title={formatResetTime(w.resets, now) ?? undefined}>
                  <span className="flex items-baseline justify-between gap-2 text-[12px]">
                    <span className="min-w-0 truncate text-text-secondary">{w.label}</span>
                    <span className={`shrink-0 font-mono text-[11px] tabular-nums ${leftTone(w.left).text}`}>
                      {Math.round(w.left)}% left
                    </span>
                    {w.resets && <span className="sr-only">, {formatResetTime(w.resets, now)}</span>}
                  </span>
                  <LeftBar left={w.left} />
                </li>
              ))}
            </ul>
          )}
        </>
      )}
    </section>
  );
}

/** The job running now (T-122): its title, branch and tasks done, then one line per agent with its
 * mascot (the lead first), each opening the job; "Open in Jobs" ends it. */
function LiveJobSection({ job, onOpen }: { job: Job; onOpen: () => void }) {
  const now = useNow(1000);
  const { startMs } = jobSpan(job, now);
  const tasks = bucketTasks(job.tasks);
  const parts = [
    `${tasks.done.length} done`,
    `${tasks.running.length} running`,
    tasks.review.length > 0 ? `${tasks.review.length} in review` : null,
    tasks.queued.length > 0 ? `${tasks.queued.length} queued` : null,
  ].filter(Boolean);
  const agents = [...job.agents].sort((a, b) => Number(isOrchestratorAgent(b)) - Number(isOrchestratorAgent(a)));
  return (
    <section aria-label="Live job" className="flex flex-col gap-2.5">
      <SectionHeader title="Live job" meta={formatDuration(now - startMs)} />
      <div className="flex items-baseline justify-between gap-2">
        <span className="min-w-0 truncate text-[13px] font-medium text-text" title={job.title}>
          {job.title}
        </span>
        <span className="max-w-[45%] min-w-0 truncate font-mono text-[11px] text-text-muted" title={job.jobBranch}>
          {job.jobBranch}
        </span>
      </div>
      <Meter value={tasks.done.length} max={Math.max(1, job.tasks.length)} ariaLabel="Tasks done" />
      <span className="text-[12px] text-text-tertiary">{parts.join(" · ")}</span>
      <ul className="flex flex-col">
        {agents.map((agent) => {
          const dot = agentStatusDot(agent.status);
          const task = job.tasks.find((t) => t.id === agent.currentTaskId);
          return (
            <li key={agent.id}>
              <ListRow
                pointer
                title="Open the job"
                lead={
                  <MascotAvatar
                    creature={creatureFor(agent.provider, agent.model)}
                    provider={agent.provider}
                    status={dot.status}
                    label={`${providerMeta(agent.provider).label}, ${dot.label}`}
                  />
                }
                detail={`${agent.role} · ${task?.title ?? "waiting for a task"}`}
                onClick={onOpen}
              >
                <span className="sr-only">{dot.label}: </span>
                {agent.model}
              </ListRow>
            </li>
          );
        })}
      </ul>
      <div>
        <Button variant="ghost" size="sm" onClick={onOpen}>
          Open in Jobs
          <Icon name="chev-r" size={12} />
        </Button>
      </div>
    </section>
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

/** One quota window of a signed-in provider, with the share left clamped to 0..100. */
interface QuotaWindow {
  key: string;
  provider: string;
  kind: "5h" | "long";
  left: number;
  label: string;
  resets: string | null;
}

// The quota command names providers in snake case ("claude_code"); toProvider normalises it.
const isClaude = (w: QuotaWindow) => toProvider(w.provider) === "claudeCode";

/**
 * Every known window of every signed-in provider, Claude Code first (the owner reads its usage
 * first), then the others; within each, five hours before weekly or monthly. Values that are
 * not numbers are skipped.
 */
function quotaWindows(quotas: ProviderQuota[]): QuotaWindow[] {
  const windows = quotas
    .filter((q) => q.status === "available")
    .flatMap((q) => {
      const provider = toProvider(q.provider);
      const name = provider ? providerName(provider) : q.provider;
      return q.pools.flatMap((pool) => {
        // Several pools (Antigravity): name the pool, not the provider: "Gemini 5h".
        const prefix = q.pools.length > 1 ? pool.name.replace(/\s*pool$/i, "") : name;
        const long = longWindowName(pool) === "monthly" ? "month" : "week";
        const make = (kind: "5h" | "long", left: number | null, resets: string | null): QuotaWindow[] =>
          left === null || !Number.isFinite(left)
            ? []
            : [
                {
                  key: `${q.provider}:${pool.name}:${kind}`,
                  provider: q.provider,
                  kind,
                  left: Math.max(0, Math.min(100, left)),
                  label: `${prefix} ${kind === "5h" ? "5h" : long}`,
                  resets,
                },
              ];
        return [
          ...make("5h", pool.fiveHourRemainingPct, pool.fiveHourResets),
          ...make("long", pool.weeklyRemainingPct, pool.weeklyResets),
        ];
      });
    });
  const rank = (w: QuotaWindow) => (isClaude(w) ? 0 : 2) + (w.kind === "5h" ? 0 : 1);
  // A stable sort keeps the providers' own order inside each rank.
  return windows.sort((a, b) => rank(a) - rank(b));
}
