// Pure helpers for unreadable pull request rows and labels (T-166). Kept free of UI imports so
// Node tests in tests/review/prUnreadable.test.ts can exercise the exact wording and matching.
import type { PrState } from "../jobs/api";

/** Prefix of Needs you row ids emitted by `notify::needs_you_items` for unreadable pull requests. */
export const UNREADABLE_PR_PREFIX = "pr-unreadable:";

/** Returns true when a Needs you / Home row represents an unreadable pull request.
 * Called by NeedsYouView and HomeOverview to show the Dismiss button without claiming CI failed. */
export function isUnreadablePrItem(item: { id: string }): boolean {
  return item.id.startsWith(UNREADABLE_PR_PREFIX);
}

/** Standard message shown wherever an unreadable pull request's state or CI checks would appear.
 * Called by ReviewAnswer, CiSection, review/display and dev mocks. */
export function unreadablePrText(reason: string): string {
  return `Can't read this pull request: ${reason}`;
}

/** Label for the job-summary pull request button in JobAnswer.
 * Shows "(unreadable)" while `pr.unreadable` is set instead of implying the PR is healthy. */
export function prButtonLabel(pr: Pick<PrState, "number" | "state" | "unreadable">): string {
  if (pr.unreadable) return `Pull request #${pr.number} (unreadable)`;
  return `Pull request #${pr.number}${pr.state === "open" ? "" : ` (${pr.state})`}`;
}

/** Detail paragraph for an unreadable pull request in ReviewAnswer; null when readable.
 * Adds a short note when dismissed so the owner knows Check again resumes watching it. */
export function prUnreadableNote(pr: Pick<PrState, "unreadable" | "dismissed">): string | null {
  if (!pr.unreadable) return null;
  const base = unreadablePrText(pr.unreadable);
  return pr.dismissed ? `${base} Dismissed from Home and Needs you. Check again to watch it again.` : base;
}
