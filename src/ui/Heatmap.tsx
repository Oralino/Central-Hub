// Heatmap (COMPONENTS.md "Heatmap"): activity by weekday and hour in five steps of one grey
// ramp (`heat-0` to `heat-4`, sequential, never a rainbow). Each cell is a hover target
// with a Tooltip naming its day, hour and value. A "Less ... More" legend sits below. Cells
// aren't tab stops (168 of them would bury the rest of the page); the screen states the busiest
// hour in text beside the chart instead.
import { Tooltip, TooltipTitle } from "./Tooltip";

const STEP_CLASS = ["bg-heat-0", "bg-heat-1", "bg-heat-2", "bg-heat-3", "bg-heat-4"] as const;
const HOUR_TICKS = [0, 6, 12, 18];

export function Heatmap({
  values,
  rowLabels,
  rowNames,
  formatValue,
  label,
}: {
  /** Rows (weekdays) x 24 hours of raw values; steps are worked out from the largest. */
  values: number[][];
  /** One-letter row labels on the left ("M", "T", ...). */
  rowLabels: string[];
  /** Full row names for tooltips ("Monday"). */
  rowNames: string[];
  formatValue: (v: number) => string;
  /** Accessible name of the chart. */
  label: string;
}) {
  const max = Math.max(0, ...values.flat());

  return (
    <div className="flex flex-col gap-2" role="group" aria-label={label}>
      <div className="grid grid-cols-[12px_repeat(24,minmax(0,1fr))] gap-0.75">
        {values.map((row, r) => (
          <Row key={r} row={row} r={r} max={max} rowLabel={rowLabels[r]} rowName={rowNames[r]} format={formatValue} />
        ))}
        <span />
        {Array.from({ length: 24 }, (_, h) => (
          <span key={h} className="font-mono text-[10px] text-text-muted" aria-hidden="true">
            {HOUR_TICKS.includes(h) ? h : ""}
          </span>
        ))}
      </div>
      <div className="flex items-center justify-end gap-1.5 text-[11px] text-text-muted" aria-hidden="true">
        Less
        {STEP_CLASS.map((c) => (
          <span key={c} className={`size-2.5 rounded-xs ${c}`} />
        ))}
        More
      </div>
    </div>
  );
}

function Row({
  row,
  r,
  max,
  rowLabel,
  rowName,
  format,
}: {
  row: number[];
  r: number;
  max: number;
  rowLabel: string;
  rowName: string;
  format: (v: number) => string;
}) {
  return (
    <>
      <span className="self-center font-mono text-[10px] text-text-muted" aria-hidden="true">
        {rowLabel}
      </span>
      {row.map((v, h) => {
        const hour = `${String(h).padStart(2, "0")}:00`;
        return (
          <Tooltip
            key={`${r}-${h}`}
            delay={60}
            content={
              <div>
                <TooltipTitle>
                  {rowName} {hour}
                </TooltipTitle>
                <span className="font-mono tabular-nums">{format(v)}</span>
              </div>
            }
          >
            <span
              role="img"
              aria-label={`${rowName} ${hour}: ${format(v)}`}
              className={`aspect-square rounded-xs outline-none hover:ring-1 hover:ring-text-secondary ${STEP_CLASS[heatStep(v, max)]}`}
            />
          </Tooltip>
        );
      })}
    </>
  );
}

/** 0 for no activity, then 1 to 4 by quarters of the largest value. */
export function heatStep(value: number, max: number): number {
  if (value <= 0 || max <= 0) return 0;
  return Math.min(4, Math.max(1, Math.ceil((value / max) * 4)));
}
