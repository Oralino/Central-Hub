// What happens when a chat needs a Strata member whose model isn't loaded (T-141, T-144): ask, or
// load with the saved settings. Saved per model, so every member on it shares the choice.
import { useCallback, useEffect, useState } from "react";
import type { SavedLoad, StrataModel } from "../strata/api";
import { api as strataApi } from "../strata/client";
import { StrataLoadDialog } from "../strata/StrataLoadDialog";
import { Button, FormField, inputClass } from "../ui";

export function StrataLoadChoice({ modelId }: { modelId: string }) {
  const [saved, setSaved] = useState<Record<string, SavedLoad>>({});
  const [models, setModels] = useState<StrataModel[]>([]);
  const [editing, setEditing] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const reload = useCallback(
    () =>
      strataApi
        .strataSavedLoads()
        .then(setSaved)
        .catch(() => {}),
    [],
  );
  useEffect(() => {
    void reload();
    strataApi
      .strataModels()
      .then(setModels)
      .catch(() => {});
  }, [reload]);
  if (!models.some((m) => m.id === modelId)) return null;
  const own = saved[modelId];
  const setAuto = (auto: boolean) => {
    // Nothing saved yet: the form asks for the settings first.
    if (!own) return auto ? setEditing(true) : undefined;
    setError(null);
    strataApi
      .strataSaveLoad({ ...own, auto })
      .then(reload)
      .catch(() => setError("Couldn't save the load settings."));
  };
  return (
    <>
      <div className="flex items-end gap-2">
        <div className="min-w-0 flex-1">
          <FormField label="When a chat needs it and it isn't loaded" error={error ?? undefined}>
            {(control) => (
              <select
                {...control}
                value={own?.auto ? "auto" : "ask"}
                onChange={(e) => setAuto(e.target.value === "auto")}
                className={inputClass()}
              >
                <option value="ask">Ask me every time</option>
                <option value="auto">
                  {own ? `Load with ${own.options.context.toUpperCase()} context` : "Load without asking…"}
                </option>
              </select>
            )}
          </FormField>
        </div>
        <Button onClick={() => setEditing(true)}>Edit load settings</Button>
      </div>
      {editing && (
        <StrataLoadDialog
          models={models}
          initialId={modelId}
          saved={saved}
          saveOnly
          onClose={() => {
            setEditing(false);
            void reload();
          }}
        />
      )}
    </>
  );
}
