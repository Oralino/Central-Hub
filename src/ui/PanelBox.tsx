// PanelBox (COMPONENTS.md "PanelBox", T-151): one section of the side panel's Overview. An outlined box
// with no fill, folded and opened by its title; folded, it is one line whose `meta` still says what
// matters. Inside go PanelBlocks, split by hairlines. No box goes in a box.
import { useId, useState, type ReactNode } from "react";
import { Icon } from "./icons";

function readFolded(key: string): boolean {
  try {
    return localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}

export function PanelBox({
  title,
  meta,
  action,
  storageKey,
  children,
}: {
  title: string;
  /** A few words at the end of the title line, shown folded or not. */
  meta?: ReactNode;
  /** One small button beside the title, outside the fold button. */
  action?: ReactNode;
  /** The localStorage key that remembers whether the owner folded it ("1"). */
  storageKey: string;
  children?: ReactNode;
}) {
  const [folded, setFolded] = useState(() => readFolded(storageKey));
  const bodyId = useId();
  const toggle = () => {
    setFolded(!folded);
    try {
      localStorage.setItem(storageKey, folded ? "0" : "1");
    } catch {
      // Storage can be unavailable; the fold still works for this session.
    }
  };
  return (
    <section aria-label={title} className="rounded-lg border border-line px-3.5">
      <div className="flex min-h-10 items-center gap-1">
        <h3 className="flex min-w-0 flex-1">
          <button
            type="button"
            aria-expanded={!folded}
            aria-controls={folded ? undefined : bodyId}
            onClick={toggle}
            className="flex min-h-10 min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md text-left text-text-secondary outline-none hover:text-text focus-visible:shadow-focus"
          >
            <span className="shrink-0">{title}</span>
            <span className="flex min-w-0 flex-1 items-center justify-end gap-1.5 truncate text-[12px] font-normal text-text-muted tabular-nums">
              {meta}
            </span>
            <Icon
              name="chev-r"
              size={12}
              className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${folded ? "" : "rotate-90"}`}
            />
          </button>
        </h3>
        {action}
      </div>
      {!folded && (
        <div id={bodyId} className="divide-y divide-line">
          {children}
        </div>
      )}
    </section>
  );
}

/** One part of a PanelBox: an optional small title with something at its end, then the content. */
export function PanelBlock({ title, trail, children }: { title?: ReactNode; trail?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex flex-col gap-2 py-3.5 first:pt-1">
      {title && (
        <div className="flex min-w-0 items-center gap-2 text-[12px] text-text-secondary">
          <span className="min-w-0 flex-1 truncate">{title}</span>
          {trail}
        </div>
      )}
      {children}
    </div>
  );
}
