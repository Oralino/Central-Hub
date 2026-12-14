// SelectionBar (COMPONENTS.md "SelectionBar"): the small floating bar that appears over selected
// text, with a few text actions (Quote, Copy). Positioned in the viewport by the caller; it takes
// no focus, so the selection stays while a button is pressed.
import type { ReactNode } from "react";

export function SelectionBar({
  top,
  left,
  children,
  label = "Selected text",
}: {
  /** Viewport pixels of the bar's top left corner. */
  top: number;
  left: number;
  children: ReactNode;
  label?: string;
}) {
  return (
    <div
      role="toolbar"
      aria-label={label}
      style={{ top, left }}
      onMouseDown={(e) => e.preventDefault()}
      className="fixed z-40 flex gap-0.5 rounded-lg border border-line-strong bg-surface-overlay p-1 shadow-overlay"
    >
      {children}
    </div>
  );
}

/** One text button of a SelectionBar. */
export function SelectionAction({ onClick, children }: { onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="h-6.5 rounded-md bg-transparent px-2.5 text-[12px] text-text-secondary transition-colors duration-[120ms] hover:bg-surface-raised hover:text-text"
    >
      {children}
    </button>
  );
}
