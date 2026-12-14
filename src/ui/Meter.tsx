// Meter (COMPONENTS.md "Meter"): a quantity against a limit. Text ink by default, warning past
// 80%, danger at 100%; the number turns with the bar. With `progress` it is work getting done
// instead: warning-coloured while under way, success once complete.
export function Meter({
  value,
  max,
  label,
  format,
  ariaLabel,
  warnAt = 80,
  dangerAt = 100,
  progress = false,
}: {
  value: number;
  max: number;
  label?: string;
  format?: (v: number, max: number) => string;
  /** Names the bar when its text sits elsewhere (no label or format given) */
  ariaLabel?: string;
  warnAt?: number;
  dangerAt?: number;
  /** Progress of work: warning while under way, success when full. */
  progress?: boolean;
}) {
  const pct = max > 0 ? Math.min(100, (value / max) * 100) : 0;
  const tone = progress
    ? pct >= 100
      ? "success"
      : pct > 0
        ? "warning"
        : "text"
    : pct >= dangerAt
      ? "danger"
      : pct >= warnAt
        ? "warning"
        : "text";
  const fill =
    tone === "danger" ? "bg-danger" : tone === "warning" ? "bg-warning" : tone === "success" ? "bg-success" : "bg-text";
  const ink =
    tone === "danger"
      ? "text-danger"
      : tone === "warning"
        ? "text-warning"
        : tone === "success"
          ? "text-success"
          : "text-text-secondary";
  return (
    <div className="flex flex-col gap-1.5">
      {(label || format) && (
        <div className="flex items-baseline justify-between gap-3 text-[12px]">
          {label && <span className="text-text-secondary">{label}</span>}
          <span className={`font-mono text-[11px] tabular-nums ${ink}`}>
            {format ? format(value, max) : `${Math.round(pct)}%`}
          </span>
        </div>
      )}
      <div
        role="meter"
        aria-label={label ?? ariaLabel}
        aria-valuemin={0}
        aria-valuemax={max}
        aria-valuenow={value}
        className="h-1.5 overflow-hidden rounded-full bg-surface-raised"
      >
        <div className={`h-full rounded-full ${fill} transition-[width] duration-300`} style={{ width: `${pct}%` }} />
      </div>
    </div>
  );
}
