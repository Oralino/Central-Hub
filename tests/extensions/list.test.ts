import assert from "node:assert/strict";
import { test } from "node:test";
import type { Extension } from "../../src/extensions/api.ts";
import { byName, matches, pluginContents } from "../../src/extensions/list.ts";

function ext(p: Partial<Extension>): Extension {
  return {
    id: "x",
    name: "x",
    kind: "skill",
    tool: "claudeCode",
    description: null,
    definedIn: "",
    provides: [],
    enabled: true,
    readOnly: false,
    readOnlyReason: null,
    canToggle: false,
    canEdit: false,
    canRemove: false,
    parent: null,
    sharedWith: [],
    shareable: false,
    canReveal: false,
    ...p,
  };
}
const none = { query: "", tool: "all", offOnly: false } as const;

test("a search looks at the name, description, type, tool, plugin and what it provides", () => {
  const e = ext({ name: "Writing", description: "Plans", parent: "superpowers", provides: ["4 tools"] });
  for (const query of ["writ", " PLANS ", "skills", "claude code", "superp", "4 tools", ""])
    assert.equal(matches(e, { ...none, query }), true, query);
  assert.equal(matches(e, { ...none, query: "gmail" }), false);
});

test("the tool and only-off filters combine with the search", () => {
  const e = ext({ name: "pdf", enabled: false });
  assert.equal(matches(e, { query: "pdf", tool: "claudeCode", offOnly: true }), true);
  assert.equal(matches(e, { query: "pdf", tool: "antigravity", offOnly: true }), false);
  assert.equal(matches({ ...e, enabled: true }, { ...none, offOnly: true }), false);
});

test("items are tucked into their plugin only when that tool's plugin is listed", () => {
  const plugin = ext({ id: "p", name: "vercel", kind: "plugin" });
  const mine = ext({ id: "s1", parent: "vercel" });
  const otherTool = ext({ id: "s2", parent: "vercel", tool: "antigravity" });
  const orphan = ext({ id: "s3", parent: "gone" });
  const inside = pluginContents([plugin, mine, otherTool, orphan]);
  assert.deepEqual([...inside], [["p", [mine]]]);
});

test("equal names are ordered by tool", () => {
  const a = ext({ id: "a", name: "gateway", tool: "claudeCode" });
  const b = ext({ id: "b", name: "gateway", tool: "antigravity" });
  assert.deepEqual([a, b].sort(byName), [b, a]);
});
