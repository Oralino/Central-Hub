// Every command a phone has to confirm says in words what it does (T-189): phone/policy.rs decides,
// src/phone/ConfirmSheet.tsx has the words.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), "utf8").replace(/\r\n/g, "\n");

test("every confirmed command has its own title and explanation", () => {
  const policy = read("src-tauri/src/phone/policy.rs").split("pub const EVENTS")[0];
  const arm = /((?:"[a-z_]+"\s*\|?\s*)+)=>\s*\{?\s*(?:Rule::)?(\w+)/g;
  const asks = new Set([
    "Confirm",
    "ConfirmIf",
    "StartsJob",
    "Steers",
    "InFolderConfirm",
    "OpensTerminal",
    "OpensPage",
    "Page",
  ]);
  const needed = [...policy.matchAll(arm)]
    .filter((m) => asks.has(m[2]))
    .flatMap((m) => [...m[1].matchAll(/"([a-z_]+)"/g)].map((n) => n[1]));
  assert.ok(needed.length > 30, `found only ${needed.length}`);
  const words = new Set([...read("src/phone/ConfirmSheet.tsx").matchAll(/^  ([a-z_]+): \[/gm)].map((m) => m[1]));
  assert.deepEqual(
    needed.filter((cmd) => !words.has(cmd)),
    [],
  );
});
