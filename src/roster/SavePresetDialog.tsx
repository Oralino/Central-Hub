import { useEffect, useRef, useState, type FormEvent } from "react";
import { useDialogFocus } from "../components/useDialogFocus";
import { slugifyId, type AgentSpec, type RosterPreset } from "./api";
import { Icon } from "../ui";

interface SavePresetDialogProps {
  open: boolean;
  activePreset: RosterPreset | null;
  allPresets: RosterPreset[];
  agents: AgentSpec[];
  saving: boolean;
  onClose: () => void;
  onConfirm: (id: string, name: string) => void;
}

function uniquePresetId(name: string, allPresets: RosterPreset[]): string {
  const base = slugifyId(name, "preset");
  const existing = new Set(allPresets.map((p) => p.id));
  if (!existing.has(base)) return base;
  for (let i = 2; i < 1000; i += 1) {
    const candidate = `${base}-${i}`;
    if (!existing.has(candidate)) return candidate;
  }
  return `${base}-${Date.now().toString(36)}`;
}

export function SavePresetDialog({
  open,
  activePreset,
  allPresets,
  agents,
  saving,
  onClose,
  onConfirm,
}: SavePresetDialogProps) {
  const canUpdate = Boolean(activePreset && !activePreset.builtIn);
  const [mode, setMode] = useState<"new" | "update">("new");
  const [name, setName] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    if (canUpdate && activePreset) {
      setMode("update");
      setName(activePreset.name);
    } else {
      setMode("new");
      setName(activePreset ? `${activePreset.name} custom` : "");
    }
    setError(null);
  }, [open, activePreset, canUpdate]);

  // Focus trap, Escape to close, focus back to the opener on close.
  const dialogRef = useRef<HTMLDivElement>(null);
  useDialogFocus(open, dialogRef, onClose);

  if (!open) return null;

  const totalInstances = agents.reduce((sum, a) => sum + a.count, 0);

  function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const trimmed = name.trim();
    if (!trimmed) {
      setError("Enter a name for this preset.");
      return;
    }
    const id =
      mode === "update" && activePreset && !activePreset.builtIn
        ? activePreset.id
        : uniquePresetId(trimmed, allPresets);
    onConfirm(id, trimmed);
  }

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/35 p-4"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
    >
      <div
        ref={dialogRef}
        className="w-full max-w-[420px] overflow-hidden rounded-xl border border-line-strong bg-surface-overlay shadow-overlay"
        role="dialog"
        aria-modal="true"
        aria-labelledby="save-preset-title"
      >
        <div className="flex items-center justify-between border-b border-line px-4 py-3">
          <h2 id="save-preset-title" className="text-[14px] font-medium text-text">
            Save roster preset
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-lg p-1 text-text-secondary transition-colors hover:bg-surface-raised hover:text-text"
            aria-label="Close"
          >
            <Icon name="x" size={16} />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="space-y-3.5 p-4">
          {canUpdate && activePreset ? (
            <div className="space-y-1.5">
              <label className="flex cursor-pointer items-center gap-2 text-[12px] text-text">
                <input
                  type="radio"
                  name="preset-save-mode"
                  value="update"
                  checked={mode === "update"}
                  onChange={() => {
                    setMode("update");
                    setName(activePreset.name);
                  }}
                />
                <span>Update &ldquo;{activePreset.name}&rdquo;</span>
              </label>
              <label className="flex cursor-pointer items-center gap-2 text-[12px] text-text">
                <input
                  type="radio"
                  name="preset-save-mode"
                  value="new"
                  checked={mode === "new"}
                  onChange={() => {
                    setMode("new");
                    setName(`${activePreset.name} copy`);
                  }}
                />
                <span>Save as a new preset</span>
              </label>
            </div>
          ) : (
            <div className="rounded-lg border border-line bg-surface-card px-3 py-2 text-[11px] text-text-muted">
              Built-in presets stay unchanged. Saving creates a new custom preset you can edit or
              delete later.
            </div>
          )}

          <div>
            <label htmlFor="roster-preset-name" className="mb-1 block text-[11px] text-text-muted">
              Preset name
            </label>
            <input
              id="roster-preset-name"
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="e.g. Fast Rust squad"
              autoFocus
              className="h-8 w-full rounded-lg border border-line-strong bg-surface-overlay px-2.5 text-[13px] text-text placeholder:text-text-muted"
            />
          </div>

          <div className="rounded-lg border border-line bg-surface-card px-3 py-2 text-[11px] text-text-secondary">
            {agents.length} role{agents.length === 1 ? "" : "s"} ({totalInstances} agent
            {totalInstances === 1 ? "" : "s"} total) will be saved to{" "}
            <span className="font-mono">rosters.json</span>.
          </div>

          {error && (
            <p role="alert" className="text-[12px] text-danger">
              {error}
            </p>
          )}

          <div className="flex items-center justify-end gap-2 border-t border-line pt-3">
            <button
              type="button"
              onClick={onClose}
              className="h-8 rounded-lg border border-line-strong px-3 text-[12px] text-text transition-colors hover:bg-surface-raised"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={saving}
              className="h-8 rounded-lg bg-primary px-3.5 text-[12px] font-medium text-on-primary transition-opacity hover:opacity-90 disabled:opacity-60"
            >
              {saving ? "Saving…" : "Save preset"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
