// The Roster's shared team logic (T-144): who works in chats, how a state reads, and the models the
// old Subagents settings allowed.
import assert from "node:assert/strict";
import test from "node:test";
import type { AgentSpec, MemberStatus, RosterPreset } from "../../src/roster/api.ts";
import { chatHelpers, freeId, inChats, kindOf, legacyMembers, memberState } from "../../src/roster/team.ts";

const member = (id: string, over: Partial<AgentSpec> = {}): AgentSpec => ({
  id,
  role: id,
  provider: "claudeCode",
  model: "sonnet",
  effort: null,
  harness: "native",
  count: 1,
  ...over,
});
const team = (...agents: AgentSpec[]): RosterPreset => ({ id: "t", name: "T", agents, builtIn: false });
const status = (agentId: string, over: Partial<MemberStatus> = {}): MemberStatus => ({
  agentId,
  state: "ready",
  reason: null,
  inChats: true,
  paid: false,
  quotaLeft: null,
  exhausted: false,
  ...over,
});

test("billed members start off for chats, and the owner's choice wins", () => {
  assert.equal(inChats(member("a")), true);
  assert.equal(inChats(member("a", { provider: "anthropicApi" })), false);
  assert.equal(inChats(member("a", { provider: "anthropicApi", useInChats: true })), true);
  assert.equal(inChats(member("a", { useInChats: false })), false);
});

test("a role without a kind is read by whole words, like the core does", () => {
  assert.equal(kindOf(member("Easy Reviewer")), "reviewer");
  assert.equal(kindOf(member("Codex QA")), "qa");
  assert.equal(kindOf(member("Preview builder")), "writer");
  assert.equal(kindOf(member("Aqua")), "writer");
});

test("a member's state says where it works and what it costs", () => {
  const plan = member("a", { provider: "antigravity" });
  assert.deepEqual(memberState(plan, status("a", { quotaLeft: 48.6 }), true), {
    word: "Ready",
    detail: "Chats and build jobs · 49% quota left",
    tone: "ok",
  });
  assert.equal(memberState(plan, status("a"), false).detail, "Build jobs only");
  const paid = member("a", { provider: "anthropicApi" });
  assert.equal(memberState(paid, status("a"), true).detail, "Build jobs only · $ billed per use");
  assert.equal(memberState(plan, status("a", { exhausted: true }), true).word, "Out of quota");
  assert.equal(memberState(plan, status("a", { state: "notFound", reason: "why" }), true).detail, "why");
  assert.equal(memberState(plan, null, true).word, "Checking…");
});

test("the new-chat panel lists who can help and counts the rest", () => {
  const t = team(
    member("orchestrator"),
    member("ok"),
    member("off", { useInChats: false }),
    member("gone"),
    member("empty"),
  );
  const of = new Map(
    [status("ok"), status("gone", { state: "notFound" }), status("empty", { exhausted: true })].map((s) => [
      s.agentId,
      s,
    ]),
  );
  const { ready, switchedOff, broken } = chatHelpers(t, of);
  assert.deepEqual([ready.map((a) => a.id), switchedOff, broken], [["ok"], 1, 2]);
  assert.equal(chatHelpers(t, null).ready.length, 3, "nobody is called broken before the check");
  assert.deepEqual(chatHelpers(undefined, null), { ready: [], switchedOff: 0, broken: 0 });
});

test("models the old settings allowed are offered once, unless the team has them", () => {
  const t = team(member("orchestrator"), member("qa", { provider: "codex", model: "gpt-6-luna" }));
  const offered = legacyMembers(
    {
      "agy:gemini-4-hydrogen": "write",
      "codex:gpt-6-luna": "read",
      "claude:opus": "off",
      "local:strata:qwen4-35b-a3b-ud-iq4_xs": "read",
      "local:ollama:llama3.1:8b": "write",
      "strange:x": "write",
    },
    t,
  );
  assert.deepEqual(
    offered.map((a) => [a.provider, a.model, a.roleKind, a.useInChats]),
    [
      ["antigravity", "gemini-4-hydrogen", "writer", true],
      ["strata", "qwen4-35b-a3b-ud-iq4_xs", "reviewer", true],
      ["ollama", "llama3.1:8b", "writer", true],
    ],
  );
  assert.ok(offered.every((a) => /^[a-z0-9][a-z0-9_-]*$/.test(a.id)));
});

test("a taken id gets the next free number", () => {
  assert.equal(freeId("a", new Set()), "a");
  assert.equal(freeId("a", new Set(["a", "a-2"])), "a-3");
});
