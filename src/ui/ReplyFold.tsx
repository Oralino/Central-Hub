// ReplyFold (COMPONENTS.md "Reply fold", T-097): everything an agent did on the way to its answer,
// folded into one row per reply. Open while the reply runs ("Steps so far"), so the steps can be read as
// they come, and still open once it is done when it is the chat's newest reply (T-116): what the agent did
// stays in view instead of vanishing behind "Worked for". Older replies start closed; any can be opened
// or closed by hand. The thought still being written is left out: the Working row shows it (T-116).
// Muted, set off by a rule, never the serif voice, so it never reads as the answer. A reply with
// nothing to open (only a "Worked for" line) shows the row without a chevron.
// T-157: collapsing a fold that opened by itself is remembered (`chats/foldPreference.ts`): the next
// ones stay closed until the owner opens one again.
// T-119 (mockup `fold-a-live.html`): while open, the header sticks to the top of the chat and a
// "Collapse steps" row closes it from the bottom; each progress text or thought heads a section of
// the steps after it, folded by default to a count ("2 commands · 1 file").
import { useEffect, useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type ReactNode } from "react";
import { Icon, type IconName } from "./icons";
import { Spinner } from "./Spinner";
import { Button } from "./Button";
import { formatElapsed } from "../lib/format";
import { foldSections, stepCount } from "../chats/foldSections";
import { foldOpen, setStepsCollapsed, stepsCollapsed, subscribeStepsCollapsed } from "../chats/foldPreference";

export type FoldItem =
  | { kind: "thought"; text: string; seconds: number | null; live: boolean }
  | { kind: "update"; text: string }
  /** A tool step (T-116): "Ran npm test", or "Running npm test" with a spinner while it runs. `noun`
   * names it in a folded section's count, singular and plural: ["command", "commands"] (T-119). */
  | { kind: "step"; icon: IconName; verb: string; detail: string; running: boolean; noun: [string, string] };

type Step = Extract<FoldItem, { kind: "step" }>;
type Head = Exclude<FoldItem, Step>;

/** The element that scrolls `el`: the chat's transcript. */
function scroller(el: HTMLElement | null): HTMLElement | null {
  for (let p = el?.parentElement ?? null; p; p = p.parentElement) {
    const y = getComputedStyle(p).overflowY;
    if (y === "auto" || y === "scroll") return p;
  }
  return null;
}

