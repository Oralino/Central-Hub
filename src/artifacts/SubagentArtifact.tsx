// Subagent artifact (T-130): one subagent's own conversation, read only. For a subagent started through
// the hub it shows the brief, thinking, tool steps, replies and the answer, live while it runs. It reuses the
// chat's event reducer (`feedLiveEvents`) so the items are the ones a chat builds. Claude Code's own
// subagents can't be opened here yet. Opened from the Subagents row and the inline card.
import { useEffect, useRef, useState } from "react";
import { api } from "../chats/client";
import type { Subagent, SubagentEvent } from "../chats/api";
import { dropLive, feedLiveEvents, useLiveChat, type LiveItem } from "../chats/liveRuns";
import { ProviderDot, PROVIDER_LABEL, SUBAGENT_STATE, hubLine, isLive } from "../components/SubagentParts";
import { RulesList } from "../components/ChatRulesRow";
import { countRules } from "../lib/ruleCount";
import { formatTokens } from "../lib/format";
import { Button, Icon, LedgerRow, Markdown, StatusDot, Thought } from "../ui";
import type { BodyProps } from "./ArtifactPanel";
import type { ArtifactSpec } from "./store";

type SubSpec = Extract<ArtifactSpec, { kind: "subagent" }>;

export default function SubagentArtifact({ artifact }: BodyProps) {
  const spec = artifact.spec as SubSpec;
  if (!spec.hub)
    return (
      <p className="p-4 text-[12px] text-text-muted">
        Only subagents started through the hub can be opened here for now.
      </p>
    );
  return <HubSubagent spec={spec} />;
}

