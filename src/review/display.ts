// How the Review tab words and marks pull request and CI state (T-091). Pure functions: every
// state has an icon or dot and a word, so colour never stands alone; blue is for running only.
import { providerName, toProvider, type GateStepItem, type IconName } from "../ui";
import type { CheckState, CiCheck, CiSummary, Job, Task } from "../jobs/api";
import { QA_FAILED_PREFIX, gateBlock, isJobActive, isRestartedBlock } from "../jobs/display";
import { unreadablePrText } from "./prUnreadable";
import type {
  CommentStatus,
  GateStep,
  QaCheck,
  QaRun,
  ReviewComment,
  ReviewRound,
  ReviewState,
  ReviewVerdict,
  Severity,
  StepSkip,
} from "./api";

/** The settings key of a repository folder; matches `repo_key` in src-tauri/src/github/mod.rs. */
export const repoKey = (path: string) => path.trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();

/** A GitHub login: letters, digits and single hyphens, at most 39 characters. */
export const validAccount = (name: string) => /^[A-Za-z0-9][A-Za-z0-9-]{0,38}$/.test(name);

export interface StateMark {
  /** An icon name, or "running" for the live dot. */
  icon: IconName | "running";
  word: string;
  /** Text colour class of the icon (a state token or a muted grey). */
  tone: string;
}

export function checkMark(state: CheckState): StateMark {
  switch (state) {
    case "pass":
      return { icon: "check", word: "Passed", tone: "text-success" };
    case "fail":
      return { icon: "alert", word: "Failed", tone: "text-danger" };
    case "running":
      return { icon: "running", word: "Running", tone: "text-accent" };
    case "pending":
      return { icon: "clock", word: "Waiting", tone: "text-text-muted" };
    case "notRun":
      return { icon: "x", word: "Not run", tone: "text-text-muted" };
  }
}

/** What stops the merge, one line per condition; empty when it can go ahead. */
export function mergeReasons(job: Job): string[] {
  const pr = job.pr;
  if (!pr) return ["Open a pull request first."];
  if (pr.state === "merged") return ["Already merged."];
  if (pr.state === "closed") return ["The pull request is closed."];
  if (pr.unreadable) return [unreadablePrText(pr.unreadable)];
  const ci = job.ci;
  const reasons: string[] = gateReasons(job);
  if (!ci || ci.checks.length === 0) return [...reasons, "No checks have reported yet."];
  const failing = ci.checks.filter((c) => c.state === "fail");
  const waiting = ci.checks.filter((c) => c.state === "running" || c.state === "pending");
  const skipped = ci.checks.filter((c) => c.state === "notRun");
  if (failing.length) {
    reasons.push(`Failed: ${failing.map((c) => c.name).join(", ")}.`);
  }
  if (waiting.length) reasons.push(`${count(waiting.length, "check")} still running.`);
  if (skipped.length) reasons.push(`${count(skipped.length, "check")} did not run.`);
  return reasons;
}

const allChecks = (n: number) => (n === 1 ? "The one check" : `All ${n} checks`);
const count = (n: number, noun: string) => `${n} ${noun}${n === 1 ? "" : "s"}`;

/** "5 passed, 1 failed, 1 not run" for the header of the check list. */
export function checkTally(checks: CiCheck[]): string {
  const n = (s: CheckState) => checks.filter((c) => c.state === s).length;
  const parts: string[] = [];
  if (n("pass")) parts.push(`${n("pass")} passed`);
  if (n("fail")) parts.push(`${n("fail")} failed`);
  const waiting = n("running") + n("pending");
  if (waiting) parts.push(`${waiting} running`);
  if (n("notRun")) parts.push(`${n("notRun")} not run`);
  return parts.join(", ") || "No checks yet";
}

export interface StripCell {
  key: "review" | "qa" | "pr" | "ci" | "merge";
  label: string;
  mark: StateMark;
  detail: string;
}

