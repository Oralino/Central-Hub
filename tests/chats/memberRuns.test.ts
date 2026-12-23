import { test } from "node:test";
import assert from "node:assert/strict";
import type { HubSubagentInfo, Subagent } from "../../src/chats/api.ts";
import { groupByMember } from "../../src/chats/memberRuns.ts";

const sub = (id: string, member: string | null, startedMs: number, more: Partial<Subagent> = {}, tokens = 10) =>
  ({
    id,
    agentType: "explore",
    description: id,
    status: "done",
    startedMs,
    activity: "",
    background: false,
    hub: member === null ? null : ({ member, model: "GPT", tokens } as HubSubagentInfo),
    ...more,
  }) satisfies Subagent;
const shape = (subs: Subagent[]) => groupByMember(subs).map((g) => [g.name, g.runs.map((r) => r.id)]);

test("one entry per member, newest work and newest run first", () => {
  assert.deepEqual(shape([sub("a1", "QA", 1), sub("b1", "Coder", 2), sub("a2", "QA", 3)]), [
    ["QA", ["a2", "a1"]],
    ["Coder", ["b1"]],
  ]);
});

test("a working member comes first even when another started later", () => {
  const groups = groupByMember([sub("a1", "QA", 1, { status: "running" }), sub("b1", "Coder", 2)]);
  assert.deepEqual(
    groups.map((g) => [g.name, g.live.length]),
    [
      ["QA", 1],
      ["Coder", 0],
    ],
  );
});

test("adds up tokens and failures", () => {
  const [g] = groupByMember([sub("a1", "QA", 1, { status: "failed" }, 5), sub("a2", "QA", 2, {}, 7)]);
  assert.equal(g.tokens, 12);
  assert.equal(g.failed, 1);
});

test("no member: the model's name; a CLI's own group by type, apart from a member of that name", () => {
  assert.deepEqual(shape([sub("m", "", 4), sub("o1", null, 3), sub("o2", null, 2), sub("t", "explore", 1)]), [
    ["GPT", ["m"]],
    ["explore", ["o1", "o2"]],
    ["explore", ["t"]],
  ]);
});

test("equal start times keep the later one first; nothing gives nothing", () => {
  assert.deepEqual(shape([sub("a1", "QA", 0), sub("a2", "QA", 0)]), [["QA", ["a2", "a1"]]]);
  assert.deepEqual(groupByMember([]), []);
});
