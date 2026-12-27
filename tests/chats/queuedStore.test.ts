import assert from "node:assert/strict";
import { test } from "node:test";
import { createQueuedStore, type QueuedControl, type QueuedSend } from "../../src/chats/queuedStore.ts";

/** A store whose watchers are kept, so a test can act as Strata for each entry. */
function setup() {
  const watchers: { q: QueuedSend; control: QueuedControl; stopped: boolean }[] = [];
  const store = createQueuedStore((q, control) => {
    const w = { q, control, stopped: false };
    watchers.push(w);
    return () => void (w.stopped = true);
  });
  const sent: string[] = [];
  const queue = (key: string | null, text: string) => store.queue({ key, text, model: "m", go: (t) => sent.push(t) });
  return { store, watchers, sent, queue };
}

test("each chat keeps its own message, the new chat included", () => {
  const { store, watchers, queue } = setup();
  queue("a", "one");
  queue("b", "two");
  queue(null, "three");
  assert.equal(store.get("a")?.text, "one");
  assert.equal(store.get("b")?.text, "two");
  assert.equal(store.get(null)?.text, "three");
  assert.equal(store.get("a"), store.get("a"));
  assert.ok(watchers.every((w) => !w.stopped));
});

test("a send happens once and leaves the other chats waiting", () => {
  const { store, watchers, sent, queue } = setup();
  queue("a", "one");
  queue("b", "two");
  watchers[0].control.send();
  watchers[0].control.send();
  assert.deepEqual(sent, ["one"]);
  assert.equal(store.get("a"), null);
  assert.equal(store.get("b")?.text, "two");
  assert.equal(watchers[0].stopped, true);
  assert.equal(watchers[1].stopped, false);
  watchers[1].control.send();
  assert.deepEqual(sent, ["one", "two"]);
});

test("the message has left the store when go runs", () => {
  const { store, watchers } = setup();
  let seen: unknown = "not run";
  store.queue({ key: "a", text: "one", model: "m", go: () => (seen = store.get("a")) });
  watchers[0].control.send();
  assert.equal(seen, null);
});

test("a replaced entry's watcher is ignored", () => {
  const { store, watchers, sent, queue } = setup();
  queue("a", "old");
  queue("a", "new");
  assert.equal(watchers[0].stopped, true);
  assert.equal(watchers[0].control.isCurrent(), false);
  watchers[0].control.send();
  watchers[0].control.fail("late");
  assert.deepEqual(sent, []);
  assert.equal(store.get("a")?.text, "new");
  assert.equal(store.get("a")?.failed, null);
});

test("a failed message stays until retry or take, without touching another chat's", () => {
  const { store, watchers, sent, queue } = setup();
  queue("a", "one");
  queue("b", "two");
  store.fail("a", "you cancelled it");
  watchers[0].control.send();
  assert.equal(store.get("a")?.failed, "you cancelled it");
  assert.equal(store.get("b")?.failed, null);
  assert.equal(watchers[1].stopped, false);
  assert.equal(store.retry("a"), "m");
  assert.equal(store.get("a")?.failed, null);
  watchers[2].control.send();
  assert.deepEqual(sent, ["one"]);
  assert.equal(store.take("b"), "two");
  assert.equal(store.get("b"), null);
  assert.equal(watchers[1].stopped, true);
  assert.equal(store.retry("b"), null);
});

test("a watcher that sends at once is stopped, not kept", () => {
  let stopped = 0;
  const store = createQueuedStore((_q, control) => {
    control.send();
    return () => void stopped++;
  });
  const sent: string[] = [];
  store.queue({ key: "a", text: "one", model: "m", go: (t) => sent.push(t) });
  assert.deepEqual(sent, ["one"]);
  assert.equal(stopped, 1);
  assert.equal(store.get("a"), null);
});
