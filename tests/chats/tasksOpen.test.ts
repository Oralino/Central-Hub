import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { savedTasksOpen, saveTasksOpen } from "../../src/chats/tasksOpen.ts";

const store = new Map<string, string>();
beforeEach(() => {
  store.clear();
  globalThis.localStorage = {
    getItem: (k: string) => store.get(k) ?? null,
    setItem: (k: string, v: string) => void store.set(k, v),
  } as unknown as Storage;
});

test("T-208: each chat keeps its own choice, and none until one is made", () => {
  assert.equal(savedTasksOpen("codex:a"), null);
  saveTasksOpen("codex:a", false);
  saveTasksOpen("codex:b", true);
  assert.equal(savedTasksOpen("codex:a"), false);
  assert.equal(savedTasksOpen("codex:b"), true);
});

test("T-208: the oldest choices are dropped past 200 chats", () => {
  for (let i = 0; i <= 200; i++) saveTasksOpen(`codex:${i}`, true);
  assert.equal(savedTasksOpen("codex:0"), null);
  assert.equal(savedTasksOpen("codex:200"), true);
});
