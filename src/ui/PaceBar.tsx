// PaceBar (COMPONENTS.md "PaceBar"): how much of a limit is used, with a mark at how much of its
// time has passed, so a bar past its mark is running ahead. Amber from 75%, red from 90%, like
// every plan limit; the caller shows the number beside it. Used by the Usage tab's plan rows.
export function PaceBar({
  used,
  mark,
  label,
}: {
  /** Percent used, 0 to 100. */
  used: number;
  /** Percent of the time that has passed; null hides the mark. */
  mark: number | null;
  /** Names the bar for screen readers ("Claude Code, 5-hour window used"). */
  label: string;
}) {
  const fill = used >= 90 ? "bg-danger" : used >= 75 ? "bg-warning" : "bg-text";
  return (
    <div
      role="meter"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={used}
      aria-valuetext={mark === null ? `${used}%` : `${used}%, with ${mark}% of the time passed`}
      className="relative h-1 rounded-full bg-line-strong"
    >
      <span
        className={`absolute inset-y-0 left-0 rounded-full transition-[width] duration-300 ease-out motion-reduce:transition-none ${fill}`}
        style={{ width: `${used}%` }}
      />
      {mark !== null && (
        <span
          className="absolute -inset-y-1 w-0.5 -translate-x-1/2 rounded-xs bg-text-muted ring-1 ring-bg"
          style={{ left: `${mark}%` }}
        />
      )}
    </div>
  );
}
