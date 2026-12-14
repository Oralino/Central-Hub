// How "Needs you" items are worded and which chats they mark (T-090). Pure functions.
import type { ApprovalRequest } from "../approvals/api";
import { formatAge, toTimestampMs } from "../lib/time";
import type { Job } from "../jobs/api";
import type { NeedsYouItem, NotifyTarget } from "./api";

/** "just now", "7m ago", "2h ago": how long something has waited. `sinceSecs` is Unix seconds. */
export function waitingFor(sinceSecs: number, nowMs = Date.now()): string {
  const age = formatAge(toTimestampMs(sinceSecs), nowMs);
  return age === "now" ? "just now" : `${age} ago`;
}

/** The button's words for what a row opens. */
export function openLabel(target: NotifyTarget): string {
  switch (target.kind) {
    case "chat":
      return "Open chat";
    case "task":
      return "Open task";
    case "job":
      return "Open job";
  }
}

/** The badge word for a row: a blocked job or task, or an approval waiting for an answer. */
export function kindLabel(kind: NeedsYouItem["kind"]): string {
  return kind === "approval" ? "Needs approval" : "Blocked";
}

/** Ids of the chats that need the owner: a pending approval, a "Needs you" row for them, or a
 * linked job that is blocked. The sidebar marks these chats Blocked. */
export function blockedChatIds(
  jobs: Pick<Job, "status" | "chatId">[],
  pending: Pick<ApprovalRequest, "source">[],
  items: Pick<NeedsYouItem, "target">[],
): Set<string> {
  const ids = new Set<string>();
  for (const job of jobs) if (job.status === "blocked" && job.chatId) ids.add(job.chatId);
  for (const request of pending)
    if (request.source.kind === "chat" && request.source.chatId) ids.add(request.source.chatId);
  for (const item of items) if (item.target.kind === "chat" && item.target.chatId) ids.add(item.target.chatId);
  return ids;
}
