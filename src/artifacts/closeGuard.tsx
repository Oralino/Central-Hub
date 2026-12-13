// Closing a terminal tab whose command is still running asks first (T-076). One guard for every
// place that closes artifact tabs: the side panel's tabs and toolbar (T-077) and the Jobs drawer.
import { useSyncExternalStore } from "react";
import { ConfirmDialog } from "../ui";
import { closeArtifact } from "./store";

let pending: string[] | null = null;
const listeners = new Set<() => void>();
const setPending = (ids: string[] | null) => {
  pending = ids;
  listeners.forEach((l) => l());
};

/** Closes the tabs, unless one is a terminal with a command running: then the dialog asks first. */
export async function closeArtifactsGuarded(ids: string[]) {
  const terminals = ids.filter((id) => id.startsWith("terminal:"));
  if (terminals.length) {
    // Loaded only now, so the terminal's code stays out of the main chunk.
    const { terminalBusy } = await import("../terminal/sessions");
    const busy = await Promise.all(terminals.map((id) => terminalBusy(id)));
    if (busy.some(Boolean)) return setPending(ids);
  }
  ids.forEach(closeArtifact);
}

/** Rendered once by the app. */
export function CloseGuardDialog() {
  const ids = useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => pending,
  );
  return (
    <ConfirmDialog
      open={ids !== null}
      title="Close the terminal?"
      tone="danger"
      confirmLabel="Close terminal"
      cancelLabel="Keep it open"
      onCancel={() => setPending(null)}
      onConfirm={() => {
        ids?.forEach(closeArtifact);
        setPending(null);
      }}
    >
      A command is still running in it. Closing the terminal ends the shell and the command, and the output is lost.
    </ConfirmDialog>
  );
}
