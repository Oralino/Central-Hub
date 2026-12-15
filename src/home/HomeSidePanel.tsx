// Home's right column (mockups/01-home.png): subscription quota left, the job running now,
// and the default team that a new job starts with.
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
  MascotAvatar,
  QuotaRing,
  SectionHeader,
  StatusDot,
  creatureFor,
  providerName,
  toProvider,
} from "../ui";

const MAX_RINGS = 3;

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
      <section className="flex flex-col gap-2.5">
        <SectionHeader title="Live job" />
        {liveJob ? (
          <LiveJobCard job={liveJob} onOpen={() => onOpenJob(liveJob.id)} />
        ) : (
          <p className="text-[12px] text-text-muted">No job running. Ask the assistant to build something.</p>
        )}
      </section>
      {team && <TeamSection team={team} onEdit={onEditTeam} />}
    </>
  );
}

function QuotaSection() {
  const [quotas] = useLoaded(() => usageApi.getProviderQuotas());
  const rings = quotas.status === "ready" ? quotaRings(quotas.value).slice(0, MAX_RINGS) : [];
  return (
    <section className="flex flex-col gap-3">
      <SectionHeader title="Quota left" />
      {quotas.status === "loading" && <p className="text-[12px] text-text-muted">Checking quotas…</p>}
      {quotas.status === "failed" && <p className="text-[12px] text-text-muted">Couldn't check quotas.</p>}
      {quotas.status === "ready" && rings.length === 0 && (
        <p className="text-[12px] text-text-muted">No plan or quota is signed in.</p>
      )}
      {rings.length > 0 && (
        <div className="grid grid-cols-3 gap-2">
          {rings.map((ring) => (
            <QuotaRing key={ring.key} percentLeft={ring.left} label={ring.label} detail={ring.detail} size={60} />
          ))}
        </div>
      )}
    </section>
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

/** One ring per known window (five hours first, then weekly) of every signed-in provider. */
function quotaRings(quotas: ProviderQuota[]): { key: string; left: number; label: string; detail?: string }[] {
  return quotas
    .filter((q) => q.status === "available")
    .flatMap((q) => {
      const provider = toProvider(q.provider);
      const name = provider ? providerName(provider) : q.provider;
      return q.pools.flatMap((pool) => {
        // Several pools (Antigravity): name the pool, not the provider: "Gemini 5h".
        const prefix = q.pools.length > 1 ? pool.name.replace(/\s*pool$/i, "") : name;
        return [
          pool.fiveHourRemainingPct !== null && {
            key: `${q.provider}:${pool.name}:5h`,
            left: pool.fiveHourRemainingPct,
            label: `${prefix} 5h`,
            detail: pool.fiveHourResets ?? undefined,
          },
          pool.weeklyRemainingPct !== null && {
            key: `${q.provider}:${pool.name}:week`,
            left: pool.weeklyRemainingPct,
            label: `${prefix} ${longWindowName(pool) === "monthly" ? "month" : "week"}`,
            detail: pool.weeklyResets ?? undefined,
          },
        ].filter((ring): ring is { key: string; left: number; label: string; detail: string | undefined } => !!ring);
      });
    })
    .sort((a, b) => Number(b.label.endsWith("5h")) - Number(a.label.endsWith("5h")));
}
