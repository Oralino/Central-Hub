// The judging half of the alignment checker (T-222), on made-up layouts. Reading a real page is tested in
// the dev app by planting faults.
import assert from "node:assert/strict";
import { test } from "node:test";
import { findMisaligned, report } from "../../scripts/cdp/align.mjs";

type Box = [l: number, t: number, r: number, b: number];
const box = ([l, t, r, b]: Box) => ({ l, t, r, b });

/** One line of text; its baseline is 4 px above the bottom. */
const text = (name: string, at: Box, more = {}) => ({
  name: `"${name}"`,
  kind: "text",
  box: box(at),
  line: { t: at[1], b: at[3], base: at[3] - 4 },
  children: [],
  ...more,
});
const el = (kind: string, name: string, at: Box, children: object[] = [], more = {}) => ({
  name,
  kind,
  cls: "",
  like: name.split(" ")[0],
  layout: "column",
  pulled: false,
  floating: false,
  end: false,
  rect: box(at),
  box: box(at),
  children,
  ...more,
});
const icon = (at: Box) => el("media", "svg", at);
const row = (at: Box, children: object[], more = {}) =>
  el("group", "div row", at, children, { layout: "row", ...more });
const column = (at: Box, children: object[], more = {}) => el("group", "div column", at, children, more);
const judge = (tree: object, width = 1000) => findMisaligned({ tree, width });
const rules = (tree: object) => judge(tree).map((f) => `${f.level} ${f.rule}`);

test("an icon next to text is off from 1 px, not from half a pixel", () => {
  const withIcon = (down: number) =>
    row([0, 0, 100, 20], [icon([0, 2 + down, 16, 18 + down]), text("Save", [24, 0, 60, 20])]);
  assert.deepEqual(rules(withIcon(0)), []);
  assert.deepEqual(rules(withIcon(0.6)), []);
  assert.deepEqual(rules(withIcon(2)), ["off row"]);
  // Far apart is meant, such as an icon at the top of a tall block.
  assert.deepEqual(rules(withIcon(9)), []);
});

test("an icon at the top of several lines may be meant", () => {
  const lines = column([40, 0, 200, 60], [text("Name", [40, 0, 90, 20]), text("What it does", [40, 24, 200, 60])]);
  assert.deepEqual(rules(row([0, 0, 200, 60], [el("box", "span", [0, 0, 30, 30]), lines])), ["check row"]);
});

test("two sizes of text may share a baseline instead of a centre", () => {
  const big = text("Usage", [0, 0, 60, 28]);
  assert.deepEqual(rules(row([0, 0, 200, 28], [big, text("today", [70, 10, 110, 28])])), []);
  assert.deepEqual(rules(row([0, 0, 200, 28], [big, text("today", [70, 7, 110, 25])])), ["off row"]);
});

test("bars of a chart stand on one line", () => {
  const bars = [10, 7, 9].map((h, i) => el("box", "div", [i * 20, 100 - h, i * 20 + 15, 100]));
  assert.deepEqual(rules(row([0, 0, 60, 100], bars)), []);
});

test("one crooked icon is reported once, in its own row", () => {
  const logos = row([0, 0, 52, 16], [icon([0, 2, 16, 18]), icon([18, 0, 34, 16]), icon([36, 0, 52, 16])]);
  assert.deepEqual(rules(row([0, 0, 200, 16], [logos, text("Add", [60, 0, 90, 16])])), ["off row"]);
});

test("left edges: a near miss is off, more is worth a look, far is meant", () => {
  const second = (l: number) =>
    column(
      [0, 0, 300, 60],
      [
        column([0, 0, 200, 20], [text("One", [0, 0, 200, 20])]),
        column([l, 30, l + 90, 50], [text("Two", [l, 30, l + 90, 50])]),
      ],
    );
  assert.deepEqual(rules(second(0)), []);
  assert.deepEqual(rules(second(3)), ["off edge"]);
  assert.deepEqual(rules(second(11)), ["check edge"]);
  assert.deepEqual(rules(second(40)), []);
});

test("an icon and a word that start 2 px apart are only worth a look", () => {
  const tree = column(
    [0, 0, 300, 60],
    [
      column([0, 0, 200, 20], [text("From Google", [0, 0, 200, 20])]),
      row([2, 30, 90, 50], [icon([2, 32, 18, 48]), text("Gemini", [26, 30, 90, 50])]),
    ],
  );
  assert.deepEqual(rules(tree), ["check edge"]);
});

test("a full-width row pushed in by 3 px is found; right-aligned and centred things are not", () => {
  const pair = (b: Box, more = {}) =>
    column([0, 0, 300, 60], [el("box", "div", [0, 0, 300, 20]), el("box", "div", b)], more);
  assert.deepEqual(rules(pair([3, 20, 300, 40])), ["off edge"]);
  assert.deepEqual(rules(pair([3, 20, 300, 40], { end: true })), []);
  assert.deepEqual(rules(pair([8, 20, 292, 40])), []);
});

