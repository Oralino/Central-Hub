import { useEffect, useState } from "react";
import type { ChatRef, ChatTool } from "../chats/api";
import { chatKey } from "../chats/api";
import { useLiveChat } from "../chats/liveRuns";

/**
 * Loads one read-only fact about a chat's folder for a context panel row (T-083), and loads it
 * again whenever the chat changes or a reply starts or ends (the agent may have touched the
 * folder). Returns null until the first answer, and after a failed read.
 */
export function useChatPanelData<T>(chat: ChatRef, load: (tool: ChatTool, id: string) => Promise<T>): T | null {
  const running = !!useLiveChat(chat).run;
  const key = chatKey(chat);
  const [data, setData] = useState<{ key: string; value: T } | null>(null);
  const { tool, id } = chat;
  useEffect(() => {
    let current = true;
    load(tool, id).then(
      (value) => current && setData({ key, value }),
      () => current && setData(null),
    );
    return () => {
      current = false;
    };
  }, [tool, id, key, running, load]);
  // A row never shows another chat's answer while its own is loading.
  return data && data.key === key ? data.value : null;
}
