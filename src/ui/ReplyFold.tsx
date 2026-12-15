// ReplyFold (COMPONENTS.md "Reply fold", T-097): everything an agent did on the way to its answer,
// folded into one row per reply. Open while the reply runs ("Steps so far"), so the steps can be read as
// they come, and still open once it is done when it is the chat's newest reply (T-116): what the agent did
// stays in view instead of vanishing behind "Worked for". Older replies start closed; any can be opened
// or closed by hand. The thought still being written is left out: the Working row shows it (T-116).
// Muted, set off by a rule, never the serif voice, so it never reads as the answer. A reply with
// nothing to open (only a "Worked for" line) shows the row without a chevron.
import { useEffect, useId, useState, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { Spinner } from "./Spinner";
import { formatElapsed } from "../lib/format";

export type FoldItem =
  | { kind: "thought"; text: string; seconds: number | null; live: boolean }
  | { kind: "update"; text: string }
  /** A tool step (T-116): "Ran npm test", or "Running npm test" with a spinner while it runs. */
  | { kind: "step"; icon: IconName; verb: string; detail: string; running: boolean };

export function ReplyFold({
  title,
  items,
  running = false,
  defaultOpen = false,
  openRequest = 0,
  id,
  extra,
}: {
  /** The closed row's text: "Worked for 3m 12s · Thought 11s · 3 updates". */
  title: string;
  items: FoldItem[];
  /** The reply is being written: the fold is open and shows a status row. */
  running?: boolean;
  /** Open once the reply is done too (the chat's newest reply, T-116). */
  defaultOpen?: boolean;
  /** Opens the fold each time it changes to a new non-zero value ("Steps so far" in the Working row). */
  openRequest?: number;
  id?: string;
  /** More rows at the end of the body, such as the decided approvals. */
  extra?: ReactNode;
}) {
  const [manual, setManual] = useState<boolean | null>(null);
  const bodyId = useId();
  // The owner's choice holds for this run only: when the run ends the row goes back to its default (closed).
  useEffect(() => setManual(null), [running]);
  useEffect(() => {
    if (openRequest) setManual(true);
  }, [openRequest]);
  // The thought still being written is in the Working row; a thought that ended with no text says
  // nothing a step row doesn't (its time still counts in the header) (T-116).
  const shown = items.filter((i) => !(i.kind === "thought" && (i.live || !i.text.trim())));
  const hasBody = shown.length > 0 || extra != null;
  // Open by default while the reply runs and, for the newest reply, after it; the owner can fold it.
  const open = hasBody && (manual ?? (running || defaultOpen));
  const header = running ? (
    <span className="min-w-0 truncate">Steps so far</span>
  ) : (
    <span className="flex min-w-0 items-center gap-2">
      <Icon name="check" size={12} className="shrink-0" />
      <span className="min-w-0 truncate">{title || "Worked"}</span>
    </span>
  );
  return (
    <div id={id} className="flex max-w-[680px] scroll-mt-4 flex-col gap-1.5 font-sans">
      {hasBody ? (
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
          shown.map((it, i) =>
            it.kind === "thought" ? (
              <div key={i} className="flex flex-col gap-0.5">
                <span className="flex items-center gap-1.5 text-[12px] text-text-tertiary">
                  <Icon name="sparkle" size={12} />
                  {it.seconds ? `Thought for ${formatElapsed(it.seconds)}` : "Thought"}
                </span>
                {/* A short thought can end with no summary: then only its label shows. */}
                {it.text.trim() && <div className="whitespace-pre-wrap text-text-muted">{it.text.trim()}</div>}
              </div>
            ) : it.kind === "step" ? (
              <StepRow key={i} step={it} />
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

/** One step in the fold (T-116): icon or spinner, verb, and what it worked on, up to two lines; a
 * longer command opens to all of it. */
function StepRow({ step }: { step: Extract<FoldItem, { kind: "step" }> }) {
  const [open, setOpen] = useState(false);
  const codeId = useId();
  const long = step.detail.includes("\n") || step.detail.length > 160;
  return (
    <div className="flex min-w-0 items-start gap-2 text-[12px] text-text-tertiary">
      <span className="mt-0.5 flex shrink-0">{step.running ? <Spinner /> : <Icon name={step.icon} size={12} />}</span>
      <span className="shrink-0">{step.verb}</span>
      {step.detail && (
        <code
          id={codeId}
          className={`min-w-0 flex-1 font-mono text-[11px] leading-5 break-all whitespace-pre-wrap text-text-secondary ${
            open ? "" : "line-clamp-2"
          }`}
        >
          {step.detail}
        </code>
      )}
      {long && (
        <button
          type="button"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={open}
          aria-controls={codeId}
          className="shrink-0 rounded-xs text-[11px] text-text-muted transition-colors duration-[120ms] hover:text-text-secondary"
        >
          {open ? "Show less" : "Show all"}
        </button>
      )}
    </div>
  );
}
