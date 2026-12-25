// The checks of a QA run or of a pull request's CI as one framed list (T-161). A failed check starts open
// with what it says; when everything passed the list is one line until it is opened. Used by QaSection and
// CiSection in the Review view's Checks.
import { useState, type ReactNode } from "react";
import type { CheckState } from "../jobs/api";
import { ExpandRow } from "../ui";
import { checkMark } from "./display";
import { MarkIcon } from "./MarkIcon";

export interface CheckItem {
  name: string;
  command?: string;
  state: CheckState;
  duration?: string;
}

export function CheckList<T extends CheckItem>({
  checks,
  label,
  openRunning = false,
  details,
}: {
  checks: T[];
  label: string;
  /** A running check has output to watch, so it starts open too. */
  openRunning?: boolean;
  /** What an opened check shows. */
  details: (check: T) => ReactNode;
}) {
  const [showAll, setShowAll] = useState(false);
  /** What the owner opened or closed; the rest follows the check's state. */
  const [chosen, setChosen] = useState<Record<string, boolean>>({});
  const passed = checks.length > 0 && checks.every((c) => c.state === "pass");

  if (passed && !showAll)
    return (
      <Frame label={label}>
        <ExpandRow open={false} onToggle={() => setShowAll(true)} details={null}>
          <span className="flex items-center gap-3">
            <MarkIcon mark={checkMark("pass")} />
            <span className="shrink-0 text-text">
              {checks.length === 1 ? "The one check passed" : `All ${checks.length} passed`}
            </span>
            <span className="min-w-0 truncate text-[12px] text-text-muted">{checks.map((c) => c.name).join(", ")}</span>
          </span>
        </ExpandRow>
      </Frame>
    );
  return (
    <Frame label={label}>
      {checks.map((c) => {
        const mark = checkMark(c.state);
        const open = chosen[c.name] ?? (c.state === "fail" || (openRunning && c.state === "running"));
        return (
          <ExpandRow
            key={c.name}
            open={open}
            onToggle={() => setChosen((prev) => ({ ...prev, [c.name]: !open }))}
            details={details(c)}
          >
            <span className="flex items-center gap-3">
              <span className="flex w-3.5 shrink-0 justify-center">
                <MarkIcon mark={mark} />
              </span>
              <span className="min-w-0 flex-1 truncate text-text @2xl:w-56 @2xl:flex-none">
                {c.name}
                <span className="sr-only">, </span>
              </span>
              <span className="hidden min-w-0 flex-1 truncate font-mono text-[12px] text-text-muted @2xl:block">
                {c.command}
                <span className="sr-only">, </span>
              </span>
              <span
                className={`w-16 shrink-0 text-[12px] ${c.state === "fail" ? "text-danger" : c.state === "running" ? "text-accent" : "text-text-muted"}`}
              >
                {mark.word}
                <span className="sr-only">, </span>
              </span>
              <span className="w-14 shrink-0 text-right font-mono text-[11px] text-text-muted tabular-nums">
                {c.duration}
              </span>
            </span>
          </ExpandRow>
        );
      })}
    </Frame>
  );
}

/** The rounded frame around rows; the first row's hairline would double the frame's own. */
function Frame({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div
      role="group"
      aria-label={label}
      className="overflow-hidden rounded-lg border border-line bg-surface-card *:first:border-t-transparent"
    >
      {children}
    </div>
  );
}

/** The end of a check's output, or a sentence when there is none. */
export function CheckLog({ log, none }: { log: string | null | undefined; none: string }) {
  if (!log?.trim()) return <p>{none}</p>;
  return (
    <pre className="max-h-70 overflow-auto rounded-md border border-line bg-surface-sunk px-3 py-2 font-mono text-[12px] whitespace-pre-wrap text-text-secondary">
      {log.trimEnd()}
    </pre>
  );
}
