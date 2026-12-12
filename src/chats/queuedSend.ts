// A message waiting for its Strata model to load (T-047). Kept here, outside ChatView, so it
// survives leaving the chat view (ChatView unmounts on Jobs or Settings) and so the send runs
// exactly once: the store changes synchronously, before React re-renders.
import { useSyncExternalStore } from "react";
import type { StrataRun } from "../strata/api";
import { api as strataApi } from "../strata/client";
import { openStrataLoad, STRATA_LOAD_CLOSED_EVENT, type StrataLoadClosed } from "../system/localLoad";

export interface QueuedSend {
  /** The chat it belongs to (`chatKey`), null for a new chat */
  key: string | null;
  text: string;
  model: string;
  /** When it was queued or retried, Unix ms */
  since: number;
  /** Why it wasn't sent, once the load failed or was cancelled */
  failed: string | null;
  /** The send it runs once the model is ready */
  go: (text: string) => void;
}

let current: QueuedSend | null = null;
const listeners = new Set<() => void>();
const emit = () => listeners.forEach((l) => l());
const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

/** The queued message, if any. Used by ChatView. */
export function useQueuedSend(): QueuedSend | null {
  return useSyncExternalStore(subscribe, () => current);
}

/** Queues `text` for `model` (replacing any earlier one) and starts watching Strata. */
export function queueSend(q: { key: string | null; text: string; model: string; go: (t: string) => void }) {
  current = { ...q, since: Date.now(), failed: null };
  emit();
  watch();
}

/** Marks the waiting message not sent (Cancel). */
export function cancelQueued() {
  fail("you cancelled it");
}

/** Waits again and reopens the Load form (Try again). */
export function retryQueued() {
  if (!current) return;
  current = { ...current, failed: null, since: Date.now() };
  emit();
  watch();
  openStrataLoad(current.model);
}

/** Drops the queued message and returns its text, for Edit message. */
export function takeQueuedText(): string | null {
  const text = current?.text ?? null;
  current = null;
  emit();
  unwatch();
  return text;
}

function fail(why: string) {
  if (!current || current.failed) return;
  current = { ...current, failed: why };
  emit();
  unwatch();
}

function send() {
  const q = current;
  if (!q || q.failed) return;
  current = null;
  emit();
  unwatch();
  q.go(q.text);
}

let stop: (() => void) | null = null;

/** Listens for the queued model's run and the Load form's close; one set of listeners at a time. */
function watch() {
  unwatch();
  const q = current;
  if (!q || q.failed) return;
  const model = q.model;
  const since = q.since;
  let alive = true;
  let unlisten: (() => void) | null = null;
  const mine = () => alive && current !== null && !current.failed && current.model === model;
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
  stop = () => {
    alive = false;
    unlisten?.();
    window.removeEventListener(STRATA_LOAD_CLOSED_EVENT, onClosed);
  };
}

function unwatch() {
  stop?.();
  stop = null;
}
