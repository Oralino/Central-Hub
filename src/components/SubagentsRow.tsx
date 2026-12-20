import type { ChatRef, Subagent } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Icon, LedgerRow, StatusDot } from "../ui";
import type { Status } from "../ui/StatusDot";

const DOT: Record<Subagent["status"], Status> = {
  spawning: "queued",
  running: "running",
  done: "done",
  failed: "failed",
};
const WORD: Record<Subagent["status"], string> = {
  spawning: "Spawning",
  running: "Working",
  done: "Finished",
  failed: "Failed",
};

/**
 * Subagents of the open chat (T-087): each one the main agent spawned (Claude Code's Agent tool,
 * Antigravity's invoke_subagent, Codex's spawn, T-129) with its type, its state from spawning to finished, how long it
 * has run and its latest step. The list comes from the live run (`useLiveChat`) and clears when
 * the next message is sent. Collapsible like the other Activity rows; open while any is live.
 */
export function SubagentsRow({ chat }: { chat: ChatRef }) {
  const subs = useLiveChat(chat).subagents ?? [];
  const live = subs.filter((s) => s.status === "spawning" || s.status === "running").length;
  const failed = subs.filter((s) => s.status === "failed").length;
  const done = subs.length - live - failed;
  const now = useNow(1000, live > 0);
  const summary = [live && `${live} running`, done && `${done} done`, failed && `${failed} failed`]
    .filter(Boolean)
    .join(" · ");

  return (
    <LedgerRow
      icon="robot"
      label="Subagents"
      value={
        subs.length === 0 ? (
          "None"
        ) : (
          <span className="inline-flex items-center gap-1.5">
            {live > 0 && <StatusDot status="running" />}
            {summary}
          </span>
        )
      }
      autoOpen={live > 0}
      storageKey="hub.ledger.panel.subagents"
    >
      {subs.length === 0 ? (
        <p>No subagents were spawned in this chat.</p>
      ) : (
        <ul className="flex flex-col gap-2">
          {subs.map((s) => (
            <li key={s.id} className="flex flex-col gap-0.5 text-[12px]">
              <div className="flex items-center gap-2">
                <StatusDot status={DOT[s.status]} />
                <span className="min-w-0 flex-1 truncate text-text-secondary" title={s.description}>
                  {s.description}
                </span>
                {s.startedMs > 0 && (s.status === "spawning" || s.status === "running") && (
                  <span className="shrink-0 text-text-muted tabular-nums">{formatDuration(now - s.startedMs)}</span>
                )}
              </div>
              <div className="flex items-center gap-2 pl-3.5 text-[11px] text-text-muted">
                <span className="shrink-0">{WORD[s.status]}</span>
                {s.agentType && (
                  <span className="inline-flex shrink-0 items-center gap-1 font-mono">
                    <Icon name="robot" size={11} className="text-text-tertiary" />
                    {s.agentType}
                  </span>
                )}
                {s.background && <span className="shrink-0">background</span>}
                {s.activity && s.status !== "done" && <span className="min-w-0 truncate font-mono">{s.activity}</span>}
              </div>
            </li>
          ))}
        </ul>
      )}
    </LedgerRow>
  );
}
