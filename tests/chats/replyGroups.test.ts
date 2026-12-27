import assert from "node:assert/strict";
import { test } from "node:test";
import { foldTitle, groupReplies, hasFold, hasRichContent, type Block } from "../../src/chats/replyGroups.ts";
import type { Message } from "../../src/chats/api.ts";
import type { LiveItem } from "../../src/chats/liveRuns.ts";

type Reply = Extract<Block, { kind: "reply" }>;
const replies = (b: Block[]) => b.filter((x): x is Reply => x.kind === "reply");
const user = (text: string): Message => ({ role: "user", text });
const asst = (text: string): Message => ({ role: "assistant", text });
const think = (text: string, thoughtSeconds?: number): Message => ({ role: "thinking", text, thoughtSeconds });

test("history: several thoughts and texts in a turn fold into one row, the last text is the answer", () => {
  const blocks = groupReplies(
    [user("go"), think("a", 4), asst("first update"), think("b", 7), asst("second update"), asst("final")],
    [],
    false,
  );
  assert.deepEqual(
    blocks.map((b) => b.kind),
    ["user", "reply"],
  );
  const r = replies(blocks)[0];
  assert.deepEqual(
    r.steps.map((s) => s.kind),
    ["thought", "update", "thought", "update"],
  );
  assert.equal(r.answer?.text, "final");
  assert.equal(foldTitle(r), "Thought 11s · 2 updates");
  assert.ok(hasFold(r));
});

test("a reply with a single text has no fold", () => {
  const r = replies(groupReplies([user("hi"), asst("hello")], [], false))[0];
  assert.equal(r.steps.length, 0);
  assert.equal(r.answer?.text, "hello");
  assert.equal(hasFold(r), false);
});

test("each turn gets its own fold, and switch markers stay between turns", () => {
  const blocks = groupReplies(
    [
      user("one"),
      think("t1", 3),
      asst("a1"),
      { role: "switch", text: "Switched to Sonnet" },
      user("two"),
      think("t2", 5),
      asst("a2"),
    ],
    [],
    false,
  );
  assert.deepEqual(
    blocks.map((b) => b.kind),
    ["user", "reply", "switch", "user", "reply"],
  );
  assert.equal(replies(blocks)[0].answer?.text, "a1");
  assert.equal(foldTitle(replies(blocks)[1]), "Thought 5s");
});

test("a running reply: progress texts fold, the trailing text streams as the answer", () => {
  const items: LiveItem[] = [
    { kind: "user", text: "go" },
    { kind: "thinking", text: "hmm", startedAt: 0, endedAt: null },
  ];
  let r = replies(groupReplies([], items, true))[0];
  assert.equal(r.running, true);
  assert.equal(r.answer, null);
  assert.equal(r.steps.length, 1);
  assert.ok(hasFold(r));

  items.push({ kind: "text", text: "looking" }, { kind: "tool", tool: "Read", detail: "a.ts" });
  r = replies(groupReplies([], items, true))[0];
  assert.equal(r.answer, null);
  // The step is listed in the fold, running while it is the newest thing (T-116).
  assert.deepEqual(
    r.steps.map((s) => s.kind),
    ["thought", "update", "step"],
  );
  assert.deepEqual(r.steps[2], { kind: "step", tool: "Read", detail: "a.ts", running: true });

  items.push({ kind: "text", text: "the answer so far" });
  r = replies(groupReplies([], items, true))[0];
  assert.equal(r.answer?.text, "the answer so far");
  assert.equal(r.answer?.live, true);
});

test("just sent: an empty running reply follows the user message", () => {
  const blocks = groupReplies([], [{ kind: "user", text: "go" }], true);
  assert.equal(replies(blocks).length, 1);
  assert.equal(hasFold(replies(blocks)[0]), true);
  assert.equal(replies(groupReplies([], [{ kind: "user", text: "go" }], false)).length, 0);
});

test("a finished live reply with a worked line gets the full header", () => {
  const items: LiveItem[] = [
    { kind: "user", text: "go" },
    { kind: "thinking", text: "a", startedAt: 1000, endedAt: 6000 },
    { kind: "text", text: "update 1" },
    { kind: "tool", tool: "Bash", detail: "ls" },
    { kind: "thinking", text: "b", startedAt: 7000, endedAt: 13000 },
    { kind: "text", text: "update 2" },
    { kind: "text", text: "done" },
    { kind: "refused", tool: "Bash", detail: "rm" },
    { kind: "worked", seconds: 192, summary: "Ran 12 commands", peakMb: 351 },
  ];
  const r = replies(groupReplies([], items, false))[0];
  assert.equal(r.answer?.text, "done");
  assert.equal(r.notes.length, 1);
  assert.equal(foldTitle(r), "Worked for 3m 12s · Thought 11s · Ran 12 commands · 2 updates · peak 351 MB RAM");
});

test("the worked item kept after a history reload joins the last saved reply", () => {
  const blocks = groupReplies(
    [user("go"), think("a", 2), asst("done")],
    [{ kind: "worked", seconds: 40, summary: "Edited 1 file" }],
    false,
  );
  assert.equal(replies(blocks).length, 1);
  assert.equal(foldTitle(replies(blocks)[0]), "Worked for 40s · Thought 2s · Edited 1 file");
});

