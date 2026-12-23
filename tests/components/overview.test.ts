import assert from "node:assert/strict";
import { test } from "node:test";
import { otherOutputs, splitPath } from "../../src/components/chatResult.ts";
import { contextParts, shareText } from "../../src/components/contextParts.ts";

const cat = (name: string, tokens: number) => ({ name, tokens });

test("Claude Code's categories become four parts, Messages last (T-151)", () => {
  const parts = contextParts({
    systemTokens: 1,
    messagesTokens: 1,
    categories: [
      cat("Messages", 100),
      cat("System prompt", 10),
      cat("System tools", 20),
      cat("MCP tools", 3),
      cat("MCP server instructions", 4),
      cat("Memory files", 5),
      cat("Skills", 6),
      cat("Something new", 7),
    ],
  });
  assert.deepEqual(
    parts.map((p) => [p.id, p.tokens]),
    [
      ["system", 37],
      ["connectors", 7],
      ["rules", 11],
      ["messages", 100],
    ],
  );
});

test("without categories the hub's own split is used, and empty parts are left out", () => {
  const parts = contextParts({ systemTokens: 900, messagesTokens: 50 });
  assert.deepEqual(
    parts.map((p) => [p.label, p.tokens]),
    [
      ["Everything else", 900],
      ["Chat text", 50],
    ],
  );
  assert.deepEqual(contextParts({ systemTokens: 0, messagesTokens: 0, categories: [] }), []);
});

test("shares are short, and never a false zero", () => {
  assert.equal(shareText(1, 1000), "<1%");
  assert.equal(shareText(140, 1000), "14%");
  assert.equal(shareText(5, 0), "");
});

test("Result lists only written files git doesn't, newest first and once", () => {
  const step = (tool: string, detail: string) => ({ tool, detail });
  const steps = [
    step("Write", "C:\\Code\\shop\\notes.md"),
    step("Read", "C:\\Code\\shop\\a.ts"),
    step("Edit", "C:\\Code\\shop\\src\\a.ts"),
    step("Edit", "D:\\elsewhere\\b.txt"),
    step("Edit", "C:\\Code\\shop\\notes.md"),
    step("Write", "C:\\very\\long…"),
  ];
  assert.deepEqual(otherOutputs(steps, ["src/a.ts"]), [
    { path: "C:\\Code\\shop\\notes.md", created: true },
    { path: "D:\\elsewhere\\b.txt", created: false },
  ]);
  // A file of the same name in another folder is not the changed one.
  assert.equal(otherOutputs([step("Edit", "D:\\x\\bsrc\\a.ts")], ["src/a.ts"]).length, 1);
  assert.deepEqual(splitPath("src\\ui\\a.ts"), { dir: "src/ui", name: "a.ts" });
});
