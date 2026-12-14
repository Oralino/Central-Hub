// Per-chat drafts (T-089), kept in localStorage so a half-written message survives switching
// chats and restarting the app. A new chat (no id yet) uses the key "new".
const KEY = "hub.chatDrafts";
const MAX = 60;

type Store = Record<string, { text: string; at: number }>;

function read(): Store {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "{}") as Store;
    return v && typeof v === "object" ? v : {};
  } catch {
    return {};
  }
}

export function loadDraft(key: string): string {
  return read()[key]?.text ?? "";
}

/** Saves the draft; an empty one removes the entry. Keeps the newest drafts only. */
export function saveDraft(key: string, text: string): void {
  try {
    const all = read();
    if (text.trim()) all[key] = { text, at: Date.now() };
    else delete all[key];
    const keys = Object.keys(all);
    if (keys.length > MAX) {
      keys.sort((a, b) => all[a].at - all[b].at);
      for (const k of keys.slice(0, keys.length - MAX)) delete all[k];
    }
    localStorage.setItem(KEY, JSON.stringify(all));
  } catch {
    /* storage full or blocked: the draft lasts for this session only */
  }
}
