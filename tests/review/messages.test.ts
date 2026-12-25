// The window shows what the agent gets: the same words as `the_agent_is_told_where_the_waiting_work_is` in
// src-tauri/src/github/tests.rs. Change both together.
import assert from "node:assert/strict";
import { test } from "node:test";
import { diffCommentsText } from "../../src/review/messages.ts";

const note = { path: "", line: 0, side: "new" as const, code: "", text: " Return 0 for text. " };

test("instructions name the branch the waiting work is on, and have no empty place", () => {
  assert.equal(
    diffCommentsText("hub/job-1", "hub/job-1-task-2", [note]),
    "Return 0 for text.\n\nYour reviewed work is on branch `hub/job-1-task-2`. Start by running `git merge hub/job-1-task-2` in your worktree so your fixes sit on top of it, then apply the fixes and commit.\nTouch nothing unrelated, run the checks, and commit.",
  );
});

test("line comments keep their place, and merged work is fixed on the job branch", () => {
  assert.equal(
    diffCommentsText("hub/job-1", null, [
      { path: "a.rs", line: 12, side: "new", code: "let x = 1;", text: "Use a constant" },
      { path: "b.rs", line: 3, side: "old", code: "", text: "Why?" },
      { path: "c.rs", line: 1, side: "new", code: "", text: "  " },
    ]),
    "Review comments on your changes on `hub/job-1`:\n\n- a.rs:12: Use a constant\n  > let x = 1;\n- b.rs:3 (removed line): Why?\n\nAddress this on the job branch `hub/job-1`, run the checks, and push again.",
  );
});
