// Contract between the updater UI and the Rust `updater` module (T-054).
// All update downloads and Ed25519 signature checks happen in Rust (`src-tauri/src/updater.rs`).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type UpdateStatus = "idle" | "checking" | "upToDate" | "downloading" | "ready" | "installing" | "error";

export interface UpdaterSnapshot {
  currentVersion: string;
  status: UpdateStatus;
  availableVersion: string | null;
  releaseNotes: string | null;
  pubDate: string | null;
  downloadedBytes: number;
  totalBytes: number | null;
  lastCheckedMs: number | null;
  error: string | null;
}

export interface ActiveWorkSummary {
  runningJobs: number;
  activeChats: number;
}

export const INITIAL_UPDATER_SNAPSHOT: UpdaterSnapshot = {
  currentVersion: "0.1.0",
  status: "idle",
  availableVersion: null,
  releaseNotes: null,
  pubDate: null,
  downloadedBytes: 0,
  totalBytes: null,
  lastCheckedMs: null,
  error: null,
};

export const getUpdaterState = () => invoke<UpdaterSnapshot>("get_updater_state");

export const checkForUpdate = () => invoke<UpdaterSnapshot>("check_for_update");

export const getActiveWorkCounts = () => invoke<ActiveWorkSummary>("get_active_work_counts");

export const installUpdate = () => invoke<void>("install_update");

/** Subscribes to live `updater-status` snapshots emitted by the Rust updater. */
export function listenUpdaterStatus(onStatus: (snapshot: UpdaterSnapshot) => void): Promise<UnlistenFn> {
  return listen<UpdaterSnapshot>("updater-status", (event) => onStatus(event.payload));
}

/** Formats byte counts for download progress: "512 KB", "2.9 MB". */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${Math.round(bytes)} B`;
}
