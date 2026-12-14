// How the Review tab words and marks pull request and CI state (T-091). Pure functions: every
// state has an icon or dot and a word, so colour never stands alone; blue is for running only.
import { providerName, toProvider, type GateStepItem, type IconName } from "../ui";
import type { CheckState, CiCheck, CiSummary, Job, Task } from "../jobs/api";
import { QA_FAILED_PREFIX, gateBlock } from "../jobs/display";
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
  const ci = job.ci;
  const reasons: string[] = gateReasons(job);
  if (!ci || ci.checks.length === 0) return [...reasons, "No checks have reported yet."];
  const failing = ci.checks.filter((c) => c.state === "fail");
  const waiting = ci.checks.filter((c) => c.state === "running" || c.state === "pending");
  const skipped = ci.checks.filter((c) => c.state === "notRun");
  if (failing.length) {
    const names = failing.map((c) => c.name).join(", ");
    reasons.push(`${names} ${failing.length === 1 ? "is" : "are"} failing.`);
  }
  if (waiting.length) reasons.push(`${count(waiting.length, "check")} still running.`);
  if (skipped.length) reasons.push(`${count(skipped.length, "check")} did not run.`);
  return reasons;
}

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
  /** Who acts on this step. */
  owner: string;
}

/** The five cells of the status strip: review and QA from the job's review state (T-092), then PR, CI and merge. */
export function stripCells(job: Job): { cells: StripCell[]; current: StripCell["key"] } {
  const pr = job.pr ?? null;
  const ci: CiSummary | null = job.ci ?? null;
  const finished = job.status === "completed";

  const cell = (key: StripCell["key"], label: string, mark: StateMark, detail: string, owner: string): StripCell => ({
    key,
    label,
    mark,
    detail,
    owner,
  });
  const waiting: StateMark = { icon: "clock", word: "Waiting", tone: "text-text-muted" };
  const merged: StateMark = { icon: "merge", word: "Merged", tone: "text-success" };

  let prCell: StripCell;
  if (!pr) {
    prCell = finished
      ? cell("pr", "PR", { icon: "branch", word: "Not opened", tone: "text-text-secondary" }, job.jobBranch, "You")
      : cell("pr", "PR", waiting, "Waits for the job to finish", "You");
  } else if (pr.state === "merged") {
    prCell = cell("pr", "PR", merged, `#${pr.number}`, "GitHub");
  } else if (pr.state === "closed") {
    prCell = cell("pr", "PR", { icon: "x", word: "Closed", tone: "text-text-muted" }, `#${pr.number}`, "GitHub");
  } else {
    const open: StateMark = { icon: "branch", word: "Open", tone: "text-text-secondary" };
    prCell = cell("pr", "PR", open, `#${pr.number} into ${pr.base}`, "GitHub");
  }

  let ciCell: StripCell;
  if (!pr || pr.state !== "open" || !ci || ci.checks.length === 0) {
    ciCell = cell("ci", "CI", waiting, pr ? "No result yet" : "No PR yet", "GitHub");
  } else if (ci.overall === "failing") {
    const failing = ci.checks.find((c) => c.state === "fail");
    ciCell = cell("ci", "CI", checkMark("fail"), failing ? failing.name : "A check failed", "GitHub");
  } else if (ci.overall === "passing") {
    ciCell = cell("ci", "CI", checkMark("pass"), `All ${ci.checks.length} checks`, "GitHub");
  } else {
    const done = ci.checks.filter((c) => c.state === "pass").length;
    ciCell = cell("ci", "CI", checkMark("running"), `${done} of ${ci.checks.length} done`, "GitHub");
  }

  const reasons = mergeReasons(job);
  let mergeCell: StripCell;
  if (pr?.state === "merged") {
    mergeCell = cell("merge", "Merge", merged, `Into ${pr.base}`, "You");
  } else if (reasons.length === 0) {
    const ready: StateMark = { icon: "check", word: "Ready", tone: "text-success" };
    mergeCell = cell("merge", "Merge", ready, "All checks passed", "You");
  } else {
    const locked: StateMark = { icon: "shield", word: "Locked", tone: "text-text-muted" };
    mergeCell = cell("merge", "Merge", locked, reasons[0], "You");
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

export const dismissedCount = (r: ReviewState) => r.comments.filter((c) => c.status === "dismissed").length;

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
  const cell = (mark: StateMark, detail: string, owner: string): StripCell => ({
    key: "review",
    label: "Review",
    mark,
    detail,
    owner,
  });
  if (!r.config.review) return cell(OFF, "Per-job setting", "You");
  if (r.override) return cell({ icon: "shield", word: "Overridden", tone: "text-warning" }, r.override.reason, "You");
  const skip = stepSkip(job, "review");
  if (skip)
    return cell({ icon: "x", word: "Skipped", tone: "text-text-muted" }, `By you at ${clockTime(skip.at)}`, "You");
  const last = latestRound(r);
  const reviewer = last && last.reviewerId !== "user" ? agentName(last.provider) : "Agent";
  const rounds = `round ${Math.max(r.rounds.length, 1)} of ${r.config.maxRounds}`;
  if (r.reviewing)
    return cell(
      { icon: "running", word: "Reviewing", tone: "text-accent" },
      `round ${r.rounds.length + 1} of ${r.config.maxRounds}`,
      reviewer,
    );
  if (isCapped(r))
    return cell(
      { icon: "pause", word: "Blocked", tone: "text-warning" },
      `${rounds} · ${plural(openMust(r).length, "must fix")} open`,
      "You",
    );
  if (!last)
    return cell(
      NOT_STARTED,
      r.reviewBlocker ? "No reviewer can start" : "Not started",
      r.reviewBlocker ? "You" : "Agent",
    );
  if (last.verdict === "approved")
    return cell(
      { icon: "check", word: "Approved", tone: "text-success" },
      `${rounds} · ${r.comments.filter((c) => c.status === "open").length} open`,
      reviewer,
    );
  return cell(
    { icon: "alert", word: "Changes requested", tone: "text-warning" },
    `${rounds} · ${plural(openMust(r).length, "must fix")} open`,
    reviewer,
  );
}

function qaCell(job: Job): StripCell {
  const r = reviewOf(job);
  const cell = (mark: StateMark, detail: string, owner = "Hub"): StripCell => ({
    key: "qa",
    label: "QA",
    mark,
    detail,
    owner,
  });
  if (!r.config.qa) return cell(OFF, "Per-job setting", "You");
  const skip = stepSkip(job, "qa");
  if (skip)
    return cell({ icon: "x", word: "Skipped", tone: "text-text-muted" }, `By you at ${clockTime(skip.at)}`, "You");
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
    return cell(NOT_STARTED, after ? "Starts after approval" : "Not run yet");
  }
  if (!qaIsFresh(r, run))
    return cell({ icon: "clock", word: "Out of date", tone: "text-warning" }, "A review round came after it");
  const passed = run.checks.filter((c) => c.state === "pass").length;
  if (run.passed)
    return cell({ icon: "check", word: "Passed", tone: "text-success" }, `All ${run.checks.length} checks`);
  const bad = failingCheck(run);
  return cell(
    { icon: "alert", word: "Failed", tone: "text-danger" },
    `${bad ? `${bad.name} · ` : ""}${passed} of ${run.checks.length} passed`,
  );
}

