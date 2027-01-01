// Unit tests for the phone's tools screens: touch scaling, sticky Ctrl and the terminal key bytes.
import assert from "node:assert/strict";
import { test } from "node:test";
import { applyCtrl, keySequence, pageAddress, scaleTouch } from "../src/phone/toolsKeys.ts";

test("a touch is scaled to page pixels and kept inside the page", () => {
  const shown = { left: 10, top: 20, width: 400, height: 300 };
  const page = { width: 1200, height: 900 };
  assert.deepEqual(scaleTouch(110, 70, shown, page), { x: 300, y: 150 });
  assert.deepEqual(scaleTouch(0, 1000, shown, page), { x: 0, y: 899 });
  assert.deepEqual(scaleTouch(50, 50, { left: 0, top: 0, width: 0, height: 0 }, page), { x: 0, y: 0 });
});

test("sticky Ctrl turns the next character into its control code", () => {
  assert.equal(applyCtrl("c"), "\x03");
  assert.equal(applyCtrl("C"), "\x03");
  assert.equal(applyCtrl("["), "\x1b");
  assert.equal(applyCtrl(" "), "\x00");
  assert.equal(applyCtrl("1"), "1");
  assert.equal(applyCtrl("\x1b[A"), "\x1b[A");
});

test("the bar's keys send terminal sequences", () => {
  assert.equal(keySequence("Esc"), "\x1b");
  assert.equal(keySequence("Tab"), "\t");
  assert.equal(keySequence("Up"), "\x1b[A");
  assert.equal(keySequence("Down"), "\x1b[B");
  assert.equal(keySequence("Right"), "\x1b[C");
  assert.equal(keySequence("Left"), "\x1b[D");
  assert.equal(keySequence("Up", { appCursor: true }), "\x1bOA");
  assert.equal(keySequence("Left", { ctrl: true }), "\x1b[1;5D");
  assert.equal(keySequence("|"), "|");
  assert.equal(keySequence("/", { ctrl: true }), "\x1f");
});

test("a page is opened by its full path, a web address as it is", () => {
  const root = "C:\\work\\shop";
  assert.equal(pageAddress(root, "v1.2/page.html?a=b/c"), "C:\\work\\shop\\v1.2/page.html?a=b/c");
  assert.equal(pageAddress(`${root}\\`, "./preview.html"), "C:\\work\\shop\\preview.html");
  assert.equal(pageAddress(root, "D:/other/page.html"), "D:/other/page.html");
  assert.equal(pageAddress(root, "http://localhost:5173/a.html"), "http://localhost:5173/a.html");
  // A web address inside the query doesn't make the file one.
  assert.equal(pageAddress(root, "a.html?next=http://x.org/"), "C:\\work\\shop\\a.html?next=http://x.org/");
  assert.equal(pageAddress("", "page.html"), "page.html");
});
