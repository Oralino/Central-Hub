// Groups a chat's subagents by who did the work (T-156), so Overview's Team box shows one row per
// team member however many times it was started. Called by SubagentList.
import type { Subagent } from "./api";

export interface MemberRuns {
  /** Unique within the chat; also the row's list key. */
  key: string;
  name: string;
  /** Every run, newest first; never empty. */
  runs: Subagent[];
  live: Subagent[];
  failed: number;
  tokens: number;
}

const live = (s: Subagent) => s.status === "spawning" || s.status === "running";

/**
 * One entry per member: those working now first, then by newest run. A CLI's own subagents, which
 * have no member, group by their type. `subs` comes oldest first; runs with the same start time
 * keep that order.
 */
export function groupByMember(subs: Subagent[]): MemberRuns[] {
  const groups = new Map<string, MemberRuns>();
  const newestFirst = [...subs].reverse().sort((a, b) => b.startedMs - a.startedMs);
  for (const s of newestFirst) {
    const name = (s.hub ? s.hub.member || s.hub.model : s.agentType || s.description) || "Subagent";
    // A member and a CLI's own type can share a name and still be different agents.
    const key = `${s.hub ? "team" : "own"}:${name}`;
    const group = groups.get(key) ?? { key, name, runs: [], live: [], failed: 0, tokens: 0 };
    group.runs.push(s);
    if (live(s)) group.live.push(s);
    if (s.status === "failed") group.failed += 1;
    group.tokens += s.hub?.tokens ?? 0;
    groups.set(key, group);
  }
  return [...groups.values()].sort((a, b) => Number(b.live.length > 0) - Number(a.live.length > 0));
}
