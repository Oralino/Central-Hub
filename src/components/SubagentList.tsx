import { useEffect, useState } from "react";
import type { ChatRef, Subagent } from "../chats/api";
import { api } from "../chats/client";
import { groupByMember, type MemberRuns } from "../chats/memberRuns";
import { useLiveChat } from "../chats/liveRuns";
import { chatKey } from "../chats/api";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { parseRouterModel } from "../providers/display";
import { Icon, ListRow, ProviderMark, StatusDot, providerName, toProvider } from "../ui";
import type { Status } from "../ui/StatusDot";
import { isLive, needsOwner, openSubagentTab } from "./SubagentParts";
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

/**
 * One row per member with its latest state, runs and tokens (T-156), however often it was started.
 * A row opens to its runs, and a run opens its tab (T-130); a member with one run opens it at once.
 * What is running shows without opening the row. Drawn by `ChatTeamSection`.
 */
export function SubagentList({ chat, subs }: { chat: ChatRef; subs: Subagent[] }) {
  const now = useNow(1000, subs.some(isLive));
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const toggle = (key: string) =>
    setOpen((prev) => {
      const next = new Set(prev);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  return (
    <ul className="-mx-2 flex flex-col gap-1">
      {groupByMember(subs).map((group) => {
        const single = group.runs.length === 1;
        const expanded = !single && open.has(group.key);
        const shown = expanded ? group.runs : group.live;
        return (
          <li key={group.key}>
            <MemberRow
              group={group}
              expanded={single ? undefined : expanded}
              onClick={() => (single ? openSubagentTab(chatKey(chat), group.runs[0]) : toggle(group.key))}
            />
            {shown.length > 0 && (
              <ul aria-label={`Runs of ${group.name}`} className="ml-3 flex flex-col border-l border-line-strong pl-1">
                {shown.map((s) => (
                  <li key={s.id}>
                    <RunRow sub={s} now={now} onClick={() => openSubagentTab(chatKey(chat), s)} />
                  </li>
                ))}
              </ul>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** A member: state, logo, name and number of runs, then what it may do and its tokens in all. */
function MemberRow({
  group,
  expanded,
  onClick,
}: {
  group: MemberRuns;
  /** Undefined when the row opens its only run instead of a list. */
  expanded: boolean | undefined;
  onClick: () => void;
}) {
  const latest = group.live.find((s) => s.status === "running") ?? group.live[0] ?? group.runs[0];
  const routerEntry =
    latest.hub?.provider === "router"
      ? parseRouterModel(latest.hub.modelKey.replace(/^local:router:|^router:/, "") || latest.hub.model)
      : null;
  const provider = latest.hub && !routerEntry ? toProvider(latest.hub.provider) : null;
  const word = group.live.length > 1 ? `${group.live.length} working` : WORD[latest.status];
  // The state word already says it when the only failure is the latest run.
  const failures = group.failed > (latest.status === "failed" ? 1 : 0);
  return (
    <ListRow
      pointer
      title={latest.hub ? (routerEntry ? routerEntry.modelName : latest.hub.model) : group.name}
      aria-expanded={expanded}
      onClick={onClick}
      lead={
        <span className="flex items-center gap-2">
          <StatusDot status={DOT[latest.status]} />
          {routerEntry ? (
            <ProviderMark
              provider={routerEntry.entryId ?? "router"}
              name={routerEntry.entryId ? providerName(routerEntry.entryId) : "Central API"}
              size="sm"
            />
          ) : provider ? (
            <ProviderMark provider={provider} size="sm" />
          ) : (
            <Icon name="robot" size={13} />
          )}
        </span>
      }
      detail={
        <>
          {word}
          {failures && (
            <>
              {" · "}
              <span className="text-danger">{group.failed} failed</span>
            </>
          )}
          {group.runs.some(needsOwner) && " · changes to merge"}
          {latest.hub && ` · ${latest.hub.access === "write" ? "can edit" : "read only"}`}
          {group.tokens > 0 && (
            <>
              {" · "}
              <span className="font-mono">{formatTokens(group.tokens)} tok</span>
            </>
          )}
        </>
      }
      trail={
        <span className="flex items-center gap-1.5 text-[11px] text-text-muted tabular-nums">
          {group.runs.length} {group.runs.length === 1 ? "run" : "runs"}
          {expanded === undefined ? (
            <span className="w-3" />
          ) : (
            <Icon
              name="chev-r"
              size={12}
              className={`transition-transform duration-[120ms] motion-reduce:transition-none ${expanded ? "rotate-90" : ""}`}
            />
          )}
        </span>
      }
    >
      {group.name}
    </ListRow>
  );
}

/** One run: what it was asked, then its time while it works or its tokens; its last step unless it finished. */
function RunRow({ sub, now, onClick }: { sub: Subagent; now: number; onClick: () => void }) {
  const tokens = sub.hub?.tokens ?? 0;
  const notes = [needsOwner(sub) && "changes to merge", sub.status !== "done" && sub.activity].filter(Boolean);
  return (
    <ListRow
      pointer
      title={sub.description}
      onClick={onClick}
      lead={<StatusDot status={DOT[sub.status]} />}
      detail={notes.length > 0 ? notes.join(" · ") : undefined}
      trail={
        <span className="font-mono text-[11px] text-text-muted">
          {isLive(sub)
            ? sub.startedMs > 0 && formatDuration(now - sub.startedMs)
            : tokens > 0 && `${formatTokens(tokens)} tok`}
        </span>
      }
    >
      <span className="sr-only">{WORD[sub.status]}: </span>
      {sub.description || sub.agentType || "Subagent"}
    </ListRow>
  );
}
