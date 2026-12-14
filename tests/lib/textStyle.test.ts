import assert from "node:assert/strict";
import { test } from "node:test";
import { chatTextColors } from "../../src/settings/chatColor.ts";

test("the default colour at 100 leaves the theme alone", () => {
  assert.equal(chatTextColors("default", 100), null);
});

test("a tint mixes into each of the theme's own text colours", () => {
  const c = chatTextColors("warm", 100) ?? [];
  assert.equal(c.length, 4);
  assert.match(c[0], /color-mix\(in srgb, #e0a36a 30%, var\(--text\)\)/);
  assert.match(c[3], /var\(--text-muted\)/);
});

test("dimming fades the quiet levels only half as much", () => {
  const c = chatTextColors("default", 60) ?? [];
  assert.match(c[0], / 60%, var\(--bg\)/);
  assert.match(c[3], / 80%, var\(--bg\)/);
});

test("brighter moves toward the theme's contrast pole, also for the default colour", () => {
  const c = chatTextColors("default", 120) ?? [];
  assert.match(c[0], /var\(--contrast-pole\) 60%/);
});

test("a custom colour is used as is for text and faded for the quiet levels", () => {
  const c = chatTextColors("#112233", 100) ?? [];
  assert.equal(c[0], "#112233");
  assert.match(c[1], /#112233 78%, var\(--bg\)/);
});
