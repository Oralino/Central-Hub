// StatTile (COMPONENTS.md "StatTile", T-122): a small pressable number, three to a row, that opens
// its detail below the row. The label is uppercase like a StatCard's, the value light and large,
// one muted line under it. Pressed, it takes the raised fill and a stronger border.
import type { ReactNode } from "react";

export function StatTile({
  label,
  value,
  sub,
  pressed,
  controls,
  onClick,
}: {
  label: string;
  value: ReactNode;
  sub?: ReactNode;
  pressed: boolean;
  /** Id of the detail this tile shows, for `aria-controls`. */
  controls?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      aria-controls={pressed ? controls : undefined}
      onClick={onClick}
      className={`flex min-w-0 cursor-pointer flex-col gap-1 rounded-lg border px-3 py-2.5 text-left transition-colors duration-[120ms] outline-none focus-visible:shadow-focus motion-reduce:transition-none ${
        pressed ? "border-text-muted bg-surface-raised" : "border-line bg-surface-card hover:border-line-strong"
      }`}
    >
      <span className="truncate text-label text-text-tertiary">{label}</span>
      <span className="flex min-w-0 items-center gap-1.5 overflow-hidden text-[22px] leading-7 font-light whitespace-nowrap text-text tabular-nums">
        {value}
      </span>
      {sub !== undefined && <span className="truncate text-[11px] text-text-muted">{sub}</span>}
    </button>
  );
}
