// Stand-in for the "Needs you" command in a plain browser (npm run dev): a blocked job, a
// blocked task and a chat waiting for an approval, matching the mock jobs and chats.
import type { NeedsYouItem, NotifyTarget } from "./api";

const minutesAgo = (n: number) => Math.floor(Date.now() / 1000) - n * 60;

export const needsYouList = async (): Promise<NeedsYouItem[]> => [
  {
    id: "approval:mock-chat",
    kind: "approval",
    title: "Chat approval: PowerShell",
    reason: "PowerShell: New-Item -ItemType Directory -Path .\\exports -Force",
    since: minutesAgo(12),
    target: { kind: "chat", chatId: "claudeCode-0" },
  },
  {
    id: "task:job-044:t-02",
    kind: "blocked",
    title: "Task 'Step 2 of harden the webhook receiver' in job 'Harden the webhook receiver'",
    reason: "Wants to run a command: git push origin hub/job-044",
    since: minutesAgo(7),
    target: { kind: "task", jobId: "job-044", taskId: "t-02" },
  },
  {
    id: "job:job-045",
    kind: "blocked",
    title: "Job 'Migrate invoice totals to cents'",
    reason: "3 review rounds used on t-01; decide whether to accept it or try another approach.",
    since: minutesAgo(3),
    target: { kind: "job", jobId: "job-045" },
  },
];

export const onNotifyOpen = (_handler: (target: NotifyTarget) => void): Promise<() => void> =>
  Promise.resolve(() => {});
