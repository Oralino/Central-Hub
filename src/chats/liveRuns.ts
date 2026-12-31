// Live replies in continued and new chats (T-010, T-011). Keeps, per chat, what was sent from the hub and
// what streamed back, so switching chats mid-reply loses nothing. ChatView reads it with
// useLiveChat; events arrive on the "chat-event" stream from src-tauri/src/chats/runs.rs.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import { splitAttached } from "../components/composer/attachedText";
import { chatPeakMb } from "../ram/useRam";
import { pauseFollowUps, queueFollowUpFirst } from "./followUps";
import { endLiveSubagents } from "./subagentEnd";
import {
  chatKey,
  type ActiveChatRun,
  type ChatEvent,
  type ChatRef,
  type ChatSummary,
  type ChatTool,
  type Effort,
  type Engine,
  type LocalSourceId,
  type PermissionMode,
  type BackgroundTask,
  type Subagent,
  type McpServerStatus,
  type PlanTask,
  type ProviderEvent,
  type SwitchCarry,
  type SwitchTarget,
} from "./api";

export type LiveItem =
  /** `steer` is set on a message sent into a running reply until the model reads it (T-110): `id`
   * is null until the backend returned it. */
  | { kind: "user"; text: string; atMs?: number; steer?: { ref: number; id: string | null } }
  | { kind: "text"; text: string }
  | { kind: "thinking"; text: string; startedAt: number; endedAt: number | null }
  | { kind: "tool"; tool: string; detail: string; summary?: string; at?: number; denied?: boolean; failed?: string }
  | { kind: "refused"; tool: string; detail: string }
  /** A finished reply's time, `at` its end. `quick`: too short to show under the reply (T-217). */
  | { kind: "worked"; seconds: number; peakMb?: number; at?: number; quick?: boolean }
  /** `spared`: the background tasks kept running (only the answer was interrupted, T-127). */
  | { kind: "stopped"; spared?: boolean }
  | { kind: "notice"; text: string }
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
  /** Most recent prompt sent in this chat, used to resend after a quota failure (T-046). */
  lastPrompt?: string;
  /** The permission mode the chat's latest process was started in (T-127): a message steered into
   * its background tasks runs in that mode, so ChatView asks before a send in another mode. */
  runMode?: PermissionMode;
  /** Claude Code's task list from this session's runs (T-048): null once a new message was
   * sent (hide the old list), undefined when no run here reported one (use the transcript's). */
  tasks?: PlanTask[] | null;
  /** When `tasks` last changed, and the finished lists of earlier replies (T-149). */
  tasksAt?: number;
  pastTasks?: PastTasks[];
  /** Every tool step the chat's runs reported since the app opened it, oldest first (T-083).
   * Kept apart from `items`, which is cleared once a reply is saved to history. */
  steps?: { tool: string; detail: string; summary?: string; at: number }[];
  /** Background tasks (commands, subagents) the chat's last run left going (T-055). Empty or
   * undefined when none. */
  backgroundTasks?: BackgroundTask[];
  /** Subagents the chat's last message spawned, in spawn order, with their progress (T-087). */
  subagents?: Subagent[];
  /** The run that listed `backgroundTasks`; Stop needs it. */
  backgroundRunId?: string;
  /** The chat's connectors and their state, as its latest run reported them (T-074). Stays
   * after the run ends, so the panel shows the last known state. */
  mcpServers?: McpServerStatus[];
  /** The run that listed `mcpServers`; Reconnect needs it (T-074). */
  mcpRunId?: string;
  /** Counts context usage reports (they arrive after "done"), so the view reloads the context
   * breakdown (T-074). */
  contextTick?: number;
}

/** Most steps kept per chat. */
const MAX_STEPS = 500;
/** Most reply times kept per chat. */
const MAX_WORKED = 100;

const EMPTY: LiveChat = { items: [], run: null, doneCount: 0 };
const chats = new Map<string, LiveChat>();
const runToChat = new Map<string, string>();
/** Runs whose reply has ended but that are still listing background tasks (T-055): they stay
 * mapped to their chat until their list empties, so the later updates reach the chat. */
const finishedRuns = new Set<string>();
/** The chat of a run that already ended (the most recent few), so a background task list that
 * arrives after the reply still finds its chat (T-055), and so does the CLI's own next turn
 * when a background subagent or command ends (T-100). Entries leave when the chat sends a new
 * message. */
const endedRuns = new Map<string, string>();
const ENDED_RUNS_KEPT = 20;

function rememberEnded(runId: string, key: string) {
  endedRuns.delete(runId);
  endedRuns.set(runId, key);
  if (endedRuns.size > ENDED_RUNS_KEPT) endedRuns.delete(endedRuns.keys().next().value as string);
}

/** Events only a turn of the agent sends. One from a run whose reply already ended means the
 * CLI started its own next turn: a background subagent or command ended and the agent answers
 * its result (T-100). */
const TURN_START = new Set<ProviderEvent["kind"]>(["text_delta", "thinking_delta", "thinking_started", "tool_use"]);
/** How long after a reply ends an unread steer may wait for Claude to read it (T-110). Claude
 * reads one at once (about 0.1 s in tests); if it hasn't by then, the CLI ended without it, so
 * the steer goes back to the front of the queue and the queue goes on. */
const UNREAD_STEER_WAIT_MS = 15_000;
/** Events that arrived before their run id was known, keeping `seq` for deduplication. */
const early = new Map<string, ChatEvent[]>();
const MAX_EARLY_RUNS = 64;
/** Highest per-run sequence number already applied, so snapshots and live events never double up. */
const runSeq = new Map<string, number>();
const MAX_RUN_SEQS = 200;
function rememberSeq(runId: string, seq: number) {
  runSeq.delete(runId);
  runSeq.set(runId, seq);
  if (runSeq.size > MAX_RUN_SEQS) runSeq.delete(runSeq.keys().next().value as string);
}
/** Steer ids whose `steer_read` already arrived, so a late `steered` renders as already read. */
const recentReadSteers = new Set<string>();
function rememberReadSteer(id: string) {
  recentReadSteers.delete(id);
  recentReadSteers.add(id);
  if (recentReadSteers.size > 100) recentReadSteers.delete(recentReadSteers.values().next().value as string);
}
/** Steer ids already shown in a chat's live items, so duplicate `steered` events never double up. */
const seenSteerIds = new Set<string>();
function rememberSeenSteer(id: string) {
  seenSteerIds.delete(id);
  seenSteerIds.add(id);
  if (seenSteerIds.size > 100) seenSteerIds.delete(seenSteerIds.values().next().value as string);
}
/** Steers sent from this device. Every device shows a steer, but only the one that sent it may put it
 * back in its queue; otherwise each would send it again (T-187). */
