// Central API tab of the API providers page (T-195): switches between Best, Fastest and My order,
// shows the live score ranking table in Best/Fastest modes and delegates My order to AutoOrderView.
// Reloads on `api-providers-changed` and every 15 s while visible without clearing shown rows.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Button, Callout, EmptyState, Meter, ProviderMark, Segmented, StatusDot } from "../ui";
import {
  errorText,
  type ApiRankingSnapshot,
  type ApiRoutingMode,
  type AutoItemView,
  type EntryView,
  type RankingRow,
} from "./api";
import { AutoOrderView } from "./AutoOrderView";
import { api } from "./client";
import {
  canRankingRowAnswer,
  formatRankingMetric,
  formatRankingScore,
  rankingHeadline,
  rankingRowState,
  rankingWeightsNote,
} from "./display";

const POLL_MS = 15_000;
const INITIAL_ROWS = 25;

/** One 0 to 100 metric cell (Quality, Reliability or Speed) with a neutral bar hidden at narrow widths. */
function MetricCell({
  label,
  share,
  kind,
  widthClass,
}: {
  label: string;
  share: number | null;
  kind: "quality" | "reliability" | "speed";
  widthClass: string;
}) {
  const m = formatRankingMetric(share, kind);
  return (
    <div className={`flex shrink-0 flex-col gap-1.5 ${widthClass}`}>
      <span className={share === null ? "text-xs text-text-muted" : "font-mono text-xs text-text tabular-nums"}>
        {m.text}
      </span>
      <div className="hidden @3xl:block">
        <Meter
          value={m.value}
          max={100}
          warnAt={101}
          dangerAt={101}
          ariaLabel={share === null ? `${label}: ${m.text}` : `${label}: ${m.text} of 100`}
        />
      </div>
    </div>
  );
}

/** One row in the Best or Fastest ranking table; rows that can't answer sit dimmed without rank or score. */
function RankingTableRow({ row, rank }: { row: RankingRow; rank: number | null }) {
  const answerable = canRankingRowAnswer(row);
  const state = rankingRowState(row);
  return (
    <div
      className={`flex min-h-14 items-center gap-3 px-2 py-2.5 @3xl:gap-5 ${answerable ? "" : "opacity-55"}`}
      data-ranking-row={`${row.entryId}:${row.model}`}
    >
      <span className="w-5 shrink-0 text-right font-mono text-xs text-text-muted tabular-nums">
        {rank !== null ? rank : ""}
      </span>
      <div className="flex min-w-0 flex-1 items-center gap-3">
        <ProviderMark provider={row.entryId} name={row.entryName} />
        <div className="min-w-0 flex-1">
          <div className="truncate font-mono text-xs font-medium text-text" title={row.model}>
            {row.model}
          </div>
          <div className="truncate text-xs text-text-muted">{row.entryName}</div>
        </div>
      </div>
      <MetricCell label="Quality" share={row.quality} kind="quality" widthClass="w-12 @3xl:w-20 @4xl:w-24" />
      <MetricCell
        label="Reliability"
        share={row.reliability}
        kind="reliability"
        widthClass="w-14 @3xl:w-20 @4xl:w-24"
      />
      <MetricCell label="Speed" share={row.speed} kind="speed" widthClass="w-11 @3xl:w-20 @4xl:w-24" />
      <div className="w-40 shrink-0 @4xl:w-44">
        <StatusDot status={state.status} label={state.text} />
      </div>
      <span
        aria-label={answerable ? `Score ${formatRankingScore(row.score)}` : undefined}
        className="w-10 shrink-0 text-right font-mono text-lg font-normal text-text tabular-nums"
      >
        {answerable ? formatRankingScore(row.score) : ""}
      </span>
    </div>
  );
}

