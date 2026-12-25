// Scrollable live output box for a job (T-161): one monospace line per agent event, newest at the
// bottom. Rendered by JobActivity and TaskPanel; follows new lines only while the reader is already at the end.
import { memo, useLayoutEffect, useRef } from "react";
import { Icon } from "../ui";
import { isOrchestratorAgent } from "./display";

/** What a log line is, so LiveLog can draw it (T-094). Absent means plain text. */
export type LogKind = "tool" | "text" | "refused" | "failed" | "done" | "info";

export interface LogEntry {
  id: string;
  kind?: LogKind;
  ts: string;
  agentId: string;
  /** The task the agent was on, when the core says so. */
  taskId?: string | null;
  who: string;
  textClass: string;
  text: string;
}

const NEAR_END_PX = 30;

// Memoised: the page around it renders every second while a job runs, and a log can be long.
export const LiveLog = memo(function LiveLog({
  entries,
  showAgent,
  label,
  visible,
  ended = false,
  className = "",
}: {
  entries: LogEntry[];
  showAgent: boolean;
  label: string;
  /** Jumps to the end again when the screen comes back into view. */
  visible: boolean;
  /** Nothing more will come, so an empty box says why instead of "yet". */
  ended?: boolean;
  className?: string;
}) {
  const boxRef = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);
  const last = entries[entries.length - 1];
  const lastId = last?.id;
  const lastLen = last?.text.length ?? 0;

  // Switching the target (label) or returning to the tab jumps straight to the latest output.
  useLayoutEffect(() => {
    if (!visible) return;
    pinned.current = true;
    const box = boxRef.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [label, visible]);

  // Follow new lines or streamed text only while the reader has not scrolled up.
  useLayoutEffect(() => {
    if (!visible || !pinned.current) return;
    const box = boxRef.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [entries.length, lastId, lastLen, visible]);

  function onScroll() {
    const box = boxRef.current;
    if (!box || box.clientHeight === 0) return;
    pinned.current = box.scrollHeight - box.scrollTop - box.clientHeight <= NEAR_END_PX;
  }

  return (
    <div
      ref={boxRef}
      role="log"
      // Quiet: an agent writes several lines a second, and each one would interrupt. The job's answer says what
      // matters; the output can be read at any time.
      aria-live="off"
      aria-label={label}
      tabIndex={0}
      onScroll={onScroll}
      className={`space-y-1 overflow-y-auto rounded-lg border border-line bg-surface-sunk p-3.5 font-mono text-[12px] leading-[1.65] outline-none select-text focus-visible:shadow-focus ${className}`}
    >
      {entries.length === 0 ? (
        <div className="text-text-muted">
          {ended ? "No output to show. It is kept only until Central closes." : "No output yet."}
        </div>
      ) : (
        entries.map((entry) => (
          <div key={entry.id} className="flex gap-2.5">
            <span className="shrink-0 text-text-muted tabular-nums">
              {entry.ts}
              <span className="sr-only select-none">, </span>
            </span>
            {showAgent && (
              <span className="shrink-0 text-text-muted">
                {isOrchestratorAgent({ id: entry.agentId }) ? "Lead" : entry.who}
                <span className="sr-only select-none">, </span>
              </span>
            )}
            <LogText entry={entry} />
            <span className="sr-only select-none">. </span>
          </div>
        ))
      )}
    </div>
  );
});

function LogText({ entry }: { entry: LogEntry }) {
  if (entry.kind === "tool") {
    const space = entry.text.search(/\s/);
    if (space === -1) return <span className="min-w-0 flex-1 font-medium break-words text-text">{entry.text}</span>;
    return (
      <span className="min-w-0 flex-1 break-words">
        <span className="font-medium text-text">{entry.text.slice(0, space)}</span>
        <span className="text-text-muted">{entry.text.slice(space)}</span>
      </span>
    );
  }
  if (entry.kind === "refused" || entry.kind === "failed") {
    return (
      <span className="inline-flex min-w-0 flex-1 items-start gap-1.5 break-words text-danger">
        <Icon name="alert" size={13} className="mt-0.75 shrink-0" />
        <span className="min-w-0">{entry.text}</span>
      </span>
    );
  }
  return <span className="min-w-0 flex-1 break-words text-text-secondary">{entry.text}</span>;
}
