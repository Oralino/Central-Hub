import assert from "node:assert/strict";
import { test } from "node:test";
import {
  foldOpen,
  setStepsCollapsed,
  stepsCollapsed,
  subscribeStepsCollapsed,
} from "../../src/chats/foldPreference.ts";

test("a running or newest fold opens by itself until the owner keeps steps closed", () => {
  assert.equal(foldOpen(null, false, true), true);
  assert.equal(foldOpen(null, true, true), false);
  assert.equal(foldOpen(null, false, false), false);
});

test("what the owner did to this fold wins", () => {
  assert.equal(foldOpen(true, true, true), true);
  assert.equal(foldOpen(true, false, false), true);
  assert.equal(foldOpen(false, false, true), false);
});

test("the choice is kept and told to listeners, also without storage", () => {
  let told = 0;
  const stop = subscribeStepsCollapsed(() => told++);
  setStepsCollapsed(true);
  assert.equal(stepsCollapsed(), true);
  setStepsCollapsed(false);
  assert.equal(stepsCollapsed(), false);
  stop();
  setStepsCollapsed(true);
  assert.equal(told, 2);
});