/** Central API tab: mode selector, Best/Fastest score table, and My order fallback list. */
export function CentralApiView({
  entries,
  auto,
  initialMode = "best",
  onChanged,
  onModeChange,
  onOpenAdd,
  onShowProviders,
}: {
  entries: EntryView[];
  auto: AutoItemView[];
  initialMode?: ApiRoutingMode;
  onChanged: () => void;
  onModeChange: (mode: ApiRoutingMode) => void;
  onOpenAdd: () => void;
  onShowProviders: () => void;
}) {
  const [snapshot, setSnapshot] = useState<ApiRankingSnapshot | null>(null);
  const [mode, setMode] = useState<ApiRoutingMode>(initialMode);
  const [showAll, setShowAll] = useState(false);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [saveError, setSaveError] = useState<string | null>(null);

  const reqSeqRef = useRef(0);
  const pickRef = useRef(0);

  const load = useCallback(async () => {
    const seq = ++reqSeqRef.current;
    try {
      const data = await api.apiRanking();
      if (seq !== reqSeqRef.current) return;
      setSnapshot(data);
      setMode(data.mode);
      onModeChange(data.mode);
      setLoadError(null);
    } catch (e) {
      if (seq !== reqSeqRef.current) return;
      setLoadError(errorText(e));
    }
  }, [onModeChange]);

  useEffect(() => {
    void load();
  }, [load]);

  // Reload every 15 s while visible and when returning to the window, keeping shown rows intact.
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

  // Reload when providers, keys, limits or routing change in the backend.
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

  async function handleModeChange(next: ApiRoutingMode) {
    if (next === mode) return;
    const prev = mode;
    setMode(next);
    setShowAll(false);
    setSaveError(null);
    onModeChange(next);
    // A load that is still on its way carries the old mode.
    const seq = ++reqSeqRef.current;
    const pick = ++pickRef.current;
    try {
      const data = await api.setApiRouting(next);
      if (seq === reqSeqRef.current) setSnapshot(data);
      onChanged();
    } catch (e) {
      setSaveError(errorText(e));
      // Another mode was picked meanwhile: that one stays.
      if (pick !== pickRef.current) return;
      setMode(prev);
      onModeChange(prev);
    }
  }

  // The rows of another mode say nothing about this one: "My order" has none.
  const current = snapshot?.mode === mode ? snapshot : null;
  const rows = useMemo(() => current?.rows ?? [], [current]);
  const headline = useMemo(() => rankingHeadline(mode, rows, auto), [mode, rows, auto]);
  const rankedRows = useMemo(() => {
    let rank = 0;
    return rows.map((row) => {
      if (canRankingRowAnswer(row)) {
        rank += 1;
        return { row, rank };
      }
      return { row, rank: null };
    });
  }, [rows]);

  const shownRows = showAll ? rankedRows : rankedRows.slice(0, INITIAL_ROWS);
  const hiddenCount = rankedRows.length - shownRows.length;

  return (
    <div className="mx-auto flex max-w-400 flex-col gap-5">
      {saveError && <Callout tone="danger">{saveError}</Callout>}
      {loadError && (
        <Callout tone="danger">
          <p role="alert">{loadError}</p>
          <Button size="sm" className="mt-2" onClick={() => void load()}>
            Try again
          </Button>
        </Callout>
      )}

      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-xl leading-snug font-normal tracking-tight text-text">
            {current || mode === "order" ? headline.title : "Central API"}
          </h2>
          <p className="text-xs text-text-secondary">{headline.subtitle}</p>
        </div>
        <Segmented
          size="sm"
          aria-label="Central API mode"
          value={mode}
          onChange={(next) => void handleModeChange(next)}
          options={[
            { value: "best", label: "Best" },
            { value: "fastest", label: "Fastest" },
            { value: "order", label: "My order" },
          ]}
        />
      </div>

      {mode === "order" ? (
        <AutoOrderView
          entries={entries}
          auto={auto}
          hideHeader
          onChanged={onChanged}
          onOpenAdd={onOpenAdd}
          onShowProviders={onShowProviders}
        />
      ) : current === null ? (
        !loadError && <p className="text-text-muted">Loading Central API</p>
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
          Connect an API provider first. Central API ranks every switched-on model here.
        </EmptyState>
      ) : rows.length === 0 ? (
        <EmptyState
          icon="plug"
          title="No models ready to rank"
          action={
            <Button size="sm" onClick={onShowProviders}>
              View providers
            </Button>
          }
        >
          Turn on a provider and at least one of its models so Central API can rank them.
        </EmptyState>
      ) : (
        <section className="flex flex-col">
          <div className="flex items-center gap-3 px-2 pb-1.5 text-xs text-text-muted @3xl:gap-5" aria-hidden="true">
            <span className="w-5 shrink-0" />
            <span className="min-w-0 flex-1 pl-9">Model</span>
            <span className="w-12 shrink-0 @3xl:w-20 @4xl:w-24">Quality</span>
            <span className="w-14 shrink-0 @3xl:w-20 @4xl:w-24">Reliability</span>
            <span className="w-11 shrink-0 @3xl:w-20 @4xl:w-24">Speed</span>
            <span className="w-40 shrink-0 @4xl:w-44" />
            <span className="w-10 shrink-0 text-right">Score</span>
          </div>

          <div className="flex flex-col divide-y divide-line border-t border-line">
            {shownRows.map(({ row, rank }) => (
              <RankingTableRow key={`${row.entryId}:${row.model}`} row={row} rank={rank} />
            ))}
          </div>

          {hiddenCount > 0 && (
            <div className="border-t border-line pt-2">
              <Button variant="ghost" size="sm" onClick={() => setShowAll(true)}>
                Show {hiddenCount} more
              </Button>
            </div>
          )}

          <p className="px-2 pt-3 text-xs text-text-muted">{rankingWeightsNote(mode)}</p>
        </section>
      )}
    </div>
  );
}
