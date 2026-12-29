import assert from "node:assert/strict";
import { test } from "node:test";
import { currentActivity, stepLine, thoughtsOf, workCount } from "../../src/chats/steps.ts";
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

test("workCount says how many steps, and how many failed or were denied", () => {
  assert.equal(workCount([step("Bash", "a")]), "1 step");
  assert.equal(workCount([step("Bash", "a"), step("Bash", "b", { failed: "Exit code 1" })]), "2 steps, 1 failed");
  // A denied command is not a failed one too.
  assert.equal(workCount([step("Bash", "a", { denied: true, failed: "Exit code 1" })]), "1 step, 1 denied");
});

test("stepLine uses the agent's own summary, also while running and when denied", () => {
  const s = step("Bash", "cat > x <<'E'\nlong script\nE", { summary: "Write the probe" });
  assert.equal(stepLine(s).text, "Write the probe");
  assert.equal(stepLine(s, "running").text, "Write the probe");
  assert.equal(stepLine(s, "denied").text, "Denied Write the probe");
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "Bash", detail: "x", summary: "Run it" }]), {
    icon: "terminal",
    text: "Run it",
  });
});

test("stepLine names the file or command of a step without a summary", () => {
  assert.deepEqual(stepLine(step("Read", "src/chats/client.ts")), { icon: "file", text: "Read client.ts" });
  assert.equal(stepLine(step("Edit", "C:\\r\\a.ts"), "running").text, "Editing a.ts");
  assert.equal(stepLine(step("command", 'cd "my folder" && npm test')).text, "Ran npm test");
  assert.equal(stepLine(step("command", "a".repeat(60))).text, `Ran ${"a".repeat(47)}…`);
  assert.equal(stepLine(step("file_change", "src/a.ts")).text, "Edited a.ts");
  assert.equal(stepLine(step("Read", "src/.env"), "denied").text, "Denied .env");
});

test("stepLine never ends empty or in a space", () => {
  for (const tool of ["Read", "Edit", "Bash", "Grep", "WebFetch", "TaskUpdate", "update_steps", "mcp__a__progress", ""])
    for (const state of [undefined, "running", "denied"] as const) {
      const { text } = stepLine(step(tool, ""), state);
      assert.ok(text.length > 0 && text === text.trim(), `"${text}" for ${tool}`);
    }
  assert.equal(stepLine(step("Bash", "")).text, "Ran a command");
  assert.equal(stepLine(step("Bash", ""), "running").text, "Running a command");
  assert.equal(stepLine(step("TodoWrite", "3 items")).text, "Updated tasks");
  assert.equal(stepLine(step("mcp__team-progress__progress", "")).text, "Used progress");
});

test("extension hub tools render plain-English step labels", () => {
  assert.deepEqual(stepLine(step("mcp__central__hub_find_extensions", "supabase"), "running"), {
    icon: "search",
    text: 'Searching extensions for "supabase"',
  });
  assert.deepEqual(stepLine(step("hub_find_extensions", '"postgres"')), {
    icon: "search",
    text: 'Searched extensions for "postgres"',
  });
  assert.deepEqual(currentActivity([{ kind: "tool", tool: "hub_find_extensions", detail: "supabase" }]), {
    icon: "search",
    text: 'Searching extensions for "supabase"',
  });
  assert.deepEqual(stepLine(step("mcp__central__hub_suggest_extension", "supabase")), {
    icon: "extensions",
    text: "Suggested an extension",
  });
});

test("a step opens to the thinking after it, and steps that ran together share it", () => {
  const thought = (text: string): WorkItem => ({ kind: "thought", text, seconds: 1, live: false });
  const items = [
    thought("plan"),
    step("Bash", "a"),
    step("Bash", "b"),
    thought(" "),
    thought("found it"),
    step("Bash", "c"),
  ];
  const of = (at: number) => thoughtsOf(items, at).map((t) => t.text);
  assert.deepEqual(of(1), ["found it"]);
  assert.deepEqual(of(2), ["found it"]);
  // Nothing after the last step: the thinking that led to it.
  assert.deepEqual(of(5), ["found it"]);
  assert.deepEqual(thoughtsOf([thought("one"), thought("two"), step("Bash", "a")], 2).length, 2);
  assert.deepEqual(thoughtsOf([step("Bash", "a")], 0), []);
  // Still thinking, no text yet: that thought, not the one before the step.
  const now: WorkItem = { kind: "thought", text: "", seconds: null, live: true };
  assert.deepEqual(thoughtsOf([thought("plan"), step("Bash", "a"), now], 1), [now]);
});
