import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { charsPerLine, chatWidthCss } from "../../src/settings/chatWidth.ts";

test("every chat width is a length, so the styles can calculate with it", () => {
  assert.deepEqual((["narrow", "comfortable", "wide", "full"] as const).map(chatWidthCss), [
    "640px",
    "760px",
    "960px",
    "99999px",
  ]);
});

test("smaller text puts more characters on a line of the same width (T-218)", () => {
  assert.deepEqual(
    [12, 15, 20].map((size) => charsPerLine("comfortable", size, 7.6)),
    [125, 100, 75],
  );
});

test("Full and an unmeasured font give no character count", () => {
  assert.equal(charsPerLine("full", 15, 7.6), null);
  assert.equal(charsPerLine("wide", 15, 0), null);
});

test("widths inside the zoomed areas are divided by the text scale", () => {
  const css = readFileSync(new URL("../../src/styles.css", import.meta.url), "utf8");
  for (const name of ["hub-chat-column", "hub-doc-page"])
    assert.match(css, new RegExp(`\\.${name} \\{\\s*max-width: calc\\([^;]+ / var\\(--hub-text-scale, 1\\)\\);`));
});
