// The branch menu's second lines and the branch each sidebar chat shows (T-228).
import assert from "node:assert/strict";
import { test } from "node:test";
import { withVia, type BranchInfo, type ChatIndex, type ChatSummary } from "../../src/chats/api.ts";
import { branchNote } from "../../src/chats/branchNote.ts";

const branch = (over: Partial<BranchInfo>): BranchInfo => ({
  name: "feat/x",
  current: false,
  relation: "ahead",
  ahead: 2,
  lockedBy: null,
  inProject: false,
  inWorktree: false,
  usedBy: [],
  ...over,
});

test("a branch row says who works on it before how far it is", () => {
  assert.equal(branchNote(branch({}), "main", 3), "2 commits ahead of main");
  assert.equal(branchNote(branch({ current: true }), "main", 3), "2 commits ahead of main, 3 uncommitted changes");
  assert.equal(
    branchNote(branch({ relation: "base", inProject: true }), "main", 0),
    "Default branch, in the project folder",
  );
  assert.equal(branchNote(branch({ relation: "unknown", inProject: true }), null, 0), "In the project folder");
  assert.equal(
    branchNote(branch({ usedBy: ["Add a dark theme"], inWorktree: true }), "main", 0),
    'Used by "Add a dark theme": you would share its files',
  );
  assert.equal(
    branchNote(branch({ usedBy: ["A", "B", "C"], inWorktree: true }), "main", 0),
    'Used by "A" and 2 other chats: you would share their files',
  );
  assert.equal(branchNote(branch({ lockedBy: "job-1" }), "main", 0), "Checked out in job-1");
});

test("each chat shows its own folder's branch, and a Hub chat none", () => {
  const chat = (tool: ChatSummary["tool"], id: string, folder: string | null): ChatSummary => ({
    tool,
    id,
    title: id,
    folder,
    updatedMs: 1,
  });
  const chats = [chat("claudeCode", "a", "C:\\wt\\x"), chat("claudeCode", "b", "C:\\app")];
  const index: ChatIndex = {
    folders: [
      {
        key: "c:\\app",
        path: "C:\\app",
        name: "app",
        updatedMs: 1,
        tools: [
          { tool: "claudeCode", chats },
          { tool: "hub", chats: [chat("hub", "h", "C:\\app")] },
        ],
      },
    ],
    loose: [chat("claudeCode", "l", null)],
    tools: [],
    warnings: [],
    via: {},
    renamed: [],
    branches: { "C:\\wt\\x": "feat/x", "C:\\app": "main" },
  };
  const out = withVia(index);
  const found = [...out.folders[0].tools.flatMap((t) => t.chats), ...out.loose];
  assert.deepEqual(
    found.map((c) => [c.id, c.branch]),
    [
      ["a", "feat/x"],
      ["b", "main"],
      ["h", undefined],
      ["l", undefined],
    ],
  );
});
