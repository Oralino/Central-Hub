// The "Queued" panel above the chat box (T-110): messages sent with Ctrl+Enter while a reply runs,
// held by the hub (src/chats/followUps.ts) until the reply ends. Rendered by ChatView; edit puts a
// message back in the box, "Steer now" sends it into the running reply (Claude Code chats only).
import { useState } from "react";
import type { FollowUp, FollowUps } from "../chats/followUps";
import { Button } from "../ui";

export function FollowUpList({
  items,
  paused,
  canSteerNow,
  steerAfterReply = false,
  onEdit,
  onRemove,
  onSteerNow,
}: {
  items: readonly FollowUp[];
  paused: FollowUps["paused"];
  /** A reply is running and this chat can take a message into it. */
  canSteerNow: boolean;
  /** Grok answers a message sent into a reply after the current answer (T-230), so it isn't "steering". */
  steerAfterReply?: boolean;
  onEdit: (item: FollowUp) => void;
  onRemove: (item: FollowUp) => void;
  onSteerNow: (item: FollowUp) => void;
}) {
  const [open, setOpen] = useState(true);
  if (items.length === 0) return null;
  const heading = paused
    ? `Queued: held, the last reply was ${paused === "failed" ? "not finished" : "stopped"}. Sent after your next reply`
    : "Queued: sent when this turn ends";
  return (
    <section
      aria-label="Queued messages"
      className="mb-2 rounded-xl border border-line-strong bg-surface-card px-3 py-2"
    >
      <div className="flex items-center gap-2">
        <h2 className="flex-1 text-[12px] font-medium text-text-secondary">{heading}</h2>
        <Button
          variant="ghost"
          size="sm"
          iconOnly
          icon="collapse"
          aria-label={open ? "Hide queued messages" : "Show queued messages"}
          aria-expanded={open}
          className={open ? "" : "-rotate-90"}
          onClick={() => setOpen((o) => !o)}
        />
      </div>
      {open && (
        <ol className="mt-1 space-y-0.5">
          {items.map((item, i) => (
            <li key={item.id} className="flex items-center gap-2">
              <span className="w-4 shrink-0 text-right font-mono text-[11px] text-text-muted tabular-nums">
                {i + 1}
              </span>
              <span className="min-w-0 flex-1 truncate text-[13px] text-text" title={item.text}>
                {item.text}
              </span>
              <Button variant="ghost" size="sm" onClick={() => onEdit(item)}>
                Edit
              </Button>
              {canSteerNow && (
                <Button variant="ghost" size="sm" icon="send" onClick={() => onSteerNow(item)}>
                  {steerAfterReply ? "Send now" : "Steer now"}
                </Button>
              )}
              <Button
                variant="ghost"
                size="sm"
                iconOnly
                icon="x"
                aria-label={`Delete queued message ${i + 1}`}
                onClick={() => onRemove(item)}
              />
            </li>
          ))}
        </ol>
      )}
    </section>
  );
}
