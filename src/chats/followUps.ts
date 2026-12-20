// Messages queued while a reply runs (T-110). One in-memory list per chat (`chatKey`), held by the
// hub and sent as the next turn when the reply ends. Read by ChatView (useFollowUps) and paused by
// liveRuns when a reply was stopped or failed, so nothing is sent on its own after that.
// Not the Strata "waiting for the model to load" queue (queuedSend.ts, T-047).
import { useSyncExternalStore } from "react";

export interface FollowUp {
  id: number;
  text: string;
}

export interface FollowUps {
  items: readonly FollowUp[];
  /** Why the list is not sent on its own: the last reply was stopped or failed. Null when it will be. */
  paused: "stopped" | "failed" | null;
}

const NONE: FollowUps = { items: [], paused: null };
const lists = new Map<string, FollowUps>();
const listeners = new Set<() => void>();
let nextId = 0;

function set(key: string, f: (l: FollowUps) => FollowUps) {
  const next = f(lists.get(key) ?? NONE);
  if (next.items.length === 0 && next.paused === null) lists.delete(key);
  else lists.set(key, next);
  listeners.forEach((l) => l());
}

/** Adds a message at the end of the chat's queue. */
export function queueFollowUp(key: string, text: string) {
  set(key, (l) => ({ ...l, items: [...l.items, { id: ++nextId, text }] }));
}

/** Removes one queued message (sent, deleted, or taken back into the composer). */
export function removeFollowUp(key: string, id: number) {
  set(key, (l) => ({ ...l, items: l.items.filter((i) => i.id !== id) }));
}

/** Puts a message back at the front of the queue, for a steer the backend refused. */
export function queueFollowUpFirst(key: string, text: string) {
  set(key, (l) => ({ ...l, items: [{ id: ++nextId, text }, ...l.items] }));
}

/** Marks the queue as held after a Stop or a failed reply (liveRuns), or releases it (`null`). */
export function pauseFollowUps(key: string, reason: FollowUps["paused"]) {
  if (reason === null && !lists.get(key)?.paused) return;
  if (reason !== null && !lists.get(key)?.items.length) return;
  set(key, (l) => ({ ...l, paused: reason }));
}

export function useFollowUps(key: string | null): FollowUps {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => void listeners.delete(l);
    },
    () => (key ? (lists.get(key) ?? NONE) : NONE),
  );
}
