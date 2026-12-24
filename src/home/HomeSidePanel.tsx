// Home's right column (mockups/01-home.png): the usage of each connected plan (T-143), the job
// running now, and the team the next new chat works with (T-144). Each is a box that folds (T-145, T-151).
import { useEffect, useState, type ReactNode } from "react";
import type { Job } from "../jobs/api";
import { bucketTasks, isJobActive, jobSpan } from "../jobs/display";
import { TaskStrip } from "../jobs/TaskStrip";
import { formatDuration } from "../lib/time";
import { useLoaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import { api as usageApi } from "../usage/client";
import { planLimits, resetShort, usedLevel, windowsOf, type PlanLimit } from "../usage/pace";
import { PROVIDER_META, type RosterPreset } from "../roster/api";
import { NO_TEAM, canDo, chatHelpers } from "../roster/team";
import { useTeamStatus } from "../roster/useTeamStatus";
import {
  Badge,
  Button,
  Icon,
  MascotAvatar,
  ProviderMark,
  PanelBlock,
  PanelBox,
  StatusDot,
  creatureFor,
  inputClass,
  providerName,
  toProvider,
} from "../ui";

/** The new chat's team as App holds it. */
export interface NewChatTeam {
  teams: RosterPreset[];
  defaultId: string | null;
  /** A team's id, or `NO_TEAM`. */
  picked: string;
  /** Settings: chats may use a team at all. */
  chatsOn: boolean;
  /** The model picked for the new chat. */
  lead: { provider: string; label: string } | null;
  onPick: (id: string) => void;
  onTurnOn: () => void;
  onEdit: () => void;
}

export function HomeSidePanel({
  jobs,
  team,
  onOpenJob,
}: {
  jobs: Job[];
  team: NewChatTeam;
  onOpenJob: (jobId: string) => void;
}) {
  const liveJob = jobs.find(isJobActive) ?? null;
  return (
    <>
      <PlansSection />
      <PanelBox title="Live job" storageKey={`${FOLD_KEY}job`} meta={liveJob ? "1 running" : "None running"}>
        <PanelBlock>
          {liveJob ? (
            <LiveJobCard job={liveJob} onOpen={() => onOpenJob(liveJob.id)} />
          ) : (
            <p className="text-[12px] text-text-muted">No job running. Ask the assistant to build something.</p>
          )}
        </PanelBlock>
      </PanelBox>
      {team.teams.length > 0 && <TeamSection team={team} />}
    </>
  );
}

const FOLD_KEY = "hub.home.folded.";

/** The bar and text colour for a share used (`usedLevel`). */
function usedTone(used: number): { ink: string; text: string } {
  const level = usedLevel(used);
  if (level === "danger") return { ink: "bg-danger", text: "text-danger" };
  if (level === "warning") return { ink: "bg-warning", text: "text-warning" };
  return { ink: "bg-text", text: "text-text-secondary" };
}

const QUOTA_RELOAD_MS = 5 * 60_000;

/** "Claude Code", or "Antigravity · Gemini" for a provider with several model groups. */
function planName(plan: PlanLimit): string {
  const provider = toProvider(plan.provider);
  const base = provider ? providerName(provider) : plan.provider;
  return plan.pool ? `${base} · ${plan.pool}` : base;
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
  const [lastGood, setLastGood] = useState<PlanLimit[] | null>(null);
  const fresh = quotas.status === "ready" ? planLimits(quotas.value) : null;
  useEffect(() => {
    if (fresh) setLastGood(fresh);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only a new reading matters
  }, [quotas]);
  const plans = fresh ?? lastGood ?? [];
  if ((fresh ?? lastGood) !== null && plans.length === 0) return null;
  // The title says how close the nearest limit is, folded or not.
  const most = Math.max(0, ...plans.flatMap((p) => windowsOf(p).map((w) => w.used)));
  return (
    <PanelBox
      title="Plans"
      storageKey={`${FOLD_KEY}plans`}
      meta={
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
      {plans.length === 0 && (
        <PanelBlock>
          <p className="text-[12px] text-text-muted">
            {quotas.status === "failed" ? "Couldn't check your plans." : "Checking your plans…"}
          </p>
        </PanelBlock>
      )}
      {plans.map((plan) => {
        // The window closest to its limit is the one used most.
        const windows = windowsOf(plan);
        const topUsed = Math.max(...windows.map((w) => w.used));
        const provider = toProvider(plan.provider);
        const resets = windows
          .map((w) => {
            const at = resetShort(w.resets, now);
            return at ? `${w.kind} resets ${at}` : null;
          })
          .filter(Boolean)
          .join(" · ");
        return (
          <PanelBlock key={plan.key}>
            <div className="flex min-w-0 items-center gap-2">
              {provider && (
                <span aria-hidden="true" className="flex">
                  <ProviderMark provider={provider} size="sm" />
                </span>
              )}
              <span className="min-w-0 flex-1 truncate text-[13px] text-text">{planName(plan)}</span>
              <span
                className={`flex shrink-0 items-center gap-1 font-mono text-[12px] tabular-nums ${usedTone(topUsed).text}`}
              >
                {topUsed >= 75 && <Icon name="alert" size={12} />}
                {topUsed}% used
              </span>
            </div>
            <ul className="grid grid-cols-[40px_minmax(0,1fr)_36px] items-center gap-x-2 gap-y-1">
              {windows.map((w) => (
                <li key={w.kind} className="contents">
                  <span className="font-mono text-[11px] text-text-muted">{w.kind}</span>
                  <span aria-hidden="true" className="h-1 overflow-hidden rounded-full bg-surface-raised">
                    <span
                      className={`block h-full rounded-full ${usedTone(w.used).ink}`}
                      style={{ width: `${w.used}%` }}
                    />
                  </span>
                  <span className="text-right font-mono text-[11px] text-text-muted tabular-nums">
                    {w.used}%<span className="sr-only"> used in the {w.kind} window</span>
                  </span>
                </li>
              ))}
            </ul>
            {resets && <span className="text-[11px] text-text-muted">{resets}</span>}
          </PanelBlock>
        );
      })}
    </PanelBox>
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
      className="-mx-2 flex cursor-pointer flex-col gap-2.5 rounded-md px-2 py-1.5 text-left transition-colors outline-none hover:bg-surface-raised focus-visible:shadow-focus"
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

/**
 * The team the next new chat works with (T-144): who leads (the model picked for the chat), the
 * members that can help now, and how many can't. The menu picks another team or none, for that chat
 * only. With teams off for chats it says so and offers to turn them on.
 */
function TeamSection({ team: t }: { team: NewChatTeam }) {
  const team = t.teams.find((x) => x.id === t.picked);
  const statuses = useTeamStatus(t.chatsOn ? team : undefined);
  const { ready, switchedOff, broken } = chatHelpers(team, statuses);
  const away = switchedOff + broken;
  const leadProvider = toProvider(t.lead?.provider ?? "");
  return (
    <PanelBox
      title="Team for this chat"
      storageKey={`${FOLD_KEY}team`}
      meta={!t.chatsOn ? "Off" : team ? undefined : "No team"}
      action={
        <Button variant="ghost" size="sm" aria-label="Edit teams in the Roster" onClick={t.onEdit}>
          Edit
        </Button>
      }
    >
      <PanelBlock>
        {!t.chatsOn ? (
          <>
            <p className="text-[12px] text-text-muted">
              Chats don't use your team right now. The model you chat with works without it; build jobs still use it.
            </p>
            <div>
              <Button size="sm" onClick={t.onTurnOn}>
                Use the team in chats
              </Button>
            </div>
          </>
        ) : (
          <>
            <select
              aria-label="Team for this chat"
              value={t.picked}
              onChange={(e) => t.onPick(e.target.value)}
              className={inputClass({ size: "sm" })}
            >
              {t.teams.map((x) => (
                <option key={x.id} value={x.id}>
                  {x.name}
                  {x.id === t.defaultId ? " (default)" : ""}
                </option>
              ))}
              <option value={NO_TEAM}>No team</option>
            </select>
            <ul className="flex flex-col gap-2.5">
              {t.lead && (
                <TeamLine
                  provider={t.lead.provider}
                  model={t.lead.label}
                  label={leadProvider ? providerName(leadProvider) : t.lead.label}
                  name={t.lead.label}
                  detail="The model you're talking to"
                  trail={<Badge>Lead</Badge>}
                />
              )}
              {ready.map((a) => (
                <TeamLine
                  key={a.id}
                  provider={a.provider}
                  model={a.model}
                  label={PROVIDER_META[a.provider].label}
                  name={a.count > 1 ? `${a.role} ×${a.count}` : a.role}
                  detail={`${canDo(a)} · ${a.model}`}
                  trail={
                    statuses?.has(a.id) ? (
                      <span className="flex items-center gap-1.5 text-[11px] text-text-muted">
                        <StatusDot status="done" label={undefined} />
                        Ready
                      </span>
                    ) : (
                      <span className="text-[11px] text-text-muted">Checking…</span>
                    )
                  }
                />
              ))}
            </ul>
            {!team && <p className="text-[12px] text-text-muted">This chat's model works without your team.</p>}
            {team && ready.length === 0 && (
              <p className="text-[12px] text-text-muted">Nobody on this team can work in chats yet.</p>
            )}
            {away > 0 && (
              <p className="text-[11px] text-text-muted">
                {away} can't work in chats:{" "}
                {[switchedOff && `${switchedOff} switched off`, broken && `${broken} with a problem`]
                  .filter(Boolean)
                  .join(", ")}
                . Edit shows why.
              </p>
            )}
          </>
        )}
      </PanelBlock>
    </PanelBox>
  );
}

function TeamLine({
  provider,
  model,
  label,
  name,
  detail,
  trail,
}: {
  provider: string;
  model: string;
  label: string;
  name: string;
  detail: string;
  trail: ReactNode;
}) {
  return (
    <li className="flex items-center gap-2.5">
      <MascotAvatar creature={creatureFor(provider, model)} provider={provider} status="idle" label={label} />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-[13px] text-text" title={name}>
          {name}
        </span>
        <span className="truncate text-[11px] text-text-muted" title={detail}>
          {detail}
        </span>
      </span>
      {trail}
    </li>
  );
}
