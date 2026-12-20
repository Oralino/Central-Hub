// QuestionCard (COMPONENTS.md "QuestionCard"): the agent asked something with options. One
// card holds its question or questions; each shows its choices as radio rows (or checkbox rows
// when several may be picked) plus "Other" for the owner's own words. Answer sends the picks,
// Skip declines. Shape of the data mirrors Claude Code's AskUserQuestion tool.
import { useId, useState, type ReactNode } from "react";
import { Button } from "./Button";

export interface QuestionItem {
  question: string;
  /** A short label above the question, e.g. "Retry". */
  header?: string;
  multiSelect?: boolean;
  options: { label: string; description?: string }[];
}

type Pick = { chosen: number[]; other: boolean; text: string };

const EMPTY: Pick = { chosen: [], other: false, text: "" };

/** The answer text for one question: chosen labels joined with ", ", then the owner's words. */
export function answerFor(q: QuestionItem, p: Pick): string {
  const labels = p.chosen
    .slice()
    .sort((a, b) => a - b)
    .map((i) => q.options[i]?.label)
    .filter((l): l is string => !!l);
  const own = p.other ? p.text.trim() : "";
  return [...labels, ...(own ? [own] : [])].join(", ");
}

export function QuestionCard({
  questions,
  onAnswer,
  onSkip,
  busy = false,
  error,
}: {
  questions: QuestionItem[];
  /** Question text to the answer for every question, plus positional answers in question order. */
  onAnswer: (answers: Record<string, string>, ordered: string[]) => void;
  onSkip: () => void;
  busy?: boolean;
  error?: string | null;
}) {
  const [picks, setPicks] = useState<Pick[]>(() => questions.map(() => EMPTY));
  const at = (i: number) => picks[i] ?? EMPTY;
  const set = (i: number, next: Pick) => setPicks((all) => all.map((p, j) => (j === i ? next : p)));
  const answers = questions.map((q, i) => answerFor(q, at(i)));
  const complete = answers.every((a) => a !== "");
  const submit = () => {
    if (!complete || busy) return;
    onAnswer(Object.fromEntries(questions.map((q, i) => [q.question, answers[i]])), answers);
  };
  return (
    <section
      aria-label="The agent has a question"
      className="flex max-w-[560px] flex-col gap-4 rounded-xl border border-line-strong bg-surface-card p-3.5"
    >
      {questions.map((q, i) => (
        <QuestionBlock
          key={`${i}-${q.question}`}
          q={q}
          pick={at(i)}
          onChange={(p) => set(i, p)}
          onSubmit={submit}
          hint={q.multiSelect ? "Pick any, or write your own answer." : "Pick one, or write your own answer."}
        />
      ))}
      {error && (
        <p className="m-0 text-[12px] text-danger" role="alert">
          {error}
        </p>
      )}
      <div className="flex items-center gap-2">
        <Button variant="primary" size="sm" disabled={!complete} busy={busy} onClick={submit}>
          Answer
        </Button>
        <Button variant="ghost" size="sm" disabled={busy} onClick={onSkip}>
          Skip
        </Button>
      </div>
    </section>
  );
}

function QuestionBlock({
  q,
  pick,
  onChange,
  onSubmit,
  hint,
}: {
  q: QuestionItem;
  pick: Pick;
  onChange: (p: Pick) => void;
  onSubmit: () => void;
  hint: string;
}) {
  const id = useId();
  const multi = q.multiSelect === true;
  const toggle = (i: number) => {
    if (!multi) return onChange({ chosen: [i], other: false, text: pick.text });
    onChange({
      ...pick,
      chosen: pick.chosen.includes(i) ? pick.chosen.filter((x) => x !== i) : [...pick.chosen, i],
    });
  };
  const toggleOther = () =>
    onChange(multi ? { ...pick, other: !pick.other } : { chosen: [], other: true, text: pick.text });
  return (
    <div role={multi ? "group" : "radiogroup"} aria-labelledby={`${id}-q`} className="flex flex-col gap-1.5">
      <div className="mb-1">
        {q.header && <span className="mb-0.5 block text-[11px] text-text-muted">{q.header}</span>}
        <h4 id={`${id}-q`} className="m-0 text-[13px] font-semibold text-text">
          {q.question}
        </h4>
        <p className="m-0 mt-0.5 text-[12px] text-text-muted">{hint}</p>
      </div>
      {q.options.map((o, i) => (
        <ChoiceRow
          key={`${i}-${o.label}`}
          multi={multi}
          selected={pick.chosen.includes(i)}
          label={o.label}
          detail={o.description}
          onClick={() => toggle(i)}
        />
      ))}
      <ChoiceRow
        multi={multi}
        selected={pick.other}
        label="Other"
        detail={pick.other ? undefined : "Type your own answer…"}
        onClick={toggleOther}
      >
        {pick.other && (
          <input
            autoFocus
            value={pick.text}
            onChange={(e) => onChange({ ...pick, text: e.target.value })}
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault();
                onSubmit();
              }
            }}
            aria-label={`Your own answer to: ${q.question}`}
            placeholder="Your answer"
            className="mt-1.5 h-7 w-full rounded-md border border-line-strong bg-surface-sunk px-2 text-[12px] text-text outline-none placeholder:text-text-muted focus:border-accent focus:shadow-focus"
          />
        )}
      </ChoiceRow>
    </div>
  );
}

function ChoiceRow({
  multi,
  selected,
  label,
  detail,
  onClick,
  children,
}: {
  multi: boolean;
  selected: boolean;
  label: string;
  detail?: string;
  onClick: () => void;
  children?: ReactNode;
}) {
  return (
    <div
      className={`flex flex-col rounded-lg border px-3 py-2.5 transition-colors duration-[120ms] ${
        selected ? "border-line-strong bg-surface-raised" : "border-line bg-surface-sunk hover:bg-surface-raised"
      }`}
    >
      <button
        type="button"
        role={multi ? "checkbox" : "radio"}
        aria-checked={selected}
        onClick={onClick}
        className="flex w-full items-start gap-2.5 bg-transparent p-0 text-left"
      >
        <span
          aria-hidden="true"
          className={`mt-0.5 flex size-3.5 shrink-0 items-center justify-center border-[1.5px] ${
            multi ? "rounded-xs" : "rounded-full"
          } ${selected ? "border-text bg-text" : "border-text-muted"}`}
        >
          {selected && <span className="size-1 rounded-full bg-surface-raised" />}
        </span>
        <span className="min-w-0">
          <span className="block text-[13px] font-medium text-text">{label}</span>
          {detail && <span className="block text-[12px] text-text-muted">{detail}</span>}
        </span>
      </button>
      {children && <div className="pl-6">{children}</div>}
    </div>
  );
}