/** The five cells of the status strip: review and QA from the job's review state (T-092), then PR, CI and merge. */
export function stripCells(job: Job): { cells: StripCell[]; current: StripCell["key"] } {
  const pr = job.pr ?? null;
  const ci: CiSummary | null = job.ci ?? null;
  const finished = job.status === "completed";

  const cell = (key: StripCell["key"], label: string, mark: StateMark, detail: string): StripCell => ({
    key,
    label,
    mark,
    detail,
  });
  const waiting: StateMark = { icon: "clock", word: "Waiting", tone: "text-text-muted" };
  const merged: StateMark = { icon: "merge", word: "Merged", tone: "text-success" };

  let prCell: StripCell;
  if (!pr) {
    prCell = finished
      ? cell("pr", "Pull request", { icon: "branch", word: "Not opened", tone: "text-text-secondary" }, job.jobBranch)
      : cell("pr", "Pull request", waiting, "After the job");
  } else if (pr.state === "merged") {
    prCell = cell("pr", "Pull request", merged, `#${pr.number}`);
  } else if (pr.state === "closed") {
    prCell = cell("pr", "Pull request", { icon: "x", word: "Closed", tone: "text-text-muted" }, `#${pr.number}`);
  } else if (pr.unreadable) {
    prCell = cell("pr", "Pull request", { icon: "alert", word: "Unreadable", tone: "text-warning" }, `#${pr.number}`);
  } else {
    const open: StateMark = { icon: "branch", word: "Open", tone: "text-text-secondary" };
    prCell = cell("pr", "Pull request", open, `#${pr.number} into ${pr.base}`);
  }

  let ciCell: StripCell;
  if (pr?.unreadable) {
    ciCell = cell("ci", "CI", { icon: "alert", word: "Unreadable", tone: "text-warning" }, pr.unreadable);
  } else if (!pr || !ci || ci.checks.length === 0) {
    // A merged or closed pull request gets no new result; one without a saved result just says so.
    ciCell =
      pr && pr.state !== "open"
        ? cell("ci", "CI", { icon: "x", word: "Unknown", tone: "text-text-muted" }, "No result was saved")
        : cell("ci", "CI", waiting, pr ? "No result yet" : "No pull request yet");
  } else if (ci.overall === "failing") {
    const failing = ci.checks.find((c) => c.state === "fail");
    ciCell = cell("ci", "CI", checkMark("fail"), failing ? failing.name : "A check failed");
  } else if (ci.overall === "passing") {
    ciCell = cell("ci", "CI", checkMark("pass"), allChecks(ci.checks.length));
  } else {
    const done = ci.checks.filter((c) => c.state === "pass").length;
    ciCell = cell("ci", "CI", checkMark("running"), `${done} of ${ci.checks.length} done`);
  }

  const reasons = mergeReasons(job);
  let mergeCell: StripCell;
  if (pr?.state === "merged") {
    mergeCell = cell("merge", "Merge", merged, `Into ${pr.base}`);
  } else if (reasons.length === 0) {
    const ready: StateMark = { icon: "check", word: "Ready", tone: "text-success" };
    mergeCell = cell("merge", "Merge", ready, "All checks passed");
  } else {
    const locked: StateMark = { icon: "shield", word: "Locked", tone: "text-text-muted" };
    mergeCell = cell("merge", "Merge", locked, pr ? reasons[0] : "After the checks");
  }

  const cells: StripCell[] = [reviewCell(job), qaCell(job), prCell, ciCell, mergeCell];
  const phase = reviewPhase(job);
  const current: StripCell["key"] =
    phase === "review" || phase === "blocked"
      ? "review"
      : phase === "qa"
        ? "qa"
        : !pr
          ? "pr"
          : pr.state !== "open"
            ? "merge"
            : reasons.length === 0
              ? "merge"
              : "ci";
  return { cells, current };
}

// ---- Reviewer and QA gates (T-092) ----------------------------------------------------------

const EMPTY_REVIEW: ReviewState = {
  config: { review: false, qa: false, maxRounds: 3, reviewerRole: null, timeoutMinutes: 20 },
  rounds: [],
  comments: [],
  qaRuns: [],
  override: null,
  skips: [],
  writerProvider: null,
  writerModel: null,
  reviewBlocker: null,
  reviewing: false,
  qaRunning: false,
  error: null,
};

/** The job's review state; a job saved before T-092 has none and asks nothing of review or QA. */
export const reviewOf = (job: Job): ReviewState => job.review ?? EMPTY_REVIEW;

/** The task the gate is about: the latest one waiting in Review, else the latest task (`gate_task` in the core). */
export function gateTask(job: Pick<Job, "tasks">): Task | null {
  for (let i = job.tasks.length - 1; i >= 0; i--) if (job.tasks[i].status === "review") return job.tasks[i];
  return job.tasks[job.tasks.length - 1] ?? null;
}

