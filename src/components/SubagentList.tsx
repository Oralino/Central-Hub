import { useEffect, useState } from "react";
import type { ChatRef, Subagent } from "../chats/api";
import { api } from "../chats/client";
import { useLiveChat } from "../chats/liveRuns";
import { chatKey } from "../chats/api";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Icon, StatusDot } from "../ui";
import type { Status } from "../ui/StatusDot";
import { ProviderDot, isLive, memberName, openSubagentTab, roleAccess } from "./SubagentParts";
import { formatTokens } from "../lib/format";

const DOT: Record<Subagent["status"], Status> = {
  spawning: "queued",
  running: "running",
  done: "done",
  failed: "failed",
  stopped: "idle",
};
const WORD: Record<Subagent["status"], string> = {
  spawning: "Spawning",
  running: "Working",
  done: "Finished",
  failed: "Failed",
  stopped: "Stopped",
};

/**
 * Subagents of the open chat (T-087): each one the main agent started, a team member (T-144) or
 * the CLI's own (Claude Code's Agent tool, Antigravity's invoke_subagent, Codex's spawn, T-129). The
 * running reply's come from `useLiveChat`; the chat's earlier hub subagents from their saved logs,
 * since the Team row is where they're reopened (T-142). Used by `ChatTeamSection`.
 */
export function useChatSubagents(chat: ChatRef): Subagent[] {
  const live = useLiveChat(chat);
  const running = live.subagents ?? [];
  const [saved, setSaved] = useState<{ key: string; subs: Subagent[] }>({ key: "", subs: [] });
  const key = chatKey(chat);
  // Read again when the live list changes: it empties on the next message, and they'd drop out.
  // Also when a reply ends: right after a handoff the new session isn't saved yet, and the first
  // read fails (T-149).
  const liveIds = running.map((s) => `${s.id}:${s.status}`).join();
  useEffect(() => {
    let alive = true;
    api
      .listChatSubagents(chat.tool, chat.id)
      .then((list) => alive && setSaved({ key, subs: list }))
      .catch(() => {});
    return () => void (alive = false);
  }, [key, chat.tool, chat.id, liveIds, live.doneCount]);
  const earlier = saved.key === key ? saved.subs.filter((s) => !running.some((r) => r.id === s.id)) : [];
  return [...earlier, ...running];
}

/** "1 working · 3 done": how the subagents stand, for the row's header. */
export function subagentSummary(subs: Subagent[]): string {
  const count = (...of: Subagent["status"][]) => subs.filter((s) => of.includes(s.status)).length;
  const parts: [number, string][] = [
    [count("spawning", "running"), "working"],
    [count("done"), "done"],
    [count("stopped"), "stopped"],
    [count("failed"), "failed"],
  ];
  return parts
    .filter(([n]) => n > 0)
    .map(([n, word]) => `${n} ${word}`)
    .join(" · ");
}

/** One button per subagent, opening its tab (T-130). Claude Code's own say their tab can't open yet. */
export function SubagentList({ chat, subs }: { chat: ChatRef; subs: Subagent[] }) {
  const now = useNow(1000, subs.some(isLive));
  return (
    <ul className="flex flex-col gap-2">
      {subs.map((s) => (
        <li key={s.id}>
          <button
            type="button"
            onClick={() => openSubagentTab(chatKey(chat), s)}
            className="flex w-full cursor-pointer flex-col gap-0.5 rounded-sm text-left text-[12px] outline-none hover:bg-surface-raised focus-visible:shadow-focus"
          >
            <span className="sr-only">Open subagent: </span>
            <span className="flex w-full items-center gap-2">
              <StatusDot status={DOT[s.status]} />
              {s.hub && <ProviderDot provider={s.hub.provider} />}
              <span className="min-w-0 flex-1 truncate text-text-secondary" title={s.hub ? s.hub.model : s.description}>
                {s.hub ? memberName(s.hub) : s.description}
              </span>
              {s.startedMs > 0 && isLive(s) && (
                <span className="shrink-0 text-text-muted tabular-nums">{formatDuration(now - s.startedMs)}</span>
              )}
            </span>
            <span className="flex w-full items-center gap-2 pl-3.5 text-[11px] text-text-muted">
              <span className="shrink-0">{WORD[s.status]}</span>
              {s.hub ? (
                <>
                  <span className="min-w-0 truncate">{roleAccess(s.hub)}</span>
                  {s.hub.tokens > 0 && <span className="shrink-0 font-mono">{formatTokens(s.hub.tokens)} tokens</span>}
                </>
              ) : (
                s.agentType && (
                  <span className="inline-flex shrink-0 items-center gap-1 font-mono">
                    <Icon name="robot" size={11} className="text-text-tertiary" />
                    {s.agentType}
                  </span>
                )
              )}
              {!s.hub && s.background && <span className="shrink-0">background</span>}
              {s.activity && s.status !== "done" && <span className="min-w-0 truncate font-mono">{s.activity}</span>}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}
