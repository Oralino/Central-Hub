// SelectRow (COMPONENTS.md "SelectRow"): a hairline-separated row that opens a detail panel beside
// the list, mirroring ExpandRow without nesting interactive controls. Used by API providers.
import type { ReactNode } from "react";
import { Icon } from "./icons";

/**
 * Full-width selectable row between hairlines, with an optional trailing control (switch or button)
 * that sits beside the row's stretched click area so buttons never nest.
 */
export function SelectRow({
  selected = false,
  onSelect,
  trailing,
  itemId,
  label,
  children,
}: {
  selected?: boolean;
  onSelect: () => void;
  /** A control before the chevron, such as a switch or action button. */
  trailing?: ReactNode;
  /** Set as `data-row-id` on the row's button so lists can move focus between rows. */
  itemId?: string;
  /** Accessible name for the row trigger when the row's cells alone aren't concise enough. */
  label?: string;
  children: ReactNode;
}) {
  const chevron = <Icon name="chev-r" size={13} className="shrink-0 text-text-muted" />;
  return (
    <div className="border-t border-line">
      <div
        className={`relative flex items-center rounded-md transition-colors duration-150 ${
          selected ? "bg-surface-raised" : "hover:bg-surface-sunk"
        }`}
      >
        <button
          type="button"
          data-row-id={itemId}
          aria-current={selected ? "true" : undefined}
          aria-label={label}
          onClick={onSelect}
          className={`flex min-h-11 min-w-0 flex-1 cursor-pointer items-center gap-3 rounded-md px-2 py-2 text-left outline-none focus-visible:shadow-focus ${
            trailing ? "before:absolute before:inset-0" : ""
          }`}
        >
          <span className="min-w-0 flex-1">{children}</span>
          {!trailing && chevron}
        </button>
        {trailing && (
          <span className="pointer-events-none relative flex shrink-0 items-center gap-3 pr-2 [&_button]:pointer-events-auto">
            {trailing}
            {chevron}
          </span>
        )}
      </div>
    </div>
  );
}
