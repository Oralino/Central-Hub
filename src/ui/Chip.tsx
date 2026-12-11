// Chip (COMPONENTS.md "Chip"): a toggle for filters and small option sets; pressed is a state,
// not a colour.
import type { ReactNode } from "react";

export function Chip({
  pressed,
  onToggle,
  count,
  disabled,
  title,
  children,
}: {
  pressed: boolean;
  onToggle: () => void;
  count?: number;
  disabled?: boolean;
  title?: string;
  children: ReactNode;
}) {
  return (
    <button
      type="button"
      aria-pressed={pressed}
      disabled={disabled}
      title={title}
      onClick={onToggle}
      className={`inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-[12px] transition-colors duration-[120ms] disabled:pointer-events-none disabled:opacity-40 ${
        pressed
          ? "border-line-strong bg-surface-raised text-text"
          : "border-transparent text-text-tertiary hover:bg-surface-raised hover:text-text"
      }`}
    >
      {children}
      {count !== undefined && <span className="font-mono text-[11px] text-text-muted tabular-nums">{count}</span>}
    </button>
  );
}
