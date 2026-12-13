import assert from "node:assert/strict";
import { test } from "node:test";
import { hasHiddenChars, SHELL_LANGS } from "../../src/files/runnable.ts";

test("plain commands are runnable", () => {
  assert.equal(hasHiddenChars("npm.cmd install\nnpm.cmd run build\n"), false);
  assert.equal(hasHiddenChars("echo 'héllo'\r\n\tls"), false);
});

test("hidden characters are refused", () => {
  for (const bad of [
    "ls\u001b[2J",
    "rm x\u0008\u0008y",
    "a\rb",
    "echo ‮evil",
    "echo a​b",
    "x\u007f",
    "\u001b[201~; calc",
    "echo ⁦x",
    "﻿ls",
    "ls\u0085",
  ])
    assert.equal(hasHiddenChars(bad), true, JSON.stringify(bad));
});

test("only shell languages", () => {
  assert.equal(SHELL_LANGS.has("powershell"), true);
  assert.equal(SHELL_LANGS.has(""), true);
  assert.equal(SHELL_LANGS.has("python"), false);
  assert.equal(SHELL_LANGS.has("console"), false);
});
