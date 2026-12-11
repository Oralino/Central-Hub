import { useEffect, useState } from "react";
import { slugifyId, type AgentSpec, type RosterPreset } from "./api";
import { Button, Callout, Dialog, Field, Segmented } from "../ui";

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

  if (!open) return null;

  const totalInstances = agents.reduce((sum, a) => sum + a.count, 0);

  function handleSubmit() {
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

  function changeMode(next: "update" | "new") {
    if (!activePreset) return;
    setMode(next);
    setName(next === "update" ? activePreset.name : `${activePreset.name} copy`);
  }

  return (
    <Dialog
      open
      onClose={onClose}
      closeDisabled={saving}
      title="Save roster preset"
      size="sm"
      onSubmit={handleSubmit}
      footer={
        <>
          <Button size="sm" onClick={onClose} disabled={saving}>
            Cancel
          </Button>
          <Button variant="primary" size="sm" type="submit" busy={saving}>
            {saving ? "Saving…" : "Save preset"}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        {canUpdate && activePreset ? (
          <Segmented
            aria-label="Save as"
            size="sm"
            options={[
              { value: "update", label: `Update “${activePreset.name}”` },
              { value: "new", label: "Save as a new preset" },
            ]}
            value={mode}
            onChange={changeMode}
          />
        ) : (
          <Callout tone="info">
            Built-in presets stay unchanged. Saving creates a new custom preset you can edit or delete later.
          </Callout>
        )}

        <Field
          label="Preset name"
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="e.g. Fast Rust squad"
          autoFocus
          error={error ?? undefined}
          hint={
            <>
              {agents.length} role{agents.length === 1 ? "" : "s"} ({totalInstances} agent
              {totalInstances === 1 ? "" : "s"} total) will be saved to <span className="font-mono">rosters.json</span>.
            </>
          }
        />
      </div>
    </Dialog>
  );
}
