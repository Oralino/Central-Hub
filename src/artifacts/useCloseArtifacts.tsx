// Closing artifact tabs (T-076, T-077): a terminal whose command is still running asks first, and so
// does a file with edits that aren't saved (T-151). Used by App (side panel tabs and toolbar) and
// ArtifactPanel (the Jobs drawer), so every close path goes through the same check. The terminal's
// code loads only when a terminal is closed.
import { useCallback, useState, type ReactNode } from "react";
import { ConfirmDialog } from "../ui";
import { artifactsSnapshot, closeArtifact, isUnsaved } from "./store";

interface Asking {
  ids: string[];
  /** Titles of the files with unsaved edits. */
  unsaved: string[];
  busyTerminal: boolean;
}

export function useCloseArtifacts(): { closeTabs: (ids: string[]) => void; dialog: ReactNode } {
  const [asking, setAsking] = useState<Asking | null>(null);
  const closeTabs = useCallback((ids: string[]) => {
    void (async () => {
      const terminals = ids.filter((id) => id.startsWith("terminal:"));
      let busyTerminal = false;
      if (terminals.length) {
        const { terminalBusy } = await import("../terminal/sessions");
        busyTerminal = (await Promise.all(terminals.map((id) => terminalBusy(id)))).some(Boolean);
      }
      const unsaved = artifactsSnapshot()
        .open.filter((a) => ids.includes(a.id) && isUnsaved(a.id))
        .map((a) => a.title);
      if (busyTerminal || unsaved.length) return setAsking({ ids, unsaved, busyTerminal });
      ids.forEach(closeArtifact);
    })();
  }, []);
  const files = asking?.unsaved ?? [];
  const onlyTerminal = files.length === 0;
  const dialog = (
    <ConfirmDialog
      open={asking !== null}
      title={onlyTerminal ? "Close the terminal?" : "Close without saving?"}
      tone="danger"
      confirmLabel={onlyTerminal ? "Close terminal" : "Close without saving"}
      cancelLabel="Keep it open"
      onCancel={() => setAsking(null)}
      onConfirm={() => {
        asking?.ids.forEach(closeArtifact);
        setAsking(null);
      }}
    >
      {files.length > 0 && (
        <p>
          {files.length === 1 ? `${files[0]} has edits` : `${files.join(", ")} have edits`} that aren't saved. Closing
          loses them.
        </p>
      )}
      {asking?.busyTerminal && (
        <p>
          A command is still running in {onlyTerminal ? "it" : "a terminal"}. Closing the terminal ends the shell and
          the command, and the output is lost.
        </p>
      )}
    </ConfirmDialog>
  );
  return { closeTabs, dialog };
}