export function ReplyFold({
  title,
  items,
  running = false,
  defaultOpen = false,
  openRequest = 0,
  id,
  extra,
  onOpenChange,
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
  /** Told whether the fold is open, so the Working row shows "Jump to steps" only then (T-119). */
  onOpenChange?: (open: boolean) => void;
}) {
  const [manual, setManual] = useState<boolean | null>(null);
  // Sections the owner opened (all start folded); keyed by position, which new steps never shift.
  const [openSections, setOpenSections] = useState<ReadonlySet<number>>(() => new Set());
  const bodyId = useId();
  const headRef = useRef<HTMLButtonElement>(null);
  // "Collapse steps" at the bottom: where it was on screen, so the closed row lands there (T-119).
  const anchorY = useRef<number | null>(null);
  // What was done to this row holds until its run starts or ends; then it follows its default again.
  useEffect(() => setManual(null), [running]);
  useEffect(() => {
    if (openRequest) setManual(true);
  }, [openRequest]);
  // The thought still being written is in the Working row; a thought that ended with no text says
  // nothing a step row doesn't (its time still counts in the header) (T-116).
  const shown = items.filter((i) => !(i.kind === "thought" && (i.live || !i.text.trim())));
  const hasBody = shown.length > 0 || extra != null;
  // Open by default while the reply runs and, for the newest reply, after it, unless the owner keeps
  // steps closed (T-157).
  const keepClosed = useSyncExternalStore(subscribeStepsCollapsed, stepsCollapsed);
  const opensByItself = running || defaultOpen;
  const open = hasBody && foldOpen(manual, keepClosed, opensByItself);
  // Opening or closing an older reply's fold says nothing about the ones that open by themselves.
  const choose = (next: boolean) => {
    setManual(next);
    if (opensByItself) setStepsCollapsed(!next);
  };
  useEffect(() => onOpenChange?.(open), [open, onOpenChange]);
  // Gone, or no longer the newest reply's fold: it isn't open for the Working row any more. Cleanups run
  // before the next fold reports, so the new newest fold's state wins.
  useEffect(() => () => onOpenChange?.(false), [onOpenChange]);
  // After a collapse from the bottom, scroll so the header sits where the owner clicked, instead of
  // the whole reply jumping off the top, and give it focus.
  useLayoutEffect(() => {
    const y = anchorY.current;
    const head = headRef.current;
    if (y === null || open || !head) return;
    anchorY.current = null;
    const box = scroller(head);
    if (box) box.scrollTop += head.getBoundingClientRect().top - y;
    head.focus({ preventScroll: true });
  }, [open]);
  const collapseFromBottom = (e: React.MouseEvent<HTMLButtonElement>) => {
    anchorY.current = e.currentTarget.getBoundingClientRect().top;
    choose(false);
  };
  const toggleSection = (n: number) =>
    setOpenSections((prev) => {
      const next = new Set(prev);
      if (next.has(n)) next.delete(n);
      else next.add(n);
      return next;
    });
  const sections = foldSections(shown);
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
        // Open, the header sticks to the top of the chat so the fold can be closed from anywhere in it.
        // `-top-6` matches the transcript's `pt-6`/`py-6` (ChatView), so it pins at the very top.
        <div className={open ? "sticky -top-6 z-10 -my-1.5 border-b border-line bg-bg py-1.5" : ""}>
          <button
            ref={headRef}
            type="button"
            onClick={() => choose(!open)}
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
        </div>
      ) : (
        <p className="flex w-fit max-w-full items-center text-[12px] text-text-tertiary">{header}</p>
      )}
      <div
        id={bodyId}
        hidden={!open}
        className="ml-[5px] flex flex-col gap-2 border-l border-line-strong pl-3.5 text-[13px] leading-relaxed"
      >
        {open &&
          sections.map((sec, n) =>
            sec.head === null ? (
              sec.steps.map((st, i) => <StepRow key={`s${i}`} step={st} />)
            ) : (
              <FoldSection
                key={n}
                head={sec.head}
                steps={sec.steps}
                open={openSections.has(n)}
                onToggle={() => toggleSection(n)}
              />
            ),
          )}
        {open && extra}
        {open && (
          <Button variant="ghost" size="sm" icon="chev-u" className="-ml-2.5 self-start" onClick={collapseFromBottom}>
            Collapse steps
          </Button>
        )}
      </div>
    </div>
  );
}

/** A progress text or thought and the steps after it (T-119). Folded, it shows a count of its steps,
 * with a spinner while one of them runs; a text with no steps after it has nothing to fold. */
function FoldSection({
  head,
  steps,
  open,
  onToggle,
}: {
  head: Head;
  steps: Step[];
  open: boolean;
  onToggle: () => void;
}) {
  const bodyId = useId();
  const text = head.text.trim();
  const label =
    head.kind === "thought" ? (
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="flex items-center gap-1.5 text-[12px] text-text-tertiary">
          <Icon name="sparkle" size={12} />
          {head.seconds ? `Thought for ${formatElapsed(head.seconds)}` : "Thought"}
        </span>
        {text && <span className="whitespace-pre-wrap text-text-muted">{text}</span>}
      </span>
    ) : (
      <span className="min-w-0 text-[13px] whitespace-pre-wrap text-text-secondary">{text || "Update"}</span>
    );
  if (steps.length === 0) return <div className="flex min-w-0 flex-col">{label}</div>;
  const runningHere = steps.some((s) => s.running);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <button
        type="button"
        onClick={onToggle}
        aria-expanded={open}
        aria-controls={bodyId}
        className="group flex w-full min-w-0 items-start gap-1.5 rounded-xs text-left"
      >
        <Icon
          name="chev-r"
          size={12}
          className={`mt-1 shrink-0 text-text-muted transition-transform duration-[120ms] group-hover:text-text-secondary motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
        <span className="min-w-0 flex-1">{label}</span>
        {!open && (
          <span className="mt-0.5 flex shrink-0 items-center gap-1.5 pl-2 font-mono text-[11px] whitespace-nowrap text-text-muted">
            {runningHere && <Spinner />}
            {stepCount(steps)}
          </span>
        )}
      </button>
      <div id={bodyId} hidden={!open} className="ml-[5px] flex flex-col gap-2 border-l border-line pl-3">
        {open && steps.map((st, i) => <StepRow key={i} step={st} />)}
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
