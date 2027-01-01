// "The team's token budget ran out" (T-144): what each member handed over, and the owner's ways to
// go on. Drawn under the reply by ChatView while handoffs wait; ChatView sends the message a choice
// makes. The core stops the members and keeps the handoffs (`subagents::budget_choice`).
import { useState } from "react";
import type { ChatRef, TeamBudgetChoice } from "../chats/api";
import { useChatTeam } from "../chats/chatTeam";
import { useLiveChat } from "../chats/liveRuns";
import { Button, Icon } from "../ui";

export function TeamBudgetCard({
  chat,
  leadName,
  blocked,
  canReset,
  onChoose,
}: {
  chat: ChatRef;
  /** The model the owner is talking to. */
  leadName: string;
  /** Why a message can't be sent now, or null. */
  blocked: string | null;
  canReset: boolean;
  /** Settles the handoffs and sends the message; rejects with why it couldn't. */
  onChoose: (choice: TeamBudgetChoice) => Promise<void>;
}) {
  const team = useChatTeam(chat);
  const running = !!useLiveChat(chat).run;
  const [busy, setBusy] = useState<TeamBudgetChoice | null>(null);
  const [error, setError] = useState<string | null>(null);
  // The reply may still be reading the handoffs; its own summary comes first.
  if (!team || team.pending.length === 0 || running) return null;
  const wrote = team.pending.filter((p) => p.started).map((p) => p.member);
  const waited = team.pending.filter((p) => !p.started).map((p) => p.member);
  const choose = (choice: TeamBudgetChoice) => {
    setBusy(choice);
    setError(null);
    onChoose(choice)
      .catch((e: unknown) => setError(typeof e === "string" ? e : "That didn't work. Try again."))
      .finally(() => setBusy(null));
  };
  const off = busy !== null || blocked !== null;
  return (
    <section
      aria-label="Team token budget used up"
      className="flex flex-col gap-3 rounded-lg border border-line bg-surface-card px-4 py-3 text-[13px]"
    >
      <div className="flex items-start gap-2">
        <Icon name="alert" size={14} className="mt-0.5 shrink-0 text-warning" />
        <div className="min-w-0 flex-1">
          <h3 className="font-medium text-text">The team's token budget for this chat ran out</h3>
          <p className="text-[12px] text-text-secondary">
            {[
              wrote.length > 0 && `${wrote.join(", ")} left a handoff.`,
              waited.length > 0 && `${waited.join(", ")} didn't start.`,
            ]
              .filter(Boolean)
              .join(" ")}{" "}
            Their work so far is kept.
          </p>
        </div>
        {/* As tall as the title's line, so the button stays level with it at the phone's larger size too. */}
        <span className="flex h-4.5 shrink-0 items-center">
          <Button
            variant="ghost"
            size="sm"
            iconOnly
            icon="x"
            aria-label="Dismiss"
            title="Dismiss"
            disabled={busy !== null}
            onClick={() => choose("dismiss")}
          />
        </span>
      </div>
      {wrote.length > 0 && (
        <details>
          <summary className="cursor-pointer rounded-xs text-[12px] text-text-secondary outline-none focus-visible:shadow-focus">
            View handoff
          </summary>
          <div className="mt-2 flex max-h-72 flex-col gap-3 overflow-y-auto">
            {team.pending
              .filter((p) => p.started)
              .map((p) => (
                <div key={p.id}>
                  <div className="text-[12px] text-text">{p.member}</div>
                  <pre className="font-mono text-[11px] whitespace-pre-wrap text-text-secondary">{p.handoff}</pre>
                </div>
              ))}
          </div>
        </details>
      )}
      <div className="flex flex-wrap gap-2">
        <Button variant="primary" size="sm" busy={busy === "add"} disabled={off} onClick={() => choose("add")}>
          Add 500k and continue
        </Button>
        <Button size="sm" busy={busy === "lead"} disabled={off} onClick={() => choose("lead")}>
          Let {leadName} finish
        </Button>
        <Button
          size="sm"
          busy={busy === "fresh"}
          disabled={off || !canReset}
          title={canReset ? undefined : "This chat can't be reset"}
          onClick={() => choose("fresh")}
        >
          Start fresh with handoff
        </Button>
      </div>
      {blocked && <p className="text-[12px] text-text-muted">{blocked}</p>}
      <p role="alert" className={error ? "text-[12px] text-danger" : "sr-only"}>
        {error}
      </p>
    </section>
  );
}