/** The branch of the work that waits in Review, where a fix has to start; null once it is merged (`waiting_branch`). */
export function waitingBranch(job: Pick<Job, "tasks">): string | null {
  const task = gateTask(job);
  return task?.status === "review" ? task.branch : null;
}

/** The owner's skip of `step` for `taskId` (the gate's task by default), or null. */
export function stepSkip(job: Job, step: GateStep, taskId: string | null = gateTask(job)?.id ?? null): StepSkip | null {
  if (taskId === null) return null;
  return reviewOf(job).skips?.find((s) => s.step === step && s.taskId === taskId) ?? null;
}

/** "14:32" for a Unix-second stamp, in the owner's locale. */
export const clockTime = (secs: number): string =>
  new Date(secs * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });

/** The neutral tag a skipped step carries on the task and in the verdict card: "Review skipped by owner". */
export const skipTagText = (step: GateStep): string => `${step === "review" ? "Review" : "QA"} skipped by owner`;

export const latestRound = (r: ReviewState): ReviewRound | null => r.rounds[r.rounds.length - 1] ?? null;
export const latestVerdict = (r: ReviewState): ReviewVerdict | null => latestRound(r)?.verdict ?? null;

/** The review time limit as shown next to "round N of M". */
export const timeoutText = (r: ReviewState): string =>
  r.config.timeoutMinutes > 0 ? `${r.config.timeoutMinutes} min` : "no limit";

/** The latest QA run, whether or not a later review round made it out of date. */
export const latestQa = (r: ReviewState): QaRun | null => r.qaRuns[r.qaRuns.length - 1] ?? null;

/** QA counts only when it ran after the latest review round (mirrors `qa_ok` in the core). */
export const qaIsFresh = (r: ReviewState, run: QaRun | null = latestQa(r)): boolean =>
  !!run && run.afterRound === r.rounds.length;

/** Comments the writer still has to deal with: asked for and not dismissed or fixed. */
export const openMust = (r: ReviewState): ReviewComment[] =>
  r.comments.filter((c) => c.severity === "must" && (c.status === "open" || c.status === "fixing"));

/** The round cap was reached and the latest verdict still asks for changes: only the owner can go on. */
export const isCapped = (r: ReviewState): boolean =>
  r.config.review &&
  !r.override &&
  !r.reviewing &&
  latestVerdict(r) === "changesRequested" &&
  r.rounds.length >= r.config.maxRounds;

export type ReviewPhase = "off" | "review" | "blocked" | "qa" | "ready" | "pr";

/** Which of the screen's states the job is in; both gates off collapses it to "off". */
export function reviewPhase(job: Job): ReviewPhase {
  const r = reviewOf(job);
  if (job.pr) return "pr";
  if (!r.config.review && !r.config.qa) return "off";
  if (r.override) return "ready";
  // A step the owner skipped counts as done for the gate's task (`review_ok` and `qa_ok` in the core).
  if (r.config.review && !stepSkip(job, "review")) {
    if (isCapped(r)) return "blocked";
    if (latestVerdict(r) !== "approved") return "review";
  }
  if (r.config.qa && !stepSkip(job, "qa")) {
    const run = latestQa(r);
    if (!run || !qaIsFresh(r, run) || !run.passed) return "qa";
  }
  return "ready";
}

const failingCheck = (run: QaRun): QaCheck | undefined => run.checks.find((c) => c.state === "fail");

/** What the review and QA gates still ask for, one line per row; empty when they are satisfied. */
export function gateReasons(job: Job): string[] {
  const r = reviewOf(job);
  if (r.override) return [];
  const reasons: string[] = [];
  if (r.config.review && !stepSkip(job, "review")) {
    if (r.reviewing) reasons.push("Review: a reviewer is reading the work now.");
    else if (latestVerdict(r) === null) reasons.push("Review: no reviewer has looked at the work yet.");
    else if (latestVerdict(r) !== "approved") reasons.push("Review: the latest review asked for changes.");
  }
  if (r.config.qa && !stepSkip(job, "qa")) {
    const run = latestQa(r);
    if (!run) reasons.push("QA: it has not run yet.");
    else if (run.endedAt === null) reasons.push("QA: it is still running.");
    else if (!run.passed) {
      const name = failingCheck(run)?.name;
      reasons.push(`QA: the latest run failed${name ? ` (${name})` : ""}.`);
    } else if (!qaIsFresh(r, run)) reasons.push("QA: it has not run since the latest review.");
  }
  return reasons;
}

