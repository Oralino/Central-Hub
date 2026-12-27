import assert from "node:assert/strict";
import { test } from "node:test";
import { joinLog } from "../../src/jobs/logJoin.ts";

/** Joins pieces as useJobFeed does for one open line. */
const join = (...pieces: string[]) => pieces.reduce((line, piece) => joinLog(line.raw, piece), joinLog("", ""));

test("a piece ending in a space keeps its space for the next", () => {
  assert.equal(join("The retry queue ").text, "The retry queue");
  assert.equal(join("The retry queue ", "needs").text, "The retry queue needs");
});

test("a piece that is only a space counts", () => {
  assert.equal(join("retry", " ", "queue").text, "retry queue");
});

test("a newline closes the line without trailing whitespace", () => {
  const line = join("done ", "now. \n");
  assert.equal(line.open, false);
  assert.equal(line.text, "done now.");
});

test("a line without a newline stays open and shows no trailing whitespace", () => {
  const line = join("still ", "going  ");
  assert.equal(line.open, true);
  assert.equal(line.text, "still going");
});
