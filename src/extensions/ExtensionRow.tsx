// One row of the extensions list plus its "…" action menu. Rendered by ExtensionsView; the
// row is a button, the menu a sibling button (buttons cannot nest).
import { useEffect, useRef, useState } from "react";
import type { Extension } from "./api";
import { Highlight, KindIcon, SourceChip, StatusDot } from "./ui";
import { Icon } from "../ui";

export type RowAction = "edit" | "toggle" | "reveal" | "remove";

export default function ExtensionRow({
  ext,
  q,
  selected,
  onSelect,
  onAction,
}: {
  ext: Extension;
  q: string;
  selected: boolean;
  onSelect: () => void;
  onAction: (a: RowAction) => void;
}) {
  const hasMenu = ext.canEdit || ext.canToggle || ext.canReveal || ext.canRemove;
  return (
    <div className={`relative flex items-center border-b border-line ${selected ? "bg-surface-raised" : "hover:bg-surface-raised"}`}>
      <button
        data-row
        onClick={onSelect}
        aria-current={selected ? "true" : undefined}
        className="flex min-w-0 flex-1 items-center gap-2 px-3 py-2 text-left"
      >
        <KindIcon kind={ext.kind} />
        <span className="min-w-0 flex-1">
          <span className="flex items-baseline gap-1.5">
            <span className="truncate text-text">
              <Highlight text={ext.name} q={q} />
            </span>
            {ext.parent && <span className="shrink-0 text-[11px] text-text-muted">in {ext.parent}</span>}
          </span>
          {ext.description && (
            <span className="block truncate text-text-secondary">
              <Highlight text={ext.description} q={q} />
            </span>
          )}
        </span>
        <SourceChip tool={ext.tool} />
        <span className="w-9 shrink-0">
          <StatusDot enabled={ext.enabled} />
        </span>
      </button>
      {hasMenu ? <RowMenu ext={ext} onAction={onAction} /> : <span className="w-8 shrink-0" />}
    </div>
  );
}

// Popover menu; opens upward when little room is left below the button.
function RowMenu({ ext, onAction }: { ext: Extension; onAction: (a: RowAction) => void }) {
  const [open, setOpen] = useState(false);
  const [up, setUp] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => {
      if (!wrap.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", away);
    return () => document.removeEventListener("mousedown", away);
  }, [open]);

  const item = "block w-full px-3 py-1.5 text-left hover:bg-surface-raised";
  const pick = (a: RowAction) => {
    setOpen(false);
    onAction(a);
  };

  return (
    <div
      ref={wrap}
      className="relative shrink-0 pr-1.5"
      onKeyDown={(e) => {
        if (e.key === "Escape" && open) {
          e.stopPropagation();
          setOpen(false);
        }
      }}
    >
      <button
        aria-label={`More actions for ${ext.name}`}
        aria-haspopup="menu"
        aria-expanded={open}
        className="rounded-md p-1 text-text-secondary hover:bg-surface-raised"
        onClick={(e) => {
          const r = e.currentTarget.getBoundingClientRect();
          setUp(window.innerHeight - r.bottom < 170);
          setOpen((o) => !o);
        }}
      >
        <Icon name="more" size={16} />
      </button>
      {open && (
        <div
          role="menu"
          className={`absolute right-1.5 z-20 w-40 overflow-hidden rounded-lg border border-line-strong bg-surface-overlay py-1 shadow-overlay ${up ? "bottom-full" : "top-full"}`}
        >
          {ext.canEdit && (
            <button role="menuitem" className={item} onClick={() => pick("edit")}>
              Edit
            </button>
          )}
          {ext.canToggle && (
            <button role="menuitem" className={item} onClick={() => pick("toggle")}>
              {ext.enabled ? "Turn off" : "Turn on"}
            </button>
          )}
          {ext.canReveal && (
            <button role="menuitem" className={item} onClick={() => pick("reveal")}>
              Show in folder
            </button>
          )}
          {ext.canRemove && (
            <button role="menuitem" className={`${item} text-danger`} onClick={() => pick("remove")}>
              Remove
            </button>
          )}
        </div>
      )}
    </div>
  );
}
