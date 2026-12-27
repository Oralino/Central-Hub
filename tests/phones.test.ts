// Unit tests for pure Settings > Phones display helpers (T-188): code grouping, countdown
// formatting, machine name shortening, and relative added/last-used times.
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  formatAdded,
  formatCountdown,
  formatLastUsed,
  formatPairingCode,
  formatPhoneActivity,
  shortMachineName,
} from "../src/phones/format.ts";

test("formatPairingCode groups 8 characters into two groups of four", () => {
  assert.equal(formatPairingCode("K7QM4RXD"), "K7QM 4RXD");
  assert.equal(formatPairingCode("k7qm 4rxd"), "K7QM 4RXD");
  assert.equal(formatPairingCode("ABCD"), "ABCD");
  assert.equal(formatPairingCode(""), "");
});

test("formatCountdown formats minutes and zero-padded seconds", () => {
  assert.equal(formatCountdown(581), "9:41");
  assert.equal(formatCountdown(600), "10:00");
  assert.equal(formatCountdown(65), "1:05");
  assert.equal(formatCountdown(5), "0:05");
  assert.equal(formatCountdown(0), "0:00");
  assert.equal(formatCountdown(-12), "0:00");
  assert.equal(formatCountdown(59.9), "0:59");
});

test("shortMachineName returns the host label before the tailnet suffix", () => {
  assert.equal(shortMachineName("desktop-example.tail1234.ts.net"), "desktop-example");
  assert.equal(shortMachineName("desktop-example.tail1234.ts.net."), "desktop-example");
  assert.equal(shortMachineName("desktop-example"), "desktop-example");
});

test("formatAdded handles today, yesterday, same year, and prior year", () => {
  const now = new Date(2026, 11, 27, 15, 0, 0).getTime();
  const earlierToday = new Date(2026, 11, 27, 9, 30, 0).getTime();
  const yesterday = new Date(2026, 11, 26, 20, 0, 0).getTime();
  const earlierThisYear = new Date(2026, 11, 20, 12, 0, 0).getTime();
  const lastYear = new Date(2025, 11, 20, 12, 0, 0).getTime();

  assert.equal(formatAdded(earlierToday, now), "Added today");
  assert.equal(formatAdded(yesterday, now), "Added yesterday");
  assert.equal(formatAdded(earlierThisYear, now), "Added December 20");
  assert.equal(formatAdded(lastYear, now), "Added December 20, 2025");
  assert.equal(formatAdded(0, now), "Added recently");
});

test("formatLastUsed handles just now, minutes, hours, days, weeks, and never", () => {
  const now = new Date(2026, 11, 27, 15, 0, 0).getTime();
  assert.equal(formatLastUsed(0, now), "never used");
  assert.equal(formatLastUsed(now - 10_000, now), "used just now");
  assert.equal(formatLastUsed(now - 60_000, now), "used 1 minute ago");
  assert.equal(formatLastUsed(now - 2 * 60_000, now), "used 2 minutes ago");
  assert.equal(formatLastUsed(now - 3_600_000, now), "used 1 hour ago");
  assert.equal(formatLastUsed(now - 5 * 3_600_000, now), "used 5 hours ago");
  assert.equal(formatLastUsed(now - 86_400_000, now), "used 1 day ago");
  assert.equal(formatLastUsed(now - 3 * 86_400_000, now), "used 3 days ago");
  assert.equal(formatLastUsed(now - 14 * 86_400_000, now), "used 2 weeks ago");
});

test("formatPhoneActivity joins added and last-used with a comma and no middle dot", () => {
  const now = new Date(2026, 11, 27, 15, 0, 0).getTime();
  const text = formatPhoneActivity(now - 2 * 3_600_000, now - 2 * 60_000, now);
  assert.equal(text, "Added today, used 2 minutes ago");
  assert.ok(!text.includes("\u00b7"));
});
