// Bottom confirmation sheet for the phone app (T-188). Opens when the PC returns 428 on a
// risky command, names the action, asks for fingerprint or Face ID via passkey.ts, and traps
// focus while open (Escape cancels and focus returns to the opener).
import { useEffect, useId, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Button, Callout } from "../ui";
import { useFocusTrap } from "../ui/useFocusTrap";
import { makePasskeyProof, setUpPasskey, unlockLabel } from "./passkey";
import { refreshSession, useSession } from "./session";
import { setConfirmHandler, type ConfirmRequest, type PasskeyProof } from "./transport";

interface PendingConfirmation {
  request: ConfirmRequest;
  resolve: (proof: PasskeyProof | null) => void;
  reject: (err: Error) => void;
}

const ACTION_TITLES: Record<string, string> = {
  cancel_job: "Stop this job?",
  cancel_agent: "Stop this agent?",
  delete_chat: "Delete this chat?",
  chat_worktree_merge: "Merge this worktree?",
  chat_worktree_create_pr: "Open a pull request?",
  remove_chat_worktree: "Remove this worktree?",
  merge_subagent: "Merge subagent changes?",
  switch_branch: "Switch branch?",
  create_branch: "Create branch?",
};

/** Turns a gated command name and its arguments into a readable title and detail line. */
function describeAction(req: ConfirmRequest): { title: string; detail: string } {
  const friendly = ACTION_TITLES[req.cmd] ?? `Confirm ${req.cmd.replace(/_/g, " ")}?`;
  if (req.setup) {
    return {
      title: `Set up ${unlockLabel()} first`,
      detail: `This step requires ${unlockLabel()} confirmation. Set up a passkey on this phone to continue.`,
    };
  }
  const argKeys = Object.keys(req.args);
  if (argKeys.length === 0) {
    return { title: friendly, detail: "Central asks you to confirm this step on your PC." };
  }
  const summary = argKeys
    .slice(0, 3)
    .map((k) => {
      const val = req.args[k];
      const text = typeof val === "string" ? val : JSON.stringify(val);
      return `${k}: ${text.length > 60 ? `${text.slice(0, 59)}…` : text}`;
    })
    .join(", ");
  return { title: friendly, detail: summary };
}

/**
 * Reusable accessible bottom sheet modal: traps focus, closes on Escape or backdrop click
 * (unless busy), and restores focus to the trigger on close.
 */
export function BottomSheet({
  open,
  title,
  onClose,
  busy = false,
  children,
}: {
  open: boolean;
  title: string;
  onClose: () => void;
  busy?: boolean;
  children: React.ReactNode;
}) {
  const panelRef = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const handleClose = () => {
    if (!busy) onClose();
  };
  useFocusTrap(open, panelRef, handleClose);

  if (!open) return null;

  return createPortal(
    <div
      className="fixed inset-0 z-50 flex items-end justify-center bg-bg/70"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) handleClose();
      }}
    >
      <div
        ref={panelRef}
        tabIndex={-1}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="phone-sheet flex w-full flex-col gap-3 overflow-y-auto rounded-t-xl border border-b-0 border-line-strong bg-surface-overlay px-4 pt-5 shadow-overlay outline-none"
      >
        <h2 id={titleId} className="text-lg font-semibold text-text">
          {title}
        </h2>
        {children}
      </div>
    </div>,
    document.body,
  );
}

/** Registers the transport's 428 confirm handler and renders the confirmation bottom sheet. */
export function ConfirmSheetHost() {
  const session = useSession();
  const [pending, setPending] = useState<PendingConfirmation | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const pendingRef = useRef<PendingConfirmation | null>(null);
  pendingRef.current = pending;

  useEffect(() => {
    setConfirmHandler((request) => {
      return new Promise<PasskeyProof | null>((resolve, reject) => {
        if (pendingRef.current) {
          pendingRef.current.reject(new Error("Not confirmed, nothing changed"));
        }
        setError(null);
        setBusy(false);
        setPending({ request, resolve, reject });
      });
    });
    return () => {
      setConfirmHandler(null);
      if (pendingRef.current) {
        pendingRef.current.reject(new Error("Not confirmed, nothing changed"));
        pendingRef.current = null;
      }
    };
  }, []);

  const cancel = () => {
    if (!pending || busy) return;
    const current = pending;
    setPending(null);
    setError(null);
    current.reject(new Error("Not confirmed, nothing changed"));
  };

  const confirm = async () => {
    if (!pending || busy) return;
    setBusy(true);
    setError(null);
    try {
      if (pending.request.setup) {
        await setUpPasskey(session.name);
        await refreshSession().catch(() => {});
        const current = pending;
        setPending(null);
        setBusy(false);
        current.resolve(null);
        return;
      }
      const challenge = pending.request.confirm?.challenge;
      if (!challenge) throw new Error("Missing confirmation challenge.");
      const proof = await makePasskeyProof(challenge, pending.request.confirm?.credentialId);
      const current = pending;
      setPending(null);
      setBusy(false);
      current.resolve(proof);
    } catch (err) {
      setBusy(false);
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const info = pending ? describeAction(pending.request) : null;
  const unlock = unlockLabel();
  const confirmLabel = pending?.request.setup ? `Set up ${unlock}` : `Confirm with ${unlock}`;

  return (
    <BottomSheet open={pending !== null} title={info?.title ?? ""} onClose={cancel} busy={busy}>
      {info && <p className="text-sm text-text-secondary">{info.detail}</p>}
      {error && <Callout tone="danger">{error}</Callout>}
      <div className="mt-1 grid grid-cols-2 gap-2">
        <Button
          size="touch"
          variant="secondary"
          disabled={busy}
          onClick={cancel}
          data-autofocus
          className="justify-center"
        >
          Cancel
        </Button>
        <Button size="touch" variant="primary" busy={busy} onClick={() => void confirm()} className="justify-center">
          {confirmLabel}
        </Button>
      </div>
    </BottomSheet>
  );
}
