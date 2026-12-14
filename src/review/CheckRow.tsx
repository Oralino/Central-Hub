// One check of a QA run (T-092): state icon and word, name, the command it runs, how long it took,
// and under it the end of its output (live while it runs, kept when it failed) with its actions.
import type { ReactNode } from "react";
import type { CheckState } from "../jobs/api";
import { checkMark } from "./display";
import { MarkIcon } from "./MarkIcon";

export function CheckRow({
  name,
  command,
  state,
  duration,
  log,
  children,
}: {
  name: string;
  command?: string;
  state: CheckState;
  duration?: string;
  /** The end of the check's output; shown while it runs and when it failed. */
  log?: string;
  /** Actions under the log, such as Send to agent. */
  children?: ReactNode;
}) {
  const mark = checkMark(state);
  const showLog = !!log?.trim() && (state === "running" || state === "fail");
  return (
    <li className="flex flex-col">
      <div className="flex items-center gap-3 px-4 py-2.5">
        <span className="flex w-5 shrink-0 justify-center">
          <MarkIcon mark={mark} />
        </span>
        <span className="flex min-w-0 flex-1 flex-col">
          <span className={`truncate text-[13px] ${state === "fail" ? "font-medium text-danger" : "text-text"}`}>
            {name}
          </span>
          {command && <span className="truncate font-mono text-[11px] text-text-muted">{command}</span>}
        </span>
        {duration && <span className="font-mono text-[11px] text-text-muted tabular-nums">{duration}</span>}
        <span className="w-16 text-[12px] text-text-secondary">{mark.word}</span>
      </div>
      {showLog && (
        <pre
          aria-live={state === "running" ? "polite" : undefined}
          className="mx-4 mb-3 max-h-60 overflow-auto rounded-md border border-line bg-surface-sunk px-3 py-2 font-mono text-[11px] whitespace-pre-wrap text-text-secondary"
        >
          {log?.trimEnd()}
        </pre>
      )}
      {children && <div className="flex flex-col gap-2 px-4 pb-3">{children}</div>}
    </li>
  );
}