/** Why Create PR is locked; the gate rows first, then the job still being open. */
export function createPrReasons(job: Job): string[] {
  const reasons = gateReasons(job);
  if (job.status !== "completed") reasons.push("Job: it has not been finished yet.");
  return reasons;
}

/** Who wrote or reviewed: "Codex" or "Claude Code", from a provider id the core sent. */
export function agentName(provider: string): string {
  const p = toProvider(provider);
  return p ? providerName(p) : provider;
}

/** "same provider, other model" and "other provider" both qualify; the core enforces it. */
export function reviewerNote(r: ReviewState): string | null {
  const round = r.rounds.find((x) => x.reviewerId !== "user");
  if (!round || !r.writerProvider) return null;
  const norm = (p: string) => p.toLowerCase().replace(/[^a-z0-9]/g, "");
  return norm(round.provider) !== norm(r.writerProvider)
    ? "Reviewer runs on a different provider than the writer."
    : "Reviewer runs on a different model than the writer.";
}

const plural = (n: number, noun: string) => `${n} ${noun}${n === 1 ? "" : "s"}`;

const NOT_STARTED: StateMark = { icon: "clock", word: "Waiting", tone: "text-text-muted" };
const OFF: StateMark = { icon: "x", word: "Off", tone: "text-text-muted" };

function reviewCell(job: Job): StripCell {
  const r = reviewOf(job);
  const cell = (mark: StateMark, detail: string): StripCell => ({ key: "review", label: "Review", mark, detail });
  if (!r.config.review) return cell(OFF, "Per-job setting");
  if (r.override) return cell({ icon: "shield", word: "Accepted", tone: "text-warning" }, r.override.reason);
  const skip = stepSkip(job, "review");
  if (skip) return cell({ icon: "x", word: "Skipped", tone: "text-text-muted" }, `By you at ${clockTime(skip.at)}`);
  const last = latestRound(r);
  const n = Math.max(r.rounds.length, 1);
  // The owner's own comment on an approval is a round too, even past the limit.
  const rounds =
    n > r.config.maxRounds ? `Round ${n}, limit ${r.config.maxRounds}` : `Round ${n} of ${r.config.maxRounds}`;
  if (r.reviewing)
    return cell(
      { icon: "running", word: "Reviewing", tone: "text-accent" },
      `Round ${r.rounds.length + 1} of ${r.config.maxRounds}`,
    );
  if (isCapped(r))
    return cell({ icon: "pause", word: "Not approved", tone: "text-warning" }, `${rounds}, ${openMust(r).length} open`);
  if (!last) return cell(NOT_STARTED, r.reviewBlocker ? "No reviewer can start" : "Not started");
  if (last.verdict === "approved")
    return cell(
      { icon: "check", word: "Approved", tone: "text-success" },
      `${rounds}, ${r.comments.filter((c) => c.status === "open").length} open`,
    );
  return cell({ icon: "alert", word: "Needs fixes", tone: "text-warning" }, `${rounds}, ${openMust(r).length} open`);
}

function qaCell(job: Job): StripCell {
  const r = reviewOf(job);
  const cell = (mark: StateMark, detail: string): StripCell => ({ key: "qa", label: "QA", mark, detail });
  if (!r.config.qa) return cell(OFF, "Per-job setting");
  if (r.override) return cell({ icon: "shield", word: "Accepted", tone: "text-warning" }, "Covered by your decision");
  const skip = stepSkip(job, "qa");
  if (skip) return cell({ icon: "x", word: "Skipped", tone: "text-text-muted" }, `By you at ${clockTime(skip.at)}`);
  const run = latestQa(r);
  if (r.qaRunning || (run && run.endedAt === null)) {
    const done = run ? run.checks.filter((c) => c.state === "pass" || c.state === "fail").length : 0;
    return cell(
      { icon: "running", word: "Running", tone: "text-accent" },
      `${done} of ${run?.checks.length ?? 0} checks`,
    );
  }
  if (!run) {
    const after = r.config.review && !r.override && latestVerdict(r) !== "approved";
    return cell(NOT_STARTED, after ? "After approval" : "Not run yet");
  }
  if (!qaIsFresh(r, run))
    return cell({ icon: "clock", word: "Out of date", tone: "text-warning" }, "A review round came after it");
  const passed = run.checks.filter((c) => c.state === "pass").length;
  if (run.passed) return cell({ icon: "check", word: "Passed", tone: "text-success" }, allChecks(run.checks.length));
  const bad = failingCheck(run);
  return cell(
    { icon: "alert", word: "Failed", tone: "text-danger" },
    bad ? `${bad.name} (${passed} of ${run.checks.length} passed)` : `${passed} of ${run.checks.length} passed`,
  );
}

