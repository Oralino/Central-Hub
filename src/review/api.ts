// Contract between the job Review tab and the Rust `github` module (T-091).
// Mirrors src-tauri/src/github/mod.rs. The GitHub account is a name only; the token stays with `gh`.
import { invoke } from "@tauri-apps/api/core";
import type { DiffResult } from "../artifacts/api";
import type { Job } from "../jobs/api";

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

export const getGithubAccount = (repoPath: string) => invoke<string | null>("get_github_account", { repoPath });
/** An empty name clears the account. Returns every repository's account, keyed by folder. */
export const setGithubAccount = (repoPath: string, account: string) =>
  invoke<Record<string, string>>("set_github_account", { repoPath, account });
export const buildPrDraft = (jobId: string) => invoke<PrDraft>("build_pr_draft", { jobId });
export const createPr = (jobId: string, title: string, body: string) =>
  invoke<Job>("create_pr", { jobId, title, body });
export const refreshPrChecks = (jobId: string) => invoke<Job>("refresh_pr_checks", { jobId });
export const prCheckLog = (jobId: string, check: string) => invoke<string>("pr_check_log", { jobId, check });
export const sendCiFailureToWorker = (jobId: string, checkName: string) =>
  invoke<Sent>("send_ci_failure_to_worker", { jobId, checkName });
export const sendDiffComments = (jobId: string, comments: DiffComment[]) =>
  invoke<Sent>("send_diff_comments_to_worker", { jobId, comments });
export const mergePr = (jobId: string) => invoke<Job>("merge_pr", { jobId });
export const jobDiff = (jobId: string) => invoke<DiffResult>("job_diff", { jobId });
