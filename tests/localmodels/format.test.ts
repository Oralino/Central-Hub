import assert from "node:assert/strict";
import { test } from "node:test";
import type { LocalModelStatus, LocalModelUser } from "../../src/localmodels/api.ts";
import { factsLine, leadModel, stateWord, useLine } from "../../src/localmodels/format.ts";

const status = (over: Partial<LocalModelStatus> = {}): LocalModelStatus => ({
  source: "ollama",
  model: "qwen38-27b-64k",
  state: "loaded",
  sinceMs: null,
  memoryGb: null,
  contextTokens: null,
  unloadsAtMs: null,
  canUnload: true,
  error: null,
  users: [],
  ...over,
});

const user = (over: Partial<LocalModelUser> = {}): LocalModelUser => ({
  id: "u1",
  kind: "subagent",
  name: "Search",
  chat: null,
  sinceMs: null,
  ...over,
});

test("the button shows the most important state, the first one winning a tie", () => {
  assert.equal(leadModel([]), null);
  const loaded = status({ state: "loaded", model: "loaded" });
  const inUse = status({ state: "inUse", model: "inUse" });
  assert.equal(leadModel([loaded]), loaded);
  assert.equal(leadModel([loaded, inUse]), inUse);
  assert.equal(leadModel([loaded, loaded]), loaded);
  assert.equal(leadModel([inUse, inUse]), inUse);
  const waiting = status({ state: "waiting", model: "waiting" });
  const failed = status({ state: "failed", model: "failed" });
  const loading = status({ state: "loading", model: "loading" });
  const unloading = status({ state: "unloading", model: "unloading" });
  assert.equal(leadModel([loaded, loading, waiting, failed, unloading, inUse]), waiting);
  assert.equal(leadModel([loaded, loading, failed, unloading, inUse]), failed);
  assert.equal(leadModel([failed, loading, failed, inUse]), failed);
  assert.equal(leadModel([loaded, loading, unloading, inUse]), loading);
  assert.equal(leadModel([loaded, unloading, inUse, unloading]), unloading);
  assert.equal(leadModel([unloading, inUse, inUse]), unloading);
  assert.equal(leadModel([inUse, inUse, loaded]), inUse);
});

test("every state has its own word, and none has one", () => {
  assert.equal(stateWord(null), "No model");
  assert.equal(stateWord(status({ state: "waiting" })), "Needs you");
  assert.equal(stateWord(status({ state: "failed" })), "Failed");
  assert.equal(stateWord(status({ state: "loading" })), "Loading");
  assert.equal(stateWord(status({ state: "unloading" })), "Unloading");
  assert.equal(stateWord(status({ state: "inUse" })), "In use");
  assert.equal(stateWord(status({ state: "loaded" })), "Loaded");
});

test("the facts name the source, the memory of a running model and the context", () => {
  assert.equal(factsLine(status({ source: "ollama" })), "Ollama");
  assert.equal(factsLine(status({ source: "strata" })), "Strata");
  assert.equal(
    factsLine(status({ source: "strata", memoryGb: 31.6, contextTokens: 131072, state: "inUse" })),
    "Strata, about 32 GB of memory, 128K context",
  );
  assert.equal(factsLine(status({ source: "ollama", memoryGb: 14.24, state: "loaded" })), "Ollama, 14.2 GB of memory");
  assert.equal(factsLine(status({ source: "ollama", contextTokens: 65536 })), "Ollama, 64K context");
  assert.equal(
    factsLine(status({ memoryGb: 8, contextTokens: 20480, state: "loaded" })),
    "Ollama, 8.0 GB of memory, 20K context",
  );
});

test("a model that is not running hides its memory", () => {
  for (const state of ["waiting", "failed"] as const) {
    assert.equal(factsLine(status({ state, memoryGb: 14.2 })), "Ollama");
  }
  for (const state of ["loading", "inUse", "loaded", "unloading"] as const) {
    assert.equal(factsLine(status({ state, memoryGb: 14.2 })), "Ollama, 14.2 GB of memory");
  }
});

test("waiting asks the owner, and says who asked", () => {
  assert.equal(useLine(status({ state: "waiting" }), 0, null), "A subagent needs it loaded");
  assert.equal(
    useLine(status({ state: "waiting", users: [user({ kind: "chat", chat: "chat-1" })] }), 0, "chat-1"),
    "This chat needs it loaded",
  );
  assert.equal(
    useLine(status({ state: "waiting", users: [user({ name: "Qwen worker", sinceMs: 1000 })] }), 0, null),
    "Qwen worker needs it loaded",
  );
  assert.equal(
    useLine(status({ state: "waiting", users: [user(), user({ id: "u2" })] }), 0, null),
    "Search and 1 other needs it loaded",
  );
});

