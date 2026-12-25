// The job's review comments, handed from the Review tab to the diff that shows them inline
// (T-092). The diff artifact is opened by spec and gets no job, so the tab registers a controller
// per job here and the diff reads it. Without a controller (review off, or a diff of something
// else) the diff keeps its own local comment queue.
import { useSyncExternalStore } from "react";
import type { CommentSide, NewComment, ReviewComment } from "./api";

export interface ThreadController {
  comments: ReviewComment[];
  /** Review is on and the job is live: a new comment joins the thread instead of a local queue. */
  enabled: boolean;
  /** The verdict is Approved, so a comment from the owner opens it again. */
  reopens: boolean;
  /** The line "Show in the changes" asked for; a new object each time. */
  focus: { path: string; line: number; side: CommentSide } | null;
  add: (comment: NewComment) => Promise<void>;
  dismiss: (commentId: string) => Promise<void>;
}

const controllers = new Map<string, ThreadController>();
const listeners = new Set<() => void>();

export function setThreadController(jobId: string, controller: ThreadController | null) {
  if (controller) controllers.set(jobId, controller);
  else controllers.delete(jobId);
  listeners.forEach((l) => l());
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

/** The controller of a job's thread, or null when the diff is not a job's or review is off. */
export function useThreadController(jobId: string | undefined): ThreadController | null {
  return useSyncExternalStore(subscribe, () => (jobId ? (controllers.get(jobId) ?? null) : null));
}
