import assert from "node:assert/strict";
import { test } from "node:test";
import { BOTTOM_ROW, TOP_ROW, firstFittingStep } from "../../src/components/composer/fitRow.ts";

test("every step the markup uses is a real step of its row, in order", () => {
  const { max, ...top } = TOP_ROW;
  const topSteps = Object.values(top);
  assert.deepEqual(
    [...topSteps].sort((a, b) => a - b),
    [1, 2, 3, 4, 5, 6],
  );
  assert.ok(topSteps.every((s) => s >= 1 && s <= max));
  // Names turn into icons last, and the folder after the branch.
  assert.ok(TOP_ROW.folderIcon > TOP_ROW.branchIcon);
  assert.ok(TOP_ROW.branchIcon > TOP_ROW.permIcon);
  // A label is shortened before it becomes an icon.
  assert.ok(TOP_ROW.permShort < TOP_ROW.permIcon);
  assert.ok(TOP_ROW.usageWeek < TOP_ROW.usageText);
  assert.ok(BOTTOM_ROW.effort < BOTTOM_ROW.modelIcon && BOTTOM_ROW.modelIcon <= BOTTOM_ROW.max);
});

// The widest each step leaves the row, as the markup would: step 0 is everything shown.
const widths = [700, 640, 590, 520, 470, 400, 330];
const fitsIn = (box: number) => (step: number) => widths[step] > box;

test("a row that fits stays at step 0", () => {
  assert.equal(firstFittingStep(6, fitsIn(800)), 0);
  assert.equal(firstFittingStep(6, fitsIn(700)), 0);
});

test("a row takes the fewest steps that make it fit", () => {
  assert.equal(firstFittingStep(6, fitsIn(699)), 1);
  assert.equal(firstFittingStep(6, fitsIn(600)), 2);
  assert.equal(firstFittingStep(6, fitsIn(520)), 3);
  assert.equal(firstFittingStep(6, fitsIn(331)), 6);
});

test("a row that never fits stops at the last step", () => {
  assert.equal(firstFittingStep(6, fitsIn(100)), 6);
  assert.equal(firstFittingStep(2, fitsIn(100)), 2);
});

test("a row with no steps stays at 0", () => {
  assert.equal(
    firstFittingStep(0, () => true),
    0,
  );
});

test("each step is measured once, in order, and never past the last", () => {
  const seen: number[] = [];
  firstFittingStep(3, (s) => {
    seen.push(s);
    return true;
  });
  assert.deepEqual(seen, [0, 1, 2]);
});
