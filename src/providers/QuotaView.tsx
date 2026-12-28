// Quota tab of the API providers page (T-193): shows requests, tokens and learned or owner-set
// daily limits per provider, key and model, with a Today / 30 days range switch owned by
// ApiProvidersView. Polls every 15 s while visible and keeps open rows intact while reloading.
import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { Button, Callout, EmptyState, ExpandRow, Meter, ProviderMark } from "../ui";
import { errorText, type ApiQuotaSnapshot, type QuotaEntryView, type QuotaLimit } from "./api";
import { api } from "./client";
import {
  formatQuotaCount,
  formatQuotaTokens,
  formatResetTime,
  quotaMetricDisplay,
  quotaSinceMs,
  quotaSummary,
  type QuotaMetricKind,
  type QuotaRange,
  type QuotaTotalBar,
} from "./display";
import { QuotaLimitDialog } from "./QuotaLimitDialog";

const POLL_MS = 15_000;

/** Renders one requests or tokens metric with its optional clamped Meter bar (amber 75%, red 100%). */
function QuotaMetricCell({
  kind,
  count,
  limit,
  showLimits,
  perModel = false,
}: {
  kind: QuotaMetricKind;
  count: number;
  limit: QuotaLimit | null;
  showLimits: boolean;
  perModel?: boolean;
}) {
  const m = quotaMetricDisplay(kind, count, limit, { showLimits, perModel });
  return (
    <div className="flex min-w-0 flex-col gap-1.5">
      <div className="truncate text-xs tabular-nums">
        {m.lead && <span className="font-medium text-text">{m.lead} </span>}
        <span className="text-text-muted">{m.rest}</span>
        {m.exhaustedText && <span className="font-medium text-danger">{m.exhaustedText}</span>}
      </div>
      {m.bar && <Meter value={m.bar.value} max={m.bar.max} warnAt={75} dangerAt={100} ariaLabel={m.bar.ariaLabel} />}
    </div>
  );
}

/** One combined total bar (Tokens or Requests) above the provider table on the Today range. */
function TotalLimitBar({
  label,
  total,
  format,
}: {
  label: string;
  total: QuotaTotalBar;
  format: (n: number) => string;
}) {
  const usedText = format(total.used);
  const limitText = format(total.limit);
  const providersText = `${total.providers} ${total.providers === 1 ? "provider" : "providers"}`;
  const exhaustedText = total.exhausted ? ", used up" : "";
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <span className="text-xs text-text-muted">{label}</span>
      <div className="truncate text-xs tabular-nums">
        <span className="font-medium text-text">{usedText} </span>
        <span className="text-text-muted">
          of {limitText} at {providersText}
        </span>
        {exhaustedText && <span className="font-medium text-danger">{exhaustedText}</span>}
      </div>
      <Meter
        value={Math.min(total.limit, Math.max(0, total.used))}
        max={total.limit}
        warnAt={75}
        dangerAt={100}
        ariaLabel={`${label}: ${usedText} of ${limitText} at ${providersText}${exhaustedText}`}
      />
    </div>
  );
}

