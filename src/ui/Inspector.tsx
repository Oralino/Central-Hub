// LedgerRow (COMPONENTS.md "LedgerRow", T-080): one line of the chat's side panel. Boxes are for
// the few things that earn one (the Context card, a live control); every other row is a line
// split from the next by a hairline, and opens in place behind a thin rule. No cards inside
// cards, no shadows.
import { useId, useState, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";

function readOpen(key?: string): boolean | null {
  if (!key) return null;
  try {
    const v = localStorage.getItem(key);
    return v === null ? null : v === "1";
  } catch {
    return null;
  }
}

/**
 * Icon, label, a short `value`, a hairline above and a chevron. With `children` it opens in place
 * (a thin rule at the left, no card); with `onClick` it is a plain button for what opens in a
 * dialog; with neither it is just a line. `autoOpen` opens it while there is something to watch,
 * until the owner opens or closes it; `storageKey` (a localStorage key) remembers that choice.
 * Pressable lines show a pointer and a hover background that reaches 8px past the text.
 */
export function LedgerRow({
  icon,
  label,
  value,
  onClick,
  autoOpen = false,
  storageKey,
  children,
}: {
  icon: IconName;
  label: string;
  value?: ReactNode;
  onClick?: () => void;
  autoOpen?: boolean;
  storageKey?: string;
  children?: ReactNode;
}) {
  const [manual, setManual] = useState<boolean | null>(() => readOpen(storageKey));
  const bodyId = useId();
  const expandable = !!children;
  const open = expandable && (manual ?? autoOpen);
  const toggle = () => {
    const next = !open;
    setManual(next);
    if (storageKey) {
      try {
        localStorage.setItem(storageKey, next ? "1" : "0");
      } catch {
        // Storage can be unavailable; the row still works for this session.
      }
    }
  };
  const head = (
    <>
      <Icon name={icon} size={16} className="shrink-0 text-text-muted" />
      <span className="min-w-0 flex-1 truncate text-text">{label}</span>
      {value !== undefined && (
        <span className="flex shrink-0 items-center gap-2 text-[12px] text-text-muted tabular-nums">{value}</span>
      )}
      {expandable || onClick ? (
        <Icon
          name="chev-r"
          size={12}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      ) : (
        <span aria-hidden="true" className="w-3 shrink-0" />
      )}
    </>
  );
  const line = "flex min-h-10 w-full items-center gap-3 text-left";
  return (
    <section aria-label={label} className="border-t border-line first:border-t-0">
      {expandable || onClick ? (
        // The wider wrapper lets the hover background reach past the text by 8px on each side.
        <div className="-mx-2">
          <button
            type="button"
            aria-expanded={expandable ? open : undefined}
            aria-controls={expandable ? bodyId : undefined}
            onClick={expandable ? toggle : onClick}
            className={`${line} cursor-pointer rounded-md px-2 transition-colors duration-[120ms] hover:bg-surface-raised`}
          >
            {head}
          </button>
        </div>
      ) : (
        <div className={line}>{head}</div>
      )}
      {open && (
        <div
          id={bodyId}
          className="mb-2.5 ml-7 flex flex-col gap-2 border-l border-line-strong pl-3 text-[12px] text-text-secondary"
        >
          {children}
        </div>
      )}
    </section>
  );
}
