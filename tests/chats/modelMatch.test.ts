import assert from "node:assert/strict";
import { test } from "node:test";
import { matchModel } from "../../src/chats/modelMatch.ts";

const list = [{ id: "claude-opus-5-5" }, { id: "opus" }, { id: "sonnet" }];

test("an exact id wins over an alias of the same family", () => {
  assert.equal(matchModel(list, "opus")?.id, "opus");
  assert.equal(matchModel(list, "claude-opus-5-5")?.id, "claude-opus-5-5");
});

test("a full id that isn't listed falls back to its family alias", () => {
  assert.equal(matchModel(list, "claude-sonnet-4-6")?.id, "sonnet");
});

test("no model or no match gives null", () => {
  assert.equal(matchModel(list, ""), null);
  assert.equal(matchModel(list, "gpt-6.3"), null);
  assert.equal(matchModel([], "opus"), null);
});
