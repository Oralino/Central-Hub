// The text an agent gets for the owner's comments and instructions, word for word as the core builds it
// (`diff_comments_message` in src-tauri/src/github/mod.rs), so a window can show all of it before it is sent.
// A test on each side pins the same words. No imports that need a bundler, so its test runs alone.
import type { DiffComment } from "./api";

export function diffCommentsText(
  jobBranch: string,
  /** The branch of the work that waits in Review; null once everything is merged. */
  taskBranch: string | null,
  comments: DiffComment[],
): string {
  const given = comments.filter((c) => c.text.trim());
  const lines = given.map((c) => {
    const place = c.path ? `${c.path}:${c.line}${c.side === "old" ? " (removed line)" : ""}: ` : "";
    return `- ${place}${c.text.trim()}${c.code.trim() ? `\n  > ${c.code.trim()}` : ""}`;
  });
  const text = given.every((c) => !c.path)
    ? given.map((c) => c.text.trim()).join("\n\n")
    : `Review comments on your changes on \`${jobBranch}\`:\n\n${lines.join("\n")}`;
  return taskBranch
    ? `${text}\n\nYour reviewed work is on branch \`${taskBranch}\`. Start by running \`git merge ${taskBranch}\` in your worktree so your fixes sit on top of it, then apply the fixes and commit.\nTouch nothing unrelated, run the checks, and commit.`
    : `${text}\n\nAddress this on the job branch \`${jobBranch}\`, run the checks, and push again.`;
}
