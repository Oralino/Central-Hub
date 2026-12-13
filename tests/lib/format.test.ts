import assert from "node:assert/strict";
import { test } from "node:test";
import { formatResetTime } from "../../src/lib/format.ts";

const now = Date.parse("2026-12-13T12:00:00Z");

test("an ISO time becomes a countdown with the day and time", () => {
  const text = formatResetTime("2026-12-13T14:14:00Z", now) ?? "";
  assert.match(text, /^Resets in 2h 14m · /);
  assert.match(text, / at \d{1,2}:\d{2}/);
});

test("longer waits count days", () => {
  assert.match(formatResetTime("2026-12-16T15:00:00Z", now) ?? "", /^Resets in 3d 3h · /);
});

test("a short wait shows minutes only", () => {
  assert.match(formatResetTime("2026-12-13T12:09:00Z", now) ?? "", /^Resets in 9m · /);
});

test("a time in the past and words are handled", () => {
  assert.equal(formatResetTime("2026-12-13T11:00:00Z", now), "Resets any moment now");
  assert.equal(formatResetTime("Resets Thu 00:00", now), "Resets Thu 00:00");
  assert.equal(formatResetTime(null, now), null);
});
