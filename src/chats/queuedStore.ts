// The store behind queuedSend.ts (T-047, T-180): one waiting message per chat, each with its own
// watcher. Free of React, Strata and `window`, so tests can drive it.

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

/** What one entry's watcher may do; all of it is ignored once that entry was replaced or removed. */
export interface QueuedControl {
  isCurrent: () => boolean;
  send: () => void;
  fail: (why: string) => void;
}

/** Holds the waiting messages by chat key and runs `watch` for each waiting one, calling the
 * returned stop when it is sent, failed, replaced or taken. Used by queuedSend.ts. */
export function createQueuedStore(watch: (q: QueuedSend, control: QueuedControl) => () => void) {
  const entries = new Map<string | null, QueuedSend>();
  const stops = new Map<string | null, () => void>();
  const listeners = new Set<() => void>();
  const emit = () => listeners.forEach((l) => l());

  const unwatch = (key: string | null) => {
    stops.get(key)?.();
    stops.delete(key);
  };

  /** Marks a chat's waiting message not sent; it stays until retry or take. */
  const fail = (key: string | null, why: string) => {
    const q = entries.get(key);
    if (!q || q.failed) return;
    entries.set(key, { ...q, failed: why });
    emit();
    unwatch(key);
  };

  /** Stores a waiting entry and starts its watcher, replacing only that chat's. */
  const wait = (entry: QueuedSend) => {
    unwatch(entry.key);
    entries.set(entry.key, entry);
    emit();
    const isCurrent = () => entries.get(entry.key) === entry;
    const stop = watch(entry, {
      isCurrent,
      // The entry leaves the store before `go` runs, so it is sent exactly once.
      send: () => {
        if (!isCurrent()) return;
        entries.delete(entry.key);
        emit();
        unwatch(entry.key);
        entry.go(entry.text);
      },
      fail: (why) => {
        if (isCurrent()) fail(entry.key, why);
      },
    });
    // A watcher that already sent or failed it has nothing left to watch.
    if (isCurrent()) stops.set(entry.key, stop);
    else stop();
  };

  return {
    subscribe: (l: () => void) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    get: (key: string | null) => entries.get(key) ?? null,
    queue: (q: Pick<QueuedSend, "key" | "text" | "model" | "go">) => wait({ ...q, since: Date.now(), failed: null }),
    fail,
    /** Waits again; returns the model to load, or null when the chat has nothing queued. */
    retry: (key: string | null) => {
      const q = entries.get(key);
      if (!q) return null;
      wait({ ...q, since: Date.now(), failed: null });
      return q.model;
    },
    /** Drops the chat's message and returns its text. */
    take: (key: string | null) => {
      const text = entries.get(key)?.text ?? null;
      entries.delete(key);
      emit();
      unwatch(key);
      return text;
    },
  };
}
