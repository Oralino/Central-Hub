// Approval requests the UI shows (T-065): the pending queue, oldest first, and the recent
// timeouts each chat lists. Fed once from the core's `approval-*` events; read by
// ApprovalHost and ChatView through `useApprovals`.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import type { ApprovalAnswer, ApprovalRequest, ApprovalResolved } from "./api";
import { MOCK_STATES, mockState, type MockState } from "./devMock";

/** A request nobody answered in time. `devRetryBlocked` is set only by dev mocks, to show the
 * chat's "Retry" button as unavailable with that reason. */
export type TimedOutItem = ApprovalResolved & { devRetryBlocked?: string };

export interface ApprovalsSnapshot {
  pending: ApprovalRequest[];
  /** Requests nobody answered in time, newest last (kept for the chat's "Denied (no answer)" line). */
  timedOut: TimedOutItem[];
}

const MAX_TIMED_OUT = 20;

let snapshot: ApprovalsSnapshot = { pending: [], timedOut: [] };
const listeners = new Set<() => void>();
let started = false;
/** The Claude Code chat in view, for dev mocks that should open as the modal. */
let chatInView: string | null = null;

function set(next: ApprovalsSnapshot) {
  snapshot = next;
  listeners.forEach((l) => l());
}

function add(r: ApprovalRequest) {
  if (snapshot.pending.some((p) => p.id === r.id)) return;
  set({ ...snapshot, pending: [...snapshot.pending, r].sort((a, b) => a.createdAtMs - b.createdAtMs) });
}

function resolve(r: TimedOutItem) {
  const pending = snapshot.pending.filter((p) => p.id !== r.request.id);
  const timedOut = r.outcome === "timedOut" ? [...snapshot.timedOut, r].slice(-MAX_TIMED_OUT) : snapshot.timedOut;
  set({ pending, timedOut });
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
  if (request.id.startsWith("mock-")) {
    resolve({ request, outcome: a.kind === "deny" ? "denied" : "allowed" });
    return;
  }
  await api.answerApproval(request.id, a);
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
