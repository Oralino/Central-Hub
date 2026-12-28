import assert from "node:assert/strict";
import { test } from "node:test";
import { currentActivity, stepLine, stepRow, workTitle } from "../../src/chats/steps.ts";
import type { LiveItem } from "../../src/chats/liveRuns.ts";
import type { WorkItem } from "../../src/chats/replyGroups.ts";

type Step = Extract<WorkItem, { kind: "step" }>;
const step = (tool: string, detail: string, extra?: Partial<Step>): Step => ({
  kind: "step",
  tool,
  detail,
  running: false,
  ...extra,
});

test("workTitle names files and commands in first-seen kind order, not only counts", () => {
  assert.equal(
    workTitle([step("Read", "src/ui/Badge.tsx"), step("Read", "src/chats/store.ts"), step("Bash", "npm test")]),
    "Read Badge.tsx and store.ts, ran npm test",
  );
  assert.equal(workTitle([step("Edit", "src/a.ts"), step("Read", "src/b.ts")]), "Edited a.ts, read b.ts");
});

test("workTitle shows 'and N more' after two files", () => {
  assert.equal(
    workTitle([step("Read", "src/a.ts"), step("Read", "src/b.ts"), step("Read", "src/c.ts")]),
    "Read a.ts, b.ts and 1 more",
  );
  assert.equal(
    workTitle([step("Edit", "src/a.ts"), step("Edit", "src/b.ts"), step("Edit", "src/c.ts"), step("Edit", "src/d.ts")]),
    "Edited a.ts, b.ts and 2 more",
  );
});

test("workTitle counts a repeated file once", () => {
  assert.equal(workTitle([step("Read", "src/a.ts"), step("Read", "src/a.ts")]), "Read a.ts");
  assert.equal(
    workTitle([step("Read", "src/a.ts"), step("Read", "C:\\repo\\src\\a.ts"), step("Read", "src/b.ts")]),
    "Read a.ts and b.ts",
  );
});

test("workTitle names only the first command", () => {
  assert.equal(workTitle([step("Bash", "npm test"), step("Bash", "npm run lint")]), "Ran npm test and 1 more");
  assert.equal(
    workTitle([step("Bash", "npm test"), step("Bash", "npm run lint"), step("Bash", "npm run build")]),
    "Ran npm test and 2 more",
  );
});

test("leading cd before a command is dropped", () => {
  assert.equal(workTitle([step("Bash", 'cd "C:\\my repo" && npm test')]), "Ran npm test");
  assert.equal(workTitle([step("Bash", "cd 'sub dir'; cargo test")]), "Ran cargo test");
  assert.equal(workTitle([step("Bash", "cd src-tauri && cargo clippy")]), "Ran cargo clippy");
  assert.deepEqual(stepLine("Bash", 'cd "my folder" && npm test'), { icon: "terminal", text: "npm test" });
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "Bash", detail: 'cd "my folder" && npm test' }]), {
    icon: "terminal",
    text: "Running npm test",
  });
});

test("denied steps say Denied in workTitle, stepRow and stepLine", () => {
  assert.equal(workTitle([step("Bash", "rm -rf build", { denied: true })]), "Denied rm -rf build");
  assert.equal(workTitle([step("Read", "a.ts"), step("Edit", ".env", { denied: true })]), "Read a.ts, denied .env");
  assert.deepEqual(stepRow(step("Bash", "rm -rf build", { denied: true })), {
    icon: "terminal",
    verb: "Denied",
    detail: "rm -rf build",
  });
  assert.deepEqual(stepRow(step("Edit", ".env", { running: true, denied: true })), {
    icon: "file",
    verb: "Denied",
    detail: ".env",
  });
  assert.deepEqual(stepLine("Bash", "rm -rf build", "denied"), { icon: "terminal", text: "Denied rm -rf build" });
  assert.deepEqual(stepLine("Read", "src/.env", "denied"), { icon: "file", text: "Denied .env" });
  assert.deepEqual(stepLine("Bash", "", "denied"), { icon: "terminal", text: "Denied" });
});

test("no part of workTitle is empty or ends in a space", () => {
  const cases: Step[][] = [
    [step("Read", "")],
    [step("Edit", "   ")],
    [step("Bash", "")],
    [step("Grep", "")],
    [step("WebFetch", "")],
    [step("TaskUpdate", "3 items")],
    [step("mcp__team-progress__progress", "")],
    [step("", "")],
    [step("Read", ""), step("Edit", "src/a.ts"), step("Bash", ""), step("TaskUpdate", "x")],
  ];
  for (const steps of cases) {
    const title = workTitle(steps);
    assert.ok(title.length > 0, `empty title for ${JSON.stringify(steps)}`);
    assert.equal(title, title.trim());
    for (const part of title.split(", ")) {
      assert.ok(part.length > 0, `empty part in "${title}"`);
      assert.equal(part, part.trim(), `trailing or leading space in "${part}"`);
    }
  }
  assert.equal(workTitle([step("Bash", "")]), "Ran a command");
  assert.equal(workTitle([step("TaskUpdate", "3 items")]), "Updated tasks");
});

