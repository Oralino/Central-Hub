// UsageDial (COMPONENTS.md "UsageDial"): two thin rings and no text. The outer ring is the 5-hour
// limit, the inner ring the weekly limit, each filled to the share used. Neutral, warning from
// `warnAt` percent used, danger from `dangerAt`; the words live in the window it opens, and the
// aria-label carries them for screen readers.
const SIZE = 20;
const STROKE = 2;

function tone(pct: number, warnAt: number, dangerAt: number): string {
  return pct >= dangerAt ? "stroke-danger" : pct >= warnAt ? "stroke-warning" : "stroke-text-secondary";
}

function Ring({ radius, pct, className }: { radius: number; pct: number; className: string }) {
  const c = 2 * Math.PI * radius;
  const used = Math.min(100, Math.max(0, pct));
  return (
    <>
      <circle cx={SIZE / 2} cy={SIZE / 2} r={radius} fill="none" strokeWidth={STROKE} className="stroke-line-strong" />
      <circle
        cx={SIZE / 2}
        cy={SIZE / 2}
        r={radius}
        fill="none"
        strokeWidth={STROKE}
        strokeLinecap="round"
        strokeDasharray={c}
        strokeDashoffset={c * (1 - used / 100)}
        className={className}
      />
    </>
  );
}

export function UsageDial({
  fiveHourUsedPct,
  weeklyUsedPct,
  warnAt = 70,
  dangerAt = 90,
  label,
  size = SIZE,
}: {
  /** Share of the 5-hour limit used, 0 to 100; null when there is no reading. */
  fiveHourUsedPct: number | null;
  weeklyUsedPct: number | null;
  warnAt?: number;
  dangerAt?: number;
  label: string;
  /** Drawn size in px (the rings scale with it). */
  size?: number;
}) {
  return (
    <svg
      width={size}
      height={size}
      viewBox={`0 0 ${SIZE} ${SIZE}`}
      role="img"
      aria-label={label}
      className="-rotate-90"
    >
      {fiveHourUsedPct !== null && (
        <Ring radius={(SIZE - STROKE) / 2} pct={fiveHourUsedPct} className={tone(fiveHourUsedPct, warnAt, dangerAt)} />
      )}
      {weeklyUsedPct !== null && (
        <Ring
          radius={(SIZE - STROKE) / 2 - STROKE - 1.5}
          pct={weeklyUsedPct}
          className={tone(weeklyUsedPct, warnAt, dangerAt)}
        />
      )}
    </svg>
  );
}
