import { test } from "node:test";
import assert from "node:assert/strict";
import { placeInReplies, type Block } from "../src/chats/replyGroups.ts";

const user = (key: string, atMs?: number): Block => ({ kind: "user", key, text: key, atMs });
const reply = (key: string): Block => ({
  kind: "reply",
  key,
  steps: [],
  answer: null,
  worked: null,
  running: false,
  notes: [],
});
const place = (blocks: Block[], at: number[]) => Object.fromEntries(placeInReplies(blocks, at, (n) => n));

test("each thing goes to the reply to the last message sent before it", () => {
  const blocks = [user("u1", 100), reply("a"), user("u2", 200), reply("b")];
  assert.deepEqual(place(blocks, [150, 250, 199]), { a: [150, 199], b: [250] });
});

test("without send times it goes to the newest reply", () => {
  assert.deepEqual(place([user("u1"), reply("a"), user("u2"), reply("b")], [150]), { b: [150] });
});

test("older than the first timed message: the last reply before it", () => {
  const blocks = [user("u1"), reply("a"), user("u2"), reply("b"), user("u3", 500), reply("c")];
  assert.deepEqual(place(blocks, [150, 600, 0]), { b: [150, 0], c: [600] });
});

test("no replies, nothing placed", () => {
  assert.deepEqual(place([user("u1", 1)], [5]), {});
});
