// Closing artifact tabs (T-076, T-077): a terminal whose command is still running asks first.
// Used by App (side panel tabs and toolbar) and ArtifactPanel (the Jobs drawer), so every close
// path goes through the same check. The terminal's code loads only when a terminal is closed.
import { useCallback, useState, type ReactNode } from "react";
import { ConfirmDialog } from "../ui";
import { closeArtifact } from "./store";

export function useCloseArtifacts(): { closeTabs: (ids: string[]) => void; dialog: ReactNode } {
  const [confirmClose, setConfirmClose] = useState<string[] | null>(null);
  const closeTabs = useCallback((ids: string[]) => {
    void (async () => {
      const terminals = ids.filter((id) => id.startsWith("terminal:"));
      if (terminals.length) {
        const { terminalBusy } = await import("../terminal/sessions");
        const busy = await Promise.all(terminals.map((id) => terminalBusy(id)));
        if (busy.some(Boolean)) return setConfirmClose(ids);
      }
      ids.forEach(closeArtifact);
    })();
  }, []);
  const dialog = (
    <ConfirmDialog
      open={confirmClose !== null}
      title="Close the terminal?"
      tone="danger"
      confirmLabel="Close terminal"
      cancelLabel="Keep it open"
      onCancel={() => setConfirmClose(null)}
      onConfirm={() => {
        confirmClose?.forEach(closeArtifact);
        setConfirmClose(null);
      }}
    >
      A command is still running in it. Closing the terminal ends the shell and the command, and the output is lost.
    </ConfirmDialog>
  );
  return { closeTabs, dialog };
}
