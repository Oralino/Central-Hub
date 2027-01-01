import assert from "node:assert/strict";
import { test } from "node:test";
import {
  closeAllArtifacts,
  closeArtifactsOf,
  JOBS_OWNER,
  markSeen,
  moveArtifacts,
  openArtifact,
  openPageInBrowser,
  openQuietly,
  openTerminalTab,
  closeArtifact,
  setFrontOwner,
  artifactsSnapshot,
} from "../../src/artifacts/store.ts";

const open = () => artifactsSnapshot().open;

test("the same file opened in two chats is two artifacts, each in its own chat (T-125)", () => {
  closeAllArtifacts();
  setFrontOwner("claudeCode:a");
  const a = openArtifact({ kind: "code", root: "D:\\repo", path: "src/x.ts" });
  setFrontOwner("claudeCode:b");
  const b = openArtifact({ kind: "code", root: "D:\\repo", path: "src/x.ts" });
  assert.notEqual(a, b);
  assert.deepEqual(
    open().map((x) => x.owner),
    ["claudeCode:a", "claudeCode:b"],
  );
  // Opening it again in a chat focuses that chat's one.
  assert.equal(openArtifact({ kind: "code", root: "D:\\repo", path: "src/x.ts" }), b);
  assert.equal(open().length, 2);
  // The close check still finds terminals by their id's prefix.
  assert.match(openArtifact({ kind: "terminal", root: "D:\\repo" }), /^terminal:/);
});

test("an agent's browser opens in its own chat, not the one in front", () => {
  closeAllArtifacts();
  setFrontOwner("claudeCode:front");
  openArtifact({ kind: "browser", root: "", url: "http://127.0.0.1:8767" }, "agent", "claudeCode:other");
  assert.deepEqual(
    open().map((x) => [x.owner, x.title]),
    [["claudeCode:other", "Browser"]],
  );
  // Each chat numbers its own browsers.
  openArtifact({ kind: "browser", root: "", tab: "t1" }, "owner", "claudeCode:front");
  assert.equal(open()[1].title, "Browser");
});

test("a new chat's artifacts move to the chat once it exists, ids unchanged", () => {
  closeAllArtifacts();
  const id = openArtifact({ kind: "tree", root: "D:\\repo" }, "owner", "new");
  openArtifact({ kind: "tree", root: "D:\\repo" }, "owner", JOBS_OWNER);
  moveArtifacts("new", "claudeCode:c");
  const moved = open().find((x) => x.id === id);
  assert.equal(moved?.owner, "claudeCode:c");
  assert.equal(open().find((x) => x.owner === JOBS_OWNER)?.key, moved?.key);
  // Reopened in the next new chat it is a separate artifact with an id of its own.
  const again = openArtifact({ kind: "tree", root: "D:\\repo" }, "owner", "new");
  assert.notEqual(again, id);
  assert.equal(new Set(open().map((x) => x.id)).size, open().length);
});

test("a removed chat's artifacts close; other chats keep theirs", () => {
  closeAllArtifacts();
  openArtifact({ kind: "tree", root: "D:\\repo" }, "owner", "claudeCode:gone");
  openArtifact({ kind: "browser", root: "" }, "agent", "claudeCode:gone");
  openArtifact({ kind: "tree", root: "D:\\repo" }, "owner", "claudeCode:kept");
  closeArtifactsOf("claudeCode:gone");
  assert.deepEqual(
    open().map((x) => x.owner),
    ["claudeCode:kept"],
  );
});

test("a page the agent opens by itself waits, marked unseen, without taking the front (T-151)", () => {
  closeAllArtifacts();
  setFrontOwner("claudeCode:a");
  const mine = openArtifact({ kind: "tree", root: "D:\\repo" });
  const { focus } = artifactsSnapshot();
  const page = openQuietly({ kind: "browser", root: "", url: "http://127.0.0.1:1" }, "claudeCode:a");
  assert.equal(artifactsSnapshot().activeId, mine);
  assert.equal(artifactsSnapshot().focus, focus, "nothing asks the panel to show it");
  assert.equal(open().find((x) => x.id === page)?.unseen, true);
  markSeen(page);
  assert.equal(open().find((x) => x.id === page)?.unseen, false);
  // A later page in the same browser is news again, and takes the new address.
  assert.equal(openQuietly({ kind: "browser", root: "", url: "http://127.0.0.1:2" }, "claudeCode:a"), page);
  const again = open().find((x) => x.id === page);
  assert.equal(again?.unseen, true);
  assert.equal(again?.spec.kind === "browser" && again.spec.url, "http://127.0.0.1:2");
});

test("a chat can have several terminals, each with a name of its own (T-151)", () => {
  closeAllArtifacts();
  setFrontOwner("claudeCode:a");
  const titles = () => open().map((x) => x.title);
  const first = openTerminalTab("D:\\repo");
  const second = openTerminalTab("D:\\repo");
  assert.notEqual(first, second);
  // The close check finds each of them.
  assert.match(second, /^terminal:/);
  assert.deepEqual(titles(), ["Terminal", "Terminal 2"]);
  // A closed one's number is free again, and no two share a name.
  closeArtifact(first);
  openTerminalTab("D:\\repo");
  openTerminalTab("D:\\repo");
  assert.deepEqual(titles(), ["Terminal 2", "Terminal", "Terminal 3"]);
  // Another chat counts its own.
  setFrontOwner("claudeCode:b");
  openTerminalTab("D:\\repo");
  assert.equal(titles()[3], "Terminal");
});

test("project HTML pages opened in the browser use their file name and reuse their tab (T-227)", () => {
  closeAllArtifacts();
  setFrontOwner("claudeCode:a");
  const first = openPageInBrowser("D:\\repo", "brain/design/mockups/mockup.html");
  assert.equal(open().find((x) => x.id === first)?.title, "mockup.html");
  // Asking for the same page again reuses its tab instead of opening a second one.
  assert.equal(openPageInBrowser("D:\\repo", "brain/design/mockups/mockup.html"), first);
  assert.equal(open().length, 1);
  // Another file with the same base name in another folder gets numbered cleanly.
  const second = openPageInBrowser("D:\\repo", "other/mockup.html");
  assert.notEqual(second, first);
  assert.equal(open().find((x) => x.id === second)?.title, "mockup.html 2");
  // Having the same file open in Files (code) does not append " 2" to its browser tab.
  closeArtifact(first);
  openArtifact({ kind: "code", root: "D:\\repo", path: "brain/design/mockups/mockup.html" });
  const reopened = openPageInBrowser("D:\\repo", "brain/design/mockups/mockup.html");
  assert.equal(open().find((x) => x.id === reopened)?.title, "mockup.html");
});
