// "Needs you" (T-090): everything waiting for the owner, longest first: blocked jobs and tasks and
// approval requests. Each row says why, how long it has waited and opens the chat, job or task.
// The list comes from the core (useNeedsYou), so it is the same after a restart.
import { useState } from "react";
import { Badge, Button, Callout, EmptyState, useToast } from "../ui";
import { useNow } from "../lib/useNow";
import { BlockedActions, canResumeBlock } from "../jobs/BlockedActions";
import { QA_FAILED_PREFIX, isGatePromptKind, isRestartedBlock } from "../jobs/display";
import { reviewApi } from "../review/client";
import { GateActions } from "../review/GateActions";
import { isUnreadablePrItem } from "../review/prUnreadable";
import type { NeedsYouItem, NotifyTarget } from "./api";
import { kindLabel, openLabel, waitingFor } from "./display";

export default function NeedsYouView({
  items,
  loading,
  error,
  onOpen,
  onOpenWorkerSettings,
}: {
  items: NeedsYouItem[];
  loading: boolean;
  error: string | null;
  onOpen: (target: NotifyTarget) => void;
  /** Opens Settings on Build-job workers, for a permission block. */
  onOpenWorkerSettings?: () => void;
}) {
  const now = useNow(30_000, items.length > 0);
  const toast = useToast();
  const [dismissingId, setDismissingId] = useState<string | null>(null);
  const dismissPr = async (jobId: string) => {
    setDismissingId(jobId);
    try {
      await reviewApi.dismissUnreadablePr(jobId);
    } catch (e) {
      toast.show({ tone: "danger", message: e instanceof Error ? e.message : String(e) });
    } finally {
      setDismissingId(null);
    }
  };
  return (
    <main data-area="chat" className="flex min-h-0 flex-col bg-bg">
      <header className="flex h-14 shrink-0 items-center justify-between border-b border-line px-6">
        <h1 className="text-title text-text">Needs you</h1>
        {items.length > 0 && (
          <span className="font-mono text-[11px] text-text-muted tabular-nums">{items.length} waiting</span>
        )}
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-6 py-5">
        {error && (
          <Callout tone="danger" className="shrink-0">
            {error}
          </Callout>
        )}
        {items.length === 0 ? (
          loading ? (
            <p className="px-2 py-3 text-[13px] text-text-muted">Loading…</p>
          ) : (
            <EmptyState icon="check" title="Nothing needs you">
              Blocked jobs and tasks and approval requests show here, so you can find them without opening each chat or
              job.
            </EmptyState>
          )
        ) : (
          <ul className="flex flex-col gap-2" aria-live="polite" aria-label="Items waiting for you">
            {items.map((item) => (
              <li
                key={item.id}
                className="flex items-start gap-4 rounded-lg border border-line bg-surface-card px-4 py-3"
              >
                <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                  <div className="flex items-center gap-2">
                    {item.kind === "approval" ? (
                      <Badge tone="warning" icon="shield">
                        {kindLabel(item.kind)}
                      </Badge>
                    ) : (
                      <Badge tone="warning" dot="blocked">
                        {kindLabel(item.kind, item.blockKind)}
                      </Badge>
                    )}
                    <span className="shrink-0 font-mono text-[11px] text-text-muted">
                      {waitingFor(item.since, now)}
                    </span>
                  </div>
                  <div className="text-[13px] font-medium text-text">{item.title}</div>
                  {item.taskTitle && isGatePromptKind(item.blockKind) && (
                    <div className="text-[12px] text-text-secondary">
                      <span className="font-mono text-text-muted">{item.taskId}</span> {item.taskTitle}
                    </div>
                  )}
                  <div className="text-[12px] break-words text-text-tertiary">{item.reason}</div>
                  {/* After a restart the agent is gone: the prompt stays, Run and Skip would be refused. */}
                  {item.target.kind === "task" &&
                    item.taskId &&
                    isGatePromptKind(item.blockKind) &&
                    !isRestartedBlock(item) && (
                      <GateActions
                        className="mt-1"
                        jobId={item.target.jobId}
                        taskId={item.taskId}
                        taskTitle={item.taskTitle}
                        step={item.blockKind === "qaPending" ? "qa" : "review"}
                        again={item.reason.startsWith(QA_FAILED_PREFIX)}
                      />
                    )}
                  {item.target.kind === "task" && canResumeBlock(item.blockKind) && (
                    <BlockedActions
                      className="mt-1"
                      jobId={item.target.jobId}
                      taskId={item.target.taskId}
                      kind={item.blockKind}
                      live={item.liveAgentId ? { agentId: item.liveAgentId } : null}
                      onOpenWorkerSettings={onOpenWorkerSettings}
                    />
                  )}
                  {item.target.kind === "job" && isUnreadablePrItem(item) && (
                    <div className="mt-1 flex">
                      <Button
                        size="sm"
                        variant="ghost"
                        icon="x"
                        busy={dismissingId === item.target.jobId}
                        onClick={() => item.target.kind === "job" && void dismissPr(item.target.jobId)}
                      >
                        Dismiss
                      </Button>
                    </div>
                  )}
                </div>
                <Button size="sm" icon="external" className="-mt-1" onClick={() => onOpen(item.target)}>
                  {openLabel(item.target)}
                </Button>
              </li>
            ))}
          </ul>
        )}
      </div>
    </main>
  );
}
