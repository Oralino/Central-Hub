// The job's live log: one line per agent event, newest at the bottom, kept scrolled to the end.
import { useEffect, useRef } from "react";
import { Button, SectionHeader } from "../ui";

/** What a log line is, so the Terminals dock can draw it (T-094). Absent means plain text. */
export type LogKind = "tool" | "text" | "refused" | "failed" | "done" | "info";

export interface LogEntry {
  id: string;
  kind?: LogKind;
  ts: string;
  agentId: string;
  who: string;
  textClass: string;
  text: string;
}

export function LiveLog({
  entries,
  agentName,
  onClearFilter,
  visible,
}: {
  entries: LogEntry[];
  /** The agent the log is filtered to, or null for all agents. */
  agentName: string | null;
  onClearFilter: () => void;
  /** Scrolls to the end again when the screen comes back into view. */
  visible: boolean;
}) {
  const boxRef = useRef<HTMLDivElement>(null);
  const lastId = entries[entries.length - 1]?.id;

  useEffect(() => {
    const box = boxRef.current;
    if (box) box.scrollTop = box.scrollHeight;
  }, [lastId, agentName, visible]);

  return (
    <div className="flex min-h-0 flex-col gap-2.5">
      <SectionHeader
        title="Live log"
        meta={agentName ?? "all agents"}
        action={
          agentName ? (
            <Button variant="ghost" size="sm" onClick={onClearFilter}>
              Clear filter
            </Button>
          ) : undefined
        }
      />
      <div
        ref={boxRef}
        aria-live="polite"
        className="min-h-0 flex-1 space-y-1 overflow-y-auto rounded-lg border border-line bg-surface-sunk p-3.5 font-mono text-[12px] leading-[1.65]"
      >
        {entries.length === 0 ? (
          <div className="text-text-muted">
            {agentName ? `No log lines yet for ${agentName}.` : "Waiting for agent activity…"}
          </div>
        ) : (
          entries.map((entry) => (
            <div key={entry.id} className="flex gap-2.5">
              <span className="shrink-0 text-text-muted tabular-nums">{entry.ts}</span>
              <span className={`shrink-0 ${entry.textClass}`}>{entry.who}</span>
              <span className="break-all text-text-secondary">{entry.text}</span>
            </div>
          ))
        )}
      </div>
    </div>
  );
}