/** Expandable details body for one provider row: keys, key-level limits, models and "Set a limit". */
function ProviderQuotaDetails({
  entry,
  showLimits,
  now,
  onOpenLimit,
}: {
  entry: QuotaEntryView;
  showLimits: boolean;
  now: number;
  onOpenLimit: () => void;
}) {
  const hasAnyContent = entry.keys.some(
    (k) => k.models.length > 0 || (showLimits && (k.requestLimit !== null || k.tokenLimit !== null)),
  );

  return (
    <div className="flex flex-col gap-1">
      {!hasAnyContent ? (
        <p className="py-1.5 text-xs text-text-muted">
          {showLimits ? "No requests recorded today." : "No requests recorded in the last 30 days."}
        </p>
      ) : (
        entry.keys.map((key, keyIdx) => {
          const hasKeyLimits = showLimits && (key.requestLimit !== null || key.tokenLimit !== null);
          const showKeyHeading = key.masked !== null;
          if (!showKeyHeading && !hasKeyLimits && key.models.length === 0) return null;
          return (
            <div key={key.id} className={keyIdx > 0 ? "pt-2" : ""}>
              {showKeyHeading && (
                <div className="flex items-baseline gap-2 py-1.5 text-xs">
                  <span className="font-medium text-text">{key.label || "Default"}</span>
                  <span className="font-mono text-text-muted">{key.masked}</span>
                </div>
              )}

              {hasKeyLimits && (
                <div className="flex flex-col gap-2 border-t border-line py-2.5 @xl:flex-row @xl:items-center @xl:gap-3">
                  <div className="min-w-0 text-xs text-text-secondary @xl:w-33 @xl:shrink-0 @3xl:w-37">All models</div>
                  <div className="min-w-0 @xl:flex-1">
                    {key.requestLimit && (
                      <QuotaMetricCell
                        kind="requests"
                        count={key.requestLimit.used}
                        limit={key.requestLimit}
                        showLimits
                      />
                    )}
                  </div>
                  <div className="min-w-0 @xl:flex-1">
                    {key.tokenLimit && (
                      <QuotaMetricCell kind="tokens" count={key.tokenLimit.used} limit={key.tokenLimit} showLimits />
                    )}
                  </div>
                  <div className="hidden @xl:block @xl:w-16 @xl:shrink-0" aria-hidden="true" />
                  <span className="hidden w-7.5 shrink-0 @xl:block" aria-hidden="true" />
                </div>
              )}

              {key.models.length === 0 && !hasKeyLimits ? (
                <p className="border-t border-line py-2 text-xs text-text-muted">
                  {showLimits ? "No requests on this key today." : "No requests on this key in the last 30 days."}
                </p>
              ) : (
                key.models.map((m) => {
                  const resetText = showLimits ? formatResetTime(m.resetsAt, now) : "";
                  const blockedText =
                    showLimits && m.blockedUntil !== null && m.blockedUntil > now
                      ? formatResetTime(m.blockedUntil, now)
                      : "";
                  return (
                    <div
                      key={m.model}
                      className="flex flex-col gap-2 border-t border-line py-2.5 @xl:flex-row @xl:items-center @xl:gap-3"
                    >
                      <div className="min-w-0 @xl:w-33 @xl:shrink-0 @3xl:w-37">
                        <div className="truncate font-mono text-xs text-text" title={m.model}>
                          {m.model}
                        </div>
                        {blockedText && (
                          <div className="mt-0.5 text-xs text-warning">Central API skips it until {blockedText}</div>
                        )}
                      </div>
                      <div className="min-w-0 @xl:flex-1">
                        <QuotaMetricCell
                          kind="requests"
                          count={m.requests}
                          limit={m.requestLimit}
                          showLimits={showLimits}
                        />
                      </div>
                      <div className="min-w-0 @xl:flex-1">
                        <QuotaMetricCell kind="tokens" count={m.tokens} limit={m.tokenLimit} showLimits={showLimits} />
                      </div>
                      {showLimits && (
                        <div className="font-mono text-xs text-text-muted tabular-nums @xl:w-16 @xl:shrink-0 @xl:text-right">
                          {resetText && <span className="font-sans @xl:hidden">Resets </span>}
                          {resetText}
                        </div>
                      )}
                      <span className="hidden w-7.5 shrink-0 @xl:block" aria-hidden="true" />
                    </div>
                  );
                })
              )}
            </div>
          );
        })
      )}

      {showLimits && (
        <div className="flex flex-wrap items-center justify-between gap-3 pt-2">
          <p className="text-xs text-text-muted">
            Limits are learned from the provider&apos;s answers. Central API moves on when one is reached.
          </p>
          <Button size="sm" onClick={onOpenLimit}>
            Set a limit
          </Button>
        </div>
      )}
    </div>
  );
}

