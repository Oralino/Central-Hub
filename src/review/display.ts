// How the Review tab words and marks pull request and CI state (T-091). Pure functions: every
// state has an icon or dot and a word, so colour never stands alone; blue is for running only.
import type { IconName } from "../ui";
import type { CheckState, CiCheck, CiSummary, Job } from "../jobs/api";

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
  if (!ci || ci.checks.length === 0) return ["No checks have reported yet."];
  const reasons: string[] = [];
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

const NOT_SET_UP: StateMark = { icon: "info", word: "Not set up", tone: "text-text-muted" };

/** The five cells of the status strip. Review and QA wait for their own tickets (T-092). */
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

  const cells: StripCell[] = [
    cell("review", "Review", NOT_SET_UP, "Reviewer agent", "Agent"),
    cell("qa", "QA", NOT_SET_UP, "QA agent", "Agent"),
    prCell,
    ciCell,
    mergeCell,
  ];
  const current: StripCell["key"] = !pr ? "pr" : pr.state !== "open" ? "merge" : reasons.length === 0 ? "merge" : "ci";
  return { cells, current };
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
