// Home's right column (mockups/01-home.png), rendered by App: the usage of each connected plan
// (T-143) and the team the next new chat works with (T-144). Each is a box that folds (T-145, T-151),
// with one line per plan and one for the team's helpers, each opening in place.
import { useEffect, useId, useState, type ReactNode } from "react";
import { useLoaded } from "../lib/useLoaded";
import { useNow } from "../lib/useNow";
import { api as usageApi } from "../usage/client";
import { planLimits, resetShort, usedLevel, windowsOf, type PlanLimit } from "../usage/pace";
import { PROVIDER_META, type RosterPreset } from "../roster/api";
import { parseRouterModel } from "../providers/display";
import { NO_TEAM, canDo, chatHelpers } from "../roster/team";
import { useTeamStatus } from "../roster/useTeamStatus";
import {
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

/** Plans, then the new chat's team. Used by App beside Home. */
export function HomeSidePanel({ team }: { team: NewChatTeam }) {
  return (
    <>
      <PlansSection />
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

/** A full-width row that opens what is below it. */
const ROW =
  "-mx-2 flex min-h-8.5 cursor-pointer items-center gap-1.5 rounded-md px-2 text-left outline-none hover:bg-surface-sunk focus-visible:shadow-focus";

/** The chevron at a row's end, turned down while the row is open (as PanelBox does). */
function RowChevron({ open }: { open: boolean }) {
  return (
    <Icon
      name="chev-r"
      size={12}
      className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
    />
  );
}

/** A plan window's bar, filled as far as it is used. Decorative: the number beside it says the same. */
function UsedBar({ used, className }: { used: number; className: string }) {
  return (
    <span aria-hidden="true" className={`overflow-hidden rounded-full bg-surface-raised ${className}`}>
      <span className={`block h-full rounded-full ${usedTone(used).ink}`} style={{ width: `${used}%` }} />
    </span>
  );
}

/** "Claude Code", or "Antigravity (Gemini)" for a provider with several model groups. */
function planName(plan: PlanLimit): string {
  const provider = toProvider(plan.provider);
  const base = provider ? providerName(provider) : plan.provider;
  return plan.pool ? `${base} (${plan.pool})` : base;
}

/**
 * Plans (T-143), for HomeSidePanel: one row per connected plan with the share used in the window
 * closest to its limit, opening to one line per window and when it resets. Shown as used, like the
 * composer's usage chip, so both read the same way. Hidden when no plan is signed in.
 */
function PlansSection() {
  const [quotas, reload] = useLoaded(() => usageApi.getProviderQuotas());
  const now = useNow(60_000);
  const [openKey, setOpenKey] = useState<string | null>(null);
  const detailsId = useId();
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
  const tops = plans.map((p) => Math.max(...windowsOf(p).map((w) => w.used)));
  const most = Math.max(0, ...tops);
  const usedUp = most >= 100;
  const near = tops.filter((used) => used >= (usedUp ? 100 : 75)).length;
  return (
    <PanelBox
      title="Plans"
      storageKey={`${FOLD_KEY}plans`}
      meta={
        plans.length === 0 ? (
          quotas.status === "failed" && "Couldn't check"
        ) : most < 75 ? (
          "All have room"
        ) : (
          <span className={`flex items-center gap-1 ${usedTone(most).text}`}>
            <Icon name="alert" size={12} />
            {near === 1 ? "One is" : `${near} are`} {usedUp ? "used up" : "nearly used up"}
          </span>
        )
      }
    >
      <PanelBlock>
        {plans.length === 0 && (
          <p className="text-[12px] text-text-muted">
            {quotas.status === "failed" ? "Couldn't check your plans." : "Checking your plans…"}
          </p>
        )}
        {plans.length > 0 && (
          <ul className="flex flex-col gap-1">
            {plans.map((plan, i) => {
              // The window closest to its limit is the one used most.
              const windows = windowsOf(plan);
              const topUsed = Math.max(...windows.map((w) => w.used));
              const provider = toProvider(plan.provider);
              const open = openKey === plan.key;
              // By position: a plan's key has spaces, which aria-controls would read as several ids.
              const id = `${detailsId}-${i}`;
              return (
                <li key={plan.key} className="flex flex-col">
                  <button
                    type="button"
                    aria-expanded={open}
                    aria-controls={open ? id : undefined}
                    onClick={() => setOpenKey(open ? null : plan.key)}
                    className={ROW}
                  >
                    {provider && (
                      <span aria-hidden="true" className="flex">
                        <ProviderMark provider={provider} size="sm" />
                      </span>
                    )}
                    <span className="min-w-0 flex-1 truncate text-[13px] text-text">{planName(plan)}</span>
                    <UsedBar used={topUsed} className="h-0.75 w-11 shrink-0" />
                    <span
                      className={`flex min-w-7.5 shrink-0 items-center justify-end gap-1 font-mono text-[12px] tabular-nums ${usedTone(topUsed).text}`}
                    >
                      {topUsed >= 75 && <Icon name="alert" size={12} />}
                      {topUsed}%<span className="sr-only"> used</span>
                    </span>
                    <RowChevron open={open} />
                  </button>
                  {open && (
                    <ul id={id} className="flex flex-col gap-1 pt-1 pb-1.5">
                      {windows.map((w) => {
                        const at = resetShort(w.resets, now);
                        return (
                          <li key={w.kind} className="flex items-center gap-2">
                            <span className="w-9 shrink-0 font-mono text-[11px] text-text-muted">{w.kind}</span>
                            <UsedBar used={w.used} className="h-1 min-w-0 flex-1" />
                            <span className="shrink-0 text-[11px] text-text-muted tabular-nums">
                              {w.used}% used{at ? `, resets ${at}` : ""}
                            </span>
                          </li>
                        );
                      })}
                    </ul>
                  )}
                </li>
              );
            })}
          </ul>
        )}
      </PanelBlock>
    </PanelBox>
  );
}

/**
 * The team the next new chat works with (T-144), for HomeSidePanel: who leads (the model picked for
 * the chat), one row for the members that can help now (opening to who they are), and how many can't.
 * The menu picks another team or none, for that chat only. With teams off for chats it offers to turn
 * them on.
 */
function TeamSection({ team: t }: { team: NewChatTeam }) {
  const team = t.teams.find((x) => x.id === t.picked);
  const statuses = useTeamStatus(t.chatsOn ? team : undefined);
  const { ready, switchedOff, broken } = chatHelpers(team, statuses);
  const away = switchedOff + broken;
  const leadProvider = toProvider(t.lead?.provider ?? "");
  const [open, setOpen] = useState(false);
  const helpersId = useId();
  const checking = ready.every((a) => !statuses?.has(a.id));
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
            {t.lead && (
              <ul>
                <TeamLine
                  provider={t.lead.provider}
                  model={t.lead.label}
                  label={leadProvider ? providerName(leadProvider) : t.lead.label}
                  name={t.lead.label}
                  trail={<span className="text-[11px] text-text-muted">Leads</span>}
                />
              </ul>
            )}
            {ready.length > 0 && (
              <div className="flex flex-col gap-2">
                <button
                  type="button"
                  aria-expanded={open}
                  aria-controls={open ? helpersId : undefined}
                  onClick={() => setOpen(!open)}
                  className={ROW}
                >
                  <span aria-hidden="true" className="flex shrink-0 -space-x-3">
                    {ready.slice(0, 4).map((a) => (
                      <MascotAvatar
                        key={a.id}
                        creature={creatureFor(a.provider, a.model)}
                        provider={a.provider}
                        model={a.model}
                        status="idle"
                        label={PROVIDER_META[a.provider].label}
                      />
                    ))}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-[13px] text-text">
                    {checking ? `Checking ${ready.length}` : `${ready.length} can help`}
                  </span>
                  <RowChevron open={open} />
                </button>
                {open && (
                  <ul id={helpersId} className="flex flex-col gap-2.5">
                    {ready.map((a) => (
                      <TeamLine
                        key={a.id}
                        provider={a.provider}
                        model={a.model}
                        label={PROVIDER_META[a.provider].label}
                        name={a.count > 1 ? `${a.role} ×${a.count}` : a.role}
                        detail={`${canDo(a)}, ${a.provider === "router" ? parseRouterModel(a.model).modelName : a.model}`}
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
                )}
              </div>
            )}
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

/** One member in TeamSection: mascot, name, an optional second line and what is at the end. */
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
  detail?: string;
  trail: ReactNode;
}) {
  return (
    <li className="flex items-center gap-2.5">
      <MascotAvatar
        creature={creatureFor(provider, model)}
        provider={provider}
        model={model}
        status="idle"
        label={label}
      />
      <span className="flex min-w-0 flex-1 flex-col">
        <span className="truncate text-[13px] text-text" title={name}>
          {name}
        </span>
        {detail && (
          <span className="truncate text-[11px] text-text-muted" title={detail}>
            {detail}
          </span>
        )}
      </span>
      {trail}
    </li>
  );
}