/** Quota tab content: headline summary, total limit bars, expandable provider rows and footnote. */
export function QuotaView({ range, onShowProviders }: { range: QuotaRange; onShowProviders: () => void }) {
  const [snapshot, setSnapshot] = useState<ApiQuotaSnapshot | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [openIds, setOpenIds] = useState<ReadonlySet<string>>(() => new Set());
  const [now, setNow] = useState(() => Date.now());
  const [limitEntryId, setLimitEntryId] = useState<string | null>(null);

  const listRef = useRef<HTMLDivElement>(null);
  const reqSeqRef = useRef(0);

  const load = useCallback(async () => {
    const seq = ++reqSeqRef.current;
    const currentNow = Date.now();
    try {
      const data = await api.apiQuota(quotaSinceMs(range, currentNow));
      if (seq !== reqSeqRef.current) return;
      setSnapshot(data);
      setNow(currentNow);
      setError(null);
    } catch (e) {
      if (seq !== reqSeqRef.current) return;
      setError(errorText(e));
    }
  }, [range]);

  // Load on open and whenever the selected time range changes, keeping shown data while reloading.
  useEffect(() => {
    void load();
  }, [load]);

  // Poll every 15 s while the tab is visible, and refresh when returning to the window.
  useEffect(() => {
    const id = window.setInterval(() => {
      if (document.visibilityState === "visible") void load();
    }, POLL_MS);
    const onVis = () => {
      if (document.visibilityState === "visible") void load();
    };
    document.addEventListener("visibilitychange", onVis);
    return () => {
      window.clearInterval(id);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, [load]);

  // Refresh whenever provider config, keys or learned limits change in the backend.
  useEffect(() => {
    let disposed = false;
    let off: (() => void) | null = null;
    api
      .onApiProvidersChanged(() => void load())
      .then((fn) => {
        if (disposed) fn();
        else off = fn;
      })
      .catch(() => {});
    return () => {
      disposed = true;
      off?.();
    };
  }, [load]);

  const entries = useMemo(() => snapshot?.entries ?? [], [snapshot]);
  const summary = useMemo(() => quotaSummary(entries, range), [entries, range]);
  const showLimits = range === "today";
  const limitEntry = useMemo(
    () => (limitEntryId ? (entries.find((e) => e.id === limitEntryId) ?? null) : null),
    [entries, limitEntryId],
  );

  function toggleRow(id: string) {
    setOpenIds((cur) => {
      const next = new Set(cur);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  function onRowListKeyDown(ev: KeyboardEvent<HTMLDivElement>) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    const target = ev.target as HTMLElement;
    if (!target.matches("[data-row-id]")) return;
    const rows = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-row-id]") ?? [])];
    const i = rows.indexOf(target);
    if (i < 0) return;
    ev.preventDefault();
    rows[i + (ev.key === "ArrowDown" ? 1 : -1)]?.focus();
  }

  return (
    <div className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
      <div className="mx-auto flex max-w-5xl flex-col gap-5">
        {error && (
          <Callout tone="danger">
            <p role="alert">{error}</p>
            <Button size="sm" className="mt-2" onClick={() => void load()}>
              Try again
            </Button>
          </Callout>
        )}

        {snapshot === null ? (
          !error && <p className="text-text-muted">Loading quota</p>
        ) : entries.length === 0 ? (
          <EmptyState
            icon="plug"
            title="No API providers connected yet"
            action={
              <Button size="sm" onClick={onShowProviders}>
                View providers
              </Button>
            }
          >
            Connect an API provider first to track requests, tokens and daily limits here.
          </EmptyState>
        ) : (
          <>
            <div className="flex flex-col gap-1">
              <h2 className="text-xl leading-snug font-normal tracking-tight text-text">{summary.title}</h2>
              <p className="text-xs text-text-secondary">{summary.detail}</p>
            </div>

            {showLimits && (summary.totals.tokens || summary.totals.requests) && (
              <div className="grid grid-cols-1 gap-x-7 gap-y-3 px-2 @xl:grid-cols-2">
                {summary.totals.tokens && (
                  <TotalLimitBar label="Tokens" total={summary.totals.tokens} format={formatQuotaTokens} />
                )}
                {summary.totals.requests && (
                  <TotalLimitBar label="Requests" total={summary.totals.requests} format={formatQuotaCount} />
                )}
              </div>
            )}

            <section>
              <div
                className="hidden items-center gap-3 px-2 pb-1.5 text-xs text-text-muted @xl:flex"
                aria-hidden="true"
              >
                <span className="w-40 shrink-0 @3xl:w-44">Provider</span>
                <span className="min-w-0 flex-1">{showLimits ? "Requests today" : "Requests in 30 days"}</span>
                <span className="min-w-0 flex-1">{showLimits ? "Tokens today" : "Tokens in 30 days"}</span>
                {showLimits && <span className="w-16 shrink-0 text-right">Resets</span>}
                <span className="w-7.5 shrink-0" />
              </div>

              <div ref={listRef} onKeyDown={onRowListKeyDown}>
                {entries.map((entry) => {
                  const resetText = showLimits ? formatResetTime(entry.resetsAt, now) : "";
                  return (
                    <ExpandRow
                      key={entry.id}
                      itemId={entry.id}
                      open={openIds.has(entry.id)}
                      onToggle={() => toggleRow(entry.id)}
                      details={
                        <ProviderQuotaDetails
                          entry={entry}
                          showLimits={showLimits}
                          now={now}
                          onOpenLimit={() => setLimitEntryId(entry.id)}
                        />
                      }
                    >
                      <div className="flex flex-col gap-2 py-0.5 @xl:flex-row @xl:items-center @xl:gap-3">
                        <div className="flex min-w-0 items-center @xl:w-40 @xl:shrink-0 @3xl:w-44">
                          <ProviderMark provider={entry.id} name={entry.name} showName />
                        </div>
                        <div className="min-w-0 @xl:flex-1">
                          <QuotaMetricCell
                            kind="requests"
                            count={entry.requests}
                            limit={entry.requestLimit}
                            showLimits={showLimits}
                            perModel={entry.perModel}
                          />
                        </div>
                        <div className="min-w-0 @xl:flex-1">
                          <QuotaMetricCell
                            kind="tokens"
                            count={entry.tokens}
                            limit={entry.tokenLimit}
                            showLimits={showLimits}
                            perModel={entry.perModel}
                          />
                        </div>
                        {showLimits && (
                          <div className="font-mono text-xs text-text-muted tabular-nums @xl:w-16 @xl:shrink-0 @xl:text-right">
                            {resetText && <span className="font-sans @xl:hidden">Resets </span>}
                            {resetText}
                          </div>
                        )}
                      </div>
                    </ExpandRow>
                  );
                })}
              </div>
            </section>

            <p className="px-2 text-xs text-text-muted">
              Counts what Central sent. Limits come from the providers&apos; own answers, or from what you set. Use of
              the same key in other apps shows up only where the provider reports it.
            </p>
          </>
        )}
      </div>

      <QuotaLimitDialog
        open={limitEntry !== null}
        entry={limitEntry}
        onClose={() => setLimitEntryId(null)}
        onSaved={() => void load()}
      />
    </div>
  );
}
