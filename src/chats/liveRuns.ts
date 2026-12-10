// Live replies in continued chats (T-010). Keeps, per chat, what was sent from the hub and
// what streamed back, so switching chats mid-reply loses nothing. ChatView reads it with
// useLiveChat; events arrive on the "chat-event" stream from src-tauri/src/chats/runs.rs.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import { chatKey, type ChatEvent, type ChatRef, type PermissionMode, type ProviderEvent } from "./api";

export type LiveItem =
  | { kind: "user"; text: string }
  | { kind: "text"; text: string }
  | { kind: "tool"; tool: string; detail: string }
  | { kind: "refused"; tool: string; detail: string }
  | { kind: "stopped" }
  | { kind: "failed"; error: string };

export interface LiveRun {
  /** Empty until send_chat_message returns */
  id: string;
  startedAt: number;
  outputTokens: number;
}

export interface LiveChat {
  items: LiveItem[];
  run: LiveRun | null;
  /** Counts finished replies (done only), so the view knows when to reload history */
  doneCount: number;
}

const EMPTY: LiveChat = { items: [], run: null, doneCount: 0 };
const chats = new Map<string, LiveChat>();
const runToChat = new Map<string, string>();
/** Events that arrived before their run id was known */
const early = new Map<string, ProviderEvent[]>();
const listeners = new Set<() => void>();
/** Chats whose Stop was pressed before their run id came back */
const stopWhenStarted = new Set<string>();
let listening: Promise<unknown> | null = null;

function update(key: string, f: (c: LiveChat) => LiveChat) {
  chats.set(key, f(chats.get(key) ?? EMPTY));
  listeners.forEach((l) => l());
}

function apply(key: string, ev: ProviderEvent) {
  update(key, (c) => {
    const items = [...c.items];
    const run = c.run && { ...c.run };
    switch (ev.kind) {
      case "text_delta": {
        const last = items[items.length - 1];
        if (last?.kind === "text") items[items.length - 1] = { kind: "text", text: last.text + ev.text };
        else items.push({ kind: "text", text: ev.text });
        return { ...c, items };
      }
      case "tool_use":
        return { ...c, items: [...items, { kind: "tool", tool: ev.tool, detail: ev.detail }] };
      case "refused":
        return { ...c, items: [...items, { kind: "refused", tool: ev.tool, detail: ev.detail }] };
      case "usage":
        if (run) run.outputTokens = Math.max(run.outputTokens, ev.output_tokens);
        return { ...c, run };
      case "done":
        return { ...c, run: null, doneCount: c.doneCount + 1 };
      case "failed":
        return { ...c, items: [...items, { kind: "failed", error: ev.error }], run: null };
      case "cancelled":
        return { ...c, items: [...items, { kind: "stopped" }], run: null };
      default:
        return c;
    }
  });
}

function onEvent({ runId, event }: ChatEvent) {
  const key = runToChat.get(runId);
  if (key) apply(key, event);
  else early.set(runId, [...(early.get(runId) ?? []), event]);
  if (event.kind === "done" || event.kind === "failed" || event.kind === "cancelled") {
    if (key) runToChat.delete(runId);
  }
}

/** Sends a message; the reply streams into this chat's live items. */
export async function sendMessage(chat: ChatRef, prompt: string, mode: PermissionMode) {
  const key = chatKey(chat);
  update(key, (c) => ({ ...c, items: [...c.items, { kind: "user", text: prompt }], run: { id: "", startedAt: Date.now(), outputTokens: 0 } }));
  try {
    listening ??= api.onChatEvent(onEvent).catch((e) => {
      listening = null; // try subscribing again on the next send
      throw e;
    });
    await listening;
    const id = await api.sendChatMessage(chat.tool, chat.id, prompt, mode);
    runToChat.set(id, key);
    update(key, (c) => ({ ...c, run: c.run && { ...c.run, id } }));
    if (stopWhenStarted.delete(key)) void api.cancelChatRun(id);
    const waiting = early.get(id) ?? [];
    early.delete(id);
    for (const ev of waiting) onEvent({ runId: id, event: ev });
  } catch (e) {
    stopWhenStarted.delete(key);
    apply(key, { kind: "failed", error: typeof e === "string" ? e : "The message couldn't be sent." });
  }
}

/** Stops the chat's running reply, if any. */
export function stopReply(chat: ChatRef) {
  const key = chatKey(chat);
  const run = chats.get(key)?.run;
  if (run?.id) void api.cancelChatRun(run.id);
  else if (run) stopWhenStarted.add(key);
}

/** Drops the live items once the reloaded history shows them (Claude Code only). Does
 * nothing while a reply runs, since the history can't hold that reply yet. */
export function clearItems(chat: ChatRef) {
  update(chatKey(chat), (c) => (c.run ? c : { ...c, items: [] }));
}

const subscribe = (l: () => void) => {
  listeners.add(l);
  return () => void listeners.delete(l);
};

export function useLiveChat(chat: ChatRef | null): LiveChat {
  const key = chat ? chatKey(chat) : "";
  return useSyncExternalStore(subscribe, () => (key ? (chats.get(key) ?? EMPTY) : EMPTY));
}

const MODE_KEY = "hub.chatPermission";

/** The owner's last permission choice for a chat; "acceptEdits" by default. */
export function savedMode(chat: ChatRef): PermissionMode {
  try {
    const all = JSON.parse(localStorage.getItem(MODE_KEY) ?? "{}") as Record<string, PermissionMode>;
    const m = all[chatKey(chat)];
    return m === "ask" || m === "plan" || m === "acceptEdits" ? m : "acceptEdits";
  } catch {
    return "acceptEdits";
  }
}

export function saveMode(chat: ChatRef, mode: PermissionMode) {
  try {
    const all = JSON.parse(localStorage.getItem(MODE_KEY) ?? "{}") as Record<string, PermissionMode>;
    all[chatKey(chat)] = mode;
    localStorage.setItem(MODE_KEY, JSON.stringify(all));
  } catch {
    /* storage full or blocked: the choice lasts for this session only */
  }
}
