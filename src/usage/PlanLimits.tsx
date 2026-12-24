// Usage > Plan limits (T-157, mockup usage-redesign.html): one sentence on the plan closest to its
// limit, then one row per plan with its two windows, which opens to the pace of each. Rendered by
// UsageView, which owns the readings; the maths is in pace.ts.
import { useState } from "react";
import { OPEN_SETTINGS_EVENT } from "../components/ModelControl";
import { formatAge } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Button, Callout, ExpandRow, Icon, PaceBar, ProviderMark, SectionHeader, toProvider } from "../ui";
import type { ProviderQuota, QuotaStatus } from "./api";
import {
  closest,
  fillsAt,
  moment,
  planLimits,
  resetShort,
  span,
  timeGone,
  usedLevel,
  WINDOW_NAME,
  windowsOf,
  type PlanLimit,
  type PlanWindow,
} from "./pace";
import { usageProviderName } from "./providerLook";

const STATUS_WORDS: Record<QuotaStatus, string> = {
  available: "no limits reported",
  notInstalled: "not installed",
  notSignedIn: "not signed in",
  unavailable: "couldn't be read",
};
const LEVEL_TEXT = { ok: "text-text", warning: "text-warning", danger: "text-danger" } as const;
/** Name, 5-hour window and long window side by side; stacked on a narrow page. */
const COLUMNS =
  "@3xl:grid @3xl:grid-cols-[minmax(12rem,1fr)_minmax(0,1.35fr)_minmax(0,1.35fr)] @3xl:items-center @3xl:gap-x-5";

const isClaude = (provider: string) => toProvider(provider) === "claudeCode" || toProvider(provider) === "claude";

function limitName(l: PlanLimit): string {
  const base = usageProviderName(l.provider);
  return l.pool ? `${base} (${l.pool})` : base;
}

export function PlanLimits({
  quotas,
  loading,
  error,
  checkingClaude,
  onCheckClaude,
  hasTokens,
  onShowTokens,
}: {
  quotas: ProviderQuota[];
  loading: boolean;
  error: string | null;
  checkingClaude: boolean;
  onCheckClaude: () => void;
  /** True when the token breakdown has a row for this provider's plan. */
  hasTokens: (provider: string) => boolean;
  onShowTokens: (provider: string) => void;
}) {
  const now = useNow(30_000);
  const [open, setOpen] = useState<string | null>(null);
  const limits = planLimits(quotas);
  const shown = new Set(limits.map((l) => l.provider));
  const others = quotas.filter((q) => !shown.has(q.provider));
  const claudeMissing = others.find((q) => isClaude(q.provider) && q.status !== "notInstalled");
  const marked = limits.some((l) => windowsOf(l).some((w) => timeGone(w, now) !== null));
  const checkNow = (
    <Button variant="ghost" size="sm" icon="refresh" busy={checkingClaude} onClick={onCheckClaude}>
      Check now
    </Button>
  );

  return (
    <section>
      <SectionHeader title="Plan limits" meta={limits.length > 0 ? "Share used" : undefined} />
      {error && (
        <Callout tone="warning" className="mt-3">
          Couldn't check plan limits: {error}
        </Callout>
      )}
      {limits.length > 0 ? (
        <>
          <Verdict limits={limits} now={now} />
          <div className="flex items-center gap-4 px-2 pb-1.5 text-[11px] text-text-muted" aria-hidden="true">
            <div className={`hidden min-w-0 flex-1 ${COLUMNS}`}>
              <span>Plan</span>
              {["5-hour window", "Weekly window"].map((title) => (
                <span key={title} className="flex justify-between gap-2.5">
                  {title}
                  <span className="w-24">Resets</span>
                </span>
              ))}
            </div>
            <span className="hidden w-3.5 @3xl:block" />
          </div>
          {limits.map((l) => {
            const claude = isClaude(l.provider);
            const asOf = quotas.find((q) => q.provider === l.provider)?.asOfMs ?? null;
            return (
              <ExpandRow
                key={l.key}
                open={open === l.key}
                onToggle={() => setOpen((k) => (k === l.key ? null : l.key))}
                details={
                  <>
                    {windowsOf(l).map((w) => (
                      <p key={w.kind}>{paceText(w, now)}</p>
                    ))}
                    <div className="mt-1 flex flex-wrap items-center gap-2">
                      {hasTokens(l.provider) && (
                        <Button size="sm" onClick={() => onShowTokens(l.provider)}>
                          Show its tokens
                        </Button>
                      )}
                      {claude && checkNow}
                      {asOf !== null && (
                        <span className="text-[11px] text-text-muted">
                          {formatAge(asOf, now) === "now" ? "Read just now." : `Read ${formatAge(asOf, now)} ago.`}
                          {claude && " Checking spends a few plan tokens."}
                        </span>
                      )}
                    </div>
                  </>
                }
              >
                <span className={`flex flex-col gap-1.5 ${COLUMNS}`}>
                  <span className="flex min-w-0 items-center gap-2">
                    <PlanMark provider={l.provider} />
                    <span className="truncate text-text">{limitName(l)}</span>
                    {l.long?.kind === "month" && (
                      <span className="hidden shrink-0 text-[11px] text-text-muted @3xl:inline">monthly</span>
                    )}
                  </span>
                  <WindowCell window={l.five} name={limitName(l)} now={now} />
                  <WindowCell window={l.long} name={limitName(l)} now={now} />
                </span>
              </ExpandRow>
            );
          })}
        </>
      ) : (
        <div className="flex flex-wrap items-center gap-3 py-4 text-text-secondary">
          {loading ? (
            "Checking your plans…"
          ) : (
            <>
              No plan limits to show. Sign in to Claude Code, Antigravity or Codex to see them here.
              <Button
                size="sm"
                onClick={() => window.dispatchEvent(new CustomEvent(OPEN_SETTINGS_EVENT, { detail: "providers" }))}
              >
                Set up providers
              </Button>
            </>
          )}
        </div>
      )}
      {others.length > 0 && (
        <div className="flex min-h-9.5 flex-wrap items-center gap-x-2 border-t border-line px-2 py-1 text-[12px] text-text-muted">
          {others.map((q, i) => (
            <span key={q.provider} title={q.message ?? undefined}>
              {usageProviderName(q.provider)} {STATUS_WORDS[q.status]}
              {i < others.length - 1 && ","}
            </span>
          ))}
          {claudeMissing && checkNow}
        </div>
      )}
      {marked && (
        <p className="flex items-baseline gap-1.5 border-t border-line px-2 pt-2 text-[11px] text-text-muted">
          <span aria-hidden="true" className="h-2.5 w-0.5 shrink-0 self-center rounded-xs bg-text-muted" />
          marks how much of the window's time has passed. A bar past its mark is running hot.
        </p>
      )}
    </section>
  );
}