export const SEVERITY_LABEL: Record<Severity, string> = { must: "Must fix", suggestion: "Suggestion" };
export const COMMENT_STATUS_LABEL: Record<CommentStatus, string> = {
  open: "Open",
  fixing: "Fixing",
  fixed: "Fixed",
  dismissed: "Dismissed",
};

/** "3 comments: 1 fixed, 1 dismissed" for a round's row in the list of rounds. */
export function roundSummary(r: ReviewState, round: ReviewRound): string {
  const mine = r.comments.filter((c) => c.round === round.n);
  if (mine.length === 0) return round.verdict === "approved" ? "No comments" : "No line comments";
  const part = (s: CommentStatus) => mine.filter((c) => c.status === s).length;
  const parts: string[] = [];
  if (part("fixed")) parts.push(`${part("fixed")} fixed`);
  if (part("fixing")) parts.push(`${part("fixing")} fixing`);
  if (part("dismissed")) parts.push(`${part("dismissed")} dismissed`);
  if (part("open")) parts.push(`${part("open")} open`);
  const head = plural(mine.length, "comment");
  return parts.length ? `${head}: ${parts.join(", ")}` : head;
}

/** "6m 10s" from two Unix-second stamps. */
export function spanText(startedAt: number, endedAt: number): string {
  const s = Math.max(0, endedAt - startedAt);
  return s < 60 ? `${s}s` : `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, "0")}s`;
}

/** "9s", "1m 14s" from milliseconds; empty while the check has not run. */
export function durationText(ms: number): string {
  return ms <= 0 ? "" : spanText(0, Math.round(ms / 1000));
}

/** A comment's place, "src/a.ts:19", or "General" when it is not on a line. */
export const commentPlace = (c: Pick<ReviewComment, "path" | "line">) =>
  c.path ? (c.line > 0 ? `${c.path}:${c.line}` : c.path) : "General";

/** Comments of one place, in the order they were written: the thread of a line. */
export function threadAt(comments: ReviewComment[], path: string, line: number, side: "new" | "old") {
  return comments.filter((c) => c.path === path && c.line === line && c.side === side);
}

// ---- "Waiting for you": the review and QA prompts (banner on the job) ------------------------

/** Which prompt or running banner a job shows; null when review and QA ask nothing of the owner now. */
export type GateMode = "reviewPending" | "reviewChanges" | "cap" | "reviewing" | "qaPending" | "qaFailed" | "qaRunning";

export function gateMode(job: Job): GateMode | null {
  const r = reviewOf(job);
  if (job.pr || job.status === "completed" || job.status === "failed" || job.status === "cancelled") return null;
  if (!r.config.review && !r.config.qa) return null;
  if (r.reviewing) return "reviewing";
  if (r.qaRunning) return "qaRunning";
  const block = gateBlock(job);
  if (!block) return null;
  // The prompt can outlive its question: accepting the work leaves a QA prompt in place in the core.
  const phase = reviewPhase(job);
  if (phase === "ready") return null;
  if (phase === "qa" && block.kind !== "qaPending") return "qaPending";
  if (block.kind === "reviewCap") {
    // Instructions sent after the last round start a new task while this prompt stays: until that task is over
    // it is the agent, or what the agent asks for, that counts.
    const busy = job.tasks.some((t) => t.status === "queued" || t.status === "running" || t.status === "blocked");
    return busy ? null : "cap";
  }
  if (block.kind === "qaPending") return block.reason.startsWith(QA_FAILED_PREFIX) ? "qaFailed" : "qaPending";
  // The reviewer asked for changes and nobody has dealt with them: the owner sends them back or accepts the work.
  // Comments the writer was already given are "fixing"; when it is done with them, another review is next.
  const undelivered = openMust(r).some((c) => c.status === "open");
  return latestVerdict(r) === "changesRequested" && undelivered ? "reviewChanges" : "reviewPending";
}

/**
 * Review and QA are settled and nobody works any more, so all that is left is the owner's Finish: the core's
 * `readyToFinish` prompt, or another one that outlived its question. Not after a restart, when Finish would
 * be refused.
 */
