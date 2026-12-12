// In-memory updater mock for browser preview (npm run dev) without the Tauri backend.
import type { UnlistenFn } from "@tauri-apps/api/event";
import { INITIAL_UPDATER_SNAPSHOT, type ActiveWorkSummary, type UpdaterSnapshot } from "./api";

let mockSnapshot: UpdaterSnapshot = { ...INITIAL_UPDATER_SNAPSHOT };
const listeners = new Set<(snapshot: UpdaterSnapshot) => void>();

function emit(next: UpdaterSnapshot) {
  mockSnapshot = { ...next };
  for (const listener of listeners) listener(mockSnapshot);
}

export async function getUpdaterState(): Promise<UpdaterSnapshot> {
  return { ...mockSnapshot };
}

export async function checkForUpdate(): Promise<UpdaterSnapshot> {
  emit({ ...mockSnapshot, status: "checking", error: null });
  await new Promise((resolve) => window.setTimeout(resolve, 300));
  const next: UpdaterSnapshot = {
    ...mockSnapshot,
    status: "upToDate",
    lastCheckedMs: Date.now(),
    error: null,
  };
  emit(next);
  return next;
}

export async function getActiveWorkCounts(): Promise<ActiveWorkSummary> {
  return { runningJobs: 0, activeChats: 0 };
}

export async function installUpdate(): Promise<void> {
  throw new Error("Updates can only be installed in the packaged desktop app.");
}

export async function listenUpdaterStatus(onStatus: (snapshot: UpdaterSnapshot) => void): Promise<UnlistenFn> {
  listeners.add(onStatus);
  return () => {
    listeners.delete(onStatus);
  };
}
