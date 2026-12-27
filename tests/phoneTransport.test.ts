// Unit tests for the phone HTTP/SSE Tauri transport (T-188): listen/unlisten, event id skipping,
// gap reload, 428 confirmation retry with proof, 401 unpair and command error pass-through.
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  createPhoneTransport,
  type EventSourceLike,
  type PasskeyProof,
  type TauriEventMessage,
} from "../src/phone/transport.ts";

class FakeEventSource implements EventSourceLike {
  url: string;
  onmessage: ((ev: { data: string }) => void) | null = null;
  onerror: ((ev: unknown) => void) | null = null;
  readyState = 1;
  closed = false;

  constructor(url: string) {
    this.url = url;
  }

  emit(data: unknown): void {
    this.onmessage?.({ data: JSON.stringify(data) });
  }

  fail(): void {
    this.onerror?.(new Event("error"));
  }

  close(): void {
    this.closed = true;
    this.readyState = 2;
  }
}

function jsonResponse(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

test("listen and unlisten deliver { event, id, payload } and stop after unlisten", async () => {
  const sources: FakeEventSource[] = [];
  const transport = createPhoneTransport({
    createEventSource: (url) => {
      const es = new FakeEventSource(url);
      sources.push(es);
      return es;
    },
  });

  const received: TauriEventMessage[] = [];
  const cbId = transport.tauriInternals.transformCallback((msg) => {
    received.push(msg as TauriEventMessage);
  });
  const eventId = await transport.tauriInternals.invoke("plugin:event|listen", {
    event: "approval-requested",
    handler: cbId,
  });
  assert.equal(typeof eventId, "number");

  transport.connect();
  sources[0].emit({ type: "hello", boot: "b1", lastId: 5, gap: false });
  sources[0].emit({ id: 6, name: "approval-requested", payload: { id: "req-1" } });

  assert.deepEqual(received, [{ event: "approval-requested", id: eventId, payload: { id: "req-1" } }]);

  transport.eventInternals.unregisterListener("approval-requested", eventId as number);
  await transport.tauriInternals.invoke("plugin:event|unlisten", {
    event: "approval-requested",
    eventId,
  });

  sources[0].emit({ id: 7, name: "approval-requested", payload: { id: "req-2" } });
  assert.equal(received.length, 1);
  assert.equal(transport.tauriInternals.convertFileSrc("C:/a b.png"), "/phone/api/file?path=QzovYSBiLnBuZw");
});

test("skips duplicate or older event ids and dispatches gap reload", async () => {
  const sources: FakeEventSource[] = [];
  let gaps = 0;
  const transport = createPhoneTransport({
    createEventSource: (url) => {
      const es = new FakeEventSource(url);
      sources.push(es);
      return es;
    },
    onGap: () => {
      gaps += 1;
    },
  });

  const payloads: unknown[] = [];
  const cbId = transport.tauriInternals.transformCallback((msg) => {
    payloads.push((msg as TauriEventMessage).payload);
  });
  await transport.tauriInternals.invoke("plugin:event|listen", { event: "job-event", handler: cbId });

  transport.connect();
  sources[0].emit({ type: "hello", boot: "boot-a", lastId: 10, gap: false });
  sources[0].emit({ id: 9, name: "job-event", payload: "too-old" });
  sources[0].emit({ id: 10, name: "job-event", payload: "already-seen" });
  sources[0].emit({ id: 11, name: "job-event", payload: "fresh-1" });
  sources[0].emit({ id: 11, name: "job-event", payload: "duplicate-1" });

  // Reconnect on same boot without gap: server replays 12, then hello with gap: true reloads.
  transport.onVisible();
  assert.equal(sources[1].url, "/phone/api/events?boot=boot-a&since=11");
  sources[1].emit({ type: "hello", boot: "boot-a", lastId: 12, gap: false });
  sources[1].emit({ id: 12, name: "job-event", payload: "caught-up" });

  transport.onVisible();
  sources[2].emit({ type: "hello", boot: "boot-b", lastId: 2, gap: true });
  sources[2].emit({ id: 3, name: "job-event", payload: "after-restart" });

  assert.deepEqual(payloads, ["fresh-1", "caught-up", "after-restart"]);
  assert.equal(gaps, 1);
});

test("428 triggers confirm handler and retries once with proof", async () => {
  const calls: Record<string, unknown>[] = [];
  const proof: PasskeyProof = {
    challenge: "ch-123",
    id: "cred-1",
    clientData: "cd",
    authData: "ad",
    signature: "sig",
  };

  const transport = createPhoneTransport({
    fetchFn: async (_url, init) => {
      const body = JSON.parse(String(init?.body ?? "{}")) as Record<string, unknown>;
      calls.push(body);
      if (calls.length === 1) {
        return jsonResponse(428, { confirm: { challenge: "ch-123", credentialId: "cred-1" } });
      }
      return jsonResponse(200, { result: { ok: true } });
    },
  });

  let askedChallenge = "";
  transport.setConfirmHandler(async (req) => {
    askedChallenge = req.confirm?.challenge ?? "";
    return proof;
  });

  const result = await transport.tauriInternals.invoke("cancel_job", { jobId: "job-1" });
  assert.deepEqual(result, { ok: true });
  assert.equal(askedChallenge, "ch-123");
  assert.equal(calls.length, 2);
  assert.equal(calls[0].proof, undefined);
  assert.deepEqual(calls[1], { cmd: "cancel_job", args: { jobId: "job-1" }, proof });
});

test("passes command error values through verbatim and marks unpaired on 401", async () => {
  let unpairedCount = 0;
  let nextResponse = jsonResponse(400, { error: { code: "E_BUSY", detail: "Job is locked" } });

  const transport = createPhoneTransport({
    fetchFn: async () => nextResponse,
    onUnpaired: () => {
      unpairedCount += 1;
    },
  });

  await assert.rejects(
    () => transport.tauriInternals.invoke("cancel_job", { jobId: "j1" }),
    (err: unknown) => {
      assert.deepEqual(err, { code: "E_BUSY", detail: "Job is locked" });
      return true;
    },
  );

  nextResponse = jsonResponse(400, { error: "Plain error text" });
  await assert.rejects(
    () => transport.tauriInternals.invoke("cancel_job", { jobId: "j2" }),
    (err: unknown) => err === "Plain error text",
  );

  nextResponse = jsonResponse(401, { error: "Not paired" });
  await assert.rejects(
    () => transport.tauriInternals.invoke("list_jobs", {}),
    (err: unknown) => err === "Not paired",
  );
  assert.equal(unpairedCount, 1);
});

test("reopens EventSource after 25 s of silence and backs off on errors", () => {
  let clock = 1_000;
  const sources: FakeEventSource[] = [];
  const scheduled: { delay: number; fn: () => void }[] = [];
  const onlineStates: boolean[] = [];

  const transport = createPhoneTransport({
    now: () => clock,
    createEventSource: (url) => {
      const es = new FakeEventSource(url);
      sources.push(es);
      return es;
    },
    setTimer: (fn, ms) => {
      scheduled.push({ delay: ms, fn });
      return scheduled.length as unknown as ReturnType<typeof setTimeout>;
    },
    clearTimer: () => {},
    onOnline: (v) => onlineStates.push(v),
    silenceMs: 25_000,
    baseBackoffMs: 1_000,
    maxBackoffMs: 4_000,
  });

  transport.connect();
  sources[0].emit({ type: "hello", boot: "b1", lastId: 1, gap: false });
  assert.deepEqual(onlineStates, [true]);

  clock += 24_999;
  transport.checkSilence();
  assert.equal(sources.length, 1);

  clock += 1;
  transport.checkSilence();
  assert.equal(sources.length, 2);
  assert.equal(sources[0].closed, true);

  sources[1].fail();
  assert.equal(scheduled[0].delay, 1_000);
  scheduled[0].fn();
  sources[2].fail();
  assert.equal(scheduled[1].delay, 2_000);
  scheduled[1].fn();
  sources[3].fail();
  assert.equal(scheduled[2].delay, 4_000);
  assert.deepEqual(onlineStates, [true, false]);
});

test("bytes go out as base64url with their headers, and raw answers come back as bytes", async () => {
  let sent: Record<string, unknown> = {};
  const transport = createPhoneTransport({
    fetchFn: (async (_url: string, init: RequestInit) => {
      sent = JSON.parse(String(init.body)) as Record<string, unknown>;
      return new Response(JSON.stringify({ raw: "AQL_" }), { status: 200 });
    }) as typeof fetch,
  });
  const answer = await transport.tauriInternals.invoke("save_chat_attachment", new Uint8Array([1, 2, 255]), {
    headers: { "x-name": "a.png" },
  });
  assert.deepEqual(sent, { cmd: "save_chat_attachment", args: {}, raw: "AQL_", headers: { "x-name": "a.png" } });
  assert.deepEqual([...new Uint8Array(answer as ArrayBuffer)], [1, 2, 255]);
});

test("an unreachable PC is said in words, as a string like every command error", async () => {
  const transport = createPhoneTransport({
    fetchFn: (() => Promise.reject(new TypeError("Failed to fetch"))) as typeof fetch,
  });
  await assert.rejects(transport.tauriInternals.invoke("list_chats"), (e) => typeof e === "string" && /reach/.test(e));
});
