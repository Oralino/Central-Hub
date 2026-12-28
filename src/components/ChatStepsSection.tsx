import { memo, useEffect, useRef, useState } from "react";
import type { ChatRef } from "../chats/api";
import { useLiveChat, type LiveItem } from "../chats/liveRuns";
import { formatElapsed } from "../lib/format";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Button, Icon, PanelBlock, StatusDot, type IconName } from "../ui";
import { currentActivity, liveThought, stepLine } from "../chats/steps";

/** Steps shown before "All N steps". */
const SHOWN = 3;

/**
 * What the agent is doing and has done in the open chat (T-083, T-072), the first block of Overview's
 * Now box: "Working 0:42" or how long the last reply took, then the newest tool calls, newest last.
 * "All N steps" lists every call since the app opened the chat.
 */
export function ChatStepsSection({ chat }: { chat: ChatRef }) {
  // The live chat changes on every streamed delta; the row gets only what it shows, as values
  // that stay equal between deltas, so it re-renders on a new step or when a reply starts or ends.
  const live = useLiveChat(chat);
  const running = !!live.run;
  const activity = running ? currentActivity(live.items) : null;
  // Between steps the agent is thinking or writing; only a live thought says "Thinking…" (T-116).
  const thinking = running && !activity && liveThought(live.items) !== null;
  const worked = running ? null : lastWorked(live.items);
  return (
    <StepsRow
      steps={live.steps}
      running={running}
      startedAt={live.run?.startedAt ?? null}
      activityIcon={activity?.icon ?? null}
      activityText={activity?.text ?? (running ? (thinking ? "Thinking…" : "Working…") : null)}
      workedSeconds={worked?.seconds ?? null}
      workedAt={worked?.at ?? null}
    />
  );
}

/** The last "worked" line, scanning back without copying the list. */
function lastWorked(items: LiveItem[]): { seconds: number; at?: number } | null {
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "worked") return it;
  }
  return null;
}

const StepsRow = memo(function StepsRow({
  steps: liveSteps,
  running,
  startedAt,
  activityIcon,
  activityText,
  workedSeconds,
  workedAt,
}: {
  steps: { tool: string; detail: string; summary?: string; at: number; denied?: boolean }[] | undefined;
  running: boolean;
  startedAt: number | null;
  activityIcon: IconName | null;
  activityText: string | null;
  workedSeconds: number | null;
  workedAt: number | null;
}) {
  const steps = liveSteps ?? [];
  const now = useNow(running ? 1000 : 30_000);
  const [all, setAll] = useState(false);
  const box = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [steps.length, all]);
  const from = all ? 0 : Math.max(0, steps.length - SHOWN);

  return (
    <PanelBlock>
      <div className="flex min-h-7 items-center gap-2">
        <StatusDot status={running ? "running" : workedSeconds !== null ? "done" : "idle"} />
        <span className="font-medium text-text">
          {running ? "Working" : workedSeconds !== null ? "Finished" : "Waiting for your message"}
        </span>
        <span className="font-mono text-[12px] text-text-muted tabular-nums">
          {running
            ? startedAt && formatElapsed(Math.floor((now - startedAt) / 1000))
            : workedSeconds !== null && formatElapsed(workedSeconds)}
        </span>
        {!running && workedAt && (
          <span className="min-w-0 truncate text-[12px] text-text-muted">
            {now - workedAt < 60_000 ? "just now" : `${formatDuration(now - workedAt)} ago`}
          </span>
        )}
        {steps.length > SHOWN && (
          <span className="ml-auto">
            <Button variant="ghost" size="sm" aria-expanded={all} onClick={() => setAll(!all)}>
              {all ? `Last ${SHOWN}` : `All ${steps.length} steps`}
            </Button>
          </span>
        )}
      </div>
      {(steps.length > 0 || running) && (
        <ul ref={box} aria-label="Tool calls" className="flex max-h-56 flex-col gap-1.5 overflow-y-auto text-[12px]">
          {steps.slice(from).map((s, i) => {
            const current = running && !!activityIcon && from + i === steps.length - 1;
            const line = stepLine(s, s.denied ? "denied" : current ? "running" : undefined);
            return (
              <li key={from + i} className="flex min-w-0 items-center gap-2 whitespace-nowrap">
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
          {/* Between tool calls the agent thinks or writes. */}
          {running && !activityIcon && (
            <li className="flex items-center gap-2 text-text-secondary">
              <Icon name="sparkle" size={12} className="shrink-0 text-accent" />
              {activityText}
            </li>
          )}
        </ul>
      )}
    </PanelBlock>
  );
});
