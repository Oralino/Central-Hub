// Usage > Tokens (T-157, mockup usage-redesign.html): the period's totals, tokens over time or by
// time of day, and where they went by provider, model or chat. Picking a row shows its part in the
// chart. Rendered by UsageView, which loads the data; the grouping is in breakdown.ts and series.ts.
import { useMemo, useRef, useState } from "react";
import { formatTokens, formatUsd } from "../lib/format";
import {
  Button,
  Callout,
  Heatmap,
  HighlightBars,
  Icon,
  ProviderMark,
  SectionHeader,
  Segmented,
  ShareRow,
  toProvider,
  TooltipTitle,
} from "../ui";
import type { UsageGroupBy, UsagePeriod, UsageSeries, UsageSummary } from "./api";
import { breakdown, paidLabel, type UsageItem } from "./breakdown";
import { providerBar, usageProviderName } from "./providerLook";
import { buildHeat, buildSlots, WEEKDAY_LABELS, WEEKDAY_NAMES } from "./series";
import { useSpareHeight } from "./useSpareHeight";

const PERIODS: { value: UsagePeriod; label: string }[] = [
  { value: "today", label: "Today" },
  { value: "week", label: "7 days" },
  { value: "month", label: "30 days" },
  { value: "all", label: "All time" },
];
const GROUPS: { value: UsageGroupBy; label: string }[] = [
  { value: "provider", label: "Provider" },
  { value: "model", label: "Model" },
  { value: "chat", label: "Chat" },
];
/** The chart is this tall, plus what a tall window has to spare up to the maximum. */
const CHART_HEIGHT = 184;
const CHART_HEIGHT_MAX = 440;
const ROWS_SHOWN = 5;
/** "Show more" adds this many, since a long history has hundreds of chats. */
const ROWS_MORE = 15;

/** What was loaded together: the totals and the series they belong to. */
export interface UsageData {
  period: UsagePeriod;
  by: UsageGroupBy;
  summary: UsageSummary;
  series: UsageSeries;
}

const itemName = (i: UsageItem) => i.name ?? usageProviderName(i.provider, i.billing);

export function TokensSection({
  data,
  loading,
  error,
  period,
  onPeriod,
  by,
  onBy,
  selected,
  onSelect,
}: {
  data: UsageData | null;
  loading: boolean;
  error: string | null;
  period: UsagePeriod;
  onPeriod: (p: UsagePeriod) => void;
  by: UsageGroupBy;
  onBy: (by: UsageGroupBy) => void;
  /** Id of the picked breakdown row. */
  selected: string | null;
  onSelect: (id: string | null) => void;
}) {
  // While a new period loads, the last one stays, dimmed; if that load fails it goes, so its
  // numbers never sit under another period's name. The group shown stays the one that loaded.
  const shown = data && (loading || data.period === period) ? data : null;
  return (
    <section>
      <SectionHeader
        title="Tokens"
        action={<Segmented size="sm" aria-label="Period" options={PERIODS} value={period} onChange={onPeriod} />}
      />
      {error && (
        <Callout tone="warning" className="mt-3">
          Couldn't load your token usage: {error}
        </Callout>
      )}
      {shown?.summary.warning && (
        <Callout tone="warning" className="mt-3">
          {shown.summary.warning}
        </Callout>
      )}
      {!shown ? (
        !error && <p className="py-4 text-text-secondary">Loading usage…</p>
      ) : (
        <Tokens
          data={shown}
          loading={loading}
          by={loading ? by : shown.by}
          onBy={onBy}
          selected={selected}
          onSelect={onSelect}
        />
      )}
    </section>
  );
}

