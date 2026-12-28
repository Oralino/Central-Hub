// WorkLine (COMPONENTS.md "WorkLine", T-207): what an agent did between two of its messages, on one line
// that names the files and commands. The line has the same height while a step runs, once it is done and
// when closed, so the messages around it never move by themselves. It opens to every step and thought.
// Muted and in the UI font, never the serif voice, so it never reads as a message. Used by ReplyView.
import { useEffect, useId, useState } from "react";
import { formatElapsed } from "../lib/format";
import type { WorkItem } from "../chats/replyGroups";
import { stepRow, workTitle } from "../chats/steps";
import { useWorkView } from "../chats/workView";
import { Icon } from "./icons";
import { Spinner } from "./Spinner";

type Step = Extract<WorkItem, { kind: "step" }>;
type Thought = Extract<WorkItem, { kind: "thought" }>;

export function WorkLine({ items, onToggle }: { items: WorkItem[]; onToggle?: () => void }) {
  const view = useWorkView();
  // What the owner did to this line, until they pick another view.
  const [manual, setManual] = useState<boolean | null>(null);
  useEffect(() => setManual(null), [view]);
  const bodyId = useId();
  const open = manual ?? view === "all";
  const steps = items.filter((i): i is Step => i.kind === "step");
  const last = items[items.length - 1];
  const live = last.kind === "step" ? last.running : last.live;
  const failures = steps.filter((s) => s.failed && !s.denied);
  const line = view !== "messages" || live || open;
  if (!line && failures.length === 0) return null;
  const seconds = items.reduce((n, i) => n + (i.kind === "thought" ? (i.seconds ?? 0) : 0), 0);
  const thought = seconds > 0 ? `thought ${formatElapsed(seconds)}` : "";
  const count = steps.length > 0 ? `${steps.length} ${steps.length === 1 ? "step" : "steps"}` : "";
  return (
    <div className="flex min-w-0 flex-col font-sans">
      {line && (
        <button
          type="button"
          onClick={() => {
            setManual(!open);
            onToggle?.();
          }}
          aria-expanded={open}
          aria-controls={bodyId}
          className="-mx-2 flex min-h-7 min-w-0 items-center gap-2 rounded-sm px-2 text-left text-[13px] text-text-tertiary transition-colors duration-[120ms] hover:bg-surface-raised hover:text-text-secondary"
        >
          {live ? <Spinner /> : <Icon name={steps.length > 0 ? "check" : "sparkle"} size={13} className="shrink-0" />}
          <Title last={last} live={live} steps={steps} seconds={seconds} />
          <span className="ml-auto shrink-0 pl-3 text-[12px] text-text-muted tabular-nums">
            {[count, count && thought].filter(Boolean).join(", ")}
          </span>
          <Icon
            name="chev-r"
            size={12}
            className={`shrink-0 transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
          />
        </button>
      )}
      {!open && failures.map((s, i) => <Failure key={i} step={s} />)}
      <div
        id={bodyId}
        hidden={!open}
        className="my-1 ml-[5px] flex flex-col gap-1.5 border-l border-line-strong pl-3.5"
      >
        {open &&
          items.map((i, n) =>
            i.kind === "step" ? <StepRow key={n} step={i} onToggle={onToggle} /> : <ThoughtRow key={n} thought={i} />,
          )}
      </div>
    </div>
  );
}

/** The line's text: the step or thought going on now, else the names of what was done. */
function Title({ last, live, steps, seconds }: { last: WorkItem; live: boolean; steps: Step[]; seconds: number }) {
  if (live && last.kind === "thought") {
    // The newest sentence only, so the thought stays on its one line. Hidden from screen readers,
    // which would otherwise read out every new word.
    const now = last.text
      .trim()
      .split(/(?<=[.?!])\s+/)
      .pop();
    return (
      <span className="min-w-0 truncate">
        {now ? "Thinking: " : "Thinking…"}
        {now && (
          <i aria-hidden="true" className="text-text-muted">
            {now}
          </i>
        )}
      </span>
    );
  }
  if (live && last.kind === "step") {
    const row = stepRow(last);
    return (
      <span className="min-w-0 truncate">
        {row.verb} <span className="font-mono text-[12px]">{row.detail}</span>
      </span>
    );
  }
  const text = steps.length > 0 ? workTitle(steps) : seconds > 0 ? `Thought for ${formatElapsed(seconds)}` : "Thought";
  return <span className="min-w-0 truncate">{text}</span>;
}

/** A command that failed, shown under a closed line too: it is never folded away. */
function Failure({ step }: { step: Step }) {
  return (
    <p className="flex min-h-6 min-w-0 items-center gap-2 text-[13px] text-danger">
      <Icon name="alert" size={13} className="shrink-0" />
      <span className="min-w-0 truncate">
        <span className="font-mono text-[12px]">{stepRow(step).detail.split("\n")[0]}</span> failed:{" "}
        {step.failed!.split("\n")[0].toLowerCase()}
      </span>
    </p>
  );
}

/** One step: icon or spinner, verb, and up to two lines of what it worked on; a longer command, or a
 * failed one's output, opens in place. */
function StepRow({ step, onToggle }: { step: Step; onToggle?: () => void }) {
  const [open, setOpen] = useState(false);
  const codeId = useId();
  const row = stepRow(step);
  const [failure, ...output] = step.failed && !step.denied ? step.failed.split("\n") : [];
  const more = row.detail.includes("\n") || row.detail.length > 160 || output.length > 0;
  return (
    <div className="flex min-w-0 items-start gap-2 text-[12px] text-text-tertiary">
      <span className="mt-1 flex shrink-0">
        {step.running ? <Spinner /> : <Icon name={failure ? "alert" : row.icon} size={12} />}
      </span>
      <span className="shrink-0 leading-5">{row.verb}</span>
      <div id={codeId} className="min-w-0 flex-1 font-mono text-[11px] leading-5 break-all whitespace-pre-wrap">
        <div className={`text-text-secondary ${open ? "" : "line-clamp-2"}`}>{row.detail}</div>
        {open && output.length > 0 && (
          <div className="mt-1 rounded-md border border-line bg-surface-sunk px-2.5 py-1.5">{output.join("\n")}</div>
        )}
      </div>
      {failure && <span className="shrink-0 leading-5 text-danger">Failed: {failure.toLowerCase()}</span>}
      {more && (
        <button
          type="button"
          onClick={() => {
            setOpen(!open);
            onToggle?.();
          }}
          aria-expanded={open}
          aria-controls={codeId}
          className="shrink-0 rounded-xs text-[11px] leading-5 text-text-muted transition-colors duration-[120ms] hover:text-text-secondary"
        >
          {open ? "Show less" : "Show all"}
        </button>
      )}
    </div>
  );
}

/** A whole thought, in place among the steps. */
function ThoughtRow({ thought }: { thought: Thought }) {
  return (
    <div className="flex flex-col gap-0.5 text-[12px] text-text-tertiary">
      <span className="flex items-center gap-2">
        {thought.live ? <Spinner /> : <Icon name="sparkle" size={12} />}
        {thought.live ? "Thinking…" : thought.seconds ? `Thought for ${formatElapsed(thought.seconds)}` : "Thought"}
      </span>
      {thought.text.trim() && (
        <span className="pl-5 text-[13px] leading-relaxed whitespace-pre-wrap text-text-muted italic">
          {thought.text.trim()}
        </span>
      )}
    </div>
  );
}
