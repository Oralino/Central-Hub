import assert from "node:assert/strict";
import { test } from "node:test";
import { createTranscriptCache } from "../../src/chats/transcriptCache.ts";

test("keeps the chats opened last and drops the oldest", () => {
  const cache = createTranscriptCache<number>(2);
  cache.set("a", 1);
  cache.set("b", 2);
  cache.set("a", 3);
  cache.set("c", 4);
  assert.equal(cache.get("a"), 3);
  assert.equal(cache.get("b"), undefined);
  assert.equal(cache.get("c"), 4);
});