export function readyToFinish(job: Job): boolean {
  if (!isJobActive(job) || job.pr || gateMode(job) !== null || reviewPhase(job) !== "ready") return false;
  // The core sets these only while nobody works (`gate_block`, `finish_block`).
  const block = gateBlock(job);
  return block !== null && !isRestartedBlock(block);
}

/** A prompt (not a running banner): the job waits for the owner. */
export const isWaitingMode = (mode: GateMode): boolean => mode !== "reviewing" && mode !== "qaRunning";

/** The four steps of the stepper (Work, Review, QA, Finish) for a banner, each with its state and a word. */
export function gateSteps(job: Job, mode: GateMode): GateStepItem[] {
  const r = reviewOf(job);
  const rounds = r.rounds.length;
  const reviewSkip = stepSkip(job, "review");
  const qaSkip = stepSkip(job, "qa");
  const run = latestQa(r);

  let review: Omit<GateStepItem, "label">;
  if (!r.config.review) review = { state: "skipped", note: "off" };
  else if (r.override) review = { state: "skipped", note: "overridden by owner" };
  else if (mode === "reviewing") review = { state: "running", note: `round ${rounds + 1} of ${r.config.maxRounds}` };
  else if (mode === "reviewPending") review = { state: "current", note: "waiting for you" };
  else if (mode === "reviewChanges")
    review = { state: "problem", note: `changes requested, round ${Math.max(rounds, 1)}` };
  else if (mode === "cap") review = { state: "failed", note: `not approved after ${r.config.maxRounds} rounds` };
  else if (reviewSkip) review = { state: "skipped", note: `skipped by owner, ${clockTime(reviewSkip.at)}` };
  else review = { state: "done", note: `approved, round ${Math.max(rounds, 1)}` };

  let qa: Omit<GateStepItem, "label">;
  if (!r.config.qa) qa = { state: "skipped", note: "off" };
  else if (r.override) qa = { state: "skipped", note: "overridden by owner" };
  else if (mode === "qaRunning") {
    const done = run?.checks.filter((c) => c.state === "pass" || c.state === "fail").length ?? 0;
    qa = {
      state: "running",
      note: `check ${Math.min(done + 1, run?.checks.length ?? 1)} of ${run?.checks.length ?? 0}`,
    };
  } else if (mode === "qaPending") qa = { state: "current", note: "waiting for you" };
  else if (mode === "qaFailed") {
    const name = run ? failingCheck(run)?.name : undefined;
    qa = { state: "failed", note: name ? `failed: ${name}` : "failed" };
  } else if (qaSkip) qa = { state: "skipped", note: `skipped by owner, ${clockTime(qaSkip.at)}` };
  else qa = { state: "later", note: mode === "cap" ? "blocked by review" : "after review" };

  return [
    { label: "Work", state: "done", note: "finished" },
    { label: "Review", ...review },
    { label: "QA", ...qa },
    { label: "Finish", state: "later" },
  ];
}

/** The text sent to the writer for a failing QA check; the core builds the same words. */
export function qaFailureText(branch: string | null, check: QaCheck): string {
  const code = check.exitCode === null ? "none (did not finish)" : String(check.exitCode);
  const output = check.logTail.trim() ? `\nEnd of its output:\n${check.logTail.trim()}\n` : "";
  const hint = branch
    ? `\n\nYour reviewed work is on branch \`${branch}\`. Start by running \`git merge ${branch}\` in your worktree so your fixes sit on top of it, then apply the fixes and commit.`
    : "";
  return (
    `QA failed on the check '${check.name}'.\n\nCommand: ${check.command}\nExit code: ${code}\n${output}${hint}` +
    "\nFix the cause, run the command yourself to see it pass, and commit. QA runs again afterwards; no new review is needed."
  );
}

/** The text sent to the agent for a failing check; the core builds the same words. */
export function ciFailureText(branch: string, check: string, log: string): string {
  const excerpt = log.trim()
    ? `End of its log:\n\`\`\`\n${log.trimEnd()}\n\`\`\`\n\n`
    : "No log excerpt was available.\n\n";
  return (
    `The CI check "${check}" failed on the pull request for your branch \`${branch}\`.\n\n${excerpt}` +
    `Fix it on the job branch \`${branch}\`, run the same checks locally, and push again.`
  );
}