/** Loads the log, then follows the live events of one hub subagent (called by SubagentArtifact). */
function HubSubagent({ spec }: { spec: SubSpec }) {
  const key = `subagent:${spec.subagentId}`;
  const parent = useLiveChat(spec.chatKey);
  const inner = useLiveChat(key);
  const [logged, setLogged] = useState<Subagent | null>(null);
  // The newest status row sent on this subagent's own stream.
  const [row, setRow] = useState<Subagent | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [stopping, setStopping] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  // Stay at the end unless the owner scrolled up to read.
  const pinned = useRef(true);

  // Subscribe first and buffer live events, load the log, then apply the buffered and later events whose
  // `seq` is above the snapshot's, so none is lost or shown twice.
  useEffect(() => {
    let alive = true;
    let applied: number | null = null; // the snapshot's seq once the log is loaded
    const buffer: SubagentEvent[] = [];
    // A status row updates the header; anything else is part of the conversation.
    const take = (e: SubagentEvent) => {
      if (e.event.kind === "subagent") {
        const { kind: _kind, ...sub } = e.event;
        if (alive) setRow(sub);
      } else feedLiveEvents(key, [e.event]);
    };
    dropLive(key);
    const unlisten = api.onSubagentEvent((e) => {
      if (e.subagentId !== spec.subagentId) return;
      if (applied === null) buffer.push(e);
      else if (e.seq > applied) {
        applied = e.seq;
        take(e);
      }
    });
    // The log is read only once the listener is live, so no event falls between the two.
    unlisten
      .then(() => (alive ? api.getSubagentLog(spec.subagentId) : Promise.reject(new Error("closed"))))
      .then((log) => {
        if (!alive) return;
        feedLiveEvents(key, log.events);
        applied = log.seq;
        for (const e of buffer.sort((a, b) => a.seq - b.seq)) {
          if (e.seq <= applied) continue;
          applied = e.seq;
          take(e);
        }
        buffer.length = 0;
        setLogged(log.subagent);
      })
      .catch((e: unknown) => {
        if (alive) setError(typeof e === "string" ? e : "Couldn't open this subagent.");
      });
    return () => {
      alive = false;
      void unlisten.then((f) => f());
      dropLive(key);
    };
  }, [key, spec.subagentId]);

  // Newest first: the row on the subagent's own stream (the core sends each status change there too, so
  // this works after a new chat gets its id), then the chat's row, then the log's copy.
  const sub = row ?? parent.subagents?.find((s) => s.id === spec.subagentId) ?? logged;
  const hub = sub?.hub ?? logged?.hub ?? null;
  const live = sub ? isLive(sub) : false;
  const state = sub ? SUBAGENT_STATE[sub.status] : null;
  const lastItem = inner.items[inner.items.length - 1];
  useEffect(() => {
    const el = box.current;
    if (el && pinned.current) el.scrollTop = el.scrollHeight;
  }, [inner.items.length, lastItem]);
  useEffect(() => {
    if (!live) setStopping(false);
  }, [live]);

  const stop = () => {
    setStopping(true);
    api.cancelSubagent(spec.subagentId).catch(() => setStopping(false));
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex shrink-0 flex-col gap-1 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2">
          {hub && <ProviderDot provider={hub.provider} />}
          <span className="min-w-0 flex-1 truncate text-[13px] font-medium text-text" title={spec.title}>
            {hub?.model ?? spec.title}
          </span>
          {live && (
            <Button size="sm" variant="danger" icon="stop" busy={stopping} onClick={stop}>
              Stop
            </Button>
          )}
        </div>
        {hub && (
          <div className="truncate text-[11px] text-text-muted" title={hubLine(hub)}>
            {hubLine(hub)}
          </div>
        )}
      </div>
      <div
        ref={box}
        onScroll={(e) => {
          const el = e.currentTarget;
          pinned.current = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
        }}
        className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto px-4 py-3 text-[12px]"
      >
        {error && <p className="text-danger">{error}</p>}
        {hub && (
          <>
            <div className="text-[11px] text-text-muted">Brief from the main agent</div>
            <div className="self-start rounded-xl border border-line-strong bg-surface-raised px-3 py-2 break-words whitespace-pre-wrap text-text">
              {hub.brief}
            </div>
            {!!hub.rules?.length && (
              <LedgerRow icon="list" label="Rules" value={countRules(hub.rules)}>
                <RulesList rules={hub.rules} />
              </LedgerRow>
            )}
          </>
        )}
        {!error && sub && inner.items.length === 0 && (
          <p className="text-text-muted">
            {live ? "Waiting for the subagent to say something…" : "Nothing was recorded for this subagent."}
          </p>
        )}
        {inner.items.map((item, i) => (
          <Item key={i} item={item} />
        ))}
      </div>
      <div className="flex h-9 shrink-0 items-center gap-2 border-t border-line px-4 text-[11px] text-text-muted">
        {hub && hub.tokens > 0 && <span className="font-mono tabular-nums">{formatTokens(hub.tokens)} tokens</span>}
        {hub && <span className="truncate">{PROVIDER_LABEL[hub.provider]}</span>}
        <span className="flex-1" />
        {state && <StatusDot status={state.status} label={state.word} />}
      </div>
    </div>
  );
}

/** One conversation item, read only (called by HubSubagent). */
function Item({ item }: { item: LiveItem }) {
  switch (item.kind) {
    case "text":
      return <Markdown text={item.text} className="text-text-secondary" />;
    case "thinking":
      return (
        <Thought
          text={item.text}
          live={item.endedAt === null}
          seconds={item.endedAt === null ? null : Math.max(1, (item.endedAt - item.startedAt) / 1000)}
        />
      );
    case "tool":
      return (
        <div className="flex min-w-0 items-center gap-2 text-text-muted">
          <Icon name="chev-r" size={12} className="shrink-0" />
          <span className="shrink-0">{item.tool}</span>
          <span className="min-w-0 truncate font-mono text-text-secondary" title={item.detail}>
            {item.detail}
          </span>
        </div>
      );
    case "refused":
      return (
        <div className="text-warning">
          Refused {item.tool}
          {item.detail && <span className="font-mono"> {item.detail}</span>}
        </div>
      );
    case "notice":
      return <div className="text-text-muted">{item.text}</div>;
    case "failed":
      return <div className="text-danger">Failed: {item.error}</div>;
    case "stopped":
      return <div className="text-text-muted">Stopped.</div>;
    default:
      return null;
  }
}
