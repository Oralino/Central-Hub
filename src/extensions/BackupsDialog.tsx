// Backups dialog (T-008): lists the hub's backups per config file and starts a restore.
// Opened from the Extensions header; Restore asks the core for a plan, which ExtensionsView
// shows in the preview dialog like any other write.
import { useEffect, useState } from "react";
import type { BackupEntry, BackupFile, Plan } from "./api";
import { errorText } from "./api";
import { api } from "./client";
import Modal from "./Modal";
import { SourceChip } from "./ui";
import { buttonClass } from "../ui";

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
    <Modal label="Backups" onClose={onClose}>
      <div className="min-h-0 flex-1 overflow-y-auto p-4">
        <h2 className="text-[15px] font-medium">Backups</h2>
        <p className="mt-0.5 text-text-secondary">The hub keeps the last 20 per file. Restore shows a preview first.</p>

        {!files && !error && <p className="mt-3 text-text-muted">Loading</p>}
        {error && (
          <p role="alert" className="mt-3 text-danger">
            {error}
          </p>
        )}
        {empty && <p className="mt-3 text-text-muted">No backups yet. The hub makes one before every change it saves.</p>}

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
                    <button className={`${buttonClass({ size: "sm" })}`} disabled={busy} onClick={() => restore(en)}>
                      Restore
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          ))}

        <p className="mt-4 text-[11px] text-text-muted">
          Restore brings back the extension settings in this file from the backup. Other settings in the file stay as
          they are.
        </p>
      </div>
      <div className="flex justify-end border-t border-line px-4 py-3">
        <button className={buttonClass({ size: "sm" })} onClick={onClose}>
          Close
        </button>
      </div>
    </Modal>
  );
}
