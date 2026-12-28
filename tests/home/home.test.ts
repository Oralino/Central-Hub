import assert from "node:assert/strict";
import { test } from "node:test";
import type { ChatSummary } from "../../src/chats/api.ts";
import type { Job } from "../../src/jobs/api.ts";
import type { NeedsYouItem } from "../../src/needsyou/api.ts";
import {
  awayJob,
  isJobChat,
  jobProgress,
  justEnded,
  lastExchange,
  plainPreview,
  recentChats,
  runningJobs,
  sameFolder,
  waitingRows,
} from "../../src/home/home.ts";

const chat = (id: string, updatedMs: number, title = id, folder: string | null = "C:\\Code\\shop"): ChatSummary => ({
  tool: "claudeCode",
  id,
  title,
  folder,
  updatedMs,
});
const job = (id: string, status: Job["status"], tasks: string[] = []) =>
  ({ id, title: id, status, tasks: tasks.map((s) => ({ status: s })) }) as unknown as Job;
const item = (id: string, since: number, more: Partial<NeedsYouItem> = {}): NeedsYouItem => ({
  id,
  kind: "blocked",
  title: id,
  reason: "why",
  since,
  target: { kind: "job", jobId: id },
  ...more,
});

test("a build job's own chats are left out, a chat's own worktree stays", () => {
  const data = "C:\\Users\\me\\AppData\\Roaming\\com.example\\worktrees";
  assert.equal(isJobChat(chat("a", 1, "x", `${data}\\hub\\job-1798151628-4\\task-2`)), true);
  assert.equal(isJobChat(chat("a", 1, "x", `${data.replaceAll("\\", "/")}/hub/job-12/task-2`)), true);
  assert.equal(isJobChat(chat("a", 1, "You are one worker in a Central job. Do only")), true);
  assert.equal(isJobChat(chat("a", 1, "You are the Central build-job orchestrator. Do not")), true);
  assert.equal(isJobChat(chat("a", 1, "You are the Central Hub build-job orchestrator. Do not")), true);
  assert.equal(isJobChat(chat("a", 1, "x", `${data}\\chats\\faster-checkout`)), false);
  assert.equal(isJobChat(chat("a", 1, "Fix job-12", "C:\\Code\\job-12")), false);
  assert.equal(isJobChat(chat("a", 1, "x", null)), false);
});

test("recent chats come newest first over folders and loose ones", () => {
  const folder = { key: "k", path: "p", name: "n", updatedMs: 0 };
  const index = {
    folders: [{ ...folder, tools: [{ tool: "claudeCode" as const, chats: [chat("old", 1), chat("new", 9)] }] }],
    loose: [chat("mid", 5), chat("w", 10, "You are one worker in a Central job.")],
  };
  assert.deepEqual(
    recentChats(index).map((c) => c.id),
    ["new", "mid", "old"],
  );
});

test("waiting: longest first", () => {
  const rows = waitingRows([item("b", 20), item("a", 10)]);
  assert.deepEqual(
    rows.map((r) => r.id),
    ["a", "b"],
  );
});

test("the one thing that waits is named after its block", () => {
  const say = (more: Partial<NeedsYouItem>) => waitingRows([item("a", 1, more)])[0].sentence;
  assert.equal(say({ kind: "approval", target: { kind: "chat" } }), "A chat is waiting for your OK");
  assert.equal(say({ blockKind: "permission" }), "A task is waiting for your OK");
  assert.equal(say({ blockKind: "qaPending" }), "A job is ready for QA");
  assert.equal(say({ blockKind: "qaPending", reason: "QA failed: npm test" }), "A job didn't pass QA");
  assert.equal(say({ blockKind: "readyToFinish" }), "A job is ready to finish");
  assert.equal(say({ blockKind: null }), "A job is waiting for you");
  assert.equal(say({ id: "ci:job-1" }), "A pull request failed its checks");
});

test("a failing pull request names its project", () => {
  const ci = item("ci:a", 1, { target: { kind: "job", jobId: "a" } });
  const jobs = [{ ...job("a", "completed"), repoPath: "C:/Code/shop/" }];
  assert.equal(waitingRows([ci], jobs)[0].sentence, "A pull request in shop failed its checks");
});

test("an unreadable pull request says it can't be read instead of claiming checks failed", () => {
  const row = item("pr-unreadable:a", 1, {
    target: { kind: "job", jobId: "a" },
    reason: "Can't read this pull request: The pull request or repository was not found on GitHub.",
  });
  const jobs = [{ ...job("a", "completed"), repoPath: "C:/Code/shop/" }];
  assert.equal(waitingRows([row], jobs)[0].sentence, "A pull request in shop can't be read");
  assert.equal(waitingRows([row], [])[0].sentence, "A pull request can't be read");
});

test("a job that waits isn't also running", () => {
  const jobs = [job("a", "running"), job("b", "running"), job("c", "completed"), job("d", "pending")];
  const waiting = waitingRows([item("a", 1)]);
  assert.deepEqual(
    runningJobs(jobs, waiting).map((j) => j.id),
    ["b", "d"],
  );
});

test("a job that ended while away is said once: not when it waits or works again", () => {
  const jobs = [job("a", "completed"), job("b", "running"), job("c", "failed")];
  const waiting = waitingRows([item("ci:a", 1, { target: { kind: "job", jobId: "a" } })]);
  assert.equal(awayJob(["gone", "b", "a", "c"], jobs, [])?.id, "a");
  assert.equal(awayJob(["b", "a", "c"], jobs, waiting)?.id, "c");
  assert.equal(awayJob(["b"], jobs, []), undefined);
});

test("progress counts merged tasks", () => {
  assert.equal(jobProgress(job("a", "running", ["done", "running", "queued"])), "1 of 3 tasks done");
  assert.equal(jobProgress(job("a", "completed", ["done"])), "1 of 1 task done");
  assert.equal(jobProgress(job("a", "running")), "planning its tasks");
});

test("where a chat stopped: the last message, and the answer only when it came after", () => {
  const u = (text: string) => ({ role: "user" as const, text });
  const a = (text: string) => ({ role: "assistant" as const, text });
  assert.deepEqual(lastExchange([u("1"), a("2"), u("3"), a("4"), { role: "tool", text: "Read" }]), {
    you: "3",
    it: "4",
  });
  assert.deepEqual(lastExchange([u("1"), a("2"), u("3"), a("  ")]), { you: "3", it: null });
  assert.deepEqual(lastExchange([]), { you: null, it: null });
});

test("a preview is plain text", () => {
  assert.equal(
    plainPreview("## Done\n\n- **Fixed** the `retry` in [api.ts](src/api.ts)\n```ts\nconst x = 1;\n```\nNext: docs"),
    "Done Fixed the retry in api.ts Next: docs",
  );
  assert.equal(plainPreview("open\n```js\nnever closed"), "open");
});

test("folders match whatever their slashes and case", () => {
  assert.equal(sameFolder("C:\\Code\\Shop\\", "c:/code/shop"), true);
  assert.equal(sameFolder("C:\\Code\\Shop", "C:\\Code\\Shop2"), false);
  assert.equal(sameFolder(null, null), false);
});

test("ended jobs: only those that were active, and never a cancelled one", () => {
  const before = new Map<string, Job["status"]>([
    ["a", "running"],
    ["b", "blocked"],
    ["c", "running"],
    ["d", "completed"],
  ]);
  const now = [
    job("a", "completed"),
    job("b", "failed"),
    job("c", "cancelled"),
    job("d", "completed"),
    job("new", "failed"),
  ];
  assert.deepEqual(justEnded(before, now), ["a", "b"]);
});
