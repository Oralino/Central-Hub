// Tries that were replaced don't count as failures (T-161), by the core's own rule (`not_finished_error`).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { Task, TaskStatus } from "../../src/jobs/api.ts";
import { currentTasks } from "../../src/jobs/currentTasks.ts";

const task = (id: string, title: string, status: TaskStatus, summary: string | null = null) =>
  ({ id, title, status, summary }) as Task;
const ids = (tasks: Task[]) => currentTasks(tasks).map((t) => t.id);

test("a retried task gives way to its retry, even while that still runs", () => {
  assert.deepEqual(ids([task("1", "a", "failed", "Retried as 2"), task("2", "a", "running")]), ["2"]);
});

test("a failed or cancelled task is made good by a later one with the same title", () => {
  assert.deepEqual(ids([task("1", "a", "failed"), task("2", "a", "done")]), ["2"]);
  assert.deepEqual(ids([task("1", "a", "cancelled"), task("2", "a", "review")]), ["2"]);
});

test("a failure stays when nothing made it good", () => {
  assert.deepEqual(ids([task("1", "a", "failed"), task("2", "b", "done")]), ["1", "2"]);
  assert.deepEqual(ids([task("1", "a", "done"), task("2", "a", "failed")]), ["1", "2"]);
  assert.deepEqual(ids([task("1", "a", "failed"), task("2", "a", "failed")]), ["1", "2"]);
});
