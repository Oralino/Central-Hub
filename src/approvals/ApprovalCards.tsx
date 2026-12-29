// Permission requests as cards in the conversation (T-089), where the agent asked, instead of a
// pop-up window: a card for each request waiting in this chat, and one row for the
// answered ones of a running reply (DecidedGroup). Same choices and rules as the old dialog: safe choice first
// (focus starts on Deny or Keep planning), Allow for this chat shows the exact rule it saves, and
// N, Y, A and S answer when no text box has focus. Only the oldest card takes keys.
import { useEffect, useRef, useState } from "react";
import { Badge, Button, Callout, Icon, textareaClass, type IconName } from "../ui";
import type { ApprovalAnswer, ApprovalRequest } from "./api";
import { CommandBody, FileChanges, PlanBody, short } from "./ApprovalDialog";
import { answerKeyAllowed, relativePath, shortAction, useCountdown } from "./describe";
import { answer, useApprovals, type DecisionRecord } from "./store";

/** Keys typed this soon after a card appears are ignored, so a stray keystroke can't answer. */
const KEY_GUARD_MS = 600;

const isMine = (r: ApprovalRequest, chatId: string | null) =>
  r.kind !== "question" && r.source.kind === "chat" && r.source.chatId === chatId;

/** The requests this chat answered during the reply in progress (none when no reply runs), oldest first.
 * Only this run's: afterwards the saved chat shows them. */
export function useDecided(chatId: string | null, runStartedAt: number | null): DecisionRecord[] {
  const { decisions } = useApprovals();
  return runStartedAt !== null ? decisions.filter((d) => isMine(d.request, chatId) && d.at >= runStartedAt) : [];
}

/** The requests waiting in this chat. `chatId` null is a chat with no id yet (its first reply). */
export function ApprovalCards({ chatId, onSwitchAuto }: { chatId: string | null; onSwitchAuto: () => void }) {
  const { pending } = useApprovals();
  const waiting = pending.filter((r) => isMine(r, chatId));
  return (
    <>
      {waiting.map((r, i) => (
        <PendingCard key={r.id} request={r} first={i === 0} more={waiting.length - 1 - i} onSwitchAuto={onSwitchAuto} />
      ))}
    </>
  );
}

/** One compact row for the answered requests of a running reply ("Allowed 12 commands"), which opens
 * to the single lines. Sits at the end of the reply (T-207). */
export function DecidedGroup({ records }: { records: DecisionRecord[] }) {
  const [open, setOpen] = useState(false);
  if (records.length === 0) return null;
  const denied = records.filter((r) => r.outcome === "denied").length;
  const allowed = records.length - denied;
  const noun = records.every((r) => r.request.kind === "command") ? "command" : "request";
  const plural = (n: number) => `${n} ${n === 1 ? noun : `${noun}s`}`;
  const label = [allowed > 0 && `Allowed ${plural(allowed)}`, denied > 0 && `Denied ${plural(denied)}`]
    .filter(Boolean)
    .join(", ");
  return (
    <div className="flex flex-col gap-1.5">
      <button
        type="button"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
        className="flex w-fit items-center gap-2 rounded-xs text-[12px] text-text-tertiary transition-colors duration-[120ms] hover:text-text-secondary"
      >
        <Icon name="shield" size={12} />
        <span>{label}</span>
        <Icon
          name="chev-r"
          size={12}
          className={`transition-transform duration-[120ms] motion-reduce:transition-none ${open ? "rotate-90" : ""}`}
        />
      </button>
      {open && records.map((d) => <DecidedLine key={d.request.id} record={d} />)}
    </div>
  );
}

function titleOf(request: ApprovalRequest): string {
  if (request.kind === "plan") return "Approve this plan?";
  if (request.kind === "file") return `Allow ${request.toolName} to ${relativePath(request.target, request.cwd)}?`;
  if (request.kind === "command") return `Allow ${request.agent} to run this command?`;
  return `Allow ${request.toolName}?`;
}

const ICON: Record<string, IconName> = { command: "terminal", file: "file", plan: "check", other: "tool" };

