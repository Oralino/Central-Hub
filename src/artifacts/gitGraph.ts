// Lane layout for the git artifact's commit graph (T-064). Commits arrive newest first
// (`git log --date-order`); each gets a column, and edges run to its parents' columns.
import type { Commit } from "./api";

export interface GraphRow {
  commit: Commit;
  lane: number;
  /** Lanes that pass through this row without a commit on them. */
  through: number[];
  /** Edges from this commit down to the next row: [fromLane, toLane]. */
  down: [number, number][];
  /** Lanes that arrive from the row above into this commit. */
  up: number[];
}

export interface Graph {
  rows: GraphRow[];
  lanes: number;
}

export function layoutGraph(commits: Commit[]): Graph {
  // lanes[i] = sha that lane i is waiting for (the next commit drawn on it).
  let lanes: (string | null)[] = [];
  const rows: GraphRow[] = [];
  let width = 0;
  for (const commit of commits) {
    let lane = lanes.indexOf(commit.sha);
    const up: number[] = [];
    lanes.forEach((sha, i) => {
      if (sha === commit.sha) up.push(i);
    });
    if (lane < 0) {
      lane = lanes.indexOf(null);
      if (lane < 0) lane = lanes.length;
    }
    // Every lane that was waiting for this commit ends here.
    lanes = lanes.map((sha) => (sha === commit.sha ? null : sha));
    const through = lanes.flatMap((sha, i) => (sha && i !== lane ? [i] : []));
    const down: [number, number][] = [];
    commit.parents.forEach((p, pi) => {
      let target = lanes.indexOf(p);
      if (target < 0) {
        if (pi === 0) target = lane;
        else {
          target = lanes.indexOf(null);
          if (target < 0 || target === lane) target = Math.max(lanes.length, lane + 1);
        }
        lanes[target] = p;
      }
      down.push([lane, target]);
    });
    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    for (let i = 0; i < lanes.length; i++) if (lanes[i] === undefined) lanes[i] = null;
    width = Math.max(width, lane + 1, lanes.length);
    rows.push({ commit, lane, through, down, up });
  }
  return { rows, lanes: Math.max(width, 1) };
}

/** Splits `git log %D` refs into branch, remote and tag chips; marks the checked-out one. */
export function refChips(refs: string[]): { name: string; kind: "head" | "branch" | "remote" | "tag" }[] {
  const out: { name: string; kind: "head" | "branch" | "remote" | "tag" }[] = [];
  for (const r of refs) {
    if (r.startsWith("HEAD -> ")) out.push({ name: r.slice(8), kind: "head" });
    else if (r === "HEAD") continue;
    else if (r.startsWith("tag: ")) out.push({ name: r.slice(5), kind: "tag" });
    else if (r.includes("/") && /^(origin|upstream)\//.test(r)) out.push({ name: r, kind: "remote" });
    else out.push({ name: r, kind: "branch" });
  }
  return out;
}
