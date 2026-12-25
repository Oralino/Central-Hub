import assert from "node:assert/strict";
import { test } from "node:test";
import {
  clampSplit,
  clampWidth,
  closeBelow,
  defaultWidth,
  openTool,
  PANEL_MAX,
  PANEL_MIN,
  PANEL_TOOLS,
  pressRailTool,
  readSplit,
  readWidths,
  setBelowTool,
  setTopTool,
  SPLIT_DEFAULT,
  SPLIT_MAX,
  SPLIT_MIN,
  swapHalves,
  toolForKey,
  toolOf,
  widthFor,
} from "../../src/components/panelTools.ts";

const key = (code: string, mods: Partial<Record<"ctrlKey" | "shiftKey" | "altKey" | "metaKey", boolean>> = {}) => ({
  ctrlKey: true,
  shiftKey: false,
  altKey: false,
  metaKey: false,
  code,
  ...mods,
});

test("every kind of open item has a tool (T-151)", () => {
  assert.equal(toolOf("diff"), "changes");
  assert.equal(toolOf("git"), "changes");
  assert.equal(toolOf("terminal"), "terminal");
  assert.equal(toolOf("browser"), "browser");
  for (const kind of ["task", "agentlog", "subagent"] as const) assert.equal(toolOf(kind), "overview");
  for (const kind of ["tree", "code", "file", "component", "pdf", "image", "canvas", "sqlite"] as const)
    assert.equal(toolOf(kind), "files");
});

test("shortcuts name a tool, and nothing else does", () => {
  assert.equal(toolForKey(key("KeyD", { shiftKey: true })), "changes");
  assert.equal(toolForKey(key("Backquote")), "terminal");
  assert.equal(toolForKey(key("Backslash")), "toggle");
  assert.equal(toolForKey(key("KeyF")), null, "Ctrl+F stays find");
  assert.equal(toolForKey(key("KeyD", { shiftKey: true, altKey: true })), null);
  assert.equal(toolForKey(key("KeyD", { ctrlKey: false, shiftKey: true })), null);
});

test("each tool keeps its width, starting from the two old panels' widths", () => {
  const first = readWidths(null, null, null);
  for (const { id } of PANEL_TOOLS) assert.equal(first[id], defaultWidth(id));
  const moved = readWidths(null, "400", "700");
  assert.deepEqual([moved.overview, moved.changes, moved.browser], [400, 700, 700]);
  const saved = readWidths('{"changes":810}', "400", "700");
  assert.deepEqual([saved.overview, saved.changes, saved.files], [400, 810, 700]);
  // Broken or impossible values never make the panel unusable.
  assert.equal(readWidths("not json", "x", "-5").files, defaultWidth("files"));
  assert.equal(readWidths("null", null, null).files, defaultWidth("files"));
  assert.equal(readWidths('{"files":5}', null, null).files, PANEL_MIN);
  assert.equal(clampWidth(99999), PANEL_MAX);
});

test("split height share clamps to 20%–80% and defaults to 55%", () => {
  assert.equal(readSplit(null), SPLIT_DEFAULT);
  assert.equal(readSplit(""), SPLIT_DEFAULT);
  assert.equal(readSplit("not a number"), SPLIT_DEFAULT);
  assert.equal(readSplit("-0.5"), SPLIT_DEFAULT);
  assert.equal(readSplit("0.1"), SPLIT_MIN);
  assert.equal(readSplit("0.95"), SPLIT_MAX);
  assert.equal(readSplit("0.62"), 0.62);
  assert.equal(clampSplit(Number.NaN), SPLIT_DEFAULT);
});

test("split panel uses its own saved width or the wider of the two tools' defaults", () => {
  const fresh = readWidths(null, null, null);
  assert.equal(fresh.split, undefined);
  assert.equal(widthFor(fresh, "overview", null), defaultWidth("overview"));
  assert.equal(widthFor(fresh, "overview", "files"), Math.max(defaultWidth("overview"), defaultWidth("files")));
  assert.equal(widthFor(fresh, "browser", "terminal"), Math.max(defaultWidth("browser"), defaultWidth("terminal")));

  const saved = readWidths('{"split":740,"overview":400}', null, null);
  assert.equal(widthFor(saved, "overview", "changes"), 740);
  assert.equal(widthFor(saved, "overview", null), 400);
  assert.equal(readWidths('{"split":50}', null, null).split, PANEL_MIN);
});

test("rail presses toggle shown tools and replace the top half for hidden ones", () => {
  // Single tool: pressing it hides the panel; pressing another replaces it.
  assert.deepEqual(pressRailTool({ open: true, tool: "overview", below: null }, "overview"), {
    open: false,
    tool: "overview",
    below: null,
  });
  assert.deepEqual(pressRailTool({ open: true, tool: "overview", below: null }, "changes"), {
    open: true,
    tool: "changes",
    below: null,
  });
  // Hidden panel: pressing the last tool opens it again.
  assert.deepEqual(pressRailTool({ open: false, tool: "overview", below: null }, "overview"), {
    open: true,
    tool: "overview",
    below: null,
  });
  // Two tools: pressing lower closes lower; pressing upper promotes lower; pressing another replaces upper.
  const split = { open: true, tool: "changes" as const, below: "terminal" as const };
  assert.deepEqual(pressRailTool(split, "terminal"), { open: true, tool: "changes", below: null });
  assert.deepEqual(pressRailTool(split, "changes"), { open: true, tool: "terminal", below: null });
  assert.deepEqual(pressRailTool(split, "files"), { open: true, tool: "files", below: "terminal" });
});

test("owner actions keep a tool in the lower half if already there, else open it on top", () => {
  const split = { open: true, tool: "changes" as const, below: "files" as const };
  assert.deepEqual(openTool(split, "files"), { open: true, tool: "changes", below: "files" });
  assert.deepEqual(openTool({ open: false, tool: "changes", below: "files" }, "files"), {
    open: true,
    tool: "changes",
    below: "files",
  });
  assert.deepEqual(openTool(split, "browser"), { open: true, tool: "browser", below: "files" });
});

test("header switchers, swap and close never let below equal tool", () => {
  const split = { open: true, tool: "changes" as const, below: "terminal" as const };
  assert.deepEqual(setTopTool(split, "terminal"), { open: true, tool: "terminal", below: "changes" });
  assert.deepEqual(setTopTool(split, "files"), { open: true, tool: "files", below: "terminal" });
  assert.deepEqual(setBelowTool(split, "changes"), { open: true, tool: "terminal", below: "changes" });
  assert.deepEqual(setBelowTool({ open: true, tool: "overview", below: null }, "overview"), {
    open: true,
    tool: "changes",
    below: "overview",
  });
  assert.deepEqual(setBelowTool({ open: true, tool: "files", below: null }, "files"), {
    open: true,
    tool: "overview",
    below: "files",
  });
  assert.deepEqual(swapHalves(split), { open: true, tool: "terminal", below: "changes" });
  assert.deepEqual(swapHalves({ open: true, tool: "overview", below: null }), {
    open: true,
    tool: "overview",
    below: null,
  });
  assert.deepEqual(closeBelow(split), { open: true, tool: "changes", below: null });
});
