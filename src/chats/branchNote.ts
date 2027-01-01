// Words for the branch menu (BranchPicker.tsx), apart from it so they can be tested.
import type { BranchInfo } from "./api";

export const plural = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;

/** The second line of a branch row: who works on it, or how it compares with the default branch. */
export function branchNote(b: BranchInfo, base: string | null, dirty: number): string {
  const parts: string[] = [];
  const [first, ...more] = b.usedBy;
  if (b.lockedBy) parts.push(`Checked out in ${b.lockedBy}`);
  else if (first !== undefined)
    parts.push(
      more.length
        ? `Used by "${first}" and ${plural(more.length, "other chat")}: you would share their files`
        : `Used by "${first}": you would share its files`,
    );
  else if (b.relation === "base") parts.push("Default branch");
  else if (b.relation === "ahead") parts.push(`${plural(b.ahead, "commit")} ahead of ${base ?? "default"}`);
  else if (b.relation === "merged") parts.push(`Merged into ${base ?? "default"}`);
  else if (b.relation === "same") parts.push(`Same as ${base ?? "default"}`);
  if (b.inProject) parts.push(parts.length ? "in the project folder" : "In the project folder");
  if (b.current && dirty > 0) parts.push(plural(dirty, "uncommitted change"));
  return parts.join(", ");
}
