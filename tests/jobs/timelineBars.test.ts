// Bars of one agent never cover each other in the Activity timeline (T-175).
import assert from "node:assert/strict";
import { test } from "node:test";
import type { Task, TaskStatus } from "../../src/jobs/api.ts";
import { placeBars, taskEndMs } from "../../src/jobs/timelineBars.ts";

const S = 1_797_000_000; // Unix seconds, as the core sends them
const NOW = (S + 1000) * 1000;
const task = (assigneeId: string, status: TaskStatus, created: number, updated: number, ended?: number) =>
  ({ assigneeId, status, createdAt: S + created, updatedAt: S + updated, endedAt: ended && S + ended }) as Task;
const ends = (tasks: Task[]) => tasks.map((t) => taskEndMs(t, tasks, NOW) / 1000 - S);

test("a run ends when the agent stopped, not when its work was merged", () => {
  assert.deepEqual(ends([task("a", "done", 10, 900, 100)]), [100]);
  assert.deepEqual(ends([task("a", "blocked", 10, 100, 100)]), [100]);
});

test("a task saved without its end stops where the same agent's next one starts", () => {
  assert.deepEqual(
    ends([task("a", "done", 10, 900), task("b", "done", 20, 800), task("a", "done", 300, 950)]),
    [300, 800, 950],
  );
});

test("a running or waiting task goes on until now", () => {
  assert.deepEqual(ends([task("a", "running", 10, 20), task("b", "blocked", 10, 20)]), [1000, 1000]);
});

test("bars that fit stay where they are", () => {
  assert.deepEqual(
    placeBars(
      [
        { fromPct: 10, toPct: 30 },
        { fromPct: 30, toPct: 50 },
      ],
      1.5,
    ),
    [
      { leftPct: 10, widthPct: 20 },
      { leftPct: 30, widthPct: 20 },
    ],
  );
});

test("short, crowded and late bars keep a width, stay on the axis and never overlap", () => {
  const rows = [
    [0, 0, 0, 40].map((from) => ({ fromPct: from, toPct: 60 })),
    [98, 99, 99.5, 100].map((from) => ({ fromPct: from, toPct: 100 })),
    Array.from({ length: 200 }, () => ({ fromPct: 50, toPct: 50 })),
  ];
  for (const spans of rows) {
    const bars = placeBars(spans, 1.5);
    const min = Math.min(1.5, 100 / spans.length);
    bars.forEach((b, i) => {
      assert.ok(b.widthPct >= min - 1e-6, `bar ${i} is ${b.widthPct} wide`);
      assert.ok(b.leftPct >= 0 && b.leftPct + b.widthPct <= 100 + 1e-6);
      if (i > 0) assert.ok(b.leftPct >= bars[i - 1].leftPct + bars[i - 1].widthPct - 1e-6, `bar ${i} overlaps`);
    });
  }
});
