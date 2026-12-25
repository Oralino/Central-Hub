import { useState } from "react";
import { strataChanged } from "../system/localLoad";
import { Button, Callout, Dialog, inputClass } from "../ui";
import type { SavedLoad, StrataAsk, StrataModel } from "./api";
import { api } from "./client";
import { LoadRow, LoadRows, useFreeMemory } from "./LoadRows";
import { fitTo, freshLoad, memorySentence } from "./loadSettings";

/**
 * Asks how to load a Strata model (T-038, redesigned in T-160), opened by StrataLoadHost: when the owner
 * starts one, or, with `ask`, when a subagent waits for it ("Don't load" turns it down). Load model hands
 * the choices to the core (`strataLoad`), which writes Strata's run config and starts it; progress shows
 * elsewhere, so the dialog closes once the start is accepted. The Roster edits the saved settings itself.
 */
export function StrataLoadDialog({
  models,
  initialId,
  saved,
  ask,
  onClose,
}: {
  models: StrataModel[];
  /** The model whose Start was pressed */
  initialId: string;
  /** Saved load settings by model id; they prefill the form */
  saved: Record<string, SavedLoad>;
  /** The subagent waiting for this model */
  ask?: StrataAsk;
  /** Called with the id of the model whose load started, or with nothing when closed without loading */
  onClose: (startedId?: string) => void;
}) {
  const [load, setLoad] = useState<SavedLoad>(() => {
    const first = models.find((m) => m.id === initialId);
    const own = saved[initialId] ?? freshLoad(initialId);
    return first ? fitTo(first, own) : own;
  });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const memory = useFreeMemory();
  const model = models.find((m) => m.id === load.options.id) ?? models[0];
  if (!model) return null;

  // Another model starts from its own saved settings, else from the ones on screen.
  const pick = (next: StrataModel) => setLoad((cur) => fitTo(next, saved[next.id] ?? { ...cur, auto: false }));

  async function start() {
    if (busy) return;
    setBusy(true);
    setError(null);
    const next = fitTo(model, load);
    try {
      // Saved first: the load may take minutes, and the choice stands even if it fails.
      if (next.auto || saved[model.id]) await api.strataSaveLoad(next);
      await api.strataLoad(next.options);
      strataChanged();
      onClose(model.id);
    } catch (e) {
      setError(typeof e === "string" ? e : e instanceof Error ? e.message : "Couldn't start the model.");
      setBusy(false);
    }
  }

  return (
    <Dialog
      open
      onClose={() => onClose()}
      title={ask ? `Load ${model.id}?` : "Load a Strata model"}
      closeDisabled={busy}
      onSubmit={() => void start()}
      footer={
        <>
          <p className="min-w-0 flex-1 basis-0 text-[11px] text-text-muted">
            Uses Central's own Strata profile. Strata's app-1 isn't changed.
          </p>
          <Button size="sm" onClick={() => onClose()} disabled={busy}>
            {ask ? "Don't load" : "Cancel"}
          </Button>
          <Button size="sm" variant="primary" type="submit" busy={busy}>
            Load model
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-3">
        <div>
          {ask && (
            <p className="text-text">
              A {ask.role} subagent needs this model for "{ask.title}" and waits for you.
            </p>
          )}
          <p className="text-[12px] text-text-muted" aria-live="polite">
            {memorySentence(model, memory)}
          </p>
        </div>
        {ask?.reason && <Callout tone="danger">{ask.reason}</Callout>}
        {error && <Callout tone="danger">{error}</Callout>}
        <div>
          {!ask && (
            <LoadRow name="Model" hint={model.familyTitle}>
              {models.length > 1 ? (
                <div className="w-64 min-w-0">
                  <select
                    aria-label="Model"
                    value={model.id}
                    onChange={(e) => {
                      const next = models.find((m) => m.id === e.target.value);
                      if (next) pick(next);
                    }}
                    className={inputClass({ size: "sm", mono: true })}
                  >
                    {models.map((m) => (
                      <option key={m.id} value={m.id}>
                        {m.id}
                      </option>
                    ))}
                  </select>
                </div>
              ) : (
                <span className="min-w-0 truncate font-mono text-[12px] text-text-secondary">{model.id}</span>
              )}
            </LoadRow>
          )}
          <LoadRows model={model} value={load} onChange={setLoad} inDialog />
        </div>
      </div>
    </Dialog>
  );
}
