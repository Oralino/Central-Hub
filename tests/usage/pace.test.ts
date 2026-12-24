import assert from "node:assert/strict";
import { test } from "node:test";
import type { ProviderQuota, QuotaPool } from "../../src/usage/api.ts";
import { closest, fillsAt, planLimits, resetShort, span, timeGone, usedLevel } from "../../src/usage/pace.ts";

const now = Date.UTC(2026, 11, 24, 12);
const inMin = (m: number) => new Date(now + m * 60_000).toISOString();
const pool = (name: string, five: number | null, week: number | null, more: Partial<QuotaPool> = {}): QuotaPool => ({
  name,
  fiveHourRemainingPct: five,
  weeklyRemainingPct: week,
  fiveHourResets: null,
  weeklyResets: null,
  ...more,
});
const quota = (provider: string, pools: QuotaPool[], status: ProviderQuota["status"] = "available") =>
  ({ provider, status, pools, message: null, asOfMs: null }) as ProviderQuota;

test("limits show the share used, Claude Code first, and skip plans without a reading", () => {
  const limits = planLimits([
    quota("codex", [pool("Codex", null, 90, { longWindow: "monthly" })]),
    quota("antigravity", [pool("Gemini pool", 84, 92), pool("Claude/GPT pool", 18, null)]),
    quota("claude_code", [pool("Claude Code", 68, 81)]),
    quota("other", [pool("x", 5, 5)], "notSignedIn"),
    quota("empty", [pool("x", null, null)]),
  ]);
  assert.deepEqual(
    limits.map((l) => [l.provider, l.pool, l.five?.used ?? null, l.long?.kind ?? null, l.long?.used ?? null]),
    [
      ["claude_code", null, 32, "week", 19],
      ["codex", null, null, "month", 10],
      ["antigravity", "Gemini", 16, "week", 8],
      ["antigravity", "Claude/GPT", 82, null, null],
    ],
  );
  assert.equal(closest(limits)?.limit.pool, "Claude/GPT");
  assert.equal(closest([]), null);
});

test("pace: fills before the reset, lasts, or can't be told", () => {
  const five = (left: number, resets: string | null) =>
    planLimits([quota("codex", [pool("Codex", left, null, { fiveHourResets: resets })])])[0].five!;
  const hot = five(18, inMin(65)); // 82% used with 235 of 300 minutes gone
  assert.equal(timeGone(hot, now), 78);
  assert.equal(Math.round(((fillsAt(hot, now) as number) - now) / 60_000), 52);
  assert.equal(fillsAt(five(68, inMin(134)), now), "lasts");
  assert.equal(fillsAt(five(100, inMin(134)), now), "lasts");
  assert.equal(fillsAt(five(90, inMin(290)), now), null); // too early to tell
  assert.equal(fillsAt(five(18, "Resets in 1h"), now), null);
  assert.equal(timeGone(five(18, inMin(-1)), now), null); // already reset
});

test("reset and span wording", () => {
  assert.equal(resetShort(inMin(134), now), "in 2h 14m");
  assert.equal(resetShort(inMin(180), now), "in 3h");
  assert.equal(resetShort(inMin(0), now), "any moment now");
  assert.equal(resetShort("Resets in 2h", now), "in 2h");
  assert.equal(resetShort("Neon, Carbon", now), null);
  assert.match(resetShort(inMin(20 * 1440), now)!, /13/);
  assert.equal(span(30_000), "1m");
  assert.equal(span(3 * 86_400_000), "3 days");
});

test("levels turn amber at 75 and red at 90", () => {
  assert.deepEqual([74, 75, 89, 90].map(usedLevel), ["ok", "warning", "warning", "danger"]);
});
