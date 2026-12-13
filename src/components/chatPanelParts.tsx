import { useState, type ReactNode } from "react";
import { Button, Dialog, Segmented, inputClass } from "../ui";

/** One file in a list: a status dot (or none), a name, a faint line under it, and a value. */
export interface PanelItem {
  key: string;
  dot: string | null;
  dotLabel?: string;
  title: string;
  sub: string;
  right: ReactNode;
  /** What the filter choices match on (for example "changed", "new", "deleted"). */
  kind?: string;
}

/** Files the agent wrote or edited, newest first, from the tool steps of the live run. */
export const WRITERS = new Set(["Write", "Edit", "MultiEdit", "NotebookEdit"]);

export function splitPath(path: string): { dir: string; name: string } {
  const norm = path.replace(/\\/g, "/");
  const i = norm.lastIndexOf("/");
  return i < 0 ? { dir: "(project root)", name: norm } : { dir: norm.slice(0, i), name: norm.slice(i + 1) };
}

export function ago(ms: number | null, now: number): string {
  if (ms === null) return "";
  const m = Math.max(0, Math.round((now - ms) / 60000));
  return m < 1 ? "just now" : m < 60 ? `${m} min` : `${Math.round(m / 60)} h`;
}

function ItemRow({ item }: { item: PanelItem }) {
  return (
    <li className="flex min-h-10 items-center gap-3 rounded-md px-2 py-1 hover:bg-surface-raised">
      {item.dot ? (
        <span
          role="img"
          aria-label={item.dotLabel}
          title={item.dotLabel}
          className={`size-2 shrink-0 rounded-full ${item.dot}`}
        />
      ) : null}
      <span className="flex min-w-0 flex-1 flex-col leading-4">
        <span className="truncate text-[13px] font-medium text-text" title={item.title}>
          {item.title}
        </span>
        <span className="truncate font-mono text-[11px] text-text-muted" title={item.sub}>
          {item.sub}
        </span>
      </span>
      <span className="shrink-0 text-right font-mono text-[11px]">{item.right}</span>
    </li>
  );
}

/** The whole list in a dialog ("Show all" and the Changes row open it). */
export function ItemsDialog({
  open,
  onClose,
  title,
  description,
  items,
  note,
  filters,
}: {
  open: boolean;
  onClose: () => void;
  title: string;
  description?: string;
  items: PanelItem[];
  note?: string;
  /** Adds a search box and these choices above the list; an item shows when its `kind` is picked. */
  filters?: { value: string; label: string }[];
}) {
  const [query, setQuery] = useState("");
  const [kind, setKind] = useState("all");
  const q = query.trim().toLowerCase();
  const shown = filters
    ? items.filter(
        (i) => (kind === "all" || i.kind === kind) && (!q || `${i.title} ${i.sub}`.toLowerCase().includes(q)),
      )
    : items;
  return (
    <Dialog
      open={open}
      onClose={onClose}
      title={title}
      description={description}
      size="lg"
      footer={
        <Button size="sm" onClick={onClose}>
          Close
        </Button>
      }
    >
      {filters && (
        <div className="mb-3 flex items-center gap-2">
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Filter by name or folder"
            aria-label="Filter by name or folder"
            className={`min-w-0 flex-1 ${inputClass()}`}
          />
          <Segmented
            aria-label="Show"
            value={kind}
            onChange={setKind}
            options={[{ value: "all", label: "All" }, ...filters]}
          />
        </div>
      )}
      {shown.length === 0 ? (
        <p className="px-2 py-3 text-[12px] text-text-muted">Nothing matches.</p>
      ) : (
        <ul className="flex flex-col">
          {shown.map((item) => (
            <ItemRow key={item.key} item={item} />
          ))}
        </ul>
      )}
      {note && <p className="px-2 pt-2 text-[12px] text-text-muted">{note}</p>}
    </Dialog>
  );
}
