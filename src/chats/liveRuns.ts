// Live replies in continued and new chats (T-010, T-011). Keeps, per chat, what was sent from the hub and
// what streamed back, so switching chats mid-reply loses nothing. ChatView reads it with
// useLiveChat; events arrive on the "chat-event" stream from src-tauri/src/chats/runs.rs.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import {
  chatKey,
  type ChatEvent,
  type ChatRef,
  type ChatSummary,
  type ChatTool,
  type Effort,
  type Engine,
  type LocalSourceId,
  type PermissionMode,
  type ProviderEvent,
} from "./api";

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
/** New chats (key "new:N") until their tool reports the chat id */
const pending = new Map<string, { tool: ChatTool; folder: string | null; title: string; mode: PermissionMode }>();
const newChatListeners = new Set<(oldKey: string, c: ChatSummary) => void>();
let nextNew = 0;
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

/** A new chat learned its id: move its live state to the real chat key and tell the app. */
function adopt(runId: string, oldKey: string, sessionId: string): string {
  const meta = pending.get(oldKey);
  if (!meta || !sessionId) return oldKey;
  pending.delete(oldKey);
  const chat: ChatSummary = {
    tool: meta.tool,
    id: sessionId,
    title: meta.title,
    folder: meta.folder,
    updatedMs: Date.now(),
    isNew: true,
  };
  const key = chatKey(chat);
  chats.set(key, chats.get(oldKey) ?? EMPTY);
  chats.delete(oldKey);
  runToChat.set(runId, key);
  if (stopWhenStarted.delete(oldKey)) stopWhenStarted.add(key);
  saveMode(chat, meta.mode);
  listeners.forEach((l) => l());
  newChatListeners.forEach((l) => l(oldKey, chat));
  return key;
}

function onEvent({ runId, event }: ChatEvent) {
  let key = runToChat.get(runId);
  if (key && event.kind === "started" && key.startsWith("new:")) key = adopt(runId, key, event.session_id);
  if (key) apply(key, event);
  else early.set(runId, [...(early.get(runId) ?? []), event]);
  if (event.kind === "done" || event.kind === "failed" || event.kind === "cancelled") {
    if (key) {
      runToChat.delete(runId);
      if (key.startsWith("new:")) pending.delete(key);
    }
  }
}

/** Starts a new chat (T-011) under a temporary key, returned so the view can follow it
 * until the tool reports the chat id; then `onNewChat` listeners get the real chat. */
export function startNewChat(
  tool: ChatTool,
  model: string,
  effort: Effort | null,
  folder: string | null,
  prompt: string,
  mode: PermissionMode,
  /** A Local · API model: Claude Code pointed at that source (T-034), or a Hub chat (T-035). */
  local: { source: LocalSourceId; engine: Engine } | null = null,
): string {
  const key = `new:${++nextNew}`;
  const title = prompt.trim().split(/\s+/).join(" ").slice(0, 60);
  if (local) tool = local.engine === "plain" ? "hub" : "claudeCode";
  pending.set(key, { tool, folder, title, mode });
  update(key, () => ({
    items: [{ kind: "user", text: prompt }],
    run: { id: "", startedAt: Date.now(), outputTokens: 0 },
    doneCount: 0,
  }));
  void (async () => {
    try {
      listening ??= api.onChatEvent(onEvent).catch((e) => {
        listening = null;
        throw e;
      });
      await listening;
      const id = await api.startChat(
        tool,
        model,
        effort,
        folder,
        prompt,
        mode,
        local?.source ?? null,
        local?.engine ?? null,
      );
      runToChat.set(id, key);
      update(key, (c) => ({ ...c, run: c.run && { ...c.run, id } }));
      if (stopWhenStarted.delete(key)) void api.cancelChatRun(id);
      const waiting = early.get(id) ?? [];
      early.delete(id);
      for (const ev of waiting) onEvent({ runId: id, event: ev });
    } catch (e) {
      pending.delete(key);
      stopWhenStarted.delete(key);
      apply(key, { kind: "failed", error: typeof e === "string" ? e : "The chat couldn't be started." });
    }
  })();
  return key;
}

/** Called with each chat the hub starts, once its tool reports the chat id. */
export function onNewChat(l: (oldKey: string, c: ChatSummary) => void) {
  newChatListeners.add(l);
  return () => void newChatListeners.delete(l);
}

/** Sends a message; the reply streams into this chat's live items. */
export async function sendMessage(chat: ChatRef, prompt: string, mode: PermissionMode) {
  const key = chatKey(chat);
  update(key, (c) => ({
    ...c,
    items: [...c.items, { kind: "user", text: prompt }],
    run: { id: "", startedAt: Date.now(), outputTokens: 0 },
  }));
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

/** Stops the chat's running reply, if any. Takes a chat or a temporary new-chat key. */
export function stopReply(chat: ChatRef | string) {
  const key = typeof chat === "string" ? chat : chatKey(chat);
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

export function useLiveChat(chat: ChatRef | string | null): LiveChat {
  const key = !chat ? "" : typeof chat === "string" ? chat : chatKey(chat);
  return useSyncExternalStore(subscribe, () => (key ? (chats.get(key) ?? EMPTY) : EMPTY));
}

/** Keys of the chats with a reply running right now. */
const runningSnapshot = { keys: new Set<string>() };
function runningKeys(): ReadonlySet<string> {
  const same =
    [...chats].every(([k, c]) => !c.run || runningSnapshot.keys.has(k)) &&
    [...runningSnapshot.keys].every((k) => chats.get(k)?.run);
  if (!same) runningSnapshot.keys = new Set([...chats].filter(([, c]) => c.run).map(([k]) => k));
  return runningSnapshot.keys;
}

export function useRunningChatKeys(): ReadonlySet<string> {
  return useSyncExternalStore(subscribe, runningKeys);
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
