// The "Worktree folder" card of Settings, General: where new chat worktrees are made. A change is
// previewed first and only applies to new worktrees; the core moves and deletes nothing.
import { useCallback, useEffect, useState } from "react";
import { Button, Callout } from "../ui";
import { errorText, type WorktreeFolder } from "./api";
import { api } from "./client";

export function WorktreeFolderCard() {
  const [folder, setFolder] = useState<WorktreeFolder | null>(null);
  const [pending, setPending] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let live = true;
    api
      .getWorktreeFolder()
      .then((f) => live && setFolder(f))
      .catch((e) => live && setError(errorText(e)));
    return () => {
      live = false;
    };
  }, []);

  const apply = useCallback(async (path: string | null) => {
    setBusy(true);
    setError(null);
    try {
      setFolder(await api.setWorktreeFolder(path));
      setPending(null);
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  }, []);

  const change = async () => {
    setError(null);
    try {
      const picked = await api.pickWorktreeFolder();
      if (picked) setPending(picked);
    } catch (e) {
      setError(errorText(e));
    }
  };

  return (
    <div className="space-y-2.5 rounded-lg border border-line bg-surface-card p-3.5">
      <div>
        <div className="text-[13px] text-text">Worktree folder</div>
        <div className="text-[11px] text-text-muted">
          Where chat worktrees are made. Each one gets its own subfolder. A change applies to new worktrees only:
          existing ones stay where they are.
        </div>
      </div>
      <div className="flex items-center gap-2">
        <div
          className="h-8 min-w-0 flex-1 truncate rounded-md border border-line-strong bg-surface-sunk px-2.5 font-mono text-[12px] leading-8 text-text"
          title={folder?.path}
        >
          {folder?.path ?? "Reading…"}
        </div>
        <Button size="sm" icon="folder" onClick={() => void change()} disabled={!folder || busy}>
          Change…
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => void apply(null)}
          disabled={!folder || folder.isDefault || busy}
        >
          Reset to default
        </Button>
      </div>
      {pending && (
        <div className="space-y-2 rounded-md border border-line bg-surface-sunk px-3 py-2.5">
          <div className="text-[12px] text-text-secondary">
            New worktrees will go to <span className="font-mono break-all text-text">{pending}</span>.{" "}
            {folder && folder.inUse > 0
              ? `${folder.inUse} existing ${folder.inUse === 1 ? "worktree stays" : "worktrees stay"} where ${folder.inUse === 1 ? "it is" : "they are"}.`
              : "Nothing is moved."}
          </div>
          <div className="flex gap-2">
            <Button size="sm" variant="primary" busy={busy} onClick={() => void apply(pending)}>
              Use this folder
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setPending(null)} disabled={busy}>
              Cancel
            </Button>
          </div>
        </div>
      )}
      {error && <Callout tone="warning">{error}</Callout>}
      {folder && (
        <div className="text-[11px] text-text-muted">
          {folder.isDefault ? "Default folder. " : ""}
          {folder.inUse} {folder.inUse === 1 ? "worktree" : "worktrees"} in use. Pick a short path on a fast drive,
          outside any git repo.
        </div>
      )}
    </div>
  );
}
