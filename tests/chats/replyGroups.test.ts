import assert from "node:assert/strict";
import { test } from "node:test";
import { answerIndex, groupReplies, type Block, type ReplyPart } from "../../src/chats/replyGroups.ts";
import type { Message } from "../../src/chats/api.ts";
import type { LiveItem } from "../../src/chats/liveRuns.ts";

type Reply = Extract<Block, { kind: "reply" }>;
const replies = (b: Block[]) => b.filter((x): x is Reply => x.kind === "reply");
const user = (text: string): Message => ({ role: "user", text });
const asst = (text: string, modelLabel?: string): Message => ({ role: "assistant", text, modelLabel });
const think = (text: string, thoughtSeconds?: number): Message => ({ role: "thinking", text, thoughtSeconds });
const toolMsg = (text: string, detail?: string, extra?: Pick<Message, "denied" | "failed">): Message => ({
  role: "tool",
  text,
  detail,
  ...extra,
});

test("history: turns and switch markers stay separated, parts keep the order they came", () => {
  const blocks = groupReplies(
    [
      user("one"),
      think("t1", 3),
      asst("first update"),
      toolMsg("Read", "a.ts"),
      asst("a1", "Sonnet"),
      { role: "switch", text: "Switched to Opus" },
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
  const [r1, r2] = replies(blocks);
  assert.deepEqual(r1.parts, [
    { kind: "work", items: [{ kind: "thought", text: "t1", seconds: 3, live: false }] },
    { kind: "text", text: "first update", modelLabel: undefined, live: false },
    { kind: "work", items: [{ kind: "step", tool: "Read", detail: "a.ts", running: false }] },
    { kind: "text", text: "a1", modelLabel: "Sonnet", live: false },
  ]);
  assert.equal(answerIndex(r1), 3);
  assert.deepEqual(r2.parts, [
    { kind: "work", items: [{ kind: "thought", text: "t2", seconds: 5, live: false }] },
    { kind: "text", text: "a2", modelLabel: undefined, live: false },
  ]);
  assert.equal(answerIndex(r2), 1);
});

test("a text keeps the same index and content in parts when tool steps follow while running", () => {
  const incoming: LiveItem[] = [
    { kind: "thinking", text: "planning", startedAt: 0, endedAt: 2_000 },
    { kind: "text", text: "Checking the files first." },
    { kind: "tool", tool: "Read", detail: "src/a.ts" },
    { kind: "tool", tool: "Bash", detail: "npm test" },
    { kind: "text", text: "Found the failure, fixing it." },
    { kind: "thinking", text: "editing", startedAt: 4_000, endedAt: 6_000 },
    { kind: "tool", tool: "Edit", detail: "src/a.ts" },
    { kind: "text", text: "All tests pass now." },
  ];

  const items: LiveItem[] = [{ kind: "user", text: "fix it" }];
  const seenTexts: { index: number; text: string }[] = [];

  for (const next of incoming) {
    items.push(next);
    const r = replies(groupReplies([], items, true))[0];
    for (const prev of seenTexts) {
      const part = r.parts[prev.index];
      assert.equal(part?.kind, "text");
      assert.equal(part.text, prev.text);
    }
    if (next.kind === "text") {
      const idx = r.parts.length - 1;
      const newest = r.parts[idx];
      assert.equal(newest?.kind, "text");
      assert.equal(newest.text, next.text);
      seenTexts.push({ index: idx, text: next.text });
    }
  }

  // After the reply finishes, every text still holds its same index and content.
  const done = replies(groupReplies([], items, false))[0];
  for (const prev of seenTexts) {
    const part = done.parts[prev.index];
    assert.equal(part?.kind, "text");
    assert.equal(part.text, prev.text);
    assert.equal(part.live, false);
  }
  assert.deepEqual(
    done.parts.map((p) => p.kind),
    ["work", "text", "work", "text", "work", "text"],
  );
});

test("consecutive steps and thoughts join one work part; text splits them", () => {
  const r = replies(
    groupReplies(
      [
        user("go"),
        think("t1", 2),
        toolMsg("Read", "a.ts"),
        think("t2", 3),
        toolMsg("Edit", "a.ts"),
        asst("updated a.ts"),
        toolMsg("Bash", "npm test"),
        think("t3", 1),
        asst("done"),
      ],
      [],
      false,
    ),
  )[0];
  assert.deepEqual(
    r.parts.map((p) => p.kind),
    ["work", "text", "work", "text"],
  );
  const firstWork = r.parts[0] as Extract<ReplyPart, { kind: "work" }>;
  const secondWork = r.parts[2] as Extract<ReplyPart, { kind: "work" }>;
  assert.deepEqual(
    firstWork.items.map((i) => i.kind),
    ["thought", "step", "thought", "step"],
  );
  assert.deepEqual(
    secondWork.items.map((i) => i.kind),
    ["step", "thought"],
  );
});

test("just sent: an empty running reply follows the user message", () => {
  const running = replies(groupReplies([], [{ kind: "user", text: "go" }], true));
  assert.equal(running.length, 1);
  assert.deepEqual(running[0].parts, []);
  assert.equal(running[0].running, true);
  assert.equal(answerIndex(running[0]), -1);
  assert.equal(replies(groupReplies([], [{ kind: "user", text: "go" }], false)).length, 0);
});

test("the worked item kept after a history reload joins the last saved reply", () => {
  const blocks = groupReplies(
    [user("go"), think("a", 2), asst("done")],
    [{ kind: "worked", seconds: 40, peakMb: 351 }],
    false,
  );
  assert.equal(replies(blocks).length, 1);
  const r = replies(blocks)[0];
  assert.deepEqual(r.worked, { seconds: 40, peakMb: 351 });
  assert.equal(answerIndex(r), 1);
});

test("each kept time goes under the reply it timed, and a quick reply shows none", () => {
  const at = (text: string, atMs: number) => ({ ...user(text), atMs });
  const seconds = (blocks: Block[]) => replies(blocks).map((r) => r.worked?.seconds ?? null);
  const kept: LiveItem[] = [
    { kind: "worked", seconds: 28, at: 1_900 },
    { kind: "worked", seconds: 2, at: 2_900, quick: true },
  ];
  const saved = [at("long", 1_000), asst("a"), at("short", 2_000), asst("b")];
  assert.deepEqual(seconds(groupReplies(saved, kept, false)), [28, null]);
  // The next message is on its way: the times stay where they are.
  const next: LiveItem[] = [...kept, { kind: "user", text: "go", atMs: 3_000 }, { kind: "text", text: "c" }];
  assert.deepEqual(seconds(groupReplies(saved, next, true)), [28, null, null]);
  // A time whose reply is above what is loaded goes nowhere.
  assert.deepEqual(seconds(groupReplies(saved.slice(2), kept.slice(0, 1), false)), [null]);
  // Without send times only the newest can be placed.
  const untimed = [user("long"), asst("a"), user("short"), asst("b")];
  assert.deepEqual(seconds(groupReplies(untimed, kept, false)), [null, null]);
  assert.deepEqual(seconds(groupReplies(untimed, kept.slice(0, 1), false)), [null, 28]);
});

test("notes stay visible on the reply", () => {
  const stopped = replies(groupReplies([], [{ kind: "user", text: "go" }, { kind: "stopped" }], false))[0];
  assert.deepEqual(stopped.notes, [{ kind: "stopped" }]);
  assert.deepEqual(stopped.parts, []);

  const mixed = replies(
    groupReplies(
      [],
      [
        { kind: "user", text: "go" },
        { kind: "tool", tool: "Bash", detail: "rm" },
        { kind: "refused", tool: "Bash", detail: "rm" },
        { kind: "notice", text: "Cost warning" },
        { kind: "failed", error: "boom" },
      ],
      false,
    ),
  )[0];
  assert.deepEqual(
    mixed.notes.map((n) => n.kind),
    ["refused", "notice", "failed"],
  );
});

test("a hidden title line is no part of its own, while text beside it stays", () => {
  const only = replies(
    groupReplies(
      [user("fix it"), asst("<chat-title>Fix login</chat-title>"), toolMsg("Read", "a.ts"), asst("Done.")],
      [],
      false,
    ),
  )[0];
  assert.deepEqual(
    only.parts.map((p) => p.kind),
    ["work", "text"],
  );

  const more = replies(
    groupReplies(
      [user("fix it"), asst("<chat-title>Fix login</chat-title>\nLooking."), toolMsg("Read", "a.ts"), asst("Done.")],
      [],
      false,
    ),
  )[0];
  assert.deepEqual(
    more.parts.map((p) => p.kind),
    ["text", "work", "text"],
  );
  assert.equal(
    (more.parts[0] as Extract<ReplyPart, { kind: "text" }>).text,
    "<chat-title>Fix login</chat-title>\nLooking.",
  );
});

test("a live empty thought is kept while open, and an ended empty thought is left out", () => {
  const open = replies(
    groupReplies(
      [],
      [
        { kind: "user", text: "go" },
        { kind: "thinking", text: "", startedAt: 1_000, endedAt: null },
      ],
      true,
    ),
  )[0];
  assert.deepEqual(open.parts, [{ kind: "work", items: [{ kind: "thought", text: "", seconds: null, live: true }] }]);

  const endedLive = replies(
    groupReplies(
      [],
      [
        { kind: "user", text: "go" },
        { kind: "thinking", text: "   ", startedAt: 1_000, endedAt: 4_000 },
        { kind: "tool", tool: "Read", detail: "a.ts" },
      ],
      true,
    ),
  )[0];
  assert.deepEqual(endedLive.parts, [
    { kind: "work", items: [{ kind: "step", tool: "Read", detail: "a.ts", running: true }] },
  ]);

  const endedHistory = replies(groupReplies([user("go"), think(""), think("  ", 3), asst("ok")], [], false))[0];
  assert.deepEqual(endedHistory.parts, [{ kind: "text", text: "ok", modelLabel: undefined, live: false }]);
});

test("running is true only on the newest step of a running reply", () => {
  const twoSteps: LiveItem[] = [
    { kind: "user", text: "go" },
    { kind: "tool", tool: "Read", detail: "a.ts" },
    { kind: "tool", tool: "Bash", detail: "npm test" },
  ];
  const runningStep = replies(groupReplies([], twoSteps, true))[0];
  const work = runningStep.parts[0] as Extract<ReplyPart, { kind: "work" }>;
  assert.deepEqual(work.items, [
    { kind: "step", tool: "Read", detail: "a.ts", running: false },
    { kind: "step", tool: "Bash", detail: "npm test", running: true },
  ]);

  // Once text follows, no step is running.
  const withText = replies(groupReplies([], [...twoSteps, { kind: "text", text: "almost" }], true))[0];
  const workBeforeText = withText.parts[0] as Extract<ReplyPart, { kind: "work" }>;
  assert.ok(workBeforeText.items.every((i) => i.kind === "step" && !i.running));

  // When the reply is not running, even a trailing step has running: false.
  const finishedOnStep = replies(groupReplies([], twoSteps, false))[0];
  const doneWork = finishedOnStep.parts[0] as Extract<ReplyPart, { kind: "work" }>;
  assert.ok(doneWork.items.every((i) => i.kind === "step" && !i.running));

  // History steps are never running.
  const hist = replies(groupReplies([user("go"), toolMsg("Read", "a.ts"), toolMsg("Bash")], [], false))[0];
  const histWork = hist.parts[0] as Extract<ReplyPart, { kind: "work" }>;
  assert.deepEqual(histWork.items, [
    { kind: "step", tool: "Read", detail: "a.ts", running: false },
    { kind: "step", tool: "Bash", detail: "", running: false },
  ]);
});

test("failed and denied are carried from history and from live items", () => {
  const hist = replies(
    groupReplies(
      [
        user("go"),
        toolMsg("Bash", "npm test", { failed: "exit 1\nboom" }),
        toolMsg("Bash", "rm -rf /", { denied: true }),
        toolMsg("Read", "a.ts"),
      ],
      [],
      false,
    ),
  )[0];
  assert.deepEqual(hist.parts, [
    {
      kind: "work",
      items: [
        { kind: "step", tool: "Bash", detail: "npm test", running: false, failed: "exit 1\nboom" },
        { kind: "step", tool: "Bash", detail: "rm -rf /", running: false, denied: true },
        { kind: "step", tool: "Read", detail: "a.ts", running: false },
      ],
    },
  ]);

  const live = replies(
    groupReplies(
      [],
      [
        { kind: "user", text: "go" },
        { kind: "tool", tool: "Bash", detail: "cargo test", failed: "exit 101" },
        { kind: "tool", tool: "Edit", detail: ".env", denied: true },
      ],
      false,
    ),
  )[0];
  assert.deepEqual(live.parts, [
    {
      kind: "work",
      items: [
        { kind: "step", tool: "Bash", detail: "cargo test", running: false, failed: "exit 101" },
        { kind: "step", tool: "Edit", detail: ".env", running: false, denied: true },
      ],
    },
  ]);
});

test("answerIndex is -1 while running or when ending on work, else the last part", () => {
  const runningText = replies(
    groupReplies(
      [],
      [
        { kind: "user", text: "go" },
        { kind: "text", text: "streaming" },
      ],
      true,
    ),
  )[0];
  assert.equal(answerIndex(runningText), -1);

  const runningWork = replies(
    groupReplies(
      [],
      [
        { kind: "user", text: "go" },
        { kind: "tool", tool: "Read", detail: "a.ts" },
      ],
      true,
    ),
  )[0];
  assert.equal(answerIndex(runningWork), -1);

  const endedOnWork = replies(groupReplies([user("go"), asst("looking"), toolMsg("Read", "a.ts")], [], false))[0];
  assert.equal(answerIndex(endedOnWork), -1);

  const singleText = replies(groupReplies([user("hi"), asst("hello")], [], false))[0];
  assert.equal(answerIndex(singleText), 0);

  const endedOnText = replies(
    groupReplies([user("go"), toolMsg("Read", "a.ts"), asst("mid"), toolMsg("Edit", "a.ts"), asst("final")], [], false),
  )[0];
  assert.equal(answerIndex(endedOnText), 3);
});

test("two texts in a row are one message, live as in the saved history", () => {
  const live = groupReplies(
    [],
    [
      { kind: "user", text: "go" },
      { kind: "text", text: "Waiting for it." },
      { kind: "thinking", text: "", startedAt: 0, endedAt: 1 },
      { kind: "text", text: "\n\nIt has finished." },
    ],
    false,
  );
  const saved = groupReplies([user("go"), asst("Waiting for it.\n\nIt has finished.")], [], false);
  const shown = (b: Block[]) => replies(b)[0].parts.map((p) => (p.kind === "text" ? p.text : p.kind));
  assert.deepEqual(shown(live), ["Waiting for it.\n\nIt has finished."]);
  assert.deepEqual(shown(live), shown(saved));
});
