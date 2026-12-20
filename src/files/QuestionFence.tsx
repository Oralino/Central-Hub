// A ```question block in a reply (T-121): the same QuestionCard Claude Code's AskUserQuestion uses,
// for questions a model writes as a block or asks with its own tool (Codex, Antigravity). The
// answer goes out as the owner's next message (a steer while the reply still runs). Once the chat
// has moved on, the card becomes a quiet line with the answer: the owner's next message.
import { createContext, useContext, useMemo, useState, type ReactNode } from "react";
import { QuestionCard } from "../ui/QuestionCard";
import { answerMessage, isSameQuestionBlock, parseQuestions, SKIP_MESSAGE } from "./questions";

export interface ReplyQuestionState {
  /** The owner's message after this reply: the answer, once there is one. */
  answer: string | null;
  /** Sends the answer as the next message; absent when the reply can't take one now (an older
   * reply, a chat that can't continue, a new chat still starting). Rejects with the reason. */
  onAnswer?: (text: string) => Promise<void>;
  /** The body of the reply's last question block: only that one is answered by the next message,
   * so an earlier block in the same reply stays a plain line. Null when not known. */
  last?: string | null;
}

export const ReplyQuestion = createContext<ReplyQuestionState>({ answer: null });

export function QuestionFence({
  source,
  streaming,
  plain,
}: {
  source: string;
  streaming: boolean;
  /** The block as a code box, for one that isn't a question the card can show. */
  plain: ReactNode;
}) {
  const questions = useMemo(() => parseQuestions(source), [source]);
  const ctx = useContext(ReplyQuestion);
  // An earlier question block in the same reply: the next message answers only the last one.
  const isLast = ctx.last === undefined || ctx.last === null || isSameQuestionBlock(ctx.last, source);
  const answer = isLast ? ctx.answer : null;
  const onAnswer = isLast ? ctx.onAnswer : undefined;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // Half written while the reply streams: show it once it's whole. A block that parses is whole,
  // so its card can be answered even while the reply still runs (a steer).
  if (!questions) return streaming ? null : <>{plain}</>;
  if (answer !== null || !onAnswer) {
    const shown = answer === null ? null : answer === SKIP_MESSAGE ? "Skipped" : answer;
    return (
      <div className="my-3 flex max-w-[560px] flex-col gap-1 rounded-lg border border-line bg-surface-card px-3.5 py-2.5 font-sans text-[12px]">
        {questions.length === 1 ? (
          <p className="m-0 text-text-muted">
            {questions[0].question}
            {shown !== null && <span className="text-text-secondary"> {shown}</span>}
          </p>
        ) : (
          <>
            {questions.map((q, i) => (
              <p key={`${i}-${q.question}`} className="m-0 text-text-muted">
                {q.question}
              </p>
            ))}
            {shown !== null && <p className="m-0 whitespace-pre-line text-text-secondary">{shown}</p>}
          </>
        )}
      </div>
    );
  }
  const send = (text: string) => {
    setBusy(true);
    setError(null);
    onAnswer(text).catch((e: unknown) => {
      setBusy(false);
      setError(typeof e === "string" ? e : "The answer couldn't be sent. Try again.");
    });
  };
  return (
    <div className="my-3 font-sans">
      <QuestionCard
        questions={questions}
        onAnswer={(_byText, ordered) => send(answerMessage(questions, ordered))}
        onSkip={() => send(SKIP_MESSAGE)}
        busy={busy}
        error={error}
      />
    </div>
  );
}
