import assert from "node:assert/strict";
import { test } from "node:test";
import { likelyTypoOf, parseSlash, slashQuery, type SlashEntry } from "../../src/components/composer/slash.ts";

const entry = (name: string): SlashEntry => ({ name, group: "skill", description: "" });
const known = ["review", "init-project", "claude-api", "deploy", "security-review"].map(entry);

test("a real command that only looks like a known one is never called a typo", () => {
  for (const name of ["code-review", "init", "api", "simplify", "plugin:review", "review-all"]) {
    assert.equal(likelyTypoOf(name, known), null, name);
  }
});

test("a one or two letter slip of a known command is a typo", () => {
  assert.equal(likelyTypoOf("depoly", known), "deploy");
  assert.equal(likelyTypoOf("reveiw", known), "review");
  assert.equal(likelyTypoOf("securty-review", known), "security-review");
});

test("a known name is never its own typo, and very short names are left alone", () => {
  assert.equal(likelyTypoOf("review", known), null);
  assert.equal(likelyTypoOf("rev", known), null);
});

test("a path or sentence that starts with a slash is not a command", () => {
  assert.equal(parseSlash("/tmp/log.txt is huge"), null);
  assert.deepEqual(parseSlash("/review the diff"), { name: "review", args: "the diff" });
  assert.equal(slashQuery("/rev"), "rev");
  assert.equal(slashQuery("/rev the"), null);
});
