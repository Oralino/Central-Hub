// QuotaRing (COMPONENTS.md "QuotaRing"): how much of a subscription window is left, as a ring
// with the percentage inside. Text ink by default, warning when 20% or less is left, danger
// when none is. Use a Meter instead when the limit is money.
const STROKE = 6;

export function QuotaRing({
  percentLeft,
  label,
  detail,
  size = 64,
}: {
  percentLeft: number;
  /** Names the plan and window: "Claude 5h". */
  label: string;
  /** A second line, such as when the window resets. */
  detail?: string;
  size?: number;
}) {
  const left = Math.min(100, Math.max(0, percentLeft));
  const radius = (size - STROKE) / 2;
  const circumference = 2 * Math.PI * radius;
  const tone = left <= 0 ? "stroke-danger" : left <= 20 ? "stroke-warning" : "stroke-text";
  const ink = left <= 0 ? "text-danger" : left <= 20 ? "text-warning" : "text-text";

  return (
    <figure className="flex w-full min-w-0 flex-col items-center gap-1.5 text-center">
      <div className="relative" style={{ width: size, height: size }}>
        <svg width={size} height={size} viewBox={`0 0 ${size} ${size}`} className="-rotate-90" aria-hidden="true">
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            strokeWidth={STROKE}
            className="stroke-surface-raised"
          />
          <circle
            cx={size / 2}
            cy={size / 2}
            r={radius}
            fill="none"
            strokeWidth={STROKE}
            strokeLinecap="round"
            strokeDasharray={circumference}
            strokeDashoffset={circumference * (1 - left / 100)}
            className={`${tone} transition-[stroke-dashoffset] duration-500 ease-out`}
          />
        </svg>
        <span
          className={`absolute inset-0 flex items-center justify-center text-[15px] font-medium tabular-nums ${ink}`}
        >
          {Math.round(left)}
          <span className="text-[10px] text-text-muted">%</span>
        </span>
      </div>
      <figcaption className="w-full min-w-0">
        <span className="block truncate text-[12px] text-text-secondary">{label}</span>
        {detail && <span className="block truncate text-[11px] text-text-muted">{detail}</span>}
      </figcaption>
      <span className="sr-only">{`${Math.round(left)}% left`}</span>
    </figure>
  );
}
