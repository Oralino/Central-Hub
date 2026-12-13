import assert from "node:assert/strict";
import { test } from "node:test";
import { fmt, labelPlan, niceScale, parseChart, pieSlices, specTable, truncate } from "../../src/files/charts.ts";

const bar = {
  type: "bar",
  title: "Failed webhooks per day",
  labels: ["Mon", "Tue", "Wed"],
  series: [{ name: "Failed", values: [312, 230, 460] }],
};

test("a valid bar, line and pie parse", () => {
  const b = parseChart(JSON.stringify(bar));
  assert.ok(b.ok);
  assert.equal(b.ok && b.spec.title, "Failed webhooks per day");
  assert.ok(parseChart(JSON.stringify({ ...bar, type: "line" })).ok);
  assert.ok(
    parseChart(
      JSON.stringify({
        type: "pie",
        data: [
          { label: "a", value: 1 },
          { label: "b", value: "2" },
        ],
      }),
    ).ok,
  );
});

test("the data shorthand and numeric strings", () => {
  const r = parseChart(
    JSON.stringify({
      type: "bar",
      data: [
        { label: "Mon", value: "1,204" },
        { label: "Tue", value: 5 },
      ],
    }),
  );
  assert.ok(r.ok);
  assert.deepEqual(r.ok && r.spec.series[0].values, [1204, 5]);
});

test("broken JSON falls back to the text with a note", () => {
  const r = parseChart("{ type: bar");
  assert.ok(!r.ok);
  assert.match(!r.ok ? r.reason : "", /valid JSON/);
  assert.equal(!r.ok && r.table, null);
});

test("invalid data falls back to a table with a note", () => {
  const cases: [object, RegExp][] = [
    [{ ...bar, type: "donut" }, /bar, line or pie/],
    [{ ...bar, series: [{ name: "x", values: [1, "abc", 3] }] }, /aren't numbers/],
    [{ ...bar, series: [{ name: "x", values: [1, 2] }] }, /different number/],
    [{ type: "pie", labels: ["a", "b"], series: [{ name: "x", values: [1, -2] }] }, /negative/],
    [{ type: "pie", labels: ["a", "b"], series: [{ name: "x", values: [0, 0] }] }, /zero/],
    [
      {
        type: "pie",
        labels: ["a"],
        series: [
          { name: "x", values: [1] },
          { name: "y", values: [1] },
        ],
      },
      /one series/,
    ],
    [{ type: "bar", labels: [], series: [] }, /no data/],
    [{ type: "bar" }, /no data/],
    [
      {
        ...bar,
        labels: Array.from({ length: 70 }, (_, i) => String(i)),
        series: [{ name: "x", values: Array(70).fill(1) }],
      },
      /at most 60/,
    ],
  ];
  for (const [spec, why] of cases) {
    const r = parseChart(JSON.stringify(spec));
    assert.ok(!r.ok, JSON.stringify(spec).slice(0, 60));
    assert.match(!r.ok ? r.reason : "", why);
  }
  const t = parseChart(JSON.stringify({ ...bar, series: [{ name: "x", values: [1, "abc", 3] }] }));
  assert.deepEqual(!t.ok && t.table, [
    ["", "x"],
    ["Mon", "1"],
    ["Tue", ""],
    ["Wed", "3"],
  ]);
});

test("not an object", () => {
  assert.ok(!parseChart("[1,2]").ok);
  assert.ok(!parseChart("null").ok);
  assert.ok(!parseChart("12").ok);
});

test("specTable lists labels and series", () => {
  assert.deepEqual(
    specTable({
      labels: ["a", "b"],
      series: [
        { name: "s", values: [1, 2] },
        { name: "t", values: [3, 4] },
      ],
    }),
    [
      ["", "s", "t"],
      ["a", "1", "3"],
      ["b", "2", "4"],
    ],
  );
});

test("axis scales are round and cover the data", () => {
  const s = niceScale(0, 511);
  assert.ok(s.hi >= 511 && s.ticks[0] === 0 && s.ticks.length <= 7);
  const n = niceScale(-30, 80);
  assert.ok(n.lo <= -30 && n.hi >= 80 && n.ticks.includes(0));
  const z = niceScale(0, 0);
  assert.ok(z.hi > z.lo);
  const tiny = niceScale(0, 0.7);
  assert.ok(tiny.hi >= 0.7 && tiny.ticks.every((t) => Number.isFinite(t)));
});

test("number labels are short", () => {
  assert.equal(fmt(1204), "1,204");
  assert.equal(fmt(12400), "12.4k");
  assert.equal(fmt(2_500_000), "2.5M");
  assert.equal(fmt(0.5), "0.5");
  assert.equal(fmt(3.14159), "3.1");
  assert.equal(fmt(-45), "-45");
});

test("category labels never overlap: they are thinned and cut to fit", () => {
  assert.deepEqual(labelPlan(["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"], 520), { step: 1, maxChars: 9 });
  const days = Array.from({ length: 60 }, (_, i) => `2026-12-${String(i + 1).padStart(2, "0")}`);
  const p = labelPlan(days, 520);
  assert.ok(p.step >= 8, `step ${p.step}`);
  // Labels drawn every `step` take step slots, each at least as wide as the longest drawn label.
  assert.ok((520 / 60) * p.step >= Math.min(10, 12) * 7 * 0.9);
  assert.equal(truncate("a very long category name", 8), "a very …");
  assert.equal(truncate("short", 8), "short");
});

test("pie slices add up to a full circle and label sides are right", () => {
  const s = pieSlices(["a", "b", "c"], [50, 25, 25], 100, 100, 80);
  assert.equal(s.length, 3);
  assert.ok(Math.abs(s.reduce((a, b) => a + b.share, 0) - 1) < 1e-9);
  assert.equal(s[0].mid.anchor, "start"); // first half sweeps the right side
  assert.ok(s[2].mid.anchor === "end" || s[2].mid.anchor === "middle");
  assert.ok(s.every((x) => x.path.startsWith("M ")));
  assert.equal(pieSlices(["a"], [5], 0, 0, 10).length, 1); // a single slice still draws
  assert.equal(pieSlices(["a", "b"], [0, 0], 0, 0, 10).length, 0);
  assert.equal(pieSlices(["a", "b"], [0, 3], 0, 0, 10).length, 1); // zero slices are skipped
});
