import assert from "node:assert/strict";
import { test } from "node:test";
import { foldSections, stepCount } from "../../src/chats/foldSections.ts";

type Item =
  | { kind: "update"; text: string }
  | { kind: "thought"; text: string }
  | { kind: "step"; detail: string; noun: [string, string] };
const cmd = (detail: string): Item => ({ kind: "step", detail, noun: ["command", "commands"] });
const read = (detail: string): Item => ({ kind: "step", detail, noun: ["file", "files"] });

test("steps before the first text have no header; each text heads the steps after it", () => {
  const s = foldSections<Item>([
    cmd("git status"),
    read("a.ts"),
    { kind: "update", text: "Tests next." },
    cmd("npm test"),
    { kind: "thought", text: "Hmm." },
    { kind: "update", text: "Done." },
  ]);
  assert.equal(s.length, 4);
  assert.equal(s[0].head, null);
  assert.deepEqual(
    s[0].steps.map((x) => x.detail),
    ["git status", "a.ts"],
  );
  assert.equal(s[1].head?.text, "Tests next.");
  assert.equal(s[1].steps.length, 1);
  assert.equal(s[2].head?.kind, "thought");
  assert.equal(s[2].steps.length, 0);
  assert.equal(s[3].steps.length, 0);
});

test("a fold that starts with a text has an empty lead section", () => {
  const s = foldSections<Item>([{ kind: "update", text: "First." }, cmd("ls")]);
  assert.equal(s[0].steps.length, 0);
  assert.equal(s[1].steps.length, 1);
  assert.deepEqual(foldSections<Item>([]), [{ head: null, steps: [] }]);
});

test("stepCount counts by kind in first-seen order, singular and plural", () => {
  assert.equal(stepCount([cmd("a"), read("b"), cmd("c")] as never), "2 commands · 1 file");
  assert.equal(stepCount([read("b")] as never), "1 file");
  assert.equal(stepCount([]), "");
});
