// ChromeTabs (COMPONENTS.md "ChromeTabs", T-077): the side panel's tab strip, drawn like a browser's.
// The selected tab is lighter with curved shoulders that flow into the row below; the others sit
// flat on the strip with thin dividers. Tabs share the room: wide when few, shrinking together as
// more open, the selected one never below a readable width. Arrow keys move, Delete closes,
// middle-click closes.
import { type KeyboardEvent, useEffect, useRef, useState } from "react";
import { Icon, type IconName } from "./icons";

export interface ChromeTab {
  id: string;
  label: string;
  icon: IconName;
  /** Full text for the tooltip (a path). */
  title?: string;
}

export const TAB_MAX = 190;
export const TAB_MIN = 30;
/** A tab narrower than this shows only its icon, and only the selected one keeps its close button. */
export const TAB_NARROW = 100;
const TAB_SELECTED_MIN = 96;

/**
 * Width of each tab in a strip with `room` pixels for them: up to TAB_MAX when there are few, and
 * shrinking together (down to TAB_MIN) as more open. The selected tab keeps at least a title's
 * worth, so it stays readable.
 */
export function tabWidths(count: number, selected: number, room: number): number[] {
  if (count === 0) return [];
  const even = Math.min(TAB_MAX, Math.max(TAB_MIN, Math.floor(room / count)));
  if (count === 1 || even >= TAB_SELECTED_MIN) return Array<number>(count).fill(even);
  const rest = Math.min(TAB_MAX, Math.max(TAB_MIN, Math.floor((room - TAB_SELECTED_MIN) / (count - 1))));
  return Array.from({ length: count }, (_, i) => (i === selected ? TAB_SELECTED_MIN : rest));
}

/** The tabs only: put it in a flex row that is `items-end` on a `bg-surface-sunk` strip, and give it
 * `room` (the strip's width minus what sits beside the tabs). */
export function ChromeTabs({
  tabs,
  activeId,
  onSelect,
  onClose,
  room,
  "aria-label": ariaLabel,
}: {
  tabs: ChromeTab[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onClose: (id: string) => void;
  room: number;
  "aria-label": string;
}) {
  const widths = tabWidths(
    tabs.length,
    tabs.findIndex((t) => t.id === activeId),
    room,
  );
  const list = useRef<HTMLDivElement>(null);
  const [focusId, setFocusId] = useState<string | null>(null);
  useEffect(() => {
    if (!focusId) return;
    list.current?.querySelector<HTMLButtonElement>(`[data-tab-id="${CSS.escape(focusId)}"]`)?.focus();
    setFocusId(null);
  }, [focusId]);

  function onKey(e: KeyboardEvent<HTMLButtonElement>, i: number) {
    const move = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (move) {
      e.preventDefault();
      const next = tabs[(i + move + tabs.length) % tabs.length];
      onSelect(next.id);
      setFocusId(next.id);
    } else if (e.key === "Delete") {
      e.preventDefault();
      onClose(tabs[i].id);
    }
  }

  return (
    <div ref={list} role="tablist" aria-label={ariaLabel} className="flex min-w-0 items-end overflow-x-clip">
      {tabs.map((t, i) => {
        const on = t.id === activeId;
        return (
          <div
            key={t.id}
            className="sp-tab"
            data-on={on}
            title={t.title ?? t.label}
            style={{ width: widths[i] }}
            onAuxClick={(e) => {
              if (e.button === 1) onClose(t.id);
            }}
          >
            <button
              type="button"
              role="tab"
              data-tab-id={t.id}
              aria-selected={on}
              tabIndex={on || (!activeId && i === 0) ? 0 : -1}
              onClick={() => onSelect(t.id)}
              onKeyDown={(e) => onKey(e, i)}
              className="flex min-w-0 flex-1 items-center gap-2 text-left"
            >
              <Icon name={t.icon} size={14} className="shrink-0" />
              <span className="truncate">{t.label}</span>
            </button>
            {(on || widths[i] >= TAB_NARROW) && (
              <button
                type="button"
                aria-label={`Close ${t.label}`}
                onClick={() => onClose(t.id)}
                className="grid size-5 shrink-0 place-items-center rounded-full opacity-70 hover:bg-surface-raised hover:opacity-100"
              >
                <Icon name="x" size={10} />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
