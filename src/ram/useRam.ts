// RAM readings shared by Usage, the chat and Jobs (T-063). The backend samples every 5 s and
// sends each sample as a "ram-sample" event; this keeps the latest one and the last hour.
import { useSyncExternalStore } from "react";
import { api } from "./client";
import type { RamNow, RamSample, Tracked } from "./api";

const HOUR_SAMPLES = 720;

let now: RamNow | null = null;
let history: RamSample[] = [];
let started = false;
const listeners = new Set<() => void>();

function notify() {
  listeners.forEach((l) => l());
}

function start() {
  if (started) return;
  started = true;
  void api.onRamSample((next) => {
    now = next;
    history = [...history, next.sample].slice(-HOUR_SAMPLES);
    notify();
  });
  void api
    .ramOverview()
    .then((o) => {
      // A sample that arrived first is newer than the overview's.
      if (!now) now = o.now;
      const known = new Set(history.map((s) => s.tMs));
      history = [...o.history.filter((s) => !known.has(s.tMs)), ...history].slice(-HOUR_SAMPLES);
      notify();
    })
    .catch(() => {});
}

function subscribe(listener: () => void) {
  start();
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

/** The latest sample, or null before the first one. */
export function useRamNow(): RamNow | null {
  return useSyncExternalStore(subscribe, () => now);
}

/** The last hour of samples, oldest first. */
export function useRamHistory(): RamSample[] {
  return useSyncExternalStore(subscribe, () => history);
}

/** A chat reply's processes, while they run and for a minute after. */
export function chatRam(n: RamNow | null, runId: string): Tracked | undefined {
  return n?.tracked.find((t) => t.kind === "chat" && t.runId === runId);
}

/** A build-job worker's processes. */
export function agentRam(n: RamNow | null, jobId: string, agentId: string): Tracked | undefined {
  return n?.tracked.find((t) => t.kind === "agent" && t.jobId === jobId && t.agentId === agentId);
}

/** The highest RAM seen for a chat reply, read when it ends (null when it had no processes). */
export function chatPeakMb(runId: string): number | null {
  start();
  const t = chatRam(now, runId);
  return t && t.peakMb > 0 ? t.peakMb : null;
}
