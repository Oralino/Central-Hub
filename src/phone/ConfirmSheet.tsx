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

/** Every command phone/policy.rs may ask to confirm: what the owner is about to do, and what follows. */
const ACTIONS: Record<string, [title: string, detail: string]> = {
  send_chat_message: ["Send with Full access?", "The agent can run any command on your PC without asking."],
  start_chat: ["Start with Full access?", "The agent can run any command on your PC without asking."],
  switch_chat_model: ["Continue with Full access?", "The agent can run any command on your PC without asking."],
  steer_chat_run: ["Send into a Full access reply?", "The agent can run any command on your PC without asking."],
  delete_chat: ["Delete this chat?", "It is removed from your PC for good."],
  delete_chat_attachment: ["Delete this attachment?", "The file is removed from the chat's folder on your PC."],
  merge_subagent: ["Merge these changes?", "The subagent's changes go into the chat's folder on your PC."],
  chat_worktree_create_pr: ["Open a pull request?", "The branch is pushed to GitHub, where others may see it."],
  chat_worktree_merge: ["Merge this worktree?", "Its changes go into the branch you picked on your PC."],
  remove_chat_worktree: ["Remove this worktree?", "Its folder is deleted from your PC."],
  set_chat_worktree_setup: ["Change the setup command?", "Your PC runs it for every new worktree in this project."],
  set_chat_worktree_folder: ["Change the worktree folder?", "New worktrees go there."],
  terminal_open: ["Open a terminal?", "You can run any command on your PC in it until it is closed."],
  artifact_write_file: ["Save this file?", "It is changed on your PC."],
  artifact_revert_hunk: ["Revert this change?", "This hunk is undone in the file on your PC."],
  artifact_reapply_hunk: ["Reapply this change?", "This hunk is written back to the file on your PC."],
  browser_phone_open: ["Open this page on your PC?", "You see it here and can use it as if you sat there."],
  browser_phone_view: ["Use this page?", "It runs on your PC and may be signed in to your accounts."],
  browser_phone_touch: ["Use this page?", "It runs on your PC and may be signed in to your accounts."],
  browser_go: ["Use this page?", "It runs on your PC and may be signed in to your accounts."],
  start_job: [
    "Start this job?",
    "Review or QA is off, or its workers have Full access and can run any command on your PC without asking.",
  ],
  retry_blocked_task: [
    "Retry with Full access?",
    "For this run, the agent can run any command on your PC without asking.",
  ],
  set_review_config: ["Turn off this check?", "The job goes on without review, QA or both."],
  override_review_verdict: ["Accept without an approval?", "The job goes on as if the review had passed."],
  skip_review: ["Skip the review?", "The job goes on without one."],
  skip_qa: ["Skip QA?", "The job goes on without testing."],
  complete_job_after_review: ["Finish this job?", "Its pull request can be opened after this."],
  create_pr: ["Open a pull request?", "The job's branch is pushed to GitHub, where others may see it."],
  merge_pr: ["Merge this pull request?", "Its changes go into the main branch on GitHub."],
  set_github_account: ["Change the GitHub account?", "New pull requests for this project use it."],
  delete_roster: ["Delete this team?", "It is removed from the Roster."],
  save_settings: ["Save these settings?", "They change how Central works on your PC."],
  set_provider_key: ["Save this API key?", "It is kept in Windows Credential Manager on your PC."],
  connect_central_api: ["Connect this router?", "Chats, jobs and rosters use it as Central API."],
  disconnect_central_api: ["Disconnect the router?", "Its key is deleted, and Central API stops working."],
  delete_provider_key: ["Remove this API key?", "Models that need it stop working."],
  tool_set_path: ["Change where this tool is?", "Your PC runs the program at the new place."],
  tool_clear_path: ["Forget where this tool is?", "Central looks for it again."],
  tool_install: ["Install this tool?", "Your PC downloads and installs it."],
  tool_check_updates: ["Update the tools?", "Your PC installs the updates it finds."],
  tool_update_now: ["Update this tool?", "Your PC downloads and installs the update."],
  install_update: ["Update Central?", "Central restarts, and the phone reconnects after that."],
  apply_change: ["Save this extension change?", "The tool's settings on your PC change. A backup is made first."],
  set_shared: ["Change who can use this extension?", "Agents on the chosen tools get it."],
};

/** Names what a confirmation is for, in words the owner can judge. */
function describeAction(req: ConfirmRequest): { title: string; detail: string } {
  const label = unlockLabel();
  if (req.setup) {
    return {
      title: `Set up ${label} first`,
      detail: `This step asks for your ${label}. Your phone saves a passkey for Central once, then you can go on.`,
    };
  }
  const [title, detail] = ACTIONS[req.cmd] ?? ["Go on with this step?", "It changes something on your PC."];
  return { title, detail };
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