function PlanMark({ provider }: { provider: string }) {
  const p = toProvider(provider);
  return p ? (
    <span aria-hidden="true" className="flex">
      <ProviderMark provider={p} size="sm" />
    </span>
  ) : null;
}

/** One window of a plan: its bar, share used and reset; a dash when the plan doesn't have it. */
function WindowCell({ window: w, name, now }: { window: PlanWindow | null; name: string; now: number }) {
  if (!w) return <span className="hidden text-text-muted @3xl:block">—</span>;
  const resets = resetShort(w.resets, now);
  return (
    <span className="grid grid-cols-[2.5rem_minmax(2rem,1fr)_2.5rem_6rem] items-center gap-2.5 font-mono text-[12px] tabular-nums @3xl:grid-cols-[minmax(2rem,1fr)_2.5rem_6rem]">
      <span className="text-[11px] text-text-muted @3xl:hidden">{w.kind}</span>
      <PaceBar used={w.used} mark={timeGone(w, now)} label={`${name}, ${WINDOW_NAME[w.kind]} used`} />
      <span className={`text-right ${LEVEL_TEXT[usedLevel(w.used)]}`}>{w.used}%</span>
      <span className="truncate text-[11px] text-text-muted">
        {resets && <span className="sr-only">resets </span>}
        {resets ?? ""}
      </span>
    </span>
  );
}

/** How a window is going, in one sentence, for an opened row. */
function paceText(w: PlanWindow, now: number): string {
  const name = WINDOW_NAME[w.kind][0].toUpperCase() + WINDOW_NAME[w.kind].slice(1);
  const reset = w.resetMs !== null && w.resetMs > now ? moment(w.resetMs, now) : null;
  if (w.used >= 100) return `${name}: full.${reset ? ` It opens again at ${reset}.` : ""}`;
  const gone = timeGone(w, now);
  const start = `${name}: ${w.used}% used${gone === null ? "" : ` with ${gone}% of the time gone`}.`;
  const fills = fillsAt(w, now);
  if (fills === null) return reset ? `${start} It resets at ${reset}.` : start;
  if (fills === "lasts") return `${start} On pace to last until it resets at ${reset}.`;
  return `${start} At this pace it fills around ${moment(fills, now)}, before it resets at ${reset}.`;
}

/** The answer first: which plan is closest to its limit, and whether that is a problem. */
function Verdict({ limits, now }: { limits: PlanLimit[]; now: number }) {
  const top = closest(limits);
  if (!top) return null;
  const { limit, window: w } = top;
  const name = limitName(limit);
  const kind = WINDOW_NAME[w.kind];
  const resets = resetShort(w.resets, now);
  const ahead = w.resetMs !== null && w.resetMs > now ? w.resetMs : null;
  const level = usedLevel(w.used);
  let title: string;
  let detail: string;
  if (w.used >= 100) {
    const free = limits.filter((l) => l !== limit && windowsOf(l).every((x) => x.used < 90)).map(limitName);
    title = ahead ? `${name} is paused until ${moment(ahead, now)}` : `${name} has reached its limit`;
    detail = `Its ${kind} is full.${free.length > 0 ? ` Still have room: ${free.join(", ")}.` : ""}`;
  } else if (level !== "ok") {
    const fills = fillsAt(w, now);
    title = `${name} is close to its limit`;
    detail = `${w.used}% of its ${kind} is used.`;
    if (typeof fills === "number" && ahead !== null)
      detail += ` At this pace it fills around ${moment(fills, now)}, ${span(ahead - fills)} before it resets.`;
    else if (fills === "lasts" && ahead !== null)
      detail += ` At this pace it lasts until it resets at ${moment(ahead, now)}.`;
    else if (resets) detail += ` It resets ${resets}.`;
  } else {
    title = limits.length > 1 ? "All plans have room" : `${name} has room`;
    detail = `${limits.length > 1 ? `Closest is ${name}: ` : ""}${w.used}% of its ${kind} is used${resets ? `, resets ${resets}` : ""}.`;
  }
  return (
    <div className="mt-3.5 mb-3 flex items-start gap-3" aria-live="polite">
      <Icon
        name={level === "ok" ? "check" : "alert"}
        size={20}
        className={`mt-1 shrink-0 ${level === "ok" ? "text-success" : LEVEL_TEXT[level]}`}
      />
      <div className="min-w-0">
        <p className="text-[20px] leading-snug tracking-tight text-text">{title}</p>
        <p className="text-[12px] text-text-secondary">{detail}</p>
      </div>
    </div>
  );
}
