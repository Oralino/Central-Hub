// The side panel's tabs (T-077): each tab is an open artifact (code, changes, files, history, terminal,
// component, browser); this file holds what the strip needs on top of the artifacts store: the
// launcher list behind the + button, how wide each tab is, and which tab is in front in each chat.
import { useCallback, useEffect, useRef, useState } from "react";
import type { IconName } from "../ui";
import { NEW_CHAT_KEY } from "./usePanel";

/** What the + menu (and the empty panel) can open. Browser needs no folder; the others do. */
export type LauncherKind = "diff" | "tree" | "git" | "terminal" | "browser";

export const LAUNCHERS: { kind: LauncherKind; label: string; icon: IconName; keys?: string }[] = [
  { kind: "browser", label: "Browser", icon: "globe", keys: "Ctrl+Shift+B" },
  { kind: "terminal", label: "Terminal", icon: "terminal", keys: "Ctrl+`" },
  { kind: "diff", label: "Changes", icon: "diff" },
  { kind: "tree", label: "Files", icon: "folder" },
  { kind: "git", label: "History", icon: "branch" },
];

/**
 * Which tab is in front in each chat. The tabs themselves are the open artifacts of the chat;
 * this keeps the choice per chat for the session (never saved), and a new chat that becomes a
 * real one keeps it.
 */
export function useFrontTab(chatKey: string) {
  const [byChat, setByChat] = useState<Record<string, string | null>>({});
  const front = byChat[chatKey] ?? null;
  const setFront = useCallback((id: string | null) => setByChat((m) => ({ ...m, [chatKey]: id })), [chatKey]);

  const previousKey = useRef(chatKey);
  useEffect(() => {
    const was = previousKey.current;
    previousKey.current = chatKey;
    if (was !== chatKey && was === NEW_CHAT_KEY) {
      setByChat((m) => (m[chatKey] === undefined && m[was] !== undefined ? { ...m, [chatKey]: m[was] } : m));
    }
  }, [chatKey]);

  return [front, setFront] as const;
}
