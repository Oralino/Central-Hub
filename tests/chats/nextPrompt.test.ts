import assert from "node:assert/strict";
import { test } from "node:test";
import { nextPromptOf, stripHubNote, stripNextPrompt } from "../../src/chats/nextPrompt.ts";

const reply =
  "Added the retry and a test.\n\nWant me to run the suite?\n\n<next-prompt>Yes, run the full test suite.</next-prompt>";

test("a finished reply gives its suggestion and shows without the line", () => {
  assert.equal(nextPromptOf(reply), "Yes, run the full test suite.");
  assert.equal(stripNextPrompt(reply), "Added the retry and a test.\n\nWant me to run the suite?");
});

test("no tag, NONE, empty or too long gives no suggestion", () => {
  assert.equal(nextPromptOf("Done."), null);
  assert.equal(nextPromptOf("Done.\n<next-prompt>NONE</next-prompt>"), null);
  assert.equal(nextPromptOf("Done.\n<next-prompt>  </next-prompt>"), null);
  assert.equal(nextPromptOf(`Done.\n<next-prompt>${"word ".repeat(40)}</next-prompt>`), null);
});

test("quotes are removed and the last tag wins", () => {
  assert.equal(nextPromptOf('<next-prompt>"ship it"</next-prompt>'), "ship it");
  assert.equal(nextPromptOf("<next-prompt>first</next-prompt> text <next-prompt>second</next-prompt>"), "second");
});

test("a tag still streaming in is hidden only while live, also half of the opening tag", () => {
  assert.equal(stripNextPrompt("Working on it.\n\n<next-prompt>Yes, run", true), "Working on it.");
  assert.equal(stripNextPrompt("Working on it.\n\n<next-pr", true), "Working on it.");
  assert.equal(stripNextPrompt("Working on it.\n\n<next-prompt", true), "Working on it.");
  assert.equal(stripNextPrompt("Working on it. <", true), "Working on it.");
  assert.equal(stripNextPrompt("<b>ok</b> <next", true), "<b>ok</b>");
  assert.equal(stripNextPrompt("<b>ok</b> <div", true), "<b>ok</b> <div");
  assert.equal(stripNextPrompt("a < b is true", true), "a < b is true");
  assert.equal(stripNextPrompt("plain text"), "plain text");
});

test("a finished reply that only mentions the tag keeps its text", () => {
  const mention = "Write <next-prompt> at the end, like the hub asks.";
  assert.equal(stripNextPrompt(mention), mention);
  assert.equal(stripNextPrompt("Ends with <n"), "Ends with <n");
  assert.equal(nextPromptOf("cut off <next-prompt>Yes, ru"), null);
});

test("an echoed placeholder is no suggestion", () => {
  assert.equal(nextPromptOf("<next-prompt>MESSAGE</next-prompt>"), null);
});

test("the hub's note is removed from a sent message, the owner's own text is kept", () => {
  assert.equal(stripHubNote("Fix the bug\n\n<hub-note>At the very end…</hub-note>"), "Fix the bug");
  assert.equal(stripHubNote("plain"), "plain");
  assert.equal(
    stripHubNote("I typed <hub-note>this</hub-note> myself\n\n<hub-note>hub</hub-note>"),
    "I typed <hub-note>this</hub-note> myself",
  );
  const typed = "see <hub-note>x</hub-note> and more";
  assert.equal(stripHubNote(typed), typed);
});
