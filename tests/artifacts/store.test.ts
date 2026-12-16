import assert from "node:assert/strict";
import { test } from "node:test";
import {
  closeAllArtifacts,
  closeArtifactsOf,
  JOBS_OWNER,
  moveArtifacts,
  openArtifact,
  setFrontOwner,
  artifactsSnapshot,
} from "../../src/artifacts/store.ts";

const open = () => artifactsSnapshot().open;

test("the same file opened in two chats is two artifacts, each in its own chat (T-124)", () => {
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
