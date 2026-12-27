// Messages waiting for their Strata model to load (T-047), one per chat (T-180). Kept here,
// outside ChatView, so they survive leaving the chat view (ChatView unmounts on Jobs or Settings)
// and so each send runs exactly once: the store (queuedStore.ts) changes synchronously, before
// React re-renders.
import { useSyncExternalStore } from "react";
import type { StrataRun } from "../strata/api";
import { api as strataApi } from "../strata/client";
import { openStrataLoad, STRATA_LOAD_CLOSED_EVENT, type StrataLoadClosed } from "../system/localLoad";
import { createQueuedStore, type QueuedControl, type QueuedSend } from "./queuedStore";

export type { QueuedSend };

const store = createQueuedStore(watch);

/** That chat's queued message, if any. Used by ChatView. */
export function useQueuedSend(key: string | null): QueuedSend | null {
  return useSyncExternalStore(store.subscribe, () => store.get(key));
}

/** Queues `text` for `model` (replacing the same chat's earlier one) and starts watching Strata. */
export function queueSend(q: { key: string | null; text: string; model: string; go: (t: string) => void }) {
  store.queue(q);
}

/** Marks the chat's waiting message not sent (Cancel). */
export function cancelQueued(key: string | null) {
  store.fail(key, "you cancelled it");
}

/** Waits again and reopens the Load form (Try again). */
export function retryQueued(key: string | null) {
  const model = store.retry(key);
  if (model !== null) openStrataLoad(model);
}

/** Drops the chat's queued message and returns its text, for Edit message. */
export function takeQueuedText(key: string | null): string | null {
  return store.take(key);
}

/** Listens for one entry's model run and the Load form's close; returns the stop. The store
 * starts one per waiting chat, so chats waiting for the same model each send their own. */
function watch({ model, since }: QueuedSend, { isCurrent, send, fail }: QueuedControl): () => void {
  let alive = true;
  let unlisten: (() => void) | null = null;
  const mine = () => alive && isCurrent();
  const onRun = (run: StrataRun, live: boolean) => {
    if (!mine() || run.id !== model) return;
    if (run.state === "ready") send();
    // A failed run left from an earlier load is not this load's failure.
    else if (run.state === "failed" && live && run.startedMs >= since - 1000)
      fail(run.error ? `the model didn't load (${run.error.replace(/\.$/, "")})` : "the model didn't load");
  };
  void strataApi
    .onStrataRun((r) => onRun(r, true))
    .then((u) => (alive ? (unlisten = u) : u()))
    .catch(() => undefined);
  // A load that finished before the listener was ready still sends.
  void strataApi
    .strataRuns()
    .then((runs) => runs.forEach((r) => onRun(r, false)))
    .catch(() => undefined);
  const onClosed = (e: Event) => {
    const { requested, started } = (e as CustomEvent<StrataLoadClosed>).detail;
    if (!mine() || (requested !== model && started !== model)) return;
    if (started === model) return;
    // Closed without loading, or another model loaded: fail only if no load of this model is
    // under way (the form may have been opened from the This computer card mid-load).
    void strataApi
      .strataRuns()
      .catch(() => [] as StrataRun[])
      .then((runs) => {
        const run = runs.find((r) => r.id === model);
        if (run?.state === "ready") return send();
        if (run && (run.state === "preparing" || run.state === "starting")) return;
        if (mine()) fail(started === null ? "the model wasn't loaded" : "a different model was loaded");
      });
  };
  window.addEventListener(STRATA_LOAD_CLOSED_EVENT, onClosed);
  return () => {
    alive = false;
    unlisten?.();
    window.removeEventListener(STRATA_LOAD_CLOSED_EVENT, onClosed);
  };
}
