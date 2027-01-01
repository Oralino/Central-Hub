// StackedArea (COMPONENTS.md "StackedArea"): how a whole splits into parts over time, one band
// per part, stacked from the bottom. The legend shows each part's latest value, or the value
// under the pointer while it hovers the chart.
import { useState, type PointerEvent } from "react";

export type AreaTone = "neutral" | "claude" | "ollama" | "antigravity" | "freellm" | "strata" | "codex" | "grok";

const FILL: Record<AreaTone, string> = {
  neutral: "fill-text-tertiary",
  claude: "fill-provider-claude",
  ollama: "fill-provider-ollama",
  antigravity: "fill-provider-antigravity",
  freellm: "fill-provider-freellm",
  strata: "fill-provider-strata",
  codex: "fill-provider-codex",
  grok: "fill-provider-grok",
};

const SWATCH: Record<AreaTone, string> = {
  neutral: "bg-text-tertiary",
  claude: "bg-provider-claude",
  ollama: "bg-provider-ollama",
  antigravity: "bg-provider-antigravity",
  freellm: "bg-provider-freellm",
  strata: "bg-provider-strata",
  codex: "bg-provider-codex",
  grok: "bg-provider-grok",
};

export interface AreaSeries {
  key: string;
  label: string;
  tone: AreaTone;
  /** One value per point, oldest first; every series has the same length. */
  values: number[];
}

const W = 1000;

export function StackedArea({
  series,
  height = 160,
  format = String,
  pointLabel,
  axis,
  label,
}: {
  /** Bottom band first. */
  series: AreaSeries[];
  height?: number;
  format?: (value: number) => string;
  /** Names the hovered point ("12 min ago"). */
  pointLabel?: (index: number) => string;
  /** Labels under the chart, spread evenly from oldest to newest. */
  axis?: string[];
  /** What the chart shows, for screen readers. */
  label: string;
}) {
  const [hover, setHover] = useState<number | null>(null);
  const n = Math.max(0, ...series.map((s) => s.values.length));
  const totals = Array.from({ length: n }, (_, i) => series.reduce((sum, s) => sum + (s.values[i] ?? 0), 0));
  const max = Math.max(1, ...totals) * 1.1;
  const x = (i: number) => (n > 1 ? (i / (n - 1)) * W : W);
  const y = (v: number) => height - (v / max) * height;
  const floor = new Array<number>(n).fill(0);
  const bands = series.map((s) => {
    const lo = [...floor];
    const hi = lo.map((v, i) => v + (s.values[i] ?? 0));
    floor.splice(0, n, ...hi);
    const top = hi.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(" L");
    const bottom = lo
      .map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`)
      .reverse()
      .join(" L");
    return { ...s, d: n > 1 ? `M${top} L${bottom} Z` : "" };
  });
  const at = hover ?? n - 1;

  const onMove = (e: PointerEvent<HTMLDivElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    if (n < 2 || r.width === 0) return;
    setHover(Math.min(n - 1, Math.max(0, Math.round(((e.clientX - r.left) / r.width) * (n - 1)))));
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-end gap-x-3 gap-y-1 text-[12px] text-text-muted">
        {pointLabel && n > 0 && <span className="mr-auto font-mono text-[11px]">{pointLabel(at)}</span>}
        {series.map((s) => (
          <span key={s.key} className="flex items-center gap-1.5">
            <span className={`size-2 rounded-xs ${SWATCH[s.tone]}`} aria-hidden="true" />
            {s.label}
            <span className="font-mono text-[11px] text-text tabular-nums">{format(s.values[at] ?? 0)}</span>
          </span>
        ))}
      </div>
      <div onPointerMove={onMove} onPointerLeave={() => setHover(null)}>
        <svg
          viewBox={`0 0 ${W} ${height}`}
          preserveAspectRatio="none"
          className="block w-full"
          style={{ height }}
          role="img"
          aria-label={label}
        >
          {[0.25, 0.5, 0.75].map((f) => (
            <line
              key={f}
              x1={0}
              x2={W}
              y1={height * f}
              y2={height * f}
              className="stroke-chart-grid"
              strokeWidth={1}
              vectorEffect="non-scaling-stroke"
            />
          ))}
          {bands.map((b) => (
            <path key={b.key} d={b.d} className={FILL[b.tone]} fillOpacity={0.85} />
          ))}
          {hover !== null && (
            <line
              x1={x(hover)}
              x2={x(hover)}
              y1={0}
              y2={height}
              className="stroke-text-muted"
              strokeWidth={1}
              vectorEffect="non-scaling-stroke"
            />
          )}
        </svg>
      </div>
      {axis && axis.length > 1 && (
        <div className="flex justify-between font-mono text-[11px] text-text-tertiary">
          {axis.map((a) => (
            <span key={a}>{a}</span>
          ))}
        </div>
      )}
    </div>
  );
}
