import { useEffect, useState } from "react";
import type { ModelFamily } from "../chats/api";
import { Button, Spinner, StatusDot } from "../ui";
import type { StrataModel, StrataRun } from "./api";
import { api } from "./client";

const clock = (ms: number) => {
  const s = Math.max(0, Math.floor(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
};

/**
 * The installed Strata models in the new-chat picker's Strata block (T-038), under the models
 * Strata already serves: a Start button per model, and its progress while it loads or serves.
 * Not MenuItems: a row holds its own buttons, and a click must not pick the model or close the
 * menu. Used by NewChatControls.
 */
export function StrataRows({
  models,
  runs,
  served,
  idleMinutes,
  onStart,
}: {
  models: StrataModel[];
  runs: Record<string, StrataRun>;
  /** The models Strata serves now (they are listed as pickable items above) */
  served: ModelFamily[];
  idleMinutes: number | null;
  onStart: (id: string) => void;
}) {
  const [now, setNow] = useState(() => Date.now());
  const loading = Object.values(runs).some((r) => r.state === "preparing" || r.state === "starting");
  useEffect(() => {
    if (!loading) return;
    setNow(Date.now());
    const t = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(t);
  }, [loading]);

  return (
    <>
      {models.map((m) => {
        const run = runs[m.id];
        const isServed = served.some((f) => f.id === m.id);
        const state = run?.state;
        if (isServed && state !== "ready" && state !== "stopping") return null;
        const title = `${m.familyTitle} ${m.model}`;
        const busy = state === "preparing" || state === "starting";
        const ready = state === "ready";
        const stopping = state === "stopping";
        const failed = state === "failed";
        return (
          <div key={m.id} className="px-2 py-1.5" role="group" aria-label={title}>
            <div className="flex items-center gap-2">
              {ready && <StatusDot status="done" />}
              {(busy || stopping) && <Spinner />}
              {!(ready && isServed) && (
                <span className="min-w-0 flex-1 truncate text-[13px] text-text-secondary">{title}</span>
              )}
              {ready && isServed && <span className="min-w-0 flex-1" />}
              {busy && (
                <span className="shrink-0 text-[11px] text-text-muted tabular-nums">
                  Starting {clock(now - run.startedMs)}
                </span>
              )}
              {stopping && <span className="shrink-0 text-[11px] text-text-muted">Stopping…</span>}
              {ready && run.byHub && (
                <Button size="sm" onClick={() => void api.strataStop(m.id).catch(() => undefined)}>
                  Stop
                </Button>
              )}
              {!busy && !ready && !stopping && (
                <Button size="sm" onClick={() => onStart(m.id)}>
                  Start
                </Button>
              )}
            </div>
            {ready && (
              <p className="mt-0.5 text-[11px] text-text-muted">
                {run.byHub
                  ? idleMinutes === null
                    ? "Started by the hub · stays on until you stop it"
                    : `Started by the hub · stops after ${idleMinutes} min idle`
                  : "Started in Strata · the hub won't stop it"}
              </p>
            )}
            {(failed || ready) && run.error && (
              <p className="mt-0.5 text-[11px] break-words text-danger">{run.error}</p>
            )}
          </div>
        );
      })}
    </>
  );
}
