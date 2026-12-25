// ExpandRow (COMPONENTS.md "ExpandRow"): a table-like row that opens in place to its details. The
// caller lays out the row's cells and owns the open state. Unlike Disclosure it has no card, so
// rows sit in one list between hairlines. Used by the Usage tab's plan limits and the Extensions tab.
import { useId, type ReactNode } from "react";
import { Icon } from "./icons";

export function ExpandRow({
  open,
  onToggle,
  details,
  trailing,
  itemId,
  children,
}: {
  open: boolean;
  onToggle: () => void;
  /** Rendered only while open. */
  details: ReactNode;
  /** A control before the chevron, such as a switch. It sits beside the row's button, because buttons
   * can't nest; plain text here lets clicks through to the row. */
  trailing?: ReactNode;
  /** Set as `data-row-id` on the row's button, so a list can move focus between its rows. */
  itemId?: string;
  /** The row's cells. */
  children: ReactNode;
}) {
  const id = useId();
  const chevron = (
    <Icon
      name="chev-r"
      size={14}
      className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
    />
  );
  return (
    <div className={`border-t border-line ${open ? "bg-surface-sunk" : ""}`}>
      <div className="relative flex items-center transition-colors duration-[120ms] hover:bg-surface-sunk">
        <button
          type="button"
          data-row-id={itemId}
          aria-expanded={open}
          aria-controls={open ? id : undefined}
          onClick={onToggle}
          // With a trailing control the button's click area is stretched over the whole row, under the control.
          className={`flex min-h-10.5 min-w-0 flex-1 cursor-pointer items-center gap-4 px-2 py-2 text-left outline-none focus-visible:shadow-focus ${
            trailing ? "before:absolute before:inset-0" : ""
          }`}
        >
          <span className="min-w-0 flex-1">{children}</span>
          {!trailing && chevron}
        </button>
        {trailing && (
          <span className="pointer-events-none relative flex shrink-0 items-center gap-3.5 pr-2 [&_button]:pointer-events-auto">
            {trailing}
            {chevron}
          </span>
        )}
      </div>
      {open && (
        <div id={id} className="flex flex-col gap-1.5 pt-1 pr-2 pb-3.5 pl-9 text-[12px] text-text-secondary">
          {details}
        </div>
      )}
    </div>
  );
}
