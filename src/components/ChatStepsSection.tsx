import { useEffect, useRef } from "react";
import type { ChatRef } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { formatElapsed } from "../lib/format";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Icon, LedgerRow, StatusDot } from "../ui";
import { currentActivity, stepLine } from "./ActivityTrail";

/**
 * What the agent is doing and has done in the open chat (T-083 Steps, with T-072's live line).
 * Closed, the line says "Working 0:42" while a reply runs, or how many tool calls the chat made.
 * Open, it leads with the current step (or how long the last reply took), then every tool call
 * since the app opened the chat, scrolling, newest at the bottom. It opens by itself while a
 * reply runs, until the owner opens or closes it.
 */
export function ChatStepsSection({ chat }: { chat: ChatRef }) {
  const live = useLiveChat(chat);
  const steps = live.steps ?? [];
  const running = !!live.run;
  const startedAt = live.run?.startedAt ?? null;
  const now = useNow(running ? 1000 : 30_000);
  const box = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [steps.length]);

  const activity = running ? currentActivity(live.items) : null;
  const worked = [...live.items].reverse().find((it) => it.kind === "worked");
  const lastWorked = worked?.kind === "worked" ? worked : null;
  const calls = steps.length === 0 ? "None yet" : `${steps.length} ${steps.length === 1 ? "call" : "calls"}`;
  const value = running ? (
    <>
      <StatusDot status="running" />
      <span>Working{startedAt ? ` ${formatElapsed(Math.floor((now - startedAt) / 1000))}` : ""}</span>
    </>
  ) : (
    calls
  );

  return (
    <LedgerRow icon="tool" label="Steps" value={value} autoOpen={running} storageKey="hub.ledger.panel.steps">
      {running ? (
        <div className="flex min-w-0 items-center gap-2 text-[13px] text-text">
          <Icon name={activity?.icon ?? "sparkle"} size={14} className="shrink-0 text-text-tertiary" />
          <span className="min-w-0 flex-1 truncate">{activity?.text ?? "Thinking…"}</span>
        </div>
      ) : (
        <span className="text-[12px] text-text-secondary">
          {lastWorked
            ? `Last reply took ${formatElapsed(lastWorked.seconds)}${
                lastWorked.at
                  ? `, ${now - lastWorked.at < 60_000 ? "just now" : `${formatDuration(now - lastWorked.at)} ago`}`
                  : ""
              }.`
            : "Waiting for your next message."}
        </span>
      )}
      {steps.length === 0 ? (
        <p className="text-[12px] text-text-muted">The tools the agent runs in this chat are listed here.</p>
      ) : (
        <ul ref={box} aria-label="Tool calls" className="flex max-h-40 flex-col gap-1 overflow-y-auto text-[12px]">
          {steps.map((s, i) => {
            const line = stepLine(s.tool, s.detail);
            const current = running && i === steps.length - 1;
            return (
              <li key={i} className="flex min-w-0 items-center gap-2 whitespace-nowrap">
                <Icon
                  name={line.icon}
                  size={12}
                  className={`shrink-0 ${current ? "text-accent" : "text-text-muted"}`}
                />
                <span
                  className={`min-w-0 flex-1 truncate font-mono text-[11px] ${current ? "text-text" : "text-text-muted"}`}
                  title={s.detail}
                >
                  {line.text}
                </span>
                <span className="shrink-0 text-[11px] text-text-muted tabular-nums">
                  {formatDuration(Math.max(0, now - s.at))}
                </span>
              </li>
            );
          })}
        </ul>
      )}
    </LedgerRow>
  );
}
