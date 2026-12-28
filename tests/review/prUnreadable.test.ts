// Tests for unreadable pull request row matching and wording (T-166).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  isUnreadablePrItem,
  prButtonLabel,
  prUnreadableNote,
  unreadablePrText,
} from "../../src/review/prUnreadable.ts";

test("identifies unreadable pull request Needs you rows separately from CI failure rows", () => {
  assert.equal(isUnreadablePrItem({ id: "pr-unreadable:job-1" }), true);
  assert.equal(isUnreadablePrItem({ id: "ci:job-1" }), false);
  assert.equal(isUnreadablePrItem({ id: "job:job-1" }), false);
});

test("formats unreadable pull request message and job summary button label", () => {
  assert.equal(
    unreadablePrText("No GitHub account is set for this repository."),
    "Can't read this pull request: No GitHub account is set for this repository.",
  );
  assert.equal(prButtonLabel({ number: 7, state: "open", unreadable: "Not found." }), "Pull request #7 (unreadable)");
  assert.equal(prButtonLabel({ number: 7, state: "open", unreadable: null }), "Pull request #7");
  assert.equal(prButtonLabel({ number: 7, state: "merged" }), "Pull request #7 (merged)");
});

test("notes dismissed state in the unreadable detail text and returns null when readable", () => {
  assert.equal(prUnreadableNote({ unreadable: null, dismissed: false }), null);
  assert.equal(
    prUnreadableNote({ unreadable: "Not found.", dismissed: false }),
    "Can't read this pull request: Not found.",
  );
  assert.equal(
    prUnreadableNote({ unreadable: "Not found.", dismissed: true }),
    "Can't read this pull request: Not found. Dismissed from Home and Needs you. Check again to watch it again.",
  );
});
