import { useEffect, useState } from "react";
import { STRATA_LOAD_EVENT } from "../system/localLoad";
import type { StrataModel } from "./api";
import { api } from "./client";
import { StrataLoadDialog } from "./StrataLoadDialog";

/**
 * The one place Strata's Load form opens from (T-041): the This computer card's switch and
 * Send on a Strata model that isn't loaded both call `openStrataLoad`. Rendered by App in the
 * chat view, so it works when the context panel is hidden.
 */
export function StrataLoadHost() {
  const [openFor, setOpenFor] = useState<string | null>(null);
  const [models, setModels] = useState<StrataModel[]>([]);
  useEffect(() => {
    const open = (e: Event) => {
      const id = (e as CustomEvent<string>).detail;
      setOpenFor(id);
      api
        .strataModels()
        .then(setModels)
        .catch(() => undefined);
    };
    // Read once up front, so the form opens at once; each opening reads the list again.
    api
      .strataModels()
      .then(setModels)
      .catch(() => undefined);
    window.addEventListener(STRATA_LOAD_EVENT, open);
    return () => window.removeEventListener(STRATA_LOAD_EVENT, open);
  }, []);
  if (!openFor || !models.some((m) => m.id === openFor)) return null;
  return <StrataLoadDialog models={models} initialId={openFor} onClose={() => setOpenFor(null)} />;
}
