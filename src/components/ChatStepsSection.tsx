import { useEffect, useRef } from "react";
import type { ChatRef } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";
import { Disclosure, StatusDot } from "../ui";

/**
 * The tool steps the agent ran in the open chat since the app opened it (T-083): a count on the
 * row, and a list that scrolls, newest at the bottom as in the chat, with the current one marked
 * while a reply runs.
 */
export function ChatStepsSection({ chat }: { chat: ChatRef }) {
  const live = useLiveChat(chat);
  const steps = live.steps ?? [];
  const running = !!live.run;
  const box = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [steps.length]);
  return (
    <Disclosure
      id="panel.steps"
      title="Steps"
      icon="tool"
      summary={steps.length === 0 ? "None yet" : `${steps.length} ${steps.length === 1 ? "call" : "calls"}`}
    >
      {steps.length === 0 ? (
        <p className="text-[12px] text-text-muted">The tools the agent runs in this chat are listed here.</p>
      ) : (
        <ul ref={box} aria-label="Tool calls" className="flex max-h-40 flex-col gap-1 overflow-y-auto text-[12px]">
          {steps.map((s, i) => (
            <li key={i} className="flex min-w-0 items-center gap-2 whitespace-nowrap">
              <StatusDot status={running && i === steps.length - 1 ? "running" : "queued"} />
              <span className="shrink-0 text-text">{s.tool}</span>
              <span className="min-w-0 truncate font-mono text-[11px] text-text-muted" title={s.detail}>
                {s.detail}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Disclosure>
  );
}
