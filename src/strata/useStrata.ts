import { useCallback, useEffect, useRef, useState } from "react";
import { api as settingsApi } from "../settings/client";
import type { StrataModel, StrataRun } from "./api";
import { api } from "./client";

/**
 * What the new-chat picker shows about Strata (T-038): the installed models, the runs the hub
 * knows about (read on `refresh`, then kept live by "strata-run" events) and the idle-stop
 * setting for the caption. `onReady` fires when a run becomes ready, stops or fails, so the
 * caller can re-read the model list. Used by NewChatControls.
 */
export function useStrata(onReady: () => void) {
  const [models, setModels] = useState<StrataModel[]>([]);
  const [runs, setRuns] = useState<Record<string, StrataRun>>({});
  const [idleMinutes, setIdleMinutes] = useState<number | null>(15);
  const readyRef = useRef(onReady);
  readyRef.current = onReady;

  useEffect(() => {
    let alive = true;
    let unlisten: (() => void) | null = null;
    void api
      .onStrataRun((run) => {
        if (!alive) return;
        // Serving changed: the picker's model list must be read again, so a stopped model
        // stops being pickable and a ready one becomes pickable.
        if (run.state === "ready" || run.state === "stopped" || run.state === "failed") readyRef.current();
        setRuns((prev) => {
          return { ...prev, [run.id]: run };
        });
      })
      .then((u) => (alive ? (unlisten = u) : u()))
      .catch(() => undefined);
    return () => {
      alive = false;
      unlisten?.();
    };
  }, []);

  /** Re-reads the installed models, the runs and the idle setting; failures leave the old values. */
  const refresh = useCallback(() => {
    api
      .strataModels()
      .then(setModels)
      .catch(() => undefined);
    api
      .strataRuns()
      .then((list) => setRuns(Object.fromEntries(list.map((r) => [r.id, r]))))
      .catch(() => undefined);
    settingsApi
      .getSettings()
      .then((s) => setIdleMinutes(s.strataIdleMinutes))
      .catch(() => undefined);
  }, []);

  return { models, runs, idleMinutes, refresh };
}
