// The owner's shell in a held agent's worktree (T-094). TaskPanel loads it on first use, which keeps xterm out
// of the main bundle. The terminal lives in terminal/sessions.ts, so it survives closing the task or leaving
// Jobs; JobsView closes it once the task is no longer held.
import "@xterm/xterm/css/xterm.css";
import { useEffect, useRef } from "react";
import { attachTerminal, openTerminal, useTerminalSession } from "../terminal/sessions";
import { heldShellKey } from "./display";

const SHELL_WORD = {
  starting: "Starting the shell",
  running: "Shell running",
  exited: "The shell has ended",
  failed: "The shell could not start",
} as const;

export function HeldShell({
  jobId,
  taskId,
  folder,
  label,
  takeFocus,
}: {
  jobId: string;
  taskId: string;
  folder: string;
  label: string;
  /** The owner has just taken over, so the shell gets the keyboard. */
  takeFocus: boolean;
}) {
  const key = heldShellKey(jobId, taskId);
  const shell = useTerminalSession(key);
  const box = useRef<HTMLDivElement>(null);
  const focus = useRef(takeFocus);

  useEffect(() => {
    if (!box.current) return;
    const before = document.activeElement as HTMLElement | null;
    // Makes the shell only the first time; later it finds the running one.
    openTerminal(key, folder);
    const detach = attachTerminal(key, box.current);
    if (!focus.current && before && before !== document.body) before.focus();
    focus.current = false;
    return detach;
  }, [key, folder]);

  return (
    <div className="flex flex-col gap-1.5">
      <div className="h-70 rounded-lg border border-line bg-surface-sunk px-3.5 py-3">
        <div ref={box} className="h-full w-full" aria-label={label} />
      </div>
      <p className="text-text-muted" role="status">
        {SHELL_WORD[shell.status]}
      </p>
    </div>
  );
}
