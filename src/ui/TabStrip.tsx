// TabStrip (COMPONENTS.md "TabStrip"): a row of closable tabs, as in the artifacts panel
// header. Arrow keys move between tabs, Delete closes the focused one, middle-click closes.
import { useEffect, useRef, type KeyboardEvent, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";

export interface TabItem {
  id: string;
  label: string;
  icon?: IconName;
  /** Short mono text after the label, such as a version ("v3"). */
  meta?: string;
  /** Full text for the tooltip (a path). */
  title?: string;
  /** A dot before the label: unsaved edits or new agent changes. */
  marker?: ReactNode;
  /** False for a tab that always stays, such as the side panel's "All files". */
  closable?: boolean;
}

export function TabStrip({
  tabs,
  activeId,
  onSelect,
  onClose,
  "aria-label": ariaLabel,
}: {
  tabs: TabItem[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onClose?: (id: string) => void;
  "aria-label": string;
}) {
  const refs = useRef(new Map<string, HTMLButtonElement>());
  // Keep the active tab in view when the row overflows.
  useEffect(() => {
    if (activeId) refs.current.get(activeId)?.scrollIntoView({ block: "nearest", inline: "nearest" });
  }, [activeId]);
  const focusAt = (i: number) => {
    const t = tabs[(i + tabs.length) % tabs.length];
    if (!t) return;
    onSelect(t.id);
    refs.current.get(t.id)?.focus();
  };
  const onKey = (e: KeyboardEvent, i: number, id: string) => {
    if (e.key === "ArrowRight") focusAt(i + 1);
    else if (e.key === "ArrowLeft") focusAt(i - 1);
    else if (e.key === "Home") focusAt(0);
    else if (e.key === "End") focusAt(tabs.length - 1);
    else if (e.key === "Delete" && onClose && tabs[i].closable !== false) onClose(id);
    else return;
    e.preventDefault();
  };
  return (
    <div role="tablist" aria-label={ariaLabel} className="flex min-w-0 flex-1 items-stretch overflow-x-auto">
      {tabs.map((t, i) => {
        const on = t.id === activeId;
        return (
          <div
            key={t.id}
            className={`group flex max-w-[220px] min-w-[96px] shrink-0 items-center border-r border-b-2 border-r-line text-[12px] transition-colors duration-[120ms] ${
              on
                ? "border-b-accent bg-surface-card text-text"
                : "border-b-transparent text-text-muted hover:bg-surface-raised"
            }`}
          >
            <button
              ref={(el) => {
                if (el) refs.current.set(t.id, el);
                else refs.current.delete(t.id);
              }}
              type="button"
              role="tab"
              aria-selected={on}
              tabIndex={on ? 0 : -1}
              title={t.title ?? t.label}
              onClick={() => onSelect(t.id)}
              onAuxClick={(e) => {
                if (e.button === 1 && onClose && t.closable !== false) onClose(t.id);
              }}
              onKeyDown={(e) => onKey(e, i, t.id)}
              className="flex h-full min-w-0 flex-1 items-center gap-2 pr-1 pl-3"
            >
              {t.icon && <Icon name={t.icon} size={13} className="shrink-0 text-text-tertiary" />}
              {t.marker}
              <span className="truncate">{t.label}</span>
              {t.meta && <span className="shrink-0 font-mono text-[11px] text-text-tertiary">{t.meta}</span>}
            </button>
            {onClose && t.closable !== false && (
              <button
                type="button"
                tabIndex={-1}
                aria-label={`Close ${t.label}`}
                onClick={() => onClose(t.id)}
                className={`mr-1.5 flex size-5 shrink-0 items-center justify-center rounded-sm text-text-tertiary hover:bg-line-strong hover:text-text ${
                  on ? "" : "opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
                }`}
              >
                <Icon name="x" size={11} />
              </button>
            )}
          </div>
        );
      })}
    </div>
  );
}
