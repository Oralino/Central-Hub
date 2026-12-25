import assert from "node:assert/strict";
import { test } from "node:test";
import type { LogEntry } from "../../src/jobs/LiveLog.tsx";
import { taskLog } from "../../src/jobs/logStore.ts";

const line = (id: string, agentId: string, taskId?: string | null): LogEntry => ({
  id,
  agentId,
  taskId,
  ts: "",
  who: agentId,
  textClass: "",
  text: id,
});
const ids = (entries: LogEntry[]) => entries.map((e) => e.id);

test("a task shows its own lines, not those of its agent's other tasks", () => {
  const logs = [line("1", "a1", "t-01"), line("2", "a1", "t-02"), line("3", "a2", "t-03"), line("4", "a1", "t-01")];
  assert.deepEqual(ids(taskLog(logs, { id: "t-01", assigneeId: "a1" })), ["1", "4"]);
});

test("a line without a task counts for its agent", () => {
  const logs = [line("1", "a1"), line("2", "a2", null), line("3", "a1", "t-02")];
  assert.deepEqual(ids(taskLog(logs, { id: "t-01", assigneeId: "a1" })), ["1"]);
});

test("a task without an agent has no lines of others", () => {
  assert.deepEqual(ids(taskLog([line("1", "a1")], { id: "t-01", assigneeId: null })), []);
});
