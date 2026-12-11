// Backups dialog (T-008): lists the hub's backups per config file and starts a restore.
// Opened from the Extensions header; Restore asks the core for a plan, which ExtensionsView
// shows in the preview dialog like any other write.
import { useEffect, useState } from "react";
import type { BackupEntry, BackupFile, Plan } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import { SourceChip } from "./ui";
import { Button, Dialog } from "../ui";

// "Today 14:32", "Yesterday 18:40" or "9 Dec 2026, 14:32", in local time.
function formatTime(unix: number): string {
  const d = new Date(unix * 1000);
  const hm = d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(new Date()) - day(d)) / 86400000);
  if (diff === 0) return `Today ${hm}`;
  if (diff === 1) return `Yesterday ${hm}`;
  const date = d.toLocaleDateString("en-GB", { day: "numeric", month: "short", year: "numeric" });
  return `${date}, ${hm}`;
}

export default function BackupsDialog({ onClose, onPlan }: { onClose: () => void; onPlan: (p: Plan) => void }) {
  const [files, setFiles] = useState<BackupFile[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    api
      .listBackups()
      .then((f) => live && setFiles(f))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, []);

  async function restore(entry: BackupEntry) {
    setBusy(true);
    setError(null);
    try {
      onPlan(await api.planChange({ op: "restoreBackup", backupId: entry.id }));
    } catch (e) {
      setError(errorText(e));
      setBusy(false);
    }
  }

  const empty = files !== null && files.every((f) => f.entries.length === 0);

  return (
    <Dialog
      open
      onClose={onClose}
      title="Backups"
      description="The hub keeps the last 20 per file. Restore shows a preview first."
      footer={
        <Button size="sm" onClick={onClose}>
          Close
        </Button>
      }
    >
        {!files && !error && <p className="text-text-muted">Loading</p>}
        {error && (
          <p role="alert" className="text-danger">
            {error}
          </p>
        )}
        {empty && <p className="text-text-muted">No backups yet. The hub makes one before every change it saves.</p>}

        {files
          ?.filter((f) => f.entries.length > 0)
          .map((f) => (
            <div key={f.file} className="mt-4">
              <div className="mb-1 flex items-center gap-2">
                <SourceChip tool={f.tool} />
                <span className="min-w-0 font-mono text-[11px] break-all">{f.file}</span>
              </div>
              <ul className="rounded-lg border border-line">
                {f.entries.map((en) => (
                  <li key={en.id} className="flex items-center gap-2 border-b border-line px-3 py-2 last:border-b-0">
                    <div className="min-w-0 flex-1">
                      <div className="truncate">{en.label ?? "Backup"}</div>
                      <div className="text-[11px] text-text-muted">{formatTime(en.time)}</div>
                    </div>
                    {en.undoable && <span className="text-[11px] text-success">Undo available</span>}
                    <Button size="sm" disabled={busy} onClick={() => restore(en)}>
                      Restore
                    </Button>
                  </li>
                ))}
              </ul>
            </div>
          ))}

        <p className="mt-4 text-[11px] text-text-muted">
          Restore brings back the extension settings in this file from the backup. Other settings in the file stay as
          they are.
        </p>
    </Dialog>
  );
}
