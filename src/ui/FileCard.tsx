// FileCard (COMPONENTS.md "FileCard", T-089): one file a reply mentions, as a card with its type
// tile, name, a line of detail and the action. A file that can't be opened is a dashed card with
// the reason in plain words.
import type { ReactNode } from "react";

export function FileCard({
  name,
  detail,
  tile,
  action,
  missing = false,
  onClick,
  title,
}: {
  name: string;
  /** Folder, size and so on; for a missing file, the reason. */
  detail: ReactNode;
  /** Two to four letters of the type ("TS", "PDF"); "?" for a file that can't be opened. */
  tile: string;
  /** Words on the right: "Open", "View", "Find". */
  action?: string;
  missing?: boolean;
  onClick?: () => void;
  title?: string;
}) {
  const body = (
    <>
      <span
        aria-hidden
        className={`flex size-8 shrink-0 items-center justify-center rounded-md bg-surface-raised font-mono text-[10px] font-semibold ${missing ? "text-warning" : "text-text-secondary"}`}
      >
        {tile}
      </span>
      <span className="flex min-w-0 flex-1 flex-col text-left">
        <span className="truncate font-sans text-[14px] font-medium text-text">{name}</span>
        <span className="truncate font-sans text-[12px] text-text-muted">{detail}</span>
      </span>
      {action && (
        <span className="flex shrink-0 items-center gap-0.5 font-sans text-[13px] text-text-muted group-hover:text-text">
          {action}
          <span aria-hidden>›</span>
        </span>
      )}
    </>
  );
  const box = `group flex w-full max-w-xl items-center gap-3 rounded-lg border bg-surface-card px-3 py-2 ${missing ? "border-dashed border-line-strong" : "border-line"}`;
  if (!onClick) return <div className={box}>{body}</div>;
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      className={`${box} transition-colors duration-[120ms] hover:border-line-strong hover:bg-surface-raised`}
    >
      {body}
    </button>
  );
}
