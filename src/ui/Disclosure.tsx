// Disclosure (COMPONENTS.md "Disclosure"): a section that shows as one summary row and opens in
// place to its full content. Used by the context panel (App, T-053) so its sections stay one
// line each until the owner opens them. The open state is kept per `id` in localStorage.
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
 * sits at the end of the title line. When `attention` turns true the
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
  children: ReactNode;
}) {
  const [open, setOpen] = useState(() => readOpen(id, defaultOpen));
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
        aria-expanded={open}
        aria-controls={bodyId}
        onClick={toggle}
        className="flex w-full items-center gap-2.5 rounded-lg px-3 py-2.5 text-left transition-colors duration-[120ms] hover:bg-surface-raised"
      >
        <span className="flex w-4 shrink-0 justify-center text-text-tertiary">
          {lead ?? (icon && <Icon name={icon} size={16} />)}
        </span>
        {stacked ? (
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="flex min-w-0 items-center gap-2">
              <span className="min-w-0 flex-1 truncate text-text">{title}</span>
              {status && <span className="shrink-0">{status}</span>}
            </span>
            {summary && <span className="truncate text-[12px] text-text-muted">{summary}</span>}
          </span>
        ) : (
          <>
            <span className="min-w-0 flex-1 truncate text-text">{title}</span>
            {status && <span className="shrink-0">{status}</span>}
            {summary && <span className="shrink-0 text-[12px] text-text-muted tabular-nums">{summary}</span>}
          </>
        )}
        <Icon
          name="chev-r"
          size={12}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      <div id={bodyId} hidden={!open} className="flex flex-col gap-3 px-3 pt-1 pb-3">
        {open && children}
      </div>
    </section>
  );
}
