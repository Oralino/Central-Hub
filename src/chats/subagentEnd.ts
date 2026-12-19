import type { Subagent } from "./api";

const isLive = (s: Subagent) => s.status === "spawning" || s.status === "running";

/** Subagents still shown as live that `pick` selects, set to `status` (T-126). Used when the run
 * they belong to can no longer report their end: it was stopped or failed, or its background list
 * emptied, so the panel never keeps a "Working" row that nothing can reach any more. Returns the
 * same list when nothing changes. Called by liveRuns. */
export function endLiveSubagents(
  list: Subagent[] | undefined,
  pick: (s: Subagent) => boolean,
  status: "done" | "failed",
): Subagent[] | undefined {
  if (!list?.some((s) => isLive(s) && pick(s))) return list;
  return list.map((s) => (isLive(s) && pick(s) ? { ...s, status } : s));
}
