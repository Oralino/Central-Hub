// How much of an agent's work the chat shows between its messages (T-207): "messages" (only the
// step running now), "steps" (one line per group of steps) or "all" (every line opened, with thoughts). One choice for every
// chat, kept after a restart. Set by the switch in the chat's header, read by WorkLine.
import { useSyncExternalStore } from "react";

export type WorkView = "messages" | "steps" | "all";

const KEY = "hub.chat.workView";
const listeners = new Set<() => void>();

function read(): WorkView {
  try {
    const v = localStorage.getItem(KEY);
    return v === "messages" || v === "all" ? v : "steps";
  } catch {
    return "steps";
  }
}

let view: WorkView | null = null;

export function setWorkView(next: WorkView): void {
  view = next;
  try {
    localStorage.setItem(KEY, next);
  } catch {
    // Storage is full or blocked: the choice still holds until the app closes.
  }
  listeners.forEach((l) => l());
}

export function useWorkView(): WorkView {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => listeners.delete(l);
    },
    () => (view ??= read()),
  );
}
