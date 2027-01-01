// Chat worktrees the hub made (T-101), shared by the sidebar (worktree tag) and the chat box
// (folder and branch buttons). A chat runs in a worktree when its folder is one of these paths.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import type { ChatWorktree } from "./api";

let list: ChatWorktree[] = [];
let loaded = false;
let following = false;
const listeners = new Set<() => void>();

const key = (p: string) => p.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();

/** Reads the list again (after a worktree is made, changed or removed, or the sidebar refreshed). */
export function refreshWorktrees(): Promise<void> {
  return api
    .listChatWorktrees()
    .then((l) => {
      list = l;
      loaded = true;
      listeners.forEach((f) => f());
    })
    .catch(() => undefined);
}

function subscribe(f: () => void) {
  listeners.add(f);
  if (!loaded) void refreshWorktrees();
  if (!following) {
    following = true;
    // An agent can give its chat a new folder in the middle of a reply (T-228).
    void api.onChatMoved(() => void refreshWorktrees()).catch(() => (following = false));
  }
  return () => listeners.delete(f);
}

/** Every chat worktree, kept current. */
export function useWorktrees(): ChatWorktree[] {
  return useSyncExternalStore(subscribe, () => list);
}

/** The worktree a chat folder is, if any. */
export function worktreeFor(all: ChatWorktree[], folder: string | null | undefined): ChatWorktree | null {
  if (!folder) return null;
  const k = key(folder);
  return all.find((w) => key(w.path) === k) ?? null;
}