const ownSteerIds = new Set<string>();
/** Puts this device's own steers among `items` back at the front of its queue, in order (T-110). */
function requeueOwnSteers(key: string, items: LiveItem[]) {
  for (const i of [...items].reverse())
    if (i.kind === "user" && i.steer && (i.steer.id === null || ownSteerIds.has(i.steer.id)))
      queueFollowUpFirst(key, i.text);
}
/** Remote new/switched runs before `Started { session_id }` names their chat key (T-187). */
const remotePending = new Map<string, { tool: ChatTool; mode: PermissionMode; fromKey?: string }>();
const listeners = new Set<() => void>();
const remoteSwitchListeners = new Set<(oldKey: string, next: { tool: ChatTool; id: string }) => void>();
let syncInFlight = 0;
const seenDuringSync = new Set<string>();
/** New chats (key "new:N") until their tool reports the chat id */
const pending = new Map<
  string,
  {
    tool: ChatTool;
    model: string;
    source: LocalSourceId | null;
    effort: Effort | null;
    folder: string | null;
    title: string;
    mode: PermissionMode;
  }
>();
/** Model switches (by runId) waiting for the newly spawned CLI session's `started` event (T-046). */
const pendingSwitches = new Map<
  string,
  {
    oldKey: string;
    activeTool: ChatTool;
    activeModel: string;
    activeSource: LocalSourceId | null;
    activeEffort: Effort | null;
    activeVia: string | null;
    threadId: string;
    title: string;
    folder: string | null;
    mode: PermissionMode;
    onAdopted: (c: ChatSummary) => void;
  }
>();
/** Switched runs (by runId) whose old chat key stays busy until the run ends (T-046). */
const switchedFrom = new Map<string, string>();
const newChatListeners = new Set<(oldKey: string, c: ChatSummary) => void>();
let nextNew = 0;
/** Chats whose Stop was pressed before their run id came back */
const stopWhenStarted = new Set<string>();
let listening: Promise<unknown> | null = null;

/** A new chat's title from its first message: one line, 60 characters, without the file list the
 * composer adds under a message that has attachments. */
function promptTitle(prompt: string): string {
  return splitAttached(prompt).text.trim().split(/\s+/).join(" ").slice(0, 60);
}

function update(key: string, f: (c: LiveChat) => LiveChat) {
  chats.set(key, f(chats.get(key) ?? EMPTY));
  listeners.forEach((l) => l());
}

/** The steered messages the model never read (still tagged) (T-110). A stopped or failed reply
 * takes them out of the transcript; apply() puts them back in the held queue. */
function unreadSteers(items: LiveItem[]): LiveItem[] {
  return items.filter((i) => i.kind === "user" && i.steer);
}
function withoutUnreadSteers(items: LiveItem[]): LiveItem[] {
  return items.filter((i) => !(i.kind === "user" && i.steer));
}

/** Takes the still-unread steers out of the chat's transcript and puts them at the front of its
 * queue, in order (T-110). Called when a new send or switch detaches the old run: that run's
 * process is ended, so an unread steer would be lost. */
function restoreUnreadSteers(key: string) {
  const unread = unreadSteers(chats.get(key)?.items ?? []);
  if (unread.length === 0) return;
  requeueOwnSteers(key, unread);
  update(key, (c) => ({ ...c, items: withoutUnreadSteers(c.items) }));
}

/** After a reply ends, returns any steer still unread once UNREAD_STEER_WAIT_MS has passed with
 * the chat idle (T-110). Called by apply on "done". */
function expireUnreadSteers(key: string) {
  setTimeout(() => {
    if (!chats.get(key)?.run) restoreUnreadSteers(key);
  }, UNREAD_STEER_WAIT_MS);
}

/** The step a refusal is about, or -1: the one just before it (Antigravity asks as the step shows),
 * else the first of this turn with the same tool and detail (Claude Code reports at the end). */
function deniedStep(items: LiveItem[], tool: string, detail: string): number {
  const same = (it: LiveItem) => it.kind === "tool" && !it.denied && it.tool === tool && it.detail === detail;
  if (items.length && same(items[items.length - 1])) return items.length - 1;
  let from = items.length - 1;
  while (from >= 0 && items[from].kind !== "user") from--;
  return items.findIndex((it, i) => i > from && same(it));
}

