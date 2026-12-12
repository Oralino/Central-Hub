// TokenBars (COMPONENTS.md "TokenBars"): tokens over time as a mirrored bar chart. Input rises
// above the baseline in neutral grey, output hangs below it in the accent (output is what the
// agents produced). Each half has its own scale, since input is often 100x output; the axis
// shows both maxima. Every column is a full-height hover and focus target with a Tooltip.
import { formatTokens } from "../lib/format";
import { Tooltip, TooltipRow, TooltipTitle } from "./Tooltip";

export type TokenBucket = {
  /** Short axis label ("Nov 25", "14:00"). */
  label: string;
  /** Tooltip heading; defaults to `label` ("Tue, Nov 25"). */
  title?: string;
  input: number;
  output: number;
};

/** Share of the height that input gets; output gets the rest. */
const INPUT_SHARE = 0.68;

export function TokenBars({
  buckets,
  height = 168,
  label,
}: {
  buckets: TokenBucket[];
  height?: number;
  /** Accessible name of the chart ("Tokens by day"). */
  label: string;
}) {
  const maxIn = Math.max(0, ...buckets.map((b) => b.input));
  const maxOut = Math.max(0, ...buckets.map((b) => b.output));
  const top = Math.round(height * INPUT_SHARE);
  const bottom = height - top;
  const pct = (v: number, max: number) => (max > 0 && v > 0 ? Math.max(2, (v / max) * 100) : 0);
  const ticks = axisTicks(buckets);

  return (
    <div className="flex flex-col gap-1.5" role="group" aria-label={label}>
      <div className="flex gap-2">
        {/* Y axis: input max, half, zero at the baseline, output max. */}
        <div
          className="relative w-9 shrink-0 font-mono text-[10px] text-text-muted"
          style={{ height }}
          aria-hidden="true"
        >
          <span className="absolute top-0 right-0 -translate-y-1/2">{formatTokens(maxIn)}</span>
          <span className="absolute right-0 -translate-y-1/2" style={{ top: top / 2 }}>
            {formatTokens(maxIn / 2)}
          </span>
          <span className="absolute right-0 -translate-y-1/2" style={{ top }}>
            0
          </span>
          <span className="absolute right-0 bottom-0 translate-y-1/2">{formatTokens(maxOut)}</span>
        </div>

        <div className="relative min-w-0 flex-1" style={{ height }}>
          {/* Grid: dashed lines at the input max and half and the output max, solid baseline. */}
          <div aria-hidden="true">
            <span className="absolute inset-x-0 top-0 border-t border-dashed border-chart-grid" />
            <span className="absolute inset-x-0 border-t border-dashed border-chart-grid" style={{ top: top / 2 }} />
            <span className="absolute inset-x-0 border-t border-line-strong" style={{ top }} />
            <span className="absolute inset-x-0 bottom-0 border-t border-dashed border-chart-grid" />
          </div>

          <div className="absolute inset-0 flex gap-0.5">
            {buckets.map((b, i) => (
              <Tooltip
                key={i}
                delay={60}
                content={
                  <div className="min-w-36">
                    <TooltipTitle>{b.title ?? b.label}</TooltipTitle>
                    <TooltipRow swatch="bg-chart-input" label="Input" value={formatTokens(b.input)} />
                    <TooltipRow swatch="bg-accent" label="Output" value={formatTokens(b.output)} />
                  </div>
                }
              >
                <div
                  tabIndex={0}
                  role="img"
                  aria-label={`${b.title ?? b.label}: ${formatTokens(b.input)} input, ${formatTokens(b.output)} output tokens`}
                  className="group flex min-w-0 flex-1 flex-col rounded-xs outline-none hover:bg-surface-raised focus-visible:shadow-focus"
                >
                  <div className="flex items-end justify-center" style={{ height: top }}>
                    <div
                      className="w-full max-w-6 rounded-t-xs bg-chart-input transition-[height] duration-300 ease-out group-hover:bg-text-muted"
                      style={{ height: `${pct(b.input, maxIn)}%` }}
                    />
                  </div>
                  <div className="flex items-start justify-center" style={{ height: bottom }}>
                    <div
                      className="w-full max-w-6 rounded-b-xs bg-accent transition-[height] duration-300 ease-out"
                      style={{ height: `${pct(b.output, maxOut)}%` }}
                    />
                  </div>
                </div>
              </Tooltip>
            ))}
          </div>
        </div>
      </div>

      {/* X axis: first, middle and last labels, so they never crowd. */}
      <div className="relative ml-11 h-4 font-mono text-[10px] text-text-muted" aria-hidden="true">
        {ticks.map(({ index, text }) => (
          <span
            key={index}
            className="absolute top-0 -translate-x-1/2 whitespace-nowrap first:translate-x-0 last:-translate-x-full"
            style={{ left: `${buckets.length > 1 ? (index / (buckets.length - 1)) * 100 : 0}%` }}
          >
            {text}
          </span>
        ))}
      </div>
    </div>
  );
}

function axisTicks(buckets: TokenBucket[]): { index: number; text: string }[] {
  if (buckets.length === 0) return [];
  const last = buckets.length - 1;
  const picks = last >= 4 ? [0, Math.round(last / 2), last] : last > 0 ? [0, last] : [0];
  return picks.map((index) => ({ index, text: buckets[index].label }));
}

/** The legend that sits above a TokenBars chart. */
export function TokenBarsLegend() {
  return (
    <div className="flex items-center gap-4 text-[12px] text-text-secondary">
      <span className="flex items-center gap-1.5">
        <span aria-hidden="true" className="size-2 rounded-xs bg-chart-input" />
        Input
      </span>
      <span className="flex items-center gap-1.5">
        <span aria-hidden="true" className="size-2 rounded-xs bg-accent" />
        Output
      </span>
    </div>
  );
}
