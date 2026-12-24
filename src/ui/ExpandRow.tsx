// ExpandRow (COMPONENTS.md "ExpandRow"): a table-like row that opens in place to its details. The
// caller lays out the row's cells and owns the open state. Unlike Disclosure it has no card, so
// rows sit in one list between hairlines. Used by the Usage tab's plan limits.
import { useId, type ReactNode } from "react";
import { Icon } from "./icons";

export function ExpandRow({
  open,
  onToggle,
  details,
  children,
}: {
  open: boolean;
  onToggle: () => void;
  /** Rendered only while open. */
  details: ReactNode;
  /** The row's cells. */
  children: ReactNode;
}) {
  const id = useId();
  return (
    <div className={`border-t border-line ${open ? "bg-surface-sunk" : ""}`}>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={onToggle}
        className="flex min-h-10.5 w-full cursor-pointer items-center gap-4 px-2 py-2 text-left transition-colors duration-[120ms] outline-none hover:bg-surface-sunk focus-visible:shadow-focus"
      >
        <span className="min-w-0 flex-1">{children}</span>
        <Icon
          name="chev-r"
          size={14}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      {open && (
        <div id={id} className="flex flex-col gap-1.5 pt-1 pr-2 pb-3.5 pl-9 text-[12px] text-text-secondary">
          {details}
        </div>
      )}
    </div>
  );
}
