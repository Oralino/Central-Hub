import assert from "node:assert/strict";
import { test } from "node:test";
import type { BackgroundTask, Subagent } from "../../src/chats/api.ts";
import { isLiveLine, joinSubagentLines } from "../../src/chats/subagentLines.ts";

const sub = (id: string, description: string, extra: Partial<Subagent> = {}): Subagent => ({
  id,
  agentType: "Explore",
  description,
  status: "running",
  startedMs: 1000,
  activity: "",
  background: false,
  ...extra,
});
const task = (id: string, description: string, kind = "local_agent"): BackgroundTask => ({
  id,
  kind,
  description,
  status: "running",
  startedMs: 500,
  outputFile: null,
});

test("a background subagent listed as a task shows once, with the task attached", () => {
  const lines = joinSubagentLines([sub("s1", "Write tests", { background: true })], [task("t1", "Write tests")]);
  assert.equal(lines.length, 1);
  assert.equal(lines[0].id, "s1");
  assert.equal(lines[0].task?.id, "t1");
  assert.equal(lines[0].kind, "agent");
});

test("a finished spawn call whose task is still listed counts as running", () => {
  const lines = joinSubagentLines(
    [sub("s1", "Write tests", { background: true, status: "done" })],
    [task("t1", "Write tests")],
  );
  assert.equal(lines[0].state, "running");
  assert.ok(isLiveLine(lines[0]));
});

test("a foreground subagent is never matched to a task with the same text", () => {
  const lines = joinSubagentLines([sub("s1", "Same")], [task("t1", "Same")]);
  assert.equal(lines.length, 2);
  assert.equal(lines[0].task, null);
  assert.equal(lines[1].id, "task:t1");
});

test("commands get their own line as a command", () => {
  const lines = joinSubagentLines([], [task("t1", "npm run dev", "local_bash")]);
  assert.deepEqual(
    lines.map((l) => [l.kind, l.description, l.state]),
    [["command", "npm run dev", "running"]],
  );
});

test("two background subagents with the same text each claim their own task", () => {
  const lines = joinSubagentLines(
    [sub("s1", "Check", { background: true }), sub("s2", "Check", { background: true })],
    [task("t1", "Check"), task("t2", "Check")],
  );
  assert.deepEqual(
    lines.map((l) => [l.id, l.task?.id]),
    [
      ["s1", "t1"],
      ["s2", "t2"],
    ],
  );
});

test("the start time falls back to the task's when the subagent has none", () => {
  const lines = joinSubagentLines([sub("s1", "Go", { background: true, startedMs: 0 })], [task("t1", "Go")]);
  assert.equal(lines[0].startedMs, 500);
});

test("finished and failed lines are not live", () => {
  const lines = joinSubagentLines([sub("a", "x", { status: "done" }), sub("b", "y", { status: "failed" })], []);
  assert.deepEqual(lines.map(isLiveLine), [false, false]);
});

test("a failed subagent stays failed even while its task is still listed", () => {
  const lines = joinSubagentLines(
    [sub("s1", "Write tests", { background: true, status: "failed" })],
    [task("t1", "Write tests")],
  );
  assert.equal(lines.length, 1);
  assert.equal(lines[0].state, "failed");
});