/** The word and icon of the verdict card. */
export function verdictMark(r: ReviewState): StateMark {
  if (r.override) return { icon: "shield", word: "Overridden", tone: "text-warning" };
  if (r.reviewing) return { icon: "running", word: "Reviewing", tone: "text-accent" };
  if (isCapped(r)) return { icon: "pause", word: "Blocked", tone: "text-warning" };
  switch (latestVerdict(r)) {
    case "approved":
      return { icon: "check", word: "Approved", tone: "text-success" };
    case "changesRequested":
      return { icon: "alert", word: "Changes requested", tone: "text-warning" };
    default:
      return { icon: "clock", word: "Waiting for a review", tone: "text-text-muted" };
  }
}

export const SEVERITY_LABEL: Record<Severity, string> = { must: "Must fix", suggestion: "Suggestion" };
export const COMMENT_STATUS_LABEL: Record<CommentStatus, string> = {
  open: "Open",
  fixing: "Fixing",
  fixed: "Fixed",
  dismissed: "Dismissed",
};

/** "3 comments · 1 fixed · 1 dismissed" for a round's row in the list of rounds. */
export function roundSummary(r: ReviewState, round: ReviewRound): string {
  const mine = r.comments.filter((c) => c.round === round.n);
  if (mine.length === 0) return round.verdict === "approved" ? "No comments" : "No line comments";
  const part = (s: CommentStatus) => mine.filter((c) => c.status === s).length;
  const parts = [plural(mine.length, "comment")];
  if (part("fixed")) parts.push(`${part("fixed")} fixed`);
  if (part("fixing")) parts.push(`${part("fixing")} fixing`);
  if (part("dismissed")) parts.push(`${part("dismissed")} dismissed`);
  if (part("open")) parts.push(`${part("open")} open`);
  return parts.join(" · ");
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
  if (block.kind === "reviewCap") return "cap";
  if (block.kind === "qaPending") return block.reason.startsWith(QA_FAILED_PREFIX) ? "qaFailed" : "qaPending";
  // The reviewer asked for changes and nobody has dealt with them: the owner sends them back or overrides.
  return latestVerdict(r) === "changesRequested" && openMust(r).length > 0 ? "reviewChanges" : "reviewPending";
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
