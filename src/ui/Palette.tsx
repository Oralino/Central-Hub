// Palette (COMPONENTS.md "Palette"): a search box over a grouped list of results, opened from
// the keyboard. Type to search, Up and Down move, Enter opens the highlighted row, Esc closes.
// The parent owns the query and the results; the palette only shows and navigates them.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Icon } from "./icons";
import { useFocusTrap } from "./useFocusTrap";

export interface PaletteItem {
  id: string;
  title: string;
  /** The line under the title (a path, a snippet, an age). */
  detail?: ReactNode;
}

export interface PaletteGroup {
  label: string;
  items: PaletteItem[];
}

export function Palette({
  open,
  onClose,
  query,
  onQuery,
  placeholder,
  label,
  groups,
  onPick,
  status,
}: {
  open: boolean;
  onClose: () => void;
  query: string;
  onQuery: (q: string) => void;
  placeholder: string;
  /** Accessible name of the dialog. */
  label: string;
  groups: PaletteGroup[];
  onPick: (id: string) => void;
  /** A line under the list: "Searching…", "No chats match", "Older chats weren't searched". */
  status?: ReactNode;
}) {
  const panel = useRef<HTMLDivElement>(null);
  const listId = useId();
  const [active, setActive] = useState(0);
  const flat = groups.flatMap((g) => g.items);
  useFocusTrap(open, panel, onClose);
  // A new result list starts at its first row.
  const firstId = flat[0]?.id;
  useEffect(() => setActive(0), [firstId, flat.length]);
  useEffect(() => {
    panel.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [active, flat.length]);
  if (!open) return null;
  let index = -1;
  return createPortal(
    <div
      className="fixed inset-0 z-50 flex justify-center bg-bg/70 p-4 pt-[12vh]"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={panel}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-label={label}
        className="flex h-max max-h-[70vh] w-[560px] max-w-full flex-col overflow-hidden rounded-xl border border-line-strong bg-surface-overlay shadow-overlay outline-none"
      >
        <div className="flex shrink-0 items-center gap-2.5 border-b border-line px-4 py-3.5">
          <Icon name="search" size={14} className="shrink-0 text-text-muted" />
          <input
            data-autofocus
            autoFocus
            value={query}
            onChange={(e) => onQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown" || e.key === "ArrowUp") {
                e.preventDefault();
                if (flat.length > 0)
                  setActive((a) => (a + (e.key === "ArrowDown" ? 1 : -1) + flat.length) % flat.length);
              } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault();
                const item = flat[active];
                if (item) onPick(item.id);
              }
            }}
            role="combobox"
            aria-expanded
            aria-controls={listId}
            aria-activedescendant={flat[active] ? `${listId}-${flat[active].id}` : undefined}
            aria-label={placeholder}
            placeholder={placeholder}
            spellCheck={false}
            className="min-w-0 flex-1 bg-transparent text-[14px] text-text outline-none placeholder:text-text-muted focus-visible:shadow-none!"
          />
        </div>
        <div id={listId} role="listbox" aria-label={label} className="min-h-0 flex-1 overflow-y-auto pb-2">
          {groups
            .filter((g) => g.items.length > 0)
            .map((g) => (
              <div key={g.label} role="group" aria-label={g.label}>
                <div className="px-4 pt-2.5 pb-1 text-[11px] text-text-muted">{g.label}</div>
                {g.items.map((item) => {
                  index += 1;
                  const mine = index;
                  const selected = mine === active;
                  return (
                    <div
                      key={item.id}
                      id={`${listId}-${item.id}`}
                      role="option"
                      aria-selected={selected}
                      onMouseMove={() => setActive(mine)}
                      onMouseDown={(e) => e.preventDefault()}
                      onClick={() => onPick(item.id)}
                      className={`mx-2 cursor-pointer rounded-lg px-2.5 py-2 ${selected ? "bg-surface-raised" : ""}`}
                    >
                      <div className="truncate text-[13px] font-medium text-text">{item.title}</div>
                      {item.detail && <div className="truncate text-[12px] text-text-muted">{item.detail}</div>}
                    </div>
                  );
                })}
              </div>
            ))}
          {status && (
            <div className="px-4 py-2.5 text-[12px] text-text-muted" role="status" aria-live="polite">
              {status}
            </div>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
