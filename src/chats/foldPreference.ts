// The owner's choice to keep reply folds closed (T-157). A fold that would open by itself (a running
// reply, or the chat's newest one) stays closed once they have collapsed such a fold, in every chat
// and after a restart, until they open one again.

const KEY = "hub.replyFold.collapsed";

function read(): boolean {
  try {
    return localStorage.getItem(KEY) === "1";
  } catch {
    return false;
  }
}

let collapsed: boolean | null = null;
const listeners = new Set<() => void>();

export function stepsCollapsed(): boolean {
  return (collapsed ??= read());
}

export function setStepsCollapsed(value: boolean): void {
  collapsed = value;
  try {
    localStorage.setItem(KEY, value ? "1" : "0");
  } catch {
    // Storage is full or blocked: the choice still holds until the app closes.
  }
  listeners.forEach((l) => l());
}

export function subscribeStepsCollapsed(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/** Whether a fold shows its body. `manual` is what the owner last did to this fold, if anything. */
export function foldOpen(manual: boolean | null, keepClosed: boolean, opensByItself: boolean): boolean {
  return manual ?? (opensByItself && !keepClosed);
}
