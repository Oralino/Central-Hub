// A chat run seen from two devices (T-187): src/chats/liveRuns.ts run against a pretend core. Vite
// loads it, because the app's files import each other without extensions.
import assert from "node:assert/strict";
import { after, beforeEach, test } from "node:test";
import { fileURLToPath } from "node:url";
import * as React from "react";
import { createServer } from "vite";

type Live = typeof import("../../src/chats/liveRuns.ts");
type Queue = typeof import("../../src/chats/followUps.ts");
type Snapshot = import("../../src/chats/api.ts").ActiveChatRun;

let send: (msg: unknown) => void = () => {};
let active: Snapshot[] = [];
let answers: Record<string, () => unknown> = {};
const callbacks = new Map<number, (e: unknown) => void>();
let nextCallback = 0;
Object.assign(globalThis, {
  window: {
    __TAURI_INTERNALS__: {
      transformCallback: (f: (e: unknown) => void) => (callbacks.set(++nextCallback, f), nextCallback),
      invoke: async (cmd: string, args: { event: string; handler: number }) => {
        if (cmd === "plugin:event|listen") {
          if (args.event !== "chat-event") return 1;
          send = (payload) => callbacks.get(args.handler)?.({ payload });
          return 1;
        }
        if (cmd === "list_active_chat_runs") return active;
        return answers[cmd]?.();
      },
    },
  },
  localStorage: { getItem: () => null, setItem: () => {} },
});

const vite = await createServer({
  root: fileURLToPath(new URL("../..", import.meta.url)),
  configFile: false,
  logLevel: "error",
  // The browser mock needs a page.
  plugins: [{ name: "no-mock", load: (id) => (id.endsWith("/src/chats/devMock.ts") ? "export {}" : undefined) }],
  server: { middlewareMode: true, hmr: false, ws: false, watch: null },
  optimizeDeps: { noDiscovery: true },
});
after(() => vite.close());
const live = (await vite.ssrLoadModule("/src/chats/liveRuns.ts")) as Live;
const queue = (await vite.ssrLoadModule("/src/chats/followUps.ts")) as Queue;

/** What a component using the hook sees now: a stand-in for React's renderer that only reads stores. */
const internals = React as unknown as Record<string, { H: unknown }>;
function read<T>(hook: () => T): T {
  const react = internals.__CLIENT_INTERNALS_DO_NOT_USE_OR_WARN_USERS_THEY_CANNOT_UPGRADE;
  const before = react.H;
  react.H = { useSyncExternalStore: (_: unknown, get: () => unknown) => get() };
  try {
    return hook();
  } finally {
    react.H = before;
  }
}

let n = 0;
let chat = { tool: "claudeCode" as const, id: "" };
let run = "";
const key = () => `claudeCode:${chat.id}`;
const view = () => read(() => live.useLiveChat(chat));
const queued = () => read(() => queue.useFollowUps(key())).items.map((i) => i.text);
const shown = () => view().items.map((i) => ("text" in i ? `${i.kind}:${i.text}` : i.kind));
const event = (seq: number | undefined, e: object) => send({ runId: run, seq, event: e });
const start = (seq = 1) =>
  event(seq, {
    kind: "run_started",
    tool: "claudeCode",
    chat_id: chat.id,
    prompt: "hello",
    mode: "acceptEdits",
    started_at_ms: 1,
  });
const snapshot = (seq: number, events: Snapshot["events"], on = true): Snapshot => ({
  runId: run,
  tool: "claudeCode",
  chatId: chat.id,
  prompt: "hello",
  mode: "acceptEdits",
  startedAtMs: 1,
  active: on,
  seq,
  events,
});

beforeEach(async () => {
  n += 1;
  chat = { tool: "claudeCode", id: `chat-${n}` };
  run = `run-${n}`;
  active = [];
  answers = {};
  await live.ensureLiveRuns();
});

test("a run started on another device shows its prompt and streams", () => {
  start();
  event(2, { kind: "text_delta", text: "Hi" });
  event(3, { kind: "text_delta", text: " there" });
  assert.deepEqual(shown(), ["user:hello", "text:Hi there"]);
  assert.equal(view().run?.id, run);
  event(4, { kind: "done", response: "Hi there" });
  assert.equal(view().run, null);
  assert.equal(view().doneCount, 1);
});

test("a snapshot catches up mid-run, and events it already holds are not shown twice", async () => {
  active = [snapshot(3, [{ kind: "text_delta", text: "Hi there" }])];
  await live.syncLiveRuns();
  event(3, { kind: "text_delta", text: " there" });
  event(4, { kind: "text_delta", text: "!" });
  assert.deepEqual(shown(), ["user:hello", "text:Hi there!"]);
});

test("a run that ended while this device was away is closed", async () => {
  start();
  await live.syncLiveRuns();
  assert.equal(view().run, null);
  assert.equal(view().doneCount, 1);
});

test("this device's own message binds to its run and is shown once", async () => {
  answers.send_chat_message = () => {
    start();
    return run;
  };
  await live.sendMessage(chat, "hello", "acceptEdits");
  assert.deepEqual(shown(), ["user:hello"]);
  assert.equal(view().run?.id, run);
});

test("a steer from another device that is never read is not queued here", () => {
  start();
  event(undefined, { kind: "steered", id: `s-${n}`, text: "be brief", at_ms: 2 });
  assert.deepEqual(shown(), ["user:hello", "user:be brief"]);
  event(2, { kind: "cancelled" });
  assert.deepEqual(queued(), []);
  assert.deepEqual(shown(), ["user:hello", "stopped"]);
});

test("this device's own unread steer goes back to its queue once", async () => {
  start();
  const id = `s-${n}`;
  answers.steer_chat_run = () => {
    event(undefined, { kind: "steered", id, text: "be brief", at_ms: 2 });
    return id;
  };
  assert.equal(await live.steerMessage(chat, "be brief"), null);
  assert.deepEqual(shown(), ["user:hello", "user:be brief"]);
  event(2, { kind: "cancelled" });
  assert.deepEqual(queued(), ["be brief"]);
});

test("after a reload of the run, an own unread steer still goes back to the queue", async () => {
  start();
  const id = `s-${n}`;
  answers.steer_chat_run = () => id;
  await live.steerMessage(chat, "be brief");
  active = [snapshot(5, [{ kind: "steered", id, text: "be brief", at_ms: 2 }])];
  await live.syncLiveRuns();
  event(6, { kind: "failed", error: "no" });
  assert.deepEqual(queued(), ["be brief"]);
});

test("a steer read before it is announced shows as read", () => {
  start();
  event(2, { kind: "steer_read", id: `s-${n}` });
  event(undefined, { kind: "steered", id: `s-${n}`, text: "be brief", at_ms: 2 });
  event(3, { kind: "cancelled" });
  assert.deepEqual(shown(), ["user:hello", "user:be brief", "stopped"]);
});

test("a switch on another device moves the open chat to the new session", () => {
  const moves: string[] = [];
  const stop = live.onRemoteSwitch((from, to) => moves.push(`${from} > ${to.tool}:${to.id}`));
  event(1, {
    kind: "run_started",
    tool: "codex",
    chat_id: "",
    prompt: "go on",
    mode: "ask",
    started_at_ms: 1,
    from_tool: "claudeCode",
    from_chat_id: chat.id,
  });
  event(2, { kind: "started", model: "gpt", session_id: `new-${n}` });
  stop();
  assert.deepEqual(moves, [`${key()} > codex:new-${n}`]);
  const next = read(() => live.useLiveChat({ tool: "codex", id: `new-${n}` }));
  assert.equal(next.run?.id, run);
});