function Tokens({
  data,
  loading,
  by,
  onBy,
  selected,
  onSelect,
}: {
  data: UsageData;
  loading: boolean;
  by: UsageGroupBy;
  onBy: (by: UsageGroupBy) => void;
  selected: string | null;
  onSelect: (id: string | null) => void;
}) {
  const [view, setView] = useState<"time" | "hour">("time");
  const [preview, setPreview] = useState<string | null>(null);
  const [shown, setShown] = useState(ROWS_SHOWN);
  const { summary, series, period } = data;

  const { items, itemOf } = useMemo(() => breakdown(series, data.by), [series, data.by]);
  const byId = useMemo(() => new Map(items.map((i) => [i.id, i])), [items]);
  const { slots, unit } = useMemo(() => buildSlots(series.points, itemOf, period), [series, itemOf, period]);
  const picked = (selected && byId.get(selected)) || null;
  const active = (preview && byId.get(preview)) || picked;
  const activeId = active?.id ?? null;
  const heatOpen = view === "hour" && period !== "today";
  const { heat, busiest } = useMemo(
    () => (heatOpen ? buildHeat(series.points, itemOf, activeId) : { heat: [], busiest: null }),
    [heatOpen, series, itemOf, activeId],
  );

  const hasTokens = summary.tokens.totalTokens > 0;
  const chartRef = useRef<HTMLDivElement>(null);
  const spare = useSpareHeight(chartRef, CHART_HEIGHT_MAX - CHART_HEIGHT, hasTokens && !heatOpen);

  const { totalTokens, inputTokens, outputTokens } = summary.tokens;
  if (!hasTokens)
    return (
      <p className="py-4 text-text-secondary">
        {period === "all"
          ? "No tokens yet. They show up here after your first chat or job."
          : "No tokens used in this period."}
      </p>
    );
  const chartName = { hour: "Tokens by hour", day: "Tokens by day", week: "Tokens by week" }[unit];
  const more = Math.min(ROWS_MORE, items.length - shown);

  return (
    <div aria-busy={loading} className={`transition-opacity ${loading ? "opacity-60" : ""}`}>
      <div className="mt-4 mb-4.5 flex flex-wrap gap-x-11 gap-y-3.5">
        <Figure
          value={formatTokens(totalTokens)}
          label={`tokens, ${formatTokens(inputTokens)} in and ${formatTokens(outputTokens)} out`}
        />
        <Figure value={formatUsd(summary.apiCostUsd)} label="billed to API keys, plans not included" />
      </div>
      <div className="grid grid-cols-1 gap-y-6 @3xl:grid-cols-2 @3xl:gap-x-7 @4xl:grid-cols-[minmax(0,3fr)_minmax(0,2.4fr)] @4xl:gap-x-10">
        <div ref={chartRef} className="min-w-0 self-start">
          <div className="mb-4 flex h-7.5 items-center justify-between gap-2.5">
            {period === "today" ? (
              <span className="text-[12px] text-text-tertiary">By hour</span>
            ) : (
              <Segmented
                size="sm"
                aria-label="Chart"
                options={[
                  { value: "time", label: unit === "week" ? "By week" : "By day" },
                  { value: "hour", label: "Time of day" },
                ]}
                value={view}
                onChange={setView}
              />
            )}
            {picked && (
              <Button
                size="sm"
                className="min-w-0 shrink"
                aria-label={`Clear ${itemName(picked)}`}
                onClick={() => onSelect(null)}
              >
                <span aria-hidden="true" className={`size-2 shrink-0 rounded-xs ${providerBar(picked.provider)}`} />
                <span className="truncate">
                  {itemName(picked)}, {Math.round((picked.tokens / totalTokens) * 100)}%
                </span>
                <Icon name="x" size={12} className="shrink-0" />
              </Button>
            )}
          </div>
          {heatOpen ? (
            <>
              <Heatmap
                values={heat}
                rowLabels={WEEKDAY_LABELS}
                rowNames={WEEKDAY_NAMES}
                formatValue={(v) => `${formatTokens(v)} tokens`}
                label={`${active ? `${itemName(active)}: tokens` : "Tokens"} by weekday and hour`}
              />
              {busiest && (
                <p className="mt-1 text-[12px] text-text-muted">
                  Busiest: {WEEKDAY_NAMES[busiest.day]}{" "}
                  <span className="font-mono">{String(busiest.hour).padStart(2, "0")}:00</span>,{" "}
                  <span className="font-mono">{formatTokens(busiest.tokens)}</span> tokens
                </p>
              )}
            </>
          ) : (
            <HighlightBars
              label={chartName}
              height={CHART_HEIGHT + spare}
              partClass={active ? providerBar(active.provider) : ""}
              format={formatTokens}
              bars={slots.map((s) => ({
                label: s.label,
                title: s.title,
                value: s.input + s.output,
                part: activeId ? (s.byItem.get(activeId) ?? 0) : 0,
              }))}
              tooltip={(i) => <SlotTip slot={slots[i]} active={active} byId={byId} />}
            />
          )}
        </div>
        <div className="min-w-0">
          <div className="mb-4 flex h-7.5 items-center justify-between gap-2.5">
            <Segmented
              size="sm"
              aria-label="Group by"
              options={GROUPS}
              value={by}
              onChange={(b) => {
                setShown(ROWS_SHOWN);
                setPreview(null);
                onBy(b);
              }}
            />
            <span className="truncate text-[11px] text-text-muted">Click to highlight</span>
          </div>
          {items.slice(0, shown).map((item) => {
            const p = toProvider(item.provider);
            return (
              <ShareRow
                key={item.id}
                lead={
                  p && (
                    <span aria-hidden="true" className="flex">
                      <ProviderMark provider={p} size="sm" />
                    </span>
                  )
                }
                name={itemName(item)}
                pct={(item.tokens / Math.max(1, items[0].tokens)) * 100}
                value={formatTokens(item.tokens)}
                note={paidLabel(item, formatUsd)}
                pressed={picked?.id === item.id}
                barClass={providerBar(item.provider)}
                onToggle={() => onSelect(picked?.id === item.id ? null : item.id)}
                onPreview={(on) => setPreview(on ? item.id : null)}
              />
            );
          })}
          <div className="mt-1 -ml-0.75 flex gap-1">
            {more > 0 && (
              <Button variant="ghost" size="sm" onClick={() => setShown((n) => n + ROWS_MORE)}>
                Show {more} more
              </Button>
            )}
            {shown > ROWS_SHOWN && (
              <Button variant="ghost" size="sm" onClick={() => setShown(ROWS_SHOWN)}>
                Show fewer
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}

export function Figure({ value, label }: { value: string; label: string }) {
  return (
    <div>
      <p className="text-stat text-text">{value}</p>
      <p className="mt-1 text-[12px] text-text-muted">{label}</p>
    </div>
  );
}

/** A bar's tooltip: its total, input and output, then the picked row or the three largest. */
function SlotTip({
  slot,
  active,
  byId,
}: {
  slot: ReturnType<typeof buildSlots>["slots"][number];
  active: UsageItem | null;
  byId: Map<string, UsageItem>;
}) {
  const top = [...slot.byItem].sort((a, b) => b[1] - a[1]);
  const rows: [UsageItem | undefined, number][] = active
    ? [[active, slot.byItem.get(active.id) ?? 0]]
    : top.slice(0, 3).map(([id, n]) => [byId.get(id), n]);
  const rest = active ? [] : top.slice(3);
  return (
    <div className="min-w-44">
      <TooltipTitle>{slot.title}</TooltipTitle>
      <TipRow name="Total" value={slot.input + slot.output} strong />
      <TipRow name="Input" value={slot.input} />
      <TipRow name="Output" value={slot.output} />
      {rows.length > 0 && <div className="my-1 h-px bg-line-strong" aria-hidden="true" />}
      {rows.map(([item, n]) => item && <TipRow key={item.id} name={itemName(item)} value={n} />)}
      {rest.length > 0 && <TipRow name={`${rest.length} more`} value={rest.reduce((s, [, n]) => s + n, 0)} />}
    </div>
  );
}

function TipRow({ name, value, strong = false }: { name: string; value: number; strong?: boolean }) {
  return (
    <div className="flex items-baseline justify-between gap-4">
      <span className={`truncate ${strong ? "text-text" : "text-text-secondary"}`}>{name}</span>
      <span className="font-mono text-text tabular-nums">{formatTokens(value)}</span>
    </div>
  );
}
