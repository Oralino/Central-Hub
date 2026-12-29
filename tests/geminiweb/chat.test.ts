import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
  continuePrompt,
  keepRows,
  noticeFor,
  READY_WAIT_MS,
  sectionAt,
  sectionTitle,
  statusOf,
  type GeminiPage,
} from "../../src/geminiweb/chat.ts";

const page = (p: Partial<GeminiPage>): GeminiPage => ({
  onGemini: true,
  signedIn: true,
  signedOut: false,
  ready: true,
  dialog: null,
  chatId: null,
  title: null,
  messages: [],
  replying: false,
  mode: null,
  chats: [],
  notebooks: [],
  path: "/app",
  ...p,
});

describe("Gemini chat status", () => {
  it("waits, then says the page has changed when there is no message box", () => {
    assert.equal(statusOf(null, 100), "loading");
    assert.equal(statusOf(page({ ready: false }), 100), "loading");
    assert.equal(statusOf(page({ ready: false }), READY_WAIT_MS + 1), "changed");
  });
  it("ignores a message box that is gone for a moment", () => {
    assert.equal(statusOf(page({ ready: false }), 500, true), "chat");
    assert.equal(statusOf(page({ ready: false }), 5000, true), "loading");
    assert.equal(statusOf(page({ ready: false }), READY_WAIT_MS + 1, true), "changed");
  });
  it("asks to sign in on a signed-out page or on Google's sign-in", () => {
    assert.equal(statusOf(page({ signedIn: false, signedOut: true }), 100), "signed_out");
    assert.equal(statusOf(page({ onGemini: false }), 100), "signed_out");
  });
  it("shows the chat, also when it can't tell who is signed in", () => {
    assert.equal(statusOf(page({}), 100), "chat");
    assert.equal(statusOf(page({ signedIn: false }), 100), "loading");
    assert.equal(statusOf(page({ signedIn: false }), READY_WAIT_MS + 1), "chat");
  });
});

describe("Gemini menu", () => {
  it("knows which entry the page is at", () => {
    assert.equal(sectionAt("/image"), "/image");
    assert.equal(sectionAt("/u/1/library/x"), "/library");
    assert.equal(sectionAt("/notebook/abc-123/more"), "/notebook/abc-123");
    for (const p of ["/app", "/app/0123456789abcdef", "/images", null]) assert.equal(sectionAt(p), null);
  });
  it("keeps lists and titles that a narrow page leaves out", () => {
    const before = [{ id: "a", title: "Tea" }];
    const none = (id: string) => ({ id, title: "" });
    assert.deepEqual(keepRows([], before, "Untitled"), before);
    assert.deepEqual(keepRows([none("a"), none("b")], before, "Untitled"), [
      { id: "a", title: "Tea" },
      { id: "b", title: "Untitled" },
    ]);
    assert.equal(keepRows([{ id: "a", title: "Coffee" }], before, "Untitled")[0].title, "Coffee");
  });
  it("names the open entry", () => {
    assert.equal(sectionTitle("/labs", []), "Labs");
    assert.equal(sectionTitle("/notebook/n1", [{ id: "n1", title: "Biology" }]), "Biology");
    assert.equal(sectionTitle("/notebooks/create", []), "New notebook");
  });
});

describe("Gemini chat texts", () => {
  it("says whether a message was sent", () => {
    for (const why of ["dialog", "changed", "too_long"]) assert.match(noticeFor("send", why), /Nothing was sent/);
    assert.match(noticeFor("send", "unsure"), /before you send it again/);
  });
  it("quotes the reply for the next model", () => {
    assert.equal(
      continuePrompt("Tea?", "Yes.\n\nHot"),
      "I asked Gemini:\n\n> Tea?\n\nIt replied:\n\n> Yes.\n>\n> Hot\n\nContinue from here: ",
    );
    assert.match(continuePrompt(null, "Hi"), /^Gemini replied:/);
  });
});