function apply(key: string, ev: ProviderEvent, runId?: string) {
  if (ev.kind === "done" && unreadSteers(chats.get(key)?.items ?? []).length > 0) expireUnreadSteers(key);
  // A stopped or failed reply holds the chat's queued messages instead of sending them (T-110).
  // Steers it never read go back to the front of the queue, in order, so they can be resent.
  if (ev.kind === "failed" || ev.kind === "cancelled") {
    requeueOwnSteers(key, unreadSteers(chats.get(key)?.items ?? []));
    pauseFollowUps(key, ev.kind === "failed" ? "failed" : "stopped");
  }
  update(key, (c) => {
    const items = [...c.items];
    const run = c.run && { ...c.run };
    // The subagents shown belong to this event's run (or to no live run): only then may its end
    // close them out (T-126).
    const ownRun = !c.run?.id || c.run.id === runId;
    // A thinking block ends when anything else arrives, a new block's start included. Token counts
    // don't end it: they can come in the middle of one.
    const lastItem = items[items.length - 1];
    if (
      ev.kind !== "thinking_delta" &&
      ev.kind !== "usage" &&
      lastItem?.kind === "thinking" &&
      lastItem.endedAt === null
    ) {
      items[items.length - 1] = { ...lastItem, endedAt: Date.now() };
    }
    switch (ev.kind) {
      case "thinking_delta": {
        const last = items[items.length - 1];
        if (last?.kind === "thinking" && last.endedAt === null)
          items[items.length - 1] = { ...last, text: last.text + ev.text };
        else items.push({ kind: "thinking", text: ev.text, startedAt: Date.now(), endedAt: null });
        return { ...c, items };
      }
      // Said before the thought's text, which can lag by seconds or never come (T-116).
      case "thinking_started":
        items.push({ kind: "thinking", text: "", startedAt: Date.now(), endedAt: null });
        return { ...c, items };
      case "text_delta": {
        const last = items[items.length - 1];
        if (last?.kind === "text") items[items.length - 1] = { kind: "text", text: last.text + ev.text };
        else items.push({ kind: "text", text: ev.text });
        return { ...c, items };
      }
      case "tool_use": {
        const step = { tool: ev.tool, detail: ev.detail, summary: ev.summary, at: Date.now() };
        return {
          ...c,
          items: [...items, { kind: "tool", ...step }],
          steps: [...(c.steps ?? []), step].slice(-MAX_STEPS),
        };
      }
      // The newest step with this tool and detail that has not failed yet: the same command may have run
      // before (T-207).
      case "tool_failed": {
        for (let i = items.length - 1; i >= 0; i--) {
          const it = items[i];
          if (it.kind !== "tool" || it.failed || it.tool !== ev.tool || it.detail !== ev.detail) continue;
          items[i] = { ...it, failed: ev.error };
          break;
        }
        return { ...c, items };
      }
      case "refused": {
        const at = deniedStep(items, ev.tool, ev.detail);
        const step = items[at];
        const steps = c.steps ?? [];
        if (step?.kind === "tool") items[at] = { ...step, denied: true };
        items.push({ kind: "refused", tool: ev.tool, detail: ev.detail });
        return {
          ...c,
          items,
          steps:
            step?.kind === "tool"
              ? steps.map((s) => (s.at === step.at && s.detail === step.detail ? { ...s, denied: true } : s))
              : c.steps,
        };
      }
      case "tasks":
        return { ...c, tasks: ev.tasks, tasksAt: Date.now() };
      // A cost limit warning or stop (T-073).
      case "notice":
        return { ...c, items: [...items, { kind: "notice", text: ev.text }] };
      case "context_usage":
        return { ...c, contextTick: (c.contextTick ?? 0) + 1 };
      case "usage":
        if (run) run.outputTokens = Math.max(run.outputTokens, ev.output_tokens);
        return { ...c, run };
      case "done": {
        // T-056: how long it took, when the reply had tool steps or ran a while.
        const seconds = run ? (Date.now() - run.startedAt) / 1000 : 0;
        const lastUser = items.map((i) => i.kind).lastIndexOf("user");
        const worked = items.slice(lastUser + 1).some((i) => i.kind === "tool");
        // T-063: with the highest RAM its processes used, when it had any.
        const peakMb = run?.id ? (chatPeakMb(run.id) ?? undefined) : undefined;
        // A quick one is kept too, unshown, or an earlier reply's time would pass for its own (T-217).
        const quick = !worked && seconds < 5;
        if (run) items.push({ kind: "worked", seconds, peakMb, at: Date.now(), ...(quick && { quick }) });
        return { ...c, items, run: null, doneCount: c.doneCount + 1 };
      }
      // A failed reply's foreground subagents ended with it; a stopped one ended every subagent,
      // as Stop ends the whole process (T-126).
      case "failed":
        return {
          ...c,
          items: [...withoutUnreadSteers(items), { kind: "failed", error: ev.error }],
          run: null,
          subagents: ownRun ? endLiveSubagents(c.subagents, (s) => !s.background, "failed") : c.subagents,
        };
      case "cancelled": {
        // A Stop that ended the whole process cleared the task list first; one that interrupted
        // only the answer (T-127) leaves the tasks listed, and its background subagents run on.
        const spared = (c.backgroundTasks?.length ?? 0) > 0;
        return {
          ...c,
          items: [...withoutUnreadSteers(items), { kind: "stopped", spared }],
          run: null,
          subagents: ownRun
            ? endLiveSubagents(c.subagents, spared ? (s) => !s.background : () => true, "failed")
            : c.subagents,
        };
      }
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
    pendingModel: meta.model,
    pendingSource: meta.source,
    pendingEffort: meta.effort,
  };
  const key = chatKey(chat);
  chats.set(key, { ...(chats.get(oldKey) ?? EMPTY), runMode: meta.mode });
  chats.delete(oldKey);
  runToChat.set(runId, key);
  if (stopWhenStarted.delete(oldKey)) stopWhenStarted.add(key);
  saveMode(chat, meta.mode);
  listeners.forEach((l) => l());
  newChatListeners.forEach((l) => l(oldKey, chat));
  return key;
}

/** Steer ids the model reported read before `steerMessage` knew them. */
const readEarly = new Set<string>();
let nextSteerRef = 0;

/** Drops the "Steering" tag of the message with this id (T-110); remembers the id when the message
 * isn't in the list yet. Called by onEvent on `steer_read`. */
function markSteerRead(key: string, id: string) {
  rememberReadSteer(id);
  const items = chats.get(key)?.items ?? [];
  if (!items.some((i) => i.kind === "user" && i.steer?.id === id)) {
    // Only a steer still in flight (id not known yet) can be read before its id is; any other
    // unknown id is Claude Code echoing a prompt of its own.
    if (items.some((i) => i.kind === "user" && i.steer && i.steer.id === null)) readEarly.add(id);
    return;
  }
  update(key, (c) => ({
    ...c,
    items: c.items.map((i) => {
      if (i.kind !== "user" || i.steer?.id !== id) return i;
      const { steer: _steer, ...rest } = i;
      return rest;
    }),
  }));
}

/** Sends `text` into the chat's running reply and shows it in the transcript at once with a
 * "Steering" tag (T-110). With no reply running, it goes into the process of the run still
 * running background tasks (T-127), whose next turn then answers it, so the tasks keep going.
 * Resolves to null on success, or the reason it was refused (the message is then taken back out
 * of the transcript, and the caller queues or sends it). Called by ChatView's send. */
export async function steerMessage(chat: ChatRef, text: string): Promise<string | null> {
  const key = chatKey(chat);
  const live = chats.get(key);
  const runId = live?.run ? live.run.id : (live?.backgroundTasks?.length ?? 0) > 0 ? live?.backgroundRunId : undefined;
  if (!runId) return api.NOT_STEERABLE;
  const ref = ++nextSteerRef;
  update(key, (c) => ({
    ...c,
    items: [...c.items, { kind: "user", text, atMs: Date.now(), steer: { ref, id: null } }],
  }));
  const patch = (f: (i: LiveItem) => LiveItem | null) =>
    update(key, (c) => ({
      ...c,
      items: c.items.flatMap((i) => (i.kind === "user" && i.steer?.ref === ref ? (f(i) ?? []) : [i])),
    }));
  try {
    const id = await api.steerChatRun(runId, text);
    rememberSeenSteer(id);
    ownSteerIds.add(id);
    if (readEarly.delete(id) || recentReadSteers.has(id)) {
      patch((i) => {
        const { steer: _steer, ...rest } = i as Extract<LiveItem, { kind: "user" }>;
        return rest;
      });
    } else patch((i) => ({ ...(i as Extract<LiveItem, { kind: "user" }>), steer: { ref, id } }));
    return null;
  } catch (e) {
    // A Stop or failure while the steer was on its way has already put the message back in the
    // held queue (see apply): report it handled, so the caller doesn't queue it a second time.
    const stillShown = chats.get(key)?.items.some((i) => i.kind === "user" && i.steer?.ref === ref);
    if (!stillShown) return null;
    patch(() => null);
    return typeof e === "string" ? e : "The message couldn't be sent into the reply.";
  }
}

/** Buffers an event for a run not yet mapped to a chat key, bounded so unknown runs can't leak. */
function pushEarly(ev: ChatEvent) {
  const list = early.get(ev.runId);
  if (list) list.push(ev);
  else {
    if (early.size >= MAX_EARLY_RUNS) early.delete(early.keys().next().value as string);
    early.set(ev.runId, [ev]);
  }
}

/** Replays and clears any buffered early events for `runId`. */
function drainEarly(runId: string) {
  const waiting = early.get(runId);
  if (!waiting) return;
  early.delete(runId);
  for (const ev of waiting) onEvent(ev);
}

/** Subscribes to `chat-event` once so both desktop and phone receive runs started elsewhere (T-187). */
export function ensureLiveRuns(): Promise<unknown> {
  listening ??= api.onChatEvent(onEvent).catch((e) => {
    listening = null;
    throw e;
  });
  return listening;
}

/** Notifies listeners when another device switches a chat to another tool/session segment. */
export function onRemoteSwitch(l: (oldKey: string, next: { tool: ChatTool; id: string }) => void) {
  remoteSwitchListeners.add(l);
  return () => void remoteSwitchListeners.delete(l);
}

/** Applies a `steered` event to `key`, matching any optimistic local steer or appending a remote one. */
function applySteered(key: string, id: string, text: string, atMs: number, fromSnapshot = false) {
  const items = chats.get(key)?.items ?? [];
  if ((!fromSnapshot && seenSteerIds.has(id)) || items.some((i) => i.kind === "user" && i.steer?.id === id)) return;
  rememberSeenSteer(id);
  const optimistic = items.findIndex((i) => i.kind === "user" && i.steer && i.steer.id === null && i.text === text);
  const alreadyRead = readEarly.delete(id) || recentReadSteers.has(id);
  if (optimistic >= 0) {
    ownSteerIds.add(id);
    update(key, (c) => ({
      ...c,
      items: c.items.map((item, idx) => {
        if (idx !== optimistic || item.kind !== "user") return item;
        if (alreadyRead) {
          const { steer: _steer, ...rest } = item;
          return rest;
        }
        return { ...item, steer: { ref: item.steer!.ref, id } };
      }),
    }));
    return;
  }
  update(key, (c) => ({
    ...c,
    items: [
      ...c.items,
      alreadyRead ? { kind: "user", text, atMs } : { kind: "user", text, atMs, steer: { ref: ++nextSteerRef, id } },
    ],
  }));
}

/** Adds or updates one subagent row (T-087). Used by onEvent and when a snapshot is replayed. */
function applySubagent(key: string, event: Extract<ProviderEvent, { kind: "subagent" }>) {
  const { kind: _kind, ...sub } = event;
  update(key, (c) => {
    const list = c.subagents ?? [];
    const at = list.findIndex((s) => s.id === sub.id);
    if (at < 0) {
      // A late "done" for a subagent a newer message already cleared must not come back as a row.
      if (sub.status !== "spawning" && sub.status !== "running") return c;
      return { ...c, subagents: [...list, { ...sub, startedMs: sub.startedMs || Date.now() }] };
    }
    // An update may not know the start time or the details the first report had.
    const old = list[at];
    const merged: Subagent = {
      ...sub,
      startedMs: old.startedMs,
      description: sub.description || old.description,
      agentType: sub.agentType || old.agentType,
    };
    return { ...c, subagents: list.map((s, i) => (i === at ? merged : s)) };
  });
}

/** Applies a `run_started` event from the core, binding an optimistic local send or hydrating a remote one. */
function handleRunStarted(
  runId: string,
  seq: number | undefined,
  event: Extract<ProviderEvent, { kind: "run_started" }>,
) {
  if (syncInFlight > 0) seenDuringSync.add(runId);
  const fromKey =
    event.from_tool && event.from_chat_id ? chatKey({ tool: event.from_tool, id: event.from_chat_id }) : undefined;
  let targetKey: string;
  if (event.chat_id) {
    targetKey = chatKey({ tool: event.tool, id: event.chat_id });
  } else if (runToChat.has(runId)) {
    targetKey = runToChat.get(runId)!;
  } else {
    targetKey = `remote:${runId}`;
    remotePending.set(targetKey, { tool: event.tool, mode: event.mode, fromKey });
  }

  const cur = chats.get(targetKey);
  if (cur?.run && (cur.run.id === "" || cur.run.id === runId)) {
    runToChat.set(runId, targetKey);
    if (seq != null) rememberSeq(runId, Math.max(runSeq.get(runId) ?? 0, seq));
    if (cur.run.id === "") {
      update(targetKey, (c) => ({ ...c, run: c.run ? { ...c.run, id: runId } : c.run }));
    }
    drainEarly(runId);
    return;
  }

  const localSwitchOptimistic = fromKey !== undefined && chats.get(fromKey)?.run?.id === "";
  detachOldRuns(targetKey);
  restoreUnreadSteers(targetKey);
  pauseFollowUps(targetKey, null);
  runToChat.set(runId, targetKey);
  if (seq != null) rememberSeq(runId, Math.max(runSeq.get(runId) ?? 0, seq));
  update(targetKey, (c) => ({
    ...c,
    items: [...c.items, { kind: "user", text: event.prompt, atMs: event.started_at_ms }],
    run: { id: runId, startedAt: event.started_at_ms, outputTokens: 0 },
    pastTasks: keepFinishedTasks(c),
    tasks: null,
    backgroundTasks: undefined,
    backgroundRunId: undefined,
    subagents: undefined,
    lastPrompt: event.prompt,
    runMode: event.mode,
  }));
  if (fromKey && fromKey !== targetKey && !targetKey.startsWith("remote:") && !localSwitchOptimistic) {
    remoteSwitchListeners.forEach((l) => l(fromKey, { tool: event.tool, id: event.chat_id }));
  }
  drainEarly(runId);
}

/** Hydrates one `ActiveChatRun` snapshot into `chats` when this view is behind its `seq`. */
function hydrateSnapshot(snap: ActiveChatRun) {
  const fromKey = snap.fromTool && snap.fromChatId ? chatKey({ tool: snap.fromTool, id: snap.fromChatId }) : undefined;
  const existingKey = runToChat.get(snap.runId);
  let key: string;
  if (snap.chatId) {
    key = chatKey({ tool: snap.tool, id: snap.chatId });
  } else if (existingKey) {
    key = existingKey;
  } else {
    key = `remote:${snap.runId}`;
    remotePending.set(key, { tool: snap.tool, mode: snap.mode, fromKey });
  }
  // Already at or past this snapshot's sequence (including a run that finished while
  // `listActiveChatRuns` was in flight): never resurrect stale state.
  if ((runSeq.get(snap.runId) ?? 0) >= snap.seq) return;

  if (existingKey && existingKey !== key && existingKey.startsWith("remote:")) {
    chats.delete(existingKey);
    remotePending.delete(existingKey);
  }
  detachOldRuns(key);
  runToChat.set(snap.runId, key);
  rememberSeq(snap.runId, snap.seq);
  update(key, (c) => ({
    ...c,
    items: snap.active ? [{ kind: "user", text: snap.prompt, atMs: snap.startedAtMs }] : [],
    run: snap.active ? { id: snap.runId, startedAt: snap.startedAtMs, outputTokens: 0 } : null,
    lastPrompt: snap.prompt,
    runMode: snap.mode,
    tasks: snap.active ? null : c.tasks,
    backgroundTasks: undefined,
    backgroundRunId: undefined,
    subagents: undefined,
  }));
  for (const ev of snap.events) {
    applySnapshotEvent(key, snap.runId, ev);
  }
  if (!snap.active && (chats.get(key)?.backgroundTasks?.length ?? 0) > 0) {
    finishedRuns.add(snap.runId);
  }
  drainEarly(snap.runId);
}

/** Replays one event from an `ActiveChatRun` snapshot onto `key` without advancing `runSeq`. */
function applySnapshotEvent(key: string, runId: string, event: ProviderEvent) {
  if (event.kind === "steered") {
    applySteered(key, event.id, event.text, event.at_ms, true);
    return;
  }
  if (event.kind === "steer_read") {
    markSteerRead(key, event.id);
    return;
  }
  if (event.kind === "background_tasks") {
    update(key, (c) => ({
      ...c,
      backgroundTasks: event.tasks,
      backgroundRunId: event.tasks.length > 0 ? runId : undefined,
    }));
    return;
  }
  if (event.kind === "subagent") {
    applySubagent(key, event);
    return;
  }
  if (event.kind === "mcp_servers") {
    update(key, (c) => ({ ...c, mcpServers: event.servers, mcpRunId: runId }));
    return;
  }
  apply(key, event, runId);
}

/**
 * Subscribes to `chat-event` and reconciles against the core's active runs (T-187).
 * Called on desktop startup, phone connect, and after an SSE gap so views catch up mid-run
 * and clear runs that finished while disconnected.
 */
export async function syncLiveRuns(): Promise<void> {
  try {
    await ensureLiveRuns();
  } catch {
    return;
  }
  syncInFlight += 1;
  try {
    const active = await api.listActiveChatRuns();
    const aliveIds = new Set(active.map((r) => r.runId));
    for (const snap of active) hydrateSnapshot(snap);
    // Any run still marked active locally that is neither live on the PC nor started during
    // this sync already finished while we were away: end it so ChatView reloads history.
    for (const [key, live] of [...chats]) {
      const id = live.run?.id;
      if (!id || aliveIds.has(id) || seenDuringSync.has(id)) continue;
      runToChat.delete(id);
      finishedRuns.delete(id);
      pendingSwitches.delete(id);
      remotePending.delete(key);
      runSeq.delete(id);
      update(key, (c) => ({
        ...c,
        run: null,
        doneCount: c.doneCount + 1,
        backgroundTasks: c.backgroundRunId === id ? undefined : c.backgroundTasks,
        backgroundRunId: c.backgroundRunId === id ? undefined : c.backgroundRunId,
      }));
    }
  } catch {
    // Offline or not yet paired: the next reconnect or gap will sync again.
  } finally {
    syncInFlight -= 1;
    if (syncInFlight === 0) seenDuringSync.clear();
  }
}

function onEvent(msg: ChatEvent) {
  const { runId, seq, event } = msg;
  if (seq != null && (runSeq.get(runId) ?? 0) >= seq) return;
  if (event.kind === "run_started") {
    handleRunStarted(runId, seq, event);
    return;
  }
  let key = runToChat.get(runId);
  if (event.kind === "steered") {
    const target = key ?? endedRuns.get(runId);
    if (!target) {
      pushEarly(msg);
      return;
    }
    applySteered(target, event.id, event.text, event.at_ms);
    return;
  }
  // These can arrive after the reply, once the run is no longer mapped to its chat.
  if (
    !key &&
    (event.kind === "background_tasks" ||
      event.kind === "subagent" ||
      event.kind === "mcp_servers" ||
      event.kind === "context_usage" ||
      event.kind === "steer_read")
  )
    key = endedRuns.get(runId);
  // The CLI's own next turn after the reply (T-100): it streams into the chat as a reply of its
  // own, with the working line, unless a newer message's reply is running there.
  // A steer of ours read after the reply ended starts the CLI's next turn the same way (T-110):
  // the chat shows it running at once, so its queue waits for the answer instead of stopping the
  // CLI. An echo with an id the hub never gave out (the CLI's own prompt) doesn't.
  const steerOfOurs =
    event.kind === "steer_read" &&
    [...chats.values()].some((c) => c.items.some((i) => i.kind === "user" && i.steer?.id === event.id));
  if (TURN_START.has(event.kind) || steerOfOurs) {
    const target = key ?? endedRuns.get(runId);
    const live = target ? chats.get(target) : undefined;
    if (target && live && !live.run) {
      runToChat.set(runId, target);
      endedRuns.delete(runId);
      update(target, (c) => ({ ...c, run: { id: runId, startedAt: Date.now(), outputTokens: 0 } }));
      key = target;
    } else if (!key && target) return;
  }
  if (event.kind === "steer_read") {
    // May arrive after "done", once the message started the CLI's next turn on the same run.
    const target = key ?? endedRuns.get(runId);
    if (target) {
      if (seq != null) rememberSeq(runId, seq);
      markSteerRead(target, event.id);
    }
    return;
  }
  if (key && event.kind === "started" && key.startsWith("new:")) key = adopt(runId, key, event.session_id);
  if (key && event.kind === "started" && key.startsWith("remote:")) {
    const meta = remotePending.get(key);
    if (meta && event.session_id) {
      remotePending.delete(key);
      const realKey = chatKey({ tool: meta.tool, id: event.session_id });
      const live = chats.get(key);
      if (live) chats.set(realKey, { ...live, runMode: meta.mode });
      chats.delete(key);
      runToChat.set(runId, realKey);
      listeners.forEach((l) => l());
      if (meta.fromKey && meta.fromKey !== realKey && chats.get(meta.fromKey)?.run?.id !== "") {
        remoteSwitchListeners.forEach((l) => l(meta.fromKey!, { tool: meta.tool, id: event.session_id }));
      }
      key = realKey;
    }
  }
  if (event.kind === "started" && pendingSwitches.has(runId)) {
    const ps = pendingSwitches.get(runId)!;
    pendingSwitches.delete(runId);
    const newId = event.session_id;
    if (newId) {
      const newKey = chatKey({ tool: ps.activeTool, id: newId });
      if (newKey !== ps.oldKey) {
        const old = chats.get(ps.oldKey);
        chats.set(newKey, {
          items: old?.lastPrompt ? [{ kind: "user", text: old.lastPrompt, atMs: old.run?.startedAt }] : [],
          run: old?.run ?? null,
          doneCount: 0,
          pastTasks: old?.pastTasks,
          lastPrompt: old?.lastPrompt,
        });
        // Keep the old chat marked busy until the run ends, so it can't take a second send.
        switchedFrom.set(runId, ps.oldKey);
        runToChat.set(runId, newKey);
        if (stopWhenStarted.delete(ps.oldKey)) stopWhenStarted.add(newKey);
        key = newKey;
      }
      saveMode({ tool: ps.activeTool, id: newId }, ps.mode);
      update(chatKey({ tool: ps.activeTool, id: newId }), (c) => ({ ...c, runMode: ps.mode }));
      listeners.forEach((l) => l());
      ps.onAdopted({
        tool: ps.activeTool,
        id: newId,
        title: ps.title,
        folder: ps.folder,
        thread: ps.threadId,
        updatedMs: Date.now(),
        isNew: newKey !== ps.oldKey,
        pendingModel: ps.activeModel,
        pendingSource: ps.activeSource,
        pendingEffort: ps.activeEffort,
        via: ps.activeVia ?? undefined,
      });
    }
  }
  if (key && event.kind === "background_tasks") {
    if (seq != null) rememberSeq(runId, seq);
    const target = key;
    update(target, (c) => {
      // An older run's empty list can arrive after a newer run listed its own tasks.
      if (event.tasks.length === 0 && c.backgroundRunId && c.backgroundRunId !== runId) return c;
      return {
        ...c,
        backgroundTasks: event.tasks,
        backgroundRunId: event.tasks.length > 0 ? runId : undefined,
        // Nothing runs in the background any more, so no background subagent does either; one
        // still shown live missed its end (T-126). A subagent of a turn still running is spared.
        subagents:
          event.tasks.length === 0 && c.backgroundRunId === runId && c.run?.id !== runId
            ? endLiveSubagents(c.subagents, (s) => s.background, "done")
            : c.subagents,
      };
    });
    // A steer sent into that process (T-127) that it never read before it ended goes back to
    // the queue once the chat has stayed idle a while.
    if (event.tasks.length === 0 && !chats.get(target)?.run && unreadSteers(chats.get(target)?.items ?? []).length > 0)
      expireUnreadSteers(target);
    // Not while the CLI's own next turn of this run is live in the chat (the agent stopped its
    // last task itself): that turn's `done` is still to come and must find the chat, or the chat
    // stays "Working" and drops the rest of the run (T-126). Its `done` releases the run instead.
    if (event.tasks.length === 0 && finishedRuns.delete(runId) && chats.get(target)?.run?.id !== runId) {
      runToChat.delete(runId);
      // Still found by its chat: the agent may now answer what the task left (T-100).
      rememberEnded(runId, target);
    }
    return;
  }
  if (key && event.kind === "subagent") {
    if (seq != null) rememberSeq(runId, seq);
    applySubagent(key, event);
    return;
  }
  if (key && event.kind === "mcp_servers") {
    if (seq != null) rememberSeq(runId, seq);
    update(key, (c) => ({ ...c, mcpServers: event.servers, mcpRunId: runId }));
    return;
  }
  if (key) {
    if (seq != null) rememberSeq(runId, seq);
    // An old background run (for example one stopped during a model switch) must not write
    // events into or clear a newer or in-flight (`id === ""`) run on this chat (T-127).
    const activeRun = chats.get(key)?.run;
    if (activeRun && activeRun.id !== runId) {
      if (event.kind === "done" || event.kind === "failed" || event.kind === "cancelled") {
        pendingSwitches.delete(runId);
        finishedRuns.delete(runId);
        runToChat.delete(runId);
        rememberEnded(runId, key);
      }
      return;
    }
    apply(key, event, runId);
  } else pushEarly(msg);
  if (event.kind === "done" || event.kind === "failed" || event.kind === "cancelled") {
    pendingSwitches.delete(runId);
    const from = switchedFrom.get(runId);
    if (from) {
      switchedFrom.delete(runId);
      update(from, (c) => ({ ...c, run: null, doneCount: event.kind === "done" ? c.doneCount + 1 : c.doneCount }));
    }
    if (key) {
      // A run still listing background tasks stays mapped until its list empties (T-055).
      const live = chats.get(key);
      if (live?.backgroundRunId === runId && (live.backgroundTasks?.length ?? 0) > 0) finishedRuns.add(runId);
      else {
        runToChat.delete(runId);
        // A list can still arrive after the reply, such as one started by the CLI's own next turn.
        rememberEnded(runId, key);
      }
      if (key.startsWith("new:")) pending.delete(key);
      if (key.startsWith("remote:")) remotePending.delete(key);
    }
  }
}

/** Runs a hub subagent's events through the same reducer as a chat reply, into a private live chat under
 * `key` (T-130), so the subagent tab shows thinking, text and tool steps exactly as a chat does. Called by
 * SubagentArtifact; it never sees a run id, so it touches no run bookkeeping. `dropLive` frees it. */
export function feedLiveEvents(key: string, events: ProviderEvent[]) {
  for (const ev of events) apply(key, ev);
}

/** Forgets a private live chat made by `feedLiveEvents` (T-130). */
export function dropLive(key: string) {
  if (chats.delete(key)) listeners.forEach((l) => l());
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
  /** The team picked for it (T-144); null follows the default one. */
  team: string | null = null,
): string {
  const key = `new:${++nextNew}`;
  const title = promptTitle(prompt);
  if (local) tool = local.engine === "plain" ? "hub" : "claudeCode";
  pending.set(key, { tool, model, source: local?.source ?? null, effort, folder, title, mode });
  update(key, () => ({
    items: [{ kind: "user", text: prompt, atMs: Date.now() }],
    run: { id: "", startedAt: Date.now(), outputTokens: 0 },
    doneCount: 0,
    lastPrompt: prompt,
  }));
  void (async () => {
    try {
      await ensureLiveRuns();
      const id = await api.startChat(
        tool,
        model,
        effort,
        folder,
        prompt,
        mode,
        local?.source ?? null,
        local?.engine ?? null,
        team,
      );
      const existingKey = runToChat.get(id);
      if (existingKey && existingKey.startsWith("remote:")) {
        // `run_started` arrived before `startChat` resolved: fold its streamed state into `new:N`.
        const remote = chats.get(existingKey);
        chats.delete(existingKey);
        remotePending.delete(existingKey);
        runToChat.set(id, key);
        update(key, (c) => ({
          ...(remote ?? c),
          items: remote ? remote.items : c.items,
          run: remote ? remote.run : c.run && { ...c.run, id },
          lastPrompt: prompt,
          runMode: mode,
        }));
        if (stopWhenStarted.delete(key)) void api.cancelChatRun(id);
        drainEarly(id);
      } else if (existingKey && existingKey !== key) {
        // `run_started` (Hub) or `Started` already bound the real chat key before `startChat` returned.
        const meta = pending.get(key);
        pending.delete(key);
        chats.delete(key);
        if (stopWhenStarted.delete(key)) void api.cancelChatRun(id);
        if (meta) {
          const sessionId = existingKey.slice(existingKey.indexOf(":") + 1);
          const chat: ChatSummary = {
            tool: meta.tool,
            id: sessionId,
            title: meta.title,
            folder: meta.folder,
            updatedMs: Date.now(),
            isNew: true,
            pendingModel: meta.model,
            pendingSource: meta.source,
            pendingEffort: meta.effort,
          };
          saveMode(chat, meta.mode);
          update(existingKey, (c) => ({ ...c, runMode: meta.mode }));
          newChatListeners.forEach((l) => l(key, chat));
        }
        drainEarly(id);
      } else {
        runToChat.set(id, key);
        update(key, (c) => ({ ...c, run: c.run && { ...c.run, id } }));
        if (stopWhenStarted.delete(key)) void api.cancelChatRun(id);
        drainEarly(id);
      }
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

/** Stops earlier runs of this chat from steering its live state. A finished run still listing
 * background tasks stays mapped, and the CLI's own next turn can end later with a `done`; that
 * event must not clear the `run` of the message being sent now (which would reload the history
 * and wipe the new message from view). Called by `sendMessage` before it adds the new run. */
function detachOldRuns(key: string) {
  for (const [runId, k] of [...runToChat]) {
    if (k !== key) continue;
    runToChat.delete(runId);
    finishedRuns.delete(runId);
  }
  // The backend ends those runs' processes; nothing they send later belongs to this chat (T-100).
  for (const [runId, k] of [...endedRuns]) if (k === key) endedRuns.delete(runId);
}

export interface PastTasks {
  atMs: number;
  tasks: PlanTask[];
}

/** The finished lists to keep once a new message replaces the current one (T-149). Called by
 * `sendMessage` and `switchChat`. */
function keepFinishedTasks(c: LiveChat): PastTasks[] | undefined {
  if (!c.tasks?.length || c.tasks.some((t) => t.status !== "completed")) return c.pastTasks;
  return [...(c.pastTasks ?? []), { atMs: c.tasksAt ?? 0, tasks: c.tasks }];
}

/** Sends a message; the reply streams into this chat's live items. */
export async function sendMessage(chat: ChatRef, prompt: string, mode: PermissionMode) {
  const key = chatKey(chat);
  detachOldRuns(key);
  restoreUnreadSteers(key);
  pauseFollowUps(key, null);
  update(key, (c) => ({
    ...c,
    items: [...c.items, { kind: "user", text: prompt, atMs: Date.now() }],
    run: { id: "", startedAt: Date.now(), outputTokens: 0 },
    pastTasks: keepFinishedTasks(c),
    tasks: null,
    // A new process ends the chat's old background tasks (T-055); ChatView steers into them
    // instead, or asks first (T-127).
    backgroundTasks: undefined,
    backgroundRunId: undefined,
    subagents: undefined,
    lastPrompt: prompt,
    runMode: mode,
  }));
  try {
    await ensureLiveRuns();
    const id = await api.sendChatMessage(chat.tool, chat.id, prompt, mode);
    runToChat.set(id, key);
    update(key, (c) => (c.run && c.run.id === "" ? { ...c, run: { ...c.run, id } } : c));
    if (stopWhenStarted.delete(key)) void api.cancelChatRun(id);
    drainEarly(id);
  } catch (e) {
    stopWhenStarted.delete(key);
    apply(key, { kind: "failed", error: typeof e === "string" ? e : "The message couldn't be sent." });
  }
}

/** Switches an open chat to another model/provider and sends `prompt` (T-046). Called by ChatView.
 * `onFailed` runs only when the switch request itself fails, so the view can restore the user's choice. */
export function switchChat(
  chat: ChatRef & { title?: string; folder?: string | null },
  target: SwitchTarget,
  carry: SwitchCarry,
  prompt: string,
  mode: PermissionMode,
  onAdopted: (c: ChatSummary) => void,
  onAfterSwitch?: () => void,
  resetContext = false,
  onFailed?: () => void,
): string {
  const oldKey = chatKey(chat);
  restoreUnreadSteers(oldKey);
  pauseFollowUps(oldKey, null);
  const title = chat.title ?? promptTitle(prompt);
  const folder = chat.folder ?? null;
  update(oldKey, (c) => ({
    ...c,
    items: [...c.items, { kind: "user", text: prompt, atMs: Date.now() }],
    run: { id: "", startedAt: Date.now(), outputTokens: 0 },
    pastTasks: keepFinishedTasks(c),
    tasks: null,
    lastPrompt: prompt,
    runMode: mode,
  }));
  void (async () => {
    let result: Awaited<ReturnType<typeof api.switchChatModel>>;
    try {
      await ensureLiveRuns();
      result = await api.switchChatModel(chat.tool, chat.id, target, carry, prompt, mode, resetContext);
    } catch (e) {
      stopWhenStarted.delete(oldKey);
      apply(oldKey, { kind: "failed", error: typeof e === "string" ? e : "Couldn't switch model." });
      onFailed?.();
      return;
    }
    try {
      // The switch succeeded and ended the old session's background workers, so detach them now
      // (a failed switch above kept them live and attached).
      detachOldRuns(oldKey);
      update(oldKey, (c) => ({
        ...c,
        backgroundTasks: undefined,
        backgroundRunId: undefined,
        subagents: undefined,
      }));
      onAfterSwitch?.();
      let activeKey = oldKey;
      const existingKey = runToChat.get(result.runId);
      if (result.activeId) {
        const nextKey = chatKey({ tool: result.activeTool, id: result.activeId });
        const switchedSession = nextKey !== oldKey;
        if (switchedSession) {
          const old = chats.get(oldKey);
          const alreadyStreamed = existingKey === nextKey ? chats.get(nextKey) : undefined;
          chats.set(nextKey, {
            items: alreadyStreamed?.items.length
              ? alreadyStreamed.items
              : [{ kind: "user", text: prompt, atMs: Date.now() }],
            run: alreadyStreamed?.run ?? (old?.run ? { ...old.run, id: result.runId } : null),
            doneCount: alreadyStreamed?.doneCount ?? 0,
            pastTasks: old?.pastTasks,
            tasks: alreadyStreamed?.tasks ?? null,
            backgroundTasks: alreadyStreamed?.backgroundTasks,
            backgroundRunId: alreadyStreamed?.backgroundRunId,
            subagents: alreadyStreamed?.subagents,
            mcpServers: alreadyStreamed?.mcpServers,
            mcpRunId: alreadyStreamed?.mcpRunId,
            lastPrompt: prompt,
            runMode: mode,
          });
          switchedFrom.set(result.runId, oldKey);
          if (stopWhenStarted.delete(oldKey)) stopWhenStarted.add(nextKey);
          activeKey = nextKey;
        }
        runToChat.set(result.runId, activeKey);
        update(activeKey, (c) => (c.run && c.run.id === "" ? { ...c, run: { ...c.run, id: result.runId } } : c));
        saveMode({ tool: result.activeTool, id: result.activeId }, mode);
        onAdopted({
          tool: result.activeTool,
          id: result.activeId,
          title,
          folder,
          thread: result.threadId,
          updatedMs: Date.now(),
          isNew: switchedSession,
          pendingModel: target.model,
          pendingSource: target.source,
          pendingEffort: target.effort,
          via: result.activeVia ?? undefined,
        });
      } else if (existingKey && !existingKey.startsWith("remote:") && existingKey !== oldKey) {
        // `Started` already adopted the new segment before `switchChatModel` resolved.
        const newId = existingKey.slice(existingKey.indexOf(":") + 1);
        switchedFrom.set(result.runId, oldKey);
        if (stopWhenStarted.delete(oldKey)) stopWhenStarted.add(existingKey);
        activeKey = existingKey;
        saveMode({ tool: result.activeTool, id: newId }, mode);
        update(existingKey, (c) => ({ ...c, pastTasks: chats.get(oldKey)?.pastTasks, runMode: mode }));
        onAdopted({
          tool: result.activeTool,
          id: newId,
          title,
          folder,
          thread: result.threadId,
          updatedMs: Date.now(),
          isNew: true,
          pendingModel: target.model,
          pendingSource: target.source,
          pendingEffort: target.effort,
          via: result.activeVia ?? undefined,
        });
      } else {
        if (existingKey && existingKey.startsWith("remote:")) {
          const remote = chats.get(existingKey);
          chats.delete(existingKey);
          remotePending.delete(existingKey);
          if (remote) {
            update(oldKey, (c) => ({
              ...c,
              items: [...c.items.slice(0, -1), ...remote.items],
              run: remote.run,
              tasks: remote.tasks,
              subagents: remote.subagents,
            }));
          }
        }
        pendingSwitches.set(result.runId, {
          oldKey,
          activeTool: result.activeTool,
          activeModel: target.model,
          activeSource: target.source,
          activeEffort: target.effort,
          activeVia: result.activeVia,
          threadId: result.threadId,
          title,
          folder,
          mode,
          onAdopted,
        });
        runToChat.set(result.runId, oldKey);
        update(oldKey, (c) => (c.run && c.run.id === "" ? { ...c, run: { ...c.run, id: result.runId } } : c));
      }
      if (stopWhenStarted.delete(activeKey)) void api.cancelChatRun(result.runId);
      drainEarly(result.runId);
    } catch (e) {
      // The switch itself worked; a failure here is in the follow-up bookkeeping, not the switch.
      console.error("Model switch follow-up failed", e);
    }
  })();
  return oldKey;
}

/** Stops the chat's running reply, if any. Takes a chat or a temporary new-chat key. */
export function stopReply(chat: ChatRef | string) {
  const key = typeof chat === "string" ? chat : chatKey(chat);
  const run = chats.get(key)?.run;
  if (run?.id) {
    const runId = run.id;
    void api.cancelChatRun(runId).then((live) => {
      // The hub no longer holds the run, so no "cancelled" will come: end the reply here, or
      // the chat shows "Working" forever and the next message can't be sent (T-126).
      if (live || chats.get(key)?.run?.id !== runId) return;
      // Ended the way a real "cancelled" ends it (switch and new-chat bookkeeping included),
      // then released even if a stale task list would keep it mapped.
      finishedRuns.delete(runId);
      runToChat.set(runId, key);
      onEvent({ runId, event: { kind: "cancelled" } });
      finishedRuns.delete(runId);
      runToChat.delete(runId);
      rememberEnded(runId, key);
    });
  } else if (run) stopWhenStarted.add(key);
}

/** Drops the live items once the reloaded history shows them (Claude Code only). Does
 * nothing while a reply runs, since the history can't hold that reply yet. A steer Claude
 * hasn't read yet stays (T-110): the history doesn't hold it, Claude answers it as its next
 * turn, and the queue waits for it. */
export function clearItems(chat: ChatRef) {
  // T-056: the replies' times survive, since history doesn't hold them; `groupReplies` puts each under
  // its own reply (T-217).
  update(chatKey(chat), (c) => {
    if (c.run) return c;
    const worked = c.items.filter((i) => i.kind === "worked").slice(-MAX_WORKED);
    const unread = c.items.filter((i) => i.kind === "user" && i.steer);
    return { ...c, items: [...worked, ...unread] };
  });
}

const subscribe = (l: () => void) => {
  if (!listening) void ensureLiveRuns().catch(() => {});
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

const MODES: readonly PermissionMode[] = ["auto", "ask", "acceptEdits", "plan", "fullAccess"];

/** Once per device: chats saved on the old default, Accept edits, move to Auto (T-209). */
function moveOldDefaultToAuto() {
  const done = `${MODE_KEY}.auto`;
  if (localStorage.getItem(done)) return;
  const all = JSON.parse(localStorage.getItem(MODE_KEY) ?? "{}") as Record<string, PermissionMode>;
  const kept = Object.entries(all).filter(([, mode]) => mode !== "acceptEdits");
  localStorage.setItem(MODE_KEY, JSON.stringify(Object.fromEntries(kept)));
  localStorage.setItem(done, "1");
}

/** The owner's last permission choice for a chat; "auto" by default (owner, 2026-12-28). */
export function savedMode(chat: ChatRef): PermissionMode {
  try {
    moveOldDefaultToAuto();
    const all = JSON.parse(localStorage.getItem(MODE_KEY) ?? "{}") as Record<string, PermissionMode>;
    const m = all[chatKey(chat)];
    return m && MODES.includes(m) ? m : "auto";
  } catch {
    return "auto";
  }
}

/** "Allow and switch to Auto" was picked on a card of this chat (T-209): its running reply counts as on
 * Auto and its next message runs there. Called by the approvals store. */
export function chatSwitchedToAuto(chat: ChatRef) {
  saveMode(chat, "auto");
  const key = chatKey(chat);
  if (chats.has(key)) update(key, (c) => ({ ...c, runMode: "auto" }));
}

export function saveMode(chat: ChatRef, mode: PermissionMode) {
  try {
    moveOldDefaultToAuto();
    const all = JSON.parse(localStorage.getItem(MODE_KEY) ?? "{}") as Record<string, PermissionMode>;
    all[chatKey(chat)] = mode;
    localStorage.setItem(MODE_KEY, JSON.stringify(all));
  } catch {
    /* storage full or blocked: the choice lasts for this session only */
  }
}
