// What the owner can do about a blocked task: run it again, dismiss the block, and for a
// permission refusal allow full access for one run or open the worker settings. Shared by the
// "Needs you" rows and the blocked card on the task board. Approvals and the review-round cap are
// answered elsewhere, so they get none of these. The actions are Tauri commands only; no hub tool
// reaches them.
import { useEffect, useState } from "react";
import { Button, Callout, ConfirmDialog } from "../ui";
import { api as settingsApi } from "../settings/client";
import type { WorkerPermissions } from "../settings/api";
import { api } from "./client";
import { isGateBlockKind } from "./display";
import type { BlockKind, Task } from "./api";

type Action = "retry" | "allow" | "dismiss" | "cancel" | "takeOver";

/**
 * Block kinds with a button of their own: approvals go through the broker, the cap and the review and QA
 * prompts through the gate (GateActions), Finish through the job.
 */
export const canResumeBlock = (kind: BlockKind | null | undefined): kind is BlockKind =>
  !!kind && kind !== "approval" && !isGateBlockKind(kind);

/** The mode names the block reason uses (see `permission_block_reason` in the core). */
const MODE_LABEL: Record<WorkerPermissions, string> = {
  ask: "Ask every time",
  acceptEdits: "File edits",
  fullAccess: "Full access",
};

export function BlockedActions({
  jobId,
  taskId,
  kind,
  live,
  onOpenWorkerSettings,
  onChanged,
  className = "",
}: {
  jobId: string;
  taskId: string;
  kind: BlockKind | null | undefined;
  /**
   * The worker that still runs this task (a block leaves it running). Retry would start a second worker, so
   * the owner keeps waiting, cancels the task, or takes the worker over.
   */
  live?: { agentId: string; takeoverable?: boolean } | null;
  /** Opens Settings on Build-job workers; the button shows for a permission block when given. */
  onOpenWorkerSettings?: () => void;
  /** The task the command returned; the live job events say the same. */
  onChanged?: (task: Task) => void;
  className?: string;
}) {
  const [busy, setBusy] = useState<Action | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirmAllow, setConfirmAllow] = useState(false);
  const [confirmCancel, setConfirmCancel] = useState(false);
  const [mode, setMode] = useState<WorkerPermissions | null>(null);

  // The saved mode named in the warning is read when the dialog opens.
  useEffect(() => {
    if (!confirmAllow) return;
    let alive = true;
    settingsApi
      .getSettings()
      .then((s) => alive && setMode(s.workerPermissions))
      .catch(() => alive && setMode(null));
    return () => {
      alive = false;
    };
  }, [confirmAllow]);

  if (!canResumeBlock(kind)) return null;
  const permission = kind === "permission";

  async function run(action: Action) {
    setBusy(action);
    setError(null);
    try {
      if (action === "cancel" && live) {
        await api.cancelAgent(jobId, live.agentId);
        setConfirmCancel(false);
        return;
      }
      const task =
        action === "dismiss"
          ? await api.dismissBlockedTask(jobId, taskId)
          : action === "takeOver"
            ? await api.jobTakeOver(jobId, taskId)
            : await api.retryBlockedTask(jobId, taskId, action === "allow");
      setConfirmAllow(false);
      onChanged?.(task);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(null);
    }
  }

  const disabled = busy !== null;
  if (live) {
    return (
      <div className={`flex flex-col gap-2 ${className}`}>
        <div className="flex flex-wrap items-center gap-1.5">
          <Button
            size="sm"
            variant="primary"
            icon="clock"
            busy={busy === "dismiss"}
            disabled={disabled}
            onClick={() => void run("dismiss")}
          >
            Keep waiting
          </Button>
          {live.takeoverable && (
            <Button
              size="sm"
              icon="terminal"
              busy={busy === "takeOver"}
              disabled={disabled}
              onClick={() => void run("takeOver")}
            >
              Take over
            </Button>
          )}
          <Button
            size="sm"
            variant="danger"
            icon="stop"
            busy={busy === "cancel"}
            disabled={disabled}
            onClick={() => setConfirmCancel(true)}
          >
            Cancel task
          </Button>
        </div>
        {error && !confirmCancel && (
          <Callout tone="danger" className="shrink-0">
            {error}
          </Callout>
        )}
        <ConfirmDialog
          open={confirmCancel}
          title="Cancel this task?"
          tone="danger"
          confirmLabel="Cancel task"
          cancelLabel="Keep running"
          busy={busy === "cancel"}
          onConfirm={() => void run("cancel")}
          onCancel={() => setConfirmCancel(false)}
        >
          <p>
            The worker stops now and the task ends as cancelled. What it has done so far is kept on the task's own
            branch.
          </p>
          {error && (
            <Callout tone="danger" className="mt-3">
              {error}
            </Callout>
          )}
        </ConfirmDialog>
      </div>
    );
  }
  return (
    <div className={`flex flex-col gap-2 ${className}`}>
      <div className="flex flex-wrap items-center gap-1.5">
        <Button
          size="sm"
          variant="primary"
          icon="refresh"
          busy={busy === "retry"}
          disabled={disabled}
          onClick={() => void run("retry")}
        >
          Retry task
        </Button>
        {permission && (
          <Button
            size="sm"
            variant="danger"
            icon="shield"
            busy={busy === "allow"}
            disabled={disabled}
            onClick={() => setConfirmAllow(true)}
          >
            Allow and retry
          </Button>
        )}
        <span className="flex flex-wrap items-center gap-1.5 max-sm:-ml-2.75 max-sm:w-full">
          {permission && onOpenWorkerSettings && (
            <Button size="sm" variant="ghost" icon="settings" disabled={disabled} onClick={onOpenWorkerSettings}>
              Worker settings
            </Button>
          )}
          <Button
            size="sm"
            variant="ghost"
            icon="x"
            busy={busy === "dismiss"}
            disabled={disabled}
            onClick={() => void run("dismiss")}
          >
            Dismiss block
          </Button>
        </span>
      </div>
      {error && !confirmAllow && (
        <Callout tone="danger" className="shrink-0">
          {error}
        </Callout>
      )}
      <ConfirmDialog
        open={confirmAllow}
        title="Allow full access for this task?"
        tone="danger"
        confirmLabel="Allow and retry"
        cancelLabel="Keep current mode"
        busy={busy === "allow"}
        onConfirm={() => void run("allow")}
        onCancel={() => setConfirmAllow(false)}
      >
        <p>
          The worker will run any command on this PC without asking, including outside its worktree. This applies to
          this task only: the saved setting stays {mode ? `"${MODE_LABEL[mode]}"` : "as it is"}.
        </p>
        {error && (
          <Callout tone="danger" className="mt-3">
            {error}
          </Callout>
        )}
      </ConfirmDialog>
    </div>
  );
}
