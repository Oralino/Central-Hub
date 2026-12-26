// Lines about something the chat waits for: a timed-out request, a message held until its model
// loads, a running reply. Used by ChatView.
import { useEffect, useState } from "react";
import { type QueuedSend } from "../../chats/queuedSend";
import { dismissTimedOut, useApprovals } from "../../approvals/store";
import { actionNoun, clock, shortAction } from "../../approvals/describe";
import { Badge, Button, Callout, Icon } from "../../ui";
import { UserBubble } from "./ChatTranscript";

/** Approval requests of this chat that nobody answered in time (T-065, mockup e). The compact
 * "Denied (no answer)" row says what was denied; the Callout under it says why, with Retry
 * (asks the agent to try the step again), Change timeout (opens Settings on it) and Dismiss.
 * `chatId` null is a new chat whose id hasn't arrived. `retryBlocked` is why a message can't
 * be sent to this chat right now (null when it can): Retry then shows disabled with that reason.
 * Only chats get this line; a build job has no place in the UI to send its worker a message. */
export function TimedOutLines({
  chatId,
  retryBlocked,
  onRetry,
  onChangeTimeout,
}: {
  chatId: string | null;
  retryBlocked: string | null;
  onRetry: (text: string) => void;
  onChangeTimeout?: () => void;
}) {
  const { timedOut } = useApprovals();
  const mine = timedOut.filter((t) => t.request.source.kind === "chat" && t.request.source.chatId === chatId);
  return mine.map((item) => {
    const { request } = item;
    const waited = request.expiresAtMs !== null ? clock(request.expiresAtMs - request.createdAtMs) : null;
    const plan = actionNoun(request) === "plan";
    const blocked = item.devRetryBlocked ?? retryBlocked;
    return (
      <div key={request.id} className="flex flex-col gap-2">
        <div className="flex min-w-0 items-center gap-2 font-mono text-[12px] text-warning">
          <Icon name="alert" size={13} className="shrink-0" />
          <span className="shrink-0">Denied (no answer)</span>
          <span className="min-w-0 truncate" title={shortAction(request)}>
            {shortAction(request)}
          </span>
        </div>
        <Callout tone="warning">
          <div className="space-y-1.5">
            <p className="font-medium">{waited ? `Nobody answered in ${waited}.` : "Nobody answered in time."}</p>
            <p className="text-text-secondary">
              {plan
                ? "The agent was told to keep planning. Nothing was changed."
                : "Nothing was changed. The agent was told the request timed out and carried on without it."}
            </p>
            <div className="flex flex-wrap items-center gap-2 pt-1">
              <Button
                size="sm"
                icon="refresh"
                disabled={blocked !== null}
                onClick={() => {
                  onRetry(
                    plan
                      ? "Please present the plan again for my approval."
                      : `Please try the denied step again: ${shortAction(request)}.`,
                  );
                  dismissTimedOut(request.id);
                }}
              >
                Ask the agent to retry
              </Button>
              {onChangeTimeout && (
                <Button size="sm" variant="ghost" icon="clock" onClick={onChangeTimeout}>
                  Change timeout
                </Button>
              )}
              <Button size="sm" variant="ghost" onClick={() => dismissTimedOut(request.id)}>
                Dismiss
              </Button>
            </div>
            {blocked && <p className="text-[11px] text-text-muted">{blocked}</p>}
          </div>
        </Callout>
      </div>
    );
  });
}

/** The queued message's bubble and its waiting or "Not sent" line (T-047). Rendered by
 * ChatView under the live items, in an open chat or a new one. */
export function QueuedMessage({
  queued,
  onOpenLoad,
  onCancel,
  onRetry,
  onEdit,
}: {
  queued: QueuedSend;
  onOpenLoad: () => void;
  onCancel: () => void;
  onRetry: () => void;
  onEdit: () => void;
}) {
  if (queued.failed) {
    return (
      <div className="flex flex-col items-end gap-2">
        <div className="max-w-[80%] rounded-xl border border-dashed border-line-strong px-4 py-2.5 text-[14px] break-words whitespace-pre-wrap text-text-muted">
          {queued.text}
        </div>
        <div className="flex flex-wrap items-center justify-end gap-2 text-[12px]" role="status">
          <span className="text-danger">Not sent: {queued.failed}</span>
          <Button size="sm" onClick={onRetry}>
            Try again
          </Button>
          <Button size="sm" onClick={onEdit}>
            Edit message
          </Button>
        </div>
      </div>
    );
  }
  return (
    <>
      <UserBubble text={queued.text} />
      <div className="flex flex-wrap items-center gap-2 text-[12px] text-text-muted">
        <WaitingTimer since={queued.since} model={queued.model} />
        <span className="ml-auto flex items-center gap-1">
          <Button variant="ghost" size="sm" onClick={onOpenLoad}>
            Open Load form
          </Button>
          <Button variant="ghost" size="sm" onClick={onCancel}>
            Cancel
          </Button>
        </span>
      </div>
      <p className="-mt-2 text-[12px] text-text-muted">Sends by itself once the model is ready.</p>
    </>
  );
}

/** Pulsing badge with the time spent waiting for a Strata model to load (T-047). */
function WaitingTimer({ since, model }: { since: number; model: string }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.max(0, Math.floor((now - since) / 1000));
  return (
    <span role="status" className="min-w-0">
      <Badge tone="accent" dot="running">
        Waiting for {model} to load · {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
      </Badge>
    </span>
  );
}

/** Running dot and elapsed time beside the tool chip while a reply runs. */
export function RunningTimer({ startedAt }: { startedAt: number }) {
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, []);
  const s = Math.max(0, Math.floor((now - startedAt) / 1000));
  return (
    <span role="status">
      <Badge tone="accent" dot="running" mono>
        Running {Math.floor(s / 60)}:{String(s % 60).padStart(2, "0")}
      </Badge>
    </span>
  );
}
