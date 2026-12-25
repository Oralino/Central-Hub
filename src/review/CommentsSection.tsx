// The Comments section of the Review view (T-161): what is still open first, must-fix comments on top; what was
// fixed or dismissed is folded away; then every review round with its verdict. Rendered by ReviewTab.
import { useState } from "react";
import { Button, Icon, SectionHeader } from "../ui";
import type { ReviewComment, ReviewState } from "./api";
import { CommentThread } from "./CommentThread";
import { agentName, roundSummary, spanText } from "./display";

export function CommentsSection({
  review,
  canWrite,
  onDismiss,
  onShow,
}: {
  review: ReviewState;
  /** The owner can still comment on lines, so the empty text says how. */
  canWrite: boolean;
  onDismiss?: (commentId: string) => Promise<void>;
  /** Shows the comment's line in Changes. */
  onShow: (comment: ReviewComment) => void;
}) {
  const [showDone, setShowDone] = useState(false);
  const isOpen = (c: ReviewComment) => c.status === "open" || c.status === "fixing";
  const open = review.comments
    .filter(isOpen)
    .sort((a, b) => Number(a.severity !== "must") - Number(b.severity !== "must"));
  const done = review.comments.filter((c) => !isOpen(c));

  return (
    <div className="flex flex-col gap-7">
      {review.comments.length === 0 && (
        <p className="text-[12px] text-text-muted">
          Nobody has commented yet.{canWrite && " In Changes, point at a line to write a comment yourself."}
        </p>
      )}
      {open.length > 0 && (
        <section className="flex flex-col gap-2">
          <SectionHeader title="Open" meta={open.length} />
          <CommentThread comments={open} showPlace onDismiss={onDismiss} onShow={onShow} />
        </section>
      )}
      {done.length > 0 && (
        <section className="flex flex-col gap-2">
          <SectionHeader
            title="Fixed or dismissed"
            action={
              <Button variant="ghost" size="sm" aria-expanded={showDone} onClick={() => setShowDone(!showDone)}>
                {showDone ? "Hide" : `Show ${done.length}`}
              </Button>
            }
          />
          {showDone && <CommentThread comments={done} showPlace onShow={onShow} />}
        </section>
      )}
      <RoundsList review={review} />
    </div>
  );
}

/** Every review round with its verdict, what the reviewer said, its comments and how long it took. */
export function RoundsList({ review }: { review: ReviewState }) {
  if (review.rounds.length === 0) return null;
  return (
    <section aria-label="Review rounds" className="flex flex-col gap-2">
      <SectionHeader title="Rounds" />
      <ul className="flex flex-col divide-y divide-line overflow-hidden rounded-lg border border-line bg-surface-card">
        {review.rounds.map((round) => {
          const approved = round.verdict === "approved";
          const byUser = round.reviewerId === "user";
          return (
            <li key={round.n} className="flex items-start gap-3 px-4 py-2.5 text-[12px]">
              <span className="w-6 shrink-0 font-mono text-text">
                R{round.n}
                <span className="sr-only">, </span>
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="flex flex-wrap items-center gap-1.5 text-text">
                  <Icon
                    name={approved ? "check" : "alert"}
                    size={12}
                    className={approved ? "text-success" : "text-warning"}
                  />
                  {approved ? "Approved" : "Changes requested"}
                  <span className="text-text-muted">
                    <span className="sr-only">, </span>
                    {byUser ? "by your comment" : `by ${agentName(round.provider)}`}
                  </span>
                </span>
                <span className="sr-only">. </span>
                {round.summary && <span className="wrap-anywhere text-text-secondary">{round.summary}</span>}
                <span className="sr-only">. </span>
                {!byUser && <span className="text-text-muted">{roundSummary(review, round)}</span>}
              </span>
              <span className="shrink-0 font-mono text-[11px] text-text-muted tabular-nums">
                {!byUser && <span className="sr-only">, </span>}
                {byUser ? "" : spanText(round.startedAt, round.endedAt)}
              </span>
            </li>
          );
        })}
      </ul>
    </section>
  );
}
