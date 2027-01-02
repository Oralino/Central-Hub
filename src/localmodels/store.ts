// Shared poller and snapshot store for local models in memory (T-232). Keeps one 2 s poll across
// all subscribers, pauses while the window is hidden, refreshes on Strata events, and filters
// dismissed failures until they fail again. Used by ModelsButton and SubagentList.
import { useSyncExternalStore } from "react";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api as strataApi } from "../strata/client";
import { STRATA_CHANGED_EVENT } from "../system/localLoad";
import type { LocalModels, LocalModelStatus } from "./api";
import { api } from "./client";

const POLL_MS = 2000;

const listeners = new Set<() => void>();
const dismissed = new Set<string>();
let raw: LocalModels | null = null;
let rawJson = "";
let snapshot: LocalModels | null = null;
let snapshotJson = "";
let timer: number | null = null;
let inFlight: Promise<void> | null = null;
let pendingRefresh = false;
let stopWatchers: (() => void) | null = null;

const failureKey = (m: LocalModelStatus) => `${m.source}\0${m.model}\0${m.sinceMs ?? "none"}`;
const isVisible = () => typeof document === "undefined" || document.visibilityState === "visible";
const emit = () => {
  listeners.forEach((l) => l());
};

/** Recomputes the filtered snapshot from `raw` and `dismissed`, notifying only when JSON changes. */
function rebuildSnapshot() {
  if (!raw) return;
  const models = raw.models.filter((m) => !(m.state === "failed" && dismissed.has(failureKey(m))));
  const next: LocalModels = { available: raw.available, models };
  const nextJson = JSON.stringify(next);
  if (nextJson === snapshotJson) return;
  snapshot = next;
  snapshotJson = nextJson;
  emit();
}

/** Stores a fresh poll response and rebuilds the snapshot only if the response changed. */
function applyRaw(next: LocalModels) {
  const nextJson = JSON.stringify(next);
  if (nextJson === rawJson) return;
  raw = next;
  rawJson = nextJson;
  rebuildSnapshot();
}

/** Runs `localModels` without overlapping calls; when `queueIfBusy` is set, queues one follow-up. */
function poll(queueIfBusy: boolean): Promise<void> {
  if (inFlight) {
    if (!queueIfBusy) return inFlight;
    pendingRefresh = true;
    return inFlight.then(() => inFlight ?? Promise.resolve());
  }
  const run = api
    .localModels()
    .then(applyRaw, () => undefined)
    .finally(() => {
      inFlight = null;
      if (pendingRefresh) {
        pendingRefresh = false;
        void poll(false);
      }
    });
  inFlight = run;
  return run;
}

/** Keeps the 2 s interval running only while subscribed and visible. */
function syncTimer() {
  const shouldPoll = listeners.size > 0 && isVisible();
  if (shouldPoll && timer === null) {
    timer = window.setInterval(() => {
      void poll(false);
    }, POLL_MS);
  } else if (!shouldPoll && timer !== null) {
    window.clearInterval(timer);
    timer = null;
  }
}

/** Attaches visibility, window and Tauri Strata event listeners once for all active subscribers. */
function startWatching() {
  if (stopWatchers) return;
  let active = true;
  const unlisteners: UnlistenFn[] = [];
  const onEvent = () => {
    void poll(true);
  };
  const onVisibility = () => {
    syncTimer();
    if (isVisible()) void poll(true);
  };
  const attach = (p: Promise<UnlistenFn>) => {
    void p.then(
      (stop) => {
        if (active) unlisteners.push(stop);
        else stop();
      },
      () => undefined,
    );
  };
  document.addEventListener("visibilitychange", onVisibility);
  window.addEventListener(STRATA_CHANGED_EVENT, onEvent);
  attach(strataApi.onStrataRun(onEvent));
  attach(strataApi.onStrataAsks(onEvent));
  stopWatchers = () => {
    active = false;
    document.removeEventListener("visibilitychange", onVisibility);
    window.removeEventListener(STRATA_CHANGED_EVENT, onEvent);
    unlisteners.forEach((stop) => stop());
    unlisteners.length = 0;
    pendingRefresh = false;
    stopWatchers = null;
  };
}

function subscribe(listener: () => void): () => void {
  listeners.add(listener);
  startWatching();
  syncTimer();
  void poll(false);
  return () => {
    listeners.delete(listener);
    syncTimer();
    if (listeners.size === 0) stopWatchers?.();
  };
}

const getSnapshot = () => snapshot;

/** Current local models snapshot, or null until the first poll finishes. */
export function useLocalModels(): LocalModels | null {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot);
}

/** Triggers an immediate poll (queued behind an in-flight call if one is already running). */
export function refreshLocalModels(): Promise<void> {
  return poll(true);
}

/** Hides currently failed models until they fail again with a new `sinceMs`. Called on pop-up close. */
export function dismissFailures(): void {
  if (!raw) return;
  let added = false;
  for (const m of raw.models) {
    if (m.state === "failed") {
      const key = failureKey(m);
      if (!dismissed.has(key)) {
        dismissed.add(key);
        added = true;
      }
    }
  }
  if (added) rebuildSnapshot();
}
