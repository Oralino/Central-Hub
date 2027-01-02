// Approval requests the UI shows (T-065): the pending queue, oldest first, and the recent
// timeouts each chat lists. Fed once from the core's `approval-*` events; read by
// ApprovalHost and ChatView through `useApprovals`.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import type { ApprovalAnswer, ApprovalRequest, ApprovalResolved } from "./api";
import { chatSwitchedToAuto } from "../chats/liveRuns";
import { MOCK_STATES, mockState, type MockState } from "./devMock";

/** A request nobody answered in time. `devRetryBlocked` is set only by dev mocks, to show the
 * chat's "Retry" button as unavailable with that reason. */
export type TimedOutItem = ApprovalResolved & { devRetryBlocked?: string };

/** A question card that is done (T-089): kept so the chat still shows what was asked and answered. */
export interface QuestionRecord {
  request: ApprovalRequest;
  /** Question text to the answer given; null when it was skipped or nobody answered in time. */
  answers: Record<string, string> | null;
  outcome: "answered" | "skipped" | "timedOut";
}

/** A permission request the owner answered from its card in the chat: kept as a quiet line. */
export interface DecisionRecord {
  request: ApprovalRequest;
  outcome: "allowedOnce" | "allowedRule" | "allowedAuto" | "denied" | "planApproved" | "planKept";
  /** The note sent with a denial or a "keep planning". */
  note: string | null;
  /** When it was answered (ms), so a later run does not show it again. */
  at: number;
}

export interface ApprovalsSnapshot {
  pending: ApprovalRequest[];
  /** Requests nobody answered in time, newest last (kept for the chat's "Denied (no answer)" line). */
  timedOut: TimedOutItem[];
  /** Questions the owner answered or skipped, oldest first. */
  questions: QuestionRecord[];
  /** Permission requests answered from their chat card, oldest first. */
  decisions: DecisionRecord[];
}

const MAX_TIMED_OUT = 20;
const MAX_QUESTIONS = 20;
const MAX_DECISIONS = 30;

let snapshot: ApprovalsSnapshot = { pending: [], timedOut: [], questions: [], decisions: [] };
const listeners = new Set<() => void>();
let started = false;
/** The Claude Code chat in view, for dev mocks that should open as the modal. */
let chatInView: string | null = null;

function set(next: ApprovalsSnapshot) {
  snapshot = next;
  listeners.forEach((l) => l());
}

/** Requests that ended. The core can answer one (a switch to Auto answers several at once) before its
 * "requested" event is out, and that late event must not bring it back (T-209). */
const ended = new Set<string>();

function add(r: ApprovalRequest) {
  if (ended.has(r.id) || snapshot.pending.some((p) => p.id === r.id)) return;
  set({ ...snapshot, pending: [...snapshot.pending, r].sort((a, b) => a.createdAtMs - b.createdAtMs) });
}

function resolve(r: TimedOutItem) {
  // Mocks reuse their ids.
  if (!r.request.id.startsWith("mock-")) ended.add(r.request.id);
  const pending = snapshot.pending.filter((p) => p.id !== r.request.id);
  // A question that ends without an answer from its card (timeout) is recorded as a question
  // line, not as a denied tool request.
  if (r.request.kind === "question") {
    const done = snapshot.questions.some((q) => q.request.id === r.request.id);
    const questions =
      done || r.outcome === "cancelled" || r.outcome === "allowed"
        ? snapshot.questions
        : [
            ...snapshot.questions,
            { request: r.request, answers: null, outcome: r.outcome === "timedOut" ? "timedOut" : "skipped" } as const,
          ].slice(-MAX_QUESTIONS);
    set({ ...snapshot, pending, questions });
    return;
  }
  const timedOut = r.outcome === "timedOut" ? [...snapshot.timedOut, r].slice(-MAX_TIMED_OUT) : snapshot.timedOut;
  set({ ...snapshot, pending, timedOut });
}

function start() {
  if (started) return;
  started = true;
  void api.onApprovalRequested(add);
  void api.onApprovalResolved(resolve);
  // Requests made before the window loaded (or while it reloaded).
  api
    .listApprovals()
    .then((list) => list.forEach(add))
    .catch(() => {});
  if (import.meta.env.DEV) installDevHook();
}

