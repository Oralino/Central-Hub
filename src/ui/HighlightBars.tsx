// HighlightBars (COMPONENTS.md "HighlightBars"): an amount over time as grey bars, with one part
// of each bar picked out in its own colour from the baseline up. Grey until something is picked,
// so many parts never turn into a rainbow. Every column is a full-height hover and focus target
// with a Tooltip. Used by the Usage tab's tokens over time (T-157).
import type { ReactNode } from "react";
import { Tooltip } from "./Tooltip";

export interface HighlightBar {
  /** Axis label. */
  label: string;
  /** Names the bar in the tooltip's place for screen readers ("Tue, Nov 25"). */
  title: string;
  value: number;
  /** The highlighted share of `value`, 0 without a pick. */
  part: number;
}

/** With more bars than this, only the first, middle and last get an axis label. */
const LABEL_ALL_MAX = 8;

export function HighlightBars({
  bars,
  partClass,
  format,
  tooltip,
  height = 184,
  label,
}: {
  bars: HighlightBar[];
  /** Token class of the highlighted part (`bg-provider-claude`). */
  partClass: string;
  format: (v: number) => string;
  tooltip: (index: number) => ReactNode;
  height?: number;
  /** Accessible name of the chart. */
  label: string;
}) {
  const max = niceMax(Math.max(0, ...bars.map((b) => b.value)));
  const last = bars.length - 1;
  const mid = Math.round(last / 2);
  const labelled = (i: number) => bars.length <= LABEL_ALL_MAX || i === 0 || i === mid || i === last;
  const pct = (v: number) => `${(v / max) * 100}%`;

  return (
    <div className="flex flex-col gap-1.5" role="group" aria-label={label}>
      <div className="flex gap-2" style={{ height }}>
        <div className="relative w-9 shrink-0 font-mono text-[11px] text-text-muted" aria-hidden="true">
          <span className="absolute top-0 right-0 -translate-y-1/2">{format(max)}</span>
          <span className="absolute top-1/2 right-0 -translate-y-1/2">{format(max / 2)}</span>
          <span className="absolute right-0 bottom-0 translate-y-1/2">0</span>
        </div>
        <div className="relative min-w-0 flex-1">
          <div aria-hidden="true">
            <span className="absolute inset-x-0 top-0 border-t border-chart-grid" />
            <span className="absolute inset-x-0 top-1/2 border-t border-chart-grid" />
            <span className="absolute inset-x-0 bottom-0 border-t border-line-strong" />
          </div>
          <div className="absolute inset-0 flex gap-0.5">
            {bars.map((b, i) => (
              <Tooltip key={i} delay={60} content={tooltip(i)}>
                <div
                  tabIndex={0}
                  role="img"
                  aria-label={`${b.title}: ${format(b.value)}${b.part > 0 ? `, ${format(b.part)} highlighted` : ""}`}
                  className="group flex min-w-0 flex-1 flex-col items-center justify-end gap-0.5 rounded-t-xs outline-none hover:bg-surface-raised focus-visible:shadow-focus"
                >
                  {b.value > b.part && (
                    <span
                      className="w-3/4 max-w-6 rounded-t-xs bg-chart-input transition-[height] duration-300 ease-out group-hover:bg-text-muted motion-reduce:transition-none"
                      style={{ height: pct(b.value - b.part) }}
                    />
                  )}
                  {b.part > 0 && (
                    <span
                      className={`min-h-0.5 w-3/4 max-w-6 transition-[height] duration-300 ease-out motion-reduce:transition-none ${b.value > b.part ? "" : "rounded-t-xs"} ${partClass}`}
                      style={{ height: pct(b.part) }}
                    />
                  )}
                </div>
              </Tooltip>
            ))}
          </div>
        </div>
      </div>
      <div className="ml-11 flex h-4 font-mono text-[11px] text-text-muted" aria-hidden="true">
        {bars.map((b, i) => (
          <span
            key={i}
            className={`flex min-w-0 flex-1 whitespace-nowrap ${
              bars.length <= LABEL_ALL_MAX || i === mid ? "justify-center" : i === last ? "justify-end" : ""
            }`}
          >
            {labelled(i) ? b.label : ""}
          </span>
        ))}
      </div>
    </div>
  );
}

/** The next round number at or above `v`, for an axis that ends on a readable value. */
function niceMax(v: number): number {
  if (v <= 0) return 1;
  const unit = 10 ** Math.floor(Math.log10(v));
  return ([1, 1.5, 2, 3, 4, 5, 6, 8].find((s) => s * unit >= v) ?? 10) * unit;
}