test("what is pushed to the right ends at one edge", () => {
  const line = (t: number, r: number) =>
    row([0, t, 300, t + 20], [text("Name", [0, t, 60, t + 20]), el("box", "button", [r - 40, t, r, t + 20])]);
  assert.deepEqual(rules(column([0, 0, 300, 50], [line(0, 300), line(30, 300)])), []);
  assert.deepEqual(rules(column([0, 0, 300, 80], [line(0, 300), line(30, 300), line(60, 289)])), ["check end"]);
});

test("a second line of a wrapped row lines up with the first", () => {
  const tree = row([0, 0, 300, 60], [text("One config file changes", [0, 0, 280, 20]), text("Show", [11, 30, 60, 50])]);
  assert.deepEqual(rules(tree), ["check edge"]);
});

test("repeated rows keep their distance, also with something else after them", () => {
  const list = (shift: number) =>
    column(
      [0, 0, 300, 200],
      [
        ...[0, 20, 40 + shift, 60 + shift].map((t) => el("box", "li", [0, t, 300, t + 20])),
        el("box", "button", [0, 120, 300, 140]),
      ],
    );
  assert.deepEqual(rules(list(0)), []);
  assert.deepEqual(rules(list(3)), ["off gap"]);
});

test("overlap in a row, unless it was pulled there", () => {
  const tree = (more = {}) =>
    row([0, 0, 100, 20], [text("documentation", [0, 0, 80, 20]), el("box", "button", [72, 0, 100, 20], [], more)]);
  assert.deepEqual(rules(tree()), ["off overlap"]);
  assert.deepEqual(rules(tree({ pulled: true })), []);
});

test("text that is cut off or sticks out of its box", () => {
  const clip = { box: box([0, 0, 50, 20]), x: true, y: true };
  assert.deepEqual(
    rules(column([0, 0, 50, 20], [text("A long name", [0, 0, 50, 20], { full: box([0, 0, 90, 20]), cut: [clip] })])),
    ["off cut"],
  );
  // Folded away as a whole: nothing of it shows.
  assert.deepEqual(rules(column([0, 0, 50, 20], [text("Hidden", [0, 40, 50, 60], { cut: [clip] })])), []);
  assert.deepEqual(rules(column([0, 0, 50, 20], [text("Badge", [0, 0, 60, 20], { frame: box([0, 0, 50, 20]) })])), [
    "off spill",
  ]);
  assert.deepEqual(
    judge(column([0, 0, 90, 20], [text("Past the edge", [0, 0, 90, 20])]), 80).map((f) => f.rule),
    ["cut"],
  );
});

test("text shortened inside a box does not stick out of it", () => {
  const more = { full: box([0, 0, 90, 20]), frame: box([0, 0, 50, 20]) };
  assert.deepEqual(rules(column([0, 0, 50, 20], [text("A long na", [0, 0, 50, 20], more)])), []);
});

test("text past the window edge, unless it can be scrolled to", () => {
  const past = (more: object) =>
    judge(column([0, 0, 90, 20], [text("Long", [0, 0, 90, 20], more)]), 80).map((f) => f.rule);
  const clip = { box: box([0, 0, 90, 20]), x: false, y: true };
  assert.deepEqual(past({ cut: [clip] }), ["cut"]);
  assert.deepEqual(past({ slides: true }), []);
});

test("the same fault in many rows is one finding, and the report says what was looked at", () => {
  const line = (t: number) =>
    row([0, t, 100, t + 20], [icon([0, t + 4, 16, t + 20]), text(`Row ${t}`, [24, t, 60, t + 20])]);
  const tree = column([0, 0, 100, 80], [line(0), line(20), line(40)]);
  const found = judge(tree);
  assert.deepEqual(
    found.map((f) => f.times),
    [3],
  );
  assert.match(report({ tree }, found), /^Looked at div column: 10 things[^]*\(3 times\)[^]*1 off, 0 to check/);
  assert.match(report({ tree }, []), /^Looked at [^]*Nothing out of line/);
});

test("text printed over other text is caught in the same layer, not across overlays", () => {
  const sameLayer = column(
    [0, 0, 300, 40],
    [
      text("15m", [100, 0, 122, 16], { lines: [box([100, 0, 122, 16])], chars: 3, layer: 0 }),
      text("now", [102, 0, 128, 16], { lines: [box([102, 0, 128, 16])], chars: 3, layer: 0 }),
    ],
  );
  assert.deepEqual(rules(sameLayer), ["off overlap"]);

  // A dropdown menu or floating button in its own layer does not false-alarm against page text behind it.
  const acrossLayers = column(
    [0, 0, 300, 40],
    [
      text("Page heading", [100, 0, 180, 16], { lines: [box([100, 0, 180, 16])], chars: 12, layer: 0 }),
      text("Menu item", [102, 0, 160, 16], { lines: [box([102, 0, 160, 16])], chars: 9, layer: 1 }),
    ],
  );
  assert.deepEqual(rules(acrossLayers), []);

  // Text overlapping other text inside the same overlay is still caught.
  const insideOverlay = column(
    [0, 0, 300, 40],
    [
      text("Item A", [100, 0, 140, 16], { lines: [box([100, 0, 140, 16])], chars: 6, layer: 1 }),
      text("Item B", [110, 0, 150, 16], { lines: [box([110, 0, 150, 16])], chars: 6, layer: 1 }),
    ],
  );
  assert.deepEqual(rules(insideOverlay), ["off overlap"]);
});

