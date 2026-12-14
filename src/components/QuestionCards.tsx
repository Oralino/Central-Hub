// The agent's questions in a chat (T-089): a QuestionCard for each AskUserQuestion request
// waiting in this chat, and a quiet line for each one already answered or skipped. Fed by the
// approval store; the answer goes back to Claude Code through the approval broker, which returns
// it in the tool input so the run continues.
import { useState } from "react";
import { askedQuestions, type ApprovalRequest } from "../approvals/api";
import { answer, useApprovals, type QuestionRecord } from "../approvals/store";
import { Button, Card, QuestionCard } from "../ui";

/** `chatId` null shows the questions of a chat that has no id yet (its first reply). `running` is whether
 * a reply is in progress: the quiet lines of answered questions show only then, because once the reply
 * is over the saved transcript holds the question itself. */
export function QuestionCards({ chatId, running }: { chatId: string | null; running: boolean }) {
  const { pending, questions } = useApprovals();
  const mine = (r: ApprovalRequest) => r.kind === "question" && r.source.kind === "chat" && r.source.chatId === chatId;
  const waiting = pending.filter(mine);
  const done = running ? questions.filter((q) => mine(q.request)) : [];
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