function subscribe(listener: () => void) {
  start();
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function useApprovals(): ApprovalsSnapshot {
  return useSyncExternalStore(subscribe, () => snapshot);
}

/** Sends the owner's answer. Dev mocks are answered here and never reach the core. */
export async function answer(request: ApprovalRequest, a: ApprovalAnswer): Promise<void> {
  if (!request.id.startsWith("mock-")) await api.answerApproval(request.id, a);
  if (request.kind === "question") {
    // Recorded before the core's `resolved` event arrives, which then finds it done.
    const record: QuestionRecord =
      a.kind === "question"
        ? { request, answers: a.answers, outcome: "answered" }
        : { request, answers: null, outcome: "skipped" };
    set({
      ...snapshot,
      pending: snapshot.pending.filter((p) => p.id !== request.id),
      questions: [...snapshot.questions.filter((q) => q.request.id !== request.id), record].slice(-MAX_QUESTIONS),
    });
    return;
  }
  // The other cards of that run no longer offer the switch it just made.
  if (a.kind === "allowSwitchAuto" && request.source.kind === "chat") {
    const { chatId } = request.source;
    const sameRun = (r: ApprovalRequest) =>
      r.source.kind === "chat" && r.source.chatId === chatId && r.asker === request.asker && r.cwd === request.cwd;
    set({ ...snapshot, pending: snapshot.pending.map((r) => (sameRun(r) ? { ...r, canSwitchAuto: false } : r)) });
  }
  // A subagent's card moves only that subagent, so its chat keeps its mode (T-209).
  if (a.kind === "allowSwitchAuto" && request.source.kind === "chat" && request.source.chatId && !request.asker)
    chatSwitchedToAuto({
      tool: request.agent === "Antigravity" ? "antigravity" : request.agent === "Grok" ? "grok" : "claudeCode",
      id: request.source.chatId,
    });
  if (request.source.kind === "chat") {
    const plan = request.kind === "plan";
    const outcome: DecisionRecord["outcome"] =
      a.kind === "deny"
        ? plan
          ? "planKept"
          : "denied"
        : plan
          ? "planApproved"
          : a.kind === "allowAlways"
            ? "allowedRule"
            : a.kind === "allowSwitchAuto"
              ? "allowedAuto"
              : "allowedOnce";
    const record: DecisionRecord = {
      request,
      outcome,
      note: a.kind === "deny" ? (a.reason ?? null) : null,
      at: Date.now(),
    };
    set({
      ...snapshot,
      decisions: [...snapshot.decisions.filter((d) => d.request.id !== request.id), record].slice(-MAX_DECISIONS),
    });
  }
  if (request.id.startsWith("mock-")) resolve({ request, outcome: a.kind === "deny" ? "denied" : "allowed" });
}

/** A new chat just got its id: the question lines it was asked belong to it now. */
export function adoptQuestions(chatId: string) {
  const adopt = (r: ApprovalRequest): ApprovalRequest =>
    r.source.kind === "chat" && r.source.chatId === null ? { ...r, source: { ...r.source, chatId } } : r;
  set({
    ...snapshot,
    pending: snapshot.pending.map(adopt),
    decisions: snapshot.decisions.map((d) => ({ ...d, request: adopt(d.request) })),
    questions: snapshot.questions.map((q) =>
      q.request.source.kind === "chat" && q.request.source.chatId === null
        ? { ...q, request: { ...q.request, source: { ...q.request.source, chatId } } }
        : q,
    ),
  });
}

/** Drops the question lines of a chat that never got an id (a new-chat screen with nothing started). */
export function forgetUnscopedQuestions() {
  const questions = snapshot.questions.filter(
    (q) => !(q.request.source.kind === "chat" && q.request.source.chatId === null),
  );
  const decisions = snapshot.decisions.filter(
    (d) => !(d.request.source.kind === "chat" && d.request.source.chatId === null),
  );
  if (questions.length !== snapshot.questions.length || decisions.length !== snapshot.decisions.length)
    set({ ...snapshot, questions, decisions });
}

/** Tells dev mocks which chat is in view. Called by ApprovalHost. */
export function setChatInView(id: string | null) {
  chatInView = id;
}

/** Drops a timed-out line once the owner has seen and dismissed it. */
export function dismissTimedOut(id: string) {
  set({ ...snapshot, timedOut: snapshot.timedOut.filter((t) => t.request.id !== id) });
}

function showMock(state: MockState) {
  const { requests, resolved } = mockState(state, chatInView);
  requests.forEach(add);
  if (resolved) resolve(resolved);
}

// `window.__hubApprovals.show("a")` and `?approvals=a,c` or `?approval=a` (dev builds only).
function installDevHook() {
  const hook = {
    states: MOCK_STATES,
    show: (state: MockState) => showMock(state),
    clear: () =>
      set({
        pending: snapshot.pending.filter((p) => !p.id.startsWith("mock-")),
        timedOut: snapshot.timedOut.filter((t) => !t.request.id.startsWith("mock-")),
        questions: snapshot.questions.filter((q) => !q.request.id.startsWith("mock-")),
        decisions: snapshot.decisions.filter((d) => !d.request.id.startsWith("mock-")),
      }),
  };
  (window as unknown as { __hubApprovals?: typeof hook }).__hubApprovals = hook;
  const params = new URLSearchParams(window.location.search);
  const wanted = params.get("approvals") ?? params.get("approval");
  if (wanted) {
    // After the first render, so the host has reported the chat in view.
    setTimeout(() => {
      wanted
        .split(",")
        .map((s) => s.trim())
        .filter((s): s is MockState => (MOCK_STATES as readonly string[]).includes(s))
        .forEach(showMock);
    }, 500);
  }
}
