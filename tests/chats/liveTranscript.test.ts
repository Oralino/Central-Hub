import assert from "node:assert/strict";
import { test } from "node:test";
import { trimShownByLive } from "../../src/chats/liveTranscript.ts";
import type { Message, Transcript } from "../../src/chats/api.ts";
import type { LiveItem } from "../../src/chats/liveRuns.ts";

const user = (text: string): Message => ({ role: "user", text });
const asst = (text: string): Message => ({ role: "assistant", text });
const tool = (text: string): Message => ({ role: "tool", text });
const tr = (messages: Message[]) => ({ messages }) as unknown as Transcript;
const texts = (t: Transcript) => t.messages.map((m) => `${m.role}:${m.text}`);
const liveUser = (text: string): LiveItem => ({ kind: "user", text });
const worked: LiveItem = { kind: "worked", seconds: 5, summary: "" };

test("T-128: a reply whose file lacks the answer yet drops the prompt the live items show", () => {
  // Antigravity: the file has the prompt and a refused tool, the live items the whole turn.
  const t = tr([user("one"), asst("ok"), user("run ping"), tool("run_command")]);
  const live: LiveItem[] = [worked, liveUser("run ping"), { kind: "refused", tool: "run_command", detail: "ping" }];
  assert.deepEqual(texts(trimShownByLive(t, live)), ["user:one", "assistant:ok"]);
});

test("T-128: a stopped reply drops its prompt and partial answer from the history", () => {
  const t = tr([user("one"), asst("ok"), user("ping"), asst("I'll run it"), tool("ping")]);
  const live: LiveItem[] = [liveUser("ping"), { kind: "text", text: "I'll run it" }, { kind: "stopped" }];
  assert.deepEqual(texts(trimShownByLive(t, live)), ["user:one", "assistant:ok"]);
});

test("T-128: live items kept from an earlier turn cut the history before that turn", () => {
  const t = tr([user("one"), asst("ok"), user("two"), asst("2"), user("three")]);
  const live: LiveItem[] = [liveUser("two"), { kind: "text", text: "2" }, liveUser("three")];
  assert.deepEqual(texts(trimShownByLive(t, live)), ["user:one", "assistant:ok"]);
});

test("T-128: a prompt not yet in the file leaves the history whole", () => {
  const t = tr([user("one"), asst("ok")]);
  assert.deepEqual(texts(trimShownByLive(t, [liveUser("two")])), ["user:one", "assistant:ok"]);
});

test("T-128: an earlier identical prompt is never cut", () => {
  // The new "ok?" isn't in the file yet; the older one is followed by another prompt.
  const t = tr([user("ok?"), asst("yes"), user("more"), asst("sure")]);
  assert.deepEqual(texts(trimShownByLive(t, [liveUser("ok?")])), texts(t));
});

test("T-128: no live prompt (only the kept 'Worked for' line) leaves the history whole", () => {
  const t = tr([user("one"), asst("ok")]);
  assert.deepEqual(texts(trimShownByLive(t, [worked])), texts(t));
});

test("T-128: the in-flight cases the old trim handled still work", () => {
  assert.deepEqual(texts(trimShownByLive(tr([user("a"), asst("b"), user("c")]), [liveUser("c")])), [
    "user:a",
    "assistant:b",
  ]);
  assert.deepEqual(
    texts(
      trimShownByLive(tr([user("a"), asst("b"), user("c"), asst("d")]), [liveUser("c "), { kind: "text", text: "d" }]),
    ),
    ["user:a", "assistant:b"],
  );
});

test("T-128: a repeated prompt whose new copy isn't in the file keeps the previous turn", () => {
  // The previous "continue" and its answer X are in the file; the new run shows other text.
  const t = tr([user("start"), asst("A"), user("continue"), asst("X")]);
  const live: LiveItem[] = [liveUser("continue"), { kind: "text", text: "Y" }, { kind: "stopped" }];
  assert.deepEqual(texts(trimShownByLive(t, live)), texts(t));
});

test("T-128: an unread steer never anchors the cut", () => {
  // clearItems keeps unread steers; one repeats an older prompt that is in the file.
  const t = tr([user("status?"), asst("fine"), user("go"), asst("done")]);
  const live: LiveItem[] = [{ kind: "user", text: "status?", steer: { ref: 1, id: null } }];
  assert.deepEqual(texts(trimShownByLive(t, live)), texts(t));
});

test("T-208: two texts in a row match the history, which joins them with its own line breaks", () => {
  const t = tr([user("one"), asst("ok"), user("go"), asst("Waiting for it.\n\nIt has finished."), tool("run_command")]);
  const live: LiveItem[] = [
    liveUser("go"),
    { kind: "text", text: "Waiting for it." },
    { kind: "thinking", text: "", startedAt: 0, endedAt: 1 },
    { kind: "text", text: "\n\nIt has finished." },
  ];
  assert.deepEqual(texts(trimShownByLive(t, live)), ["user:one", "assistant:ok"]);
});
