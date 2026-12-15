import { memo, useEffect, useRef } from "react";
import type { ChatRef } from "../chats/api";
import { useLiveChat, type LiveItem } from "../chats/liveRuns";
import { formatElapsed } from "../lib/format";
import { formatDuration } from "../lib/time";
import { useNow } from "../lib/useNow";
import { Icon, Spinner, type IconName } from "../ui";
import { currentActivity, liveThought, stepLine } from "./ActivityTrail";
import type { WorkTile } from "./ChatWorkTiles";

/**
 * What the agent is doing and has done in the open chat (T-083 Steps, with T-072's live line), as
 * the Steps tile (T-122). The tile shows how many tool calls the chat made, with a spinner and
 * "working 0:42" while a reply runs. Its detail leads with the current step (or how long the last
 * reply took), then every tool call since the app opened the chat, scrolling, newest at the bottom.
 */
export function useStepsTile(chat: ChatRef): WorkTile {
  // The live chat changes on every streamed delta; the detail gets only what it shows, as values
  // that stay equal between deltas, so it re-renders on a new step or when a reply starts or ends.
  const live = useLiveChat(chat);
  const running = !!live.run;
  const activity = running ? currentActivity(live.items) : null;
  // Between steps the agent is thinking or writing; only a live thought says "Thinking…" (T-116).
  const thinking = running && !activity && liveThought(live.items) !== null;
  const worked = running ? null : lastWorked(live.items);
  const steps = live.steps ?? [];
  const startedAt = live.run?.startedAt ?? null;
  return {
    key: "steps",
    label: "Steps",
    value: (
      <>
        {running && <Spinner size={13} />}
        {steps.length === 0 && !running ? <span className="text-text-muted">0</span> : steps.length}
      </>
    ),
    sub: running ? <WorkingFor startedAt={startedAt} /> : steps.length === 1 ? "tool call" : "tool calls",
    body: (
      <StepsBody
        steps={live.steps}
        running={running}
        activityIcon={activity?.icon ?? null}
        activityText={activity?.text ?? (running ? (thinking ? "Thinking…" : "Working…") : null)}
        workedSeconds={worked?.seconds ?? null}
        workedAt={worked?.at ?? null}
      />
    ),
  };
}

/** "working 0:42", ticking each second. */
function WorkingFor({ startedAt }: { startedAt: number | null }) {
  const now = useNow(1000);
  return <>working{startedAt ? ` ${formatElapsed(Math.floor((now - startedAt) / 1000))}` : ""}</>;
}

/** The last "worked" line, scanning back without copying the list. */
function lastWorked(items: LiveItem[]): { seconds: number; at?: number } | null {
  for (let i = items.length - 1; i >= 0; i--) {
    const it = items[i];
    if (it.kind === "worked") return it;
  }
  return null;
}

const StepsBody = memo(function StepsBody({
  steps: liveSteps,
  running,
  activityIcon,
  activityText,
  workedSeconds,
  workedAt,
}: {
  steps: { tool: string; detail: string; at: number }[] | undefined;
  running: boolean;
  activityIcon: IconName | null;
  activityText: string | null;
  workedSeconds: number | null;
  workedAt: number | null;
}) {
  const steps = liveSteps ?? [];
  const now = useNow(running ? 1000 : 30_000);
  const box = useRef<HTMLUListElement>(null);
  useEffect(() => {
    const el = box.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [steps.length]);

  return (
    <>
      {running ? (
        <div className="flex min-w-0 items-center gap-2 text-[13px] text-text">
          <Icon name={activityIcon ?? "sparkle"} size={14} className="shrink-0 text-text-tertiary" />
          <span className="min-w-0 flex-1 truncate">{activityText ?? "Thinking…"}</span>
        </div>
      ) : (
        <span className="text-[12px] text-text-secondary">
          {workedSeconds !== null
            ? `Last reply took ${formatElapsed(workedSeconds)}${
                workedAt ? `, ${now - workedAt < 60_000 ? "just now" : `${formatDuration(now - workedAt)} ago`}` : ""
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
    </>
  );
});
