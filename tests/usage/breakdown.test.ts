import assert from "node:assert/strict";
import { test } from "node:test";
import type { UsageGroup, UsagePoint } from "../../src/usage/api.ts";
import { breakdown, modelLabel, NO_CHAT_ID, paidLabel } from "../../src/usage/breakdown.ts";
import { buildHeat, buildSlots } from "../../src/usage/series.ts";

const group = (key: string, more: Partial<UsageGroup> = {}): UsageGroup => ({
  provider: "claudeCode",
  billing: "plan",
  key,
  title: null,
  costUsd: null,
  ...more,
});
const at = (d: Date, g: number, tokens: number): UsagePoint => ({
  startMs: d.getTime(),
  group: g,
  inputTokens: tokens - 1,
  outputTokens: 1,
});
const usd = (n: number) => `$${n.toFixed(2)}`;

test("model ids read as people say them", () => {
  assert.deepEqual(
    ["claude-opus-5-6", "claude-sonnet-5-5-20260101", "opus", "Haiku 5.5", "gpt-6-luna", ""].map(modelLabel),
    ["Opus 5.6", "Sonnet 5.5", "Opus", "Haiku 5.5", "gpt-6-luna", "Unknown model"],
  );
});

test("spellings of one model share a row, API-billed stays apart from the plan", () => {
  const now = new Date();
  const { items, itemOf } = breakdown(
    {
      groups: [
        group("claude-haiku-5-5"),
        group("Haiku 5.5"),
        group("claude-haiku-5-5", { billing: "apiBilled", costUsd: 1.5 }),
      ],
      points: [at(now, 0, 10), at(now, 1, 5), at(now, 2, 7)],
    },
    "model",
  );
  assert.deepEqual(
    items.map((i) => [i.name, i.tokens, paidLabel(i, usd)]),
    [
      ["Haiku 5.5", 15, "plan"],
      ["Haiku 5.5", 7, "$1.50"],
    ],
  );
  assert.equal(itemOf[0], itemOf[1]);
});

test("a chat that switched models is one row; chats without a title share one", () => {
  const now = new Date();
  const { items } = breakdown(
    {
      groups: [
        group("a", { title: "Chat A" }),
        group("a", { title: "Chat A", provider: "anthropic", billing: "apiBilled", costUsd: 2 }),
        group("gone"),
        group(""),
        group("job:7"),
      ],
      points: [at(now, 0, 10), at(now, 1, 30), at(now, 2, 3), at(now, 3, 4), at(now, 4, 1)],
    },
    "chat",
  );
  assert.deepEqual(
    items.map((i) => [i.id, i.name, i.provider, i.tokens, paidLabel(i, usd)]),
    [
      ["chat:a", "Chat A", "anthropic", 40, "$2.00 +"],
      [NO_CHAT_ID, "Deleted and other chats", "claudeCode", 7, "plan"],
      ["job:7", "Job 7", "claudeCode", 1, "plan"],
    ],
  );
});

test("slots: hours today, days, and weeks for a long history", () => {
  const now = new Date(2026, 11, 24, 15, 30);
  const points = [at(new Date(2026, 11, 23, 9), 0, 5), at(new Date(2026, 11, 24, 9, 15), 1, 7)];
  const today = buildSlots(points, ["x", "y"], "today", now);
  assert.equal(today.slots.length, 24);
  assert.equal(today.slots[9].input + today.slots[9].output, 7); // yesterday 09:00 is left out
  const week = buildSlots(points, ["x", "y"], "week", now);
  assert.equal(week.slots.length, 7);
  assert.equal(week.slots[6].label, "Today");
  assert.equal(week.slots[5].byItem.get("x"), 5);
  assert.equal(buildSlots(points, ["x", "y"], "all", now).slots.length, 2);
  const long = buildSlots([at(new Date(2026, 8, 1, 9), 0, 5), ...points], ["x", "y"], "all", now);
  assert.equal(long.unit, "week");
  assert.equal(
    long.slots.reduce((s, b) => s + b.input + b.output, 0),
    17,
  );
  assert.equal(buildSlots([], [], "all", now).slots.length, 1);
});

test("heatmap counts one row when asked", () => {
  const thu9 = new Date(2026, 11, 24, 9);
  const points = [at(thu9, 0, 5), at(new Date(2026, 11, 24, 20), 1, 9)];
  assert.deepEqual(buildHeat(points, ["x", "y"], null).busiest, { day: 3, hour: 20, tokens: 9 });
  assert.deepEqual(buildHeat(points, ["x", "y"], "x").busiest, { day: 3, hour: 9, tokens: 5 });
  assert.equal(buildHeat([], [], null).busiest, null);
});
