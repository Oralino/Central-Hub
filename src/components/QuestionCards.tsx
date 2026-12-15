// The agent's questions in a chat (T-089): a QuestionCard for each AskUserQuestion request
// waiting in this chat, and a quiet line for each one already answered or skipped. Fed by the
// approval store; the answer goes back to Claude Code through the approval broker, which returns
// it in the tool input so the run continues.
import { useState } from "react";
import { askedQuestions, type ApprovalRequest } from "../approvals/api";
import { answer, useApprovals, type QuestionRecord } from "../approvals/store";
import { Button, Card, Icon, QuestionCard } from "../ui";

const isMine = (r: ApprovalRequest, chatId: string | null) =>
  r.kind === "question" && r.source.kind === "chat" && r.source.chatId === chatId;

/** The questions this chat answered (or skipped) during the reply in progress, asked since `runStartedAt`;
 * none when no reply runs (null), because once the reply is over the saved transcript holds the question. */
export function useAnsweredQuestions(chatId: string | null, runStartedAt: number | null): QuestionRecord[] {
  const { questions } = useApprovals();
  return runStartedAt === null
    ? []
    : questions.filter((q) => isMine(q.request, chatId) && q.request.createdAtMs >= runStartedAt);
}

/** `chatId` null shows the questions of a chat that has no id yet (its first reply). `runStartedAt`: when the
 * reply in progress began (null when none); the quiet lines of its answered questions show only then. `foldAnswered`: leave the
 * answered ones out, because the reply's fold lists them (T-116). */
export function QuestionCards({
  chatId,
  runStartedAt,
  foldAnswered = false,
}: {
  chatId: string | null;
  runStartedAt: number | null;
  foldAnswered?: boolean;
}) {
  const { pending } = useApprovals();
  const waiting = pending.filter((r) => isMine(r, chatId));
  const answered = useAnsweredQuestions(chatId, runStartedAt);
  const done = foldAnswered ? [] : answered;
  if (waiting.length === 0 && done.length === 0) return null;
  return (
    <>
      {done.map((q) => (
        <AnsweredQuestion key={q.request.id} record={q} />
      ))}
      {waiting.map((r) => (
        <Pending key={r.id} request={r} />
      ))}
    </>
  );
}

function Pending({ request }: { request: ApprovalRequest }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const send = (a: Parameters<typeof answer>[1]) => {
    setBusy(true);
    setError(null);
    answer(request, a).catch((e) => {
      setBusy(false);
      setError(typeof e === "string" ? e : "The answer couldn't be sent. Try again.");
    });
  };
  const questions = askedQuestions(request.input);
  if (questions.length === 0) {
    // Not a shape the card can show: let the owner decline it rather than leave the run waiting.
    return (
      <Card className="flex max-w-[560px] flex-col items-start gap-2 p-3.5">
        <p className="m-0 text-[13px] text-text">The agent asked a question the hub can't show.</p>
        <Button size="sm" busy={busy} onClick={() => send({ kind: "deny", reason: null })}>
          Skip
        </Button>
        {error && <p className="m-0 text-[12px] text-danger">{error}</p>}
      </Card>
    );
  }
  return (
    <QuestionCard
      questions={questions}
      onAnswer={(answers) => send({ kind: "question", answers })}
      onSkip={() => send({ kind: "deny", reason: null })}
      busy={busy}
      error={error}
    />
  );
}

/** One compact row for the questions answered during a running reply ("Answered 2 questions"), which
 * opens to the questions and answers. Sits inside the reply's fold, like the answered permissions (T-116). */
export function AnsweredGroup({ records }: { records: QuestionRecord[] }) {
  const [open, setOpen] = useState(false);
  if (records.length === 0) return null;
  const count = (o: QuestionRecord["outcome"]) =>
    records.filter((r) => r.outcome === o).reduce((n, r) => n + (askedQuestions(r.request.input).length || 1), 0);
  const plural = (n: number) => `${n} ${n === 1 ? "question" : "questions"}`;
  const answered = count("answered");
  const skipped = count("skipped");
  const missed = count("timedOut");
  const label = [
    answered > 0 && `Answered ${plural(answered)}`,
    skipped > 0 && `Skipped ${plural(skipped)}`,
    missed > 0 && `${plural(missed)} with no answer`,
  ]
    .filter(Boolean)
    .join(" · ");
  return (
    <div className="flex flex-col gap-1.5">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-fit items-center gap-2 rounded-xs text-[12px] text-text-tertiary transition-colors duration-[120ms] hover:text-text-secondary"
      >
        <Icon name="comment" size={12} />
        <span>{label}</span>
        <Icon
          name="chev-r"
          size={12}
          className={`transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      {open && records.map((r) => <AnsweredQuestion key={r.request.id} record={r} />)}
    </div>
  );
}

function AnsweredQuestion({ record }: { record: QuestionRecord }) {
  const asked = askedQuestions(record.request.input);
  return (
    <div className="flex max-w-[560px] flex-col gap-1 rounded-lg border border-line bg-surface-card px-3.5 py-2.5 text-[12px]">
      {asked.map((q, i) => (
        <p key={`${i}-${q.question}`} className="m-0 text-text-muted">
          {q.question}{" "}
          <span className="text-text-secondary">
            {record.outcome === "answered"
              ? (record.answers?.[q.question] ?? "")
              : record.outcome === "skipped"
                ? "Skipped"
                : "No answer in time"}
          </span>
        </p>
      ))}
    </div>
  );
}
