// Tabs (COMPONENTS.md "Tabs"): a row of text tabs with an underline on the chosen one and an
// optional count, for switching the kind of thing a page lists (the Extensions screen, T-103).
// Not TabStrip: those are closable tabs of open documents. Roving focus, Left/Right/Home/End.
import { useRef, type KeyboardEvent } from "react";

export interface TabsItem {
  id: string;
  label: string;
  /** Mono count after the label. */
  count?: number;
}

export function Tabs({
  tabs,
  activeId,
  onSelect,
  panelId,
  "aria-label": ariaLabel,
}: {
  tabs: TabsItem[];
  activeId: string;
  onSelect: (id: string) => void;
  /** Id of the element (role="tabpanel") the tabs control; its aria-labelledby is `${panelId}-${activeId}`. */
  panelId: string;
  "aria-label": string;
}) {
  const refs = useRef(new Map<string, HTMLButtonElement>());
  const move = (i: number) => {
    const t = tabs[(i + tabs.length) % tabs.length];
    if (!t) return;
    onSelect(t.id);
    refs.current.get(t.id)?.focus();
  };
  const onKey = (e: KeyboardEvent, i: number) => {
    if (e.key === "ArrowRight") move(i + 1);
    else if (e.key === "ArrowLeft") move(i - 1);
    else if (e.key === "Home") move(0);
    else if (e.key === "End") move(tabs.length - 1);
    else return;
    e.preventDefault();
  };
  return (
    <div role="tablist" aria-label={ariaLabel} className="flex gap-0.5 overflow-x-auto border-b border-line">
      {tabs.map((t, i) => {
        const on = t.id === activeId;
        return (
          <button
            key={t.id}
            ref={(el) => {
              if (el) refs.current.set(t.id, el);
              else refs.current.delete(t.id);
            }}
            id={`${panelId}-${t.id}`}
            type="button"
            role="tab"
            aria-selected={on}
            aria-controls={panelId}
            tabIndex={on ? 0 : -1}
            onClick={() => onSelect(t.id)}
            onKeyDown={(e) => onKey(e, i)}
            className={`relative flex shrink-0 items-baseline gap-1.5 px-2.5 pt-1.5 pb-2.5 text-[13px] font-medium transition-colors duration-[120ms] after:absolute after:inset-x-1.5 after:-bottom-px after:h-0.5 after:rounded-full ${
              on ? "text-text after:bg-text" : "text-text-tertiary hover:text-text"
            }`}
          >
            {t.label}
            {t.count !== undefined && (
              <span className="font-mono text-[11px] font-normal text-text-muted tabular-nums">{t.count}</span>
            )}
          </button>
        );
      })}
    </div>
  );
}
