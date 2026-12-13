import type { ChatRef, PlanTask } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { Icon, LedgerRow, Meter, Spinner, Tooltip } from "../ui";

/** What a step's marker means, for its hover hint. */
function hintFor(status: string, running: boolean): string {
  if (status === "completed") return "Done";
  if (status === "in_progress") {
    return running
      ? "In progress: the agent is working on this step"
      : "Not marked done: the agent left this step open and nothing is running";
  }
  return "Not started yet";
}

/**
 * The chat's plan (T-083): the task list Claude Code keeps while it works, with each step ticked
 * off, from the live run, or the transcript's last list while it is unfinished (T-072). The row
 * opens by itself when a plan starts being worked on.
 */
export function ChatPlanSection({ chat, saved }: { chat: ChatRef; saved?: PlanTask[] | null }) {
  const live = useLiveChat(chat);
  const tasks = live.tasks ?? saved ?? [];
  // A step still marked "in progress" while no reply is running was left that way by the agent,
  // and must not keep spinning.
  const running = !!live.run;
  const done = tasks.filter((t) => t.status === "completed").length;
  return (
    <LedgerRow
      icon="layers"
      label="Plan"
      value={tasks.length === 0 ? "None" : `${done} of ${tasks.length}`}
      autoOpen={tasks.length > 0 && done < tasks.length}
      storageKey="hub.ledger.panel.plan"
    >
      {tasks.length === 0 ? (
        <p className="text-[12px] text-text-muted">No plan yet. Claude Code's task list shows here while it works.</p>
      ) : (
        <>
          <Meter value={done} max={tasks.length} progress label="Steps done" format={(v, m) => `${v} of ${m}`} />
          <ul className="flex flex-col gap-1.5">
            {tasks.map((t) => (
              <li key={t.id} className="flex items-start gap-2.5 text-[13px] leading-5">
                <Tooltip content={hintFor(t.status, running)}>
                  <span className="mt-0.5 flex size-4 shrink-0 items-center justify-center">
                    {t.status === "completed" ? (
                      <span className="flex size-3.5 items-center justify-center rounded-sm bg-success text-bg">
                        <Icon name="check" size={10} label="Done" />
                      </span>
                    ) : t.status === "in_progress" ? (
                      running ? (
                        <Spinner size={13} />
                      ) : (
                        <span aria-hidden="true" className="size-3.5 rounded-sm border border-warning" />
                      )
                    ) : (
                      <span aria-hidden="true" className="size-3.5 rounded-sm border border-line-strong" />
                    )}
                  </span>
                </Tooltip>
                <span
                  className={
                    t.status === "completed"
                      ? "text-text-muted line-through"
                      : t.status === "in_progress"
                        ? "text-text"
                        : "text-text-secondary"
                  }
                >
                  {t.subject}
                  {t.status === "in_progress" && (
                    <span className="sr-only">{running ? " (in progress)" : " (not marked done)"}</span>
                  )}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </LedgerRow>
  );
}
