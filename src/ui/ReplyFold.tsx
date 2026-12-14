// ReplyFold (COMPONENTS.md "Reply fold", T-097): everything an agent did on the way to its answer,
// folded into one row per reply. Closed by default, opens in place; while the reply runs it is open
// with a live status row. Muted, set off by a rule, never the serif voice, so it never reads as the
// answer. A reply with nothing to open (only a "Worked for" line) shows the row without a chevron.
import { useEffect, useId, useState, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { Spinner } from "./Spinner";
import { formatElapsed } from "../lib/format";

export type FoldItem =
  { kind: "thought"; text: string; seconds: number | null; live: boolean } | { kind: "update"; text: string };

export function ReplyFold({
  title,
  items,
  running = false,
  activity,
  extra,
}: {
  /** The closed row's text: "Worked for 3m 12s · Thought 11s · 3 updates". */
  title: string;
  items: FoldItem[];
  /** The reply is being written: the fold is open and shows a status row. */
  running?: boolean;
  /** What the agent is doing now ("Reading ChatView.tsx"), for the status row. */
  activity?: { icon: IconName; text: string } | null;
  /** More rows at the end of the body, such as the decided approvals. */
  extra?: ReactNode;
}) {
  const [manual, setManual] = useState<boolean | null>(null);
  const bodyId = useId();
  // The owner's choice holds for this run only: when the run ends the row closes again.
  useEffect(() => setManual(null), [running]);
  const hasBody = items.length > 0 || running || extra != null;
  const open = hasBody && (manual ?? running);
  const newest = [...items].reverse().find((i) => i.kind === "thought" && i.live);
  const header = running ? (
    <span className="flex items-center gap-2">
      <Spinner />
      <span role="status">{newest ? "Thinking…" : (activity?.text ?? "Working…")}</span>
    </span>
  ) : (
    <span className="flex min-w-0 items-center gap-2">
      <Icon name="check" size={12} className="shrink-0" />
      <span className="min-w-0 truncate">{title || "Worked"}</span>
    </span>
  );
  return (
    <div className="flex max-w-[680px] flex-col gap-1.5 font-sans">
      {hasBody && !running ? (
        <button
          type="button"
          onClick={() => setManual(!open)}
          aria-expanded={open}
          aria-controls={bodyId}
          className="flex w-fit max-w-full items-center gap-2 rounded-xs text-[12px] text-text-tertiary transition-colors duration-[120ms] hover:text-text-secondary"
        >
          {header}
          <Icon
            name="chev-r"
            size={12}
            className={`shrink-0 transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
          />
        </button>
      ) : (
        <p className="flex w-fit max-w-full items-center text-[12px] text-text-tertiary">{header}</p>
      )}
      <div
        id={bodyId}
        hidden={!open}
        className="ml-[5px] flex flex-col gap-2 border-l border-line-strong pl-3.5 text-[13px] leading-relaxed"
      >
        {open &&
          items.map((it, i) =>
            it.kind === "thought" ? (
              <div key={i} className="flex flex-col gap-0.5">
                {/* A live thought has no label: the status row above already says "Thinking…". */}
                {!it.live && (
                  <span className="flex items-center gap-1.5 text-[12px] text-text-tertiary">
                    <Icon name="sparkle" size={12} />
                    {it.seconds ? `Thought for ${formatElapsed(it.seconds)}` : "Thought"}
                  </span>
                )}
                <div
                  className={`whitespace-pre-wrap text-text-muted ${
                    it.live ? "flex max-h-16 flex-col-reverse overflow-hidden" : ""
                  }`}
                >
                  <div>{it.text.trim()}</div>
                </div>
              </div>
            ) : (
              <p key={i} className="m-0 text-[13px] whitespace-pre-wrap text-text-secondary">
                {it.text.trim()}
              </p>
            ),
          )}
        {open && extra}
      </div>
    </div>
  );
}
