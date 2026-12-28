// Contract between the job Review tab and the Rust `github` module (T-091).
// Mirrors src-tauri/src/github/mod.rs. The GitHub account is a name only; the token stays with `gh`.
import { invoke } from "@tauri-apps/api/core";
import type { DiffResult } from "../artifacts/api";
import type { CheckState, Job } from "../jobs/api";

/** Title and body offered before the pull request is made. */
export interface PrDraft {
  title: string;
  body: string;
  head: string;
  base: string;
  /** The GitHub account set for the job's repository, if any. */
  account: string | null;
}

/** What became of a message for the job's agent. */
export type Delivery = { kind: "assigned"; taskId: string } | { kind: "notDelivered"; reason: string };

export interface Sent {
  /** The exact text built for the agent. */
  message: string;
  delivery: Delivery;
}

export interface DiffComment {
  path: string;
  line: number;
  side: "new" | "old";
  code: string;
  text: string;
}

// ---- Reviewer and QA gates (T-092). Mirrors src-tauri/src/orchestrator/review.rs. ----

/** What a job asks of review and QA. */
export interface ReviewConfig {
  review: boolean;
  qa: boolean;
  maxRounds: number;
  /** A roster agent (id or role) the owner wants as reviewer; null means "pick one". */
  reviewerRole: string | null;
  /** Minutes a review round may run before the reviewer is stopped and the job is blocked; 0 = no limit. */
  timeoutMinutes: number;
}

export type ReviewVerdict = "approved" | "changesRequested";

/** One review request and its answer; `reviewerId` is "user" for a round an owner comment opened. */
export interface ReviewRound {
  n: number;
  reviewerId: string;
  provider: string;
  model: string;
  verdict: ReviewVerdict;
  summary: string;
  /** Unix seconds. */
  startedAt: number;
  endedAt: number;
  baseCommit: string;
}

export type CommentSide = "old" | "new";
export type Severity = "must" | "suggestion";
export type CommentStatus = "open" | "fixing" | "fixed" | "dismissed";
export type CommentAuthor = { kind: "agent"; id: string; provider: string; model: string } | { kind: "user" };

/** Agent and owner comments share one list, so they form one thread per line. */
export interface ReviewComment {
  id: string;
  round: number;
  path: string;
  line: number;
  side: CommentSide;
  author: CommentAuthor;
  severity: Severity;
  text: string;
  status: CommentStatus;
  replyTo: string | null;
}

export interface QaCheck {
  name: string;
  command: string;
  state: CheckState;
  exitCode: number | null;
  durationMs: number;
  /** The end of the check's output. */
  logTail: string;
}

export interface QaRun {
  n: number;
  /** How many review rounds existed when it started; a later round makes it out of date. */
  afterRound: number;
  startedAt: number;
  /** Null while it runs. */
  endedAt: number | null;
  checks: QaCheck[];
  passed: boolean;
}

/** The owner accepted the work without an approval or a green QA run. */
export interface ReviewOverride {
  by: string;
  reason: string;
  at: number;
}

export type GateStep = "review" | "qa";

/** The owner skipped a step of the gate for one task; nothing but the owner's command records one. */
export interface StepSkip {
  step: GateStep;
  taskId: string;
  by: "user";
  /** Unix seconds. */
  at: number;
}

export interface ReviewState {
  config: ReviewConfig;
  rounds: ReviewRound[];
  comments: ReviewComment[];
  qaRuns: QaRun[];
  override: ReviewOverride | null;
  /** Steps the owner skipped, per task; missing on jobs saved before skipping existed. */
  skips?: StepSkip[];
  writerProvider: string | null;
  writerModel: string | null;
  /** Why no review can start (shown as a warning), if so. */
  reviewBlocker: string | null;
  reviewing: boolean;
  qaRunning: boolean;
  /** The last thing that went wrong (a reviewer that failed, a message that was not delivered). */
  error: string | null;
}

/** What the owner types into a diff comment. */
export interface NewComment {
  path: string;
  line: number;
  side: CommentSide;
  severity: Severity;
  text: string;
  replyTo?: string | null;
}

export const getReviewState = (jobId: string) => invoke<ReviewState>("get_review_state", { jobId });
export const setReviewConfig = (jobId: string, review: boolean, qa: boolean) =>
  invoke<ReviewState>("set_review_config", { jobId, review, qa });
/** Starts the next review round; the answer arrives as `review_updated` events. */
export const startReview = (jobId: string) => invoke<ReviewState>("start_review", { jobId });
/** Owner only: stops the running review round with no verdict; the job stays reviewable. */
export const stopReview = (jobId: string) => invoke<ReviewState>("stop_review", { jobId });
export const addReviewComment = (jobId: string, comment: NewComment) =>
  invoke<ReviewComment>("add_review_comment", { jobId, comment });
export const dismissReviewComment = (jobId: string, commentId: string) =>
  invoke<ReviewState>("dismiss_review_comment", { jobId, commentId });
/** Owner only: accepts the work without an approval or a green QA run. */
export const overrideReviewVerdict = (jobId: string, reason: string) =>
  invoke<ReviewState>("override_review_verdict", { jobId, reason });
/** Starts a QA run; the result arrives as `review_updated` events. */
export const startQa = (jobId: string) => invoke<ReviewState>("start_qa", { jobId });
/** Owner only: skips the review of the task the gate waits on; QA is asked about next. */
export const skipReview = (jobId: string, taskId: string) => invoke<ReviewState>("skip_review", { jobId, taskId });
/** Owner only: skips QA of the task the gate waits on, once its review is approved, skipped or off. */
export const skipQa = (jobId: string, taskId: string) => invoke<ReviewState>("skip_qa", { jobId, taskId });
export const sendQaFailureToWorker = (jobId: string) => invoke<Sent>("send_qa_failure_to_worker", { jobId });
/** Finishes the job once review and QA are done (or overridden), so the PR can be opened. */
export const completeJobAfterReview = (jobId: string) => invoke<Job>("complete_job_after_review", { jobId });

export const getGithubAccount = (repoPath: string) => invoke<string | null>("get_github_account", { repoPath });
/** An empty name clears the account. Returns every repository's account, keyed by folder. */
export const setGithubAccount = (repoPath: string, account: string) =>
  invoke<Record<string, string>>("set_github_account", { repoPath, account });
export const buildPrDraft = (jobId: string) => invoke<PrDraft>("build_pr_draft", { jobId });
export const createPr = (jobId: string, title: string, body: string) =>
  invoke<Job>("create_pr", { jobId, title, body });
export const refreshPrChecks = (jobId: string) => invoke<Job>("refresh_pr_checks", { jobId });
/** Hides an unreadable pull request from Home, Needs you and polling until a manual refresh succeeds (T-166). */
export const dismissUnreadablePr = (jobId: string) => invoke<Job>("dismiss_unreadable_pr", { jobId });
export const prCheckLog = (jobId: string, check: string) => invoke<string>("pr_check_log", { jobId, check });
export const sendCiFailureToWorker = (jobId: string, checkName: string) =>
  invoke<Sent>("send_ci_failure_to_worker", { jobId, checkName });
export const sendDiffComments = (jobId: string, comments: DiffComment[]) =>
  invoke<Sent>("send_diff_comments_to_worker", { jobId, comments });
export const mergePr = (jobId: string) => invoke<Job>("merge_pr", { jobId });
export const jobDiff = (jobId: string) => invoke<DiffResult>("job_diff", { jobId });
