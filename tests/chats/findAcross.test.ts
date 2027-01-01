import assert from "node:assert/strict";
import { test } from "node:test";
import { findAcross } from "../../src/chats/findInChat.ts";

test("a match can span several coloured pieces", () => {
  assert.deepEqual(findAcross(["const ", "saveLevel", "(chat", ")"], "savelevel(chat)"), [
    { start: [1, 0], end: [3, 1] },
  ]);
});

test("matches inside one piece, at its edges, and several in a row", () => {
  assert.deepEqual(findAcross(["ab", "", "ab"], "ab"), [
    { start: [0, 0], end: [0, 2] },
    { start: [2, 0], end: [2, 2] },
  ]);
  assert.equal(findAcross(["aaaa"], "aa").length, 2);
  assert.equal(findAcross(["aaaa"], "a", 3).length, 3);
});

test("nothing to find", () => {
  assert.deepEqual(findAcross([], "a"), []);
  assert.deepEqual(findAcross(["abc"], ""), []);
  assert.deepEqual(findAcross(["abc"], "abcd"), []);
});
