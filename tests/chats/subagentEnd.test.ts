import assert from "node:assert/strict";
import { test } from "node:test";
import { endLiveSubagents } from "../../src/chats/subagentEnd.ts";
import type { Subagent } from "../../src/chats/api.ts";

const sub = (id: string, status: Subagent["status"], background: boolean): Subagent => ({
  id,
  agentType: "general-purpose",
  description: id,
  status,
  startedMs: 1,
  activity: "",
  background,
});

test("only live subagents the pick selects are ended; finished ones keep their status", () => {
  const list = [
    sub("fg", "running", false),
    sub("bg", "spawning", true),
    sub("old", "done", true),
    sub("bad", "failed", false),
  ];
  const out = endLiveSubagents(list, (s) => s.background, "done");
  assert.deepEqual(
    out?.map((s) => [s.id, s.status]),
    [
      ["fg", "running"],
      ["bg", "done"],
      ["old", "done"],
      ["bad", "failed"],
    ],
  );
  const stopped = endLiveSubagents(list, () => true, "failed");
  assert.deepEqual(
    stopped?.map((s) => s.status),
    ["failed", "failed", "done", "failed"],
  );
});

test("nothing to end returns the same list, and no list stays no list", () => {
  const list = [sub("a", "done", false)];
  assert.equal(
    endLiveSubagents(list, () => true, "failed"),
    list,
  );
  assert.equal(
    endLiveSubagents(undefined, () => true, "failed"),
    undefined,
  );
});

test("a hub subagent whose chat ended reads stopped, not failed", () => {
  const hub = { ...sub("hub-1", "running", false), hub: {} as Subagent["hub"] };
  const out = endLiveSubagents([hub, sub("own", "running", false)], () => true, "failed");
  assert.deepEqual(
    out?.map((s) => s.status),
    ["stopped", "failed"],
  );
});
