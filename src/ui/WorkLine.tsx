// WorkLine (COMPONENTS.md "WorkLine", T-207): what an agent did after one of its messages, as a small grey
// "5 steps" right under it. While a step runs the line says which, in the agent's own words. It opens to
// every step, and a step opens to what the agent thought about it. Never the serif voice, so it never
// reads as a message. Used by ReplyView.
import { useEffect, useId, useState } from "react";
import { formatElapsed } from "../lib/format";
import type { WorkItem } from "../chats/replyGroups";
import { stepLine, thoughtsOf, workCount } from "../chats/steps";
import { useWorkView } from "../chats/workView";
import { Icon } from "./icons";
import { Spinner } from "./Spinner";

type Step = Extract<WorkItem, { kind: "step" }>;
type Thought = Extract<WorkItem, { kind: "thought" }>;

/** `attached`: a message comes right before it, so the line moves up against it. */
export function WorkLine({ items, attached = false }: { items: WorkItem[]; attached?: boolean }) {
  const view = useWorkView();
  // What the owner did to this line, until they pick another view.
  const [manual, setManual] = useState<boolean | null>(null);
  useEffect(() => setManual(null), [view]);
  const bodyId = useId();
  const all = view === "all";
  const open = manual ?? all;
  const steps = items.filter((i): i is Step => i.kind === "step");
  const last = items[items.length - 1];
  const live = last.kind === "step" ? last.running : last.live;
  // Work that was only thinking shows in "Everything"; the Working row already says the agent is busy.
  if ((steps.length === 0 && !all) || (view === "messages" && !live && !open)) return null;
  return (
    <div className={`flex min-w-0 flex-col items-start font-sans ${attached ? "-mt-3" : ""}`}>
      {steps.length > 0 && (
        <button
          type="button"
          data-phone="small"
          onClick={() => setManual(!open)}
          aria-expanded={open}
          aria-controls={bodyId}
          // The area to click is taller than the line, for fingers.
          className="relative flex max-w-full min-w-0 items-center gap-1.5 rounded-xs text-left text-[12px] leading-5 text-text-muted tabular-nums transition-colors duration-[120ms] after:absolute after:-inset-x-2 after:-top-1 after:-bottom-3 hover:text-text-secondary"
        >
          {live && <Spinner size={11} />}
          <span className="min-w-0 truncate">
            {!live ? workCount(steps) : last.kind === "step" ? stepLine(last, "running").text : "Thinking…"}
          </span>
          <Icon
            name="chev-r"
            size={11}
            className={`shrink-0 transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
          />
        </button>
      )}
      <div
        id={bodyId}
        hidden={!open}
        className="relative mt-1 ml-1 flex w-full min-w-0 flex-col gap-1 border-l border-line-strong pr-1 pl-3"
      >
        {open &&
          items.map((i, n) =>
            i.kind === "step" ? (
              // "Everything" already lists the thoughts between the steps.
              <StepRow key={n} step={i} thoughts={all ? [] : thoughtsOf(items, n)} />
            ) : all ? (
              <ThoughtRow key={n} thought={i} />
            ) : null,
          )}
      </div>
    </div>
  );
}

/** One step in words. It opens to what the agent thought about it and the end of a failed one's output,
 * never to the command itself. With neither, it is plain text. */
function StepRow({ step, thoughts }: { step: Step; thoughts: Thought[] }) {
  const [open, setOpen] = useState(false);
  const bodyId = useId();
  const { text } = stepLine(step, step.denied ? "denied" : step.running ? "running" : undefined);
  const [failure, ...output] = step.failed && !step.denied ? step.failed.split("\n") : [];
  const line = (
    <>
      <span className="min-w-0 truncate">{text}</span>
      {failure && <span className="shrink-0 text-danger">Failed: {failure.toLowerCase()}</span>}
    </>
  );
  if (thoughts.length === 0 && output.length === 0)
    return <div className="flex min-w-0 gap-2 text-[12px] leading-5 text-text-tertiary">{line}</div>;
  return (
    <div className="flex min-w-0 flex-col items-start text-[12px] leading-5 text-text-tertiary">
      <button
        type="button"
        data-phone="small"
        onClick={() => setOpen(!open)}
        aria-expanded={open}
        aria-controls={bodyId}
        className="flex max-w-full min-w-0 items-center gap-1.5 rounded-xs text-left transition-colors duration-[120ms] hover:text-text"
      >
        {line}
        <Icon
          name="chev-r"
          size={11}
          className={`shrink-0 text-text-muted transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      <div id={bodyId} hidden={!open} className="w-full min-w-0">
        {open && output.length > 0 && (
          <div className="my-1 max-h-72 overflow-y-auto rounded-md border border-line bg-surface-sunk px-2.5 py-1.5 font-mono text-[11px] leading-5 break-all whitespace-pre-wrap text-text-secondary">
            {output.join("\n")}
          </div>
        )}
        {open && thoughts.map((t, n) => <ThoughtRow key={n} thought={t} />)}
      </div>
    </div>
  );
}

/** A whole thought, in place among the steps. */
function ThoughtRow({ thought }: { thought: Thought }) {
  return (
    <div className="flex flex-col text-[12px] leading-5 text-text-muted">
      <span>
        {thought.live ? "Thinking…" : thought.seconds ? `Thought for ${formatElapsed(thought.seconds)}` : "Thought"}
      </span>
      {thought.text.trim() && <span className="whitespace-pre-wrap italic">{thought.text.trim()}</span>}
    </div>
  );
}
