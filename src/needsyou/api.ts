// Contract between the "Needs you" UI and src-tauri/src/notify (T-090). The list is derived by
// the core from live state on every call; toasts send `notify-open` when clicked.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { BlockKind } from "../jobs/api";

/** What a row or a clicked toast opens. Mirrors `Target` in notify/mod.rs. */
export type NotifyTarget =
  { kind: "job"; jobId: string } | { kind: "task"; jobId: string; taskId: string } | { kind: "chat"; chatId?: string };

export type NeedsYouKind = "blocked" | "approval";

/** One thing waiting for the owner. `since` is Unix seconds. Mirrors `NeedsYouItem`. */
export interface NeedsYouItem {
  id: string;
  kind: NeedsYouKind;
  title: string;
  reason: string;
  since: number;
  target: NotifyTarget;
  /** Why a blocked job or task waits, so the row offers the right actions; null for an approval request. */
  blockKind?: BlockKind | null;
  /** The worker still running a blocked task, so the row offers Keep waiting and Cancel task, not Retry. */
  liveAgentId?: string | null;
  /** The task a task row, or a review or QA prompt, is about; null for the other rows. */
  taskId?: string | null;
  /** That task's title. */
  taskTitle?: string | null;
}

export const needsYouList = () => invoke<NeedsYouItem[]>("needs_you_list");

export const onNotifyOpen = (handler: (target: NotifyTarget) => void): Promise<UnlistenFn> =>
  listen<NotifyTarget>("notify-open", (e) => handler(e.payload));