test("squeezed text in a flex row is caught, but narrow standalone cards are not", () => {
  const narrowLines = [box([0, 0, 75, 16]), box([0, 18, 72, 34]), box([0, 36, 70, 52]), box([0, 54, 65, 70])];
  const squeezedInRow = row(
    [0, 0, 330, 70],
    [
      column([0, 0, 80, 70], [text("Chat messages and labels", [0, 0, 75, 70], { lines: narrowLines, chars: 36 })]),
      el("box", "select", [110, 15, 330, 55]),
    ],
  );
  assert.deepEqual(rules(squeezedInRow), ["off squeeze"]);

  // A standalone narrow card/sidebar has no flex-row sibling crushing it.
  const standaloneCard = el(
    "box",
    "aside",
    [0, 0, 90, 80],
    [text("Chat messages and labels", [0, 0, 75, 70], { lines: narrowLines, chars: 36 })],
  );
  assert.deepEqual(rules(standaloneCard), []);

  // Three mild lines (12 chars/line) beside a sibling are flagged as "check".
  const threeLines = [box([0, 0, 90, 16]), box([0, 18, 88, 34]), box([0, 36, 85, 52])];
  const mildSqueeze = row(
    [0, 0, 330, 52],
    [
      column(
        [0, 0, 95, 52],
        [text("Follows the active theme setting now", [0, 0, 90, 52], { lines: threeLines, chars: 36 })],
      ),
      el("box", "select", [120, 8, 330, 44]),
    ],
  );
  assert.deepEqual(rules(mildSqueeze), ["check squeeze"]);
});

test("truncated text with empty room beside it is caught unless capped or centred", () => {
  const mk = (trunc: object, rowMore = {}, secondX = 280, rowW = 360) =>
    row(
      [0, 0, rowW, 24],
      [
        el("group", 'span "Typecheck and build"', [0, 2, 160, 22], [text("Typecheck and build", [0, 2, 160, 22])], {
          trunc,
        }),
        el("box", "span", [secondX, 2, rowW, 22]),
      ],
      rowMore,
    );

  // 104 px empty gap before right-aligned sibling (after 16 px allowance) -> off.
  assert.deepEqual(rules(mk({ cut: 24, capped: false })), ["off trunc"]);
  // Explicitly capped with max-width -> allowed.
  assert.deepEqual(rules(mk({ cut: 24, capped: true })), []);
  // Centred row -> allowed.
  assert.deepEqual(rules(mk({ cut: 24, capped: false }, { centered: true })), []);
  // Tight row with no free space -> allowed.
  assert.deepEqual(rules(mk({ cut: 24, capped: false }, {}, 172)), []);
  // 30 px free room before sibling -> check.
  assert.deepEqual(rules(mk({ cut: 10, capped: false }, {}, 206)), ["check trunc"]);
  // Empty space after all siblings at the end of the row -> check.
  const endFree = row(
    [0, 0, 260, 24],
    [
      el("group", 'span "Typecheck"', [0, 2, 160, 22], [text("Typecheck", [0, 2, 160, 22])], {
        trunc: { cut: 10, capped: false },
      }),
      el("box", "span", [170, 2, 230, 22]),
    ],
  );
  assert.deepEqual(rules(endFree), ["check trunc"]);
});

test("squashed circles are caught without flagging progress bars or switches", () => {
  const dot = (w: number, h: number, shrink = true, parentLayout = "row") =>
    el("group", "div", [0, 0, 200, 40], [el("box", "span", [0, 0, w, h], [], { circle: { w, h, shrink } })], {
      layout: parentLayout,
    });

  // Status dot (5x8) and swatch (20x36) squashed horizontally.
  assert.deepEqual(rules(dot(5, 8)), ["off oval"]);
  assert.deepEqual(rules(dot(20, 36)), ["off oval"]);
  // Circle squashed vertically in a flex column.
  assert.deepEqual(rules(dot(16, 12, true, "column")), ["off oval"]);
  // True circle (within 1 px rounding).
  assert.deepEqual(rules(dot(12, 12)), []);
  assert.deepEqual(rules(dot(12, 12.6)), []);
  // Thin progress bar fill (h < 7), wide pill/switch (w/h >= 1.75) and pill icon buttons are not ovals.
  assert.deepEqual(rules(dot(10, 5, true, "column")), []);
  assert.deepEqual(rules(dot(36, 20, true, "column")), []);
  const pillBtn = el(
    "group",
    "div",
    [0, 0, 200, 40],
    [el("box", "button", [0, 0, 36, 24], [], { circle: { w: 36, h: 24, shrink: true, pill: true } })],
    { layout: "column" },
  );
  assert.deepEqual(rules(pillBtn), []);
});
