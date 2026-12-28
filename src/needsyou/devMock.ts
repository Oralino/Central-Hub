// Stand-in for the "Needs you" command in a plain browser (npm run dev): a blocked job, a
// blocked task and a chat waiting for an approval, matching the mock jobs and chats.
import { blockedTaskRows, gatePromptRows, unreadablePrRows } from "../jobs/devMock";
import { UNREADABLE_PR_PREFIX, unreadablePrText } from "../review/prUnreadable";
import type { NeedsYouItem, NotifyTarget } from "./api";

const minutesAgo = (n: number) => Math.floor(Date.now() / 1000) - n * 60;

// The blocked tasks come from the mock jobs, so retrying or dismissing one there changes this list.
export const needsYouList = async (): Promise<NeedsYouItem[]> => [
  {
    id: "approval:mock-chat",
    kind: "approval",
    title: "Chat approval: PowerShell",
    reason: "PowerShell: New-Item -ItemType Directory -Path .\\exports -Force",
    since: minutesAgo(12),
    target: { kind: "chat", chatId: "claudeCode-0" },
    blockKind: null,
  },
  ...unreadablePrRows().map(({ jobId, jobTitle, prNumber, reason, updatedAt }): NeedsYouItem => ({
    id: `${UNREADABLE_PR_PREFIX}${jobId}`,
    kind: "blocked",
    title: `PR #${prNumber} of job '${jobTitle}'`,
    reason: unreadablePrText(reason),
    since: updatedAt,
    target: { kind: "job", jobId },
    blockKind: null,
  })),
  ...blockedTaskRows().map(({ jobId, jobTitle, task }): NeedsYouItem => ({
    id: `task:${jobId}:${task.id}`,
    kind: "blocked",
    title: `Task '${task.title}' in job '${jobTitle}'`,
    reason: task.blocked?.reason ?? "",
    since: task.blocked?.since ?? minutesAgo(1),
    target: { kind: "task", jobId, taskId: task.id },
    blockKind: task.blocked?.kind ?? null,
  })),
  // The review and QA prompts: one row per step, about the task that waits in Review (the core's rows).
  ...gatePromptRows().map(({ jobId, jobTitle, task, blocked }): NeedsYouItem => ({
    id: `${blocked.kind === "qaPending" ? "qa" : "review"}:${jobId}:${task.id}`,
    kind: "blocked",
    title: `Job '${jobTitle}'`,
    reason: blocked.reason,
    since: blocked.since,
    target: { kind: "task", jobId, taskId: task.id },
    blockKind: blocked.kind,
    taskId: task.id,
    taskTitle: task.title,
  })),
  {
    id: "job:job-045",
    kind: "blocked",
    title: "Job 'Migrate invoice totals to cents'",
    reason: "3 review rounds used on t-01; decide whether to accept it or try another approach.",
    since: minutesAgo(3),
    target: { kind: "job", jobId: "job-045" },
    blockKind: "reviewCap",
  },
];

export const onNotifyOpen = (_handler: (target: NotifyTarget) => void): Promise<() => void> =>
  Promise.resolve(() => {});
