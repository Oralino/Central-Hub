// Disclosure (COMPONENTS.md "Disclosure"): a section that shows as one summary row and opens in
// place to its full content. Used by the context panel (App, T-053) so its sections stay one
// line each until the owner opens them. The open state is kept per `id` in localStorage.
// With `onActivate` the row is a button that opens something else (a dialog) and has no body.
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";

const KEY = "hub.disclosure.";

function readOpen(id: string, fallback: boolean): boolean {
  try {
    const v = localStorage.getItem(KEY + id);
    return v === null ? fallback : v === "1";
  } catch {
    return fallback;
  }
}

/**
 * `summary` is the short value shown at the end of the row (or under the title when `stacked`);
 * `lead` replaces the icon with a small mark such as a ring; `status` (a StatusDot with its word)
 * sits just before the chevron. `onActivate` makes the row open something else, such as a dialog,
 * instead of expanding: it has no body and keeps its chevron pointing right. When `attention` turns true the
 * section opens by itself (for example context over 75%), and the owner can still close it.
 */
export function Disclosure({
  id,
  title,
  icon,
  lead,
  summary,
  status,
  stacked = false,
  attention = false,
  defaultOpen = false,
  onActivate,
  children,
}: {
  id: string;
  title: string;
  icon?: IconName;
  lead?: ReactNode;
  summary?: ReactNode;
  status?: ReactNode;
  stacked?: boolean;
  attention?: boolean;
  defaultOpen?: boolean;
  /** Replaces expanding: the row opens something else (a dialog). Then there is no body. */
  onActivate?: () => void;
  children?: ReactNode;
}) {
  const [openState, setOpen] = useState(() => readOpen(id, defaultOpen));
  const open = !onActivate && openState;
  const bodyId = useId();
  const wasAttention = useRef(attention);

  useEffect(() => {
    if (attention && !wasAttention.current) setOpen(true);
    wasAttention.current = attention;
  }, [attention]);

  const toggle = () => {
    setOpen((o) => {
      try {
        localStorage.setItem(KEY + id, o ? "0" : "1");
      } catch {
        // Storage can be unavailable; the row still works for this session.
      }
      return !o;
    });
  };

  return (
    <section aria-label={title} className="rounded-lg border border-line bg-surface-card">
      <button
        type="button"
        aria-expanded={onActivate ? undefined : open}
        aria-haspopup={onActivate ? "dialog" : undefined}
        aria-controls={onActivate ? undefined : bodyId}
        onClick={onActivate ?? toggle}
        className={`flex w-full cursor-pointer items-center gap-2.5 px-3 py-2.5 text-left transition-colors duration-[120ms] hover:bg-surface-raised ${open ? "rounded-t-lg" : "rounded-lg"}`}
      >
        <span className="flex w-4 shrink-0 justify-center text-text-tertiary">
          {lead ?? (icon && <Icon name={icon} size={16} />)}
        </span>
        {stacked ? (
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="truncate text-text">{title}</span>
            {summary && <span className="truncate text-[12px] text-text-muted">{summary}</span>}
          </span>
        ) : (
          <>
            <span className="min-w-0 flex-1 truncate text-text">{title}</span>
            {summary && <span className="shrink-0 text-[12px] text-text-muted tabular-nums">{summary}</span>}
          </>
        )}
        {status && <span className="flex shrink-0 items-center">{status}</span>}
        <Icon
          name="chev-r"
          size={12}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      {!onActivate && (
        <div id={bodyId} hidden={!open} className="flex flex-col gap-2 rounded-b-lg bg-surface-sunk px-3 pt-2 pb-3">
          {open && children}
        </div>
      )}
    </section>
  );
}
