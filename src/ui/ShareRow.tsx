// ShareRow (COMPONENTS.md "ShareRow"): one part of a whole as a pressable row: a mark, its name, a
// bar against the largest part, its amount and a short note. Pressing it picks the part out in a
// chart beside the list; pointing at it previews that. Used by the Usage tab's token breakdown.
import type { ReactNode } from "react";

export function ShareRow({
  lead,
  name,
  pct,
  value,
  note,
  pressed,
  barClass,
  onToggle,
  onPreview,
}: {
  lead?: ReactNode;
  name: string;
  /** Bar length against the largest part, 0 to 100. */
  pct: number;
  value: string;
  note?: ReactNode;
  pressed: boolean;
  /** Token class of the bar while pressed; grey otherwise. */
  barClass: string;
  onToggle: () => void;
  /** Called with true when the pointer enters and false when it leaves. */
  onPreview?: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      title={name}
      onClick={onToggle}
      onMouseEnter={() => onPreview?.(true)}
      onMouseLeave={() => onPreview?.(false)}
      className={`grid h-8.5 w-full cursor-pointer grid-cols-[1.25rem_minmax(0,1.5fr)_minmax(1.5rem,1fr)_3.25rem_3.5rem] items-center gap-2.5 rounded-md px-2 text-left text-[12px] transition-colors duration-[120ms] outline-none hover:bg-surface-raised focus-visible:shadow-focus ${pressed ? "bg-surface-raised" : ""}`}
    >
      <span className="flex">{lead}</span>
      <span className="truncate text-[13px] text-text">{name}</span>
      <span aria-hidden="true" className="h-1">
        <span
          className={`block h-full rounded-full transition-[width] duration-300 ease-out motion-reduce:transition-none ${pressed ? barClass : "bg-chart-input"}`}
          style={{ width: `${Math.max(2, Math.min(100, pct))}%` }}
        />
      </span>
      <span className="text-right font-mono text-text tabular-nums">{value}</span>
      <span className="truncate text-right text-[11px] text-text-muted tabular-nums">{note}</span>
    </button>
  );
}
