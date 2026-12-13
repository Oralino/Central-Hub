// Suggest (COMPONENTS.md "Suggest"): the pop-up list above the composer for `/` commands and
// `@` files. Unlike Menu it never takes focus: the owner keeps typing in the text box, the
// parent moves `activeId` with the arrow keys and picks with Enter or Tab.
import { useEffect, useRef, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";

export type SuggestItem = {
  id: string;
  label: string;
  /** Short text at the end of the row: a description, a source or an age. */
  hint?: ReactNode;
  icon?: IconName;
  /** Labels that are machine text (paths) use the mono font. */
  mono?: boolean;
};

export type SuggestGroup = { label: string; items: SuggestItem[] };

export function Suggest({
  label,
  groups,
  activeId,
  onPick,
  onActive,
  note,
}: {
  /** Accessible name of the list. */
  label: string;
  groups: SuggestGroup[];
  activeId: string | null;
  onPick: (id: string) => void;
  onActive?: (id: string) => void;
  /** A line under the list, such as "Showing the newest 4000 files". */
  note?: ReactNode;
}) {
  const activeRef = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    activeRef.current?.scrollIntoView({ block: "nearest" });
  }, [activeId]);
  return (
    <div
      role="listbox"
      aria-label={label}
      // Keeps the text box focused when a row is clicked.
      onMouseDown={(e) => e.preventDefault()}
      className="absolute bottom-full left-0 z-30 mb-2 max-h-[300px] w-[420px] max-w-full overflow-y-auto rounded-xl border border-line-strong bg-surface-overlay p-1.5 shadow-overlay"
    >
      {groups.map((g) => (
        <div key={g.label} role="group" aria-label={g.label}>
          <p className="px-2.5 pt-2 pb-1 text-[11px] text-text-muted">{g.label}</p>
          {g.items.map((item) => {
            const active = item.id === activeId;
            return (
              <div
                key={item.id}
                ref={active ? activeRef : undefined}
                role="option"
                aria-selected={active}
                onClick={() => onPick(item.id)}
                onMouseMove={() => !active && onActive?.(item.id)}
                className={`flex h-[30px] cursor-pointer items-center gap-2 rounded-md px-2.5 text-[13px] ${
                  active ? "bg-line-strong text-text" : "text-text-secondary"
                }`}
              >
                {item.icon && <Icon name={item.icon} size={14} className="shrink-0" />}
                <span className={`min-w-0 truncate font-medium ${item.mono ? "font-mono text-[12px]" : ""}`}>
                  {item.label}
                </span>
                <span className="min-w-0 flex-1" />
                {item.hint && (
                  <span className="max-w-[60%] shrink-0 truncate text-[11px] text-text-muted">{item.hint}</span>
                )}
              </div>
            );
          })}
        </div>
      ))}
      {note && <p className="px-2.5 pt-1.5 pb-1 text-[11px] text-text-muted">{note}</p>}
    </div>
  );
}