test("a failed model says why, or that it did not load", () => {
  assert.equal(useLine(status({ state: "failed" }), 0, null), "It didn't load.");
  assert.equal(
    useLine(status({ state: "failed", error: "Strata is not answering." }), 0, null),
    "Strata is not answering.",
  );
});

test("loading names who waits for it and how long it takes", () => {
  const start = 100000;
  assert.equal(useLine(status({ state: "loading", sinceMs: start }), start + 24000, null), "Loading for 0:24");
  assert.equal(useLine(status({ state: "loading" }), start, null), "Loading now");
  const thisChat = status({ state: "loading", sinceMs: start, users: [user({ kind: "chat", chat: "c1" })] });
  assert.equal(useLine(thisChat, start + 24000, "c1"), "For this chat, 0:24");
  const otherChat = status({ state: "loading", sinceMs: start, users: [user({ kind: "chat", chat: "c2" })] });
  assert.equal(useLine(otherChat, start + 24000, "c1"), "For another chat, 0:24");
  const subagent = status({ state: "loading", sinceMs: start, users: [user({ name: "" })] });
  assert.equal(useLine(subagent, start + 24000, null), "For a subagent, 0:24");
  const named = status({ state: "loading", sinceMs: start, users: [user({ name: "Qwen worker" })] });
  assert.equal(useLine(named, start + 24000, null), "For Qwen worker, 0:24");
  const job = status({ state: "loading", sinceMs: start, users: [user({ kind: "job", name: "Build the site" })] });
  assert.equal(useLine(job, start + 24000, null), "For Build job: Build the site, 0:24");
  const handoff = status({ state: "loading", sinceMs: start, users: [user({ kind: "handoff", name: "" })] });
  assert.equal(useLine(handoff, start + 24000, null), "For chat handoff, 0:24");
  const two = status({
    state: "loading",
    sinceMs: start,
    users: [user({ name: "" }), user({ id: "u2", name: "" }), user({ id: "u3", name: "" })],
  });
  assert.equal(useLine(two, start + 24000, null), "For a subagent and 2 others, 0:24");
  const one = status({ state: "loading", sinceMs: start, users: [user({ name: "" }), user({ id: "u2" })] });
  assert.equal(useLine(one, start + 24000, null), "For a subagent and 1 other, 0:24");
  assert.equal(
    useLine(status({ state: "loading", users: [user({ kind: "chat", chat: "c1" })] }), start, "c1"),
    "For this chat",
  );
});

test("unloading and working say what the model is doing", () => {
  assert.equal(useLine(status({ state: "unloading", sinceMs: 0 }), 5000, null), "Freeing memory");
  assert.equal(useLine(status({ state: "inUse" }), 0, null), "Working");
  const chat = status({ state: "inUse", users: [user({ kind: "chat", chat: "c1" })] });
  assert.equal(useLine(chat, 0, "c1"), "This chat");
  assert.equal(useLine(chat, 0, "c2"), "Another chat");
  const busy = status({ state: "inUse", users: [user({ name: "Qwen worker", sinceMs: 0 })] });
  assert.equal(useLine(busy, 130000, null), "Qwen worker, 2:10");
  assert.equal(useLine(busy, 5000, null), "Qwen worker, 0:05");
  assert.equal(useLine(busy, 3725000, null), "Qwen worker, 1:02:05");
  assert.equal(useLine(busy, 1000, null), "Qwen worker, 0:01");
  assert.equal(useLine(busy, -5000, null), "Qwen worker, 0:00");
});

test("a loaded model says whether it stays or leaves", () => {
  assert.equal(useLine(status({ state: "loaded" }), 0, null), "Not in use, stays loaded");
  assert.equal(useLine(status({ unloadsAtMs: 300000 }), 0, null), "Not in use, unloads in 5 min");
  assert.equal(useLine(status({ unloadsAtMs: 90000 }), 0, null), "Not in use, unloads in 2 min");
  assert.equal(useLine(status({ unloadsAtMs: 60000 }), 0, null), "Not in use, unloads in 1 min");
  assert.equal(useLine(status({ unloadsAtMs: 59999 }), 0, null), "Not in use, unloads in under a minute");
  assert.equal(useLine(status({ unloadsAtMs: 1 }), 0, null), "Not in use, unloads in under a minute");
});

test("a model started in the Strata app says so instead of guessing whether it is used", () => {
  const line = useLine(status({ state: "loaded", canUnload: false }), 0, null);
  assert.equal(line, "Started in Strata, so it is unloaded there");
});