function PendingCard({
  request,
  first,
  more,
  onSwitchAuto,
}: {
  request: ApprovalRequest;
  first: boolean;
  more: number;
  /** "Allow and switch to Auto" went through: the message box shows the chat's new mode. */
  onSwitchAuto: () => void;
}) {
  const [reason, setReason] = useState("");
  const [noteOpen, setNoteOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const shownAt = useRef(Date.now());
  const card = useRef<HTMLDivElement>(null);
  const safe = useRef<HTMLButtonElement>(null);
  const plan = request.kind === "plan";
  const countdown = useCountdown(request.expiresAtMs);

  async function send(a: ApprovalAnswer) {
    if (busy) return;
    setBusy(true);
    setError(null);
    try {
      await answer(request, a);
      if (a.kind === "allowSwitchAuto") onSwitchAuto();
      // Back to the message box, so the owner can carry on typing.
      document.querySelector<HTMLTextAreaElement>('textarea[aria-label^="Reply"]')?.focus({ preventScroll: true });
    } catch (e) {
      setError(typeof e === "string" ? e : e instanceof Error ? e.message : "The answer didn't reach the agent.");
      setBusy(false);
    }
  }
  const deny = () => void send({ kind: "deny", reason: reason.trim() || null });
  const sendRef = useRef(send);
  sendRef.current = send;
  const denyRef = useRef(deny);
  denyRef.current = deny;

  // A card that becomes the first one starts its key guard again.
  useEffect(() => {
    shownAt.current = Date.now();
  }, [first, request.id]);

  // Scroll the card into view. Take focus only when the owner isn't typing: focus is on the page
  // itself or on a button in this chat, never in the message box, the terminal or the side panel.
  useEffect(() => {
    if (!first) return;
    card.current?.scrollIntoView({ block: "nearest" });
    const el = document.activeElement;
    const free =
      el === document.body ||
      el === null ||
      (card.current?.closest("main")?.contains(el) === true &&
        !(el instanceof HTMLTextAreaElement || el instanceof HTMLInputElement) &&
        !(el instanceof HTMLElement && el.isContentEditable));
    if (free) safe.current?.focus({ preventScroll: true });
  }, [first, request.id]);

  // Opening the note box makes the card taller: keep its buttons in view.
  useEffect(() => {
    if (noteOpen) card.current?.scrollIntoView({ block: "nearest" });
  }, [noteOpen]);

  useEffect(() => {
    if (!first) return;
    function onKey(e: KeyboardEvent) {
      if (e.ctrlKey || e.altKey || e.metaKey || e.repeat) return;
      if (Date.now() - shownAt.current < KEY_GUARD_MS) return;
      if (!answerKeyAllowed(e, card.current?.closest("main") ?? null)) return;
      const key = e.key.toLowerCase();
      if (key === "n") denyRef.current();
      else if (key === "y") void sendRef.current(plan ? { kind: "approvePlanAcceptEdits" } : { kind: "allowOnce" });
      else if (key === "s" && plan) void sendRef.current({ kind: "allowOnce" });
      else if (key === "a" && request.canSwitchAuto) void sendRef.current({ kind: "allowSwitchAuto" });
      else if (key === "a" && !plan && request.rule) void sendRef.current({ kind: "allowAlways" });
      else return;
      e.preventDefault();
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [first, plan, request.rule, request.canSwitchAuto]);

  return (
    <div
      ref={card}
      role="group"
      aria-label={titleOf(request)}
      onKeyDown={(e) => {
        // Esc inside the card denies, as it did in the dialog.
        if (e.key === "Escape" && !busy) {
          e.stopPropagation();
          // In the note box the first Esc only closes the box.
          if (noteOpen && e.target instanceof HTMLTextAreaElement) setNoteOpen(false);
          else deny();
        }
      }}
      className="flex w-full max-w-[640px] flex-col overflow-hidden rounded-xl border border-line-strong bg-surface-card font-sans"
    >
      <div className="flex items-center gap-2.5 border-b border-line bg-surface-raised px-4 py-2.5 text-[14px] font-medium text-text">
        <Icon name={ICON[request.kind] ?? "tool"} size={16} className="shrink-0 text-text-secondary" />
        <span className="min-w-0 flex-1 truncate" title={titleOf(request)}>
          {titleOf(request)}
        </span>
        {more > 0 && <Badge icon="layers">{`${more} more waiting`}</Badge>}
        {countdown && (
          <span role="timer" aria-live="off">
            <Badge tone="warning" icon="clock" mono>
              {plan ? `Keeps planning in ${countdown}` : `Denies in ${countdown}`}
            </Badge>
          </span>
        )}
      </div>
      <div className="flex flex-col gap-2.5 px-4 py-3">
        {request.kind === "command" && <CommandBody request={request} />}
        {request.kind === "file" && <FileChanges request={request} />}
        {plan && <PlanBody request={request} />}
        {request.kind === "other" && Object.keys(request.input).length > 0 && (
          <pre className="max-h-48 overflow-auto rounded-lg border border-line bg-surface-sunk px-3 py-2.5 font-mono text-[12px] text-text">
            {JSON.stringify(request.input, null, 2)}
          </pre>
        )}
        {!plan && (
          <p className="m-0 text-[12px] text-text-muted">
            {request.canSwitchAuto ? (
              "On Auto, edits and safe commands run without asking. Risky ones still ask you."
            ) : request.rule ? (
              <>
                Allow for this chat saves the rule{" "}
                <code className="rounded-sm border border-line-strong bg-surface-raised px-1.5 py-0.5 font-mono text-[11px] break-all text-text-secondary">
                  {short(request.rule, 120)}
                </code>
                , exact {request.kind === "command" ? "command" : "path"} only, until Central closes.
              </>
            ) : (
              <>This request can only be allowed once.{request.ruleBlocked ? ` ${request.ruleBlocked}` : ""}</>
            )}
          </p>
        )}
        {plan && (
          <p className="m-0 text-[12px] text-text-muted">
            Nothing has been changed yet. After you approve, the agent starts editing.
          </p>
        )}
        {noteOpen && (
          <div className="flex flex-col gap-1.5">
            <label htmlFor={`note-${request.id}`} className="text-[12px] text-text-secondary">
              {plan
                ? "Tell the agent what to change (optional)"
                : "If you deny, tell the agent why or what to do instead (optional)"}
            </label>
            <textarea
              id={`note-${request.id}`}
              rows={2}
              value={reason}
              maxLength={2000}
              autoFocus
              onChange={(e) => setReason(e.target.value)}
              placeholder={
                plan
                  ? "e.g. Skip the docs for now and also cover the receipts page"
                  : request.kind === "command"
                    ? "e.g. Use the existing build folder"
                    : "e.g. Only fix the date helper"
              }
              className={`${textareaClass} resize-none`}
            />
          </div>
        )}
        {error && <Callout tone="danger">{error}</Callout>}
      </div>
      <div className="flex flex-wrap items-center gap-2 px-4 pb-3.5">
        {plan ? (
          <Button ref={safe} icon="undo" shortcut={first ? "N" : undefined} onClick={deny} disabled={busy}>
            Keep planning
          </Button>
        ) : (
          <Button ref={safe} icon="x" shortcut={first ? "N" : undefined} onClick={deny} disabled={busy}>
            Deny
          </Button>
        )}
        <Button
          variant="ghost"
          icon="comment"
          // Only the icon beside the wider "Allow and switch to Auto", so the buttons stay on one row.
          iconOnly={request.canSwitchAuto}
          aria-label="Add note"
          onClick={() => setNoteOpen((o) => !o)}
          aria-expanded={noteOpen}
          disabled={busy}
        >
          {request.canSwitchAuto ? undefined : "Add note"}
        </Button>
        <span className="flex-1" />
        {plan ? (
          <>
            <Button
              icon="shield"
              shortcut={first ? "S" : undefined}
              onClick={() => void send({ kind: "allowOnce" })}
              disabled={busy}
            >
              Approve, ask for each edit
            </Button>
            <Button
              variant="primary"
              icon="check"
              shortcut={first ? "Y" : undefined}
              onClick={() => void send({ kind: "approvePlanAcceptEdits" })}
              busy={busy}
            >
              Approve, accept edits
            </Button>
          </>
        ) : (
          <>
            {request.canSwitchAuto && (
              <Button
                icon="shield"
                shortcut={first ? "A" : undefined}
                onClick={() => void send({ kind: "allowSwitchAuto" })}
                disabled={busy}
              >
                Allow and switch to Auto
              </Button>
            )}
            {!request.canSwitchAuto && request.rule && (
              <Button
                icon="shield"
                shortcut={first ? "A" : undefined}
                onClick={() => void send({ kind: "allowAlways" })}
                disabled={busy}
              >
                Allow for this chat
              </Button>
            )}
            <Button
              variant="primary"
              icon="check"
              shortcut={first ? "Y" : undefined}
              onClick={() => void send({ kind: "allowOnce" })}
              busy={busy}
            >
              Allow once
            </Button>
          </>
        )}
      </div>
    </div>
  );
}

const WORDS: Record<DecisionRecord["outcome"], { verb: string; tag: string }> = {
  allowedOnce: { verb: "Allowed", tag: "once" },
  allowedRule: { verb: "Allowed", tag: "rule for this chat" },
  allowedAuto: { verb: "Allowed", tag: "switched to Auto" },
  denied: { verb: "Denied", tag: "" },
  planApproved: { verb: "Approved the plan", tag: "" },
  planKept: { verb: "Kept planning", tag: "" },
};

function DecidedLine({ record }: { record: DecisionRecord }) {
  const { verb, tag } = WORDS[record.outcome];
  const ok = record.outcome !== "denied";
  const plan = record.request.kind === "plan";
  return (
    <div className="flex w-full max-w-[640px] items-center gap-2 font-sans text-[13px] text-text-muted">
      <Icon name={ok ? "check" : "x"} size={14} className={`shrink-0 ${ok ? "text-success" : "text-danger"}`} />
      <span className="min-w-0 truncate">
        {verb}
        {!plan && (
          <>
            {" "}
            <code className="font-mono text-[12px] text-text-secondary">{shortAction(record.request)}</code>
          </>
        )}
        {record.note && <span className="text-text-muted">{`: "${short(record.note, 80)}"`}</span>}
      </span>
      {tag && <Badge className="ml-auto shrink-0">{tag}</Badge>}
    </div>
  );
}
