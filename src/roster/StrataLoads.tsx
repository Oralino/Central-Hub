// The load settings of a Strata member's model, inside its Roster form (T-141, T-160): what happens when
// a chat needs the model and it isn't loaded. They belong to the model, so its members share them.
// MemberEditor keeps the edits and saves them with the member.
import { useEffect, useState } from "react";
import type { SavedLoad, StrataModel } from "../strata/api";
import { api as strataApi } from "../strata/client";
import { LoadRows, useFreeMemory } from "../strata/LoadRows";
import { loadSentence, memorySentence } from "../strata/loadSettings";
import { Button } from "../ui";

export interface StrataLoads {
  models: StrataModel[];
  saved: Record<string, SavedLoad>;
  /** The models loaded now. */
  loaded: string[];
}

// Strata takes about 3 s to list its models, so the last list shows at once while a new one is read.
let lastModels: StrataModel[] | null = null;
const readModels = () =>
  strataApi.strataModels().then((models) => {
    lastModels = models;
    return models;
  });

/** Reads the models ahead, so the first Strata member that opens finds them; RosterView calls it. */
export const warmStrataModels = () => void readModels().catch(() => undefined);

/** Strata's installed models and their saved settings, read while `on`; null until both are known. */
export function useStrataLoads(on: boolean): StrataLoads | null {
  const [loads, setLoads] = useState<StrataLoads | null>(null);
  useEffect(() => {
    if (!on) return;
    let alive = true;
    const fresh = readModels();
    // Without the saved settings the form would show the wrong ones, so it then shows none.
    Promise.all([lastModels ?? fresh, strataApi.strataSavedLoads(), strataApi.strataRuns().catch(() => [])])
      .then(([models, saved, runs]) => {
        if (alive) setLoads({ models, saved, loaded: runs.filter((r) => r.state === "ready").map((r) => r.id) });
        return fresh;
      })
      .then((models) => alive && setLoads((cur) => cur && { ...cur, models }))
      .catch(() => alive && setLoads((cur) => cur ?? { models: [], saved: {}, loaded: [] }));
    return () => void (alive = false);
  }, [on]);
  return loads;
}

export function StrataLoadSettings({
  model,
  loaded,
  value,
  onChange,
}: {
  model: StrataModel;
  loaded: boolean;
  value: SavedLoad;
  onChange: (next: SavedLoad) => void;
}) {
  const [open, setOpen] = useState(false);
  const memory = useFreeMemory();
  return (
    <div className="flex flex-col gap-2 border-t border-line pt-3">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5">
        <div className="min-w-0 flex-1 basis-72">
          <p className="text-text">{loadSentence(value)}</p>
          <p className="text-text-muted">
            {loaded ? "Loaded now, so changes count from the next load." : memorySentence(model, memory)}
            {open && " Every member on this model shares these settings."}
          </p>
        </div>
        <Button size="sm" aria-expanded={open} onClick={() => setOpen(!open)}>
          {open ? "Hide load settings" : "Load settings"}
        </Button>
      </div>
      {open && <LoadRows model={model} value={value} onChange={onChange} />}
    </div>
  );
}
