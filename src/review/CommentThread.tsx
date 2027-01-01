// One thread of review comments (T-092): the reviewer's and the owner's comments in a single list,
// each with who wrote it (agent logo and model, or You), how serious it is and where it stands.
// Colour never stands alone: every severity and status has an icon or dot and a word.
import { useState } from "react";
import { Badge, Button, ProviderMark, toProvider, type Tone } from "../ui";
import type { CommentStatus, ReviewComment } from "./api";
import { agentName, COMMENT_STATUS_LABEL, commentPlace, SEVERITY_LABEL } from "./display";

function StatusBadge({ status }: { status: CommentStatus }) {
  const label = COMMENT_STATUS_LABEL[status];
  switch (status) {
    case "open":
      return (
        <Badge tone="warning" dot="review">
          {label}
        </Badge>
      );
    case "fixing":
      return (
        <Badge tone="accent" dot="running">
          {label}
        </Badge>
      );
    case "fixed":
      return (
        <Badge tone="success" icon="check">
          {label}
        </Badge>
      );
    case "dismissed":
      return (
        <Badge tone="neutral" icon="x">
          {label}
        </Badge>
      );
  }
}

function Author({ comment }: { comment: ReviewComment }) {
  const a = comment.author;
  if (a.kind === "user") {
    return (
      <>
        <span
          aria-hidden="true"
          className="inline-flex size-6 shrink-0 items-center justify-center rounded-sm border border-line bg-surface-raised text-[11px] font-medium text-text"
        >
          Y
        </span>
        <span className="text-[12px] font-medium text-text">You</span>
        <span aria-hidden="true" className="inline-flex">
          <Badge>You</Badge>
        </span>
      </>
    );
  }
  const provider = toProvider(a.provider);
  return (
    <>
      {provider && <ProviderMark provider={provider} />}
      <span className="text-[12px] font-medium text-text">{agentName(a.provider)}</span>
      <span className="sr-only">, </span>
      <Badge>Agent</Badge>
      {a.model && <span className="sr-only">, </span>}
      {a.model && <span className="truncate font-mono text-[11px] text-text-muted">{a.model}</span>}
    </>
  );
}

const SEVERITY_TONE: Record<ReviewComment["severity"], { tone: Tone; icon: "alert" | "comment" }> = {
  must: { tone: "danger", icon: "alert" },
  suggestion: { tone: "neutral", icon: "comment" },
};

export function CommentThread({
  comments,
  onDismiss,
  onShow,
  showPlace = false,
  className = "",
}: {
  comments: ReviewComment[];
  /** Offered on comments that are still open; omit to make the thread read only. */
  onDismiss?: (commentId: string) => Promise<void> | void;
  /** Offered as "Show in the changes" on a comment that belongs to a line. */
  onShow?: (comment: ReviewComment) => void;
  /** Names the file and line above each comment, for lists that are not inside the diff. */
  showPlace?: boolean;
  className?: string;
}) {
  const [busy, setBusy] = useState<string | null>(null);
  const dismiss = async (id: string) => {
    if (!onDismiss) return;
    setBusy(id);
    try {
      await onDismiss(id);
    } finally {
      setBusy(null);
    }
  };
  return (
    <ul
      aria-label="Review comments"
      className={`flex flex-col divide-y divide-line overflow-hidden rounded-md border border-line bg-surface-card font-sans ${className}`}
    >
      {comments.map((c) => (
        <li key={c.id} className={`flex flex-col gap-1.5 px-3 py-2.5 ${c.status === "dismissed" ? "opacity-70" : ""}`}>
          <div className="flex flex-wrap items-center gap-2">
            <Author comment={c} />
            <span className="sr-only">, </span>
            <span className="ml-auto flex shrink-0 items-center gap-1.5">
              <Badge tone={SEVERITY_TONE[c.severity].tone} icon={SEVERITY_TONE[c.severity].icon}>
                {SEVERITY_LABEL[c.severity]}
              </Badge>
              <span className="sr-only">, </span>
              <StatusBadge status={c.status} />
              <span className="sr-only">, </span>
            </span>
          </div>
          {showPlace && <span className="font-mono text-[11px] text-text-muted">{commentPlace(c)}</span>}
          <p className="text-[13px] whitespace-pre-wrap text-text">{c.text}</p>
          {((onDismiss && c.status === "open") || (onShow && c.path)) && (
            <div className="-ml-2.75 flex flex-wrap">
              {onDismiss && c.status === "open" && (
                <Button size="sm" variant="ghost" busy={busy === c.id} onClick={() => void dismiss(c.id)}>
                  Dismiss
                </Button>
              )}
              {onShow && c.path && (
                <Button size="sm" variant="ghost" onClick={() => onShow(c)}>
                  Show in the changes
                </Button>
              )}
            </div>
          )}
        </li>
      ))}
    </ul>
  );
}
