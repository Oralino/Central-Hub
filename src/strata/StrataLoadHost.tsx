import { useEffect, useState } from "react";
import { STRATA_LOAD_CLOSED_EVENT, STRATA_LOAD_EVENT, type StrataLoadClosed } from "../system/localLoad";
import type { SavedLoad, StrataAsk, StrataModel } from "./api";
import { api } from "./client";
import { StrataLoadDialog } from "./StrataLoadDialog";

/**
 * The one place Strata's Load form opens from (T-041): the This computer card's switch and
 * Send on a Strata model that isn't loaded both call `openStrataLoad`, and a subagent waiting
 * for a model opens it by itself (T-141). Rendered by App in every view, so it shows wherever
 * the owner is.
 */
export function StrataLoadHost() {
  const [openFor, setOpenFor] = useState<string | null>(null);
  const [models, setModels] = useState<StrataModel[]>([]);
  const [saved, setSaved] = useState<Record<string, SavedLoad> | null>(null);
  const [asks, setAsks] = useState<StrataAsk[]>([]);
  useEffect(() => {
    let alive = true;
    let seq = 0;
    // The last list that was read, for when a later read fails.
    let known: StrataModel[] = [];
    const remember = (list: StrataModel[]) => {
      known = list;
      setModels(list);
    };
    const read = () => {
      api
        .strataModels()
        .then((m) => alive && remember(m))
        .catch(() => undefined);
      api
        .strataSavedLoads()
        .then((s) => alive && setSaved(s))
        .catch(() => alive && setSaved({}));
    };
    const open = (e: Event) => {
      setOpenFor((e as CustomEvent<string>).detail);
      setSaved(null);
      read();
    };
    // The form takes its starting values once, so both lists are read before an ask shows.
    const waiting = async (list: StrataAsk[]) => {
      const mine = ++seq;
      const [installed, loads] = await Promise.all([
        list.length > 0 ? api.strataModels().catch(() => null) : null,
        list.length > 0 ? api.strataSavedLoads().catch(() => null) : null,
      ]);
      if (!alive || mine !== seq) return;
      if (installed) remember(installed);
      // No form can show a model that isn't listed: turn it down rather than wait forever.
      for (const a of list) if (!known.some((m) => m.id === a.id)) void api.strataAskDecline(a.request);
      if (loads) setSaved(loads);
      setAsks(list);
    };
    // Read once up front, so the form opens at once; each opening reads the lists again.
    read();
    const unlisten = api.onStrataAsks(waiting);
    // Asks raised before this mounted.
    void unlisten.then(() => api.strataAsks().then(waiting)).catch(() => undefined);
    window.addEventListener(STRATA_LOAD_EVENT, open);
    return () => {
      alive = false;
      window.removeEventListener(STRATA_LOAD_EVENT, open);
      void unlisten.then((stop) => stop()).catch(() => undefined);
    };
  }, []);

  // The owner's own form comes first; a waiting subagent's opens when it closes.
  const ask = openFor ? undefined : asks[0];
  const id = openFor ?? ask?.id;
  if (!id || !saved || !models.some((m) => m.id === id)) return null;
  const close = (startedId?: string) => {
    if (ask) {
      // A load answers the ask in the core; closing without one turns it down.
      if (!startedId) void api.strataAskDecline(ask.request);
      setAsks((list) => list.filter((a) => a.request !== ask.request));
      return;
    }
    // Tell a chat waiting on this model (T-047) whether a load started, and for which model.
    const detail: StrataLoadClosed = { requested: id, started: startedId ?? null };
    setOpenFor(null);
    window.dispatchEvent(new CustomEvent<StrataLoadClosed>(STRATA_LOAD_CLOSED_EVENT, { detail }));
  };
  return (
    <StrataLoadDialog key={ask?.request ?? id} models={models} initialId={id} saved={saved} ask={ask} onClose={close} />
  );
}
