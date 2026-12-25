// What Home shows (T-165): which things wait for the owner or run now, which chats are worth picking up
// again, and where a chat stopped. Pure, so it is tested in tests/home/home.test.ts. Used by HomeOverview,
// RecentChats and useAwayJobs.
import type { ChatIndex, ChatSummary, Message } from "../chats/api";
import type { Job } from "../jobs/api";
import type { NeedsYouItem, NotifyTarget } from "../needsyou/api";

/** One line under Home's sentence. `sinceMs` is when it started waiting or running, or when it ended. */
export interface NowRow {
  id: string;
  kind: "waiting" | "running" | "finished" | "failed";
  title: string;
  detail: string;
  sinceMs: number;
  target: NotifyTarget;
  /** The sentence for this row when it is the only thing that waits. */
  sentence: string;
}

const QA_FAILED = /^QA failed/;

/** The sentence for the one thing that waits, in the words of its block. A pull request names its project:
 * the owner may have others open elsewhere. */
function waitingSentence(item: NeedsYouItem, jobs: Job[]): string {
  if (item.kind === "approval") return "A chat is waiting for your OK";
  // The core's row for a failing pull request has no block kind, only this id (notify/mod.rs).
  if (item.id.startsWith("ci:")) {
    const project = jobs
      .find((j) => j.id === jobIdOf(item.target))
      ?.repoPath.split(/[\\/]/)
      .filter(Boolean)
      .pop();
    return `A pull request${project ? ` in ${project}` : ""} failed its checks`;
  }
  switch (item.blockKind) {
    case "reviewPending":
      return "A job is ready for its review";
    case "qaPending":
      return QA_FAILED.test(item.reason) ? "A job didn't pass QA" : "A job is ready for QA";
    case "reviewCap":
      return "A job used all its review rounds";
    case "approval":
    case "permission":
      return "A task is waiting for your OK";
    case "stuck":
      return "A task may be stuck";
    default:
      return item.target.kind === "task" ? "A task is waiting for you" : "A job is waiting for you";
  }
}

const jobIdOf = (target: NotifyTarget) => (target.kind === "chat" ? null : target.jobId);

/**
 * Everything that waits for the owner, longest first: the "Needs you" list, and the jobs where only Finish
 * is left, which that list doesn't hold yet (T-162). `updatedMs` reads a job's last change;
 * `jobs` names the project of a pull request.
 */
export function waitingRows(
  items: NeedsYouItem[],
  finishable: Job[],
  updatedMs: (job: Job) => number,
  jobs: Job[] = [],
): NowRow[] {
  const listed = new Set(items.map((i) => jobIdOf(i.target)));
  const rows = items.map((item): NowRow => ({
    id: item.id,
    kind: "waiting",
    title: item.title,
    detail: item.reason,
    sinceMs: item.since * 1000,
    target: item.target,
    sentence: waitingSentence(item, jobs),
  }));
  for (const job of finishable)
    if (!listed.has(job.id))
      rows.push({
        id: `finish:${job.id}`,
        kind: "waiting",
        title: job.title,
        detail: "Only Finish job is left",
        sinceMs: updatedMs(job),
        target: { kind: "job", jobId: job.id },
        sentence: "A job is ready to finish",
      });
  return rows.sort((a, b) => a.sinceMs - b.sinceMs);
}

/** The jobs at work that don't wait for the owner, newest first as the core lists them. */
export function runningJobs(jobs: Job[], waiting: NowRow[]): Job[] {
  const taken = new Set(waiting.map((r) => jobIdOf(r.target)));
  return jobs.filter((j) => (j.status === "running" || j.status === "pending") && !taken.has(j.id));
}

/** The newest job that ended while the owner was away, unless it waits for them now (its pull request failed)
 * or works again: then the other line about it is the one that matters. */
export function awayJob(ids: string[], jobs: Job[], waiting: NowRow[]): Job | undefined {
  const taken = new Set(waiting.map((r) => jobIdOf(r.target)));
  return ids
    .map((id) => jobs.find((j) => j.id === id))
    .find((j) => j !== undefined && (j.status === "completed" || j.status === "failed") && !taken.has(j.id));
}

/** "3 of 8 tasks done", or that the lead still plans. */
export function jobProgress(job: Pick<Job, "tasks">): string {
  const total = job.tasks.length;
  if (total === 0) return "planning its tasks";
  return `${job.tasks.filter((t) => t.status === "done").length} of ${total} ${total === 1 ? "task" : "tasks"} done`;
}

/** A build job's own chats: a worker in the job's worktree, or its lead. They start with the core's prompt
 * (orchestrator/launchers.rs and driver.rs; older leads say "Central Hub"), and nobody picks them up again. */
export function isJobChat(chat: Pick<ChatSummary, "title" | "folder">): boolean {
  return (
    /[\\/]worktrees[\\/].*[\\/]job-\d+(-\d+)?([\\/]|$)/i.test(chat.folder ?? "") ||
    /^You are (one worker in a Central job|the Central (Hub )?build-job orchestrator)/.test(chat.title)
  );
}

/** Every chat worth picking up again, newest first. */
export function recentChats(index: Pick<ChatIndex, "folders" | "loose">): ChatSummary[] {
  return [...index.folders.flatMap((f) => f.tools.flatMap((t) => t.chats)), ...index.loose]
    .filter((c) => !isJobChat(c))
    .sort((a, b) => b.updatedMs - a.updatedMs);
}

/** The same folder, whatever its slashes and case. */
export function sameFolder(a: string | null, b: string | null): boolean {
  const key = (p: string) => p.replace(/\//g, "\\").replace(/\\+$/, "").toLowerCase();
  return a !== null && b !== null && key(a) === key(b);
}

/** The last thing the owner wrote and the last answer; null for a side with no text. An answer from before
 * that message is left out, because it isn't an answer to it. */
export function lastExchange(messages: Pick<Message, "role" | "text">[]): { you: string | null; it: string | null } {
  const last = (role: Message["role"]) =>
    messages.map((m) => m.role === role && m.text.trim() !== "").lastIndexOf(true);
  const you = last("user");
  const it = last("assistant");
  return { you: you < 0 ? null : messages[you].text, it: it < 0 || it < you ? null : messages[it].text };
}

/** Markdown as one plain paragraph for a three-line preview: no code blocks, marks or link targets. */
export function plainPreview(text: string): string {
  return text
    .replace(/```[\s\S]*?(```|$)/g, " ")
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/^\s*(#{1,6}|[-*+]|>|\d+\.)\s+/gm, "")
    .replace(/(\*\*|__|`)/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 600);
}

/** Jobs that ended between two readings of the list: active before, finished or failed now. A cancelled
 * job was the owner's own choice. */
export function justEnded(before: ReadonlyMap<string, Job["status"]>, jobs: Pick<Job, "id" | "status">[]): string[] {
  return jobs
    .filter((j) => j.status === "completed" || j.status === "failed")
    .filter((j) => ["running", "pending", "blocked"].includes(before.get(j.id) ?? ""))
    .map((j) => j.id);
}
