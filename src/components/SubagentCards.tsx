// Inline cards for the subagents a chat's agent started through the hub (T-130): one small card per
// subagent with its model, state and brief, and Open for its tab. Drawn under the reply by ChatView;
// they come from the live run, so a reloaded transcript shows only the plain tool step.
import type { ChatRef, Subagent } from "../chats/api";
import { chatKey } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Badge, Button } from "../ui";
import { ProviderDot, SUBAGENT_STATE, hubLine, isLive, openSubagentTab } from "./SubagentParts";

export function SubagentCards({ chat }: { chat: ChatRef }) {
  const subs = (useLiveChat(chat).subagents ?? []).filter((s) => s.hub);
  const now = useNow(1000, subs.some(isLive));
  if (subs.length === 0) return null;
  return (
    <>
      {subs.map((s) => (
        <SubagentCard key={s.id} sub={s} now={now} onOpen={() => openSubagentTab(chatKey(chat), s)} />
      ))}
    </>
  );
}

function SubagentCard({ sub, now, onOpen }: { sub: Subagent; now: number; onOpen: () => void }) {
  const hub = sub.hub;
  if (!hub) return null;
  const state = SUBAGENT_STATE[sub.status];
  const brief = hub.brief.split("\n").find((l) => l.trim()) ?? "";
  const time = isLive(sub) && sub.startedMs > 0 ? ` · ${formatDuration(now - sub.startedMs)}` : "";
  return (
    <div className="flex flex-col gap-1.5 rounded-lg border border-line bg-surface-card px-3 py-2.5 text-[12px]">
      <div className="flex items-center gap-2">
        <ProviderDot provider={hub.provider} />
        <span className="min-w-0 truncate font-medium text-text" title={hub.model}>
          {hub.model}
        </span>
        <span className="min-w-0 flex-1 truncate text-text-muted" title={hubLine(hub)}>
          · {hubLine(hub)}
        </span>
        <Badge dot={state.status} tone={sub.status === "failed" ? "danger" : "neutral"}>
          {state.word}
          {time}
        </Badge>
        <Button size="sm" variant="ghost" onClick={onOpen} aria-label={`Open ${hub.model}`}>
          Open
        </Button>
      </div>
      {brief && (
        <p className="truncate pl-4 text-text-muted" title={brief}>
          “{brief}”
        </p>
      )}
    </div>
  );
}