test("a worked line over a single text still shows a header row", () => {
  const r = replies(
    groupReplies([user("go"), asst("ok")], [{ kind: "worked", seconds: 12, summary: "Ran 3 commands" }], false),
  )[0];
  assert.equal(r.steps.length, 0);
  assert.ok(hasFold(r));
  assert.equal(foldTitle(r), "Worked for 12s · Ran 3 commands");
});

test("stopped and failed lines stay visible", () => {
  const r = replies(groupReplies([], [{ kind: "user", text: "go" }, { kind: "stopped" }], false))[0];
  assert.equal(r.notes.length, 1);
  assert.equal(hasFold(r), false);
});

test("a thought that started before its text is live and empty, and keeps its time once it ends (T-116)", () => {
  const live: LiveItem[] = [
    { kind: "user", text: "go" },
    { kind: "thinking", text: "", startedAt: 1_000, endedAt: null },
  ];
  const running = replies(groupReplies([], live, true))[0];
  assert.deepEqual(running.steps, [{ kind: "thought", text: "", seconds: null, live: true }]);
  assert.equal(running.answer, null);
  const ended: LiveItem[] = [
    { kind: "user", text: "go" },
    { kind: "thinking", text: "", startedAt: 1_000, endedAt: 4_000 },
    { kind: "tool", tool: "Read", detail: "a.ts" },
  ];
  const r = replies(groupReplies([], ended, true))[0];
  assert.deepEqual(r.steps, [
    { kind: "thought", text: "", seconds: 3, live: false },
    { kind: "step", tool: "Read", detail: "a.ts", running: true },
  ]);
});

test("history: tool steps stay in the fold with what they worked on, none of them running (T-116)", () => {
  const tool = (text: string, detail?: string): Message => ({ role: "tool", text, detail });
  const r = replies(
    groupReplies([user("go"), asst("reading"), tool("Read", "src/a.ts"), tool("Bash"), asst("done")], [], false),
  )[0];
  assert.deepEqual(r.steps, [
    { kind: "update", text: "reading" },
    { kind: "step", tool: "Read", detail: "src/a.ts", running: false },
    { kind: "step", tool: "Bash", detail: "", running: false },
  ]);
  assert.equal(r.answer?.text, "done");
});

test("a chart, question or picture written before another step joins the answer instead of the fold (T-121)", () => {
  const tool: Message = { role: "tool", text: "exec", detail: "cat sales.csv" };
  const chart = '```chart\n{"type":"bar","labels":["a"],"series":[{"name":"s","values":[1]}]}\n```';
  const question = '```question\n{"question":"Which?","options":["A"]}\n```';
  const r = replies(
    groupReplies(
      [user("go"), asst("checking"), tool, asst(chart), tool, asst("![Pic](a.png)"), asst(question), asst("waiting")],
      [],
      false,
    ),
  )[0];
  assert.deepEqual(
    r.steps.map((s) => s.kind),
    ["update", "step", "step"],
  );
  assert.equal(r.answer?.text, [chart, "![Pic](a.png)", question, "waiting"].join("\n\n"));
});

test("rich content: fences, a bare question line and pictures count; plain text does not", () => {
  assert.ok(hasRichContent('Pick:\n{"question":"Which?","options":["A"]}'));
  assert.ok(hasRichContent('{"options":["Bar","Line"],"question":"Which?"}'));
  assert.ok(hasRichContent('{"question":"Which?","options":["A"]} <next-prompt>Pick A</next-prompt>'));
  assert.ok(hasRichContent("```mermaid\nxychart-beta\n```"));
  assert.ok(hasRichContent('1. ```question\n   {"question":"Which?","options":["A"]}\n   ```'));
  assert.ok(hasRichContent('> - ```question\n>   {"question":"Which?","options":["A"]}\n>   ```'));
  assert.ok(hasRichContent("see ![a](b.png)"));
  assert.ok(!hasRichContent('{"question":"What is 2+2?","answer":"4"}'));
  assert.ok(!hasRichContent('{"question":"Which?","options":[]}'));
  assert.ok(!hasRichContent('I will ask about {"question": later'));
  assert.ok(!hasRichContent("```python\nprint(1)\n```"));
});

test("a title line written before the first tool step is no step of its own", () => {
  const tool: Message = { role: "tool", text: "Read", detail: "a.ts" };
  const only = replies(
    groupReplies([user("fix it"), asst("<chat-title>Fix login</chat-title>"), tool, asst("Done.")], [], false),
  )[0];
  assert.deepEqual(
    only.steps.map((s) => s.kind),
    ["step"],
  );
  const more = replies(
    groupReplies(
      [user("fix it"), asst("<chat-title>Fix login</chat-title>\nLooking."), tool, asst("Done.")],
      [],
      false,
    ),
  )[0];
  assert.deepEqual(more.steps[0], { kind: "update", text: "Looking." });
});
