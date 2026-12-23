import assert from "node:assert/strict";
import { test } from "node:test";
import {
  clampWidth,
  defaultWidth,
  PANEL_MAX,
  PANEL_MIN,
  PANEL_TOOLS,
  readWidths,
  toolForKey,
  toolOf,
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
