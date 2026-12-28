// Whether the owner opened or closed a chat's task list (T-208), kept per chat, because the phone rebuilds
// the chat each time its tab is left. Used by ChatTasks.
const KEY = "hub.tasksOpen";
/** Chats whose choice is kept; the oldest are dropped past this. */
const KEEP = 200;

function read(): Record<string, boolean> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") as Record<string, boolean>;
  } catch {
    return {};
  }
}

/** The owner's choice, or null while they made none. */
export function savedTasksOpen(chat: string): boolean | null {
  return read()[chat] ?? null;
}

export function saveTasksOpen(chat: string, open: boolean): void {
  const all = read();
  delete all[chat]; // re-insert last, so the newest chats survive the cap
  all[chat] = open;
  const kept = Object.entries(all).slice(-KEEP);
  try {
    localStorage.setItem(KEY, JSON.stringify(Object.fromEntries(kept)));
  } catch {
    /* storage full or blocked: the choice lasts until the chat is left */
  }
}