test("MCP tool names are shortened", () => {
  assert.equal(workTitle([step("mcp__team-progress__progress", "")]), "Used progress");
  assert.equal(workTitle([step("mcp__team-progress__progress", "step 1")]), "Used progress step 1");
  assert.deepEqual(stepLine("mcp__team-progress__progress", ""), { icon: "tool", text: "progress" });
  assert.deepEqual(stepLine("mcp__team-progress__progress", "step 1"), { icon: "tool", text: "progress step 1" });
  assert.deepEqual(stepRow(step("mcp__team-progress__progress", "")), {
    icon: "tool",
    verb: "Used",
    detail: "progress",
  });
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "mcp__team-progress__progress", detail: "" }]), {
    icon: "tool",
    text: "Using progress",
  });
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "mcp__team-progress__progress", detail: "step 1" }]), {
    icon: "tool",
    text: "Using progress step 1",
  });
});

test("stepRow uses present verb while running, past after, and keeps full trimmed detail", () => {
  assert.deepEqual(stepRow(step("Read", "  src/chats/steps.ts  ", { running: true })), {
    icon: "file",
    verb: "Reading",
    detail: "src/chats/steps.ts",
  });
  assert.deepEqual(stepRow(step("Edit", "src/chats/steps.ts")), {
    icon: "file",
    verb: "Edited",
    detail: "src/chats/steps.ts",
  });
  assert.deepEqual(stepRow(step("Bash", "npm run typecheck", { running: true })), {
    icon: "terminal",
    verb: "Running",
    detail: "npm run typecheck",
  });
  assert.deepEqual(stepRow(step("Grep", "answerIndex")), {
    icon: "search",
    verb: "Searched",
    detail: "answerIndex",
  });
  assert.deepEqual(stepRow(step("WebFetch", "https://example.com")), {
    icon: "cloud",
    verb: "Fetched",
    detail: "https://example.com",
  });
});

test("stepLine formats verbs, running state, truncation and empty details", () => {
  assert.deepEqual(stepLine("Read", "src/chats/client.ts"), { icon: "file", text: "Read client.ts" });
  assert.deepEqual(stepLine("Read", "src/chats/client.ts", "running"), { icon: "file", text: "Reading client.ts" });
  assert.deepEqual(stepLine("Edit", "src/chats/client.ts", "running"), { icon: "file", text: "Editing client.ts" });
  assert.deepEqual(stepLine("Bash", "npm test"), { icon: "terminal", text: "npm test" });
  assert.deepEqual(stepLine("Bash", ""), { icon: "terminal", text: "Bash" });
  const longCmd = "a".repeat(60);
  const cut = stepLine("Bash", longCmd);
  assert.equal(cut.text.length, 48);
  assert.ok(cut.text.endsWith("…"));
});

test("currentActivity reports only a trailing tool step and trims empty detail", () => {
  assert.equal(currentActivity([]), null);
  const endedByText: LiveItem[] = [
    { kind: "tool", tool: "Read", detail: "src/a.ts" },
    { kind: "text", text: "done" },
  ];
  assert.equal(currentActivity(endedByText), null);
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "Read", detail: "src/chats/client.ts" }]), {
    icon: "file",
    text: "Reading client.ts",
  });
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "Read", detail: "" }]), {
    icon: "file",
    text: "Reading",
  });
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "TaskUpdate", detail: "" }]), {
    icon: "jobs",
    text: "Updating tasks",
  });
});

test("a to-do tool is a task update, and a denied command never reads as run", () => {
  const step = (tool: string, detail: string, denied = false) =>
    ({ kind: "step", tool, detail, running: false, denied }) as const;
  assert.equal(workTitle([step("TodoWrite", "x")]), "Updated tasks");
  assert.equal(workTitle([step("Bash", "", true)]), "Denied a step");
  assert.equal(workTitle([step("TodoWrite", "plan", true), step("Bash", "rm a", true)]), "Denied plan and rm a");
});

test("the step names of Codex and Antigravity read like Claude's", () => {
  assert.equal(
    workTitle([step("file_change", "src/a.ts"), step("command", "npm test"), step("update_steps", "")]),
    "Edited a.ts, ran npm test, updated tasks",
  );
  assert.equal(workTitle([step("run_command", "git status"), step("read_file", "b.ts")]), "Ran git status, read b.ts");
});
